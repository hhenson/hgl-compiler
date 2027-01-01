//! The specification's chapters, as `hgl` carries them.
//!
//! `include_str!` puts a file's text in the program when it is built, so
//! the chapters are those of the `spec/hgl_spec` and `spec/hgl_core` pins,
//! and an installed `hgl` needs neither. The text is not compressed: it is
//! 2 MB of the program, read from disk only when it is used, and the release
//! archive compresses it. `tests/explain.rs` fails when a pin adds a chapter
//! that this list does not have.

/// One chapter of the specification or of core.
pub struct Chapter {
    /// The repository that owns it: `hgl_spec` or `hgl_core`.
    pub repository: &'static str,
    /// Its path in that repository.
    pub path: &'static str,
    /// Its Markdown.
    pub text: &'static str,
}

/// Every chapter: the language's, then core's, each by name.
pub const CHAPTERS: [Chapter; 36] = [
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/control-flow-and-sources.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/control-flow-and-sources.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/errors-and-diagnostics.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/errors-and-diagnostics.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/expressions-and-bindings.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/expressions-and-bindings.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/functions-and-phases.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/functions-and-phases.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/generics-and-operators.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/generics-and-operators.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/meshes.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/meshes.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/native-boundaries.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/native-boundaries.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/program-execution.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/program-execution.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/services-and-adaptors.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/services-and-adaptors.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/source-documentation.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/source-documentation.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/source-text.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/source-text.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/temporal-model.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/temporal-model.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/tests-and-eval.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/tests-and-eval.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/types-and-values.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/types-and-values.md"),
    },
    Chapter {
        repository: "hgl_spec",
        path: "spec/language/units-and-names.md",
        text: include_str!("../../../../spec/hgl_spec/spec/language/units-and-names.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/capabilities.md",
        text: include_str!("../../../../spec/hgl_core/spec/capabilities.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/collection-operations.md",
        text: include_str!("../../../../spec/hgl_core/spec/collection-operations.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/compound-assignment.md",
        text: include_str!("../../../../spec/hgl_core/spec/compound-assignment.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/diagnostics.md",
        text: include_str!("../../../../spec/hgl_core/spec/diagnostics.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/execution.md",
        text: include_str!("../../../../spec/hgl_core/spec/execution.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/formatting.md",
        text: include_str!("../../../../spec/hgl_core/spec/formatting.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/foundation.md",
        text: include_str!("../../../../spec/hgl_core/spec/foundation.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/indexing-and-members.md",
        text: include_str!("../../../../spec/hgl_core/spec/indexing-and-members.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/list-operations.md",
        text: include_str!("../../../../spec/hgl_core/spec/list-operations.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/mapping.md",
        text: include_str!("../../../../spec/hgl_core/spec/mapping.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/minimal-api.md",
        text: include_str!("../../../../spec/hgl_core/spec/minimal-api.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/numeric-operators.md",
        text: include_str!("../../../../spec/hgl_core/spec/numeric-operators.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/output.md",
        text: include_str!("../../../../spec/hgl_core/spec/output.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/scalar-operators.md",
        text: include_str!("../../../../spec/hgl_core/spec/scalar-operators.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/services.md",
        text: include_str!("../../../../spec/hgl_core/spec/services.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/temporal-arithmetic.md",
        text: include_str!("../../../../spec/hgl_core/spec/temporal-arithmetic.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/temporal-endpoints.md",
        text: include_str!("../../../../spec/hgl_core/spec/temporal-endpoints.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/tenor-operations.md",
        text: include_str!("../../../../spec/hgl_core/spec/tenor-operations.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/testing-and-eval.md",
        text: include_str!("../../../../spec/hgl_core/spec/testing-and-eval.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/value-filters.md",
        text: include_str!("../../../../spec/hgl_core/spec/value-filters.md"),
    },
    Chapter {
        repository: "hgl_core",
        path: "spec/value-function-lifting.md",
        text: include_str!("../../../../spec/hgl_core/spec/value-function-lifting.md"),
    },
];
