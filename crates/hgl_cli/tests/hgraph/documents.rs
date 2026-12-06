//! The commands each checked document shows, run on the SDK.
//!
//! One test for each document, so that a failure names it and the
//! documents share the job budget as the other cases do. Each test
//! names its document by `Checked::name`, and `documents.rs` fails for a
//! checked document that no test here names.

use super::common::checked::{Document, checked_document, run_commands};
use super::{scratch, sdk_named};

/// Runs the commands of the checked document named `document`, a path
/// relative to the workspace, in a copy of its sources, and fails with
/// each that does not exit or print as the document shows. The sources
/// are those of the pair the document is found with.
fn commands_hold(document: &str) {
    let checked = checked_document(document)
        .unwrap_or_else(|| panic!("{document} is not a checked document"));
    if !sdk_named() {
        return;
    }
    let copy = scratch(&format!("documents/{}", document.replace('/', "-")));
    let problems = run_commands(&Document::read(&checked), &copy);
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_pricing_example_runs_as_shown() {
    commands_hold("examples/pricing/README.md");
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_rolling_average_example_runs_as_shown() {
    commands_hold("examples/rolling-average/README.md");
}
