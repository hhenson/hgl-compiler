//! `hgl_diagnostics::catalogue` against the pinned specification.
//!
//! The catalogue is written out in the crate. These tests read the
//! chapter it was copied from, so that a pin which adds, removes or moves
//! a row fails here and shows which.

// The reader of `hgl explain`, so that one reading of the tables' layout serves
// both. `#[path]` takes the file in as a module of this program.
#[allow(dead_code)]
#[path = "../../hgl_cli/src/explain/table.rs"]
mod table;

use std::fs;

use hgl_diagnostics::{Category, catalogue};
use table::{Kind, entries};

/// The pinned `errors-and-diagnostics.md`.
fn chapter() -> String {
    // The workspace root is two levels above the crate.
    let path = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("../../spec/hgl_spec/spec/language/errors-and-diagnostics.md");
    fs::read_to_string(&path).unwrap_or_else(|error| {
        panic!(
            "cannot read {}: {error}; is the `spec/hgl_spec` submodule checked out?",
            path.display()
        )
    })
}

/// The chapter's rows of one kind, in order, each with its category, which is
/// empty where the table gives none.
fn rows(kind: Kind) -> Vec<(String, String)> {
    let rows: Vec<_> = entries(&chapter())
        .into_iter()
        .filter(|entry| entry.kind == kind)
        .map(|entry| (entry.category.unwrap_or_default(), entry.code))
        .collect();
    assert!(!rows.is_empty(), "no {} in the chapter", kind.name());
    rows
}

/// The codes of [`rows`] alone.
fn codes(kind: Kind) -> Vec<String> {
    rows(kind).into_iter().map(|(_, code)| code).collect()
}

/// ERR-1 and the catalogue: "Source categories: `parse`, `name`, ..."
#[test]
fn the_categories_are_the_chapters_list() {
    let chapter = chapter();
    let sentence = chapter
        .lines()
        .skip_while(|line| !line.starts_with("Source categories:"))
        .take_while(|line| !line.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    // The sentence ends at its first full stop; `build` is in the next.
    let list = sentence.split('.').next().unwrap();
    let listed: Vec<&str> = list
        .split('`')
        // The names are the odd pieces: between a pair of backquotes.
        .skip(1)
        .step_by(2)
        .collect();
    let known: Vec<&str> = Category::ALL
        .iter()
        .map(|category| category.as_str())
        .collect();
    assert_eq!(known, listed);
    for category in Category::ALL {
        assert_eq!(Category::from_name(category.as_str()), Some(category));
    }
    assert_eq!(
        Category::from_name("build"),
        None,
        "`build` is infrastructure"
    );
    assert_eq!(Category::from_name("Parse"), None);
}

/// TST-12: "Category/code must be catalogued." The crate's list is the
/// chapter's source rows in order, including the operator codes of GEN-46,
/// GEN-50, UNIT-16 and UNIT-17 and the fixed list diagnostic of ERR-18.
#[test]
fn the_source_codes_are_the_chapters_rows() {
    let known: Vec<(String, String)> = catalogue::SOURCE_CODES
        .iter()
        .map(|(category, code)| (category.as_str().to_string(), code.to_string()))
        .collect();
    assert_eq!(known, rows(Kind::Rejection));
}

/// ERR-10: "Other strings are checked against the warning catalog". The
/// crate's list is the chapter's warning rows, in order, and no warning
/// is a source code. This includes `mesh.no_ask` (MESH-10).
#[test]
fn the_warning_codes_are_the_chapters_rows() {
    let warnings = codes(Kind::Warning);
    assert_eq!(catalogue::WARNING_CODES, warnings);
    for code in warnings {
        assert!(catalogue::is_warning(&code));
        assert_eq!(catalogue::category_of(&code), None, "{code}");
    }
}

/// The specification lists three codes in both the source and execution
/// catalogues: `store.key_type`, `store.reserved_key` and `key.unstable`.
/// TIME-8 uses separate source and execution codes for scheduler bounds.
#[test]
fn only_listed_execution_codes_are_source_codes() {
    let execution = codes(Kind::Failure);
    // ERR-18 and ERR-19 add execution codes for size changes and early inputs.
    assert_eq!(catalogue::EXECUTION_CODES, execution);
    let both = ["store.key_type", "store.reserved_key", "key.unstable"];
    for code in execution {
        assert!(catalogue::is_execution(&code));
        if both.contains(&code.as_str()) {
            assert!(catalogue::category_of(&code).is_some(), "{code}");
        } else {
            assert_eq!(catalogue::category_of(&code), None, "{code}");
        }
    }
    assert_eq!(
        catalogue::category_of("schedule.duration_bounds"),
        Some(Category::Type)
    );
    assert!(!catalogue::is_execution("schedule.duration_bounds"));
}
