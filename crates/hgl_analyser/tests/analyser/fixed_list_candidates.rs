//! Operator candidates over an unsized `list<T>` given a fixed-size list
//! (TYPE-10), and a sized candidate outranking an unsized one that also
//! admits it (GEN-5, GEN-12).

use crate::common;

use common::{body, call_generics, module, selected};

/// GEN-2b.3: only the direct call and operator call with a changed size fail.
fn assert_inferred_size_errors(source: &str) {
    let checked = module(source);
    let codes: Vec<_> = checked
        .judging()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(
        codes,
        ["type/type.mismatch", "operator/operator.no_candidate"],
        "{}",
        checked.report,
    );
}

/// GEN-2b.3, TYPE-10: the first argument fixes the list size for a
/// repeated T, including a call read without an expected result type.
#[test]
fn an_argument_that_decided_an_unsized_list_rejects_a_fixed_list_in_value_code() {
    assert_inferred_size_errors(
        "const fn same<T>(a: T, b: T) -> T => a
operator choose<T>(a: T, b: T) -> T
impl const fn choose<T>(a: T, b: T) -> T => a
const fn direct(xs: list<i64>, ys: list<i64, 1>) -> i64 {
    let z = same(xs, ys)
    return z[0]
}
const fn selected(xs: list<i64>, ys: list<i64, 1>) -> i64 {
    let z = choose(xs, ys)
    return z[0]
}
const fn written(xs: list<i64>, ys: list<i64, 1>) -> list<i64> => same<list<i64>>(xs, ys)
const fn expected(xs: list<i64>, ys: list<i64, 1>) -> list<i64> => same(xs, ys)",
    );
}

/// GEN-2b.3: a bare T fixed by the first argument keeps the size of
/// its nullable list. A declared unsized list still takes either extent.
#[test]
fn inferred_nullable_list_keeps_its_size() {
    assert_inferred_size_errors(
        "operator choose<T>(a: T, b: T) -> i64
impl const fn choose<T>(a: T, b: T) -> i64 => 1
const fn same<T>(a: T, b: T) -> i64 => 1
const fn direct(a: list<i64>?, b: list<i64, 2>?) -> i64 => same(a, b)
const fn probe(a: list<i64>?, b: list<i64, 2>?) -> i64 => choose(a, b)
const fn declared(a: list<i64>?, b: list<i64>?) -> i64 => 1
const fn allowed(a: list<i64>?, b: list<i64, 2>?) -> i64 => declared(a, b)",
    );
}

/// TYPE-10: "an unsized parameter pattern can accept a fixed size". An
/// operator's candidate over `list<T>`, written, spelled `unbounded`,
/// generic, or over fixed elements, takes a fixed-size list: as an
/// argument, one written in call braces, and a configuration parameter.
#[test]
fn an_unsized_candidate_takes_a_fixed_list() {
    let checked = module(
        "operator total<T>(xs: T) -> i64
impl const fn total(xs: list<i64>) -> i64 {
    var s = 0
    for x in xs {
        s += x
    }
    return s
}
operator first<T>(xs: list<T>) -> T
impl const fn first<T>(xs: list<T>) -> T => xs[0]
operator spelled(xs: list<i64>) -> i64
impl const fn spelled(xs: list<i64, unbounded>) -> i64 => xs[0]
operator nested(rows: list<list<i64, 2>>) -> i64
impl const fn nested(rows: list<list<i64, 2>>) -> i64 => rows[0][1]
operator op_ord(xs: list<i64>) -> i64
impl const fn op_ord(xs: list<i64>) -> i64 => xs[0]
operator op_cfg{cfg: list<i64>}() -> i64
impl const fn op_cfg{cfg: list<i64>}() -> i64 => cfg[0]
const fn fn_cfg{cfg: list<i64>}() -> i64 => cfg[0]
const fn fixed(a: list<i64, 3>) -> i64 => total(a)
const fn growing(a: list<i64>) -> i64 => total(a)
const fn generic(a: list<str, 2>) -> str => first(a)
const fn unbounded(a: list<i64, 2>) -> i64 => spelled(a)
const fn rows(a: list<list<i64, 2>, 3>) -> i64 => nested(a)
const fn braced(a: list<i64, 2>) -> i64 => op_ord{xs: a}()
const fn configured(a: list<i64, 2>) -> i64 => op_cfg{cfg: a}()
const fn fn_configured(a: list<i64, 2>) -> i64 => fn_cfg{cfg: a}()",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    for (function, candidate) in [
        ("fixed", "total(list<i64>)"),
        ("growing", "total(list<i64>)"),
        ("generic", "first(list<T>)"),
        ("unbounded", "spelled(list<i64>)"),
        ("rows", "nested(list<list<i64, 2>>)"),
        ("braced", "op_ord(list<i64>)"),
        ("configured", "op_cfg(list<i64>)"),
    ] {
        assert_eq!(selected(&checked, function), [candidate], "{function}");
    }
}

/// GEN-5, FN-1, TYPE-10: a temporal candidate's construction-time `const`
/// parameter takes a fixed list at an unsized `list<T>`, both as the whole
/// result and inside arithmetic. The issue's unsized, sized and value
/// candidate controls select too, with the expected generic arguments.
#[test]
fn a_temporal_candidate_takes_a_construction_time_fixed_list() {
    let checked = module(
        "operator choose<T>(const v: list<T>) -> i64
impl fn choose<T>(const v: list<T>) -> i64 { yield 0us: 10 }
operator sized<T, N>(const v: list<T, N>) -> i64
impl fn sized<T, N>(const v: list<T, N>) -> i64 { yield 0us: 20 }
operator value<T>(const v: list<T>) -> i64
impl const fn value<T>(const v: list<T>) -> i64 => 1
fn fixed(const v: list<i64, 2>) -> i64 => choose(v)
fn arithmetic(const v: list<i64, 2>) -> i64 => choose(v) + 1
fn unsized(const v: list<i64>) -> i64 => choose(v)
fn fixed_sized(const v: list<i64, 2>) -> i64 => sized(v)
fn value_fixed(const v: list<i64, 2>) -> i64 => value(v)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "fixed"), ["choose(list<T>)"]);
    assert_eq!(call_generics(&checked, "fixed", "choose").concat(), ["i64"]);
    assert_eq!(
        call_generics(&checked, "arithmetic", "choose").concat(),
        ["i64"]
    );
    assert_eq!(selected(&checked, "unsized"), ["choose(list<T>)"]);
    assert_eq!(selected(&checked, "fixed_sized"), ["sized(list<T, N>)"]);
    assert_eq!(
        call_generics(&checked, "fixed_sized", "sized").concat(),
        ["i64", "2"]
    );
    assert_eq!(selected(&checked, "value_fixed"), ["value(list<T>)"]);
}

/// GEN-5, TYPE-10: an omitted size does not bind the size variable of a
/// temporal candidate's `list<T, N>` parameter (hgl_spec#302).
#[test]
fn a_temporal_sized_candidate_still_rejects_an_unsized_list() {
    let checked = module(
        "operator sized<T, N>(const v: list<T, N>) -> i64
impl fn sized<T, N>(const v: list<T, N>) -> i64 { yield 0us: 20 }
fn unsized(const v: list<i64>) -> i64 => sized(v)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:42 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
}

/// GEN-5, GEN-12, FN-1, TYPE-10: fixed-list admission at a temporal
/// candidate is limited to a `const` parameter. A non-`const` `list<T>`
/// candidate neither admits the value nor outranks a generic value or
/// temporal `const` alternative.
#[test]
fn a_non_const_temporal_list_candidate_does_not_take_a_fixed_value() {
    let checked = module(
        "operator reject<X>(v: X) -> i64
impl fn reject<T>(v: list<T>) -> i64 { when { return 1 } }
fn rejected(const v: list<i64, 2>) -> i64 => reject(v)
operator value<X>(v: X) -> i64
impl fn value<T>(v: list<T>) -> i64 { when { return 1 } }
impl const fn value<T>(v: T) -> i64 => 2
fn value_control(const v: list<i64, 2>) -> i64 => value(v)
operator constant<X>(v: X) -> i64
impl fn constant<T>(v: list<T>) -> i64 { when { return 1 } }
impl fn constant<T>(const v: T) -> i64 { yield 0us: 2 }
fn constant_control(const v: list<i64, 2>) -> i64 => constant(v)",
    );
    assert_eq!(
        checked.summary(),
        ["m.hgl:4:46 operator/operator.no_candidate GEN-5"],
        "{}",
        checked.report
    );
    assert_eq!(selected(&checked, "value_control"), ["value(T)"]);
    assert_eq!(
        call_generics(&checked, "value_control", "value").concat(),
        ["list<i64, 2>"]
    );
    assert_eq!(selected(&checked, "constant_control"), ["constant(T)"]);
    assert_eq!(
        call_generics(&checked, "constant_control", "constant").concat(),
        ["list<i64, 2>"]
    );
}

/// GEN-5, GEN-12, TYPE-10: where a candidate over `list<T, N>` and one
/// over `list<T>` both admit a fixed-size list, the sized one is more
/// specific and is selected, with no tie, in either declaration order. A
/// growing list, or a fixed list of another size, selects the unsized one.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn a_sized_candidate_outranks_an_unsized_one_in_either_order() {
    let pairs = [
        (
            "operator pick<T>(xs: T) -> i64",
            "impl const fn pick(xs: list<i64, 3>) -> i64 => 3",
            "impl const fn pick(xs: list<i64>) -> i64 => 1",
            ["pick(list<i64, 3>)", "pick(list<i64>)", "pick(list<i64>)"],
        ),
        (
            "operator pick<T>(xs: T) -> i64",
            "impl const fn pick<N>(xs: list<i64, N>) -> i64 => N",
            "impl const fn pick(xs: list<i64>) -> i64 => -1",
            [
                "pick(list<i64, N>)",
                "pick(list<i64, N>)",
                "pick(list<i64>)",
            ],
        ),
        (
            "operator pick<T>(xs: list<T>) -> i64",
            "impl const fn pick<T, N>(xs: list<T, N>) -> i64 => N",
            "impl const fn pick<T>(xs: list<T>) -> i64 => -1",
            ["pick(list<T, N>)", "pick(list<T, N>)", "pick(list<T>)"],
        ),
    ];
    for (operator, sized, unsized_list, [three, two, growing]) in pairs {
        for (first, second) in [(sized, unsized_list), (unsized_list, sized)] {
            let checked = module(&format!(
                "{operator}\n{first}\n{second}
const fn three(a: list<i64, 3>) -> i64 => pick(a)
const fn written() -> i64 => pick([1, 2, 3])
const fn two(a: list<i64, 2>) -> i64 => pick(a)
const fn growing(a: list<i64>) -> i64 => pick(a)"
            ));
            assert!(checked.findings.is_empty(), "{}", checked.report);
            assert_eq!(selected(&checked, "three"), [three], "{first}");
            assert_eq!(selected(&checked, "written"), [three], "{first}");
            assert_eq!(selected(&checked, "two"), [two], "{first}");
            assert_eq!(selected(&checked, "growing"), [growing], "{first}");
        }
    }
}

/// GEN-5, TYPE-10: a fixed-size list at an unsized `list<T>` is an exact
/// match, so the list candidate outranks one over `any` or a bare type
/// variable, in either declaration order, as it does for a growing list.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow analysis")]
#[test]
fn an_unsized_list_candidate_outranks_any_and_a_type_variable() {
    let wide = [
        "impl const fn pick(xs: any) -> i64 => 1",
        "impl const fn pick<T>(xs: T) -> i64 => 1",
    ];
    let lists = [
        (
            "impl const fn pick<T>(xs: list<T>) -> i64 => 2",
            "pick(list<T>)",
        ),
        (
            "impl const fn pick(xs: list<i64>) -> i64 => 2",
            "pick(list<i64>)",
        ),
    ];
    for wide in wide {
        for (list, candidate) in lists {
            for (first, second) in [(wide, list), (list, wide)] {
                let checked = module(&format!(
                    "operator pick<T>(xs: T) -> i64\n{first}\n{second}
const fn fixed(a: list<i64, 3>) -> i64 => pick(a)
const fn growing(a: list<i64>) -> i64 => pick(a)"
                ));
                assert!(checked.findings.is_empty(), "{}", checked.report);
                assert_eq!(selected(&checked, "fixed"), [candidate], "{first}");
                assert_eq!(selected(&checked, "growing"), [candidate], "{first}");
            }
        }
    }
}

/// TYPE-10, GEN-5: Core's `join` selects its `...list<str>{1}` candidate
/// for a `list<str, 3>` and, lifted, for `map`'s fixed-size result. Core's
/// `convert` to `str` selects its one list candidate, `list<T>`, for a
/// fixed-size list (Core #618), with no tie.
#[test]
fn cores_join_takes_a_fixed_list_and_a_map_result() {
    let checked = module(
        "const fn fixed(a: list<str, 3>) -> str => join(a)
const fn separated(a: list<str, 3>) -> str => join{separator: \", \"}(a)
const fn growing(a: list<str>) -> str => join(a)
const fn text(x: i64) -> str => convert<str>(x)
fn joined(items: list<i64, 3>) -> str => join(map(text, x: items))
const fn shown(a: list<i64, 3>) -> str => convert<str>(a)
const fn shown_nullable(a: list<i64?, 3>) -> str => convert<str>(a)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    // The separator, then the pack's one list.
    let join = "join(str, list<str>)";
    assert_eq!(selected(&checked, "fixed"), [join]);
    assert_eq!(selected(&checked, "separated"), [join]);
    assert_eq!(selected(&checked, "growing"), [join]);
    assert!(
        selected(&checked, "joined").contains(&format!("lifted {join}")),
        "{:?}",
        selected(&checked, "joined")
    );
    assert_eq!(selected(&checked, "shown"), ["convert(list<T>)"]);
    // Core #224 removed the nullable-list convert candidates: a nullable
    // part is written through collection_text_member, so the list
    // candidate binds its T to i64? here.
    assert_eq!(selected(&checked, "shown_nullable"), ["convert(list<T>)"]);
}

/// FN-11, TYPE-10: a lifted call of a value candidate whose `list<T>`
/// parameter has a default takes a fixed-size connection.
#[test]
fn a_lifted_candidate_with_a_default_takes_a_fixed_connection() {
    let checked = module(
        "operator with_default(xs: list<i64> = [0]) -> i64
impl const fn with_default(xs: list<i64> = [0]) -> i64 => xs[0]
fn g(xs: list<i64, 3>) -> i64 => with_default(xs)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "g"), ["lifted with_default(list<i64>)"]);
}

/// TYPE-10, GEN-5, FN-15: a fixed list of another size or element type
/// selects no candidate; an unsized pattern does not reach an element's
/// type, which TYPE-10 does not say; and a `var` parameter still holds
/// one type, with one diagnostic for a function and for a candidate.
#[test]
fn fixed_lists_a_candidate_does_not_take_still_reject() {
    let checked = module(
        "operator two<T>(xs: T) -> i64
impl const fn two(xs: list<i64, 2>) -> i64 => 2
const fn three(a: list<i64, 3>) -> i64 => two(a)
operator ints(xs: list<i64>) -> i64
impl const fn ints(xs: list<i64>) -> i64 => xs[0]
const fn bools(a: list<bool, 2>) -> i64 => ints(a)
operator rows<T>(xs: T) -> i64
impl const fn rows(xs: list<list<i64>>) -> i64 => 1
const fn nested(a: list<list<i64, 2>, 3>) -> i64 => rows(a)
const fn mut_fn(var xs: list<i64>) {
    xs = []
}
operator mut_op(xs: list<i64>)
impl const fn mut_op(var xs: list<i64>) {
    xs = []
}
const fn mutated() {
    var fixed: list<i64, 3> = [1, 2, 3]
    mut_fn(fixed)
    mut_op(fixed)
}",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:43 operator/operator.no_candidate GEN-5",
            "m.hgl:7:44 operator/operator.no_candidate GEN-5",
            "m.hgl:10:53 operator/operator.no_candidate GEN-5",
            "m.hgl:20:12 type/type.mismatch FN-15",
            "m.hgl:21:12 type/type.mismatch FN-15",
        ],
        "{}",
        checked.report
    );
}

/// GEN-5d: a fixed-size list fits `list<T>`, and is then widened to a
/// `list<T>?` (TYPE-14): for a value function, a graph's `const`
/// parameter, an operator's candidate and a configuration parameter.
#[test]
fn a_nullable_unsized_parameter_takes_a_fixed_list() {
    let checked = module(
        "const fn maybe(xs: list<i64>?) -> i64 => 1
const fn first<T>(other: T, xs: list<T>?) -> T => other
const fn braced{xs: list<i64>?}(a: i64) -> i64 => a
fn composed(a: i64, const xs: list<i64>?) -> i64 => a
operator choose(xs: list<i64>?) -> i64
impl const fn choose(xs: list<i64>?) -> i64 => 1
const fn called(v: list<i64, 2>) -> i64 => maybe(v)
const fn generic(v: list<i64, 2>) -> i64 => first(1, v)
const fn configured(v: list<i64, 2>) -> i64 => braced{xs: v}(1)
const fn candidate(v: list<i64, 2>) -> i64 => choose(v)
fn graph(a: i64, const v: list<i64, 2>) -> i64 => composed(a, v)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(selected(&checked, "candidate"), ["choose(list<i64>?)"]);
}

/// TYPE-14: the widening costs a candidate its exact match, so one over
/// `list<T>` is preferred to one over `list<T>?` in either order.
#[test]
fn an_unsized_candidate_outranks_a_nullable_one_for_a_fixed_list() {
    let plain = "impl const fn choose(xs: list<i64>) -> i64 => 1\n";
    let nullable = "impl const fn choose(xs: list<i64>?) -> str => \"\"\n";
    for (first, second) in [(plain, nullable), (nullable, plain)] {
        let checked = module(&format!(
            "operator choose<T, R>(xs: T) -> R\n{first}{second}\
             const fn chosen(v: list<i64, 2>) -> i64 => choose(v)\n",
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
    }
}

/// TYPE-10 names parameters, and the elements stay as they are: another
/// element type, a nested list and a declared size are still refused.
#[test]
fn a_nullable_list_parameter_still_rejects_other_lists() {
    let checked = module(
        "const fn maybe(xs: list<i64>?) -> i64 => 1
const fn rows(xs: list<list<i64>>?) -> i64 => 1
const fn three(xs: list<i64, 3>?) -> i64 => 1
const fn element(v: list<str, 2>) -> i64 => maybe(v)
const fn nested(v: list<list<i64, 2>, 2>) -> i64 => rows(v)
const fn sized(v: list<i64, 2>) -> i64 => three(v)
const fn answer(v: list<i64, 2>) -> list<i64>? => v",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:5:51 type/type.mismatch EXPR-5",
            "m.hgl:6:58 type/type.mismatch EXPR-5",
            "m.hgl:7:49 type/type.mismatch EXPR-5",
            "m.hgl:8:51 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// GEN-5, FN-17, TYPE-10: beside a callback, a fixed-size list is admitted
/// as a growing one is: the call selects the candidate, and a callback
/// that does not type reports its own error.
#[test]
fn a_fixed_list_beside_a_callback_is_admitted() {
    let checked = module(
        "operator apply_first<T, R>(f: const fn(T) -> R, xs: list<T>) -> R
impl const fn apply_first<T, R>(f: const fn(T) -> R, xs: list<T>) -> R => f(xs[0])
const fn twice(x: i64) -> i64 => x * 2
const fn named(a: list<i64, 2>) -> i64 => apply_first(twice, a)
const fn anonymous(a: list<i64, 2>) -> i64 => apply_first(fn(x) => x + 1, a)
const fn wrong(a: list<i64, 2>) -> i64 => apply_first(fn(x) => x + \"s\", a)
const fn wrong_growing(a: list<i64>) -> i64 => apply_first(fn(x) => x + \"s\", a)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:7:66 operator/operator.no_candidate OPS-1",
            "m.hgl:8:71 operator/operator.no_candidate OPS-1",
        ],
        "{}",
        checked.report
    );
    let apply_first = "apply_first(const fn(T) -> R, list<T>)";
    assert_eq!(selected(&checked, "named"), [apply_first]);
    assert!(
        selected(&checked, "anonymous").contains(&apply_first.to_string()),
        "{:?}",
        selected(&checked, "anonymous")
    );
}

/// TYPE-10, GEN-5, GEN-8, GEN-14, LEX-10, UNIT-10: a size variable `N` stands
/// for a fixed size, never for `unbounded`.
///
/// - An unsized list (`list<i64>` or `list<i64, unbounded>`) at a plain
///   function's sized pattern (`list<T, N>`), value, temporal or lifted,
///   rejects with `type.mismatch` at the argument citing `TYPE-10`.
/// - At an operator candidate with no unsized fallback, it rejects with
///   `operator.no_candidate`.
/// - `f<i64, unbounded>(...)` without an in-scope `unbounded` binding rejects
///   with `name.unknown` (`UNIT-10`); the sentinel never supplies `N`.
/// - `list<i64, 2>` at `list<T, N>` is accepted with `N = 2`.
#[test]
fn a_sized_pattern_rejects_an_unsized_list_and_sentinel() {
    let checked = module(concat!(
        "const fn vsz<T, N>(x: list<T, N>) -> i64 => N\n",
        "fn tsz<T, N>(x: list<T, N>) -> i64 => N\n",
        "const fn nested<T, N>(xs: list<list<T, N>>) -> i64 => N\n",
        "const fn opt<T, N>(xs: list<T, N>?) -> i64 => N\n",
        "operator osz<T>(xs: T) -> i64\n",
        "impl const fn osz<T, N>(xs: list<T, N>) -> i64 => N\n",
        "operator tosz<T>(xs: T) -> i64\n",
        "impl fn tosz<T, N>(xs: list<T, N>) -> i64 => N\n",
        "const fn vun(x: list<i64>) -> i64 => vsz(x)\n",
        "const fn vub(x: list<i64, unbounded>) -> i64 => vsz(x)\n",
        "export fn tun(x: list<i64>) -> i64 => tsz(x)\n",
        "export fn tub(x: list<i64, unbounded>) -> i64 => tsz(x)\n",
        "export fn lun(x: list<i64>) -> i64 => vsz(x)\n",
        "const fn vnested(xs: list<list<i64>>) -> i64 => nested(xs)\n",
        "const fn vopt(xs: list<i64>?) -> i64 => opt(xs)\n",
        "const fn oun(x: list<i64>) -> i64 => osz(x)\n",
        "const fn oub(x: list<i64, unbounded>) -> i64 => osz(x)\n",
        "export fn toun(x: list<i64>) -> i64 => tosz(x)\n",
        "const fn exu() -> i64 => vsz<i64, unbounded>([1, 2])\n",
        "export fn texu(x: list<i64, 2>) -> i64 => tsz<i64, unbounded>(x)\n",
        "const fn vok(x: list<i64, 2>) -> i64 => vsz(x)\n",
        "export fn tok(x: list<i64, 2>) -> i64 => tsz(x)\n",
        "const fn ook(x: list<i64, 2>) -> i64 => osz(x)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:10:42 type/type.mismatch TYPE-10",
            "m.hgl:11:53 type/type.mismatch TYPE-10",
            "m.hgl:12:43 type/type.mismatch TYPE-10",
            "m.hgl:13:54 type/type.mismatch TYPE-10",
            "m.hgl:14:43 type/type.mismatch TYPE-10",
            "m.hgl:15:56 type/type.mismatch TYPE-10",
            "m.hgl:16:45 type/type.mismatch TYPE-10",
            "m.hgl:17:38 operator/operator.no_candidate GEN-5",
            "m.hgl:18:49 operator/operator.no_candidate GEN-5",
            "m.hgl:19:40 operator/operator.no_candidate GEN-5",
            "m.hgl:20:35 name/name.unknown UNIT-10",
            "m.hgl:21:52 name/name.unknown UNIT-10",
        ],
        "{}",
        checked.report
    );
    assert_eq!(selected(&checked, "ook"), ["osz(list<T, N>)"]);
    assert_eq!(call_generics(&checked, "vok", "vsz").concat(), ["i64", "2"]);
    assert_eq!(call_generics(&checked, "tok", "tsz").concat(), ["i64", "2"]);
}

/// TYPE-10, LEX-10, GEN-14, UNIT-10, UNIT-13: `unbounded` is contextual.
/// In a written list type (`list<T, unbounded>`), it remains the size sentinel
/// even when a constant named `unbounded` is in scope, so passing it to
/// `list<T, N>` still rejects with `type.mismatch`. As a generic value
/// argument (`f<i64, unbounded>(...)`), it uses ordinary name lookup and
/// resolves to an in-scope integer constant named `unbounded`.
#[test]
fn in_scope_unbounded_constant_supplies_n_while_list_sentinel_stays_unsized() {
    let checked = module(concat!(
        "const unbounded: i64 = 2\n",
        "const fn vsz<T, N>(x: list<T, N>) -> i64 => N\n",
        "fn tsz<T, N>(x: list<T, N>) -> i64 => N\n",
        "const fn pair<T, N>(a: list<T, N>, b: list<T, N>) -> i64 => N\n",
        "const fn ok_named(x: list<i64, 2>) -> i64 => vsz<i64, unbounded>(x)\n",
        "const fn ok_lit() -> i64 => vsz<i64, unbounded>([1, 2])\n",
        "export fn tok_named(x: list<i64, 2>) -> i64 => tsz<i64, unbounded>(x)\n",
        "const fn sentinel_still_unsized(x: list<i64, unbounded>) -> i64 => vsz(x)\n",
        "const fn mismatch_named(x: list<i64, 3>) -> i64 => vsz<i64, unbounded>(x)\n",
        "const fn unsized_named(x: list<i64>) -> i64 => vsz<i64, unbounded>(x)\n",
        "const fn pair_unsized_named(a: list<i64, 2>, b: list<i64>) -> i64 => pair<i64, unbounded>(a, b)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:9:72 type/type.mismatch TYPE-10",
            "m.hgl:10:72 type/type.mismatch EXPR-5",
            "m.hgl:11:68 type/type.mismatch TYPE-10",
            "m.hgl:12:94 type/type.mismatch TYPE-10",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        checked.findings[1].message,
        "this is `list<i64, 3>`, and the parameter `x` is `list<i64, 2>`"
    );
    assert_eq!(
        checked.findings[2].message,
        "this is `list<i64>`, and the parameter `x` is `list<i64, 2>`"
    );
    assert_eq!(
        checked.findings[3].message,
        "this is `list<i64>`, and the parameter `b` is `list<i64, 2>`"
    );

    let non_int = module(concat!(
        "const unbounded: str = \"two\"\n",
        "const fn vsz<T, N>(x: list<T, N>) -> i64 => N\n",
        "const fn bad() -> i64 => vsz<i64, unbounded>([1, 2])\n",
    ));
    assert_eq!(
        non_int.summary(),
        ["m.hgl:4:26 type/list.size TYPE-10"],
        "{}",
        non_int.report
    );
}

/// TYPE-10, EXPR-5, GEN-2, GEN-8: when another argument or an explicit
/// generic argument already determines `N`, an unsized list at `list<T, N>`
/// still rejects during argument fitting with `type.mismatch` citing `TYPE-10`
/// across value, temporal, and lifted calls, while a fixed-size `3` versus
/// `2` mismatch still cites `EXPR-5`.
#[test]
fn an_unsized_argument_beside_inferred_or_explicit_n_cites_type_10() {
    let checked = module(concat!(
        "const fn vpair<T, N>(a: list<T, N>, b: list<T, N>) -> i64 => N\n",
        "fn tpair<T, N>(a: list<T, N>, b: list<T, N>) -> i64 => N\n",
        "const fn vinferred(a: list<i64, 2>, b: list<i64>) -> i64 => vpair(a, b)\n",
        "const fn vinferred_first(b: list<i64>, a: list<i64, 2>) -> i64 => vpair(b, a)\n",
        "export fn tinferred(a: list<i64, 2>, b: list<i64>) -> i64 => tpair(a, b)\n",
        "export fn linferred(a: list<i64, 2>, b: list<i64>) -> i64 => vpair(a, b)\n",
        "const fn vexplicit(a: list<i64, 2>, b: list<i64>) -> i64 => vpair<i64, 2>(a, b)\n",
        "export fn texplicit(a: list<i64, 2>, b: list<i64>) -> i64 => tpair<i64, 2>(a, b)\n",
        "export fn lexplicit(a: list<i64, 2>, b: list<i64>) -> i64 => vpair<i64, 2>(a, b)\n",
        "const fn vfixed_mismatch(a: list<i64, 2>, c: list<i64, 3>) -> i64 => vpair(a, c)\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:70 type/type.mismatch TYPE-10",
            "m.hgl:5:73 type/type.mismatch TYPE-10",
            "m.hgl:6:71 type/type.mismatch TYPE-10",
            "m.hgl:7:71 type/type.mismatch TYPE-10",
            "m.hgl:8:78 type/type.mismatch TYPE-10",
            "m.hgl:9:79 type/type.mismatch TYPE-10",
            "m.hgl:10:79 type/type.mismatch TYPE-10",
            "m.hgl:11:79 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report
    );
}

/// TYPE-10, EXPR-5, LEX-10: when an integer constant named `unbounded` supplies
/// a list size, diagnostics display the resolved integer size on both the actual
/// and expected sides for fixed-size mismatches and for nested call results
/// whose outer list is unsized.
#[test]
fn named_unbounded_list_sizes_render_numerically_on_both_sides() {
    let checked = module(concat!(
        "const unbounded: i64 = 2\n",
        "const fn keep<T, N>(xs: list<T, N>) -> list<T, N> => xs\n",
        "const fn wrap<T, N>(xs: list<T, N>) -> list<list<T, N>> => [xs]\n",
        "const fn take<T, M, N>(xs: list<list<T, M>, N>) -> i64 => N\n",
        "const fn mismatch(xs: list<i64, 2>) -> list<i64, 3> => keep<i64, 3>(keep<i64, unbounded>(xs))\n",
        "const fn nested_inferred(xs: list<i64, 2>) -> i64 => take(wrap<i64, unbounded>(xs))\n",
        "const fn nested_explicit(xs: list<i64, 2>) -> i64 => take<i64, unbounded, 3>(wrap<i64, unbounded>(xs))\n",
    ));
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:69 type/type.mismatch EXPR-5",
            "m.hgl:7:59 type/type.mismatch TYPE-10",
            "m.hgl:8:78 type/type.mismatch TYPE-10",
        ],
        "{}",
        checked.report
    );
    assert_eq!(
        checked.findings[0].message,
        "this is `list<i64, 2>`, and the parameter `xs` is `list<i64, 3>`"
    );
    assert_eq!(
        checked.findings[1].message,
        "this is `list<list<i64, 2>>`, and the parameter `xs` is `list<list<i64, 2>, N>`"
    );
    assert_eq!(
        checked.findings[2].message,
        "this is `list<list<i64, 2>>`, and the parameter `xs` is `list<list<i64, 2>, 3>`"
    );
}

/// EXPR-9: "The annotation selects the collection type. So does the type of
/// a parameter or a field, whether or not its element types are bound", and
/// GEN-2: a list written in a call gives `N` the number of its entries, in a
/// plain function as in a candidate, at any depth of lists and tuples
/// written out (#2281). GEN-8d: a default is "the last thing tried".
#[test]
fn a_list_written_in_a_call_gives_its_size() {
    let checked = module(concat!(
        "const fn width<T, const N: i64>(items: list<T, N>) -> i64 => N\n",
        "const fn whole<const N: i64>(items: list<i64, N>) -> i64 => N\n",
        "const fn inside<T, const N: i64>(items: tuple<list<T, N>, i64>) -> i64 => N\n",
        "const fn deep<T, const N: i64, const M: i64>(items: list<list<T, N>, M>) -> i64 => N * 10 + M\n",
        "const fn maybe<T, const N: i64>(items: list<T, N>?) -> i64 => N\n",
        "const fn sized<const N: i64 = 2>(items: list<i64, N>) -> i64 => N\n",
        "const fn twice<const N: i64>(a: list<i64, N>, b: list<i64, N * 2>) -> i64 => N\n",
        "const fn keep<T, const N: i64>(a: list<T, N>) -> list<T, N> => a\n",
        "const fn floats() -> list<f64, 2> => keep([1, 2])\n",
        "const fn either(c: bool) -> i64 => whole(if c { [1, 2] } else { [3, 4] })\n",
        "const fn generic<U>(z: U) -> i64 => width([z, z])\n",
        "operator picked<T, const N: i64>(items: tuple<list<T, N>, i64>) -> i64\n",
        "impl const fn picked<T, const N: i64>(items: tuple<list<T, N>, i64>) -> i64 => N\n",
        "const fn all() -> i64 =>\n",
        "    width([1, 2, 3]) + width<i64>([1, 2, 3]) + whole([1, 2, 3]) + whole([]) + inside(([1, 2, 3], 1))\n",
        "    + deep([[1, 2], [3, 4], [5, 6]]) + maybe([1, 2]) + sized([1, 2, 3]) + twice([1], [1, 2])\n",
        "    + picked(([1, 2, 3], 1)) + generic(1)\n",
        "fn first<T, const N: i64>(items: list<T, N>) -> T => items[0]\n",
        "fn graph(p: f64) -> f64 => first([p, p])\n",
    ));
    assert_eq!(
        checked.summary(),
        Vec::<String>::new(),
        "{}",
        checked.report
    );
}

/// TYPE-10: "Size participates in identity." What the first list says of `N`
/// holds for the others, and a list that is not written in the call, a
/// `list<i64>`, says nothing of it.
#[test]
fn a_list_of_another_size_is_no_argument() {
    let shared = concat!(
        "const fn width<T, const N: i64>(items: list<T, N>) -> i64 => N\n",
        "const fn pair<const N: i64>(a: list<i64, N>, b: list<i64, N>) -> i64 => N\n",
        "const fn deep<T, const N: i64, const M: i64>(items: list<list<T, N>, M>) -> i64 => N\n",
    );
    for body in [
        "{\n    let xs = [1, 2, 3]\n    return width(xs)\n}\n",
        "=> pair([1, 2], [1, 2, 3])\n",
        "=> deep([[1, 2], [3, 4, 5]])\n",
    ] {
        let checked = module(&format!("{shared}const fn f() -> i64 {body}"));
        let summary = checked.summary();
        assert_eq!(summary.len(), 1, "{body}: {}", checked.report);
        assert!(
            summary[0].contains("type/type.mismatch"),
            "{body}: {}",
            checked.report
        );
    }
}

/// TYPE-10, GEN-2b: a connection of a fixed-size list fits an input declared
/// `list<T>` or `list<T>?` of a graph, a node and a lifted value function,
/// and one the call writes as such a list. TYPE-14: this includes an
/// omissible list of atomic elements.
#[test]
fn an_unsized_input_takes_a_fixed_list_connection() {
    let checked = module(
        "fn first(xs: list<f64>) -> f64 => xs[0]
fn head<T>(xs: list<T>) -> T => xs[0]
fn maybe(xs: list<f64>? = null) -> f64 => 1.0
fn node(xs: list<f64>) -> f64 { when { if valid(xs[0]) { return xs[0] } } }
const fn value(xs: list<f64>) -> f64 => xs[0]
const fn value_maybe(xs: list<f64>?) -> i64 => 1
fn same<T>(a: T, b: T) -> i64 => 1
fn to_graph(p: list<f64, 2>) -> f64 => first(p)
fn to_generic(p: list<f64, 2>) -> f64 => head(p)
fn to_nullable(p: list<f64, 2>) -> f64 => maybe(p)
fn to_node(p: list<f64, 2>) -> f64 => node(p)
fn to_value(p: list<f64, 2>) -> f64 => value(p)
fn to_value_nullable(p: list<f64, 2>) -> i64 => value_maybe(p)
fn to_written(p: list<f64>, q: list<f64, 2>) -> i64 => same<list<f64>>(p, q)
struct Quote { bid: i64 }
fn maybe_atoms(xs: list<atomic<Quote>>?) -> i64 => 1
fn to_omissible(p: list<atomic<Quote>, 2>) -> i64 => maybe_atoms(p)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-5d, TYPE-10, FN-12: decide the element type and check the
/// unsized parameter against the held list, for functions and candidates.
#[test]
fn lifting_a_fixed_list_precedes_size_matching() {
    let checked = module(
        "const fn head<T>(xs: list<T>) -> T => xs[0]
const fn oldest(xs: list<list<i64>>) -> i64 => xs[0][0]
operator pick<T>(xs: T) -> i64
impl const fn pick(xs: list<list<i64>>) -> i64 => oldest(xs)
impl const fn pick(xs: list<i64>) -> i64 => head(xs)
fn direct(xs: atomic<list<i64, 2>>) -> i64 => head(xs)
fn selected(xs: atomic<list<i64, 2>>) -> i64 => pick(xs)
fn wrapped(xs: atomic<list<i64, 2>>) -> i64 => head({ xs })
fn windows(xs: list<rolling_window<i64, 2>, 2>) -> i64 => oldest(xs)
fn chosen(xs: list<rolling_window<i64, 2>, 2>) -> i64 => pick(xs)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-2b: lifting cannot change a size already decided by another argument.
#[test]
fn a_held_fixed_list_keeps_its_size_at_an_inferred_parameter() {
    let checked = module(
        "const fn same<T>(a: T, b: T) -> i64 => 1
fn wrong(xs: list<i64>, ys: atomic<list<i64, 2>>) -> i64 => same(xs, ys)",
    );
    assert_eq!(checked.judged().len(), 1, "{}", checked.report);
    assert!(
        checked.judged()[0].contains("type.mismatch"),
        "{}",
        checked.report
    );
}

/// GEN-2b, condition 3: a parameter an argument decided takes no list of
/// another size. Another element type, a list inside a list and a result
/// are no unsized parameter either, including at an omissible input (TYPE-14).
#[test]
fn a_fixed_list_connection_fits_no_other_place() {
    let checked = module(
        "fn same<T>(a: T, b: T) -> i64 => 1
const fn value_same<T>(a: T, b: T) -> i64 => 1
fn deep(xs: list<list<f64>>) -> f64 => xs[0][0]
fn first(xs: list<f64>) -> f64 => xs[0]
fn decided(p: list<f64>, q: list<f64, 2>) -> i64 => same(p, q)
fn decided_lifted(p: list<f64>, q: list<f64, 2>) -> i64 => value_same(p, q)
fn inner(p: list<list<f64, 2>, 3>) -> f64 => deep(p)
fn element(p: list<i64, 2>) -> f64 => first(p)
fn whole(p: list<f64, 2>) -> list<f64> => p
struct Quote { bid: i64 }
fn maybe_atoms(xs: list<atomic<Quote>>?) -> i64 => 1
fn wrong_atoms(p: list<i64, 2>) -> i64 => maybe_atoms(p)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:6:61 type/type.mismatch EXPR-5",
            "m.hgl:7:74 type/type.mismatch EXPR-5",
            "m.hgl:8:51 type/type.mismatch EXPR-5",
            "m.hgl:9:45 type/type.mismatch EXPR-5",
            "m.hgl:10:43 type/type.mismatch EXPR-5",
            "m.hgl:13:55 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report,
    );
}

/// TYPE-10, GEN-2b: an input is unsized by the type the call writes for
/// a `T?` or a type pack, or its place expects.
#[test]
fn an_input_decided_unsized_takes_a_fixed_list_connection() {
    let checked = module(
        "fn maybe<T>(xs: T? = null) -> i64 => 1
const fn value_maybe<T>(xs: T? = null) -> i64 => 1
fn kept<T>(xs: T) -> T => xs
fn kept_maybe<T>(other: T, xs: T?) -> T => other
fn to_written(p: list<f64, 2>) -> i64 => maybe<list<f64>>(p)
fn to_written_lifted(p: list<f64, 2>) -> i64 => value_maybe<list<f64>>(p)
fn to_expected(p: list<f64, 2>) -> list<f64> => kept(p)
fn to_expected_maybe(p: list<f64, 2>, q: list<f64>) -> list<f64> => kept_maybe(q, p)
const fn count_all<...Ts>(xs: ...Ts) -> i64 => 1
fn wire_all<...Ts>(xs: ...Ts) -> i64 => 1
fn to_pack(p: list<f64, 2>, q: list<f64, 3>) -> i64 => count_all<list<f64>, list<f64>>(p, q)
fn to_wired_pack(p: list<f64, 2>) -> i64 => wire_all<list<f64>>(p)",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
}

/// GEN-2b, condition 3: a `T?` an earlier argument decided takes no list of
/// another size, and one the call writes with a size takes that size alone.
#[test]
fn a_nullable_input_decided_otherwise_takes_no_other_size() {
    let checked = module(
        "fn pair<T>(a: T, b: T?) -> i64 => 1
fn maybe<T>(xs: T?) -> i64 => 1
fn decided(p: list<f64>, q: list<f64, 2>) -> i64 => pair(p, q)
fn sized(p: list<f64, 2>) -> i64 => maybe<list<f64, 3>>(p)
fn all<...Ts>(xs: ...Ts) -> i64 => 1
fn sized_pack(p: list<f64, 2>) -> i64 => all<list<f64, 3>>(p)",
    );
    assert_eq!(
        checked.summary(),
        [
            "m.hgl:4:61 type/type.mismatch EXPR-5",
            "m.hgl:5:57 type/type.mismatch EXPR-5",
            "m.hgl:7:60 type/type.mismatch EXPR-5",
        ],
        "{}",
        checked.report,
    );
}

/// TYPE-10, FN-17: an input of a generic function given as an argument is the
/// one its function type gives: a `list<f64>` there takes a list of any size,
/// and a `list<f64, 3>` no other. So is an input a spread reaches, through a
/// type or a type pack the reference writes (FN-19).
#[test]
fn a_given_generic_function_takes_what_its_function_type_does() {
    let functions = "const fn count<T>(xs: T) -> i64 => 1
fn lone<T>(xs: T) -> i64 => 1
fn apply(f: const fn(list<f64>) -> i64, p: list<f64, 2>) -> i64 => f(p)
fn wired(f: fn(list<f64>) -> i64, p: list<f64, 2>) -> i64 => f(p)
const fn count_all<...Ts>(xs: ...Ts) -> i64 => 1
fn spread<...Ps, ...As>(f: const fn(...{Ps}) -> i64, args: ...{As for f}) -> i64 => f(...args)
";
    let checked = module(&format!(
        "{functions}fn to_count(p: list<f64, 2>) -> i64 => apply(count, p)
fn to_lone(p: list<f64, 2>) -> i64 => wired(lone, p)
fn to_anonymous(p: list<f64, 2>) -> i64 => apply(fn(xs) => 1, p)
fn to_spread(p: list<f64, 2>) -> i64 => spread(count<list<f64>>, p)
fn to_spread_pack(p: list<f64, 2>) -> i64 => spread(count_all<list<f64>>, p)",
    ));
    assert!(checked.findings.is_empty(), "{}", checked.report);
    let sized = module(&format!(
        "{functions}fn other(f: const fn(list<f64, 3>) -> i64, p: list<f64, 2>) -> i64 => f(p)
fn to_spread(p: list<f64, 2>) -> i64 => spread(count<list<f64, 3>>, p)"
    ));
    assert_eq!(
        sized.summary(),
        [
            "m.hgl:8:73 type/type.mismatch EXPR-5",
            "m.hgl:9:41 type/type.mismatch EXPR-5",
        ],
        "{}",
        sized.report,
    );
}

/// EXPR-17, GEN-5d: a constant trip count binds the size at a function
/// or operator input. A bound read at runtime supplies no size (#2466).
#[test]
fn a_loop_gives_its_constant_pass_count_to_a_sized_input() {
    let declarations = concat!(
        "const fn width<const N: i64>(xs: list<i64, N>) -> i64 => N\n",
        "operator picked<const N: i64>(xs: list<i64, N>) -> i64\n",
        "impl const fn picked<const N: i64>(xs: list<i64, N>) -> i64 => N\n",
    );
    let checked = module(&format!(
        "{declarations}const fn given() -> i64 => width<3>([for i in 0..<3: i])
const fn inferred() -> i64 => width([for i in 0..<3: i])
const fn chosen() -> i64 => picked([for i in 2..<5: i])
test lengths {{ assert inferred() == 3 && chosen() == given() }}
"
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(call_generics(&checked, "chosen", "picked").concat(), ["3"]);
    for name in ["width", "picked"] {
        let checked = module(&format!(
            "{declarations}const fn variable(n: i64) -> i64 => {name}([for i in 0..<n: i])\n"
        ));
        assert_eq!(checked.summary().len(), 1, "{name}: {}", checked.report);
    }
}

/// EXPR-9, TYPE-10: the inferred length survives a binding in composition.
/// An ordinary list without a contextual size remains unsized (#2087).
#[test]
fn an_inferred_connection_list_keeps_its_length() {
    let sized = "fn sized(v: list<i64, 2>) -> i64 => v[0] + v[1]\n";
    let checked = module(&format!(
        "{sized}fn direct(a: i64, b: i64) -> i64 => sized([a, b])
fn couple(a: i64, b: i64) -> i64 {{
    let v = [a, b]
    sized(v)
}}
fn mixed(a: i64) -> i64 {{
    let v = [a, 4]
    sized(v)
}}
const fn ordinary(a: i64) -> i64 {{
    let v = [a, 4]
    return v[0]
}}
"
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    for (name, expected) in [
        ("couple", "list<i64, 2>"),
        ("mixed", "list<i64, 2>"),
        ("ordinary", "list<i64>"),
    ] {
        let local = body(&checked, name)
            .locals
            .iter()
            .find(|local| local.name == "v")
            .unwrap();
        assert_eq!(local.ty.to_string(), expected, "{name}");
    }
    for list in ["[a]", "[a, 4, a]"] {
        let checked = module(&format!(
            "{sized}fn wrong(a: i64) -> i64 {{\n    let v = {list}\n    sized(v)\n}}\n"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:5:11 type/type.mismatch EXPR-5"],
            "{}",
            checked.report
        );
    }
}

/// EXPR-9, EXPR-17, GEN-2: an outer count already known in composition
/// does not hide a written inner count. A loop's entry likewise supplies
/// its own sizes independently of the count of passes (#2087, #2466).
#[test]
fn written_entries_give_sizes_inside_connected_lists_and_loops() {
    let checked = module(
        "fn nested<const N: i64>(items: list<tuple<i64, list<i64, N>>, 1>) -> i64 => items[0][0]
fn graph(x: i64) -> i64 => nested([(x, [1, 2])])
const fn deep<T, const N: i64, const M: i64>(items: list<list<T, N>, M>) -> i64 => N * 10 + M
const fn inner<const N: i64>(items: list<list<i64, N>>) -> i64 => N
const fn both() -> i64 => deep([for i in 0..<3: [i, i]])
const fn rows(n: i64) -> i64 => inner([for i in 0..<n: [i, i]])
",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(call_generics(&checked, "graph", "nested").concat(), ["2"]);
    assert_eq!(
        call_generics(&checked, "both", "deep").concat(),
        ["i64", "2", "3"]
    );
    assert_eq!(call_generics(&checked, "rows", "inner").concat(), ["2"]);
}

/// EXPR-17, GEN-2: a fixed iterable carries the caller's generic
/// size into the callee without needing a concrete integer yet (#2466).
#[test]
fn a_loop_forwards_the_fixed_size_of_its_iterable() {
    let checked = module(
        "const fn width<const N: i64>(items: list<i64, N>) -> i64 => N
const fn forward<const M: i64>(xs: list<i64, M>) -> i64 => width([for x in xs: x])
const fn used() -> i64 => forward([1, 2, 3])
",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
    assert_eq!(call_generics(&checked, "forward", "width").concat(), ["M"]);
    assert_eq!(call_generics(&checked, "used", "forward").concat(), ["3"]);
}

/// GEN-5d, GEN-5l, TYPE-10: null passes whole and costs no widening.
#[test]
fn nullable_fixed_list_keeps_its_null() {
    for fallback in ["impl const fn pick(x: any) -> i64 => 2", ""] {
        let checked = module(&format!(
            "operator pick<T>(x: T) -> i64
impl const fn pick(x: list<i64>?) -> i64 => 1
{fallback}
const fn probe(x: list<i64, 2>?) -> i64 => pick(x)
const fn direct(x: list<i64>?) -> i64 => 1
const fn pass(x: list<i64, 2>?) -> i64 => direct(x)
const fn calls() -> i64 => probe(null) + pass(null)"
        ));
        assert!(checked.findings.is_empty(), "{}", checked.report);
        assert_eq!(selected(&checked, "probe"), ["pick(list<i64>?)"]);
    }
    let checked = module(
        "const fn rows(x: list<list<i64>>?) -> i64 => 1
const fn pass(x: list<list<i64, 2>, 3>?) -> i64 => rows(x)",
    );
    assert_eq!(
        checked
            .judging()
            .map(|d| d.code.as_str())
            .collect::<Vec<_>>(),
        ["type/type.mismatch"],
        "{}",
        checked.report
    );
}

/// GEN-5g, FN-3, TYPE-10: brackets supply the wired list extent and stay a list.
#[test]
fn temporal_atomic_collected() {
    common::marked(&[(
        "m.hgl",
        r#"module m
operator size<C>(items: C) -> str
impl fn size<T>(items: atomic<list<T>>) -> str { when valid(items) { return "list" } }
impl fn size<T>(items: atomic<set<T>>) -> str { when valid(items) { return "set" } }
operator only_set<C>(items: C) -> str
impl fn only_set<T>(items: atomic<set<T>>) -> str { when valid(items) { return "set" } }
fn g1() -> str => size([8, 13])
fn g2() -> str => only_set([8, 13]) #! operator/operator.no_candidate GEN-5
operator width<C>(items: C) -> i64
impl fn width<T, const N: i64>(items: atomic<list<T, N>>) -> i64 {
    when valid(items) { return N }
}
fn count() -> i64 => width([8, 13])
"#,
    )]);
}

/// FN-3, EXPR-9, TYPE-10: a literal wired into a direct call gives
/// the fixed list its length before the atomic connection is made.
#[test]
fn a_wired_list_decides_the_length_of_a_direct_call() {
    let checked = module(
        "fn size<const N: i64>(xs: atomic<list<i64, N>>) -> i64 => N
fn width() -> i64 => size([1, 2])",
    );
    assert!(checked.findings.is_empty(), "{}", checked.report);
    assert_eq!(call_generics(&checked, "width", "size"), [["2"]]);
}
