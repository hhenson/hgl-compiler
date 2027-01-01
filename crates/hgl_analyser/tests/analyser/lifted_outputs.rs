//! A value function given what an operator's call gives, a window or an
//! `atomic`, as lifting passes it (GEN-5c condition 6, GEN-11a condition 2,
//! FN-12, #4071).

use crate::common;

use common::{Checked, call_generics, check, selected, selected_in_instances, types_in_instances};

/// The operators and functions called below. Each caller is checked on its
/// own, so that a rejection hides nothing of another.
const DECLARATIONS: &str = r#"
struct Order { qty: i64 }
struct Trade { qty: i64 }
impl fn add_(lhs: Order, rhs: Order) -> rolling_window<f64, 3> { when {} }
impl fn add_(lhs: Trade, rhs: Order) -> rolling_window<f64, 3> { when {} }
impl fn neg_(value: Order) -> rolling_window<f64, 3> { when {} }
operator filled<T, O>(value: T) -> O
impl fn filled(value: i64) -> Order { when {} }
impl fn filled(value: f64) -> Trade { when {} }
operator either<T, U, O>(first: T, second: U, third: O) -> O requires O in {T, U}
impl fn either<T, U, O>(first: T, second: U, third: O) -> O => third
fn chosen<T, U, O>(first: T, second: U, third: O) -> O requires O in {T, U} { when {} }
operator recent<V>(value: V) -> rolling_window<V, 3>
impl fn recent<V>(value: V) -> rolling_window<V, 3> { when { return value } }
operator made<T, V, O>(value: V) -> O requires O in {T, result<T, error>}
impl fn made(value: f64) -> rolling_window<f64, 3> { when { return value } }
operator kept<T, V, O>(value: V) -> O requires O in {T, result<T, error>}
impl fn kept<V>(value: V) -> V => value
operator same<T>(value: T) -> T
impl fn same<T>(value: T) -> T => value
operator echo<T, O>(value: T) -> O requires O in {T, i64}
impl fn echo<T>(value: T) -> T => value
operator whole(value: Order) -> atomic<Order>
impl fn whole(value: Order) -> atomic<Order> { when {} }
operator hold<T, V>(value: V) -> T
impl fn hold(value: i64) -> atomic<list<i64>> { when {} }
operator pick<T>(value: T) -> i64
impl const fn pick(value: list<f64>) -> i64 => 1
impl fn pick(value: rolling_window<f64, 3>) -> i64 { when { return 2 } }
fn free<T, O>(value: T) -> O requires O in {T, i64} { when {} }
fn shown<T, O>(value: T) -> O requires O in {T, list<f64>} { when {} }
fn paired<T, O>(value: T, other: O) -> O requires O in {T, result<T, error>} { when {} }
fn undecided<T, O>(value: T) -> O requires O in {T, result<T, error>} { when {} }
operator success<T>(value: T) -> result<T, error>
impl const fn success(value: i64) -> i64 => value
operator spun<const M: i64, const N: i64 = M>(f: fn(list<f64, M>) -> f64, x: f64)
    -> rolling_window<f64, N>
impl fn spun(f: fn(list<f64, 3>) -> f64, x: f64) -> rolling_window<f64, 3> { when {} }
fn node(prices: list<f64>) -> f64 { when {} }
const fn settled(outcome: result<i64, error>) -> bool => is_ok(outcome)
const fn total(prices: list<f64>) -> f64 => prices[0]
const fn size(prices: list<f64>?) -> i64 => if prices == null { 0 } else { len(prices) }
const fn batches(xs: list<list<f64>>) -> i64 => len(xs)
const fn entries(book: dict<str, list<f64>>) -> i64 => len(book)
const fn words(names: list<str>) -> i64 => len(names)
const fn sum_of(values: list<i64>) -> i64 => len(values)
const fn quantity(order: Order) -> i64 => order.qty
const fn counted(value: i64) -> i64 => value
const fn held<T>(values: list<T>) -> i64 => len(values)
"#;

fn module(text: &str) -> Checked {
    check(&[("m.hgl", &format!("module m{DECLARATIONS}{text}\n"))])
}

/// GEN-5c, condition 6: "what the place expects is asked ... of the value
/// that lifting passes (FN-12): of an `atomic<S>` as its S and of a window as
/// its `list<V>`, each at any depth". "What the call writes is asked of the
/// connection itself."
#[test]
fn a_value_function_takes_the_value_of_an_operators_connection() {
    for caller in [
        "fn declared(price: f64) -> f64 => total(recent(price))",
        "fn grouped(price: f64) -> f64 => total((recent(price)))",
        "fn block(price: f64) -> f64 => total({ recent(price) })",
        "fn branch(c: bool, a: f64, b: f64) -> f64 => total(if c { recent(a) } else { recent(b) })",
        "fn payload(order: Order) -> i64 => quantity(whole(order))",
        "fn written(price: f64) -> f64 => total(made<rolling_window<f64, 3>>(price))",
        "fn stated(w: rolling_window<f64, 3>) -> f64 => total(same<rolling_window<f64, 3>>(w))",
        "fn echoed(w: rolling_window<f64, 3>) -> f64 => total(echo<rolling_window<f64, 3>>(w))",
        "fn nullable(w: rolling_window<f64, 3>) -> i64 => size(same(w))",
        "fn symbol(a: Order, b: Order) -> i64 => size(a + b)",
        "fn negated(a: Order) -> i64 => size(-a)",
        "fn completed(x: i64) -> bool => settled(success<i64>(x))",
        "fn reflected(x: f64) -> f64 => total(spun(fn(xs) => xs[0], x))",
        "fn inside(book: dict<str, atomic<list<f64>>>) -> i64 =>\n    \
         entries(kept<dict<str, atomic<list<f64>>>>(book))",
    ] {
        let checked = module(caller);
        assert!(checked.summary().is_empty(), "{caller}\n{}", checked.report);
    }
}

/// GEN-5c.6, GEN-11a.2, FN-12: the place reaches calls in literal entries
/// and the inputs of a value candidate. GEN-2 still permits widening.
#[test]
fn lifted_places_reach_nested_calls() {
    let declarations = r#"
fn samples(price: f64) -> rolling_window<f64, 3> { when { return price } }
const fn pair(xs: tuple<list<f64>, Order>) -> i64 => xs[1].qty
operator first_price(prices: list<f64>) -> f64
impl const fn first_price(prices: list<f64>) -> f64 => prices[0]
operator book_size(book: dict<str, list<f64>>) -> i64
impl const fn book_size(book: dict<str, list<f64>>) -> i64 => len(book)
operator latest<T, O>(x: i64) -> O requires O in {T, Trade}
impl fn latest(x: i64) -> atomic<Order> { when { return Order(qty: x) } }
impl fn latest(x: i64) -> Trade { when { return Trade(qty: x) } }
const fn same_orders<T>(a: T, b: T) -> i64 => 1
"#;
    for caller in [
        r#"fn book(p: f64) -> i64 => entries({"a": recent(p)})"#,
        r#"fn plain(p: f64) -> i64 => entries({"a": samples(p)})"#,
        "fn batch(p: f64) -> i64 => batches([recent(p)])",
        // EXPR-17: a pass wires the same connection as a written entry.
        "fn repeated(p: f64) -> i64 => batches([for i in 0..<2: recent(p)])",
        "fn fields(p: f64, o: Order) -> i64 => batches([for name in o: recent(p)])",
        "fn both(p: f64, o: Order) -> i64 => pair((recent(p), whole(o)))",
        r#"fn nested(p: f64) -> i64 => book_size({"a": recent(p)})"#,
        "fn direct(p: f64) -> f64 => first_price(recent(p))",
        "fn written(p: f64) -> f64 => first_price(made<rolling_window<f64, 3>>(p))",
        "fn inferred(x: i64) -> i64 => same_orders(Order(qty: 1), latest<atomic<Order>>(x))",
    ] {
        let checked = module(&format!("{declarations}{caller}"));
        assert!(checked.summary().is_empty(), "{caller}\n{}", checked.report);
    }
}

/// TYPE-3, EXPR-9, FN-12: each atomic widens to the expected parent
/// before the list or dictionary is lifted, in either order.
#[test]
fn atomic_entries_widen_to_the_expected_parent() {
    let declarations = r#"
abstract struct Shape { area: f64 }
struct Round : Shape { radius: f64 }
struct Square : Shape { side: f64 }
const fn count_shapes(xs: list<Shape>) -> i64 => len(xs)
const fn count_named(xs: dict<str, Shape>) -> i64 => len(xs)
"#;
    for argument in [
        "count_shapes([r, s])",
        "count_shapes([s, r])",
        r#"count_named({"a": r, "b": s})"#,
        r#"count_named({"a": s, "b": r})"#,
    ] {
        for other in ["Shape", "Square"] {
            let checked = module(&format!(
                "{declarations}fn mixed(r: atomic<Round>, s: atomic<{other}>) -> i64 => {argument}"
            ));
            assert!(
                checked.summary().is_empty(),
                "{argument} ({other})\n{}",
                checked.report
            );
        }
    }
}

/// EXPR-9, EXPR-17, GEN-5c.6: one child type must serve every entry
/// before FN-12 reads the windows as lists.
#[test]
fn structural_entries_require_compatible_windows() {
    for argument in [
        r#"entries({"a": recent(p), "b": w})"#,
        r#"entries({"a": w, "b": recent(p)})"#,
        "batches([recent(p), w])",
        "batches([w, recent(p)])",
        "batches([for i in 0..<2: if i == 0 { recent(p) } else { w }])",
    ] {
        let checked = module(&format!(
            "fn mixed(p: f64, w: rolling_window<f64, 5>) -> i64 => {argument}"
        ));
        assert!(
            checked
                .judged()
                .iter()
                .any(|report| report.contains("type/type.mismatch")),
            "{argument}\n{}",
            checked.report
        );
    }
}

/// EXPR-9, EXPR-33, FN-12: make_dict_ takes each window as a list.
/// A constant key instead wires the window itself into the dictionary.
#[test]
fn a_connected_key_lifts_the_dictionary() {
    use hgl_analyser::Type;
    use hgl_analyser::hir::{ExprKind, Node, walk_statement_nodes};

    for (key, connected) in [(r#""a""#, false), ("name", true)] {
        let checked = module(&format!(
            "fn book(name: str, p: f64) -> i64 => entries({{{key}: recent(p)}})"
        ));
        assert!(checked.summary().is_empty(), "{}", checked.report);
        let mut found = false;
        let body = common::body(&checked, "book");
        walk_statement_nodes(&body.statements, &mut |node| {
            if let Node::Expression(expr) = node
                && let ExprKind::Pairs(entries) = &expr.kind
                && let Type::Dict { value, .. } = &expr.ty
            {
                found = true;
                assert!(matches!(entries[0].1.ty, Type::RollingWindow { .. }));
                if connected {
                    assert!(matches!(**value, Type::List { .. }));
                } else {
                    assert_eq!(**value, entries[0].1.ty);
                }
            }
        });
        assert!(found, "{key}");
    }
    let mixed = module(
        r#"fn book(name: str, p: f64, w: rolling_window<f64, 5>) -> i64 =>
    entries({name: recent(p), "b": w})"#,
    );
    assert!(mixed.summary().is_empty(), "{}", mixed.report);
}

/// GEN-5c.6: nesting neither changes a bound result nor lifts a temporal input.
#[test]
fn nested_calls_still_obey_their_places() {
    for caller in [
        r#"fn bound(w: rolling_window<f64, 3>) -> i64 => entries({"a": same(w)})"#,
        r#"fn wrong(p: str) -> i64 => entries({"a": recent(p)})"#,
        r#"fn consume(book: dict<str, list<f64>>) -> i64 { when {} }
fn temporal(p: f64) -> i64 => consume({"a": recent(p)})"#,
    ] {
        let checked = module(caller);
        assert!(
            checked
                .judged()
                .iter()
                .any(|report| report.contains("operator/operator.no_candidate")),
            "{caller}\n{}",
            checked.report
        );
    }
}

/// GEN-5c and GEN-19b: both spellings bind the bare result parameter
/// to the list the place expects. An explicit window result can be lifted.
#[test]
fn a_member_call_binds_its_result_parameter_before_lifting() {
    let declarations = r#"
enum Side { buy, sell }
impl fn getattr_(value: Side, const name: str) -> rolling_window<f64, 3> { when {} }
"#;
    for caller in [
        "fn direct(side: Side) -> f64 => total(side.prices)",
        "fn direct(side: Side) -> f64 => total(getattr_(side, \"prices\"))",
    ] {
        let checked = module(&format!("{declarations}{caller}"));
        let judged = checked.judged();
        assert_eq!(judged.len(), 1, "{caller}\n{}", checked.report);
        assert!(
            judged[0].contains("operator/operator.no_candidate"),
            "{caller}\n{}",
            checked.report
        );
    }
    let explicit = module(&format!(
        "{declarations}fn explicit(side: Side) -> f64 =>
    total(getattr_<Side, rolling_window<f64, 3>>(side, \"prices\"))"
    ));
    assert!(explicit.summary().is_empty(), "{}", explicit.report);
}

/// GEN-5c, condition 6: "A type parameter that the place binds ... is the
/// type so bound, and a candidate that gives an `atomic` or a window for it
/// does not meet the request." Nor does a place that lifting does not serve
/// take the list a window holds.
#[test]
fn a_place_that_binds_or_is_not_lifted_takes_no_connection_for_its_value() {
    for caller in [
        "fn unsaid(w: rolling_window<f64, 3>) -> f64 => total(same(w))",
        "fn bound(x: i64) -> i64 => sum_of(hold(x))",
        "fn symbol(a: Order, b: Order) -> f64 => total(a + b)",
        "fn temporal(price: f64) -> f64 => node(recent(price))",
        "fn returned(price: f64) -> list<f64> => recent(price)",
        "fn local(price: f64) -> f64 => total({\n    let xs: list<f64> = recent(price)\n    xs\n})",
        "fn element(price: f64) -> i64 => words(recent(price))",
        "fn stated(w: rolling_window<f64, 3>) -> i64 => words(same<rolling_window<f64, 3>>(w))",
        "fn size_written(price: f64) -> f64 => total(made<rolling_window<f64, 5>>(price))",
        "fn completed(x: i64) -> i64 => words(success<i64>(x))",
    ] {
        let checked = module(caller);
        let judged = checked.judged();
        assert_eq!(judged.len(), 1, "{caller}\n{}", checked.report);
        assert!(
            judged[0].contains("operator/operator.no_candidate"),
            "{caller}\n{}",
            checked.report
        );
    }
}

/// GEN-2, GEN-5c, GEN-8, FN-17: the callback fixes M at three, so N
/// defaults to three even though `total` accepts a window of either size.
fn check_window_size(caller: &str, lead: &str) {
    let given = |size: i64| {
        module(&format!(
            "{lead}
operator skewed<const M: i64, const N: i64 = M>(f: fn(list<f64, M>) -> f64, x: f64)
    -> rolling_window<f64, N>
impl fn skewed(f: fn(list<f64, 3>) -> f64, x: f64) -> rolling_window<f64, {size}> {{ when {{}} }}
{caller}"
        ))
    };
    let asked = given(3);
    assert!(asked.summary().is_empty(), "{caller}\n{}", asked.report);
    let other = given(5);
    let judged = other.judged();
    assert_eq!(judged.len(), 1, "{caller}\n{}", other.report);
    assert!(
        judged[0].contains("operator/operator.no_candidate"),
        "{caller}\n{}",
        other.report
    );
}

/// GEN-8, FN-17: the outer candidate's template selects one of the two
/// candidates for `lead` and settles the window size.
#[test]
fn a_size_that_a_callback_settles_is_asked_of_the_window() {
    check_window_size(
        "fn reflected(x: f64) -> f64 => total(skewed(lead, x))",
        "operator lead<T>(xs: T) -> f64
impl const fn lead(xs: list<f64, 3>) -> f64 => xs[0]
impl const fn lead(xs: list<f64, 4>) -> f64 => xs[1]",
    );
}

/// GEN-2, GEN-8, FN-17: the candidate completes the lambda's M before
/// the result takes N = M, with or without a lifted place (GEN-5c).
#[test]
fn a_lambda_settles_the_window_size_before_lifting() {
    for caller in [
        "fn direct(x: f64) -> f64 => total(skewed(fn(xs) => xs[0], x))",
        "fn local(x: f64) -> f64 {
    let window = skewed(fn(xs) => xs[0], x)
    return total(window)
}",
    ] {
        check_window_size(caller, "");
    }
}

/// GEN-11a, condition 2: a place whose type the `requires` lists binds O,
/// though the call writes a listed type that lifting passes as it.
#[test]
fn a_listed_place_binds_the_result() {
    let checked = module(concat!(
        "fn scalar(a: atomic<i64>) -> i64 => counted(free<atomic<i64>>(a))\n",
        "fn window(w: rolling_window<f64, 3>) -> f64 => total(shown<rolling_window<f64, 3>>(w))",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    for (caller, callee, place) in [("scalar", "free", "i64"), ("window", "shown", "list<f64>")] {
        let bound = call_generics(&checked, caller, callee);
        assert_eq!(bound.len(), 1, "{caller}\n{}", checked.report);
        assert_eq!(bound[0][1], place, "{caller}\n{}", checked.report);
    }
}

/// GEN-11a, conditions 2 and 4: a place whose type is not listed binds
/// nothing of a function's result either. The arguments then decide it, and a
/// call that nothing resolves rejects.
#[test]
fn an_unlisted_place_leaves_a_functions_result_to_its_arguments() {
    let checked = module(
        "fn decided(w: rolling_window<f64, 3>) -> f64 => total(paired<rolling_window<f64, 3>>(w, w))",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let found = call_generics(&checked, "decided", "paired");
    assert_eq!(found.len(), 1, "{}", checked.report);
    assert_eq!(found[0][0], found[0][1], "{}", checked.report);

    let checked = module(
        "fn open(w: rolling_window<f64, 3>) -> f64 => total(undecided<rolling_window<f64, 3>>(w))",
    );
    let judged = checked.judged();
    assert_eq!(judged.len(), 1, "{}", checked.report);
    assert!(
        judged[0].contains("type/generic.unresolved"),
        "{}",
        checked.report
    );
}

/// GEN-11a, condition 2: a type that the `requires` lists can be one that
/// only an argument says. The place binds where that is its type, and nothing
/// where it is another.
#[test]
fn a_listed_type_that_an_argument_says_is_known_before_the_place_binds() {
    for callee in ["either", "chosen"] {
        let checked = module(&format!(
            "fn unlisted(w: rolling_window<f64, 3>, flag: bool) -> f64 =>
    total({callee}<rolling_window<f64, 3>>(w, flag, w))
fn listed(w: rolling_window<f64, 3>, xs: list<f64>) -> f64 =>
    total({callee}<rolling_window<f64, 3>>(w, xs, xs))"
        ));
        assert!(checked.summary().is_empty(), "{callee}\n{}", checked.report);
        let unlisted = call_generics(&checked, "unlisted", callee);
        assert_eq!(unlisted.len(), 1, "{callee}\n{}", checked.report);
        assert_eq!(unlisted[0][2], unlisted[0][0], "{}", checked.report);
        let listed = call_generics(&checked, "listed", callee);
        assert_eq!(listed.len(), 1, "{callee}\n{}", checked.report);
        assert_eq!(listed[0][2], "list<f64>", "{}", checked.report);
    }
    // The listed place binds O before the last argument, which is a window.
    let checked = module(
        "fn bound(w: rolling_window<f64, 3>, xs: list<f64>) -> f64 =>
    total(chosen<rolling_window<f64, 3>>(w, xs, w))",
    );
    let judged = checked.judged();
    assert_eq!(judged.len(), 1, "{}", checked.report);
    assert!(
        judged[0].contains("type/type.mismatch"),
        "{}",
        checked.report
    );
}

/// GEN-7: a symbol whose operand each instance types keeps what takes its
/// result until then.
#[test]
fn a_symbol_an_instance_selects_keeps_its_lifted_place() {
    let checked = module(
        "fn summed<T>(x: T, b: Order) -> i64 requires T in {i64, f64} => size(filled(x) + b)
fn orders(x: i64, b: Order) -> i64 => summed(x, b)
fn trades(x: f64, b: Order) -> i64 => summed(x, b)",
    );
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let chosen = selected_in_instances(&checked, "summed");
    let sums = chosen.iter().filter(|one| one.contains("add_")).count();
    assert_eq!(sums, 2, "{chosen:?}\n{}", checked.report);
}

/// GEN-5, FN-4: the outer operator still takes the connection. Its temporal
/// candidate of the window is the direct one.
#[test]
fn an_outer_operator_keeps_its_temporal_candidate() {
    let checked = module("fn outer(price: f64) -> i64 => pick(recent(price))");
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let chosen = selected(&checked, "outer");
    assert!(
        chosen
            .iter()
            .any(|one| one.starts_with("pick(rolling_window<")),
        "{chosen:?}\n{}",
        checked.report
    );
}

/// GEN-7: each instance of a generic graph asks its own candidate the same.
#[test]
fn an_instance_takes_the_value_of_its_candidates_connection() {
    let checked = module(concat!(
        "fn generic<T>(price: T) -> i64 => held<T>(recent(price))\n",
        "fn made_of(price: f64) -> i64 => generic(price)",
    ));
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let chosen = selected_in_instances(&checked, "generic");
    assert!(
        chosen.iter().any(|one| one.contains("recent")),
        "{chosen:?}\n{}",
        checked.report
    );
}

/// EXPR-33, FN-12: an entry of a set or a dictionary that is a call is given
/// as lifting passes it, with a place for the literal and with none. A key
/// written later makes the dictionary a call too.
#[test]
fn a_connected_literal_takes_what_lifting_passes() {
    let mut rejected = Vec::new();
    for caller in [
        "fn members(p: atomic<Order>) -> set<Order> => {p,}",
        "fn mixed(p: atomic<Order>, q: Order) -> set<Order> { let s = {p, q}\n    return s }",
        "fn by_order(p: atomic<Order>, v: f64) -> dict<Order, f64> => {p: v}",
        "fn by_name(k: str, p: atomic<Order>) -> dict<str, Order> { let d = {k: p}\n    return d }",
        "fn window(k: str, w: rolling_window<i64, 2>) -> dict<str, list<i64>> => {k: w}",
        "fn called(k: str, p: f64) -> dict<str, list<f64>> => {k: recent(p)}",
        "fn later(k: str, w: rolling_window<i64, 2>) -> dict<str, list<i64>> => {\"a\": w, k: [1]}",
        "fn sizes(a: rolling_window<i64, 2>, b: rolling_window<i64, 3>) -> set<list<i64>> {\n    let s = {a, b}\n    return s\n}",
        "fn generic<T>(p: atomic<T>, q: atomic<T>) -> set<T> => {p, q}\nfn use_it(p: atomic<Order>) -> set<Order> => generic(p, p)",
    ] {
        let checked = module(caller);
        if !checked.summary().is_empty() {
            rejected.push(format!("{caller}\n{}", checked.report));
        }
    }
    assert!(rejected.is_empty(), "{}", rejected.join("\n"));
    // EXPR-9: with constant keys each value is wired as the connection it is.
    let wired = module("fn wired(p: atomic<Order>) -> dict<str, Order> => {\"a\": p}");
    assert!(
        wired
            .judged()
            .iter()
            .any(|report| report.contains("type/type.mismatch")),
        "{}",
        wired.report
    );
}

/// TYPE-1, FN-12: the `f64` of an `atomic` or a window is in the key that
/// lifting passes.
#[test]
fn a_lifted_key_holds_its_float() {
    for literal in ["{q,}", "{w,}", "{q: 1}", "{w: 1}"] {
        let checked = module(&format!(
            "struct Quote {{ bid: f64 }}\nfn unstable(q: atomic<Quote>, w: rolling_window<f64, 2>) -> i64 {{\n    let taken = {literal}\n    return 1\n}}"
        ));
        let judged = checked.judged();
        assert!(
            judged.len() == 1 && judged[0].contains("type/key.unstable"),
            "{literal}\n{}",
            checked.report
        );
    }
}

/// A program's candidates of both identities, and an operator that gives a
/// connection for one type and a value for another.
const CANDIDATES: &str = r#"module m
impl const fn make_set_(members: ...i64) -> set<i64> => {7,}
impl const fn make_dict_(entries: ...tuple<i64, i64>) -> dict<i64, i64> => {1: 2}
operator chosen<T>(x: T) -> i64
impl fn chosen(const x: i64) -> i64 { yield 0s: x }
impl const fn chosen(x: str) -> i64 => 3
"#;

/// EXPR-33, EXPR-9, GEN-5: a pair is the tuple of its columns' types, so
/// core's candidate takes a widened one beside a program's. So it does of a
/// connection that lifting reads, at a `V?` of its V (FN-12).
#[test]
fn a_widened_pair_selects_cores_candidate() {
    let mut rejected = Vec::new();
    for caller in [
        "fn widened(name: str, bid: f64) -> dict<str, f64?> => {name: bid}",
        "fn with_null(name: str, other: str) -> dict<str, i64?> => {name: 1, other: null}",
        "fn inferred(name: str, other: str, x: i64) -> i64 {\n    let d = {name: x, other: null}\n    return x\n}",
        "abstract struct Base { x: i64 }\nstruct Child: Base { y: i64 }\nfn parent(name: str, c: atomic<Child>) -> dict<str, Base> => {name: c}",
        "fn window(name: str, w: rolling_window<i64, 2>) -> dict<str, list<i64>?> => {name: w}",
        "struct Order { qty: i64 }\nfn whole(name: str, p: atomic<Order>) -> dict<str, Order?> => {name: p}",
    ] {
        let checked = check(&[("m.hgl", &format!("{CANDIDATES}{caller}\n"))]);
        if !checked.summary().is_empty() {
            rejected.push(format!("{caller}\n{}", checked.report));
        }
    }
    assert!(rejected.is_empty(), "{}", rejected.join("\n"));
}

/// EXPR-9, FN-12, GEN-5: a window fits the `list<i64>?` of a program's pair, and
/// an `atomic<Order>` its `Order?`. Core's candidate leaves the literal. Only the
/// selection is checked: hgraph has no temporal value of such a dictionary.
#[test]
fn a_lifted_value_fits_the_nullable_column_of_a_programs_pair() {
    const NULLABLE: &str = "struct Order { qty: i64 }\nimpl const fn make_dict_(entries: ...tuple<bool, list<i64>?>) -> dict<bool, list<i64>?> => {true: null}\nimpl const fn make_dict_(entries: ...tuple<bool, Order?>) -> dict<bool, Order?> => {true: null}";
    for (caller, pair) in [
        (
            "fn caller(k: bool, w: rolling_window<i64, 2>) -> dict<bool, list<i64>?> => {k: w}",
            Some("tuple<bool, list<i64>?>"),
        ),
        (
            "fn caller(k: bool, p: atomic<Order>) -> dict<bool, Order?> => {k: p}",
            Some("tuple<bool, Order?>"),
        ),
        (
            "fn caller(k: str, w: rolling_window<i64, 2>) -> dict<str, list<i64>?> => {k: w}",
            None,
        ),
    ] {
        let checked = check(&[("m.hgl", &format!("{CANDIDATES}{NULLABLE}\n{caller}\n"))]);
        assert!(checked.summary().is_empty(), "{caller}\n{}", checked.report);
        let chosen = selected(&checked, "caller");
        let made: Vec<_> = (chosen.iter())
            .filter(|one| one.contains("make_dict_"))
            .collect();
        assert_eq!(
            made.len(),
            usize::from(pair.is_some()),
            "{caller}: {chosen:?}"
        );
        if let Some(pair) = pair {
            assert!(made[0].contains(pair), "{caller}: {chosen:?}");
        }
    }
}

/// EXPR-33, GEN-7: the keys alone say whether a dictionary is a call. A
/// connection beside an ordinary key is wired as its value.
#[test]
fn an_instance_asks_only_the_keys_of_its_dictionary() {
    for (given, calls) in [("5", 1), ("\"a\"", 0)] {
        let checked = check(&[(
            "m.hgl",
            &format!(
                "{CANDIDATES}fn late<T>(const x: T, v: i64) -> dict<i64, i64> requires chosen(T) -> i64 => {{chosen(x): v}}\nfn caller(v: i64) -> dict<i64, i64> => late({given}, v)\n"
            ),
        )]);
        assert!(checked.summary().is_empty(), "{given}\n{}", checked.report);
        let chosen = selected_in_instances(&checked, "late");
        let count = (chosen.iter())
            .filter(|one| one.contains("make_dict_"))
            .count();
        assert_eq!(count, calls, "{given}: {chosen:?}");
    }
}

/// GEN-7, FN-12: a value that only a call takes waits for its key. Where no
/// place asks for the list, either outcome has a type of its own.
#[test]
fn a_lifted_value_waits_for_its_key() {
    const PLACED: &str = "fn late<T>(const x: T, w: rolling_window<i64, 2>) -> dict<i64, list<i64>> requires chosen(T) -> i64 => {chosen(x): w}\nfn caller(w: rolling_window<i64, 2>) -> dict<i64, list<i64>> =>";
    const INFERRED: &str = "fn late<T>(const x: T, w: rolling_window<i64, 2>) -> i64 requires chosen(T) -> i64 {\n    let d = {chosen(x): w}\n    return len(d)\n}\nfn caller(w: rolling_window<i64, 2>) -> i64 =>";
    const NESTED: &str = "const fn counted(book: dict<i64, list<i64>>) -> i64 => len(book)\nfn late<T>(const x: T, w: rolling_window<i64, 2>) -> i64 requires chosen(T) -> i64 => counted({chosen(x): w})\nfn caller(w: rolling_window<i64, 2>) -> i64 =>";
    let mut wrong = Vec::new();
    for (text, given, fits) in [
        (PLACED, "5", true),
        // EXPR-9: with an ordinary key the window is wired as it is.
        (PLACED, "\"a\"", false),
        (INFERRED, "5", true),
        (INFERRED, "\"a\"", true),
        (NESTED, "5", true),
        (NESTED, "\"a\"", true),
    ] {
        let source = format!("{CANDIDATES}{text} late({given}, w)\n");
        let checked = check(&[("m.hgl", &source)]);
        let judged = checked.judged();
        let expected = if fits {
            judged.is_empty()
        } else {
            judged.len() == 1 && judged[0].contains("type/type.mismatch")
        };
        if !expected {
            wrong.push(format!("{text} late({given}, w)\n{}", checked.report));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// EXPR-33, GEN-7, FN-12: the column that a waiting value gives stays open
/// until the instance knows the keys, with core's candidate alone too.
#[test]
fn an_inferred_column_waits_for_its_key() {
    const CORE: &str = "module m\noperator chosen<T>(x: T) -> i64\nimpl fn chosen(const x: i64) -> i64 { yield 0s: x }\nimpl const fn chosen(x: str) -> i64 => 3\n";
    const RECENT: &str =
        "fn recent<V>(value: V) -> rolling_window<V, 2> { when { return value } }\n";
    for candidates in [CORE, CANDIDATES] {
        for value in ["w", "recent(v)"] {
            for (given, column) in [("5", "list<i64>"), ("\"a\"", "rolling_window<i64, 2>")] {
                let source = format!(
                    "{candidates}{RECENT}fn late<T>(const x: T, w: rolling_window<i64, 2>, v: i64) -> i64 requires chosen(T) -> i64 {{\n    let d = {{chosen(x): {value}}}\n    return len(d)\n}}\nfn caller(w: rolling_window<i64, 2>, v: i64) -> i64 => late({given}, w, v)\n"
                );
                let checked = check(&[("m.hgl", &source)]);
                assert!(checked.summary().is_empty(), "{source}\n{}", checked.report);
                let made = types_in_instances(&checked, "late");
                assert_eq!(made.len(), 1, "{source}\n{made:?}");
                let dictionary = format!("dict<i64, {column}>");
                let local = format!("d: {dictionary}");
                assert!(
                    made[0].contains(&local) && made[0].last() == Some(&dictionary),
                    "{source}\n{made:?}"
                );
            }
        }
    }
}

/// EXPR-33, EXPR-9, GEN-7: two windows each give their list where the key is a
/// connection. Only with ordinary keys do they have to be of one type, and
/// the instance says which it is. Its place gives the column of the call.
#[test]
fn wired_values_are_compared_once_the_keys_settle() {
    const SIZES: &str = "const fn counted(book: dict<i64, list<i64>>) -> i64 => len(book)\nfn late<T>(const x: T, a: rolling_window<i64, 2>, b: rolling_window<i64, 3>) -> i64 requires chosen(T) -> i64 => counted({chosen(x): a, 9: b})\nfn caller(a: rolling_window<i64, 2>, b: rolling_window<i64, 3>) -> i64 => late(GIVEN, a, b)";
    const PARENT: &str = "abstract struct Base { x: i64 }\nstruct Child: Base { y: i64 }\nconst fn counted(book: dict<i64, Base>) -> i64 => len(book)\nfn late<T>(const x: T, a: atomic<Child>) -> i64 requires chosen(T) -> i64 => counted({chosen(x): a})\nfn caller(a: atomic<Child>) -> i64 => late(GIVEN, a)";
    const NULLABLE: &str = "const fn counted(book: dict<i64, list<i64>?>) -> i64 => len(book)\nfn late<T>(const x: T, a: rolling_window<i64, 2>) -> i64 requires chosen(T) -> i64 => counted({chosen(x): a})\nfn caller(a: rolling_window<i64, 2>) -> i64 => late(GIVEN, a)";
    for (text, given, column) in [
        (SIZES, "5", Some("list<i64>")),
        (SIZES, "\"a\"", None),
        (PARENT, "5", Some("Base")),
        (PARENT, "\"a\"", Some("atomic<Base>")),
        (NULLABLE, "5", Some("list<i64>?")),
    ] {
        let source = format!("{CANDIDATES}{}\n", text.replace("GIVEN", given));
        let checked = check(&[("m.hgl", &source)]);
        let Some(column) = column else {
            let judged = checked.judged();
            assert!(
                judged.len() == 1 && judged[0].contains("type/type.mismatch"),
                "{source}\n{}",
                checked.report
            );
            continue;
        };
        assert!(checked.summary().is_empty(), "{source}\n{}", checked.report);
        let made = types_in_instances(&checked, "late");
        let dictionary = format!("dict<i64, {column}>");
        assert!(
            made.len() == 1 && made[0].last() == Some(&dictionary),
            "{source}\n{made:?}"
        );
    }
}

/// EXPR-9, GEN-7, FN-12: brackets that a parameter reads as a dictionary wait
/// for their keys as braces do. They have their own warning until #4064.
#[test]
fn a_bracketed_dictionary_waits_for_its_keys() {
    for (given, column) in [("5", "list<i64>"), ("\"a\"", "rolling_window<i64, 2>")] {
        let source = format!(
            "{CANDIDATES}const fn counted(book: dict<i64, list<i64>>) -> i64 => len(book)\nfn late<T>(const x: T, w: rolling_window<i64, 2>) -> i64 requires chosen(T) -> i64 => counted([chosen(x): w])\nfn caller(w: rolling_window<i64, 2>) -> i64 => late({given}, w)\n"
        );
        let checked = check(&[("m.hgl", &source)]);
        let judged = checked.judged();
        assert!(
            judged.len() == 1 && judged[0].contains("warning/sequence.braces_expected"),
            "{source}\n{}",
            checked.report
        );
        let made = types_in_instances(&checked, "late");
        let dictionary = format!("dict<i64, {column}>");
        assert!(
            made.len() == 1 && made[0].last() == Some(&dictionary),
            "{source}\n{made:?}"
        );
    }
}

/// EXPR-33, GEN-7: an instance says whether an entry is a connection, and
/// which candidate its types select. Core's leaves the literal.
#[test]
fn an_instance_selects_the_candidate_of_its_literal() {
    let checked = check(&[(
        "m.hgl",
        &format!(
            "{CANDIDATES}{}",
            concat!(
                "fn source<T>(const x: T) -> set<i64> requires chosen(T) -> i64 => {chosen(x), 2}\n",
                "fn keyed<K, V>(key: K, const held: V) -> dict<K, V> => {key: held}\n",
                "fn connected() -> set<i64> => source(5)\n",
                "fn numbers(key: i64) -> dict<i64, i64> => keyed(key, 4)\n",
                "fn texts(key: str) -> dict<str, i64> => keyed(key, 4)\n",
            )
        ),
    )]);
    assert!(checked.summary().is_empty(), "{}", checked.report);
    let of = |function: &str, name: &str| {
        let chosen = selected_in_instances(&checked, function);
        let count = chosen.iter().filter(|one| one.contains(name)).count();
        (count, chosen)
    };
    let (sets, chosen) = of("source", "make_set_");
    assert_eq!(sets, 1, "{chosen:?}");
    // Two instances: a program's candidate for `i64`, and core's for `str`.
    let (dictionaries, chosen) = of("keyed", "make_dict_");
    assert_eq!(dictionaries, 1, "{chosen:?}");

    let value = check(&[(
        "m.hgl",
        &format!(
            "{CANDIDATES}fn source<T>(const x: T) -> set<i64> requires chosen(T) -> i64 => {{chosen(x), 2}}\nfn ordinary() -> set<i64> => source(\"a\")\n"
        ),
    )]);
    assert!(value.summary().is_empty(), "{}", value.report);
    let chosen = selected_in_instances(&value, "source");
    assert!(
        !chosen.iter().any(|one| one.contains("make_set_")),
        "{chosen:?}"
    );
}
