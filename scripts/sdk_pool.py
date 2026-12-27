"""Share one step's compile jobs among Cargo or packed SDK cases, or check-core."""
import argparse
from concurrent.futures import FIRST_COMPLETED, ThreadPoolExecutor, wait
from contextlib import contextmanager
import errno
import json
import os
from pathlib import Path
import re
import runpy
import shutil
import signal
import subprocess
import sys
from tempfile import TemporaryDirectory, TemporaryFile
from time import monotonic, sleep

runner = runpy.run_path("scripts/run-test-programs")
crate = Path("crates/hgl_cli")
level = "CMAKE_BUILD_PARALLEL_LEVEL"
# hgl-ai cap --kill-after defaults to ten seconds. Leave the second half
# for reaping and cleanup before the supervisor itself can be killed.
grace = 10 / 2


def wait_case(child):
    """Reap just this harness, including CPU of descendants it waited for."""
    # RUSAGE_CHILDREN would also count other cases finishing concurrently.
    if getattr(os, "wait4", None) is not None:
        try:
            _, status, usage = os.wait4(child.pid, 0)
        except OSError as error:
            if error.errno not in (errno.ENOSYS, errno.ENOTSUP, errno.EPERM):
                raise
        else:
            # Popen's context manager must not reap the same PID again.
            child.returncode = os.waitstatus_to_exitcode(status)
            cpu = usage.ru_utime + usage.ru_stime if usage is not None else None
            return child.returncode, cpu
    return child.wait(), None


class Children:
    """Stop complete process groups, including Cargo, CMake and Ninja."""

    def __init__(self):
        self.active = set()
        self.stopped = 0
        self.stop_signal = signal.SIGTERM

    def stop(self, signum, frame=None):
        if self.stopped:
            return
        self.stopped = 128 + signum
        # A group leader ignoring TERM can still be blocking child.wait().
        signal.setitimer(signal.ITIMER_REAL, grace)
        for pid in self.active.copy():
            self.send(pid, self.stop_signal)

    def escalate(self, signum, frame):
        self.stop_signal = signal.SIGKILL
        for pid in self.active.copy():
            self.send(pid, self.stop_signal)

    @staticmethod
    def send(pid, sig):
        try:
            os.killpg(pid, sig)
            return True
        except ProcessLookupError:
            return False

    def drain(self, pid):
        # wait() reaps only the leader. Give Ninja time to stop its own
        # build groups, keeping this case's slot until its group is gone.
        deadline = monotonic() + grace
        if not self.stopped:
            self.send(pid, signal.SIGTERM)
        tick = 1 / os.sysconf("SC_CLK_TCK")
        while self.send(pid, 0):
            if not self.stopped and monotonic() >= deadline:
                self.send(pid, signal.SIGKILL)
            sleep(tick)

    def run(self, command, *, case=None, **options):
        if self.stopped:
            sys.exit(self.stopped)
        if case is not None:
            start = monotonic()
        with subprocess.Popen(command, start_new_session=True, **options) as child:
            self.active.add(child.pid)
            try:
                if self.stopped:  # signal during launch or registration
                    self.send(child.pid, self.stop_signal)
                if case is None:
                    code = child.wait()
                else:
                    code, cpu = wait_case(child)
                    wall = monotonic() - start
                if code or self.stopped:
                    self.drain(child.pid)
            finally:
                self.active.remove(child.pid)
        if case is not None:
            # A cancelled pool may never collect this future. Write one
            # bounded line here, separate from libtest's result lines.
            name = ascii(case)[1:-1][:256]
            used = "unavailable" if cpu is None else f"{cpu:.6f}s"
            line = f"SDK timing {name} wall={wall:.6f}s cpu={used}\n"
            sys.stdout.buffer.write(line.encode())
            sys.stdout.buffer.flush()
        if self.stopped:
            sys.exit(self.stopped)
        return runner["status"](code)

    def output(self, command, **options):
        with TemporaryFile() as log:
            code = self.run(command, stdout=log, **options)
            log.seek(0)
            output = log.read()
        if code:
            sys.stderr.buffer.write(output)
            sys.exit(code)
        return output.decode()


def supports_fifo(children, env, path):
    # The CLI searches PATH. The CMake tests prefer the dependency prefix.
    if env.get("CMAKE_GENERATOR", "Ninja") not in ("Ninja", "Ninja Multi-Config"):
        return False
    # Ninja splits MAKEFLAGS at spaces and tabs without shell quoting.
    if any(c.isspace() for c in str(path)):
        return False
    ninja = shutil.which("ninja", path=env.get("PATH"))
    if not ninja:
        return False
    tools = {Path(ninja)}
    if env.get("HGL_HGRAPH_DEPS"):
        own = Path(env["HGL_HGRAPH_DEPS"]) / "bin/ninja"
        if own.exists():
            tools.add(own)
    for tool in tools:
        version = children.output([tool, "--version"], env=env)
        match = re.match(r"(\d+)\.(\d+)", version)
        if not match or tuple(map(int, match.groups())) < (1, 13):
            return False
    return True


@contextmanager
def budget(children, jobs, cases, slots):
    """One implicit job per live case, all other jobs in the shared FIFO."""
    env = os.environ.copy()
    env.pop("MAKEFLAGS", None)
    env.pop(level, None)
    with TemporaryDirectory() as directory:
        path = Path(directory).resolve() / "jobs"
        if not supports_fifo(children, env, path):
            env[level] = str(jobs // cases)
            yield env, None
            return
        os.mkfifo(path, 0o600)
        # Keep both ends open between clients, on Linux and macOS. Only a
        # finishing worker returns its implicit slot. Never replace bytes a
        # killed Ninja may have lost: doing so could oversubscribe the step.
        fd = os.open(path, os.O_RDWR | os.O_NONBLOCK)
        try:
            if os.write(fd, b"+" * (jobs - slots)) != jobs - slots:
                sys.exit("cannot seed SDK jobserver")
            env["MAKEFLAGS"] = f"--jobserver-auth=fifo:{path}"
            yield env, fd
        finally:
            os.close(fd)


def build(children, options):
    cargo = ["cargo", "test", "--locked", "-p", "hgl_cli", "--test", "hgraph", "--no-run"]
    parser = argparse.ArgumentParser(add_help=False, allow_abbrev=False)
    parser.add_argument("--message-format", default="")
    args, options = parser.parse_known_args(options)
    show = args.message_format.startswith("json")
    cargo.append("--message-format=" + (args.message_format if show else "json"))
    # Route diagnostics even when compilation failed before producing a test.
    with TemporaryFile(mode="w+", encoding="utf-8") as log:
        code = children.run([*cargo, *options], stdout=log)
        log.seek(0)
        programs, _ = runner["artifacts"](log, show)
    if code:
        sys.exit(code)
    [program] = programs
    print(program.header(), end="", flush=True)
    return Path(program.program).resolve()


def discover(children, options, gate):
    # The pack has already relocated the harness. Both paths check the same
    # ignored inventory and run each selected name exactly once.
    if options[:1] == ["--packed"]:
        if len(options) != 2:
            sys.exit("expected --packed PROGRAM")
        path = Path(options[1]).resolve()
        print(f"     Running tests/hgraph.rs ({path})", flush=True)
    else:
        path = build(children, options)
    listing = children.output([path, "--ignored", "--list", "--format=terse"], cwd=crate)
    names = [line.removesuffix(": test") for line in listing.splitlines() if line.endswith(": test")]
    if gate:
        wanted = (crate / "tests/hgraph/gate.txt").read_text().splitlines()
        missing = sorted(set(wanted) - set(names))
        if missing:
            sys.exit(f"missing SDK tests: {missing}")
        names = wanted
    if not names or len(names) != len(set(names)):
        sys.exit("empty or duplicate SDK test list")
    return path, names


def ordered(names, times):
    # On a cold run start the known long runtime check first.
    long_case = "hgraph_0_9_36::the_runtime_takes_only_the_sdk_of_the_locked_commit"
    return sorted(names, key=lambda name: (-times.get(name, -1), name != long_case, name))


def core_commands():
    """Use the same packed hgl, SDK prefix and native cache as the SDK harness."""
    hgl = Path("target/debug/hgl").resolve()
    core = Path("spec/hgl_core").resolve()
    commands = {"core-cases": [hgl.with_name("hgl_build_tool"), "check-core", hgl, core]}
    if sys.platform == "linux":
        commands["core-doc-examples"] = [hgl, "test", core / "hgl", "--target", "hgraph"]
    return commands


def run_core(children, name, command, env):
    """One implicit Ninja slot per command. Keep its scratch outside the SDK crate."""
    start = monotonic()
    with TemporaryDirectory(prefix=name) as work, TemporaryFile() as log:
        code = children.run(command, case=name, cwd=work, env=dict(env, TMPDIR=work),
                            stdout=log, stderr=subprocess.STDOUT)
        log.seek(0)
        transcript = log.read()
    # Prefix the transcript so "Running the ... pack" cannot change
    # Cargo's harness name for subsequent SDK results. Keep doc cases
    # visible. Only check-core judges the expected gaps in its four suites.
    output = [name.encode() + b" | " + line for line in transcript.splitlines()]
    if name == "core-doc-examples":
        verdicts = {b"passed": b"ok", b"FAILED": b"FAILED", b"not run": b"ignored"}
        row = rb"^(passed|FAILED|not run) +(rejection|executable) +(.+)$"
        for result, kind, case in re.findall(row, transcript, re.MULTILINE):
            output.append(b"test " + kind + b" " + case + b" ... " + verdicts[result])
    verdict = b"FAILED" if code else b"ok"
    output.append(b"test " + name.encode() + b" ... " + verdict)
    return name, code, b"\n".join(output) + b"\n", monotonic() - start


def schedule(children, path, names, slots, env, fd, commands=None):
    """Each case runs at most one native build at once. Reuse its implicit
    slot for the next queued case, then donate it to the remaining builds."""
    def run(name):
        if commands and name in commands:
            return run_core(children, name, commands[name], env)
        start = monotonic()
        with TemporaryFile() as log:
            code = children.run([path, "--ignored", "--exact", name, "--test-threads=1",
                                 "--format=pretty", "--color=never"],
                                case=name, cwd=crate, env=env, stdout=log, stderr=subprocess.STDOUT)
            log.seek(0)
            output = log.read()
        # libtest succeeds even when an exact filter matched nothing.
        # A subprocess can print between libtest's name and its "ok".
        if not code:
            if f"test {name} ...".encode() in output and b"test result: ok. 1 passed;" in output:
                output = f"test {name} ... ok\n".encode()
            else:
                output += f"error: SDK test did not run: {name}\n".encode()
                code = 1
        return name, code, output, monotonic() - start

    results = {}
    pending = iter(names)
    with ThreadPoolExecutor(max_workers=slots) as pool:
        active = {pool.submit(run, next(pending)) for _ in range(slots)}
        while active:
            done, active = wait(active, return_when=FIRST_COMPLETED)
            for future in done:
                name, code, output, elapsed = future.result()
                results[name] = (code, elapsed)
                # A killed harness can leave an unterminated line.
                sys.stdout.buffer.write(output if output.endswith(b"\n") else output + b"\n")
                sys.stdout.buffer.flush()
                following = next(pending, None)
                if following is not None:
                    active.add(pool.submit(run, following))
                elif fd is not None:
                    os.write(fd, b"+")
    return results


def main(children, jobs, cases, options):
    # check-core runs its native builds in sequence, with one implicit slot.
    if options[:1] == ["--command"]:
        if cases != 1 or len(options) < 2:
            sys.exit("usage: check-hgraph-sdk.sh JOBS 1 --command PROGRAM [ARGS...]")
        with budget(children, jobs, cases, 1) as (env, _):
            return children.run(options[1:], env=env)

    sanitized = "-fsanitize=" in os.environ.get("HGL_CPP_FLAGS", "")
    gate = not sanitized
    if options[:1] in (["--gate"], ["--full"]):
        gate = options.pop(0) == "--gate"
    commands = {}
    if options[:1] == ["--with-core"]:
        options.pop(0)
        if sanitized or options[:1] != ["--packed"]:
            sys.exit("--with-core requires a plain packed SDK")
        commands = core_commands()
    path, names = discover(children, options, gate)
    target = Path(os.environ.get("CARGO_TARGET_DIR") or "target").resolve()
    mode = "sanitize" if sanitized else "plain"
    # A builder can clean its target between checkouts. Keep its history
    # beside the target as run-test-programs does, and local history inside.
    timings = target / f"sdk-{mode}-times.json"
    if "CARGO_TARGET_DIR" in os.environ and target != Path("target").resolve():
        timings = target.with_name(f"{target.name}.sdk-{mode}-times.json")
    times = runner["read_times"](timings)
    # Start the long Core commands first. Even a one-job grant runs
    # every command and SDK case, donating idle slots as usual.
    names = [*commands, *ordered(names, times)]
    slots = min(len(names), cases)
    print(f"\nrunning {len(names)} tests", flush=True)
    with budget(children, jobs, cases, slots) as (env, fd):
        results = schedule(children, path, names, slots, env, fd, commands)
    if results.keys() != set(names):
        sys.exit("incomplete SDK test run")
    times.update({name: elapsed for name, (code, elapsed) in results.items() if not code})
    try:
        timings.write_text(json.dumps(times, sort_keys=True) + "\n")
    except OSError as error:
        print(f"warning: cannot save SDK timings: {error}", file=sys.stderr)
    failed = [name for name, (code, _) in results.items() if code]
    result = "FAILED" if failed else "ok"
    print(f"\ntest result: {result}. {len(names) - len(failed)} passed; {len(failed)} failed", flush=True)
    return results[failed[0]][0] if failed else 0


if __name__ == "__main__":
    parser = argparse.ArgumentParser(prog="check-hgraph-sdk.sh")
    parser.add_argument("jobs", type=int)
    parser.add_argument("cases", type=int)
    parser.add_argument("options", nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if not 1 <= args.cases <= args.jobs:
        parser.error("JOBS and CASES must be positive, and CASES must fit within JOBS")
    children = Children()
    signal.signal(signal.SIGALRM, children.escalate)
    signal.signal(signal.SIGINT, children.stop)
    signal.signal(signal.SIGTERM, children.stop)
    try:
        result = main(children, args.jobs, args.cases, args.options)
        sys.exit(children.stopped or result)
    finally:
        if children.active:
            children.stop(signal.SIGTERM)
