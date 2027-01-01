//! The order in which the test programs of a step start (#4677).

use std::path::Path;

use super::Program;

/// The long programs by their processor time, longest first, each with the
/// crate's folder and the label that Cargo prints. A long program that starts
/// last keeps one lane busy while the others stand idle. A wrong place costs
/// time only, so the list needs no change for a small difference.
const LONGEST_FIRST: &[(&str, &str)] = &[
    ("crates/hgl_analyser", "tests/analyser/analyser_values.rs"),
    ("crates/hgl_analyser", "tests/analyser/analyser_calls.rs"),
    (
        "crates/hgl_analyser",
        "tests/analyser/analyser_generic_instances.rs",
    ),
    ("crates/hgl_analyser", "tests/analyser/analyser_generics.rs"),
    // Not measured: by its number of tests, which is near that of the one before.
    (
        "crates/hgl_analyser",
        "tests/analyser/analyser_declarations.rs",
    ),
    ("crates/hgl_hgraph", "tests/emit.rs"),
    ("crates/hgl_lower", "unittests src/lib.rs"),
    ("crates/hgl_analyser", "unittests src/lib.rs"),
    ("crates/hgl_cli", "tests/documents.rs"),
    ("crates/hgl_analyser", "tests/analyser/analyser_graphs.rs"),
    ("crates/hgl_cli", "tests/hgraph.rs"),
    ("crates/hgl_driver", "tests/shared_core.rs"),
    ("crates/hgl_cli", "tests/rejection_owners.rs"),
    ("runtime/rust", "unittests src/lib.rs"),
    ("crates/hgl_cli", "tests/project.rs"),
    ("crates/hgl_cli", "tests/prepare.rs"),
    ("crates/hgl_driver", "unittests src/lib.rs"),
    ("crates/hgl_cli", "tests/check.rs"),
    ("runtime/rust", "tests/graph/main.rs"),
    ("crates/hgl_rust", "unittests src/lib.rs"),
];

/// The program's place in the queue. One that is not listed comes after
/// those that are.
pub(super) fn place(program: &Program) -> usize {
    LONGEST_FIRST
        .iter()
        .position(|&(folder, label)| {
            program.crate_dir == Path::new(folder) && program.label == label
        })
        .unwrap_or(LONGEST_FIRST.len())
}

/// A renamed program would lose its place without a word.
#[test]
fn every_listed_program_has_its_source() {
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    for &(folder, label) in LONGEST_FIRST {
        let source = label.strip_prefix("unittests ").unwrap_or(label);
        assert!(root.join(folder).join(source).is_file(), "{folder} {label}");
    }
}
