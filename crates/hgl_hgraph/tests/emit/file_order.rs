//! UNIT-1, UNIT-14: compare the hgraph target's C++ across input orders.

use super::{Diagnostics, Path, fs, parse_files, render, walk};
use hgl_hgraph::{CALLABLE_LIMITS, File, runtime, transpile_for};

const EXTRA: (&str, &str) = ("extra.hgl", "module unrelated\n");

/// TST-13: omit rejection cases just as the driver does. Compare even
/// partial output for programs that reach an unsupported target form.
fn written(files: &[(&str, &str)]) -> Vec<File> {
    let (sources, parsed, front_end) =
        parse_files(files.iter().copied().chain(hgl_analyser::CORE_FILES));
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
#[test]
fn fixture_output_is_independent_of_file_order() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let mut paths = walk(&root);
    paths.sort();
    assert!(!paths.is_empty());
    for path in paths {
        let name = path.file_name().unwrap().to_str().unwrap();
        let dependency = match name {
            "demo.apps.live.hgl" | "demo.apps.backtest.hgl" => "demo.apps.hgl",
            "demo.store.quotes.hgl" | "demo.store.failing.hgl" | "demo.store.unbuilt.hgl" => {
                "demo.store.hgl"
            }
            "demo.function_arguments.hgl" => "demo.callback_library.hgl",
            "demo.instance_selection.hgl" => "demo.instance_selection_library.hgl",
            "demo.packdepends_tests.hgl" | "demo.packdepends_rejections.hgl" => {
                "demo.packdepends.hgl"
            }
            "other.hgl" => "module-stems/types/point.hgl",
            "m.two.ex_tra.hgl" => "m.two.hgl",
            // GEN-17: deliberately rejected without an expect-error annotation.
            "demo.packdepends_missing_member.hgl" => continue,
            _ => "",
        };
        let source = fs::read_to_string(&path).unwrap();
        let mut files = vec![(name, source.as_str())];
        let imported;
        if !dependency.is_empty() {
            imported = fs::read_to_string(root.join(dependency)).unwrap();
            files.push((dependency, &imported));
        }
        files.push(EXTRA);
        let output = written(&files);
        files.reverse();
        let reversed = written(&files);
        assert_eq!(output.len(), reversed.len(), "{name}");
        for (a, b) in output.iter().zip(reversed) {
            assert_eq!(a.path, b.path, "{name}");
            assert!(a.text == b.text, "{name}: {} differs", a.path);
        }
    }
}

/// UNIT-1, FN-6, FN-17: same offsets and types, different parts.
#[test]
fn a_part_and_the_unnamed_file_have_distinct_stable_names() {
    let main = ("m.two.hgl", include_str!("../fixtures/m.two.hgl"));
    let part = (
        "m.two.ex_tra.hgl",
        include_str!("../fixtures/m.two.ex_tra.hgl"),
    );
    let offset = |needle| {
        let start = main.1.find(needle).unwrap();
        assert_eq!(part.1.find(needle), Some(start));
        start
    };
    let lift = offset("eval keep");
    let lambda = offset("fn(x)");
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
        assert!(cpp.contains(&format!("anonymous_1{file}_1{lambda}_")));
    }
}
