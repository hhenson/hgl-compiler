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
    one_record_on_both_targets(
        include_str!("../../../tests/goldens/captures.hgl"),
        include_str!("../../../tests/goldens/captures.txt"),
    );
}

/// ERR-7, RED-3, RED-5, MAP-1: a `.value` in a list written out and given to `reduce` or
/// `map`. The fixture holds the traces, and `fixtures::captures` of `hgl_cli` runs the same
/// file on hgraph.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_list_written_out_takes_a_part_of_a_capture() {
    let source = include_str!(
        "../../../../hgl_cli/tests/hgraph/fixtures/captures/review.capture_list_entries.hgl"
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
        include_str!("../../../tests/goldens/captures_probe.rs"),
    );
}
