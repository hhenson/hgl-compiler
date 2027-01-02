//! `capture`, by the record that both targets give, and what its error says of the
//! failure. The forms of an `error` and of a `result` come with it.

use super::*;

/// The generated file of `module m`.
const MODULE: &str = "crates/m/src/lib.rs";

/// ERR-2 to ERR-5, ERR-7, ERR-8, ERR-15, MAP-12: a node and a graph with each kind of
/// result, a part that starts again and one that does not, a branch and members in a
/// part, a `capture` in those and in another, and a failure that is data.
/// The test `captures_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn captures_have_one_record_on_both_targets() {
    matches_its_record("captures/captures.txt");
}

/// ERR-8.5, FN-16, EXPR-9: which endpoint outside its part `.value` goes on with
/// after the failure. The fixture holds the traces, and `fixtures::captures` of `hgl_cli`
/// runs the same file on hgraph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_ended_capture_goes_on_with_references_alone() {
    let source = hgl_test_paths::fixture!(
        "crates/hgl_cli/tests/hgraph/fixtures/captures/review.capture_endpoints.hgl"
    );
    let directory = scratch();
    let record = record(directory.path(), &[("endpoints.hgl", source)]);
    assert_eq!(record.matches("\npassed\n").count(), 5, "{record}");
}

/// ERR-8.5, TIME-10, END-4, END-10 (#5501): `.value` goes on with an entry of a dictionary
/// that a branch in the part gives. `fixtures::captures` of `hgl_cli` runs the same file on
/// hgraph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_ended_capture_follows_an_entry_of_a_chosen_dictionary() {
    let source = hgl_test_paths::fixture!(
        "crates/hgl_cli/tests/hgraph/fixtures/captures/review.capture_copied_entries.hgl"
    );
    let directory = scratch();
    let record = record(directory.path(), &[("copied_entries.hgl", source)]);
    assert_eq!(record.matches("\npassed\n").count(), 2, "{record}");
}

/// ERR-8.5 (#5501). The program of the test before this one checks, and the target writes it.
#[test]
fn an_ended_capture_of_a_chosen_dictionary_is_written() {
    let source = hgl_test_paths::fixture!(
        "crates/hgl_cli/tests/hgraph/fixtures/captures/review.capture_copied_entries.hgl"
    );
    let directory = scratch();
    let file = directory.path().join("copied_entries.hgl");
    fs::write(&file, source).unwrap();
    assert_eq!(unwritten(&file), Ok(Vec::new()));
}

/// ERR-7, RED-3, RED-5, MAP-1: a `.value` in a list written out and given to `reduce` or
/// `map`. The fixture holds the traces, and `fixtures::captures` of `hgl_cli` runs the same
/// file on hgraph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_list_written_out_takes_a_part_of_a_capture() {
    let source = hgl_test_paths::fixture!(
        "crates/hgl_cli/tests/hgraph/fixtures/captures/review.capture_list_entries.hgl"
    );
    let directory = scratch();
    let record = record(directory.path(), &[("entries.hgl", source)]);
    for name in ["a_value_in_a_list", "control"] {
        let case = format!("test review.capture_list_entries::{name}\n");
        assert!(record.contains(&case), "{record}");
    }
    assert_eq!(record.matches("\npassed\n").count(), 2, "{record}");
}

/// ERR-5, ERR-7, ERR-17, MAP-7: the error of a captured graph has the line of the
/// operation, also in a member of a `map` and in a value function, and the line where the
/// program raised an `error` that it made. A false `expect` is at the call, and the code of
/// an `error` that is written first fails first (EXPR-2, FN-20). The next input starts every member fresh.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_captured_error_names_the_line_of_the_source() {
    let source = "module m
fn portion(x: i64) -> i64 {
    state n: i64 = 0
    when valid(x) {
        n += 1
        return n * 100 + 12 // x
    }
}
fn portions(xs: dict<i64, i64>) -> dict<i64, i64> => map(portion, xs)
fn kept(xs: dict<i64, i64>) -> dict<i64, i64> {
    let seen = capture(portions, xs)
    return seen.value
}
fn caught(xs: dict<i64, i64>) -> error {
    let seen = capture(portions, xs)
    return seen.error
}
const fn checked(x: i64) -> result<i64, error> {
    if x < 0 { return err(error(message: \"below zero\")) }
    return ok(12 // x)
}
fn strict(x: i64) -> i64 {
    when valid(x) {
        return checked(x)
    }
}
fn refused(x: i64) -> error {
    let seen = capture(strict, x)
    return seen.error
}
const fn positive(x: i64) -> i64
    expect x > 0 raises \"numeric.out_of_range\"
{ return x }
fn expecting(x: i64) -> i64 {
    when valid(x) { return positive(x) }
}
fn unexpected(x: i64) -> error {
    let seen = capture(expecting, x)
    return seen.error
}
const fn ordered(x: i64) -> result<i64, error> {
    return err(error(
        code: if 1 // x > 0 { \"value.null\" } else { \"value.null\" },
        message: if 2 // x > 0 { \"a\" } else { \"b\" },
    ))
}
fn making(x: i64) -> result<i64, error> { when valid(x) { return ordered(x) } }
fn unmade(x: i64) -> error {
    let seen = capture(making, x)
    return seen.error
}
fn again(failure: error) -> i64 {
    when valid(failure) {
        let held: result<i64, error> = err(failure)
        return held
    }
}
fn reraised(x: i64) -> i64 => again(unexpected(x))
test wired {
    assert eval kept([{1: 2}]) == [{1: 106}]
}
";
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), source).output;
    for name in [
        "kept",
        "caught",
        "refused",
        "unexpected",
        "unmade",
        "reraised",
    ] {
        let text = &mut emitted(&mut output, MODULE).text;
        let private = format!("\nfn {name}(");
        assert!(text.contains(&private), "{text}");
        *text = text.replacen(&private, &format!("\npub fn {name}("), 1);
    }
    run_probe(
        directory.path(),
        &mut output,
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/captures_probe.rs"),
    );
}

/// A `capture` of each kind of composite, of one to four parts.
const COMPOSITES: &str = "module m
struct One { x: i64 }
struct Quote {
    x: i64
    y: i64
}
struct Three {
    x: i64
    y: i64
    z: i64
}
struct Four {
    x: i64
    y: i64
    z: i64
    w: i64
}
fn one(a: i64) -> One { when { return One(x: 12 // a) } }
fn quote(a: i64) -> Quote { when { return Quote(x: 12 // a, y: a) } }
fn three(a: i64) -> Three { when { return Three(x: 12 // a, y: a, z: a + 1) } }
fn four(a: i64) -> Four { when { return Four(x: 12 // a, y: a, z: a + 1, w: a + 2) } }
fn pair(a: i64) -> tuple<i64, i64> { when { return (12 // a, a) } }
fn listed(a: i64) -> list<i64, 2> { when { return [12 // a, a] } }
fn quoted(a: i64) -> Quote => quote(a)
fn swapped(q: Quote) -> Quote { when all_valid(q) { return Quote(x: q.y, y: q.x) } }

fn of_one(a: i64) -> One => capture(one, a).value
fn of_quote(a: i64) -> Quote => capture(quote, a).value
fn of_graph(a: i64) -> Quote => capture(quoted, a).value
fn of_three(a: i64) -> Three => capture(three, a).value
fn of_four(a: i64) -> Four => capture(four, a).value
fn of_pair(a: i64) -> tuple<i64, i64> => capture(pair, a).value
fn of_list(a: i64) -> list<i64, 2> => capture(listed, a).value
fn of_field(a: i64) -> i64 => capture(quote, a).value.y
fn of_two(a: i64) -> Quote => capture(swapped, capture(quote, a).value).value
fn both(q: Quote, failure: error) -> i64 {
    when valid(q) && all_valid(q) {
        if modified(failure) { return -1 }
        return q.x * 100 + q.y
    }
}
fn with_error(a: i64) -> i64 {
    let seen = capture(quote, a)
    return both(seen.value, seen.error)
}

test one_or_two_parts {
    assert eval of_one([2, 0, 3]) == [One(x: 6), _, One(x: 4)]
    assert eval of_quote([2, 0, 3]) == [Quote(x: 6, y: 2), _, Quote(x: 4, y: 3)]
    assert eval of_graph([2, 0, 3]) == [Quote(x: 6, y: 2), _, Quote(x: 4, y: 3)]
    assert eval of_pair([2, 0, 3]) == [(6, 2), _, (4, 3)]
    assert eval of_list([2, 0, 3]) == [[6, 2], _, [4, 3]]
    assert eval of_field([2, 0, 3]) == [2, _, 3]
    assert eval with_error([2, 0, 3]) == [602, -1, 403]
}
test three_parts {
    assert eval of_three([2, 0, 3]) == [Three(x: 6, y: 2, z: 3), _, Three(x: 4, y: 3, z: 4)]
}
test four_parts {
    assert eval of_four([2, 0, 3])
        == [Four(x: 6, y: 2, z: 3, w: 4), _, Four(x: 4, y: 3, z: 4, w: 5)]
}
test one_feeds_another {
    assert eval of_two([2, 0, 3]) == [Quote(x: 2, y: 6), _, Quote(x: 3, y: 4)]
}
";

/// ERR-7, ERR-8.5, TYPE-5: every field and element of a composite `.value` ticks, for one
/// to four of them, alone or with `.error` read, and where one `capture` feeds another
/// (#5375).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_captured_composite_gives_all_its_parts() {
    let directory = scratch();
    record(directory.path(), &[("m.hgl", COMPOSITES)]);
}

/// LEX-5, TYPE-5, TIME-1. The program of the test before this one checks, and the target writes it.
#[test]
fn a_captured_composite_is_written() {
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, COMPOSITES).unwrap();
    assert_eq!(unwritten(&file), Ok(Vec::new()));
}

/// The cheat sheet's file on a `switch` that matches no case, with the test that hgraph
/// does not pass yet (#5887): the price of 8 comes after the failure.
fn unmatched_switch() -> String {
    let sheet = hgl_test_paths::fixture!("docs/cheat-sheet/unmatched_switch.hgl");
    format!(
        "{sheet}test a_later_price_goes_on {{
    assert eval last_case(key: [1, 2, _], price: [7, _, 8]) == [7, _, 8]
}}
"
    )
}

/// ERR-8.5, CTRL-6: `.value` follows the outside price that the last case returned, after
/// `switch.unmatched` has ended the part.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_cheat_sheets_unmatched_switch_keeps_the_outside_price() {
    let directory = scratch();
    let source = unmatched_switch();
    let record = record(directory.path(), &[("unmatched_switch.hgl", &source)]);
    assert_eq!(record.matches("\npassed\n").count(), 2, "{record}");
}

/// ERR-8.5, CTRL-6. The program of the test before this one checks, and the target writes it.
#[test]
fn the_cheat_sheets_unmatched_switch_is_written() {
    let directory = scratch();
    let file = directory.path().join("unmatched_switch.hgl");
    fs::write(&file, unmatched_switch()).unwrap();
    assert_eq!(unwritten(&file), Ok(Vec::new()));
}

/// Programs that capture a call whose result is a reference, which `fixtures::captures` of
/// `hgl_cli` runs on hgraph.
fn references() -> &'static str {
    hgl_test_paths::fixture!(
        "crates/hgl_cli/tests/hgraph/fixtures/captures/review.capture_references.hgl"
    )
}

/// ERR-7, ERR-8.5, FN-16, TIME-10: `.value` goes on with what a reference made in the part
/// designates, also where the node that made it failed in that evaluation (#5710). The fixture
/// holds the traces.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_reference_made_in_a_part_is_followed_after_it() {
    let directory = scratch();
    let record = record(directory.path(), &[("references.hgl", references())]);
    assert_eq!(record.matches("\npassed\n").count(), 7, "{record}");
}

/// ERR-7, FN-16. The program of the test before this one checks, and the target writes it.
#[test]
fn a_reference_made_in_a_part_is_written() {
    let directory = scratch();
    let file = directory.path().join("references.hgl");
    fs::write(&file, references()).unwrap();
    assert_eq!(unwritten(&file), Ok(Vec::new()));
}
