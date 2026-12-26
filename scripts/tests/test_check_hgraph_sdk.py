"""SDK scheduling, with scripted completions and no Cargo or subprocesses."""
from concurrent.futures import Future
from io import BytesIO, StringIO
import json
import os
from pathlib import Path
import signal
import sys
import unittest
from unittest.mock import Mock, call, patch

sys.path.insert(0, str(Path(__file__).parents[1]))
import sdk_pool as sdk


class Sdk(unittest.TestCase):
    def setUp(self):
        self.children = Mock()
        self.children.output.return_value = "1.13.2\n"
        env = patch.dict(os.environ, {"MAKEFLAGS": "n", sdk.level: "42",
                                      "CMAKE_GENERATOR": "Ninja", "HGL_HGRAPH_DEPS": ""})
        env.start()
        self.addCleanup(env.stop)
        ninja = patch.object(sdk.shutil, "which", return_value="ninja")
        ninja.start()
        self.addCleanup(ninja.stop)

    def test_only_unreserved_tokens_start_in_the_fifo(self):
        with sdk.budget(self.children, 12, 8, 8) as (env, fd):
            self.assertNotIn(sdk.level, env)
            fifo = Path(env["MAKEFLAGS"].removeprefix("--jobserver-auth=fifo:"))
            self.assertTrue(fifo.is_fifo())
            self.assertEqual(os.read(fd, 12), b"++++")
        self.assertFalse(fifo.exists())

    def test_old_ninja_or_other_generator_retains_division(self):
        for generator, version in [("Ninja", "1.12.1"), ("Unix Makefiles", "1.13.2")]:
            os.environ["CMAKE_GENERATOR"] = generator
            self.children.output.return_value = version
            with sdk.budget(self.children, 11, 4, 4) as (env, fd):
                self.assertIsNone(fd)
                self.assertNotIn("MAKEFLAGS", env)
                self.assertEqual(env[sdk.level], "2")

    def test_core_keeps_one_implicit_slot_for_sequential_builds(self):
        def command(argv, env):
            self.assertEqual(argv, ["tool", "check-core"])
            self.assertNotIn(sdk.level, env)
            fifo = env["MAKEFLAGS"].split("fifo:")[1]
            fd = os.open(fifo, os.O_RDONLY | os.O_NONBLOCK)
            try:
                self.assertEqual(os.read(fd, 6), b"+++++")
            finally:
                os.close(fd)
            return 0

        self.children.run.side_effect = command
        self.assertEqual(sdk.main(self.children, 6, 1, ["--command", "tool", "check-core"]), 0)
        self.children.run.assert_called_once()

    def test_gate_and_full_use_the_built_inventory(self):
        program = Mock(program="target/hgraph")
        program.header.return_value = ""
        self.children.run.return_value = 0
        self.children.output.return_value = "a: test\nb: test\n"
        with patch.dict(sdk.runner, {"artifacts": Mock(return_value=([program], []))}), \
                patch.object(Path, "read_text") as read, patch("sys.stdout"):
            read.return_value = "b\n"
            self.assertEqual(sdk.discover(self.children, [], True)[1], ["b"])
            self.assertEqual(sdk.discover(self.children, [], False)[1], ["a", "b"])
            for bad in ("", "a\na\n", "gone\n"):
                read.return_value = bad
                with self.assertRaises(SystemExit):
                    sdk.discover(self.children, [], True)

    def test_packed_selection_overrides_flags_without_calling_cargo(self):
        # Either step can run alone (#3374). Sanitizer flags alone say
        # nothing about whether the plain step ran on this platform.
        checks = {
            "hgraph_0_9_36::the_runtime_takes_only_the_sdk_of_the_locked_commit",
            "hglrt_package::the_exported_package_takes_only_its_recorded_sdk",
        }
        gate = (sdk.crate / "tests/hgraph/gate.txt").read_text().splitlines()
        full = [*gate, "outside_the_gate"]
        listing = "".join(f"{name}: test\n" for name in full)
        path = Path("target/debug/tests/hgl_cli-test-hgraph")
        for flags, mode in [("", "plain"), ("-fsanitize=address,undefined", "sanitize")]:
            for selection, expected in [("--gate", gate), ("--full", full)]:
                with self.subTest(mode=mode, selection=selection), \
                        patch.dict(os.environ, CARGO_TARGET_DIR="", HGL_CPP_FLAGS=flags), \
                        patch.object(Path, "write_text", autospec=True) as write, \
                        patch.dict(sdk.runner, {"read_times": Mock(return_value={})}), \
                        patch.object(sdk, "schedule") as schedule, patch("sys.stdout"):
                    self.children.output.side_effect = [listing, "1.13.2\n"]
                    schedule.return_value = {name: (0, 1) for name in expected}
                    options = [selection, "--packed", str(path)]
                    self.assertEqual(sdk.main(self.children, len(full), len(full), options), 0)
                    self.children.run.assert_not_called()
                    self.children.output.assert_any_call(
                        [path.resolve(), "--ignored", "--list", "--format=terse"], cwd=sdk.crate)
                    program, scheduled, slots = schedule.call_args.args[1:4]
                    self.assertEqual((program, slots), (path.resolve(), len(expected)))
                    self.assertCountEqual(scheduled, expected)
                    self.assertEqual(set(scheduled) & checks, checks)
                    self.assertIn("MAKEFLAGS", schedule.call_args.args[4])
                    times = Path(f"target/sdk-{mode}-times.json").resolve()
                    sdk.runner["read_times"].assert_called_once_with(times)
                    self.assertEqual(write.call_args.args[0], times)

    def test_cargo_failure_renders_or_preserves_json_before_exit(self):
        diagnostic = "error: cannot compile\n"
        message = json.dumps({"reason": "compiler-message", "message": {"rendered": diagnostic}})
        output = message + '\n{"reason":"build-finished","success":false}\n'

        def fail(command, stdout):
            self.assertEqual(command.count("--message-format=json"), 1)
            self.assertNotIn("--message-format", command)
            self.assertIn("--locked", command)
            stdout.write(output)
            return 101

        self.children.run.side_effect = fail
        for options in ([], ["--message-format=json"], ["--message-format", "json"]):
            with self.subTest(options=options), patch("sys.stdout", new_callable=StringIO) as out, \
                    patch("sys.stderr", new_callable=StringIO) as err:
                with self.assertRaises(SystemExit) as failed:
                    sdk.discover(self.children, options, False)
                self.assertEqual(failed.exception.code, 101)
                self.assertEqual(out.getvalue(), output if options else "")
                self.assertEqual(err.getvalue(), "" if options else diagnostic)
                self.children.output.assert_not_called()

    def test_empty_target_dir_keeps_times_inside_local_target(self):
        with patch.dict(os.environ, CARGO_TARGET_DIR="", HGL_CPP_FLAGS=""), \
                patch.object(sdk, "discover", return_value=("hgraph", ["a"])), \
                patch.object(sdk, "schedule", return_value={"a": (0, 1)}), \
                patch.dict(sdk.runner, {"read_times": Mock(return_value={})}), \
                patch.object(Path, "write_text", autospec=True) as write, patch("sys.stdout"):
            self.assertEqual(sdk.main(self.children, 1, 1, []), 0)
            self.assertEqual(write.call_args.args[0], Path("target/sdk-plain-times.json").resolve())

    def test_last_case_can_take_every_slot_but_its_own(self):
        # The Mac starts with as many clients as jobs. Hold the first case
        # until both other workers have exhausted the queue.
        names = ["last", "a", "b", "c"]
        pending = {}
        launched = []

        def submit(run, name):
            future = Future()
            pending[name] = future, run
            launched.append(name)
            return future

        def finish(active, return_when):
            name = next(n for n in ("a", "b", "c", "last") if n in pending)
            future, run = pending.pop(name)
            future.set_result(run(name))
            return {future}, active - {future}

        def harness(command, **options):
            name = command[3]
            if name == "last":
                self.assertEqual(os.read(fd, 3), b"++")
            elif name != "c":
                with self.assertRaises(BlockingIOError):
                    os.read(fd, 1)
            if name != "b":  # a zero-match success must fail
                options["stdout"].write(f"test {name} ... child\nok\ntest result: ok. 1 passed;\n".encode())
            return 101 if name == "a" else 0

        self.children.run.side_effect = harness
        with sdk.budget(self.children, 3, 3, 3) as (env, fd), \
                patch.object(sdk, "ThreadPoolExecutor") as pool, \
                patch.object(sdk, "wait", side_effect=finish), \
                patch("sys.stdout", buffer=BytesIO()):
            pool.return_value.__enter__.return_value.submit.side_effect = submit
            results = sdk.schedule(self.children, "hgraph", names, 3, env, fd)
        self.assertEqual(launched, names)
        self.assertEqual({k: v[0] for k, v in results.items()},
                         {"a": 101, "b": 1, "c": 0, "last": 0})

    def test_last_run_first_stable_ties_and_new_cases(self):
        names = ["new", "quick", "b", "a"]
        self.assertEqual(sdk.ordered(names, {"a": 5, "b": 5, "quick": 1}),
                         ["a", "b", "quick", "new"])

    def test_killed_harness_holds_slot_until_descendant_is_gone(self):
        children = sdk.Children()
        # The leader has died. Its child outlives TERM and only disappears
        # on the final group probe, after escalation.
        with patch.object(sdk.subprocess, "Popen") as popen, patch("os.killpg") as kill, \
                patch.object(sdk, "monotonic", side_effect=[0, 0, sdk.grace]), \
                patch.object(sdk, "sleep", side_effect=lambda _: self.assertIn(42, children.active)):
            child = popen.return_value.__enter__.return_value
            child.pid = 42
            child.wait.return_value = -signal.SIGKILL
            kill.side_effect = [None, None, None, None, ProcessLookupError]
            self.assertEqual(children.run(["hgraph"]), 128 + signal.SIGKILL)
            self.assertEqual(kill.call_args_list, [
                call(42, signal.SIGTERM), call(42, 0), call(42, 0),
                call(42, signal.SIGKILL), call(42, 0),
            ])
            self.assertFalse(children.active)

    def test_stop_during_launch_reaches_group_and_removes_fifo(self):
        for sig in (signal.SIGINT, signal.SIGTERM):
            children = sdk.Children()

            def register():
                children.stop(sig)
                return Mock(pid=42)

            with patch.object(sdk.subprocess, "Popen") as popen, patch("os.killpg") as kill, \
                    patch.object(signal, "setitimer") as timer, \
                    patch.object(sdk, "sleep", side_effect=lambda _: children.escalate(signal.SIGALRM, None)):
                popen.return_value.__enter__.side_effect = register
                kill.side_effect = [None, None, None, ProcessLookupError]
                with self.assertRaises(SystemExit) as stopped:
                    with sdk.budget(self.children, 2, 1, 1) as (env, _):
                        fifo = Path(env["MAKEFLAGS"].split("fifo:")[1])
                        children.run(["test"], env=env)
                self.assertEqual(stopped.exception.code, 128 + sig)
                self.assertTrue(popen.call_args.kwargs["start_new_session"])
                timer.assert_called_once_with(signal.ITIMER_REAL, sdk.grace)
                self.assertEqual(kill.call_args_list, [
                    call(42, signal.SIGTERM), call(42, 0), call(42, signal.SIGKILL), call(42, 0),
                ])
                self.assertFalse(children.active)
                self.assertFalse(fifo.exists())


if __name__ == "__main__":
    unittest.main()
