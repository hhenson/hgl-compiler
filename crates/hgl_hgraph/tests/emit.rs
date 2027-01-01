//! The hgraph target against small programs: the C++ it writes, what it
//! reports for a form it does not write yet, and which tests can then
//! still be run.
//!
//! The C++ written for a program is compared with the files under
//! `tests/goldens/`, one directory for each program, holding each file
//! the target writes at the path it writes it to. To write them again
//! after a change to what the target writes, run
//!
//! ```text
//! HGL_UPDATE_GOLDENS=1 cargo test -p hgl_hgraph --test emit
//! ```
//!
//! and read the difference before it is committed. Building and running
//! the C++ is the build driver's, and is tested with `hgl_cli`.

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::{Diagnostics, render};
use hgl_hgraph::{CALLABLE_LIMITS, Output, transpile_for};
use hgl_source::SourceMap;

use input::{parse_files, read_bundled_program, read_program};
use store::STORE_CHILD_START;

#[path = "emit/admission.rs"]
mod admission;
#[path = "emit/any_values.rs"]
mod any_values;
#[path = "emit/application_candidates.rs"]
mod application_candidates;
#[path = "emit/application_output.rs"]
mod application_output;
#[path = "emit/atomic_arguments.rs"]
mod atomic_arguments;
#[path = "emit/atomic_constants.rs"]
mod atomic_constants;
#[path = "emit/atomic_fields.rs"]
mod atomic_fields;
#[path = "emit/callable_limits.rs"]
mod callable_limits;
#[path = "emit/callback_lines.rs"]
mod callback_lines;
#[path = "emit/captured_names.rs"]
mod captured_names;
#[path = "emit/checked_calls.rs"]
mod checked_calls;
#[path = "emit/child_sinks.rs"]
mod child_sinks;
#[path = "emit/collection_operations.rs"]
mod collection_operations;
#[path = "emit/composite_entries.rs"]
mod composite_entries;
#[path = "emit/composites.rs"]
mod composites;
#[path = "emit/control_flow.rs"]
mod control_flow;
#[path = "emit/core_filters.rs"]
mod core_filters;
#[path = "emit/dictionaries.rs"]
mod dictionaries;
#[path = "emit/dispatch.rs"]
mod dispatch;
#[path = "emit/elements.rs"]
mod elements;
#[path = "emit/enum_names.rs"]
mod enum_names;
#[path = "emit/expectations.rs"]
mod expectations;
// `macro_use` lets the modules below call the macro that this one defines.
#[macro_use]
#[path = "../../hgl_cli/tests/hgraph/fixture_folders.rs"]
mod fixture_folders;
#[path = "emit/file_order.rs"]
mod file_order;
#[path = "emit/fixed_lists.rs"]
mod fixed_lists;
#[path = "emit/formatting.rs"]
mod formatting;
#[path = "emit/given_functions.rs"]
mod given_functions;
#[path = "emit/graph_wiring.rs"]
mod graph_wiring;
#[path = "emit/indexed_writes.rs"]
mod indexed_writes;
#[path = "emit/input.rs"]
mod input;
#[path = "emit/key_parts.rs"]
mod key_parts;
#[path = "emit/keyed_fields.rs"]
mod keyed_fields;
#[path = "emit/left_out_inputs.rs"]
mod left_out_inputs;
#[path = "emit/lifted_observations.rs"]
mod lifted_observations;
#[path = "emit/line_numbers.rs"]
mod line_numbers;
#[path = "emit/loop_captures.rs"]
mod loop_captures;
#[path = "emit/losses.rs"]
mod losses;
#[path = "emit/made.rs"]
mod made;
#[path = "emit/meshes.rs"]
mod meshes;
#[path = "emit/negative_indices.rs"]
mod negative_indices;
#[path = "emit/no_result_maps.rs"]
mod no_result_maps;
#[path = "emit/nullable_collections.rs"]
mod nullable_collections;
#[path = "emit/nullable_empty_tuples.rs"]
mod nullable_empty_tuples;
#[path = "emit/nullable_guards.rs"]
mod nullable_guards;
#[path = "emit/nullable_reduction.rs"]
mod nullable_reduction;
#[path = "emit/nullable_structs.rs"]
mod nullable_structs;
#[path = "emit/omitted_defaults.rs"]
mod omitted_defaults;
#[path = "emit/out_places.rs"]
mod out_places;
#[path = "emit/parent_order.rs"]
mod parent_order;
#[path = "emit/part_equality.rs"]
mod part_equality;
#[path = "emit/part_evaluations.rs"]
mod part_evaluations;
#[path = "emit/passed_on.rs"]
mod passed_on;
#[path = "emit/private_natives.rs"]
mod private_natives;
#[path = "emit/providers.rs"]
mod providers;
#[path = "emit/recursive_construction.rs"]
mod recursive_construction;
#[path = "emit/recursive_layouts.rs"]
mod recursive_layouts;
#[path = "emit/ref_start.rs"]
mod ref_start;
#[path = "emit/references.rs"]
mod references;
#[path = "emit/returning_values.rs"]
mod returning_values;
#[path = "emit/same_state.rs"]
mod same_state;
#[path = "emit/services.rs"]
mod services;
#[path = "emit/shared_results.rs"]
mod shared_results;
#[path = "emit/sources.rs"]
mod sources;
#[path = "emit/store.rs"]
mod store;
#[path = "emit/struct_names.rs"]
mod struct_names;
#[path = "emit/struct_templates.rs"]
mod struct_templates;
#[path = "emit/trace_bindings.rs"]
mod trace_bindings;
#[path = "emit/unlisted_natives.rs"]
mod unlisted_natives;
#[path = "emit/var_places.rs"]
mod var_places;
#[path = "emit/whole_forms.rs"]
mod whole_forms;
#[path = "emit/whole_windows.rs"]
mod whole_windows;
#[path = "emit/window_elements.rs"]
mod window_elements;
#[path = "emit/windows.rs"]
mod windows;

/// What the target makes of a program.
struct Emitted {
    /// The program's files, to say where a place is.
    sources: SourceMap,
    /// The files written, and the program's tests.
    output: Output,
    /// What the target reported, each as `file:line:column message`.
    reported: Vec<String>,
}

impl Emitted {
    /// Include numbered translation units when the writer splits a module.
    fn module_cpp(&self, stem: &str) -> String {
        let prefix = format!("modules/mod-{stem}.");
        self.output
            .files
            .iter()
            .filter(|file| file.path.starts_with(&prefix) && file.path.ends_with(".cpp"))
            .map(|file| file.text.as_str())
            .collect()
    }

    /// Asserts that some file written holds each of `parts`.
    #[track_caller]
    fn writes(&self, parts: &[&str]) {
        for part in parts {
            assert!(
                self.output
                    .files
                    .iter()
                    .any(|file| file.text.contains(part)),
                "missing `{part}`"
            );
        }
    }

    /// A place as `file:line:column`.
    fn place(&self, at: hgl_diagnostics::Location) -> String {
        let source = self.sources.file(at.file);
        format!("{}:{}", source.name(), source.line_col(at.span.start))
    }

    /// What blocks the test named `name`, as `file:line:column
    /// message`, or `None` for one that can be run.
    fn blocked(&self, name: &str) -> Option<String> {
        let test = self
            .output
            .tests
            .iter()
            .find(|test| test.name == name)
            .unwrap_or_else(|| panic!("no test `{name}` was written"));
        test.blocked
            .as_ref()
            .map(|diagnostic| format!("{} {}", self.place(diagnostic.primary), diagnostic.message))
    }
}

/// Lexes, parses and analyses `files`, given as `(name, text)`, with
/// the core the compiler is built with, and writes the program as C++
/// for a runtime library that defines the natives [`provides`] names.
/// The program must be one the front end and the analyser accept.
fn emit(files: &[(&str, &str)]) -> Emitted {
    emit_with(files, &provides)
}

/// [`emit`], for a runtime library that defines the natives `provides`
/// names.
fn emit_with(files: &[(&str, &str)], provides: &dyn Fn(&str) -> bool) -> Emitted {
    emit_named(files, provides, false)
}

/// The C++ unit for module `m` when the runtime supports the whole program.
#[track_caller]
fn module(text: &str) -> String {
    module_at("m.hgl", text, "modules/mod-m.cpp")
}

/// The C++ unit at the given output path for a single source file.
#[track_caller]
fn module_at(source_name: &str, text: &str, output_path: &str) -> String {
    let emitted = emit_with(&[(source_name, text)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    emitted
        .output
        .files
        .into_iter()
        .find(|file| file.path == output_path)
        .expect("the module is written")
        .text
}

/// Asserts that `text` holds each of `parts`, in this order.
#[track_caller]
fn in_order(text: &str, parts: &[&str]) {
    let mut from = 0;
    for part in parts {
        let at = text[from..]
            .find(part)
            .unwrap_or_else(|| panic!("no `{part}` after the ones before it in\n{text}"));
        from += at + part.len();
    }
}

/// CTRL-1 and SVC-11 item 7: the emitted adaptor only needs the channel
/// wired by the selected ordinary branch.
#[test]
fn an_unselected_channel_needs_no_binding_or_wiring() {
    let text = r#"module m
const LIVE: bool = false
feed heard() -> i64
channel first(send: i64) -> i64
channel second(send: i64) -> i64
adaptor listener serves heard {
    heard = if LIVE { first(1) } else { second(2) }
}
adaptor echo serves second { second = second.send }
fn listened() -> i64 => heard()
test t {
    bind listener
    bind echo
    let seen = eval listened()
}
"#;
    let emitted = emit_with(&[("m.hgl", text)], &hgl_hgraph::runtime::provides);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("t"), None);
    let cpp = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("the module is written")
        .text;
    assert!(
        cpp.lines().any(|line| {
            line.contains("::hglrt::channels::Call<") && line.contains("second_wake")
        })
    );
    assert!(!cpp.contains("first_wake"));
}

/// [`emit_with`], where `named` gives the target the files' names, so that
/// it sets the HGL file and line of each statement with `#line`.
fn emit_named(files: &[(&str, &str)], provides: &dyn Fn(&str) -> bool, named: bool) -> Emitted {
    emit_analysed(analysed(files), provides, named)
}

/// [`emit_named`], for a program that has been read.
fn emit_analysed(input: Analysed, provides: &dyn Fn(&str) -> bool, named: bool) -> Emitted {
    emit_under(input, provides, named, CALLABLE_LIMITS)
}

/// Exercise the same emitter with a smaller budget for a boundary test.
fn emit_under(
    (sources, program, mut diagnostics): Analysed,
    provides: &dyn Fn(&str) -> bool,
    named: bool,
    limits: hgl_lower::instances::CallableLimits,
) -> Emitted {
    let before = diagnostics.len();
    let file_name = |at: hgl_diagnostics::Location| sources.file(at.file).name().to_string();
    let file_name: Option<hgl_hgraph::FileName> = named.then_some(&file_name);
    let lowered = hgl_lower::lower(
        &program,
        limits,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let output = transpile_for(&lowered, provides, file_name, &mut diagnostics);
    let reported = diagnostics.as_slice()[before..]
        .iter()
        .map(|diagnostic| {
            let source = sources.file(diagnostic.primary.file);
            format!(
                "{}:{} {}",
                source.name(),
                source.line_col(diagnostic.primary.span.start),
                diagnostic.message
            )
        })
        .collect();
    Emitted {
        sources,
        output,
        reported,
    }
}

/// The checked input to the printer, including locations for its diagnostics.
fn analysed(files: &[(&str, &str)]) -> Analysed {
    accepted(read_bundled_program(files))
}

/// A program as the front end and the analyser give it.
type Analysed = (SourceMap, hgl_analyser::Program, Diagnostics);

/// `read`, which has no error.
fn accepted((sources, program, diagnostics): Analysed) -> Analysed {
    assert!(
        !diagnostics.has_errors(),
        "the program is accepted:\n{}",
        render::to_string(&sources, &diagnostics)
    );
    (sources, program, diagnostics)
}

/// CAP-1, TIME-8: a selected child cannot keep a capability as ordinary
/// configuration. The analyser restricts source uses, so exercise this
/// target limit directly at the checked-program boundary.
#[test]
fn selection_refuses_a_captured_capability_at_the_selection() {
    let (_, mut program, mut diagnostics) = analysed(&[(
        "m.hgl",
        "module m
fn choose(gate: bool, const setting: i64, value: i64) -> i64 {
    if gate { let held = setting
        return value }
    return value
}
",
    )]);
    let clock = program.capability_type("clock").unwrap();
    let module = program.module_index("m").unwrap();
    let body = program.modules[module].bodies[0].as_mut().unwrap();
    body.locals
        .iter_mut()
        .find(|local| local.name == "setting")
        .unwrap()
        .ty = clock;
    let hgl_analyser::hir::Stmt::Expr(selection) = &body.statements[0] else {
        panic!("if")
    };
    let at = selection.at;
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    transpile_for(
        &lowered,
        &hgl_hgraph::runtime::provides,
        None,
        &mut diagnostics,
    );
    assert!(diagnostics.as_slice().iter().any(|diagnostic| {
        diagnostic.primary == at
            && diagnostic
                .message
                .contains("a `Clock` read as configuration of a selected branch")
            && diagnostic.unsupported_reason == Some("CHILD_CAPABILITY")
    }));
}

/// The natives of core these tests take the runtime library to define,
/// by the names it gives them: the checked sum of two `i64` (NUM-2) and
/// the equality of two `i64` within tolerances (NUM-4), which the
/// library's first natives include.
fn provides(name: &str) -> bool {
    [
        "add__i64_i64",
        "eq__i64_i64_f64_f64",
        // OPS-12: core's comparison defaults read an outcome through
        // these (OPS-3, NUM-6).
        "compare__T_T",
        "fn_cmp_outcome_number",
    ]
    .contains(&name)
}

/// The directory of the goldens of the program `name`.
fn goldens(name: &str) -> PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("tests/goldens")
        .join(name)
}

/// UNIT-1, GEN-2, TST-15. Part names affect only the artifact paths.
/// An instance stays with its generic declaration across a file boundary.
#[test]
fn parts_share_a_header_and_link_without_shadowing_a_sibling_module() {
    let emitted = emit_named(
        &[
            (
                "right.hgl",
                "module desk part right\ntest passes { assert keep(true) }\n",
            ),
            (
                "sibling.hgl",
                "module desk.right\nconst fn sibling() -> bool => false\n",
            ),
            (
                "left.hgl",
                "module desk part left\nconst fn keep<T>(value: T) -> T => value\n",
            ),
        ],
        &provides,
        true,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let output = &emitted.output;
    let linked: Vec<_> = output.executables[0]
        .units
        .iter()
        .map(|&index| &output.units[index])
        .filter(|unit| unit.module == "desk")
        .collect();
    assert_eq!(linked.len(), 2);
    assert!(
        linked
            .iter()
            .all(|unit| unit.header == "modules/mod-desk.h")
    );
    let text = |path: &str| {
        &output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap()
            .text
    };
    assert_eq!(linked[0].source, "modules/mod-desk.part-left.cpp");
    assert_eq!(linked[1].source, "modules/mod-desk.part-right.cpp");
    let left = text(&linked[0].source);
    assert!(left.contains("// keep<"));
    assert!(left.contains("\"modules/mod-desk.part-left.cpp\""));
    assert!(text(&linked[1].source).contains("void passes_hgl()"));
    assert!(text("modules/mod-desk-right.cpp").contains("// sibling("));
    assert_eq!(output.tests[0].identity(), "desk::passes");
}

/// #3790, GEN-2, TST-1, TST-15: the two tests share a unit. Follow the
/// selected test's generic call across parts, leaving its neighbour's
/// callee out. Registration changes without moving either statement map.
#[test]
fn a_named_link_follows_definitions_instead_of_whole_modules() {
    use hgl_hgraph::provider::{Committed, ProviderFiles, no_provider};
    use hgl_hgraph::{Entries, transpile_entries};

    let inputs = [
        (
            "desk.hgl",
            "module desk\n\
            test first { assert keep(yes()) }\n\
            test second { assert other() }\n",
        ),
        (
            "generic.hgl",
            "module desk part generic\n\
            const fn keep<T>(value: T) -> T => value\n\
            const fn yes() -> bool => nested()\n",
        ),
        (
            "nested.hgl",
            "module desk part nested\nconst fn nested() -> bool => true\n",
        ),
        (
            "other.hgl",
            "module desk part other\nconst fn other() -> bool => true\n",
        ),
    ];
    let (sources, program, mut diagnostics) = analysed(&inputs);
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        hgl_hgraph::RETURNING_PASSES,
        &mut diagnostics,
    );
    let mut write = |entries| {
        transpile_entries(
            &lowered,
            &|at, line| Some((sources.file(at.file).name().to_string(), line)),
            ProviderFiles {
                root: &no_provider,
                header: &|_| Committed::Missing,
            },
            entries,
            &mut diagnostics,
        )
    };
    let all = write(Entries::All);
    let names = ["desk::first".to_string()].into();
    let selected = write(Entries::Named(&names));
    assert!(
        !diagnostics.has_errors(),
        "{}",
        render::to_string(&sources, &diagnostics)
    );
    let executable = &selected.executables[0];
    let linked: Vec<_> = executable
        .units
        .iter()
        .map(|&unit| selected.units[unit].source.as_str())
        .collect();
    assert_eq!(
        linked,
        [
            "modules/mod-desk.cpp",
            "modules/mod-desk.part-generic.cpp",
            "modules/mod-desk.part-nested.cpp"
        ]
    );
    assert_eq!(selected.tests.len(), 2);
    for (before, after) in all.tests.iter().zip(&selected.tests) {
        assert_eq!(before.executable, after.executable);
        assert_eq!(before.statements(), after.statements());
    }
    for (before, after) in all.files.iter().zip(&selected.files) {
        if after.path == executable.source {
            assert!(after.text.contains("desk::first"));
            assert!(!after.text.contains("desk::second"));
        } else {
            assert_eq!(before, after);
        }
    }
}

/// UNIT-1, UNIT-6. A part declaring only types contributes to the
/// shared header without adding an object to the test executable.
#[test]
fn header_only_parts_need_no_translation_unit() {
    let emitted = emit(&[
        (
            "desk.hgl",
            "module desk\ntest price { assert Quote(cents: 1).cents == 1 }\n",
        ),
        (
            "types.hgl",
            "module desk part types\nstruct Quote { cents: i64 }\nenum Side { buy, sell }\n",
        ),
    ]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let output = &emitted.output;
    let header = output
        .files
        .iter()
        .find(|file| file.path == "modules/type-desk.h")
        .unwrap();
    assert!(header.text.contains("struct Quote_hgl"));
    assert!(header.text.contains("enum class Side_hgl"));
    assert!(
        !output
            .files
            .iter()
            .any(|file| file.path == "modules/mod-desk.part-types.cpp")
    );
    let units: Vec<_> = output
        .units
        .iter()
        .filter(|unit| unit.module == "desk")
        .collect();
    assert_eq!(units.len(), 1);
    assert_eq!(units[0].source, "modules/mod-desk.cpp");
}

/// UNIT-1, UNIT-6. Header declarations cannot split a single large
/// definition into an empty first unit and a numbered second unit.
#[test]
fn header_only_declarations_do_not_count_towards_a_split() {
    let source = format!(
        "module desk\nstruct Quote {{ cents: i64 }}\nenum Side {{ buy, sell }}\nconst fn label() -> str => \"{}\"\n",
        "x".repeat(140_000)
    );
    let emitted = emit(&[("desk.hgl", &source)]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let files: Vec<_> = own_files(&emitted.output)
        .into_iter()
        .filter(|file| file.path.ends_with(".cpp"))
        .collect();
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].path, "modules/mod-desk.cpp");
    assert!(files[0].text.len() > 128 * 1024);
    assert!(files[0].text.contains("label_hgl("));
}

/// UNIT-1, TST-15. Cut only between pieces and restart statement lines
/// at the beginning of each generated file.
#[test]
fn an_oversized_part_splits_between_tests() {
    let mut part = String::from("module desk part large\n");
    for name in ["first", "second"] {
        writeln!(
            part,
            "test {name} {{ let text = \"{}\"\n assert true }}",
            "x".repeat(70_000)
        )
        .unwrap();
    }
    let emitted = emit(&[
        ("desk.hgl", "module desk\nconst fn kept() -> bool => true\n"),
        ("large.hgl", &part),
    ]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let output = &emitted.output;
    let linked: Vec<_> = output.executables[0]
        .units
        .iter()
        .map(|&index| &output.units[index])
        .filter(|unit| unit.module == "desk")
        .map(|unit| unit.source.as_str())
        .collect();
    assert_eq!(
        linked,
        [
            "modules/mod-desk.cpp",
            "modules/mod-desk.part-large.cpp",
            "modules/mod-desk.part-large.2.cpp"
        ]
    );
    assert_eq!(output.tests.len(), 2);
    for (test, path) in output.tests.iter().zip(&linked[1..]) {
        let file = output.files.iter().find(|file| file.path == *path).unwrap();
        assert!(file.text.len() <= 128 * 1024);
        assert!(file.text.contains(&format!("void {}_hgl()", test.name)));
        assert_eq!(file.text.matches("void ").count(), 1);
        assert_eq!(test.statements().len(), 2);
        for &(line, at) in test.statements() {
            assert!(
                file.text
                    .lines()
                    .nth(line - 1)
                    .unwrap()
                    .contains("testing::statement()")
            );
            assert!(emitted.place(at).starts_with("large.hgl:"));
        }
    }
}

/// TST-2, UNIT-1, UNIT-14. An application links every production part,
/// and only the test executable takes the test definitions of both files.
#[test]
fn mixed_builds_keep_each_parts_tests_out_of_the_application() {
    let emitted = emit_with(
        &[
            ("apps.hgl", include_str!("fixtures/demo.apps.hgl")),
            (
                "other.hgl",
                "module demo.apps part other\nconst fn yes() -> bool => true\ntest other_case { assert yes() }\n",
            ),
            (
                "backtest.hgl",
                include_str!("fixtures/demo.apps.backtest.hgl"),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let output = &emitted.output;
    let sources = |indices: &[usize]| {
        indices
            .iter()
            .map(|&index| &output.units[index])
            .filter(|unit| unit.module == "demo.apps")
            .map(|unit| (unit.source.as_str(), unit.test_only))
            .collect::<Vec<_>>()
    };
    let production = [
        ("modules/mod-demo-apps.cpp", false),
        ("modules/mod-demo-apps.part-other.cpp", false),
    ];
    assert_eq!(sources(&output.applications[0].units), production);
    let mut both = production.to_vec();
    both.extend([
        ("modules/test-mod-demo-apps.cpp", true),
        ("modules/test-mod-demo-apps.part-other.cpp", true),
    ]);
    assert_eq!(sources(&output.executables[0].units), both);
    // TST-2 and TST-3: only the test definitions need assertions and markers.
    for (source, test_only) in both {
        let file = output
            .files
            .iter()
            .find(|file| file.path == source)
            .unwrap();
        assert_eq!(
            file.text.contains("#include <hglrt/testing.h>"),
            test_only,
            "{source}"
        );
    }
}

/// The files of `output` that are the program's own: core's module,
/// which every program has, is left out, so that a golden does not
/// change with core.
fn own_files(output: &Output) -> Vec<&hgl_hgraph::File> {
    output
        .files
        .iter()
        .filter(|file| {
            !matches!(
                file.path.as_str(),
                "modules/mod-core.h" | "modules/type-core.h"
            ) && !output
                .units
                .iter()
                .any(|unit| unit.module == "core" && unit.source == file.path)
        })
        .collect()
}

/// FN-3: generated lift numbers are local to one program.
/// Snapshot the declaration of the key. SDK tests check which keys coincide.
fn snapshot(text: &str) -> String {
    text.split_inclusive('\n')
        .map(|line| {
            if let Some((indent, key)) = line.split_once("static constexpr auto specialization = ")
            {
                let quoted = key.strip_suffix(";\n").unwrap();
                let number = quoted.strip_prefix('"').unwrap().strip_suffix('"').unwrap();
                assert!(number.parse::<usize>().is_ok(), "{key}");
                format!("{indent}static constexpr auto specialization = \"<selection>\";\n")
            } else {
                line.to_string()
            }
        })
        .collect()
}

/// Compares every file `output` holds but core's with the goldens of
/// `name`, file by file, and that no golden is left that the target no
/// longer writes; or, with `HGL_UPDATE_GOLDENS` set, writes them.
fn assert_goldens(name: &str, output: &Output) {
    let directory = goldens(name);
    let files = own_files(output);
    for file in &files {
        assert!(
            !file.text.contains("#undef "),
            "{} must not emit an #undef list:\n{}",
            file.path,
            file.text
        );
    }
    if std::env::var_os("HGL_UPDATE_GOLDENS").is_some() {
        fs::remove_dir_all(&directory).ok();
        for file in &files {
            let path = directory.join(&file.path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, snapshot(&file.text)).unwrap();
        }
        return;
    }
    let mut kept = Vec::new();
    for entry in walk(&directory) {
        let relative = entry
            .strip_prefix(&directory)
            .unwrap()
            .components()
            .map(|part| part.as_os_str().to_string_lossy().into_owned())
            .collect::<Vec<_>>()
            .join("/");
        kept.push(relative);
    }
    kept.sort();
    let mut written: Vec<String> = files.iter().map(|file| file.path.clone()).collect();
    written.sort();
    assert_eq!(
        written, kept,
        "the files written are the goldens' (HGL_UPDATE_GOLDENS=1 writes them again)"
    );
    for file in &files {
        // Git may check text out with CRLF line ends on Windows.
        let golden = fs::read_to_string(directory.join(&file.path))
            .unwrap()
            .replace("\r\n", "\n");
        let actual = snapshot(&file.text);
        // Include the newline and check the end of both files. Keep the first
        // difference visible even in a short build report.
        let mut written = actual.split_inclusive('\n');
        let kept = golden.split_inclusive('\n').map(Some).chain([None]);
        for (index, expected) in kept.enumerate() {
            assert_eq!(
                written.next(),
                expected,
                "{}:{} differs from its golden (HGL_UPDATE_GOLDENS=1 writes it again)",
                file.path,
                index + 1
            );
        }
    }
}

/// Every file under `directory`, its subdirectories included.
fn walk(directory: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Ok(entries) = fs::read_dir(directory) else {
        return found;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(walk(&path));
        } else {
            found.push(path);
        }
    }
    found
}

/// The smallest program written whole: a `const fn` over `i64` whose
/// `+` is the runtime library's checked native (NUM-2), and tests that
/// assert on what it gives (TST-4). Each statement of a test tells the
/// library its line, which names the statement a failure is in.
#[test]
fn a_value_function_and_its_tests_are_written() {
    let emitted = emit(&[("demo.calc.hgl", include_str!("fixtures/demo.calc.hgl"))]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.calc", &emitted.output);
    assert_eq!(emitted.blocked("sums"), None);
    assert_eq!(emitted.blocked("overflows"), None);
    // One executable for the module, linked from its unit.
    let output = &emitted.output;
    assert_eq!(output.executables.len(), 1);
    let executable = &output.executables[0];
    assert_eq!(executable.source, "tests/test-demo-calc.cpp");
    let units: Vec<&str> = executable
        .units
        .iter()
        .map(|&unit| output.units[unit].source.as_str())
        .collect();
    assert_eq!(units, ["modules/mod-demo-calc.cpp"]);
    // A failure at a line of the unit is traced to the statement of the
    // test that line is in.
    let unit = &output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-calc.cpp")
        .unwrap()
        .text;
    let sums = output
        .tests
        .iter()
        .find(|test| test.name == "sums")
        .unwrap();
    let marked: Vec<usize> = unit
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains("::hglrt::testing::statement()"))
        .map(|(number, _)| number + 1)
        .collect();
    let lines: Vec<String> = marked
        .iter()
        .map(|&line| {
            sums.statement_at(line)
                .map_or("-".to_string(), |at| emitted.place(at))
        })
        .collect();
    assert_eq!(
        lines,
        [
            "demo.calc.hgl:12:5",
            "demo.calc.hgl:13:9",
            "demo.calc.hgl:14:5",
            // The next test's statement is past the last of `sums`.
            "demo.calc.hgl:14:5",
        ]
    );
}

/// A form the target does not write yet is reported where it is
/// written. A test that reaches a missing native is blocked (NATIVE-7),
/// and independent tests keep their own outcome (TST-14).
#[test]
fn a_form_not_written_yet_blocks_what_reaches_it() {
    let emitted = emit(&[(
        "demo.partial.hgl",
        concat!(
            "module demo.partial\n",
            "\n",
            "const fn total(a: i64, b: i64) -> i64 => a + b\n",
            "const fn halved(a: i64) -> f64 => a / 2\n",
            "const fn kept(a: i64) -> i64 {\n",
            "    let half = halved(a)\n",
            "    return a\n",
            "}\n",
            "\n",
            "test written {\n",
            "    assert total(1, 2) == 3\n",
            "}\n",
            "\n",
            "test reaches_a_division {\n",
            "    assert kept(1) == 1\n",
            "}\n",
        ),
    )]);
    // NUM-1: `/` of two `i64` is core's candidate `div_`, which the
    // library these tests take does not define.
    let division =
        "demo.partial.hgl:4:37 the hgraph target does not write the candidate `div_(i64, i64)` yet";
    assert_eq!(emitted.reported, [division]);
    assert_eq!(emitted.blocked("written"), None);
    assert_eq!(
        emitted.blocked("reaches_a_division").as_deref(),
        Some(division)
    );
    // The function that reaches the one not written is left out of the
    // unit with it, and the test that reaches them is left out of the
    // executable.
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-partial.cpp")
        .unwrap()
        .text;
    assert!(unit.contains("::hgraph::Int total_hgl("), "{unit}");
    assert!(!unit.contains("kept"), "{unit}");
    assert!(!unit.contains("halved"), "{unit}");
    assert!(!unit.contains("reaches_a_division"), "{unit}");
}

/// EXPR-18 and TYPE-9: a guarded compound update reads the atomic
/// payload and publishes the operator result through the whole output.
#[test]
fn a_compound_update_publishes_a_whole_atomic_output() {
    let unit = module(concat!(
        "module m\n",
        "struct Meter { total: f64 }\n",
        "impl const fn add_(lhs: Meter, rhs: Meter) -> Meter => Meter(total: lhs.total + rhs.total)\n",
        "export fn metered(x: atomic<Meter>) -> atomic<Meter> {\n",
        "    inject out\n",
        "    when { if valid(out) { out += x } else { out = x } }\n",
        "}\n",
    ));
    assert!(unit.contains("::hglrt::checked_whole(out_)"), "{unit}");
    assert_eq!(unit.matches("::hglrt::publish(out_, ").count(), 2, "{unit}");
}

/// TYPE-3, TYPE-11, TYPE-16 (#1831): a window supplied as T loses its
/// identity and arrival delta in the C++ template. A window declared in
/// the field itself (#1504) keeps both, and a list argument stays a list.
#[test]
fn window_type_arguments_are_declined() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            "module m
struct G<T> { x: T }
fn book(price: i64) -> G<rolling_window<i64, 3>> {
    when modified(price) { return delta<G<rolling_window<i64, 3>>>(x: price) }
}
fn count(g: G<rolling_window<i64, 3>>) -> i64 {
    when all_valid(g.x) { return 1 }
}
fn run_book(price: i64) -> i64 => count(book(price))
test direct_arrivals {
    assert eval run_book(price: [1, 2, 3]) == [_, _, 1]
}
const fn arrival(change: delta<G<rolling_window<i64, 3>>>) -> i64? => change.x
struct Held<T, N> { x: rolling_window<T, N> }
fn hold(price: i64) -> Held<i64, 3> {
    when modified(price) { return delta<Held<i64, 3>>(x: price) }
}
const fn changes(change: delta<G<list<i64>>>) -> delta<list<i64>>? => change.x
",
        )],
        &hgl_hgraph::runtime::provides,
    );
    let reason = "m.hgl:3:4 the hgraph target does not write a temporal value of `G<rolling_window<i64, 3>>` yet";
    assert_eq!(emitted.blocked("direct_arrivals").as_deref(), Some(reason));
    assert_eq!(
        emitted.reported,
        [
            reason,
            "m.hgl:6:10 the hgraph target does not write a temporal value of `G<rolling_window<i64, 3>>` yet",
            "m.hgl:13:18 the hgraph target does not write the type `delta<G<rolling_window<i64, 3>>>` yet",
        ]
    );
}

/// TYPE-11, TYPE-9: a generic struct whose window maximum is computed
/// from its parameter, a tick count or a duration, in a tuple or not, is
/// declined as a temporal value where it is published, as is a struct
/// holding it, and no bundle names its missing trait.
#[test]
fn computed_window_extents_are_declined() {
    let emitted = emit(&[(
        "m.hgl",
        "module m\n\
         struct Ticks<N> { cells: tuple<i64, rolling_window<i64, N + 1, 1>> }\n\
         struct Times<N> { cells: tuple<i64, rolling_window<i64, N * 1us, 0us>> }\n\
         struct Outer { ticks: Ticks<2> }\n\
         fn ticks(x: i64) -> Ticks<2> { when { return delta<Ticks<2>>(cells: (x, x)) } }\n\
         fn times(x: i64) -> Times<2> { when { return delta<Times<2>>(cells: (x, x)) } }\n\
         fn outer(x: Outer) -> Outer { when all_valid(x) { return x } }\n",
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:5:4 the hgraph target does not write a temporal value of `Ticks<2>` yet",
            "m.hgl:6:4 the hgraph target does not write a temporal value of `Times<2>` yet",
            "m.hgl:7:10 the hgraph target does not write a temporal value of `Outer` yet",
        ]
    );
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .expect("generated file")
        .text;
    assert!(
        !types.contains("::hgraph::native_bundle<::hgl::m_hgl::m_::"),
        "{types}"
    );
}

/// FN-1: "a `const` parameter takes what is fixed when the graph is
/// built. In composition that is any ordinary value." A value hgraph has
/// no scalar or native value of its own type for, a set, a dictionary, a
/// non-bundled struct, a tuple with a part of such a type, is held as
/// `::hglrt::configured<T>`, given so where the node is wired and read as
/// `held` in a hook; one it has, a scalar, `error`, an enum, a bundled
/// struct (`hgraph::native_bundle`, hgraph#1834), a tuple or a fixed list of
/// such parts, nested or nullable (hgraph#2000), an unsized list of a value
/// the library names, or a nullable of a named value that `std::hash` also
/// hashes (`configuration::direct`), as it is. `tuple<set<i64>, i64>?` is
/// `configured<T>`: its set keeps the tuple from being native, and the tuple
/// has no `std::hash`. A nullable one is tested against null, and read
/// narrowed, as the optional its `hgraph::Scalar` holds (ERR-12).
/// Bundled structs, tuples and fixed lists carrying `f64` use ordinary
/// `hgraph::wire`, because `ScalarComparison` checks their zero signs, and
/// one that hides an `f64` in an atomic keeps unique wiring (NUM-2).
/// Everything is written, and each test can be run.
#[test]
fn configurations_are_written() {
    let emitted = emit_with(
        &[(
            "demo.configurations.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/values/demo.configurations.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.configurations", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = emitted.module_cpp("demo-configurations");
    for written in [
        "::hgraph::Scalar<\"by\", ::std::tuple<::hgraph::Int, ::hgraph::Int>> by_hgl",
        "::hgraph::Scalar<\"members\", ::hglrt::configured<::hglrt::set<::hgraph::Int>>> members_hgl",
        "::hgraph::Scalar<\"book\", ::hglrt::configured<::hglrt::dict<::hgraph::Str, ::hgraph::Int>>> book_hgl",
        "::hgraph::Scalar<\"fs\", ::std::array<::hgraph::Int, 2>> fs_hgl",
        "::hgraph::Scalar<\"fs\", ::std::optional<::std::array<::hgraph::Int, 2>>> fs_hgl",
        "::hgraph::Scalar<\"t\", ::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>> t_hgl",
        "::hgraph::Scalar<\"t\", ::std::tuple<::hgraph::Int, ::std::array<::std::tuple<::hgraph::Int, ::hgraph::Str>, 2>>> t_hgl",
        "::hgraph::Scalar<\"t\", ::std::tuple<::std::optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>, ::hgraph::Int>> t_hgl",
        "::hgraph::Scalar<\"t\", ::hglrt::configured<::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Int>>> t_hgl",
        "::hgraph::Scalar<\"by\", ::std::tuple<::hgraph::Float, ::hgraph::Float>> by_hgl",
        "::hgraph::Scalar<\"by\", ::std::array<::hgraph::Float, 2>> by_hgl",
        "::hgraph::Scalar<\"by\", ::std::optional<::std::tuple<::hgraph::Float, ::hgraph::Float>>> by_hgl",
        "::hgraph::Scalar<\"by\", ::std::tuple<::std::array<::std::tuple<::hgraph::Float, ::hgraph::Float>, 1>, ::hgraph::Int>> by_hgl",
        "::hgraph::Scalar<\"by\", ::std::tuple<::hglrt::list<::hgraph::Float>, ::hgraph::Int>> by_hgl",
        "::hgraph::Scalar<\"by\", ::hglrt::configured<::std::tuple<::hglrt::set<::hgraph::Int>, ::hgraph::Float>>> by_hgl",
        "::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::above_part_hgl::impl_>",
        "::hgraph::Scalar<\"by\", ::std::optional<::hgraph::Int>> by_hgl",
        "(!by_hgl.value().has_value())",
        "(*by_hgl.value())",
        "::hglrt::tuple_position<0>(by_hgl.value())",
        "::hglrt::tuple_position<1>(by_hgl.value().held)",
        // Bundled structs (TYPE-9, hgraph#1834) are held directly as their
        // `native_bundle` value, and a nullable or list of one as it is.
        "::hgraph::Scalar<\"h\", ::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl> h_hgl",
        "::hgraph::Scalar<\"q\", ::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl> q_hgl",
        "::hgraph::Scalar<\"s\", ::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl> s_hgl",
        "::hgraph::Scalar<\"s\", ::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl> s_hgl",
        "::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);",
        "::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::nested_scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);",
        "::hgraph::Scalar<\"h\", ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>> h_hgl",
        "::hgraph::Scalar<\"hs\", ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>> hs_hgl",
        "::hgraph::Scalar<\"t\", ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> t_hgl",
        "::hgraph::Scalar<\"t\", ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>> t_hgl",
        "::hgraph::Scalar<\"tagged\", ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>> tagged_hgl",
        // Non-bundled structs use the same FN-3 lookup through `configured<T>`.
        "::hgraph::Scalar<\"s\", ::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>> s_hgl",
        "::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_scaled_hgl::impl_>",
        "::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::above_hgl::impl_>",
        "::hgraph::Scalar<\"ts\", ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Int>>> ts_hgl",
        // FN-3, ERR-4: error configurations are interned by identity.
        "::hgraph::Scalar<\"failure\", ::hglrt::identified<::hglrt::error>> failure_hgl",
        "::hgraph::Scalar<\"failure\", ::hglrt::identified<::std::optional<::hglrt::error>>> failure_hgl",
        "::hgraph::Scalar<\"failures\", ::hglrt::identified<::hglrt::list<::hglrt::error>>> failures_hgl",
        "::hglrt::shared_node<::hgl::demo_hgl::configurations_hgl::m_::n_::mark_hgl::impl_>(",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    for absent in [
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::error_or_hgl::impl_)",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::errors_first_hgl::impl_)",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::mark_hgl::impl_)",
        "::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>",
        "::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl>",
        "::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>",
        "::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl>",
    ] {
        assert!(!unit.contains(absent), "unexpected {absent} in\n{unit}");
    }
}

/// Temporal code over the scalars, as the target writes it: a graph and
/// its lifted calls (FN-6), scalar and tuple constant connections (FN-3),
/// nodes with state, handlers tested in order and capabilities (TIME-3, TIME-6,
/// CAP-2, CAP-3), a source (SOURCE-1), and the evals of them, dense and
/// timed, compared, one of them given a configuration (TST-4 to TST-8, RUN-6,
/// CRUN-2). Everything is written, and each test
/// can be run, against the runtime library `hgl` carries.
#[test]
fn temporal_code_is_written() {
    let emitted = emit_with(
        &[(
            "demo.temporal.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/temporal/demo.temporal.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.temporal", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    // CEVAL-1: core's `replay` and `record` are written in core's unit,
    // an instance for each type an eval replays and records; the test's
    // executable links it.
    let core = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-core.cpp")
        .unwrap()
        .text;
    for instance in [
        "::hglrt::shared_node<::hgl::core_hgl::m_::n_::i_::replay_hgl::of_i64_hgl::impl_>",
        "::hglrt::shared_node<::hgl::core_hgl::m_::n_::i_::record_hgl::of_i64_hgl::impl_>",
        "::hglrt::shared_node<::hgl::core_hgl::m_::n_::i_::record_hgl::of_datetime_hgl::impl_>",
    ] {
        assert!(core.contains(instance), "{instance} in\n{core}");
    }
    // FN-3, CEVAL-1: lookup also sees the complete floating-point recording.
    assert!(core.contains(
        "::hglrt::shared_node<::hgl::core_hgl::m_::n_::i_::replay_hgl::of_f64_hgl::impl_>"
    ));
    // A temporal function's struct is `impl_`, in a namespace of the
    // function's name: one named as a member of it, `name` or `compose`,
    // is no member of the same name as its class.
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-temporal.cpp")
        .unwrap()
        .text;
    for function in ["name", "compose"] {
        assert!(
            unit.contains(&format!("namespace n_::{function}_hgl\n{{\n// {function}(")),
            "{function} in\n{unit}"
        );
        assert!(
            !unit.contains(&format!("struct {function}_hgl\n")),
            "{unit}"
        );
    }
    let executable = &emitted.output.executables[0];
    let units: Vec<&str> = executable
        .units
        .iter()
        .map(|&unit| emitted.output.units[unit].source.as_str())
        .collect();
    assert!(units.contains(&"modules/mod-core.cpp"), "{units:?}");
}

/// FN-17: inserting another Core overload or renaming a generic binder
/// of the selected overload leaves the user module's bytes unchanged.
#[test]
fn an_anonymous_callback_keeps_its_name_across_core_changes() {
    const CAPABILITIES: &str = "<core>/native/capabilities.hgl";
    let core = hgl_analyser::CORE_FILES;
    let original = core
        .iter()
        .find(|(name, _)| *name == CAPABILITIES)
        .unwrap()
        .1;
    let changed = original.replacen(
        "native impl const fn get<V>(store: GlobalState",
        concat!(
            "struct CallbackNameProbe {}\n\n",
            "impl const fn get(store: CallbackNameProbe, key: str) -> result<i64, error> => ok(0)\n\n",
            "native impl const fn get<V>(store: GlobalState",
        ),
        1,
    );
    let renamed = original.replacen(
        "native impl const fn get<V>(store: GlobalState, const key: str) -> result<V, error>",
        "native impl const fn get<Value>(store: GlobalState, const key: str) -> result<Value, error>",
        1,
    );
    assert_ne!(original, renamed);
    assert_ne!(original, changed);
    let written = |capabilities: &str| {
        let files = core.into_iter().map(|(name, text)| {
            let text = if name == CAPABILITIES {
                capabilities
            } else {
                text
            };
            (name, text)
        });
        let emitted = emit_analysed(
            accepted(read_program(files.chain([STORE_CHILD_START]))),
            &hgl_hgraph::runtime::provides,
            false,
        );
        assert_eq!(emitted.reported, Vec::<String>::new());
        emitted
            .output
            .files
            .into_iter()
            .filter(|file| file.path.starts_with("modules/mod-demo-store-child_start."))
            .collect::<Vec<_>>()
    };
    let baseline = written(original);
    assert_eq!(baseline.len(), 2);
    assert_eq!(baseline, written(&changed));
    assert_eq!(baseline, written(&renamed));
}

/// FN-17, UNIT-14: a declaration added to another module leaves the C++ of
/// a module that gives a function of it to a parameter unchanged (#4170).
#[test]
fn an_instance_given_a_function_keeps_its_name_across_unrelated_changes() {
    let written = |added: &str| {
        let library = format!("module lib\n{added}export const fn twice(x: i64) -> i64 => x + x\n");
        let emitted = emit_with(
            &[
                ("lib.hgl", &library),
                (
                    "m.hgl",
                    concat!(
                        "module m\n",
                        "use lib::{twice}\n",
                        "const fn applied(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
                        "export const fn run_it(x: i64) -> i64 => applied(twice, x)\n",
                    ),
                ),
            ],
            &hgl_hgraph::runtime::provides,
        );
        assert_eq!(emitted.reported, Vec::<String>::new());
        emitted.module_cpp("m")
    };
    let baseline = written("");
    assert!(baseline.contains("applied"), "{baseline}");
    assert_eq!(baseline, written("const UNRELATED: i64 = 0\n"));
}

/// TST-1, GEN-3: so does one that a test's candidate answers a requirement
/// of, where the module has another declaration before it (#4170).
#[test]
fn an_instance_of_a_test_keeps_its_name_across_unrelated_changes() {
    // The definitions alone: the added constant has a line of its own.
    let names = |added: &str| {
        let text = module(&format!(
            "module m
{added}operator shown<T>(x: T) -> i64
impl const fn shown(x: i64) -> i64 => x
const fn total<T>(x: T) -> i64 requires shown(T) -> i64 => shown(x)
test own {{
    impl const fn shown(x: str) -> i64 => 7
    assert total(\"a\") == 7
}}
"
        ));
        let mut names: Vec<String> = text
            .split(|part: char| !part.is_ascii_alphanumeric() && part != '_')
            .filter(|name| name.contains("test_requirements"))
            .map(str::to_string)
            .collect();
        names.sort();
        names.dedup();
        names
    };
    let baseline = names("");
    assert!(!baseline.is_empty());
    assert_eq!(baseline, names("const UNRELATED: i64 = 0\n"));
}

/// FN-17, GEN-21h: whitespace before an empty connected slice leaves
/// the synthetic adapter's contribution to the callback key unchanged.
#[test]
fn an_anonymous_callback_with_an_empty_slice_ignores_whitespace() {
    let source = r#"module m
fn apply(step: fn(atomic<tuple<i64, str>>) -> tuple<>, row: atomic<tuple<i64, str>>) -> tuple<> => step(row)
fn sliced(row: atomic<tuple<i64, str>>) -> tuple<> => apply(fn(x) => x[2:], row)
test sliced_once {
    assert eval sliced(row: [_, (1, "a")]) == [_, ()]
}
"#;
    let baseline = module(source);
    assert!(baseline.contains("synthetic"), "{baseline}");
    assert_eq!(baseline, module(&source.replace("=> x[2:]", "=>    x[2:]")));
}

/// The activity of a node's inputs (TIME-9, END-5) and the temporal form
/// of an enum (TYPE-7, TYPE-16): `activate` and `passivate` in a handler,
/// `is_active` in a handler's condition and in its body, of two bindings
/// of one output, an enum published, read, replayed and wired as a
/// constant. Everything is written, and each test can be run.
#[test]
fn activity_and_enums_are_written() {
    let emitted = emit_with(
        &[(
            "demo.activity.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/full/timing/demo.activity.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.activity", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-activity.cpp")
        .unwrap()
        .text;
    // END-5: "Activity belongs to each input binding": the input's own
    // hgraph view is changed and read.
    for written in [
        "::hglrt::fn_activate(data_hgl);",
        "::hglrt::fn_passivate(data_hgl);",
        "if (::hglrt::fn_modified(data_hgl) && ::hglrt::fn_is_active(data_hgl))",
        "(::hglrt::fn_is_active(driving_hgl) && (!::hglrt::fn_is_active(sampled_hgl)))",
        "::hgraph::In<\"mode\", ::hgraph::TS<::hgl::demo_hgl::activity_hgl::m_::Mode_hgl>> mode_hgl",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // The library names an enum through what the compiler writes beside
    // it, in its module's types header, and registers it with hgraph so
    // (`values.h`).
    let header = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-activity.h")
        .unwrap()
        .text;
    assert!(
        header.contains(
            "return {\"demo.activity::Mode\", {{Mode_hgl::listen_hgl, \"listen\"}, {Mode_hgl::ignore_hgl, \"ignore\"}}};"
        ),
        "{header}"
    );
}

/// TIME-5: "Every input is passive in `stop`": an activity query there is
/// the library's `false`, not a read of hgraph's binding, which is
/// passivated only after the stop callback returns. The query in a `when`
/// reads the binding. Activity mutations are source rejections, covered by
/// endpoint_hooks; the result is checked on the SDK by `stop_activity`.
#[test]
fn an_activity_query_in_stop_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn asking(value: i64) -> i64 {\n",
                "    when { if is_active(value) { return value } }\n",
                "    stop { let active = is_active(value) }\n",
                "}\n",
                "test a_read {\n",
                "    assert eval asking(value: [1]) == [1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("a_read"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // TIME-5: an activity-only read needs no MAP-7 dictionary lookup.
    assert!(!unit.contains("stop_readers"), "{unit}");
    assert_eq!(
        unit.matches("::hglrt::fn_is_active_in_stop(value_hgl)")
            .count(),
        1,
        "{unit}"
    );
    assert_eq!(
        unit.matches("::hglrt::fn_is_active(value_hgl)").count(),
        1,
        "{unit}"
    );
}

/// TIME-7, TYPE-11: a source whose result is a window of a struct yields
/// each arrival as the struct (`Yielded<Quote>`) and pushes it to the
/// window, and an eval of it compares the same arrivals. The yield's
/// publication is recorded whole, and a window's arrival is its delta
/// (`sources`), so the payload is not an `atomic_trace`.
#[test]
fn a_source_of_a_struct_window_yields_each_arrival() {
    let emitted = emit_with(
        &[(
            "demo.window_sources.hgl",
            include_str!("fixtures/demo.window_sources.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.window_sources", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-window_sources.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains(
            "using yielded_type_ = ::hglrt::Yielded<::hgl::demo_hgl::window_sources_hgl::m_::Quote_hgl>;"
        ),
        "{unit}"
    );
    assert!(unit.contains("::hglrt::publish(out_, value_)"), "{unit}");
}

/// TIME-7, TYPE-16, GEN-5: a generic source's yields are as its instance's
/// types say. At `T = Quote` a `delta<atomic<T>>` is the `Quote` that
/// arrives, and at `T = i64` a `delta<T>` of a `T?` is the `i64`, so each
/// instance yields one type (`Yielded<Quote>`, `Yielded<optional<Int>>`),
/// with no variant of a whole and a delta.
#[test]
fn a_generic_source_yields_what_its_instance_says() {
    let emitted = emit_with(
        &[(
            "demo.generic_sources.hgl",
            include_str!("fixtures/demo.generic_sources.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.generic_sources", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-generic_sources.cpp")
        .unwrap()
        .text;
    for yielded in [
        "using yielded_type_ = ::hglrt::Yielded<::hgl::demo_hgl::generic_sources_hgl::m_::Quote_hgl>;",
        "using yielded_type_ = ::hglrt::Yielded<::std::optional<::hgraph::Int>>;",
    ] {
        assert!(unit.contains(yielded), "{yielded}\n{unit}");
    }
    assert!(!unit.contains("payload_type_"), "{unit}");
}

/// Lifting and capture (`demo.lifting`): a lifted call whose input binds
/// its parameter's default until it publishes (FN-6, FN-11), an outputless
/// helper lifted to a sink, an eval of a value function (TST-8), captures
/// of a node, a graph and a lifted call with their `.value` and `.error`
/// (ERR-7), a write that stands before a failure (ERR-8), a `?` in a
/// `when` (ERR-5), an error's context and its direct properties on a
/// connection (ERR-4, FN-6), and a tag test of a result connection
/// (ERR-3, FN-6).
/// Everything is written, and each test can be run, against the runtime
/// library `hgl` carries.
#[test]
fn lifting_code_is_written() {
    let emitted = emit_with(
        &[(
            "demo.lifting.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/full/graph/demo.lifting.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.lifting", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-lifting.cpp")
        .unwrap()
        .text;
    // FN-11: an input whose parameter has a default is not required valid,
    // and binds the default where it is not.
    assert!(unit.contains("::hgraph::InputValidity::Unchecked> input_00_"));
    assert!(unit.contains("::hglrt::fn_valid(input_00_) ? ::hgraph::Int{::hglrt::checked_whole(input_00_)} : ::hgraph::Int{2}"));
    // ERR-7: a capture is hgraph's `try_except_` of a graph of its own.
    assert!(unit.contains("::hglrt::capture<captured_"));
    // ERR-4, FN-6: a direct property of an error connection is a read
    // node of its own, whose eval reads the payload and applies the
    // part, failing on a read of a null context (ERR-12).
    assert!(unit.contains("::hglrt::publish(out_, (::hglrt::checked_whole(input_)).message);"));
    assert!(unit.contains(
        "::hglrt::publish(out_, (::hglrt::require_non_null<::hgraph::ErrorContext>((::hglrt::checked_whole(input_)).context, ::std::source_location::current())).phase);"
    ));
    // ERR-3, FN-6: `is_ok` and `is_err` of a result connection are a
    // read node of their own, whose eval tests the whole result's tag.
    assert!(unit.contains("::hglrt::publish(out_, (::hglrt::checked_whole(input_)).has_value());"));
    assert!(
        unit.contains("::hglrt::publish(out_, (!(::hglrt::checked_whole(input_)).has_value()));")
    );
}

/// ERR-3: a tag test of a connection grants no payload fact, so an
/// unguarded `.value` of that connection is still rejected in a graph.
#[test]
fn a_tag_test_of_a_connection_proves_no_payload() {
    let (sources, _, diagnostics) = read_bundled_program(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "\n",
            "fn guarded(value: result<i64, error>) -> i64 {\n",
            "    if is_ok(value) { value.value } else { 0 }\n",
            "}\n",
        ),
    )]);
    let rendered = render::to_string(&sources, &diagnostics);
    assert!(rendered.contains("result.required_variant"), "{rendered}");
}

/// A capture whose configuration holds an `f64` is written (ERR-7): every
/// boundary is a node of its own, `capture_boundary` of `libhglrt`, which
/// it interns with no other, so that two whose configurations are `0.0`
/// and `-0.0` stay two. The SDK test of `demo.configurations` runs two such.
#[test]
fn a_capture_given_an_f64_configuration_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn shifted(value: f64, const by: f64) -> f64 {\n",
                "    when { return value + by }\n",
                "}\n",
                "\n",
                "fn captured(value: f64) -> f64 {\n",
                "    return capture(shifted, value, -0.0).value\n",
                "}\n",
                "\n",
                "test shifts {\n",
                "    assert eval captured(value: [1.0]) == [1.0]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("shifts"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(unit.contains("::hglrt::capture<captured_"), "{unit}");
}

/// ERR-7, SET-1: a capture of the temporal key-set call is written, both
/// of `keys` itself, a native candidate, and of an HGL graph that returns
/// it (#897). Core's `capture_keys.hgl` holds the behaviour; this keeps the
/// emitted text (rule 3 of hgl_core#244, comment 39592).
#[test]
fn a_capture_of_the_key_set_call_is_written() {
    let emitted = emit_with(
        &[(
            "audit.capture_keys.hgl",
            r#"module audit.capture_keys

fn direct(rows: dict<str, i64>) -> set<str> {
    let caught = capture(keys, rows)
    return caught.value
}

fn wrapped(rows: dict<str, i64>) -> set<str> => keys(rows)

fn observed(rows: dict<str, i64>) -> set<str> {
    let caught = capture(wrapped, rows)
    return caught.value
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-audit-capture_keys.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("return ::hglrt::wire_keys_dict_K__V_(wiring_, input_00_);"),
        "{unit}"
    );
    assert!(
        unit.contains("::hgl::audit_hgl::capture_keys_hgl::m_::w_::wrapped_hgl(wiring_, input_"),
        "{unit}"
    );
    assert_eq!(
        unit.matches("::hglrt::capture<captured_").count(),
        2,
        "{unit}"
    );
}

/// ERR-7: a capture of a native temporal function, or of a native
/// candidate whose wiring the runtime does not provide, is reported, as a
/// call of one is: no wiring is written for either to call.
#[test]
fn a_capture_of_an_unprovided_native_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "native fn doubled(value: i64) -> i64\n",
                "operator tripled<T>(value: T) -> T\n",
                "native impl fn tripled(value: i64) -> i64\n",
                "fn direct(value: i64) -> i64 {\n",
                "    let caught = capture(doubled, value)\n",
                "    return caught.value\n",
                "}\n",
                "fn chosen(value: i64) -> i64 {\n",
                "    let caught = capture(tripled, value)\n",
                "    return caught.value\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:6:18 the hgraph target does not write a `capture` of a call of this yet",
            "m.hgl:10:18 the hgraph target does not write a `capture` of a call of this yet",
        ]
    );
}

/// TYPE-9: "Temporalization recursively maps tuples/structs to child
/// fields, lists to child positions, dictionaries to keyed children": a
/// form made of another family's forms, each part's form asked of its own
/// family through the dispatch point (`temporal_schema_of`) and read and
/// published through it (endpoints.h's `whole` and `publisher`). A list of
/// tuples, growing and fixed; a tuple of a list; a dictionary of tuples; a
/// struct with a list field: each as a node's input and result, and as a
/// trace's cells, whole and as deltas. Everything is written.
#[test]
fn nested_forms_are_written() {
    let emitted = emit_with(
        &[(
            "demo.nested.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/full/graph/demo.nested.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.nested", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-nested.cpp")
        .unwrap()
        .text;
    let pair = "::hgraph::UnNamedTSB<::hgraph::Field<\"0\", ::hgraph::TS<::hgraph::Int>>, ::hgraph::Field<\"1\", ::hgraph::TS<::hgraph::Str>>>";
    for written in [
        // A list's element is the tuple's own form (`structs`).
        format!("::hgraph::TSL<{pair}>"),
        format!("::hgraph::TSL<{pair}, 2>"),
        // A tuple's position is the list's own form (`lists`).
        "::hgraph::UnNamedTSB<::hgraph::Field<\"0\", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>, ::hgraph::Field<\"1\", ::hgraph::TS<::hgraph::Bool>>>".to_string(),
        // A dictionary's entry is the tuple's own form.
        format!("::hgraph::TSD<::hgraph::Str, {pair}>"),
        // A struct's list field is the list's own form.
        "::hgraph::Field<\"counts\", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>>".to_string(),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
    // The struct's nominal bundle holds the list field as the value hgraph
    // holds that `TSL` as (structs.h, `list_value`).
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-nested.h")
        .unwrap()
        .text;
    assert!(
        types.contains("::hgraph::Field<\"counts\", ::hglrt::list_value<::hgraph::Int>>"),
        "{types}"
    );
}

/// A form made of others that the library does not read or publish as a
/// part yet is reported by name, and nothing is miswritten: a list of sets
/// of sets, a dictionary of lists of nullable sets and a tuple of a set of
/// sets. A tuple child of a list is read in a hook (TIME-1).
#[test]
fn nested_forms_not_written_yet_are_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Quote {\n",
            "    bid: i64\n",
            "}\n",
            "fn sets(values: list<set<set<i64>>>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "fn lists(book: dict<str, list<set<i64>?>>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "fn tagged(tag: tuple<set<set<i64>>, i64>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "fn first(pairs: list<tuple<i64, str>>) -> tuple<i64, str> {\n",
            "    when valid(pairs[0]) && all_valid(pairs[0]) { return pairs[0] }\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:5:9 the hgraph target does not write a temporal value of `list<set<set<i64>>>` yet",
            "m.hgl:8:10 the hgraph target does not write a temporal value of `dict<str, list<set<i64>?>>` yet",
            "m.hgl:11:11 the hgraph target does not write a temporal value of `tuple<set<set<i64>>, i64>` yet",
        ]
    );
}

/// The text of `modules/mod-m.cpp` emitted for `source`, which reports
/// nothing; `case` names the case in a failure.
fn keyed_unit(source: &str, case: &str) -> String {
    let emitted = emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new(), "{case}");
    emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text
        .clone()
}

/// TST-5 to TST-7, TYPE-16: a written expectation uses the recording's
/// delta value type for both dense and timed cells.
#[test]
fn expectations_of_delta_results_are_written_with_delta_cells() {
    let emitted = emit_with(
        &[(
            "demo.delta_results.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/collections/demo.delta_results.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in ["dictionary_result", "list_result", "set_result"] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }

    let contains = |part: &str| {
        emitted
            .output
            .files
            .iter()
            .any(|file| file.text.contains(part))
    };
    for (form, delta) in [
        ("Dense", "::hglrt::dict_delta<::hgraph::Str, ::hgraph::Int>"),
        ("Timed", "::hglrt::list_delta<::hglrt::list<::hgraph::Int>>"),
        ("Dense", "::hglrt::set_delta<::hgraph::Int>"),
    ] {
        assert!(contains(&format!("testing::{form}<{delta}>{{")), "{delta}");
        assert!(contains(&format!("testing::evaluate<{delta}>(")), "{delta}");
    }
    assert!(contains("}, ::std::nullopt, ::hglrt::dict_delta<"));
}

/// The temporal forms of a list and of a tuple (`lists`): published whole
/// and by delta, read whole and by child, a child wired, a list replayed
/// and recorded, and the value an eval's result holds kept for a cell
/// written whole (TST-5).
#[test]
fn list_code_is_written() {
    let emitted = emit_with(
        &[(
            "demo.lists.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/collections/demo.lists.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.lists", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let core = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-core.cpp")
        .unwrap()
        .text;
    // TIME-7: core's `replay` of a list yields the delta of each cell,
    // which the list's form publishes as that change (`sources`).
    assert!(
        core.contains("::hglrt::Yielded<::hglrt::list_delta<::hglrt::list<::hgraph::Int>>>"),
        "{core}"
    );
}

/// TYPE-10: explicit and omitted unbounded sizes select one emitted instance.
#[test]
fn growing_list_spellings_share_an_emitted_instance() {
    let emitted = emit_with(
        &[(
            "demo.explicit_unbounded.hgl",
            r#"module demo.explicit_unbounded

const fn retain_values<V>(value: V) -> V => value

test generic_specializations_use_one_list_type {
    let plain = retain_values<list<i64>>([1, 2])
    let explicit = retain_values<list<i64, unbounded>>([3, 4])
    assert plain == [1, 2]
    assert explicit == [3, 4]
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let path = hgl_hgraph::header_path("demo.explicit_unbounded");
    let header = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == path)
        .unwrap()
        .text;
    let instances: Vec<_> = header
        .lines()
        .filter(|line| line.starts_with("// retain_values<V>"))
        .collect();
    assert_eq!(instances.len(), 1, "{instances:?}");
    assert!(
        instances[0].contains("instance `list_i64_`"),
        "{instances:?}"
    );
}

/// The timing the target writes (`emit/scheduling.rs`): nodes woken by a
/// scheduler or an alarm, and sources with declarations and hooks, each
/// as the goldens under `tests/goldens/demo.timing` have it. Each test of
/// the program can be run, which `hgl_cli`'s tests do on the SDK.
#[test]
fn timing_is_written() {
    let emitted = emit_with(
        &[(
            "demo.timing.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/full/timing/demo.timing.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.timing", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-timing.cpp")
        .unwrap()
        .text;
    // TIME-9, TIME-11: a due alarm also requires the absence of an input wake.
    assert!(unit.contains("const bool timer_woke_ = scheduler_hgl.is_scheduled_now();"));
    assert!(unit.contains(
        "const bool input_woke_ = (::hglrt::fn_is_active(value_hgl) && ::hglrt::ticked(value_hgl));"
    ));
    assert!(unit.contains("const bool timer_woke_ = alarm_hgl.was_due() && !input_woke_;"));
    // SOURCE-1, TIME-8: a source's body is lent each capability it reads
    // for one resumption.
    assert!(unit.contains("::hglrt::Lending<::hglrt::Clock>"));
}

/// An instance that only a piece left out asks for is not written: an
/// eval that reaches a form the target does not write asks for core's
/// `replay` and `record` of its types, which are left out of core's unit
/// with it, so that what is not written stops no other module's tests
/// ("Assembly"). One a test that runs asks for is written.
#[test]
fn an_instance_only_a_piece_left_out_asks_for_is_not_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn later(a: duration) -> duration {\n",
                "    when { return a + 1s }\n",
                "}\n",
                "\n",
                "fn kept(a: i64) -> i64 {\n",
                "    when { return a }\n",
                "}\n",
                "\n",
                "test blocked {\n",
                "    assert eval later(a: [1s]) == [2s]\n",
                "}\n",
                "\n",
                "test runs {\n",
                "    assert eval kept(a: [1]) == [1]\n",
                "}\n",
            ),
        )],
        &|name| name != "add__duration_duration" && hgl_hgraph::runtime::provides(name),
    );
    assert!(
        emitted.blocked("blocked").is_some_and(|reason| reason
            .ends_with("does not write the candidate `add_(duration, duration)` yet")),
        "{:?}",
        emitted.blocked("blocked")
    );
    assert_eq!(emitted.blocked("runs"), None);
    let core = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-core.cpp")
        .unwrap()
        .text;
    assert!(!core.contains("of_duration"), "{core}");
    assert!(
        core.contains(
            "::hglrt::shared_node<::hgl::core_hgl::m_::n_::i_::record_hgl::of_i64_hgl::impl_>"
        ),
        "{core}"
    );
}

/// GEN-8, CTRL-5. A nullable constant before a returning argument
/// cannot fail. The second parameter has a default for UNIT-8.
#[test]
fn a_nullable_constant_can_precede_a_returning_argument() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
const fn second(limit: i64?, x: i64 = 0) -> i64 => x
fn choose<const K: i64?>(cond: bool, x: i64, y: i64) -> i64 =>
    second(K, if cond { return y } else { x })
test returning_arg { assert eval choose<3>([true, false], [10, 20], [99, 99]) == [99, 20] }
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("returning_arg"), None);
}

/// EXPR-6 and ERR-12: temporal Boolean guards wire the nullable read
/// inside a selected branch.
#[test]
fn a_composed_nullable_guard_wires_the_read_in_a_branch() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
fn both(x: i64?) -> bool => x != null && x > 3
fn either(x: i64?) -> bool => x == null || x > 3
fn chained(enabled: bool, x: i64?) -> bool => enabled && null != x && x > 3
fn generic_both<const n: i64?>(x: i64?) -> bool => x != n && x > 3
fn generic_either<const n: i64?>(x: i64?) -> bool => x == n || x > 3
fn grouped_both(enabled: bool, x: i64?) -> bool => (enabled && x != null) && x > 3
fn grouped_either(enabled: bool, x: i64?) -> bool => (enabled || x == null) || x > 3
fn grouped_other(enabled: bool, x: i64?, y: i64?) -> bool => (enabled && x != null) && y > 3
fn mixed(enabled: bool, x: i64?) -> bool => (enabled || x != null) && x > 3
fn different(x: i64?, y: i64?) -> bool => x != null && y > 3
fn unguarded(x: i64?) -> bool => x == null && x > 3
fn composed_if(x: i64?) -> bool => if x != null { x > 3 } else { false }
const fn scalar_both(x: i64?) -> bool => x != null && x > 3
const fn scalar_either(x: i64?) -> bool => x == null || x > 3
fn lifted_value(x: i64?) -> bool => scalar_either(x)

test generic_and { assert eval generic_both<null>(x: [null, 5, 2]) == [false, true, false] }
test generic_or { assert eval generic_either<null>(x: [null, 5, 2]) == [true, true, false] }
test and_chain { assert eval both(x: [null, 5, 2]) == [false, true, false] }
test or_chain { assert eval either(x: [null, 5, 2]) == [true, true, false] }
test pack_chain { assert eval chained(x: [null, 5, 2], enabled: [true, true, true]) == [false, true, false] }
test grouped_and { assert eval grouped_both(x: [null, 5], enabled: [true, true]) == [false, true] }
test grouped_or { assert eval grouped_either(x: [null, 5], enabled: [false, false]) == [true, true] }
test grouped_unrelated { assert eval grouped_other(x: [null, 5], y: [5, 2], enabled: [true, true]) == [false, false] }
test mixed_connectives { assert eval mixed(x: [5, 2], enabled: [true, true]) == [true, false] }
test unrelated { assert eval different(x: [null, 5], y: [5, 2]) == [false, false] }
test wrong_polarity { assert eval unguarded(x: [5, 2]) == [false, false] }
test temporal_if { assert eval composed_if(x: [null, 5, 2]) == [false, true, false] }
test scalar { assert !scalar_both(null) && scalar_either(null) }
test lifted_scalar { assert eval lifted_value(x: [null, 5, 2]) == [true, true, false] }
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    for test in [
        "generic_and",
        "generic_or",
        "and_chain",
        "or_chain",
        "pack_chain",
        "grouped_and",
        "grouped_or",
        "unrelated",
        "grouped_unrelated",
        "mixed_connectives",
        "wrong_polarity",
        "temporal_if",
        "scalar",
        "lifted_scalar",
    ] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
}

/// A temporal form the target does not write yet is reported through the
/// dispatch point, where it is written, and blocks what reaches it: a
/// temporal value of a type no family writes. A test that reaches none is
/// run.
#[test]
fn a_temporal_form_not_written_yet_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn first(values: set<dict<i64, i64>>) -> i64 {\n",
                "    when { return 1 }\n",
                "}\n",
                "\n",
                "fn later(value: i64) -> i64 {\n",
                "    inject scheduler\n",
                "    start { schedule(scheduler, 0s) }\n",
                "    when { return value }\n",
                "}\n",
                "\n",
                "fn passed(value: i64) -> i64 {\n",
                "    when { return delta_value(value) }\n",
                "}\n",
                "\n",
                "test a_list {\n",
                "    assert eval first(values: [{{1: 2},}]) == [1]\n",
                "}\n",
                "\n",
                "test a_scheduler {\n",
                "    assert eval later(value: [1]) == [1]\n",
                "}\n",
                "\n",
                "test a_scalar {\n",
                "    assert eval passed(value: [7, _, 7, 9]) == [7, _, 7, 9]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.blocked("a_list").as_deref(),
        Some(
            "m.hgl:18:31 the hgraph target does not write a temporal value of `set<dict<i64, i64>>` yet"
        )
    );
    // CAP-4: the scheduler is written (`scheduling`).
    assert_eq!(emitted.blocked("a_scheduler"), None);
    assert_eq!(emitted.blocked("a_scalar"), None);
}

/// TST-17: "An integration test may inject `run_config`, before its
/// other statements: what runs the test supplies the configuration of
/// its runs, and the braces give defaults". `hgl test` supplies nothing,
/// so the capability is the braces' entries. RUN-6: "a field the
/// statement does not name is the injected configuration's", read from
/// it, and an entry the eval writes is its own. Core's CAP-7: a property
/// is read as any capability's is.
#[test]
fn an_integration_tests_run_configuration_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn beats(const every: duration) -> i64 {\n",
                "    cache count: i64 = 0\n",
                "    while count < 5 {\n",
                "        count += 1\n",
                "        yield every: count\n",
                "    }\n",
                "}\n",
                "\n",
                "integration_test configured {\n",
                "    inject run_config{length: 4s}\n",
                "    let bound = run_config.length\n",
                "    let seen = eval beats(every: 1s)\n",
                "    let own = eval{length: 2s} beats(every: 1s)\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("configured"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let test = unit.split("void configured_hgl()").nth(1).unwrap();
    for written in [
        "[[maybe_unused]] const ::hglrt::RunConfig run_config_hgl = ::hglrt::RunConfig{::hglrt::RunConfig::Fields{.length = ::hgraph::TimeDelta{4000000}}};",
        "const ::std::optional<::hgraph::TimeDelta> bound_hgl = (run_config_hgl).length();",
        "::hglrt::testing::Bounds{.start = run_config_hgl.start(), .end = run_config_hgl.end(), .length = run_config_hgl.length()}",
        "::hglrt::testing::Bounds{.start = run_config_hgl.start(), .end = run_config_hgl.end(), .length = ::hgraph::TimeDelta{2000000}}",
    ] {
        assert!(test.contains(written), "{written} in\n{test}");
    }
}

/// EXPR-13: an eval's configuration, written before its call (RUN-6), is
/// evaluated before the call, the defaults of the `const` parameters it
/// leaves out among it: where they are held, the configuration is held
/// before each default.
#[test]
fn an_evals_configuration_is_held_before_its_defaults() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn one() -> i64 => 1\n",
                "\n",
                "const fn span() -> duration => 2us\n",
                "\n",
                "fn scaled(value: i64, const by: i64 = one()) -> i64 {\n",
                "    when { return value * by }\n",
                "}\n",
                "\n",
                "test bounded {\n",
                "    assert eval{length: span()} scaled(value: [1, 2, 3]) == [1, 2]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("bounded"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let test = unit.split("void bounded_hgl()").nth(1).unwrap();
    let default = test
        .find("= ::hgl::m_hgl::m_::one_hgl();")
        .expect("the default held");
    let bounds = test
        .find("= ::hglrt::testing::Bounds{.length = ::hgl::m_hgl::m_::span_hgl()};")
        .expect("the configuration held");
    assert!(bounds < default, "{test}");
}

/// SOURCE-1: "A `let` there holds a working value": a `let` of a block's
/// value in a source's body is written, its block's own `return` left to
/// the lambda it is written as.
#[test]
fn a_sources_value_block_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn counted(const n: i64) -> i64 {\n",
                "    let next = {\n",
                "        let one = 1\n",
                "        n + one\n",
                "    }\n",
                "    yield 1us: next\n",
                "}\n",
                "\n",
                "test counts {\n",
                "    assert eval counted(n: 2) == [_, 3]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("counts"), None);
}

/// SOURCE-4: "While repeats while its condition holds; omitted condition is
/// unbounded": a source's `while` with no condition is written as a loop
/// the body leaves only at a `return`, a failure or the run's end, in its
/// statements and in a value's block there.
#[test]
fn a_sources_unbounded_while_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn beat(const every: duration) -> i64 {\n",
                "    while {\n",
                "        yield every: 1\n",
                "    }\n",
                "}\n",
                "\n",
                "fn spent(const run_down: bool) -> i64 {\n",
                "    state left: i64 = 2\n",
                "    {\n",
                "        let given = if run_down {\n",
                "            while {\n",
                "                left -= 1 // left\n",
                "            }\n",
                "            0\n",
                "        } else { 1 }\n",
                "        yield 1us: given\n",
                "    }\n",
                "}\n",
                "\n",
                "test beats {\n",
                "    assert eval{length: 3s} beat(every: 1s) == [1s: 1, 2s: 1]\n",
                "}\n",
                "\n",
                "test spends {\n",
                "    assert eval spent(run_down: false) == [_, 1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("beats"), None);
    assert_eq!(emitted.blocked("spends"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("the module's unit")
        .text;
    assert!(
        unit.contains(concat!(
            "        while (true)\n",
            "        {\n",
            "            {\n",
            "                yielded_type_ yielded_{every_hgl, 1};\n",
            "                co_yield ::std::move(yielded_);\n",
            "            }\n",
            "        }\n",
        )),
        "{unit}"
    );
    assert_eq!(unit.matches("while (true)").count(), 2, "{unit}");
}

/// TIME-6, TIME-8: a node's capability is made in `start` before a
/// `cache` initializer that reads it.
#[test]
fn a_capability_is_made_before_the_initializers_that_read_it() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn opened(value: i64) -> datetime {\n",
                "    inject clock\n",
                "    cache opening: datetime = clock.evaluation_time\n",
                "    when { return opening }\n",
                "}\n",
                "\n",
                "test opens {\n",
                "    assert eval opened(value: [1]) == [earliest_start]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("opens"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let start = unit
        .split("static void start(")
        .nth(1)
        .expect("the node's start");
    let start = start.split("static void eval(").next().unwrap();
    let made = start
        .find("const ::hglrt::Clock clock_hgl")
        .expect("the clock made");
    let read = start
        .find("opening_hgl = (clock_hgl).evaluation_time();")
        .expect("the cache initialized");
    assert!(made < read, "{start}");
}

/// FMT-9: a graph format call samples the injected clock only when requested.
#[test]
fn graph_format_reads_the_clock_once_for_repeated_places() {
    for (pattern, expected, reads, marks) in [
        ("{clock}", "7", 0, 0),
        ("{*clock}", "*7", 0, 1),
        (
            "{clock} {engine_time:%S.6} {engine_time:%S.6}",
            "7 00.000001 00.000001",
            1,
            0,
        ),
    ] {
        let source = r#"module quote
fn describe(value: i64) -> str => format{require_valid: false}("PATTERN", clock: value)
test renders { assert eval describe(value: [7]) == ["EXPECTED"] }"#
            .replace("PATTERN", pattern)
            .replace("EXPECTED", expected);
        let emitted = emit_with(&[("quote.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.blocked("renders"), None);
        let unit = emitted
            .output
            .files
            .iter()
            .find(|file| file.path == "modules/mod-core.part-graph_formatting.cpp")
            .expect("the graph format node");
        let render = unit
            .text
            .lines()
            .find(|line| line.contains("format_text_") && line.contains("::hglrt::publish(out_, "))
            .expect("the graph format return expression");
        assert_eq!(
            render.matches(".evaluation_time()").count(),
            reads,
            "{pattern}"
        );
        assert_eq!(render.matches("::hglrt::fn_modified(").count(), marks);
        let valid = render.find("::hglrt::fn_valid(").expect("validity guard");
        let read = render
            .find("::hglrt::checked_whole(")
            .expect("payload read");
        assert!(valid < read, "{render}");
        assert!(render.contains("const auto& format_argument"), "{render}");
    }
}

/// TST-5, CEVAL-1: a temporal input given a stored eval trace is wired
/// to the replay of its recording.
#[test]
fn a_trace_held_in_a_let_is_replayed_by_an_eval() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn pass(value: i64) -> i64 {\n",
                "    when { return value }\n",
                "}\n",
                "\n",
                "test again {\n",
                "    let seen = eval pass(value: [1])\n",
                "    assert eval pass(value: seen) == [1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("again"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::testing::replay_items(seen_hgl, start_)"),
        "{unit}"
    );
}

/// TST-1 and FN-4: value and temporal helpers may share a name inside a
/// test, and a different test can have its own functions of those names.
#[test]
fn named_test_helpers_have_test_local_cpp_names() {
    let emitted = emit_with(
        &[(
            "core_conformance.named_test_helpers.hgl",
            r#"module core_conformance part named_test_helpers

test first_helpers {
    const fn adjust(value: i64) -> i64 => value + 1
    fn adjust(value: i64) -> i64 {
        when { return value + 2 }
    }
    const fn keep<T>(value: T) -> T => value

    assert keep(adjust(1)) == 2
    assert eval adjust(value: [1, _, 3]) == [3, _, 5]
}

test second_helpers {
    const fn adjust(value: i64) -> i64 => value + 10
    fn adjust(value: i64) -> i64 {
        when { return value + 20 }
    }
    const fn keep<T>(value: T) -> T => value

    assert keep(adjust(1)) == 11
    assert eval adjust(value: [1, _, 3]) == [21, _, 23]
}

@timeout(5s)
integration_test live_helper {
    const fn adjust(value: i64) -> i64 => value + 100

    assert adjust(1) == 101
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let output = &emitted.output;
    let tests: Vec<_> = output
        .tests
        .iter()
        .map(|test| (test.identity(), test.integration, test.executable))
        .collect();
    assert_eq!(
        tests,
        [
            ("core_conformance::first_helpers".to_owned(), false, Some(0)),
            (
                "core_conformance::second_helpers".to_owned(),
                false,
                Some(0)
            ),
            ("core_conformance::live_helper".to_owned(), true, Some(0)),
        ]
    );
    let unit = &output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-core_conformance.cpp")
        .unwrap()
        .text;
    for owner in [0, 1, 2] {
        let helper = format!("t_::helpers_0{owner}_");
        assert!(unit.contains(&format!("namespace {helper}")), "{unit}");
        assert!(
            unit.contains(&format!(
                "::hgl::core_conformance_hgl::m_::{helper}::adjust_hgl("
            )),
            "{unit}"
        );
        if owner < 2 {
            assert!(
                unit.contains(&format!(
                    "::hgl::core_conformance_hgl::m_::w_::{helper}::adjust_hgl("
                )),
                "{unit}"
            );
            assert!(
                unit.contains(&format!(
                    "::hgl::core_conformance_hgl::m_::{helper}::i_::keep_hgl::of_i64_hgl("
                )),
                "{unit}"
            );
        }
    }
}

/// The test has a separate entry (TST-2) and supplies every unit its
/// own calls into, even for callees the linker may discard.
#[test]
fn an_executable_links_what_its_units_call() {
    let emitted = emit(&[
        (
            "demo.b.hgl",
            "module demo.b\nexport const fn one() -> i64 => 1\n",
        ),
        (
            "demo.a.hgl",
            concat!(
                "module demo.a\n",
                "use demo.b::{one}\n",
                "const fn unused() -> i64 => one()\n",
                "const fn yes() -> bool => true\n",
                "test holds {\n",
                "    assert yes()\n",
                "}\n",
            ),
        ),
    ]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let output = &emitted.output;
    assert_eq!(output.executables.len(), 1);
    let units: Vec<&str> = output.executables[0]
        .units
        .iter()
        .map(|&unit| output.units[unit].source.as_str())
        .collect();
    assert_eq!(units, ["modules/mod-demo-a.cpp", "modules/mod-demo-b.cpp"]);
}

/// EXPR-2: arguments are evaluated in the order written, and then the
/// defaults of those left out. C++ promises no order for a call's
/// arguments, so where more than one may fail each is a statement of
/// its own, in that order, before the call.
#[test]
fn arguments_that_may_fail_are_evaluated_in_order() {
    let emitted = emit(&[(
        "demo.order.hgl",
        concat!(
            "module demo.order\n",
            "const fn one() -> i64 => 1\n",
            "const fn pair(a: i64, b: i64 = one()) -> i64 => a\n",
            "const fn ordered() -> i64 => pair(one())\n",
            "const fn direct() -> i64 => pair(2)\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-order.cpp")
        .unwrap()
        .text;
    let one = "::hgl::demo_hgl::order_hgl::m_::one_hgl()";
    let pair = "::hgl::demo_hgl::order_hgl::m_::pair_hgl";
    assert!(
        unit.contains(&format!(
            "return [&] {{ const ::hgraph::Int argument_00_ = {one}; \
             const ::hgraph::Int argument_01_ = {one}; \
             return {pair}(argument_00_, argument_01_); }}();"
        )),
        "{unit}"
    );
    // One argument that may fail, the default, needs no order.
    assert!(
        unit.contains(&format!("return {pair}(2, {one});")),
        "{unit}"
    );
}

/// The natives `demo.values` reaches: those of [`provides`], `i64`'s
/// difference, product, negation and floor remainder (NUM-1, NUM-2),
/// the order and the equality of one type (OPS-2), and `append`
/// (LIST-1).
fn provides_values(name: &str) -> bool {
    provides(name)
        || [
            // OPS-14: list order compares the length difference with 0.0.
            "compare__i64_f64",
            "sub__i64_i64",
            "mul__i64_i64",
            "neg__i64",
            "mod__i64_i64",
            "floordiv__i64_i64",
            "lt__T_T",
            "le__T_T",
            "gt__T_T",
            "eq__T_T",
            "fn_append",
        ]
        .contains(&name)
}

/// UNIT-8 and GEN-2: an omitted ordinary default that names the callee's
/// generic parameters, by a generic call or a generic value, is written
/// for each instance with its arguments in place, also where the call is
/// made inside an anonymous function (hgl-compiler#995).
#[test]
fn defaults_naming_generic_parameters_are_written() {
    let emitted = emit_with(
        &[(
            "demo.generic_call_defaults.hgl",
            include_str!(
                "../../hgl_cli/tests/hgraph/fixtures/full/generics/demo.generic_call_defaults.hgl"
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for name in ["omitted", "skipped", "nested", "anonymous"] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}

/// Value code over the scalars and the plain composites, as the target
/// writes it: constants (UNIT-13), an enum (TYPE-7), `if`, `switch`,
/// `while` and `for` (CTRL-6, CTRL-10, CTRL-12), a place of a list
/// (EXPR-3), defaults and a `T?` left out (UNIT-8), a generic function
/// by instance (GEN-2), a tuple, a result and `?` (ERR-2, ERR-5), a
/// `var` parameter (FN-15), and `assert raises` (TST-10). Everything is
/// written, and each test can be run.
#[test]
fn value_code_is_written() {
    let emitted = emit_with(
        &[(
            "demo.values.hgl",
            include_str!("../../hgl_cli/tests/hgraph/fixtures/values/demo.values.hgl"),
        )],
        &provides_values,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.values", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// The natives `demo.natives` reaches, by the names the runtime library
/// gives them.
fn provides_natives(name: &str) -> bool {
    provides(name)
        || [
            "div__f64_f64",
            "convert_i64",
            "convert_f64_Rounding_i64_",
            "eq__T_T",
            "eq__f64_f64_f64_f64",
        ]
        .contains(&name)
}

/// Core's native candidates through the selected provider (NATIVE-4,
/// NUM-8): a generic one's
/// arguments are its template's, a zero policy (NUM-3) and the type of
/// an equality (OPS-2); a candidate of `convert`, whose candidates are
/// told apart by what they give (OPS-4), that takes the value alone is
/// given that type first, and the one that takes options is given its
/// `invalid` policy.
#[test]
fn natives_are_called_with_their_templates() {
    let emitted = emit_with(
        &[(
            "demo.natives.hgl",
            include_str!("fixtures/demo.natives.hgl"),
        )],
        &provides_natives,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.natives", &emitted.output);
    assert_eq!(emitted.blocked("natives_are_called"), None);
}

/// ERR-5, EXPR-2: a raise inside an argument's block must follow the
/// earlier argument's read and the statements in the block.
#[test]
fn a_propagation_in_a_later_arguments_block_is_written() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn checked(value: i64) -> result<i64, error> => ok(value)\n",
            "const fn pick(a: i64, b: i64) -> i64 => a\n",
            "const fn first() -> result<i64, error> {\n",
            "    var x = 1\n",
            "    return ok(pick(x, {\n",
            "        x = 2\n",
            "        checked(5)\n",
            "    }))\n",
            "}\n",
        ),
    )]);
    assert_propagation(&emitted);
}

/// UNIT-13, EXPR-2: a constant's value is made where it is first read, so
/// its failure precedes a contextual result read in a later argument.
#[test]
fn a_propagation_after_a_constant_read_is_written() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const broken: i64 = [1][2]\n",
            "const fn checked(value: i64) -> result<i64, error> => ok(value)\n",
            "const fn pick(a: i64, b: i64) -> i64 => a\n",
            "const fn both() -> result<i64, error> => ok(pick(broken, checked(11)))\n",
        ),
    )]);
    assert_propagation(&emitted);
}

/// EXPR-18: the right operand can propagate a failure before the
/// compound assignment looks up the list element.
#[test]
fn a_propagation_in_a_compound_assignment_to_an_element_is_written() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn checked(value: i64) -> result<i64, error> => ok(value)\n",
            "const fn grown() -> result<list<i64>, error> {\n",
            "    var items = [1]\n",
            "    items[2] += checked(11)\n",
            "    return ok(items)\n",
            "}\n",
        ),
    )]);
    assert_propagation(&emitted);
}

/// FN-15: a later argument can propagate a failure before the call
/// looks up the element designated by the `var` argument.
#[test]
fn a_propagation_after_a_var_place_is_written() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn checked(value: i64) -> result<i64, error> => ok(value)\n",
            "const fn bump(var count: i64, by: i64) {\n",
            "    count += by\n",
            "}\n",
            "const fn grown() -> result<list<i64>, error> {\n",
            "    var items = [1]\n",
            "    bump(items[2], checked(11))\n",
            "    return ok(items)\n",
            "}\n",
        ),
    )]);
    assert_propagation(&emitted);
}

/// A contextual return is written at the read and caught by the value
/// function's own result boundary (ERR-5).
fn assert_propagation(emitted: &Emitted) {
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert!(emitted.output.files.iter().any(|file| {
        file.text.contains("::hglrt::propagate(")
            && file.text.contains("catch (const ::hglrt::return_error<")
    }));
}

/// UNIT-13 and EXPR-5: a module constant can run statements in its
/// checked initializer. Callable defaults keep their own locals (UNIT-7).
#[test]
fn statement_blocks_in_constants_and_callable_defaults_are_written() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const made: i64 = {\n",
            "    let a = 20\n",
            "    21\n",
            "}\n",
            "const fn offset(x: i64, by: i64 = {\n",
            "    let b = 2\n",
            "    b + 1\n",
            "}) -> i64 => x + by\n",
            "const fn used() -> i64 => offset(1)\n",
            "const fn supplied() -> i64 => offset(1, 9)\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // UNIT-13: the block initializes the one stored constant value.
    assert!(
        unit.contains("static const ::hgraph::Int value_ ="),
        "{unit}"
    );
    assert!(unit.contains("const ::hgraph::Int a_hgl = 20;"), "{unit}");
    // Only the call that leaves `by` out evaluates the default block.
    assert_eq!(
        unit.matches("const ::hgraph::Int b_hgl = 2;").count(),
        1,
        "{unit}"
    );
    assert!(
        unit.contains("return ::hgl::m_hgl::m_::offset_hgl(1, 9);"),
        "{unit}"
    );
}

/// Every HGL name takes the collision-proof `_hgl` (or `_1hgl`) form so
/// no C++ keyword, library macro or platform header macro can take it,
/// and no generated file emits an `#undef` list.
#[test]
fn names_a_platform_may_take_need_no_undef_list() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn issubnormal(typeof: i64) -> i64 => typeof\n",
            "const fn errno(x: i64) -> i64 => issubnormal(x)\n",
        ),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for file in &emitted.output.files {
        assert!(
            !file.text.contains("#undef "),
            "{}: {}",
            file.path,
            file.text
        );
    }
    let header = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.h")
        .expect("the module's header")
        .text;
    assert!(
        header.contains("::hgraph::Int issubnormal_hgl(::hgraph::Int typeof_hgl);"),
        "{header}"
    );
    assert!(
        header.contains("::hgraph::Int errno_hgl(::hgraph::Int x_hgl);"),
        "{header}"
    );
}

/// FN-8, FN-19, TIME-9: each native pack entry receives its own
/// endpoint view, in binding order, even when the node admits invalid inputs.
#[test]
fn native_endpoint_packs_expand_to_views() {
    let made = emit_with(
        &[
            (
                "inspect.hgl",
                r#"module core part inspection
export native const fn inspect_views<...As, ...Ks>(
    const label: str, args: ...endpoint<As>, kwargs: ...{endpoint<Ks>}) -> i64"#,
            ),
            (
                "quote.hgl",
                r#"module quote
fn pass<...As, ...Ks>(args: ...As, kwargs: ...{Ks}) -> i64 {
    when valid([]) { return inspect_views("quote", ...args, ...kwargs) }
}
fn quote(px: i64, bid: str) -> i64 => pass(px, 7.0, side: bid)
test views { assert eval quote(px: [7], bid: ["bid"]) == [1] }"#,
            ),
        ],
        &|name| name == "fn_inspect_views" || hgl_hgraph::runtime::provides(name),
    );
    assert_eq!(made.blocked("views"), None, "{:?}", made.reported);
    let unit = made
        .output
        .files
        .iter()
        .find(|f| f.path == "modules/mod-quote.cpp")
        .unwrap();
    let call = unit
        .text
        .lines()
        .find(|line| line.contains("::hglrt::fn_inspect_views("))
        .unwrap();
    for name in ["pack_0_0", "pack_0_1", "pack_1_0_side"] {
        assert!(call.contains(name), "{call}");
    }
    assert!(!call.contains("checked_whole"), "{call}");
}

/// EXPR-7, GEN-21, TIME-10: a constant index below zero on a growing
/// list connection counts from the list's current end, and the child it
/// names is followed as a connection is, a node of its own whose result
/// designates it; a nonnegative constant stays a direct child selection,
/// `element_port` of the position, as a fixed list's index stays.
#[test]
fn a_negative_constant_index_on_a_growing_list_is_a_selection() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn last(values: list<i64>) -> i64 => values[-1]\n",
                "fn second(values: list<i64>) -> i64 => values[1]\n",
                "fn by_constant(values: list<i64>) -> i64 => values[offset]\n",
                "const offset: i64 = -1\n",
                "fn by_parameter(values: list<i64>, const n: i64) -> i64 => values[n]\n",
                "fn fixed_last(values: list<i64, 3>) -> i64 => values[-1]\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        // The selection: the library's node whose result designates the
        // child the index counts from the current end, the list an input
        // it observes and the index a constant connection (FN-3).
        "const auto port_00_ = ::hglrt::constant<::hgraph::Int>(wiring_, (-1));",
        "::hglrt::shared_node<::hglrt::SelectedElement<::hgraph::TSL<::hgraph::TS<::hgraph::Int>>, ::hgraph::TS<::hgraph::Int>, ::hgraph::TS<::hgraph::Int>>>(wiring_, values_hgl, port_00_).as<::hgraph::TS<::hgraph::Int>>()",
        // A `const` parameter's value is not known where the graph is
        // written, so its read is the selection too, the value wired as
        // a constant connection (FN-3).
        "const auto port_00_ = ::hglrt::constant<::hgraph::Int>(wiring_, n_hgl);",
        // A nonnegative constant is a direct child selection, no node
        // (Core #209's control).
        "::hglrt::element_port(values_hgl, 1)",
        // A fixed list's index is unchanged: its positions are all known
        // when the graph is wired.
        "::hglrt::element_port(values_hgl, (-1))",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // The literal, the module constant and the `const` parameter each
    // make one selection.
    assert_eq!(
        unit.matches("::hglrt::shared_node<::hglrt::SelectedElement<")
            .count(),
        3,
        "{unit}"
    );
}

/// GEN-8: a standalone `instantiate` request materializes concrete matching
/// operator candidates and value/temporal functions on the hgraph target without
/// generating a call or an export, honors public `any` and fixed-list
/// parameter admissions cleanly, and leaves open `_` parameters uninstantiated.
#[test]
fn instantiate_emits_materialized_candidates_without_calls_or_exports() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "operator choose<T>(value: T) -> i64\n",
                "impl const fn choose<T>(value: T) -> i64 => 7\n",
                "operator pair<T, U>(first: T, second: U) -> i64\n",
                "impl const fn pair<T, U>(first: T, second: U) -> i64 => 1\n",
                "operator choose_member<R, T>(value: T) -> R\n",
                "impl const fn choose_member<T>(value: T) -> T => value\n",
                "operator inspect_any<R>(value: any) -> i64\n",
                "impl const fn inspect_any<T>(value: any) -> i64 => 7\n",
                "operator energy<T, const N: i64>(values: list<T, N>) -> i64\n",
                "impl const fn energy<U, const M: i64>(values: list<U, M>) -> i64 => 0\n",
                "abstract struct Base { x: i64 }\n",
                "struct Child : Base { y: i64 }\n",
                "operator pick_base<T, V>(value: T, other: V) -> i64\n",
                "impl const fn pick_base<U>(value: Base, other: U) -> i64 => 0\n",
                "const fn direct<T>(value: T) -> T => value\n",
                "fn direct<T>(value: T) -> T => value\n",
                "instantiate choose<i64>, pair<i64, _>\n",
                "instantiate choose_member<i64, i64>, inspect_any<i64>\n",
                "instantiate energy<i64, 2>\n",
                "instantiate pick_base<Child, Child>\n",
                "instantiate direct<i64>\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let header = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.h")
        .unwrap()
        .text;
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for expected in [
        "namespace c_::i_::choose_",
        "namespace c_::i_::choose_member_",
        "namespace c_::i_::energy_",
        "namespace c_::i_::pick_base_",
        "of_1m_1_1Child_1hgl",
        "namespace i_::direct_hgl",
        "namespace w_::i_::direct_hgl",
        "namespace n_::i_::direct_hgl::of_i64_hgl",
    ] {
        assert!(
            unit.contains(expected) || header.contains(expected),
            "expected `{expected}` in emitted module:\n--- header ---\n{header}\n--- unit ---\n{unit}"
        );
    }
    for omitted in ["pair", "inspect_any"] {
        assert!(
            !unit.contains(omitted) && !header.contains(omitted),
            "open `{omitted}` must not materialize:\n{header}\n{unit}"
        );
    }
}

/// GEN-8 (Spec #390 P1): an `instantiate` declaration whose candidates are
/// already concrete emits nothing. It adds no call and no export: without
/// it, on the same lines, every file and test is written the same, `#line`
/// directives included.
#[test]
fn instantiate_of_concrete_candidates_changes_no_emitted_code() {
    let source = include_str!("fixtures/demo.counterfoil.hgl");
    let request = "instantiate countermark<i64, _>, countermark<str, bool>\n";
    assert!(source.contains(request));
    let written = |source: &str| {
        let emitted = emit_named(
            &[("demo.counterfoil.hgl", source)],
            &hgl_hgraph::runtime::provides,
            true,
        );
        assert_eq!(emitted.reported, Vec::<String>::new());
        let files: Vec<_> = emitted
            .output
            .files
            .iter()
            .map(|file| (file.path.clone(), file.text.clone()))
            .collect();
        let tests: Vec<_> = emitted
            .output
            .tests
            .iter()
            .map(|test| (test.name.clone(), test.blocked.is_some()))
            .collect();
        (files, tests)
    };
    let requested = written(source);
    assert!(
        requested
            .0
            .iter()
            .any(|(_, text)| text.contains("demo.counterfoil.hgl")),
        "the files are named, so a moved line would show"
    );
    assert_eq!(requested, written(&source.replace(request, "\n")));
}

/// TIME-9, UNIT-10, UNIT-12 (#1506): a state initializer before `inject scheduler`
/// or `inject alarm` may bind a branch-local of the same name. Both the capability
/// declaration and the `woken` check in `eval` use that injected local's identity,
/// including for an alarm node with designation followers.
#[test]
fn injected_timer_after_same_name_state_local_matches_woken_check() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn scheduled_after_state_local(trigger: i64, const flag: bool) -> i64 {\n",
                "    state seed: i64 = if flag {\n",
                "        let scheduler = 10\n",
                "        scheduler\n",
                "    } else { 0 }\n",
                "    inject scheduler\n",
                "    when modified(trigger) {\n",
                "        schedule(scheduler, 1s, \"ping\")\n",
                "    }\n",
                "    when scheduled() {\n",
                "        return seed + 1\n",
                "    }\n",
                "}\n",
                "fn alarm_ref_after_state_local(a: i64, b: i64, const flag: bool) -> ref i64 {\n",
                "    state seed: i64 = if flag {\n",
                "        let alarm = 1\n",
                "        alarm\n",
                "    } else { 0 }\n",
                "    inject alarm\n",
                "    when modified(a) {\n",
                "        schedule(alarm, 1s)\n",
                "        return a\n",
                "    }\n",
                "    when scheduled() {\n",
                "        if seed > 0 { return b }\n",
                "        return a\n",
                "    }\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        !unit.contains("scheduler_hgl.is_scheduled_now()"),
        "expected suffixed scheduler wake check:\n{unit}"
    );
    assert!(
        unit.contains("const ::hglrt::Scheduler scheduler_hgl_l")
            && unit.contains(".is_scheduled_now();"),
        "expected matching suffixed scheduler declaration and wake check:\n{unit}"
    );
    assert!(
        !unit.contains("alarm_hgl.was_due()"),
        "expected suffixed alarm wake check:\n{unit}"
    );
    assert!(
        unit.contains("const ::hglrt::Alarm alarm_hgl_l") && unit.contains(".was_due() &&"),
        "expected matching suffixed alarm declaration and wake check:\n{unit}"
    );
}

/// FN-14, FN-17, UNIT-10, UNIT-12 (#1506): an anonymous value helper that
/// inherits a caller capture sharing a spelling with a branch-local inside its
/// body declares its parameter using the body's local identity.
#[test]
fn anonymous_value_helper_parameters_match_disambiguated_captures() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn apply(f: const fn(i64) -> i64, x: i64) -> i64 => f(x)\n",
                "const fn through_lambda(f: const fn(i64) -> i64, input: i64) -> i64 =>\n",
                "    apply(fn(n) => if n < 0 {\n",
                "        let increment_by = 1\n",
                "        n + increment_by\n",
                "    } else {\n",
                "        f(n)\n",
                "    }, input)\n",
                "const fn transitive_capture(input: i64) -> i64 {\n",
                "    let increment_by = input + 1\n",
                "    return through_lambda(fn(n) => n + increment_by, input)\n",
                "}\n",
                "test check_capture {\n",
                "    assert transitive_capture(4) == 9\n",
                "    assert transitive_capture(-3) == -2\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains(
            "::hgraph::Int anonymous_00_([[maybe_unused]] ::hgraph::Int n_hgl, [[maybe_unused]] ::hgraph::Int increment_by_hgl_l1_)"
        ),
        "expected disambiguated capture parameter declaration on wrapper helper:\n{unit}"
    );
    assert!(
        unit.contains("[[maybe_unused]] const ::hgraph::Int increment_by_hgl_l2_ = 1;")
            && unit.contains("return anonymous_01_(n_hgl, increment_by_hgl_l1_);"),
        "expected branch local and forwarded capture to keep distinct identities:\n{unit}"
    );
}
