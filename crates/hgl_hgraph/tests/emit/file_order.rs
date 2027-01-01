//! UNIT-1, UNIT-14: compare the hgraph target's C++ across input orders.

use std::path::PathBuf;

use super::input::KEPT;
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
        &KEPT,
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

/// One test for each folder of the SDK harness, so that they run on all the
/// threads (#4677). The sources must check first: `full_candidates` has a
/// generic call given an element of a `T`, typed in each instance (GEN-7e).
mod sdk_output_is_independent_of_file_order {
    macro_rules! folder_test {
        // parse_files supplies bundled core, which this program replaces.
        (full_operators, $folder:literal) => {};
        ($name:ident, $folder:literal) => {
            #[test]
            fn $name() {
                super::check_sdk_folder($folder);
            }
        };
    }

    sdk_folders!(folder_test);

    /// The fixture beside the folders.
    #[test]
    fn alone() {
        super::check_sdk_folder("");
    }
}

/// A new folder needs a line in `hgl_cli/tests/hgraph/fixture_folders.rs`.
#[test]
fn every_sdk_folder_has_a_file_order_test() {
    let root = sdk_fixtures();
    let folders: std::collections::BTreeSet<_> = walk(&root)
        .iter()
        .map(|path| path.strip_prefix(&root).unwrap().parent().unwrap())
        .map(|folder| folder.to_str().unwrap().to_owned())
        .collect();
    let mut listed = vec![""];
    macro_rules! list {
        ($name:ident, $folder:literal) => {
            listed.push($folder);
        };
    }
    sdk_folders!(list);
    listed.sort_unstable();
    assert!(listed.iter().eq(&folders), "{listed:?}\n{folders:?}");
    // The only folder without a test is the one that replaces core.
    for folder in folders {
        let core = root.join(&folder).join("core.hgl").exists();
        assert_eq!(core, folder == "full/operators", "{folder}");
    }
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
