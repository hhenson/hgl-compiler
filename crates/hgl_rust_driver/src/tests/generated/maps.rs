//! `map` over dictionaries, by the record that both targets give, in the other places
//! of one, and by how many evaluations it costs.

use super::*;

/// END-4, CTRL-13, MAP-5, MAP-10. Run the SDK fixtures with the Rust target too.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn maps_wait_for_a_dictionary_on_both_targets() {
    record(
        scratch().path(),
        &[
            (
                "demo.map_after_loss.hgl",
                hgl_test_paths::fixture!(
                    "crates/hgl_cli/tests/hgraph/fixtures/map_children/demo.map_after_loss.hgl"
                ),
            ),
            (
                "demo.map_before_publication.hgl",
                hgl_test_paths::fixture!(
                    "crates/hgl_cli/tests/hgraph/fixtures/map_children/demo.map_before_publication.hgl"
                ),
            ),
        ],
    );
}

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
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/maps.hgl"),
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/maps.txt"),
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

/// MAP-2, MAP-5, MAP-8, MAP-10: over a set, with `keys`, with `.left` and over three
/// dictionaries, with structs, tuples, fixed lists and collections as entries, results
/// and shared inputs, and of a function with no result. The test `map_forms_on_the_sdk`
/// of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn map_forms_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/map_forms.hgl"),
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/map_forms.txt"),
    );
}

/// MAP-6, MAP-7, MAP-9, MAP-10, TYPE-16: over lists that grow and shrink, with state by
/// position, the position, a shared input and each join. The test `map_lists_on_the_sdk`
/// of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn maps_over_lists_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/map_lists.hgl"),
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/map_lists.txt"),
    );
}

/// TYPE-10, TYPE-16e, TYPE-16f, TIME-1, TIME-7, FN-12, CTRL-13: a list that grows as the
/// input and the result of a node, in a lifted call and from a branch. The test
/// `lists_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn lists_have_one_record_on_both_targets() {
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/lists.hgl"),
        include_str!("../../../tests/goldens/lists.txt"),
    );
}

/// The other places of these forms: what a member gives on as it is, a captured struct and
/// a literal set of keys (FN-14), in a branch and in a member, and a graph that fails as it
/// is built and gives such a dictionary (ERR-17).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn map_forms_compile_in_the_other_places() {
    let source = "module m
struct Quote {
    bid: i64
    ask: i64
}
fn same(x: i64) -> i64 => x
fn same_quote(q: Quote) -> Quote => q
fn same_pair(xs: list<i64, 2>) -> list<i64, 2> => xs
fn same_set(xs: set<i64>) -> set<i64> => xs
fn the_book(x: i64, book: dict<str, i64>) -> dict<str, i64> => book
fn seen(x: i64) -> set<i64> { when { return {x, x + 1} } }
fn pair(x: i64) -> list<i64, 2> { when { return [x, x * 2] } }
fn size(xs: set<i64>) -> i64 { when { return len(xs) } }
fn entries(xs: dict<str, i64>) -> i64 { when { return len(xs) } }
fn total(xs: dict<i64, i64>) -> i64 {
    when {
        var sum = 0
        for k, x in xs { sum += x }
        return sum
    }
}
const fn zero() -> i64 => 0
const fn bad() -> i64 => 1 // zero()
fn shifted(x: i64, const by: i64 = bad()) -> set<i64> => seen(x + by)

fn quotes(xs: dict<str, Quote>) -> dict<str, Quote> => map(same_quote, xs)
fn swapped(xs: dict<str, Quote>, q: Quote) -> dict<str, Quote> =>
    map(fn(own: Quote) => Quote(bid: own.ask, ask: q.bid), xs)
fn seconds(xs: dict<str, i64>) -> dict<str, i64> =>
    map(fn(both: list<i64, 2>) => both[1], map(same_pair, map(pair, xs)))
fn sets(xs: dict<str, i64>) -> dict<str, i64> => map(size, map(same_set, map(seen, xs)))
fn books(xs: dict<str, i64>, book: dict<str, i64>) -> dict<str, i64> =>
    map(entries, map(the_book, xs, book))
fn only_a(xs: dict<str, i64>) -> dict<str, i64> => map{keys: {\"a\",}}(same, xs)
fn in_a_member(xs: dict<str, i64>) -> dict<str, i64> => map(fn(x: i64) => total(map(same, seen(x))), xs)
fn in_a_branch(on: bool, x: i64) -> i64 => if on { total(map(same, seen(x))) } else { x }
fn broken(xs: dict<str, i64>) -> dict<str, i64> => map(size, map(shifted, xs))

test given_on {
    assert eval quotes([{\"a\": Quote(bid: 1, ask: 2)}]) == [{\"a\": Quote(bid: 1, ask: 2)}]
    assert eval swapped([{\"a\": Quote(bid: 1, ask: 2)}], [Quote(bid: 5, ask: 6)])
        == [{\"a\": Quote(bid: 2, ask: 5)}]
    assert eval seconds([{\"a\": 4}, {\"a\": 5}]) == [{\"a\": 8}, {\"a\": 10}]
    assert eval sets([{\"a\": 4}]) == [{\"a\": 2}]
    assert eval books([{\"a\": 4}, _], [{\"x\": 1}, delta<dict<str, i64>>(updated: {\"y\": 2})])
        == [{\"a\": 1}, {\"a\": 2}]
}
test places {
    assert eval only_a([{\"a\": 1, \"b\": 2}]) == [{\"a\": 1}]
    assert eval in_a_member([{\"a\": 1}, {\"a\": 4}]) == [{\"a\": 3}, {\"a\": 9}]
    assert eval in_a_branch([true, false, true], [1, 7, _]) == [3, 7, 15]
}
test failures {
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
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/maps_probe.rs"),
    );
}

/// FN-14, CTRL-7: a branch in a function given to `map` or `reduce` takes a `let` of the
/// graph around it. The suite `captures` of `hgl_cli` runs the same file on hgraph. Here
/// the two cases with an ordinary `let` in the graph are not run: see the test after this.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_branch_takes_a_captured_let() {
    let source = hgl_test_paths::fixture!(
        "crates/hgl_cli/tests/hgraph/fixtures/captures/review.branch_lets.hgl"
    );
    let directory = scratch();
    let (status, record) = ran(directory.path(), &[("review.branch_lets.hgl", source)]);
    assert_eq!(
        format!("{status:?}"),
        format!("{:?}", ExitCode::from(EXIT_FAILED))
    );
    let reduced = "test review.branch_lets::a_reduced_branch\n";
    let (_, reduced) = record.split_once(reduced).expect(&record);
    let reduced = reduced.split("test ").next().unwrap();
    assert!(reduced.ends_with("\npassed\n"), "{record}");
}

/// EXPR-3. The target does not write a `let` of an ordinary value in a graph yet (#5310),
/// which two of the three cases have. The change that writes it takes them off here.
#[test]
fn an_ordinary_let_in_a_graph_is_refused() {
    let file = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../hgl_cli/tests/hgraph/fixtures/captures/review.branch_lets.hgl");
    let refused = unwritten(&file).unwrap_or_else(|text| panic!("{text}"));
    let names: Vec<_> = refused.iter().map(|(test, _)| test.as_str()).collect();
    assert_eq!(
        names,
        [
            "review.branch_lets::a_mapped_branch",
            "review.branch_lets::a_mapped_switch"
        ]
    );
    for (_, reason) in &refused {
        assert!(
            reason.contains("an ordinary statement in a graph"),
            "{reason}"
        );
    }
}

/// The tests of the pricing example that its README says run on both targets.
const PRICED: [&str; 5] = [
    "one_skew_moves_every_instrument",
    "an_instrument_without_a_skew_keeps_its_mid",
    "each_request_has_the_next_number",
    "a_zero_price_gives_no_count",
    "the_displayed_depth_is_given_as_it_changes",
];

/// The pricing example checks, and the target writes those tests. This needs no Cargo, so it
/// runs with a change that breaks the example (#5400).
#[test]
fn the_pricing_example_is_written_as_its_readme_says() {
    let example = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../examples/pricing");
    let cases = executable_cases(&example.join("pricing.hgl"));
    let cases = cases.unwrap_or_else(|text| panic!("{text}"));
    // Other tests of the file may still wait for this target.
    for name in PRICED {
        let case = cases.get(&format!("examples.pricing::{name}"));
        assert_eq!(case, Some(&None), "{name}");
    }
}

/// What its README says of the pricing example runs on both targets: the prices of `map`,
/// a source that counts (SOURCE-1), a division that `capture` takes (ERR-7) and the change of a
/// list that grows (TYPE-16e).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_pricing_example_runs_what_its_readme_says() {
    let example = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../../examples/pricing");
    let source = fs::read_to_string(example.join("pricing.hgl")).unwrap();
    let directory = scratch();
    // Other tests of the file may still wait for this target.
    let (_, record) = ran(directory.path(), &[("pricing.hgl", &source)]);
    for name in PRICED {
        let test = format!("test examples.pricing::{name}\n");
        let (_, ours) = record.split_once(&test).unwrap();
        let ours = ours.split("test ").next().unwrap();
        assert!(ours.ends_with("\npassed\n"), "{record}");
    }
}
