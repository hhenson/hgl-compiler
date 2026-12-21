//! A run's bounds and its entry's failing arguments, in the plan that
//! holds each part and the one that writes them in the call, run through
//! the C++ emitter and native runtime (hgl-compiler#2078).

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// The evals. `one` takes one argument that fails, written in the call;
/// `two` two, each held in order (EXPR-2). Each conflicting or
/// out-of-range configuration is refused before an argument fails
/// (CRUN-2, CRUN-3); with bounds that hold, the argument's failure is the
/// run's (RUN-4).
const TESTS: &str = r#"module audit.run_entry_order

fn one(const a: i64) { when {} }

fn two(const a: i64, const b: i64) { when {} }

test conflicting_bounds_come_before_an_argument_written {
    let zero = 0
    assert raises("run.end_and_length") {
        eval{end: @2026-01-01T00:00:00Z, length: 2us} one(a: 1 // zero)
    }
}

test conflicting_bounds_come_before_arguments_held {
    let zero = 0
    assert raises("run.end_and_length") {
        eval{end: @2026-01-01T00:00:00Z, length: 2us} two(a: 1 // zero, b: 2 // zero)
    }
}

test out_of_range_bounds_come_before_an_argument_written {
    let zero = 0
    assert raises("run.bounds") { eval{end: @2262-04-11T00:00:00Z} one(a: 1 // zero) }
}

test out_of_range_bounds_come_before_arguments_held {
    let zero = 0
    assert raises("run.bounds") { eval{end: forever} two(a: 1 // zero, b: 2 // zero) }
}

test an_argument_fails_the_run_within_its_bounds {
    let zero = 0
    assert raises("numeric.division_by_zero") { eval{length: 2us} one(a: 1 // zero) }
    assert raises("numeric.division_by_zero") {
        eval{length: 2us} two(a: 1 // zero, b: 2 // zero)
    }
}
"#;

/// The module the applications run.
const MODULE: &str = r#"module audit.run_order

export const fn inverse(x: i64) -> i64 => 1 // x
export fn ticks(const a: i64) -> i64 { yield 1us: a }
export fn pair(const a: i64, const b: i64) -> i64 { yield 1us: a + b }
"#;

/// The applications: `one`'s argument written in the call, `two`'s held,
/// and `both`'s held under a configuration with an end and a length.
const APPLICATIONS: [(&str, &str); 3] = [
    (
        "audit.run_order.one",
        "application audit.run_order.one\n\
         use audit.run_order::{inverse, ticks}\n\
         eval ticks(a: inverse(0))\n",
    ),
    (
        "audit.run_order.two",
        "application audit.run_order.two\n\
         use audit.run_order::{inverse, pair}\n\
         eval pair(a: inverse(0), b: inverse(0))\n",
    ),
    (
        "audit.run_order.both",
        "application audit.run_order.both\n\
         use audit.run_order::{inverse, pair}\n\
         inject run_config{end: @2026-01-01T00:00:00Z, length: 2us}\n\
         eval pair(a: inverse(0), b: inverse(0))\n",
    ),
];

/// CRUN-2, CRUN-3: an eval's bounds are checked before its entry's
/// arguments are evaluated, whether the plan holds them or writes them in
/// the call, and with bounds that hold the argument's failure fails it.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_evals_bounds_come_before_its_failing_arguments_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("run-entry-order");
    let file = write(&root, "audit.run_entry_order.hgl", TESTS);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 5 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// RUN-4, CRUN-6: an application's failing entry argument fails its run's
/// construction, held or written in the call; CRUN-2: its run's
/// conflicting configuration is refused before that argument fails.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_applications_failing_arguments_fail_its_construction_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("run-order-applications");
    write(&root, "audit.run_order.hgl", MODULE);
    for (name, source) in APPLICATIONS {
        write(&root, &format!("{name}.hgl"), source);
    }
    for (application, code, construction) in [
        ("audit.run_order.one", "numeric.division_by_zero", true),
        ("audit.run_order.two", "numeric.division_by_zero", true),
        ("audit.run_order.both", "run.end_and_length", false),
    ] {
        let output = hgl_in(
            &[
                "run",
                &argument(&root),
                "--target",
                "hgraph",
                "--application",
                application,
            ],
            &[],
            &[],
        );
        let stderr = text(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{stderr}");
        assert_eq!(text(&output.stdout), "", "{stderr}");
        let last = stderr.lines().last().unwrap_or("");
        assert!(
            last.starts_with(&format!("hgl: {application} failed: {code}: ")),
            "{stderr}"
        );
        assert_eq!(
            last.contains(", construction, at "),
            construction,
            "{stderr}"
        );
    }
}
