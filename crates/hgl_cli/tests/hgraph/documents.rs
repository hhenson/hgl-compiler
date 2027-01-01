//! The commands each checked document shows, run on the SDK.
//!
//! One ignored test for each document, so that a failure names it and
//! the documents share the job budget as the other cases do. The tests
//! are made by `sdk_tests!` from one list, which also gives
//! `REGISTERED`; `every_checked_document_has_an_ignored_test`, which is
//! not ignored and so runs with `cargo test --workspace`, fails for a
//! checked document with no test there, or with one this program does
//! not list as ignored.

use std::process::Command;

use super::checked::{
    Checked, Document, cheat_sheet, checked_document, checked_documents, run_commands, run_sources,
    run_tests, unregistered,
};
use super::{scratch, sdk_named, write};

/// The sources and the identities, `module::name`, of the tests to run of a document, in place of all
/// that it shows. The packed runner sets both for the tests that a change adds
/// or edits (#5295).
const FILES: &str = "HGL_DOCUMENT_FILES";
const TESTS: &str = "HGL_DOCUMENT_TESTS";

/// Runs the commands of the checked document named `document`, a path
/// relative to the workspace, in a copy of its sources, and fails with
/// each that does not exit or print as the document shows. The sources
/// are those of the pair the document is found with. The cheat sheet
/// shows no command: the tests of its sources run instead.
fn commands_hold(document: &str) {
    let checked = checked_document(document)
        .unwrap_or_else(|| panic!("{document} is not a checked document"));
    if !sdk_named() {
        return;
    }
    let copy = scratch(&format!("documents/{}", document.replace('/', "-")));
    let problems = if let Ok(names) = std::env::var(TESTS) {
        let files = std::env::var_os(FILES).expect("the sources of the named tests");
        let files: Vec<_> = std::env::split_paths(&files).collect();
        let names: Vec<_> = names.split(',').collect();
        run_tests(&checked, &copy, &files, &names)
    } else if checked.name() == cheat_sheet().name() {
        run_sources(&checked, &copy)
    } else {
        run_commands(&Document::read(&checked), &copy)
    };
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// Declares an ignored test for each `name: "document"` entry, which
/// runs that document's commands, and `REGISTERED`, the list of entries.
// `macro_rules!` writes the code once for each entry: `$( ... )*` repeats
// its body, and `stringify!` gives an identifier's text.
macro_rules! sdk_tests {
    ($($test:ident: $document:literal;)*) => {
        /// Each SDK test of this file, with the document it runs.
        const REGISTERED: &[(&str, &str)] = &[$((stringify!($test), $document)),*];
        $(
            #[test]
            #[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
            fn $test() {
                commands_hold($document);
            }
        )*
    };
}

sdk_tests! {
    the_pricing_example_runs_as_shown: "examples/pricing/README.md";
    the_rolling_average_example_runs_as_shown: "examples/rolling-average/README.md";
    the_positions_example_runs_as_shown: "examples/positions/README.md";
    the_order_validation_example_runs_as_shown: "examples/order-validation/README.md";
    the_order_side_replay_example_runs_as_shown: "examples/order-side-replay/README.md";
    the_order_lifecycle_example_runs_as_shown: "examples/order-lifecycle/README.md";
    the_generic_stats_example_runs_as_shown: "examples/generic-stats/README.md";
    the_audit_records_example_runs_as_shown: "examples/audit-records/README.md";
    the_trades_and_quotes_example_runs_as_shown: "examples/trades-and-quotes/README.md";
    the_sized_batches_example_runs_as_shown: "examples/sized-batches/README.md";
    the_native_symbols_example_runs_as_shown: "examples/native-symbols/README.md";
    the_backtest_and_live_example_runs_as_shown: "examples/backtest-and-live/README.md";
    the_trading_desk_example_runs_as_shown: "examples/trading-desk/README.md";
    the_payments_desk_example_runs_as_shown: "examples/payments-desk/README.md";
    the_weather_station_example_runs_as_shown: "examples/weather-station/README.md";
    the_message_frames_example_runs_as_shown: "examples/message-frames/README.md";
    the_settlement_dates_example_runs_as_shown: "examples/settlement-dates/README.md";
    the_venue_link_example_runs_as_shown: "examples/venue-link/README.md";
    the_2026_12_1_release_note_runs_as_shown: "docs/releases/2026.12.1.md";
    the_2026_12_2_release_note_runs_as_shown: "docs/releases/2026.12.2.md";
    the_2026_12_3_release_note_runs_as_shown: "docs/releases/2026.12.3.md";
    the_2026_12_4_release_note_runs_as_shown: "docs/releases/2026.12.4.md";
    the_2026_12_5_release_note_runs_as_shown: "docs/releases/2026.12.5.md";
    the_2026_12_6_release_note_runs_as_shown: "docs/releases/2026.12.6.md";
    the_2026_12_7_release_note_runs_as_shown: "docs/releases/2026.12.7.md";
    the_2026_12_8_release_note_runs_as_shown: "docs/releases/2026.12.8.md";
    the_2026_12_9_release_note_runs_as_shown: "docs/releases/2026.12.9.md";
    the_2026_12_10_release_note_runs_as_shown: "docs/releases/2026.12.10.md";
    the_2026_12_11_release_note_runs_as_shown: "docs/releases/2026.12.11.md";
    the_2026_12_12_release_note_runs_as_shown: "docs/releases/2026.12.12.md";
    the_2026_12_13_release_note_runs_as_shown: "docs/releases/2026.12.13.md";
    the_2026_12_14_release_note_runs_as_shown: "docs/releases/2026.12.14.md";
    the_2026_12_15_release_note_runs_as_shown: "docs/releases/2026.12.15.md";
    the_2026_12_16_release_note_runs_as_shown: "docs/releases/2026.12.16.md";
    the_2026_12_18_release_note_runs_as_shown: "docs/releases/2026.12.18.md";
    the_cheat_sheet_runs_as_shown: "docs/cheat-sheet.md";
}

/// An abbreviated test run still checks its shown case and exit status.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn abbreviated_test_output_checks_shown_lines_and_exit_status() {
    if !sdk_named() {
        return;
    }
    let sources = scratch("documents/abbreviated-sources");
    let shown = "```console
$ hgl test . --target hgraph
...
passed   executable  demo::holds
...
passed   executable  demo::works
...
```
";
    let source = "module demo
test holds { assert true }
test works { assert true }
";
    let check = |source: &str, shown: &str| {
        write(&sources, "demo.hgl", source);
        write(&sources, "README.md", shown);
        run_commands(
            &Document::read(&Checked::example(&sources)),
            &scratch("documents/abbreviated-run"),
        )
    };

    let problems = check(source, shown);
    assert!(problems.is_empty(), "{problems:?}");
    let added = "module demo
test before { assert true }
test holds { assert true }
test more { assert true }
test works { assert true }
test yet_another { assert true }
";
    let problems = check(added, shown);
    assert!(problems.is_empty(), "{problems:?}");

    let problems = check(added, &shown.replace("demo::holds", "demo::missing"));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("printed other output"), "{problems:?}");

    let failed = added.replace("more { assert true }", "more { assert false }");
    let problems = check(&failed, shown);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("exited with status"), "{problems:?}");
}

/// The listed SDK cases that are compiled on Unix alone.
const UNIX_SDK_TESTS: &[&str] = &[
    "applications::an_interrupt_of_hgl_alone_stops_a_run_in_real_time",
    "build_reuse::writes_ninjas_compilation_database_without_rebuilding",
    "build_reuse::packed_objects_match_uncached_builds",
    "build_reuse::named_tests_extend_partial_builds",
    "build_reuse::runs_extend_the_application_inventory",
    "build_reuse::build_debug_reports_the_application_launch",
    "hgraph_0_9_36::the_runtime_takes_only_the_sdk_of_the_locked_commit",
    "progress::child_output_leaves_the_running_end_on_its_own_json_line",
    "providers::a_projects_own_provider_is_built_reused_and_built_again",
];

/// Every checked document has a test here that this program lists as
/// ignored, which is what the SDK job runs. The program is asked itself:
/// a test program lists its tests for `--list`.
#[test]
fn every_checked_document_has_an_ignored_test() {
    let program = std::env::current_exe().expect("the test program's path");
    let listed = Command::new(program)
        .args(["--list", "--ignored", "--format", "terse"])
        .output()
        .expect("the test program lists its tests");
    assert!(listed.status.success());
    let ignored = String::from_utf8_lossy(&listed.stdout);
    // An exact libtest filter with no match succeeds. Check the
    // SDK lists here so a rename cannot silently narrow coverage.
    let gate = include_str!("gate.txt");
    let integration = include_str!("integration.txt");
    assert!(!gate.is_empty());
    assert!(!integration.is_empty());
    let sdk_tests = || gate.lines().chain(integration.lines());
    for test in UNIX_SDK_TESTS {
        assert!(
            sdk_tests().any(|line| line == *test),
            "{test} is missing from the SDK lists"
        );
    }
    for test in sdk_tests() {
        if !cfg!(unix) && UNIX_SDK_TESTS.contains(&test) {
            continue;
        }
        assert!(
            ignored
                .lines()
                .any(|line| line.strip_suffix(": test") == Some(test)),
            "missing ignored SDK test {test}"
        );
    }
    let problems = unregistered(&checked_documents(), REGISTERED, &ignored);
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}
