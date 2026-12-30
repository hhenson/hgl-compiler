//! Run whole directories of HGL tests on the native SDK. Each directory
//! is one program, including its library modules and rejection cases.

use std::collections::HashSet;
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

/// Run every case of the program in `root`.
pub(super) fn run(root: &Path, integration: bool) {
    if sdk_named() {
        run_cases(root, integration, None);
    }
}

/// Run a suite's folder, or the one file of it that [`FILE`] names.
fn run_suite(root: &Path, integration: bool) {
    let file = std::env::var_os(FILE).map(|file| root.join(file));
    if sdk_named() {
        run_cases(root, integration, file.as_deref());
    }
}

/// TST-12 to TST-15, TST-17: account for every parsed case, even one
/// omitted entirely from an otherwise successful run.
fn run_cases(root: &Path, integration: bool, only: Option<&Path>) {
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
    if let Some(file) = only {
        args.extend(["--test-path".to_owned(), argument(file)]);
        // The path alone selects what runs. The names also keep the
        // folder's other tests out of the native build.
        for name in test_names(root, file, integration) {
            args.extend(["--test".to_owned(), name]);
        }
    }
    let args: Vec<_> = args.iter().map(String::as_str).collect();
    let output = hgl_in(&args, &[], &[]);
    assert!(
        output.status.success(),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );
    check_results(root, &report, Suite::Native { integration }, only);
}

/// What `--test` calls each case of `file` that a run of its suite selects:
/// its tests, those with expected errors included, and its documentation
/// examples. A declaration's expected error has no such name, and the path
/// alone selects it.
fn test_names(root: &Path, file: &Path, integration: bool) -> Vec<String> {
    let listing = tempfile::tempdir().unwrap();
    let report = listing.path().join("cases.json");
    let (root, shown, json) = (argument(root), argument(file), argument(&report));
    let mut args = vec!["test", &root, "--test-path", &shown];
    args.extend(["--results-json", &json]);
    if integration {
        args.push("--integration");
    }
    // Without a target this lists the cases and builds nothing.
    let output = hgl_in(&args, &[], &[]);
    let rows = std::fs::read(&report).unwrap_or_else(|_| {
        panic!("{}{}", text(&output.stdout), text(&output.stderr));
    });
    let cases: Vec<CaseResult> = serde_json::from_slice(&rows).unwrap();
    let parsed = parse_program_as_written(
        &[SourcePath::given(file.to_owned())],
        Default::default(),
        true,
    )
    .unwrap();
    let rejections: HashSet<_> =
        hgl_runner::rejection_identities(&parsed.sources, &parsed.files, &parsed.diagnostics)
            .into_iter()
            .collect();
    cases
        .into_iter()
        .map(|case| {
            let name = format!("{}::{}", case.site.module, case.site.name);
            (case.kind, name)
        })
        .filter(|(kind, name)| *kind == CaseKind::Executable || rejections.contains(name))
        .map(|(_, name)| name)
        .collect()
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
    run_cases(&root, false, Some(Path::new(&file)));
}

// Each folder has its own libtest name so the SDK pool can schedule
// independent builds and select the pull request gate as before.
// The name is the folder's, with `_` for `/`: the packed runner finds the
// suite of a changed fixture by it.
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

suite!(calls, "calls");
suite!(collections, "collections");
suite!(elements, "elements");
suite!(integration, "integration");
// EXPR-33: these make_set_ and make_dict_ candidates apply program-wide.
suite!(literals, "literals");
suite!(operators, "operators");
suite!(temporal, "temporal");
suite!(values, "values");
suite!(windows, "windows");

suite!(full_atomic, "full/atomic");

// EXPR-14: a candidate with an ordinary abs parameter would change
// the diagnostic for eq_ in the generics suite.
suite!(full_candidates, "full/candidates");
suite!(full_collections, "full/collections");
suite!(full_constraints, "full/constraints");
suite!(full_generics, "full/generics");
suite!(full_graph, "full/graph");
suite!(full_keyed, "full/keyed");
suite!(full_modules, "full/modules");
suite!(full_operators, "full/operators");
suite!(full_packs, "full/packs");
suite!(full_timing, "full/timing");

suite!(branches, "branches");
suite!(calls_and_types, "calls_and_types");
suite!(captures, "captures");
suite!(map_children, "map_children");
suite!(outputs, "outputs");
suite!(selection, "selection");
suite!(services, "services");
suite!(struct_connections, "struct_connections");
suite!(validity, "validity");

suite!(full_branches, "full/branches");
suite!(full_formatting, "full/formatting");
suite!(full_nullable, "full/nullable");
suite!(full_places, "full/places");
suite!(full_services, "full/services");
suite!(full_types, "full/types");
suite!(full_validity, "full/validity");
suite!(full_wakes, "full/wakes");
