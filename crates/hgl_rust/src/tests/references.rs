//! The text of a node with a `ref` input or a `ref` result (FN-16, TIME-10, END-10), and
//! the forms of one that are refused.

use super::module;

/// Holds `text` to each of `parts`.
fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// FN-16, TIME-10. A `ref` parameter is sampled from its one input. It is in no test of the
/// default admission, and a caller has an ordinary connection on both sides.
#[test]
fn a_reference_is_an_input_and_a_result() {
    let (text, said) = module(
        "module m
fn pick(first: bool, ref a: f64, ref b: f64) -> ref f64 {
    when modified(first) {
        let other = b
        if first { return a }
        return other
    }
}
fn present(probe: bool, ref x: str) -> bool {
    when modified(probe) { return valid(x) && !modified(x) }
}
fn picked(first: bool, a: f64, b: f64) -> f64 => pick(first, a, b)
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "a: Wire<f64>, b: Wire<f64>) -> Wire<f64>",
            "type In = (bool, ::hgl_engine::Named<f64>, ::hgl_engine::Named<f64>,);",
            "type Out = ::hgl_engine::Ref<f64>;",
            "const PASSIVE: u64 = 0b110;",
            "if !(first.valid()) { return Ok(()); }",
            "temp0.name(a.get());",
            "temp0.name(b.get());",
            "wiring.follow(temp0)",
            "::hgl_engine::Named<::hgl_engine::types::Str>",
            "x.valid()",
            "x.modified()",
        ],
    );
    assert!(!text.contains("_follows"), "{text}");
}

/// FN-16. An ordinary input that is named is an input of the node once more. The wake by its
/// designation runs no handler, and a result that is cleared follows nothing.
#[test]
fn a_named_input_is_followed() {
    let (text, said) = module(
        "module m
fn offer(action: i64, price: i64, other: i64) -> ref i64 {
    inject out
    when modified(action) && valid(action) {
        if action == 1 { return price }
        if action == 2 { out = other }
        if action == 3 { invalidate(out) }
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "_follows: i64,",
            "_follows: 0,",
            "type In = (i64, i64, i64, ::hgl_engine::Named<i64>, ::hgl_engine::Named<i64>,);",
            "const PASSIVE: u64 = 0b110;",
            "if self._follows == 1 && ::hgl_engine::composite::Seen::changed(&follows_0) { temp0.name(follows_0.get()); }",
            "if !(::hgl_engine::composite::Seen::changed(&action)) { return Ok(()); }",
            "self._follows = 1;",
            "self._follows = 2;",
            "temp0.name(follows_1.get());",
            "self._follows = 0; temp0.invalidate()",
            "value.write_after_invalidate",
            "(action, price, other, price, other,), [action.node(), price.node(), other.node()]",
        ],
    );
}

/// FN-16, EXPR-7, TYPE-5. Each position of a fixed list is an input of its own, a field is
/// one, and a dictionary is one that wakes nothing, whose entry the engine follows.
#[test]
fn a_child_of_an_input_is_followed() {
    let (text, said) = module(
        "module m
fn nth(i: i64, xs: list<i64, 2>) -> ref i64 { when modified(i) { return xs[i] } }
fn second(xs: tuple<str, i64>) -> ref i64 { when { return xs[1] } }
fn entry(key: str, book: dict<str, i64>) -> ref i64 { when modified(key) { return book[key] } }
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &[
            "(i, xs, xs[0], xs[1],)",
            "::hgl_engine::composite::place_of(2, ",
            "self._follows = 1 + temp3 as i64;",
            "match temp3 { 0 => follows_0.get(), 1 => follows_1.get(), _ => unreachable!() }",
            "(xs, xs.rest.first,)",
            "::hgl_engine::Keyed<::hgl_engine::types::Str, i64>,);",
            "(key, book, book,)",
            "temp0.name(follows_0.at(temp3));",
        ],
    );
}

/// TIME-9, FN-16. A timer is another cause that runs the handlers.
#[test]
fn a_timer_runs_the_handlers_too() {
    let (text, said) = module(
        "module m
fn later(x: i64) -> ref i64 {
    inject alarm
    start { schedule(alarm, 1us) }
    when scheduled() { return x }
}
",
    );
    assert_eq!(said, [""; 0]);
    holds(
        &text,
        &["if !(_input_woke || _timer_woke) { return Ok(()); }"],
    );
}

/// Each form that is not written is named where it stands.
#[test]
fn the_other_references_are_named() {
    let (_, said) = module(
        "module m
fn lists(go: bool, ref xs: list<i64, 2>) -> ref list<i64, 2> { when modified(go) { return xs } }
fn sets(go: bool, xs: set<i64>) -> ref set<i64> { when modified(go) { return xs } }
fn texts(go: bool, ref x: str?) -> ref str? { when modified(go) { return x } }
fn grows(i: i64, xs: list<i64>) -> ref i64 { when modified(i) { return xs[i] } }
fn many(i: i64, xs: list<i64, 11>) -> ref i64 { when modified(i) { return xs[i] } }
fn switched(on: bool, x: i64) -> ref i64 {
    when modified(on) {
        passivate(x)
        return x
    }
}
",
    );
    assert_eq!(
        said,
        [
            "2: the `ref` input `xs` of the type `list<i64, 2>`",
            "3: a `ref` result of the type `set<i64>`",
            "4: the `ref` input `x` of the type `str?`",
            "5: the type `list<i64>` of the input `xs`",
            "6: a node with more than twelve inputs, those that it designates counted again",
            "10: a designated input beside one that is switched",
        ]
    );
}
