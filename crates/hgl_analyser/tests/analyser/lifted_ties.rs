//! A value candidate beside a temporal one that takes the same values:
//! the connection selects the temporal one (GEN-5o, FN-4, FN-12).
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

/// A bare `T`, or pack, binds an atomic connection's own type in both
/// candidates: they take the same types as written, and the temporal one
/// is still selected.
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
