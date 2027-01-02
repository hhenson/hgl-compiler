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

/// `source` has only operators that no candidate takes, all at line `line`.
fn says_no_candidate_takes_it(source: &str, line: usize) {
    let checked = checked(source);
    let found = checked.summary();
    let at = format!("m.hgl:{line}:");
    assert!(
        !found.is_empty()
            && (found.iter()).all(|found| {
                found.starts_with(&at) && found.contains(" operator/operator.no_candidate ")
            }),
        "{source}{}",
        checked.report
    );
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

/// The constants of the cases below: `hour` has no value where the program
/// is compiled.
const HOUR: &str = concat!(
    "const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n",
    "const hour: i64 = opens.hour\n",
);

/// `source` after [`HOUR`] gives `expected`, and nothing where `opens` is
/// written with its offset.
fn only_without_the_offset(source: &str, expected: &[&str]) {
    let source = format!("{HOUR}{source}");
    let without = checked(&source);
    assert_eq!(without.summary(), expected, "{source}{}", without.report);
    let written = source.replace("09:30[", "09:30+01:00[");
    let with = checked(&written);
    assert_eq!(with.summary(), NONE, "{written}{}", with.report);
}

#[test]
fn a_constant_computed_through_an_operators_implementation_is_none() {
    // LEX-12 (#2576): the literal is in the candidate the call selects.
    let source = concat!(
        "operator opening() -> i64\n",
        "impl const fn opening() -> i64 => @2026-09-03T09:30[Europe/London].hour\n",
        "const H: i64 = opening()\n",
        "const fn pick<const n: i64>() -> i64 => n\n",
        "const fn example() -> i64 => pick<H>()\n",
    );
    says_to_write_the_offset(source, "m.hgl:6:35 type/generic.argument_constant GEN-8");
    let written = source.replace("09:30[", "09:30+01:00[");
    assert_eq!(checked(&written).summary(), NONE);
    // Through a function, a constant and a symbol's candidate.
    let source = concat!(
        "struct Money { cents: i64 }\n",
        "impl const fn add_(lhs: Money, rhs: Money) -> Money =>\n",
        "    Money(cents: @2026-09-03T09:30[Europe/London].hour)\n",
        "const fn sum(a: Money, b: Money) -> i64 => (a + b).cents\n",
        "const total: i64 = sum(Money(cents: 1), Money(cents: 2))\n",
        "const again: i64 = total\n",
        "const fn pick<const n: i64>() -> i64 => n\n",
        "const fn example() -> i64 => pick<again>()\n",
    );
    says_to_write_the_offset(source, "m.hgl:9:35 type/generic.argument_constant GEN-8");
    let written = source.replace("09:30[", "09:30+01:00[");
    assert_eq!(checked(&written).summary(), NONE);
}

#[test]
fn a_candidate_the_call_cannot_select_leaves_the_constant_known() {
    // GEN-5: only what the call may select is followed. One candidate of
    // each operator writes such a literal.
    let source = |initialiser: &str| {
        format!(
            concat!(
                "struct Shop {{ id: i64 }}\n",
                "struct Till {{ id: i64 }}\n",
                "operator opening<T>(x: T) -> i64\n",
                "impl const fn opening<T>(x: T) -> i64 => @2026-09-03T09:30[Europe/London].hour\n",
                "impl const fn opening(x: str) -> i64 => 1\n",
                "impl const fn opening(x: Shop) -> i64 => 2\n",
                "operator made<O>() -> O\n",
                "impl const fn made() -> i64 => 3\n",
                "impl const fn made() -> zoned_datetime => @2026-09-03T09:30[Europe/London]\n",
                "impl const fn add_(lhs: Till, rhs: Till) -> i64 => @2026-09-03T09:30[Europe/London].hour\n",
                "impl const fn add_(lhs: Shop, rhs: Shop) -> i64 => 4\n",
                "const shop: Shop = Shop(id: 1)\n",
                "const H: i64 = {}\n",
                "const fn pick<const n: i64>() -> i64 => n\n",
                "const fn example() -> i64 => pick<H>()\n",
            ),
            initialiser
        )
    };
    for known in [
        "opening(\"a\")",
        "opening(shop)",
        "opening(Shop(id: 1))",
        // CTRL-10 (#4150): an `if` has the one type of its branches, and a
        // block that of its last expression.
        "opening(if true { \"a\" } else { \"b\" })",
        "opening((if true { \"a\" } else if false { \"b\" } else { (\"c\") }))",
        "opening(if true { shop } else { Shop(id: 2) })",
        "opening({ \"a\" })",
        "made()",
        "shop + shop",
    ] {
        let source = source(known);
        let checked = checked(&source);
        assert_eq!(checked.summary(), NONE, "{known}: {}", checked.report);
    }
    for unknown in [
        "opening(1)",
        "opening(Till(id: 1))",
        "opening(if true { 1 } else { 2 })",
        "opening(if true { Till(id: 1) } else { Till(id: 2) })",
        // GEN-5k: with no `else` it is a `str?`, which `T` takes whole.
        "opening(if true { \"a\" })",
        "Till(id: 1) + Till(id: 2)",
    ] {
        says_to_write_the_offset(
            &source(unknown),
            "m.hgl:16:35 type/generic.argument_constant GEN-8",
        );
    }
}

#[test]
fn it_is_no_tuples_index() {
    // EXPR-7, LEX-12: the index selects the element's type.
    let given = concat!(
        "const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\n",
        "const same: bool = opens == @2026-09-03T09:30+01:00[Europe/London]\n",
        "const one: i64 = if same { 1 } else { 0 }\n",
    );
    says_to_write_the_offset(
        &format!("{given}const fn at(t: tuple<i64, str>) -> str => t[one]\n"),
        "m.hgl:5:45 type/tuple.index EXPR-7",
    );
    // Beside it, the generic value argument that was one already.
    says_to_write_the_offset(
        &format!(
            "{given}const fn sized<T, const size: i64>(value: T) -> list<T, size> => \
             [for i in 0..<size: value]\n\
             const fn direct() -> f64 => sized<f64, one>(1.0)[0]\n"
        ),
        "m.hgl:6:40 type/generic.argument_constant GEN-8",
    );
    // A list's elements have one type, so its index may be found as the
    // program runs (hgl_spec#600).
    only_without_the_offset(
        "const fn at(xs: list<f64, 3>) -> f64 => xs[hour - 9]\n",
        &[],
    );
    let source = format!("{HOUR}const fn at(xs: list<f64, 3>) -> f64 => xs[hour]\n");
    assert_eq!(checked(&source).summary(), NONE);
}

#[test]
fn it_is_no_enum_members_number() {
    // TYPE-7: reported at the number, and not at the member after it.
    only_without_the_offset(
        "enum Level { low = hour, high }\n",
        &["m.hgl:4:20 type/enum.value TYPE-7"],
    );
    says_to_write_the_offset(
        "enum Level { low = @2026-09-03T09:30[Europe/London].hour, high }\n",
        "m.hgl:2:20 type/enum.value TYPE-7",
    );
}

#[test]
fn a_generic_default_that_no_call_decides_is_reported_where_it_is_written() {
    // GEN-2d, LEX-12: once, at the default, and none at a call.
    for rest in [
        "",
        "const fn called() -> i64 => n()\nconst fn given() -> i64 => n<3>()\n",
    ] {
        only_without_the_offset(
            &format!("const fn n<const size: i64 = hour>() -> i64 => size\n{rest}"),
            &["m.hgl:4:30 type/generic.argument_constant GEN-8"],
        );
        // ERR-9: nor does its `requires` report it again.
        says_to_write_the_offset(
            &format!("{HOUR}const fn n<const s: i64 = hour>() -> i64 requires s != 4 => s\n{rest}"),
            "m.hgl:4:27 type/generic.argument_constant GEN-8",
        );
    }
    for rest in [
        "",
        "const fn bare(s: S) -> i64 => s.x\nconst fn built() -> i64 => S(x: 1).x\n",
    ] {
        only_without_the_offset(
            &format!("struct S<const size: i64 = hour> {{ x: i64 }}\n{rest}"),
            &["m.hgl:4:28 type/generic.argument_constant GEN-8"],
        );
    }
    // A literal, and one that only reads a part of it.
    for (ty, default) in [
        ("zoned_datetime", "@2026-09-03T09:30[Europe/London]"),
        ("i64", "@2026-09-03T09:30[Europe/London].hour"),
    ] {
        for rest in ["", "const fn called() -> bool => n()\n"] {
            let source =
                format!("const fn n<const at: {ty} = {default}>() -> bool => true\n{rest}");
            let column = 25 + ty.len();
            says_to_write_the_offset(
                &source,
                &format!("m.hgl:2:{column} type/generic.argument_constant GEN-8"),
            );
        }
    }
}

#[test]
fn a_generic_default_that_a_call_decides_is_reported_at_the_call() {
    // GEN-2d, item 7: at the name called, and that is the one report,
    // though the `requires` would not hold either (hgl_spec#621).
    only_without_the_offset(
        concat!(
            "const fn n<const a: i64, const size: i64 = a + hour>() -> i64 => size\n",
            "const fn called() -> i64 => n<1>()\n",
        ),
        &["m.hgl:5:29 type/generic.argument_constant GEN-8"],
    );
    let failed = checked(concat!(
        "const hour: i64 = @2026-09-03T09:30[Europe/London].hour\n",
        "const fn shifted<const a: i64, const size: i64 = a + hour>() -> i64 \
         requires a == 2 && size != 3 => size\n",
        "const fn called() -> i64 => shifted<1>()\n",
    ));
    assert_eq!(
        failed.summary(),
        ["m.hgl:4:29 type/generic.argument_constant GEN-8"],
        "{}",
        failed.report
    );
    // Of a struct that is written without its arguments.
    only_without_the_offset(
        concat!(
            "struct S<const a: i64 = 1, const size: i64 = a + hour> { x: i64 }\n",
            "const fn read(s: S) -> i64 => s.x\n",
        ),
        &["m.hgl:5:18 type/generic.argument_constant GEN-8"],
    );
}

/// GEN-2d.7, GEN-8c, GEN-15b: a required default rejects the use before
/// a requirement can reject the struct or pass over a candidate.
#[test]
fn a_required_default_precedes_the_requirement() {
    only_without_the_offset(
        concat!(
            "struct Shifted<const a: i64 = 1, const size: i64 = a + hour> ",
            "requires !(size == 3) { x: i64 }\n",
            "const fn read(s: Shifted) -> i64 => s.x\n",
        ),
        &["m.hgl:5:18 type/generic.argument_constant GEN-8"],
    );
    for fallback in ["", "impl const fn op<T>(x: T) -> i64 => 0\n"] {
        only_without_the_offset(
            &format!(
                "operator op<T>(x: T) -> i64\n\
                 impl const fn op<const a: i64, const size: i64 = a + hour>(x: list<i64, a>) -> i64 requires !(size == 3) => size\n\
                 {fallback}const fn called() -> i64 => op([10])\n"
            ),
            &[if fallback.is_empty() {
                "m.hgl:6:29 type/generic.argument_constant GEN-8"
            } else {
                "m.hgl:7:29 type/generic.argument_constant GEN-8"
            }],
        );
    }
}

/// An operator with two candidates, of which the first has a default that adds
/// `hour` to what the call gives, and `requires` as its requirement.
fn wide(hour: &str, requires: &str) -> String {
    format!(
        concat!(
            "operator wide<T, const a: i64>(x: T) -> i64\n",
            "impl const fn wide<T, const a: i64, const size: i64 = a + {}>(x: T) -> i64{} => size\n",
            "impl const fn wide<const a: i64>(x: i64) -> i64 => 0\n",
        ),
        hour, requires
    )
}

#[test]
fn a_candidates_default_that_a_call_decides_rejects_the_call() {
    // GEN-2d, item 7: the candidate that fits must not take the call from
    // one whose admission reads such a default (hgl_spec#605).
    let wide = |requires: &str| wide("hour", requires);
    let read = wide(" requires size != 3");
    only_without_the_offset(
        &format!("{read}const fn called() -> i64 => wide(1, a: 1)\n"),
        &["m.hgl:7:29 type/generic.argument_constant GEN-8"],
    );
    // EXPR-6: `||` skips the read, and the other candidate is selected.
    let skipped = wide(" requires a == 1 || size != 3");
    only_without_the_offset(
        &format!("{skipped}const fn called() -> i64 => wide(1, a: 1)\n"),
        &[],
    );
    // One that admission does not read rejects only where it is selected.
    let unread = wide("");
    only_without_the_offset(
        &format!("{unread}const fn called() -> i64 => wide(1, a: 1)\n"),
        &[],
    );
    only_without_the_offset(
        &format!("{unread}const fn called() -> i64 => wide(\"b\", a: 1)\n"),
        &["m.hgl:7:29 type/generic.argument_constant GEN-8"],
    );
}

#[test]
fn a_requirement_that_compares_it_is_not_told() {
    // GEN-3: kept as they are (hgl_spec#584).
    for (requires, expected) in [
        (
            "a == hour",
            &["m.hgl:5:29 constraint/requires.unmet GEN-3"][..],
        ),
        (
            "!(a == hour)",
            &["m.hgl:5:29 constraint/requires.unmet GEN-3"],
        ),
        (
            "a in {hour, 3}",
            &["m.hgl:5:29 constraint/requires.unmet GEN-3"],
        ),
        ("a == 9 || a == hour", &[]),
    ] {
        let source = format!(
            "{HOUR}const fn n<const a: i64>() -> i64 requires {requires} => a\n\
             const fn called() -> i64 => n<9>()\n"
        );
        let checked = checked(&source);
        assert_eq!(
            checked.summary(),
            expected,
            "{requires}: {}",
            checked.report
        );
    }
    says_to_write_the_offset(
        &format!("{HOUR}fn f(xs: rolling_window<f64, hour>) -> bool => true\n"),
        "m.hgl:4:30 type/rolling_window.size_kind TYPE-11",
    );
}

#[test]
fn both_branches_on_it_are_checked_in_a_loop_over_a_structs_fields() {
    // Kept as it is (hgl_spec#600): a known condition checks only the
    // branch taken for each field.
    let total = concat!(
        "struct Book { size: i64 }\n",
        "const fn total(book: Book) -> i64 {\n",
        "    var sum = 0\n",
        "    for name, size in book {\n",
        "        if hour == 9 { sum += size } else { sum += name }\n",
        "    }\n",
        "    return sum\n",
        "}\n",
    );
    assert_eq!(
        checked(&format!("{HOUR}{total}")).summary(),
        ["m.hgl:8:49 operator/operator.no_candidate OPS-1"]
    );
    let known = format!("const hour: i64 = 9\n{total}");
    assert_eq!(checked(&known).summary(), NONE);
}

#[test]
fn a_default_a_generic_caller_hands_on_is_rejected_too() {
    // GEN-2d, item 7: whatever `M` is, the sum is no compile-time constant.
    only_without_the_offset(
        concat!(
            "operator wide<T, const a: i64>(x: T) -> i64\n",
            "impl const fn wide<T, const a: i64, const size: i64 = a + hour>(x: T) -> i64 \
             requires size != 3 => size\n",
            "impl const fn wide<const a: i64>(x: i64) -> i64 => 0\n",
            "const fn outer<const M: i64>() -> i64 => wide(1, a: M)\n",
            "const fn called() -> i64 => outer<1>()\n",
        ),
        &["m.hgl:7:42 type/generic.argument_constant GEN-8"],
    );
}

#[test]
fn a_default_that_writes_the_literal_is_judged_as_one_that_names_it() {
    // GEN-2d, items 7 and 8: the literal has no name to go by.
    let hour = "@2026-09-03T09:30[Europe/London].hour";
    let both = |source: &str, finding: &str| {
        says_to_write_the_offset(source, finding);
        let written = source.replace("09:30[", "09:30+01:00[");
        let with = checked(&written);
        assert_eq!(with.summary(), NONE, "{written}{}", with.report);
    };
    let wide = |requires: &str| wide(hour, requires);
    let call = "const fn called() -> i64 => wide(1, a: 1)\n";
    let at_call = "m.hgl:5:29 type/generic.argument_constant GEN-8";
    both(&format!("{}{call}", wide(" requires size != 3")), at_call);
    // Not read by the admission, so the other candidate is selected.
    assert_eq!(checked(&format!("{}{call}", wide(""))).summary(), NONE);
    says_to_write_the_offset(
        &format!(
            "{}const fn called() -> i64 => wide(\"b\", a: 1)\n",
            wide("")
        ),
        at_call,
    );
    // Of a function, and of a struct written without its arguments.
    says_to_write_the_offset(
        &format!(
            "const fn n<const a: i64, const size: i64 = a + {hour}>() -> i64 => size\n\
             const fn called() -> i64 => n<1>()\n"
        ),
        "m.hgl:3:29 type/generic.argument_constant GEN-8",
    );
    says_to_write_the_offset(
        &format!(
            "struct S<const a: i64 = 1, const size: i64 = a + {hour}> {{ x: i64 }}\n\
             const fn read(s: S) -> i64 => s.x\n"
        ),
        "m.hgl:3:18 type/generic.argument_constant GEN-8",
    );
    // One that no call decides is reported once, whatever reads it.
    both(
        "const fn n<const at: zoned_datetime = @2026-09-03T09:30[Europe/London]>() -> bool \
         requires at != @2026-09-03T09:30+02:00[Europe/Paris] => true\n\
         const fn called() -> bool => n()\n",
        "m.hgl:2:39 type/generic.argument_constant GEN-8",
    );
    both(
        "operator seen<T>(x: T) -> bool\n\
         impl const fn seen<T, const at: zoned_datetime = @2026-09-03T09:30[Europe/London]>(x: T) \
         -> bool => true\n\
         const fn called() -> bool => seen(1)\n",
        "m.hgl:3:50 type/generic.argument_constant GEN-8",
    );
}

#[test]
fn a_nullable_argument_is_of_no_exact_type() {
    // GEN-5k: the candidate that takes the `i64?` whole is selected before
    // the one that reads its i64.
    for whole in ["<T>(limit: T)", "(limit: i64?)"] {
        says_to_write_the_offset(
            &format!(
                "operator noted<A>(limit: A) -> i64\n\
                 impl const fn noted{whole} -> i64 => @2026-09-03T09:30[Europe/London].hour\n\
                 impl const fn noted(limit: i64) -> i64 => 1\n\
                 const limit: i64? = 3\n\
                 const H: i64 = noted(limit)\n\
                 const fn pick<const n: i64>() -> i64 => n\n\
                 const fn example() -> i64 => pick<H>()\n"
            ),
            "m.hgl:8:35 type/generic.argument_constant GEN-8",
        );
    }
}

#[test]
fn a_labelled_generic_argument_asks_for_the_candidate_that_has_it() {
    // GEN-8: `rate` names no ordinary parameter of the operator.
    let source = |call: &str| {
        format!(
            "operator score<T, const rate: f64>(x: T) -> i64\n\
             impl const fn score<T, const rate: f64 = 1.0>(x: T) -> i64 => \
             @2026-09-03T09:30[Europe/London].hour\n\
             impl const fn score(x: bool) -> i64 => 2\n\
             const H: i64 = {call}\n\
             const fn pick<const n: i64>() -> i64 => n\n\
             const fn example() -> i64 => pick<H>()\n"
        )
    };
    for call in ["score(true, rate: 1)", "score<bool, 1.0>(true)"] {
        says_to_write_the_offset(
            &source(call),
            "m.hgl:7:35 type/generic.argument_constant GEN-8",
        );
    }
    // With none written, the candidate of exactly a `bool` takes the call.
    assert_eq!(checked(&source("score(true)")).summary(), NONE);
}

#[test]
fn only_the_candidates_a_reader_sees_are_followed() {
    // TST-1, UNIT-13: a module constant keeps its production candidate
    // wherever it is read, while a test's own constant follows the test's
    // candidate.
    let source = |own: &str, test: &str, reader: &str| {
        format!(
            "operator opening<T>(x: T) -> i64\n\
             impl const fn opening<T>(x: T) -> i64 => {own}\n\
             const H: i64 = opening(1)\n\
             const fn pick<const n: i64>() -> i64 => n\n\
             {reader}\
             test t {{\n    impl const fn opening(x: i64) -> i64 => {test}\n    \
             const TH: i64 = opening(1)\n    \
             assert pick<H>() > 0\n    \
             assert pick<TH>() > 0\n}}\n"
        )
    };
    let hour = "@2026-09-03T09:30[Europe/London].hour";
    let ordinary = "const fn example() -> i64 => pick<H>()\n";
    let seen = checked(&source("1", hour, ordinary));
    assert_eq!(
        seen.summary(),
        ["m.hgl:11:17 type/generic.argument_constant GEN-8"],
        "{}",
        seen.report
    );
    // The module's constant stays unvalued in the test too, while the test's
    // own constant selects the test's more specific candidate.
    let hidden = checked(&source(hour, "1", ordinary));
    assert_eq!(
        hidden.summary(),
        [
            "m.hgl:6:35 type/generic.argument_constant GEN-8",
            "m.hgl:10:17 type/generic.argument_constant GEN-8",
        ],
        "{}",
        hidden.report
    );
}

#[test]
fn an_inherited_default_goes_by_what_the_operators_parameters_are_given() {
    // GEN-6g, GEN-2d.7: the default is the operator's, and names its
    // parameters. The candidate declares `flag` too, or leaves it out.
    let skipped = |guard: &str, own: &str, flag: bool| {
        format!(
            concat!(
                "operator wide<T, const flag: bool, const on: bool = {}>(x: T) -> i64\n",
                "impl const fn wide<T{}, const on: bool>(x: T) -> i64 requires on || !on => 1\n",
                "impl const fn wide(x: i64) -> i64 => 0\n",
                "const fn called() -> i64 => wide(1, flag: {})\n",
            ),
            guard, own, flag
        )
    };
    for own in [", const flag: bool", ""] {
        for guard in [
            "flag && hour == 9",
            "!(!flag || hour == 9)",
            "flag && @2026-09-03T09:30[Europe/London] == @2026-09-03T09:30+01:00[Europe/London]",
        ] {
            only_without_the_offset(
                &skipped(guard, own, true),
                &["m.hgl:7:29 type/generic.argument_constant GEN-8"],
            );
            only_without_the_offset(&skipped(guard, own, false), &[]);
        }
    }
}

#[test]
fn a_side_that_may_be_skipped_is_judged_in_the_instance() {
    // Under another operator too.
    judged_in_the_instance(&[
        "flag || hour == 9",
        "!(flag || hour == 9)",
        "(flag || hour == 9) == true",
    ]);
}

#[test]
fn a_literal_that_may_be_skipped_is_judged_in_the_instance() {
    // The literal has no name to hold the side by.
    let at = "@2026-09-03T09:30[Europe/London] == @2026-09-03T09:30+01:00[Europe/London]";
    judged_in_the_instance(&[
        &format!("flag || ({at})"),
        &format!("!(flag || {at})"),
        &format!("flag || (!flag && {at})"),
    ]);
}

/// EXPR-6: `flag`, where true, skips the literal that each of `guards` reads,
/// and an instance of `outer` decides `flag`.
fn judged_in_the_instance(guards: &[&str]) {
    for guard in guards {
        let source = |body: &str, flag: bool| {
            format!(
                concat!(
                    "operator wide<T, const flag: bool>(x: T) -> i64\n",
                    "impl const fn wide<T, const flag: bool, const on: bool = {0}>(x: T) -> i64 => 1\n",
                    "const fn n<const flag: bool, const on: bool = {0}>() -> i64 => 1\n",
                    "const fn outer<const F: bool>() -> i64 => {1}\n",
                    "const fn called() -> i64 => outer<{2}>()\n",
                ),
                guard, body, flag
            )
        };
        for body in ["wide(1, flag: F)", "n<F>()"] {
            only_without_the_offset(&source(body, true), &[]);
            only_without_the_offset(
                &source(body, false),
                &["m.hgl:8:29 type/generic.argument_constant GEN-8"],
            );
        }
        // One that admission reads, where the call gives `flag`.
        let read =
            source("0", true).replace(">(x: T) -> i64 =>", ">(x: T) -> i64 requires on || !on =>");
        only_without_the_offset(
            &format!("{read}const fn skips() -> i64 => wide(1, flag: true)\n"),
            &[],
        );
        says_to_write_the_offset(
            &format!("{HOUR}{read}const fn reads() -> i64 => wide(1, flag: false)\n"),
            "m.hgl:9:28 type/generic.argument_constant GEN-8",
        );
    }
}

#[test]
fn a_side_that_a_written_operand_skips_is_not_read() {
    // EXPR-6, GEN-2d.8: the default is known where it is declared, and so is
    // a constant that is given as a generic argument.
    let at = "@2026-09-03T09:30[Europe/London]";
    let same = format!("{at} == @2026-09-03T09:30+01:00[Europe/London]");
    let default = |value: &str| {
        format!(
            "{HOUR}const fn n<const on: bool = {value}>() -> bool => on\n\
             const fn called() -> bool => n()\n"
        )
    };
    for value in [
        &format!("true || ({same})"),
        &format!("false && {same}"),
        &format!("!(true || {same})"),
        &format!("true || [{at}] == [@2026-09-03T09:30+01:00[Europe/London]]"),
        "true || hour == 9",
    ] {
        let checked = checked(&default(value));
        assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
        let given = format!(
            "{HOUR}const known: bool = {value}\n\
             const fn n<const on: bool>() -> bool => on\n\
             const fn called() -> bool => n<known>()\n"
        );
        let checked = self::checked(&given);
        assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
    }
    // One that is read, one that is no `bool`, and a list of two types.
    for value in [
        &format!("false || {same}"),
        &format!("true && {same}"),
        &format!("true || {at}.hour"),
        &format!("true || [{at}, 1] == [{at}, {at}]"),
    ] {
        says_to_write_the_offset(
            &default(value),
            "m.hgl:4:29 type/generic.argument_constant GEN-8",
        );
    }
    // An operand of a type that its operator does not take.
    for value in [
        &format!("true || {at} == 1"),
        &format!("true || {at} < 1"),
        &format!("true || [{at}] == [1]"),
        &format!("true || ([1 + \"a\"] == [2] && {same})"),
        &format!("true || ({at}, 1) == ({at}, \"a\")"),
    ] {
        says_no_candidate_takes_it(&default(value), 4);
    }
}

#[test]
fn a_skipped_operation_of_two_types_may_have_a_declared_candidate() {
    // OPS-12, EXPR-6: a program declares what takes a `zoned_datetime` and an
    // `i64`, so the operation is a checked `bool` that is not evaluated.
    let equal = "impl const fn eq_(lhs: zoned_datetime, rhs: i64) -> bool => lhs.hour == rhs\n";
    let order = "impl const fn compare_(lhs: zoned_datetime, rhs: i64) -> CmpResult => \
                 compare_(lhs.hour, rhs)\n";
    let sum = "impl const fn add_(lhs: zoned_datetime, rhs: str) -> i64 => lhs.hour\n";
    let at = "@2026-09-03T09:30[Europe/London]";
    let default = |declared: &str, value: &str| {
        format!("{declared}const fn n<const on: bool = {value}>() -> bool => on\n")
    };
    for (declared, operation) in [
        (equal, "== 9"),
        (equal, "!= 9"),
        (order, "== 9"),
        (order, "< 9"),
        (sum, "+ \"a\" == 9"),
    ] {
        for value in [
            format!("true || ({at} {operation})"),
            format!("false && !({at} {operation})"),
        ] {
            let checked = checked(&default(declared, &value));
            assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
        }
        let read = format!("false || ({at} {operation})");
        says_to_write_the_offset(
            &default(declared, &read),
            "m.hgl:3:29 type/generic.argument_constant GEN-8",
        );
    }
    // None that takes the two, though one is declared for others.
    let other = "impl const fn eq_(lhs: zoned_datetime, rhs: str) -> bool => false\n";
    for (declared, operation) in [
        (other, "== 9"),
        (equal, "< 9"),
        (equal, "== \"a\""),
        (sum, "+ 1 == 9"),
    ] {
        says_no_candidate_takes_it(
            &default(declared, &format!("true || ({at} {operation})")),
            3,
        );
    }
    // What a call gives may skip it as well.
    let given = |flag: bool| {
        format!(
            "{equal}const fn n<const flag: bool, const on: bool = flag || {at} == 9>() -> bool => on\n\
             const fn called() -> bool => n<{flag}>()\n"
        )
    };
    let skips = checked(&given(true));
    assert_eq!(skips.summary(), NONE, "{}", skips.report);
    says_to_write_the_offset(
        &given(false),
        "m.hgl:4:30 type/generic.argument_constant GEN-8",
    );
}

/// The generic value parameter `on` of a function, with the default `value`.
fn defaulted(declared: &str, value: &str) -> String {
    format!("{declared}const fn n<const on: bool = {value}>() -> bool => on\n")
}

/// The same with the value `value` given by a call.
fn given(declared: &str, value: &str) -> String {
    format!(
        "{declared}const fn n<const on: bool>() -> bool => on\n\
         const fn called() -> bool => n<{value}>()\n"
    )
}

/// Declares the equality of a `zoned_datetime` and a `str` alone.
const ONLY_TEXT: &str =
    "impl const fn eq_<T>(lhs: zoned_datetime, rhs: T) -> bool requires T == str => false\n";
/// The sum of a `zoned_datetime` and a `str`, which is a `str`.
const TEXT_SUM: &str = "impl const fn add_(lhs: zoned_datetime, rhs: str) -> str => rhs\n";
const AT: &str = "@2026-09-03T09:30[Europe/London]";

#[test]
fn a_skipped_operation_needs_a_candidate_that_its_requirement_admits() {
    // GEN-5, EXPR-6: a candidate that its `requires` leaves out takes nothing.
    let any = "impl const fn eq_<T>(lhs: zoned_datetime, rhs: T) -> bool => false\n";
    let number = ONLY_TEXT.replace("== str", "== i64");
    for (declared, right) in [(ONLY_TEXT, "\"a\""), (any, "9"), (&number, "9")] {
        for side in [
            format!("true || ({AT} == {right})"),
            format!("false && ({AT} == {right})"),
        ] {
            let checked = checked(&defaulted(declared, &side));
            assert_eq!(checked.summary(), NONE, "{side}: {}", checked.report);
        }
    }
    for (value, at) in [
        (format!("true || ({AT} == 9)"), "3:71"),
        (format!("false && ({AT} == 9)"), "3:72"),
        (format!("true || ([{AT}] == [9])"), "3:73"),
    ] {
        assert_eq!(
            checked(&defaulted(ONLY_TEXT, &value)).summary(),
            [format!("m.hgl:{at} operator/operator.no_candidate OPS-2")],
            "{value}"
        );
    }
    // A constant's value is checked where it is written as well.
    let named = format!("{ONLY_TEXT}const G: bool = true || ({AT} == 9)\n");
    assert_eq!(
        checked(&given(&named, "G")).summary(),
        ["m.hgl:3:59 operator/operator.no_candidate OPS-2"]
    );
}

#[test]
fn a_skipped_operation_has_the_type_that_its_candidate_gives() {
    // EXPR-6, OPS-12: the sum is a `str`, which no `==` compares to an `i64`.
    let moment = "impl const fn add_(lhs: zoned_datetime, rhs: str) -> zoned_datetime => lhs\n";
    for (declared, side) in [
        (TEXT_SUM, format!("{AT} + \"a\" == \"a\"")),
        (moment, format!("{AT} + \"a\" + \"b\" == {AT}")),
    ] {
        for source in [
            defaulted(declared, &format!("true || ({side})")),
            given(declared, &format!("true || ({side})")),
        ] {
            let checked = checked(&source);
            assert_eq!(checked.summary(), NONE, "{source}{}", checked.report);
        }
    }
    for (declared, side, at) in [
        (TEXT_SUM, format!("{AT} + \"a\" == 9"), "3:77"),
        (moment, format!("{AT} + \"a\" + \"b\" == 9"), "3:83"),
    ] {
        let value = format!("true || ({side})");
        assert_eq!(
            checked(&defaulted(declared, &value)).summary(),
            [format!("m.hgl:{at} operator/operator.no_candidate OPS-2")],
            "{value}"
        );
        says_to_write_the_offset(
            &given(declared, &value),
            "m.hgl:4:32 type/generic.argument_constant GEN-8",
        );
    }
    says_to_write_the_offset(
        &defaulted(TEXT_SUM, &format!("true || ({AT} + \"a\")")),
        "m.hgl:3:29 type/generic.argument_constant GEN-8",
    );
}

#[test]
fn an_operation_that_a_call_skips_is_of_types_its_operator_takes() {
    // GEN-2d.7, EXPR-6: the call decides whether the side is evaluated. It
    // decides no type in it, so those are checked where the side is written.
    let function = |declared: &str, side: &str, flag: bool| {
        format!(
            "{declared}const fn n<const flag: bool, const on: bool = flag || ({side})>() -> bool => on\n\
             const fn called() -> bool => n<{flag}>()\n"
        )
    };
    let candidate = |declared: &str, side: &str, flag: bool| {
        format!(
            "{declared}operator pick<const flag: bool>(v: i64) -> bool\n\
             impl const fn pick<const flag: bool, const on: bool = flag || ({side})>(v: i64) -> bool => on\n\
             const fn called() -> bool => pick<{flag}>(1)\n"
        )
    };
    for (declared, side) in [
        (ONLY_TEXT, format!("{AT} == 9")),
        (TEXT_SUM, format!("{AT} + \"a\" == 9")),
    ] {
        says_no_candidate_takes_it(&function(declared, &side, true), 3);
        // A call of an operator then has no candidate to select.
        let called = checked(&candidate(declared, &side, true));
        let found = called.summary();
        assert_eq!(found.len(), 2, "{}", called.report);
        assert!(found[0].starts_with("m.hgl:4:"), "{}", called.report);
        assert_eq!(found[1], "m.hgl:5:30 operator/operator.no_candidate GEN-5");
        // No call is needed to find it.
        let uncalled = function(declared, &side, true);
        let uncalled = uncalled.split_once("const fn called").unwrap().0;
        says_no_candidate_takes_it(uncalled, 3);
    }
    // One that a candidate takes, by its `requires` too.
    let any = "impl const fn eq_<T>(lhs: zoned_datetime, rhs: T) -> bool => false\n";
    for (declared, side) in [
        (TEXT_SUM, format!("{AT} + \"a\" == \"a\"")),
        (ONLY_TEXT, format!("{AT} == \"a\"")),
        (any, format!("{AT} == 9")),
    ] {
        for source in [
            function(declared, &side, true),
            candidate(declared, &side, true),
        ] {
            let checked = checked(&source);
            assert_eq!(checked.summary(), NONE, "{source}{}", checked.report);
        }
        says_to_write_the_offset(
            &function(declared, &side, false),
            "m.hgl:4:30 type/generic.argument_constant GEN-8",
        );
        says_to_write_the_offset(
            &candidate(declared, &side, false),
            "m.hgl:5:30 type/generic.argument_constant GEN-8",
        );
    }
}

#[test]
fn a_default_is_checked_where_no_call_decides_a_type_in_it() {
    // GEN-2d.7, EXPR-6: a struct's and an operator's own, with more than one
    // value parameter, and with a side that names one.
    let text = format!("{AT} == \"a\"");
    for (parameters, value) in [
        (
            "const flag: bool, const n: i64",
            format!("flag || n == 1 || {text}"),
        ),
        (
            "const flag: bool, const n: str",
            format!("flag || {AT} == n"),
        ),
    ] {
        let given = if parameters.ends_with("str") {
            "\"a\""
        } else {
            "1"
        };
        let source = |value: &str| {
            format!(
                "{ONLY_TEXT}struct Held<{parameters}, const on: bool = {value}> {{ v: i64 }}\n\
                 operator pick<{parameters}, const on: bool = {value}>(v: i64) -> bool\n\
                 impl const fn pick<{parameters}, const on: bool>(v: i64) -> bool => on\n\
                 const fn picked() -> bool => pick<true, {given}>(1)\n"
            )
        };
        let valid = checked(&source(&value));
        assert_eq!(valid.summary(), NONE, "{value}: {}", valid.report);
        let mistyped = value.replace("== \"a\"", "== 9").replace("== n", "== [n]");
        let found = checked(&source(&mistyped));
        let lines: Vec<_> = (found.summary().iter())
            .map(|found| found.split(':').nth(1).unwrap().to_string())
            .collect();
        // The call then has no candidate to select.
        assert_eq!(lines, ["3", "4", "6"], "{mistyped}: {}", found.report);
    }
    // One that a call gives a type is judged there.
    let generic = checked(&format!(
        "{ONLY_TEXT}const fn n<T, const x: T, const on: bool = true || {AT} == x>() -> bool => on\n\
         const fn called() -> bool => n<str, \"a\">()\n"
    ));
    assert_eq!(generic.summary(), NONE, "{}", generic.report);
}

#[test]
fn a_box_in_a_skipped_side_is_compared_and_not_computed_with() {
    // TYPE-8, EXPR-6: arithmetic and an order cannot use what a box holds.
    let boxed = "const box: any = 1\n";
    for side in ["+ box == 9", "< box"] {
        let value = format!("true || ({AT} {side})");
        let default = defaulted(boxed, &value);
        if side == "< box" {
            // The constant reader gives this order no type, so it refuses it.
            says_to_write_the_offset(&default, "m.hgl:3:29 type/generic.argument_constant GEN-8");
        } else {
            says_no_candidate_takes_it(&default, 3);
        }
        says_to_write_the_offset(
            &given(boxed, &value),
            "m.hgl:4:32 type/generic.argument_constant GEN-8",
        );
    }
    // EXPR-5: the other operand of an equality is boxed as well.
    for side in [format!("{AT} == box"), format!("box != {AT}")] {
        let value = format!("true || ({side})");
        for source in [defaulted(boxed, &value), given(boxed, &value)] {
            let checked = checked(&source);
            assert_eq!(checked.summary(), NONE, "{source}{}", checked.report);
        }
    }
    // OPS-12: a program may declare what takes one.
    let sum = "impl const fn add_(lhs: zoned_datetime, rhs: any) -> i64 => lhs.hour\n";
    let value = format!("true || ({AT} + box == 9)");
    for source in [
        defaulted(&format!("{boxed}{sum}"), &value),
        given(&format!("{boxed}{sum}"), &value),
    ] {
        let checked = checked(&source);
        assert_eq!(checked.summary(), NONE, "{source}{}", checked.report);
    }
}

/// LEX-12, UNIT-13, EXPR-2. An unused list still evaluates its elements.
#[test]
fn required_operator_arguments_keep_zone_dependencies() {
    says_to_write_the_offset(
        "const fn width(xs: list<zoned_datetime>) -> i64 => 2\n\
         const N: i64 = width([@2026-09-03T09:30[Europe/London]])\n\
         const fn first(xs: list<i64, N>) -> i64 => xs[0]\n",
        "m.hgl:4:30 type/list.size TYPE-10",
    );
    for (function, call) in [
        ("(xs: list<zoned_datetime>) -> i64 => 2", "width([opens])"),
        (
            "(xs: list<zoned_datetime> = [opens]) -> i64 => 2",
            "width()",
        ),
        ("() -> i64 { let xs = [opens]\n return 2 }", "width()"),
    ] {
        let source = format!(
            "const opens: zoned_datetime = @2026-09-03T09:30[Europe/London]\nconst fn width{function}\nconst N: i64 = {call}\nfn f(xs: list<i64, N>) -> i64 => xs[0]\n"
        );
        says_to_write_the_offset(
            &source,
            &format!(
                "m.hgl:{}:20 type/list.size TYPE-10",
                source.lines().count() + 1
            ),
        );
    }
}

/// GEN-4, GEN-6a: an option and a label of a call are the operator's, and
/// the candidate they leave is asked for the literal (LEX-12).
#[test]
fn an_option_and_a_label_select_by_the_names_of_the_operator() {
    let used = "const fn pick<const n: i64>() -> i64 => n\n\
                const fn use_it() -> i64 => pick<H>()\n";
    let option = |call: &str| {
        format!(
            "operator op<T, X>{{mode: T}}(x: X) -> i64\n\
             impl const fn op{{mode: i64}}(x: i64) -> i64 => 1\n\
             impl const fn op{{mode: str}}(x: f64) -> i64 => {AT}.hour\n\
             const H: i64 = {call}\n{used}"
        )
    };
    // The second candidate has the operator's `x` under another name, and an
    // `x` of its own in another place.
    let label = |call: &str| {
        format!(
            "operator step<A, B>(x: A, y: B) -> i64\n\
             impl const fn step(prev: i64, x: i64) -> i64 => 1\n\
             impl const fn step(prev: str, x: i64) -> i64 => {AT}.hour\n\
             const H: i64 = {call}\n{used}"
        )
    };
    for source in [
        option("op{mode: \"a\"}(1)"),
        label("step(\"a\", 1)"),
        label("step(x: \"a\", y: 1)"),
        label("step(y: 1, x: \"a\")"),
        label("step(\"a\", y: 1)"),
    ] {
        says_to_write_the_offset(&source, "m.hgl:7:34 type/generic.argument_constant GEN-8");
    }
    // Only the candidate that is not selected reads it.
    for source in [
        option("op{mode: 1}(1)"),
        label("step(1, 1)"),
        label("step(x: 1, y: 1)"),
        label("step(y: 1, x: 1)"),
    ] {
        let checked = checked(&source);
        assert_eq!(checked.summary(), NONE, "{source}{}", checked.report);
    }
}

/// GEN-6g, LEX-12: move the literal between the two implementations.
/// Only the selected one should make H unavailable to pick.
fn check_option_selection(public: &str, first: &str, second: &str, first_runs: bool, extra: &str) {
    let hour = format!("{AT}.hour");
    let source = |one: &str, two: &str| {
        format!(
            "operator op{public}(x: i64) -> i64\n\
             impl const fn op{{{first}}}(x: i64) -> i64 => {one}\n\
             impl const fn op{{{second}}}(x: i64) -> i64 => {two}\n\
             const H: i64 = op{{mode: 1}}(1)\n\
             const fn pick<const n: i64>() -> i64 => n\n\
             const fn use_it() -> i64 => pick<H>()\n{extra}"
        )
    };
    let read_first = source(&hour, "1");
    let read_second = source("1", &hour);
    let (reads, skips) = match first_runs {
        true => (read_first, read_second),
        false => (read_second, read_first),
    };
    says_to_write_the_offset(&reads, "m.hgl:7:34 type/generic.argument_constant GEN-8");
    let checked = checked(&skips);
    assert_eq!(checked.summary(), NONE, "{skips}{}", checked.report);
}

/// GEN-6f.3, GEN-6g, FN-18: a candidate with an option that the call does not
/// give, and that has no default, takes no part in the selection.
#[test]
fn a_candidate_that_misses_an_option_is_not_selected() {
    for (public, first, second, first_runs) in [
        // Only the second can run.
        ("<T>{mode: T}", "mode: i64, extra: bool", "mode: f64", false),
        (
            "<T, E>{mode: T, extra: E = \"a\"}",
            "mode: i64, extra: bool",
            "mode: f64, extra: str",
            false,
        ),
        // The first can, and is the more specific.
        ("<T>{mode: T}", "mode: i64", "mode: f64", true),
        (
            "<T>{mode: T}",
            "mode: i64, extra: bool = true",
            "mode: f64",
            true,
        ),
        // UNIT-8: a `T?` has the default `null`.
        ("<T>{mode: T}", "mode: i64, extra: bool?", "mode: f64", true),
        (
            "<T>{mode: T, extra: bool = true}",
            "mode: i64, extra: bool",
            "mode: f64, extra: bool",
            true,
        ),
    ] {
        check_option_selection(public, first, second, first_runs, "");
    }
}

/// GEN-6f, GEN-6g.3, LEX-12: only the second candidate admits XS.
/// Move the literal between them so both a missed read and an extra read fail.
/// EXPR-9: the singleton set needs its comma to supply a set as XS.
#[test]
fn an_inherited_option_checks_the_type_of_the_whole_constant() {
    for (other, actual, value) in [
        ("list<i64>", "list<str>", "[\"a\"]"),
        ("set<i64>", "set<str>", "{\"a\",}"),
        ("dict<str, i64>", "dict<str, str>", "{\"k\": \"a\"}"),
        ("tuple<i64, i64>", "tuple<i64, str>", "(1, \"a\")"),
        ("Box<i64>", "Box<str>", "Box<str>(v: \"a\")"),
    ] {
        let mut extra = format!("const XS: {actual} = {value}\n");
        if actual == "Box<str>" {
            extra.push_str("struct Box<T> { v: T }\n");
        }
        check_option_selection(
            "<T, E>{mode: T, extra: E = XS}",
            &format!("mode: i64, extra: {other}"),
            &format!("mode: f64, extra: {actual}"),
            false,
            &extra,
        );
    }
}

/// EXPR-6, GEN-2d.8: the side that a default skips may be a call.
#[test]
fn a_default_may_skip_a_call_that_reads_the_literal() {
    let late = "const fn late(at: zoned_datetime) -> bool => true\n";
    for value in [
        format!("true || late({AT})"),
        format!("false && late({AT})"),
        format!("true || !late({AT})"),
    ] {
        let source = format!(
            "{}const fn given() -> bool => n<false>()\nconst fn left() -> bool => n()\n",
            defaulted(late, &value)
        );
        let checked = checked(&source);
        assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
    }
    // One that is read, and one that is no `bool`.
    let text = "const fn late(at: zoned_datetime) -> str => \"a\"\n";
    for (declared, value) in [
        (late, format!("false || late({AT})")),
        (late, format!("true && late({AT})")),
        (text, format!("true || late({AT})")),
    ] {
        says_to_write_the_offset(
            &defaulted(declared, &value),
            "m.hgl:3:29 type/generic.argument_constant GEN-8",
        );
    }
}

/// LEX-12, NUM-3, ERR-9. A known zero divisor does not bring the
/// numerator's run-time zone lookup forward to the declaration.
#[test]
fn configured_division_waits_for_the_offset() {
    let source = "const fn width(xs: list<zoned_datetime>) -> i64 => 2\n\
                  const N: i64 = width([@2026-09-03T09:30[Europe/London]])\n\
                  const D: f64 = N /{zero: .fail} 0.0\n";
    let without = checked(source);
    assert_eq!(without.summary(), NONE, "{}", without.report);
    let with = checked(&source.replace("09:30[", "09:30+01:00["));
    assert_eq!(
        with.summary(),
        ["m.hgl:4:16 type/constant.failure UNIT-13"],
        "{}",
        with.report
    );
}

/// LEX-12, OPS-1, ERR-9. The text must be available before a negative
/// count can fail at the declaration, in either operand order.
#[test]
fn negative_repetition_waits_for_the_offset() {
    let source = "const fn text(xs: list<zoned_datetime>) -> str => \"x\"\n\
                  const S: str = text([@2026-09-03T09:30[Europe/London]])\n\
                  const A: str = S * -1\n\
                  const B: str = -1 * S\n";
    let without = checked(source);
    assert_eq!(without.summary(), NONE, "{}", without.report);
    let with = checked(&source.replace("09:30[", "09:30+01:00["));
    assert_eq!(
        with.summary(),
        [
            "m.hgl:4:16 type/constant.failure UNIT-13",
            "m.hgl:5:16 type/constant.failure UNIT-13",
        ],
        "{}",
        with.report
    );
}

/// EXPR-2, CTRL-10, LEX-12, ERR-9. Only the selected arm can make
/// evaluation depend on a run-time offset lookup.
#[test]
fn an_unselected_zone_lookup_does_not_hide_a_call_failure() {
    let source = r#"const fn label(z: zoned_datetime) -> str => "y"
const fn supplied(xs: list<str>, n: i64) -> i64 => 1 // n
const A: i64 = supplied([(if true { "x" * 2 } else { label(@2026-09-03T09:30[Europe/London]) })], 0)
const B: i64 = supplied([(if false { "x" * 2 } else { label(@2026-09-03T09:30[Europe/London]) })], 0)
"#;
    let read = checked(source);
    assert_eq!(
        read.summary(),
        ["m.hgl:4:16 type/constant.failure UNIT-13"],
        "{}",
        read.report
    );
}

/// EXPR-7, LEX-12, NUM-3. Every index in a chain is evaluated before
/// division, even when the list itself needs no zone lookup.
#[test]
fn division_waits_for_offsets_in_projected_keys() {
    let source = "const fn width(xs: list<zoned_datetime>) -> i64 => 2\n\
                  const N: i64 = width([@2026-09-03T09:30[Europe/London]])\n\
                  const XS: list<i64> = [1, 2, 3]\n\
                  const ROWS: list<list<i64>> = [XS, XS, XS]\n\
                  const A: f64 = XS[N] /{zero: .fail} 0.0\n\
                  const B: f64 = ROWS[N][0] /{zero: .fail} 0.0\n\
                  const C: f64 = ROWS[0][N] /{zero: .fail} 0.0\n";
    let without = checked(source);
    assert_eq!(without.summary(), NONE, "{}", without.report);
    let with = checked(&source.replace("09:30[", "09:30+01:00["));
    assert_eq!(
        with.summary(),
        [
            "m.hgl:6:16 type/constant.failure UNIT-13",
            "m.hgl:7:16 type/constant.failure UNIT-13",
            "m.hgl:8:16 type/constant.failure UNIT-13",
        ],
        "{}",
        with.report
    );
}

/// CTRL-10, LEX-12, OPS-1, ERR-9. Naming a selected but uncomputed
/// product must not introduce a dependency from the skipped arm.
#[test]
fn named_products_keep_only_the_selected_offset_dependency() {
    let source = r#"const fn label(z: zoned_datetime) -> str => "y"
const S: str = if true { "x" * 2 } else { label(@2026-09-03T09:30[Europe/London]) }
const T: str = if false { "x" * 2 } else { label(@2026-09-03T09:30[Europe/London]) }
const A: str = S * -1
const B: str = -1 * T
"#;
    let read = checked(source);
    assert_eq!(
        read.summary(),
        ["m.hgl:5:16 type/constant.failure UNIT-13"],
        "{}",
        read.report
    );
}

/// EXPR-2, UNIT-8, LEX-12, OPS-1. An uncomputed string does not
/// prevent a later argument or default from reading its zone.
#[test]
fn uncomputed_arguments_keep_later_zone_dependencies() {
    let source = r#"const fn text(s: str, z: zoned_datetime) -> str => s
const fn defaults(s: str = "x" * 2, z: zoned_datetime = @2026-09-03T09:30[Europe/London]) -> str => s
const S: str = text("x" * 2, @2026-09-03T09:30[Europe/London])
const T: str = defaults()
const U: str = defaults("x" * 2)
const A: str = S * -1
const B: str = T * -1
const C: str = U * -1
"#;
    let without = checked(source);
    assert_eq!(without.summary(), NONE, "{}", without.report);
    let with = checked(&source.replace("09:30[", "09:30+01:00["));
    assert_eq!(
        with.summary(),
        [
            "m.hgl:7:16 type/constant.failure UNIT-13",
            "m.hgl:8:16 type/constant.failure UNIT-13",
            "m.hgl:9:16 type/constant.failure UNIT-13",
        ],
        "{}",
        with.report
    );
}

/// CTRL-10, EXPR-2, ERR-9. A call with an uncomputed argument still
/// follows only the selected arm of the body.
#[test]
fn uncomputed_arguments_keep_the_selected_body_dependency() {
    let lookup = "label(@2026-09-03T09:30[Europe/London])";
    for (body, line) in [
        ("=> if keep { s } else { LOOKUP }", 6),
        (
            "{ let copy = s\n return if keep { copy } else { LOOKUP } }",
            7,
        ),
    ] {
        let body = body.replace("LOOKUP", lookup);
        let source = format!(
            r#"const fn label(z: zoned_datetime) -> str => "y"
const fn text(s: str, keep: bool) -> str {body}
const S: str = text("x" * 2, true)
const T: str = text("x" * 2, false)
const A: str = S * -1
const B: str = T * -1
"#
        );
        let read = checked(&source);
        assert_eq!(
            read.summary(),
            [format!("m.hgl:{line}:16 type/constant.failure UNIT-13")],
            "{}",
            read.report
        );
    }
}

/// EXPR-6, GEN-2d, LEX-12: a skipped call needs a type, even where the
/// constant reader cannot follow the function or compute a property.
#[test]
fn skipped_calls_in_arguments_and_defaults_keep_their_boolean_type() {
    for (declared, call) in [
        (
            "const fn plain(at: i64) -> bool => true\n",
            format!("plain({AT}.hour)"),
        ),
        (
            "const fn wide<T>(at: T) -> bool => true\n",
            format!("wide({AT})"),
        ),
        (
            "operator asked<T>(at: T) -> bool\nimpl const fn asked<T>(at: T) -> bool => true\n",
            format!("asked({AT})"),
        ),
    ] {
        let line = declared.lines().count() + 2;
        for side in [&call, &format!("!{call}")] {
            for expression in [format!("true || {side}"), format!("false && {side}")] {
                for source in [
                    defaulted(declared, &expression),
                    given(declared, &expression),
                ] {
                    let result = checked(&source);
                    assert_eq!(result.summary(), NONE, "{source}{}", result.report);
                }
            }
            let read = format!("false || {side}");
            says_to_write_the_offset(
                &defaulted(declared, &read),
                &format!("m.hgl:{line}:29 type/generic.argument_constant GEN-8"),
            );
            says_to_write_the_offset(
                &given(declared, &read),
                &format!("m.hgl:{}:32 type/generic.argument_constant GEN-8", line + 1),
            );
        }
    }
}

/// GEN-2d, EXPR-6: substituting g decides whether x reads the literal.
#[test]
fn a_struct_default_may_skip_a_call_after_substitution() {
    let source = |guard: bool| {
        format!(
            "const fn late(at: zoned_datetime) -> bool => true\n\
         struct H<const g: bool = {guard}, const x: bool = g || late({AT})> {{ v: i64 }}\n\
         const fn read(h: H) -> i64 => h.v\n"
        )
    };
    let skipped = checked(&source(true));
    assert_eq!(skipped.summary(), NONE, "{}", skipped.report);
    says_to_write_the_offset(
        &source(false),
        "m.hgl:4:18 type/generic.argument_constant GEN-8",
    );
}

/// LEX-12, EXPR-6: only a field whose guard reaches the zone lookup
/// needs the offset when the enclosing constant is given to a generic.
#[test]
fn a_named_struct_keeps_the_offset_status_of_its_evaluated_fields() {
    let source = |guard: bool| {
        format!(
            "struct Flag {{ b: bool }}\n\
             const F: Flag = Flag(b: {guard} && @2026-09-03T09:30[Europe/London].hour == 9)\n\
             const fn take<const X: Flag>() -> bool => X.b\n\
             const fn called() -> bool => take<F>()\n"
        )
    };
    let skipped = checked(&source(false));
    assert_eq!(skipped.summary(), NONE, "{}", skipped.report);
    says_to_write_the_offset(
        &source(true),
        "m.hgl:5:35 type/generic.argument_constant GEN-8",
    );
}
