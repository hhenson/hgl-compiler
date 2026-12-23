//! The workspace's checked documents, and the checks' own cases.
//!
//! A checked document is Markdown that shows HGL and the commands that
//! run it (`common/checked.rs`, `docs/examples.md`). Everything about one
//! is checked here, with no C++ SDK, but the commands it shows: running
//! those builds on the SDK, and `hgraph/documents.rs` does it, one test for
//! each document.

mod common;

use std::fs;
use std::path::Path;

use common::checked::{
    Checked, Document, architecture_stage_links, cheat_sheet, checked_document, checked_documents,
    commands, documentation_files, documentation_links, example_directories, example_sections,
    examples_index, index, links, run_commands, shown_code, sources_accepted, table_code,
    unexpected_results, unregistered,
};
use common::{scratch, workspace, write};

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
        !checked_documents().is_empty(),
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

/// A document's commands run in an ignored test of
/// `hgraph/documents.rs`, and `every_checked_document_has_an_ignored_test`
/// there checks that each has one. These are that check's cases.
#[test]
fn a_document_with_no_ignored_sdk_test_fails() {
    let pricing = [Checked::example(workspace().join("examples/pricing"))];
    let registered = [("pricing_runs", "examples/pricing/README.md")];
    let listed = "documents::pricing_runs: test\nother: test\n";
    assert_none(unregistered(&pricing, &registered, listed));
    assert_one(
        unregistered(&pricing, &[], listed),
        "no SDK test runs its commands",
    );
    // A test without `#[ignore]` is not in the list of ignored ones.
    assert_one(
        unregistered(&pricing, &registered, "other: test\n"),
        "is not ignored",
    );
    assert_one(
        unregistered(&pricing, &registered, "documents::not_pricing_runs: test\n"),
        "is not ignored",
    );
}

/// An SDK test names its document, and takes the sources from the pair
/// the document is found with: a name that is no checked document's has
/// no sources.
#[test]
fn a_name_that_is_no_checked_document_has_no_pair() {
    let pricing = checked_document("examples/pricing/README.md").expect("pricing is checked");
    assert_eq!(pricing.sources, workspace().join("examples/pricing"));
    assert!(checked_document("examples/pricing").is_none());
    assert!(checked_document("examples/pricing/readme.md").is_none());
}

/// A small example that passes every check run here: a source, a fence
/// taken from it, a cited rule, the four sections and a run on a target.
const SOURCE: &str =
    "module demo\n\nconst fn one() -> i64 => 1\n\ntest holds {\n    assert one() == 1\n}\n";

const README: &str = "\
# Demo

## Problem

A test, [TST-3](https://github.com/hhenson/hgl_spec/blob/main/spec/language/tests-and-eval.md).

## Features

```hgl
    const fn one() -> i64 => 1
```

A string is no `i64`, so this is rejected:

```hgl no-run
const fn one() -> i64 => \"one\"
```

## How it works

[The source](demo.hgl).

## Run it

```console
$ hgl test . --target hgraph
passed   executable  demo::holds
rejection cases: 0 passed, 0 failed
executable cases: 1 passed, 0 failed, 0 not run
```
";

/// Writes `readme` and [`SOURCE`] to a directory for `test`, and reads
/// the document.
fn case(test: &str, readme: &str) -> Document {
    let root = scratch(test);
    write(&root, "README.md", readme);
    write(&root, "demo.hgl", SOURCE);
    Document::read(&Checked::example(&root))
}

/// Asserts that `problems` has one problem, and that it says `says`.
fn assert_one(problems: Vec<String>, says: &str) {
    assert!(
        problems.len() == 1 && problems[0].contains(says),
        "expected one problem saying `{says}`, found {problems:#?}"
    );
}

#[test]
fn the_small_example_passes() {
    let document = case("passes", README);
    assert_none(shown_code(&document));
    assert_none(links(&document));
    assert_none(example_sections(&document));
}

/// Item 1: a command run with the built `hgl`, its status and its output
/// compared; none of it needs the SDK, as `hgl test` with no target runs
/// no test.
const LISTED: &str = "\
```console
$ hgl test .
? 2
not run  executable  demo::holds
rejection cases: 0 passed, 0 failed
executable cases: 1 not run: no target was given to run a test on
```
";

#[test]
fn a_command_prints_what_is_shown() {
    let document = case("listed", LISTED);
    assert_none(run_commands(&document, &scratch("listed-run")));
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_wrong_output_line_fails() {
    let document = case("wrong-output", &LISTED.replace("1 not run", "2 not run"));
    assert_one(
        run_commands(&document, &scratch("wrong-output-run")),
        "printed other output than the document shows",
    );
}

#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn a_wrong_status_fails() {
    let document = case("wrong-status", &LISTED.replace("? 2\n", ""));
    assert_one(
        run_commands(&document, &scratch("wrong-status-run")),
        "exited with exit status: 2, and the document shows 0",
    );
}

/// The copy the commands run in is written; the sources are not.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn commands_run_in_a_copy() {
    let root = scratch("copy");
    write(
        &root,
        "README.md",
        "```console\n$ hgl emit . --out out\n```\n",
    );
    write(&root, "demo.hgl", SOURCE);
    let copy = scratch("copy-run");
    // What it prints is not shown, and differs: only where it wrote counts.
    run_commands(&Document::read(&Checked::example(&root)), &copy);
    assert!(copy.join("out").is_dir());
    assert!(!root.join("out").exists());
}

#[test]
fn a_console_fence_holds_commands_of_hgl() {
    let document = case("not-hgl", "```console\n$ cargo test\n```\n");
    assert_one(
        commands(&document).unwrap_err(),
        "is not a command of `hgl`",
    );
    let document = case("no-command", "```console\nchecked\n```\n");
    assert_one(commands(&document).unwrap_err(), "begins with `$ hgl`");
}

/// Item 3.
#[test]
fn a_fence_that_is_not_in_the_sources_fails() {
    let document = case(
        "not-in-sources",
        &README.replace(
            "    const fn one() -> i64 => 1\n",
            "const fn one() -> i64 => 2\n",
        ),
    );
    assert_one(
        shown_code(&document),
        "is not consecutive lines of a source",
    );
}

#[test]
fn a_fence_takes_no_word_but_no_run() {
    let document = case(
        "fence-word",
        &README.replace("```hgl no-run", "```hgl norun"),
    );
    assert_one(shown_code(&document), "not `norun`");
}

/// Item 4.
#[test]
fn an_unknown_rule_fails() {
    let document = case("unknown-rule", &README.replace("[TST-3]", "[TST-999]"));
    assert_one(links(&document), "TST-999 is not a rule");
}

#[test]
fn a_rule_cited_with_no_link_or_the_wrong_one_fails() {
    let document = case(
        "unlinked-rule",
        &README.replace("A test, [", "A test, TYPE-3, ["),
    );
    assert_one(links(&document), "TYPE-3 is cited with no link");
    let document = case(
        "misplaced-rule",
        &README.replace("tests-and-eval.md", "types-and-values.md"),
    );
    assert_one(links(&document), "TST-3 links to");
}

#[test]
fn a_link_to_nothing_fails() {
    let document = case("dangling", &README.replace("(demo.hgl)", "(missing.hgl)"));
    assert_one(links(&document), "the link `missing.hgl` names nothing");
}

/// Item 5.
#[test]
fn a_missing_heading_fails() {
    let document = case("missing-heading", &README.replace("## How it works\n", ""));
    assert_one(example_sections(&document), "an example's sections are");
}

#[test]
fn a_readme_with_no_run_on_a_target_fails() {
    let shown = "$ hgl test . --target hgraph\n\
                 passed   executable  demo::holds\n\
                 rejection cases: 0 passed, 0 failed\n\
                 executable cases: 1 passed, 0 failed, 0 not run\n";
    for (test, instead) in [
        ("no-target", "$ hgl test .\n? 2\n"),
        ("help", "$ hgl run . --help\n"),
        ("debug-build", "$ hgl run . --debug-build debug\n"),
        ("expected-failure", "$ hgl run . --arg missing=1\n? 2\n"),
        // A target run that selects no case exits 0 and runs nothing.
        (
            "empty-selection",
            "$ hgl test . --target hgraph --rejections-only\n\
             no case was selected: this run shows nothing\n",
        ),
    ] {
        assert!(README.contains(shown));
        let document = case(test, &README.replace(shown, instead));
        assert_one(example_sections(&document), "`Run it` shows no command");
    }
}

/// Item 6.
#[test]
fn an_unlisted_directory_fails() {
    let root = scratch("index");
    let index_path = Path::new(&write(
        &root,
        "README.md",
        "# Examples\n\n## Area\n\n- [one](one/)\n",
    ))
    .to_path_buf();
    let one = root.join("one");
    let two = root.join("two");
    fs::create_dir_all(&one).unwrap();
    fs::create_dir_all(&two).unwrap();
    assert_none(index(&index_path, std::slice::from_ref(&one)));
    assert_one(
        index(&index_path, &[one.clone(), two]),
        "two is linked 0 times",
    );

    fs::write(&index_path, "# Examples\n\n- [one](one/)\n").unwrap();
    assert_one(
        index(&index_path, &[one]),
        "is not under a feature area's heading",
    );
}

#[test]
fn a_broken_documentation_link_or_heading_fails() {
    let root = scratch("doc-links");
    let index_path = Path::new(&write(
        &root,
        "architecture.md",
        "# Architecture\n\nSee [Lexer](architecture/lexer.md#missing).\n",
    ))
    .to_path_buf();
    let stage_path = Path::new(&write(
        &root,
        "architecture/lexer.md",
        "# Lexer\n\n## Encoding\n",
    ))
    .to_path_buf();
    let other_path = Path::new(&write(&root, "architecture/parser.md", "# Parser\n")).to_path_buf();
    assert_one(
        documentation_links(&[index_path.clone(), stage_path, other_path]),
        "names no heading `#missing`",
    );
    assert_one(
        architecture_stage_links(&index_path, &root.join("architecture")),
        "is not linked from",
    );
}

/// Item 7: a row whose code is in no source, one that shows as taken
/// what is refused, and one that says "not yet" of what is taken.
#[test]
fn a_table_row_that_its_sources_do_not_bear_out_fails() {
    let problems = |test: &str, row: &str| {
        let root = scratch(test);
        write(
            &root,
            "README.md",
            &format!("`prose`\n\n| Write | Get |\n| --- | --- |\n{row}\n\n`more prose`\n"),
        );
        write(&root, "demo.hgl", SOURCE);
        write(&root, "not_yet_run.hgl", "module not_yet_run\n\nday.year\n");
        table_code(&Checked::example(&root))
    };
    assert_none(problems("row-held", "| `const fn one()` | `anything` |"));
    assert_none(problems("row-refused", "| `day.year` | **Not yet** |"));
    assert_one(
        problems("row-in-no-source", "| `const fn two()` | |"),
        "README.md:5: `const fn two()` is in no source",
    );
    assert_one(
        problems("row-part-of-a-word", "| `const fn on` | |"),
        "`const fn on` is in no source",
    );
    assert_one(
        problems("row-unmarked", "| `day.year` | The year |"),
        "does not say \"not yet\"",
    );
    assert_one(
        problems("row-out-of-date", "| `one()` | **Not yet** |"),
        "none of its code is in a source named",
    );
}

/// Item 7: what the run of the cheat sheet's sources may print.
#[test]
fn a_source_that_does_not_run_as_the_cheat_sheet_says_fails() {
    let held = "passed   executable  sheet.values::held\n";
    let declined = "not run  executable  sheet.not_yet_run::a_publish\n    why\n";
    assert_none(unexpected_results(&format!("{held}{declined}")));
    assert_one(
        unexpected_results(&format!("{held}FAILED   executable  sheet.values::other\n")),
        "it is to pass",
    );
    assert_one(
        unexpected_results(&format!("{held}not run  executable  sheet.values::other\n")),
        "it is to pass",
    );
    assert_one(
        unexpected_results(&format!(
            "{held}passed   executable  sheet.not_yet_run::a_publish\n"
        )),
        "it runs now",
    );
    assert_one(unexpected_results(declined), "no test passed");
}
