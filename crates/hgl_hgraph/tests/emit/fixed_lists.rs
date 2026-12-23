//! TYPE-10, GEN-5d: a fixed-size list given to an unsized parameter
//! (hgl-compiler#2376). The two lists have different C++ types.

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
