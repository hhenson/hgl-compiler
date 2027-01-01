//! The workspace's checked documents.
//!
//! A checked document is Markdown that shows HGL and the commands that
//! run it (`common/checked.rs`, `docs/examples.md`). Everything about one
//! is checked here, with no C++ SDK, but the commands it shows: running
//! those builds on the SDK, and `hgraph/documents.rs` does it, one test for
//! each document.

mod common;

#[allow(dead_code)]
#[path = "common/checked.rs"]
mod checked;
#[allow(dead_code)]
#[path = "common/markdown.rs"]
mod markdown;
#[allow(dead_code)]
#[path = "common/rules.rs"]
mod rules;

use std::path::PathBuf;
use std::process::Command;

use checked::{
    Checked, Document, cheat_sheet, cheat_sheet_pages, checked_documents, commands,
    documentation_files, documentation_links, example_directories, example_sections,
    examples_index, index, links, other_tests, pages, part_links, run_commands, selection,
    shown_code, shown_places, sources_accepted, table_code, tests_not_run, unmet_tests,
    unregistered,
};
use common::{argument, hgl, scratch, text, workspace, write};
use markdown::read_text;

/// Fails with every problem found, one to a line.
fn assert_none(problems: Vec<String>) {
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// Gathers the problems `check` finds in each checked document, and in
/// each topic's page of the cheat sheet.
fn every_document(check: impl Fn(&Document) -> Vec<String>) -> Vec<String> {
    checked_documents()
        .iter()
        // The first page is the index, which `checked_documents` has.
        .chain(&cheat_sheet_pages()[1..])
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
fn listed_rejection_cases_stand_where_shown() {
    assert_none(every_document(shown_places));
}

/// TST-13: check the cheat sheet's expected diagnostics without a target.
#[test]
fn the_cheat_sheets_rejection_cases_pass() {
    let output = hgl(&["check", &argument(&cheat_sheet().sources)]);
    assert!(output.status.success(), "{}", text(&output.stderr));
}

/// LIB-10, LIB-12, LIB-16: the cheat sheet's own manifest and lock, with a
/// library in a directory beside the sources.
#[test]
fn the_cheat_sheets_manifest_and_library_are_accepted() {
    let run = |arguments: &[&str]| {
        let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(cheat_sheet().sources)
            .args(arguments)
            .output()
            .expect("the hgl binary runs");
        assert!(output.status.success(), "{}", text(&output.stderr));
        text(&output.stdout)
    };
    run(&["check"]);
    let listed = run(&["libraries"]);
    for part in [
        "curves",
        "named by   hgl.toml [dependencies]",
        "state      path",
    ] {
        assert!(listed.contains(part), "{listed}");
    }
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

/// #5379: a change of an example's test runs the commands of its README, and not
/// the test by its name too. So the commands run every test.
#[test]
fn the_commands_of_an_example_run_all_its_tests() {
    let examples = example_directories();
    let problems = |directory| tests_not_run(&Document::read(&Checked::example(directory)));
    assert_none(examples.iter().flat_map(problems).collect());

    let root = scratch("tests-not-run");
    let source = "module m\ntest unit { assert true }\nintegration_test live { assert true }\n";
    write(&root, "m.hgl", source);
    write(&root, "part/n.hgl", "module n\n");
    let both: &[&str] = &["`unit`", "`live`"];
    // The manifest's `source`, where there is one, and the command's arguments.
    let cases: [(Option<&str>, &str, &[&str]); 12] = [
        (None, ". --target hgraph", &["`live`"]),
        (None, ". --target hgraph --integration", &[]),
        (None, ". --target hgraph --integration-only", &["`unit`"]),
        (
            None,
            ". --target hgraph --results-json out.json",
            &["`live`"],
        ),
        (None, ". --target hgraph --test unit", both),
        (None, ". --target hgraph --debug-build out", both),
        (None, ".", both),
        // A command for some of the sources says nothing of the others.
        (None, "part/n.hgl --target hgraph --integration", both),
        (None, "part --target hgraph --integration", both),
        (None, "--target hgraph", both),
        (Some("."), "--target hgraph", &["`live`"]),
        (Some("part"), "--target hgraph", both),
    ];
    for (source, arguments, left) in cases {
        if let Some(source) = source {
            write(&root, "hgl.toml", &format!("source = [\"{source}\"]\n"));
        }
        let shown = format!("```console\n$ hgl test {arguments}\n```\n");
        write(&root, "README.md", &shown);
        let found = problems(&root);
        assert_eq!(found.len(), left.len(), "{arguments}: {found:?}");
        for name in left {
            rejects(&found, name);
        }
    }
}

#[test]
fn the_index_links_every_example_once() {
    assert_none(index(&examples_index(), &example_directories()));
}

#[test]
fn the_cheat_sheets_tables_show_its_sources() {
    assert_none(cheat_sheet_pages().iter().flat_map(table_code).collect());
}

#[test]
fn the_cheat_sheet_links_every_page() {
    let sheet = cheat_sheet();
    assert_none(part_links(&sheet.document, &sheet.sources));
}

#[test]
fn documentation_links_and_headings_resolve() {
    assert_none(documentation_links(&documentation_files()));
}

#[test]
fn architecture_index_links_every_stage_document() {
    let docs = workspace().join("docs");
    assert_none(part_links(
        &docs.join("architecture.md"),
        &docs.join("architecture"),
    ));
}

/// TEN-9, #5569, #5630: value code writes the text of a tenor, so the plan of hgl-rust
/// lists a tenor once, as reported on a connection or as a setting of a lifted call.
#[test]
fn the_rust_plan_reports_a_tenor_in_a_graph_alone() {
    let plan = read_text(&workspace().join("docs/design/hgl-rust/PLAN.md"));
    let plan = plan.split_whitespace().collect::<Vec<_>>().join(" ");
    let (_, reported) = plan
        .split_once("Reported with their place: `debug_print`")
        .expect("the plan lists what `format` and `debug_print` report");
    let (reported, _) = reported.split_once(". ").expect("the list ends");
    let tenors: Vec<_> = reported
        .split(';')
        .map(str::trim)
        .filter(|item| item.contains("tenor"))
        .collect();
    assert_eq!(
        tenors,
        [concat!(
            "a tenor on a connection or as a setting of a lifted call, ",
            "as value code alone writes its text"
        )]
    );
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

/// Each independent check in docs/examples.md must reject stale documentation.
fn rejects(problems: &[String], reason: &str) {
    assert!(
        problems.iter().any(|p| p.contains(reason)),
        "expected {reason} in {problems:?}"
    );
}

#[test]
fn stale_example_and_table_entries_fail() {
    let root = scratch("stale");
    let demo = root.join("demo");
    write(&demo, "demo.hgl", "module demo\n");
    write(&demo, "not_yet.hgl", "module future\nday.year\n");
    write(
        &demo,
        "README.md",
        "# Demo

## Problem
TST-3 and TST-99999.

```hgl
module old
```

| Write | Get |
| --- | --- |
| `module old` | |
| `day.year` | |
| `module demo` | Not yet |

## Features
## Run it
```console
$ hgl test .
? 2
```
",
    );
    let checked = Checked::example(&demo);
    let document = Document::read(&checked);
    rejects(
        &shown_code(&document),
        "is not consecutive lines of a source",
    );
    let citations = links(&document);
    rejects(&citations, "TST-3 is cited with no link");
    rejects(&citations, "TST-99999 is not a rule");
    let sections = example_sections(&document);
    rejects(&sections, "an example's sections are");
    rejects(&sections, "`Run it` shows no command");
    let rows = table_code(&checked);
    rejects(&rows, "`module old` is in no source");
    rejects(&rows, "does not say \"not yet\"");
    rejects(&rows, "none of its code is in a source named");
    write(&root, "README.md", "# Examples\n");
    rejects(
        &index(&root.join("README.md"), &[demo]),
        "demo is linked 0 times",
    );
}

/// #4637: a row fails in the page of a topic as in the index, and a page
/// that the index does not link fails too.
#[test]
fn a_stale_row_in_the_page_of_a_topic_fails() {
    let root = scratch("stale-topic");
    let table = |code: &str| format!("| Write | Get |\n| --- | --- |\n| `{code}` | |\n");
    write(&root, "sheet/demo.hgl", "module demo\n");
    write(&root, "sheet/topic.md", &table("module old"));
    write(&root, "sheet.md", &table("module demo"));
    let sheet = Checked::new(root.join("sheet.md"), root.join("sheet"));
    let problems: Vec<String> = pages(&sheet).iter().flat_map(table_code).collect();
    assert_eq!(problems.len(), 1, "{problems:?}");
    rejects(&problems, "topic.md:3: `module old` is in no source");
    rejects(
        &part_links(&sheet.document, &sheet.sources),
        "topic.md is not linked from",
    );
}

/// TST-15: a case that release notes list is compared with what the runner
/// prints, whose label leaves out `export` and the indentation in a test
/// context.
#[test]
fn a_listed_rejection_case_needs_its_line_and_label() {
    let root = scratch("listed-cases");
    write(
        &root,
        "note/cases/demo.hgl",
        r#"module demo

# expect-error(type, "type.mismatch")
export const fn wrong() -> i64 => "a"

test {
    # expect-error(type, "type.mismatch")
    const fn inner() -> i64 => "b"
}
"#,
    );
    write(
        &root,
        "note.md",
        "```console
$ hgl test .
passed   rejection   ./cases/demo.hgl:4 const fn wrong
passed   rejection   cases/demo.hgl:8 const fn inner
passed   rejection   demo::a_named_test
passed   rejection   ./cases/demo.hgl:3 const fn wrong
passed   rejection   cases/demo.hgl:7 const fn inner
passed   rejection   cases/demo.hgl:4 const fn wron
```
",
    );
    let note = Checked::new(root.join("note.md"), root.join("note"));
    let places = shown_places(&Document::read(&note));
    rejects(
        &places,
        "`./cases/demo.hgl:3 const fn wrong` is no rejection",
    );
    rejects(&places, "`cases/demo.hgl:7 const fn inner` is no rejection");
    rejects(&places, "`cases/demo.hgl:4 const fn wron` is no rejection");
    assert_eq!(places.len(), 3, "{places:?}");
}

/// #3694, TST-15: an example lists a rejection case by file and label, with
/// no line.
#[test]
fn an_examples_listed_rejection_case_has_no_line() {
    let demo = scratch("example-cases");
    write(
        &demo,
        "demo.hgl",
        r#"module demo

# expect-error(type, "type.mismatch")
const fn wrong() -> i64 => "a"
"#,
    );
    write(
        &demo,
        "README.md",
        "```console
$ hgl test .
passed   rejection   ./demo.hgl const fn wrong
passed   rejection   ./demo.hgl:4 const fn wrong
passed   rejection   ./other.hgl const fn wrong
passed   rejection   ./demo.hgl const fn wron
```
",
    );
    let places = shown_places(&Document::read(&Checked::example(&demo)));
    rejects(&places, "`./demo.hgl:4 const fn wrong` is no rejection");
    rejects(&places, "`./other.hgl const fn wrong` is no rejection");
    rejects(&places, "`./demo.hgl const fn wron` is no rejection");
    assert_eq!(places.len(), 3, "{places:?}");
}

/// #3694, TST-15: moving a declaration alone leaves an example's transcript
/// true. Another file, declaration or status does not, and release
/// notes keep the line.
#[test]
fn an_example_keeps_its_transcript_when_a_declaration_moves() {
    let example = Checked::example("examples/generic-stats");
    let source = read_text(&example.sources.join("generic_stats.hgl"));
    let declaration = "# expect-error(type, \"type.mismatch\")\nconst fn mixed_currencies";
    assert_eq!(source.matches(declaration).count(), 1);
    let moved = source.replace(declaration, &format!("\n{declaration}"));
    let above = moved
        .lines()
        .take_while(|line| !line.starts_with("const fn mixed_currencies"))
        .count();
    let line = above + 1;

    let root = scratch("moved-declaration");
    write(&root, "generic_stats.hgl", &moved);
    write(&root, "README.md", &read_text(&example.document));
    let document = Document::read(&Checked::example(&root));
    assert_none(shown_places(&document));

    let shown_commands = commands(&document).expect("the README's commands");
    let shown = shown_commands[0].output.as_str();
    let case = "passed   rejection   ./generic_stats.hgl const fn mixed_currencies\n";
    assert!(shown.contains(case), "{shown}");
    let printed_case = case.replace(".hgl ", &format!(".hgl:{line} "));
    let printed = shown.replace(case, &printed_case);
    assert_eq!(document.as_shown(&printed), shown);
    for (from, to) in [
        ("./generic_stats.hgl:", "./other_stats.hgl:"),
        ("mixed_currencies", "mixed_amounts"),
        ("passed   rejection", "FAILED   rejection"),
        (printed_case.as_str(), ""),
    ] {
        let other = printed.replace(from, to);
        assert_ne!(other, printed, "{from} is not printed");
        assert_ne!(document.as_shown(&other), shown, "{from}");
    }

    let note = Checked::new(root.join("README.md"), root.join("note"));
    assert_eq!(Document::read(&note).as_shown(&printed), printed);
}

#[test]
fn a_document_needs_an_ignored_sdk_test() {
    let docs = [Checked::example("examples/pricing")];
    let registered = [("pricing_runs", "examples/pricing/README.md")];
    rejects(
        &unregistered(&docs, &[], "documents::pricing_runs: test"),
        "no SDK test",
    );
    rejects(
        &unregistered(&docs, &registered, "documents::not_pricing_runs: test"),
        "is not ignored",
    );
}

#[test]
fn only_example_readmes_treat_ellipsis_as_omitted_output() {
    let example = Document::read(&Checked::example("examples/pricing"));
    let release = Document::read(&Checked::new(
        "docs/releases/2026.12.18.md",
        "docs/releases/2026.12.18",
    ));
    assert!(example.matches_output("...\n", "an omitted line\n"));
    assert!(!release.matches_output("...\n", "an omitted line\n"));
    assert!(release.matches_output("...\n", "...\n"));
}

/// TST-15: no target yields status 2. The first command shows the wrong
/// status alone, the second the wrong output alone.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
#[test]
fn wrong_status_and_wrong_output_fail_independently() {
    let root = scratch("wrong-console");
    write(
        &root,
        "demo.hgl",
        "module demo\ntest holds { assert true }\n",
    );
    write(
        &root,
        "README.md",
        "```console
$ hgl test .
not run  executable  demo::holds
rejection cases: 0 passed, 0 failed
executable cases: 1 not run: no target was given to run a test on
$ hgl test .
? 2
wrong output
```
",
    );
    let document = Document::read(&Checked::example(&root));
    let problems = run_commands(&document, &scratch("wrong-console-run"));
    assert_eq!(problems.len(), 2, "{problems:?}");
    rejects(&problems, "exited with status 2, and the document shows 0");
    rejects(&problems, "printed other output than the document shows");
}

/// #5295: each named test is to pass, a rejection among them. One in a source
/// that the release cannot run is to be declined, and no other. A test of the
/// same name in another module says nothing of it.
#[test]
fn a_named_test_that_did_not_pass_is_a_problem() {
    let output = "\
passed   executable  sheet.values::holds
passed   rejection   sheet.values::rejected
not run  executable  sheet.not_yet_run::later
not run  executable  sheet.values::declined
passed   executable  sheet.not_yet_run::runs_now
passed   executable  sheet.values::smoke
not run  executable  sheet.units::smoke
";
    let problems = |names: &[&str]| unmet_tests(output, names);
    assert_none(problems(&[
        "sheet.values::holds",
        "sheet.values::rejected",
        "sheet.not_yet_run::later",
        "sheet.values::smoke",
    ]));
    for name in [
        "sheet.values::declined",
        "sheet.values::missing",
        "sheet.values::old",
        "sheet.units::smoke",
        "holds",
    ] {
        rejects(&problems(&[name]), &format!("`{name}` did not pass"));
    }
    rejects(&problems(&["sheet.not_yet_run::runs_now"]), "it runs now");
    let failed = "FAILED   executable  sheet.values::holds: 1 == 2\n";
    assert_eq!(unmet_tests(failed, &["sheet.values::holds"]).len(), 2);
}

/// #5379: the run of the changed tests of a document and that of the others take
/// each test that `hgl test` lists, once. Here the changed one is a rejection case,
/// which is checked without a target too. The document is a small one: the cases of
/// the cheat sheet take more than a minute to check.
#[test]
fn the_other_tests_are_those_that_did_not_run() {
    const CHANGED: &str = "a::refused";
    let root = scratch("other-tests");
    let refused =
        "    # expect-error(type, \"type.mismatch\")\n    const fn bad() -> i64 => true\n";
    let first = format!(
        "module a

/**
Doubles a number.

Examples:
    ~~~hgl
    assert twice(2) == 4
    ~~~
*/
const fn twice(x: i64) -> i64 => x * 2
test holds {{ assert twice(1) == 2 }}
test refused {{
{refused}    assert bad() == 1
}}
test also_refused {{
{refused}    assert bad() == 2
}}
"
    );
    write(&root, "a.hgl", &first);
    let second = "module b
# expect-error(type, \"type.mismatch\")
const fn wrong() -> i64 => true
test holds { assert true }
integration_test live { assert true }
";
    write(&root, "b.hgl", second);

    let listed = |files: &[PathBuf], names: &[&str]| -> Vec<String> {
        let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
            .current_dir(&root)
            .args(["test", "."])
            .args(selection(files, names))
            .output()
            .expect("the hgl binary runs");
        let listing = text(&output.stdout);
        // With no target `hgl test` runs no test, and exits with 2 where it lists one.
        let status = if listing.contains("not run  ") { 2 } else { 0 };
        let errors = text(&output.stderr);
        assert_eq!(output.status.code(), Some(status), "{listing}{errors}");
        let mut names: Vec<_> = listing
            .lines()
            .filter_map(|line| {
                let rejected = line.strip_prefix("passed   rejection   ");
                // The name of a declaration's case is its place and has a space.
                line.strip_prefix("not run  executable  ")
                    .or(rejected.filter(|name| !name.contains(' ')))
            })
            .map(str::to_owned)
            .collect();
        names.sort();
        names
    };
    let changed = listed(&["a.hgl".into()], &[CHANGED]);
    assert_eq!(changed, [CHANGED]);

    let others = other_tests(&Checked::example(&root), &[CHANGED]);
    for name in ["a::also_refused", "a::holds", "b::holds"] {
        assert!(others.iter().any(|other| other == name), "{others:?}");
    }
    // The documentation example is a test too.
    assert_eq!(others.len(), 4, "{others:?}");
    let names: Vec<_> = others.iter().map(String::as_str).collect();
    let ran = listed(&[], &names);
    let mut both = [changed, ran].concat();
    both.sort();
    // None is there twice, as none is in the whole list.
    assert_eq!(both, listed(&[], &[]));
}
