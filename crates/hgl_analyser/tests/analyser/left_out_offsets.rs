//! The analyser against a `zoned_datetime` written without its offset
//! (LEX-11, LEX-12): its type, and that no value is known of it where the
//! program is compiled.
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{Checked, module};

const NONE: [&str; 0] = [];

fn checked(lines: &str) -> Checked {
    module(lines)
}

/// The one report of `source`, and that it says to write the offset.
fn says_to_write_the_offset(source: &str, finding: &str) {
    let checked = checked(source);
    assert_eq!(checked.summary(), [finding], "{source}");
    let message = &checked.findings[0].message;
    assert!(message.contains("write the offset"), "{message}");
}

#[test]
fn it_is_a_zoned_datetime_wherever_a_value_is() {
    // LEX-11: "with a zone, with an offset or without one, a
    // `zoned_datetime`". A constant, a default, a key and a trace's cell.
    let source = concat!(
        "const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n",
        "struct Quote { at: zoned_datetime = @2026-09-03T09:30[Europe/London] }\n",
        "const fn at(moment: zoned_datetime = @2026-09-03T09:30[Europe/London]) -> zoned_datetime => moment\n",
        "const fn same() -> bool => opens == @2026-09-03T09:30+01:00[Europe/London]\n",
        "const fn table() -> dict<zoned_datetime, i64> => {@2026-09-03T09:30[Europe/London]: 1}\n",
        "fn echo(value: zoned_datetime) -> zoned_datetime => value\n",
        "test t { assert eval echo([@2026-09-03T09:30[Europe/London]]) == [opens] }\n",
    );
    assert_eq!(checked(source).summary(), NONE);
    // Not a civil datetime.
    assert_eq!(
        checked("const at: civil_datetime = @2026-09-03T09:30[Europe/London]\n").summary(),
        ["m.hgl:2:28 type/type.mismatch EXPR-5"]
    );
}

#[test]
fn it_is_no_generic_value_argument() {
    // LEX-12: "It is no compile-time constant for a generic value
    // parameter (GEN-8c, `generic.argument_constant`)".
    let f = "const fn f<const D: zoned_datetime>() -> bool => true\n";
    says_to_write_the_offset(
        &format!("{f}const fn g() -> bool => f<@2026-09-03T09:30[Europe/London]>()\n"),
        "m.hgl:3:27 type/generic.argument_constant GEN-8",
    );
    // Held by a constant, and by a constant of that.
    says_to_write_the_offset(
        &format!(
            "{f}const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n\
             const again: zoned_datetime = opens\n\
             const fn g() -> bool => f<again>()\n"
        ),
        "m.hgl:5:27 type/generic.argument_constant GEN-8",
    );
    // With its offset it is one.
    let written =
        format!("{f}const fn g() -> bool => f<@2026-09-03T09:30+01:00[Europe/London]>()\n");
    assert_eq!(checked(&written).summary(), NONE);
}

#[test]
fn a_constant_computed_from_it_is_no_compile_time_constant() {
    // LEX-12: "A constant computed from it is worked out as the program
    // runs" (hgl_spec#584): by an operator, by a call, and by a call of a
    // function that writes one.
    let given = "const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n";
    for (setup, value) in [
        ("", "opens == @2026-09-03T09:30+01:00[Europe/London]"),
        (
            "const fn late(at: zoned_datetime) -> bool => at == at\n",
            "late(opens)",
        ),
        ("const fn late() -> bool => opens == opens\n", "late()"),
    ] {
        let lines = setup.lines().count();
        let flag = format!("{given}{setup}const flag: bool = {value}\n");
        assert_eq!(checked(&flag).summary(), NONE, "{flag}");
        says_to_write_the_offset(
            &format!(
                "{flag}const fn f<const B: bool>() -> bool => B\nconst fn g() -> bool => f<flag>()\n"
            ),
            &format!(
                "m.hgl:{}:27 type/generic.argument_constant GEN-8",
                5 + lines
            ),
        );
        says_to_write_the_offset(
            &format!(
                "{flag}const fn g(b: bool) -> i64 {{\n    switch b {{\n        case flag: return 1\n        \
                 default: return 2\n    }}\n}}\n"
            ),
            &format!("m.hgl:{}:14 type/switch.label_constant CTRL-12", 6 + lines),
        );
    }
    let count = format!(
        "{given}const fn count(at: zoned_datetime) -> i64 => 2\nconst n: i64 = count(opens)\n"
    );
    says_to_write_the_offset(
        &format!("{count}fn f(xs: list<i64, n>) -> i64 => xs[0]\n"),
        "m.hgl:5:20 type/list.size TYPE-10",
    );
    says_to_write_the_offset(
        &format!("{count}fn f(xs: rolling_window<i64, n>) -> bool => true\n"),
        "m.hgl:5:30 type/rolling_window.size_kind TYPE-11",
    );
}

/// GEN-2d.7: a dependent default with no compile-time value is the
/// sole rejection, regardless of whether the requirement reads it.
#[test]
fn a_generic_default_with_no_compile_time_value_precedes_requires() {
    for requires in ["", " requires !(size == 3)", " requires size != 3"] {
        let source = format!(
            "const opens: zoned_datetime = @2026-01-01T09:00[Europe/London]\n\
             const hour: i64 = opens.hour\n\
             const fn shifted<const a: i64, const size: i64 = a + hour>() -> i64{requires} => size\n\
             test t {{ assert shifted<1>() == 10 }}\n",
        );
        let checked = checked(&source);
        assert_eq!(
            checked.summary(),
            ["m.hgl:5:17 type/generic.argument_constant GEN-8"],
            "{requires}: {}",
            checked.report
        );
    }
}

/// GEN-2d.7: a default can depend on its type without reading a parameter.
#[test]
fn a_generic_defaults_type_can_make_it_dependent() {
    let checked = checked(concat!(
        "const opens: zoned_datetime = @2026-01-01T09:00[Europe/London]\n",
        "const hour: i64 = opens.hour\n",
        "const fn shifted<T, const size: T = hour>() -> T => size\n",
        "test t { assert shifted<i64>() == 10 }\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:17 type/generic.argument_constant GEN-8"],
        "{}",
        checked.report
    );
}

/// GEN-2d.7, EXPR-6: a skipped read of a caller parameter cannot
/// defer the rejection of a default that already gives no constant.
#[test]
fn a_skipped_generic_read_does_not_defer_a_default_diagnostic() {
    let checked = checked(concat!(
        "const opens: zoned_datetime = @2026-01-01T09:00[Europe/London]\n",
        "const hour: i64 = opens.hour\n",
        "const fn shifted<const a: i64, const flag: bool, const size: bool = (a + hour == 3) || (false && flag)>() -> bool => size\n",
        "const fn forward<const flag: bool>() -> bool => shifted<1, flag>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:49 type/generic.argument_constant GEN-8"],
        "{}",
        checked.report
    );
}

#[test]
fn a_struct_that_holds_it_is_unknown_and_its_other_parts_are_not() {
    let given = concat!(
        "struct Quote {\n",
        "    at: zoned_datetime = @2026-09-03T09:30[Europe/London]\n",
        "    width: i64 = 3\n",
        "}\n",
        "const fn f<const Q: Quote>() -> i64 => 1\n",
        "const fn w<const N: i64>() -> i64 => N\n",
    );
    for value in [
        "Quote()",
        "{width: 4}",
        "Quote(at: @2026-10-25T01:30[Europe/London])",
    ] {
        let quote = format!("{given}const q: Quote = {value}\n");
        says_to_write_the_offset(
            &format!("{quote}const fn g() -> i64 => f<q>()\n"),
            "m.hgl:9:26 type/generic.argument_constant GEN-8",
        );
        let part = format!("{quote}const fn g() -> i64 => w<q.width>()\n");
        assert_eq!(checked(&part).summary(), NONE, "{part}");
    }
    // The default is not used, so nothing is left out.
    let written =
        format!("{given}const q: Quote = Quote(at: @2026-09-03T09:30+01:00[Europe/London])\n");
    let source = format!("{written}const fn g() -> i64 => f<q>()\n");
    assert_eq!(checked(&source).summary(), NONE);
}

/// LEX-9, LEX-12, TYPE-5, GEN-8c: the default without an offset is
/// consulted only when the reserved-word field is omitted.
#[test]
fn a_keyed_keyword_field_can_override_a_default_without_an_offset() {
    let given = concat!(
        "struct Quote {\n",
        "    if: zoned_datetime = @2026-09-03T09:30[Europe/London]\n",
        "    width: i64\n",
        "}\n",
        "const fn f<const Q: Quote>() -> i64 => 1\n",
    );
    let read = "const fn g() -> i64 => f<q>()\n";
    let supplied = format!(
        "{given}const q: Quote = {{if: @2026-09-03T09:30+01:00[Europe/London], width: 4}}\n{read}"
    );
    assert_eq!(checked(&supplied).summary(), NONE, "{supplied}");
    says_to_write_the_offset(
        &format!("{given}const q: Quote = {{width: 4}}\n{read}"),
        "m.hgl:8:26 type/generic.argument_constant GEN-8",
    );
}

#[test]
fn it_is_not_seen_to_be_another_key_or_member() {
    // LEX-12: "it is not seen to be the same as another key or member
    // (EXPR-9)", and two times in one zone are two values.
    let keys = |first: &str, second: &str| {
        checked(&format!(
            "const fn d() -> dict<zoned_datetime, i64> => {{{first}: 1, {second}: 2}}\n\
             const fn s() -> set<zoned_datetime> => {{{first}, {second}}}\n"
        ))
        .summary()
    };
    let nine = "@2026-09-03T09:00[Europe/London]";
    let ten = "@2026-09-03T10:00[Europe/London]";
    let written = "@2026-09-03T09:00+01:00[Europe/London]";
    assert_eq!(keys(nine, ten), NONE);
    assert_eq!(keys(nine, nine), NONE);
    assert_eq!(keys(nine, written), NONE);
    assert_eq!(keys(written, written).len(), 2);
}

#[test]
fn a_failure_in_a_constant_computed_from_it_is_the_runs() {
    // LEX-12: "a failure there is an execution failure", no
    // `constant.failure` (UNIT-13).
    let source = concat!(
        "const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n",
        "const later: zoned_datetime = opens + 2562047788h\n",
    );
    assert_eq!(checked(source).summary(), NONE);
}
