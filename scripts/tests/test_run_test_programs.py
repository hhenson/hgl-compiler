"""Deterministic tests of scripts/run-test-programs. No Cargo or child processes."""
from concurrent.futures import Future
from dataclasses import asdict
from importlib.machinery import SourceFileLoader
from importlib.util import module_from_spec, spec_from_loader
from io import BytesIO, StringIO
import json
import os
from pathlib import Path
import signal
from subprocess import STDOUT
import tarfile
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch


loader = SourceFileLoader("runner", str(Path(__file__).parents[1] / "run-test-programs"))
runner = module_from_spec(spec_from_loader(loader.name, loader))
loader.exec_module(runner)


def harness(name):
    return runner.Program("crates/a", "test", name, f"tests/{name}.rs", f"target/{name}")


def write_output(popen, log):
    """Make the stub child write to the same file descriptor as a real one."""
    def finish():
        popen.call_args.kwargs["stdout"].write(log)
        return 0

    popen.return_value.__enter__.return_value.wait.side_effect = finish


class Programs(unittest.TestCase):
    def test_json_keeps_test_artifacts_only_and_preserves_build_log(self):
        def artifact(kind, name, source, executable, test):
            return {
                "reason": "compiler-artifact", "manifest_path": str(Path.cwd() / "crates/a/Cargo.toml"),
                "target": {"kind": [kind], "name": name, "src_path": f"crates/a/{source}"},
                "profile": {"test": test}, "executable": executable,
            }

        messages = [
            artifact("lib", "a", "src/lib.rs", None, False),
            artifact("bin", "hgl", "src/main.rs", "target/hgl", False),
            artifact("lib", "a", "src/lib.rs", "target/a", True),
            artifact("test", "check", "tests/check.rs", str(Path.cwd() / "target/check"), True),
            {"reason": "build-finished", "success": True},
        ]
        log = [json.dumps(message) + "\n" for message in messages]
        with patch("sys.stdout", new_callable=StringIO) as out:
            programs, binaries = runner.artifacts(log, True)
        self.assertEqual(out.getvalue(), "".join(log))
        self.assertEqual(binaries, ["target/hgl", "target/a", "target/check"])
        self.assertEqual(programs, [
            runner.Program("crates/a", "lib", "a", "unittests src/lib.rs", "target/a"),
            harness("check"),
        ])

    def test_build_failure_never_runs_a_partial_list(self):
        with patch.object(runner.subprocess, "Popen") as popen:
            child = popen.return_value.__enter__.return_value
            child.stdout = []
            child.returncode = 101
            with self.assertRaises(SystemExit) as failed:
                runner.build(["cargo", "test", "--workspace"], False)
            self.assertEqual(failed.exception.code, 101)
            self.assertEqual(popen.call_args.args[0][-2:], ["--no-run", "--message-format=json"])

    def test_time_file_then_size_with_stable_ties(self):
        a, b, c = map(harness, "abc")
        sizes = {a.program: 1, b.program: 5, c.program: 5}
        with TemporaryDirectory() as tmp, patch("os.path.getsize", side_effect=sizes.__getitem__):
            path = Path(tmp) / "times"
            programs = [c, a, b]
            self.assertEqual(runner.order(programs, runner.read_times(path)), [b, c, a])
            path.write_text(json.dumps({a.key: 80, c.key: 5}), encoding="utf-8")
            self.assertEqual(runner.order(programs, runner.read_times(path)), [a, c, b])
            path.write_text("{", encoding="utf-8")
            self.assertEqual(runner.read_times(path), {})

    def test_exclusive_programs_follow_pool_shutdown_even_after_failure(self):
        events, out = [], BytesIO()
        a, b, c = map(harness, "abc")

        def execute(p, threads):
            events.append((p.name, threads))
            return p.key, 101 if p == a else 0, p.name.encode(), 5

        def submit(function, *args):
            future = Future()
            future.set_result(function(*args))
            return future

        with patch.object(runner, "ThreadPoolExecutor") as executor:
            context = executor.return_value
            context.__enter__.return_value.submit.side_effect = submit
            context.__exit__.side_effect = lambda *_: events.append("closed")
            code, times = runner.schedule([a, b, c], {"b"}, 2, 3, 6, execute, out)
        executor.assert_called_once_with(max_workers=2)
        self.assertEqual(events, [("a", 3), ("c", 3), "closed", ("b", 6)])
        self.assertEqual(code, 101)
        self.assertEqual(times, {a.key: 5, b.key: 5, c.key: 5})
        self.assertIn(out.getvalue(), [b"acb", b"cab"])

    def test_program_output_and_environment(self):
        p = harness("check")
        log = b"\nrunning 1 test\ntest x ... ok\n\ntest result: ok. 1 passed; 0 failed\n\n"
        with patch.object(runner, "monotonic", side_effect=[10, 15]), \
                patch.object(runner.subprocess, "Popen") as popen:
            write_output(popen, log)
            key, code, output, elapsed = runner.run(p, 3, [], runner.Children())
        self.assertEqual((key, code, elapsed), (p.key, 0, 5))
        self.assertEqual(output, b"     Running tests/check.rs (target/check)\n" + log)
        self.assertEqual(popen.call_args.args[0], [os.path.abspath(p.program)])
        options = popen.call_args.kwargs
        self.assertEqual(options["cwd"], "crates/a")
        self.assertEqual(options["stderr"], STDOUT)
        for name in ("RUST_TEST_THREADS", "CARGO_BUILD_JOBS"):
            self.assertEqual(options["env"][name], "3")

    def test_checked_names_are_exact_and_local_to_the_packed_program(self):
        a, b = harness("a"), harness("b")
        with patch.object(runner.subprocess, "run") as check, patch.object(Path, "read_text") as report:
            check.return_value.returncode = 0
            report.return_value = json.dumps({"a": ["prefix", "ignored::corpus"]})
            passed = runner.check_lists([a, b])
            self.assertEqual(passed[b.key], ())
            with patch.object(runner.subprocess, "Popen") as popen:
                write_output(popen, b"test prefix_longer ... ok\n")
                runner.run(a, 2, [], runner.Children(), passed[a.key])
                self.assertEqual(popen.call_args.args[0][1:],
                                 ["--exact", "--skip", "prefix", "--skip", "ignored::corpus"])
            with self.assertRaisesRegex(SystemExit, "missing from packed workspace"):
                runner.check_lists([b])
            check.return_value.returncode = 1
            report.reset_mock()
            with self.assertRaises(SystemExit) as error:
                runner.check_lists([a, b])
            self.assertEqual(error.exception.code, 1)
            report.assert_not_called()

    def test_documentation_and_signals(self):
        cargo = ["cargo", "test", "--workspace", "--no-fail-fast", "--locked"]
        docs = runner.Program(".", "doc", "workspace", "Doc-tests", "")
        kept = runner.Program("crates/a", "doc", "1", "Doc-tests a", "target/a-doc-123")
        log = b"   Doc-tests a\ntest example ... ok\n"
        with patch.object(runner, "monotonic", return_value=0), \
                patch.object(runner.subprocess, "Popen") as popen:
            write_output(popen, log)
            child = popen.return_value.__enter__.return_value
            children = runner.Children()
            self.assertEqual(runner.run(docs, 2, cargo, children)[2], log)
            self.assertEqual(popen.call_args.args[0], cargo + ["--doc"])
            child.wait.side_effect = [-9]
            _, code, output, _ = runner.run(kept, 2, [], children)
            self.assertEqual(code, 137)
            self.assertTrue(output.startswith(b"   Doc-tests a\n"))
            env = popen.call_args.kwargs["env"]
            self.assertEqual(env["RUSTDOC_DOCTEST_BIN_PATH"], os.path.abspath(kept.program))

    def test_sigterm_flushes_in_flight_output_and_skips_queued_and_exclusive_tests(self):
        partial = b"test done ... ok\ntest stuck has been running for over 60 seconds\n"
        previous = signal.getsignal(signal.SIGTERM)
        with TemporaryDirectory() as tmp, patch("sys.stdout") as stdout, \
                patch.object(runner, "monotonic", return_value=0), \
                patch.object(runner.subprocess, "Popen") as popen:
            manifest = Path(tmp) / "programs.json"
            programs = [asdict(harness(name)) for name in ("a", "b", "c")]
            manifest.write_text(json.dumps({"programs": programs}), encoding="utf-8")
            timings = Path(tmp) / "times"
            times = {harness(name).key: 1 for name in ("a", "b", "c")}
            timings.write_text(json.dumps(times), encoding="utf-8")
            child = popen.return_value.__enter__.return_value

            def interrupt():
                # Deliver the installed handler exactly after the child's first write.
                popen.call_args.kwargs["stdout"].write(partial)
                signal.getsignal(signal.SIGTERM)(signal.SIGTERM, None)
                child.kill.assert_called_once_with()
                return -signal.SIGKILL

            child.wait.side_effect = interrupt
            argv = ["runner", "--packed", str(manifest), "--timings", str(timings),
                    "--programs", "1", "--serial", "c"]
            with patch("sys.argv", argv):
                self.assertEqual(runner.main(), 143)
            popen.assert_called_once()
            stdout.buffer.write.assert_called_once_with(
                b"     Running tests/a.rs (target/a)\n" + partial +
                b"\nerror: crates/a/test/a interrupted by SIGTERM\n"
            )
            stdout.buffer.flush.assert_called_once_with()
            self.assertEqual(runner.read_times(timings), times)
        self.assertIs(signal.getsignal(signal.SIGTERM), previous)

    def test_sigterm_during_launch_stops_cargo_before_its_first_doc_header(self):
        children = runner.Children()
        docs = runner.Program(".", "doc", "workspace", "Doc-tests", "")
        with patch.object(runner, "monotonic", return_value=0), \
                patch.object(runner.subprocess, "Popen") as popen:
            child = popen.return_value.__enter__.return_value

            def launch():
                children.interrupt(signal.SIGTERM, None)
                return child

            popen.return_value.__enter__.side_effect = launch
            child.wait.return_value = -signal.SIGKILL
            _, code, output, _ = runner.run(docs, 2, ["cargo", "test"], children)
            child.kill.assert_called_once_with()
            self.assertEqual(code, 143)
            self.assertTrue(output.startswith(b"   Doc-tests workspace\n"))
            self.assertIn(b"interrupted by SIGTERM", output)
            self.assertFalse(children.active)

    def test_job_budget_and_options(self):
        for jobs in range(1, 65):
            slots, threads = runner.budget(jobs, None, None)
            self.assertLessEqual(slots * threads, jobs)
            self.assertGreaterEqual(threads, 1)
            self.assertGreaterEqual(slots, min(jobs, 2))
        self.assertEqual(runner.budget(12, None, 4), (3, 4))
        self.assertEqual(runner.budget(12, 2, None), (2, 6))
        with self.assertRaises(ValueError):
            runner.budget(12, 4, 4)
        with patch.dict(os.environ, RUST_TEST_THREADS="6", CARGO_BUILD_JOBS="12"):
            args = runner.arguments(["--programs", "3", "--no-fail-fast", "--serial", ""])
            self.assertEqual((args.jobs, args.slots, args.threads, args.serial), (6, 3, 2, ""))

    def test_archive_includes_helpers_and_the_common_manifest(self):
        with TemporaryDirectory() as tmp:
            cwd = Path.cwd()
            try:
                os.chdir(tmp)
                Path("target").mkdir()
                for name in ("target/hgl", "target/test"):
                    Path(name).write_bytes(b"binary")
                    Path(name).chmod(0o755)
                runner.archive("pack.tar", [harness("test")], ["target/test", "target/hgl"])
                with tarfile.open("pack.tar") as tar:
                    self.assertCountEqual(tar.getnames(), [
                        "target/programs.json", "target/hgl", "target/test",
                    ])
                    self.assertEqual(tar.getmember("target/test").mode, 0o755)
                    manifest = json.load(tar.extractfile("target/programs.json"))
                    self.assertEqual(manifest["programs"], [asdict(harness("test"))])
                    self.assertEqual(manifest["root"], os.getcwd())
            finally:
                os.chdir(cwd)

    def test_shards_cover_one_manifest_exactly_once(self):
        programs = list(map(harness, "abcdefg"))
        with TemporaryDirectory() as tmp:
            path = Path(tmp) / "programs.json"
            path.write_text(json.dumps({"programs": list(map(asdict, programs))}), encoding="utf-8")
            for count in [1, 2, 3]:
                shards = [runner.packed(path, i + 1, count) for i in range(count)]
                self.assertCountEqual([p for shard in shards for p in shard], programs)


if __name__ == "__main__":
    unittest.main()
