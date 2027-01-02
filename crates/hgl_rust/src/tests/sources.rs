//! Sources as text (`nodes::sources`). The driver's `generated::sources` compiles and runs
//! programs of them.

use crate::tests::{module, refusals};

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

/// SOURCE-1, CAP-1, CAP-8: each hook asks the run where it uses a capability. The edit of a
/// result with parts borrows the run, so its stages have a view beside that. Only a source
/// that reads the wall clock is marked for it, and one that asks nothing has none of this.
#[test]
fn a_source_asks_its_run() {
    let source = "module m
struct Seen {
    at: datetime
    count: i64
}
fn stamped() -> datetime {
    inject clock, logger
    start { log_info(logger, \"starts\") }
    { yield 1us: clock.evaluation_time }
    stop { log_info(logger, \"stops\") }
}
fn seen() -> Seen {
    inject clock
    { yield 1us: Seen(at: clock.now, count: 1) }
}
fn plain() -> i64 { yield 1us: 1 }
";
    let (text, said) = module(source);
    assert_eq!(said, [""; 0]);
    let node = |name: &str| {
        let (_, node) = text.split_once(&format!("fn {name}(")).expect(name);
        node.split_once("\n}\n").unwrap().0
    };
    let stamped = node("stamped");
    assert_eq!(
        stamped.matches("let _run = &*temp4;").count(),
        3,
        "{stamped}"
    );
    assert!(
        stamped.contains("_run.clock().evaluation_time()"),
        "{stamped}"
    );
    assert!(!stamped.contains("CLOCKED"), "{stamped}");
    let seen = node("seen");
    let aside = seen.find("let _run = &temp4.aside();").expect(seen);
    assert!(aside < seen.find(".edit_parts::<").unwrap(), "{seen}");
    assert!(seen.contains("const CLOCKED: bool = true;"), "{seen}");
    let plain = node("plain");
    assert!(
        !plain.contains("_run") && !plain.contains("CLOCKED"),
        "{plain}"
    );
}

/// CAP-6, TIME-5: each form that a source does not have yet is named where it stands, with
/// its name in the catalogue where it has one.
#[test]
fn the_other_sources_are_named() {
    let said = refusals(
        "module m
fn stored(const key: str) -> i64 {
    inject global_state
    { yield 1us: if has(global_state, key) { 1 } else { 0 } }
}
fn listed(const n: i64) -> list<list<i64>> { yield 1us: [[n]] }
fn replayed(const items: set<i64>) -> i64 { for item in items { yield 1us: item } }
fn kept() -> i64 {
    state seen: any = 1
    { yield 1us: 1 }
}
fn opened() -> datetime {
    inject clock
    cache at: datetime = clock.evaluation_time
    { yield 1us: at }
}
",
    );
    let said: Vec<_> = said.iter().map(|(name, said)| (*name, &**said)).collect();
    assert_eq!(
        said,
        [
            (
                Some("STORE_KEY"),
                "3: a store key that the node's settings give"
            ),
            (None, "6: the type `list<list<i64>>` of the result"),
            (None, "7: the type `set<i64>` of the setting"),
            (None, "9: the `state` cell `seen`"),
            (
                Some("CELL_CAPABILITY"),
                "14: a capability in the first value of a cell"
            ),
        ]
    );
}

/// SOURCE-2, SOURCE-3, TYPE-16f: a `yield` evaluates a computed position, and what the look-up
/// gives waits with the change. A source that computes none waits with the change alone.
#[test]
fn a_computed_position_fails_when_it_is_due() {
    let (text, said) = module(
        "module m
struct Quote {
    bid: i64
    ask: i64
}
fn delayed(const i: i64) -> list<i64, 2> {
    yield 1us: [1, 2]
    yield 1us: delta<list<i64, 2>>(updated: {i: 7})
}
fn cut(const name: str) -> Quote { yield 1us: delta<Quote>(removed: {name,}) }
",
    );
    assert_eq!(said, [""; 0]);
    for part in [
        "::hgl_engine::Source<::hgl_engine::Late<<",
        "::hgl_engine::Late::new(Ok(<",
        "::hgl_engine::Late::new({ let temp4: i64 = ",
        "(|| -> ::std::result::Result<<",
        "Ok(temp2) })() })",
        "\"value.no_field\"",
        "temp0.publish(temp2.take(temp3)?, temp3)?;",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
    let (text, _) = module(
        "module m
fn first() -> list<i64, 2> { yield 1us: delta<list<i64, 2>>(updated: {0: 7}) }
",
    );
    assert!(!text.contains("::hgl_engine::Late"), "{text}");
}

/// ERR-17, TYPE-16f: a position that the type does not have fails the write at the line of the
/// `yield`, also where the position stands on another line.
#[test]
fn a_late_write_fails_at_the_line_of_its_yield() {
    let (text, said) = module(
        "module m
fn placed(const i: i64) -> list<i64, 2> {
    yield 2us: delta<list<i64, 2>>(
        updated: {i: 7})
}
",
    );
    assert_eq!(said, [""; 0]);
    let (_, made) = text.split_once("::hgl_engine::Yield::after(").unwrap();
    // The yield carries its own line, and the look-up before it the other.
    let (made, _) = made.split_once(", crate::at(3))));").unwrap();
    assert!(made.contains("crate::at(4)"), "{text}");
    assert!(!made.contains("crate::at(3)"), "{text}");
    // `temp3` is the place of the yield, which the fault is given as the change is written.
    assert!(
        text.contains("temp0.publish(temp2.take(temp3)?, temp3)?;"),
        "{text}"
    );
}
