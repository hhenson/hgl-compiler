//! The hgraph target against the filters core writes in HGL (FILT-1 to
//! FILT-6), `abs` and calendar operations (NUM-13, TEN-10 to TEN-12): a
//! program that calls them with no `use` is written whole. What they
//! publish is checked by core's own cases, which `hgl_build_tool
//! check-core` runs.

use super::{Emitted, emit_with};

/// [`emit_with`] for a runtime library that defines every native: which
/// natives it provides is not what is checked here.
fn emit(source: &str) -> Emitted {
    emit_with(&[("demo.filters.hgl", source)], &|_| true)
}

/// FILT-1, FILT-2, FILT-3 and FILT-4: `ok_value` and `err_value` of a
/// connection of a result are written. FILT-6: so are `ok_value` of a
/// success that may hold null, and `not_null` of an `i64?`, which is its
/// own atomic (TYPE-9), and of a result where a T is expected.
#[test]
fn the_filters_of_core_are_written() {
    let emitted = emit(concat!(
        "module demo.filters\n",
        "fn quote(x: i64) -> result<i64, error> {\n",
        "    when {\n",
        "        if x < 0 { return err(error(message: \"negative\")) }\n",
        "        return ok(x)\n",
        "    }\n",
        "}\n",
        "fn found(x: i64) -> result<i64?, error> {\n",
        "    when {\n",
        "        if x == 0 { return ok(null) }\n",
        "        return ok(x)\n",
        "    }\n",
        "}\n",
        "const fn text(problem: error) -> str => problem.message\n",
        "fn prices(x: i64) -> i64 => ok_value(quote(x))\n",
        "fn problems(x: i64) -> str => text(err_value(quote(x)))\n",
        "fn stored(x: i64) -> i64? => ok_value(found(x))\n",
        "fn paid(p: i64?) -> i64 => not_null(p)\n",
        "fn paid_result(x: i64) -> i64 => not_null(quote(x))\n",
        "test filters {\n",
        "    assert eval prices([5, -1, 7]) == [5, _, 7]\n",
        "    assert eval problems([5, -1, 7]) == [_, \"negative\", _]\n",
        "    assert eval stored([5, 0]) == [5, null]\n",
        "    assert eval paid([null, 5]) == [_, 5]\n",
        "    assert eval paid_result([5, -1]) == [5, _]\n",
        "}\n",
    ));
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("filters"), None);
}

/// FILT-5: `not_null` of a `T?` whose T has parts passes each change on
/// through a list of one, for a set, a dictionary and a growing list (#2587).
#[test]
fn a_filter_of_a_nullable_collection_is_written() {
    for (ty, cell) in [
        ("set<i64>", "{1,}"),
        ("dict<str, i64>", "{\"a\": 1}"),
        ("list<i64>", "[1]"),
    ] {
        let emitted = emit(&format!(
            concat!(
                "module demo.filters\n",
                "fn held(p: {ty}?) -> {ty} => not_null(p)\n",
                "test collection {{\n",
                "    assert eval held([{cell}, null]) == [{cell}, _]\n",
                "}}\n",
            ),
            ty = ty,
            cell = cell
        ));
        assert!(emitted.reported.is_empty(), "{ty}: {:?}", emitted.reported);
        assert_eq!(emitted.blocked("collection"), None, "{ty}");
    }
}

/// NUM-13: `abs` of each type core has a candidate for. TEN-10: month ends.
/// TEN-11 and TEN-12: weekdays of dates and datetimes, including a
/// zoned instant whose local date differs from UTC, and weekday numbers.
#[test]
fn the_size_and_the_weekday_of_core_are_written() {
    let emitted = emit(concat!(
        "module demo.filters\n",
        "fn size(x: f64) -> f64 => abs(x)\n",
        "fn weekday(day: date) -> DayOfWeek => day_of_week(day)\n",
        "test sizes {\n",
        "    assert abs(-3) == 3\n",
        "    assert abs(-90s) == 90s\n",
        "    assert eval size([-1.5]) == [1.5]\n",
        "}\n",
        "test weekdays {\n",
        "    assert end_of_month(@2024-02-01) == @2024-02-29\n",
        "    assert end_of_month(@2026-09-06T00:30) == @2026-09-30T00:30\n",
        "    assert end_of_month(@2026-09-06T00:30+01:00) == @2026-09-30T23:30Z\n",
        "    assert day_of_week(@2026-09-06T00:30+01:00[Europe/London]) == DayOfWeek.sunday\n",
        "    assert eval weekday([@2024-02-29]) == [DayOfWeek.thursday]\n",
        "    assert day_of_week(@2026-09-06T00:30) == DayOfWeek.sunday\n",
        "    assert day_of_week(@2026-09-06T00:30+01:00) == DayOfWeek.saturday\n",
        "    assert convert<i64>(DayOfWeek.monday) == 1\n",
        "}\n",
    ));
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("sizes"), None);
    assert_eq!(emitted.blocked("weekdays"), None);
}
