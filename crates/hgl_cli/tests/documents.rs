//! The workspace's checked documents.
//!
//! A checked document is Markdown that shows HGL and the commands that
//! run it (`common/checked.rs`, `docs/examples.md`). Everything about one
//! is checked here, with no C++ SDK, but the commands it shows: running
//! those builds on the SDK, and `hgraph/documents.rs` does it, one test for
//! each document.

mod common;

use common::checked::{
    Checked, Document, architecture_stage_links, cheat_sheet, checked_documents, commands,
    documentation_files, documentation_links, example_directories, example_sections,
    examples_index, index, links, shown_code, sources_accepted, table_code,
};
use common::workspace;

/// Fails with every problem found, one to a line.
fn assert_none(problems: Vec<String>) {
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// Gathers the problems `check` finds in each checked document.
fn every_document(check: impl Fn(&Document) -> Vec<String>) -> Vec<String> {
    checked_documents()
        .iter()
        .flat_map(|checked| check(&Document::read(checked)))
        .collect()
}

#[test]
fn the_workspace_has_checked_documents() {
    assert!(
        !example_directories().is_empty(),
        "no example under examples/"
    );
}

#[test]
fn shown_code_is_in_the_sources() {
    assert_none(every_document(shown_code));
}

#[test]
fn cited_rules_are_defined_and_linked() {
    assert_none(every_document(links));
}

#[test]
fn console_fences_are_commands_of_hgl() {
    assert_none(every_document(|document| {
        commands(document).err().unwrap_or_default()
    }));
}

#[test]
fn every_example_has_its_sections() {
    let problems = example_directories()
        .iter()
        .flat_map(|directory| example_sections(&Document::read(&Checked::example(directory))))
        .collect();
    assert_none(problems);
}

#[test]
fn the_index_links_every_example_once() {
    assert_none(index(&examples_index(), &example_directories()));
}

#[test]
fn the_cheat_sheets_tables_show_its_sources() {
    assert_none(table_code(&cheat_sheet()));
}

#[test]
fn documentation_links_and_headings_resolve() {
    assert_none(documentation_links(&documentation_files()));
}

#[test]
fn architecture_index_links_every_stage_document() {
    let docs = workspace().join("docs");
    assert_none(architecture_stage_links(
        &docs.join("architecture.md"),
        &docs.join("architecture"),
    ));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn hgl_test_accepts_the_sources_of_every_document() {
    assert_none(
        checked_documents()
            .iter()
            .flat_map(sources_accepted)
            .collect(),
    );
}
