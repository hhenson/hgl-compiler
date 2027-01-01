//! Process lifetime and log replay in the packed SDK gate (#3791).
//! Only Linux runs the documentation examples.
#![cfg(unix)]

use std::fs;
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
            "place": {"file": source, "line": 3, "column": 6},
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
           echo "$TMPDIR" > "$FIXTURE/core-work""#,
        r#"test "$CMAKE_BUILD_PARALLEL_LEVEL" = 1
           core_work=$(cat "$FIXTURE/core-work")
           test ! -d "$core_work"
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
