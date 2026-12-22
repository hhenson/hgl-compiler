//! A value function given where a function type of connections is
//! expected, lifted there (FN-17a, FN-17b, GEN-5d, #2382).

use crate::common;

use common::{Checked, check};

/// The functions given below, and the functions that take them.
const DECLARATIONS: &str = concat!(
    "struct Order {\n    id: i64\n    qty: i64\n}\n",
    "const fn qty(o: Order) -> i64 => o.qty\n",
    "const fn first(xs: list<i64>) -> i64 => xs[0]\n",
    "const fn sized<T>(xs: list<T>) -> i64 => 1\n",
    "const fn same<T>(x: T) -> T => x\n",
    "const fn whole(x: i64) -> i64 => x\n",
    "operator choose(o: Order) -> i64\n",
    "impl const fn choose(o: Order) -> i64 => o.qty\n",
    "operator open<T>(o: T) -> i64\n",
    "impl const fn open(o: Order) -> i64 => o.qty\n",
    "impl const fn open(xs: list<i64>) -> i64 => xs[0]\n",
    "fn node(o: Order) -> i64 {\n    when all_valid(o) { return o.qty }\n}\n",
    "operator timed<T>(o: T) -> i64\n",
    "impl fn timed(o: Order) -> i64 {\n    when all_valid(o) { return o.qty }\n}\n",
    "fn ap(f: fn(atomic<Order>) -> i64, o: atomic<Order>) -> i64 => f(o)\n",
    "fn open_ap<T>(f: fn(atomic<T>) -> i64, o: atomic<T>) -> i64 => f(o)\n",
    "fn listed(f: fn(atomic<list<i64>>) -> i64, o: atomic<list<i64>>) -> i64 => f(o)\n",
    "fn windowed(f: fn(rolling_window<i64, 3, 1>) -> i64, o: rolling_window<i64, 3, 1>) -> i64 => f(o)\n",
    "fn scalar(f: fn(atomic<i64>) -> i64, o: atomic<i64>) -> i64 => f(o)\n",
);

fn module(text: &str) -> Checked {
    check(&[("m.hgl", &format!("module m\n{DECLARATIONS}{text}"))])
}

/// FN-17a: "A value function given where `fn(...)` is expected is lifted
/// there (FN-6)", and GEN-5d has what lifting passes it: "an `atomic<S>`
/// as its S, a window as the list it reads as".
#[test]
fn a_value_function_fits_an_input_as_lifting_passes_it() {
    let checked = module(concat!(
        "fn direct(o: atomic<Order>) -> i64 => qty(o)\n",
        "fn named(o: atomic<Order>) -> i64 => ap(qty, o)\n",
        "fn opened(o: atomic<Order>) -> i64 => open_ap(qty, o)\n",
        "fn collection(o: atomic<list<i64>>) -> i64 => listed(first, o)\n",
        "fn instance(o: atomic<list<i64>>) -> i64 => listed(sized<i64>, o)\n",
        "fn window(o: rolling_window<i64, 3, 1>) -> i64 => windowed(first, o)\n",
        "fn chosen(o: atomic<Order>) -> i64 => ap(choose, o)\n",
        "fn generic(o: atomic<Order>) -> i64 => ap(open, o)\n",
        "fn explicit(o: atomic<Order>) -> i64 => ap(open<Order>, o)\n",
        "fn window_generic(o: rolling_window<i64, 3, 1>) -> i64 => windowed(open, o)\n",
        "fn control(o: atomic<i64>) -> i64 => scalar(whole, o)\n",
        "fn lambda(o: atomic<Order>) -> i64 => ap(fn(a) => qty(a), o)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// FN-17a lifts a value function and nothing else: a temporal function of
/// a structural `Order` is no function of an `atomic<Order>` (FN-17b,
/// TYPE-9), an operator that selects one is none either, and neither is a
/// value function of another type.
#[test]
fn only_a_value_function_of_the_payload_is_lifted() {
    for given in [
        "fn refused(o: atomic<Order>) -> i64 => ap(node, o)\n",
        "fn refused(o: atomic<Order>) -> i64 => ap(timed, o)\n",
        "fn refused(o: atomic<Order>) -> i64 => ap(timed<Order>, o)\n",
        "fn refused(o: atomic<Order>) -> i64 => ap(first, o)\n",
        "fn refused(o: atomic<Order>) -> i64 => ap(fn(a: Order) => a.qty, o)\n",
        "fn refused(o: rolling_window<i64, 3, 1>) -> i64 => windowed(qty, o)\n",
    ] {
        let checked = module(given);
        assert_eq!(checked.summary().len(), 1, "{given}{}", checked.report);
        assert!(
            checked.summary()[0].contains("type/type.mismatch"),
            "{given}{}",
            checked.report
        );
    }
}

/// GEN-16c: a requirement takes the type supplied whole. A window is no
/// list there, though a value function given for a function type reads it
/// as one.
#[test]
fn a_requirement_does_not_take_a_window_as_its_list() {
    let requirement = concat!(
        "operator measure<X>(x: X) -> i64\n",
        "impl const fn measure(x: list<i64>) -> i64 => 1\n",
        "fn need<T>(x: T) -> T requires measure(T) -> i64 => x\n",
    );
    let checked = module(&format!(
        "{requirement}fn refused(o: rolling_window<i64, 3, 1>) -> rolling_window<i64, 3, 1> => need(o)\n"
    ));
    assert_eq!(checked.summary().len(), 1, "{}", checked.report);
    assert!(
        checked.summary()[0].contains("requires.unmet"),
        "{}",
        checked.report
    );
    let checked = module(&format!(
        "{requirement}fn taken(o: list<i64>) -> list<i64> => need(o)\n"
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
}
