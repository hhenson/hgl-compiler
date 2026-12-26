//! TYPE-5, UNIT-8, ERR-15: the parts of a connection made of connections
//! that are left out, or that take the nullable form of what they are given.

use super::emit;

/// The C++ of module `m`, whose source is `text`.
pub(super) fn module(text: &str) -> String {
    let emitted = emit(&[("m.hgl", text)]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let file = emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp");
    file.expect("the module is written").text.clone()
}

/// TYPE-5, UNIT-8: whether a default that no literal shows is null is known
/// when the graph is built. One of a type that has no null is its constant.
#[test]
fn a_default_that_may_be_null_is_asked_when_the_graph_is_built() {
    let text = module(
        "module m
const fn no_note() -> str? => null
const fn three() -> i64 => 3
struct Quote {
    bid: f64
    note: str? = no_note()
    lots: i64 = three()
}
fn made(bid: f64) -> Quote => Quote(bid: bid)
fn asks(tick: i64, note: str? = no_note()) -> bool { when valid(tick) { return valid(note) } }
fn left(tick: i64) -> bool => asks(tick)
",
    );
    assert_eq!(text.matches("::hglrt::left_out<").count(), 2, "{text}");
}

/// ERR-15: a node of `result<T?, error>` publishes its `T?` with null for a
/// failure where a connection of it is given for a `T?`.
#[test]
fn a_result_of_a_nullable_is_published_in_its_nullable_form() {
    let text = module(
        "module m
struct Counted { count: i64? }
fn parsed(n: i64) -> result<i64?, error> {
    when { return ok(n) }
}
fn counted(n: i64) -> Counted => Counted(count: parsed(n))
",
    );
    let wired = text
        .split("counted_hgl")
        .skip(1)
        .any(|part| part.contains("parsed_hgl_result_nullable_("));
    assert!(wired, "{text}");
}
