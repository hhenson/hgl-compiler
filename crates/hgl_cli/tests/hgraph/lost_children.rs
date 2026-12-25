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

# END-11: a part of `out` invalidated alone.
fn unset(tick: i64) -> Pair {
    inject out
    when {
        if tick == 1 {
            out = Pair(a: 9, b: 9)
        } else {
            out.a = 1
            invalidate(out.b)
        }
    }
}

# A copy kept from the deltas alone: what it holds of `b`.
fn kept_b(pair: Pair) -> i64 {
    state b: i64? = null
    when modified(pair) {
        let change = delta_value(pair)
        let set_b = change.b
        if set_b != null { b = set_b }
        for name in change.removed { if name == "b" { b = null } }
        if b == null { return -1 } else { return b }
    }
}

fn copied(tick: i64) -> i64 => kept_b(unset(tick))

test unset_field {
    assert eval unset(tick: [1, 2]) == [Pair(a: 9, b: 9), delta<Pair>(a: 1, removed: ["b"])]
    assert eval copied(tick: [1, 2]) == [9, -1]
}

const fn gone_of(change: delta<tuple<f64, i64>>) -> set<i64> => change.removed

const fn first_of(change: delta<tuple<f64, i64>>) -> f64? => change.updated[0]

fn unset_position(tick: i64) -> tuple<f64, i64> {
    inject out
    when {
        if tick == 1 {
            out = (9.0, 9)
        } else {
            out[0] = 1.0
            invalidate(out[1])
        }
    }
}

fn second_valid(pair: tuple<f64, i64>) -> bool {
    when modified(pair) { return valid(pair[1]) }
}

fn second_trace(tick: i64) -> bool => second_valid(unset_position(tick))

fn partial(tick: i64) -> tuple<f64, i64> {
    inject out
    when {
        let half: tuple<f64?, i64?> = (1.0, null)
        if tick == 1 { out = (9.0, 9) } else { out = half }
    }
}

fn dropped_position(slot: i64) -> tuple<f64, i64> {
    when modified(slot) { return delta<tuple<f64, i64>>(removed: [slot]) }
}

test tuples {
    let gone: set<i64> = [1]
    let none: set<i64> = []
    assert gone_of(delta<tuple<f64, i64>>(updated: (1.0, null), removed: [1])) == gone
    assert gone_of((1.0, null)) == none
    assert first_of((1.0, null)) == 1.0
    assert eval unset_position(tick: [1, 2]) == [(9.0, 9), delta<tuple<f64, i64>>(updated: (1.0, null), removed: [1])]
    assert eval second_trace(tick: [1, 2]) == [true, false]
    assert eval partial(tick: [1, 2]) == [(9.0, 9), (1.0, null)]
    assert raises("value.index_out_of_range") {
        let got = eval dropped_position(slot: [2])
    }
}

fn unset_nested(tick: i64) -> Outer {
    inject out
    when {
        if tick == 1 { out = Outer(pair: Pair(a: 1, b: 2), tag: 3) }
        if tick == 2 { invalidate(out.pair.a) }
        if tick == 3 { invalidate(out.tag) }
        if tick == 4 { invalidate(out.pair.b) }
    }
}

test nested {
    # The last part of all takes the result with it (END-7), which is no tick.
    assert eval unset_nested(tick: [1, 2, 3, 4]) == [Outer(pair: Pair(a: 1, b: 2), tag: 3), delta<Outer>(pair: delta<Pair>(removed: ["a"])), delta<Outer>(removed: ["tag"]), _]
}

fn unset_element(at: i64) -> list<i64> {
    inject out
    when {
        if at == 9 { out = [1, 2, 3] } else { invalidate(out[at]) }
    }
}

# TYPE-16h.6: a field that lost its value already keeps what size it has.
struct Sized {
    xs: list<i64>
    n: i64
}

fn removed_twice(step: i64) -> Sized {
    when {
        if step == 1 { return Sized(xs: [9], n: 1) }
        if step == 2 { return delta<Sized>(xs: delta<list<i64>>(removed: [0])) }
        if step == 3 { return delta<Sized>(removed: ["xs"]) }
        return delta<Sized>(n: step, xs: delta<list<i64>>())
    }
}

fn sized_valid(value: Sized) -> bool {
    when modified(value) { return valid(value.xs) }
}

fn listed_valid(value: tuple<list<i64>, i64>) -> bool {
    when modified(value) { return valid(value[0]) }
}

fn sized_trace(step: i64) -> bool => sized_valid(removed_twice(step))

test a_field_that_lost_its_value_is_left_alone {
    assert eval sized_trace(step: [1, 2, 3, 4]) == [true, false, _, false]
    # TST-9: what a trace replays keeps that size too, and the whole value moves it.
    assert eval sized_valid(value: [Sized(xs: [9], n: 1), delta<Sized>(xs: delta<list<i64>>(removed: [0])), delta<Sized>(removed: ["xs"]), Sized(xs: [], n: 2)]) == [true, false, _, true]
    assert eval listed_valid(value: [([9], 1), delta<tuple<list<i64>, i64>>(updated: (delta<list<i64>>(removed: [0]), null)), delta<tuple<list<i64>, i64>>(removed: [0]), ([], 2)]) == [true, false, _, true]
}

# TYPE-16i.4: a name is judged where there is nothing to take, too.
fn from_null(name: str) -> Outer? {
    when { return delta<Outer?>(value: delta<Outer>(pair: delta<Pair>(removed: [name]))) }
}

test a_nullables_removals {
    assert eval from_null(name: ["a"]) == [_]
    assert raises("value.no_field") { eval from_null(name: ["missing"]) }
}

const fn no_change() -> str => convert<str>(delta<list<tuple<i64, i64>>>())
fn written(pair: tuple<f64, i64>) -> str {
    when modified(pair) { return format("{}", delta_value(pair)) }
}

test a_tuples_delta_as_text {
    assert no_change() == "delta<list<tuple<i64, i64>>>()"
    assert convert<str>(delta<list<tuple<i64, str>>>(updated: [0: (1, null)])) == "delta<list<tuple<i64, str>>>(updated: {0: delta<tuple<i64, str>>(updated: (1, null))})"
    assert eval written(pair: [(9.0, 9), delta<tuple<f64, i64>>(updated: (1.0, null), removed: [1])]) == ["delta<tuple<f64, i64>>(updated: (9.0, 9))", "delta<tuple<f64, i64>>(updated: (1.0, null), removed: {1,})"]
}

test elements {
    # One past the end is not valid, so that is silent (END-4).
    assert eval unset_element(at: [9, -1, 0, 7]) == [[1, 2, 3], delta<list<i64>>(removed: [2]), delta<list<i64>>(removed: [0]), _]
    assert raises("value.index_out_of_range") {
        let got = eval unset_element(at: [9, -4])
    }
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
        stdout.ends_with("executable cases: 12 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}

/// The failure has no code, which `assert raises` would take (TST-10).
const ONLY: &str = r#"module review.lost_only

struct Only {
    tag: i64?
}

fn only(step: i64, name: str) -> Only? {
    when {
        if step == 1 { return Only(tag: 7) }
        return delta<Only?>(value: delta<Only>(removed: [name]))
    }
}

test held {
    assert eval only(step: [1], name: ["tag"]) == [Only(tag: 7)]
}

test loses {
    assert eval only(step: [1, 2], name: ["tag"]) == [Only(tag: 7), _]
}
"#;

/// TYPE-9, TYPE-16i.3: a nullable that has a value is held whole, with no field's
/// validity. The loss of one fails, and publishes no null in its place.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_field_that_a_nullable_loses_fails_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("lost-only");
    let file = write(&root, "review.lost_only.hgl", ONLY);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let told = format!("{}{}", text(&output.stdout), text(&output.stderr));
    assert!(!output.status.success(), "{told}");
    assert!(
        told.contains("a delta that removes a field or a position of a nullable")
            && told.contains("executable cases: 1 passed, 1 failed, 0 not run"),
        "{told}"
    );
}
