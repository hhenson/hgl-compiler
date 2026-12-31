//! A value function given where a function type of connections is
//! expected, lifted there (FN-17a, FN-17b, GEN-5d, #2382).

use crate::common;

use common::{Checked, body, check};
use hgl_analyser::hir::{ExprKind, walk_statements};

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
/// value function of another type. The type alone selects no candidate for a
/// bare operator (GEN-5), and a written argument selects the temporal one.
#[test]
fn only_a_value_function_of_the_payload_is_lifted() {
    let mismatch = "type/type.mismatch";
    for (given, code) in [
        (
            "fn refused(o: atomic<Order>) -> i64 => ap(node, o)\n",
            mismatch,
        ),
        (
            "fn refused(o: atomic<Order>) -> i64 => ap(timed, o)\n",
            "operator/operator.no_candidate",
        ),
        (
            "fn refused(o: atomic<Order>) -> i64 => ap(timed<Order>, o)\n",
            mismatch,
        ),
        (
            "fn refused(o: atomic<Order>) -> i64 => ap(first, o)\n",
            mismatch,
        ),
        (
            "fn refused(o: atomic<Order>) -> i64 => ap(fn(a: Order) => a.qty, o)\n",
            mismatch,
        ),
        (
            "fn refused(o: rolling_window<i64, 3, 1>) -> i64 => windowed(qty, o)\n",
            mismatch,
        ),
    ] {
        let checked = module(given);
        assert_eq!(checked.summary().len(), 1, "{given}{}", checked.report);
        assert!(
            checked.summary()[0].contains(code),
            "{given}{}",
            checked.report
        );
    }
}

/// The generic arguments of the function that `name` gives as an argument.
fn given_generics(checked: &Checked, name: &str) -> Vec<String> {
    let mut found = Vec::new();
    walk_statements(&body(checked, name).statements, &mut |value| {
        if let ExprKind::StaticCallable(callee) = &value.kind {
            found.extend(callee.generics().iter().map(ToString::to_string));
        }
    });
    found
}

/// FN-17a, FN-17d, GEN-5d: a generic value function and a generic candidate
/// given bare infer from the list held by a window or an atomic input
/// (#2480, #2455).
#[test]
fn a_bare_generic_function_infers_from_the_list_of_a_window() {
    let checked = module(concat!(
        "operator measured<X>(xs: X) -> i64\n",
        "impl const fn measured<T>(xs: list<T>) -> i64 => 1\n",
        "fn bare(w: rolling_window<i64, 3, 1>) -> i64 => windowed(sized, w)\n",
        "fn selected(w: rolling_window<i64, 3, 1>) -> i64 => windowed(measured, w)\n",
        "fn written(w: rolling_window<i64, 3, 1>) -> i64 => windowed(sized<i64>, w)\n",
        "fn held(xs: atomic<list<i64>>) -> i64 => listed(measured, xs)\n",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    for name in ["bare", "selected", "written", "held"] {
        assert_eq!(given_generics(&checked, name), ["i64"], "{name}");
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
    assert_eq!(checked.judged().len(), 1, "{}", checked.report);
    assert!(
        checked.judged()[0].contains("requires.unmet"),
        "{}",
        checked.report
    );
    let checked = module(&format!(
        "{requirement}fn taken(o: list<i64>) -> list<i64> => need(o)\n"
    ));
    assert!(checked.judged().is_empty(), "{}", checked.report);
}

/// FN-12, GEN-5d, TYPE-9, TYPE-11. A block keeps the physical connection
/// and a callback takes the same held value as a direct call.
#[test]
fn lifted_inputs_keep_their_shape_until_read() {
    let checked = module(
        r#"
struct Box<T> { item: T }
const fn unpack(x: Box<Order>) -> i64 => x.item.qty
fn boxed(x: Box<atomic<Order>>) -> i64 => unpack(x)
fn block(x: atomic<Order>) -> i64 => qty({ x })
fn branch(c: bool, x: atomic<Order>, y: atomic<Order>) -> i64 => qty(if c { x } else { y })
fn inferred(x: atomic<list<i64>>) -> i64 => sized(x)
fn callback(x: atomic<list<i64>>) -> i64 => listed(sized, x)
operator measure<T>(x: T) -> i64
impl const fn measure<T>(x: list<T>) -> i64 => 1
fn selected(x: atomic<list<i64>>) -> i64 => measure(x)
const fn read(xs: dict<str, list<i64>>) -> i64 => xs["a"][0]
fn apply(f: fn(dict<str, rolling_window<i64, 2>>) -> i64,
         xs: dict<str, rolling_window<i64, 2>>) -> i64 => f(xs)
fn nested(xs: dict<str, rolling_window<i64, 2>>) -> i64 => apply(read, xs)
"#,
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
}

/// TYPE-3, TYPE-9, GEN-5d. Temporal inputs and delta arguments keep their types.
#[test]
fn lifting_stops_at_temporal_parameters_and_delta_arguments() {
    for source in [
        "fn take(x: dict<str, Order>) -> i64 => 1
fn refused(x: dict<str, atomic<Order>>) -> i64 => take(x)",
        "struct Change<T> { change: delta<T> }
const fn take(x: Change<Order>) -> i64 => 1
fn refused(x: Change<atomic<Order>>) -> i64 => take(x)",
    ] {
        let checked = module(source);
        assert_eq!(checked.judged().len(), 1, "{}", checked.report);
        assert!(
            checked.judged()[0].contains("type.mismatch"),
            "{}",
            checked.report
        );
    }
}
