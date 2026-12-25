//! TYPE-10, GEN-5d: a fixed-size list given to an unsized parameter
//! (hgl-compiler#2376). The two lists have different C++ types.
//! A connection of one reaches a lifted value function (hgl-compiler#1047),
//! and is reported at a temporal input (hgl-compiler#1045).

use super::emit;

/// TYPE-10, GEN-5d: a `list<T>` or `list<T>?` parameter given a fixed-size
/// list, by a call or by its default, is given an unsized list of its
/// entries: the C++ types of the two lists differ.
#[test]
fn a_fixed_list_reaches_an_unsized_parameter_as_its_entries() {
    let emitted = emit(&[(
        "m.hgl",
        "module m
const L: list<i64, 2> = [4, 5]
const fn plain(xs: list<i64> = L) -> i64 => xs[1]
const fn maybe(xs: list<i64>? = L) -> i64 => if xs == null { 0 } else { xs[1] }
const fn given(v: list<i64, 2>) -> i64 => maybe(v)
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
