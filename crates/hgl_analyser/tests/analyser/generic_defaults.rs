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

/// TYPE-5, UNIT-8: a default's own calls are followed where it is left out.
/// Naming the type, or giving the field or the argument, makes none.
#[test]
fn a_default_makes_its_calls_only_where_it_is_left_out() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "const fn pick<const K: i64>() -> Side => Side(K)\n",
        "const fn first<const K: i64, ...Ts>(t: tuple<...Ts>) -> Side => Side(K)\n",
        "struct Boxed<const K: i64> { s: Side = pick<K>() }\n",
        "const fn take<const K: i64>(s: Side = pick<K>()) -> Side => s\n",
        "const fn packed<const K: i64>(s: Side = first<K>((1, 2))) -> Side => s\n",
        "const fn given() -> Side => Boxed<7>(s: .buy).s\n",
        "const fn typed(from: Boxed<7>) -> Side => from.s\n",
        "const fn supplied() -> Side => if take<7>(.buy) == packed<7>(.buy) { .buy } else { .sell }\n",
        "const fn good() -> Side => if take<1>() == Boxed<2>().s { packed<1>() } else { .sell }\n",
        "const fn field() -> Side => Boxed<7>().s\n",
        "const fn parameter() -> Side => take<7>()\n",
        "const fn pack() -> Side => packed<7>()\n",
        "const fn make<const K: i64>() -> Side => Boxed<K>().s\n",
        "const fn through() -> Side => make<7>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:12:29 name/member.unknown TYPE-7",
            "m.hgl:13:33 name/member.unknown TYPE-7",
            "m.hgl:14:28 name/member.unknown TYPE-7",
            "m.hgl:16:31 name/member.unknown TYPE-7",
        ],
        "{}",
        checked.report
    );
}

/// FN-18, UNIT-8: a configuration parameter's default is followed as any
/// other is, the one a candidate inherits from its operator too (GEN-6).
#[test]
fn a_configuration_default_makes_its_calls_only_where_it_is_left_out() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "struct Tag<const K: i64> { x: i64 = 0 }\n",
        "const fn pick<const K: i64>() -> Side => Side(K)\n",
        "const fn take<const K: i64>{s: Side = pick<K>()}() -> Side => s\n",
        "operator show<const K: i64>{s: Side = pick<K>()}(x: Tag<K>) -> Side\n",
        "impl const fn show<const K: i64>{s: Side}(x: Tag<K>) -> Side => s\n",
        "const fn gives<const K: i64>() -> Side => take<K>{s: .buy}()\n",
        "const fn leaves<const K: i64>() -> Side => take<K>()\n",
        "const fn given() -> Side => take<7>{s: .buy}()\n",
        "const fn through() -> Side => gives<7>()\n",
        "const fn shown() -> Side => show{s: .buy}(Tag<7>())\n",
        "const fn good() -> Side => if take<1>() == show(Tag<2>()) { leaves<1>() } else { .sell }\n",
        "const fn omitted() -> Side => take<7>()\n",
        "const fn within() -> Side => leaves<7>()\n",
        "const fn inherited() -> Side => show(Tag<7>())\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:14:31 name/member.unknown TYPE-7",
            "m.hgl:15:30 name/member.unknown TYPE-7",
            "m.hgl:16:33 name/member.unknown TYPE-7",
        ],
        "{}",
        checked.report
    );
}

/// FN-17, FN-18, UNIT-8, GEN-7l: invoking a named callback uses its
/// configuration default with the callback's generic arguments.
#[test]
fn a_named_callback_makes_the_calls_of_its_configuration_default() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "const fn pick<const K: i64>() -> Side => Side(K)\n",
        "const fn take<const K: i64>{s: Side = pick<K>()}() -> Side => s\n",
        "const fn apply(f: const fn() -> Side) -> Side => f()\n",
        "const fn bad() -> Side => apply(take<7>)\n",
        "const fn good() -> Side => apply(take<1>)\n",
        "const fn given() -> Side => take<7>{s: .buy}()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:33 name/member.unknown TYPE-7"],
        "{}",
        checked.report
    );
}

/// GEN-10, UNIT-8, GEN-7l: a default whose parameter's type spreads a pack
/// is judged with the types the call gives the pack, an empty one too.
#[test]
fn a_default_of_a_type_that_spreads_a_pack_is_judged_where_it_is_left_out() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "const fn pick<const K: i64>() -> Side => Side(K)\n",
        "const fn packed<const K: i64, ...Ts>(t: tuple<...Ts>, s: tuple<Side, ...Ts> = (pick<K>(), 1, 2)) -> i64 => 0\n",
        "const fn tuned<const K: i64, ...Ts>{s: tuple<Side, ...Ts> = (pick<K>(), 1, 2)}(t: tuple<...Ts>) -> i64 => 0\n",
        "const fn alone<const K: i64, ...Ts>(t: tuple<...Ts>, s: tuple<Side, ...Ts> = (pick<K>(),)) -> i64 => 0\n",
        "const fn outer<const K: i64, ...Us>(t: tuple<...Us>) -> i64 => packed<K>(t)\n",
        "const fn good() -> i64 => packed<1>((1, 2)) + tuned<1>((1, 2)) + alone<1>(()) + outer<1>((1, 2))\n",
        "const fn given() -> i64 => packed<7>((1, 2), (.buy, 1, 2)) + tuned<7>{s: (.buy, 1, 2)}((1, 2))\n",
        "const fn omitted() -> i64 => packed<7>((1, 2))\n",
        "const fn configured() -> i64 => tuned<7>((1, 2))\n",
        "const fn empty() -> i64 => alone<7>(())\n",
        "const fn through() -> i64 => outer<7>((1, 2))\n",
        "const fn element() -> i64 => packed<1>((1, \"a\"))\n",
        "const fn arity() -> i64 => packed<1>((1, 2, 3))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:30 name/member.unknown TYPE-7",
            "m.hgl:11:33 name/member.unknown TYPE-7",
            "m.hgl:12:28 name/member.unknown TYPE-7",
            "m.hgl:13:30 name/member.unknown TYPE-7",
            "m.hgl:14:30 type/type.mismatch EXPR-5",
            "m.hgl:15:28 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-8, TYPE-10: an empty collection is held to the applied type too.
#[test]
fn an_empty_field_default_is_held_to_the_applied_type() {
    let checked = module(concat!(
        "struct Cell<T> { v: T = [] }\n",
        "struct Fixed<const N: i64> { v: list<i64, N> = [] }\n",
        "const fn wrong() -> i64 => Cell<i64>().v\n",
        "const fn short() -> Fixed<1> => Fixed<1>()\n",
        "const fn good() -> list<i64> => Cell<list<i64>>().v\n",
        "const fn none() -> Fixed<0> => Fixed<0>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:28 type/type.mismatch EXPR-5",
            "m.hgl:5:33 type/type.mismatch TYPE-10",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-8, GEN-10: an argument that only a type in the default names decides
/// it too, and a call that also gives a type pack settles it.
#[test]
fn a_parameter_default_is_judged_whatever_names_the_argument() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "struct Member<const K: i64> { side: Side = Side(K) }\n",
        "const fn read<const K: i64>(s: Side = Member<K>().side) -> Side => s\n",
        "const fn pick<const K: i64, ...Ts>(t: tuple<...Ts>, s: Side = Side(K)) -> Side => s\n",
        "const fn nested() -> Side => read<7>()\n",
        "const fn beside() -> Side => pick<7>((1, 2))\n",
        "const fn empty() -> Side => pick<7>(())\n",
        "const fn good() -> Side => if read<1>() == pick<2>((1, \"a\")) { .buy } else { .sell }\n",
        "struct Typed<T> { value: T = 1 }\n",
        "const fn of<T>(s: T = Typed<T>().value) -> T => s\n",
        "const fn text() -> str => of<str>()\n",
        "const fn number() -> i64 => of<i64>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:30 name/member.unknown TYPE-7",
            "m.hgl:7:30 name/member.unknown TYPE-7",
            "m.hgl:8:29 name/member.unknown TYPE-7",
            "m.hgl:12:27 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// ERR-9: a parameter's default its declaration rejects is reported there
/// alone, and what an argument adds is reported at the call.
#[test]
fn a_parameter_default_its_declaration_rejects_is_reported_once() {
    let checked = module(concat!(
        "const fn some<const K: i64>(s: set<i64> = {1, 1, K}) -> set<i64> => s\n",
        "const fn two() -> set<i64> => some<2>()\n",
        "const fn three() -> set<i64> => some<3>()\n",
        "const fn one() -> set<i64> => some<1>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:47 type/set.duplicate_member EXPR-9",
            "m.hgl:5:31 type/set.duplicate_member EXPR-9",
        ],
        "{}",
        checked.report
    );
}

/// UNIT-8: a list whose size the argument gives is read again for its type;
/// a fault of a value in it is reported at each omission all the same.
#[test]
fn a_value_in_a_contextual_default_is_reported_where_it_is_left_out() {
    let checked = module(concat!(
        "enum One { sell = 2 }\n",
        "const fn all<const K: i64>(xs: list<One, K> = [One(K)]) -> i64 => 1\n",
        "const fn first() -> i64 => all<1>()\n",
        "const fn second() -> i64 => all<1>()\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:28 name/member.unknown TYPE-7",
            "m.hgl:5:29 name/member.unknown TYPE-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-7a: a use that no argument of the enclosing generic decides is told
/// where it is written, once, and not at each call of the generic.
#[test]
fn a_fixed_use_in_a_generic_is_told_where_it_is_written() {
    let checked = module(concat!(
        "enum Side { buy = 1, sell = 2 }\n",
        "struct Member<const K: i64> { side: Side = Side(K) }\n",
        "struct Outer<T> { a: Side = Member<7>().side\n    b: T }\n",
        "const fn side<const K: i64, T>(x: T, s: Side = Side(K)) -> Side => s\n",
        "const fn make<T>(x: T) -> Side => Member<7>().side\n",
        "const fn call<T>(x: T) -> Side => side<7>(x)\n",
        "const fn a() -> Side => make(1)\n",
        "const fn b() -> Side => make(\"a\")\n",
        "const fn c() -> Side => call(1)\n",
        "const fn d() -> Side => call(\"a\")\n",
        "const fn e() -> Side => Outer<i64>(b: 1).a\n",
        "const fn f() -> Side => Outer<str>(b: \"a\").a\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:29 name/member.unknown TYPE-7",
            "m.hgl:7:35 name/member.unknown TYPE-7",
            "m.hgl:8:35 name/member.unknown TYPE-7",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13: defaults whose instances never end are reported at the call that
/// leaves the first one out, and not silently left unread.
#[test]
fn defaults_that_never_end_reach_the_instance_limit() {
    let checked = module(concat!(
        "const fn next<const K: i64>(x: i64 = next<(K + 1)>()) -> i64 => x\n",
        "const fn left() -> i64 => next<0>()\n",
        "const fn given() -> i64 => next<0>(1)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:2:38 name/default.cycle UNIT-8",
            "m.hgl:3:27 type/generic.instance_limit GEN-13",
        ],
        "{}",
        checked.report
    );
}

/// GEN-13: the limit counts instances, so every default of one instance is
/// checked, however many it has.
#[test]
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
fn every_default_of_a_large_struct_is_judged() {
    let fields: String = (0..4096)
        .map(|index| format!("    f{index}: i64 = K + {index}\n"))
        .collect();
    let checked = module(&format!(
        "enum Side {{ buy = 1, sell = 2 }}\nstruct Big<const K: i64> {{\n{fields}    \
         s: Side = Side(K)\n}}\nconst fn bad() -> Side => Big<7>().s\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:4102:27 name/member.unknown TYPE-7"],
        "{}",
        checked.report
    );
}

/// GEN-2d, ERR-9: an argument that a call writes and that fails in an
/// instance is a `constant.failure`, though it reads as the parameter's
/// default does. The default itself fails as `generic.argument_constant`
/// (GEN-2d, condition 7), as it does where nothing is generic.
#[test]
fn a_written_argument_is_no_default_whatever_it_says() {
    let shared = "const fn inner<const a: i64, const b: i64 = 4 // a>() -> i64 => b\n\
                  struct Held<const a: i64, const b: i64 = 4 // a> { v: list<i64, a> }\n\
                  operator chosen<const a: i64>(v: list<i64, a>) -> i64\n\
                  impl const fn chosen<const a: i64, const b: i64 = 4 // a>(v: list<i64, a>) -> i64 => b\n";
    let bodies = [
        ("return inner<a, 4 // a>()", "constant.failure"),
        ("return inner<a>()", "generic.argument_constant"),
        ("return inner(a: a, b: 4 // a)", "constant.failure"),
        (
            "let held = Held<a, 4 // a>(v: xs)\n return 1",
            "constant.failure",
        ),
        (
            "let held = Held(v: xs)\n return 1",
            "generic.argument_constant",
        ),
        ("return chosen(xs)", "generic.argument_constant"),
    ];
    for (body, code) in bodies {
        let line = 9 + body.matches('\n').count();
        let checked = module(&format!(
            "{shared}const fn outer<const a: i64>(xs: list<i64, a>) -> i64 {{\n {body}\n}}\n\
             const fn fails() -> i64 => outer<0>([])\n\
             const fn works() -> i64 => outer<2>([1, 2])\n"
        ));
        let summary = checked.summary();
        assert_eq!(summary.len(), 1, "{body}\n{}", checked.report);
        assert!(
            summary[0].starts_with(&format!("m.hgl:{line}:")) && summary[0].contains(code),
            "{body}: {summary:?}\n{}",
            checked.report
        );
    }
}

/// GEN-8, OPS-2: the result type of equality cannot hide a bad operand.
#[test]
fn folded_defaults_check_the_written_operators() {
    for expression in [
        r#"[1 + "a"] == [2]"#,
        r#"1 + "a" == 2"#,
        "@2026-09-03T09:30+01:00[Europe/London] == 1",
    ] {
        let checked = module(&format!(
            "const fn n<const on: bool = {expression}>() -> bool => on\n"
        ));
        assert!(
            checked.findings.iter().any(|finding| {
                finding.at.starts_with("m.hgl:2:")
                    && finding.code == "operator/operator.no_candidate"
            }),
            "{}",
            checked.report
        );
    }
    let checked = module(concat!(
        "const fn n<const on: bool = [1 + 1] == [2]>() -> bool => on\n",
        "const fn c() -> bool => n()\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-13, EXPR-6: substitution decides the comparison even if the
/// connective skips it. A skipped division still cannot fail the call.
#[test]
fn skipped_comparisons_use_the_omitting_calls_types() {
    let control = module("const G: bool = true || 1 == \"a\"\n");
    assert!(control.rejected, "{}", control.report);
    for left in [
        "1",
        "@2026-09-03T09:30+01:00[Europe/London]",
        "@2026-09-03T09:30[Europe/London]",
    ] {
        let checked = module(&format!(
            "const fn n<T, const x: T, const on: bool = true || {left} == x>() -> bool => on\n\
             const fn c() -> bool => n<str, \"a\">()\n"
        ));
        assert!(
            checked.findings.iter().any(|finding| {
                finding.at.starts_with("m.hgl:3:")
                    && finding.code == "operator/operator.no_candidate"
            }),
            "{}",
            checked.report
        );
        assert!(
            !checked.report.contains("generic.argument_constant"),
            "{}",
            checked.report
        );
    }
    let checked = module(concat!(
        "const fn n<T, const x: T, const on: bool = true || 1 == x>() -> bool => on\n",
        "const fn integer() -> bool => n<i64, 2>()\n",
        "const fn mixed() -> bool => n<f64, 2.0>()\n",
        "const fn explicit() -> bool => n<str, \"a\", true>()\n",
        "const fn skip<const x: i64, const on: bool = true || 1 // x == 0>() -> bool => on\n",
        "const fn safe() -> bool => skip<0>()\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-5, EXPR-6: a candidate must admit the skipped comparison too.
#[test]
fn a_skipped_comparison_can_exclude_a_candidate() {
    for (default, value, valid) in [
        ("true", "\"a\"", true),
        ("true || 1 == x", "2", true),
        ("true || 1 == x", "\"a\"", false),
    ] {
        let checked = module(&format!(
            "operator choose<T, const x: T>(v: T) -> bool\n\
             impl const fn choose<T, const x: T, const on: bool = {default}>(v: T) -> bool => on\n\
             const fn c() -> bool => choose({value}, x: {value})\n"
        ));
        if valid {
            assert!(checked.summary().is_empty(), "{}", checked.report);
        } else {
            assert!(
                checked.findings.iter().any(|finding| {
                    finding.at.starts_with("m.hgl:4:")
                        && finding.code == "operator/operator.no_candidate"
                }),
                "{}",
                checked.report
            );
        }
    }
}

/// GEN-2b, GEN-10, GEN-13a: inference keeps the type of a marked
/// struct slot, including a slot after a tuple pack.
#[test]
fn inferred_collections_keep_their_slot_type() {
    for (signature, actual, accepted) in [
        (
            "<T, const k: list<i64>, ...As>(a: tuple<...As, Held<T, k>>)",
            "tuple<i64, bool, Held<list<str>, []>>",
            "tuple<i64, bool, Held<list<i64>, []>>",
        ),
        (
            "<T, const k: set<str>>(a: Held<T, k>)",
            "Held<list<i64>, [1]>",
            "Held<list<i64>, [1]>",
        ),
    ] {
        for operator in [false, true] {
            let (prefix, code) = if operator {
                (
                    "operator take<A>(a: A) -> i64\nimpl ",
                    "operator/operator.no_candidate",
                )
            } else {
                ("", "type/type.mismatch")
            };
            for (ty, valid) in [(actual, false), (accepted, true)] {
                let signature = if valid {
                    signature.replace("set<str>", "list<i64>")
                } else {
                    signature.to_string()
                };
                let checked = module(&format!(
                    "struct Held<T, const n: T> {{ v: i64 }}\n\
                     {prefix}const fn take{signature} -> i64 => 1\n\
                     const fn c(a: {ty}) -> i64 => take(a)\n"
                ));
                if valid {
                    assert!(checked.summary().is_empty(), "{}", checked.report);
                } else {
                    assert!(
                        checked.findings.iter().any(|finding| finding.code == code),
                        "{}",
                        checked.report
                    );
                }
            }
        }
    }
}

/// GEN-13b, TYPE-11: an unmarked slot keeps the supplied size's type.
#[test]
fn an_inferred_window_size_distinguishes_duration_from_ticks() {
    for size in ["3", "3s"] {
        let checked = module(&format!(
            "struct Un<n> {{ w: rolling_window<f64, n> }}\n\
             fn ticks<const n: i64>(x: Un<n>) -> i64 {{ when {{ return 1 }} }}\n\
             fn window(x: Un<{size}>) -> i64 => ticks(x)\n"
        ));
        if size == "3" {
            assert!(checked.summary().is_empty(), "{}", checked.report);
        } else {
            assert!(
                checked.findings.iter().any(|finding| {
                    finding.at.starts_with("m.hgl:4:") && finding.code == "type/type.mismatch"
                }),
                "{}",
                checked.report
            );
        }
    }
}

/// GEN-8, OPS-2: a sibling reading an earlier parameter cannot defer
/// a concrete error, even when no call ever takes the default.
#[test]
fn a_generic_read_does_not_hide_a_concrete_operator_failure() {
    for (parameters, left) in [("const b: bool", "b"), ("T, const x: T", "1 == x")] {
        let checked = module(&format!(
            "const fn n<{parameters}, const on: bool = {left} || (1 + \"a\" == 2)>() -> bool => on\n"
        ));
        assert!(
            checked.findings.iter().any(|finding| {
                finding.primary == "+" && finding.code == "operator/operator.no_candidate"
            }),
            "{}",
            checked.report
        );
    }
}

const RESULT_OVERLOADS: &str = concat!(
    "operator make<T>() -> T\n",
    "impl const fn make() -> i64 => 1\n",
    "impl const fn make() -> str => \"x\"\n",
    "const fn pass<U>(v: U) -> U => v\n",
    "const fn wrap<U>(v: U) -> list<U> => [v]\n",
    "const fn same<U>(fixed: U, rest: ...U) -> U => fixed\n",
);

/// GEN-5, GEN-13: the requested result can decide an operator even
/// when none of its operands reads a generic parameter.
#[test]
fn a_default_can_take_its_operator_result_from_the_call() {
    let header = RESULT_OVERLOADS;
    for (expression, integer, text, bad_type) in [
        ("make()", "i64", "str", "bool"),
        ("pass(make())", "i64", "str", "bool"),
        ("pass(pass(make()))", "i64", "str", "bool"),
        ("pass(v: make())", "i64", "str", "bool"),
        ("same(make(), make())", "i64", "str", "bool"),
        ("wrap(make())", "list<i64>", "list<str>", "list<bool>"),
    ] {
        let header = format!("{header}const fn n<T, const x: T = {expression}>() -> T => x\n");
        let checked = module(&format!(
            "{header}const fn integer() -> {integer} => n<{integer}>()\n\
             const fn text() -> {text} => n<{text}>()\n\
             const fn given() -> bool => n<bool, true>()\n"
        ));
        assert!(checked.summary().is_empty(), "{}", checked.report);

        let bad = module(&format!(
            "{header}const fn bad() -> {bad_type} => n<{bad_type}>()\n"
        ));
        assert!(
            bad.findings.iter().any(|finding| {
                finding.at.starts_with("m.hgl:9:")
                    && finding.code == "operator/operator.no_candidate"
            }),
            "{}",
            bad.report
        );
    }

    let fixed = module(&format!(
        "{header}const fn n<T, const x: T, const p: tuple<T, i64> = (x, make())>() -> bool => true\n"
    ));
    assert!(fixed.summary().is_empty(), "{}", fixed.report);

    let child = module("const fn n<T, const x: T = (1 + \"a\") == 2>() -> T => x\n");
    assert!(
        child.findings.iter().any(|finding| {
            finding.primary == "+" && finding.code == "operator/operator.no_candidate"
        }),
        "{}",
        child.report
    );
}

/// FN-8, GEN-5: isolate the operator in the pack from the fixed input.
#[test]
fn a_homogeneous_pack_entry_takes_the_requested_result() {
    let header = format!(
        "{RESULT_OVERLOADS}const fn n<T, const v: T, const x: T = same(v, make())>() -> T => x\n"
    );
    let good = module(&format!("{header}const fn good() -> i64 => n<i64, 1>()\n"));
    assert!(good.summary().is_empty(), "{}", good.report);
    let bad = module(&format!(
        "{header}const fn bad() -> bool => n<bool, true>()\n"
    ));
    assert!(
        bad.findings.iter().any(|finding| {
            finding.at.starts_with("m.hgl:9:") && finding.code == "operator/operator.no_candidate"
        }),
        "{}",
        bad.report
    );
}

/// GEN-8, EXPR-8: only the first tuple entry needs the call's type.
#[test]
fn a_fixed_tuple_entry_is_checked_at_the_declaration() {
    let header =
        "const fn n<T, const x: T, const p: tuple<T, bool> = (x, 1 == \"a\")>() -> bool => true\n";
    for calls in [
        "",
        concat!(
            "const fn first() -> bool => n<i64, 1>()\n",
            "const fn second() -> bool => n<str, \"s\">()\n",
        ),
    ] {
        let checked = module(&format!("{header}{calls}"));
        let mut errors = checked
            .findings
            .iter()
            .filter(|finding| finding.code == "operator/operator.no_candidate");
        assert!(
            errors.next().is_some_and(|finding| {
                finding.primary == "==" && finding.at.starts_with("m.hgl:2:")
            }),
            "{}",
            checked.report
        );
        assert!(errors.next().is_none(), "{}", checked.report);
    }
}

/// ERR-9, GEN-8: a concrete comparison fails at its declaration once,
/// regardless of how many calls omit the default.
#[test]
fn a_known_operand_type_needs_no_diagnostic_at_each_omission() {
    let checked = module(concat!(
        "const fn n<const x: str, const on: bool = true || 1 == x>() -> bool => on\n",
        "const fn first() -> bool => n<\"a\">()\n",
        "const fn second() -> bool => n<\"b\">()\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(finding.code, "operator/operator.no_candidate");
    assert_eq!(finding.primary, "==");
    assert!(finding.at.starts_with("m.hgl:2:"), "{}", checked.report);
}

/// GEN-5, EXPR-6: folding cannot break a tie with a Core candidate.
#[test]
fn ambiguous_symbols_reject_defaults_and_exclude_candidates() {
    let competing = "impl const fn and_(lhs: bool, rhs: bool) -> bool => false\n";
    let checked = module(&format!(
        "{competing}const fn n<const on: bool = true && false>() -> bool => on\n"
    ));
    assert!(
        checked.findings.iter().any(|finding| {
            finding.primary == "&&" && finding.code == "operator/operator.ambiguous"
        }),
        "{}",
        checked.report
    );
    let candidate = concat!(
        "operator choose<T, const x: T>(v: T) -> bool\n",
        "impl const fn choose<T, const x: T, const on: bool = false && x>(v: T) -> bool => on\n",
        "const fn c() -> bool => choose(true, x: true)\n",
    );
    let control = module(candidate);
    assert!(control.summary().is_empty(), "{}", control.report);
    let checked = module(&format!("{competing}{candidate}"));
    assert!(
        checked.findings.iter().any(|finding| {
            finding.at.starts_with("m.hgl:5:") && finding.code == "operator/operator.no_candidate"
        }),
        "{}",
        checked.report
    );
}

/// GEN-6g, EXPR-6: the operator alone declares the omitted option.
/// Its own substitutions decide the comparison, unless the call supplies it.
#[test]
fn a_public_only_default_checks_operators_with_public_arguments() {
    let checked = module(concat!(
        "operator choose<T, const x: T, const on: bool = true || 1 == x>(v: T) -> bool\n",
        "impl const fn choose<U, const x: U>(v: U) -> bool => true\n",
        "const fn integer() -> bool => choose(2, x: 2)\n",
        "const fn given() -> bool => choose(\"a\", x: \"a\", on: true)\n",
        "const fn omitted() -> bool => choose(\"a\", x: \"a\")\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:31 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-2b, GEN-5: an empty list inferred from the requested result
/// keeps the element type of the struct slot that supplied it.
#[test]
fn the_requested_result_fixes_an_inferred_candidates_slot_type() {
    let checked = module(concat!(
        "struct Held<T, const n: T> { v: i64 }\n",
        "operator made<R>() -> R\n",
        "impl const fn made<T, const k: list<i64>>() -> Held<T, k> => Held<T, k>(v: 1)\n",
        "const fn good() -> Held<list<i64>, []> => made()\n",
        "const fn bad() -> Held<list<str>, []> => made()\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:6:42 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-2d, GEN-13: a default that names another parameter is of that one's
/// type, which the call gives, and so is no value of every type (#2077).
#[test]
fn a_default_has_the_type_of_the_parameter_it_names() {
    for (generics, good, bad) in [
        (
            "T, const x: i64, const y: T = x",
            "f<i64, 1>()",
            "f<str, 1>()",
        ),
        (
            "T, const y: T = x, const x: i64",
            "f<i64>(x: 1)",
            "f<str>(x: 1)",
        ),
        (
            "T, U, const x: U, const y: T = x",
            "f<i64, i64, 1>()",
            "f<str, i64, 1>()",
        ),
    ] {
        let source = |ty: &str, call: &str| {
            format!(
                "const fn f<{generics}>() -> T => y\n\
                 const fn use_it() -> {ty} => {call}\n"
            )
        };
        let checked = module(&source("i64", good));
        assert!(checked.summary().is_empty(), "{}", checked.report);
        let checked = module(&source("str", bad));
        assert_eq!(
            checked.summary(),
            ["m.hgl:3:29 type/type.mismatch GEN-13"],
            "{generics}\n{}",
            checked.report
        );
    }
}

/// GEN-13: the call can decide the type of what is given to a fixed one, by
/// itself or in an aggregate (EXPR-9).
#[test]
fn a_default_of_a_known_type_is_held_to_what_the_call_gives() {
    for (ty, default, result) in [("str", "x", "y"), ("list<str>", "[x]", "y[0]")] {
        let source = |given: &str| {
            format!(
                "const fn f<U, const x: U, const y: {ty} = {default}>() -> str => {result}\n\
                 const fn use_it() -> str => f<{given}>()\n"
            )
        };
        let checked = module(&source("str, \"a\""));
        assert!(checked.summary().is_empty(), "{}", checked.report);
        let checked = module(&source("i64, 1"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:3:29 type/type.mismatch GEN-13"],
            "{default}\n{}",
            checked.report
        );
    }
}

/// GEN-13, ERR-9: where no call decides either type, the declaration is
/// wrong, whether a call takes the default or not.
#[test]
fn a_default_of_a_known_type_is_judged_where_it_is_declared() {
    let declaration = "const fn f<const x: i64, const y: str = x>() -> str => y\n";
    for call in ["", "const fn use_it() -> str => f<1>()\n"] {
        let checked = module(&format!("{declaration}{call}"));
        assert_eq!(
            checked.summary(),
            ["m.hgl:2:41 type/type.mismatch GEN-13"],
            "{}",
            checked.report
        );
    }
}

/// ERR-12, GEN-13: a `T?` that holds a value is read as its T, and a null
/// is no T.
#[test]
fn a_default_reads_the_nullable_parameter_it_names() {
    let declaration = "const fn f<T, const x: T?, const y: T = x>() -> T => y\n";
    let checked = module(&format!(
        "{declaration}const fn use_it() -> i64 => f<i64, 1>()\n"
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let checked = module(&format!(
        "{declaration}const fn use_it() -> i64 => f<i64, null>()\n"
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:3:29 type/type.mismatch GEN-13"],
        "{}",
        checked.report
    );
}

/// ERR-12, TYPE-8: each name in an aggregate is read for its own place. A box
/// beside it does not keep the `T?` from being read as its T.
#[test]
fn a_nullable_parameter_beside_a_box_is_read_for_its_own_place() {
    let declaration =
        "const fn f<U, const x: U?, const y: tuple<i64, any> = (x, true)>() -> i64 => y[0]\n";
    let checked = module(&format!(
        "{declaration}const fn use_it() -> i64 => f<i64, 1>()\n"
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    for given in ["i64, null", "str, \"a\""] {
        let checked = module(&format!(
            "{declaration}const fn use_it() -> i64 => f<{given}>()\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:3:29 type/type.mismatch GEN-13"],
            "{given}\n{}",
            checked.report
        );
    }
}

/// GEN-5, GEN-13: a candidate whose default is of another type than the call
/// gives its parameter is not admitted.
#[test]
fn a_candidates_default_has_the_type_of_the_parameter_it_names() {
    let checked = module(concat!(
        "operator pick<T, const x: i64>(v: T) -> T\n",
        "impl const fn pick<T, const x: i64, const y: T = x>(v: T) -> T => y\n",
        "const fn good() -> i64 => pick(2, x: 1)\n",
        "const fn bad() -> str => pick(\"a\", x: 1)\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:5:26 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-6g, GEN-13: so is one that the candidate takes from the operator. The
/// call is rejected once, by the operator's own reading or the candidate's.
#[test]
fn an_inherited_default_has_the_type_of_the_parameter_it_names() {
    let head = concat!(
        "operator pick<T, const x: i64, const y: T = x>(v: T) -> T\n",
        "impl const fn pick<T, const x: i64, const y: T>(v: T) -> T => y\n",
    );
    let checked = module(&format!("{head}const fn good() -> i64 => pick(2, x: 1)\n"));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let checked = module(&format!(
        "{head}const fn bad() -> str => pick(\"a\", x: 1)\n"
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert!(finding.at.starts_with("m.hgl:4:"), "{}", checked.report);
    assert!(
        ["operator/operator.no_candidate", "type/type.mismatch"].contains(&finding.code.as_str()),
        "{}",
        checked.report
    );
}

/// GEN-13a, GEN-3, UNIT-8: the tested type can be an abstract one, beside a
/// `requires` of its parent, and a call can still give the argument.
#[test]
fn a_default_tests_for_an_abstract_kind_of_its_argument() {
    let checked = module(concat!(
        "abstract struct Trade { book: str }\n",
        "struct Spot : Trade {}\n",
        "abstract struct Deferred : Trade {}\n",
        "struct Forward : Deferred { months: i64 }\n",
        "const fn label<T>(trade: T, later: bool = T is Deferred) -> str requires T is Trade =>\n",
        "    if later { trade.book + \" later\" } else { trade.book + \" now\" }\n",
        "const fn spot() -> str => label(Spot(book: \"a\"))\n",
        "const fn forward() -> str => label(Forward(book: \"b\", months: 1))\n",
        "const fn given() -> str => label(Forward(book: \"b\", months: 1), false)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-13a, EXPR-34: `T is S` asks of a type or of a value, so a default that
/// tests `T` does not make it a value. `T == 1` still does.
#[test]
fn a_type_test_in_a_default_does_not_make_its_parameter_a_value() {
    let checked = module(concat!(
        "struct Round { radius: i64 }\n",
        "const fn tested<T>(x: T, d: bool = T is Round) -> bool => d\n",
        "const fn grouped<T>(x: T, d: bool = (T) is Round) -> bool => d\n",
        "const fn branch<T>(x: T, d: i64 = if T is i64 { 1 } else { 2 }) -> i64 => d\n",
        "const fn both<T, U>(x: T, y: U, d: bool = T is U) -> bool => d\n",
        "const fn alone<T>(d: bool = T is Round) -> bool => d\n",
        "const fn used() -> bool => tested(1) || grouped(1) || both(1, 2) || alone<Round>()\n",
        "const fn chosen() -> i64 => branch(1) + branch(\"a\")\n",
        "const fn valued<T>(x: T, d: bool = T == 1) -> bool => d\n",
    ));
    assert_eq!(
        checked.summary(),
        ["m.hgl:10:36 type/generic.kind_conflict GEN-13"],
        "{}",
        checked.report
    );
}

/// GEN-2, GEN-2e, GEN-8: a generic default can hold a call that is chosen by
/// its result where a constructor's field or a written type argument gives
/// that result. The call that leaves the default out chooses it, or is
/// rejected for it.
#[test]
fn a_default_can_choose_a_call_by_a_result_that_the_call_decides() {
    let head = "\
operator make<T>() -> T
impl const fn make() -> i64 => 1
impl const fn make() -> str => \"x\"
struct Boxed<U> { v: U }
struct Two<A, B> {
    a: Boxed<A>
    b: B
}
const fn pass<U>(v: U) -> U => v
const fn size<U>(v: U) -> i64 => 3
";
    let lines = head.lines().count();
    for (ty, default) in [
        ("Boxed<T>", "Boxed(v: make())"),
        ("Boxed<T>", "Boxed<T>(v: make())"),
        ("Two<i64, T>", "Two(a: Boxed(v: 1), b: make())"),
        ("T", "pass<T>(make())"),
        ("T", "pass(pass<T>(make()))"),
        ("i64", "size<T>(make())"),
    ] {
        let declared = format!("{head}const fn n<T, const x: {ty} = {default}>() -> {ty} => x\n");
        let result = |given: &str| ty.replace('T', given).replace(&format!("{given}wo"), "Two");
        let good = format!(
            "const fn one() -> {} => n<i64>()\nconst fn two() -> {} => n<str>()\n",
            result("i64"),
            result("str")
        );
        let checked = module(&format!("{declared}{good}"));
        assert!(checked.findings.is_empty(), "{default}\n{}", checked.report);
        let bad = format!("const fn bad() -> {} => n<f64>()\n", result("f64"));
        let checked = module(&format!("{declared}{bad}"));
        assert_eq!(checked.findings.len(), 1, "{default}\n{}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(finding.code, "operator/operator.no_candidate");
        let line = format!("m.hgl:{}:", lines + 3);
        assert!(
            finding.at.starts_with(&line),
            "{default}\n{}",
            checked.report
        );
    }
}

/// GEN-8, OPS-2: a written type argument, or a field's own type, that no
/// call changes leaves nothing to decide: the default rejects as declared.
#[test]
fn a_default_with_a_fixed_result_rejects_where_it_is_declared() {
    let head = "\
operator make<T>() -> T
impl const fn make() -> i64 => 1
impl const fn make() -> str => \"x\"
struct Flagged<U> {
    v: U
    w: bool
}
const fn pass<U>(v: U) -> U => v
const fn size<U>(v: U) -> i64 => 3
";
    let line = head.lines().count() + 2;
    for (ty, default, code) in [
        (
            "i64",
            "pass<bool>(make())",
            "operator/operator.no_candidate",
        ),
        ("i64", "size(make())", "operator/operator.ambiguous"),
        (
            "Flagged<T>",
            "Flagged<T>(v: make(), w: make())",
            "operator/operator.no_candidate",
        ),
    ] {
        let checked = module(&format!(
            "{head}const fn n<T, const x: {ty} = {default}>() -> i64 => 1\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{default}\n{}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(finding.code, code, "{default}\n{}", checked.report);
        assert!(
            finding.at.starts_with(&format!("m.hgl:{line}:")),
            "{default}\n{}",
            checked.report
        );
    }
}

/// GEN-7 condition 4, UNIT-8, GEN-8d, EXPR-6: skipping evaluation still
/// requires a candidate for the operand type supplied by the omitting call.
#[test]
fn a_written_type_decides_an_operator_operand_in_a_default() {
    let head = "\
operator probe<T>(v: T) -> bool
impl const fn probe(v: i64?) -> bool => true
const fn nothing<U>() -> U? => null
";
    let declared = format!(
        "{head}const fn n<T, const on: bool = true || probe(nothing<T>())>() -> bool => on\n"
    );
    let checked = module(&format!(
        "{declared}const fn good() -> bool => n<i64>()\n\
         const fn given() -> bool => n<str, false>()\n"
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);

    let checked = module(&format!("{declared}const fn bad() -> bool => n<str>()\n"));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    let finding = &checked.findings[0];
    assert_eq!(finding.code, "operator/operator.no_candidate");
    assert!(finding.at.starts_with("m.hgl:6:"), "{}", checked.report);

    // UNIT-8: neither a concrete argument nor a fixed result depends on T.
    for operand in [
        "nothing<str>()",
        "fixed<T>()",
        "keep<str, T>(nothing<T>())",
        "nothing<list<T>>()",
    ] {
        let checked = module(&format!(
            "{head}const fn fixed<U>() -> str? => null\n\
             const fn keep<A, B>(v: B?) -> A? => null\n\
             const fn n<T, const on: bool = true || probe({operand})>() -> bool => on\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(finding.code, "operator/operator.no_candidate");
        assert_eq!(finding.primary, "probe", "{}", checked.report);
    }
}

/// UNIT-8, GEN-8b,d, TYPE-10: a later pack entry or a list extent in a
/// written type can decide whether a candidate takes the operand.
#[test]
fn default_operands_keep_pack_entries_and_list_extents() {
    for (parameter, input, operand, good, bad) in [
        ("T", "tuple<i64, str>?", "blank<i64, T>()", "str", "i64"),
        (
            "const N: i64",
            "list<i64, 2>?",
            "nothing<list<i64, N>>()",
            "2",
            "3",
        ),
        ("const N: i64", "list<i64, 2>?", "blank_size<N>()", "2", "3"),
    ] {
        let declared = format!(
            "operator probe<U>(v: U) -> bool\n\
             impl const fn probe(v: {input}) -> bool => true\n\
             const fn blank<...Ts>() -> tuple<...Ts>? => null\n\
             const fn nothing<U>() -> U? => null\n\
             const fn blank_size<const M: i64>() -> list<i64, M>? => null\n\
             const fn n<{parameter}, const on: bool = true || probe({operand})>() -> bool => on\n"
        );
        let checked = module(&format!(
            "{declared}const fn good() -> bool => n<{good}>()\n"
        ));
        assert!(checked.findings.is_empty(), "{operand}\n{}", checked.report);
        let checked = module(&format!("{declared}const fn bad() -> bool => n<{bad}>()\n"));
        assert_eq!(checked.findings.len(), 1, "{operand}\n{}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(finding.code, "operator/operator.no_candidate");
        assert!(
            finding.at.starts_with("m.hgl:8:"),
            "{operand}\n{}",
            checked.report
        );
    }
}

/// UNIT-8, GEN-5, GEN-1c: one candidate must fit the whole call with one
/// binding per parameter, even when no call takes the default.
#[test]
fn a_default_with_no_consistent_operand_binding_rejects_at_declaration() {
    for (public, candidate, call) in [
        (
            "<A, B>(x: A, y: B) -> bool",
            "(x: i64, y: i64?) -> bool => true",
            "probe(\"x\", nothing<T>())",
        ),
        (
            "<A>(x: A) -> bool",
            "(x: tuple<i64, str>?) -> bool => true",
            "probe(blank<T, T>())",
        ),
        (
            "<R, A>(x: A) -> R",
            "(x: i64?) -> str => \"x\"",
            "probe<bool>(nothing<T>())",
        ),
    ] {
        let checked = module(&format!(
            "operator probe{public}\n\
             impl const fn probe{candidate}\n\
             const fn blank<...Ts>() -> tuple<...Ts>? => null\n\
             const fn nothing<U>() -> U? => null\n\
             const fn n<T, const on: bool = true || {call}>() -> bool => on\n"
        ));
        assert_eq!(checked.findings.len(), 1, "{call}\n{}", checked.report);
        let finding = &checked.findings[0];
        assert_eq!(finding.code, "operator/operator.no_candidate");
        assert!(
            finding.at.starts_with("m.hgl:6:"),
            "{call}\n{}",
            checked.report
        );
    }
}

/// UNIT-8, TYPE-10, TYPE-14: the same fixed list fits both nullable
/// inputs, regardless of which parameter names its extent first.
#[test]
fn a_default_can_use_the_common_fixed_list_in_either_order() {
    for (x, y) in [
        ("list<i64>?", "list<i64, 2>?"),
        ("list<i64, 2>?", "list<i64>?"),
    ] {
        let declared = format!(
            "operator probe<A, B>(x: A, y: B) -> bool\n\
             impl const fn probe(x: {x}, y: {y}) -> bool => true\n\
             const fn nothing<U>() -> U? => null\n\
             const fn n<T, const on: bool = true || probe(nothing<T>(), nothing<T>())>() -> bool => on\n"
        );
        let good = module(&format!(
            "{declared}const fn good() -> bool => n<list<i64, 2>>()\n"
        ));
        assert!(good.findings.is_empty(), "{x}, {y}\n{}", good.report);
        let bad = module(&format!(
            "{declared}const fn bad() -> bool => n<list<i64, 3>>()\n"
        ));
        assert_eq!(bad.findings.len(), 1, "{}", bad.report);
        assert_eq!(bad.findings[0].code, "operator/operator.no_candidate");
        assert!(bad.findings[0].at.starts_with("m.hgl:6:"), "{}", bad.report);
    }
}

/// UNIT-8, GEN-5e: crossing inputs tie for every matching T unless
/// another substitution selects a unique candidate.
#[test]
fn a_default_needs_a_unique_winner_for_some_operand_type() {
    let tied = "\
operator probe<A, B, C>(x: B, y: C, v: A) -> bool
impl const fn probe(x: i64, y: any, v: i64?) -> bool => true
impl const fn probe(x: any, y: i64, v: i64?) -> bool => true
const fn nothing<U>() -> U? => null
const fn n<T, const on: bool = true || probe(1, 1, nothing<T>())>() -> bool => on
";
    // ERR-9: an omission that matches neither candidate adds no second error.
    for suffix in ["", "const fn missing() -> bool => n<str>()\n"] {
        let checked = module(&format!("{tied}{suffix}"));
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "operator/operator.ambiguous");
        assert_eq!(checked.findings[0].primary, "probe");
    }

    let possible = format!("{tied}impl const fn probe(x: i64, y: i64, v: str?) -> bool => true\n");
    let good = module(&format!("{possible}const fn good() -> bool => n<str>()\n"));
    assert!(good.findings.is_empty(), "{}", good.report);
    let bad = module(&format!("{possible}const fn bad() -> bool => n<i64>()\n"));
    assert_eq!(bad.findings.len(), 1, "{}", bad.report);
    assert_eq!(bad.findings[0].code, "operator/operator.ambiguous");
    assert!(bad.findings[0].at.starts_with("m.hgl:8:"), "{}", bad.report);
}

/// GEN-2a.4, GEN-2d.8 (#5324): a struct's default that a value function or an
/// `if` computes has its one value where the struct is named bare, where it is
/// constructed and beside the same argument written out.
#[test]
fn a_struct_default_that_a_call_computes_is_its_value() {
    for default in ["three()", "if C3 == 3 { 3 } else { 4 }", "(three() + 0)"] {
        let shared = format!(
            "const C3: i64 = 3\n\
             const fn three() -> i64 => 3\n\
             struct K<const n: i64 = {default}> {{ v: list<i64, n> }}\n\
             struct G<const n: i64 = {default}> {{ v: i64 }}\n\
             const fn gn<const n: i64>(x: G<n>) -> i64 => n\n"
        );
        let accepted = module(&format!(
            "{shared}const fn bare() -> K => K(v: [1, 2, 3])\n\
             const fn written(x: K<three()>) -> K => x\n\
             const fn literal(x: K) -> K<3> => x\n\
             const fn constructed() -> G<3> {{\n    let g = G(v: 1)\n    return g\n}}\n\
             const fn inferred() -> i64 => gn(G(v: 1))\n"
        ));
        assert!(
            accepted.summary().is_empty(),
            "{default}\n{}",
            accepted.report
        );
        let rejected = module(&format!(
            "{shared}const fn bare(x: K) -> K<4> => x\n\
             const fn constructed() -> G<4> {{\n    let g = G(v: 1)\n    return g\n}}\n"
        ));
        let lines: Vec<_> = rejected
            .findings
            .iter()
            .map(|finding| (finding.at.as_str(), finding.code.as_str()))
            .collect();
        assert_eq!(
            lines,
            [
                ("m.hgl:7:32", "type/type.mismatch"),
                ("m.hgl:10:12", "type/type.mismatch")
            ],
            "{default}\n{}",
            rejected.report
        );
    }
}

/// GEN-2d.8, TST-26 (#5324): a struct's default has the value its declaration
/// gives it, where a test that declares a candidate of its own names the
/// struct bare and where it constructs one.
#[test]
fn a_tests_candidate_does_not_change_a_struct_default() {
    let checked = module(concat!(
        "operator kind<T>(value: T) -> i64\n",
        "impl const fn kind(value: any) -> i64 => 3\n",
        "struct G<const n: i64 = kind(7)> { v: i64 }\n",
        "const fn bare(x: G) -> G<3> => x\n",
        "test t {\n",
        "    impl const fn kind(value: i64) -> i64 => 1\n",
        "    let made = G(v: 1)\n",
        "    let named: G = made\n",
        "    let three: G<3> = named\n",
        "    assert bare(three).v == 1\n",
        "}\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// GEN-2d.8, TST-1 (#5543): so has one that compares two struct constants,
/// which are compared once their fields are read, also where another default
/// names it, before or after it, where the two are parameters that it names,
/// and within a list, beside a comparison of two scalars too. An argument that
/// the test writes sees the test's candidate.
#[test]
fn a_tests_compare_does_not_change_a_struct_default() {
    let shared = concat!(
        "struct T { x: i64 }\n",
        "const A: T = T(x: 1)\n",
        "const B: T = T(x: 2)\n",
        "struct G<const b: bool = (A == B)> { v: i64 }\n",
        "struct H<const b: bool = (A == B), const c: bool = !b> { v: i64 }\n",
        "struct W<const b: bool> { v: i64 }\n",
        "struct R<const c: bool = !b, const b: bool = (A == B)> { v: i64 }\n",
        "struct X<const x: T = A, const y: T = B, const b: bool = (x == y)> { v: i64 }\n",
        "struct Y<const x: T = A, const y: T = B, const b: bool = (x == y)> {\n",
        "    v: i64\n    w: W<b>\n}\n",
        "struct L<const b: bool = (A == B), const xs: list<bool> = [b]> { v: i64 }\n",
        "struct M<const xs: list<bool> = [A == B]> { v: i64 }\n",
        "struct V<const xs: list<bool>> { v: i64 }\n",
        // GEN-5: what the declaration sees for two scalars is read at once.
        "impl const fn compare_(lhs: i64, rhs: i64) -> CmpResult => .greater\n",
        "struct Mix<const xs: list<bool> = [A == B, 1 < 2]> { v: i64 }\n",
    );
    let compare = "impl const fn compare_(a: T, b: T) -> CmpResult => .equivalent";
    for (ty, given, findings) in [
        ("G", "G<false>(v: 1)", 0),
        ("G", "G<true>(v: 1)", 1),
        ("G<false>", "G(v: 1)", 0),
        ("G<true>", "G(v: 1)", 1),
        ("H", "H<false, true>(v: 1)", 0),
        ("H", "H<true, false>(v: 1)", 1),
        ("H<false, true>", "H(v: 1)", 0),
        ("H<true, false>", "H(v: 1)", 1),
        ("R", "R<true, false>(v: 1)", 0),
        ("R", "R<false, true>(v: 1)", 1),
        ("R<true, false>", "R(v: 1)", 0),
        ("R<false, true>", "R(v: 1)", 1),
        ("X", "X(v: 1)", 0),
        // The field says what `b` is of the constructed one.
        ("Y", "Y(v: 1, w: W<false>(v: 1))", 0),
        ("Y", "Y(v: 1, w: W<true>(v: 1))", 1),
        ("L", "L<false, [false]>(v: 1)", 0),
        ("L", "L<true, [true]>(v: 1)", 1),
        ("L", "L(v: 1)", 0),
        ("M", "M<[false]>(v: 1)", 0),
        ("M", "M<[true]>(v: 1)", 1),
        ("M", "M(v: 1)", 0),
        ("M<[false]>", "M(v: 1)", 0),
        ("M<[true]>", "M(v: 1)", 1),
        ("Mix<[false, false]>", "Mix(v: 1)", 0),
        ("Mix<[true, false]>", "Mix(v: 1)", 1),
        ("Mix", "Mix(v: 1)", 0),
        ("Mix", "Mix<[false, false]>(v: 1)", 0),
        ("Mix", "Mix<[true, false]>(v: 1)", 1),
        ("V<[(A == B)]>", "V<[true]>(v: 1)", 0),
        ("V<[true]>", "V<[(A == B)]>(v: 1)", 0),
        ("V<[(A == B)]>", "V<[(A == B)]>(v: 1)", 0),
        ("V<[(A == B)]>", "V<[false]>(v: 1)", 1),
        ("W<(A == B)>", "W<true>(v: 1)", 0),
        ("W<(A == B)>", "W<false>(v: 1)", 1),
    ] {
        // GEN-2: a place would give a construction its arguments.
        let checked = module(&format!(
            "{shared}test t {{\n    {compare}\n    let made = {given}\n    \
             let x: {ty} = made\n    assert x.v == 1\n}}\n"
        ));
        assert_eq!(
            checked.summary().len(),
            findings,
            "{ty} = {given}\n{}",
            checked.report
        );
    }
}

/// TST-1, TST-26, EXPR-9, ERR-9 (#5543): a module function's generic value
/// argument keeps its module candidate when called from a test (TST-26). A
/// test's own generic function sees the test's candidate (TST-1) and reports
/// the repeated key once, whether or not the argument names a parameter.
#[test]
fn a_tests_compare_repeats_a_key_in_a_called_function() {
    for entry in ["1", "N"] {
        for (compare, test_findings) in [
            ("", &[][..]),
            (
                "impl const fn compare_(a: T, b: T) -> CmpResult => .equivalent",
                &["type/dict.duplicate_key"][..],
            ),
        ] {
            let checked = module(&format!(
                "struct T {{ x: i64 }}\n\
                 const A: T = T(x: 1)\n\
                 const B: T = T(x: 2)\n\
                 const fn flags<const D: dict<bool, i64>>() -> i64 => len(D)\n\
                 const fn relay<const N: i64>() -> i64 => \
                 N + flags<{{(A == B): {entry}, true: 2}}>()\n\
                 test t {{\n    {compare}\n    assert relay<1>() == 3\n}}\n"
            ));
            let codes: Vec<_> = (checked.findings.iter())
                .map(|finding| finding.code.as_str())
                .collect();
            assert_eq!(
                codes,
                &[][..],
                "module {entry} {compare}\n{}",
                checked.report
            );

            let checked = module(&format!(
                "struct T {{ x: i64 }}\n\
                 const A: T = T(x: 1)\n\
                 const B: T = T(x: 2)\n\
                 const fn flags<const D: dict<bool, i64>>() -> i64 => len(D)\n\
                 test t {{\n    {compare}\n    \
                 const fn relay<const N: i64>() -> i64 => \
                 N + flags<{{(A == B): {entry}, true: 2}}>()\n    \
                 assert relay<1>() == 3\n}}\n"
            ));
            let codes: Vec<_> = (checked.findings.iter())
                .map(|finding| finding.code.as_str())
                .collect();
            assert_eq!(
                codes, test_findings,
                "test {entry} {compare}\n{}",
                checked.report
            );
        }
    }
}

/// EXPR-9, ERR-9, GEN-7p (#5543): one call leads to two instances. Where a key
/// repeats another one in each, both are told. Where both repeat the same one,
/// it is told once and names both instances, in a test and outside one.
#[test]
fn two_instances_of_one_call_tell_each_repeated_key_once() {
    let compare = "impl const fn compare_(a: T, b: T) -> CmpResult => .equivalent";
    let told = |(ty, keys, other): (&str, &str, &str), call: &str| {
        let checked = module(&format!(
            "struct T {{ x: i64 }}\n\
             const A: T = T(x: 1)\n\
             const B: T = T(x: 2)\n\
             const fn flags<const D: dict<bool, i64>>() -> i64 => len(D)\n\
             const fn relay<const N: {ty}>() -> i64 => flags<{{{keys}}}>()\n\
             const fn both<const X: {ty}>() -> i64 => relay<X>() + relay<({other})>()\n\
             {call}\n"
        ));
        for finding in &checked.findings {
            assert_eq!(
                finding.code, "type/dict.duplicate_key",
                "{}",
                checked.report
            );
        }
        (checked.findings.len(), checked.report)
    };
    let tested = |compare: &str, given: &str| {
        format!("test t {{\n    {compare}\n    assert both<{given}>() > 0\n}}")
    };
    let names = |report: &str, instances: [&str; 2]| {
        for instance in instances {
            assert!(report.contains(instance), "{instance}\n{report}");
        }
    };
    // The last key is `N` in one instance and `!N` in the other, whichever of
    // the two values the comparison has.
    let apart = ("bool", "(N): 1, (!N): 2, (A == B): 3", "!X");
    let outside = "const fn trigger() -> i64 => both<true>()".to_string();
    for call in [tested("", "true"), tested(compare, "true"), outside] {
        let (count, report) = told(apart, &call);
        assert_eq!(count, 2, "{call}\n{report}");
        names(&report, ["relay<true>", "relay<false>"]);
    }
    // TST-26: a module function keeps its ordinary candidates when called from
    // a test; a test's own declarations see the test's candidate (TST-1).
    let same = ("i64", "(A == B): N, true: 2", "X + 1");
    let (count, report) = told(same, &tested(compare, "1"));
    assert_eq!(count, 0, "{report}");
    let (count, report) = told(same, &tested("", "1"));
    assert_eq!(count, 0, "{report}");
    let told_in_test = |compare: &str| {
        let checked = module(&format!(
            "struct T {{ x: i64 }}\n\
             const A: T = T(x: 1)\n\
             const B: T = T(x: 2)\n\
             const fn flags<const D: dict<bool, i64>>() -> i64 => len(D)\n\
             test t {{\n    {compare}\n    \
             const fn relay<const N: i64>() -> i64 => flags<{{(A == B): 1, (N > 0): 2}}>()\n    \
             const fn both<const X: i64>() -> i64 => relay<X>() + relay<(X + 1)>()\n    \
             assert both<1>() > 0\n}}\n"
        ));
        for finding in &checked.findings {
            assert_eq!(
                finding.code, "type/dict.duplicate_key",
                "{}",
                checked.report
            );
        }
        (checked.findings.len(), checked.report)
    };
    let (count, report) = told_in_test(compare);
    assert_eq!(count, 1, "{report}");
    names(&report, ["relay<1>", "relay<2>"]);
    let (count, report) = told_in_test("");
    assert_eq!(count, 0, "{report}");
    // No test reads the body again here: the call with the instance's
    // arguments finds the repeat.
    let forwarded = ("i64", "(A == B): 1, (N < 0): 2", "X + 1");
    let (count, report) = told(forwarded, "const fn trigger() -> i64 => both<1>()");
    assert_eq!(count, 1, "{report}");
    names(&report, ["relay<1>", "relay<2>"]);
}
