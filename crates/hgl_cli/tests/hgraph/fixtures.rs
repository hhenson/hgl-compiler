//! Run whole directories of HGL tests on the native SDK. Each directory
//! is one program, including its library modules and rejection cases.

use std::path::Path;

use super::common::cases::{Suite, check_results};
use super::{argument, hgl_in, sdk_named, text};

/// TST-12 to TST-15, TST-17: account for every parsed case, even one
/// omitted entirely from an otherwise successful run.
pub(super) fn run(root: &Path, integration: bool) {
    if !sdk_named() {
        return;
    }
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
    check_results(root, &report, Suite::Native { integration });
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
