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

const COMPOUND: &str = "hgl_core/spec/compound-assignment.md";

const MAPPING: &str = "hgl_core/spec/mapping.md";

const EXPRESSIONS: &str = "hgl_spec/spec/language/expressions-and-bindings.md";

const GENERICS: &str = "hgl_spec/spec/language/generics-and-operators.md";

const MESHES: &str = "hgl_spec/spec/language/meshes.md";

const SOURCE_DOCS: &str = "hgl_spec/spec/language/source-documentation.md";

const TEMPORAL: &str = "hgl_spec/spec/language/temporal-model.md";

const TYPES: &str = "hgl_spec/spec/language/types-and-values.md";

/// GEN-39 examples share the same pending declaration syntax.
const fn dispatch(opening: &'static str) -> Pending {
    Pending {
        file: GENERICS,
        opening,
        reason: "GEN-39, TST-1: dispatch declaration (#3844)",
    }
}

/// Each fragment that the parser and analyser expect to fail parsing.
pub const PENDING: &[Pending] = &[
    dispatch("module examples.dispatch_worth"),
    dispatch("dispatch label(what: atomic<Instrument>) -> str { return what.id }"),
    dispatch("module examples.dispatch_covered"),
    dispatch("module examples.dispatch_generic"),
    dispatch("module examples.dispatch_state"),
    dispatch(r#"errors { "priced.no_price" }"#),
    dispatch("module examples.dispatch_parts"),
    dispatch("test by_block {"),
    dispatch("module examples.dispatch_basket"),
    dispatch("module examples.instruments"),
    Pending {
        file: GENERICS,
        opening: "mesh price(what: atomic<Instrument> with key {type, .id}) -> result<f64, error> {",
        reason: "MESH-1, GEN-40: mesh declaration and candidates (#3899, #3900), TYPE-25: `with key` (#3884)",
    },
    Pending {
        file: MESHES,
        opening: "fn needed(price: result<f64, error>) -> f64 {",
        reason: "MESH-1, MESH-6: a mesh declaration in the circle example (#3899)",
    },
    Pending {
        file: MESHES,
        opening: "module examples.meshes",
        reason: "MESH-1: mesh declaration and asks (#3899)",
    },
    Pending {
        file: EXPRESSIONS,
        opening: "module examples.is_test",
        reason: "EXPR-34: the `as` cast (#3868)",
    },
    Pending {
        file: GENERICS,
        opening: "const fn first_by<T>(a: T, b: T) -> i64 {",
        reason: "GEN-7s, TYPE-25: `with key` on a generic parameter (#3884)",
    },
    Pending {
        file: TEMPORAL,
        opening: "module examples.shape_held",
        reason: "EXPR-34, TIME-9a: the `as` cast and leaf rule (#3868)",
    },
    Pending {
        file: TYPES,
        opening: "module examples.key_parts",
        reason: "TYPE-25: `with key` (#3884)",
    },
    Pending {
        file: TYPES,
        opening: "module examples.key_places",
        reason: "TYPE-25: nested key types and dotted key parts (#3884)",
    },
    Pending {
        file: DIAGNOSTICS,
        opening: "export operator debug_print<...As, ...Ks>(",
        reason: "FN-19 pack spreading (#434)",
    },
    Pending {
        file: COMPOUND,
        opening: "export operator iadd_<L, R>(var lhs: L, rhs: R)",
        reason: "ASG-1, ASG-5: `var` in a requirement's argument (#1051)",
    },
    Pending {
        file: COMPOUND,
        opening: "struct Money { pence: i64 }",
        reason: "ASG-1, ASG-2: a configured compound operator, `//={zero: .fail}` (#1051)",
    },
    Pending {
        file: EXPRESSIONS,
        opening: "const fn tally(words: list<str>, step: i64) -> str {",
        reason: "EXPR-18: a configured compound operator, `//={zero: .fail}` (#1051)",
    },
    Pending {
        file: EXPRESSIONS,
        opening: "enum Mode { fast, exact }",
        reason: "EXPR-18: a configured compound operator, `+={mode: .fast}` (#1051)",
    },
    Pending {
        file: GENERICS,
        opening: "operator bump<T>(var value: T, by: T)             # every candidate marks `value`",
        reason: "GEN-6, FN-15: `var` in a requirement's argument (#1051)",
    },
    Pending {
        file: EXPRESSIONS,
        opening: "const fn closed_on(closed: set<date>, day: date) -> bool => day in closed",
        reason: "EXPR-21: `x in c` at comparison precedence (#1339)",
    },
    Pending {
        file: COLLECTION_OPS,
        opening: "export operator len<C>(values: C) -> i64",
        reason: "EXPR-21, COLL-7: illustrative reference declaration block (`impl const fn make_set_` without body)",
    },
    Pending {
        file: COLLECTION_OPS,
        opening: "module examples.collections",
        reason: "EXPR-21: `x in c` at comparison precedence (#1339)",
    },
    Pending {
        file: MAPPING,
        opening: "export enum Join { inner, outer, left }",
        reason: "EXPR-21: `in` inside `requires` and illustrative declarations",
    },
    Pending {
        file: SOURCE_DOCS,
        opening: "/** Runs `started`. */",
        reason: "SDOC-1: a documentation comment before `application` (#2373)",
    },
];
