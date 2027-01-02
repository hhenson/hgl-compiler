//! The commands each checked document shows, run on the SDK.
//!
//! One ignored test for each document, so that a failure names it and
//! the documents share the job budget as the other cases do. The tests
//! are made by `sdk_tests!` from the list in `document_cases.rs`, which also
//! gives `REGISTERED`; `every_checked_document_has_an_ignored_test`, which is
//! not ignored and so runs with `cargo test --workspace`, fails for a
//! checked document with no test there, or with one this program does
//! not list as ignored.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use super::checked::{
    Checked, Document, cheat_sheet, checked_document, checked_documents, run_cases, run_commands,
    run_sources, unregistered,
};
use super::common::{copied_files, workspace};
use super::{scratch, sdk_named, write};

// `macro_use` lets this file call the macro that the module defines.
#[macro_use]
#[path = "document_cases.rs"]
mod document_cases;

/// A JSON file with the cases to run of a document, in place of all that it
/// shows. The packed runner sets it for the cases that the packer chose (#5295).
const CASES: &str = "HGL_DOCUMENT_CASES";

/// Runs the commands of the checked document named `document`, a path
/// relative to the workspace, in a copy of its sources, and fails with
/// each that does not exit or print as the document shows. The sources
/// are those of the pair the document is found with. The cheat sheet
/// shows no command: the tests of its sources run instead.
fn commands_hold(document: &str) {
    let checked = checked_document(document)
        .unwrap_or_else(|| panic!("{document} is not a checked document"));
    if !sdk_named() {
        return;
    }
    let copy = scratch(&format!("documents/{}", document.replace('/', "-")));
    let problems = if let Some(cases) = std::env::var_os(CASES) {
        let cases = std::fs::read(cases).expect("the file of the cases");
        let cases: Vec<_> = serde_json::from_slice(&cases).expect("the cases are JSON");
        run_cases(&checked, &copy, &cases)
    } else if checked.name() == cheat_sheet().name() {
        run_sources(&checked, &copy)
    } else {
        run_commands(&Document::read(&checked), &copy)
    };
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// Declares an ignored test for each `name: "document"` entry, which
/// runs that document's commands, `REGISTERED`, the list of entries, and
/// `READ`, the files that each document's entry says its test reads.
// `macro_rules!` writes the code once for each entry: `$( ... )*` repeats
// its body, and `stringify!` gives an identifier's text.
macro_rules! sdk_tests {
    ($($test:ident: $document:literal reads [$($file:literal),+];)*) => {
        /// Each SDK test of this file, with the document it runs.
        const REGISTERED: &[(&str, &str)] = &[$((stringify!($test), $document)),*];
        /// Each document, with the files that its test reads.
        const READ: &[(&str, &[&str])] = &[$(($document, &[$($file),+])),*];
        $(
            #[test]
            #[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
            fn $test() {
                commands_hold($document);
            }
        )*
    };
}

sdk_documents!(sdk_tests);

/// An abbreviated test run still checks its shown case and exit status.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn abbreviated_test_output_checks_shown_lines_and_exit_status() {
    if !sdk_named() {
        return;
    }
    let sources = scratch("documents/abbreviated-sources");
    let shown = "```console
$ hgl test . --target hgraph
...
passed   executable  demo::holds
...
passed   executable  demo::works
...
```
";
    let source = "module demo
test holds { assert true }
test works { assert true }
";
    let check = |source: &str, shown: &str| {
        write(&sources, "demo.hgl", source);
        write(&sources, "README.md", shown);
        run_commands(
            &Document::read(&Checked::example(&sources)),
            &scratch("documents/abbreviated-run"),
        )
    };

    let problems = check(source, shown);
    assert!(problems.is_empty(), "{problems:?}");
    let added = "module demo
test before { assert true }
test holds { assert true }
test more { assert true }
test works { assert true }
test yet_another { assert true }
";
    let problems = check(added, shown);
    assert!(problems.is_empty(), "{problems:?}");

    let problems = check(added, &shown.replace("demo::holds", "demo::missing"));
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("printed other output"), "{problems:?}");

    let failed = added.replace("more { assert true }", "more { assert false }");
    let problems = check(&failed, shown);
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert!(problems[0].contains("exited with status"), "{problems:?}");
}

/// The listed SDK cases that are compiled on Unix alone.
const UNIX_SDK_TESTS: &[&str] = &[
    "applications::an_interrupt_of_hgl_alone_stops_a_run_in_real_time",
    "build_reuse::writes_ninjas_compilation_database_without_rebuilding",
    "build_reuse::packed_objects_match_uncached_builds",
    "build_reuse::named_tests_extend_partial_builds",
    "build_reuse::runs_extend_the_application_inventory",
    "build_reuse::build_debug_reports_the_application_launch",
    "hgraph_0_9_36::the_runtime_takes_only_the_sdk_of_the_locked_commit",
    "progress::child_output_leaves_the_running_end_on_its_own_json_line",
    "providers::a_projects_own_provider_is_built_reused_and_built_again",
];

/// Every checked document has a test here that this program lists as
/// ignored, which is what the SDK job runs. The program is asked itself:
/// a test program lists its tests for `--list`.
#[test]
fn every_checked_document_has_an_ignored_test() {
    let program = std::env::current_exe().expect("the test program's path");
    let listed = Command::new(program)
        .args(["--list", "--ignored", "--format", "terse"])
        .output()
        .expect("the test program lists its tests");
    assert!(listed.status.success());
    let ignored = String::from_utf8_lossy(&listed.stdout);
    let inventory: BTreeSet<_> = ignored
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .collect();
    // An exact libtest filter with no match succeeds. Check the
    // SDK lists here so a rename cannot silently narrow coverage.
    let gate = include_str!("gate.txt");
    let integration = include_str!("integration.txt");
    assert!(!gate.is_empty());
    assert!(!integration.is_empty());
    let mut sdk_tests: BTreeSet<_> = gate.lines().chain(integration.lines()).collect();
    for test in UNIX_SDK_TESTS {
        assert!(
            sdk_tests.contains(test),
            "{test} is missing from the SDK lists"
        );
    }
    for &test in &sdk_tests {
        if !cfg!(unix) && UNIX_SDK_TESTS.contains(&test) {
            continue;
        }
        assert!(inventory.contains(test), "missing ignored SDK test {test}");
    }
    let problems = unregistered(&checked_documents(), REGISTERED, &ignored);
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    if cfg!(all(target_os = "linux", not(feature = "nightly"))) {
        for test in include_str!("remaining.txt").lines() {
            assert!(inventory.contains(test), "missing ignored SDK test {test}");
            sdk_tests.insert(test);
        }
        let missing: Vec<_> = inventory.difference(&sdk_tests).collect();
        assert!(
            missing.is_empty(),
            "unlisted ignored SDK tests: {missing:?}"
        );
    }
}

/// #5379: a change of a file that a case reads starts the case, by the files
/// that its entry names. So they are those that the case takes, all of them.
#[test]
fn each_case_names_the_files_that_it_reads() {
    let root = workspace();
    let below = |folder: &Path| -> BTreeSet<_> { copied_files(folder).collect() };
    for (document, entries) in READ {
        let checked = checked_document(document).expect("a checked document");
        let mut read = below(&checked.sources);
        // The cheat sheet's case runs its sources and not the page.
        if checked.name() != cheat_sheet().name() {
            read.insert(checked.document);
        }
        let mut named = BTreeSet::new();
        for entry in *entries {
            match entry.strip_suffix("/**") {
                Some(folder) => named.extend(below(&root.join(folder))),
                None => {
                    named.insert(root.join(entry));
                }
            }
        }
        assert_eq!(named, read, "{document}");
    }
}
