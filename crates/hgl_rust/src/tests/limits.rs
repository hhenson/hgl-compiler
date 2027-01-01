//! The most inputs, settings and split collections that are written, and the refusal of
//! one more. The figures are written out here, so a change of `roles.rs` shows.

use crate::tests::module;

/// `count` names, `a0` and on, each in `form` at the `@`.
fn each(count: usize, form: &str) -> String {
    let names = (0..count).map(|nth| form.replace('@', &format!("a{nth}")));
    names.collect::<Vec<_>>().join(", ")
}

/// The module with `source` from line 2 is written whole, with the function `limited`.
fn is_written(source: &str) {
    let (text, said) = module(&format!("module m\n{source}\n"));
    assert_eq!(said, [""; 0], "{source}");
    assert!(text.contains("fn limited("), "{text}");
}

/// All that is said of the module with `source` from line 2 is that `what` is not written,
/// at the function in that line.
fn is_refused(source: &str, what: &str) {
    let (_, said) = module(&format!("module m\n{source}\n"));
    assert_eq!(said, [format!("2: {what}")], "{source}");
}

/// The inputs of a node.
#[test]
fn a_node_has_at_most_twelve_inputs() {
    let node = |count| {
        let inputs = each(count, "@: i64");
        format!("fn limited({inputs}) -> i64 {{ when {{ return a0 }} }}")
    };
    is_written(&node(12));
    is_refused(&node(13), "a node with more than twelve inputs");
}

/// FN-3. A text or a list among the settings makes their key a tuple. Without one it is an
/// array.
#[test]
fn a_node_with_a_text_or_a_list_has_at_most_twelve_settings() {
    let node = |first: &str, others| {
        let others = each(others, "const @: i64");
        format!("fn limited(x: i64, {first}, {others}) -> i64 {{ when {{ return x }} }}")
    };
    for first in ["const first: str", "const first: list<i64>"] {
        is_written(&node(first, 11));
        is_refused(
            &node(first, 12),
            "a node with a text or a list among more than twelve settings",
        );
    }
    is_written(&node("const first: i64", 12));
}

/// FN-3, SOURCE-2. The same of a source.
#[test]
fn a_source_with_a_text_or_a_list_has_at_most_twelve_settings() {
    let source = |first: &str, others| {
        let others = each(others, "const @: i64");
        format!("fn limited({first}, {others}) -> i64 {{ yield 1us: a0 }}")
    };
    for first in ["const first: str", "const first: list<i64>"] {
        is_written(&source(first, 11));
        is_refused(
            &source(first, 12),
            "a source with a text or a list and more than twelve settings",
        );
    }
    is_written(&source("const first: i64", 12));
}

/// FN-3, FN-6. The connections and the settings of a value function that is lifted.
#[test]
fn a_lifted_function_has_at_most_twelve_of_each() {
    let lifted = |inputs, settings| {
        let (x, c) = (each(inputs, "x@: i64"), each(settings, "@: i64"));
        let given = each(settings, "const @: i64");
        let (xs, cs) = (each(inputs, "x@"), each(settings, "@"));
        format!(
            "fn limited({x}, {given}) -> i64 => first({xs}, {cs})
const fn first({x}, {c}) -> i64 => xa0"
        )
    };
    is_written(&lifted(12, 12));
    is_refused(
        &lifted(13, 1),
        "a lifted function outside the supported input count",
    );
    is_refused(
        &lifted(1, 13),
        "a lifted function with more than twelve settings",
    );
}

/// MAP-5. The collections that a `map` splits, its `keys` among them.
#[test]
fn a_map_splits_at_most_four_collections() {
    let map = |count, keys: &str| {
        let (x, xs) = (each(count, "@: i64"), each(count, "xs"));
        format!(
            "fn limited(xs: dict<str, i64>, ks: set<str>) -> dict<str, i64> => map{keys}(first, {xs})
fn first({x}) -> i64 => a0"
        )
    };
    let refusal = "a `map` over more than 4 collections, its `keys` among them";
    is_written(&map(4, ""));
    is_refused(&map(5, ""), refusal);
    is_written(&map(3, "{keys: ks}"));
    is_refused(&map(4, "{keys: ks}"), refusal);
}
