//! RED-2 through RED-7: growing-list candidates pending hgl_core#871 and scalar set trees.

use super::{Analysed, accepted, emit_analysed, read_program};
use hgl_analyser::CORE_FILES;

/// As in Core's value tree, infer C before a fixed extent can be erased.
/// Supply only declarations still missing from the pin.
fn read(user: &str) -> Analysed {
    let mut core = CORE_FILES.map(|(name, text)| (name, text.to_owned()));
    let (_, mapping) = core
        .iter_mut()
        .find(|(name, _)| *name == "<core>/native/mapping.hgl")
        .unwrap();
    if !mapping.contains("f: fn(L, R?) -> L") {
        mapping.push_str(
            r#"
native impl fn reduce<L, R, const associative: bool = associative(f)>(
    f: fn(L, R?) -> L, items: list<R>, zero: L) -> L
    requires !associative
"#,
        );
    }
    if !mapping.contains("f: fn(V?, V?) -> V?") {
        mapping.push_str(
            r#"
native impl fn reduce<V, C, const associative: bool = associative(f)>(
    f: fn(V?, V?) -> V?, items: C, zero: V? = null) -> V?
    requires associative && C == list<V>
"#,
        );
    }
    let files = core.iter().map(|(name, text)| (*name, text.as_str()));
    read_program(files.chain([("m.hgl", user)]))
}

/// RED-2, RED-5: both lifted and node combiners get a nullable port.
/// An exact match on a nullable list keeps the ordinary guard.
#[test]
fn growing_list_callbacks_distinguish_gaps_from_nullable_elements() {
    let input = read(
        r#"module m
const fn append_opt(acc: i64, digit: i64?) -> i64 =>
    acc * 10 + (if digit == null { 5 } else { digit })
const fn opt_last(a: i64?, b: i64?) -> i64? => if b == null { a } else { b }
fn step(acc: i64, digit: i64?) -> i64 {
    when { return append_opt(acc, digit) }
}
export fn ordered(xs: list<i64>) -> i64 => reduce(append_opt, xs, 1)
export fn by_node(xs: list<i64>) -> i64 => reduce(step, xs, 1)
export fn exact(xs: list<i64?>) -> i64 => reduce(step, xs, 1)
export fn tree(xs: list<i64>) -> i64? => reduce{associative: true}(opt_last, xs)
export fn seeded(xs: list<i64>, seed: i64) -> i64? =>
    reduce{associative: true}(opt_last, xs, seed)
"#,
    );
    let emitted = emit_analysed(accepted(input), &hgl_hgraph::runtime::provides, false);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let cpp = emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap();
    let calls: Vec<_> = cpp
        .text
        .lines()
        .filter(|line| line.contains("::hglrt::nullable_list_reduce<"))
        .collect();
    assert_eq!(calls.len(), 4, "{calls:?}");
    assert_eq!(calls.iter().filter(|s| s.contains(", true>")).count(), 2);
    assert_eq!(cpp.text.matches("::hglrt::ordered_list_reduce<").count(), 1);
}

/// RED-3: even an explicit zero cannot start a fixed nullable tree.
#[test]
fn growing_tree_does_not_admit_a_fixed_list_without_positions() {
    let (_, _, diagnostics) = read(
        r#"module m
fn later(a: i64?, b: i64?) -> i64? => if b == null { a } else { b }
fn rejected(xs: list<i64, 0>, seed: i64) -> i64? =>
    reduce{associative: true}(later, xs, seed)
"#,
    );
    assert!(
        diagnostics
            .as_slice()
            .iter()
            .any(|d| d.code.as_str() == "operator.no_candidate")
    );
}

/// RED-4, RED-6, RED-7: Core selects the set candidate with or without an identity.
#[test]
fn scalar_set_trees_use_the_selected_operator() {
    let cpp = super::module(
        r#"module m
export fn total(items: set<i64>) -> i64 => reduce(add_, items)
export fn product(items: set<i64>) -> i64 => reduce(mul_, items, 1)
"#,
    );
    assert_eq!(cpp.matches("::hglrt::set_reduce<").count(), 2, "{cpp}");
}
