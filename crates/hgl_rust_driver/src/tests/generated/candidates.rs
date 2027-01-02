//! The temporal candidates that operators select, run: of the program and of core, and core's
//! `keys` of a connection.

use super::*;

/// Runs `files` and holds their cells to the assertions in them.
fn passes(files: &[(&str, &str)]) {
    let directory = scratch();
    record(directory.path(), files);
}

/// GEN-4, GEN-5, GEN-16: a node, a graph and a generic candidate of one module, and one that
/// an instance calls in a module that its own does not import.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_candidate_selected_is_the_one_that_runs() {
    passes(&[
        (
            "lower.hgl",
            hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/candidates/lower.hgl"),
        ),
        (
            "grades.hgl",
            hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/candidates/grades.hgl"),
        ),
        (
            "client.hgl",
            hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/candidates/client.hgl"),
        ),
    ]);
}

/// OPS-9, END-4, FILT-2, SET-1, OPS-17: an operand that is lost gives way to the other, a null
/// does too, `not_null` drops one and keeps its value, a key set ticks with its members alone, and a window takes each arrival.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_candidates_of_core_run() {
    passes(&[(
        "m.hgl",
        "module m
fn made(command: i64?) -> i64 {
    inject out
    when valid(command) {
        if command != null { return command }
        invalidate(out)
    }
}
fn sum(a: i64?, b: i64?) -> i64 => made(a) +{invalid: .identity} made(b)
fn less(a: i64?, b: i64?) -> i64 => made(a) -{invalid: .identity} made(b)
fn of_nullables(a: i64?, b: i64?) -> i64? => a +{invalid: .identity} b
fn members(book: dict<str, i64>) -> set<str> => keys(book)
fn present(x: i64?) -> i64 => not_null(x)
fn held(x: i64, tick: i64?) -> i64 {
    when valid(tick) {
        if valid(x) { return x }
        return -1
    }
}
fn kept(x: i64?) -> i64 => held(not_null(x), x)
const fn count(xs: list<f64>) -> i64 => len(xs)
fn recent(x: f64) -> i64 => count(convert<rolling_window<f64, 2>>(x))
fn timed(x: f64) -> i64 => count(convert<rolling_window<f64, 3us, 0s>>(x))
test sums { assert eval sum([7, _, null, _], [_, 2, _, null]) == [7, 9, 2, _] }
test differences { assert eval less([7, _, null, _], [_, 2, _, null]) == [7, 5, -2, _] }
test nulls { assert eval of_nullables([null, 1, null], [5, _, null]) == [5, 6, null] }
test no_nulls { assert eval present([null, 5, null, 7]) == [_, 5, _, 7] }
test kept_over_a_null { assert eval kept([null, 5, null, 7]) == [-1, 5, 5, 7] }
test key_sets {
    assert eval members([
        {\"a\": 1},
        delta<dict<str, i64>>(updated: {\"a\": 2}),
        delta<dict<str, i64>>(updated: {\"b\": 3}, removed: {\"a\",}),
    ]) == [{\"a\",}, _, delta<set<str>>(added: {\"b\",}, removed: {\"a\",})]
}
test ticks { assert eval recent([1.0, 2.0, 3.0]) == [_, 2, 2] }
test ages { assert eval{length: 10us} timed([1.0, 2.0]) == [1, 2, _, _, 1, _] }
",
    )]);
}
