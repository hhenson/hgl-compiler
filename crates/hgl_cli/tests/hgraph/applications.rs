//! Checks application admission, configuration and execution through the hgraph CLI.

use std::fs;
#[cfg(unix)]
use std::process::Command;

use super::{BACKTEST, TICKS, argument, hgl_in, scratch, sdk_named, text, write};

/// UNIT-14: an application that sets the run's store before its run,
/// calling a specialization of a named operator requirement (GEN-16).
const STORED: &str = concat!(
    "application demo.ticks.stored\n",
    "\n",
    "use demo.ticks::{bounded}\n",
    "\n",
    "const fn sum<T>(a: T, b: T) -> T requires add_(T, T) -> T => a + b\n",
    "\n",
    "inject global_state\n",
    "put(key: \"limit\", store: global_state, value: sum(1, 1))\n",
    "\n",
    "eval bounded(values: [1, 2, 3, 4])\n",
);

/// FN-9: one whose entry is a graph that sets the store as it is built.
const SEEDED: &str = concat!(
    "application demo.ticks.seeded\n",
    "\n",
    "use demo.ticks::{seeded}\n",
    "\n",
    "eval seeded(limit: 2, values: [1, 2, 3])\n",
);

/// An entry with no result: the run has no output (CRUN-8).
const SILENT: &str = concat!(
    "application demo.ticks.silent\n",
    "\n",
    "use demo.ticks::{quiet}\n",
    "\n",
    "eval quiet(values: [1, 2])\n",
);

/// An application whose run fails.
const BROKEN: &str = concat!(
    "application demo.ticks.broken\n",
    "\n",
    "use demo.ticks::{failing}\n",
    "\n",
    "eval failing()\n",
);

/// CRUN-2: a simulation from a start of its own, for a length: its end
/// is exclusive.
const LATER: &str = concat!(
    "application demo.ticks.later\n",
    "\n",
    "use demo.ticks::{doubled}\n",
    "\n",
    "inject run_config{start: @2026-01-02T00:00:00Z, length: 3s}\n",
    "eval doubled(values: [1, 2, 3, 4])\n",
);

/// CRUN-2: a configuration with both an `end` and a `length`, refused
/// before the run's graph is built.
const BOTH: &str = concat!(
    "application demo.ticks.both\n",
    "\n",
    "use demo.ticks::{doubled}\n",
    "\n",
    "inject run_config{end: @2026-01-02T00:00:00Z, length: 3s}\n",
    "eval doubled(values: [1])\n",
);

/// RUN-6: an application gives its run's configuration defaults, and its
/// store reads the configuration as it is supplied: "a start left out is
/// null there".
const STARTED: &str = concat!(
    "application demo.ticks.started\n",
    "\n",
    "use demo.ticks::{started}\n",
    "\n",
    "inject run_config{length: 3s}\n",
    "inject global_state\n",
    "put(global_state, \"started\", run_config.start != null)\n",
    "\n",
    "eval started(values: [1, 2])\n",
);

/// RUN-3: `run`, in real time, here for a fifth of a second: it ends at
/// its end, with nothing asked of it.
const LIVE: &str = concat!(
    "application demo.ticks.live\n",
    "\n",
    "use demo.ticks::{counted}\n",
    "\n",
    "inject run_config{length: 220ms}\n",
    "run counted(every: 50ms)\n",
);

/// RUN-3 (`run`, in real time) and CRUN-2: with no end, until its host stops
/// it. Only
/// the Unix-only interrupt test uses it.
#[cfg(unix)]
const ENDLESS: &str = concat!(
    "application demo.ticks.endless\n",
    "\n",
    "use demo.ticks::{counted}\n",
    "\n",
    "run counted(every: 20ms)\n",
);

/// `hgl run --target hgraph` says what an application needs that the
/// target does not write, and runs nothing: here a handler selecting on
/// its own window result (TIME-7).
#[test]
fn run_says_what_an_application_lacks() {
    let root = scratch("run");
    let file = write(
        &root,
        "app.hgl",
        concat!(
            "application demo.app\n",
            "fn cleared(reading: i64) -> rolling_window<i64, 2> {\n",
            "    inject out\n",
            "    when valid(out, reading) { return reading }\n",
            "}\n",
            "fn counted(readings: rolling_window<i64, 2>) -> i64 {\n",
            "    when { return delta_value(readings) }\n",
            "}\n",
            "fn later() -> i64 {\n",
            "    return counted(readings: cleared(reading: 1))\n",
            "}\n",
            "eval later()\n",
        ),
    );
    let output = hgl_in(&["run", &argument(&root), "--target", "hgraph"], &[], &[]);
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(
        text(&output.stdout),
        "not run: the hgraph target does not write all that demo.app needs yet\n"
    );
    assert_eq!(
        text(&output.stderr),
        format!(
            "{file}:4:5: the hgraph target does not write a handler that selects on a node's own window result yet\n"
        )
    );
}

/// With no SDK named, `hgl run --target hgraph` of an application the
/// target writes says so, and runs nothing: status 2.
#[cfg(feature = "nightly")]
#[test]
fn run_with_no_sdk_named_says_so() {
    let root = scratch("run_no_sdk");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "backtest.hgl", BACKTEST);
    let output = hgl_in(
        &["run", &argument(&root), "--target", "hgraph"],
        &[],
        &["HGL_HGRAPH_SDK", "HGL_HGRAPH_DEPS"],
    );
    assert_eq!(output.status.code(), Some(2));
    assert_eq!(text(&output.stdout), "");
    assert_eq!(
        text(&output.stderr),
        "hgl: demo.ticks.backtest was not run: HGL_HGRAPH_SDK is not set and the executable has no bundled \
         `../libexec/hgraph-sdk`: set it to the install prefix of hgraph's C++ SDK, the directory that holds `lib/cmake/hgraph`\n"
    );
}

/// SDOC-1 and SDOC-9: an application header's example is a runnable test.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_header_example_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-header-example");
    let file = write(
        &root,
        "app.hgl",
        concat!(
            "/** Runs once.\n\nExamples:\n    ~~~hgl\n    assert one() == 1\n    ~~~\n*/\n",
            "application demo.app\n",
            "const fn one() -> i64 => 1\n",
            "fn started() -> i64 => one()\n",
            "eval started()\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.contains("passed   executable  demo.app::[module]#example-1"),
        "{stdout}"
    );
}

/// SDOC-6: an invalid documentation example cannot affect a production run,
/// including the second parse that applies its argument override.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn running_an_application_ignores_documentation_examples() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application-with-documentation-example");
    // A type error, and a parser error: a helper after the statements.
    let example = "/** Example.\n\nExamples:\n    ```hgl\n    assert 1\n    const fn late() -> bool => true\n    ```\n*/\n";
    let app = format!(
        "application demo.app\n\n{example}fn echo(const value: i64) -> i64 {{\n    yield 1s: value\n}}\n\neval echo(value: 2)\n"
    );
    let file = write(&root, "app.hgl", &app);
    let run = || {
        hgl_in(
            &["run", &file, "--target", "hgraph", "--arg", "value=3"],
            &[],
            &[],
        )
    };
    let with_example = run();
    assert!(
        with_example.status.success(),
        "{}",
        text(&with_example.stderr)
    );
    assert!(text(&with_example.stdout).contains("  3\n"));
    write(
        &root,
        "app.hgl",
        &app.replace(example, &"\n".repeat(example.lines().count())),
    );
    let without_example = run();
    assert!(
        without_example.status.success(),
        "{}",
        text(&without_example.stderr)
    );
    assert_eq!(with_example.stdout, without_example.stdout);
}

/// RUN-6, UNIT-14: an entry receives the supplied configuration's start;
/// an omitted start is still null when the argument is evaluated.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_entry_reads_the_run_configuration() {
    if !sdk_named() {
        return;
    }
    let root = scratch("entry_run_config");
    let app = write(
        &root,
        "demo.entry_config.hgl",
        concat!(
            "application demo.entry_config\n",
            "fn chosen(const supplied: datetime?) -> bool {\n",
            "    yield 0s: supplied == null\n",
            "}\n",
            "inject run_config\n",
            "eval chosen(supplied: run_config.start)\n",
        ),
    );
    let omitted = hgl_in(&["run", &app, "--target", "hgraph"], &[], &[]);
    assert_eq!(omitted.status.code(), Some(0), "{}", text(&omitted.stderr));
    assert_eq!(
        text(&omitted.stdout),
        "1970-01-01T00:00:00.000001Z  true\nran demo.entry_config on hgraph: 1 publication\n"
    );
    let supplied = hgl_in(
        &[
            "run",
            &app,
            "--target",
            "hgraph",
            "--config",
            "start=@2026-01-02T00:00:00Z",
        ],
        &[],
        &[],
    );
    assert_eq!(
        supplied.status.code(),
        Some(0),
        "{}",
        text(&supplied.stderr)
    );
    assert_eq!(
        text(&supplied.stdout),
        "2026-01-02T00:00:00Z  false\nran demo.entry_config on hgraph: 1 publication\n"
    );
}

/// CTRL-6: "An unmatched selector uses default or fails." A `switch`
/// over a connection with no `default` fails in the cycle its selector
/// has a value no case has, with `switch.unmatched`, and says the value.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_unmatched_connection_selector_fails_the_run() {
    if !sdk_named() {
        return;
    }
    let root = scratch("unmatched_connection");
    let file = write(
        &root,
        "src/demo.routed.hgl",
        concat!(
            "module demo.routed\n",
            "\n",
            "fn routed(route: str, value: i64) -> i64 {\n",
            "    var out = value\n",
            "    switch route {\n",
            "        case \"a\": out = value + 1\n",
            "    }\n",
            "    return out\n",
            "}\n",
            "\n",
            "test another_value {\n",
            "    assert eval routed(route: [\"a\", \"c\"], value: [1, 2]) == [2, 3]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{stdout}{}",
        text(&output.stderr)
    );
    let rows: Vec<&str> = stdout.lines().collect();
    assert_eq!(
        rows[0], "FAILED   executable  demo.routed::another_value",
        "{stdout}"
    );
    assert!(
        rows[1].starts_with(&format!("    {file}:12:5: "))
            && rows[1].contains("no case of the `switch` has the value \"c\""),
        "{stdout}"
    );
}

/// A valid application that cannot be built because no SDK is named
/// exits with status 2 and reports why it was not run.
#[cfg(feature = "nightly")]
#[test]
fn an_application_is_not_run_without_an_sdk() {
    let root = scratch("application_no_sdk");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "backtest.hgl", BACKTEST);
    let output = hgl_in(
        &["run", &argument(&root), "--target", "hgraph"],
        &[],
        &["HGL_HGRAPH_SDK", "HGL_HGRAPH_DEPS"],
    );
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert_eq!(text(&output.stdout), "");
    assert!(
        stderr.starts_with("hgl: demo.ticks.backtest was not run: HGL_HGRAPH_SDK is not set"),
        "{stderr}"
    );
}

/// UNIT-14, RUN-1: an application runs on the SDK, and its output is
/// printed: a line for each publication of its entry's result, in time
/// order, its instant and then what was published (core's CRUN-8). The
/// run's store holds what the application put there before its run
/// (CRUN-7), and what a graph put there as it was built (FN-9). An entry
/// with no result has no output. A run that fails has none either
/// (CRUN-6), and says why: status 1. What was written for the run is kept
/// where `--keep` says, and what starts the application may replace an
/// argument of its entry (RUN-2).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_runs_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("applications");
    write(&root, "ticks.hgl", TICKS);
    for (name, text) in [
        ("backtest.hgl", BACKTEST),
        ("stored.hgl", STORED),
        ("seeded.hgl", SEEDED),
        ("silent.hgl", SILENT),
        ("broken.hgl", BROKEN),
        ("later.hgl", LATER),
        ("both.hgl", BOTH),
        ("live.hgl", LIVE),
        ("started.hgl", STARTED),
    ] {
        write(&root, name, text);
    }
    let kept = root.join("build");
    let run = |application: &str, more: &[&str]| {
        let mut arguments = vec![
            "run",
            root.to_str().unwrap(),
            "--target",
            "hgraph",
            "--application",
            application,
            "--keep",
            kept.to_str().unwrap(),
        ];
        arguments.extend(more);
        hgl_in(&arguments, &[], &[])
    };
    let output = run("demo.ticks.backtest", &[]);
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:01.000001Z  2\n",
            "1970-01-01T00:00:02.000001Z  4\n",
            "1970-01-01T00:00:03.000001Z  6\n",
            "ran demo.ticks.backtest on hgraph: 3 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0));
    assert!(
        kept.join("applications/app-demo-ticks-backtest.cpp")
            .is_file()
    );
    assert!(
        kept.join(format!(
            "run/app-demo-ticks-backtest{}",
            std::env::consts::EXE_SUFFIX
        ))
        .is_file()
    );

    // RUN-2: an argument replaced.
    let output = run("demo.ticks.backtest", &["--arg", "values=[5]"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  10\nran demo.ticks.backtest on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );

    for application in ["demo.ticks.stored", "demo.ticks.seeded"] {
        let output = run(application, &[]);
        let step = if application == "demo.ticks.stored" {
            1
        } else {
            2
        };
        assert_eq!(
            text(&output.stdout),
            format!(
                "1970-01-01T00:00:0{}.000001Z  1\n1970-01-01T00:00:0{}.000001Z  2\n\
                 ran {application} on hgraph: 2 publications\n",
                step,
                2 * step
            ),
            "{}",
            text(&output.stderr)
        );
        assert_eq!(output.status.code(), Some(0));
    }

    let output = run("demo.ticks.silent", &[]);
    assert_eq!(
        text(&output.stdout),
        "ran demo.ticks.silent on hgraph: its entry has no result\n"
    );
    assert_eq!(output.status.code(), Some(0));

    for (application, code) in [
        ("demo.ticks.broken", "numeric.division_by_zero"),
        ("demo.ticks.both", "run.end_and_length"),
    ] {
        let output = run(application, &[]);
        assert_eq!(output.status.code(), Some(1));
        assert_eq!(text(&output.stdout), "");
        let said = text(&output.stderr);
        let last = said.lines().last().unwrap_or("");
        assert!(
            last.starts_with(&format!("hgl: {application} failed: {code}: ")),
            "{said}"
        );
        if code == "run.end_and_length" {
            // ERR-17.5: bounds fail at the eval, after the injected configuration.
            let file = root.join("both.hgl");
            assert!(
                last.ends_with(&format!(", raised at {}:6", file.display())),
                "{said}"
            );
        }
    }

    // CRUN-2: the run's own start, and an end that is exclusive; a field
    // replaced (RUN-2).
    let output = run("demo.ticks.later", &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        concat!(
            "2026-01-02T00:00:01Z  2\n",
            "2026-01-02T00:00:02Z  4\n",
            "ran demo.ticks.later on hgraph: 2 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    let output = run("demo.ticks.later", &["--config", "length=2s"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "2026-01-02T00:00:01Z  2\nran demo.ticks.later on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );

    // RUN-6: `run_config` reads the configuration as supplied: the
    // application's defaults, then a start supplied over them, and an end
    // supplied, which replaces the default length.
    let output = run("demo.ticks.started", &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  false\n1970-01-01T00:00:02.000001Z  false\n\
         ran demo.ticks.started on hgraph: 2 publications\n",
        "{}",
        text(&output.stderr)
    );
    let opening = ["--config", "start=@2026-01-02T00:00:00Z"];
    let output = run("demo.ticks.started", &opening);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "2026-01-02T00:00:01Z  true\n2026-01-02T00:00:02Z  true\n\
         ran demo.ticks.started on hgraph: 2 publications\n",
        "{}",
        text(&output.stderr)
    );
    let output = run(
        "demo.ticks.started",
        &[
            opening[0],
            opening[1],
            "--config",
            "end=@2026-01-02T00:00:02Z",
        ],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "2026-01-02T00:00:01Z  true\nran demo.ticks.started on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );

    // RUN-3, CRUN-5: in real time it ends at its end, counting from 1 at
    // the host clock's pace.
    let output = run("demo.ticks.live", &[]);
    let printed = text(&output.stdout);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let lines: Vec<&str> = printed.lines().collect();
    let (summary, published) = lines.split_last().expect("something is printed");
    assert!(!published.is_empty() && published.len() <= 5, "{printed}");
    for (position, line) in published.iter().enumerate() {
        assert!(line.ends_with(&format!("Z  {}", position + 1)), "{printed}");
    }
    assert!(
        summary.starts_with("ran demo.ticks.live on hgraph: "),
        "{printed}"
    );
}

/// UNIT-1, UNIT-2. A case-insensitive filesystem keeps both builds,
/// including the executable of a path ending in `.app` on macOS.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn case_distinct_module_paths_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let fixtures = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../hgl_hgraph/tests/fixtures/module-stems/case");
    let kept = scratch("case_distinct_module_build");
    let output = hgl_in(
        &[
            "test",
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
            &argument(&fixtures),
        ],
        &[],
        &[],
    );
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let printed = text(&output.stdout);
    assert!(
        printed.contains("passed   executable  tm.Pricing.App::upper_price"),
        "{printed}"
    );
    assert!(
        printed.contains("passed   executable  tm.pricing.app::lower_price"),
        "{printed}"
    );
    assert!(
        printed.contains("executable cases: 2 passed, 0 failed, 0 not run"),
        "{printed}"
    );
    let suffix = std::env::consts::EXE_SUFFIX;
    for name in ["tm-+pricing-+app", "tm-pricing-app"] {
        for artifact in [
            format!("bin/test-{name}{suffix}"),
            format!("obj/modules/mod-{name}.o"),
            format!("obj/tests/test-{name}.o"),
        ] {
            assert!(kept.join(&artifact).is_file(), "missing {artifact}");
        }
    }
    let mut results: Vec<_> = fs::read_dir(kept.join("results"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    results.sort();
    assert_eq!(results.len(), 2);
    assert!(
        results[0].starts_with("test-tm-+pricing-+app."),
        "{results:?}"
    );
    assert!(
        results[1].starts_with("test-tm-pricing-app."),
        "{results:?}"
    );
}

/// UNIT-14: application paths stay visible, while their files have
/// distinct stems. The `.app` case also exercises launch on macOS,
/// which treats a dotted `.app` filename as a bundle.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn applications_with_extension_like_names_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("application_filenames");
    let kept = root.join("build");
    let cases = [
        ("demo.pricing.app", "app-demo-pricing-app", 11),
        ("demo.pricing.exe", "app-demo-pricing-exe", 12),
        ("demo.pricing.so", "app-demo-pricing-so", 13),
        ("a.b_c", "app-a-b_c", 21),
        ("a_b.c", "app-a_b-c", 22),
        ("a.B_c", "app-a-+b_c", 23),
    ];
    for (index, (path, _, value)) in cases.iter().enumerate() {
        let test = if *path == "demo.pricing.app" {
            "test artifact_identity { assert true }\n"
        } else {
            ""
        };
        write(
            &root,
            &format!("case-{index}.hgl"),
            &format!(
                "application {path}\n\
                 struct Quote {{ cents: i64 }}\n\
                 fn price(const item: Quote) -> i64 {{ yield 0s: item.cents }}\n\
                 {test}eval price(item: Quote(cents: {value}))\n"
            ),
        );
    }
    let suffix = std::env::consts::EXE_SUFFIX;
    for (path, stem, value) in cases {
        let output = hgl_in(
            &[
                "run",
                &argument(&root),
                "--target",
                "hgraph",
                "--keep",
                &argument(&kept),
                "--application",
                path,
            ],
            &[],
            &[],
        );
        assert_eq!(
            output.status.code(),
            Some(0),
            "{path}: {}",
            text(&output.stderr)
        );
        assert_eq!(
            text(&output.stdout),
            format!("1970-01-01T00:00:00.000001Z  {value}\nran {path} on hgraph: 1 publication\n"),
        );
        let name = stem.strip_prefix("app-").unwrap();
        for artifact in [
            format!("applications/{stem}.cpp"),
            format!("modules/mod-{name}.cpp"),
            format!("modules/mod-{name}.h"),
            format!("modules/type-{name}.h"),
            format!("obj/applications/{stem}.o"),
            format!("obj/modules/mod-{name}.o"),
            format!("results/{stem}.run.txt"),
            format!("run/{stem}{suffix}"),
        ] {
            assert!(kept.join(&artifact).is_file(), "{path}: missing {artifact}");
        }
    }

    let tests = hgl_in(
        &[
            "test",
            &argument(&root),
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
            "--test",
            "artifact_identity",
        ],
        &[],
        &[],
    );
    assert_eq!(tests.status.code(), Some(0), "{}", text(&tests.stderr));
    assert!(
        text(&tests.stdout).contains("passed   executable  demo.pricing.app::artifact_identity")
    );
    let kept = kept.join(".hgl-tests");
    assert!(kept.join("tests/test-demo-pricing-app.cpp").is_file());
    assert!(
        kept.join(format!("bin/test-demo-pricing-app{suffix}"))
            .is_file()
    );
    assert!(kept.join("results/test-demo-pricing-app.0.txt").is_file());
}

/// An application of `ticks` whose arguments and configuration are
/// replaced together.
const PACED: &str = concat!(
    "application demo.ticks.paced\n",
    "\n",
    "use demo.ticks::{ticks}\n",
    "\n",
    "inject run_config{length: 10s}\n",
    "eval ticks(values: [1, 2, 3])\n",
);

/// A module with an entry that takes an enum, and a generic one.
const SIDES: &str = concat!(
    "module demo.sides\n",
    "\n",
    "export enum Side { buy, sell }\n",
    "\n",
    "export fn sided(const side: Side, const upto: i64 = 2) -> i64 {\n",
    "    cache count: i64 = 0\n",
    "    while count < upto {\n",
    "        count += 1\n",
    "        yield 1s: if side == .buy { count } else { -count }\n",
    "    }\n",
    "}\n",
    "\n",
    "export fn echo<T>(const value: T) -> T {\n",
    "    yield 1s: value\n",
    "}\n",
    "export fn second<T, U, const N: i64>(const tag: T, const value: U) -> U { yield 1s: value }\n",
    "export fn emit<const N: i64, const M: i64 = 2>(const value: i64 = 1) -> i64 { yield 1s: value }\n",
);

/// The applications of `SIDES`: of the enum's entry; of the generic one,
/// whose `T` its argument makes an `i64`, a `Side` and an `f64`.
const SIDED: [(&str, &str); 6] = [
    (
        "omitted.hgl",
        "application demo.sides.omitted\n\nuse demo.sides::{emit}\n\neval emit(N: 4)\n",
    ),
    (
        "suffix.hgl",
        "application demo.sides.suffix\n\nuse demo.sides::{second}\n\neval second<i64>(1, 2.5, N: 4)\n",
    ),
    (
        "sided.hgl",
        "application demo.sides.sided\n\nuse demo.sides::{sided}\n\neval sided(side: .buy)\n",
    ),
    (
        "echoed.hgl",
        "application demo.sides.echoed\n\nuse demo.sides::{echo}\n\neval echo(value: 3)\n",
    ),
    (
        "member.hgl",
        "application demo.sides.member\n\nuse demo.sides::{echo, Side}\n\neval echo(value: Side.buy)\n",
    ),
    (
        "real.hgl",
        "application demo.sides.real\n\nuse demo.sides::{echo}\n\neval echo(value: 2.5)\n",
    ),
];

/// RUN-2: the replaced arguments and the replaced field are what the
/// application runs with, "and what the application writes is the
/// default". A replacement is read as the argument it replaces was
/// expected: with the `Side` and the `f64` the application's own
/// argument made the entry's `T`, `.sell` is a member (TYPE-7) and `3`
/// an `f64` (EXPR-5). The target is hgraph where none is named.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_application_runs_with_what_starts_it_replaces() {
    if !sdk_named() {
        return;
    }
    let root = scratch("replaced");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "paced.hgl", PACED);
    write(&root, "sides.hgl", SIDES);
    for (name, text) in SIDED {
        write(&root, name, text);
    }
    let run = |application: &str, more: &[&str]| {
        let mut arguments = vec!["run", root.to_str().unwrap(), "--application", application];
        arguments.extend(more);
        hgl_in(&arguments, &[], &[])
    };
    // As written: `ticks(values: [1, 2, 3])` a second apart, for 10s.
    let output = run(
        "demo.ticks.paced",
        &[
            "--arg",
            "values=[1, 2, 3, 4, 5]",
            "--arg",
            "every=500ms",
            "--config",
            "length=2s",
        ],
    );
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:00.500001Z  1\n",
            "1970-01-01T00:00:01.000001Z  2\n",
            "1970-01-01T00:00:01.500001Z  3\n",
            "ran demo.ticks.paced on hgraph: 3 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    assert_eq!(output.status.code(), Some(0));
    let output = run("demo.sides.sided", &["--arg", "side=.sell"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:01.000001Z  -1\n",
            "1970-01-01T00:00:02.000001Z  -2\n",
            "ran demo.sides.sided on hgraph: 2 publications\n",
        ),
        "{}",
        text(&output.stderr)
    );
    let output = run("demo.sides.echoed", &["--arg", "value=4 + 1"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  5\nran demo.sides.echoed on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    let output = run("demo.sides.member", &["--arg", "value=.sell"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  Side.sell\nran demo.sides.member on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    let output = run("demo.sides.real", &["--arg", "value=3"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  3.0\nran demo.sides.real on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    // RUN-2, GEN-8c: the reread keeps N by name and still makes 3 an f64.
    let output = run("demo.sides.suffix", &["--arg", "value=3"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  3.0\nran demo.sides.suffix on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    // RUN-2, GEN-8c, GEN-8d: the guarded reread moves N to reach M's
    // default. The override then supplies the first ordinary argument.
    let output = run("demo.sides.omitted", &["--arg", "value=3"]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        "1970-01-01T00:00:01.000001Z  3\nran demo.sides.omitted on hgraph: 1 publication\n",
        "{}",
        text(&output.stderr)
    );
    // With nothing replaced it runs as it is written.
    let output = run("demo.ticks.paced", &[]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    assert_eq!(
        text(&output.stdout),
        concat!(
            "1970-01-01T00:00:01.000001Z  1\n",
            "1970-01-01T00:00:02.000001Z  2\n",
            "1970-01-01T00:00:03.000001Z  3\n",
            "ran demo.ticks.paced on hgraph: 3 publications\n",
        )
    );
}

/// RUN-3: an interrupt of `hgl` alone, a signal its executable does not
/// get, stops a run in real time all the same: `hgl` passes it on, and
/// prints what the run recorded up to then. Needs the SDK, as above, and
/// a system with `kill`.
#[cfg(unix)]
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn an_interrupt_of_hgl_alone_stops_a_run_in_real_time() {
    if !sdk_named() {
        return;
    }
    let root = scratch("interrupted");
    write(&root, "ticks.hgl", TICKS);
    write(&root, "endless.hgl", ENDLESS);
    let kept = root.join("build");
    let results = kept.join("results/app-demo-ticks-endless.run.txt");
    // Build in the workspace that `run` will reuse so the startup hang
    // guard excludes compilation and any wait for the toolchain lock.
    let sources = argument(&root);
    let workspace = argument(&kept);
    let built = hgl_in(
        &["build", &sources, "--target", "hgraph", "--out", &workspace],
        &[],
        &[],
    );
    assert!(built.status.success(), "{}", text(&built.stderr));
    let mut child = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .args(["run", &sources, "--target", "hgraph", "--keep", &workspace])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("the hgl binary runs");
    // Only interrupt once the application has recorded its start.
    let started = std::time::Instant::now();
    loop {
        let recorded = fs::read_to_string(&results).unwrap_or_default();
        if recorded.starts_with("start\n") {
            break;
        }
        if started.elapsed() >= std::time::Duration::from_secs(120)
            || child.try_wait().expect("hgl can be polled").is_some()
        {
            let _ = child.kill();
            let output = child.wait_with_output().expect("hgl ends");
            panic!("the application never started: {}", text(&output.stderr));
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    // To `hgl` alone: its process, and not its group.
    let sent = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("`kill` runs");
    assert!(sent.success());
    let output = child.wait_with_output().expect("hgl ends");
    let printed = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{printed}{}",
        text(&output.stderr)
    );
    let lines: Vec<&str> = printed.lines().collect();
    let (summary, published) = lines.split_last().expect("something is printed");
    // It counted from 1 for as long as it ran. The host can receive the
    // stop before the engine publishes its first value.
    for (position, line) in published.iter().enumerate() {
        assert!(line.ends_with(&format!("Z  {}", position + 1)), "{printed}");
    }
    assert!(
        summary.starts_with("ran demo.ticks.endless on hgraph until it was stopped: "),
        "{printed}"
    );
}

/// RUN-4 and CRUN-6 on the SDK: a graph wiring failure reports the
/// construction phase without losing its code or HGL source location.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_construction_failure_reports_its_phase_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("construction_failure");
    let file = write(
        &root,
        "audit.construction.hgl",
        concat!(
            "application audit.construction\n",
            "\n",
            "fn ticks(const value: i64) -> i64 { yield 1us: value }\n",
            "fn entry() -> i64 {\n",
            "    inject global_state\n",
            "    return ticks(value: get<i64>(global_state, \"seed\"))\n",
            "}\n",
            "\n",
            "eval entry()\n",
        ),
    );
    let output = hgl_in(&["run", &argument(&root), "--target", "hgraph"], &[], &[]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = text(&output.stderr);
    let last = stderr.lines().last().unwrap_or("");
    assert!(
        last.starts_with(
            "hgl: audit.construction failed: value.missing_key: the global store holds nothing under 'seed'"
        ),
        "{stderr}"
    );
    assert!(last.contains(", construction, at "), "{stderr}");
    assert!(last.ends_with(&format!(", raised at {file}:6")), "{stderr}");
}
