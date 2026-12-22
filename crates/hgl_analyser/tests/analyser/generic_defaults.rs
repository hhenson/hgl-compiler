//! UNIT-8, TYPE-5: a default is evaluated where it is left out, with the
//! generic arguments of that call or construction in place. What they make
//! wrong of it rejects there; one that is given is not evaluated.

use crate::common::module;

/// TYPE-7, EXPR-9, EXPR-5, EXPR-7: each rule judges a field's default at
/// the construction that leaves the field out.
#[test]
fn a_field_default_is_judged_where_it_is_left_out() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "struct Member<const K: i64> { side: Side = Side(K) }\n",
        "struct Keys<const K: i64> { names: dict<i64, str> = {1: \"a\", K: \"b\"} }\n",
        "struct Typed<T> { value: T = 1 }\n",
        "struct Sized<const K: i64> { items: list<i64, K> = [1, 2] }\n",
        "struct Indexed<const K: i64> { value: i64 = (7, \"a\")[K] }\n",
        "const fn member() -> Side => Member<7>().side\n",
        "const fn repeated() -> dict<i64, str> => Keys<1>().names\n",
        "const fn typed() -> str => Typed<str>().value\n",
        "const fn sized() -> Sized<3> => Sized<3>()\n",
        "const fn indexed() -> i64 => Indexed<1>().value\n",
        "fn wired() -> Side => Member<7>().side\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:30 name/member.unknown TYPE-7",
            "m.hgl:9:42 type/dict.duplicate_key EXPR-9",
            "m.hgl:10:28 type/type.mismatch EXPR-5",
            "m.hgl:11:33 type/type.mismatch TYPE-10",
            "m.hgl:12:30 type/type.mismatch EXPR-5",
            "m.hgl:13:23 name/member.unknown TYPE-7",
        ],
        "{}",
        checked.report
    );
    assert!(checked.report.contains("Member<7>"), "{}", checked.report);
}

/// ERR-9: a field's default that fails is reported as a parameter's is.
#[test]
fn a_field_default_that_fails_for_the_arguments_rejects() {
    let checked = module(concat!(
        "struct Share<const K: i64> { part: i64 = 100 // K }\n",
        "const fn none() -> i64 => Share<0>().part\n",
        "const fn half() -> i64 => Share<2>().part\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:2:42 type/constant.failure UNIT-8"],
        "{}",
        checked.report
    );
}

/// TYPE-5: "Defaults are evaluated only when omitted". A type that names
/// the struct constructs nothing.
#[test]
fn a_field_default_that_is_not_taken_is_not_judged() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "struct Member<const K: i64> { side: Side = Side(K) }\n",
        "const fn given() -> Side => Member<7>(side: .buy).side\n",
        "const fn read(from: Member<7>) -> Side => from.side\n",
        "const fn good() -> Side => Member<1>().side\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-7: a generic body's construction is judged in the instance, one a
/// default makes where that default is left out, and an inherited default
/// with the arguments its parent is given.
#[test]
fn a_field_default_is_followed_to_the_arguments_that_decide_it() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "struct Member<const K: i64> { side: Side = Side(K) }\n",
        "struct Outer<const K: i64> { inner: Member<K> = Member<K>() }\n",
        "abstract struct Base<const K: i64> { side: Side = Side(K) }\n",
        "struct Child: Base<7> { count: i64 = 1 }\n",
        "const fn make<const K: i64>() -> Side => Member<K>().side\n",
        "const fn through() -> Side => make<7>()\n",
        "const fn nested() -> Side => Outer<7>().inner.side\n",
        "const fn inherited() -> Side => Child().side\n",
        "const fn good() -> Side => if make<1>() == Outer<2>().inner.side { .buy } else { .sell }\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:8:31 name/member.unknown TYPE-7",
            "m.hgl:9:30 name/member.unknown TYPE-7",
            "m.hgl:10:33 name/member.unknown TYPE-7",
        ],
        "{}",
        checked.report
    );
}

/// ERR-9: a default the declaration rejects is not reported again where it
/// is left out.
#[test]
fn a_field_default_its_declaration_rejects_is_reported_once() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "struct Bad<const K: i64> { side: Side = Side(7) }\n",
        "const fn made() -> Side => Bad<1>().side\n",
        "const fn make<const K: i64>() -> Side => Bad<K>().side\n",
        "const fn through() -> Side => make<1>()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:46 name/member.unknown TYPE-7"],
        "{}",
        checked.report
    );
}

/// TYPE-9, TYPE-11: a temporal field's default is the value the field
/// publishes: a window's arrival and an atomic's payload.
#[test]
fn a_temporal_field_default_keeps_its_published_type() {
    let checked = module(concat!(
        "struct Book<T> { prices: rolling_window<T, 5> = 1.5\n    last: atomic<list<T>> = [2.5]\n    note: str? = null }\n",
        "fn make() -> Book<f64> => Book<f64>()\n",
        "fn wrong() -> Book<str> => Book<str>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:28 type/type.mismatch EXPR-5",
            "m.hgl:6:28 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7l: a parameter's default is judged by its value at the call that
/// leaves it out.
#[test]
fn a_parameter_default_is_judged_by_its_value_where_it_is_left_out() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "const fn side<const K: i64>(s: Side = Side(K)) -> Side => s\n",
        "const fn names<const K: i64>(s: dict<i64, str> = {1: \"a\", K: \"b\"}) -> dict<i64, str> => s\n",
        "const fn unknown() -> Side => side<7>()\n",
        "const fn repeated() -> dict<i64, str> => names<1>()\n",
        "const fn given() -> Side => side<7>(.buy)\n",
        "const fn good() -> Side => side<2>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:31 name/member.unknown TYPE-7",
            "m.hgl:6:42 type/dict.duplicate_key EXPR-9",
        ],
        "{}",
        checked.report
    );
}
