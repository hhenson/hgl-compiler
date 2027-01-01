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
/// Where the packed runner receives indices requiring individual harnesses.
const ISOLATED: &str = "HGL_FIXTURE_ISOLATED";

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
        let isolated = std::env::var_os(ISOLATED).expect("batch isolation report path");
        run_selected(root, integration, &paths, Path::new(&isolated));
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
/// Report isolated files before running the eligible prefix. The pack
/// dispatches the remaining work starting with the first isolated file.
fn run_selected(
    root: &Path,
    integration: bool,
    paths: &[&Path],
    isolated: &Path,
) -> Vec<CaseResult> {
    let names = list_cases(root, paths, integration).map_or_else(
        |_| vec![None; paths.len()],
        |rows| batch_names(paths, &rows),
    );
    let separate: Vec<_> = names
        .iter()
        .enumerate()
        .filter_map(|(index, names)| names.is_none().then_some(index))
        .collect();
    let prefix = separate.first().copied().unwrap_or(paths.len());
    // Publish atomically so a deadline cannot expose a truncated report.
    let mut report = tempfile::NamedTempFile::new_in(isolated.parent().unwrap()).unwrap();
    serde_json::to_writer(report.as_file_mut(), &separate).unwrap();
    report.persist_noclobber(isolated).unwrap();
    if prefix == 0 {
        Vec::new()
    } else {
        let union: Vec<_> = names.into_iter().take(prefix).flatten().flatten().collect();
        run_cases(root, integration, &paths[..prefix], &union)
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

/// TST-13 to TST-15: compare native execution results with the same
/// executable cases run together and independently.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn batched_fixtures_match_their_single_runs() {
    if !sdk_named() {
        return;
    }
    let root = scratch("fixture-batch");
    write(
        &root,
        "library.hgl",
        "module demo.library\nexport const fn answer() -> i64 => 42\n",
    );
    let fixtures: Vec<_> = ["one", "two"].iter().map(|module| {
        write(&root, &format!("{module}.hgl"), &format!(
            "module demo.{module}\nuse demo.library::{{answer}}\ntest passes {{ assert answer() == 42 }}\n"
        ))
    }).collect();
    let paths: Vec<_> = fixtures.iter().map(Path::new).collect();
    let report = tempfile::tempdir().unwrap();
    let isolated = report.path().join("isolated.json");
    let batched = run_selected(&root, false, &paths, &isolated);
    assert_eq!(batched.len(), 2);
    assert_eq!(std::fs::read_to_string(isolated).unwrap(), "[]");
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

/// RED-2, RED-3, RED-5: exercise Core's own ordered and tree folds until
/// the pin includes the fixed-list trace from #2351.
#[test]
#[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
fn nullable_fixed_list_reductions() {
    if !sdk_named() {
        return;
    }
    let root = tempfile::tempdir().unwrap();
    write(
        root.path(),
        "mapping.hgl",
        hgl_test_paths::fixture!("spec/hgl_core/tests/core_conformance/mapping.hgl"),
    );
    let trace = write(
        root.path(),
        "nullable_rows.hgl",
        hgl_test_paths::fixture!(
            "crates/hgl_cli/tests/fixtures/core_conformance.nullable_rows.hgl"
        ),
    );
    run_file(root.path(), false, Path::new(&trace));
}

// Each folder has its own libtest name so the SDK pool can schedule
// independent builds and select the pull request gate as before.
macro_rules! suite {
    ($name:ident, $folder:literal) => {
        #[test]
        #[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
        fn $name() {
            // The generated C++ names its sources as they are given. A path
            // from the crate, where Cargo and the pack both start a test
            // program, is the same in each run, so objects can be reused (#5595).
            let root = Path::new("tests/hgraph/fixtures").join($folder);
            run_suite(&root, $folder == "integration");
        }
    };
}

sdk_folders!(suite);
