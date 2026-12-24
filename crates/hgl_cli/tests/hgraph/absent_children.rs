//! ERR-14, TIME-1, TIME-9 (#2648) on the native hgraph target: a read of a
//! child that may be absent or not valid, and of a value that may not be read
//! whole, gives null where its place takes a `T?`, an `err` where it takes a
//! `result`, and fails with `value.unset_read` where it takes a T.

use super::{hgl_in, scratch, sdk_named, text, write};

/// #2258: a constant key or position that `all_valid` of a dictionary or an
/// unsized list does not show to be there takes the form of its place, as
/// `d[k]` does. A held child and one its own `valid` admits are read as before.
const ENTRIES: &str = r#"module demo.absent_children

const fn applied(f: const fn() -> f64) -> f64 => f()
const fn applied_nullable(f: const fn() -> f64?) -> f64? => f()
const fn total(d: dict<str, f64>) -> f64 {
    var sum = 0.0
    for key, value in d { sum += value }
    return sum
}

fn entry(d: dict<str, f64>) -> f64? { when all_valid(d) { return d["a"] } }
fn position(xs: list<f64>) -> f64? { when all_valid(xs) { return xs[3] } }
fn bound(d: dict<str, f64>) -> f64? {
    when all_valid(d) {
        let x = d["a"]
        return x
    }
}
fn typed(d: dict<str, f64>) -> f64? {
    when all_valid(d) {
        let x: f64? = d["a"]
        return x
    }
}
fn is_absent(d: dict<str, f64>) -> bool { when all_valid(d) { return d["a"] == null } }
fn failure(d: dict<str, f64>) -> str? {
    when all_valid(d) {
        let r: result<f64, error> = d["a"]
        if is_err(r) { return r.error.code }
        return "held"
    }
}
fn generic<T>(d: dict<str, T>) -> T? { when all_valid(d) { return d["a"] } }
fn plain(d: dict<str, f64>) -> f64 { when all_valid(d) { return d["a"] } }
fn guarded(d: dict<str, f64>) -> f64 { when valid(d["a"]) { return d["a"] } }
fn called(d: dict<str, f64>) -> f64 {
    when all_valid(d) { return (fn() -> f64 { return d["a"] + 1.0 })() }
}
fn given(d: dict<str, f64>) -> f64 {
    when all_valid(d) { return applied(fn() -> f64 { return d["a"] + total(d) }) }
}
fn given_position(xs: list<f64>) -> f64 {
    when all_valid(xs) { return applied(fn() -> f64 { return xs[0] }) }
}
fn given_nullable(d: dict<str, f64>) -> f64? {
    when all_valid(d) { return applied_nullable(fn() -> f64? { return d["a"] }) }
}
fn given_key(d: dict<str, f64>, key: str) -> f64? {
    when all_valid(d) && valid(key) {
        return applied_nullable(fn() -> f64? { return d[key] })
    }
}
fn packed<...As>(values: ...As) -> f64 {
    when all_valid(values[0]) { return applied(fn() -> f64 { return values[0]["a"] }) }
}
fn packed_once(d: dict<str, f64>) -> f64 => packed(d)

test a_nullable_place_gives_null {
    assert eval entry(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval position(xs: [[1.0]]) == [null]
    assert eval bound(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval typed(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval is_absent(d: [["b": 1.0], ["a": 2.0]]) == [true, false]
}
test a_generic_hook {
    assert eval generic(d: [["b": 1], ["a": 3]]) == [null, 3]
    assert eval generic(d: [["b": "x"]]) == [null]
}
test a_result_place_gives_the_error {
    assert eval failure(d: [["b": 1.0], ["a": 2.0]]) == ["value.unset_read", "held"]
}
test a_held_or_guarded_child {
    assert eval plain(d: [["a": 1.0]]) == [1.0]
    assert eval guarded(d: [["b": 1.0], ["a": 2.0]]) == [_, 2.0]
    assert eval called(d: [["a": 1.0]]) == [2.0]
}
test a_function_given_to_another {
    assert eval given(d: [["a": 1.0]]) == [2.0]
    assert eval given_position(xs: [[1.0]]) == [1.0]
    assert eval given_nullable(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval given_key(d: [["b": 1.0], ["a": 2.0]], key: ["a"]) == [null, 2.0]
    assert eval packed_once(d: [["a": 1.0]]) == [1.0]
}

struct Quote {
    bid: f64
    ask: f64
}
struct Lists {
    parts: list<f64>
    name: str
}
fn quoting(a: f64) -> atomic<Quote> { when { return Quote(bid: a, ask: a + 1.0) } }
fn collect(a: f64) -> rolling_window<f64, 3, 2> { when { return a } }
fn list_in_field(h: Lists) -> f64? { when all_valid(h.parts) { return h.parts[2] } }
fn entry_of_entry(d: dict<str, dict<str, f64>>) -> f64? { when all_valid(d["x"]) { return d["x"]["a"] } }
fn position_of_entry(d: dict<str, list<f64>>) -> f64? { when all_valid(d["x"]) { return d["x"][2] } }
fn entry_of_position(xs: list<dict<str, f64>, 1>) -> f64? { when all_valid(xs[0]) { return xs[0]["a"] } }
fn whole_entry(d: dict<str, dict<str, f64>>) -> bool { when all_valid(d) { return d["x"] == null } }
fn atomic_entry(d: dict<str, atomic<Quote>>) -> f64? {
    when all_valid(d) {
        let q: Quote? = d["a"]
        if q == null { return null }
        return q.bid
    }
}
fn atomic_member(d: dict<str, atomic<Quote>>) -> f64 { when all_valid(d) { return d["a"].bid } }
fn window_member(d: dict<str, rolling_window<f64, 3, 2>>) -> f64? {
    when all_valid(d) {
        let held: list<f64>? = d["a"]
        if held == null { return null }
        return d["a"][0]
    }
}
fn atomic_entry_after(d: dict<str, f64>) -> f64? => atomic_entry(map(quoting, d))
fn atomic_member_after(d: dict<str, f64>) -> f64 => atomic_member(map(quoting, d))
fn window_member_after(d: dict<str, f64>) -> f64? => window_member(map(collect, d))
fn proved(d: dict<str, f64>) -> f64 {
    when all_valid(d) {
        let x = d["a"]
        if x != null { return x + 1.0 }
        return -1.0
    }
}
fn proved_here(d: dict<str, f64>) -> f64 {
    when all_valid(d) {
        if d["a"] != null { return d["a"] + 1.0 }
        return -1.0
    }
}

test nested_parents {
    assert eval list_in_field(h: [Lists(parts: [1.0], name: "a"), Lists(parts: [1.0, 2.0, 3.0], name: "b")]) == [null, 3.0]
    assert eval entry_of_entry(d: [["x": ["b": 1.0]], ["x": ["a": 2.0]]]) == [null, 2.0]
    assert eval position_of_entry(d: [["x": [1.0]]]) == [null]
    assert eval entry_of_position(xs: [[["b": 1.0]], [["a": 2.0]]]) == [null, 2.0]
    assert eval whole_entry(d: [["y": ["b": 1.0]], ["x": ["b": 1.0]]]) == [true, false]
}
test an_atomic_or_a_window_entry {
    assert eval atomic_entry_after(d: [["b": 1.0], ["a": 3.0]]) == [null, 3.0]
    assert eval atomic_member_after(d: [["a": 3.0]]) == [3.0]
    assert eval window_member_after(d: [["a": 3.0], ["a": 4.0]]) == [null, 3.0]
}
test a_null_test_proves_the_child {
    assert eval proved(d: [["b": 1.0], ["a": 2.0]]) == [-1.0, 3.0]
    assert eval proved_here(d: [["b": 1.0], ["a": 2.0]]) == [-1.0, 3.0]
}
test an_absent_child_read_for_its_value {
    assert raises("value.unset_read") { eval plain(d: [["b": 1.0]]) }
    assert raises("value.unset_read") { eval atomic_member_after(d: [["b": 3.0]]) }
}
"#;

/// #2423: the body of a direct call reads such a child where and when its own
/// statement does, and not before the call (FN-14).
const CALLS: &str = r#"module demo.absent_children_in_a_call

fn nullable(d: dict<str, f64>) -> f64? {
    when all_valid(d) { return (fn() -> f64? { return d["a"] })() }
}
fn position(xs: list<f64>) -> f64? {
    when all_valid(xs) { return (fn() -> f64? { return xs[3] })() }
}
fn is_absent(d: dict<str, f64>) -> bool {
    when all_valid(d) { return (fn() -> bool { return d["a"] == null })() }
}
fn failure(d: dict<str, f64>) -> str? {
    when all_valid(d) {
        return (fn() -> str? {
            let r: result<f64, error> = d["a"]
            if is_err(r) { return r.error.code }
            return "held"
        })()
    }
}
fn nested(d: dict<str, f64>) -> f64? {
    when all_valid(d) {
        return (fn() -> f64? { return (fn() -> f64? { return d["a"] })() })()
    }
}
fn generic<T>(d: dict<str, T>) -> T? {
    when all_valid(d) { return (fn() -> T? { return d["a"] })() }
}
fn untaken(d: dict<str, f64>, go: bool) -> f64 {
    when all_valid(d) && valid(go) {
        return (fn() -> f64 {
            if go { return d["a"] }
            return 0.0
        })()
    }
}
fn plain(d: dict<str, f64>) -> f64 {
    when all_valid(d) { return (fn() -> f64 { return d["a"] })() }
}
fn guarded(d: dict<str, f64>) -> f64 {
    when valid(d["a"]) { return (fn() -> f64 { return d["a"] })() }
}

test the_form_of_the_place {
    assert eval nullable(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval position(xs: [[1.0]]) == [null]
    assert eval is_absent(d: [["b": 1.0], ["a": 2.0]]) == [true, false]
    assert eval failure(d: [["b": 1.0], ["a": 2.0]]) == ["value.unset_read", "held"]
    assert eval nested(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
}
test a_generic_hook {
    assert eval generic(d: [["b": 1], ["a": 3]]) == [null, 3]
}
test a_branch_not_taken_reads_nothing {
    assert eval untaken(d: [["b": 1.0]], go: [false]) == [0.0]
}
test a_held_or_guarded_child {
    assert eval plain(d: [["a": 1.0]]) == [1.0]
    assert eval guarded(d: [["b": 1.0], ["a": 2.0]]) == [_, 2.0]
}
test an_absent_child_read_for_its_value {
    assert raises("value.unset_read") { eval plain(d: [["b": 1.0]]) }
}

const fn total(d: dict<str, f64>) -> f64 {
    var sum = 0.0
    for key, value in d { sum += value }
    return sum
}
fn computed(d: dict<str, f64>, k: str) -> f64? {
    when all_valid(d) && valid(k) { return (fn() -> f64? { return d[k] })() }
}
const fn applied(f: const fn() -> f64) -> f64 => f()
fn both_given(d: dict<str, f64>) -> f64 {
    when all_valid(d) {
        return (fn() -> f64 {
            let child = applied(fn() -> f64 {
                let x: f64? = d["a"]
                if x != null { return x }
                return 10.0
            })
            let whole = applied(fn() -> f64 { return total(d) })
            return child + whole + total(d)
        })()
    }
}
fn both(d: dict<str, f64>) -> f64 {
    when all_valid(d) {
        return (fn() -> f64 {
            let child = (fn() -> f64 {
                let x: f64? = d["a"]
                if x != null { return x }
                return 10.0
            })()
            let whole = (fn() -> f64 { return total(d) })()
            return child + whole
        })()
    }
}
test a_key_known_when_it_runs {
    assert eval computed(d: [["b": 1.0], ["a": 2.0]], k: ["a"]) == [null, 2.0]
}
test a_child_and_the_whole_in_calls_of_a_call {
    assert eval both(d: [["b": 1.0], ["a": 2.0]]) == [11.0, 4.0]
    assert eval both_given(d: [["b": 1.0], ["a": 2.0]]) == [12.0, 6.0]
}
"#;

/// #2436: a child of a captured pack entry is read of the entry's endpoint, at
/// a constant key and at one known when it runs (FN-14, FN-19).
const PACKS: &str = r#"module demo.absent_children_of_a_pack

struct Tagged {
    amount: i64
    tag: i64?
}

const fn applied(f: const fn(str) -> f64) -> f64 => f("a")
const fn applied_nullable(f: const fn() -> f64?) -> f64? => f()
const fn total(d: dict<str, f64>) -> f64 {
    var sum = 0.0
    for key, value in d { sum += value }
    return sum
}

fn called<...As>(values: ...As) -> f64? {
    when all_valid(values[0]) { return (fn() -> f64? { return values[0]["a"] })() }
}
fn given<...As>(values: ...As) -> f64? {
    when all_valid(values[0]) { return applied_nullable(fn() -> f64? { return values[0]["a"] }) }
}
fn position<...As>(values: ...As) -> f64? {
    when all_valid(values[0]) { return (fn() -> f64? { return values[0][3] })() }
}
fn is_absent<...As>(values: ...As) -> bool {
    when all_valid(values[0]) { return (fn() -> bool { return values[0]["a"] == null })() }
}
fn plain<...As>(values: ...As) -> f64 {
    when all_valid(values[0]) { return (fn() -> f64 { return values[0]["a"] })() }
}
fn straight<...As>(values: ...As) -> f64? {
    when all_valid(values[0]) { return values[0]["a"] }
}
fn computed<...As>(values: ...As) -> f64 {
    when all_valid(values[0]) { return applied(fn(k: str) -> f64 { return values[0][k] }) }
}
fn computed_called<...As>(values: ...As) -> f64? {
    when all_valid(values[0]) && valid(values[1]) {
        return (fn() -> f64? { return values[0][values[1]] })()
    }
}
fn untaken<...As>(values: ...As) -> f64 {
    when all_valid(values[0]) {
        return (fn() -> f64 {
            if values[1] { return values[0]["a"] }
            return 0.0
        })()
    }
}
fn child_and_whole<...As>(values: ...As) -> f64 {
    when all_valid(values[0]) {
        return (fn() -> f64 {
            let x: f64? = values[0]["a"]
            if x != null { return x + total(values[0]) }
            return total(values[0])
        })()
    }
}
fn nested<...As>(values: ...As) -> f64? {
    when all_valid(values[0]) {
        return (fn() -> f64? { return (fn() -> f64? { return values[0]["a"] })() })()
    }
}
fn named<...As>(values: ...{As}) -> f64? {
    when all_valid(values["d"]) { return (fn() -> f64? { return values["d"]["a"] })() }
}
fn field<...As>(values: ...As) -> i64? {
    when all_valid(values[0]) { return (fn() -> i64? { return values[0].tag })() }
}
fn called_one(d: dict<str, f64>) -> f64? => called(d)
fn given_one(d: dict<str, f64>) -> f64? => given(d)
fn position_one(xs: list<f64>) -> f64? => position(xs)
fn is_absent_one(d: dict<str, f64>) -> bool => is_absent(d)
fn plain_one(d: dict<str, f64>) -> f64 => plain(d)
fn straight_one(d: dict<str, f64>) -> f64? => straight(d)
fn computed_one(d: dict<str, f64>) -> f64 => computed(d)
fn computed_called_one(d: dict<str, f64>, k: str) -> f64? => computed_called(d, k)
fn untaken_one(d: dict<str, f64>, go: bool) -> f64 => untaken(d, go)
fn child_and_whole_one(d: dict<str, f64>) -> f64 => child_and_whole(d)
fn homogeneous(values: ...dict<str, f64>) -> f64? {
    when all_valid(values[0]) { return (fn() -> f64? { return values[0]["a"] })() }
}
fn bound<...As>(values: ...As) -> f64? {
    when all_valid(values[0]) {
        return (fn() -> f64? {
            let x = values[0]["a"]
            return x
        })()
    }
}
fn both<...As>(values: ...As) -> f64 {
    when all_valid(values[0]) {
        return (fn() -> f64 {
            let child = (fn() -> f64 {
                let x: f64? = values[0]["a"]
                if x != null { return x }
                return 10.0
            })()
            let whole = (fn() -> f64 { return total(values[0]) })()
            return child + whole
        })()
    }
}
fn named_one(x: i64, d: dict<str, f64>) -> f64? => named(x: x, d: d)
fn field_one(x: Tagged) -> i64? => field(x)
fn homogeneous_one(d: dict<str, f64>) -> f64? => homogeneous(d)
fn bound_one(d: dict<str, f64>) -> f64? => bound(d)
fn both_one(d: dict<str, f64>) -> f64 => both(d)
fn nested_one(d: dict<str, f64>) -> f64? => nested(d)

test an_absent_constant_child {
    assert eval called_one(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval given_one(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval position_one(xs: [[1.0]]) == [null]
    assert eval is_absent_one(d: [["b": 1.0], ["a": 2.0]]) == [true, false]
    assert eval straight_one(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval nested_one(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval named_one(x: [1], d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval homogeneous_one(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
    assert eval bound_one(d: [["b": 1.0], ["a": 2.0]]) == [null, 2.0]
}
test an_absent_child_read_for_its_value {
    assert eval plain_one(d: [["a": 1.0]]) == [1.0]
    assert raises("value.unset_read") { eval plain_one(d: [["b": 1.0]]) }
}
test a_key_known_when_it_runs {
    assert eval computed_one(d: [["a": 2.0]]) == [2.0]
    assert eval computed_called_one(d: [["b": 1.0], ["a": 2.0]], k: ["a"]) == [null, 2.0]
}
test an_optional_field {
    assert eval field_one(x: [delta<Tagged>(amount: 1), delta<Tagged>(tag: delta<i64?>(value: 3))]) == [null, 3]
}
test a_branch_not_taken_reads_nothing {
    assert eval untaken_one(d: [["b": 1.0]], go: [false]) == [0.0]
}
test a_child_and_the_whole {
    assert eval child_and_whole_one(d: [["b": 1.0], ["a": 2.0]]) == [1.0, 4.0]
    assert eval both_one(d: [["b": 1.0], ["a": 2.0]]) == [11.0, 4.0]
}
"#;

/// #2403: a list or a dictionary read whole, a window and a delta take their
/// `T?` form beside `null` (ERR-15).
const WHOLE: &str = r#"module demo.whole_reads_and_null

struct Pair {
    left: i64
    right: i64
}

fn extend_with_gap(reading: i64) -> list<i64> {
    when {
        if reading == 0 { return [1, 2] }
        return delta<list<i64>>(updated: {3: reading})
    }
}
fn collect(reading: i64) -> rolling_window<i64, 3, 2> { when { return reading } }

fn gapped(v: list<i64>) -> bool { when { return v == null } }
fn gapped_not(v: list<i64>) -> bool { when { return v != null } }
fn gapped_left(v: list<i64>) -> bool { when { return null == v } }
fn short(v: rolling_window<i64, 3, 2>) -> bool { when valid(v) { return v == null } }
fn partial(d: dict<str, Pair>) -> bool { when { return d == null } }
fn quiet(a: i64, b: i64) -> bool { when valid(a) && valid(b) { return delta_value(b) == null } }
fn generic<T>(v: list<T>) -> bool { when { return v == null } }
fn proved(v: list<i64>) -> i64 {
    when {
        if v != null { 
            let held: list<i64> = v
            return held[0]
        }
        return -1
    }
}
fn gapped_after(x: i64) -> bool => gapped(extend_with_gap(x))
fn gapped_not_after(x: i64) -> bool => gapped_not(extend_with_gap(x))
fn gapped_left_after(x: i64) -> bool => gapped_left(extend_with_gap(x))
fn generic_after(x: i64) -> bool => generic(extend_with_gap(x))
fn proved_after(x: i64) -> i64 => proved(extend_with_gap(x))
fn short_after(x: i64) -> bool => short(collect(x))

test a_list_with_a_gap {
    assert eval gapped_after(x: [0, 5]) == [false, true]
    assert eval gapped_not_after(x: [0, 5]) == [true, false]
    assert eval gapped_left_after(x: [0, 5]) == [false, true]
    assert eval generic_after(x: [0, 5]) == [false, true]
    assert eval proved_after(x: [0, 5]) == [1, -1]
}
test a_window_below_its_minimum {
    assert eval short_after(x: [1, 2]) == [true, false]
}
test a_dictionary_with_a_partly_valid_entry {
    assert eval partial(d: [delta<dict<str, Pair>>(updated: {"a": delta<Pair>(left: 1)}), delta<dict<str, Pair>>(updated: {"a": delta<Pair>(right: 2)})]) == [true, false]
}
test a_delta {
    assert eval quiet(a: [1, 2], b: [3]) == [false, true]
}
"#;

/// #2608: under `all_valid` of its parent, an optional child that is not valid is
/// null at an index known when it runs too (TIME-9). One nothing admits, one
/// past the end and a dictionary's entry still fail.
const POSITIONS: &str = r#"module demo.optional_children_at_an_index

struct Book { tags: list<i64?, 2> }

const fn call(f: const fn() -> i64?) -> i64? => f()

fn fixed(xs: list<i64?, 2>, i: i64) -> i64? { when all_valid(xs) && valid(i) { return xs[i] } }
fn growing(xs: list<i64?>, i: i64) -> i64? { when all_valid(xs) && valid(i) { return xs[i] } }
fn growing_constant(xs: list<i64?>) -> i64? { when all_valid(xs) { return xs[0] } }
fn bound(xs: list<i64?, 2>, i: i64) -> i64? {
    when all_valid(xs) && valid(i) {
        let x = xs[i]
        return x
    }
}
fn is_null(xs: list<i64?, 2>, i: i64) -> bool { when all_valid(xs) && valid(i) { return xs[i] == null } }
fn bound_is_null(xs: list<i64?, 2>, i: i64) -> bool {
    when all_valid(xs) && valid(i) {
        let x = xs[i]
        return x == null
    }
}
fn result_place(xs: list<i64?, 2>, i: i64) -> bool {
    when all_valid(xs) && valid(i) {
        let r: result<i64?, error> = xs[i]
        return is_ok(r)
    }
}
fn generic<T>(xs: list<T, 2>, i: i64) -> T { when all_valid(xs) && valid(i) { return xs[i] } }
fn generic_is_null<T>(xs: list<T, 2>, i: i64) -> bool { when all_valid(xs) && valid(i) { return xs[i] == null } }
fn generic_one(xs: list<i64?, 2>, i: i64) -> i64? => generic(xs, i)
fn generic_is_null_one(xs: list<i64?, 2>, i: i64) -> bool => generic_is_null(xs, i)
fn unadmitted_generic_one(xs: list<i64?, 2>, i: i64) -> bool => unadmitted_generic(xs, i)
fn in_field(b: Book, i: i64) -> i64? { when all_valid(b.tags) && valid(i) { return b.tags[i] } }
fn in_a_call(xs: list<i64?, 2>, i: i64) -> i64? {
    when all_valid(xs) && valid(i) { return (fn() -> i64? { return xs[i] })() }
}
fn given(xs: list<i64?, 2>, i: i64) -> i64? {
    when all_valid(xs) && valid(i) { return call(fn() -> i64? { return xs[i] }) }
}
fn atomic_child(xs: list<atomic<i64?>, 2>, i: i64) -> bool { when all_valid(xs) && valid(i) { return xs[i] == null } }

fn unadmitted(xs: list<i64?, 2>, i: i64) -> i64? { when { return xs[i] } }
fn unadmitted_generic<T>(xs: list<T, 2>, i: i64) -> bool { when { return xs[i] == null } }
fn unadmitted_guard(xs: list<i64?, 2>, i: i64) -> i64? {
    when {
        if all_valid(xs) { return 1 }
        return xs[i]
    }
}
fn guarded(xs: list<i64?, 2>, i: i64) -> i64? {
    when {
        if all_valid(xs) { return xs[i] }
        return -1
    }
}
fn is_valid(xs: list<i64?, 2>, i: i64) -> bool { when all_valid(xs) && valid(i) { return valid(xs[i]) } }
fn entry(d: dict<str, i64?>, k: str) -> i64? { when all_valid(d) && valid(k) { return d[k] } }
fn clearing(a: i64) -> i64? {
    inject out
    when { if a < 0 { invalidate(out) } else { return a } }
}
fn cleared(d: dict<str, i64>, k: str) -> i64? => entry(map(clearing, d), k)

test an_unset_position_is_null {
    assert eval fixed(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)}), delta<list<i64?, 2>>(updated: {1: delta<i64?>(value: 4)})], i: [1]) == [null, 4]
    assert eval growing(xs: [delta<list<i64?>>(updated: {1: delta<i64?>(value: 1)})], i: [0]) == [null]
    assert eval growing_constant(xs: [delta<list<i64?>>(updated: {1: delta<i64?>(value: 1)})]) == [null]
    assert eval bound(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) == [null]
    assert eval is_null(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1, 0]) == [true, false]
    assert eval bound_is_null(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1, 0]) == [true, false]
    assert eval result_place(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) == [true]
    assert eval in_field(b: [delta<Book>(tags: delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)}))], i: [1]) == [null]
    assert eval guarded(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) == [null]
}
test a_generic_hook {
    assert eval generic_one(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) == [null]
    assert eval generic_is_null_one(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) == [true]
}
test an_anonymous_function {
    assert eval in_a_call(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) == [null]
    assert eval given(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) == [null]
}
test an_atomic_child {
    assert eval atomic_child(xs: [delta<list<atomic<i64?>, 2>>(updated: {0: 1})], i: [1, 0]) == [true, false]
}
test what_all_valid_does_not_admit {
    assert raises("value.unset_read") { eval unadmitted(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) }
    assert raises("value.unset_read") { eval unadmitted_generic_one(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)})], i: [1]) }
}
test what_the_collection_does_not_hold {
    assert raises("value.unset_read") { eval growing(xs: [[1]], i: [3]) }
    assert raises("value.unset_read") { eval entry(d: [{"a": 1}], k: ["b"]) }
    assert raises("value.unset_read") { eval cleared(d: [{"a": 1, "b": -1}], k: ["b"]) }
}
test valid_tells_unset_from_null {
    assert eval is_valid(xs: [delta<list<i64?, 2>>(updated: {0: delta<i64?>(value: 1)}), delta<list<i64?, 2>>(updated: {1: delta<i64?>()})], i: [1]) == [false, true]
}
"#;

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_child_that_may_be_absent_takes_the_form_of_its_place_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("absent-children");
    let files = [
        ("absent_children.hgl", ENTRIES),
        ("absent_children_in_a_call.hgl", CALLS),
        ("absent_children_of_a_pack.hgl", PACKS),
        ("whole_reads_and_null.hgl", WHOLE),
        ("optional_children_at_an_index.hgl", POSITIONS),
    ]
    .map(|(name, source)| write(&root, name, source));
    let mut arguments = vec!["test"];
    arguments.extend(files.iter().map(String::as_str));
    arguments.extend(["--target", "hgraph"]);
    let output = hgl_in(&arguments, &[], &[]);
    let stdout = text(&output.stdout);
    assert!(output.status.success(), "{stdout}{}", text(&output.stderr));
    assert!(
        stdout.ends_with("executable cases: 33 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
