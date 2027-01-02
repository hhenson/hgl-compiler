//! GEN-3's `strip_null(T)` in a `requires`, and GEN-10's `any` binding
//! through a set of alternatives (hgl-compiler#1147, hgl_spec#317).
//! Each test cites its rule.

use crate::common;

use common::module;

/// No lines.
const NONE: [&str; 0] = [];

/// The four functions of hgl_spec#317's accepted fragment, each call of
/// the keyed candidate standing in an unannotated `let`, so the `any`
/// alone resolves K. `requires` on the candidate, as map's are.
const KEYED: &str = concat!(
    "const fn or_zero(x: i64?) -> i64 {\n",
    "    if x != null { return x }\n",
    "    return 0\n",
    "}\n",
    "const fn sum_or(a: i64?, b: i64?) -> i64 => or_zero(a) + or_zero(b)\n",
    "const fn whole_or(name: str, a: i64?) -> i64 => or_zero(a)\n",
    "const fn str_or(a: i64?, s: str?) -> i64 => or_zero(a)\n",
    "operator keyed<K, R, ...Ps, ...As>(\n",
    "    f: fn(...{Ps}) -> R,\n",
    "    args: ...{As for f},\n",
    ") -> dict<K, R>\n",
    "native impl fn keyed<K, R, ...Ps, ...As>(\n",
    "    f: fn(...{Ps}) -> R,\n",
    "    args: ...{As for f},\n",
    ") -> dict<K, R>\n",
    "    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
    "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),\n",
    "                                                   dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
    "fn joined(xs: dict<str, i64>, ys: dict<str, i64>) -> dict<str, i64> {\n",
    "    let out = keyed(sum_or, xs, ys)\n",
    "    return out\n",
    "}\n",
    "fn whole(names: dict<str, str>, k: i64) -> dict<str, i64> {\n",
    "    let out = keyed(whole_or, names, k)\n",
    "    return out\n",
    "}\n",
    "fn two_types(k: i64, names: dict<str, str>) -> dict<str, i64> {\n",
    "    let out = keyed(str_or, k, names)\n",
    "    return out\n",
    "}\n",
    "fn own(xn: dict<str, i64?>, k: i64) -> dict<str, i64> {\n",
    "    let out = keyed(sum_or, xn, k)\n",
    "    return out\n",
    "}\n",
);

/// GEN-3, GEN-10: the keyed candidate of hgl_spec#317's accepted
/// fragment takes its four calls, the `any` binding K from the first
/// alternative that can hold: `keyed(sum_or, xs, ys)` binds it through
/// the second alternative, `dict<K, strip_null(i64?)>`; `keyed(whole_or,
/// names, k)` through the first, `names` being a `dict<K, str>`;
/// `keyed(str_or, k, names)` through the second, `names` being no
/// `dict<K, str?>`; and `keyed(sum_or, xn, k)` through the first, `xn`
/// being a dictionary of the parameter's own type.
#[test]
fn the_keyed_candidate_takes_the_four_fragment_calls() {
    let checked = module(KEYED);
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3, GEN-10: the same keyed rule over lists. The `any` binds N,
/// the list's size, where the dictionary form binds K.
#[test]
fn the_same_keyed_candidate_over_lists() {
    let checked = module(concat!(
        "const fn or_zero(x: i64?) -> i64 {\n",
        "    if x != null { return x }\n",
        "    return 0\n",
        "}\n",
        "const fn sum_or(a: i64?, b: i64?) -> i64 => or_zero(a) + or_zero(b)\n",
        "const fn whole_or(name: str, a: i64?) -> i64 => or_zero(a)\n",
        "const fn str_or(a: i64?, s: str?) -> i64 => or_zero(a)\n",
        "operator keyed_list<N, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> list<R, N>\n",
        "native impl fn keyed_list<N, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> list<R, N>\n",
        "    requires any arg in arg_keys(As) { As[arg] in {list<Ps[arg], N>, list<strip_null(Ps[arg]), N>} }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),\n",
        "                                                   list<Ps[arg], N>, list<strip_null(Ps[arg]), N>} }\n",
        "fn joined(xs: list<i64, 3>, ys: list<i64, 3>) -> list<i64, 3> {\n",
        "    let out = keyed_list(sum_or, xs, ys)\n",
        "    return out\n",
        "}\n",
        "fn whole(names: list<str, 3>, k: i64) -> list<i64, 3> {\n",
        "    let out = keyed_list(whole_or, names, k)\n",
        "    return out\n",
        "}\n",
        "fn two_types(k: i64, names: list<str, 3>) -> list<i64, 3> {\n",
        "    let out = keyed_list(str_or, k, names)\n",
        "    return out\n",
        "}\n",
        "fn own(xn: list<i64?, 3>, k: i64) -> list<i64, 3> {\n",
        "    let out = keyed_list(sum_or, xn, k)\n",
        "    return out\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3: `strip_null(T)` reads a type only where a type is written in
/// a `requires`; written elsewhere it is no type (`type.not_a_type`).
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn strip_null_outside_a_requires_is_no_type() {
    for written in [
        "const fn bad(x: strip_null(i64?)) -> i64 => 0\n",
        "const fn bad() -> strip_null(i64) => 0\n",
        "const fn bad() -> i64 { let x: strip_null(str) = \"s\"\n return 0 }\n",
    ] {
        let checked = module(written);
        assert_eq!(checked.findings.len(), 1, "{}", checked.report);
        assert_eq!(checked.findings[0].code, "type/type.not_a_type");
        assert_eq!(checked.findings[0].rule, "GEN-3");
    }
}

/// GEN-3 and GEN-10: with K supplied by the result place, the public
/// existential fails for every argument and excludes all candidates.
#[test]
fn a_call_no_alternative_fits_excludes_every_candidate() {
    let checked = module(concat!(
        "const fn or_zero(x: i64?) -> i64 => 0\n",
        "const fn str_or(a: i64?, s: str?) -> i64 => or_zero(a)\n",
        "operator keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),\n",
        "                                                   dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
        "native impl fn keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),\n",
        "                                                   dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
        "fn reversed(names: dict<str, str>, k: i64) -> dict<str, i64> =>\n",
        "    keyed(str_or, names, k)\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "operator/operator.no_candidate");
    assert_eq!(checked.findings[0].primary, "keyed");
    assert!(
        checked.report.contains("does not hold"),
        "{}",
        checked.report
    );
    assert!(
        !checked.report.contains("not known to hold"),
        "{}",
        checked.report
    );
}

/// GEN-3c, GEN-7a, GEN-10b: both dictionary alternatives infer K
/// from the caller's own T, even before any instance is known.
#[test]
fn an_any_can_bind_the_callers_key_type() {
    let checked = module(concat!(
        "const fn sum_or(a: i64?, b: i64?) -> i64 => 1\n",
        "native const fn keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
        "fn joined<T>(xs: dict<T, i64?>, ys: dict<T, i64?>) -> dict<T, i64> {\n",
        "    let out = keyed(sum_or, xs, ys)\n",
        "    return out\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-10: where two alternatives could bind K to different types, the
/// first written binds. Reversing them binds the other, and the call
/// then fails where it did not.
#[test]
fn the_first_alternative_that_can_hold_binds_k() {
    let calls = concat!(
        "const fn sum_or(a: i64?, b: i64?) -> i64 => 1\n",
        "operator keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "native impl fn keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] in {",
    );
    let tail = concat!(
        "} }\n",
        "fn joined(xs: dict<str, i64>, ys: dict<str, i64>) -> dict<str, i64> {\n",
        "    let out = keyed(sum_or, xs, ys)\n",
        "    return out\n",
        "}\n",
    );
    // `dict<K, i64>` first: K is `str`, and the call checks.
    let first = module(&format!("{calls}dict<K, i64>, dict<str, K>{tail}"));
    assert_eq!(first.summary(), NONE, "{}", first.report);
    // `dict<str, K>` first: K is `i64`, and the result's place rejects.
    let second = module(&format!("{calls}dict<str, K>, dict<K, i64>{tail}"));
    assert_eq!(second.findings.len(), 1, "{}", second.report);
    assert_eq!(
        second.findings[0].code, "type/type.mismatch",
        "{}",
        second.report
    );
}

/// GEN-3: `strip_null` touches only the outer `?`: a `?` within a part
/// of T is kept, so `strip_null(list<i64?>)` is `list<i64?>`.
#[test]
fn strip_null_touches_only_the_outer_question_mark() {
    let calls = concat!(
        "const fn whole_list(xs: list<i64?>) -> i64 => 1\n",
        "operator keyed<R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> i64\n",
        "native impl fn keyed<R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> i64\n",
        "    requires each arg in arg_keys(As) { As[arg] == strip_null(",
    );
    let tail = concat!(
        ") }\n",
        "fn check(xs: list<i64?>) -> i64 {\n",
        "    let out = keyed(whole_list, xs)\n",
        "    return out\n",
        "}\n",
    );
    // `list<i64?>`: the inner `?` is kept, and the equality holds.
    let kept = module(&format!("{calls}list<i64?>{tail}"));
    assert_eq!(kept.summary(), NONE, "{}", kept.report);
    // `list<i64>`: the equality names no type the argument has, so the
    // candidate is not admitted at all.
    let stripped = module(&format!("{calls}list<i64>{tail}"));
    assert_eq!(stripped.findings.len(), 1, "{}", stripped.report);
    assert_eq!(
        stripped.findings[0].code, "operator/operator.no_candidate",
        "{}",
        stripped.report
    );
}

/// GEN-3, FN-17: a function given bare resolves as it does today. An
/// alternative that names `strip_null(Ps[arg])` supplies no type where
/// `Ps[arg]` is not resolved, and the alternatives that remain select
/// the operator's candidate.
#[test]
fn a_bare_operator_resolves_through_the_alternatives_that_remain() {
    let checked = module(concat!(
        "operator total<L, R, O>(lhs: L, rhs: R) -> O\n",
        "impl const fn total(lhs: f64, rhs: f64) -> f64 => lhs + rhs\n",
        "impl const fn total(lhs: f64, rhs: dict<str, f64>) -> dict<str, f64> => rhs\n",
        "operator keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "native impl fn keyed<K, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> dict<K, R>\n",
        "    requires any arg in arg_keys(As) { As[arg] in {dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
        "          && each arg in arg_keys(As) { As[arg] in {Ps[arg], strip_null(Ps[arg]),\n",
        "                                                   dict<K, Ps[arg]>, dict<K, strip_null(Ps[arg])>} }\n",
        "fn keyed_total(prices: dict<str, f64>, costs: dict<str, f64>) -> dict<str, f64> {\n",
        "    let out = keyed(total, prices, costs)\n",
        "    return out\n",
        "}\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3: a `strip_null(T)` nested inside an alternative supplies no
/// type where T is not resolved, and the set is the alternatives that
/// remain, at any depth: the verdict is the other alternatives', here a
/// known mismatch reported as "does not hold".
#[test]
fn an_unresolved_strip_null_nested_in_an_alternative_leaves_the_rest() {
    let checked = module(concat!(
        "const fn unit(x: i64) { }\n",
        "native const fn keyed<T, R, ...Ps, ...As>(\n",
        "    f: fn(...{Ps}) -> R,\n",
        "    args: ...{As for f},\n",
        ") -> i64\n",
        "    requires any arg in arg_keys(As) { As[arg] in {dict<T, strip_null(T)>, i64} }\n",
        "fn check(one: dict<str, i64>) -> i64 {\n",
        "    let out = keyed(unit, one)\n",
        "    return out\n",
        "}\n",
    ));
    assert_eq!(checked.findings.len(), 1, "{}", checked.report);
    assert_eq!(checked.findings[0].code, "constraint/requires.unmet");
    assert!(
        checked.report.contains("does not hold"),
        "{}",
        checked.report
    );
    assert!(
        !checked.report.contains("not known to hold"),
        "{}",
        checked.report
    );
}

/// GEN-3d, TYPE-9: `atomic<strip_null(bool?)>` resolves to `bool`, as
/// `atomic<bool>` and `strip_null(bool?)` do, so the call's `requires`
/// holds (hgl-compiler#1830). A call whose argument is no `bool` still
/// does not hold.
#[test]
fn an_atomic_of_a_strip_null_normalizes_as_its_payload_does() {
    let candidate = concat!(
        "const fn check_atomic<T>(value: T) -> bool requires T == atomic<strip_null(bool?)> => true\n",
        "const fn check_plain<T>(value: T) -> bool requires T == atomic<bool> => true\n",
        "const fn check_strip<T>(value: T) -> bool requires T == strip_null(bool?) => true\n",
    );
    let held = module(&format!(
        "{candidate}const fn actual() -> bool => check_atomic(true) && check_plain(true) && check_strip(true)\n"
    ));
    assert_eq!(held.summary(), NONE, "{}", held.report);
    let unmet = module(&format!(
        "{candidate}const fn actual() -> bool => check_atomic(1)\n"
    ));
    assert_eq!(unmet.findings.len(), 1, "{}", unmet.report);
    assert_eq!(unmet.findings[0].code, "constraint/requires.unmet");
    assert_eq!(unmet.findings[0].rule, "GEN-3");
}

/// GEN-3d, GEN-7, TYPE-9: the same `requires` is evidence in the body,
/// where a `T` and a `bool` are compared in either order, and at each
/// call (hgl-compiler#1830).
#[test]
fn an_atomic_of_a_strip_null_is_evidence_for_mixed_operands() {
    let checked = module(concat!(
        "const fn same<T>(value: T, other: bool) -> bool requires T == atomic<strip_null(bool?)> => value == other\n",
        "const fn same_rev<T>(value: T, other: bool) -> bool requires T == atomic<strip_null(bool?)> => other == value\n",
        "const fn both() -> bool => same(true, false) && same_rev(true, false)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3d, TYPE-16a: a delta of a stripped scalar is the scalar in a
/// candidate's own requirement (hgl-compiler#3144).
#[test]
fn a_candidate_requires_a_delta_of_a_strip_null() {
    let candidate = concat!(
        "operator flag<T>(value: T) -> bool\n",
        "impl const fn flag<T>(value: T) -> bool requires T == delta<strip_null(bool?)> => true\n",
    );
    let accepted = "const fn check() -> bool => flag(true)\n";
    let met = module(&format!("{candidate}{accepted}"));
    assert_eq!(met.summary(), NONE, "{}", met.report);
    let rejected = "const fn check() -> bool => flag(1)\n";
    let unmet = module(&format!("{candidate}{rejected}"));
    assert_eq!(unmet.findings.len(), 1, "{}", unmet.report);
    assert_eq!(unmet.findings[0].code, "operator/operator.no_candidate");
    assert_eq!(unmet.findings[0].rule, "GEN-5");
}

/// GEN-3d, GEN-7, TYPE-9, TYPE-16a: each spelling of a type that a `requires` states
/// is that type to a candidate's own `requires`, on either side of `!=` or
/// `==`, in either order of the operands (hgl-compiler#3063).
#[test]
fn a_candidate_requires_reads_a_stated_strip_null_on_either_side() {
    let mut candidates = String::new();
    let asked = [
        ("L == R", true),
        ("R == L", true),
        ("L != R", false),
        ("!(R == L)", false),
    ];
    for (index, (asked, _)) in asked.iter().enumerate() {
        candidates += &format!(
            "operator pair{index}<L, R>(left: L, right: R) -> bool\n\
             impl const fn pair{index}<L, R>(left: L, right: R) -> bool requires {asked} => true\n"
        );
    }
    let (mut met, mut unmet, mut refused) = (candidates.clone(), candidates, 0);
    for (case, (stated, plain)) in [
        ("T == atomic<strip_null(bool?)>", "bool"),
        ("T == strip_null(bool?)", "bool"),
        ("T in {atomic<strip_null(bool?)>}", "bool"),
        ("T == list<strip_null(i64?)>", "list<i64>"),
        ("T == list<atomic<strip_null(i64?)>>", "list<i64>"),
        ("T == delta<strip_null(bool?)>", "bool"),
        ("T == list<delta<strip_null(i64?)>>", "list<i64>"),
    ]
    .into_iter()
    .enumerate()
    {
        for (order, (left, right)) in [("value", "other"), ("other", "value")]
            .into_iter()
            .enumerate()
        {
            let body = |name: &str, result: &str| {
                format!(
                    "const fn {name}_{case}_{order}<T>(value: T, other: {plain}) -> bool \
                     requires {stated} => {result}\n"
                )
            };
            // Core's candidates of two types ask `L != R` (OPS-12).
            met += &body("equal", &format!("{left} == {right}"));
            met += &body("unequal", &format!("{left} != {right}"));
            for (index, (_, held)) in asked.iter().enumerate() {
                let call = body(
                    &format!("own{index}"),
                    &format!("pair{index}({left}, {right})"),
                );
                if *held {
                    met += &call;
                } else {
                    unmet += &call;
                    refused += 1;
                }
            }
        }
    }
    let met = module(&met);
    assert_eq!(met.summary(), NONE, "{}", met.report);
    let unmet = module(&unmet);
    assert_eq!(unmet.findings.len(), refused, "{}", unmet.report);
    for finding in &unmet.findings {
        assert_eq!(finding.code, "operator/operator.no_candidate");
        assert_eq!(finding.rule, "GEN-5");
    }
}

/// LEX-10, GEN-3d, GEN-8c, GEN-14a: a value argument can call an ordinary function.
#[test]
fn strip_null_call_supplies_a_value_argument() {
    let checked = module(concat!(
        "const one: i64 = 1\n",
        "const fn strip_null(x: i64) -> i64 => x\n",
        "struct Tag<const N: i64> { v: i64 }\n",
        "const fn read(x: Tag<strip_null(one)>) -> i64 => x.v\n",
        "const fn same(x: Tag<1>) -> i64 => read(x)\n",
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
}

/// GEN-3d, TYPE-9, TYPE-16a, TYPE-16b: the inner delta publishes a
/// list whole. Only then can the outer delta or atomic be formed.
#[test]
fn a_delta_of_a_stripped_atomic_keeps_its_outer_constructor() {
    let candidate = r#"
operator accepts_change<T>(change: T) -> bool
impl const fn accepts_change<T>(change: T) -> bool
    requires T == delta<delta<strip_null(atomic<list<i64>>?)>> => true
"#;
    let met = module(&format!(
        r#"{candidate}
const fn change(d: delta<list<i64>>) -> bool => accepts_change(d)
fn held<T>(x: T) -> T
    requires T == atomic<delta<strip_null(atomic<list<i64>>?)>> => x
fn keep(x: atomic<list<i64>>) -> atomic<list<i64>> => held<atomic<list<i64>>>(x)
"#
    ));
    assert_eq!(met.summary(), NONE, "{}", met.report);
    let unmet = module(&format!(
        "{candidate}const fn plain(xs: list<i64>) -> bool => accepts_change(xs)\n"
    ));
    assert_eq!(unmet.findings.len(), 1, "{}", unmet.report);
    assert_eq!(unmet.findings[0].code, "operator/operator.no_candidate");
    assert_eq!(unmet.findings[0].rule, "GEN-5");
}

/// GEN-3d, TYPE-9, TYPE-14: `atomic<strip_null(T)?>` is `i64?` for an
/// `i64` and for an `i64?`, and a `?` after it adds nothing. The equality
/// therefore holds, and the inequality does not (#4159).
#[test]
fn a_nullable_of_a_stripped_atomic_is_nullable_once() {
    let candidates = concat!(
        "const fn same<T>(x: T) -> i64 requires atomic<strip_null(T)?>? == i64? => 1\n",
        "const fn differs<T>(x: T) -> i64 requires atomic<strip_null(T)?>? != i64? => 1\n",
    );
    let held = module(&format!(
        "{candidates}const fn plain(x: i64) -> i64 => same(x)\n\
         const fn nullable(x: i64?) -> i64 => same(x)\n\
         const fn other(x: str) -> i64 => differs(x)\n"
    ));
    assert_eq!(held.summary(), NONE, "{}", held.report);
    let unmet = module(&format!(
        "{candidates}const fn plain(x: i64) -> i64 => differs(x)\n\
         const fn nullable(x: i64?) -> i64 => differs(x)\n\
         const fn other(x: str) -> i64 => same(x)\n"
    ));
    let codes: Vec<_> = unmet.findings.iter().map(|found| &*found.code).collect();
    assert_eq!(codes, ["constraint/requires.unmet"; 3], "{}", unmet.report);
}
