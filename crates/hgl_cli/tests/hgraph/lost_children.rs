//! What a struct's delta says of the fields that lost their value, on the SDK:
//! written, read, of a connection given for a field, in a dictionary's entry and
//! a list's position, and of a nullable struct (TYPE-16i, END-3).

use super::{hgl_in, scratch, sdk_named, text, write};

const SOURCE: &str = r#"module review.lost_children

struct Pair {
    a: i64
    b: i64
}

struct Own {
    removed: i64
    b: i64
}

struct Outer {
    pair: Pair
    tag: i64?
}

const fn lost(change: delta<Pair>) -> set<str> => change.removed

const fn remove_b(change: i64?) -> delta<Pair> =>
    delta<Pair>(b: change, removed: ["b"])

fn src(tick: i64) -> Pair {
    when {
        if tick == 1 { return Pair(a: 9, b: 9) }
        return delta<Pair>(a: tick, removed: ["b"])
    }
}

fn b_valid(pair: Pair) -> bool {
    when modified(pair) { return valid(pair.b) }
}

fn dropped(name: str) -> Pair {
    when modified(name) { return delta<Pair>(removed: [name]) }
}

fn held(pair: Pair) -> Pair => pair

fn own(x: Own) -> Own => x

fn outer(x: Outer) -> Outer => x

test structs {
    let gone: set<str> = ["b"]
    assert lost(remove_b(null)) == gone
    assert lost(delta<Pair>(a: 1, removed: ["b"])) == gone
    assert delta<Pair>(a: 1, removed: ["b"]).b == null
    assert eval src(tick: [1, 2]) == [Pair(a: 9, b: 9), delta<Pair>(a: 2, removed: ["b"])]
    assert eval b_valid(pair: [Pair(a: 9, b: 9), delta<Pair>(a: 1, removed: ["b"])]) == [true, false]
    assert eval held(pair: [Pair(a: 9, b: 9), delta<Pair>(removed: ["b"]), delta<Pair>(removed: ["b"]), delta<Pair>(removed: ["a"])]) == [Pair(a: 9, b: 9), delta<Pair>(removed: ["b"]), _, _]
    assert raises("value.no_field") {
        let got = eval dropped(name: ["c"])
    }
    assert eval own(x: [Own(removed: 1, b: 2), delta<Own>(removed: 3)]) == [Own(removed: 1, b: 2), Own(removed: 3, b: 2)]
    assert eval outer(x: [Outer(pair: Pair(a: 1, b: 2), tag: 3), delta<Outer>(pair: delta<Pair>(removed: ["a"]), removed: ["tag"])]) == [Outer(pair: Pair(a: 1, b: 2), tag: 3), delta<Outer>(pair: delta<Pair>(removed: ["a"]), removed: ["tag"])]
}

struct Note {
    id: i64
    tag: i64?
}

fn cleared(x: i64) -> i64 {
    inject out
    when {
        if x < 0 { invalidate(out) } else { out = x }
    }
}

fn joined(x: i64, y: i64) -> Pair => Pair(a: cleared(x), b: y)

fn passed(pair: Pair) -> Pair {
    when modified(pair) { return delta_value(pair) }
}

fn relayed(x: i64, y: i64) -> Pair => passed(joined(x, y))

fn book(x: dict<str, Pair>) -> dict<str, Pair> => x

fn rows(x: list<Pair>) -> list<Pair> => x

fn note(x: Note?) -> Note? => x

test connection {
    assert eval joined(x: [1, -1, 3], y: [5]) == [Pair(a: 1, b: 5), delta<Pair>(removed: ["a"]), delta<Pair>(a: 3)]
}

test passed_on {
    assert eval relayed(x: [1, -1, 3], y: [5]) == [Pair(a: 1, b: 5), delta<Pair>(removed: ["a"]), delta<Pair>(a: 3)]
}

test entries {
    assert eval book(x: [["k": Pair(a: 1, b: 2)], delta<dict<str, Pair>>(updated: ["k": delta<Pair>(removed: ["b"])])]) == [["k": Pair(a: 1, b: 2)], delta<dict<str, Pair>>(updated: ["k": delta<Pair>(removed: ["b"])])]
}

test positions {
    assert eval rows(x: [[Pair(a: 1, b: 2)], delta<list<Pair>>(updated: [0: delta<Pair>(removed: ["b"])])]) == [[Pair(a: 1, b: 2)], delta<list<Pair>>(updated: [0: delta<Pair>(removed: ["b"])])]
}

test nullable {
    assert eval note(x: [Note(id: 1, tag: 2), delta<Note?>(value: delta<Note>(removed: ["tag"])), delta<Note?>(value: delta<Note>(removed: ["tag"]))]) == [Note(id: 1, tag: 2), Note(id: 1, tag: null), _]
}
"#;

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_delta_names_the_children_that_lost_their_value_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("lost-children");
    let file = write(&root, "review.lost_children.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 6 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
