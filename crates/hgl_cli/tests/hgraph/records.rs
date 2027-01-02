//! `hgl test --record` (hgl-compiler#3001): what each run of a test
//! published, on the native hgraph target. `docs/architecture/runner.md`
//! gives the form.

use std::fs;
use std::path::Path;
use std::process::Output;

use super::common::workspace;
use super::formatting::printed_cases;
use super::{argument, hgl_in, scratch, sdk_named, text, write};

fn record_on_sdk(source: &str, record: &Path) -> Output {
    record_and_keep(source, record, None)
}

/// The same, and the build stays in `kept`, for [`streams_of`].
fn record_and_keep(source: &str, record: &Path, kept: Option<&Path>) -> Output {
    let (record_at, report_at) = (argument(record), argument(&record.with_extension("json")));
    let kept = kept.map(argument);
    let mut run = vec!["test", source, "--target", "hgraph"];
    run.extend(["--record", &record_at, "--results-json", &report_at]);
    run.extend(kept.iter().flat_map(|kept| ["--keep", kept]));
    hgl_in(&run, &[], &[])
}

/// Runs one test of the build in `kept` alone, which passes, for the bytes of its streams.
fn streams_of(kept: &Path, module: &str, case: &str) -> Output {
    let results = kept.with_extension("results");
    let output = super::formatting::run_test_case(kept, &results, module, case);
    assert!(output.status.success(), "{}", text(&output.stderr));
    output
}

/// A silent cycle, a dictionary that loses a key, a run that breaks, one with
/// no result, two runs in a test and a test with none: recorded twice, the
/// second time from the build of the first, each record is the one kept.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn two_records_of_a_program_are_the_same_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("records");
    let file = write(
        &root,
        "demo.recorded.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.recorded.hgl"),
    );
    let plain = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    assert_eq!(plain.status.code(), Some(0), "{}", text(&plain.stdout));
    for name in ["first.txt", "second.txt"] {
        let record = root.join(name);
        let output = record_on_sdk(&file, &record);
        // What the command prints and its status do not change.
        assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
        assert_eq!(text(&output.stdout), text(&plain.stdout));
        assert_eq!(
            fs::read_to_string(&record).unwrap(),
            hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/demo.recorded.txt"),
            "{name}"
        );
    }
}

/// hgraph's record of the baseline programs, which the Rust engine's is
/// compared with (`crates/hgl_build_tool/tests/baseline.rs`), is what hgraph
/// gives now (hgl-compiler#3041).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn hgraphs_record_of_the_baseline_programs_is_the_kept_one_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let programs = workspace().join("runtime/rust/tests/baseline");
    let record = scratch("records_baseline").join("hgraph.txt");
    let output = record_on_sdk(&argument(&programs), &record);
    let said = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{said}{}",
        text(&output.stderr)
    );
    let made = fs::read_to_string(&record).unwrap();
    let kept = fs::read_to_string(programs.join("hgraph.txt")).unwrap();
    // The record is long, so only where the two part is shown.
    let parted = made.lines().zip(kept.lines()).position(|(a, b)| a != b);
    let line = parted.unwrap_or(made.lines().count().min(kept.lines().count()));
    assert!(
        made == kept,
        "hgraph.txt is not hgraph's record from line {} on:\n    kept: {}\n    made: {}\n\
         If the change is right, write it again from the root of the repository:\n    \
         hgl test runtime/rust/tests/baseline --target hgraph \
         --record runtime/rust/tests/baseline/hgraph.txt",
        line + 1,
        kept.lines().nth(line).unwrap_or("(its end)"),
        made.lines().nth(line).unwrap_or("(its end)"),
    );
}

/// The option is for the compiler's own checks: the help does not show it,
/// and it needs a target to run on.
#[test]
fn the_record_option_is_hidden_and_needs_a_target() {
    let help = hgl_in(&["test", "--help"], &[], &[]);
    assert_eq!(help.status.code(), Some(0), "{}", text(&help.stderr));
    assert!(!text(&help.stdout).contains("--record"));
    assert!(text(&help.stdout).contains("--results-json <FILE>"));
    let root = scratch("records_no_target");
    let file = write(
        &root,
        "a.hgl",
        "module demo.a\n\ntest t {\n    assert true\n}\n",
    );
    let record = root.join("record.txt");
    let output = hgl_in(&["test", &file, "--record", &argument(&record)], &[], &[]);
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stdout));
    assert!(text(&output.stderr).contains("--target"));
    assert!(!record.exists());
}

/// A test that is not run is in the record as that, with no SDK too, and a
/// record that cannot be written is said before anything is run.
#[test]
fn a_test_not_run_is_recorded_as_not_run() {
    let root = scratch("records_no_sdk");
    let file = write(
        &root,
        "a.hgl",
        "module demo.a\n\ntest t {\n    assert true\n}\n",
    );
    let unset = ["HGL_HGRAPH_SDK", "HGL_HGRAPH_DEPS"];
    let record = root.join("record.txt");
    let run = |record: &str| {
        hgl_in(
            &["test", &file, "--target", "hgraph", "--record", record],
            &[],
            &unset,
        )
    };
    assert_eq!(run(&argument(&record)).status.code(), Some(2));
    assert_eq!(
        fs::read_to_string(&record).unwrap(),
        "target hgraph\ntest demo.a::t\nnot run\n"
    );
    let output = run(&argument(&root.join("absent").join("record.txt")));
    assert_eq!(output.status.code(), Some(2), "{}", text(&output.stderr));
    assert_eq!(text(&output.stdout), "");
    assert!(text(&output.stderr).contains("cannot be written"));
}

/// TST-3, TST-4, TST-10: the record and mismatch shared with the Rust driver.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn assertions_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = workspace().join("crates/hgl_rust_driver/tests/goldens/assertions");
    let file = argument(&root.join("assertions.hgl"));
    let record = scratch("records_assertions").join("record.txt");
    let output = record_on_sdk(&file, &record);
    let rows: Vec<serde_json::Value> =
        serde_json::from_slice(&fs::read(record.with_extension("json")).unwrap()).unwrap();
    assert_eq!(rows[1]["cause"], "difference");
    assert_eq!(rows[1]["outcome"], "failed");
    let said = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(1),
        "{said}{}",
        text(&output.stderr)
    );
    assert!(said.contains(&format!("{file}:8:5: the traces differ at 2us from the start: the eval has 3, and the trace written out has 4")), "{said}");
    assert_eq!(
        fs::read_to_string(record).unwrap(),
        fs::read_to_string(root.join("hgraph.txt")).unwrap()
    );
}

/// TIME-2, ERR-17. The HGraph counterparts of the hand-wired engine
/// regressions in runtime/rust/tests/graph (#3796).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn engine_order_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("engine_order");
    let file = write(
        &root,
        "probe.engine_order.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/probe.engine_order.hgl"),
    );
    let kept = root.join("build");
    let record = root.join("record.txt");
    let output = hgl_in(
        &[
            "test",
            &file,
            "--target",
            "hgraph",
            "--keep",
            &argument(&kept),
            "--record",
            &argument(&record),
        ],
        &[],
        &[],
    );
    let made = fs::read_to_string(record).unwrap_or_default();
    assert!(
        output.status.success(),
        "{}{}{made}",
        text(&output.stdout),
        text(&output.stderr)
    );
    assert!(made.contains("broke order.near\n"), "{made}");

    // MAP-7, TIME-5. Stop observations are outside the result trace.
    for (case, expected) in [
        ("split_at_stop", "run 7\nstop 42\n"),
        ("position_at_stop", "run 0\nstop 42\n"),
        ("split_departure", "close 1 7 8 9\narrival\n"),
        ("other_key_before_removal", "quiet 7 1\n"),
        ("equal_switch", "switched 7 1\n"),
        ("equal_books", "switched 7 1\n"),
        ("price_repeat", "repeat 7 1\n"),
        ("captured_arrival", "captured arrival\n"),
        ("sold_behind", "separate 9 1\n"),
        ("history_ab_bb_ab", "side 2\nside 2\n"),
        ("history_ab_bb_bb", "side 2\nside 2\n"),
    ] {
        let split = super::formatting::run_test_case(
            &kept,
            &root.join("results"),
            "probe.engine_order",
            case,
        );
        assert!(split.status.success(), "{}", text(&split.stderr));
        assert_eq!(text(&split.stdout), expected, "{case}");
    }
}

/// RUN-1, MAP-7, TIME-5. One publication, one visit and one stop.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn split_departure_on_the_application_host() {
    if !sdk_named() {
        return;
    }
    let root = scratch("split_departure");
    write(
        &root,
        "probe.engine_order.hgl",
        hgl_test_paths::fixture!("crates/hgl_cli/tests/fixtures/probe.engine_order.hgl"),
    );
    write(
        &root,
        "app.hgl",
        "application probe.departure\nuse probe.engine_order::{departing}\neval departing()\n",
    );
    let output = hgl_in(&["run", &argument(&root), "--target", "hgraph"], &[], &[]);
    assert!(output.status.success(), "{}", text(&output.stderr));
    let said = text(&output.stdout);
    assert_eq!(
        said.matches("close 1 7 8 9\narrival\n").count(),
        1,
        "{said}"
    );
    assert!(said.contains("1 publication"), "{said}");
}

/// Records `NAME.hgl` of the Rust driver's goldens, with `more` after it, on
/// the SDK. It exits with `status`, and its record is `NAME.txt`. Gives what it said. A
/// golden with a folder of its own is `FOLDER/NAME`.
fn golden_on_the_sdk(name: &str, more: &str, status: i32) -> String {
    kept_golden_on_the_sdk(name, more, status, None)
}

/// The same, and the build stays in `kept` where one is given.
fn kept_golden_on_the_sdk(name: &str, more: &str, status: i32, kept: Option<&Path>) -> String {
    let root = workspace().join("crates/hgl_rust_driver/tests/goldens");
    let [source, record] = ["hgl", "txt"].map(|kind| root.join(format!("{name}.{kind}")));
    let name = name.rsplit('/').next().unwrap_or(name);
    kept_record_on_the_sdk(name, (&source, &record), more, status, kept)
}

/// The same for the program in the file `source` and the record in `expected`.
fn same_record_on_the_sdk(
    name: &str,
    (source, expected): (&Path, &Path),
    more: &str,
    status: i32,
) -> String {
    kept_record_on_the_sdk(name, (source, expected), more, status, None)
}

/// The same, and the build stays in `kept` where one is given.
fn kept_record_on_the_sdk(
    name: &str,
    (source, expected): (&Path, &Path),
    more: &str,
    status: i32,
    kept: Option<&Path>,
) -> String {
    let source = fs::read_to_string(source).unwrap();
    let directory = scratch(&format!("records_{name}"));
    let file = write(
        &directory,
        &format!("{name}.hgl"),
        &format!("{source}{more}"),
    );
    let record = directory.join("record.txt");
    let output = record_and_keep(&file, &record, kept);
    let said = format!("{}{}", text(&output.stdout), text(&output.stderr));
    assert_eq!(output.status.code(), Some(status), "{said}");
    assert_eq!(
        fs::read_to_string(record).unwrap(),
        fs::read_to_string(expected).unwrap()
    );
    said
}

/// FN-6, TST-4, ERR-17. Same record as the generated Rust runner.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn scalar_value_functions_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let said = golden_on_the_sdk("desk", "\ntest uncaught { eval count([0]) }\n", 1);
    assert!(said.contains("desk.hgl:27\n"), "{said}");
}

/// FMT-2, FMT-4 to FMT-6, FN-6. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`. OUT-1, DBG-1, ERR-17: and the same streams and lines of
/// a failure as its `streams_and_failures_are_those_of_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn formatted_text_on_the_sdk() {
    if sdk_named() {
        let root = workspace().join("crates/hgl_rust_driver/tests/goldens/format");
        let [source, record] = ["format.hgl", "format.txt"].map(|name| root.join(name));
        same_record_on_the_sdk("format", (&source, &record), "", 0);
        lines_on_the_sdk();
    }
}

/// Builds `lines.hgl` of the Rust driver's goldens, holds each test that fails to its line,
/// and then runs the first one alone for the bytes of its streams.
fn lines_on_the_sdk() {
    let golden = workspace().join("crates/hgl_rust_driver/tests/goldens/lines.hgl");
    let source = fs::read_to_string(golden).unwrap();
    let root = scratch("records_lines");
    let file = write(&root, "lines.hgl", &source);
    let kept = root.join("build");
    let record = root.join("record.txt");
    let output = record_and_keep(&file, &record, Some(&kept));
    let said = format!("{}{}", text(&output.stdout), text(&output.stderr));
    assert_eq!(output.status.code(), Some(1), "{said}");
    // ERR-17. Each test has its own failure, at the line that is marked for it.
    let cases: Vec<serde_json::Value> =
        serde_json::from_str(&fs::read_to_string(record.with_extension("json")).unwrap()).unwrap();
    let marked = source.lines().zip(1..);
    let lines: Vec<_> = marked
        .filter(|(line, _)| line.contains("# fails here"))
        .map(|(_, number)| number)
        .collect();
    assert_eq!(lines.len(), 2);
    for (name, line) in ["unread", "unconverted"].into_iter().zip(lines) {
        let case = cases.iter().find(|case| case["name"] == name).unwrap();
        let reason = case["reason"].as_str().unwrap();
        assert!(
            reason.contains("convert.invalid")
                && reason.ends_with(&format!("raised at {file}:{line}")),
            "{name}: {reason}"
        );
    }
    let output = streams_of(&kept, "demo.lines", "streams");
    assert_eq!(output.stdout, b"abcd\n\0ef\nvalue 7\nat *1\nat *2\nRL\n");
    assert_eq!(output.stderr, b"ijkl\nseen\n");
}

/// TYPE-5, TYPE-9, TIME-9, EXPR-7. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn fixed_parts_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("composites", "", 0);
    }
}

/// TYPE-11, END-9, EXPR-7. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn rolling_windows_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("windows", "", 0);
    }
}

/// TST-3, EXPR-3, CTRL-6, CTRL-12. Same record as the generated Rust runner's
/// `statements_of_a_test_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn statements_of_a_test_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("statements", "", 0);
    }
}

/// CTRL-2, CTRL-13, CTRL-15. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn branches_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("branches", "", 0);
    }
}

/// CTRL-2, CTRL-6, CTRL-7, CTRL-13, CTRL-15. Same record as the generated Rust runner's
/// `branch_parts_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn branch_parts_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("branch_parts", "", 0);
    }
}

/// TIME-8, CAP-2, CAP-4, CAP-6, FN-9. Same record as the generated Rust runner's
/// `capabilities_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn capabilities_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("capabilities", "", 0);
    }
}

/// TIME-5, TIME-7, FN-3, FN-20, ERR-17.3. Same record as the generated Rust runner's
/// `hooks_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn hooks_on_the_sdk() {
    if sdk_named() {
        let uncaught = "\ntest uncaught { eval bounded_by(x: [7], limit: [5], n: 1) }\n";
        let crates = workspace().join("crates");
        let source = crates.join("hgl_cli/tests/hgraph/fixtures/values/demo.hooks.hgl");
        let record = crates.join("hgl_rust_driver/tests/goldens/hooks/hooks.txt");
        let said = same_record_on_the_sdk("hooks", (&source, &record), uncaught, 1);
        assert!(said.contains("hooks.hgl:73"), "{said}");
    }
}

/// CTRL-4, CTRL-13, TIME-6, TYPE-7, TYPE-14. Same record as the generated Rust runner's
/// `results_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn results_on_the_sdk() {
    if sdk_named() {
        // ERR-17. What fails is named where it stands.
        let said = golden_on_the_sdk("results", "\ntest uncaught { eval beyond([2]) }\n", 1);
        assert!(said.contains("results.hgl:263\n"), "{said}");
    }
}

/// TYPE-12, TYPE-14, ERR-12, IDX-8, DBG-8, FN-3. Same record as the generated Rust runner's
/// `signals_have_one_record_on_both_targets`, and the same lines as its
/// `a_trigger_writes_its_lines`, `equal_reads_of_a_property_feed_one_sink` and
/// `equal_calls_that_leave_out_an_input_are_one`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn signals_on_the_sdk() {
    if sdk_named() {
        let kept = scratch("records_signals_kept").join("build");
        kept_golden_on_the_sdk("signals/signals", "", 0, Some(&kept));
        // No record holds what a case writes. DBG-8: the lines of a trigger.
        let output = streams_of(&kept, "demo.signals", "texts_of_a_trigger");
        assert_eq!(output.stdout, b"at *2\nat 2\n");
        // FN-3, IDX-8, #5530: two equal reads feed one sink, with one state.
        let output = streams_of(&kept, "demo.signals", "equal_reads_feed_one_sink");
        assert_eq!(output.stdout, b"1 2\n2 2\n");
        // FN-3, UNIT-8: so do two equal calls that leave out an input.
        let output = streams_of(&kept, "demo.signals", "two_equal_calls");
        assert_eq!(output.stdout, b"x=7 tick=false\n");
    }
}

/// MAP-2, MAP-5, MAP-7, MAP-8, MAP-10. Same record as the generated Rust runner's
/// `maps_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn maps_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("maps", "", 0);
    }
}

/// MAP-2, MAP-5, MAP-8, MAP-10. Same record as the generated Rust runner's
/// `map_forms_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn map_forms_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("map_forms", "", 0);
    }
}

/// MAP-6, MAP-7, MAP-9, MAP-10. Same record as the generated Rust runner's
/// `maps_over_lists_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn map_lists_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("map_lists", "", 0);
    }
}

/// TYPE-9, TYPE-14, TYPE-15, TIME-9, CTRL-13. Same record as the generated Rust runner's
/// `nullables_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn nullables_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("nullables", "", 0);
    }
}

/// TYPE-10, TYPE-16e, TYPE-16f, CTRL-13. Same record as the generated Rust runner's
/// `lists_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn lists_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("lists", "", 0);
    }
}

/// ERR-2 to ERR-5, ERR-7, ERR-8, MAP-12. Same record as the generated Rust runner's
/// `captures_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn captures_on_the_sdk() {
    if sdk_named() {
        let root = workspace().join("crates/hgl_rust_driver/tests/goldens/captures");
        let [source, record] = ["captures.hgl", "captures.txt"].map(|name| root.join(name));
        same_record_on_the_sdk("captures", (&source, &record), "", 0);
    }
}

/// SOURCE-1 to SOURCE-4. Same record as the generated Rust runner's
/// `sources_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn sources_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("sources", "", 0);
        source_log_on_the_sdk();
    }
}

/// CAP-2, TIME-5. The messages of the generated Rust runner's
/// `a_source_logs_from_each_hook`, in their order.
fn source_log_on_the_sdk() {
    let golden = workspace().join("crates/hgl_rust_driver/tests/goldens/source_log.hgl");
    let source = fs::read_to_string(golden).unwrap();
    let run = printed_cases("records_source_log", "demo.source_log", &source, 1);
    // hgraph's log is on the standard output of a test program. Each line begins with a time.
    let said = run("told");
    let noted: Vec<_> = said
        .lines()
        .filter_map(|line| line.split_once("noted: "))
        .map(|(_, message)| message.trim_end())
        .collect();
    let expected = ["starts", "before the value", "after the value", "stops"];
    assert_eq!(noted, expected, "{said}");
}

/// ERR-17, SOURCE-2, SOURCE-3. The same lines and record as the generated Rust runner's
/// `a_failure_in_a_source_names_its_line`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn failures_in_a_source_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let said = golden_on_the_sdk("source_failures", "", 1);
    for line in [6, 10, 16] {
        let site = format!("source_failures.hgl:{line}\n");
        assert!(said.contains(&site), "{said}");
    }
}

/// RED-1 to RED-3, RED-5, RED-6, RED-9. Same record as the generated Rust runner's
/// `fixed_reductions_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn reductions_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("reductions", "", 0);
    }
}

/// FN-16, TIME-10, END-4, END-10, CTRL-13, MAP-10. Same record as the generated Rust
/// runner's `references_have_one_record_on_both_targets`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn references_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("references/references", "", 0);
    }
}

/// TIME-7, TIME-10, END-5, TYPE-16. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn keyed_parts_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("keyed", "", 0);
    }
}

/// TYPE-16c, FN-6, FN-15, COLL-5, COLL-11, EXPR-3. Same record as the generated Rust
/// runner's `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn collection_changes_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("changes", "", 0);
    }
}

/// END-3, ERR-14, TYPE-16, TST-5. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn composite_deltas_on_the_sdk() {
    if sdk_named() {
        let root = workspace().join("crates/hgl_rust_driver/tests/goldens/deltas");
        let [source, record] = ["deltas.hgl", "deltas.txt"].map(|name| root.join(name));
        same_record_on_the_sdk("deltas", (&source, &record), "", 0);
    }
}

/// FN-15, LIST-1, COLL-4, TYPE-16c. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn places_and_changes_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("places", "", 0);
    }
}

/// TST-5, TST-7, TST-16, EXPR-2, RUN-4. Same record as the generated Rust runner's
/// `recordings_match_the_sdk`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn recordings_on_the_sdk() {
    if sdk_named() {
        let root = workspace().join("crates/hgl_rust_driver/tests/goldens/recordings");
        let [source, record] = ["recordings.hgl", "hgraph.txt"].map(|file| root.join(file));
        same_record_on_the_sdk("recordings", (&source, &record), "", 0);
    }
}

/// FN-1, OPS-2, TYPE-14, UNIT-13. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn ordinary_values_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("ordinary", "", 0);
    }
}

/// TIME-1, TIME-7, TYPE-9, TYPE-16. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn entry_parts_on_the_sdk() {
    if sdk_named() {
        golden_on_the_sdk("entries", "", 0);
    }
}

/// TST-4, TYPE-2, LEX-11, LEX-12. Same record as the generated Rust runner's
/// `record_fixtures_match_hgraph`.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn temporal_records_on_the_sdk() {
    if sdk_named() {
        let root = workspace().join("crates/hgl_rust_driver/tests/goldens/temporal_records");
        let [source, record] = ["temporal_records.hgl", "hgraph.txt"].map(|file| root.join(file));
        same_record_on_the_sdk("temporal_records", (&source, &record), "", 0);
    }
}
