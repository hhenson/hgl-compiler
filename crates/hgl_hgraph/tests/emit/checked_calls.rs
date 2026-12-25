//! Calls the analyser accepts that the target writes (hgl-compiler#2660).

use super::{emit, emit_with};

/// The text of the module `m` of `emitted`, for which nothing is reported.
fn module(emitted: super::Emitted) -> String {
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let files = &emitted.output.files;
    let file = files.iter().find(|file| file.path == "modules/mod-m.cpp");
    file.unwrap().text.clone()
}

/// GEN-4c, GEN-6g: a call that leaves a parameter out gives a candidate that
/// writes no default for it the operator's (#1298).
#[test]
fn a_candidate_is_given_its_operators_default() {
    let text = module(emit(&[(
        "m.hgl",
        "module m
operator pick(value: i64, by: i64 = 41) -> i64
impl const fn pick(value: i64, by: i64) -> i64 => by
operator own(value: i64, by: i64 = 42) -> i64
impl const fn own(value: i64, by: i64 = 43) -> i64 => by
operator pulse(tick: signal = null) -> i64
impl fn pulse(tick: signal) -> i64 => 1
const fn called() -> i64 => pick(1) + own(1)
fn wired() -> i64 => pulse()
",
    )]));
    assert!(text.contains("(1, 41)"), "{text}");
    assert!(text.contains("(1, 43)"), "{text}");
    assert!(!text.contains("42"), "{text}");
}

/// FN-6, GEN-2, FMT-3: a lifted call's node calls the instance the graph's
/// constant selects, one for each pattern (#745).
#[test]
fn a_lifted_call_keeps_the_instance_its_constant_selects() {
    let text = module(emit_with(
        &[(
            "m.hgl",
            "module m
const fn display(const p: str, v: i64) -> str => format(p, v)
fn both(x: i64) -> tuple<str, str> => (display(\"USD {}\", x), display(\"{} kg\", x))
",
        )],
        &hgl_hgraph::runtime::provides,
    ));
    let calls: std::collections::BTreeSet<_> = text
        .match_indices("i_::display_hgl::of_")
        .map(|(at, _)| text[at..].split('(').next().unwrap())
        .collect();
    assert_eq!(calls.len(), 2, "{text}");
}

/// GEN-10, GEN-16: an operation required beside a type pack has the candidate
/// that answers it, in a call and in a callback (#1780).
#[test]
fn a_requirement_beside_a_type_pack_is_answered() {
    module(emit(&[(
        "m.hgl",
        "module m
operator weight<T>(value: T) -> i64
impl const fn weight(value: i64) -> i64 => value
const fn first<U, ...Ps>(value: U, rest: tuple<...Ps>) -> i64 requires weight(U) -> i64 => weight(value)
const fn apply(f: const fn(i64, tuple<i64, i64>) -> i64) -> i64 => f(1, (1, 2))
const fn direct() -> i64 => first(1, (1, 2))
const fn given() -> i64 => apply(first)
",
    )]));
}
