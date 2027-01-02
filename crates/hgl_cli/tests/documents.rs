//! The workspace's checked documents.
//!
//! A checked document is Markdown that shows HGL and the commands that
//! run it (`common/checked.rs`, `docs/examples.md`). Everything about one
//! is checked here, with no C++ SDK, but the commands it shows: running
//! those builds on the SDK, and `hgraph/documents.rs` does it, one test for
//! each document.

use std::path::Path;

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

use std::process::Command;

use checked::{
    Checked, Document, cheat_sheet, cheat_sheet_pages, checked_documents, commands,
    documentation_files, documentation_links, example_directories, example_sections,
    examples_index, index, links, pages, part_links, run_cases, run_commands, shown_code,
    shown_places, sources_accepted, table_code, tests_not_run, unexpected_results, unregistered,
};
use common::{argument, hgl, scratch, text, workspace, write};
use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::{CaseResult, Cause};
use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;
use hgl_runner::{CaseKind, CaseSite, Place, WrittenCase};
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
        .split_once("Reported with their place: in a graph, a `format`")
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
    write(&demo, "not_yet_checked.hgl", "module future\nday.year\n");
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

/// The result of `name`, an executable test in `file`.
fn result(file: &str, name: &str, outcome: Status, cause: Option<Cause>) -> CaseResult {
    CaseResult {
        site: CaseSite {
            module: "examples.not_yet_paid".into(),
            name: name.into(),
            place: Place {
                file: file.into(),
                line: 2,
                column: 6,
            },
        },
        kind: CaseKind::Executable,
        outcome,
        reason: None,
        cause,
    }
}

/// #5295, #5722: each case is to pass. Only the cheat sheet has sources of what
/// the target refuses, and the name of the file says which, not its module. A
/// build that failed leaves a test not run too, and is no refusal.
#[test]
fn a_result_that_the_document_does_not_have_is_a_problem() {
    let unsupported = || Some(Cause::Unsupported("a form".into()));
    let sheet = cheat_sheet();
    let example = Checked::example("examples/positions");
    let of = |checked: &Checked, file: &str, outcome, cause| {
        unexpected_results(checked, &[result(file, "a", outcome, cause)])
    };
    for (checked, file) in [
        (&sheet, "venue.hgl"),
        (&sheet, "not_yet.hgl"),
        (&sheet, "not_yesterday.hgl"),
        (&example, "venue.hgl"),
        (&example, "not_yet_run.hgl"),
    ] {
        assert_none(of(checked, file, Status::Passed, None));
        for cause in [unsupported(), None] {
            let problems = of(checked, file, Status::NotRun, cause);
            rejects(&problems, "it is to pass");
        }
        rejects(&of(checked, file, Status::Failed, None), "it is to pass");
    }
    for file in ["not_yet_run.hgl", "units/not_yet_run.hgl"] {
        let of = |outcome, cause| of(&sheet, file, outcome, cause);
        assert_none(of(Status::NotRun, unsupported()));
        rejects(&of(Status::NotRun, None), "it ended otherwise");
        rejects(&of(Status::Failed, None), "it ended otherwise");
        rejects(&of(Status::Passed, None), "it runs now");
    }
    // A rejection case is the compiler's own, and is to pass there too.
    let mut rejection = result("not_yet_checked.hgl", "fn whole", Status::Passed, None);
    rejection.kind = CaseKind::Rejection;
    assert_none(unexpected_results(&sheet, &[rejection]));
}

/// The cases that `source`, the file `file` of a document, writes.
fn written(source: &Path, file: &str) -> Vec<WrittenCase> {
    let roots = [SourcePath::given(source.to_owned())];
    let parsed = parse_program_as_written(&roots, Default::default(), true).expect("a source");
    let mut cases = hgl_runner::written_cases(&parsed.sources, &parsed.files, &parsed.diagnostics);
    for case in &mut cases {
        case.place.file = file.into();
    }
    cases
}

/// The target refuses each test of this source before a build, so that none
/// needs the SDK. The source stands alone here: an error in another one of the
/// sheet is for that one's tests.
#[test]
fn the_cheat_sheets_refused_tests_are_refused_for_a_form() {
    let root = scratch("refused-sources");
    let file = "not_yet_run.hgl";
    let source = write(&root, file, &read_text(&cheat_sheet().sources.join(file)));
    let sheet = Checked::new(cheat_sheet().document, &root);
    let cases = written(Path::new(&source), file);
    assert!(!cases.is_empty());
    assert_none(run_cases(&sheet, &scratch("refused-tests"), &cases));
}

/// #5722: the same test in an example is to pass, whatever its module is called.
#[test]
fn an_example_has_no_refused_tests() {
    let root = scratch("refused-example");
    let refused = read_text(&cheat_sheet().sources.join("not_yet_run.hgl"));
    let (source, _) = refused.split_once("# EXPR-17").expect("the first test");
    let source = source.replace("module sheet.", "module examples.");
    write(&root, "venue.hgl", &source);
    let cases = written(&root.join("venue.hgl"), "venue.hgl");
    assert_eq!(cases.len(), 1);
    let problems = run_cases(
        &Checked::example(&root),
        &scratch("refused-example-run"),
        &cases,
    );
    rejects(
        &problems,
        "`examples.not_yet_run::values_of_a_dictionary`: it is to pass",
    );
}

/// TST-14, TST-18: a declaration's or a file's rejection runs by its path alone,
/// and no test beside it does. A case that the run does not have is a problem.
/// Linux and macOS take a colon in a source's name.
#[test]
fn a_rejection_case_with_no_name_runs_by_its_file() {
    let root = scratch("unnamed-rejections");
    let file = if cfg!(windows) {
        "lots.hgl"
    } else {
        "desk:lots.hgl"
    };
    write(
        &root,
        file,
        concat!(
            "module m\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn wrong() -> i64 => true\n",
            "test beside { assert false }\n",
        ),
    );
    write(
        &root,
        "second.hgl",
        concat!(
            "# expect-error(module, \"module.duplicate_unnamed\")\n",
            "module m\n",
            "test inside { assert true }\n",
        ),
    );
    let mut cases = written(&root.join(file), file);
    cases.retain(|case| case.kind == CaseKind::Rejection);
    cases.extend(written(&root.join("second.hgl"), "second.hgl"));
    assert_eq!(cases.len(), 2);
    let checked = Checked::example(&root);
    let copy = scratch("unnamed-rejections-run");
    assert_none(run_cases(&checked, &copy, &cases));
    cases[0].place.line += 1;
    let problems = run_cases(&checked, &copy, &cases);
    rejects(&problems, &format!("the case at {file}:4 did not run"));
}

/// #5379, UNIT-2: an empty case list checks the surviving sources and rejection
/// cases without building executable tests (no SDK required), and still fails
/// when a surviving source imports a removed module.
#[test]
fn an_empty_case_list_checks_surviving_sources_for_broken_imports() {
    let root = scratch("empty-case-list");
    write(
        &root,
        "helper.hgl",
        "module sheet.helper\nexport const fn val() -> i64 => 1\n",
    );
    write(
        &root,
        "consumer.hgl",
        concat!(
            "module sheet.consumer\n",
            "use sheet.helper::{val}\n",
            "const fn doubled() -> i64 => val() + val()\n",
            "test not_compiled { assert false }\n",
        ),
    );
    write(
        &root,
        "rejected.hgl",
        concat!(
            "module sheet.rejected\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn bad() -> i64 => true\n",
        ),
    );
    let sheet = Checked::new(cheat_sheet().document, &root);
    assert_none(run_cases(&sheet, &scratch("empty-case-list-run"), &[]));

    std::fs::remove_file(root.join("helper.hgl")).unwrap();
    let problems = run_cases(&sheet, &scratch("empty-case-list-broken"), &[]);
    rejects(&problems, "import.unknown_module");
    rejects(&problems, "sheet.helper");
}

/// LIB-12, NATIVE-7: an example with `hgl.toml` runs selected cases from its
/// manifest so that providers beside it are found.
#[test]
fn an_example_with_a_manifest_uses_it_for_selected_cases() {
    let root = scratch("manifest-example");
    write(&root, "hgl.toml", "source = [\".\"]\n");
    write(
        &root,
        "m.hgl",
        concat!(
            "module demo.manifest\n",
            "native const fn outline<R>() -> str\n",
            "    requires R in struct\n",
            "struct Row { id: i64 }\n",
            "test checks { assert outline<Row>() == \"\" }\n",
        ),
    );
    let cases = written(&root.join("m.hgl"), "m.hgl");
    assert_eq!(cases.len(), 1);
    let problems = run_cases(
        &Checked::example(&root),
        &scratch("manifest-example-run"),
        &cases,
    );
    rejects(&problems, "it has no header: `hgl prepare` writes one");
}

/// LIB-12, #5992: an example with a manifest runs as its project. The target
/// then refuses this native for where it is declared, and not for want of a
/// manifest. It does so before a build, so that the test needs no SDK.
#[test]
fn an_example_with_a_manifest_runs_as_its_project() {
    let root = scratch("project-example");
    write(
        &root,
        "hgl.toml",
        "source = [\"src\"]\ntests = [\"cases\"]\n",
    );
    write(&root, "src/plain.hgl", "module demo.plain\n");
    let file = "cases/more.hgl";
    write(
        &root,
        file,
        "module demo.more\nnative const fn one() -> i64\ntest its_own { assert one() == 1 }\n",
    );
    let cases = written(&root.join(file), file);
    assert_eq!(cases.len(), 1);
    let problems = run_cases(
        &Checked::example(&root),
        &scratch("project-example-run"),
        &cases,
    );
    rejects(&problems, "`demo.more::its_own`: it is to pass");
    rejects(&problems, "declared under the manifest's `tests`");
    assert!(!problems[0].contains("did not run"), "{problems:?}");
}

/// SDOC-9, TST-14, LIB-12, #5992: name discovery resolves the manifest's roots
/// rather than the whole copied directory, so an excluded directory cannot
/// shift a documentation example's occurrence suffix.
#[test]
fn a_manifest_example_ignores_excluded_directories_when_naming_examples() {
    let root = scratch("excluded-dir-example");
    write(&root, "hgl.toml", "source = [\"src\"]\n");
    write(
        &root,
        "archived/extra.hgl",
        concat!(
            "module demo.more part archived\n",
            "/**\n",
            "Archived overload.\n",
            "\n",
            "Examples:\n",
            "    ```hgl\n",
            "    assert demo(1) == 1\n",
            "    ```\n",
            "*/\n",
            "const fn demo(x: i64) -> i64 => x\n",
        ),
    );
    let file = "src/active.hgl";
    write(
        &root,
        file,
        concat!(
            "module demo.more part current\n",
            "native const fn outline<R>() -> str\n",
            "    requires R in struct\n",
            "struct Row { id: i64 }\n",
            "/**\n",
            "Active overload.\n",
            "\n",
            "Examples:\n",
            "    ```hgl\n",
            "    assert demo() == \"\"\n",
            "    ```\n",
            "*/\n",
            "const fn demo() -> str => outline<Row>()\n",
        ),
    );
    let cases = written(&root.join(file), file);
    assert_eq!(cases.len(), 1);
    let problems = run_cases(
        &Checked::example(&root),
        &scratch("excluded-dir-example-run"),
        &cases,
    );
    rejects(&problems, "`demo.more::demo#example-1`: it is to pass");
    rejects(&problems, "it has no header: `hgl prepare` writes one");
    assert!(!problems[0].contains("did not run"), "{problems:?}");
    assert!(!problems[0].contains("demo~2#example-1"), "{problems:?}");
}

/// LIB-6, #5992: name discovery shares project root validation with execution,
/// so a manifest whose `source` names a file is refused during discovery too.
#[test]
fn a_manifest_with_a_file_source_root_is_refused() {
    let root = scratch("file-source-root");
    write(&root, "hgl.toml", "source = [\"src/m.hgl\"]\n");
    let file = "src/m.hgl";
    write(
        &root,
        file,
        "module demo.file_root\ntest ok { assert true }\n",
    );
    let cases = written(&root.join(file), file);
    assert_eq!(cases.len(), 1);
    let problems = run_cases(
        &Checked::example(&root),
        &scratch("file-source-root-run"),
        &cases,
    );
    rejects(&problems, "the copied sources could not be read");
}

/// TST-14, #5992: name discovery matches cases even when the scratch directory
/// is reached through a symlinked parent.
#[cfg(unix)]
#[test]
fn a_symlinked_scratch_directory_matches_discovered_cases() {
    let root = scratch("symlink-example");
    write(&root, "hgl.toml", "source = [\"src\"]\n");
    let file = "src/m.hgl";
    write(
        &root,
        file,
        concat!(
            "module demo.symlink\n",
            "native const fn outline<R>() -> str\n",
            "    requires R in struct\n",
            "struct Row { id: i64 }\n",
            "test checks { assert outline<Row>() == \"\" }\n",
        ),
    );
    let cases = written(&root.join(file), file);
    assert_eq!(cases.len(), 1);
    let host = scratch("symlink-example-host");
    let real = host.join("real");
    let link = host.join("link");
    std::fs::create_dir_all(&real).unwrap();
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let problems = run_cases(&Checked::example(&root), &link.join("run"), &cases);
    rejects(&problems, "`demo.symlink::checks`: it is to pass");
    rejects(&problems, "it has no header: `hgl prepare` writes one");
    assert!(!problems[0].contains("did not run"), "{problems:?}");

    let plain = scratch("symlink-plain");
    let refused = read_text(&cheat_sheet().sources.join("not_yet_run.hgl"));
    let (source, _) = refused.split_once("# EXPR-17").expect("the first test");
    let source = source.replace("module sheet.", "module examples.");
    write(&plain, "sub/venue.hgl", &source);
    let plain_cases = written(&plain.join("sub/venue.hgl"), "sub/venue.hgl");
    assert_eq!(plain_cases.len(), 1);
    let plain_problems = run_cases(&Checked::example(&plain), &link.join("plain"), &plain_cases);
    rejects(
        &plain_problems,
        "`examples.not_yet_run::values_of_a_dictionary`: it is to pass",
    );
    assert!(
        !plain_problems[0].contains("did not run"),
        "{plain_problems:?}"
    );
}

/// TST-14, #5992: to find the name of a test checks no rejection case.
#[test]
fn a_tests_name_is_found_without_a_check() {
    let root = scratch("names-alone");
    let file = "lots.hgl";
    write(
        &root,
        file,
        concat!(
            "module m\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn wrong() -> i64 => true\n",
            "test beside { assert true }\n",
        ),
    );
    let mut cases = written(&root.join(file), file);
    cases.retain(|case| case.kind == CaseKind::Executable);
    assert_eq!(cases.len(), 1);
    // No test is there, so that what the search for the name printed is shown.
    cases[0].place.line += 1;
    let problems = run_cases(
        &Checked::example(&root),
        &scratch("names-alone-run"),
        &cases,
    );
    rejects(&problems, "the sources list no such test");
    assert!(!problems[0].contains("rejection"), "{problems:?}");
}
