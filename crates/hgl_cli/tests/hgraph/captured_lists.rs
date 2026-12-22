//! ERR-7: a capture of a call given a connection assembled in the graph, a
//! list written out (EXPR-9) or a struct or tuple with a field rebound
//! (EXPR-15), gives the callable each position's own connection, as the
//! call without `capture` does (hgl-compiler#2246).

use super::{hgl_in, scratch, sdk_named, text, write};

/// The cases of #2246 with their controls, then a nested list, a position
/// that never publishes, one a `ref` result moves, captures inside captures
/// and branches, lists passed through or by reference, and a sink.
const SOURCE: &str = r#"module probe.captured_list

fn total(prices: list<i64, 2>) -> i64 {
    when all_valid(prices) { return prices[0] + prices[1] }
}

fn quote(bid: i64, ask: i64) -> i64 {
    let seen = capture(total, [bid, ask])
    return seen.value
}

test quoted { assert eval quote(bid: [1, 2], ask: [10, 20]) == [11, 22] }

fn quote_held(bid: i64, ask: i64) -> i64 {
    let p: list<i64, 2> = [bid, ask]
    let seen = capture(total, p)
    return seen.value
}

test held { assert eval quote_held(bid: [1, 2], ask: [10, 20]) == [11, 22] }

fn quote_direct(bid: i64, ask: i64) -> i64 => total([bid, ask])

test direct { assert eval quote_direct(bid: [1, 2], ask: [10, 20]) == [11, 22] }

fn quote_one_output(p: list<i64, 2>) -> i64 {
    let seen = capture(total, p)
    return seen.value
}

test one_output { assert eval quote_one_output([[1, 10], [2, 20]]) == [11, 22] }

fn quote_same(bid: i64) -> i64 {
    let seen = capture(total, [bid, bid])
    return seen.value
}

test same_connection_twice { assert eval quote_same([1, 2]) == [2, 4] }

fn only(prices: list<i64, 1>) -> i64 {
    when all_valid(prices) { return prices[0] }
}

fn quote_single(bid: i64) -> i64 {
    let seen = capture(only, [bid])
    return seen.value
}

test single_position { assert eval quote_single([1, 2]) == [1, 2] }

fn quote_comprehension(prices: list<i64, 2>) -> i64 {
    let seen = capture(total, [for p in prices: p + 1])
    return seen.value
}

test comprehension { assert eval quote_comprehension([[1, 10], [2, 20]]) == [13, 24] }

struct Quote {
    a: i64
    b: i64
}

fn both(q: Quote) -> i64 {
    when all_valid(q) { return q.a + q.b }
}

fn quote_rebound(q: Quote, other: i64) -> i64 {
    var r = q
    r.b = other
    let seen = capture(both, r)
    return seen.value
}

fn quote_rebound_direct(q: Quote, other: i64) -> i64 {
    var r = q
    r.b = other
    return both(r)
}

test rebound_field {
    assert eval quote_rebound([Quote(a: 1, b: 2), Quote(a: 3, b: 2)], [10, 20]) == [11, 23]
    assert eval quote_rebound_direct([Quote(a: 1, b: 2), Quote(a: 3, b: 2)], [10, 20]) == [11, 23]
}

const fn sum(prices: list<i64, 2>) -> i64 => prices[0] + prices[1]

fn quote_lifted(bid: i64, ask: i64) -> i64 {
    let seen = capture(sum, [bid, ask])
    return seen.value
}

test lifted { assert eval quote_lifted([1, 2], [10, 20]) == [11, 22] }

fn ratio(prices: list<i64, 2>) -> i64 {
    when all_valid(prices) { return prices[1] // prices[0] }
}

fn quote_failed(bid: i64, ask: i64) -> str {
    let seen = capture(ratio, [bid, ask])
    return seen.error.code
}

test failure_is_reported {
    assert eval quote_failed([1, 0, 2], [10, 20, 30]) == [_, "numeric.division_by_zero", _]
}

fn presence(prices: list<i64, 2>, k: i64) -> i64 {
    when modified(k) && valid([]) {
        if valid(prices) { return k }
        return -1
    }
}

fn quote_presence(bid: i64, ask: i64, k: i64) -> i64 {
    let seen = capture(presence, [bid, ask], k)
    return seen.value
}

test validity_inside { assert eval quote_presence([_, 1, _], [_, _, _], [4, _, 5]) == [-1, _, 5] }

fn projected(prices: list<i64, 2>) -> i64 => prices[0] + prices[1]

fn quote_projected(bid: i64, ask: i64) -> i64 {
    let seen = capture(projected, [bid, ask])
    return seen.value
}

test projecting_graph { assert eval quote_projected([1, 2], [10, 20]) == [11, 22] }

# A list of lists.
fn grid_total(rows: list<list<i64, 2>, 2>) -> i64 {
    when all_valid(rows[0]) && all_valid(rows[1]) { return rows[0][0] + rows[0][1] + rows[1][0] + rows[1][1] }
}

fn quote_grid(a: i64, b: i64, row: list<i64, 2>) -> i64 {
    let seen = capture(grid_total, [[a, b], row])
    return seen.value
}

test nested_list { assert eval quote_grid([1, 2], [10, _], [[100, 1000], _]) == [1111, 1112] }

# A position that never publishes: the node reads the other alone.
fn first(prices: list<i64, 2>) -> i64 {
    when modified(prices) && valid(prices[0]) {
        if valid(prices[1]) { return -1 }
        return prices[0]
    }
}

fn quote_first(bid: i64, ask: i64) -> i64 {
    let seen = capture(first, [bid, ask])
    return seen.value
}

test a_position_that_never_publishes {
    assert eval quote_first([1, 2], [_, _]) == [1, 2]
    assert eval quote_first([1, _, 2], [_, 5, _]) == [1, -1, -1]
}

fn moved(prices: list<i64, 2>) -> tuple<bool, bool> {
    when modified(prices) && valid([]) { return (modified(prices[0]), modified(prices[1])) }
}

fn quote_moved(bid: i64, ask: i64) -> tuple<bool, bool> {
    let seen = capture(moved, [bid, ask])
    return seen.value
}

test each_position_ticks_alone {
    assert eval quote_moved([1, _, 2], [10, 20, _]) == [(true, true), (false, true), (true, false)]
}

# A capture inside a capture.
fn inner(prices: list<i64, 2>) -> i64 {
    let seen = capture(total, prices)
    return seen.value
}

fn quote_nested(bid: i64, ask: i64) -> i64 {
    let seen = capture(inner, [bid, ask])
    return seen.value
}

fn regrouped(prices: list<i64, 2>) -> i64 {
    let seen = capture(grid_total, [prices, [prices[1], prices[0]]])
    return seen.value
}

fn quote_regrouped(bid: i64, ask: i64) -> i64 {
    let seen = capture(regrouped, [bid, ask])
    return seen.value
}

test capture_inside_a_capture {
    assert eval quote_nested([1, 2], [10, 20]) == [11, 22]
    assert eval quote_regrouped([1, 2], [10, 20]) == [22, 44]
}

# The list returned as it was given, and by a reference.
fn same(prices: list<i64, 2>) -> list<i64, 2> => prices

fn quote_passed(bid: i64, ask: i64) -> list<i64, 2> {
    let seen = capture(same, [bid, ask])
    return seen.value
}

fn quote_passed_direct(bid: i64, ask: i64) -> list<i64, 2> => same([bid, ask])

test passed_through {
    assert eval quote_passed_direct([1, _], [10, 20]) == [[1, 10], delta<list<i64, 2>>(updated: {1: 20})]
    assert eval quote_passed([1, _], [10, 20]) == [[1, 10], delta<list<i64, 2>>(updated: {1: 20})]
}

fn by_reference(ref prices: list<i64, 2>, probe: i64) -> ref list<i64, 2> {
    when modified(probe) { return prices }
}

fn quote_by_reference(bid: i64, ask: i64, probe: i64) -> i64 {
    let seen = capture(by_reference, [bid, ask], probe)
    return total(seen.value)
}

fn mixed(prices: list<i64, 2>, probe: i64) -> i64 => total(by_reference(prices, probe)) + prices[0]

fn quote_mixed(bid: i64, ask: i64, probe: i64) -> i64 {
    let seen = capture(mixed, [bid, ask], probe)
    return seen.value
}

test by_reference_inputs {
    assert eval quote_by_reference([1, 2], [10, 20], [1, _]) == [11, 22]
    assert eval quote_mixed([1, 2], [10, 20], [1, _]) == [12, 24]
}

# Two lists and a configuration between them.
fn weighted(left: list<i64, 2>, const by: i64, right: list<i64, 2>) -> i64 {
    when all_valid(left) && all_valid(right) { return (left[0] - left[1]) * by + right[0] - right[1] }
}

fn quote_weighted(a: i64, b: i64) -> i64 {
    let seen = capture(weighted, [a, b], 100, [b, a])
    return seen.value
}

test two_lists_and_a_configuration { assert eval quote_weighted([5, 6], [2, _]) == [297, 396] }

# A captured call with no result.
fn check(prices: list<i64, 2>) {
    cache held: i64 = 0
    when all_valid(prices) { held = prices[1] // prices[0] }
}

fn quote_checked(bid: i64, ask: i64) -> bool {
    let seen = capture(check, [bid, ask])
    return modified_error(seen.error)
}

fn modified_error(e: error) -> bool {
    when modified(e) { return true }
}

test no_result { assert eval quote_checked([1, 0, 2], [10, 20, _]) == [_, true, _] }

# Inside a branch.
fn quote_branch(open: bool, bid: i64, ask: i64) -> i64 {
    return if open {
        let seen = capture(total, [bid, ask])
        seen.value
    } else { 0 }
}

test inside_a_branch { assert eval quote_branch([false, true, _], [1, _, 2], [10, _, _]) == [0, 11, 12] }

# A position that a `ref` result supplies, which moves between connections.
fn pick(go: bool, ref a: i64, ref b: i64) -> ref i64 {
    when modified(go) {
        if go { return b }
        return a
    }
}

fn quote_picked(go: bool, a: i64, b: i64, ask: i64) -> i64 {
    let seen = capture(total, [pick(go, a, b), ask])
    return seen.value
}

test a_position_by_reference {
    assert eval quote_picked([false, true, _], [1, _, 9], [2, _, 3], [10, _, _]) == [11, 12, 13]
}

# A rebound field of a rebound field, and a rebound tuple position.
struct Book {
    top: Quote
    size: i64
}

fn book_total(book: Book) -> i64 {
    when all_valid(book.top) && valid(book.size) { return (book.top.a + book.top.b) * book.size }
}

fn quote_book(book: Book, ask: i64) -> i64 {
    var r = book
    r.top.b = ask
    let seen = capture(book_total, r)
    return seen.value
}

test nested_rebound_field {
    assert eval quote_book([Book(top: Quote(a: 1, b: 2), size: 3), _], [10, 20]) == [33, 63]
}

fn pair_total(pair: tuple<i64, i64>) -> i64 {
    when all_valid(pair) { return pair[0] + pair[1] }
}

fn quote_pair(pair: tuple<i64, i64>, ask: i64) -> i64 {
    var r = pair
    r[1] = ask
    let seen = capture(pair_total, r)
    return seen.value
}

test rebound_tuple_position { assert eval quote_pair([(1, 2), (3, 2)], [10, 20]) == [11, 23] }

# A branch inside the captured graph that reads one position.
fn gated(open: bool, prices: list<i64, 2>) -> i64 {
    let ask = prices[1]
    return if open { ask } else { 0 }
}

fn quote_gated(open: bool, bid: i64, ask: i64) -> i64 {
    let seen = capture(gated, open, [bid, ask])
    return seen.value
}

test a_branch_inside_the_capture { assert eval quote_gated([false, true, _], [1, _, _], [10, _, 12]) == [0, 10, 12] }
"#;

/// ERR-7, EXPR-9, EXPR-15: "`capture` names a callable and gives it the
/// arguments its own call takes".
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn captured_lists_run_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("captured-lists");
    let file = write(&root, "probe.captured_list.hgl", SOURCE);
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 25 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
