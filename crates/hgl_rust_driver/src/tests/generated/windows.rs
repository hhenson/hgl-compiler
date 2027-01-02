//! Rolling windows between nodes, by the record that both targets give.

use super::*;

/// FN-3, UNIT-7, ERR-17, EXPR-2: a graph that gives a window compiles where a
/// default can end it early, a generic node takes its bounds from the call, and
/// an ordinary list is indexed and counted as a window is.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn windows_and_lists_compile_in_the_other_places() {
    let source = "module m
fn held<const N: i64>(x: i64) -> rolling_window<i64, N, 1> { when { return x } }
fn aged(x: i64) -> rolling_window<i64, 5us, 0us> { when { return x } }
const fn step() -> i64 => 1 + 1
const fn offset(x: i64, by: i64 = step()) -> i64 => x + by
fn counted(x: i64) -> rolling_window<i64, 3, 1> => held<3>(offset(x))
fn timed(x: i64) -> rolling_window<i64, 5us, 0us> => aged(offset(x))
fn first(w: rolling_window<i64, 3, 1>) -> i64 { when all_valid(w) { return w[0] } }
fn last(w: rolling_window<i64, 5us, 0us>) -> i64 {
    when modified(w) { if all_valid(w) { return getitem_(key: len(w) - 1, container: w) } }
}
fn both(x: i64) -> i64 => first(counted(x)) + last(timed(x))
const fn nth(values: list<i64>, i: i64) -> i64 => values[i] * len(values)
fn nothing(x: i64) -> i64 => x
test runs { eval both([1, 2]) }
test plain { eval nothing([1]) }
";
    let directory = scratch();
    // Compile both modules in one workspace so the engine is built only once.
    let made = record(
        directory.path(),
        &[("m.hgl", source), ("windows.hgl", ARRIVALS)],
    );
    let (plain, arrivals) = made.split_once("test windows::arrivals\n").unwrap();
    assert!(arrivals.ends_with("passed\n"), "{arrivals}");
    // At 6us the first value leaves the duration window. The exit at 7us
    // empties it, and `last` publishes nothing.
    assert_eq!(
        plain,
        "target hgl-rust\n\
         test m::runs\neval 15\ncell 0 6\ncell 1 7\ncell 6 7\nended\npassed\n\
         test m::plain\neval 16\ncell 0 1\nended\npassed\n"
    );
}

/// TIME-7, TYPE-11. Run the same windows passed on as hgraph: an exit and another wake
/// give no arrival.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_window_passes_on_what_arrived() {
    let source = hgl_test_paths::fixture!(
        "crates/hgl_cli/tests/hgraph/fixtures/outputs/demo.passed_windows.hgl"
    );
    record(scratch().path(), &[("demo.passed_windows.hgl", source)]);
}

/// TYPE-9, TYPE-11, TIME-7, TIME-9, END-9, ERR-14. A window that is a field of a struct or an
/// entry of a dictionary, by count, by duration and of a nullable value. The forms with a
/// struct are those of `demo.passed_on`, which hgraph runs.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_window_in_a_part_takes_and_gives_arrivals() {
    record(scratch().path(), &[("parts.hgl", PARTS)]);
}

/// TST-14, TIME-1, TYPE-9, TYPE-11. The program of the test before this one checks, and the
/// target writes it. Each window that is read as a child has its guard.
#[test]
fn a_window_in_a_part_is_written() {
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, PARTS).unwrap();
    assert_eq!(unwritten(&file), Ok(Vec::new()));
}

/// END-3, END-9, ERR-14, MAP-2. Compare independent windows, windows owned by
/// each member and a window sampled by a member joining on an exit.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn changes_match_the_baseline() {
    let source = hgl_test_paths::fixture!("runtime/rust/tests/baseline/windows.hgl");
    let baseline = hgl_test_paths::fixture!("runtime/rust/tests/baseline/hgraph.txt");
    let mut expected = String::from("target hgl-rust");
    for case in baseline.split("\ntest ") {
        if case.starts_with("bench.windows::") {
            expected.push_str("\ntest ");
            expected.push_str(case.trim_end());
        }
    }
    expected.push('\n');
    one_record_on_both_targets(source, &expected);
}

/// TST-16, FN-11, FN-12, TIME-7, TYPE-11. The trace omits exits, the
/// lifted reader waits for the minimum, and a rewrite replaces one arrival.
const ARRIVALS: &str = "module windows
fn pair(x: i64) -> rolling_window<i64, 2> { when { return x } }
fn recent(x: i64) -> rolling_window<i64, 2us, 0us> { when { return x } }
fn size(x: i64) -> i64 => len(pair(x))
const fn total(xs: list<i64>) -> i64 => xs[0] + xs[1]
fn sums(x: i64) -> i64 => total(pair(x))
fn read(w: rolling_window<i64, 2>) -> i64 { when all_valid(w) { return w[0] } }
fn timed(w: rolling_window<i64, 2us, 0us>) -> i64 { when all_valid(w) { return len(w) } }
fn own(x: i64) -> rolling_window<i64, 2, 1> {
    inject out
    when { out = x
        let held: list<i64> = out
        return held[0] + x }
}
fn own_time(x: i64) -> rolling_window<i64, 2us, 0us> {
    inject out
    when { out = x
        return out[0] + x }
}
# TIME-3, END-9. The first arrival expires just as the entry disappears.
fn on_loss(x: i64) -> rolling_window<i64, 2us, 0us> {
    inject out
    when valid([]) {
        if valid(x) { return x }
        out = 9
    }
}
fn watched(book: dict<i64, i64>) -> rolling_window<i64, 2us, 0us> => on_loss(book[1])
# EXPR-2, TIME-7. The index rewrites out after the list has been read.
fn indexed(x: i64) -> rolling_window<i64, 2, 1> {
    inject out
    when {
        out = x
        return out[if x > 0 {
            out = 7
            0
        } else { -1 }]
    }
}
struct Quote { price: i64 }
fn maybe(x: i64) -> rolling_window<i64?, 2, 1> { when { return if x > 0 { x } else { null } } }
fn sets(x: i64) -> rolling_window<set<i64>, 2, 1> { when { return {x, x} } }
fn lists(x: i64) -> rolling_window<list<i64>, 2, 1> { when { return [x] } }
fn dicts(x: i64) -> rolling_window<dict<i64, i64>, 2, 1> { when { return {x: x} } }
fn pairs(x: i64) -> rolling_window<tuple<i64, i64>, 2, 1> { when { return (x, x) } }
fn quotes(x: i64) -> rolling_window<Quote, 2us, 0us> { when { return Quote(price: x) } }
fn snapshots(x: i64) -> i64 =>
    len(maybe(x)) + len(sets(x)) + len(lists(x)) + len(dicts(x)) + len(pairs(x)) + len(quotes(x))
test arrivals {
    assert eval snapshots([0, 2]) == [6, 12, _, 11]
    assert eval pair([2, _, 5]) == [2, _, 5]
    assert eval recent([2, 4, _, 7]) == [2, 4, _, 7]
    assert eval read([2, _, 5, 6]) == [_, _, 2, 5]
    assert eval timed([2, 4, _, 7]) == [1, 2, _, 2, 1]
    assert eval size([2, _, 5]) == [_, _, 2]
    assert eval sums([2, 5, 6]) == [_, 7, 11]
    assert eval own([2, 5, 6]) == [4, 9, 15]
    assert eval own_time([2, 5, _, 6]) == [4, 9, _, 15]
    assert eval watched([{1: 4}, _, _, {:}]) == [4, _, _, 9]
    assert eval indexed([3, -2]) == [3, -2]
}
";

/// What `a_window_in_a_part_takes_and_gives_arrivals` runs.
const PARTS: &str = "module parts
struct Recent { prices: rolling_window<i64, 3, 1> }
struct Kept { recent: Recent }
fn collect(price: i64) -> rolling_window<i64, 3, 1> { when { return price } }
fn keep(r: Recent) -> Kept {
    inject out
    when all_valid(r) { out.recent = r }
}
fn held(kept: Kept) -> i64 {
    when valid(kept.recent.prices) { return 100 * len(kept.recent.prices) + kept.recent.prices[0] }
}
fn kept_prices(price: i64) -> i64 => held(keep(Recent(prices: collect(price))))
fn from_field(r: Recent) -> rolling_window<i64, 3, 1> { when valid(r.prices) { return r.prices } }
fn into_field(poke: i64, w: rolling_window<i64, 3, 1>) -> Recent {
    inject out
    when { out.prices = w }
}
fn through_fields(poke: i64, price: i64) -> rolling_window<i64, 3, 1> =>
    from_field(into_field(poke, collect(price)))
test a_field {
    assert eval kept_prices([1, 2, 3, 4]) == [101, 201, 301, 302]
    # Another wake brings no arrival.
    assert eval through_fields(poke: [1, 2, _], price: [4, _, 5]) == [4, _, 5]
}

fn into_entry(id: i64, w: rolling_window<i64, 3, 1>) -> dict<i64, rolling_window<i64, 3, 1>> {
    inject out
    when { out[id] = w }
}
fn of_entry(d: dict<i64, rolling_window<i64, 3, 1>>) -> rolling_window<i64, 3, 1> {
    when valid(d[0]) {
        let w = d[0]
        return w
    }
}
fn through_entries(id: i64, price: i64) -> rolling_window<i64, 3, 1> =>
    of_entry(into_entry(id, collect(price)))
test an_entry {
    assert eval through_entries(id: [0, _, 1, 0, _], price: [4, 5, 6, _, 7]) == [4, 5, _, _, 7]
}

struct Maybe { prices: rolling_window<i64?, 3, 1> }
fn into_maybe(price: i64?) -> Maybe {
    inject out
    when { out.prices = price }
}
fn from_maybe(m: Maybe) -> rolling_window<i64?, 3, 1> { when valid(m.prices) { return m.prices } }
fn through_maybe(price: i64?) -> rolling_window<i64?, 3, 1> => from_maybe(into_maybe(price))
test a_null_that_arrived {
    assert eval through_maybe([4, null, 5]) == [4, null, 5]
}

enum Side { buy, sell }
struct Sides { sides: rolling_window<Side?, 3, 1> }
fn into_sides(side: Side?) -> Sides {
    inject out
    when { out.sides = side }
}
fn from_sides(s: Sides) -> rolling_window<Side?, 3, 1> { when valid(s.sides) { return s.sides } }
fn through_sides(side: Side?) -> rolling_window<Side?, 3, 1> => from_sides(into_sides(side))
test a_member_that_arrived {
    assert eval through_sides([Side.buy, null, Side.sell]) == [Side.buy, null, Side.sell]
}

struct Aged { prices: rolling_window<i64, 2us, 0us> }
fn age(price: i64) -> Aged {
    inject out
    when { out.prices = price }
}
fn aged_field(a: Aged) -> i64 {
    when valid(a.prices) {
        if all_valid(a.prices) { return 100 * len(a.prices) + a.prices[0] }
        return 0
    }
}
fn from_aged(a: Aged) -> rolling_window<i64, 2us, 0us> { when valid(a.prices) { return a.prices } }
fn ages(price: i64) -> i64 => aged_field(age(price))
fn through_ages(price: i64) -> rolling_window<i64, 2us, 0us> => from_aged(age(price))
test a_field_of_a_duration {
    assert eval ages([4, 7, _, 9]) == [104, 204, _, 207, 109, _, 0]
    assert eval through_ages([4, _, _, _, 5]) == [4, _, _, _, 5]
}

fn age_by(id: i64, price: i64) -> dict<i64, rolling_window<i64, 2us, 0us>> {
    inject out
    when { out[id] = price }
}
fn aged_entry(d: dict<i64, rolling_window<i64, 2us, 0us>>) -> i64 {
    when valid(d[0]) {
        if all_valid(d[0]) { return 100 * len(d[0]) + d[0][0] }
        return 0
    }
}
fn aged(w: rolling_window<i64, 2us, 0us>) -> i64 {
    when {
        if all_valid(w) { return 100 * len(w) + w[0] }
        return 0
    }
}
fn read_entry(id: i64, price: i64) -> i64 => aged_entry(age_by(id, price))
fn followed_entry(id: i64, price: i64) -> i64 => aged(age_by(id, price)[0])
test an_entry_of_a_duration {
    assert eval read_entry(id: [0], price: [4, 7, _, 9]) == [104, 204, _, 207, 109, _, 0]
    assert eval followed_entry(id: [0], price: [4, 7, _, 9]) == [104, 204, _, 207, 109, _, 0]
}
";
