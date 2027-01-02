//! A slice of a pack declared by position, `xs[1:]` (FN-19d;
//! hgl-compiler#2936): a pack whose keys count from 0 again, whose entries
//! are the parameter pack's own. `slices` has the slice of a value.
//!
//! A source with `#!` comments says what is reported of each line, and
//! nothing else is (`common::marked`).

use super::common::marked;

#[track_caller]
fn check(text: &str) {
    marked(&[("m.hgl", text)]);
}

/// Conditions 1 and 3: a slice is given to a call or bound with `let`, has
/// slices of its own, is read by position and looped over, and may be empty.
#[test]
fn a_slice_of_a_pack_is_a_pack() {
    check(
        r#"module m
const fn total(values: ...i64) -> i64 {
    var sum = 0
    for value in values { sum += value }
    return sum
}
const fn after_first(values: ...i64) -> i64 => total(...values[1:])
const fn bound(values: ...i64) -> i64 {
    let rest = values[1:]
    let again = rest
    return total(...rest) + again[0] + rest[::-1][0] + values[1:][-1] + total(9, ...rest[1:])
}
const fn looped(values: ...i64) -> i64 {
    let rest = values[1:]
    var sum = 0
    for value in values[::-1] { sum += value }
    for value in rest { sum += value }
    return sum
}
const fn captured(values: ...i64) -> i64 {
    let rest = values[1:]
    return (fn(x: i64) => x + rest[0] + total(...rest))(1)
}
const fn used() -> i64 => after_first() + after_first(1, 2, 3) + bound(1, 2) + looped(1, 2) + captured(1, 2)
"#,
    );
}

/// Condition 1: each entry keeps its type, in the order of the walk, and a
/// position is one of the slice's.
#[test]
fn an_entry_of_a_slice_keeps_its_type() {
    check(
        r#"module m
const fn pair(name: str, price: f64) -> f64 => price
const fn rest<...Ts>(xs: ...Ts) -> f64 => pair(...xs[1:])
const fn last<...Ts>(xs: ...Ts) -> str {
    let turned = xs[::-1]
    return turned[0]
}
const fn second(xs: ...i64) -> i64 => xs[1:][1]
const fn accepted() -> f64 {
    let word = last(1, "a")
    let number = second(1, 2, 3)
    return rest(1, "a", 2.0)
}
const fn order() -> f64 => rest(1, 2.0, "a") #! type/type.mismatch EXPR-5; type/type.mismatch EXPR-5
const fn another() -> str => last("a", 1) #! type/type.mismatch EXPR-5
const fn outside() -> i64 => second(1, 2) #! type/pack.name GEN-17
"#,
    );
}

/// Condition 2: the ends and the step are constants, as a key is, and a
/// constant step of 0 rejects (EXPR-35, condition 4).
#[test]
fn the_parts_of_a_pack_slice_are_constants() {
    check(
        r#"module m
const ONE: i64 = 1
const fn total(values: ...i64) -> i64 => 0
const fn constant(values: ...i64) -> i64 => total(...values[ONE:-9223372036854775808:9223372036854775807])
const fn by_value(n: i64, values: ...i64) -> i64 => total(...values[n:]) #! type/type.mismatch FN-19d
const fn by_call(values: ...i64) -> i64 {
    let rest = values[total():] #! type/type.mismatch FN-19d
    return rest[0]
}
const fn by_name(values: ...i64) -> i64 => values["a":][0] #! type/type.mismatch EXPR-5
const fn still(values: ...i64) -> i64 => total(...values[::0]) #! type/slice.step EXPR-35
const fn stepped<const N: i64>(values: ...i64) -> i64 => total(...values[::N])
const fn instance() -> i64 => constant(1) + stepped<2>(1, 2)
const fn still_instance() -> i64 => stepped<0>(1, 2) #! type/slice.step EXPR-35
"#,
    );
}

/// Condition 5: no other pack has a slice. FN-19: and a slice, as a pack, is
/// no ordinary value.
#[test]
fn no_other_pack_has_a_slice_and_a_slice_is_no_value() {
    check(
        r#"module m
const fn total(values: ...i64) -> i64 => 0
const fn named<...Ps, R>(f: const fn(...{Ps}) -> R, args: ...{Ps}) -> R => f(...args[1:]) #! type/type.mismatch FN-19d
const fn returned(values: ...i64) -> list<i64> => values[1:] #! type/type.mismatch FN-19
const fn bound(values: ...i64) -> list<i64> {
    let rest = values[1:]
    return rest #! type/type.mismatch FN-19
}
const fn argument(values: ...i64) -> i64 => total(values[1:]) #! type/type.mismatch FN-19
"#,
    );
}

/// Condition 4, GEN-7a: a guard on a slice's entry joins with one on the
/// pack's own only where both name one input (TIME-4).
#[test]
fn a_guard_on_a_slice_joins_only_the_same_input() {
    check(
        r#"module m
struct Quote { bid: i64 }
fn own(xs: ...i64) -> i64 {
    when valid([]) {
        if valid(xs[1:][0]) || valid(xs[1]) { return xs[1] }
    }
}
fn first(xs: ...i64) -> i64 {
    when valid([]) {
        if valid(xs[0:1][0]) || valid(xs[0]) { return xs[0] }
    }
}
fn apart(xs: ...i64) -> i64 {
    when valid([]) {
        if valid(xs[1:][0]) || valid(xs[0]) { return xs[0] }
    }
}
fn chosen<const K: i64>(xs: ...i64) -> i64 {
    when valid([]) {
        if valid(xs[1:][K]) || valid(xs[1]) { return xs[1] }
    }
}
fn child<...Ts>(qs: ...Ts) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || valid(qs[1].bid) { return qs[1].bid }
    }
}
fn child_apart<...Ts>(qs: ...Ts) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || valid(qs[0].bid) { return qs[0].bid }
    }
}
fn use_own(a: i64, b: i64) -> i64 => own(a, b)
fn use_first(a: i64, b: i64) -> i64 => first(a, b)
fn use_apart(a: i64, b: i64) -> i64 => apart(a, b) #! phase/payload.unguarded TIME-4
fn chosen_same(a: i64, b: i64, c: i64) -> i64 => chosen<0>(a, b, c)
fn chosen_apart(a: i64, b: i64, c: i64) -> i64 => chosen<1>(a, b, c) #! phase/payload.unguarded TIME-4
fn use_child(a: Quote, b: Quote) -> i64 => child(a, b)
fn use_child_apart(a: Quote, b: Quote) -> i64 => child_apart(a, b) #! phase/payload.unguarded TIME-1
"#,
    );
}

/// TIME-1, GEN-7a: so do guards on a child of the entry. The entries of
/// `...Row` have one type, so the direct guard knows its field, where that of
/// the slice waits for the instance. Another field is no guard on this one.
#[test]
fn a_guard_on_a_child_of_a_slice_joins_only_the_same_child() {
    check(
        r#"module m
enum Side { buy, sell }
struct Quote {
    bid: i64
    ask: i64
}
struct Row {
    legs: list<Quote, 2>
    sides: dict<Side, i64>
    names: dict<str, i64>
}
fn child(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || valid(qs[1].bid) { return qs[1].bid }
    }
}
fn turned(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1].bid) || valid(qs[1:][0].bid) { return qs[1].bid }
    }
}
fn apart(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || valid(qs[0].bid) { return qs[0].bid }
    }
}
fn three(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1].bid) || valid(qs[1:][0].bid) || valid(qs[::-1][0].bid) { return qs[1].bid }
    }
}
fn each(qs: ...Quote) -> i64 {
    when valid([]) {
        if all_valid(qs[1:][0]) || valid(qs[1].bid) { return qs[1].bid }
    }
}
fn each_apart(qs: ...Quote) -> i64 {
    when valid([]) {
        if all_valid(qs[1:][0]) || valid(qs[0].bid) { return qs[0].bid }
    }
}
fn whole(rows: ...Row) -> i64 {
    when valid([]) {
        if all_valid(rows[1:][0].legs[0]) || all_valid(rows[1].legs[0]) {
            let leg = rows[1].legs[0]
            return leg.ask
        }
    }
}
fn other_field(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].ask) || valid(qs[1].bid) { return qs[1].bid } #! phase/payload.unguarded TIME-1
    }
}
fn deep(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1:][0].legs[-1].bid) || valid(rows[1].legs[1].bid) { return rows[1].legs[1].bid }
        if valid(rows[1:][0].sides[.sell]) || valid(rows[1].sides[.sell]) { return rows[1].sides[.sell] }
        if valid(rows[1:][0].names["a"]) || valid(rows[1].names["a"]) { return rows[1].names["a"] }
    }
}
fn other_leg(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1:][0].legs[0].bid) || valid(rows[1].legs[1].bid) { return rows[1].legs[1].bid } #! phase/payload.unguarded TIME-1
    }
}
fn other_key(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1:][0].sides[.buy]) || valid(rows[1].sides[.sell]) { return rows[1].sides[.sell] } #! phase/payload.unguarded TIME-1
    }
}
fn accepted(a: Quote, b: Quote, c: Row, d: Row) -> i64 {
    return child(a, b) + turned(a, b) + three(a, b) + each(a, b) + deep(c, d) + whole(c, d)
}
fn use_apart(a: Quote, b: Quote) -> i64 => apart(a, b) #! phase/payload.unguarded TIME-1
fn use_each_apart(a: Quote, b: Quote) -> i64 => each_apart(a, b) #! phase/payload.unguarded TIME-1
fn use_three(a: Quote, b: Quote, c: Quote) -> i64 => three(a, b, c) #! phase/payload.unguarded TIME-1
"#,
    );
}

/// TIME-1, TIME-4, GEN-7a: a guard on a child of a slice's entry says which
/// child, and only the entry waits for the instance. A position is told by the
/// size of its collection where that is known, and a dictionary's key is itself.
#[test]
fn only_the_entry_of_a_slice_waits_for_the_instance() {
    check(
        r#"module m
struct Quote {
    bid: i64
    ask: i64
}
struct Row {
    legs: list<Quote, 2>
    pair: tuple<i64, i64>
    ticks: dict<i64, i64>
}
fn parent(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || all_valid(qs[1]) { return qs[1].bid }
        if all_valid(qs[1]) || valid(qs[1:][0].bid) { return qs[1].bid }
    }
}
fn parent_apart(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || all_valid(qs[0]) { return qs[0].bid }
    }
}
fn parent_other(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || all_valid(qs[1]) { return qs[1].ask } #! phase/payload.unguarded TIME-1
    }
}
fn deep_parent(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1:][0].legs[-1].bid) || all_valid(rows[1].legs[1]) { return rows[1].legs[1].bid }
        if all_valid(rows[1:][0].legs[-1]) || valid(rows[1].legs[1].bid) { return rows[1].legs[1].bid }
    }
}
fn lone(qs: ...Quote) -> i64 {
    when valid(qs[1:][0].bid) { return qs[1].bid }
}
fn lone_other(qs: ...Quote) -> i64 {
    when valid(qs[1:][0].ask) { return qs[1].bid } #! phase/payload.unguarded TIME-1
}
fn lone_whole(rows: ...Row) -> i64 {
    when all_valid(rows[1:][0].legs[-1]) {
        let leg = rows[1].legs[1]
        return leg.ask
    }
}
fn last(rows: ...Row) -> i64 {
    when valid([]) {
        if all_valid(rows[1:][0].legs[-1]) || all_valid(rows[1].legs[1]) {
            let leg = rows[1].legs[1]
            return leg.ask
        }
        if valid(rows[1:][0].pair[-2]) || valid(rows[1].pair[0]) { return rows[1].pair[0] }
        if valid(rows[1:][0].ticks[-1]) || valid(rows[1].ticks[-1]) { return rows[1].ticks[-1] }
    }
}
fn first(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1:][0].legs[-1].bid) || valid(rows[1].legs[0].bid) { return rows[1].legs[0].bid } #! phase/payload.unguarded TIME-1
    }
}
fn first_of_pair(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1:][0].pair[-1]) || valid(rows[1].pair[0]) { return rows[1].pair[0] } #! phase/payload.unguarded TIME-1
    }
}
fn other_tick(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1:][0].ticks[-1]) || valid(rows[1].ticks[1]) { return rows[1].ticks[1] } #! phase/payload.unguarded TIME-1
    }
}
fn sized<const N: i64>(xs: ...list<i64, N>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][-1]) || valid(xs[1][1]) { return xs[1][1] }
    }
}
fn chosen<const K: i64>(rows: ...Row) -> i64 {
    when valid(rows[1:][0].legs[K].bid) { return rows[1].legs[1].bid }
}
fn by_the_slice(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || valid(qs[1].bid) { return qs[1:][0].bid }
        if valid(qs[1:][0].bid) || all_valid(qs[1]) { return qs[1:][0].bid }
    }
}
fn two_slices(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || valid(qs[::-1][0].bid) { return qs[1].bid }
    }
}
fn accepted(a: Quote, b: Quote, c: Row, d: Row) -> i64 {
    return parent(a, b) + deep_parent(c, d) + lone(a, b) + lone_whole(c, d) + last(c, d) + by_the_slice(a, b) + two_slices(a, b)
}
fn of_sizes(a: list<i64, 2>, b: list<i64, 2>, c: Row, d: Row) -> i64 => sized(a, b) + chosen<1>(c, d) + chosen<-1>(c, d)
fn use_parent(a: Quote, b: Quote) -> i64 => parent_apart(a, b) #! phase/payload.unguarded TIME-1
fn use_sized(a: list<i64, 3>, b: list<i64, 3>) -> i64 => sized(a, b) #! phase/payload.unguarded TIME-1
fn use_chosen(c: Row, d: Row) -> i64 => chosen<0>(c, d) #! phase/payload.unguarded TIME-1
fn use_two(a: Quote, b: Quote, c: Quote) -> i64 => two_slices(a, b, c) #! phase/payload.unguarded TIME-1
"#,
    );
}

/// TIME-1, TIME-4: a read through a slice is of one child too, and that its
/// entry is valid admits none. One read whole needs its own `all_valid`.
#[test]
fn a_read_through_a_slice_needs_a_guard_on_its_child() {
    check(
        r#"module m
struct Quote {
    bid: i64
    ask: i64
}
struct Row {
    legs: list<Quote, 2>
    prices: list<i64>
    kept: atomic<Quote>
}
fn sibling(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0].bid) || valid(qs[1].bid) { return qs[1:][0].ask } #! phase/payload.unguarded TIME-1
        if valid(qs[1].bid) { return qs[1:][0].ask } #! phase/payload.unguarded TIME-1
    }
}
fn entry_only(qs: ...Quote) -> i64 {
    when valid([]) {
        if valid(qs[1:][0]) { return qs[1:][0].ask } #! phase/payload.unguarded TIME-1
    }
}
fn by_name(qs: ...Quote) -> i64 {
    when valid(qs[1].bid) {
        let row = qs[1:][0]
        let ask = qs[1:][0].ask
        return row.bid + ask #! phase/payload.unguarded TIME-1
    }
}
fn ticked(qs: ...Quote) -> delta<i64> {
    when valid(qs[1].bid) { return delta_value(qs[1:][0].ask) } #! phase/payload.unguarded TIME-1
}
fn whole(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1].legs[1]) {
            var leg = rows[1:][0].legs[1] #! phase/payload.unguarded TIME-1
            return leg.ask
        }
        if all_valid(rows[1].legs) {
            var leg = rows[1:][0].legs[1] #! phase/payload.unguarded TIME-1
            return leg.ask
        }
        if all_valid(rows[1].legs[0]) {
            var leg = rows[1:][0].legs[-1] #! phase/payload.unguarded TIME-1
            return leg.ask
        }
    }
}
fn whole_direct(rows: ...Row) -> i64 {
    when valid([]) {
        if valid(rows[1:][0].legs[0]) {
            var leg = rows[1].legs[0] #! phase/payload.unguarded TIME-1
            return leg.ask
        }
    }
}
fn admitted(rows: ...Row) -> i64 {
    when valid([]) {
        if all_valid(rows[1].legs[1]) {
            var leg = rows[1:][0].legs[-1]
            return leg.ask + rows[1:][0].legs[1].bid
        }
        if all_valid(rows[1:][0].legs[0]) {
            var leg = rows[1].legs[0]
            var same = rows[1:][0].legs[-2]
            return leg.ask + same.ask
        }
        if all_valid(rows[1:][0].legs[0]) || all_valid(rows[1].legs[-2]) {
            var leg = rows[1].legs[0]
            return leg.ask
        }
        if valid(rows[1].prices) && valid(rows[1].kept) {
            var prices = rows[1:][0].prices
            var kept = rows[1:][0].kept
            return kept.bid + rows[1:][0].kept.ask
        }
    }
}
fn each_child(qs: ...Quote) -> i64 {
    when valid([]) {
        if all_valid(qs[1]) || all_valid(qs[1:][0]) { return qs[1:][0].bid + qs[1:][0].ask }
        if valid(qs[1].bid) { return qs[::-1][0].bid }
    }
}
fn chosen<const K: i64>(qs: ...Quote) -> i64 {
    when valid(qs[K].bid) { return qs[1:][0].bid }
}
fn accepted(a: Quote, b: Quote, c: Row, d: Row) -> i64 {
    return admitted(c, d) + each_child(a, b) + chosen<1>(a, b)
}
fn apart(a: Quote, b: Quote, c: Quote) -> i64 => each_child(a, b, c) #! phase/payload.unguarded TIME-1
fn chosen_apart(a: Quote, b: Quote) -> i64 => chosen<0>(a, b) #! phase/payload.unguarded TIME-1
"#,
    );
}

/// GEN-7a, TIME-4: one instance has one N, for every step of a path where a
/// guard through a slice meets one on the pack's own entry.
#[test]
fn a_join_through_a_slice_needs_one_length_for_the_whole_path() {
    check(
        r#"module m
struct Quote {
    bid: i64
    ask: i64
}
fn apart<const N: i64>(xs: ...list<list<Quote, N>, N>) -> i64 {
    when valid([]) {
        if all_valid(xs[1:][0][1][2]) || all_valid(xs[1][-2][-2]) { return xs[1][-2][-2].bid } #! phase/payload.unguarded TIME-1
    }
}
fn apart_child<const N: i64>(xs: ...list<list<i64, N>, N>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][1][2]) || valid(xs[1][-2][-2]) { return xs[1][-2][-2] } #! phase/payload.unguarded TIME-1
    }
}
fn apart_parent<const N: i64>(xs: ...list<list<i64, N>, N>) -> i64 {
    when valid([]) {
        if all_valid(xs[1:][0][1]) || valid(xs[1][-2][3]) { return xs[1][-2][3] } #! phase/payload.unguarded TIME-1
    }
}
fn same<const N: i64>(xs: ...list<list<Quote, N>, N>) -> i64 {
    when valid([]) {
        if all_valid(xs[1:][0][1][2]) || all_valid(xs[1][-2][-1]) { return xs[1][-2][-1].bid }
    }
}
fn two<const N: i64, const M: i64>(xs: ...list<list<Quote, N>, M>) -> i64 {
    when valid([]) {
        if all_valid(xs[1:][0][1][2]) || all_valid(xs[1][-2][-2]) { return xs[1][-2][-2].bid }
    }
}
fn use_same(a: list<list<Quote, 3>, 3>, b: list<list<Quote, 3>, 3>) -> i64 => same(a, b)
fn use_two(a: list<list<Quote, 4>, 3>, b: list<list<Quote, 4>, 3>) -> i64 => two(a, b)
fn use_other(a: list<list<Quote, 4>, 4>, b: list<list<Quote, 4>, 4>) -> i64 => same(a, b) #! phase/payload.unguarded TIME-1
"#,
    );
}

/// GEN-7a: a generic position waits for the instance in a read through a
/// slice as it does in a guard.
#[test]
fn a_generic_position_of_a_read_through_a_slice_waits() {
    check(
        r#"module m
struct Quote {
    bid: i64
    ask: i64
}
fn ticked<const K: i64>(xs: ...list<i64, 2>) -> delta<i64> {
    when valid([]) {
        if valid(xs[1][1]) { return delta_value(xs[1:][0][K]) }
    }
}
fn read<const K: i64>(xs: ...list<i64, 2>) -> i64 {
    when valid([]) {
        if valid(xs[1][1]) { return xs[1:][0][K] }
    }
}
fn whole<const K: i64>(xs: ...list<Quote, 2>) -> i64 {
    when valid([]) {
        if all_valid(xs[1][1]) {
            var leg = xs[1:][0][K]
            return leg.bid
        }
    }
}
fn whole_valid<const K: i64>(xs: ...list<Quote, 2>) -> i64 {
    when valid([]) {
        if valid(xs[1][1]) {
            var leg = xs[1:][0][K] #! phase/payload.unguarded TIME-1
            return leg.bid
        }
    }
}
fn last(a: list<i64, 2>, b: list<i64, 2>) -> delta<i64> => ticked<1>(a, b)
fn from_end(a: list<i64, 2>, b: list<i64, 2>) -> delta<i64> => ticked<-1>(a, b)
fn first(a: list<i64, 2>, b: list<i64, 2>) -> delta<i64> => ticked<0>(a, b) #! phase/payload.unguarded TIME-1
fn reads(a: list<i64, 2>, b: list<i64, 2>) -> i64 => read<1>(a, b) + read<-1>(a, b)
fn read_first(a: list<i64, 2>, b: list<i64, 2>) -> i64 => read<0>(a, b) #! phase/payload.unguarded TIME-1
fn wholes(a: list<Quote, 2>, b: list<Quote, 2>) -> i64 => whole<1>(a, b) + whole<-1>(a, b)
fn whole_first(a: list<Quote, 2>, b: list<Quote, 2>) -> i64 => whole<0>(a, b) #! phase/payload.unguarded TIME-1
"#,
    );
}

/// Condition 4: in a hook a slice lends the inputs and reads none. An entry
/// that is read is admitted as the pack's own is (TIME-1, TIME-4), whichever
/// way it is named, and so are its children.
#[test]
fn a_pack_slice_in_a_hook_lends_its_inputs() {
    check(
        r#"module m
struct Quote {
    bid: f64
    ask: f64
}
native const fn ready(xs: ...endpoint<i64>) -> i64
const fn total(values: ...i64) -> i64 => 0
fn lends(xs: ...i64) -> i64 {
    when modified(xs[0]) {
        let rest = xs[1:]
        return ready(...rest) + ready(...xs[1:])
    }
}
fn named(xs: ...i64) -> i64 {
    when valid(xs[1:][0]) {
        let rest = xs[1:]
        return xs[1] + rest[0] + total(...xs[1:2])
    }
}
fn child(quotes: ...Quote) -> f64 {
    when valid(quotes[1:][0].bid) { return quotes[1].bid }
}
fn unadmitted(xs: ...i64) -> i64 {
    when valid(xs[0]) { return xs[1:][0] }
}
fn spread(xs: ...i64) -> i64 {
    when valid(xs[1]) { return total(...xs[1:]) }
}
fn other_child(quotes: ...Quote) -> f64 {
    when valid(quotes[1:][0].bid) { return quotes[1:][0].ask } #! phase/payload.unguarded TIME-1
}
fn whole(xs: ...i64) -> bool {
    when { return valid(xs[1:]) } #! phase/endpoint.argument TIME-9
}
fn started(xs: ...i64) -> i64 {
    start {
        let one = xs[1:][0]
        let two: i64 = one #! phase/input.lifecycle TIME-5
    }
    when { return 1 }
}
fn loops(xs: ...i64) -> i64 {
    when valid(xs[1]) {
        var sum = 0
        for x in xs[1:2] { sum += x }
        for x in xs[2:1] { sum += x }
        return sum
    }
}
fn loops_bound(xs: ...i64) -> i64 {
    when valid(xs[1]) && valid(xs[2]) {
        let rest = xs[1:]
        var sum = 0
        for x in rest[::-1] { sum += x }
        return sum
    }
}
fn unadmitted_loop(xs: ...i64) -> i64 {
    when valid(xs[0]) {
        var sum = 0
        for x in xs[1:] { sum += x }
        return sum
    }
}
fn accepted(a: i64, b: i64, q: Quote) -> f64 {
    let some = lends(a, b) + named(a, b) + spread(a, b) + loops(a, b, a) + loops_bound(a, b, a)
    return child(q, q)
}
fn rejected(a: i64, b: i64) -> i64 => unadmitted(a, b) #! phase/payload.unguarded TIME-4
fn rejected_loop(a: i64, b: i64) -> i64 => unadmitted_loop(a, b, a) #! phase/payload.unguarded TIME-4
fn rejected_spread(a: i64, b: i64) -> i64 => spread(a, b, a) #! phase/payload.unguarded TIME-4
fn wrong_origin(xs: ...i64) -> i64 {
    when valid(xs[1:][0]) { return xs[0] }
}
fn rejected_origin(a: i64, b: i64) -> i64 => wrong_origin(a, b) #! phase/payload.unguarded TIME-4
"#,
    );
}

/// In a graph a slice of a pack gives its connections on, and makes no node:
/// it is no slice of a connection (GEN-21h).
#[test]
fn a_pack_slice_in_a_graph_gives_its_connections_on() {
    check(
        r#"module m
fn sum(a: i64, b: i64) -> i64 => a + b
fn rest(xs: ...i64) -> i64 {
    let last = xs[-2:]
    return sum(...xs[1:]) + last[0]
}
fn graph(a: i64, b: i64) -> i64 => rest(a, b, a)
"#,
    );
}

/// FN-19d, TIME-1, GEN-7a: the written signs cannot override the positions
/// in a fixed row or require two different lengths for the same N.
#[test]
fn sliced_guards_join_at_the_typed_positions() {
    check(
        r#"module m
fn apart(xs: ...list<i64, 2>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][0]) || valid(xs[1:][0][-1]) { return xs[1:][0][0] } #! phase/payload.unguarded TIME-1
    }
}
fn repeated<const N: i64>(xs: ...list<list<i64, N>, N>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][1][2]) || valid(xs[1:][0][-2][-2]) { return xs[1:][0][-2][-2] } #! phase/payload.unguarded TIME-1
    }
}
fn same(xs: ...list<i64, 2>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][0]) || valid(xs[1:][0][-2]) { return xs[1:][0][0] }
    }
}
fn accepted(a: list<i64, 2>, b: list<i64, 2>) -> i64 => same(a, b)
"#,
    );
}

/// TIME-1, TIME-4, GEN-7a: the read and both guards must name the same
/// child at one length, including when the read takes the whole payload.
#[test]
fn sliced_guards_constrain_the_read_at_the_same_length() {
    check(
        r#"module m
struct Quote {
    bid: i64
    ask: i64
}
fn apart<const N: i64>(xs: ...list<Quote, N>) -> i64 {
    when valid([]) {
        if all_valid(xs[1:][0][1]) || all_valid(xs[1][-2]) {
            var leg = xs[1:][0][2] #! phase/payload.unguarded TIME-1
            return leg.bid
        }
    }
}
fn apart_child<const N: i64>(xs: ...list<Quote, N>) -> i64 {
    when valid([]) {
        if valid(xs[1][-2].bid) || all_valid(xs[1:][0][1]) {
            return xs[1:][0][2].bid #! phase/payload.unguarded TIME-1
        }
    }
}
fn repeated<const N: i64>(xs: ...list<list<i64, N>, N>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][1][2]) || valid(xs[1][-2][2]) {
            return xs[1:][0][1][-2] #! phase/payload.unguarded TIME-1
        }
    }
}
fn same<const N: i64>(xs: ...list<Quote, N>) -> i64 {
    when valid([]) {
        if all_valid(xs[1:][0][1]) || all_valid(xs[1][-2]) {
            var leg = xs[1:][0][1]
            return leg.bid
        }
        if valid(xs[1][-2].bid) || all_valid(xs[1:][0][1]) {
            return xs[1:][0][1].bid
        }
    }
}
fn accepted(a: list<Quote, 3>, b: list<Quote, 3>) -> i64 => same(a, b)
fn rejected(a: list<Quote, 4>, b: list<Quote, 4>) -> i64 => same(a, b) #! phase/payload.unguarded TIME-1; phase/payload.unguarded TIME-1
"#,
    );
}

/// FN-19d, GEN-7a: each path fixes one position and waits for the other.
/// Fitting checks both occurrences of K against their fixed positions.
#[test]
fn sliced_guards_combine_positions_across_steps() {
    check(
        r#"module m
fn crossed<const K: i64>(xs: ...list<list<i64, 2>, 2>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][K][1]) || valid(xs[1:][0][1][K]) { return xs[1:][0][1][1] }
        if valid(xs[1:][0][1][K]) || valid(xs[1:][0][K][1]) { return xs[1][1][1] }
    }
}
fn accepted(a: list<list<i64, 2>, 2>, b: list<list<i64, 2>, 2>) -> i64 => crossed<1>(a, b) + crossed<-1>(a, b)
fn rejected(a: list<list<i64, 2>, 2>, b: list<list<i64, 2>, 2>) -> i64 => crossed<0>(a, b) #! phase/payload.unguarded TIME-1; phase/payload.unguarded TIME-1
"#,
    );
}

/// FN-19d, GEN-7a, TIME-1, TIME-4: a leading pack hides the type at `[1]`,
/// but the other guard names the same tuple element from the end. Its
/// nested lengths still have to agree with the read at declaration.
#[test]
fn sliced_guards_keep_the_shape_at_the_known_end_of_a_tuple() {
    check(
        r#"module m
fn trailing<...Ts, const N: i64>(xs: ...tuple<...Ts, list<list<i64, N>, N>>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][1][1][2]) || valid(xs[1][-1][1][2]) {
            return xs[1][-1][-2][-2] #! phase/payload.unguarded TIME-1
        }
    }
}
fn nested<...Ts, ...Us>(xs: ...tuple<...Ts, tuple<i64, ...Us, i64>>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][1][0]) || valid(xs[1][-1][0]) {
            return xs[1][-1][-1] #! phase/payload.unguarded TIME-1
        }
    }
}
fn leading<...Ts, const N: i64>(xs: ...tuple<list<list<i64, N>, N>, ...Ts>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][-2][1][2]) || valid(xs[1][0][1][2]) {
            return xs[1][0][-2][-2] #! phase/payload.unguarded TIME-1
        }
    }
}
fn same<...Ts, const N: i64>(xs: ...tuple<...Ts, list<list<i64, N>, N>>) -> i64 {
    when valid([]) {
        if valid(xs[1:][0][1][1][2]) || valid(xs[1][-1][1][2]) {
            return xs[1][-1][-2][-1]
        }
    }
}
fn accepts(row: tuple<str, list<list<i64, 3>, 3>>) -> i64 => same(row, row)
fn rejects(row: tuple<str, list<list<i64, 4>, 4>>) -> i64 => same(row, row) #! phase/payload.unguarded TIME-1
"#,
    );
}

/// FN-19 and TIME-4: an alias names the same input and guard, with its
/// original key and child path.
#[test]
fn aliases_preserve_direct_pack_entry_guards() {
    check(
        r#"module m
fn scalar(parts: ...i64) -> i64 {
    when valid([]) {
        let first = parts
        let copy = first
        if valid(copy[0]) { return parts[0] }
    }
}
fn wrong_entry(parts: ...i64) -> i64 {
    when valid([]) {
        let copy = parts
        if valid(copy[0]) { return parts[1] } #! phase/payload.unguarded TIME-4
    }
}
fn wrong_child(parts: ...list<i64, 2>) -> i64 {
    when valid([]) {
        let copy = parts
        if valid(copy[0][1]) { return parts[0][0] } #! phase/payload.unguarded TIME-1
    }
}
fn relay(parts: ...i64) -> i64 => scalar(...parts)
fn used(a: i64) -> i64 => scalar(a) + relay(a)
"#,
    );
}

/// TIME-4 and END-3: a different entry's tick does not admit this delta.
#[test]
fn a_pack_delta_needs_its_own_entry_guard() {
    check(
        r#"module m
fn wrong(items: ...i64) -> i64 {
    when valid([]) {
        if modified(items[1]) { return delta_value(items[0]) } #! phase/payload.unguarded TIME-4
    }
}
fn unguarded(items: ...i64) -> i64 {
    when valid([]) { return delta_value(items[0]) } #! phase/payload.unguarded TIME-4
}
"#,
    );
}
