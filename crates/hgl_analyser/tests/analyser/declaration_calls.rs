//! Declaration-time call checking and candidate ranking in the analyser.

use crate::common::{module, selected};

#[track_caller]
fn reports(source: &str, expected: &[&str]) {
    let checked = module(source);
    let codes: Vec<_> = checked
        .judging()
        .map(|finding| finding.code.as_str())
        .collect();
    assert_eq!(codes, expected, "{}", checked.report);
}

/// GEN-5g.1–4: a list pattern has no re-reading at the literal site.
#[test]
fn a_declared_list_outranks_an_argument_decided_size() {
    let checked = module(
        r#"operator clash<L, R>(lhs: L, rhs: R) -> i64
impl const fn clash<T>(lhs: tuple<i64, T>, rhs: T) -> i64 => 1
impl const fn clash<L, E>(lhs: L, rhs: list<E>) -> i64 => 2
const fn declared_beats_reread(s: list<i64, 1>) -> i64 => clash((0, s), [9])
"#,
    );
    assert!(!checked.rejected, "{}", checked.report);
    assert_eq!(
        selected(&checked, "declared_beats_reread"),
        ["clash(L, list<E>)"]
    );
}

/// GEN-5g, GEN-2b.
#[test]
fn the_result_place_does_not_count_as_another_argument() {
    reports(
        r#"operator wrap<A, B, R>(other: A, items: B) -> R
impl const fn wrap<T>(other: list<i64, 1>, items: T) -> T => items
impl const fn wrap<A, E>(other: A, items: list<E>) -> list<i64, 1> => [0]
const fn decided_by_place(s: list<i64, 1>) -> list<i64, 1> {
    let out: list<i64, 1> = wrap(s, [9])
    return out
}
"#,
        &["operator/operator.ambiguous"],
    );
}

/// GEN-18a, GEN-18b.
#[test]
fn public_law_defaults_require_evidence() {
    reports(
        r#"const fn sub(a: i64, b: i64) -> i64 => a - b
operator mirrored<T, const COMM: bool = commutative(f)>(
    f: const fn(T, T) -> T,
    a: T,
) -> T requires COMM
impl const fn mirrored<T, const COMM: bool = true>(
    f: const fn(T, T) -> T,
    a: T,
) -> T => f(a, a)
const BAD_CONCRETE: i64 = mirrored(sub, 2)
const fn bad_generic<T>(f: const fn(T, T) -> T, a: T) -> T => mirrored(f, a)
"#,
        &[
            "operator/operator.no_candidate",
            "operator/operator.no_candidate",
        ],
    );
}

/// GEN-2d, GEN-18a: a later default reads the actual public law.
#[test]
fn a_public_default_can_depend_on_a_law() {
    reports(
        r#"const fn sub(a: i64, b: i64) -> i64 => a - b
operator mirrored<T, const COMM: bool = commutative(f), const OK: bool = COMM>(
    f: const fn(T, T) -> T, a: T,
) -> T requires OK
impl const fn mirrored<T, const COMM: bool = true, const OK: bool = true>(
    f: const fn(T, T) -> T, a: T,
) -> T => f(a, a)
const BAD: i64 = mirrored(sub, 2)
const GOOD: i64 = mirrored{OK: true}(sub, 2)
"#,
        &["operator/operator.no_candidate"],
    );
}

/// EXPR-5, GEN-13a.
#[test]
fn braced_generic_values_must_fit_every_forwarded_choice() {
    reports(
        r#"const fn take_fn<const M: i64>() -> i64 => M
operator pick_op<T, const M: i64 = 0>(x: T) -> i64
impl const fn pick_op<const M: i64 = 0>(x: i64) -> i64 => x + M
const fn bad_fn<X>() -> i64 requires X in {1, "a"} => take_fn{M: X}()
const fn bad_op<X>() -> i64 requires X in {1, "a"} => pick_op{M: X}(1)
"#,
        &["type/type.mismatch", "type/type.mismatch"],
    );
}

/// GEN-13a, EXPR-5: the type before the braces fixes the option's type.
#[test]
fn braced_forwarding_uses_explicit_types() {
    reports(
        r#"const fn take<T, const M: T>() -> T => M
operator pick<T, const M: T>(x: T) -> T
impl const fn pick<T, const M: T>(x: T) -> T => x
const fn bad_fn<X>() -> i64 requires X in {1, "a"} => take<i64>{M: X}()
const fn bad_op<X>() -> i64 requires X in {1, "a"} => pick<i64>{M: X}(1)
const fn good<X>() -> i64 requires X in {1, 2} => take<i64>{M: X}()
"#,
        &["type/type.mismatch", "type/type.mismatch"],
    );
}

/// GEN-18b, GEN-5i: both dictionary readings survive a tautology.
/// With a false option they still prevent widening to the float candidate.
#[test]
fn pack_search_keeps_each_law_consistent() {
    let source = r#"const fn id(x: i64) -> i64 => x
operator pick<R, ...Ps, ...As>(
    g: const fn(i64, i64) -> i64, f: const fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
impl const fn pick<R, ...Ps, ...As, const fast: bool = true>(
    g: const fn(i64, i64) -> i64, f: const fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
    requires (associative(g) || !associative(g)) && fast
        && each k in arg_keys(As) { As[k] in {dict<str, i64>, dict<str, i64?>} } => 1
impl const fn pick<R, ...Ps, ...As>(
    g: const fn(i64, i64) -> i64, f: const fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
    requires each k in arg_keys(As) { As[k] in {dict<str, f64>} } => 2
const fn caller(g: const fn(i64, i64) -> i64) -> i64 => pick(g, id, ["x": 1])
"#;
    reports(source, &["operator/operator.ambiguous"]);
    reports(
        &source.replace("fast: bool = true", "fast: bool = false"),
        &["operator/operator.no_candidate"],
    );
}

/// GEN-5i, GEN-5j, GEN-7c.
#[test]
fn stated_facts_survive_the_literal_type_check() {
    reports(
        r#"const fn id(x: i64) -> i64 => x
operator pick<T, R, ...Ps, ...As>(x: T, f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl const fn pick<T, R, ...Ps, ...As, const fast: bool = false>(
    x: T, f: const fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
    requires T != str && fast && each k in arg_keys(As) { As[k] in {dict<str, i64>} } => 1
impl const fn pick<T, R, ...Ps, ...As>(
    x: T, f: const fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
    requires each k in arg_keys(As) { As[k] in {dict<str, f64>} } => 2
const fn caller<T>(x: T) -> i64 requires T != str => pick(x, id, ["x": 1])
"#,
        &["operator/operator.no_candidate"],
    );
}

/// GEN-5i, GEN-5j.
#[test]
fn an_option_disjunction_does_not_widen_an_integer() {
    reports(
        r#"operator q<T, const fast: bool = false>(x: T) -> i64
    requires fast || T == f64
impl const fn q<const fast: bool = false>(x: i64) -> i64 => x
impl const fn q<const fast: bool = false>(x: f64) -> i64 => 2
const BAD: i64 = q(1)
"#,
        &["operator/operator.no_candidate"],
    );
}

/// GEN-5i.
#[test]
fn an_early_guard_failure_does_not_hide_a_later_size_mismatch() {
    reports(
        // GEN-17b: id2 reflects named keys. The later domain waits for
        // the first entry, whose own two choices both fail the guard.
        r#"const anchor: str = "a"
const fn id2(a: i64, b: i64) -> i64 => a + b
operator pick<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64
impl const fn pick<R, ...Ps, ...As, const fast: bool = false>(
    f: const fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
    requires each k in arg_keys(As) { As[k] in {list<As[anchor], 1>, list<i64, 1>, list<i64?, 1>} } && fast => 1
impl const fn pick<R, ...Ps, ...As>(
    f: const fn(...{Ps}) -> R, args: ...{As for f},
) -> i64
    requires each k in arg_keys(As) { As[k] in {list<f64>} } => 2
const OK: i64 = pick(id2, [1], [2, 3, 4])
"#,
        &[],
    );
}

/// TST-2, FN-4, FN-18.
#[test]
fn a_private_helper_cannot_complete_a_pair() {
    reports(
        r#"test first {
    fn need<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, t: i64, args: ...{As for f}) -> R =>
        f(...args)
    fn relay<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> R =>
        need(f, 1, ...args)
}
test second {
    const fn need(x: i64) -> i64 => x
}
"#,
        &["type/argument.missing"],
    );
}

/// EXPR-10, FN-18.
#[test]
fn braces_do_not_shift_positions_before_a_callback() {
    reports(
        r#"const fn after_cb<R, ...Ps, ...As>(
    t: i64,
    f: const fn(...{Ps}) -> R,
    v: i64,
    args: ...{As for f},
) -> R => f(...args)
const fn false_missing<...Ts>(xs: ...Ts) -> i64 =>
    after_cb{t: 1}(10, ...xs)
const fn before_cb<R, ...Ps, ...As>(
    t: i64,
    u: i64,
    f: const fn(...{Ps}) -> R,
    args: ...{As for f},
) -> R => f(...args)
export const fn missed_duplicate<R, ...Ps, ...As>(
    f: const fn(...{Ps}) -> R,
    args: ...{As for f},
) -> R => before_cb{t: 1}(1, f, ...args)
"#,
        &["name/argument.duplicate", "name/argument.duplicate"],
    );
}

/// FN-9, RUN-6.
#[test]
fn a_value_lambda_cannot_inject_run_config() {
    reports(
        r#"const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
const fn held(x: i64) -> i64 => apply(
    fn(w) {
        inject run_config
        return w
    },
    x,
)
"#,
        &["phase/node.in_value_function"],
    );
}

/// FN-9, FN-17.
#[test]
fn node_constructs_stay_out_of_value_callbacks() {
    reports(
        r#"const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)
test bad_state {
    assert apply(
        fn(w) {
            state s: i64 = 0
            return w
        },
        3,
    ) == 3
}
fn bad_graph(x: i64) -> i64 => apply(
    fn(w) {
        start {}
        return w
    },
    x,
)
"#,
        &[
            "phase/node.in_value_function",
            "phase/node.in_value_function",
        ],
    );
}

/// FN-4, GEN-14a.
#[test]
fn the_selected_role_decides_the_generic_kind() {
    reports(
        r#"const fn pick<const N: i64>(v: i64) -> i64 => v + N
fn pick<T>(v: T) -> T => v
fn live(v: i64, const x: i64) -> i64 => pick<x>(v)
"#,
        &["type/generic.argument_kind"],
    );
}

/// FN-4, GEN-13, GEN-14a: the call decides the kind of an unused T.
#[test]
fn an_unused_parameter_can_take_a_value_but_it_must_be_constant() {
    let checked = module(
        "const fn pick<const N: i64>(v: i64) -> i64 => v + N\n\
         fn pick<T>(v: i64) -> i64 => v\n\
         fn live(v: i64, const x: i64) -> i64 => pick<x>(v)\n",
    );
    let findings = checked.judging().collect::<Vec<_>>();
    assert_eq!(findings.len(), 1, "{}", checked.report);
    assert_eq!(findings[0].code, "type/generic.argument_constant");
    assert!(findings[0].message.contains("`T`"), "{}", checked.report);
}

/// FN-4, GEN-8.
#[test]
fn the_selected_role_decides_the_generic_value_type() {
    reports(
        r#"const fn tagged<const LABEL: str>(v: i64) -> str => LABEL
fn tagged<const STEP: i64>(v: i64) -> i64 => v
fn wired(v: i64) -> i64 => tagged<3>(v)
"#,
        &[],
    );
}

/// GEN-18b.
#[test]
fn a_public_law_rejects_an_unstated_parameter() {
    reports(
        r#"const fn sub(a: i64, b: i64) -> i64 => a - b
operator paired<T>(f: const fn(T, T) -> T, a: T) -> T requires associative(f)
impl const fn paired<T>(f: const fn(T, T) -> T, a: T) -> T => f(a, a)
const fn plain(f: const fn(i64, i64) -> i64, a: i64) -> i64 => paired(f, a)
const fn relay<T>(f: const fn(T, T) -> T, a: T) -> T => paired(f, a)
const BAD: i64 = plain(sub, 10)
"#,
        &[
            "operator/operator.no_candidate",
            "operator/operator.no_candidate",
        ],
    );
}

/// GEN-18b, GEN-5.
#[test]
fn each_trial_answers_a_repeated_law_consistently() {
    reports(
        r#"operator total<T>(f: const fn(T, T) -> T, a: T) -> T
impl const fn total<T>(f: const fn(T, T) -> T, a: T) -> T
    requires associative(f) || !associative(f) => f(a, a)
const fn apply_any(f: const fn(i64, i64) -> i64, a: i64) -> i64 => total(f, a)
operator never_both<T>(f: const fn(T, T) -> T, a: T) -> T
impl const fn never_both<T>(f: const fn(T, T) -> T, a: T) -> T
    requires associative(f) && !associative(f) => f(a, a)
const fn impossible(f: const fn(i64, i64) -> i64, a: i64) -> i64 => never_both(f, a)
"#,
        &["operator/operator.no_candidate"],
    );
}

/// TST-5, TYPE-14.
#[test]
fn open_expressions_are_neither_signal_traces_nor_ticks() {
    reports(
        r#"fn on_tick(tick: signal) -> bool {
    when modified(tick) { return true }
}
const fn empty<T>() -> T => empty<T>()
test bad_signal_traces_and_cells {
    assert eval on_tick([[]]) == []
    assert eval on_tick([[_]]) == []
    assert eval on_tick([[1, "a"]]) == []
    assert eval on_tick({ null }) == []
    assert eval on_tick([{ null }]) == []
    assert eval on_tick(if true { null } else { null }) == []
    assert eval on_tick([if true { null } else { null }]) == []
    assert eval on_tick(empty()) == []
    assert eval on_tick([empty()]) == []
}
"#,
        &[
            "type/type.mismatch",
            "type/type.mismatch",
            "type/type.mismatch",
            "type/type.mismatch",
            "type/type.mismatch",
            "type/type.mismatch",
            "type/type.mismatch",
            "type/type.mismatch",
            "type/type.mismatch",
        ],
    );
}

/// GEN-1a, GEN-7o, TYPE-12: a written binding can supply the whole
/// temporal input. A list containing that same type still rejects.
#[test]
fn explicit_signal_bindings_are_checked_at_their_uses() {
    reports(
        r#"fn whole<T>(x: T) -> i64 => 1
fn good(tick: signal) -> i64 => whole<signal>(tick)
"#,
        &[],
    );
    reports(
        r#"fn nested<T>(x: T, y: list<T>? = null) -> i64 => 1
fn bad(tick: signal) -> i64 => nested<signal>(tick)
"#,
        &["type/signal.position"],
    );
}

/// TST-5, UNIT-8.
#[test]
fn generic_omissions_are_checked_after_substitution() {
    reports(
        r#"fn on_opt(tick: signal?) -> bool {
    when modified(tick) { return true }
}
fn opt_t<T>(x: T?) -> bool {
    when valid([]) { return valid(x) }
}
fn apply_opt<T>(f: fn(T?) -> bool, x: T?) -> bool => f(x)
test omitted_in_eval {
    assert eval opt_t<signal>(null) == [false]
    assert eval apply_opt(on_opt, null) == eval on_opt()
    assert eval opt_t<rolling_window<i64, 2>>(null) == [false]
    assert eval opt_t<atomic<list<i64>?>>(null) == [false]
}
"#,
        &[],
    );
}

/// TST-5, UNIT-8, FN-8.
#[test]
fn a_callback_decides_omissions_and_signal_traces() {
    reports(
        r#"fn on_tick(tick: signal) -> bool { when modified(tick) { return true } }
fn on_opt(tick: signal?) -> bool { when modified(tick) { return true } }
fn on_def(tick: signal = null) -> bool { when modified(tick) { return true } }
fn on_pack(ticks: ...signal) -> bool { when { return true } }
fn relay_same<...Ps>(f: fn(...{Ps}) -> bool, args: ...{Ps for f}) -> bool => f(...args)
fn relay_any<...Ps, ...As>(f: fn(...{Ps}) -> bool, args: ...{As for f}) -> bool => f(...args)
fn c1() -> bool => relay_same(on_def, null)
fn c2() -> bool => relay_any(on_opt, null)
fn c3() -> bool => relay_any(on_def, null)
test eval_dependent {
    assert eval relay_same(on_opt, null) == eval on_opt()
    assert eval relay_same(on_def, null) == eval on_def()
    assert eval relay_any(on_tick, [true, _, true]) == [true, _, true]
    assert eval relay_any(on_pack, [true, _, true]) == [true, _, true]
}
"#,
        &[],
    );
}

/// GEN-8d.
#[test]
fn a_default_waits_for_the_result_parameter_it_reads() {
    reports(
        r#"struct Box<const B: bool> { x: bool }
const fn make<const law: bool, const k: bool = law>() -> Box<law> => Box<law>(x: k)
const fn tell<T>(a: T, b: T) -> T => a
const fn observe() -> bool {
    let out = tell(make(), Box<true>(x: true))
    return out.x
}
"#,
        &[],
    );
}
