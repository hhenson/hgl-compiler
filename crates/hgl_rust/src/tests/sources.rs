//! Sources as text (`nodes::sources`). The driver's `generated::sources` compiles and runs
//! programs of them.

use crate::tests::module;

/// SOURCE-2, SOURCE-4, ERR-17: the body is a machine with a stage after each `yield`, whose
/// state is in the piece, and a `yield` has its own line.
#[test]
fn a_source_is_a_machine_in_its_piece() {
    let (text, said) = module(
        "module m
fn spaced(const step: duration, const n: i64) -> i64 {
    state sent: i64 = 0
    while sent < n {
        let value = sent * 10
        let once = value + 1
        sent += 1
        yield step: once
        yield step: value
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    for part in [
        // `once` ends with its stage, and `value` does not.
        "struct Node { sent: i64,  temp6: ::hgl_engine::Source<i64>, temp7: i64, value: i64, }",
        "self.value = ",
        "let once: i64 = ",
        "return Ok(Some(::hgl_engine::Yield::after((step).micros(), once, crate::at(8))));",
        "return Ok(Some(::hgl_engine::Yield::after((step).micros(), self.value, crate::at(9))));",
        "_ => return Ok(None),",
        "wiring.written::<Node, _, _>(Settings { step, n }, (), [], [",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// FN-7, SOURCE-4: a `return` in the body ends the source, and one in `start` only that.
#[test]
fn a_return_leaves_what_it_stands_in() {
    let (text, said) = module(
        "module m
fn short(const early: bool) -> i64 {
    state n: i64 = 0
    start {
        if early { return }
        n = 1
    }
    {
        if early { return }
        yield 1us: n
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    let (hooks, run) = text.split_once("fn run(").unwrap();
    assert!(hooks.contains("return Ok(());"), "{text}");
    assert!(
        run.contains("return Ok(None);") && !run.contains("return Ok(());"),
        "{text}"
    );
}

/// SOURCE-1, SOURCE-4: a nullable `let` is a field where it outlives a `yield`, and is made
/// again in each pass of a loop.
#[test]
fn a_nullable_local_is_made_in_each_pass() {
    let (text, said) = module(
        "module m
fn passes() -> bool {
    for i in 0..<2 {
        let last: i64? = if i == 0 { 7 } else { null }
        yield 1us: false
        yield 1us: last == null
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    // A block can stand over several lines.
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(text.contains("self.last = (if "), "{text}");
    assert!(text.contains("Some({ 7_i64 })"), "{text}");
}

/// Each form that a source does not have yet is named where it stands.
#[test]
fn the_other_sources_are_named() {
    let (_, said) = module(
        "module m
fn stamped() -> datetime {
    inject clock
    { yield 1us: clock.evaluation_time }
}
fn listed(const n: i64) -> list<list<i64>> { yield 1us: [[n]] }
fn replayed(const items: list<i64>) -> i64 { for item in items { yield 1us: item } }
fn kept() -> i64 {
    state seen: any = 1
    { yield 1us: 1 }
}
",
    );
    assert_eq!(
        said,
        [
            "3: the capability `clock`",
            "6: the type `list<list<i64>>` of the result",
            "7: the type `list<i64>` of the setting",
            "9: the `state` cell `seen`",
        ]
    );
}
