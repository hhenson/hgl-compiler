//! Run whole directories of HGL tests on the native SDK. Each directory
//! is one program, including its library modules and rejection cases.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use hgl_driver::case_results::CaseResult;
use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;
use hgl_runner::CaseKind;

use super::cases::{Suite, check_results};
use super::{argument, hgl_in, scratch, sdk_named, text, write};

/// Names one file by its path in its suite's folder. The suite then builds
/// and runs that file's cases alone, with the whole folder still its program.
/// The packed runner sets it for a fixture that a change edits (#4478).
const FILE: &str = "HGL_FIXTURE_FILE";
/// Several selected paths, encoded with the platform path-list separator.
const FILES: &str = "HGL_FIXTURE_FILES";

/// Run every case of the program in `root`.
pub(super) fn run(root: &Path, integration: bool) {
    if sdk_named() {
        run_cases(root, integration, &[], &[]);
    }
}

/// Run a suite's folder, or the files selected by the changed-fixture check.
fn run_suite(root: &Path, integration: bool) {
    if !sdk_named() {
        return;
    }
    if let Some(files) = std::env::var_os(FILES) {
        let files: Vec<_> = std::env::split_paths(&files)
            .map(|file| root.join(file))
            .collect();
        let paths: Vec<_> = files.iter().map(|file| file.as_path()).collect();
        run_selected(root, integration, &paths);
    } else if let Some(file) = std::env::var_os(FILE) {
        let file = root.join(file);
        run_file(root, integration, &file);
    } else {
        run_cases(root, integration, &[], &[]);
    }
}

fn run_file(root: &Path, integration: bool, file: &Path) {
    let names = test_names(root, file, integration);
    run_cases(root, integration, &[file], &names);
}

/// TST-14, TST-17: list once, then run the union of the unambiguous names.
/// An unsafe file keeps the single-file path and selectors.
fn run_selected(root: &Path, integration: bool, paths: &[&Path]) {
    let listing = list_cases(root, paths, integration);
    let names = listing.ok().map(|rows| batch_names(paths, &rows));
    let mut failure = None;
    let mut next = 0;
    while next < paths.len() {
        let start = next;
        next += 1;
        let batched = names.as_ref().is_some_and(|names| names[start].is_some());
        if batched {
            let names = names.as_ref().unwrap();
            while next < paths.len() && names[next].is_some() {
                next += 1;
            }
        }
        // Like separate harnesses, a failed fixture must leave the next one
        // a chance to run. Resume the first panic once all groups have run.
        let result = std::panic::catch_unwind(|| {
            if batched {
                let names: Vec<_> = names.as_ref().unwrap()[start..next]
                    .iter()
                    .flatten()
                    .flatten()
                    .cloned()
                    .collect();
                run_cases(root, integration, &paths[start..next], &names);
            } else {
                run_file(root, integration, paths[start]);
            }
        });
        if let Err(error) = result {
            failure.get_or_insert(error);
        }
    }
    if let Some(error) = failure {
        std::panic::resume_unwind(error);
    }
}

/// Find files whose listing has unique name selectors for every row.
/// A declaration rejection uses its location instead of a test identity.
fn batch_names(paths: &[&Path], rows: &[CaseResult]) -> Vec<Option<Vec<String>>> {
    let mut counts = HashMap::new();
    for row in rows {
        *counts.entry(identity(row)).or_insert(0) += 1;
    }
    paths
        .iter()
        .map(|file| {
            let shown = file.to_string_lossy();
            let rejections = rejection_names(file);
            let names = rows
                .iter()
                .filter(|row| row.site.place.file == shown)
                .map(|row| {
                    let name = identity(row);
                    (counts[&name] == 1
                        && (row.kind == CaseKind::Executable || rejections.contains(&name)))
                    .then_some(name)
                })
                .collect::<Option<Vec<_>>>()?;
            (!names.is_empty()).then_some(names)
        })
        .collect()
}

fn identity(case: &CaseResult) -> String {
    format!("{}::{}", case.site.module, case.site.name)
}

/// TST-12 to TST-15, TST-17: account for every parsed case, even one
/// omitted entirely from an otherwise successful run.
fn run_cases(root: &Path, integration: bool, only: &[&Path], names: &[String]) -> Vec<CaseResult> {
    let scratch = tempfile::tempdir().unwrap();
    let report = scratch.path().join("results.json");
    let mut args = vec![
        "test".to_owned(),
        argument(root),
        "--target".to_owned(),
        "hgraph".to_owned(),
        "--results-json".to_owned(),
        argument(&report),
    ];
    if integration {
        args.push("--integration".to_owned());
    }
    for file in only {
        args.extend(["--test-path".to_owned(), argument(file)]);
    }
    // The names keep the other files' tests out of the native build.
    for name in names {
        args.extend(["--test".to_owned(), name.clone()]);
    }
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let output = hgl_in(&args, &[], &[]);
    assert!(
        output.status.success(),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );
    check_results(root, &report, Suite::Native { integration }, only)
}

/// What `--test` calls each case of `file` that a run of its suite selects:
/// its tests, those with expected errors included, and its documentation
/// examples. A declaration's expected error has no such name, and the path
/// alone selects it.
fn test_names(root: &Path, file: &Path, integration: bool) -> Vec<String> {
    let cases = list_cases(root, &[file], integration).unwrap_or_else(|error| panic!("{error}"));
    let rejections = rejection_names(file);
    cases
        .iter()
        .map(|case| (case.kind, identity(case)))
        .filter(|(kind, name)| *kind == CaseKind::Executable || rejections.contains(name))
        .map(|(_, name)| name)
        .collect()
}

fn rejection_names(file: &Path) -> HashSet<String> {
    let parsed = parse_program_as_written(
        &[SourcePath::given(file.to_owned())],
        Default::default(),
        true,
    )
    .unwrap();
    hgl_runner::rejection_identities(&parsed.sources, &parsed.files, &parsed.diagnostics)
        .into_iter()
        .collect()
}

/// List just the selected cases without building for the SDK. Rejection
/// cases can fail this command and still have a complete listing.
fn list_cases(root: &Path, paths: &[&Path], integration: bool) -> Result<Vec<CaseResult>, String> {
    let listing = tempfile::tempdir().unwrap();
    let report = listing.path().join("cases.json");
    let (root, json) = (argument(root), argument(&report));
    let files: Vec<_> = paths.iter().map(|path| argument(path)).collect();
    let mut args = vec!["test", &root, "--results-json", &json];
    for file in &files {
        args.extend(["--test-path", file]);
    }
    if integration {
        args.push("--integration");
    }
    let output = hgl_in(&args, &[], &[]);
    let rows = std::fs::read(&report)
        .map_err(|_| format!("{}{}", text(&output.stdout), text(&output.stderr)))?;
    serde_json::from_slice(&rows).map_err(|error| error.to_string())
}

/// TST-14, TST-17, SDOC-9: the names of one file's cases, as its suite
/// selects them. An annotation can put a test's name below its first line.
#[test]
fn a_fixture_names_the_tests_its_suite_runs() {
    let root = scratch("fixture-names");
    write(
        &root,
        "beside.hgl",
        "module demo.beside\ntest other { assert true }\n",
    );
    let file = write(
        &root,
        "one.hgl",
        concat!(
            "module demo.one\n",
            "/** Value.\n\nExamples:\n    ~~~hgl\n    assert true\n    ~~~\n*/\n",
            "const fn shown() -> i64 => 1\n",
            "test passes { assert true }\n",
            "integration_test live { assert true }\n",
            "test rejected {\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    assert 1\n",
            "}\n",
            "@timeout(5s)\n",
            "integration_test live_rejected {\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    assert 1\n",
            "}\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn standalone() -> i64 => true\n",
        ),
    );
    let names = |integration| -> HashSet<_> {
        test_names(&root, Path::new(&file), integration)
            .into_iter()
            .collect()
    };
    let expected = |names: &[&str]| -> HashSet<_> {
        names
            .iter()
            .map(|name| format!("demo.one::{name}"))
            .collect()
    };
    let unit = ["shown#example-1", "passes", "rejected"];
    assert_eq!(names(false), expected(&unit));
    let live = ["live", "live_rejected"];
    assert_eq!(names(true), expected(&[&unit[..], &live].concat()));
}

/// TST-13, TST-15: one file's run has its companion module, and not the
/// cases of the files beside it. Expected errors need no SDK.
#[test]
fn a_fixture_runs_with_its_companions_and_without_their_cases() {
    let root = scratch("fixture-file");
    write(
        &root,
        "library.hgl",
        concat!(
            "module demo.library\n",
            "export const fn answer() -> i64 => 42\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn unmet() -> i64 => 1\n",
        ),
    );
    let file = write(
        &root,
        "one.hgl",
        concat!(
            "module demo.one\n",
            "use demo.library::{answer}\n",
            "export const fn doubled() -> i64 => answer() + answer()\n",
            "# expect-error(type, \"type.mismatch\")\n",
            "const fn standalone() -> i64 => true\n",
            "test rejected {\n",
            "    # expect-error(type, \"type.mismatch\")\n",
            "    assert 1\n",
            "}\n",
        ),
    );
    run_file(&root, false, Path::new(&file));
}

/// TST-13 to TST-15: named rejections need no SDK. Compare the same
/// results when their files are selected together and independently.
#[test]
fn batched_fixtures_match_their_single_runs() {
    let root = scratch("fixture-batch");
    write(
        &root,
        "library.hgl",
        "module demo.library\nexport const fn answer() -> i64 => 42\n",
    );
    let fixtures: Vec<_> = ["one", "two"].iter().map(|module| {
        write(&root, &format!("{module}.hgl"), &format!(
            "module demo.{module}\nuse demo.library::{{answer}}\ntest rejected {{\n    # expect-error(type, \"type.mismatch\")\n    assert answer()\n}}\n"
        ))
    }).collect();
    let paths: Vec<_> = fixtures.iter().map(Path::new).collect();
    let listing = list_cases(&root, &paths, false).unwrap();
    let names = batch_names(&paths, &listing);
    assert_eq!(
        names,
        [
            Some(vec!["demo.one::rejected".to_owned()]),
            Some(vec!["demo.two::rejected".to_owned()]),
        ]
    );
    let union: Vec<_> = names.into_iter().flatten().flatten().collect();
    let batched = run_cases(&root, false, &paths, &union);
    let singles = paths
        .iter()
        .flat_map(|file| {
            let names = test_names(&root, file, false);
            run_cases(&root, false, &[*file], &names)
        })
        .collect();
    let rows = |cases: Vec<CaseResult>| {
        cases
            .into_iter()
            .map(|row| ((row.kind, row.site.place), row.outcome))
            .collect::<HashMap<_, _>>()
    };
    assert_eq!(rows(batched), rows(singles));
}

// Each folder has its own libtest name so the SDK pool can schedule
// independent builds and select the pull request gate as before.
macro_rules! suite {
    ($name:ident, $folder:literal) => {
        #[test]
        #[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
        fn $name() {
            let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
                .join("tests/hgraph/fixtures")
                .join($folder);
            run_suite(&root, $folder == "integration");
        }
    };
}

sdk_folders!(suite);
