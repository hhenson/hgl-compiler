//! Pending syntax in the pinned corpus, shared by the parser's syntax
//! checks and the analyser's independent body-tree lowering check.

/// A sample that awaits specific grammar work or a documentation correction.
pub struct Pending {
    /// The document's path under `spec/`.
    pub file: &'static str,
    /// The sample's opening line, stable when the document's line numbers move.
    pub opening: &'static str,
    /// The missing rules and the issues that will remove this entry.
    // Only the parser reports the reason when a sample starts parsing.
    #[allow(dead_code)]
    pub reason: &'static str,
}

const COLLECTION_OPS: &str = "hgl_core/spec/collection-operations.md";

const DIAGNOSTICS: &str = "hgl_core/spec/diagnostics.md";

const MAPPING: &str = "hgl_core/spec/mapping.md";

const GENERICS: &str = "hgl_spec/spec/language/generics-and-operators.md";

/// Each fragment that the parser and analyser expect to fail parsing.
pub const PENDING: &[Pending] = &[
    Pending {
        file: GENERICS,
        opening: "module examples.selection_type_condition",
        reason: "GEN-5j illustration uses the LEX-10 reserved word `run` as a function name (#5156)",
    },
    Pending {
        file: DIAGNOSTICS,
        opening: "export operator debug_print<...As, ...Ks>(",
        reason: "FN-19 pack spreading (#434)",
    },
    Pending {
        file: COLLECTION_OPS,
        opening: "export operator len<C>(values: C) -> i64",
        reason: "EXPR-21, COLL-7: illustrative reference declaration block (`impl const fn make_set_` without body)",
    },
    Pending {
        file: MAPPING,
        opening: "export enum Join { inner, outer, left }",
        reason: "EXPR-21: `in` inside `requires` and illustrative declarations",
    },
];
