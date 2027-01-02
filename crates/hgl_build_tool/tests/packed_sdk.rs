//! Process lifetime and log replay in the packed SDK gate (#3791).
//! Only Linux runs the documentation examples.
#![cfg(unix)]

use std::fs;
#[cfg(target_os = "linux")]
use std::io::Write as _;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
#[cfg(target_os = "linux")]
use std::thread::sleep;
#[cfg(target_os = "linux")]
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
use rustix::process::{Pid, Signal, kill_process};

#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;
#[cfg(target_os = "linux")]
#[path = "support/link.rs"]
mod link;

#[cfg(target_os = "linux")]
use link::Link;

fn script(path: &Path, body: &str) {
    executable::publish_executable(
        path,
        format!("#!/bin/sh\nset -eu\n{body}\n").as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
}

fn packed_tool() -> &'static Path {
    hgl_test_paths::path!("CARGO_BIN_EXE_hgl_build_tool")
}

fn gate(root: &Path, jobs: usize, sdk: &str, core: &str, hgl: &str, flags: &str) -> Child {
    gate_with(Stdio::piped(), root, jobs, [sdk, core, hgl], flags)
}

/// TST-15: match the mock documentation report to its actual source site.
fn documentation(root: &Path) -> (String, String) {
    let docs = root.join("spec/hgl_core/hgl");
    fs::create_dir_all(&docs).unwrap();
    let source = docs.join("m.hgl");
    fs::write(&source, "module m\n\ntest example { assert true }\n").unwrap();
    let report = |outcome: &str, reason: Option<&str>| {
        serde_json::json!([{
            "module": "m", "name": "example", "kind": "executable",
            // The gate gives Core by a path that is the same in each run.
            "place": {"file": "hgl_core/hgl/m.hgl", "line": 3, "column": 6},
            "outcome": outcome, "reason": reason, "cause": null
        }])
        .to_string()
    };

    (
        report("passed", None),
        report("failed", Some("broken example")),
    )
}

/// [`gate`] with `input` as the standard input of its scripts, which are
/// those of the SDK, of Core and of `hgl`.
fn gate_with(
    input: Stdio,
    root: &Path,
    jobs: usize,
    [sdk, core, hgl]: [&str; 3],
    flags: &str,
) -> Child {
    let (pass, fail) = documentation(root);
    let debug = root.join("target/debug");
    fs::create_dir_all(&debug).unwrap();
    fs::create_dir(root.join("scripts")).unwrap();
    script(&root.join("scripts/check-hgraph-sdk.sh"), sdk);
    script(&debug.join("hgl_build_tool"), core);
    script(&debug.join("hgl"), hgl);

    Command::new(packed_tool())
        .current_dir(root)
        .env("CMAKE_BUILD_PARALLEL_LEVEL", jobs.to_string())
        .env("HGL_CPP_FLAGS", flags)
        .env_remove("HGL_SDK_OBJECTS")
        .env_remove("HGL_AI_RETRY_PROGRAMS")
        .env_remove("HGL_AI_RETRY_PROGRAM_IDS")
        .env("FIXTURE", root)
        .env("DOC_PASS", pass)
        .env("DOC_FAIL", fail)
        .env("TMPDIR", root)
        .args(["packed-sdk", "gate"])
        .stdin(input)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn wait(mut child: Child) -> Output {
    // wait_with_output closes stdin. Keep the write end here so the
    // fixture's blocking read can only end when the launcher stops it.
    let _writer = child.stdin.take().unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn custom_flags_disable_the_launcher_for_the_whole_gate() {
    let tree = tempfile::tempdir().unwrap();
    let check = r#"test "$HGL_TEST_ROOT" -ef "$FIXTURE"
        test -z "${HGL_PACKED_CXX+x}" && test -z "${HGL_PACKED_OBJECTS+x}""#;
    let child = gate(
        tree.path(),
        1,
        check,
        check,
        r#"printf '%s\n' "$DOC_PASS" > "$6""#,
        "-fsanitize=address",
    );
    let output = wait(child);
    assert!(output.status.success(), "{output:?}");
}

#[cfg(target_os = "linux")]
#[test]
fn one_slot_runs_groups_in_order_and_reports_timing() {
    let tree = tempfile::tempdir().unwrap();
    let child = gate(
        tree.path(),
        1,
        r#"test "$CMAKE_BUILD_PARALLEL_LEVEL" = 1
           test "$HGL_TEST_ROOT" -ef "$FIXTURE"
           test -x "$HGL_PACKED_CXX"
           test -d "$HGL_PACKED_OBJECTS"
           test "$1" = 1
           test "$2" = 1
           docs_work=$(cat "$FIXTURE/docs-work")
           test ! -d "$docs_work"
           printf "runtime-build\nwarning\tworkspace/.ninja_log: missing\nunit\t0\t20\nhit\n" > "$HGL_PACKED_SDK_TIMING/fixture""#,
        r#"test "$CMAKE_BUILD_PARALLEL_LEVEL" = 1
           test "$3" = hgl_core && test -d "$3/hgl"
           echo "$TMPDIR" > "$FIXTURE/core-work""#,
        r#"test "$CMAKE_BUILD_PARALLEL_LEVEL" = 1
           core_work=$(cat "$FIXTURE/core-work")
           test ! -d "$core_work"
           test "$2" = hgl_core/hgl
           echo "$TMPDIR" > "$FIXTURE/docs-work"
           printf '%s\n' "$DOC_PASS" > "$6""#,
        "",
    );
    let output = wait(child);
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(output.status.success(), "{output:?}");
    let job = log
        .lines()
        .find(|line| line.starts_with("SDK job sdk:"))
        .unwrap();
    assert!(job.contains("s wall") && job.contains("s user CPU") && job.contains("s system CPU"));
    assert!(log.contains("Driver runtime library builds: 1"));
    assert!(log.contains("SDK timing: workspace/.ninja_log: missing"));
    let unit = log
        .lines()
        .find(|line| line.starts_with("Generated unit"))
        .unwrap();
    assert_eq!(unit.split_whitespace().nth(2), Some("1"));
    assert!(log.contains("SDK units compiled: 0, restored: 1"));
    assert!(log.contains("SDK units restored from earlier runs: 0, not kept"));
    assert!(log.contains("Step total"));
}

#[cfg(target_os = "linux")]
#[test]
fn docs_wait_for_the_build_left_by_a_dead_core_leader() {
    let tree = tempfile::tempdir().unwrap();
    let child = gate(
        tree.path(),
        1,
        "exit 0",
        r#"echo $$ > "$FIXTURE/leader"
           "$2" build
           exit 1"#,
        r#"if [ "$1" = build ]; then
               echo $$ > "$FIXTURE/worker"
               kill -KILL "$(cat "$FIXTURE/leader")"
               read -r hold
           fi
           worker=$(cat "$FIXTURE/worker")
           if kill -0 "$worker" 2>/dev/null; then
               kill "$worker" || :
               echo 'still running'
           else
               echo 'slot clear'
           fi
           printf '%s\n' "$DOC_PASS" > "$6""#,
        "",
    );
    let output = wait(child);
    let log = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(1));
    assert!(log.contains("slot clear"), "{log}");
    assert!(log.contains("executable m::example"), "{log}");
}

#[cfg(target_os = "linux")]
#[test]
fn cancellation_during_the_sdk_wait_keeps_completed_core_and_doc_results() {
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    let (mut link, input) = Link::new();
    let scripts = [
        "echo SDK started >&0; read -r hold",
        "echo 'stale Core gap' >&2; exit 1",
        r#"printf '%s\n' "$DOC_FAIL" > "$6"
           exit 1"#,
    ];
    let mut child = gate_with(input, root, 1, scripts, "");
    // The SDK blocks on the socket until the launcher stops it.
    assert_eq!(link.line(&mut child), "SDK started");
    kill_process(Pid::from_child(&child), Signal::TERM).unwrap();
    link.ended(&mut child);
    let output = child.wait_with_output().unwrap();
    let log = String::from_utf8_lossy(&output.stdout);
    assert_eq!(output.status.code(), Some(143), "{output:?}");
    assert!(log.contains("stale Core gap"), "{log}");
    assert!(log.contains("executable m::example"), "{log}");
    assert!(log.contains("broken example"), "{log}");
}

#[cfg(target_os = "linux")]
#[test]
fn remaining_batches_select_exact_cases_and_reject_a_missing_case() {
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    let lists = root.join("crates/hgl_cli/tests/hgraph");
    fs::create_dir_all(&lists).unwrap();
    fs::write(
        lists.join("remaining.txt"),
        "documents::example\nfixtures::full\nordinary\n",
    )
    .unwrap();
    let harness = root.join("harness");
    script(
        &harness,
        r#"test "$5" = --exact
           test "$#" = 7
           if [ "$7" = "$EXPECTED" ]; then
               printf 'test %s ... ok\n' "$7"
               echo 'test result: ok. 1 passed; 0 failed;'
           else
               echo 'test result: ok. 0 passed; 0 failed;'
           fi"#,
    );
    let runner =
        hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../scripts/check-hgraph-sdk.sh");
    let run = |mode, expected| {
        Command::new(&runner)
            .current_dir(root)
            .env("EXPECTED", expected)
            .args(["1", "1", mode, "--packed"])
            .arg(&harness)
            .output()
            .unwrap()
    };
    for (mode, expected) in [
        ("--remaining-fixtures", "fixtures::full"),
        ("--remaining-tests", "ordinary"),
        ("--remaining-documents", "documents::example"),
    ] {
        let output = run(mode, expected);
        assert!(output.status.success(), "{output:?}");
    }
    let output = run("--remaining-tests", "missing");
    assert!(!output.status.success(), "{output:?}");
}

/// A stop addressed to the job leader alone must reach the waiting SDK.
#[cfg(target_os = "linux")]
#[test]
fn a_direct_stop_reaches_the_sdk() {
    let tree = tempfile::tempdir().unwrap();
    let (mut link, input) = Link::new();
    let scripts = [
        r#"trap 'echo stopped; exit 0' TERM
           echo "$PPID $$" >&0
           read -r hold"#,
        "exit 0",
        r#"printf '%s\n' "$DOC_PASS" > "$6""#,
    ];
    let mut child = gate_with(input, tree.path(), 1, scripts, "");
    let pids = link.line(&mut child);
    // The gate launches the SDK itself. The installed trap is ready
    // before the script sends its PID, regardless of when the gate waits.
    let gate = child.id().to_string();
    let Some((parent, sdk)) = pids.split_once(' ') else {
        link.give_up(
            &mut child,
            &format!("expected parent and SDK PIDs, got {pids:?}"),
        );
    };
    if parent != gate {
        link.give_up(
            &mut child,
            &format!("expected SDK parent {gate}, got {parent}"),
        );
    }
    let Some(pid) = sdk.parse().ok().and_then(Pid::from_raw) else {
        link.give_up(&mut child, &format!("invalid SDK PID {sdk:?}"));
    };
    if let Err(error) = kill_process(pid, Signal::TERM) {
        link.give_up(&mut child, &format!("cannot stop SDK {sdk}: {error}"));
    }
    link.ended(&mut child);
    let output = child.wait_with_output().unwrap();
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("stopped"),
        "{output:?}"
    );
}

#[test]
fn packed_compile_preserves_signal_status() {
    let status = Command::new(packed_tool())
        .args(["packed-compile", "--", "/bin/sh", "-c", "kill -TERM $$"])
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(143));
}

/// Wait until `child` blocks on a file lock that another process has. Linux
/// lists such a process with `->`: `1: -> FLOCK ADVISORY WRITE PID ...`.
#[cfg(target_os = "linux")]
fn blocks_on_a_lock(child: &mut Child) {
    let pid = child.id().to_string();
    let started = Instant::now();
    loop {
        let locks = fs::read_to_string("/proc/locks").unwrap();
        if locks.lines().any(|line| {
            let mut fields = line.split_whitespace().skip(1);
            fields.next() == Some("->") && fields.nth(3) == Some(pid.as_str())
        }) {
            return;
        }
        let ended = child.try_wait().unwrap();
        assert!(ended.is_none(), "it did not wait for the lock: {ended:?}");
        if started.elapsed() > link::GUARD {
            child.kill().unwrap();
            panic!("it is stuck before the lock: {:?}", child.wait());
        }
        sleep(Duration::from_millis(5));
    }
}

/// Programs that compile through one object store. The compiler is a script
/// that notes each call and copies a header as the object.
struct Programs {
    root: tempfile::TempDir,
}

impl Programs {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("objects")).unwrap();
        script(
            &root.path().join("compiler"),
            r#"
        echo compile >> "$TRACE"
        if [ -n "$HELD" ]; then echo compiling >&0; read -r hold || :; fi
        cp modules/type-row.h unit.o
        echo 'unit.o: modules/mod-demo.cpp modules/mod-demo.h modules/type-row.h' > unit.d
    "#,
        );
        Self { root }
    }

    /// Start the compile of `program`. With `held`, its compiler says on that
    /// socket that it runs, and goes on at the end of its input.
    fn start(
        &self,
        held: Option<Stdio>,
        program: &str,
        header: &str,
        pch: &str,
        timing: &str,
    ) -> Child {
        let root = self.root.path();
        let work = root.join(program);
        let modules = work.join("modules");
        fs::create_dir_all(&modules).unwrap();
        fs::write(modules.join("mod-demo.cpp"), "#include \"mod-demo.h\"\n").unwrap();
        fs::write(modules.join("mod-demo.h"), "#include \"type-row.h\"\n").unwrap();
        fs::write(modules.join("type-row.h"), header).unwrap();
        fs::write(work.join("base.h"), "").unwrap();
        let suffix = if cfg!(target_os = "macos") {
            "pch"
        } else {
            "gch"
        };
        fs::write(work.join(format!("base.h.{suffix}")), pch).unwrap();
        Command::new(packed_tool())
            .current_dir(work)
            .env("TRACE", root.join("trace"))
            .env("HELD", if held.is_some() { "yes" } else { "" })
            .stdin(held.unwrap_or_else(Stdio::null))
            .env("HGL_PACKED_OBJECTS", root.join("objects"))
            .env("HGL_PACKED_SDK_TIMING", timing)
            .env_remove("HGL_CPP_FLAGS")
            .args(["packed-compile", "--"])
            .arg(root.join("compiler"))
            .args([
                "-include",
                "base.h",
                "-MD",
                "-MF",
                "unit.d",
                "-c",
                "modules/mod-demo.cpp",
                "-o",
                "unit.o",
            ])
            .spawn()
            .unwrap()
    }

    fn compile(&self, program: &str, header: &str, pch: &str, timing: &str) {
        let mut child = self.start(None, program, header, pch, timing);
        assert!(child.wait().unwrap().success());
    }

    /// How often the compiler itself ran.
    fn calls(&self) -> usize {
        let trace = fs::read_to_string(self.root.path().join("trace")).unwrap();
        trace.lines().count()
    }

    fn output(&self, program: &str, file: &str) -> Vec<u8> {
        fs::read(self.root.path().join(program).join(file)).unwrap()
    }

    fn assert_same_outputs(&self, one: &str, other: &str) {
        for file in ["unit.o", "unit.d"] {
            assert_eq!(self.output(one, file), self.output(other, file));
        }
    }
}

#[test]
fn programs_share_only_matching_generated_inputs() {
    let programs = Programs::new();
    programs.compile("first", "int x;", "one", "");
    programs.compile("renamed", "int x;", "one", "");
    programs.compile("missing-timing", "int x;", "one", "missing");
    assert_eq!(programs.calls(), 1);
    programs.assert_same_outputs("first", "renamed");
    programs.compile("changed", "long x;", "one", "");
    assert_eq!(programs.calls(), 2);
    assert_eq!(programs.output("changed", "unit.o"), b"long x;");
    programs.compile("other-pch", "long x;", "two", "");
    assert_eq!(programs.calls(), 3);
}

/// The first compile holds the lock of its key until the second is seen to
/// wait for it. Only Linux shows such a wait.
#[cfg(target_os = "linux")]
#[test]
fn concurrent_programs_share_one_compile() {
    let programs = Programs::new();
    let (mut link, input) = Link::new();
    let mut first = programs.start(Some(input), "first", "int x;", "one", "");
    assert_eq!(link.line(&mut first), "compiling");
    let mut second = programs.start(None, "renamed", "int x;", "one", "");
    blocks_on_a_lock(&mut second);
    // The end of its input releases the first.
    drop(link);
    assert!(first.wait().unwrap().success());
    assert!(second.wait().unwrap().success());
    assert_eq!(programs.calls(), 1);
    programs.assert_same_outputs("first", "renamed");
}

/// #4905: both SDK jobs use private caches as packed_objects_match_uncached_builds
/// does. Count cold and warm calls together, never a selective retry.
#[test]
fn survey_spans_private_stores_and_skips_retries() {
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    fs::create_dir(root.join("scripts")).unwrap();
    script(
        &root.join("compiler"),
        r#"echo compiled >> "$HGL_TEST_ROOT/calls"
           echo object > unit.o
           echo 'unit.o: unit.cpp' > unit.d"#,
    );
    script(
        &root.join("scripts/check-hgraph-sdk.sh"),
        r#"cd "$TMPDIR"
           export HGL_PACKED_OBJECTS="$TMPDIR/private"
           mkdir "$HGL_PACKED_OBJECTS"
           echo 'int x;' > unit.cpp
           for build in cold warm; do
               "$HGL_PACKED_CXX" packed-compile -- "$HGL_TEST_ROOT/compiler" -MD -MF unit.d -c unit.cpp -o unit.o
           done"#,
    );
    let mut gate = Command::new(packed_tool());
    gate.current_dir(root)
        .args(["packed-sdk", "gate-sdk"])
        .env("CMAKE_BUILD_PARALLEL_LEVEL", "1")
        .env("HGL_AI_RETRY_PROGRAMS", "1")
        .env_remove("HGL_AI_RETRY_PROGRAM_IDS")
        .env_remove("HGL_PACKED_PREVIOUS_LOG")
        .env_remove("HGL_CPP_FLAGS")
        .env_remove("HGL_SDK_OBJECTS")
        .env("HGL_PACKED_OBJECT_SURVEY", root.join("unused"));
    let first = gate.output().unwrap();
    assert!(first.status.success(), "{first:?}");
    let log = String::from_utf8_lossy(&first.stdout);
    assert!(
        log.contains("SDK objects v2 requests=4 distinct=1 bypass=0"),
        "{log}"
    );
    assert_eq!(
        fs::read_to_string(root.join("calls"))
            .unwrap()
            .lines()
            .count(),
        2
    );

    let retry = gate
        .env("HGL_AI_RETRY_PROGRAM_IDS", r#"["sdk:gate-rest"]"#)
        .output()
        .unwrap();
    assert!(retry.status.success(), "{retry:?}");
    let log = String::from_utf8_lossy(&retry.stdout);
    assert!(log.contains("hgl-test-programs-complete 1"), "{log}");
    assert!(
        !log.contains("SDK objects v2") && !log.contains("SDK object v2"),
        "{log}"
    );
}

/// Steps in folders of their own that the tester offers one directory. The
/// compiler is a script that answers as GCC does where the key asks it.
#[cfg(target_os = "linux")]
struct Steps {
    root: tempfile::TempDir,
}

/// A new folder in the first of `places` whose path the reuse takes. It leaves
/// out one with a space or another character that Make escapes.
#[cfg(target_os = "linux")]
fn plain_folder(places: &[&Path]) -> Option<tempfile::TempDir> {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"/._+-".contains(&byte);
    places
        .iter()
        .filter(|place| place.to_str().is_some_and(|path| path.bytes().all(plain)))
        .find_map(|place| tempfile::tempdir_in(place).ok())
}

/// #5860: `TMPDIR` may have a space in it.
#[cfg(target_os = "linux")]
#[test]
fn the_reuse_is_not_tested_in_a_folder_that_it_leaves_out() {
    let root = tempfile::tempdir().unwrap();
    let spaced = root.path().join("with space");
    fs::create_dir(&spaced).unwrap();
    assert!(plain_folder(&[&spaced]).is_none());
}

#[cfg(target_os = "linux")]
impl Steps {
    /// The steps of the test `case`. `None` where no folder for temporary files
    /// has a path that the reuse takes: the test is then left out by its name.
    fn new(case: &str) -> Option<Self> {
        let given = std::env::temp_dir();
        let places = [given.as_path(), Path::new("/tmp"), Path::new("/var/tmp")];
        let Some(root) = plain_folder(&places) else {
            // Not by `eprintln!`, which a test that passes does not show.
            let why = "no folder for temporary files has a plain path";
            let mut shown = std::io::stderr();
            writeln!(shown, "left out: {case}: {why}: {places:?}").unwrap();
            return None;
        };
        let path = root.path();
        fs::create_dir(path.join("offered")).unwrap();
        fs::create_dir(path.join("system")).unwrap();
        fs::write(path.join("system/vector"), "vector").unwrap();
        script(&path.join("cc1plus"), "exit 0");
        script(
            &path.join("compiler"),
            r#"here=$(dirname "$0")
               for last in "$@"; do
                   case $last in
                       -print-prog-name=*) echo "$here/cc1plus"; exit 0 ;;
                       -I*) include=${last#-I} ;;
                       -E) list=yes ;;
                       -fpch-deps) pch=yes ;;
                   esac
               done
               if [ "${list-}" ]; then
                   printf '%s\n' '#include "..." search starts here:' \
                       '#include <...> search starts here:' \
                       " $include" " $here/system" 'End of search list.' >&2
                   exit 0
               fi
               echo compiled >> "$CALLS"
               cat unit.cpp "$include/sdk.h" > unit.o
               if [ "${NAMES_STEP-}" ]; then echo "$include/sdk.h" >> unit.o; fi
               beside=
               if [ "${BESIDE-}" ]; then
                   cat "$include/../config.h" >> unit.o
                   if [ "$BESIDE" = include ] || [ "${pch-}" ]; then
                       beside=" $include/../config.h"
                   fi
               fi
               if [ "${OPTIONAL-}" ]; then
                   if [ -f "$include/../config.h" ]; then
                       cat "$include/../config.h" >> unit.o
                       beside=" $include/../config.h"
                   else
                       echo one >> unit.o
                   fi
               fi
               echo "unit.o: unit.cpp $include/sdk.h$beside" > unit.d"#,
        );
        Some(Self { root })
    }

    /// Run the gate of a new step that compiles one unit with `flag`. Gives
    /// how often the compiler ran, and the step's log.
    fn run(&self, name: &str, unit: &str, header: &str, flag: &str, set: &[(&str, &str)]) -> Ran {
        let path = self.root.path();
        let step = path.join(name);
        let tree = step.join("tree-of-it");
        fs::create_dir_all(tree.join("scripts")).unwrap();
        fs::create_dir_all(step.join("sdk/include")).unwrap();
        fs::write(step.join("sdk/include/sdk.h"), header).unwrap();
        fs::write(tree.join("unit.cpp"), unit).unwrap();
        script(
            &tree.join("scripts/check-hgraph-sdk.sh"),
            r#""$HGL_PACKED_CXX" packed-compile -- "$COMPILER" "$FLAG" "-I$HGL_HGRAPH_SDK/include" -MD -MF unit.d -c unit.cpp -o unit.o"#,
        );
        let output = Command::new(packed_tool())
            .current_dir(&tree)
            .args(["packed-sdk", "gate-sdk"])
            .env("CMAKE_BUILD_PARALLEL_LEVEL", "1")
            .env_remove("HGL_AI_RETRY_PROGRAMS")
            .env_remove("HGL_AI_RETRY_PROGRAM_IDS")
            .env_remove("HGL_PACKED_PREVIOUS_LOG")
            .env_remove("HGL_CPP_FLAGS")
            .env_remove("HGL_SDK_OBJECTS")
            .env("TMPDIR", path)
            .env("HGL_SDK_KEPT_OBJECTS", path.join("offered"))
            .env("HGL_NATIVE_CACHE", step.join("native-cache"))
            .env("HGL_HGRAPH_SDK", step.join("sdk"))
            .env("COMPILER", path.join("compiler"))
            .env("CALLS", step.join("calls"))
            .env("FLAG", flag)
            .envs(set.iter().copied())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let calls = fs::read_to_string(step.join("calls")).unwrap_or_default();
        Ran {
            calls: calls.lines().count(),
            log: String::from_utf8(output.stdout).unwrap(),
            object: fs::read_to_string(tree.join("unit.o")).unwrap(),
            deps: fs::read_to_string(tree.join("unit.d")).unwrap(),
        }
    }

    fn entries(&self) -> Vec<std::path::PathBuf> {
        fs::read_dir(self.root.path().join("offered"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect()
    }
}

#[cfg(target_os = "linux")]
struct Ran {
    calls: usize,
    log: String,
    object: String,
    deps: String,
}

/// #5595: a unit whose inputs are all the same is compiled once for many
/// steps, and one with any other input again.
#[cfg(target_os = "linux")]
#[test]
fn a_later_step_takes_the_objects_of_an_earlier_one() {
    let Some(steps) = Steps::new("a_later_step_takes_the_objects_of_an_earlier_one") else {
        return;
    };
    let first = steps.run("first", "int x;\n", "header\n", "-O0", &[]);
    assert_eq!(first.calls, 1);
    let entries = steps.entries();
    let [entry] = &entries[..] else {
        panic!("{entries:?}");
    };
    // The list of the one object names the entry, and gives its digest.
    let name = entry.file_name().unwrap().to_str().unwrap();
    let list = fs::read(entry.join("list")).unwrap();
    assert_eq!(name, blake3::hash(&list).to_hex().as_str());
    let list = String::from_utf8(list).unwrap();
    let (key, digest) = list.lines().nth(1).unwrap().split_once(' ').unwrap();
    let object = fs::read(entry.join(key)).unwrap();
    assert_eq!(digest, blake3::hash(&object).to_hex().as_str());
    assert_eq!(fs::read_dir(entry).unwrap().count(), 2);
    for line in [
        "SDK objects of earlier runs: 0 entries, 0 bytes received, 0 objects".to_owned(),
        format!(
            "SDK objects for later runs: 1 objects, {} bytes",
            object.len()
        ),
    ] {
        assert!(first.log.contains(&line), "{line}: {}", first.log);
    }

    let second = steps.run("second", "int x;\n", "header\n", "-O0", &[]);
    assert_eq!(second.calls, 0, "{}", second.log);
    assert_eq!(second.object, first.object);
    let header = steps.root.path().join("second/sdk/include/sdk.h");
    assert_eq!(
        second.deps,
        format!("unit.o: unit.cpp {}\n", header.display())
    );
    assert!(
        second
            .log
            .contains("SDK units restored from earlier runs: 1, "),
        "{}",
        second.log
    );

    // It had nothing to compile, so it adds no entry.
    let received = list.len() + object.len();
    for line in [
        format!("SDK objects of earlier runs: 1 entries, {received} bytes received, 1 objects"),
        "SDK objects for later runs: 0 objects, 0 bytes".to_owned(),
    ] {
        assert!(second.log.contains(&line), "{line}: {}", second.log);
    }
    assert_eq!(steps.entries(), entries);

    // Each input by itself: the text, a header of the SDK and a flag.
    assert_eq!(
        steps.run("text", "int y;\n", "header\n", "-O0", &[]).calls,
        1
    );
    assert_eq!(
        steps.run("header", "int x;\n", "other\n", "-O0", &[]).calls,
        1
    );
    assert_eq!(
        steps.run("flag", "int x;\n", "header\n", "-O2", &[]).calls,
        1
    );
    // Then a header of the host, and a program of the compiler.
    let path = steps.root.path();
    fs::write(path.join("system/vector"), "newer").unwrap();
    assert_eq!(
        steps
            .run("system-header", "int x;\n", "header\n", "-O0", &[])
            .calls,
        1
    );
    script(&path.join("cc1plus"), "exit 1");
    assert_eq!(
        steps
            .run("compiler-program", "int x;\n", "header\n", "-O0", &[])
            .calls,
        1
    );
    assert_eq!(steps.entries().len(), 6);
}

/// #5595: what cannot be trusted or moved is compiled, and the step passes.
#[cfg(target_os = "linux")]
#[test]
fn a_step_compiles_what_it_cannot_reuse() {
    let Some(steps) = Steps::new("a_step_compiles_what_it_cannot_reuse") else {
        return;
    };
    let run =
        |name: &str, set: &[(&str, &str)]| steps.run(name, "int x;\n", "header\n", "-O0", set);
    // The object would show the path of another step.
    let named = run("names-step", &[("NAMES_STEP", "yes")]);
    assert_eq!((named.calls, steps.entries().len()), (1, 0));
    assert!(
        named.log.contains("not kept for a path of this step: 1"),
        "{}",
        named.log
    );
    // The tester offers no directory, and a stale setting does not count.
    let store = steps.root.path().join("offered");
    let absent = run(
        "absent",
        &[
            ("HGL_SDK_KEPT_OBJECTS", ""),
            ("HGL_PACKED_REUSE", store.to_str().unwrap()),
            ("HGL_PACKED_REUSE_INDEX", "/dev/null"),
        ],
    );
    assert_eq!((absent.calls, steps.entries().len()), (1, 0));
    assert_eq!(run("first", &[]).calls, 1);
    let entry = steps.entries().remove(0);
    let object = fs::read_dir(&entry)
        .unwrap()
        .map(|file| file.unwrap().path())
        .find(|file| !file.ends_with("list"))
        .unwrap();
    fs::write(object, "damaged").unwrap();
    let damaged = run("damaged", &[]);
    assert_eq!(damaged.calls, 1);
    assert!(
        damaged.log.contains("a kept object is damaged"),
        "{}",
        damaged.log
    );
    assert_eq!(damaged.object, "int x;\nheader\n");
    // The object is the same, and so is its list. The damaged entry stays
    // as the tester gave it.
    assert_eq!(steps.entries(), [entry.as_path()]);
    // Nor is an entry read whose list does not fit its name.
    fs::write(entry.join("list"), "damaged").unwrap();
    let list = run("damaged-list", &[]);
    assert_eq!(list.calls, 1);
    assert!(
        list.log.contains("1 entries, ") && list.log.contains("received, 0 objects"),
        "{}",
        list.log
    );
}

/// #5860: a header that a unit reads outside every searched folder is in no
/// key, so its object is not kept. GCC names one that came in by a precompiled
/// header only where it is asked to.
#[cfg(target_os = "linux")]
#[test]
fn a_step_keeps_no_object_that_read_a_file_outside_the_key() {
    for way in ["include", "precompiled"] {
        let Some(steps) = Steps::new("a_step_keeps_no_object_that_read_a_file_outside_the_key")
        else {
            return;
        };
        let run = |name: &str, config: &str| {
            let sdk = steps.root.path().join(name).join("sdk");
            fs::create_dir_all(&sdk).unwrap();
            fs::write(sdk.join("config.h"), config).unwrap();
            steps.run(name, "int x;\n", "header\n", "-O0", &[("BESIDE", way)])
        };
        let first = run("first", "one\n");
        assert_eq!(first.calls, 1, "{way}");
        let second = run("second", "two\n");
        assert_eq!(second.object, "int x;\nheader\ntwo\n", "{way}");
        assert_eq!((second.calls, steps.entries().len()), (1, 0), "{way}");
        assert!(
            second
                .log
                .contains("not kept for a file outside the searched folders: 1"),
            "{way}: {}",
            second.log
        );
    }
}

/// #6047: an absent `__has_include` target leaves no dependency. Adding that
/// header outside every searched folder must not take the old object.
#[cfg(target_os = "linux")]
#[test]
fn a_header_that_becomes_available_is_compiled_again() {
    for (case, header) in [
        (
            "direct",
            "#if __has_include(\"../config.h\")\n#include \"../config.h\"\n#endif\n",
        ),
        (
            "spliced",
            "#if __has_\\\ninclude(\"../config.h\")\n#include \"../config.h\"\n#endif\n",
        ),
        (
            "spaced-splice",
            "#if __has_\\ \ninclude(\"../config.h\")\n#include \"../config.h\"\n#endif\n",
        ),
        (
            "trigraph-splice",
            "#if __has_??/\ninclude(\"../config.h\")\n#include \"../config.h\"\n#endif\n",
        ),
        (
            "pasted",
            "#define HAS_INCLUDE __has_ ## include\n#if HAS_INCLUDE(\"../config.h\")\n#include \"../config.h\"\n#endif\n",
        ),
        (
            "digraph-paste",
            "#define HAS_INCLUDE __has_ %:%: include\n#if HAS_INCLUDE(\"../config.h\")\n#include \"../config.h\"\n#endif\n",
        ),
        (
            "trigraph-paste",
            "#define HAS_INCLUDE __has_ ??= include\n#if HAS_INCLUDE(\"../config.h\")\n#include \"../config.h\"\n#endif\n",
        ),
    ] {
        let Some(steps) = Steps::new(case) else {
            return;
        };
        let run = |name: &str, config: Option<&str>| {
            let sdk = steps.root.path().join(name).join("sdk");
            fs::create_dir_all(&sdk).unwrap();
            if let Some(config) = config {
                fs::write(sdk.join("config.h"), config).unwrap();
            }
            steps.run(name, "int x;\n", header, "-O0", &[("OPTIONAL", "yes")])
        };
        let first = run("first", None);
        assert_eq!(first.calls, 1, "{case}");
        assert_eq!(first.object, format!("int x;\n{header}one\n"), "{case}");
        let second = run("second", Some("two\n"));
        assert_eq!(second.object, format!("int x;\n{header}two\n"), "{case}");
        assert_eq!((second.calls, steps.entries().len()), (1, 0), "{case}");
        assert!(
            first
                .log
                .contains("not kept for an optional header probe: 1"),
            "{case}: {}",
            first.log
        );
    }
}

/// #5860: a link beside the searched folder leads into it, to another header in
/// each step. The folder is the same in both, so the key is too.
#[cfg(target_os = "linux")]
#[test]
fn a_step_keeps_no_object_that_read_a_header_by_an_outside_link() {
    let case = "a_step_keeps_no_object_that_read_a_header_by_an_outside_link";
    let Some(steps) = Steps::new(case) else {
        return;
    };
    let run = |name: &str, target: &str| {
        let sdk = steps.root.path().join(name).join("sdk");
        fs::create_dir_all(sdk.join("include")).unwrap();
        for header in ["one", "two"] {
            fs::write(sdk.join("include").join(header), format!("{header}\n")).unwrap();
        }
        let target = Path::new("include").join(target);
        std::os::unix::fs::symlink(target, sdk.join("config.h")).unwrap();
        let set = [("BESIDE", "include")];
        steps.run(name, "int x;\n", "header\n", "-O0", &set)
    };
    assert_eq!(run("first", "one").object, "int x;\nheader\none\n");
    let second = run("second", "two");
    assert_eq!(second.object, "int x;\nheader\ntwo\n");
    assert_eq!((second.calls, steps.entries().len()), (1, 0));
}

/// #5860: a list of paths cannot hold a folder with a colon in its name.
#[cfg(target_os = "linux")]
#[test]
fn a_cache_with_a_colon_in_its_path_is_left_out() {
    let Some(steps) = Steps::new("a_cache_with_a_colon_in_its_path_is_left_out") else {
        return;
    };
    let cache = steps.root.path().join("native:cache");
    let set = [("HGL_NATIVE_CACHE", cache.to_str().unwrap())];
    let ran = steps.run("colon", "int x;\n", "header\n", "-O0", &set);
    assert_eq!((ran.calls, steps.entries().len()), (1, 0));
    assert!(
        ran.log.contains("SDK objects of earlier runs: not used: "),
        "{}",
        ran.log
    );
}

/// #5145: hold all eight children at a barrier. Each must get a whole
/// share of twelve jobs. TERM must stop every group and leave rest queued.
#[cfg(target_os = "linux")]
#[test]
fn cancellation_drains_core_and_sdk_together() {
    let tree = tempfile::tempdir().unwrap();
    let (mut link, input) = Link::new();
    let hold = r#"echo "$$ $CMAKE_BUILD_PARALLEL_LEVEL" >&0
        read -r hold"#;
    let sdk = format!(
        r#"if [ "$4" = --inventory ]; then
            printf '%s_a\n%s_b\n%s_c\n' "${{3#--}}" "${{3#--}}" "${{3#--}}" > "$5"
            exit 0
        fi
        test "$3" = --gate-runtime
        test "$1" = "$CMAKE_BUILD_PARALLEL_LEVEL"
        {hold}"#
    );
    let mut child = gate_with(input, tree.path(), 12, [&sdk, hold, hold], "");
    let mut grants = Vec::new();
    for _ in 0..8 {
        let line = link.line(&mut child);
        grants.push(line.split_once(' ').unwrap().1.parse::<usize>().unwrap());
    }
    kill_process(Pid::from_child(&child), Signal::TERM).unwrap();
    link.ended(&mut child);
    let output = child.wait_with_output().unwrap();
    assert_eq!(output.status.code(), Some(143), "{output:?}");
    grants.sort_unstable();
    assert_eq!(grants, [1, 1, 1, 1, 2, 2, 2, 2]);
}

/// #5145: use the real list, exact-filter and summary checks with a tiny
/// libtest stand-in. Compare every occurrence, including the Core roots.
#[cfg(target_os = "linux")]
#[test]
fn pooled_inventory_matches_one_slot_even_after_a_failure() {
    let tree = tempfile::tempdir().unwrap();
    let root = tree.path();
    let tests = root.join("target/debug/tests");
    let harness = root.join("crates/hgl_cli/tests/hgraph");
    fs::create_dir_all(&tests).unwrap();
    fs::create_dir_all(&harness).unwrap();
    fs::create_dir(root.join("scripts")).unwrap();
    let (pass, _) = documentation(root);
    executable::publish_executable(
        &root.join("scripts/check-hgraph-sdk.sh"),
        include_bytes!("../../../scripts/check-hgraph-sdk.sh").as_slice(),
        fs::Permissions::from_mode(0o755),
    );
    // #5109: the plain gate includes the optimisation matrix that clears
    // sanitizer flags. Only sanitized full runs omit it.
    let matrix = "build_reuse::native_optimisation_levels_preserve_results_and_reuse";
    let names = (1..=26)
        .map(|n| format!("case{n}"))
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    fs::write(harness.join("gate.txt"), format!("{matrix}\n{names}")).unwrap();
    fs::write(harness.join("integration.txt"), "live1\nlive2\n").unwrap();
    fs::write(harness.join("runtime.txt"), "case1\ncase2\n").unwrap();
    script(
        &tests.join("hgl_cli-test-hgraph"),
        r#"
        if [ "$1" = --list ]; then
            if [ "$FAIL" = list ]; then exit 42; fi
            sed 's/$/: test/' tests/hgraph/gate.txt tests/hgraph/integration.txt
            # #5142: libtest lists the separate release runtime case too.
            echo 'build_reuse::native_build_ignores_inherited_header_search_paths: test'
            exit 0
        fi
        while [ "$#" -gt 0 ] && [ "$1" != -- ]; do shift; done
        if [ "$#" -gt 0 ]; then shift; else set -- $(cat tests/hgraph/gate.txt tests/hgraph/integration.txt); fi
        code=0
        for name do
            case "$name" in
                live*)
                    test "$CMAKE_BUILD_PARALLEL_LEVEL" = "$STEP_JOBS"
                    mkdir live-running
                    echo "ran $name"
                    rmdir live-running ;;
                *) echo "ran $name" ;;
            esac
            echo "test $name ... ok"
            if [ "$name" = "$FAIL" ]; then code=1; fi
        done
        echo "test result: ok. $# passed; 0 failed;"
        exit "$code""#,
    );
    script(
        &root.join("target/debug/hgl_build_tool"),
        r#"echo "ran $5""#,
    );
    script(
        &root.join("target/debug/hgl"),
        r#"echo 'ran docs'
        printf '%s\n' "$DOC_PASS" > "$6""#,
    );
    for (suite, flags, count) in [
        ("gate", "", 32),
        ("full-parallel", "", 32),
        ("full", "", 34),
        ("full", "-fsanitize=address", 33),
    ] {
        let run = |jobs: usize, fail: &str| {
            let output = Command::new(packed_tool())
                .current_dir(root)
                .args(["packed-sdk", suite])
                .env("HGL_CPP_FLAGS", flags)
                .env("HGL_AI_RETRY_PROGRAMS", "1")
                .env_remove("HGL_AI_RETRY_PROGRAM_IDS")
                .env("CMAKE_BUILD_PARALLEL_LEVEL", jobs.to_string())
                .env("FAIL", fail)
                .env("DOC_PASS", &pass)
                .env("STEP_JOBS", jobs.to_string())
                .output()
                .unwrap();
            assert_eq!(output.status.success(), fail.is_empty(), "{output:?}");
            let log = String::from_utf8(output.stdout).unwrap();
            let mut inventory: Vec<_> = log
                .lines()
                .filter(|line| line.starts_with("ran ") || line.starts_with("hgl-test-program"))
                .map(str::to_owned)
                .collect();
            inventory.sort();
            assert_eq!(
                inventory.iter().filter(|s| s.starts_with("ran ")).count(),
                if fail == "list" { 5 } else { count },
                "{log}"
            );
            if fail == "list" {
                assert!(
                    log.contains(r#"hgl-test-program ["sdk:full",false]"#),
                    "{log}"
                );
                assert!(log.contains("hgl-test-programs-complete 6"), "{log}");
            } else {
                assert_eq!(
                    inventory.contains(&format!("ran {matrix}")),
                    flags.is_empty()
                );
                for name in ["live1", "live2"] {
                    assert_eq!(inventory.contains(&format!("ran {name}")), suite == "full");
                }
            }
            inventory
        };
        if suite == "full" {
            assert_eq!(run(1, "list"), run(12, "list"));
        }
        for fail in ["", "case2"] {
            assert_eq!(run(1, fail), run(12, fail));
        }
    }
}
