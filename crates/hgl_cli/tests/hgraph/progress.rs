//! The progress of a build and a test run on the SDK, off a terminal
//! (hgl-compiler#1941): a line for each phase, with its time, and the
//! summary. `tests/progress.rs` has the front end's phases and `--quiet`.

use super::{CALC, argument, common::PROGRESS, hgl_in, scratch, sdk_named, text, write};

/// The lines of `stderr` that are progress, each with its time taken
/// off, without those printed while a phase goes on, and without the
/// runtime library's, which waits for any other test making it.
fn phases(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter(|line| line.starts_with("hgl: ") && !line.contains("... "))
        .filter(|line| !line.starts_with("hgl: preparing the runtime library"))
        .map(|line| match line.rsplit_once(" (") {
            Some((head, _)) if line.ends_with(')') => head.to_string(),
            _ => line.split("; ").next().unwrap_or(line).to_string(),
        })
        .collect()
}

/// The number of a line's `k of N`, where both are the same; panics
/// where they are not.
fn all_of(line: &str, prefix: &str, noun: &str) -> usize {
    let counts = line
        .strip_prefix(prefix)
        .unwrap_or_else(|| panic!("{line} starts with {prefix}"));
    let (done, total) = counts.split_once(" of ").expect("k of N");
    let total = total.split(' ').next().unwrap();
    assert_eq!(done, total, "{line}");
    assert!(line.contains(noun), "{line}");
    total.parse().unwrap()
}

/// A fresh build says it read, checked, lowered and generated the
/// program, compiled every unit it generated and linked the test
/// executable; a second build reuses the first and compiles nothing.
/// A test run says how many cases it ran.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_build_shows_its_phases_off_a_terminal() {
    if !sdk_named() {
        return;
    }
    let root = scratch("progress");
    let file = write(&root, "src/calc.hgl", CALC);
    let kept = argument(&root.join("build"));
    let build = ["build", &file, "--tests", "--out", &kept];
    let plain = [(PROGRESS, "plain")];
    // A status form of the caller's own turns the counts off.
    let unset = [STATUS];
    let built = hgl_in(&build, &plain, &unset);
    let stderr = text(&built.stderr);
    assert_eq!(built.status.code(), Some(0), "{stderr}");
    let lines = phases(&stderr);
    let [
        reading,
        checking,
        lowering,
        generating,
        compiling,
        linking,
        done,
    ] = lines.as_slice()
    else {
        panic!("six phase lines and the summary: {stderr}");
    };
    assert_eq!(reading, "hgl: reading: 1 file, 1 module");
    assert_eq!(checking, "hgl: checking");
    assert_eq!(lowering, "hgl: lowering");
    let units = generating
        .strip_prefix("hgl: generating: ")
        .and_then(|units| units.strip_suffix(" units"))
        .and_then(|units| units.parse::<usize>().ok())
        .unwrap_or_else(|| panic!("{generating}"));
    assert_eq!(all_of(compiling, "hgl: compiling: ", "units"), units);
    assert_eq!(all_of(linking, "hgl: linking: ", "executable"), 1);
    assert_eq!(
        done,
        &format!("hgl: done: 1 file, 1 module, 0 diagnostics, {units} units compiled, 0 reused")
    );

    let again = hgl_in(&build, &plain, &unset);
    assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
    let stderr = text(&again.stderr);
    assert_eq!(
        text(&again.stdout),
        text(&built.stdout).replace("built", "reused")
    );
    assert_eq!(
        phases(&stderr),
        [
            "hgl: reading: 1 file",
            "hgl: done: 1 file, 0 diagnostics, the build reused from the cache",
        ],
        "{stderr}"
    );

    let tested = hgl_in(
        &["test", &file, "--target", "hgraph", "--keep", &kept],
        &plain,
        &unset,
    );
    let stderr = text(&tested.stderr);
    // One of the two cases fails.
    assert_eq!(tested.status.code(), Some(1), "{stderr}");
    let lines = phases(&stderr);
    assert!(
        lines.contains(&"hgl: testing: 2 of 2 cases".to_string()),
        "{stderr}"
    );
    let quiet = hgl_in(
        &[
            "test", &file, "--target", "hgraph", "--keep", &kept, "--quiet",
        ],
        &plain,
        &unset,
    );
    assert_eq!(quiet.status.code(), Some(1), "{}", text(&quiet.stderr));
    assert_eq!(text(&quiet.stdout), text(&tested.stdout));
    assert!(
        !text(&quiet.stderr).contains("hgl: "),
        "{}",
        text(&quiet.stderr)
    );
}

/// The variable that gives Ninja the form of its status line.
const STATUS: &str = "NINJA_STATUS";

/// Where the caller gives Ninja a status form of its own, the build keeps
/// it: compiling and linking are then one phase that counts nothing, and
/// the summary counts no units.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_status_form_of_the_callers_own_is_kept_and_counts_nothing() {
    if !sdk_named() {
        return;
    }
    let root = scratch("progress-status");
    let file = write(&root, "src/calc.hgl", CALC);
    let kept = argument(&root.join("build"));
    let built = hgl_in(
        &["build", &file, "--tests", "--out", &kept],
        &[(PROGRESS, "plain"), (STATUS, "[%f/%t] ")],
        &[],
    );
    let stderr = text(&built.stderr);
    assert_eq!(built.status.code(), Some(0), "{stderr}");
    let lines = phases(&stderr);
    let [_, _, _, _, compiling, done] = lines.as_slice() else {
        panic!("five phase lines and the summary: {stderr}");
    };
    assert_eq!(compiling, "hgl: compiling", "{stderr}");
    assert_eq!(
        done, "hgl: done: 1 file, 1 module, 0 diagnostics",
        "{stderr}"
    );
}

/// `text` with each debug session directory's random name written
/// `session-*`: `hgl run --debug-build` makes a fresh one each time.
fn sessionless(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("session-") {
        out.push_str(&rest[..at + "session-".len()]);
        rest = &rest[at + "session-".len()..];
        let name = rest
            .find(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .unwrap_or(rest.len());
        out.push('*');
        rest = &rest[name..];
    }
    out + rest
}

/// The events on `stderr` of a command whose own output is JSON: each
/// line is an event or an `hgl:` message, and the last event is the
/// summary, which is returned.
fn summary_of(stderr: &str) -> serde_json::Value {
    let mut summary = None;
    for line in stderr.lines() {
        if line.starts_with("hgl: ") {
            continue;
        }
        let event: serde_json::Value =
            serde_json::from_str(line).unwrap_or_else(|_| panic!("not an event: {line}\n{stderr}"));
        assert_eq!(event["version"], 1, "{line}");
        if event["event"] == "summary" {
            summary = Some(event);
        }
    }
    summary.unwrap_or_else(|| panic!("no summary: {stderr}"))
}

/// Where the command writes JSON to standard output, progress in its
/// default form is JSON events on standard error, and the document is
/// the one a `--quiet` run writes in the same cache state: a build's
/// description, a test debug plan, and a run's debug launch, whose
/// session directory is new each time.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn json_documents_are_those_of_a_quiet_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("progress-json");
    let file = write(&root, "src/calc.hgl", CALC);
    let auto = [(PROGRESS, "auto")];
    let unset = ["LD_LIBRARY_PATH"];
    // Each first run builds; the two after it reuse that build.
    let reused = |arguments: &[&str]| {
        let quiet: Vec<&str> = arguments.iter().copied().chain(["--quiet"]).collect();
        let built = hgl_in(&quiet, &auto, &unset);
        assert!(built.status.success(), "{}", text(&built.stderr));
        let shown = hgl_in(arguments, &auto, &unset);
        let again = hgl_in(&quiet, &auto, &unset);
        assert_eq!(again.status.code(), Some(0), "{}", text(&again.stderr));
        assert!(shown.status.success(), "{}", text(&shown.stderr));
        assert_eq!(text(&shown.stdout), text(&again.stdout));
        // A quiet run writes no event.
        assert!(
            !text(&again.stderr)
                .lines()
                .any(|line| line.starts_with('{')),
            "{}",
            text(&again.stderr)
        );
        summary_of(&text(&shown.stderr))
    };

    let out = argument(&root.join("build"));
    let summary = reused(&["build", &file, "--format", "json", "--out", &out]);
    assert_eq!(summary["buildReused"], true, "{summary}");

    let plans = argument(&root.join("plans"));
    let test = ["test", &file, "--target", "hgraph", "--debug-build", &plans];
    let summary = reused(&test);
    assert_eq!(summary["buildReused"], true, "{summary}");

    let application = scratch("progress-json-run");
    write(&application, "ticks.hgl", super::TICKS);
    write(&application, "backtest.hgl", super::BACKTEST);
    let sessions = argument(&application.join("sessions"));
    let run = ["run", &argument(&application), "--debug-build", &sessions];
    let quiet = hgl_in(&[&run[..], &["--quiet"]].concat(), &auto, &unset);
    assert_eq!(quiet.status.code(), Some(0), "{}", text(&quiet.stderr));
    let shown = hgl_in(&run, &auto, &unset);
    assert!(shown.status.success(), "{}", text(&shown.stderr));
    assert_eq!(
        sessionless(&text(&shown.stdout)),
        sessionless(&text(&quiet.stdout))
    );
    let summary = summary_of(&text(&shown.stderr));
    assert_eq!(summary["files"], 2, "{summary}");
}

/// A child can leave a partial stderr line before the running phase ends.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn child_output_leaves_the_running_end_on_its_own_json_line() {
    use std::fs;
    use std::os::unix::fs::PermissionsExt as _;

    if !sdk_named() {
        return;
    }
    let root = scratch("progress-child-line");
    write(&root, "src/ticks.hgl", super::TICKS);
    write(&root, "src/backtest.hgl", super::BACKTEST);
    let workspace = root.join("build");
    let child = root.join("child");
    super::executable::publish_executable(
        &child,
        r#"#!/bin/sh
printf '%s' tail >&2
if [ "$HGL_TEST_TAIL_LF" = 1 ]; then printf '\n' >&2; fi
printf 'start\nstopped none\n' > "$1"
"#
        .as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
    let mut command = super::hgl_with_ninja_wrapper(
        &root,
        r#"#!/bin/sh
"$HGL_TEST_REAL_NINJA" "$@" || exit "$?"
if [ "$1" = -C ] && [ "$2" = "$HGL_TEST_BUILD" ] && [ "$3" = -k ]; then
    cp -p "$HGL_TEST_CHILD" "$2/run/fixture" &&
        mv "$2/run/fixture" "$2/run/app-demo-ticks-backtest"
fi
"#,
    );
    command
        .args(["run", "--progress", "json", "--keep"])
        .arg(&workspace)
        .arg(root.join("src"))
        .env("HGL_TEST_BUILD", &workspace)
        .env("HGL_TEST_CHILD", &child);
    for newline in ["0", "1"] {
        let output = command.env("HGL_TEST_TAIL_LF", newline).output().unwrap();
        let stderr = text(&output.stderr);
        assert!(output.status.success(), "{stderr}");
        let mut lines = stderr.lines();
        assert!(lines.by_ref().any(|line| line == "tail"), "{stderr}");
        let events: Vec<serde_json::Value> = lines
            .filter(|line| line.starts_with('{'))
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
        assert_eq!(
            events
                .iter()
                .filter(|event| event["phase"] == "running" && event["step"] == "end")
                .count(),
            1,
            "{stderr}"
        );
        assert_eq!(events.last().unwrap()["event"], "summary", "{stderr}");
    }
}

#[test]
fn a_session_directory_is_written_the_same_each_time() {
    assert_eq!(
        sessionless(r#"{"executable":"/d/session-Ab12_x/run/app","x":"session-Q9"}"#),
        r#"{"executable":"/d/session-*/run/app","x":"session-*"}"#
    );
}

/// TIME-3, ERR-1, ERR-10: a successful build, run and test report the same
/// source warnings, the analyser's and lowering's, on a cache miss and a cache
/// hit, even with an argument replacement.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn program_warnings_are_reported_on_fresh_and_reused_builds() {
    use super::{BACKTEST, TICKS};

    if !sdk_named() {
        return;
    }
    let root = scratch("cached-warnings");
    let module = format!(
        "{TICKS}\nfn dormant(a: f64) -> f64 {{\n    when modified([]) {{ return a }}\n}}\n\
         fn unread(x: i64) -> i64 {{\n    when {{ return x + 1 }}\n}}\n\
         fn dropping(x: i64) -> i64 {{\n    unread(x)\n    return x\n}}\n"
    );
    let warned = write(&root, "src/ticks.hgl", &module);
    write(&root, "src/backtest.hgl", BACKTEST);
    write(&root, "src/calc.hgl", CALC);
    let sources = argument(&root.join("src"));
    let run_build = argument(&root.join("run"));
    let test_build = argument(&root.join("test"));
    let plain = [(PROGRESS, "plain")];
    let check = |args: &[&str], reuse| {
        let output = hgl_in(args, &plain, &[STATUS]);
        let stderr = text(&output.stderr);
        assert!(output.status.success(), "{args:?}: {stderr}");
        for code in ["node.no_activation", "statement.no_effect"] {
            let warning = format!("warning[{code}]");
            assert_eq!(stderr.matches(&warning).count(), 1, "{code}: {stderr}");
        }
        assert!(stderr.contains(&warned), "{stderr}");
        assert!(stderr.contains("2 diagnostics"), "{stderr}");
        assert_eq!(
            stderr.contains("build reused from the cache"),
            reuse,
            "{stderr}"
        );
    };
    check(
        &[
            "build",
            &sources,
            "--out",
            &run_build,
            "--arg",
            "values=[2]",
        ],
        false,
    );
    check(
        &["run", &sources, "--keep", &run_build, "--arg", "values=[2]"],
        true,
    );
    check(
        &["run", &sources, "--keep", &run_build, "--arg", "values=[3]"],
        false,
    );
    check(
        &["run", &sources, "--keep", &run_build, "--arg", "values=[3]"],
        true,
    );
    for reuse in [false, true] {
        check(
            &[
                "test",
                &sources,
                "--target",
                "hgraph",
                "--keep",
                &test_build,
                "--test",
                "sums",
            ],
            reuse,
        );
    }
}
