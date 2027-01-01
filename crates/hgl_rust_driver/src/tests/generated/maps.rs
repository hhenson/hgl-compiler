//! `map` over dictionaries, by the record that both targets give, in the other places
//! of one, and by how many evaluations it costs.

use super::*;

/// The generated file of `module m`.
const MODULE: &str = "crates/m/src/lib.rs";

/// Lets a probe call the graph `name` of `module m`.
fn publish(output: &mut Output, name: &str) {
    let text = &mut emitted(output, MODULE).text;
    let private = format!("\nfn {name}(");
    assert!(text.contains(&private), "{text}");
    *text = text.replacen(&private, &format!("\npub fn {name}("), 1);
}

/// MAP-2, MAP-5, MAP-7, MAP-8, MAP-10, END-5, ERR-1: a member for each key with state of
/// its own, what all members share, keys that come and go, also in one cycle, a member
/// that gives nothing yet and one that fails, an empty dictionary, and two dictionaries.
/// The test `maps_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn maps_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/maps.hgl"),
        include_str!("../../../tests/goldens/maps.txt"),
    );
}

/// The other places of one: an input that a member gives on as it is (MAP-10), the key
/// (MAP-9), a value function and an operator (FN-6), settings and what a function written
/// in place captures (FN-14), a `map` of a `map`, in a branch and in a member (TIME-2),
/// an argument that no member reads (TIME-2.3), and a callback whose graph fails as it is
/// built, with no member (FN-9, ERR-17).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn maps_compile_in_the_other_places() {
    let source = "module m
fn doubled(x: i64) -> i64 { when valid(x) { return x * 2 } }
fn same(x: i64) -> i64 => x
fn key_of(key: str, x: i64) -> str => key
fn first(x: i64, ignored: i64) -> i64 => x
fn plus(a: i64, b: i64) -> i64 => a + b
const fn twice(x: i64) -> i64 => x * 2
fn above(x: i64, const low: i64) -> i64 { when valid(x) { if x > low { return x } } }
fn row(x: i64) -> dict<i64, i64> {
    inject out
    when valid(x) { out[x] = x }
}
fn total(book: dict<i64, i64>) -> i64 {
    when {
        var sum = 0
        for k, x in book { sum += x }
        return sum
    }
}
const fn zero() -> i64 => 0
const fn bad() -> i64 => 1 // zero()
fn shifted(x: i64, const by: i64 = bad()) -> i64 => x + by

fn sames(xs: dict<str, i64>) -> dict<str, i64> => map(same, xs)
fn shares(xs: dict<str, i64>, y: i64) -> dict<str, i64> => map(fn(x: i64) => y, xs)
fn keys_of(xs: dict<str, i64>) -> dict<str, str> => map(key_of, xs)
fn ones(xs: dict<str, i64>) -> dict<str, i64> => map(fn(x: i64) => 1, xs)
fn twices(xs: dict<str, i64>) -> dict<str, i64> => map(twice, xs)
fn adds(xs: dict<str, i64>, y: i64) -> dict<str, i64> => map(add_, xs, y)
fn labels(xs: dict<str, i64>, const label: str) -> dict<str, str> =>
    map(fn(x: i64) => if x > 1 { label } else { \"one\" }, xs)
fn highs(xs: dict<str, i64>, const low: i64) -> dict<str, i64> => map(fn(x: i64) => above(x, low), xs)
fn chosen(xs: dict<str, i64>, on: bool) -> dict<str, i64> =>
    map(fn(x: i64) => if on { doubled(x) } else { x }, xs)
fn chained(xs: dict<str, i64>) -> dict<str, i64> => map(doubled, map(doubled, xs))
fn varied(xs: dict<str, i64>, y: i64) -> dict<str, i64> {
    var last = y
    last = last + 1
    let made = map(plus, xs, last)
    last = y
    return map(plus, made, last)
}
fn in_a_member(xs: dict<str, i64>) -> dict<str, i64> =>
    map(fn(x: i64) => total(map(doubled, row(x))), xs)
fn in_a_branch(on: bool, x: i64) -> i64 => if on { total(map(doubled, row(x))) } else { x }
fn var_in_a_branch(on: bool, x: i64) -> i64 {
    var last = x
    if on { last = total(map(plus, row(x), last)) }
    return last
}
fn unread(xs: dict<str, i64>, y: i64) -> dict<str, i64> => map(first, xs, 7 // y)
fn broken(xs: dict<str, i64>) -> dict<str, i64> => map(shifted, xs)

test given_on {
    assert eval sames([{\"a\": 1}, {\"a\": 2, \"b\": 3}]) == [{\"a\": 1}, {\"a\": 2, \"b\": 3}]
    assert eval sames([_, _]) == [_, _]
    assert eval shares([{\"a\": 1}, _, {\"b\": 3}], [5, 6, _]) == [{\"a\": 5}, {\"a\": 6}, {\"b\": 6}]
    assert eval keys_of([{\"a\": 1}, delta<dict<str, i64>>(updated: {\"a\": 2, \"b\": 3})])
        == [{\"a\": \"a\"}, delta<dict<str, str>>(updated: {\"b\": \"b\"})]
    assert eval ones([{\"a\": 1}, {\"b\": 2}]) == [{\"a\": 1}, {\"b\": 1}]
}
test callbacks {
    assert eval twices([{\"a\": 1}]) == [{\"a\": 2}]
    assert eval adds([{\"a\": 1}], [3]) == [{\"a\": 4}]
    assert eval labels([{\"a\": 1, \"b\": 2}], \"n\") == [{\"a\": \"one\", \"b\": \"n\"}]
    assert eval highs([{\"a\": 1, \"b\": 9}], 5) == [{\"b\": 9}]
    assert eval chosen([{\"a\": 1}, _], [true, false]) == [{\"a\": 2}, {\"a\": 1}]
}
test places {
    assert eval chained([{\"a\": 1}]) == [{\"a\": 4}]
    assert eval varied([{\"a\": 1}], [3]) == [{\"a\": 8}]
    assert eval in_a_member([{\"a\": 1}, {\"a\": 2}]) == [{\"a\": 2}, {\"a\": 6}]
    assert eval in_a_branch([true, false, true], [1, 2, _]) == [2, 2, 4]
    assert eval var_in_a_branch([true, false], [3, _]) == [6, 3]
}
test failures {
    assert eval unread([{\"a\": 1}], [1]) == [{\"a\": 1}]
    assert raises(\"numeric.division_by_zero\") { eval unread([{\"a\": 1}], [0]) }
    assert raises(\"numeric.division_by_zero\") { eval broken([{:}]) }
}
";
    let directory = scratch();
    record(directory.path(), &[("m.hgl", source)]);
}

/// MAP-7, TIME-3: of a thousand members a cycle evaluates those that have something new:
/// one for one changed key, all for what they share, and none where neither ticks.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_cycle_evaluates_the_members_with_something_new() {
    let source = "module m
fn scaled(x: i64, by: i64) -> i64 { when valid(x) && valid(by) { return x * by } }
fn all(xs: dict<i64, i64>, by: i64) -> dict<i64, i64> => map(scaled, xs, by)
test wired { assert eval all([{1: 2}], [3]) == [{1: 6}] }
";
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), source).output;
    count_evaluations(&mut output, MODULE, "fn scaled(");
    // The program calls the graph by itself, with a dictionary of its own.
    publish(&mut output, "all");
    run_probe(
        directory.path(),
        &mut output,
        include_str!("../../../tests/goldens/maps_probe.rs"),
    );
}

/// ERR-7, ERR-8, MAP-7: a member that fails ends the whole `map` that a `capture` holds.
/// The error names the member and the operation, the members that were due still publish,
/// and the next input starts every member fresh. The transpiler writes no `capture` yet,
/// so the program puts the generated graph in one.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_captured_map_restarts_with_fresh_members() {
    let source = "module m
fn portion(x: i64) -> i64 {
    state n: i64 = 0
    when valid(x) {
        n += 1
        return n * 100 + 12 // x
    }
}
fn portions(xs: dict<i64, i64>) -> dict<i64, i64> => map(portion, xs)
test wired { assert eval portions([{1: 2}]) == [{1: 106}] }
";
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), source).output;
    publish(&mut output, "portions");
    run_probe(
        directory.path(),
        &mut output,
        include_str!("../../../tests/goldens/maps_capture_probe.rs"),
    );
}

/// What its README says of the pricing example runs on both targets: the prices of `map`,
/// and a source that counts (SOURCE-1).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_pricing_example_runs_what_its_readme_says() {
    let example = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../examples/pricing");
    let source = fs::read_to_string(example.join("pricing.hgl")).unwrap();
    let directory = scratch();
    // Other tests of the file may still wait for this target.
    let (_, record) = ran(directory.path(), &[("pricing.hgl", &source)]);
    for name in [
        "one_skew_moves_every_instrument",
        "each_request_has_the_next_number",
    ] {
        let test = format!("test examples.pricing::{name}\n");
        let (_, ours) = record.split_once(&test).unwrap();
        let ours = ours.split("test ").next().unwrap();
        assert!(ours.ends_with("\npassed\n"), "{record}");
    }
}
