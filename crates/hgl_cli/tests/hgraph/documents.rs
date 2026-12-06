//! The commands each checked document shows, run on the SDK.
//!
//! One test for each document, so that a failure names it and the
//! documents share the job budget as the other cases do.
//! `documents.rs` fails for a checked document that has no test here,
//! by its name: `"examples/pricing/README.md"`.

use super::common::checked::{Checked, Document, run_commands};
use super::{scratch, sdk_named};

/// Runs the commands of `document` in a copy of `sources`, each a path
/// relative to the workspace, and fails with each that does not exit
/// or print as the document shows.
fn commands_hold(document: &str, sources: &str) {
    if !sdk_named() {
        return;
    }
    let checked = Checked::new(document, sources);
    let copy = scratch(&format!("documents/{}", sources.replace('/', "-")));
    let problems = run_commands(&Document::read(&checked), &copy);
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_pricing_example_runs_as_shown() {
    commands_hold("examples/pricing/README.md", "examples/pricing");
}

#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn the_rolling_average_example_runs_as_shown() {
    commands_hold(
        "examples/rolling-average/README.md",
        "examples/rolling-average",
    );
}
