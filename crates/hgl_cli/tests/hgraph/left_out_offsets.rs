//! A `zoned_datetime` written without its offset (LEX-11, LEX-12): the run
//! finds it, and its log warns of a repeated or skipped local time and
//! states its zone data. The clocks are those of `temporal_tests.cpp`.

use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// The lines of `log` that hold `what`.
fn lines<'t>(log: &'t str, what: &str) -> Vec<&'t str> {
    log.lines().filter(|line| line.contains(what)).collect()
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn values_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("left-out-offset-values");
    let file = write(
        &root,
        "src/demo/left_out.hgl",
        concat!(
            "module demo.left_out\n",
            "const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n",
            "const later: zoned_datetime = opens + 1h\n",
            "const is_summer: bool = opens == @2026-09-03T09:30+01:00[Europe/London]\n",
            "const fn at(moment: zoned_datetime = @2026-10-25T01:30[Europe/London]) -> zoned_datetime => moment\n",
            "const fn rows() -> dict<zoned_datetime, i64> => {\n",
            "    @2026-09-03T09:00[Europe/London]: 1,\n",
            "    @2026-09-03T10:00[Europe/London]: 2,\n",
            "}\n",
            "const fn guarded(count: i64) -> i64\n",
            "    expect opens == @2026-09-03T10:30[Europe/London] raises \"numeric.out_of_range\" {\n",
            "    return count\n",
            "}\n",
            "fn echo(value: zoned_datetime) -> zoned_datetime => value\n",
            "test the_table {\n",
            "    assert is_summer\n",
            "    assert later == @2026-09-03T10:30+01:00[Europe/London]\n",
            "    assert at() == @2026-10-25T01:30+01:00[Europe/London]\n",
            "    assert @2026-03-29T01:30[Europe/London] == @2026-03-29T02:30+01:00[Europe/London]\n",
            "}\n",
            "test two_times_in_one_zone_are_two_keys {\n",
            "    let known = rows()\n",
            "    assert known[@2026-09-03T09:00+01:00[Europe/London]] == 1\n",
            "    assert known[@2026-09-03T10:00+01:00[Europe/London]] == 2\n",
            "}\n",
            "test a_condition_is_a_guard {\n",
            "    assert raises(\"numeric.out_of_range\") {\n",
            "        assert guarded(1) == 1\n",
            "    }\n",
            "}\n",
            "test a_cell_of_a_trace {\n",
            "    assert eval echo([@2026-09-03T09:30[Europe/London]]) == [opens]\n",
            "}\n",
            "test the_text_has_the_offset {\n",
            "    assert eval echo([@2026-10-25T01:30[Europe/London]]) == [opens]\n",
            "}\n",
            "test a_year_after_2037 {\n",
            "    assert @2050-07-01T09:30[Europe/London] == @2050-07-01T09:30+01:00[Europe/London]\n",
            "    assert @2050-01-01T09:30[Europe/London] == @2050-01-01T09:30+00:00[Europe/London]\n",
            "    assert @2050-10-30T01:30[Europe/London] == @2050-10-30T01:30+01:00[Europe/London]\n",
            "    assert @2050-03-27T01:30[Europe/London] == @2050-03-27T02:30+01:00[Europe/London]\n",
            "}\n",
            "test a_duration_over_a_clock_change_after_2037 {\n",
            "    assert @2050-03-26T12:00[Europe/London] + 24h == @2050-03-27T13:00+01:00[Europe/London]\n",
            "    assert @2050-10-29T12:00[Europe/London] + 24h == @2050-10-30T11:00+00:00[Europe/London]\n",
            "}\n",
        ),
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let (out, err) = (text(&output.stdout), text(&output.stderr));
    for test in [
        "the_table",
        "two_times_in_one_zone_are_two_keys",
        "a_condition_is_a_guard",
        "a_cell_of_a_trace",
        "a_year_after_2037",
        "a_duration_over_a_clock_change_after_2037",
    ] {
        let row = format!("passed   executable  demo.left_out::{test}");
        assert!(out.contains(&row), "{row}\n{out}\n{err}");
    }
    assert!(
        out.contains("FAILED   executable  demo.left_out::the_text_has_the_offset")
            && out.contains("2026-10-25T01:30:00+01:00[Europe/London]"),
        "{out}"
    );
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_log_of_a_run_warns_once_for_each_literal_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("left-out-offset-log");
    write(
        &root,
        "src/demo/left_out.hgl",
        concat!(
            "module demo.left_out\n",
            "fn choices(tick: i64) -> bool {\n",
            "    when {\n",
            "        let first = @2026-10-25T01:30[Europe/London]\n",
            "        let second = @2026-03-29T01:30[Europe/London]\n",
            "        return first == second\n",
            "    }\n",
            "}\n",
            "@suppress_warning(\"date_time.offset_chosen\")\n",
            "fn acknowledged(tick: bool) -> bool {\n",
            "    when { return @2026-10-25T02:15[Europe/Paris] == @2026-10-25T02:30[Europe/Paris] }\n",
            "}\n",
            "fn ticks() -> i64 {\n",
            "    for value in [1, 2, 3] { yield 1ms: value }\n",
            "}\n",
            "export fn zoned() -> bool => acknowledged(choices(ticks()))\n",
            "export fn unzoned() -> i64 => ticks()\n",
        ),
    );
    for application in ["zoned", "unzoned"] {
        write(
            &root,
            &format!("src/demo/{application}.hgl"),
            &format!(
                "application demo.left_out.{application}\n\nuse demo.left_out::{{{application}}}\n\neval {application}()\n"
            ),
        );
    }
    let sources = argument(&root.join("src"));
    let run = |application: &str| {
        let output = hgl_in(
            &[
                "run",
                &sources,
                "--target",
                "hgraph",
                "--application",
                application,
            ],
            &[],
            &[],
        );
        let log = format!("{}{}", text(&output.stdout), text(&output.stderr));
        assert_eq!(output.status.code(), Some(0), "{log}");
        assert!(log.contains("3 publications"), "{log}");
        log
    };
    let log = run("demo.left_out.zoned");
    let warnings = lines(&log, "date_time.offset_chosen");
    assert_eq!(warnings.len(), 2, "{log}");
    for (place, says) in [
        (
            "left_out.hgl:4:21: ",
            "`2026-10-25T01:30` occurs twice in `Europe/London`. The first is taken, `+01:00`. Write `+01:00` or `+00:00` after the time to say which",
        ),
        (
            "left_out.hgl:5:22: ",
            "`2026-03-29T01:30` does not occur in `Europe/London`: the clocks go forward. `2026-03-29T02:30+01:00` is taken",
        ),
    ] {
        let told = lines(&log, place);
        assert!(told.len() == 1 && told[0].ends_with(says), "{place}\n{log}");
    }
    assert_eq!(lines(&log, "zone data").len(), 1, "{log}");
    let log = run("demo.left_out.unzoned");
    assert!(lines(&log, "zone data").is_empty(), "{log}");
}
