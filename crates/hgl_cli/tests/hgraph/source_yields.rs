//! Runs sources that yield literal string collections and composites through
//! the ordinary hgraph SDK driver (SOURCE-1, SOURCE-2, hgl-compiler#2645).

use super::{hgl_in, scratch, sdk_named, text, write};

/// SOURCE-1, SOURCE-2, hgl-compiler#2645: a source yielding literal
/// `list<str>`, `atomic<list<str>>`, structs or collections holding `str`
/// literals, mixed whole/delta yields, or a yield whose time expression
/// constructs a `list<str>` builds and runs under GCC 15.2 without an ICE.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn a_source_yields_literal_string_collections_on_the_sdk() {
    if !sdk_named() {
        return;
    }
    let root = scratch("source-yields");
    let file = write(
        &root,
        "src/demo.source_yields.hgl",
        r#"module demo.source_yields

struct Basket {
    names: list<str>
    closed: bool
}

fn names() -> list<str> {
    yield 0s: ["one", "two"]
}

fn atomic_names() -> atomic<list<str>> {
    yield 0s: ["one", "two"]
    yield 1s: ["three"]
}

fn baskets() -> Basket {
    yield 0s: Basket(names: ["one", "two"], closed: true)
}

fn mixed_names() -> list<str> {
    yield 0s: ["one", "two"]
    yield 1s: delta<list<str>>(updated: [1: "TWO"])
}

fn word_sets() -> set<str> {
    yield 0s: {"alpha", "beta"}
}

fn word_dicts() -> dict<str, str> {
    yield 0s: {"a": "one", "b": "two"}
}

const fn delay_for(items: list<str>) -> duration {
    var total = 0
    for item in items { total += 1 }
    if total == 2 { return 1s }
    return 2s
}

fn nested_names() -> list<list<str>> {
    yield 0s: [["one", "two"], ["three"]]
}

fn timed_by_list() -> list<str> {
    yield delay_for(["a", "b"]): ["x", "y"]
}

fn seen_names() -> list<str> => names()
fn seen_atomic() -> atomic<list<str>> => atomic_names()
fn seen_baskets() -> Basket => baskets()
fn seen_mixed() -> list<str> => mixed_names()
fn seen_sets() -> set<str> => word_sets()
fn seen_dicts() -> dict<str, str> => word_dicts()
fn seen_nested() -> list<list<str>> => nested_names()
fn seen_timed() -> list<str> => timed_by_list()

test literal_list_of_str {
    assert eval seen_names() == [["one", "two"]]
}

test literal_atomic_list_of_str {
    assert eval seen_atomic() == [0s: ["one", "two"], 1s: ["three"]]
}

test literal_struct_with_list_of_str {
    assert eval seen_baskets() == [Basket(names: ["one", "two"], closed: true)]
}

test mixed_whole_and_delta_list_of_str {
    assert eval seen_mixed() == [0s: ["one", "two"], 1s: ["one", "TWO"]]
}

test literal_set_and_dict_of_str {
    assert eval seen_sets() == [{"alpha", "beta"}]
    assert eval seen_dicts() == [{"a": "one", "b": "two"}]
}

test literal_nested_list_of_str {
    assert eval seen_nested() == [[["one", "two"], ["three"]]]
}

test time_expression_with_list_of_str {
    assert eval seen_timed() == [1s: ["x", "y"]]
}
"#,
    );
    let output = hgl_in(&["test", &file, "--target", "hgraph"], &[], &[]);
    let stdout = text(&output.stdout);
    assert_eq!(
        output.status.code(),
        Some(0),
        "{stdout}{}",
        text(&output.stderr)
    );
    assert!(
        stdout.ends_with("executable cases: 7 passed, 0 failed, 0 not run\n"),
        "{stdout}"
    );
}
