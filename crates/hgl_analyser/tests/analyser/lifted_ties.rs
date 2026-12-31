//! A value candidate beside a temporal one that takes the same values:
//! the connection selects the temporal one (GEN-5o, GEN-6j, FN-4, FN-12).
//!
//! A finding is written `file:line:column category/code rule`.

use crate::common;

use common::{module, selected};

const NONE: [&str; 0] = [];

const ORDERS: &str = concat!("struct Order { id: i64 }\n", "operator g<T>(v: T) -> i64\n",);

/// FN-4: a call in composition "takes the definition it matches directly,
/// before one it matches only by lifting, as among an operator's
/// candidates". For R8 a temporal parameter is the value lifting passes
/// for it (FN-12): an atomic's payload and a window's list.
#[test]
fn a_connection_selects_the_temporal_candidate_over_the_lifted_one() {
    for (value, temporal, ready, given, chosen) in [
        (
            "Order",
            "atomic<Order>",
            "",
            "atomic<Order>",
            "g(atomic<Order>)",
        ),
        (
            "Order?",
            "atomic<Order>?",
            " valid(v)",
            "atomic<Order>",
            "g(atomic<Order>?)",
        ),
        (
            "list<f64>",
            "rolling_window<f64, 2>",
            "",
            "rolling_window<f64, 2>",
            "g(rolling_window<f64, 2>)",
        ),
        (
            "dict<str, Order>",
            "dict<str, atomic<Order>>",
            "",
            "dict<str, atomic<Order>>",
            "g(dict<str, atomic<Order>>)",
        ),
        // `atomic<i64>` is `i64` (TYPE-9): the same types as written.
        ("i64", "atomic<i64>", "", "i64", "g(i64)"),
    ] {
        let checked = module(&format!(
            "{ORDERS}\
impl const fn g(v: {value}) -> i64 => 1
impl fn g(v: {temporal}) -> i64 {{ when{ready} {{ return 2 }} }}
fn connected(x: {given}) -> i64 => g(x)
"
        ));
        assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
        assert_eq!(
            selected(&checked, "connected"),
            [chosen],
            "{value}: {}",
            checked.report
        );
    }
}

/// The same holds of a generic pair once the call has decided it.
#[test]
fn a_generic_window_candidate_is_selected_over_the_generic_list() {
    let checked = module(
        "operator g<T>(v: T) -> i64
impl const fn g<T>(v: list<T>) -> i64 => 1
impl fn g<T>(v: rolling_window<T, 2>) -> i64 { when { return 2 } }
fn connected(x: rolling_window<f64, 2>) -> i64 => g(x)
",
    );
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        selected(&checked, "connected"),
        ["g(rolling_window<T, 2>)"],
        "{}",
        checked.report
    );
}

/// GEN-5d: a bare `T` or pack binds the held value on the lifted side.
/// The temporal candidate still takes the connection directly.
#[test]
fn candidates_bound_to_the_same_atomic_keep_the_temporal_one() {
    for (operator, value, temporal, arguments) in [
        ("g<T>(v: T)", "g<T>(v: T)", "g<T>(v: T)", "x"),
        (
            "g<...Ts>(vs: ...Ts)",
            "g<...As>(vs: ...As)",
            "g<...As>(vs: ...As)",
            "x, 1",
        ),
    ] {
        let checked = module(&format!(
            "struct Order {{ id: i64 }}
operator {operator} -> i64
impl const fn {value} -> i64 => 1
impl fn {temporal} -> i64 {{ when {{ return 2 }} }}
fn connected(x: atomic<Order>) -> i64 => g({arguments})
"
        ));
        assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
        let chosen = selected(&checked, "connected");
        assert_eq!(chosen.len(), 1, "{value}: {}", checked.report);
        assert!(
            !chosen[0].starts_with("lifted "),
            "{value}: {chosen:?}: {}",
            checked.report
        );
    }
}

/// FN-4, FN-6: in value code the value candidate is the direct one.
#[test]
fn value_code_keeps_the_value_candidate() {
    let checked = module(&format!(
        "{ORDERS}\
impl const fn g(v: Order) -> i64 => 1
impl fn g(v: atomic<Order>) -> i64 {{ when {{ return 2 }} }}
fn hook(x: atomic<Order>) -> i64 {{ when {{ return g(x) }} }}
"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(
        selected(&checked, "hook"),
        ["g(Order)"],
        "{}",
        checked.report
    );
}

/// Candidates alike but for the kind of a function: each has the operator's
/// declaration, the value candidate, the temporal one, and a call's
/// arguments after the function.
const FUNCTION_KINDS: [(&str, &str, &str, &str); 5] = [
    // The types of the function written out.
    (
        "g<V>(f: fn(V) -> V, x: V) -> V",
        "g(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)",
        "g(f: fn(i64) -> i64, x: i64) -> i64 => f(x)",
        "x",
    ),
    // Generic ones, which each candidate declares for itself.
    (
        "g<R, P>(f: fn(P) -> R, x: P) -> R",
        "g<R, P>(f: const fn(P) -> R, x: P) -> R => f(x)",
        "g<R, P>(f: fn(P) -> R, x: P) -> R => f(x)",
        "x",
    ),
    (
        "g<R, P>(f: fn(P) -> R, xs: list<P>) -> i64",
        "g<R, P>(f: const fn(P) -> R, xs: list<P>) -> i64 => 1",
        "g<R, P>(f: fn(P) -> R, xs: list<P>) -> i64 => 2",
        "[x, x]",
    ),
    // A pack of the function's inputs (GEN-17), as core's `map` has.
    (
        "g<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64",
        "g<R, ...Ps, ...As>(f: const fn(...{Ps}) -> R, args: ...{As for f}) -> i64 => 1",
        "g<R, ...Ps, ...As>(f: fn(...{Ps}) -> R, args: ...{As for f}) -> i64 => 2",
        "x",
    ),
    // One that follows a fixed input.
    (
        "g<R, P, ...Ps>(f: fn(P, ...{Ps}) -> R, x: P) -> i64",
        "g<R, P, ...Ps>(f: const fn(P, ...{Ps}) -> R, x: P) -> i64 => 1",
        "g<R, P, ...Ps>(f: fn(P, ...{Ps}) -> R, x: P) -> i64 => 2",
        "x",
    ),
];

/// The signature `selected` names a candidate by.
fn is_value(chosen: &str) -> bool {
    chosen.contains("const fn(")
}

/// GEN-6j, condition 3: where both take the function given, "R8 selects as
/// between any two of the same parameter types", since the kind of the
/// function is no part of the type (GEN-5o, condition 5). A connection
/// selects the temporal candidate and an all-scalar call the value one.
#[test]
fn candidates_alike_but_for_the_kind_of_a_function_do_not_tie() {
    for (operator, value, temporal, arguments) in FUNCTION_KINDS {
        let scalars = arguments.replace('x', "1");
        let checked = module(&format!(
            "operator {operator}
impl const fn {value}
impl fn {temporal}
const fn inc(v: i64) -> i64 => v + 1
fn connected(x: i64) -> i64 => g(inc, {arguments})
fn scalar() -> i64 => g(inc, {scalars})
const fn in_value(x: i64) -> i64 => g(inc, {arguments})
test kinds {{ assert g(inc, {scalars}) > 0 }}
"
        ));
        assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
        for (function, expected) in [("connected", false), ("scalar", true), ("in_value", true)] {
            let chosen = selected(&checked, function);
            assert_eq!(chosen.len(), 1, "{value}: {function}: {chosen:?}");
            assert_eq!(
                is_value(&chosen[0]),
                expected,
                "{value}: {function}: {chosen:?}"
            );
            assert!(!chosen[0].starts_with("lifted "), "{function}: {chosen:?}");
        }
    }
}

/// GEN-6j, condition 3: an anonymous function "takes the kind of either".
#[test]
fn an_anonymous_function_leaves_the_kind_to_the_call() {
    for (operator, value, temporal, arguments) in &FUNCTION_KINDS[..3] {
        let checked = module(&format!(
            "operator {operator}
impl const fn {value}
impl fn {temporal}
fn connected(x: i64) -> i64 => g(fn(v) => v + 1, {arguments})
const fn in_value(x: i64) -> i64 => g(fn(v) => v + 1, {arguments})
"
        ));
        assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
        for (function, expected) in [("connected", false), ("in_value", true)] {
            let chosen = selected(&checked, function);
            assert_eq!(chosen.len(), 1, "{value}: {function}: {chosen:?}");
            assert_eq!(
                is_value(&chosen[0]),
                expected,
                "{value}: {function}: {chosen:?}"
            );
        }
    }
}

/// GEN-6j, condition 3, FN-17a: so it does where the function type reflects
/// a pack of its inputs, whose types it writes (GEN-17, #2714).
#[test]
fn a_reflected_anonymous_function_leaves_the_kind_to_the_call() {
    for (operator, value, temporal, arguments) in FUNCTION_KINDS {
        let scalars = arguments.replace('x', "1");
        let checked = module(&format!(
            "operator {operator}
impl const fn {value}
impl fn {temporal}
fn connected(x: i64) -> i64 => g(fn(v: i64) => v + 1, {arguments})
fn scalar() -> i64 => g(fn(v: i64) => v + 1, {scalars})
const fn in_value(x: i64) -> i64 => g(fn(v: i64) => v + 1, {arguments})
test kinds {{ assert g(fn(v: i64) => v + 1, {scalars}) > 0 }}
"
        ));
        assert_eq!(checked.summary(), NONE, "{value}: {}", checked.report);
        for (function, expected) in [("connected", false), ("scalar", true), ("in_value", true)] {
            let chosen = selected(&checked, function);
            assert_eq!(chosen.len(), 1, "{value}: {function}: {chosen:?}");
            assert_eq!(
                is_value(&chosen[0]),
                expected,
                "{value}: {function}: {chosen:?}"
            );
        }
    }
}

/// GEN-6j, condition 2: the temporal candidate alone takes a temporal
/// function. A graph selects it, and value code selects it and rejects.
#[test]
fn a_temporal_function_is_taken_by_the_temporal_candidate_alone() {
    for (operator, value, temporal, arguments) in FUNCTION_KINDS {
        let scalars = arguments.replace('x', "1");
        let checked = module(&format!(
            "operator {operator}
impl const fn {value}
impl fn {temporal}
fn step(v: i64) -> i64 => v + 2
fn connected(x: i64) -> i64 => g(step, {arguments})
test kinds {{
    assert g(step, {scalars}) > 0
}}
"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:8:12 function-kind/call.role GEN-5"],
            "{value}: {}",
            checked.report
        );
        let chosen = selected(&checked, "connected");
        assert_eq!(chosen.len(), 1, "{value}: {chosen:?}");
        assert!(!is_value(&chosen[0]), "{value}: {chosen:?}");
    }
}

/// FN-17b, condition 1: a value function lifted for the temporal candidate
/// "has each parameter's type as lifting passes it", so the payload the
/// value candidate's function takes is the type its atomic holds.
#[test]
fn a_function_over_an_atomic_is_the_function_over_its_payload() {
    for given in ["id_of", "fn(o) => o.id"] {
        let checked = module(&format!(
            "struct Order {{ id: i64 }}
operator g<P>(f: fn(P) -> i64, x: P) -> i64
impl const fn g(f: const fn(Order) -> i64, x: Order) -> i64 => f(x)
impl fn g(f: fn(atomic<Order>) -> i64, x: atomic<Order>) -> i64 => f(x)
const fn id_of(o: Order) -> i64 => o.id
fn connected(x: atomic<Order>) -> i64 => g({given}, x)
"
        ));
        assert_eq!(checked.summary(), NONE, "{given}: {}", checked.report);
        assert_eq!(
            selected(&checked, "connected"),
            ["g(fn(atomic<Order>) -> i64, atomic<Order>)"],
            "{given}: {}",
            checked.report
        );
    }
}

/// The kind alone is left out: functions that take, or give, another type
/// make the parameter types differ, and R8 does not select (GEN-5o,
/// condition 3).
#[test]
fn functions_of_other_types_still_tie() {
    for (operator, value, temporal) in [
        // Another input, and another result, written out.
        (
            "g<V>(f: fn(V) -> i64, x: i64)",
            "i64) -> i64",
            "f64) -> i64",
        ),
        (
            "g<V>(f: fn(i64) -> V, x: i64)",
            "i64) -> i64",
            "i64) -> i64?",
        ),
    ] {
        let checked = module(&format!(
            "operator {operator} -> i64
impl const fn g(f: const fn({value}, x: i64) -> i64 => 1
impl fn g(f: fn({temporal}, x: i64) -> i64 => 2
fn connected(x: i64) -> i64 => g(fn(v) => 1, x)
"
        ));
        assert_eq!(
            checked.summary(),
            ["m.hgl:5:32 operator/operator.ambiguous GEN-5"],
            "{temporal}: {}",
            checked.report
        );
    }
}

/// GEN-5b, FN-15: only the plain candidate lifts. A value call still
/// selects the concrete one for a mutable integer.
#[test]
fn a_var_candidate_cannot_lift() {
    let changing = "operator bump<T>(value: T) -> i64
impl const fn bump(var value: i64) -> i64 {
    value = value + 1
    return value
}
fn wired(count: i64) -> i64 => bump(count)
";
    let alone = module(changing);
    assert_eq!(
        alone.summary(),
        ["m.hgl:7:37 phase/connection.as_constant FN-15"],
        "{}",
        alone.report
    );
    let checked = module(&format!(
        "{changing}
impl const fn bump<T>(value: T) -> i64 => 0
const fn local() -> i64 {{
    var n = 5
    return bump(n)
}}
test lifted {{
    assert eval wired(count: [5, 7]) == [0, 0]
    assert local() == 6
}}"
    ));
    assert_eq!(checked.summary(), NONE, "{}", checked.report);
    assert_eq!(selected(&checked, "wired"), ["lifted bump(T)"]);
    assert_eq!(selected(&checked, "local"), ["bump(i64)"]);
}

/// GEN-5b.3, GEN-6h: the declaration can warn of a tie, but neither
/// changing candidate takes a connection. FN-15 explains the refusal.
#[test]
fn excluded_changing_candidates_do_not_tie() {
    let checked = module(
        "operator amb<A, B>(a: A, b: B) -> i64
impl const fn amb<B>(var a: i64, b: B) -> i64 => 1
impl const fn amb<A>(a: A, var b: i64) -> i64 => 2
fn wired(x: i64, y: i64) -> i64 => amb(x, y)
",
    );
    let errors: Vec<_> = checked
        .findings
        .iter()
        .filter(|finding| finding.code != "warning/operator.candidates_tie")
        .map(|finding| (finding.code.as_str(), finding.primary.as_str()))
        .collect();
    assert_eq!(
        errors,
        [("phase/connection.as_constant", "x")],
        "{}",
        checked.report
    );
}

/// GEN-6j.2, FN-17d: a value function excludes the temporal candidate before
/// matching callbacks. Value code can select it and then rejects the role.
#[test]
fn a_temporal_callback_leaves_no_candidate_in_a_value_function() {
    let declarations = "operator kd<V>(f: fn(V) -> V, x: V) -> V
impl const fn kd(f: const fn(i64) -> i64, x: i64) -> i64 => f(x) + 1000
impl fn kd(f: fn(i64) -> i64, x: i64) -> i64 => f(x) + 2000
const fn inc(x: i64) -> i64 => x + 1
fn tinc(x: i64) -> i64 { when { return x + 1 } }
";
    for callback in ["tinc", "step<i64>"] {
        let rejected = module(&format!(
            "{declarations}fn step<T>(x: T) -> T => x
const fn v(n: i64) -> i64 => kd({callback}, n)"
        ));
        assert_eq!(
            rejected.summary(),
            ["m.hgl:8:30 operator/operator.no_candidate GEN-5"],
            "{callback}: {}",
            rejected.report
        );
    }
    let controls = module(&format!(
        "{declarations}test wrong {{ assert kd(tinc, 1) == 2002 }}
fn connected(x: i64) -> i64 => kd(tinc, x)
fn scalar() -> i64 => kd(neg_, 1)
fn negative(x: i64) -> i64 => kd(neg_, x)
fn incremented(x: i64) -> i64 => kd(inc, x)
fn anonymous(x: i64) -> i64 => kd(fn(y) => y + 1, x)
test results {{
    assert kd(inc, 1) == 1002
    assert kd(fn(y) => y + 1, 1) == 1002
    assert kd(neg_, 1) == 999
    assert eval connected(x: [1]) == [2002]
    assert eval incremented(x: [1]) == [2002]
    assert eval anonymous(x: [1]) == [2002]
    assert eval negative(x: [1]) == [1999]
}}
"
    ));
    assert_eq!(
        controls.summary(),
        ["m.hgl:7:21 function-kind/call.role GEN-5"],
        "{}",
        controls.report
    );
    for (name, value) in [("connected", false), ("scalar", true), ("negative", false)] {
        let chosen = selected(&controls, name);
        assert_eq!(chosen.len(), 1, "{name}: {chosen:?}");
        assert_eq!(is_value(&chosen[0]), value, "{name}: {chosen:?}");
    }
}
