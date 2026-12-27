//! Run whole directories of HGL tests on the native SDK. Each directory
//! is one program, including its library modules and rejection cases.

use std::collections::HashSet;
use std::fs;
use std::path::Path;

use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::CaseResult;
use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;

use super::common::cases::sources_below;
use super::{argument, hgl_in, sdk_named, text};

/// TST-12 to TST-15, TST-17: account for every parsed case, even one
/// omitted entirely from an otherwise successful run.
pub(super) fn run(root: &Path, integration: bool) {
    if !sdk_named() {
        return;
    }
    // UNIT-1: enumerate files independently so a missed directory entry
    // in the CLI cannot also disappear from the expected cases.
    let files: Vec<_> = sources_below(root)
        .into_iter()
        .map(SourcePath::given)
        .collect();
    let parsed = parse_program_as_written(&files, Default::default(), true).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let report = scratch.path().join("results.json");
    let directory = argument(root);
    let json = argument(&report);
    let mut args = vec![
        "test",
        &directory,
        "--target",
        "hgraph",
        "--results-json",
        &json,
    ];
    if integration {
        args.push("--integration");
    }
    let output = hgl_in(&args, &[], &[]);
    assert!(
        output.status.success(),
        "{}{}",
        text(&output.stdout),
        text(&output.stderr)
    );
    let cases: Vec<CaseResult> = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    let mut expected: HashSet<_> = hgl_runner::inventory(
        &parsed.sources,
        &parsed.files,
        &parsed.diagnostics,
        integration,
    )
    .into_iter()
    .collect();
    assert!(!expected.is_empty(), "no cases in {}", root.display());
    for case in cases {
        let site = case.site;
        assert_eq!(case.outcome, Status::Passed, "{site:?}: {:?}", case.reason);
        assert!(
            expected.remove(&(case.kind, site.place.clone())),
            "unexpected or duplicate case: {site:?}"
        );
    }
    assert!(expected.is_empty(), "missing cases: {expected:?}");
}

// Each folder has its own libtest name so the SDK pool can schedule
// independent builds and select the pull request gate as before.
macro_rules! suite {
    ($name:ident, $folder:literal) => {
        #[test]
        #[ignore = "needs hgraph's C++ SDK, named by HGL_HGRAPH_SDK"]
        fn $name() {
            let root = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("tests/hgraph/fixtures")
                .join($folder);
            run(&root, $folder == "integration");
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
suite!(validity, "validity");

suite!(full_branches, "full/branches");
suite!(full_formatting, "full/formatting");
suite!(full_nullable, "full/nullable");
suite!(full_places, "full/places");
suite!(full_services, "full/services");
suite!(full_types, "full/types");
suite!(full_validity, "full/validity");
suite!(full_wakes, "full/wakes");
