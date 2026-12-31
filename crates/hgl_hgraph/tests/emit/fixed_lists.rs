//! TYPE-10, GEN-5d: a fixed-size list given to an unsized parameter
//! (hgl-compiler#2376). The two lists have different C++ types.
//! A connection of one reaches a lifted value function (hgl-compiler#1047),
//! and is reported at a temporal input (hgl-compiler#1045).

use super::emit;

/// UNIT-8, TYPE-10, GEN-5d: a `list<T>` or `list<T>?` parameter given a fixed-size
/// list, by a call or by its default, is given an unsized list of its
/// entries: the C++ types of the two lists differ.
#[test]
fn a_fixed_list_reaches_an_unsized_parameter_as_its_entries() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
const L: list<i64, 2> = [4, 5]
const PRESENT: list<i64, 2>? = [4, 5]
const ABSENT: list<i64, 2>? = null
const fn defaults(xs: list<i64>? = PRESENT, ys: list<i64>? = ABSENT) -> i64 =>
    if xs == null || ys != null { 0 } else { xs[1] }
const fn use_defaults() -> i64 => defaults()
const fn plain(xs: list<i64> = L) -> i64 => xs[1]
const fn maybe(xs: list<i64>? = L) -> i64 => if xs == null { 0 } else { xs[1] }
const fn given(v: list<i64, 2>) -> i64 => maybe(v)
const fn optional(v: list<i64, 2>?) -> i64 => maybe(v)
const fn left_out() -> i64 => plain()
const fn left_out_nullable() -> i64 => maybe()
fn lifted(a: i64, const v: list<i64, 2>) -> i64 => a + maybe(v)
",
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let body = |function: &str| {
        let start = module
            .find(&format!("::hgraph::Int {function}_hgl("))
            .unwrap_or_else(|| panic!("no `{function}`: {module}"));
        let text = &module[start..];
        &text[..text.find("\n}\n").unwrap()]
    };
    let list = "::hglrt::list<::hgraph::Int>";
    assert!(
        body("given").contains(&format!("return {list}(entries_.begin(), entries_.end());")),
        "{}",
        body("given")
    );
    let defaults = body("use_defaults");
    assert_eq!(
        defaults
            .matches("if (!entries_) return ::std::nullopt;")
            .count(),
        2,
        "{defaults}"
    );
    assert_eq!(
        defaults
            .matches("entries_->begin(), entries_->end()")
            .count(),
        2,
        "{defaults}"
    );
    let optional = body("optional");
    assert!(
        optional.contains("if (!entries_) return ::std::nullopt;"),
        "{optional}"
    );
    assert!(
        optional.contains(&format!(
            "::std::optional<{list}>(::std::in_place, entries_->begin(), entries_->end());"
        )),
        "{optional}"
    );
    for function in ["left_out", "left_out_nullable"] {
        let body = body(function);
        assert!(body.contains(&format!("-> {list} {{")), "{body}");
        assert!(body.contains(".emplace_back(entry_hgl);"), "{body}");
    }
}

/// TYPE-10, FN-12: a lifted value function takes a fixed-size list's
/// connection. A graph's or a node's unsized input is a growing list, which
/// hgraph gives no fixed one to, so the call is reported and not written.
#[test]
fn a_fixed_list_connection_at_a_temporal_input_is_reported() {
    let lifted = emit(&[(
        "m.hgl",
        "module m
const fn value(xs: list<f64>) -> f64 => xs[0]
fn to_value(p: list<f64, 2>) -> f64 => value(p)
const fn count<T>(x: T) -> i64 => 1
const fn count_all<...Ts>(xs: ...Ts) -> i64 => 1
fn to_written(p: list<f64, 2>) -> i64 => count<list<f64>>(p)
fn to_pack(p: list<f64, 2>) -> i64 => count_all<list<f64>>(p)
",
    )]);
    assert!(lifted.reported.is_empty(), "{:?}", lifted.reported);
    let temporal = emit(&[(
        "m.hgl",
        "module m
fn first(xs: list<f64>) -> f64 => xs[0]
fn node(xs: list<f64>) -> f64 { when { if valid(xs[0]) { return xs[0] } } }
fn to_graph(p: list<f64, 2>) -> f64 => first(p)
fn to_node(p: list<f64, 2>) -> f64 => node(p)
fn same<T>(x: T) -> i64 => 1
fn all<...Ts>(xs: ...Ts) -> i64 => 1
fn to_written(p: list<f64, 2>) -> i64 => same<list<f64>>(p)
fn to_pack(p: list<f64, 2>) -> i64 => all<list<f64>>(p)
",
    )]);
    let refused = "the hgraph target does not write a connection of a fixed-size list given to \
                   an unsized `list<T>` input yet";
    assert_eq!(
        temporal.reported,
        [
            format!("m.hgl:4:46 {refused}"),
            format!("m.hgl:5:44 {refused}"),
            format!("m.hgl:8:58 {refused}"),
            format!("m.hgl:9:54 {refused}"),
        ]
    );
}

/// EXPR-9, TYPE-10: a list of connections has a fixed length through
/// a local and when observed only for its ticks (#2087).
#[test]
fn inferred_connections_wire_as_a_fixed_list() {
    let emitted = super::emit_with(
        &[(
            "m.hgl",
            "module m
fn sized(v: list<i64, 2>) -> i64 {
    when valid([]) {
        if all_valid(v) { return v[0] + v[1] }
        return 0
    }
}
fn couple(a: i64, b: i64) -> i64 {
    let v = [a, b]
    sized(v)
}
fn mixed(a: i64) -> i64 {
    let v = [a, 4]
    sized(v)
}
fn count(t: signal) -> i64 {
    state n: i64 = 0
    when modified(t) {
        n += 1
        return n
    }
}
fn observed(a: i64, b: i64) -> i64 => count([a, b])
fn bound(a: i64, b: i64) -> i64 {
    let v = [a, b]
    count(v)
}
test stage { assert eval couple([1, _, 3], [_, 2, 4]) == [0, 3, 7] }
test fixed { assert eval mixed([_, 1, 2]) == [0, 5, 6] }
test ticks { assert eval observed([1, _, 3], [_, 2, 4]) == [1, 2, 3] }
test named { assert eval bound([1, _, 3], [_, 2, 4]) == [1, 2, 3] }
",
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for name in ["stage", "fixed", "ticks", "named"] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}
