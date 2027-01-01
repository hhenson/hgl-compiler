//! TYPE-9, TYPE-14, TIME-9: the C++ of a temporal value of `set<T>?`,
//! `dict<K, V>?`, `list<T>?` and `list<T, N>?`. What it does when it runs is checked by
//! `demo.nullable_collections.hgl`.

use super::{Emitted, emit_with};

/// Each collection, and its own schema.
const FORMS: [(&str, &str); 4] = [
    ("set<i64>", "::hgraph::TSS<::hgraph::Int>"),
    (
        "dict<str, i64>",
        "::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>",
    ),
    ("list<i64>", "::hgraph::TSL<::hgraph::TS<::hgraph::Int>>"),
    (
        "list<i64, 2>",
        "::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>",
    ),
];

fn emit(source: &str) -> Emitted {
    emit_with(&[("m.hgl", source)], &|_| true)
}

/// Every C++ file of a program that is written whole.
#[track_caller]
fn written(source: &str) -> String {
    let emitted = emit(source);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let files = emitted.output.files.iter();
    files.map(|file| file.text.as_str()).collect()
}

/// ERR-12: a null test in a hook asks the mark, and reads no collection.
#[test]
fn a_nullable_collection_is_a_mark_beside_the_collection() {
    for (ty, schema) in FORMS {
        let text = written(&format!(
            "module m\nexport fn absent(row: {ty}?) -> bool {{ when {{ return row == null }} }}\n"
        ));
        assert!(
            text.contains(&format!("::hglrt::null_or<{schema}>")),
            "{text}"
        );
        assert!(text.contains("::hglrt::fn_is_null("), "{text}");
    }
}

/// TIME-9, TYPE-14: a refined connection is the collection itself, and a
/// connection of the collection is widened with a mark that is never valid.
/// Neither copies the collection.
#[test]
fn a_nullable_collection_is_refined_and_widened_in_place() {
    for (ty, schema) in FORMS {
        let text = written(&format!(
            concat!(
                "module m\n",
                "fn seen(row: {ty}?) -> i64 {{ when {{ return 1 }} }}\n",
                "export fn wide(row: {ty}) -> i64 => seen(row)\n",
                "export fn held(row: {ty}?) -> {ty} {{ if row != null {{ row }} }}\n",
            ),
            ty = ty
        ));
        assert!(
            text.contains(&format!("::hglrt::as_nullable<{schema}>(wiring_, ")),
            "{text}"
        );
        assert!(text.contains("::hglrt::held_port("), "{text}");
        assert!(!text.contains("ProjectNullablePayload"), "{text}");
    }
}

/// TYPE-10, TYPE-14: a fixed-size list, null or not, given to a nullable
/// unsized input keeps its null mark and grows the list beside it.
#[test]
fn a_fixed_list_given_to_a_nullable_growing_input_grows() {
    let fixed = "::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>";
    let grown = "::hglrt::null_or<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>";
    for (ty, held) in [
        ("list<i64, 2>", fixed.to_string()),
        ("list<i64, 2>?", format!("::hglrt::null_or<{fixed}>")),
    ] {
        let text = written(&format!(
            "module m
fn seen(row: list<i64>?) -> i64 {{ when {{ return 1 }} }}
fn forward(row: {ty}) -> i64 => seen(row)
"
        ));
        assert!(
            text.contains(&format!("::hglrt::unsized_list<{grown}, {held}>(wiring_, ")),
            "{text}"
        );
    }
}

/// TIME-9: a child of the connection in a graph is one of the collection's.
#[test]
fn a_child_of_a_nullable_collection_is_the_collections() {
    for (ty, index) in [
        ("dict<str, i64>", "\"a\""),
        ("list<i64>", "0"),
        ("list<i64, 2>", "0"),
    ] {
        let text = written(&format!(
            "module m\nexport fn child(row: {ty}?) -> i64 => row[{index}]\n"
        ));
        assert!(text.contains("::hglrt::held_port("), "{text}");
        assert!(!text.contains("require_non_null"), "{text}");
    }
}

/// TYPE-9: nullable collections inside lists and dictionaries remain unsupported.
#[test]
fn other_nullable_collections_are_reported() {
    for ty in ["list<set<i64>?>", "dict<str, list<i64>?>"] {
        let emitted = emit(&format!(
            "module m\nfn seen(row: {ty}) -> i64 {{ when {{ return 1 }} }}\n"
        ));
        let reason = format!("a temporal value of `{ty}`");
        assert!(
            emitted.reported.iter().any(|line| line.contains(&reason)),
            "{ty}: {:?}",
            emitted.reported
        );
    }
}
