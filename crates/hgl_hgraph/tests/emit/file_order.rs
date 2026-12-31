//! UNIT-1, UNIT-14: compare the hgraph target's C++ across input orders.

use std::path::PathBuf;

use super::{Diagnostics, fs, parse_files, render, walk};
use hgl_hgraph::{CALLABLE_LIMITS, File, runtime, transpile_for};

const EXTRA: (&str, &str) = ("extra.hgl", "module unrelated\n");

/// TST-13: omit rejection cases just as the driver does. Compare even
/// partial output for programs that reach an unsupported target form.
fn written(files: &[(&str, &str)]) -> Vec<File> {
    let (sources, parsed, front_end) = parse_files(files);
    let mut diagnostics = Diagnostics::new();
    let program = hgl_runner::surviving_program(
        &sources,
        &parsed,
        &front_end,
        hgl_runner::Analysis::Tests,
        &mut diagnostics,
    );
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let name = |at: hgl_diagnostics::Location| sources.file(at.file).name().to_string();
    transpile_for(&lowered, &runtime::provides, Some(&name), &mut diagnostics).files
}

/// UNIT-1: change the actual FileIds, keeping source names and text.
fn check_order(paths: &[PathBuf]) {
    let sources: Vec<_> = paths
        .iter()
        .map(|path| fs::read_to_string(path).unwrap())
        .collect();
    let mut files: Vec<_> = paths
        .iter()
        .zip(&sources)
        .map(|(path, text)| (path.file_name().unwrap().to_str().unwrap(), text.as_str()))
        .collect();
    files.push(EXTRA);
    let output = written(&files);
    files.reverse();
    let reversed = written(&files);
    assert_eq!(output.len(), reversed.len(), "{paths:?}");
    for (a, b) in output.iter().zip(reversed) {
        assert_eq!(a.path, b.path, "{paths:?}");
        assert!(a.text == b.text, "{paths:?}: {} differs", a.path);
    }
}

fn sdk_fixtures() -> PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../hgl_cli/tests/hgraph/fixtures")
}

/// UNIT-1: the SDK harness builds a whole folder as one program. Keep
/// all its module parts, imports and operator candidates together.
fn check_sdk_folder(folder: &str) {
    let mut paths: Vec<_> = fs::read_dir(sdk_fixtures().join(folder))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    assert!(!paths.is_empty());
    check_order(&paths);
}

/// One test for each folder, so that they run on all the threads (#4677).
macro_rules! sdk_folders {
    ($($name:ident: $folder:literal,)*) => {
        const SDK_FOLDERS: &[&str] = &[$($folder),*];

        mod sdk_output_is_independent_of_file_order {
            $(
                #[test]
                fn $name() {
                    super::check_sdk_folder($folder);
                }
            )*
        }
    };
}

// `alone` is the fixture beside the folders.
sdk_folders! {
    alone: "",
    branches: "branches",
    calls: "calls",
    calls_and_types: "calls_and_types",
    captures: "captures",
    collections: "collections",
    elements: "elements",
    full_atomic: "full/atomic",
    full_branches: "full/branches",
    full_candidates: "full/candidates",
    full_collections: "full/collections",
    full_constraints: "full/constraints",
    full_formatting: "full/formatting",
    full_generics: "full/generics",
    full_graph: "full/graph",
    full_keyed: "full/keyed",
    full_modules: "full/modules",
    full_nullable: "full/nullable",
    full_packs: "full/packs",
    full_places: "full/places",
    full_services: "full/services",
    full_timing: "full/timing",
    full_types: "full/types",
    full_validity: "full/validity",
    full_wakes: "full/wakes",
    integration: "integration",
    literals: "literals",
    map_children: "map_children",
    operators: "operators",
    outputs: "outputs",
    selection: "selection",
    services: "services",
    struct_connections: "struct_connections",
    temporal: "temporal",
    validity: "validity",
    values: "values",
    windows: "windows",
}

/// A new folder needs a line in `sdk_folders!`.
#[test]
fn every_sdk_folder_has_a_file_order_test() {
    let root = sdk_fixtures();
    let mut folders = std::collections::BTreeMap::<_, Vec<_>>::new();
    for path in walk(&root) {
        let path = path.strip_prefix(&root).unwrap();
        let folder = path.parent().unwrap().to_str().unwrap().to_owned();
        folders.entry(folder).or_default().push(path.to_owned());
    }
    // parse_files supplies bundled core, which such a program replaces.
    folders.retain(|_, files| !files.iter().any(|file| file.ends_with("core.hgl")));
    let folders: Vec<_> = folders.keys().map(String::as_str).collect();
    let mut listed = SDK_FOLDERS.to_vec();
    listed.sort_unstable();
    assert_eq!(listed, folders);
}

/// UNIT-1: each emitter fixture and the module it imports, if any.
#[test]
fn fixture_output_is_independent_of_file_order() {
    let root = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("tests/fixtures");
    let mut paths = walk(&root);
    paths.sort();
    assert!(!paths.is_empty());
    for path in paths {
        let dependency = match path.file_name().unwrap().to_str().unwrap() {
            "demo.apps.live.hgl" | "demo.apps.backtest.hgl" => "demo.apps.hgl",
            "demo.store.quotes.hgl" | "demo.store.failing.hgl" | "demo.store.unbuilt.hgl" => {
                "demo.store.hgl"
            }
            "demo.packdepends_rejections.hgl" => {
                "../../../hgl_cli/tests/hgraph/fixtures/full/packs/demo.packdepends.hgl"
            }
            // GEN-17: deliberately rejected without an expect-error annotation.
            "demo.packdepends_missing_member.hgl" => continue,
            _ => "",
        };
        if dependency.is_empty() {
            check_order(&[path]);
        } else {
            check_order(&[path, root.join(dependency)]);
        }
    }
}

/// FN-3, FN-6, UNIT-1: calls of the same helper share its number across
/// modules. A helper with the same name in a different module has its own.
#[test]
fn lift_numbers_span_modules() {
    let east = (
        "east.hgl",
        "module east\nexport const fn move(x: i64) -> i64 => x - 1\n\
         fn first(x: i64) -> i64 => move(x)\n",
    );
    let west = (
        "west.hgl",
        "module west\nuse east as e\nconst fn move(x: i64) -> i64 => x - 1\n\
         fn same(x: i64) -> i64 => e::move(x)\nfn other(x: i64) -> i64 => move(x)\n",
    );
    let files = written(&[east, west]);
    assert_eq!(files, written(&[west, east]));
    let numbers = |path: &str| {
        let file = files.iter().find(|file| file.path == path).unwrap();
        let prefix = "static constexpr auto specialization = ";
        file.text
            .lines()
            .filter_map(|line| line.trim().strip_prefix(prefix))
            .collect::<Vec<_>>()
    };
    let first = numbers("modules/mod-east.cpp");
    let second = numbers("modules/mod-west.cpp");
    assert_eq!(first.len(), 1);
    assert_eq!(second.len(), 2);
    assert_eq!(first[0], second[0]);
    assert_ne!(first[0], second[1]);
}

/// UNIT-1, FN-6, FN-17: same offsets and types, different parts.
#[test]
fn a_part_and_the_unnamed_file_have_distinct_stable_names() {
    let main = (
        "m.two.hgl",
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/modules/m.two.hgl"),
    );
    let part = (
        "m.two.ex_tra.hgl",
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/full/modules/m.two.ex_tra.hgl"),
    );
    let offset = |needle| {
        let start = main.1.find(needle).unwrap();
        assert_eq!(part.1.find(needle), Some(start));
        start
    };
    let lift = offset("eval keep");
    let output = written(&[main, part]);
    assert_eq!(output, written(&[part, main]));
    let added = written(&[EXTRA, main, part]);
    for file in &output {
        assert!(added.contains(file), "{} changed", file.path);
    }
    let cpp = output
        .iter()
        .map(|file| file.text.as_str())
        .collect::<String>();
    for file in ["0", "m_2two_3ex_1tra"] {
        assert!(cpp.contains(&format!("struct lifted_0{file}_{lift}_")));
    }
    for file in ["m_1two", "m_1two_1ex_1tra"] {
        assert!(cpp.contains(&format!("anonymous_1{file}_10_")));
    }
}
