//! RUN-1, RUN-4. Run entries that take a function, and check the order of
//! failures in application arguments, on hgraph.

use super::{argument, hgl_in, scratch, sdk_named, text, write};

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

/// RUN-1, FN-1, FN-17a: an entry that takes a function runs with a named
/// or an anonymous one, of either kind.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_entry_that_takes_a_function_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("run-entry-function");
    write(
        &root,
        "audit.chosen.hgl",
        "module audit.chosen\n\
         export const fn square(n: i64) -> i64 => n * n\n\
         export fn doubled(x: i64) -> i64 { when { return x + x } }\n\
         export fn paced(g: const fn(i64) -> i64, const n: i64) -> i64 { yield 1us: g(n) }\n\
         export fn composed(g: fn(i64) -> i64, const n: i64) -> i64 => g(paced(square, n))\n",
    );
    let calls = [
        ("named", "paced(square, 3)", "9"),
        ("written", "paced(fn(n) => n + 1, 3)", "4"),
        ("node", "composed(doubled, 3)", "18"),
        ("graph", "composed(fn(x) => doubled(doubled(x)), 3)", "36"),
    ];
    for (name, call, _) in calls {
        write(
            &root,
            &format!("{name}.hgl"),
            &format!(
                "application audit.chosen.{name}\n\
                 use audit.chosen::{{square, doubled, paced, composed}}\n\
                 eval {call}\n"
            ),
        );
    }
    for (name, call, value) in calls {
        let application = format!("audit.chosen.{name}");
        let output = hgl_in(
            &[
                "run",
                &argument(&root),
                "--target",
                "hgraph",
                "--application",
                &application,
            ],
            &[],
            &[],
        );
        let stdout = text(&output.stdout);
        assert_eq!(
            output.status.code(),
            Some(0),
            "{call}: {stdout}{}",
            text(&output.stderr)
        );
        assert!(
            stdout
                .lines()
                .any(|line| line.ends_with(&format!(" {value}"))),
            "{call}: {stdout}"
        );
    }
}
