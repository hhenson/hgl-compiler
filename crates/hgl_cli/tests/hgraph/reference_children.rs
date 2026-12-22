//! The endpoint operations on a child of a `ref` parameter, on the SDK.

use super::{hgl_in, scratch, sdk_named, text, write};

/// FN-16, TIME-9, TIME-10: `valid`, `all_valid`, `modified` and
/// `last_modified` of a child of a `ref` parameter observe the reference:
/// what the endpoint it designates holds is not seen through it. An index
/// outside a fixed list still fails (EXPR-3).
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_child_of_a_reference_observes_the_reference() {
    if !sdk_named() {
        return;
    }
    let root = scratch("reference-children");
    let file = write(
        &root,
        "demo.ref_children.hgl",
        r#"module demo.ref_children

struct Quote {
    bid: f64
    ask: f64
}
struct Deep {
    quote: Quote
    pair: tuple<f64, i64>
    rows: list<Quote, 2>
}

fn field(poke: i64, ref q: Quote) -> list<bool> {
    when modified(poke) { return [valid(q), valid(q.bid), all_valid(q), modified(q.bid), modified(q)] }
}
fn field_time(poke: i64, ref q: Quote, ref t: tuple<f64, i64>) -> bool {
    when modified(poke) { return last_modified(q.bid) == last_modified(q) && last_modified(t[0]) == last_modified(t) && last_modified(q.bid) != null }
}
fn fixed(poke: i64, ref xs: list<f64, 2>) -> list<bool> {
    when modified(poke) { return [valid(xs[0]), valid(xs[-1]), all_valid(xs)] }
}
fn fixed_at(poke: i64, ref xs: list<f64, 2>) -> bool {
    when modified(poke) { return valid(xs[poke]) }
}
fn growing(poke: i64, ref xs: list<f64>) -> list<bool> {
    when modified(poke) { return [valid(xs[0]), valid(xs[poke]), all_valid(xs), modified(xs[0])] }
}
fn entry(poke: i64, ref d: dict<str, f64>) -> list<bool> {
    when modified(poke) { return [valid(d["a"]), modified(d["a"]), all_valid(d), last_modified(d["a"]) == last_modified(d)] }
}
fn deep(poke: i64, ref d: Deep) -> list<bool> {
    when modified(poke) { return [valid(d.quote.bid), all_valid(d.quote), valid(d.pair[1]), valid(d.rows[1].ask)] }
}
fn deep_at(poke: i64, ref d: Deep) -> bool {
    when modified(poke) { return valid(d.rows[poke].ask) }
}
fn woken(ref q: Quote) -> bool {
    when modified(q.bid) { return valid(q.bid) }
}
fn header(poke: i64, ref q: Quote) -> bool {
    when modified(poke) && valid(q.bid) { return true }
}
fn books(poke: i64, ref d: dict<str, dict<str, f64>>, ref m: list<list<f64>>) -> list<bool> {
    when modified(poke) { return [valid(d["a"]["b"]), valid(m[0][5]), all_valid(m[3])] }
}
fn bound(poke: i64, ref q: Quote, ref xs: list<Quote>) -> bool {
    when modified(poke) {
        let bid = q.bid
        let last = xs[poke]
        return valid(bid) && last_modified(bid) == last_modified(q) && valid(last.bid) && all_valid(last)
    }
}
fn hold(sel: i64, ref q: Quote) -> ref Quote {
    inject out
    when modified(sel) {
        if sel == 1 { return q }
        if sel == 2 { invalidate(out) }
    }
}
fn held(sel: i64, poke: i64, q: Quote) -> list<bool> => field(poke, hold(sel, q))

fn double(x: i64) -> i64 => x * 2

test fields {
    assert eval field(poke: [1], q: [Quote(bid: 1.0, ask: 2.0)]) == [[true, true, true, true, true]]
    assert eval field(poke: [1, 2], q: [_, delta<Quote>(bid: 1.0)]) == [[true, true, true, true, true], [true, true, true, false, false]]
    assert eval field_time(poke: [1], q: [_], t: [_]) == [true]
}
test absent {
    assert eval held(sel: [0, 1, 1, 2], poke: [1, 2, 3, 4], q: [Quote(bid: 1.0, ask: 2.0), _, _, _]) == [
        [false, false, false, false, false],
        [true, true, true, true, true],
        [true, true, true, false, false],
        [false, false, false, false, false],
    ]
}
test lists {
    assert eval fixed(poke: [1], xs: [_]) == [[true, true, true]]
    assert eval fixed_at(poke: [1], xs: [_]) == [true]
    assert eval growing(poke: [7], xs: [_]) == [[true, true, true, true]]
    assert raises("value.index_out_of_range") { eval fixed_at(poke: [2], xs: [_]) }
}
test dictionaries {
    assert eval entry(poke: [1, 2], d: [_, {"a": 1.0}]) == [[true, true, true, true], [true, false, true, true]]
}
test nested {
    assert eval deep(poke: [1], d: [_]) == [[true, true, true, true]]
    assert eval deep_at(poke: [1], d: [_]) == [true]
    assert raises("value.index_out_of_range") { eval deep_at(poke: [2], d: [_]) }
}
test others {
    assert eval books(poke: [1], d: [_], m: [_]) == [[true, true, true]]
    assert eval bound(poke: [1], q: [_], xs: [_]) == [true]
    assert eval woken(q: [Quote(bid: 1.0, ask: 2.0), Quote(bid: 1.0, ask: 2.0)]) == [true, _]
    assert eval header(poke: [1], q: [_]) == [true]
}
test unrelated { assert eval double(x: [1]) == [2] }
"#,
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(stdout.contains("7 passed, 0 failed"), "{stdout}");
}
