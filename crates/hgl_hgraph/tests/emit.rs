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

use hgl_analyser::{ParsedFile, analyse};
use hgl_diagnostics::{Diagnostics, render};
use hgl_hgraph::{CALLABLE_LIMITS, Output, transpile_for};
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

#[path = "emit/expectations.rs"]
mod expectations;
#[path = "emit/part_equality.rs"]
mod part_equality;
#[path = "emit/private_natives.rs"]
mod private_natives;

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

/// [`emit_with`], where `named` gives the target the files' names, so that
/// it sets the HGL file and line of each statement with `#line`.
fn emit_named(files: &[(&str, &str)], provides: &dyn Fn(&str) -> bool, named: bool) -> Emitted {
    let (sources, program, mut diagnostics) = analysed(files);
    let before = diagnostics.len();
    let file_name = |at: hgl_diagnostics::Location| sources.file(at.file).name().to_string();
    let file_name: Option<hgl_hgraph::FileName> = named.then_some(&file_name);
    let lowered = hgl_lower::lower(&program, CALLABLE_LIMITS, &mut diagnostics);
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
fn analysed(files: &[(&str, &str)]) -> (SourceMap, hgl_analyser::Program, Diagnostics) {
    let (sources, program, diagnostics) =
        read_program(files.iter().copied().chain(hgl_analyser::CORE_FILES));
    assert!(
        !diagnostics.has_errors(),
        "the program is accepted:\n{}",
        render::to_string(&sources, &diagnostics)
    );
    (sources, program, diagnostics)
}

/// Read a complete program, including the supplied Core declarations.
fn read_program<'a>(
    files: impl Iterator<Item = (&'a str, &'a str)>,
) -> (SourceMap, hgl_analyser::Program, Diagnostics) {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for (name, text) in files {
        let file = sources.add(name, text).unwrap();
        let tokens = lex(&sources, file, &mut diagnostics);
        literal::validate_literals(&sources, file, &tokens, &mut diagnostics);
        let tree = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        parsed.push(ParsedFile::new(file, &tree).with_source(sources.file(file).clone()));
    }
    let program = analyse(&parsed, &mut diagnostics);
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
    let lowered = hgl_lower::lower(&program, CALLABLE_LIMITS, &mut diagnostics);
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
    Path::new(env!("CARGO_MANIFEST_DIR"))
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
            fs::write(&path, &file.text).unwrap();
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
        assert_eq!(
            file.text, golden,
            "{} differs from its golden (HGL_UPDATE_GOLDENS=1 writes it again)",
            file.path
        );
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
        "demo.partial.hgl:4:35 the hgraph target does not write the candidate `div_(i64, i64)` yet";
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

/// TYPE-9: a whole atomic struct can carry supported set, map and growing
/// list fields to lifted helpers. The unsupported shape is reported at
/// the declaration and the trace that uses it.
#[test]
fn atomic_struct_collection_fields_are_emitted_independently() {
    let emitted = emit_with(
        &[(
            "demo.atomic_collection_fields.hgl",
            include_str!("fixtures/demo.atomic_collection_fields.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let trace_diagnostic = "demo.atomic_collection_fields.hgl:39:36 the hgraph target does not write a temporal value of `atomic<WithPairs>` yet";
    assert_eq!(
        emitted.reported,
        [
            "demo.atomic_collection_fields.hgl:22:16 the hgraph target does not write a temporal value of `atomic<WithPairs>` yet",
            trace_diagnostic,
        ]
    );
    assert_eq!(
        emitted
            .blocked("an_atomic_struct_with_an_unsupported_dictionary")
            .as_deref(),
        Some(trace_diagnostic)
    );
    for name in [
        "an_atomic_struct_with_a_set",
        "an_atomic_struct_with_a_dictionary",
        "an_atomic_struct_with_a_list",
        "a_scalar_in_the_same_module",
    ] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}

/// TYPE-3, TYPE-9, TYPE-14, GEN-10: a struct with a tuple field, and one
/// with a type pack, is held as a nominal bundle whose tuple field is the
/// structural bundle of its positions, so each is a temporal value: a
/// node's result, an eval's trace, an atomic struct's whole (#1815).
#[test]
fn structs_with_tuple_fields_are_temporal_values() {
    let emitted = emit_with(
        &[(
            "demo.tuple_fields.hgl",
            include_str!("fixtures/demo.tuple_fields.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-tuple_fields.h")
        .expect("generated file")
        .text;
    assert!(
        types.contains(
            "::hgraph::Field<\"cells\", ::hglrt::tuple_value<::hgraph::Str, ::hgraph::Int>>"
        ),
        "{types}"
    );
    // GEN-10: the pack's types each take their own schema.
    assert!(
        types.contains("::hgraph::BundleArguments<::hglrt::bundle_value<Ts_p_>...>"),
        "{types}"
    );
    // TYPE-11: each position keeps its own schema, a window's extent among
    // them.
    assert!(
        types.contains(
            "::hglrt::tuple_value<::hglrt::bundle_value<::hgraph::Str>, ::hglrt::bundle_value<Ts_p_>...>"
        ),
        "{types}"
    );
    assert!(
        types.contains(
            "::hglrt::tuple_value<::hglrt::bundle_value<Ts_p_>..., ::hglrt::list_value<::hglrt::bundle_value<::hgraph::Int>, 3>>"
        ),
        "{types}"
    );
    // TYPE-11: a computed maximum has no extent in the template, so no
    // schema names a bundle of its struct; a parameter keeps its own.
    for computed in ["TickBound_hgl", "TimeBound_hgl", "DirectBound_hgl"] {
        assert!(
            !types.contains(&format!(
                "::hgraph::native_bundle<::hgl::demo_hgl::tuple_fields_hgl::m_::{computed}"
            )),
            "{types}"
        );
    }
    assert!(
        types.contains("::hglrt::list_value<::hglrt::bundle_value<::hgraph::Int>, ::hglrt::window_positions<N_p_>>"),
        "{types}"
    );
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
            include_str!("fixtures/demo.configurations.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.configurations", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    // The module is long enough to be written as more than one unit.
    let unit: String = emitted
        .output
        .files
        .iter()
        .filter(|file| {
            file.path.starts_with("modules/mod-demo-configurations.") && file.path.ends_with(".cpp")
        })
        .map(|file| file.text.as_str())
        .collect();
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
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::above_part_hgl::impl_)",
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
        "::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);",
        "::hgraph::wire<::hgl::demo_hgl::configurations_hgl::m_::n_::nested_scaled_hgl::impl_>(wiring_, x_hgl, s_hgl);",
        "::hgraph::Scalar<\"h\", ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>> h_hgl",
        "::hgraph::Scalar<\"hs\", ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>> hs_hgl",
        "::hgraph::Scalar<\"t\", ::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl> t_hgl",
        "::hgraph::Scalar<\"t\", ::std::optional<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>> t_hgl",
        "::hgraph::Scalar<\"tagged\", ::hglrt::list<::hgl::demo_hgl::configurations_hgl::m_::Tagged_hgl>> tagged_hgl",
        // Non-bundled structs stay `configured<T>`, and keep unique wiring
        // when holding an `f64` (NUM-2).
        "::hgraph::Scalar<\"s\", ::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::TaggedScale_hgl>> s_hgl",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::tagged_scaled_hgl::impl_)",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::above_hgl::impl_)",
        "::hgraph::Scalar<\"ts\", ::hglrt::list<::std::tuple<::hgraph::Int, ::hgraph::Int>>> ts_hgl",
        // `error` (`hgraph::CanonicalError`) is a direct hgraph scalar
        // (hgraph#1880), and so are `error?` and `list<error>`.
        "::hgraph::Scalar<\"failure\", ::hglrt::error> failure_hgl",
        "::hgraph::Scalar<\"failure\", ::std::optional<::hglrt::error>> failure_hgl",
        "::hgraph::Scalar<\"failures\", ::hglrt::list<::hglrt::error>> failures_hgl",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    for absent in [
        "::hglrt::configured<::hglrt::error>",
        "::hglrt::configured<::std::optional<::hglrt::error>>",
        "::hglrt::configured<::hglrt::list<::hglrt::error>>",
        "::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::Holder_hgl>",
        "::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::Noted_hgl>",
        "::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::Scale_hgl>",
        "::hglrt::configured<::hgl::demo_hgl::configurations_hgl::m_::NestedScale_hgl>",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::scaled_hgl::impl_)",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::nested_scaled_hgl::impl_)",
        // No unique wiring for a native pair or fixed list (NUM-2, hgraph#2000).
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::pair_weight_hgl::impl_)",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::list_weight_hgl::impl_)",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::nullable_weight_hgl::impl_)",
        "add_unique_node(typeid(::hgl::demo_hgl::configurations_hgl::m_::n_::nested_weight_hgl::impl_)",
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
            include_str!("fixtures/demo.temporal.hgl"),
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
        "::hgraph::wire<::hgl::core_hgl::m_::n_::i_::replay_hgl::of_i64_hgl::impl_>",
        "::hgraph::wire<::hgl::core_hgl::m_::n_::i_::record_hgl::of_i64_hgl::impl_>",
        "::hgraph::wire<::hgl::core_hgl::m_::n_::i_::record_hgl::of_datetime_hgl::impl_>",
    ] {
        assert!(core.contains(instance), "{instance} in\n{core}");
    }
    // `replay<f64>` takes an opaque list of timestamp/value tuples; its
    // value's zero sign is hidden from hgraph's comparison (NUM-2).
    assert!(core.contains(
        "add_unique_node(typeid(::hgl::core_hgl::m_::n_::i_::replay_hgl::of_f64_hgl::impl_)"
    ));
    assert!(
        !core
            .contains("::hgraph::wire<::hgl::core_hgl::m_::n_::i_::replay_hgl::of_f64_hgl::impl_>")
    );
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

/// Control flow over connections in a graph (`demo.control`): each
/// branch of an `if` or a `switch` over a connection is a child graph,
/// which hgraph's `compiled::switch_` runs while it is selected (CTRL-2,
/// CTRL-13 to CTRL-15), taking the connections it reads of the graph
/// around it whole (CTRL-7) and its ordinary values as configuration.
#[test]
fn control_flow_is_written() {
    let emitted = emit_with(
        &[(
            "demo.control.hgl",
            include_str!("fixtures/demo.control.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.control", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-control.cpp")
        .unwrap()
        .text;
    // CTRL-3: the branch of no `else` never ticks; CTRL-6: a `switch`
    // with no `default` fails for a value no case has.
    assert!(unit.contains("return ::hglrt::never<::hgraph::TS<::hgraph::Int>>(wiring_);"));
    assert!(
        unit.contains(
            "::hglrt::unmatched<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>(wiring_, key_)"
        )
    );
    // CTRL-3: "An outputless if has no synthetic result".
    assert!(unit.contains("::hgraph::compiled::switch_sink_("));
    // An ordinary value a branch reads is its configuration.
    assert!(unit.contains("::hgraph::Scalar<\"factor\", ::hgraph::Int> factor"));
    // UNIT-10, UNIT-12, CTRL-5, CTRL-14 (#1506): distinct locals with the same
    // source spelling get distinct C++ identifiers inside generated selection
    // children, including across nested captures.
    assert!(unit.contains("answer_hgl_l3_"));
    assert!(unit.contains("answer_hgl_l4_ = answer_hgl_l3_;"));
    assert!(unit.contains("::hgraph::Scalar<\"answer#l4\", ::hgraph::Int> configuration_04_"));
}

/// CTRL-15: both passes project from the one producer wired before them.
/// The sum in the executable case alone cannot distinguish two producer calls.
#[test]
fn fixed_list_loop_wires_the_producer_once_before_both_positions() {
    let emitted = emit_with(
        &[(
            "audit.loop_nonlocal.hgl",
            include_str!("fixtures/audit.loop_nonlocal.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-audit-loop_nonlocal.cpp")
        .unwrap()
        .text;
    let body = module
        .split_once("namespace n_::use_pair_hgl")
        .unwrap()
        .1
        .split_once("}  // namespace n_::use_pair_hgl")
        .unwrap()
        .0;
    let call = "::w_::pack_pair_hgl(";
    assert_eq!(body.matches(call).count(), 1, "{body}");
    let mut lines = body.lines();
    let held = lines
        .by_ref()
        .find(|line| line.contains(call))
        .unwrap()
        .split_once(" = ")
        .unwrap()
        .0
        .split_whitespace()
        .last()
        .unwrap();
    let source = lines
        .by_ref()
        .find(|line| line.contains("const auto each_source_"))
        .unwrap();
    assert!(source.ends_with(&format!(" = {held};")), "{body}");
    let held = source
        .split_once(" = ")
        .unwrap()
        .0
        .split_whitespace()
        .last()
        .unwrap();
    assert_eq!(body.matches("::hglrt::element_port(").count(), 2, "{body}");
    for position in 0..2 {
        let child = format!("::hglrt::element_port({held}, {position})");
        assert!(
            lines.any(|line| line.contains(&child)),
            "expected {child} in order: {body}"
        );
    }
}

/// What the control family does not write yet is reported where it is
/// written: a `return` under a branch selected at runtime in a loop
/// over an ordinary collection or an unresolved range (CTRL-5). Multiple assignments in
/// a neighboring function still emit (CTRL-4).
#[test]
fn control_flow_not_written_yet_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn first_open(open: bool, value: i64, const items: list<i64>) -> i64 {\n",
                "    for item in items {\n",
                "        if open { return value + item }\n",
                "    }\n",
                "    return value\n",
                "}\n",
                "\n",
                "fn both(open: bool, a: i64, b: i64) -> i64 {\n",
                "    var x = a\n",
                "    var y = b\n",
                "    if open {\n",
                "        x = b\n",
                "        y = a\n",
                "    }\n",
                "    return x + y\n",
                "}\n",
                "\n",
                "test a_loop { assert eval first_open(open: [true, false, true], value: [1, 2, 3], items: [10, 20]) == [11, 2, 13] }\n",
                "\n",
                "test two_vars { assert eval both(open: [true], a: [1], b: [2]) == [3] }\n",
                "fn ranged(open: bool, const limit: i64) -> i64 {\n",
                "    for i in 0..<limit { if open { return i } }\n",
                "    return -1\n",
                "}\n",
                "test unknown_range { assert eval ranged([true], 2) == [0] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.blocked("a_loop").as_deref(),
        Some(
            "m.hgl:5:9 the hgraph target does not write a `return` under a branch selected at runtime in a loop over ordinary values or a range with unresolved bounds yet"
        )
    );
    assert!(
        emitted
            .blocked("unknown_range")
            .unwrap()
            .contains(hgl_lower::reasons::UNROLLED_RETURN.text)
    );
    assert_eq!(emitted.blocked("two_vars"), None);
}

/// CTRL-5, CTRL-14, CTRL-15 (#1503): each guarded pass writes the passes
/// after it in both arms. Forty passes would write 2^40 - 1 copies; the
/// writer's budget counts copies and reports the loop instead, while
/// seven passes (127 copies) are written. A loop after a direct `return`
/// counts too: the writer goes on past it.
#[test]
fn guarded_pass_copies_are_budgeted() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn forty(key: bool, other: bool) -> i64 {\n",
                "    for item in 0..<40 { if key { if other { return item } } }\n",
                "    return -1\n",
                "}\n",
                "test many { assert eval forty([true], [true]) == [0] }\n",
                "fn seven(key: bool, other: bool) -> i64 {\n",
                "    for item in 0..<7 { if key { if other { return item } } }\n",
                "    return -1\n",
                "}\n",
                "test few { assert eval seven([true], [true]) == [0] }\n",
                "fn early(key: bool, other: bool) -> i64 {\n",
                "    return -1\n",
                "    for item in 0..<8 { if key { if other { return item } } }\n",
                "    return -1\n",
                "}\n",
                "test suffix { assert eval early([true], [true]) == [-1] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    // The writer goes on past a direct `return`, so the loop after it
    // would still write 255 copies.
    assert_eq!(
        emitted.blocked("suffix").as_deref(),
        Some(
            "m.hgl:15:9 the hgraph target does not write a graph exceeding the pass expansion limit for temporal loop returns yet"
        )
    );
    assert_eq!(
        emitted.blocked("many").as_deref(),
        Some(
            "m.hgl:4:9 the hgraph target does not write a graph exceeding the pass expansion limit for temporal loop returns yet"
        )
    );
    assert_eq!(emitted.blocked("few"), None);
}

/// ERR-5, CTRL-2, FN-9: an ordinary fallible read is evaluated when its
/// temporal child is selected. A failure escapes that phase, and a child
/// that is never selected does not evaluate it (#896).
#[test]
fn a_fallible_read_in_a_selected_temporal_child_is_written() {
    let emitted = emit_with(
        &[(
            "audit.raise_temporal_branch.hgl",
            include_str!("fixtures/audit.raise_temporal_branch.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("audit.raise_temporal_branch", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// CTRL-2, CTRL-6, FN-9, ERR-5: a call in a mapping child can install a
/// temporal arm without evaluating that arm's wiring-time switch.
#[test]
fn a_wiring_switch_in_a_temporal_arm_is_written_through_a_mapping_child() {
    let emitted = emit_with(
        &[(
            "audit.wiring_switch_in_temporal_arm.hgl",
            include_str!("fixtures/audit.wiring_switch_in_temporal_arm.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.output.tests.len(), 4);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// CTRL-5, CTRL-6, CTRL-14, CTRL-15 (#1502): a covering enum `switch`
/// with no `default` ends a loop's continuation and a selected pass.
#[test]
fn a_covering_switch_is_written_as_a_loop_return_continuation() {
    let emitted = emit_with(
        &[(
            "audit.covered_switch_loop_return.hgl",
            include_str!("fixtures/audit.covered_switch_loop_return.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.output.tests.len(), 2);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// FN-9: a child of a `switch` "is built then, and its calls are
/// evaluated then". A branch with an ordinary value that may fail is
/// composed when selected; one that is only a connection's work, a lifted
/// call, is composed ahead of the run as before.
#[test]
fn a_value_that_may_fail_in_a_branch_is_deferred() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn scaled(open: bool, value: i64, const factor: i64) -> i64 {\n",
                "    if open {\n",
                "        let n = factor * 4611686018427387904\n",
                "        return value + n\n",
                "    }\n",
                "    return value\n",
                "}\n",
                "\n",
                "fn lifted(open: bool, value: i64, const factor: i64) -> i64 {\n",
                "    if open { return value * factor }\n",
                "    return value\n",
                "}\n",
                "\n",
                "test scaled_once { assert eval scaled(open: [false], value: [1], factor: 2) == [1] }\n",
                "\n",
                "test lifted_once { assert eval lifted(open: [true], value: [1], factor: 2) == [2] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("scaled_once"), None);
    assert_eq!(emitted.blocked("lifted_once"), None);
}

/// FN-9: a graph a branch calls is composed with the selected branch, so
/// an ordinary value that may fail there defers the branch through any
/// depth of graphs. One in a node's body runs only when the node is
/// evaluated and leaves the branch precompiled.
#[test]
fn a_value_that_may_fail_in_a_graph_a_branch_calls_is_deferred() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn divided(value: i64, const d: i64) -> i64 {\n",
                "    let q = 1 // d\n",
                "    return value + q\n",
                "}\n",
                "\n",
                "fn relayed(value: i64, const d: i64) -> i64 {\n",
                "    return divided(value, d: d)\n",
                "}\n",
                "\n",
                "fn guarded(open: bool, value: i64) -> i64 {\n",
                "    if open { return relayed(value, d: 0) }\n",
                "    return value\n",
                "}\n",
                "\n",
                "fn counted(value: i64, const d: i64) -> i64 {\n",
                "    when { return value + 1 // d }\n",
                "}\n",
                "\n",
                "fn evaluated(open: bool, value: i64) -> i64 {\n",
                "    if open { return counted(value, d: 0) }\n",
                "    return value\n",
                "}\n",
                "\n",
                "test guarded_once { assert eval guarded(open: [false], value: [1]) == [1] }\n",
                "\n",
                "test evaluated_once { assert eval evaluated(open: [false], value: [1]) == [1] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("guarded_once"), None);
    assert_eq!(emitted.blocked("evaluated_once"), None);
}

/// FN-9, UNIT-7: a parameter a call in a branch leaves out is given its
/// default as the call is composed. A default that may fail, of a node's
/// `const` parameter or of a lifted call's, defers the branch to selection;
/// a literal one leaves it precompiled.
#[test]
fn a_default_that_may_fail_in_a_branch_is_deferred() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn inverse(n: i64) -> i64 => 1 // n\n",
                "\n",
                "const fn plus(value: i64, by: i64 = inverse(0)) -> i64 => value + by\n",
                "\n",
                "fn shifted(value: i64, const by: i64 = inverse(0)) -> i64 {\n",
                "    when { return value + by }\n",
                "}\n",
                "\n",
                "fn kept(value: i64, const by: i64 = 2) -> i64 {\n",
                "    when { return value + by }\n",
                "}\n",
                "\n",
                "fn noded(open: bool, value: i64) -> i64 {\n",
                "    if open { return shifted(value) }\n",
                "    return value\n",
                "}\n",
                "\n",
                "fn lifted(open: bool, value: i64) -> i64 {\n",
                "    if open { return plus(value) }\n",
                "    return value\n",
                "}\n",
                "\n",
                "fn literal(open: bool, value: i64) -> i64 {\n",
                "    if open { return kept(value) }\n",
                "    return value\n",
                "}\n",
                "\n",
                "test noded_once { assert eval noded(open: [false], value: [1]) == [1] }\n",
                "\n",
                "test lifted_once { assert eval lifted(open: [false], value: [1]) == [1] }\n",
                "\n",
                "test literal_once { assert eval literal(open: [false], value: [1]) == [1] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("noded_once"), None);
    assert_eq!(emitted.blocked("lifted_once"), None);
    assert_eq!(emitted.blocked("literal_once"), None);
}

/// FN-9, CRUN-7: a selected child can use a live store read to choose
/// its wiring, including through a captured alias.
#[test]
fn a_store_read_that_drives_branch_wiring_is_written() {
    let emitted = emit_with(
        &[(
            "demo.store.child_start.hgl",
            include_str!("fixtures/demo.store.child_start.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.store.child_start", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
}

/// FN-9, MAP-7: direct, specialized and anonymous children compose on
/// activation. Include the legacy sink path pending #1290.
#[test]
fn mapping_children_defer_store_and_fallible_composition() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn child_sink(item: i64) { inject global_state\n put(global_state, \"visit\", 1) }\n",
                "fn apply_sink(step: fn(i64), item: i64) { step(item) }\n",
                "fn child_map(item: i64) -> i64 { inject global_state\n put(global_state, \"visit\", 1)\n return item }\n",
                "fn mapped(items: list<i64>) -> list<i64> => map(child_map, items)\n",
                "fn mapped_dict(items: dict<str, i64>) -> dict<str, i64> => map(child_map, items)\n",
                "fn apply_graph(step: fn(i64) -> i64, x: i64) -> i64 => step(x)\n",
                "fn mapped_anonymous(items: list<i64>) -> list<i64> => map(fn(x: i64) -> i64 { return apply_graph(child_map, x) }, items)\n",
                "fn indirect(items: list<i64>, pulse: i64) -> i64 {\n",
                "    for item in items { apply_sink(child_sink, item) }\n",
                "    return pulse\n",
                "}\n",
                "fn local_injection(items: list<i64>, pulse: i64) -> i64 {\n",
                "    for item in items { inject global_state }\n",
                "    return pulse\n",
                "}\n",
                "fn fallible_sink(item: i64) { let n = 1 // 0 }\n",
                "fn indirect_failure(items: list<i64>, pulse: i64) -> i64 {\n",
                "    for item in items { apply_sink(fallible_sink, item) }\n",
                "    return pulse\n",
                "}\n",
                "fn anonymous_sink(items: list<i64>, pulse: i64) -> i64 {\n",
                "    for item in items { apply_sink(fn(x: i64) { inject global_state\n put(global_state, \"visit\", 1) }, item) }\n",
                "    return pulse\n",
                "}\n",
                "test empty_indirect { assert eval indirect(items: [[]], pulse: [1]) == [1] }\n",
                "test empty_map { assert eval mapped(items: [[]]) == [[]] }\n",
                "test empty_map_dict { assert eval mapped_dict(items: [{:}]) == [{:}] }\n",
                "test empty_map_anonymous { assert eval mapped_anonymous(items: [[]]) == [[]] }\n",
                "fn stored(items: list<i64>, pulse: i64) -> i64 {\n",
                "    inject global_state\n",
                "    for item in items { put(global_state, \"visit\", 1) }\n",
                "    return pulse\n",
                "}\n",
                "fn fallible(items: list<i64>, pulse: i64, const divisor: i64) -> i64 {\n",
                "    for item in items { let n = 1 // divisor }\n",
                "    return pulse\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for (call, count) in [("compiled::map_(", 3), ("compiled::map_sink_(", 6)] {
        let children: Vec<_> = unit.lines().filter(|line| line.contains(call)).collect();
        assert_eq!(children.len(), count, "{children:?}");
        for child in children {
            assert!(child.contains("::hgraph::DeferredSubGraph{"), "{child}");
            assert!(child.contains("(::hgraph::Wiring& live_)"), "{child}");
        }
    }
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
            include_str!("fixtures/demo.activity.hgl"),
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
    assert!(
        unit.contains("::hglrt::window_push(out_, value_)"),
        "{unit}"
    );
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

/// The windows' family (TYPE-11; core's END-9): a window of a tick count
/// is hgraph's `TSW` and one of a duration its `TSWDuration`; a window's
/// value, its delta and `removed_value` are read through the runtime
/// library's `windows.h`, each in the form its place takes (ERR-14); a
/// lifted helper is given a window only where it is all valid (FN-12);
/// and a trace of a window is one of its V, which core's `replay` and
/// `record` of the window publish and record (TST-16).
#[test]
fn windows_are_written() {
    let emitted = emit_with(
        &[(
            "demo.windows.hgl",
            include_str!("fixtures/demo.windows.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.windows", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-windows.cpp")
        .unwrap()
        .text;
    for written in [
        "::hgraph::Out<::hgraph::TSW<::hgraph::Int, 3, 2>> out_",
        "::hgraph::Out<::hgraph::TSWDuration<::hgraph::Int, 3, 1>> out_",
        "arrival_.hold(::hglrt::checked_value(reading_hgl));",
        "::hglrt::window_value_checked(readings_hgl)",
        "::hglrt::fn_removed_value_checked(readings_hgl)",
        "::hglrt::fn_delta_value_checked(readings_hgl)",
        "::hglrt::fn_all_valid(readings_hgl)",
        // FN-12: a lifted helper is given the window's `list<V>`, and is
        // not called where the window is valid and not all valid.
        "::hgraph::In<\"readings\", ::hgraph::TSW<::hgraph::Int, 3, 2>> readings_hgl",
        "if (!::hglrt::fn_all_valid(readings_hgl))\n            {\n                return;\n            }\n            out_.set(::hgl::demo_hgl::windows_hgl::m_::total_hgl(::hglrt::window_value(readings_hgl)));",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // CEVAL-1, TST-16: core's `replay` of a window publishes each arrival,
    // a V, and its `record` keeps a V for each tick that has a delta.
    let core = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-core.cpp")
        .unwrap()
        .text;
    for written in [
        "using yielded_type_ = ::hglrt::Yielded<::hgraph::Int>;\n    using body_type_ = ::hglrt::generator<yielded_type_>;\n\n    // The body (SOURCE-1), given its configuration by value.\n    static body_type_ body_([[maybe_unused]] ::hglrt::list<::std::tuple<::hgraph::DateTime, ::hgraph::Int>> items_hgl)",
        "[&out_](::hgraph::Int value_) { ::hglrt::window_push(out_, value_); }",
        "::hgraph::In<\"input\", ::hgraph::TSWDuration<::hgraph::Int, 3, 0>> input_hgl",
    ] {
        assert!(core.contains(written), "{written} in\n{core}");
    }
}

/// FN-11, FN-12, TYPE-11: a window given to a lifted helper whose
/// parameter has a default binds the default where the window is not
/// valid, is given as the `list<V>` its read gives where it is all
/// valid, and calls nothing where it is valid and not all valid.
#[test]
fn a_window_given_to_a_lifted_default_is_read_as_its_list() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn total(values: list<i64> = [0]) -> i64 {\n",
                "    var sum = 0\n",
                "    for value in values {\n",
                "        sum = sum + value\n",
                "    }\n",
                "    return sum\n",
                "}\n",
                "\n",
                "fn kept(reading: i64) -> rolling_window<i64, 2> {\n",
                "    when { return reading }\n",
                "}\n",
                "\n",
                "fn totals(reading: i64) -> i64 {\n",
                "    return total(kept(reading))\n",
                "}\n",
                "\n",
                "test totalled {\n",
                "    assert eval totals(reading: [1, 2, 3]) == [_, 3, 5]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("totalled"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        "::hgraph::In<\"values\", ::hgraph::TSW<::hgraph::Int, 2, 2>, ::hgraph::InputValidity::Unchecked> input_00_",
        "if (::hglrt::fn_valid(input_00_) && !::hglrt::fn_all_valid(input_00_))",
        "const ::hglrt::list<::hgraph::Int> values_hgl = ::hglrt::fn_valid(input_00_) ? ::hglrt::list<::hgraph::Int>{::hglrt::window_value(input_00_)} : ::hglrt::list<::hgraph::Int>{::hglrt::list<::hgraph::Int>{0}};",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// TYPE-11, ERR-14: a direct index of a window's value read in a hook,
/// `readings[0]`, indexes the ordinary `list<V>` the window read gives,
/// no child of the endpoint (#899).
#[test]
fn a_direct_window_value_index_reads_the_held_list() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn oldest(readings: rolling_window<i64, 2>) -> i64 {\n",
                "    when {\n",
                "        if all_valid(readings) { return readings[0] }\n",
                "    }\n",
                "}\n",
                "\n",
                "test reads_the_oldest_held_value {\n",
                "    assert eval oldest(readings: [3, 4, 5]) == [_, 3, 4]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("reads_the_oldest_held_value"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("out_.set(::hglrt::item(::hglrt::window_value(readings_hgl), 0));"),
        "{unit}"
    );
    assert!(!unit.contains("::hglrt::child(readings_hgl"), "{unit}");
}

/// A window the target does not write yet is reported where its type is
/// written, and blocks what reaches it: one of a nullable V, whose delta
/// is the nullable's own (TYPE-11). Direct window invalidation is supported (END-4).
#[test]
fn a_window_not_written_yet_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn kept(reading: f64) -> rolling_window<f64?, 3> {\n",
                "    when { return reading }\n",
                "}\n",
                "\n",
                "fn counted(readings: rolling_window<i64, 2>) -> i64 {\n",
                "    when { return delta_value(readings) }\n",
                "}\n",
                "\n",
                "test a_nullable_window {\n",
                "    assert eval kept(reading: [1.0, 2.0]) == [1.0, 2.0]\n",
                "}\n",
                "\n",
                "fn cleared(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when { invalidate(out) }\n",
                "}\n",
                "\n",
                "test a_window {\n",
                "    assert eval counted(readings: [1, 2]) == [1, 2]\n",
                "}\n",
                "\n",
                "test an_invalidated_window {\n",
                "    assert eval cleared(reading: [1]) == []\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.blocked("a_nullable_window").as_deref(),
        Some("m.hgl:12:12 the hgraph target does not write the type `rolling_window<f64?, 3>` yet")
    );
    assert!(
        emitted.reported.contains(
            &"m.hgl:3:4 the hgraph target does not write a temporal value of `rolling_window<f64?, 3>` yet"
                .to_string()
        ),
        "{:?}",
        emitted.reported
    );
    assert_eq!(emitted.blocked("a_window"), None);
    // END-4 of a window result.
    assert_eq!(emitted.blocked("an_invalidated_window"), None);
}

/// What a node's `when` writes of its window result is held until its
/// evaluation ends, and arrives once (END-5: "Further writes to the
/// already modified endpoint in the same evaluation update its
/// publication"; TYPE-11: "A window takes at most one value a cycle"): its
/// handlers run inside `::hglrt::WindowArrival::run`, and each write holds
/// its value. A write then `invalidate(out)` (END-4: "publish then
/// invalidate leaves the endpoint invalid") discards the write.
/// Metadata and delta observations use the held arrival (TIME-7).
#[test]
fn a_window_result_holds_its_arrival_until_the_evaluation_ends() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn twice(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when {\n",
                "        out = reading\n",
                "        out = reading + 10\n",
                "    }\n",
                "}\n",
                "\n",
                "fn dropped(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when {\n",
                "        out = reading\n",
                "        invalidate(out)\n",
                "    }\n",
                "}\n",
                "\n",
                "fn looked(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when {\n",
                "        out = reading\n",
                "        let staged: result<i64, error> = delta_value(out)\n",
                "        if valid(out) && modified(out) && last_modified(out) != null && is_ok(staged) {\n",
                "            out = delta_value(out) + 1\n",
                "        }\n",
                "    }\n",
                "}\n",
                "\n",
                "test written_twice {\n",
                "    assert eval twice(reading: [1, 2]) == [11, 12]\n",
                "}\n",
                "\n",
                "test written_then_invalidated {\n",
                "    assert eval dropped(reading: [1]) == []\n",
                "}\n",
                "\n",
                "test written_then_read {\n",
                "    assert eval looked(reading: [1]) == [2]\n",
                "}\n",
                "\n",
                "fn selected(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when { out = reading }\n",
                "    when valid(out, reading) { out = reading + 10 }\n",
                "}\n",
                "\n",
                "fn followed(reading: i64) -> rolling_window<i64, 2> {\n",
                "    inject out\n",
                "    when { out = reading }\n",
                "    when modified(out) { out = reading + 10 }\n",
                "}\n",
                "\n",
                "test selected_by_its_validity {\n",
                "    assert eval selected(reading: [1]) == [11]\n",
                "}\n",
                "\n",
                "test selected_by_its_publication {\n",
                "    assert eval followed(reading: [1]) == [11]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("written_twice"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        "::hglrt::WindowArrival<decltype(out_)> arrival_{out_};\n        arrival_.run([&] {\n",
        "arrival_.hold(::hglrt::checked_value(reading_hgl));\n                arrival_.hold(::hglrt::add__i64_i64(::hglrt::checked_value(reading_hgl), 10));\n",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    assert_eq!(emitted.blocked("written_then_invalidated"), None);
    assert!(unit.contains("arrival_.invalidate();"), "{unit}");
    assert_eq!(emitted.blocked("written_then_read"), None);
    for native in [
        "fn_valid",
        "fn_modified",
        "fn_last_modified",
        "fn_delta_value",
        "fn_delta_value_checked",
    ] {
        let read = format!("::hglrt::{native}(arrival_)");
        assert!(unit.contains(&read), "{read} in\n{unit}");
    }
    assert!(!unit.contains("arrival_.observe()"), "{unit}");
    // A handler's header that names the window result, whose guard is
    // tested where the evaluation may hold a write of it.
    assert_eq!(
        emitted.blocked("selected_by_its_validity").as_deref(),
        Some(
            "m.hgl:45:5 the hgraph target does not write a handler that selects on a node's own window result yet"
        )
    );
    assert_eq!(
        emitted.blocked("selected_by_its_publication").as_deref(),
        Some(
            "m.hgl:51:5 the hgraph target does not write a handler that selects on a node's own window result yet"
        )
    );
}

/// FN-16, TIME-10: a `ref` parameter is hgraph's `REF` input and a `ref`
/// result its `REF` output, which the wiring function gives as a
/// connection of T; returning a whole `ref` parameter publishes what it
/// designates; an input that is no `ref` parameter, designated, is given
/// to the node again as a `REF` input it follows, and its state keeps
/// which one the result follows. Everything is written, and each test can
/// be run.
#[test]
fn references_are_written() {
    let emitted = emit_with(
        &[(
            "demo.references.hgl",
            include_str!("fixtures/demo.references.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.references", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-references.cpp")
        .unwrap()
        .text;
    for written in [
        // A `ref` parameter, passive where no handler subscribes to it,
        // and required by no header that names no validity selector: one
        // that holds no reference keeps no handler from running (FN-16,
        // the owner's decision of 2026-11-21).
        "::hgraph::In<\"low\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive, ::hgraph::InputValidity::Unchecked> low_hgl",
        // A header that asks `valid(target)` requires it (TIME-3).
        "::hgraph::In<\"take\", ::hgraph::TS<::hgraph::Bool>, ::hgraph::InputValidity::Unchecked> take_hgl, [[maybe_unused]] ::hgraph::In<\"target\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Passive> target_hgl",
        // FN-16: "Returning a whole `ref` parameter samples its current
        // designation when the `return` executes".
        "out_.set(::hglrt::designation(high_hgl));",
        // "a `ref` result is a connection of T to whoever reads it".
        "(wiring_, flag_hgl, low_hgl, high_hgl).as<::hgraph::TS<::hgraph::Int>>()",
        // An input designated is given again, and followed.
        "(wiring_, flag_hgl, low_hgl, high_hgl, low_hgl, high_hgl).as<::hgraph::TS<::hgraph::Int>>()",
        "::hgraph::In<\"designated:low\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_",
        "if (designates_ == 0 && designated_01_.modified())",
        // FN-16: a position of a fixed list designated, `items[idx]`: each
        // position given again, the index checked, and the one it names
        // published.
        "(wiring_, idx_hgl, items_hgl, ::hglrt::element_port(items_hgl, 0), ::hglrt::element_port(items_hgl, 1))",
        "::hgraph::In<\"designated:items[1]\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_1_",
        "= ::hglrt::designated_position(::hglrt::checked_value(idx_hgl), 2);",
        "out_.set(::hglrt::designation_of(position_00_, designated_01_0_, designated_01_1_));",
        // EXPR-7: a dictionary's entry selected in a graph, a node of its
        // own whose result designates it, given as a connection of the
        // entry; a value key a constant connection.
        "::hgraph::In<\"dictionary\", ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Int>>, ::hgraph::InputActivity::Structural, ::hgraph::InputValidity::Unchecked> dictionary_",
        "::hglrt::select_entry(dictionary_, key_, state_.modify(), out_);",
        ".as<::hgraph::TS<::hgraph::Int>>();",
        "::hglrt::constant<::hgraph::Str>(wiring_, ::hgraph::Str{\"A\"})",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// FN-16: a `ref` result designates a child of a `ref` parameter, a
/// position of a tuple and of a growing list, as of an ordinary input:
/// each is given to the node again, and none is reported.
#[test]
fn child_designations_are_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "struct Pair { left: i64\n right: i64 }\n",
                "\n",
                "fn route(idx: i64, ref items: list<i64, 3>) -> ref i64 {\n",
                "    when modified(idx) { return items[idx] }\n",
                "}\n",
                "\n",
                "fn ref_field(ref pair: Pair) -> ref i64 {\n",
                "    when valid([]) { return pair.left }\n",
                "}\n",
                "\n",
                "fn both(idx: i64, items: list<i64, 3>) -> ref list<i64, 3> {\n",
                "    when modified(idx) { return items }\n",
                "}\n",
                "\n",
                "fn mixed(idx: i64, items: list<i64, 3>) -> ref i64 {\n",
                "    when modified(idx) { return items[idx] }\n",
                "}\n",
                "\n",
                "fn tuple_position(data: tuple<i64, i64>) -> ref i64 {\n",
                "    when valid([]) { return data[1] }\n",
                "}\n",
                "\n",
                "fn growing(idx: i64, data: list<i64>) -> ref i64 {\n",
                "    when modified(idx) { return data[idx] }\n",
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
    for written in [
        // A position of a `ref` list: each given again, as an input's is.
        "::hgraph::In<\"designated:items[1]\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_1_",
        // A field of a `ref` struct.
        "::hgraph::In<\"designated:pair.0\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_00_f0_",
        "::hglrt::field_port<0>(pair_hgl)",
        // A position of a tuple, as a field is.
        "::hgraph::In<\"designated:data.1\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_00_f1_",
        "::hglrt::field_port<1>(data_hgl)",
        // A position of a growing list, read when the `return` runs.
        "::hgraph::In<\"designated:data[]\", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_elem_",
        "::hglrt::designate_element(designated_01_elem_, ::hglrt::checked_value(idx_hgl), state_.modify().designated_01_elem_, out_);",
        "::hglrt::refresh_element_designation(designated_01_elem_, state_.modify().designated_01_elem_, out_);",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// EXPR-9, TYPE-10: an inner list literal's structural port is held before
/// the next entry is composed (EXPR-2). It names its port type, since a
/// `const auto` declaration cannot take a bare brace list.
#[test]
fn a_held_list_literal_port_names_its_type() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn nested(value: i64) -> list<list<i64, 2>, 2> =>\n",
                "    [[value, value + 1], [value + 2, value]]\n",
                "\n",
                "test observed { assert eval nested([2]) == [[[2, 3], [4, 2]]] }\n",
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
    let pair = "::hgraph::TSL<::hgraph::TS<::hgraph::Int>, 2>";
    for held in ["port_04_", "port_08_"] {
        let written = format!("const auto {held} = ::hgraph::Port<{pair}>{{&wiring_, ");
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
    assert!(!unit.contains("= {&wiring_"), "{unit}");
    assert_eq!(emitted.blocked("observed"), None);
}

/// EXPR-7: a child of a fixed list selected by a live index,
/// `values[index]`, is a node of its own (`element_port` of the index's
/// port), which a reader follows as the index ticks (TIME-10). Where the
/// list and the index may both fail, the list is wired first, held as a
/// port (EXPR-2). A child of a growing list at a live index is the
/// #1096 lane's, and stays reported.
#[test]
fn a_live_index_selects_a_fixed_lists_child() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn item(values: list<i64, 2>, index: i64) -> i64 => values[index]\n",
                "\n",
                "fn keep(values: list<i64, 2>) -> list<i64, 2> => values\n",
                "\n",
                "fn pick(index: i64) -> i64 => index\n",
                "\n",
                "fn held(values: list<i64, 2>, index: i64) -> i64 => keep(values)[pick(index)]\n",
                "\n",
                "fn grow(values: list<i64>, index: i64) -> i64 => values[index]\n",
                "\n",
                "test observed { assert eval item(values: [[4, 8], [5, 12]], index: [0, 1]) == [4, 12] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:11:57 the hgraph target does not write a child of a connection at a connection yet"
        ]
    );
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        // The child wired as a node of its own at the live index.
        "return ::hglrt::element_port(values_hgl, index_hgl);",
        // The list wired first, held as a port, where either side may
        // fail (EXPR-2).
        "const auto port_00_ = ::hgl::m_hgl::m_::w_::keep_hgl(wiring_, values_hgl);",
        "const auto port_01_ = ::hgl::m_hgl::m_::w_::pick_hgl(wiring_, index_hgl);",
        "return ::hglrt::element_port(port_00_, port_01_);",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // The test runs: the target writes the whole program's C++.
    assert_eq!(emitted.blocked("observed"), None);
}

/// EXPR-15: "`point.x = price` rebinds `point` to a new connection". A
/// field or a tuple position of a `var` connection, at any depth, is a new
/// structural port that the `var` is given; the `let` taken before keeps
/// the port it took (#944). A fixed list's element is not written yet.
#[test]
fn a_field_assignment_rebinds_the_var() {
    let emitted = emit_with(
        &[
            (
                "demo.rebind_place.hgl",
                include_str!("fixtures/demo.rebind_place.hgl"),
            ),
            (
                "m.hgl",
                concat!(
                    "module m\n",
                    "\n",
                    "fn changed(items: list<i64, 2>, second: i64) -> i64 {\n",
                    "    var held = items\n",
                    "    held[0] = second\n",
                    "    return held[0]\n",
                    "}\n",
                ),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:5:5 the hgraph target does not write an assignment to this part of a connection yet"
        ]
    );
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-rebind_place.cpp")
        .unwrap()
        .text;
    for written in [
        "const ::hgraph::Port<::hgraph::NativeTSB<::hgl::demo_hgl::rebind_place_hgl::m_::Point_hgl>> alias_hgl = chosen_hgl;",
        "chosen_hgl = ::hglrt::replaced_field<0>(chosen_hgl, second_hgl);",
        // The innermost field is replaced first, in the port of its parent.
        "const auto parent_00_ = ::hglrt::field_port<0>(moved_hgl);",
        "moved_hgl = ::hglrt::replaced_field<0>(moved_hgl, ::hglrt::replaced_field<1>(parent_00_, height_hgl));",
        "held_hgl = ::hglrt::replaced_field<1>(held_hgl, second_hgl);",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // GEN-21e.2–3: plain writeback reads after the selection. Compound
    // writeback must reuse the one path read before it (EXPR-18).
    let assignment = |name: &str| {
        let start = unit
            .split_once(&format!("namespace n_::{name}_hgl\n"))
            .unwrap()
            .1;
        let body = start.split_once("current_hgl = first_hgl;").unwrap().1;
        body.split_once("current_hgl = ::hglrt::replaced_field")
            .unwrap()
    };
    let (plain, _) = assignment("plain");
    assert!(
        plain
            .split_once("current_hgl = ::hglrt::selection_field")
            .unwrap()
            .1
            .contains("::hglrt::field_port<0>(current_hgl)")
    );
    let (compound, writeback) = assignment("compound");
    let (left, _) = compound
        .split_once("current_hgl = ::hglrt::selection_field")
        .unwrap();
    assert!(left.contains("const auto parent_00_ = current_hgl;"));
    assert!(left.contains("const auto port_01_ = ::hglrt::field_port<0>(parent_00_);"));
    assert!(left.contains("::hglrt::field_port<1>(port_01_)"));
    assert_eq!(compound.matches("::hglrt::field_port<").count(), 2);
    assert!(writeback.starts_with("<0>(parent_00_, ::hglrt::replaced_field<1>(port_01_,"));
    // EXPR-2: the first written argument is the last parameter.
    let ordered = unit.split_once("namespace n_::ordered_hgl\n").unwrap().1;
    let (before, after) = ordered
        .split_once("current_hgl = ::hglrt::selection_field")
        .unwrap();
    assert!(before.contains("const auto argument_00_ = current_hgl;"));
    assert!(after.contains("const auto argument_09_ = current_hgl;"));
    assert!(after.contains("digits_hgl(wiring_, argument_09_, port_08_, argument_00_)"));
    for test in [
        "earlier_alias",
        "nested_field",
        "tuple_position",
        "compound_and_constant",
        "other_field_ticks",
        "saved_parents",
        "written_order",
    ] {
        assert_eq!(emitted.blocked(test), None, "{test}");
    }
}

/// FN-16, TIME-10: an ordinary struct input's field, nested field, or
/// multiple fields designated by a `ref` result follow `hglrt::field_port`.
#[test]
fn struct_field_reference_designations_are_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Pair { left: i64\n right: i64 }\n",
                "struct Outer { inner: Pair\n note: i64? }\n",
                "fn pick(flag: bool, input: Pair) -> ref i64 {\n",
                "    when valid(flag) {\n",
                "        if flag { return input.left }\n",
                "        return input.right\n",
                "    }\n",
                "}\n",
                "fn deep(input: Outer) -> ref i64 {\n",
                "    when valid([]) { return input.inner.right }\n",
                "}\n",
                "fn opt(input: Outer) -> ref i64? {\n",
                "    when valid([]) { return input.note }\n",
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
    for written in [
        "::hgraph::In<\"designated:input.0\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_f0_",
        "::hgraph::In<\"designated:input.1\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_01_f1_",
        "::hglrt::field_port<0>(input_hgl), ::hglrt::field_port<1>(input_hgl)",
        "::hgraph::In<\"designated:input.0.1\", ::hgraph::REF<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> designated_00_f0_1_",
        "::hglrt::field_port<1>(::hglrt::field_port<0>(input_hgl))",
        "::hgraph::In<\"designated:input.1\", ::hgraph::REF<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>, ::hgraph::InputValidity::Unchecked> designated_00_f1_",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// The run's store where a graph is built (FN-9) and where an application
/// sets it (UNIT-14), and the applications themselves: each a function in
/// its module's unit and an entry unit of its own, whose executable links
/// what it calls (RUN-1, RUN-3).
#[test]
fn the_store_and_applications_are_written() {
    let emitted = emit_with(
        &[
            ("demo.apps.hgl", include_str!("fixtures/demo.apps.hgl")),
            (
                "demo.apps.backtest.hgl",
                include_str!("fixtures/demo.apps.backtest.hgl"),
            ),
            (
                "demo.apps.live.hgl",
                include_str!("fixtures/demo.apps.live.hgl"),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.apps", &emitted.output);
    assert_eq!(
        emitted.blocked("the_store_is_set_where_the_graph_is_built"),
        None
    );
    let applications = &emitted.output.applications;
    assert_eq!(applications.len(), 2);
    for (application, (stem, real_time)) in applications.iter().zip([
        ("app-demo-apps-backtest", false),
        ("app-demo-apps-live", true),
    ]) {
        assert!(application.blocked.is_none(), "{}", application.path);
        assert_eq!(application.real_time, real_time, "{}", application.path);
        assert_eq!(application.source, Some(format!("applications/{stem}.cpp")));
        // Linked from its own module's unit, the entry's and core's.
        let units: Vec<&str> = application
            .units
            .iter()
            .map(|&unit| emitted.output.units[unit].source.as_str())
            .collect();
        for unit in [
            "modules/mod-core.cpp",
            "modules/mod-demo-apps.cpp",
            &format!("modules/mod-{}.cpp", stem.strip_prefix("app-").unwrap()),
        ] {
            assert!(units.contains(&unit), "{unit} in {units:?}");
        }
    }
}

/// UNIT-14, RUN-6, EXPR-2: an application's run configuration and its
/// store are set first, in the order written; then its entry's arguments
/// and the defaults of those it leaves out, each held in the order
/// written, as its HGL type, where more than one may fail, and the run's
/// bounds of its configuration, before the run.
#[test]
fn an_applications_parts_are_evaluated_in_the_order_written() {
    let emitted = emit_with(
        &[
            ("demo.apps.hgl", include_str!("fixtures/demo.apps.hgl")),
            (
                "demo.apps.ordered.hgl",
                concat!(
                    "application demo.apps.ordered\n",
                    "use demo.apps::{ticks}\n",
                    "const step: i64 = 2\n",
                    "inject run_config{length: step * 2s}\n",
                    "inject global_state\n",
                    "put(global_state, \"first\", 6 // step)\n",
                    "eval ticks(values: [6 // step], every: step * 1s)\n",
                ),
            ),
        ],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-apps-ordered.cpp")
        .unwrap()
        .text;
    let at = |text: &str| {
        unit.find(text)
            .unwrap_or_else(|| panic!("{text} in\n{unit}"))
    };
    // The store's `put` holds its three arguments first: its key is
    // checked where the call is evaluated (CAP-6).
    let values = "const ::hglrt::list<::hgraph::Int> argument_03_ = ";
    let every = "const ::hgraph::TimeDelta argument_04_ = ";
    assert!(
        at("::hglrt::application::Store store_;")
            < at("const ::hglrt::RunConfig run_config_hgl = ")
    );
    assert!(at("const ::hglrt::RunConfig run_config_hgl = ") < at("put_GlobalState_str_V"));
    assert!(at("put_GlobalState_str_V") < at(values));
    assert!(at(values) < at(every));
    assert!(at(every) < at("const ::hglrt::testing::Bounds bounds_ = "));
    // The entry, wired in the run, is given what was held.
    assert!(
        at(
            "argument_05_ = argument_03_;\n        const ::hgraph::TimeDelta argument_06_ = argument_04_;"
        ) > at("bounds_ = ")
    );
}

/// The fixtures of what the run's store holds (CAP-6): the module and its
/// applications.
const STORE: [(&str, &str); 4] = [
    ("demo.store.hgl", include_str!("fixtures/demo.store.hgl")),
    (
        "demo.store.quotes.hgl",
        include_str!("fixtures/demo.store.quotes.hgl"),
    ),
    (
        "demo.store.failing.hgl",
        include_str!("fixtures/demo.store.failing.hgl"),
    ),
    (
        "demo.store.unbuilt.hgl",
        include_str!("fixtures/demo.store.unbuilt.hgl"),
    ),
];

/// CAP-6: every ordinary value is put in the run's store and got back as
/// itself, in a node, where a graph is built and by an application: a
/// struct, a tuple, a dictionary, a set and a delta among them, through the
/// library's natives, whatever schema hgraph has of the value.
#[test]
fn every_ordinary_value_is_put_in_the_store() {
    let emitted = emit_with(&STORE, &hgl_hgraph::runtime::provides);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.store", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    for application in &emitted.output.applications {
        assert!(application.blocked.is_none(), "{}", application.path);
    }
}

/// TIME-8: "Where a function calls itself ... and the key can differ
/// between the calls on the way round ... the call that uses it fails ...
/// as it is evaluated", and "a key handed round unchanged is as fixed as in
/// a function that does not call itself" (CAP-6). Every store operation
/// checks its key as it is evaluated, on every route; attachment checks,
/// earlier, only the keys the node's configuration fixes.
#[test]
fn every_store_operation_checks_its_key_and_attachment_the_fixed_ones() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
const fn save(store: GlobalState, const key: str) { put(store, key, 7) }
const fn middle(store: GlobalState, const name: str) { save(store, name) }
const fn recur(store: GlobalState, depth: i64, const key: str) {
    if depth == 0 { middle(store, key) }
    else { recur(store, depth - 1, key + ".output") }
}
fn both(const key: str, const fixed: str) {
    inject global_state
    when {}
    stop {
        save(global_state, fixed)
        middle(global_state, fixed)
        recur(global_state, 1, key)
        put(global_state, "user.literal", 1)
    }
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let piece = |name: &str| {
        let start = module.find(name).unwrap_or_else(|| panic!("{name}"));
        &module[start..start + module[start..].find("\n}\n").unwrap()]
    };
    // The helper checks its key wherever it is called from.
    assert!(
        piece("void save_hgl(").contains(
            "put_GlobalState_str_V<::hgraph::Int>(store_hgl, ::hglrt::checked_store_key(key_hgl), 7)"
        ),
        "{module}"
    );
    // The store is handed on as it is, and carries no proof.
    assert!(
        piece("void recur_hgl(").contains("middle_hgl(store_hgl, key_hgl)"),
        "{module}"
    );
    assert!(
        piece("void middle_hgl(").contains("save_hgl(store_hgl, name_hgl)"),
        "{module}"
    );
    let node = &module[module.find("namespace n_::both_hgl").unwrap()..];
    assert!(
        node.contains("const ::hglrt::GlobalState global_state_hgl{capability_"),
        "{node}"
    );
    assert!(
        !node.contains("global_state_hgl{capability_00_, true}"),
        "{node}"
    );
    // A literal key is checked at its operation too.
    assert!(
        node.contains("::hglrt::checked_store_key(::hgraph::Str{\"user.literal\"})"),
        "{node}"
    );
    // Attachment checks only the key fixed on every route, once.
    assert_eq!(node.matches("prepare_store_key(").count(), 1, "{node}");
    assert!(node.contains("{ return fixed_hgl; }"), "{node}");
}

/// Where the driver gives the files' names, each statement written outside
/// a test, a constant's value and a handler's condition are preceded by
/// the `#line` of their HGL file and line, so that a failure raised there
/// names it; after each piece the unit numbers its lines as its own again,
/// which a test's statements are told to the test host by.
#[test]
fn a_statement_names_its_hgl_file_and_line() {
    let emitted = emit_named(
        &[
            ("demo.apps.hgl", include_str!("fixtures/demo.apps.hgl")),
            (
                "demo.apps.backtest.hgl",
                include_str!("fixtures/demo.apps.backtest.hgl"),
            ),
        ],
        &hgl_hgraph::runtime::provides,
        true,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let text = |path: &str| {
        &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap()
            .text
    };
    let module = text("modules/mod-demo-apps.cpp");
    let lines: Vec<&str> = module.lines().collect();
    // The graph `seeded`: its `put`, on line 26 of its file, set where it is
    // built (FN-9).
    let put = lines
        .iter()
        .position(|line| line.contains("put_GlobalState_str_V<::hgraph::Int>(global_state_hgl, ::hglrt::checked_store_key(::hgraph::Str{\"limit\"}), limit_hgl)"))
        .expect("the graph's put is written");
    assert_eq!(lines[put - 1], "#line 26 \"demo.apps.hgl\"");
    // After each piece the unit's own numbering again, the line after the
    // directive numbered as it is in the unit.
    for (index, line) in lines.iter().enumerate() {
        if let Some(number) = line
            .strip_prefix("#line ")
            .and_then(|rest| rest.strip_suffix(" \"modules/mod-demo-apps.cpp\""))
        {
            assert_eq!(number.parse::<usize>().unwrap(), index + 2, "{line}");
        }
    }
    assert!(module.contains("\"modules/mod-demo-apps.cpp\""));
    // A test's statements are told to the test host by the unit's lines:
    // none in its body sets an HGL line.
    let test_unit = text("modules/test-mod-demo-apps.cpp");
    let test = test_unit
        .split("void the_store_is_set_where_the_graph_is_built_hgl()")
        .nth(1)
        .unwrap();
    let body = &test[..test.find("\n}\n").unwrap()];
    assert!(!body.contains("#line"), "{body}");
    for &(line, _) in emitted.output.tests[0].statements() {
        assert!(
            test_unit
                .lines()
                .nth(line - 1)
                .unwrap()
                .contains("statement"),
            "line {line} in {test_unit}"
        );
    }
    // An application's store statements and its run statement.
    let application = text("modules/mod-demo-apps-backtest.cpp");
    let lines: Vec<&str> = application.lines().collect();
    let stored = lines
        .iter()
        .position(|line| line.contains("put_GlobalState_str_V"))
        .unwrap();
    assert_eq!(lines[stored - 1], "#line 9 \"demo.apps.backtest.hgl\"");
    let recorded = lines
        .iter()
        .position(|line| line.contains("record_hgl::of_i64_hgl(wiring_"))
        .unwrap();
    assert_eq!(lines[recorded - 1], "#line 12 \"demo.apps.backtest.hgl\"");
    // A constant's value.
    let constant = lines
        .iter()
        .position(|line| line.contains("static const ::hgraph::Int value_ = 2;"))
        .unwrap();
    assert_eq!(lines[constant - 1], "#line 5 \"demo.apps.backtest.hgl\"");
    for mapped in [constant, recorded, stored] {
        assert_eq!(
            lines[mapped + 1],
            format!(
                "#line {} \"modules/mod-demo-apps-backtest.cpp\"",
                mapped + 3
            )
        );
    }
}

/// A node a test writes ahead of itself, an eval's lifted call of a value
/// function (TST-8), sets the HGL lines of its statements; the test's own
/// statements, which it tells the test host by their lines in the unit,
/// are numbered as the unit's again after it.
#[test]
fn a_tests_lines_are_the_units_after_a_node_written_ahead_of_it() {
    let emitted = emit_named(
        &[(
            "demo.ahead.hgl",
            concat!(
                "module demo.ahead\n",
                "const fn scale(value: i64) -> i64 => value * 2\n",
                "test a_failure_after_an_eval_of_a_value_function {\n",
                "    assert eval scale(value: [1]) == [2]\n",
                "    assert scale(1) == 3\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
        true,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-ahead.cpp")
        .unwrap()
        .text;
    let lines: Vec<&str> = unit.lines().collect();
    let test = lines
        .iter()
        .position(|line| *line == "void a_failure_after_an_eval_of_a_value_function_hgl()")
        .unwrap();
    // The node ahead of the test sets an HGL line; the last directive
    // before the test numbers the unit's own lines again, so that the line
    // each statement of the test tells the test host is its line in the
    // unit, which the target recorded the statement at.
    assert!(lines[..test].contains(&"#line 4 \"demo.ahead.hgl\""));
    let last = lines[..test]
        .iter()
        .rposition(|line| line.starts_with("#line "))
        .unwrap();
    assert_eq!(
        lines[last],
        format!("#line {} \"modules/mod-demo-ahead.cpp\"", last + 2)
    );
    assert!(!lines[test..].iter().any(|line| line.starts_with("#line ")));
}

/// A node whose result is a window writes its handlers inside the
/// evaluation that holds what they publish (`windows`), indented, and they
/// set the HGL lines of their statements there too: the unit numbers its
/// own lines again after the node, though it is the module's last
/// declaration, so that a test written after it is told its lines in the
/// unit.
#[test]
fn a_units_lines_are_its_own_again_after_a_window_node() {
    let emitted = emit_named(
        &[(
            "demo.windowed.hgl",
            concat!(
                "module demo.windowed\n",
                "fn collect(reading: i64) -> rolling_window<i64, 3, 2> {\n",
                "    when { return reading }\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
        true,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-windowed.cpp")
        .unwrap()
        .text;
    let lines: Vec<&str> = unit.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.trim_start() == "#line 3 \"demo.windowed.hgl\""),
        "{unit}"
    );
    let last = lines
        .iter()
        .rposition(|line| line.trim_start().starts_with("#line "))
        .unwrap();
    assert_eq!(
        lines[last],
        format!("#line {} \"modules/mod-demo-windowed.cpp\"", last + 2),
        "{unit}"
    );
}

/// An application that needs a form the target does not write yet is
/// written with no entry unit, and says what it lacks.
#[test]
fn an_application_that_needs_what_is_not_written_is_blocked() {
    let emitted = emit_with(
        &[(
            "m.app.hgl",
            concat!(
                "application m.app\n",
                "\n",
                "fn first(values: list<i64>) -> list<i64> {\n",
                "    when { return values }\n",
                "}\n",
                "\n",
                "fn listed() -> list<i64> => first([1, 2])\n",
                "\n",
                "eval listed()\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let application = &emitted.output.applications[0];
    let blocked = application.blocked.as_ref().expect("it is blocked");
    // The first form it reaches, in the entry or in core's `record` of
    // its result.
    assert_eq!(
        blocked.message,
        "the hgraph target does not write a constant connection of `list<i64>` yet"
    );
    assert_eq!(application.source, None);
    assert!(
        emitted
            .output
            .files
            .iter()
            .all(|file| !file.path.starts_with("applications/"))
    );
}

/// CRUN-8, CEVAL-4, hgl-compiler#1429: an application whose result is a
/// dictionary of atomic structs is blocked at its run statement, as a
/// test's eval of one is: its output is core's recording of the result, a
/// trace of it, which takes the struct's own delta for an entry's.
#[test]
fn an_application_of_a_dictionary_of_atomic_structs_is_blocked() {
    for word in ["eval", "run"] {
        let emitted = emit_with(
            &[(
                "m.app.hgl",
                &format!(
                    concat!(
                        "application m.app\n",
                        "struct Fill {{\n",
                        "    quantity: i64\n",
                        "}}\n",
                        "fn fills() -> dict<str, atomic<Fill>> {{\n",
                        "    yield 1s: delta<dict<str, atomic<Fill>>>(updated: [\"a\": Fill(quantity: 1)])\n",
                        "}}\n",
                        "{} fills()\n",
                    ),
                    word
                ),
            )],
            &hgl_hgraph::runtime::provides,
        );
        let application = &emitted.output.applications[0];
        let blocked = application.blocked.as_ref().expect("it is blocked");
        assert_eq!(
            blocked.message,
            "the hgraph target does not write a trace of `dict<str, atomic<Fill>>` yet",
            "{word}"
        );
        assert_eq!(application.source, None, "{word}");
    }
}

/// Lifting and capture (`demo.lifting`): a lifted call whose input binds
/// its parameter's default until it publishes (FN-6, FN-11), an outputless
/// helper lifted to a sink, an eval of a value function (TST-8), captures
/// of a node, a graph and a lifted call with their `.value` and `.error`
/// (ERR-7), a write that stands before a failure (ERR-8), a `?` in a
/// `when` (ERR-5), an error's context and its direct properties on a
/// connection (ERR-4, FN-6).
/// Everything is written, and each test can be run, against the runtime
/// library `hgl` carries.
#[test]
fn lifting_code_is_written() {
    let emitted = emit_with(
        &[(
            "demo.lifting.hgl",
            include_str!("fixtures/demo.lifting.hgl"),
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
    assert!(unit.contains("::hglrt::fn_valid(input_00_) ? ::hgraph::Int{::hglrt::checked_value(input_00_)} : ::hgraph::Int{2}"));
    // ERR-7: a capture is hgraph's `try_except_` of a graph of its own.
    assert!(unit.contains("::hglrt::capture<captured_"));
    // ERR-4, FN-6: a direct property of an error connection is a read
    // node of its own, whose eval reads the payload and applies the
    // part, failing on a read of a null context (ERR-12).
    assert!(unit.contains("out_.set((::hglrt::checked_value(input_)).message);"));
    assert!(unit.contains(
        "out_.set((::hglrt::require_non_null<::hgraph::ErrorContext>((::hglrt::checked_value(input_)).context, ::std::source_location::current())).phase);"
    ));
}

/// A capture whose configuration holds an `f64` is written (ERR-7): every
/// boundary is a node of its own, hgraph's `compiled::try_except_`, which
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
        &[("demo.nested.hgl", include_str!("fixtures/demo.nested.hgl"))],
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
/// part yet is reported by name, and nothing is miswritten: a list of
/// sets, a dictionary of lists, a dictionary of structs and a tuple of
/// a set. A tuple child of a list is now read in a hook (TIME-1).
#[test]
fn nested_forms_not_written_yet_are_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Quote {\n",
            "    bid: i64\n",
            "}\n",
            "fn sets(values: list<set<i64>>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "fn lists(book: dict<str, list<i64>>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "fn quotes(book: dict<str, Quote>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "fn tagged(tag: tuple<set<i64>, i64>) -> i64 {\n",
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
            "m.hgl:5:9 the hgraph target does not write a temporal value of `list<set<i64>>` yet",
            "m.hgl:8:10 the hgraph target does not write a temporal value of `dict<str, list<i64>>` yet",
            "m.hgl:11:11 the hgraph target does not write a temporal value of `dict<str, Quote>` yet",
            "m.hgl:14:11 the hgraph target does not write a temporal value of `tuple<set<i64>, i64>` yet",
        ]
    );
}

/// TYPE-14, TYPE-15: a nullable of a bundled struct whose fields (at any
/// depth) are scalars, enums, optional scalars or enums, nested structs or
/// atomic structs is held whole, hgraph's `TS<Optional<S>>`, a published null
/// among its publications (#965, #1234). One whose struct holds an optional
/// struct field or a list field (at any depth, including behind an atomic
/// field) is reported.
#[test]
fn a_nullable_struct_is_held_whole_and_one_with_a_list_field_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Quote {\n",
            "    amount: i64\n",
            "}\n",
            "struct Tagged {\n",
            "    amount: i64\n",
            "    tag: i64?\n",
            "}\n",
            "struct Nested {\n",
            "    id: i64\n",
            "    tagged: Tagged\n",
            "}\n",
            "struct Wrapped {\n",
            "    quote: atomic<Quote>\n",
            "    size: i64\n",
            "}\n",
            "struct MaybeInner {\n",
            "    inner: Quote?\n",
            "}\n",
            "struct Listed {\n",
            "    items: list<i64>\n",
            "}\n",
            "struct NestedListed {\n",
            "    listed: Listed\n",
            "}\n",
            "struct AtomicListed {\n",
            "    listed: atomic<Listed>\n",
            "}\n",
            "fn hold(value: Quote?) -> Quote? => value\n",
            "fn held(value: Tagged?) -> Tagged? => value\n",
            "fn nested(value: Nested?) -> Nested? => value\n",
            "fn wrapped(value: Wrapped?) -> Wrapped? => value\n",
            "fn maybe_inner(value: MaybeInner?) -> MaybeInner? => value\n",
            "fn listed(value: Listed?) -> Listed? => value\n",
            "fn nested_listed(value: NestedListed?) -> NestedListed? => value\n",
            "fn atomic_listed(value: AtomicListed?) -> AtomicListed? => value\n",
            "fn make(value: i64) -> Quote {\n",
            "    when { return Quote(amount: value) }\n",
            "}\n",
            "fn widen(value: i64) -> Quote? => hold(make(value))\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:33:16 the hgraph target does not write a temporal value of `MaybeInner?` yet",
            "m.hgl:34:11 the hgraph target does not write a temporal value of `Listed?` yet",
            "m.hgl:35:18 the hgraph target does not write a temporal value of `NestedListed?` yet",
            "m.hgl:36:18 the hgraph target does not write a temporal value of `AtomicListed?` yet",
            "m.hgl:40:40 the hgraph target does not write a connection of `Quote` where `Quote?` is expected yet",
        ],
    );
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for name in ["Quote", "Tagged", "Nested", "Wrapped"] {
        assert!(
            unit.contains(&format!(
                "::hgraph::TS<::hgraph::Optional<::hgl::m_hgl::m_::{name}_hgl>>"
            )),
            "missing TS<Optional<{name}>> in:\n{unit}"
        );
    }
}

/// TYPE-14: shared nested structs in a nullable struct are memoized by
/// concrete type so repeated occurrences do not trigger exponential revisits
/// (#1234).
#[test]
fn a_nullable_struct_with_shared_nested_fields_is_memoized() {
    let mut source = String::from("module m\nstruct Level0 {\n    v: i64\n    tag: i64?\n}\n");
    for level in 1..=8 {
        let prev = level - 1;
        source.push_str(&format!(
            "struct Level{level} {{\n    a: Level{prev}\n    b: Level{prev}\n    c: Level{prev}\n    d: Level{prev}\n    e: Level{prev}\n    f: Level{prev}\n}}\n"
        ));
    }
    source.push_str("fn hold(value: Level8?) -> Level8? => value\n");
    let emitted = emit(&[("m.hgl", &source)]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hgraph::TS<::hgraph::Optional<::hgl::m_hgl::m_::Level8_hgl>>"),
        "{unit}"
    );
}

/// TYPE-14: a dictionary's value that is a nullable of a scalar or an
/// enum is its own form (`nullables`), hgraph's `TS<Optional<T>>` in the
/// dictionary's `TSD`, as a list's nullable member's is: the dictionary
/// of nullables is written whole, passed through a node and its eval
/// compared, and none of its tests is blocked.
#[test]
fn a_nullable_dictionary_value_is_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "enum Side { buy, sell }\n",
                "\n",
                "fn pass_dict(a: dict<str, i64?>) -> dict<str, i64?> => a\n",
                "\n",
                "fn pass_enums(a: dict<str, Side?>) -> dict<str, Side?> => a\n",
                "\n",
                "test dict_of_nullable {\n",
                "    assert eval pass_dict(a: [[\"x\": 1, \"y\": null]]) == [[\"x\": 1, \"y\": null]]\n",
                "}\n",
                "\n",
                "test enum_of_nullable {\n",
                "    assert eval pass_enums(a: [[\"x\": Side.buy, \"y\": null]]) == [[\"x\": Side.buy, \"y\": null]]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    for written in [
        "::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>",
        "::hgraph::TSD<::hgraph::Str, ::hgraph::TS<::hgraph::Optional<::hgl::m_hgl::m_::Side_hgl>>>",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
}

/// TYPE-9, TYPE-16, hgl-compiler#1224: a dictionary of atomic structs is
/// hgraph's `TSD` of each struct's `TS<S>`, whose delta holds each entry's
/// struct whole (`dict_delta<K, S, S>`), and none of its tests is blocked.
#[test]
fn a_dictionary_of_atomic_structs_is_written() {
    let emitted = emit_with(
        &[(
            "demo.atomic_struct_dict.hgl",
            include_str!("fixtures/demo.atomic_struct_dict.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-atomic_struct_dict.cpp")
        .unwrap()
        .text;
    // TIME-7: netted writes only deltas. Retain staging for the whole
    // atomic dictionary shape until all write orders are safe (#1812).
    assert!(unit.contains("::hglrt::KeyedEvaluation<"), "{unit}");
    let fill = "::hgl::demo_hgl::atomic_struct_dict_hgl::m_::Fill_hgl";
    for written in [
        format!("::hgraph::TSD<::hgraph::Str, ::hgraph::TS<{fill}>>"),
        format!("::hgraph::TSD<::hgraph::Str, ::hgraph::TSD<::hgraph::Str, ::hgraph::TS<{fill}>>>"),
        format!("::hglrt::dict_delta<::hgraph::Str, {fill}, {fill}>"),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
}

/// TIME-7, END-4, SET-1: nested dictionaries need staging for withdraw
/// and restore (#1070). Top-level atomic dictionaries need it across
/// handlers for invalidation and mixed writes (hgraph#2198, hgraph#2199).
#[test]
fn nested_and_atomic_dictionary_writes_stay_staged() {
    for (entry, first, last) in [
        ("dict<i64, i64>", "out = [1: []]", "[2: []]"),
        ("dict<i64, atomic<Fill>>", "out = [1: []]", "[2: []]"),
        ("atomic<Fill>", "invalidate(out)", "{:}"),
        (
            "atomic<Fill>",
            "out = {:}",
            "delta<dict<i64, atomic<Fill>>>(updated: [1: Fill(quantity: step)])",
        ),
    ] {
        let source = format!(
            r#"module m
struct Fill {{
    quantity: i64
}}

export fn restore(step: i64) -> dict<i64, {entry}> {{
    inject out
    when {{ {first} }}
    when {{ return {last} }}
}}
"#
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, Vec::<String>::new());
        let unit = &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == "modules/mod-m.cpp")
            .unwrap()
            .text;
        assert!(unit.contains("::hglrt::KeyedEvaluation<"), "{unit}");
    }
}

/// TIME-7 (hgl-compiler#1822): staging counts the potential writes along one
/// path through the selected handlers, mutually exclusive ones included. A
/// whole read of a dictionary `out` in a condition or a body writes
/// directly; one confined to `stop` leaves staging in place. Each read is
/// written as `::hglrt::keyed_value(out_)`, the `stop` one too.
#[test]
fn a_whole_dictionary_read_in_evaluation_alone_writes_directly() {
    for (read, staged) in [
        ("", true),
        ("when valid(out) && seen(out) { return [4: []] }\n", false),
        ("when step > 1 { let seen = out }\n", false),
        ("stop { let seen = out }\n", true),
    ] {
        let source = format!(
            r#"module m
const fn seen(values: dict<i64, dict<i64, i64>>) -> bool => true
export fn restore(step: i64) -> dict<i64, dict<i64, i64>> {{
    inject out
    when step > 0 {{ out = [1: []] }}
    when step <= 0 {{ return [2: []] }}
    {read}}}
"#
        );
        let unit = keyed_unit(&source, read);
        assert_eq!(
            unit.contains("::hglrt::KeyedEvaluation<"),
            staged,
            "{read}\n{unit}"
        );
        assert_eq!(
            unit.contains("::hglrt::keyed_value(out_)"),
            !read.is_empty(),
            "{read}\n{unit}"
        );
    }
}

/// TIME-7 (hgl-compiler#1822): a `return` ends its path, so handlers that
/// each only return write at most once and stay direct, where a handler
/// that assigns `out` and may continue makes two.
#[test]
fn handlers_that_only_return_write_directly() {
    for (first, staged) in [("return [1: []]", false), ("out = [1: []]", true)] {
        let source = format!(
            r#"module m
export fn restore(step: i64) -> dict<i64, dict<i64, i64>> {{
    inject out
    when step > 0 {{ {first} }}
    when step <= 0 {{ return [2: []] }}
}}
"#
        );
        let unit = keyed_unit(&source, first);
        assert_eq!(
            unit.contains("::hglrt::KeyedEvaluation<"),
            staged,
            "{first}\n{unit}"
        );
    }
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

/// TIME-7 (hgl-compiler#1822): a set `out` read whole is not yet written on
/// hgraph, in a condition, a body or `stop`; analysis accepts each.
#[test]
fn a_whole_set_read_of_out_is_reported() {
    for read in [
        "when valid(out) && seen(out) { return [2] }\n",
        "when step > 1 { let seen = out }\n",
        "stop { let seen = out }\n",
    ] {
        let source = format!(
            r#"module m
const fn seen(values: set<i64>) -> bool => true
export fn grow(step: i64) -> set<i64> {{
    inject out
    when step > 0 {{ return [1] }}
    {read}}}
"#
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported.len(), 1, "{read}: {:?}", emitted.reported);
        assert!(
            emitted.reported[0].ends_with("the hgraph target does not write a read of `out` yet"),
            "{read}: {:?}",
            emitted.reported
        );
    }
}

/// TST-5, hgl-compiler#1429: a trace of a dictionary of atomic structs, an
/// eval's recording of one, one written out and one replayed, is reported:
/// a trace is of the C++ type, whose library delta is the struct's own,
/// where an entry's is the whole struct (TYPE-16).
#[test]
fn a_trace_of_a_dictionary_of_atomic_structs_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Fill {\n",
                "    quantity: i64\n",
                "}\n",
                "fn by_key(fill: atomic<Fill>) -> dict<str, atomic<Fill>> {\n",
                "    when { return delta<dict<str, atomic<Fill>>>(updated: [\"a\": fill]) }\n",
                "}\n",
                "fn count(fills: dict<str, atomic<Fill>>) -> i64 {\n",
                "    when { return 1 }\n",
                "}\n",
                "test recorded {\n",
                "    assert eval by_key(fill: [Fill(quantity: 1)]) == eval by_key(fill: [Fill(quantity: 1)])\n",
                "}\n",
                "test written {\n",
                "    assert eval by_key(fill: [Fill(quantity: 1)]) == [\n",
                "        delta<dict<str, atomic<Fill>>>(updated: [\"a\": Fill(quantity: 1)]),\n",
                "    ]\n",
                "}\n",
                "test replayed {\n",
                "    assert eval count(fills: [delta<dict<str, atomic<Fill>>>(updated: [\"a\": Fill(quantity: 1)])]) == [1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let declined = "the hgraph target does not write a trace of `dict<str, atomic<Fill>>` yet";
    assert_eq!(
        emitted.blocked("recorded"),
        Some(format!("m.hgl:12:12 {declined}"))
    );
    assert_eq!(
        emitted.blocked("written"),
        Some(format!("m.hgl:15:12 {declined}"))
    );
    assert_eq!(
        emitted.blocked("replayed"),
        Some(format!("m.hgl:20:30 {declined}"))
    );
}

/// The temporal forms of a list and of a tuple (`lists`): published whole
/// and by delta, read whole and by child, a child wired, a list replayed
/// and recorded, and the value an eval's result holds kept for a cell
/// written whole (TST-5).
#[test]
fn list_code_is_written() {
    let emitted = emit_with(
        &[("demo.lists.hgl", include_str!("fixtures/demo.lists.hgl"))],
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
        &[("demo.timing.hgl", include_str!("fixtures/demo.timing.hgl"))],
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

/// The temporal form of a set and of a dictionary (TYPE-9): each
/// published whole and as a delta (TIME-7), read whole and by its delta
/// (TIME-1, END-3), `all_valid` of a dictionary (TIME-9), invalidation
/// (END-4), a lifted call given one whole, and their traces, a cell
/// written whole among them (TST-5, TST-9). Everything is written, and
/// each test can be run.
#[test]
fn keyed_temporal_code_is_written() {
    let emitted = emit_with(
        &[("demo.keyed.hgl", include_str!("fixtures/demo.keyed.hgl"))],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.keyed", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    // CEVAL-1: core's `replay` of a set is a source whose body yields the
    // set's delta, which the set's form publishes as that change (TIME-7).
    let core = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-core.cpp")
        .unwrap()
        .text;
    assert!(
        core.contains("using yielded_type_ = ::hglrt::Yielded<::hglrt::set_delta<::hgraph::Int>>;"),
        "{core}"
    );
}

/// An unsupported dictionary key blocks what reaches it. A guarded direct
/// nested entry read, a constant set and a graph connection to a dictionary
/// child are written (TIME-1, FN-3, EXPR-7).
#[test]
fn a_keyed_form_not_written_yet_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "enum Side { buy, sell }\n",
                "\n",
                "fn sides(values: dict<Side, i64>) -> i64 {\n",
                "    when { return 1 }\n",
                "}\n",
                "\n",
                "fn constant_members() -> set<i64> => [1, 2]\n",
                "\n",
                "fn entry_a(book: dict<str, dict<str, i64>>) -> i64 {\n",
                "    when { if valid(book[\"A\"][\"B\"]) { return book[\"A\"][\"B\"] } }\n",
                "}\n",
                "\n",
                "fn child_a(book: dict<str, i64>) -> i64 => book[\"A\"]\n",
                "\n",
                "test enum_keys {\n",
                "    assert eval sides(values: [[Side.buy: 1]]) == [1]\n",
                "}\n",
                "\n",
                "test a_constant_set {\n",
                "    assert eval constant_members() == [[1, 2]]\n",
                "}\n",
                "\n",
                "test an_entry_of_an_entry {\n",
                "    assert eval entry_a(book: [[\"A\": [\"B\": 1]]]) == [1]\n",
                "}\n",
                "\n",
                "test a_child_in_a_graph {\n",
                "    assert eval child_a(book: [[\"A\": 1]]) == [1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(
        emitted.blocked("enum_keys").as_deref(),
        Some(
            "m.hgl:18:31 the hgraph target does not write a temporal value of `dict<Side, i64>` yet"
        )
    );
    assert_eq!(emitted.blocked("a_constant_set"), None);
    assert_eq!(emitted.blocked("an_entry_of_an_entry"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::checked_whole(::hglrt::keyed_child(::hglrt::keyed_child(book_hgl,"),
        "{unit}"
    );
    assert_eq!(emitted.blocked("a_child_in_a_graph"), None);
}

/// Nested output reads are not input children: both a named key and a key
/// selected at runtime retain the unsupported output-read report (ERR-6).
#[test]
fn nested_dictionary_reads_of_out_are_reported() {
    for read in ["out[\"A\"][\"B\"]", "out[\"A\"][key]"] {
        let source = format!(
            concat!(
                "module m\n",
                "fn output(key: str) -> dict<str, dict<str, i64>> {{\n",
                "    inject out\n",
                "    when valid(key) {{\n",
                "        if valid(out) && {read} == 1 {{ return [\"A\": [\"B\": 2]] }}\n",
                "        return [\"A\": [\"B\": 1]]\n",
                "    }}\n",
                "}}\n",
                "test output_read {{\n",
                "    assert eval output(key: [\"B\"]) == [[\"A\": [\"B\": 1]]]\n",
                "}}\n",
            ),
            read = read,
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported.len(), 1, "{read}: {:?}", emitted.reported);
        assert!(
            emitted.reported[0].ends_with("the hgraph target does not write a read of `out` yet"),
            "{read}: {:?}",
            emitted.reported
        );
    }
}

/// TIME-7: "`inject out` exposes that same result for reads". A
/// dictionary result is read whole as a dictionary input is, and a list
/// result as a list input is (TIME-1); neither is reported
/// (hgl-compiler#1223).
#[test]
fn a_dictionary_or_list_out_is_read_whole() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn net(key: str, quantity: i64) -> dict<str, i64> {\n",
                "    inject out\n",
                "    when {\n",
                "        var held: i64 = 0\n",
                "        if valid(out) { held = get(out, key, 0) }\n",
                "        return delta<dict<str, i64>>(updated: [key: held + quantity])\n",
                "    }\n",
                "}\n",
                "fn grown(value: i64) -> list<i64> {\n",
                "    inject out\n",
                "    when {\n",
                "        if !valid(out) { return [value] }\n",
                "        var all: list<i64> = out\n",
                "        append(all, value)\n",
                "        return all\n",
                "    }\n",
                "}\n",
                "test a_dictionary_out {\n",
                "    assert eval net(key: [\"a\", \"a\"], quantity: [1, 2]) == [[\"a\": 1], [\"a\": 3]]\n",
                "}\n",
                "test a_list_out { assert eval grown(value: [1, 2]) == [[1], [1, 2]] }\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("a_dictionary_out"), None);
    assert_eq!(emitted.blocked("a_list_out"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(unit.contains("::hglrt::keyed_value(out_)"), "{unit}");
    assert!(unit.contains("::hglrt::checked_whole(out_)"), "{unit}");
}

/// TIME-1: an entry or an element of `out` is a child endpoint, read
/// under its own admission. It is not written as an index of `out` read
/// whole, and stays reported.
#[test]
fn an_entry_or_element_of_a_collection_out_is_reported() {
    for (result, read, value) in [
        ("dict<str, i64>", "out[\"A\"]", "[\"A\": 1]"),
        ("list<i64>", "out[0]", "[1]"),
    ] {
        let source = format!(
            concat!(
                "module m\n",
                "fn output(key: str) -> {result} {{\n",
                "    inject out\n",
                "    when valid(key) {{\n",
                "        if valid(out) && {read} == 2 {{ return {value} }}\n",
                "        return {value}\n",
                "    }}\n",
                "}}\n",
                "test output_read {{\n",
                "    assert eval output(key: [\"B\"]) == [{value}]\n",
                "}}\n",
            ),
            result = result,
            read = read,
            value = value,
        );
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported.len(), 1, "{read}: {:?}", emitted.reported);
        assert!(
            emitted.reported[0].ends_with("the hgraph target does not write a read of `out` yet"),
            "{read}: {:?}",
            emitted.reported
        );
    }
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
        core.contains("::hgraph::wire<::hgl::core_hgl::m_::n_::i_::record_hgl::of_i64_hgl::impl_>"),
        "{core}"
    );
}

/// EXPR-6 and ERR-12: a composed Boolean cannot guard the read of a
/// nullable connection wired as an independent dependency.
#[test]
fn a_composed_nullable_guard_declines_the_independent_read() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            r#"module m
fn both(x: i64?) -> bool => x != null && x > 3
fn either(x: i64?) -> bool => x == null || x > 3
fn chained(enabled: bool, x: i64?) -> bool => enabled && null != x && x > 3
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
    for (test, operator) in [
        ("and_chain", "&&"),
        ("or_chain", "||"),
        ("pack_chain", "&&"),
        ("grouped_and", "&&"),
        ("grouped_or", "||"),
    ] {
        let blocked = emitted
            .blocked(test)
            .expect("nullable graph guard is declined");
        assert!(
            blocked.ends_with(&format!(
                "the hgraph target does not write a nullable payload read guarded by a composed `{operator}` yet"
            )),
            "{blocked}"
        );
    }
    for test in [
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

/// TYPE-14, TYPE-15 and OPS-2: `==` and `!=` of two connections of one
/// nullable type, written in a graph, are the lifted `eq_<T>` and `ne_<T>`
/// (FN-6): `::hglrt::CompareNullable` compares them whole on each
/// publication of either, and nothing is raised. The test that reaches
/// them is run.
#[test]
fn two_nullable_connections_compare_whole_in_a_graph() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn same(a: i64?, b: i64?) -> bool => a == b\n",
                "fn other(a: i64?, b: i64?) -> bool => a != b\n",
                "\n",
                "test nullable_is_whole {\n",
                "    assert eval same(a: [1, null, null], b: [1, _, null]) == [true, false, true]\n",
                "    assert eval other(a: [1, null, null], b: [1, _, null]) == [false, true, false]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("nullable_is_whole"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let schema = "::hgraph::TS<::hgraph::Optional<::hgraph::Int>>";
    assert!(
        unit.contains(&format!(
            "::hgraph::wire<::hglrt::CompareNullable<{schema}, true>>(wiring_, a_hgl, b_hgl)"
        )),
        "{unit}"
    );
    assert!(
        unit.contains(&format!(
            "::hgraph::wire<::hglrt::CompareNullable<{schema}, false>>(wiring_, a_hgl, b_hgl)"
        )),
        "{unit}"
    );
}

/// TYPE-14, TYPE-15 and OPS-2 (#1777): a graph input of `tuple<i64, i64>?`
/// is one endpoint, `TS<Optional<std::tuple<...>>>`; its test against null
/// is `::hglrt::CompareNull` and two of them compare whole. The tests that
/// reach them are run, and each trace cell of the nullable tuple is written
/// whole, as a nullable struct's is (TST-5).
#[test]
fn a_nullable_tuple_connection_is_one_endpoint_in_a_graph() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn present(x: tuple<i64, i64>?) -> bool => x != null\n",
                "fn same(a: tuple<i64, i64>?, b: tuple<i64, i64>?) -> bool => a == b\n",
                "\n",
                "test whole_tuple_or_null {\n",
                "    let some: tuple<i64, i64>? = (1, 2)\n",
                "    assert eval present(x: [some, null]) == [true, false]\n",
                "    assert eval same(a: [some, null], b: [some, some]) == [true, false]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("whole_tuple_or_null"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let payload = "::std::tuple<::hgraph::Int, ::hgraph::Int>";
    let schema = format!("::hgraph::TS<::hgraph::Optional<{payload}>>");
    for written in [
        format!("::hgraph::wire<::hglrt::CompareNull<{schema}, false>>(wiring_, x_hgl)"),
        format!("::hgraph::wire<::hglrt::CompareNullable<{schema}, true>>(wiring_, a_hgl, b_hgl)"),
        format!(
            "::hglrt::testing::Cell<::std::optional<{payload}>>{{::hglrt::testing::Whole<::std::optional<{payload}>>"
        ),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
}

/// TYPE-14, TYPE-16 (#1777): a nullable tuple with a collection position,
/// whose delta the held value cannot take, one of an empty tuple (#1173),
/// one with a struct position that has no bundle, an atomic position or a
/// `timezone?` or `zoned_time?` position, a
/// connection of a tuple given where its `T?` is expected (hgraph widens a
/// `TS` alone), and a delta of a nullable tuple a declaration publishes,
/// `yield`ed, returned or written as a trace cell, are reported, not written.
/// So is one returned by an instance of a user's generic function, which a
/// capture reaches: only core's `replay` is exempt, whose cells are whole
/// or null (TIME-7, ERR-7).
#[test]
fn a_nullable_tuple_the_target_cannot_hold_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Empty {}\n",
                "struct Plain {\n",
                "    a: i64\n",
                "}\n",
                "fn listed(x: tuple<list<i64>, i64>?) -> bool => x != null\n",
                "fn empty(x: tuple<>?) -> bool => x != null\n",
                "fn unbundled(x: tuple<Empty, i64>?) -> bool => x != null\n",
                "fn wrapped(x: tuple<atomic<Plain>, i64>?) -> bool => x != null\n",
                "fn widen(x: tuple<i64, i64>) -> tuple<i64, i64>? => x\n",
                "fn present(x: tuple<i64, i64>?) -> bool => x != null\n",
                "fn drive() -> tuple<i64, i64>? {\n",
                "    let change: delta<tuple<i64, i64>> = (null, 5)\n",
                "    yield 0s: (1, 2)\n",
                "    yield 1s: change\n",
                "}\n",
                "fn give(x: i64) -> tuple<i64, i64>? {\n",
                "    when {\n",
                "        let change: delta<tuple<i64, i64>> = (null, x)\n",
                "        return change\n",
                "    }\n",
                "}\n",
                "test a_delta_cell {\n",
                "    let some: tuple<i64, i64>? = (1, 2)\n",
                "    let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "    assert eval present(x: [some, d]) == [true, true]\n",
                "}\n",
                "fn gives<T>(x: T) -> tuple<i64, i64>? {\n",
                "    when modified(x) {\n",
                "        let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "        return d\n",
                "    }\n",
                "}\n",
                "fn caught(x: i64) -> tuple<i64, i64>? {\n",
                "    let seen = capture(gives, x)\n",
                "    return seen.value\n",
                "}\n",
                "fn zoned(x: tuple<timezone?, i64>?) -> i64 => if x != null { x[1] } else { 0 }\n",
                "fn timed(x: tuple<zoned_time?, i64>?) -> bool => x != null\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let mut reported = emitted.reported.clone();
    reported.sort();
    assert_eq!(
        reported,
        vec![
            "m.hgl:10:53 the hgraph target does not write a connection of `tuple<i64, i64>` where `tuple<i64, i64>?` is expected yet",
            "m.hgl:15:15 the hgraph target does not write a delta published to `tuple<i64, i64>?` yet",
            "m.hgl:20:16 the hgraph target does not write a delta published to `tuple<i64, i64>?` yet",
            "m.hgl:26:35 the hgraph target does not write a delta published to `tuple<i64, i64>?` yet",
            "m.hgl:31:16 the hgraph target does not write a delta published to `tuple<i64, i64>?` yet",
            "m.hgl:38:10 the hgraph target does not write a temporal value of `tuple<timezone?, i64>?` yet",
            "m.hgl:39:10 the hgraph target does not write a temporal value of `tuple<zoned_time?, i64>?` yet",
            "m.hgl:6:11 the hgraph target does not write a temporal value of `tuple<list<i64>, i64>?` yet",
            "m.hgl:7:10 the hgraph target does not write a temporal value of `tuple<>?` yet",
            "m.hgl:8:14 the hgraph target does not write a temporal value of `tuple<Empty, i64>?` yet",
            "m.hgl:9:12 the hgraph target does not write a temporal value of `tuple<atomic<Plain>, i64>?` yet",
        ]
    );
}

/// TIME-7, TYPE-16, ERR-7 (#1777): a delta that reaches a nullable tuple
/// inside another value, a tuple's position or a list's element, is
/// reported where it is returned, yielded or written as a trace cell, and a
/// capture of the node that returns one is not written to fail on a valid
/// write. A whole value of such a type, and a null, are written.
#[test]
fn a_delta_into_a_nested_nullable_tuple_is_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn outer(x: i64) -> tuple<tuple<i64, i64>?, i64> {\n",
                "    when modified(x) {\n",
                "        let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "        let o: delta<tuple<tuple<i64, i64>?, i64>> = (delta<tuple<i64, i64>?>(value: d), null)\n",
                "        return o\n",
                "    }\n",
                "}\n",
                "fn caught(x: i64) -> tuple<tuple<i64, i64>?, i64> {\n",
                "    let seen = capture(outer, x)\n",
                "    return seen.value\n",
                "}\n",
                "fn listed(x: i64) -> list<tuple<tuple<i64, i64>?, i64>> {\n",
                "    when modified(x) {\n",
                "        let d: delta<tuple<i64, i64>> = (null, x)\n",
                "        let o: delta<tuple<tuple<i64, i64>?, i64>> = (delta<tuple<i64, i64>?>(value: d), null)\n",
                "        return delta<list<tuple<tuple<i64, i64>?, i64>>>(updated: [0: o])\n",
                "    }\n",
                "}\n",
                "fn drive() -> tuple<tuple<i64, i64>?, i64> {\n",
                "    let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "    let o: delta<tuple<tuple<i64, i64>?, i64>> = (delta<tuple<i64, i64>?>(value: d), null)\n",
                "    yield 0s: ((1, 2), 3)\n",
                "    yield 1s: o\n",
                "}\n",
                "fn whole(x: tuple<tuple<i64, i64>?, i64>) -> tuple<tuple<i64, i64>?, i64> => x\n",
                "test cells {\n",
                "    let some: tuple<tuple<i64, i64>?, i64> = ((1, 2), 3)\n",
                "    let none: tuple<tuple<i64, i64>?, i64> = (null, 3)\n",
                "    let d: delta<tuple<i64, i64>> = (null, 5)\n",
                "    let o: delta<tuple<tuple<i64, i64>?, i64>> = (delta<tuple<i64, i64>?>(value: d), null)\n",
                "    assert eval whole(x: [some, o]) == [some, some]\n",
                "}\n",
                "test whole_values {\n",
                "    let some: tuple<tuple<i64, i64>?, i64> = ((1, 2), 3)\n",
                "    let none: tuple<tuple<i64, i64>?, i64> = (null, 3)\n",
                "    assert eval whole(x: [some, none]) == [some, none]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    let mut reported = emitted.reported.clone();
    reported.sort();
    assert_eq!(
        reported,
        vec![
            "m.hgl:17:16 the hgraph target does not write a delta published to `list<tuple<tuple<i64, i64>?, i64>>` yet",
            "m.hgl:24:15 the hgraph target does not write a delta published to `tuple<tuple<i64, i64>?, i64>` yet",
            "m.hgl:32:33 the hgraph target does not write a delta published to `tuple<tuple<i64, i64>?, i64>` yet",
            "m.hgl:6:16 the hgraph target does not write a delta published to `tuple<tuple<i64, i64>?, i64>` yet",
        ]
    );
    assert_eq!(emitted.blocked("whole_values"), None);
    assert!(emitted.blocked("cells").is_some());
}

/// OPS-2, TST-1 (#1777): two connections of a nullable tuple whose position
/// has an equality the program declares compare by it in a graph, `==` and
/// `!=`: `CompareNullable` takes a struct beside the graph's nodes whose
/// `same` is the comparison value code writes. One with no declared part
/// compares by C++'s `==`.
#[test]
fn a_nullable_tuple_compares_by_its_positions_selected_equality_in_a_graph() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Grade {\n",
                "    label: str\n",
                "    rank: i64\n",
                "}\n",
                "impl const fn eq_(lhs: Grade, rhs: Grade) -> bool => lhs.rank == rhs.rank\n",
                "fn same(a: tuple<Grade, i64>?, b: tuple<Grade, i64>?) -> bool => a == b\n",
                "fn other(a: tuple<Grade, i64>?, b: tuple<Grade, i64>?) -> bool => a != b\n",
                "fn plain(a: tuple<i64, i64>?, b: tuple<i64, i64>?) -> bool => a == b\n",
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
    let plain = "::hgraph::TS<::hgraph::Optional<::std::tuple<::hgraph::Int, ::hgraph::Int>>>";
    for written in [
        "::hglrt::CompareNullable<".to_string(),
        ", true, equal_".to_string(),
        ", false, equal_".to_string(),
        "static bool same(const ::std::optional<::std::tuple<".to_string(),
        format!("::hglrt::CompareNullable<{plain}, true>>(wiring_, a_hgl, b_hgl)"),
    ] {
        assert!(unit.contains(&written), "{written} in\n{unit}");
    }
}

/// TYPE-14: a connection of T is one of `T?` where one is taken, through
/// hgraph's own widening of its port (`Port::as`): given to a node's input,
/// returned as a graph's result, and given to a `ref` parameter of `T?`,
/// whose `REF` input designates the widened view (FN-16).
#[test]
fn a_connection_of_t_is_widened_where_a_nullable_is_taken() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "fn shown(x: i64?) -> bool {\n",
                "    when { return valid(x) }\n",
                "}\n",
                "\n",
                "fn widened(x: i64) -> bool => shown(x)\n",
                "\n",
                "fn widened_result(x: i64) -> i64? => x\n",
                "\n",
                "fn pick(flag: bool, ref low: i64?) -> ref i64? {\n",
                "    when modified(flag) { return low }\n",
                "}\n",
                "\n",
                "fn picked(flag: bool, low: i64) -> i64? => pick(flag, low)\n",
                "\n",
                "test widens {\n",
                "    assert eval widened(x: [1]) == [true]\n",
                "    assert eval widened_result(x: [1]) == [1]\n",
                "}\n",
                "\n",
                "test designates {\n",
                "    assert eval picked(flag: [true], low: [1]) == [1]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("widens"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains(
            "const auto port_00_ = (x_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();"
        ) && unit.contains("::hgl::m_hgl::m_::w_::shown_hgl(wiring_, port_00_)"),
        "{unit}"
    );
    assert!(
        unit.contains("return (x_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();"),
        "{unit}"
    );
    assert_eq!(emitted.blocked("designates"), None);
    assert!(
        unit.contains(
            "const auto port_00_ = (low_hgl).as<::hgraph::TS<::hgraph::Optional<::hgraph::Int>>>();"
        ) && unit.contains("::hgl::m_hgl::m_::w_::pick_hgl(wiring_, flag_hgl, port_00_)"),
        "{unit}"
    );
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
                "fn first(values: set<list<i64>>) -> i64 {\n",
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
                "    assert eval first(values: [[[1, 2]]]) == [1]\n",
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
            "m.hgl:18:31 the hgraph target does not write a temporal value of `set<list<i64>>` yet"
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
            "            co_yield yielded_type_{every_hgl, 1};\n",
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
            .find(|line| line.contains("format_text_") && line.contains("out_.set("))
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

/// A temporal call that leaves out `const` parameters (UNIT-8): where
/// more than one default may fail, each is held in the order of the
/// parameters (EXPR-2). Defaults may use their own statement blocks, and
/// lifting binds defaults as configuration where the graph is built (FN-6).
#[test]
fn a_temporal_calls_defaults_are_held_in_order() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn one() -> i64 => 1\n",
                "\n",
                "fn scaled(value: i64, const by: i64 = one(), const plus: i64 = one()) -> i64 {\n",
                "    when { return value * by + plus }\n",
                "}\n",
                "\n",
                "fn twice(value: i64) -> i64 => scaled(value)\n",
                "\n",
                "fn blocky(value: i64, const by: i64 = {\n",
                "    let b = 2\n",
                "    b + 1\n",
                "}) -> i64 {\n",
                "    when { return value * by }\n",
                "}\n",
                "\n",
                "fn with_block(value: i64) -> i64 => blocky(value)\n",
                "\n",
                "const fn add(a: i64, b: i64 = 1) -> i64 => a + b\n",
                "\n",
                "fn lifted_default(value: i64) -> i64 => add(value)\n",
                "\n",
                "test ordered {\n",
                "    assert eval twice(value: [1]) == [2]\n",
                "}\n",
                "\n",
                "test block {\n",
                "    assert eval with_block(value: [1]) == [3]\n",
                "}\n",
                "\n",
                "test lifted {\n",
                "    assert eval lifted_default(value: [1]) == [2]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("ordered"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // Both defaults call `one`, and each may fail: each is held, `by`
    // before `plus`, before the wiring function is called.
    let twice = unit
        .split("namespace n_::twice_hgl")
        .nth(1)
        .expect("the graph `twice`");
    assert!(
        twice.contains(
            "const auto argument_00_ = value_hgl;\n        const ::hgraph::Int argument_01_ = ::hgl::m_hgl::m_::one_hgl();\n        const ::hgraph::Int argument_02_ = ::hgl::m_hgl::m_::one_hgl();\n        return ::hgl::m_hgl::m_::w_::scaled_hgl(wiring_, argument_00_, argument_01_, argument_02_);"
        ),
        "{twice}"
    );
    assert_eq!(emitted.blocked("block"), None);
    // The lifting family's (`a_lifted_calls_omitted_defaults_are_configuration`).
    assert_eq!(emitted.blocked("lifted"), None);
    assert!(
        unit.contains("::hgraph::Scalar<\"b\", ::hgraph::Int> b_hgl"),
        "{unit}"
    );
}

/// FN-6: "scalar arguments and omitted defaults bind as configuration": a
/// lifted call that leaves out a parameter gives the node its default as
/// an `hgraph::Scalar`, evaluated where the graph is built (EXPR-14), after the
/// arguments written and in the order of the parameters, each held first
/// where more than one may fail (EXPR-2); one written `T?` with none is
/// null in the node's call (UNIT-8). A statement block runs when its
/// default is evaluated. An eval of a value function binds
/// what it leaves out so too, and holds it before its run's
/// configuration.
#[test]
fn a_lifted_calls_omitted_defaults_are_configuration() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn one() -> i64 => 1\n",
                "\n",
                "const fn summed(a: i64, b: i64 = one(), c: i64 = one(), d: i64? = null, e: i64? = 4) -> i64 {\n",
                "    if d != null || e == null { return a }\n",
                "    return a + b + c + e\n",
                "}\n",
                "\n",
                "fn lifted_twice(value: i64) -> i64 => summed(value)\n",
                "\n",
                "const fn blocky(a: i64, b: i64 = {\n",
                "    let x = 2\n",
                "    x + 1\n",
                "}) -> i64 => a + b\n",
                "\n",
                "fn lifted_block(value: i64) -> i64 => blocky(value)\n",
                "\n",
                "test twice {\n",
                "    assert eval lifted_twice(value: [1]) == [7]\n",
                "}\n",
                "\n",
                "test block {\n",
                "    assert eval lifted_block(value: [1]) == [4]\n",
                "}\n",
                "\n",
                "test evaluated {\n",
                "    assert eval{length: 5us} summed(a: [1, 2]) == [7, 8]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("twice"), None);
    assert_eq!(emitted.blocked("evaluated"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let twice = unit
        .split("namespace n_::lifted_twice_hgl")
        .nth(1)
        .expect("the graph `lifted_twice`");
    // The node takes `b`, `c` and `e` as configuration, and the call in it
    // gives `d` its null: hgraph holds no `std::optional` as configuration,
    // and a null is the same wherever it is evaluated.
    assert!(
        twice.contains("::hgraph::Scalar<\"b\", ::hgraph::Int> b_hgl, [[maybe_unused]] ::hgraph::Scalar<\"c\", ::hgraph::Int> c_hgl, [[maybe_unused]] ::hgraph::Scalar<\"e\", ::hgraph::Int> e_hgl"),
        "{twice}"
    );
    assert!(
        twice.contains("::hgl::m_hgl::m_::summed_hgl(::hglrt::checked_value(a_hgl), b_hgl.value(), c_hgl.value(), ::std::nullopt, e_hgl.value())"),
        "{twice}"
    );
    // Each default may fail: each is held, `b` before `c`, after the
    // argument written, before the node is wired.
    assert!(
        twice.contains(
            "const auto argument_00_ = value_hgl;\n        const auto argument_01_ = static_cast<::hgraph::Int>(::hgl::m_hgl::m_::one_hgl());\n        const auto argument_02_ = static_cast<::hgraph::Int>(::hgl::m_hgl::m_::one_hgl());\n        const auto argument_03_ = static_cast<::hgraph::Int>(4);\n        return ::hgraph::wire<lifted_04_>(wiring_, argument_00_, argument_01_, argument_02_, argument_03_);"
        ),
        "{twice}"
    );
    assert_eq!(emitted.blocked("block"), None);
    // The eval holds the run's configuration, written before the call
    // (RUN-6), and then the defaults, `b` before `c`, and gives them to
    // the node.
    let tests = unit
        .split("void evaluated_hgl()")
        .nth(1)
        .expect("the test `evaluated`");
    let b = tests
        .find("= ::hgl::m_hgl::m_::one_hgl();")
        .expect("`b` held");
    let bounds = tests.find("const auto bounds_").expect("the bounds held");
    assert!(bounds < b, "{tests}");
}

/// FN-6: "scalar arguments and omitted defaults bind as configuration": a
/// lifted call that leaves out a `T?` whose default may fail, a result
/// read as its `T?`, an ordinary nullable-returning value function, or a
/// statement block whose value is nullable, evaluates the default where
/// the graph is built (EXPR-14) and holds the nullable it gives as the
/// node's configuration, an `hgraph::Scalar` of the `std::optional`
/// (FN-1, ERR-6), which the call in the node reads; a failure's null is
/// the held value. An eval of a value function (TST-8) holds the default
/// before its run's configuration and gives it to the node. A `T?` with
/// no default is still null in the node's call (UNIT-8).
#[test]
fn a_lifted_calls_omitted_nullable_default_that_may_fail_is_configuration() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "\n",
                "const fn attempt() -> result<i64, error> => ok(7)\n",
                "\n",
                "const fn pick(x: i64, y: i64? = attempt()) -> i64 {\n",
                "    if y == null { return x } else { return y }\n",
                "}\n",
                "\n",
                "fn lifted(value: i64) -> i64 => pick(value)\n",
                "\n",
                "const fn maybe_seven() -> i64? => 7\n",
                "\n",
                "const fn chosen(x: i64, y: i64? = maybe_seven()) -> i64 {\n",
                "    if y == null { return x } else { return y }\n",
                "}\n",
                "\n",
                "fn lifted_nullable(value: i64) -> i64 => chosen(value)\n",
                "\n",
                "const fn blocky(a: i64, b: i64? = {\n",
                "    let z: i64? = 7\n",
                "    z\n",
                "}) -> i64 {\n",
                "    if b == null { return a } else { return b }\n",
                "}\n",
                "\n",
                "fn lifted_block(value: i64) -> i64 => blocky(value)\n",
                "\n",
                "test lifted {\n",
                "    assert eval lifted(value: [3]) == [7]\n",
                "}\n",
                "\n",
                "test lifted_nullable {\n",
                "    assert eval lifted_nullable(value: [3]) == [7]\n",
                "}\n",
                "\n",
                "test lifted_block {\n",
                "    assert eval lifted_block(value: [3]) == [7]\n",
                "}\n",
                "\n",
                "test evaluated {\n",
                "    assert eval{length: 5us} pick(x: [3, 4]) == [7, 7]\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.blocked("lifted"), None);
    assert_eq!(emitted.blocked("lifted_nullable"), None);
    assert_eq!(emitted.blocked("lifted_block"), None);
    assert_eq!(emitted.blocked("evaluated"), None);
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // The node takes the omitted `y` as configuration, held as the
    // `std::optional` the default gives, and the call in it reads its
    // value.
    assert!(
        unit.contains("::hgraph::Scalar<\"y\", ::std::optional<::hgraph::Int>> y_hgl"),
        "{unit}"
    );
    assert!(
        unit.contains("::hgl::m_hgl::m_::pick_hgl(::hglrt::checked_value(x_hgl), y_hgl.value())"),
        "{unit}"
    );
    assert!(
        unit.contains("::hgl::m_hgl::m_::chosen_hgl(::hglrt::checked_value(x_hgl), y_hgl.value())"),
        "{unit}"
    );
    assert!(
        unit.contains("::hgl::m_hgl::m_::blocky_hgl(::hglrt::checked_value(a_hgl), b_hgl.value())"),
        "{unit}"
    );
    // The default is evaluated where the graph is built: a result read as
    // its `T?` (`result_or_null`), and an ordinary nullable helper called,
    // each given as the node's configuration.
    assert!(
        unit.contains(
            "::hgraph::wire<lifted_00_>(wiring_, value_hgl, static_cast<::std::optional<::hgraph::Int>>(::hglrt::result_or_null(::hgl::m_hgl::m_::attempt_hgl())))"
        ),
        "{unit}"
    );
    assert!(
        unit.contains(
            "::hgraph::wire<lifted_00_>(wiring_, value_hgl, static_cast<::std::optional<::hgraph::Int>>(::hgl::m_hgl::m_::maybe_seven_hgl()))"
        ),
        "{unit}"
    );
    assert!(
        unit.contains(
            "static_cast<::std::optional<::hgraph::Int>>([&]() -> ::std::optional<::hgraph::Int> {"
        ),
        "{unit}"
    );
    // The eval holds the default, before its run's configuration, and the
    // node ahead of the test is given it.
    let tests = unit
        .split("void evaluated_hgl()")
        .nth(1)
        .expect("the test `evaluated`");
    let held = tests
        .find("const ::std::optional<::hgraph::Int> argument_03_ = ::hglrt::result_or_null(::hgl::m_hgl::m_::attempt_hgl());")
        .expect("the default held");
    let evaluate = tests
        .find("::hglrt::testing::evaluate<::hgraph::Int>")
        .expect("the run");
    assert!(held < evaluate, "{tests}");
    assert!(
        tests.contains("::hgraph::wire<lifted_00_")
            && tests
                .contains("input_02_, static_cast<::std::optional<::hgraph::Int>>(argument_03_)"),
        "{tests}"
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

/// A unit holds every function of its module that is written, and is
/// linked whole. The test has a separate entry (TST-2) and links every
/// unit its own calls into, even for callees the test never uses.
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
            include_str!("fixtures/demo.generic_call_defaults.hgl"),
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
        &[("demo.values.hgl", include_str!("fixtures/demo.values.hgl"))],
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

/// EXPR-3, EXPR-13: a compound assignment reads its place first, and a
/// read of a list's element may fail before the value is evaluated (EXPR-7).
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

/// EXPR-2: a `var` argument's place is read first, and an element's
/// lookup is checked before a later argument reads a result.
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

/// UNIT-12: a `switch` case binds in the block around the `switch`, and
/// each case is a C++ block of its own: a binding of a case read after
/// the `switch` is declared around it, and each case gives it its value
/// where it binds it.
#[test]
fn a_case_binding_read_after_its_switch_is_hoisted() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "enum Side { buy, sell }\n",
            "const fn chosen_of(side: Side) -> i64 {\n",
            "    switch side {\n",
            "        case .buy:\n",
            "            let chosen = 1\n",
            "        default:\n",
            "            return 0\n",
            "    }\n",
            "    return chosen\n",
            "}\n",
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
    assert!(unit.contains("::hgraph::Int chosen_hgl{};"), "{unit}");
    assert!(unit.contains("chosen_hgl = 1;"), "{unit}");
    assert!(unit.contains("return chosen_hgl;"), "{unit}");
}

/// UNIT-12: a binding of a case of a `switch` nested in a case binds in
/// the block around the outer `switch` too: the outer one declares it,
/// and the inner one writes its binding as an assignment to it.
#[test]
fn a_nested_case_binding_read_after_its_switch_is_hoisted() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn chosen_of(a: i64, b: i64) -> i64 {\n",
            "    switch a {\n",
            "        case 1:\n",
            "            switch b {\n",
            "                case 2: let chosen = 3\n",
            "                default: return 0\n",
            "            }\n",
            "        default:\n",
            "            return 1\n",
            "    }\n",
            "    return chosen\n",
            "}\n",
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
    // The one declaration, around the outer `switch` ...
    assert_eq!(
        unit.matches("::hgraph::Int chosen_hgl{};").count(),
        1,
        "{unit}"
    );
    // ... and the inner case's binding as the assignment that is its
    // value.
    assert!(unit.contains("chosen_hgl = 3;"), "{unit}");
    assert!(unit.contains("return chosen_hgl;"), "{unit}");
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

/// FN-15, TYPE-4: an element of a `list<bool>` (`std::vector<bool>`, whose
/// element is a bit proxy) given to a `var` parameter is staged in a local
/// `bool`, passed by reference, and written back on normal return and failure.
#[test]
fn a_bit_given_to_a_var_parameter_copies_in_and_out() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn set_flag(var flag: bool) {\n",
            "    flag = true\n",
            "}\n",
            "const fn flags_set() -> list<bool> {\n",
            "    var flags = [false, false]\n",
            "    set_flag(flags[1])\n",
            "    return flags\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("const ::hgraph::Int index_00_ = 1;")
            && unit.contains("::hgraph::Bool argument_01_ = ::hglrt::item(flags_hgl, index_00_);")
            && unit.contains("::hglrt::item(flags_hgl, index_00_) = ::std::move(argument_01_);")
            && unit.contains("try { ::hgl::m_hgl::m_::set_flag_hgl(argument_01_); } catch (...)"),
        "{unit}"
    );
}

/// FN-15: two `var` parameters bound to the same place run on distinct local
/// copies and write each place back in parameter order, even when named
/// arguments are written in reverse order.
#[test]
fn shared_var_places_write_back_in_parameter_order() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn both(var a: i64, var b: i64) {\n",
            "    b = 22\n",
            "    a = 11\n",
            "}\n",
            "const fn changed() -> i64 {\n",
            "    var x = 0\n",
            "    both(b: x, a: x)\n",
            "    return x\n",
            "}\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    // Named arguments evaluate in written order (`b` -> argument_00_, `a` -> argument_01_),
    // pass in parameter order `(argument_01_, argument_00_)`, and write back in parameter order.
    assert!(
        unit.contains("::hgraph::Int argument_00_ = x_hgl; ::hgraph::Int argument_01_ = x_hgl;")
            && unit
                .contains("x_hgl = ::std::move(argument_01_); x_hgl = ::std::move(argument_00_);")
            && unit.contains(
                "try { ::hgl::m_hgl::m_::both_hgl(argument_01_, argument_00_); } catch (...)"
            ),
        "{unit}"
    );
}

/// FN-15, EXPR-2: a place held for a `var` parameter could be one that a
/// later argument, running statements of its own, replaces or grows: the
/// place's index is held in turn, and the place is taken where the call
/// is made.
#[test]
fn a_place_beside_an_argument_that_runs_statements_is_taken_at_the_call() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn bump(var count: i64, by: i64) {\n",
            "    count = by\n",
            "}\n",
            "const fn grown() -> i64 {\n",
            "    var items = [10]\n",
            "    bump(items[0], {\n",
            "        items = [20, 30]\n",
            "        1\n",
            "    })\n",
            "    return 0\n",
            "}\n",
        ),
    )]);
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
            "[&] { const ::hgraph::Int index_00_ = 0; const ::hgraph::Int argument_01_ = "
        ) && unit.contains(
            "return ::hgl::m_hgl::m_::bump_hgl(::hglrt::item(items_hgl, index_00_), argument_01_); }();"
        ),
        "{unit}"
    );
}

/// The temporal forms of a struct, a tuple, an atomic struct and a
/// nullable scalar, as the target writes them (TYPE-9, TYPE-15, TYPE-16,
/// TIME-1, TIME-7, TIME-9, EXPR-7): a struct is hgraph's nominal bundle,
/// whose whole value is the aggregate the value code writes; a field is a
/// child of its own, in a hook and in a graph; a nullable is hgraph's
/// `TS<Optional<T>>`. Everything is written, and each test can be run.
#[test]
fn temporal_structs_and_nullables_are_written() {
    let emitted = emit_with(
        &[(
            "demo.structs.hgl",
            include_str!("fixtures/demo.structs.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.structs", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let file = |path: &str| {
        emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap()
            .text
            .clone()
    };
    // TYPE-9: beside the aggregate, its nominal schema; a struct with an
    // optional field has each field's own form.
    let types = file("modules/type-demo-structs.h");
    assert!(
        types.contains(
            "struct hgraph::native_bundle<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>"
        ),
        "{types}"
    );
    let unit = file("modules/mod-demo-structs.cpp");
    assert!(
        unit.contains(
            "::hgraph::Out<::hgraph::NativeTSB<::hgl::demo_hgl::structs_hgl::m_::MarketQuote_hgl>> out_"
        ),
        "{unit}"
    );
    assert!(
        unit.contains("::hgraph::Field<\"note\", ::hgraph::TS<::hgraph::Optional<::hgraph::Str>>>"),
        "{unit}"
    );
    // EXPR-7: a field of a struct's connection is the child's own.
    assert!(unit.contains("::hglrt::field_port<0>("), "{unit}");
}

/// Report temporal shapes still beyond the target: a struct whose field
/// has a form the library does not read as a part (a set), a struct with an
/// unsupported generic value argument kind (`str`), and a tuple with an
/// atomic position.
#[test]
fn temporal_structs_not_written_yet_are_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Listed {\n",
            "    values: set<i64>\n",
            "}\n",
            "struct Labeled<const tag: str> {\n",
            "    value: i64\n",
            "}\n",
            "fn listed(value: Listed) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "fn labeled(value: Labeled<\"a\">) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
            "struct Plain {\n",
            "    value: i64\n",
            "}\n",
            "fn paired(value: tuple<atomic<Plain>, i64>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:8:11 the hgraph target does not write a temporal value of `Listed` yet",
            "m.hgl:11:12 the hgraph target does not write a temporal value of `Labeled<\"a\">` yet",
            "m.hgl:17:11 the hgraph target does not write a temporal value of `tuple<atomic<Plain>, i64>` yet",
        ]
    );
}

/// Schema identity includes the applied type and value arguments (TYPE-3), and
/// the same schema is usable by both sides of a trace (TYPE-9, CEVAL-3, CEVAL-4).
/// The behaviour is Core's; the source text is cut to the declarations and
/// uses whose header names this test asserts.
#[test]
fn concrete_generic_structs_use_applied_bundle_schemas() {
    let emitted = emit_with(
        &[(
            "demo.generic-struct-traces.hgl",
            r#"module demo.generic_struct_traces

struct Bucket<const N: i64> { value: i64 }

struct Mixed<T, const N: i64> { value: T }

struct InferredSized<N> { items: list<i64, N> }

struct InferredRow<T, N> { items: list<T, N> }

test applied_bundle_schemas {
    let bucket: Bucket<1> = Bucket<1>(value: 1)
    let mixed: Mixed<i64, 1> = Mixed<i64, 1>(value: 2)
    let sized: InferredSized<2> = InferredSized<2>(items: [3, 4])
    let row: InferredRow<i64, 2> = InferredRow<i64, 2>(items: [5, 6])
    assert bucket.value + mixed.value + sized.items[0] + row.items[0] == 11
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-generic_struct_traces.h")
        .expect("generated types header")
        .text;
    assert!(types.contains("::hgraph::BundleArguments<::hglrt::bundle_value<T_p_>>"));
    assert!(types.contains("::hglrt::nominal_struct_name<\"Bucket\", ::hglrt::value_arg<N_p_>>"));
    assert!(types.contains(
        "::hglrt::nominal_struct_name<\"Mixed\", ::hglrt::type_arg_slot, ::hglrt::value_arg<N_p_>>"
    ));
    assert!(
        types.contains("::hglrt::nominal_struct_name<\"InferredSized\", ::hglrt::value_arg<N_p_>>")
    );
    assert!(types.contains(
        "::hglrt::nominal_struct_name<\"InferredRow\", ::hglrt::type_arg_slot, ::hglrt::value_arg<N_p_>>"
    ));
}

/// GEN-10, TYPE-3: a struct whose last generic parameter is a type pack is a
/// C++ class template over a parameter pack, which a tuple field expands, and
/// its concrete application names the pack's types in order (#1689). A pack
/// that is not last, a second one, one a parent or a layout query goes with,
/// or one read other than as a direct tuple position (`Ts[key]`, `Box<tuple<...Ts>>`) is still reported,
/// and none is held as a temporal bundle.
#[test]
fn a_struct_with_a_type_pack_is_written() {
    let emitted = emit_with(
        &[(
            "demo.pack-struct.hgl",
            r#"module demo.pack_struct

struct Row<...Ts> { cells: tuple<str, ...Ts> }

struct Mixed<T, ...Ts> {
    head: T
    cells: tuple<T, ...Ts>
}

test concrete {
    let row = Row<str, i64>(cells: ("minor;", "GBP", 250))
    assert row.cells[2] == 250
    let mixed = Mixed<str, i64>(head: "h", cells: ("x", 1))
    assert mixed.cells[1] == 1
}
"#,
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let text_of = |path: &str| {
        &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .expect("generated file")
            .text
    };
    let types = text_of("modules/type-demo-pack_struct.h");
    assert!(
        types.contains("template <class... Ts_p_>\nstruct Row_hgl\n{"),
        "{types}"
    );
    assert!(types.contains("::std::tuple<::hgraph::Str, Ts_p_...> cells_hgl;"));
    assert!(types.contains("template <class T_p_, class... Ts_p_>\nstruct Mixed_hgl\n{"));
    // The delta's property holds each position's delta, as the pack does.
    assert!(types.contains("::std::optional<::hglrt::delta_t<Ts_p_>>...>"));
    let module = text_of("modules/mod-demo-pack_struct.cpp");
    assert!(
        module.contains("Row_hgl<::hgraph::Str, ::hgraph::Int>"),
        "{module}"
    );
    assert!(module.contains("Mixed_hgl<::hgraph::Str, ::hgraph::Int>"));

    let refused = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Front<...Ts, T> { cells: tuple<T, ...Ts> }\n",
            "struct Two<...Ts, ...Us> { cells: tuple<...Ts> }\n",
            "abstract struct Base { id: i64 }\n",
            "struct Child<...Ts> : Base { cells: tuple<...Ts> }\n",
            "struct Pick<const key: i64, ...Ts> { value: Ts[key] }\n",
            "struct Token<const K: Type> { n: i64 }\n",
            "const fn empty<T>() -> list<T> => []\n",
            "struct Queried<T, ...Ts> {\n",
            "    element: T\n",
            "    token: Token<type(empty<T>())>\n",
            "    cells: tuple<...Ts>\n",
            "}\n",
            "abstract struct Open<...Ts> { cells: tuple<...Ts> }\n",
            "struct Sub : Open<i64> { extra: i64 }\n",
            "struct Forwarding<...Ts> : Open<...Ts> { extra: i64 }\n",
            "struct Box<T> { value: T }\n",
            "struct Wrapped<...Ts> { inner: Box<tuple<...Ts>> }\n",
            "struct Tagged<...Ts> requires each T in types(Ts) { T == i64 } { value: i64 }\n",
            "fn tagged(value: Tagged<i64>) -> i64 {\n",
            "    when { return 1 }\n",
            "}\n",
        ),
    )]);
    let kind = "the hgraph target does not write a generic parameter of this kind of a struct yet";
    assert_eq!(
        refused.reported,
        [
            format!("m.hgl:2:8 {kind}"),
            format!("m.hgl:3:8 {kind}"),
            format!("m.hgl:5:8 {kind}"),
            format!("m.hgl:6:8 {kind}"),
            format!("m.hgl:9:8 {kind}"),
            format!("m.hgl:14:17 {kind}"),
            "m.hgl:14:31 the hgraph target does not write the type `_` yet".to_string(),
            format!("m.hgl:16:8 {kind}"),
            format!("m.hgl:18:8 {kind}"),
        ]
    );
}

/// Structs, sets, dictionaries and deltas as values (TYPE-3 to TYPE-6,
/// TYPE-14, TYPE-16, EXPR-3, ERR-6, CTRL-12), an enum's member made from a
/// value (TYPE-7), a zone and a time in it (TYPE-2), a `T?` compared with
/// a `T`, and a `var` place beside an argument that runs statements
/// (FN-15), as the target writes them, with the runtime library's
/// natives. Everything is written, and each test can be run. A struct is
/// in its module's types header, after the structs it holds.
#[test]
fn composite_values_are_written() {
    let emitted = emit_with(
        &[(
            "demo.composites.hgl",
            include_str!("fixtures/demo.composites.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_goldens("demo.composites", &emitted.output);
    for test in &emitted.output.tests {
        assert_eq!(emitted.blocked(&test.name), None, "{}", test.name);
    }
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-demo-composites.h")
        .unwrap()
        .text;
    // UNIT-6: `Line` is declared before `Point`, which it holds.
    let point = types.find("\nstruct Point_hgl\n").unwrap();
    let line = types.find("\nstruct Line_hgl\n").unwrap();
    assert!(point < line, "{types}");
}

/// GEN-13 and FN-17: a field default's lambda keeps the struct's type
/// arguments even if neither its parameter nor its result depends on them.
#[test]
fn generic_field_defaults_write_both_lambda_types() {
    let emitted = emit_with(
        &[(
            "demo.field_defaults.hgl",
            include_str!("fixtures/demo.field_defaults.hgl"),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    let module = emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-demo-field_defaults.cpp")
        .unwrap();
    for ty in ["Int", "Float"] {
        let local = format!("::std::optional<::hgraph::{ty}> item_hgl = ::std::nullopt;");
        assert!(module.text.contains(&local), "Missing lambda local {local}");
    }
}

/// UNIT-9, TYPE-5, CTRL-12/15: the default a field takes is the last one
/// its parents in list order and its own body give, and the layout keeps
/// the first path's slot. Each case is written and runs.
#[test]
fn inherited_defaults_resolve_in_parent_order() {
    let emitted = emit(&[(
        "demo.inherited_defaults.hgl",
        include_str!("fixtures/demo.inherited_defaults.hgl"),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    for name in [
        "a_declaration_without_a_default_removes_none",
        "a_field_reached_by_two_paths_takes_the_last_parents_default",
        "a_default_survives_a_defaultless_path",
        "a_shared_fields_place_is_the_first_paths",
    ] {
        assert_eq!(emitted.blocked(name), None, "{name}");
    }
}

/// What the target does not write of the composites yet is reported
/// where it is written, and nothing is miswritten: a struct that holds
/// itself (TYPE-6) and an application of a generic struct that its C++
/// template would not be. A field of an abstract struct assigned and a
/// dictionary's entry given to a `var` parameter are written (EXPR-3,
/// FN-15).
#[test]
fn composite_forms_not_written_yet_are_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Node {\n",
            "    value: i64\n",
            "    next: atomic<Node?> = null\n",
            "}\n",
            "struct Made {\n",
            "    value: i64 = {\n",
            "        let a = 20\n",
            "        a + 1\n",
            "    }\n",
            "}\n",
            "abstract struct Shape { id: i64 }\n",
            "struct Round : Shape { radius: f64 }\n",
            "const fn renumbered(shape: Shape) -> Shape {\n",
            "    var changed = shape\n",
            "    changed.id = 2\n",
            "    return changed\n",
            "}\n",
            "const fn bump(var count: i64, by: i64) {\n",
            "    count = by\n",
            "}\n",
            "const fn given(book: dict<str, i64>) -> dict<str, i64> {\n",
            "    var changed = book\n",
            "    bump(changed[\"a\"], 1)\n",
            "    return changed\n",
            "}\n",
            "const fn made() -> i64 => Made().value\n",
            "struct Maybe<T> { value: T? }\n",
            "abstract struct Marker {}\n",
            "struct Mark<T> : Marker { tag: list<T> = [] }\n",
            "const fn read(box: Maybe<i64?>) -> i64? => box.value\n",
            "const fn marked() -> Mark<delta<i64?>> => Mark<delta<i64?>>()\n",
            "const fn whole(change: delta<Maybe<atomic<list<i64>>>>) -> bool => change.value == null\n",
            "struct Snapshot<T> { value: atomic<T> }\n",
            "struct Wrap<T> { inner: Maybe<T> }\n",
            "abstract struct Root<T> { held: T }\n",
            "abstract struct Mid<T> : Root<T?> {}\n",
            "struct Tip : Mid<i64?> {}\n",
            "const fn unwrapped(box: Wrap<i64?>) -> i64? => box.inner.value\n",
            "const fn snapped(change: delta<Snapshot<list<i64>?>>) -> delta<atomic<list<i64>?>>? => change.value\n",
            "struct Held { value: atomic<list<i64>> }\n",
            "const fn kept(change: delta<dict<str, Held>>) -> bool => true\n",
            "test noded {\n",
            "    assert Node(value: 1).value == 1\n",
            "}\n",
        ),
    )]);
    let holds_itself = "m.hgl:2:8 the hgraph target does not write a struct that holds itself yet";
    assert_eq!(
        emitted.reported,
        [
            holds_itself,
            // TYPE-14: `T?` of an `i64?` is an `i64?`, where the template's
            // field would be an optional of one.
            "m.hgl:31:15 the hgraph target does not write the type `Maybe<i64?>` yet",
            // TYPE-16: an atomic's delta is the whole value, which the
            // template, given the value the atomic holds, would not have.
            "m.hgl:33:16 the hgraph target does not write the type `delta<Maybe<atomic<list<i64>>>>` yet",
            // A parent written `Root<T?>`, its `T` given an `i64?`.
            "m.hgl:38:8 the hgraph target does not write the type `Mid<i64?>` yet",
            // A field that names `Maybe<T>`, given an `i64?`, is that
            // application.
            "m.hgl:39:20 the hgraph target does not write the type `Wrap<i64?>` yet",
            // A nullable given a parameter an atomic holds: its delta's
            // property is the atomic's optional delta, where the template's
            // would be an optional of an optional (TYPE-16).
            "m.hgl:40:18 the hgraph target does not write the type `delta<Snapshot<list<i64>?>>` yet",
        ]
    );
    assert_eq!(emitted.blocked("noded").as_deref(), Some(holds_itself));
}

/// TYPE-16: the delta of a list's element or a dictionary's value that
/// is an atomic is the whole value, `atomic<V>`'s, or the atomic's own
/// optional, `atomic<W?>`'s, whose `value` is the whole `W?`. The
/// library's delta of a list or a dictionary takes the member's delta
/// as its last argument where the default, the delta of the value the
/// atomic holds, is not it (hgl-compiler#1137): at any depth, and in a
/// constructor. The case is core's `delta_atomic_nullable_member_text`.
#[test]
fn atomic_member_deltas_are_written() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn opt_items(change: delta<list<atomic<list<i64>?>>>) -> dict<i64, delta<atomic<list<i64>?>>> => change.updated\n",
                "const fn items(change: delta<list<atomic<list<i64>>>>) -> dict<i64, list<i64>> => change.updated\n",
                "const fn fixed(change: delta<list<atomic<list<i64>?>, 2>>) -> set<i64> => change.removed\n",
                "const fn opt_book(change: delta<dict<str, atomic<list<i64>?>>>) -> dict<str, delta<atomic<list<i64>?>>> => change.updated\n",
                "const fn book(change: delta<dict<str, atomic<list<i64>>>>) -> dict<str, list<i64>> => change.updated\n",
                "const fn nested(change: delta<list<list<atomic<list<i64>>>>>) -> bool => true\n",
                "struct Pages { lines: list<atomic<list<i64>>> }\n",
                "const fn pages(change: delta<Pages>) -> bool => true\n",
                "const fn plain(change: delta<list<list<i64>>>) -> bool => true\n",
                "const fn made() -> delta<list<atomic<list<i64>?>>> =>\n",
                "    delta<list<atomic<list<i64>?>>>(updated: [0: delta<atomic<list<i64>?>>()], removed: [1])\n",
                "const fn bare() -> delta<list<atomic<list<i64>?>>> => delta<list<atomic<list<i64>?>>>(updated: [0: [1, 2]])\n",
                "const fn made_book() -> delta<dict<str, atomic<list<i64>>>> =>\n",
                "    delta<dict<str, atomic<list<i64>>>>(updated: [\"a\": [1]])\n",
                "test atomic_members {\n",
                "    assert made() == made()\n",
                "    assert bare() != made()\n",
                "    assert made_book() == made_book()\n",
                "}\n",
            ),
        )],
        &provides_values,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("atomic_members"), None);
    let module = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let list = "::hglrt::list<::hgraph::Int>";
    let opt = format!("::std::optional<{list}>");
    let atomic_opt = format!("::hglrt::nullable_delta<{list}, {list}>");
    for written in [
        // `atomic<list<i64>?>`: the atomic's optional.
        format!("::hglrt::list_delta<::hglrt::list<{opt}>, {atomic_opt}>"),
        format!("::hglrt::list_delta<::std::array<{opt}, 2>, {atomic_opt}>"),
        format!("::hglrt::dict_delta<::hgraph::Str, {opt}, {atomic_opt}>"),
        // `atomic<list<i64>>`: the whole list.
        format!("::hglrt::list_delta<::hglrt::list<{list}>, {list}>"),
        format!("::hglrt::dict_delta<::hgraph::Str, {list}, {list}>"),
        // An element that holds an atomic: its delta, whose own member
        // delta is the atomic's.
        format!(
            "::hglrt::list_delta<::hglrt::list<::hglrt::list<{list}>>, ::hglrt::list_delta<::hglrt::list<{list}>, {list}>>"
        ),
        // A constructor names the member's delta too.
        format!("::hglrt::list_delta_of<::hglrt::list<{opt}>, {atomic_opt}>"),
        // A list of no atomic keeps the library's default.
        format!("::hglrt::list_delta<::hglrt::list<{list}>>"),
    ] {
        assert!(module.contains(&written), "Missing {written}");
    }
}

/// EXPR-3: a field of an abstract struct rooted in a `var` is a place,
/// written through the class's `_place_` function, which gives the value
/// a copy of its own where another shares it (`hglrt::owned`). FN-15: a
/// dictionary's entry given to a `var` parameter is
/// `hglrt::entry_at`, which fails where the key is not there; held
/// beside an argument that runs statements, its key is held first. A
/// field of an abstract struct beside an argument that reads its local
/// runs on a copy written back. The programs are those of issue #943.
#[test]
fn abstract_fields_and_dictionary_entries_are_places() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "abstract struct Base { x: i64 }\n",
            "struct Concrete : Base { y: i64 }\n",
            "const fn bump(var item: i64) { item += 2 }\n",
            "const fn set_read(var item: i64, seen: Base) { item = 9 }\n",
            "const fn set_with(var item: i64, next: i64) { item = next }\n",
            "const fn updated(input: Base) -> i64 {\n",
            "    var value: Base = input\n",
            "    value.x = 6\n",
            "    set_read(value.x, value)\n",
            "    return value.x\n",
            "}\n",
            "const fn entry() -> i64 {\n",
            "    var values: dict<str, i64> = [\"k\": 4]\n",
            "    values[\"new\"] = 8\n",
            "    bump(values[\"k\"])\n",
            "    set_with(values[\"k\"], {\n",
            "        values[\"other\"] = 1\n",
            "        3\n",
            "    })\n",
            "    return values[\"k\"]\n",
            "}\n",
            "test observed { assert updated(Concrete(x: 4, y: 5)) == 9 && entry() == 3 }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("observed"), None);
    let types = emitted
        .output
        .files
        .iter()
        .find(|file| file.path.ends_with("type-m.h"))
        .expect("the module's types header is written");
    for expected in [
        "virtual ::hgraph::Int& x_hgl_place_() = 0;",
        "::hgraph::Int& x_hgl_place_() override { return this->held_.x_hgl; }",
        "::hgraph::Int& x_hgl_place_() { return ::hglrt::owned(held_).x_hgl_place_(); }",
        "copy_() const override { return ::std::make_shared<as_>(this->held_); }",
        "held_{::std::make_shared<as_<S_>>(::std::move(value_))}",
    ] {
        assert!(types.text.contains(expected), "{expected}:\n{}", types.text);
    }
    let module = emitted
        .output
        .files
        .iter()
        .find(|file| file.path.ends_with("mod-m.cpp"))
        .expect("the module's source is written");
    for expected in [
        "value_hgl.x_hgl_place_() = 6;",
        // A copy, written back, beside an argument that reads `value`.
        "::hgraph::Int argument_00_ = value_hgl.x_hgl_place_();",
        "value_hgl.x_hgl_place_() = ::std::move(argument_00_);",
        "::hgl::m_hgl::m_::bump_hgl(::hglrt::entry_at(values_hgl, ::hgraph::Str{\"k\"}));",
        "const ::hgraph::Str key_",
    ] {
        assert!(
            module.text.contains(expected),
            "{expected}:\n{}",
            module.text
        );
    }
}

/// TYPE-6: "A recursive optional field whose terminating default is
/// null" is written: the field's payload is held indirectly
/// (`hglrt::recursive`), which names the struct without needing it
/// complete, and the struct has no delta or temporal bundle of its own.
/// The program is the one of issue #960: it constructs one finite
/// ordinary value, whose tail is null.
#[test]
fn a_nullable_recursive_struct_is_written_indirectly() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "const fn has_end() -> bool => Link().tail == null\n",
            "test native_case { assert has_end() }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("native_case"), None);
    let types = emitted
        .output
        .files
        .iter()
        .find(|file| file.path.ends_with("type-m.h"))
        .expect("the module's types header is written");
    assert!(
        types.text.contains("::hglrt::recursive<"),
        "the nullable field's payload is held indirectly:\n{}",
        types.text
    );
    assert!(
        !types.text.contains("(TYPE-16)"),
        "a struct that holds itself has no delta of its own:\n{}",
        types.text
    );
    // The library still names it and knows its nullable form (values.h):
    // `text_of` writes a value of it, and `result_or_null` (ERR-15) takes
    // a result's success to `recursive<Link>`.
    assert!(
        types.text.contains("struct hglrt::type_named<") && types.text.contains("delta = false"),
        "the struct is named:\n{}",
        types.text
    );
    assert!(
        types
            .text
            .contains("using type = ::hglrt::recursive<::hgl::m_hgl::m_::Link_hgl>;\n};"),
        "its nullable form is named:\n{}",
        types.text
    );
}

/// TYPE-6: a generic struct whose field is `T?`, applied to a struct
/// that holds itself, would write the field as an optional of it, where
/// every other place writes it indirectly (`hglrt::recursive`); the
/// application is reported (ERR-15's `nullable_of` is no substitute for
/// the field's own type).
#[test]
fn a_generic_struct_applied_to_a_recursive_struct_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "struct Maybe<T> { value: T? }\n",
            "const fn same(m: Maybe<Link>) -> bool => m.value == Link().tail\n",
            "test generic { assert same(Maybe<Link>(value: null)) }\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:4:15 the hgraph target does not write the type `Maybe<Link>` yet",
            "m.hgl:5:28 the hgraph target does not write the type `Maybe<Link>` yet",
            "m.hgl:5:23 the hgraph target does not write the type `Maybe<Link>` yet",
        ]
    );
    assert_eq!(
        emitted.blocked("generic").as_deref(),
        Some("m.hgl:5:28 the hgraph target does not write the type `Maybe<Link>` yet")
    );
}

/// ERR-15: a result read as its nullable form (`result_or_null`) is the
/// payload's nullable: for a struct that holds itself, the struct's
/// `hglrt::nullable_of` names it as `recursive`, the field's own type.
#[test]
fn a_result_of_a_recursive_struct_read_as_its_nullable_is_written() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "const fn made() -> result<Link, error> => ok(Link())\n",
            "const fn as_nullable() -> Link? => made()\n",
            "const fn is_end() -> bool => as_nullable() == null\n",
            "test checked { assert is_end() == false }\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    assert_eq!(emitted.blocked("checked"), None);
    assert!(emitted.output.files.iter().any(|file| {
        file.text.contains("::hglrt::result_or_null(") && file.text.contains("recursive<")
    }));
}

/// TYPE-6: the delta of a struct that holds itself is no type of its
/// own, and is reported where it is used.
#[test]
fn the_delta_of_a_recursive_struct_is_reported() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Link { tail: Link? = null }\n",
            "const fn d(change: delta<Link>) -> bool => true\n",
            "test kept { assert d(delta<Link>()) && Link().tail == null }\n",
        ),
    )]);
    assert_eq!(
        emitted.reported,
        [
            "m.hgl:3:12 the hgraph target does not write the type `delta<Link>` yet",
            "m.hgl:4:22 the hgraph target does not write the type `delta<Link>` yet",
            "m.hgl:4:20 the hgraph target does not write the type `delta<Link>` yet",
        ]
    );
    assert_eq!(
        emitted.blocked("kept").as_deref(),
        Some("m.hgl:4:22 the hgraph target does not write the type `delta<Link>` yet")
    );
}

/// EXPR-9: a dictionary literal whose keys may be one at run time is
/// written, and a key written twice holds the value written last. The
/// program is the issue's (#942): `[key: 1, "a": 2]` written with a
/// parameter `key` that may be `"a"`, so both calls of it read 2.
#[test]
fn a_dictionary_literal_with_keys_that_may_be_one_is_written() {
    let emitted = emit(&[(
        "audit.dict_dynamic_collision.hgl",
        include_str!("fixtures/audit.dict_dynamic_collision.hgl"),
    )]);
    assert!(emitted.reported.is_empty(), "{:?}", emitted.reported);
    assert_eq!(emitted.blocked("overwrite"), None);
    let module = emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-audit-dict_dynamic_collision.cpp")
        .unwrap();
    assert!(
        module.text.contains(
            "::hglrt::dict_of<::hgraph::Str, ::hgraph::Int>({{key_hgl, 1}, {::hgraph::Str{\"a\"}, 2}})"
        ),
        "{}",
        module.text
    );
}

/// A module's struct that holds another module's, a struct with a generic
/// parameter of another module's enum, and an instance of a generic
/// function of the other module over a struct: each header includes
/// the types header of the module whose types it names, and no types
/// header includes a module's header (GEN-2, UNIT-6).
#[test]
fn a_struct_of_another_module_is_named_through_its_types_header() {
    let emitted = emit(&[
        (
            "demo.b.hgl",
            concat!(
                "module demo.b\n",
                "export struct Inner { value: i64 }\n",
                "export enum Mood { calm, keen }\n",
                "export const fn same<T>(value: T) -> T => value\n",
            ),
        ),
        (
            "demo.c.hgl",
            concat!(
                "module demo.c\n",
                "use demo.b::{Mood}\n",
                "struct Moody<const mood: Mood> { count: i64 = 0 }\n",
                "const fn counted(moody: Moody<Mood.keen>) -> i64 => moody.count\n",
            ),
        ),
        (
            "demo.a.hgl",
            concat!(
                "module demo.a\n",
                "use demo.b::{Inner, same}\n",
                "struct Outer { inner: Inner }\n",
                "const fn kept(outer: Outer) -> Outer => same(outer)\n",
            ),
        ),
    ]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let file = |path: &str| {
        &emitted
            .output
            .files
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("no {path}"))
            .text
    };
    assert!(file("modules/type-demo-a.h").contains("#include \"type-demo-b.h\""));
    assert!(file("modules/mod-demo-b.h").contains("#include \"type-demo-a.h\""));
    assert!(file("modules/mod-demo-a.h").contains("#include \"type-demo-a.h\""));
    assert!(!file("modules/type-demo-b.h").contains("type-demo-a.h"));
    // A generic parameter of another module's enum.
    assert!(file("modules/type-demo-c.h").contains("#include \"type-demo-b.h\""));
}

/// FN-17: the checker accepts the callable arguments. The target must
/// finish when specializing a call keeps wrapping its current argument.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn growing_callable_specializations_are_reported_at_the_call() {
    let cases = [
        (
            "grow",
            "4:34",
            concat!(
                "module m\n",
                "struct Harmless { a: i64 = grow(identity, 2) }\n",
                "const fn grow(f: const fn(i64) -> i64, step: i64) -> i64 =>\n",
                "    if step == 0 { f(1) } else { grow(fn(n) => f(n + 1), step - 1) }\n",
                "const fn identity(value: i64) -> i64 => value\n",
                "test growing { assert Harmless().a == 3 }\n",
                "test independent { assert 2 + 2 == 4 }\n",
            ),
        ),
        (
            "first",
            "5:34",
            concat!(
                "module m\n",
                "const fn first(f: const fn(i64) -> i64, step: i64) -> i64 =>\n",
                "    if step == 0 { f(1) } else { second(fn(n) => f(n + 1), step - 1) }\n",
                "const fn second(f: const fn(i64) -> i64, step: i64) -> i64 =>\n",
                "    if step == 0 { f(1) } else { first(fn(n) => f(n + 1), step - 1) }\n",
                "const fn identity(value: i64) -> i64 => value\n",
                "test growing { assert first(identity, 2) == 3 }\n",
                "test independent { assert 2 + 2 == 4 }\n",
            ),
        ),
    ];
    for (function, at, source) in cases {
        let emitted = emit_on_analysis_stack(source);
        let expected = format!(
            "m.hgl:{at} the hgraph target does not write a function argument to `{function}` with more than 64 deeper specializations on one call chain yet"
        );
        assert_eq!(emitted.reported, std::slice::from_ref(&expected));
        assert_eq!(
            emitted.blocked("growing").as_deref(),
            Some(expected.as_str())
        );
        assert_eq!(emitted.blocked("independent"), None);
    }
}

/// As in `hgl emit`, give nested and synthesized bodies the analyser's
/// stack budget. The libtest worker's default stack is smaller.
fn emit_on_analysis_stack(source: &str) -> Emitted {
    std::thread::scope(|scope| {
        std::thread::Builder::new()
            .stack_size(hgl_analyser::stack_size(Limits::default()))
            .spawn_scoped(scope, || {
                emit_with(&[("m.hgl", source)], &hgl_hgraph::runtime::provides)
            })
            .expect("allocate the compiler stack")
            .join()
            .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
    })
}

/// FN-17: reusing `apply` across a chain allows 64 requests for deeper
/// arguments and declines the next. A shorter chain checks key growth.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn callable_growth_limit_counts_requests_on_one_chain() {
    for (wrappers, expected) in [
        (10, None),
        (66, None),
        (
            67,
            Some(
                "m.hgl:68:61 the hgraph target does not write a function argument to `apply` with more than 64 deeper specializations on one call chain yet",
            ),
        ),
    ] {
        let mut source = String::from(concat!(
            "module m\n",
            "const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => f(value)\n",
        ));
        for index in 1..wrappers {
            let next = index + 1;
            writeln!(
                source,
                "const fn w{index}(f: const fn(i64) -> i64, value: i64) -> i64 => apply(fn(n) => w{next}(fn(m) => f(m + 1), n), value)"
            )
            .unwrap();
        }
        writeln!(
            source,
            "const fn w{wrappers}(f: const fn(i64) -> i64, value: i64) -> i64 => apply(fn(n) => f(n + 1), value)\n\
             const fn identity(value: i64) -> i64 => value\n\
             test chain {{ assert w1(identity, 0) == {wrappers} }}"
        )
        .unwrap();
        let emitted = emit_on_analysis_stack(&source);
        assert_eq!(emitted.reported, expected.into_iter().collect::<Vec<_>>());
        assert_eq!(emitted.blocked("chain").as_deref(), expected);
        if wrappers == 10 {
            let module = emitted
                .output
                .files
                .iter()
                .find(|file| file.path == "modules/mod-m.cpp")
                .expect("the accepted wrapper chain is written");
            // Escaping an already serialized child key at every layer
            // makes its spelling, and the names derived from it, grow exponentially.
            assert!(module.text.len() < 128 * 1024);
        }
    }
}

/// FN-17: every occurrence of the same named target costs space in a
/// copied anonymous callback. One more block crosses the exact size limit.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn callable_size_limit_counts_repeated_targets() {
    for (returned, expected) in [
        ("{ f(v1) }", None),
        (
            "{ { f(v1) } }",
            Some(
                "m.hgl:9:12 the hgraph target does not write a function argument to `apply` whose specialization copies more than 200000 nodes yet",
            ),
        ),
    ] {
        let mut source = String::from(concat!(
            "module m\n",
            "const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 {\n",
            "    let v0 = value\n",
            "    let v1 = v0\n",
        ));
        writeln!(source, "    return {returned}\n}}").unwrap();
        source.push_str(concat!(
            "const fn identity(value: i64) -> i64 => value\n",
            "test wide {\n",
            "    assert apply(fn(x) {\n",
        ));
        for index in 1..=19_998 {
            writeln!(source, "        let a{index} = identity(x)").unwrap();
        }
        source.push_str(concat!(
            "        return a19998\n",
            "    }, 3) == 3\n",
            "}\n",
        ));
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        assert_eq!(emitted.reported, expected.into_iter().collect::<Vec<_>>());
        assert_eq!(emitted.blocked("wide").as_deref(), expected);
    }
}

/// FN-17: a static argument can be copied only if its insertion into the
/// called body stays within the structural nesting limit.
#[cfg_attr(not(feature = "nightly"), ignore = "nightly: slow test")]
#[test]
fn callable_depth_limit_counts_the_specialized_body() {
    for (returned, expected) in [
        ("{ f(value) }", None),
        (
            "{ { f(value) } }",
            Some(
                "m.hgl:171:62 the hgraph target does not write a function argument to `apply` with a specialized body deeper than 512 nodes yet",
            ),
        ),
    ] {
        let mut source = String::from("module m\n");
        writeln!(
            source,
            "const fn apply(f: const fn(i64) -> i64, value: i64) -> i64 => {returned}"
        )
        .unwrap();
        for index in 1..169 {
            let next = index + 1;
            writeln!(
                source,
                "const fn w{index}(f: const fn(i64) -> i64, value: i64) -> i64 => w{next}(fn(n) => f(n + 1), value)"
            )
            .unwrap();
        }
        source.push_str(concat!(
            "const fn w169(f: const fn(i64) -> i64, value: i64) -> i64 => apply(fn(n) => f(n + 1), value)\n",
            "const fn identity(value: i64) -> i64 => value\n",
            "test chain { assert w1(identity, 0) == 169 }\n",
        ));
        let emitted = emit_on_analysis_stack(&source);
        assert_eq!(emitted.reported, expected.into_iter().collect::<Vec<_>>());
        assert_eq!(emitted.blocked("chain").as_deref(), expected);
    }
}

/// FN-17: instancing a wide wrapper would copy the callback into each of
/// its calls. Check the copy budget before creating another such instance.
#[test]
fn callable_size_limit_checks_wide_growth_before_copying() {
    let mut source = String::from(concat!(
        "module m\n",
        "const fn grow(f: const fn(i64) -> i64, step: i64) -> i64 =>\n",
        "    if step == 0 { f(1) } else { grow(fn(n) {\n",
    ));
    for index in 1..=127 {
        writeln!(source, "        let a{index} = f(n)").unwrap();
    }
    source.push_str(concat!(
        "        return a127\n",
        "    }, step - 1) }\n",
        "const fn identity(value: i64) -> i64 => value\n",
        "test growing { assert grow(identity, 2) == 1 }\n",
        "test independent { assert 2 + 2 == 4 }\n",
    ));
    let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
    let expected = "m.hgl:3:34 the hgraph target does not write a function argument to `grow` whose specialization copies more than 200000 nodes yet";
    assert_eq!(emitted.reported, [expected]);
    assert_eq!(emitted.blocked("growing").as_deref(), Some(expected));
    assert_eq!(emitted.blocked("independent"), None);
}

/// TYPE-18, GEN-13: Type-valued generic struct arguments emit as structural
/// `hglrt::type_tag` template arguments carrying canonical type identity,
/// keeping identical types unified and distinct cross-module types separate.
#[test]
fn type_valued_generic_struct_arguments_emit_with_canonical_identity() {
    let emitted = emit(&[
        (
            "a.hgl",
            r#"
module a
export struct Quote { value: i64 }
"#,
        ),
        (
            "b.hgl",
            r#"
module b
export struct Quote { value: i64 }
"#,
        ),
        (
            "m.hgl",
            r#"
module m
use a as left
use b as right

struct Tagged<const Kind: Type> { value: i64 }
struct Wrapped<const Kind: Type> { inner: Tagged<Kind> }
const fn one() -> i64 => 1

test tag {
    let x = 1
    let a = Tagged<type(1)>(value: 7)
    let b: Tagged<type(x)> = a
    let c: Tagged<type(one())>? = null
    let d = Wrapped<type(x)>(inner: b)
    let q1 = Tagged<type(left::Quote(value: 1))>(value: 1)
    let q2 = Tagged<type(right::Quote(value: 1))>(value: 2)
}
"#,
        ),
    ]);
    assert_eq!(emitted.blocked("tag"), None);
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .expect("module types header")
        .text;
    assert!(
        types.contains("template <auto Kind_p_>\nstruct Tagged"),
        "{types}"
    );
    assert!(
        types.contains("template <auto Kind_p_>\nstruct Wrapped"),
        "{types}"
    );
    let body = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("module implementation")
        .text;
    assert!(body.contains("::hglrt::type_tag{\"i64\"}"), "{body}");
    // Cross-module same-named structs emit distinct declaration identities
    // alongside their canonical spelling for display (TYPE-18, FMT-5).
    assert!(body.contains("::hglrt::type_tag{\"declaration("), "{body}");
    assert!(body.contains(", \"Quote\"}"), "{body}");
}

/// TYPE-18, FMT-5, GEN-13 (#1638, #1676): a `str` or `duration` generic
/// struct argument crosses a real value parameter and return as a structural
/// `hglrt::type_tag`: its key (`ConstantValue::key`) tells values apart, and
/// its text is the one FMT-5 writes. Equal durations written differently
/// give one tag; `str` arguments with quotes and commas stay distinct.
#[test]
fn str_and_duration_struct_arguments_emit_a_key_and_a_display_text() {
    let emitted = emit(&[(
        "m.hgl",
        r#"
module m

struct Timed<const span: duration> { value: i64 }
struct Two<const first: str, const second: str> { value: i64 }

const fn same(a: Timed<5m>) -> Timed<300s> => a
const fn negative(a: Timed<-250ms>) -> Timed<-250ms> => a
const fn sub_second(a: Timed<1500ms>) -> Timed<1s500ms> => a
const fn zero(a: Timed<0s>) -> Timed<0us> => a
const fn micro(a: Timed<1us>) -> Timed<1us> => a
const fn plain(a: Two<"x, y", "z">) -> Two<"x, y", "z"> => a
const fn shifted(a: Two<"x", "y, z">) -> Two<"x", "y, z"> => a
const fn quoted(a: Two<"a\"b", "c">) -> Two<"a\"b", "c"> => a
"#,
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let text: String = emitted
        .output
        .files
        .iter()
        .filter(|file| file.path.starts_with("modules/"))
        .map(|file| file.text.as_str())
        .collect();
    let tag = |key: &str, spelling: &str| format!("::hglrt::type_tag{{{key:?}, {spelling:?}}}");
    // Equal durations, written two ways, are one key and one text.
    assert!(text.contains(&tag("300000000us", "5m")), "{text}");
    assert!(!text.contains("300s"), "{text}");
    assert!(text.contains(&tag("-250000us", "-250ms")), "{text}");
    assert!(text.contains(&tag("1500000us", "1s500ms")), "{text}");
    assert!(text.contains(&tag("0us", "0s")), "{text}");
    assert!(text.contains(&tag("1us", "1us")), "{text}");
    // A `str`'s key and text are its literal; a comma does not join or
    // split two arguments, and a quote is escaped.
    assert!(text.contains(&tag("\"x, y\"", "\"x, y\"")), "{text}");
    assert!(text.contains(&tag("\"y, z\"", "\"y, z\"")), "{text}");
    assert!(text.contains(&tag("\"a\\\"b\"", "\"a\\\"b\"")), "{text}");
    // The key differs from the text where a value has two spellings only.
    assert!(!text.contains(&tag("5m", "5m")), "{text}");
}

/// TYPE-18, Proposed: source connection checking awaits its diagnostic,
/// but the target never writes a temporal Type or a value that holds one.
#[test]
fn type_connections_decline_on_the_target() {
    let emitted = emit(&[(
        "m.hgl",
        r#"
module m
export fn descriptor(value: Type) -> Type => value
export fn descriptors(value: list<Type>) -> list<Type> => value
"#,
    )]);
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("temporal value of `Type`"))
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("list<Type>"))
    );
}

/// TYPE-18: primitive type-call operands whose old stubs have no type
/// remain a clean target decline until #874 settles those spellings.
#[test]
fn type_queries_of_untyped_primitive_calls_decline_cleanly() {
    for operand in ["str(1)", r#"bytes("a")"#, "any(1)"] {
        let source = format!("module m\ntest query {{ assert type({operand}) == type(1) }}\n");
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        let blocked = emitted
            .blocked("query")
            .expect("the unresolved operand is declined");
        assert!(
            blocked.contains("a type value that is not resolved"),
            "{operand}: {blocked}"
        );
    }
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
    assert!(!call.contains("checked_value"), "{call}");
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
        // The selection: a node of its own whose result designates the
        // child the index counts from the current end, the list an input
        // it observes and the index a constant connection (FN-3).
        "::hgraph::In<\"list\", ::hgraph::TSL<::hgraph::TS<::hgraph::Int>>, ::hgraph::InputValidity::Unchecked> list_",
        "::hgraph::In<\"index\", ::hgraph::TS<::hgraph::Int>> index_",
        "::hglrt::select_element(list_, index_, out_);",
        "const auto port_01_ = ::hglrt::constant<::hgraph::Int>(wiring_, ::hglrt::neg__i64(1));",
        "::hgraph::wire<selected_00_>(wiring_, values_hgl, port_01_).as<::hgraph::TS<::hgraph::Int>>()",
        // A `const` parameter's value is not known where the graph is
        // written, so its read is the selection too, the value wired as
        // a constant connection (FN-3).
        "const auto port_01_ = ::hglrt::constant<::hgraph::Int>(wiring_, n_hgl);",
        // A nonnegative constant is a direct child selection, no node
        // (Core #209's control).
        "::hglrt::element_port(values_hgl, 1)",
        // A fixed list's index is unchanged: its positions are all known
        // when the graph is wired.
        "::hglrt::element_port(values_hgl, ::hglrt::neg__i64(1))",
    ] {
        assert!(unit.contains(written), "{written} in\n{unit}");
    }
    // The literal, the module constant and the `const` parameter each
    // make one selection.
    assert_eq!(
        unit.matches("::hglrt::select_element(").count(),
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
                "operator choose_member<R>(value: any) -> R\n",
                "impl const fn choose_member<T>(value: T) -> T => value\n",
                "operator inspect_any<R>(value: any) -> i64\n",
                "impl const fn inspect_any<T>(value: T) -> i64 => 7\n",
                "operator energy<T, const N: i64>(values: list<T, N>) -> i64\n",
                "impl const fn energy<U>(values: list<U>) -> i64 => 0\n",
                "abstract struct Base { x: i64 }\n",
                "struct Child : Base { y: i64 }\n",
                "operator pick_base<T>(value: T, other: T) -> i64\n",
                "impl const fn pick_base<U>(value: Base, other: U) -> i64 => 0\n",
                "const fn direct<T>(value: T) -> T => value\n",
                "fn direct<T>(value: T) -> T => value\n",
                "instantiate choose<i64>, pair<i64, _>\n",
                "instantiate choose_member<i64>, inspect_any<i64>\n",
                "instantiate energy<i64, 2>\n",
                "instantiate pick_base<Child>\n",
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

/// TYPE-16: `delta<atomic<W?>>` emits `hglrt::nullable_delta<W, W>`, and
/// a struct's field or a tuple's position holds `std::optional` of that
/// optional delta so a published null stays distinct from no change.
/// A list's and a dictionary's delta of such members holds it (#1137).
#[test]
fn atomic_nullable_composite_deltas_emit_optional_wrapper() {
    let emitted = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "struct Quote { bid: i64 }\n",
            "struct Page {\n",
            "    lines: atomic<list<i64>?>\n",
            "    quote: atomic<Quote?>\n",
            "    title: str\n",
            "}\n",
            "const fn empty_own() -> delta<atomic<list<i64>?>> => delta<atomic<list<i64>?>>()\n",
            "const fn full_own() -> delta<atomic<list<i64>?>> => delta<atomic<list<i64>?>>(value: [1, 2])\n",
            "const fn read_own(change: delta<atomic<list<i64>?>>) -> list<i64>? => change.value\n",
            "const fn page_null() -> delta<Page> => delta<Page>(lines: delta<atomic<list<i64>?>>())\n",
            "const fn page_bare() -> delta<Page> => delta<Page>(lines: [1, 2], quote: Quote(bid: 7))\n",
            "const fn tup_delta() -> delta<tuple<atomic<list<i64>?>, str>> => (delta<atomic<list<i64>?>>(), null)\n",
        ),
    )]);
    assert_eq!(emitted.reported, Vec::<String>::new());
    let types = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .unwrap()
        .text;
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let list_opt =
        "::hglrt::nullable_delta<::hglrt::list<::hgraph::Int>, ::hglrt::list<::hgraph::Int>>";
    assert!(
        types.contains(&format!("::std::optional<{list_opt}> lines_hgl;")),
        "expected optional atomic delta field in d_::Page:\n{types}"
    );
    assert!(
        types.contains("::std::optional<::hglrt::nullable_delta<::hgl::m_hgl::m_::Quote_hgl, ::hgl::m_hgl::m_::Quote_hgl>> quote_hgl;"),
        "expected optional atomic struct delta field in d_::Page:\n{types}"
    );
    assert!(
        unit.contains(&format!(
            "::std::tuple<::std::optional<{list_opt}>, ::std::optional<::hgraph::Str>>"
        )),
        "expected tuple delta with optional atomic delta:\n{unit}"
    );

    // List and dictionary deltas with atomic members, directly or inside a
    // tuple, name the member's delta (#1137).
    let members = emit(&[(
        "m.hgl",
        concat!(
            "module m\n",
            "const fn list_atomic(change: delta<list<atomic<list<i64>?>>>) -> bool => true\n",
            "const fn dict_atomic(change: delta<dict<str, atomic<list<i64>?>>>) -> bool => true\n",
            "const fn list_tuple_atomic(change: delta<list<tuple<atomic<list<i64>?>, i64>>>) -> bool => true\n",
        ),
    )]);
    assert_eq!(members.reported, Vec::<String>::new());
    let unit = &members
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let list = "::hglrt::list<::hgraph::Int>";
    let entry = format!("::std::tuple<::std::optional<{list}>, ::hgraph::Int>");
    let entry_delta =
        format!("::std::tuple<::std::optional<{list_opt}>, ::std::optional<::hgraph::Int>>");
    for written in [
        format!("::hglrt::list_delta<::hglrt::list<::std::optional<{list}>>, {list_opt}>"),
        format!("::hglrt::dict_delta<::hgraph::Str, ::std::optional<{list}>, {list_opt}>"),
        format!("::hglrt::list_delta<::hglrt::list<{entry}>, {entry_delta}>"),
    ] {
        assert!(unit.contains(&written), "Missing {written}:\n{unit}");
    }
}

/// TYPE-4, TYPE-5, TYPE-6, TYPE-9: constructors and keyed literals for structs
/// with composite `atomic<...>` fields emit their ordinary payload values;
/// recursive structs through `atomic<Node?>` or `atomic<list<Tree>>` remain
/// reported by the target's TYPE-6 layout limit.
#[test]
fn composite_atomic_field_constructors_emit_and_recursive_layouts_stay_reported() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Lines {\n",
                "    lines: atomic<list<i64>>\n",
                "}\n",
                "struct Opt {\n",
                "    lines: atomic<list<i64>?>\n",
                "}\n",
                "const fn l1() -> Lines => Lines(lines: [1, 2])\n",
                "const fn o1() -> Opt => Opt(lines: [1, 2])\n",
                "const fn o2() -> Opt => Opt(lines: null)\n",
                "const fn o4(given: list<i64>?) -> Opt => Opt(lines: given)\n",
                "const fn ko1() -> Opt => {lines: [1, 2]}\n",
                "test reads {\n",
                "    assert l1().lines == [1, 2]\n",
                "    assert o1().lines == [1, 2]\n",
                "    assert o2().lines == null\n",
                "    assert o4(null).lines == null\n",
                "    assert o4([3, 4]).lines == [3, 4]\n",
                "    assert ko1().lines == [1, 2]\n",
                "}\n",
            ),
        )],
        &|name| name.starts_with("eq_"),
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
        unit.contains("::hgl::m_hgl::m_::Lines_hgl{::hglrt::list<::hgraph::Int>{1, 2}}"),
        "expected Lines constructor:\n{unit}"
    );
    assert!(
        unit.contains("::hgl::m_hgl::m_::Opt_hgl{::std::nullopt}"),
        "expected Opt null constructor:\n{unit}"
    );

    let recursive = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Node {\n",
                "    value: i64\n",
                "    next: atomic<Node?> = null\n",
                "}\n",
                "struct Tree {\n",
                "    children: atomic<list<Tree>> = []\n",
                "}\n",
                "const fn n1() -> Node => Node(value: 1, next: null)\n",
                "const fn n2() -> Node => Node(value: 1, next: Node(value: 2))\n",
                "const fn t1() -> Tree => Tree(children: [Tree()])\n",
                "test recursive_reads {\n",
                "    assert n2().next.value == 2\n",
                "    assert n1().next == null\n",
                "    assert t1().children == [Tree()]\n",
                "}\n",
            ),
        )],
        &|name| name.starts_with("eq_"),
    );
    assert_eq!(
        recursive.reported,
        [
            "m.hgl:2:8 the hgraph target does not write a struct that holds itself yet",
            "m.hgl:6:8 the hgraph target does not write a struct that holds itself yet",
        ]
    );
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

/// UNIT-14, RUN-6, #1950: the bounds of an application's run read the
/// `run_config` its store binds, by the name the store gives it, here
/// another than the run's own since a comprehension in the injection
/// binds `run_config` first.
#[test]
fn an_applications_bounds_read_the_run_config_its_store_binds() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "application m\n",
                "fn ticks() -> i64 {\n",
                "    yield 1s: 1\n",
                "}\n",
                "inject run_config{length: [for run_config in 3..<5: run_config * 1s][0]}\n",
                "eval ticks()\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(emitted.reported, Vec::<String>::new());
    let application = &emitted.output.applications[0];
    assert!(application.blocked.is_none(), "{:?}", application.blocked);
    let unit = emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .expect("the application's module unit");
    let text = &unit.text;
    let declared = text
        .lines()
        .find_map(|line| {
            let (_, rest) = line.split_once("const ::hglrt::RunConfig ")?;
            rest.split_once(' ').map(|(name, _)| name.to_string())
        })
        .expect("the store's run_config");
    let bounds = text
        .lines()
        .find(|line| line.contains("bounds_ ="))
        .expect("the run's bounds");
    for field in ["start", "end", "length"] {
        assert!(
            bounds.contains(&format!(".{field} = {declared}.{field}()")),
            "{bounds}\n{text}"
        );
    }
}

/// RUN-1, NATIVE-1, NATIVE-7, #1950: an application's entry is a temporal
/// function, native or not: its call is wired as one, whose native body
/// the target reports where it is not provided, never lifted as value
/// code; with its arguments held where each may fail (EXPR-2).
#[test]
fn an_applications_native_entry_is_wired_as_a_temporal_call() {
    for (declared, call) in [
        ("native fn source() -> i64\n", "eval source()\n"),
        (
            "native fn source(const a: i64, const b: i64) -> i64\n",
            "eval source(a: 6 // divisor, b: 7 // divisor)\n",
        ),
    ] {
        let source = format!("application m\nconst divisor: i64 = 2\n{declared}{call}");
        let emitted = emit_with(&[("m.hgl", &source)], &hgl_hgraph::runtime::provides);
        let application = &emitted.output.applications[0];
        let blocked = application.blocked.as_ref().expect("it is blocked");
        assert_eq!(
            blocked.message, "the hgraph target does not write this call of connections yet",
            "{call}"
        );
    }
}

/// TYPE-8, TYPE-14 (#1296): value-code `any` and `any?` emit as
/// `::hglrt::any` (passed by reference, not by value) and
/// `::std::optional<::hglrt::any>`, with explicit boxing for non-`any`
/// operands of `==` / `!=` and source-order holding when both may fail.
#[test]
fn any_and_nullable_any_emit_in_value_code() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Holder {\n",
                "    v: any\n",
                "    o: any? = null\n",
                "}\n",
                "const fn k_eq(p: any) -> bool => p == p\n",
                "const fn k_lit(p: any) -> bool => p == 1\n",
                "const fn k_rev(p: any) -> bool => 1 != p\n",
                "const fn k_opt(p: any? = null) -> bool => p == null\n",
                "const fn k_local() -> any? {\n",
                "    let x: any? = 1\n",
                "    return x\n",
                "}\n",
                "const fn k_ordered(items: list<i64>, a: any) -> bool => items[0] == a && a == items[1]\n",
                "const fn k_both_fail(items: list<i64>) -> bool {\n",
                "    let a: any = items[0]\n",
                "    return a == items[1]\n",
                "}\n",
                "const fn first_any(items: list<i64>) -> any => items[0]\n",
                "const fn k_two_fail(items: list<i64>) -> bool => first_any(items) == items[1]\n",
                "test t {\n",
                "    assert k_eq(1) == true\n",
                "    assert k_opt() == true\n",
                "    assert k_local() != null\n",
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
        unit.contains("::hgraph::Bool k_eq_hgl([[maybe_unused]] const ::hglrt::any& p_hgl)")
            && unit.contains("return (p_hgl == p_hgl);"),
        "expected k_eq to pass any by const ref and compare directly:\n{unit}"
    );
    assert!(
        unit.contains("return (p_hgl == ::hglrt::any(1));")
            && unit.contains("return (::hglrt::any(1) != p_hgl);"),
        "expected mixed any/value comparisons to box the non-any side:\n{unit}"
    );
    assert!(
        unit.contains("const ::hglrt::any a_hgl = ::hglrt::item(items_hgl, 0);"),
        "expected boxing a referenced element into `any` to bind by value:\n{unit}"
    );
    assert!(
        unit.contains("const ::hglrt::any left_00_ = ::hgl::m_hgl::m_::first_any_hgl(items_hgl);")
            && unit.contains(
                "const ::hglrt::any right_01_ = ::hglrt::any(::hglrt::item(items_hgl, 1));"
            ),
        "expected both-failing any equality to hold operands in source order:\n{unit}"
    );
    assert!(
        unit.contains(
            "::hgraph::Bool k_opt_hgl([[maybe_unused]] const ::std::optional<::hglrt::any>& p_hgl)"
        ) && unit.contains("return (!p_hgl.has_value());")
            && unit.contains("const ::std::optional<::hglrt::any> x_hgl = 1;"),
        "expected any? parameter, null check and local initializer:\n{unit}"
    );
}

/// TYPE-8, TYPE-14, NUM-2 (#1296): temporal `any` forms stay refused, and a
/// node taking `const p: any` wraps its configuration in `configured<any>`
/// without interning across hidden `f64` zero signs.
#[test]
fn temporal_any_stays_refused_and_any_config_is_configured_and_unique() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "fn temporal_any(x: any) -> any => x\n",
                "fn temporal_opt(x: any?) -> any? => x\n",
                "fn takes_config(const p: any, x: i64) -> i64 {\n",
                "    when { return x }\n",
                "}\n",
                "fn wire(x: i64) -> i64 => takes_config(0.0, x)\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("temporal value of `any`")),
        "{:?}",
        emitted.reported
    );
    assert!(
        emitted
            .reported
            .iter()
            .any(|message| message.contains("temporal value of `any?`")),
        "{:?}",
        emitted.reported
    );
    let unit = &emitted
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("::hglrt::configured<::hglrt::any>"),
        "expected const p: any to use hglrt::configured:\n{unit}"
    );
    assert!(
        unit.contains("wire_unique_") || unit.contains("unique"),
        "expected const p: any node wiring to disable interning for hidden f64 zero signs:\n{unit}"
    );
}

/// TYPE-8, TYPE-14, EXPR-2 (#1296): unsupported `any` / `any?` conversions are
/// refused before emitting C++, and non-empty `set<any>` / `dict<any, _>`
/// literals count as possibly failing so EXPR-2 evaluates them before a later
/// failing operand.
#[test]
fn unsupported_any_conversions_refuse_and_keyed_literals_order_failures() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Holder {\n",
                "    v: any\n",
                "}\n",
                "const BAD_CONST: any = null\n",
                "const fn take_any(p: any) -> bool => p == p\n",
                "const fn take_i64(p: i64) -> i64 => p\n",
                "const fn opt_to_any(p: any?) -> any => p\n",
                "const fn any_to_i64(p: any) -> i64 => p\n",
                "const fn opt_i64_to_any(p: i64?) -> any => p\n",
                "const fn null_local() -> i64 {\n",
                "    let x: any = null\n",
                "    return 0\n",
                "}\n",
                "const fn bad_holder(p: any?) -> Holder => Holder(v: null)\n",
                "const fn bad_holder_opt(p: any?) -> Holder => Holder(v: p)\n",
                "const fn bad_list() -> list<any> => [null]\n",
                "const fn bad_dict(p: str) -> dict<str, any> => [p: null]\n",
                "const fn bad_call_any(p: any?) -> bool => take_any(p)\n",
                "const fn bad_call_i64(p: any) -> i64 => take_i64(p)\n",
                "const fn bad_if(c: bool) -> any => if c { 1 } else { null }\n",
                "const fn bad_ok(p: any?) -> result<any, error> => ok(p)\n",
                "const fn bad_dict_read(d: dict<any, i64>, p: any?) -> i64 => d[p]\n",
                "const fn bad_dict_null(d: dict<any, i64>) -> i64 => d[null]\n",
                "const fn bad_assign(p: any?) -> i64 {\n",
                "    var x: any = 1\n",
                "    x = p\n",
                "    return 0\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    for (needle, count) in [
        ("a conversion from `any?` to `any`", 6),
        ("a conversion from `any` to `i64`", 2),
        ("a conversion from `i64?` to `any`", 1),
        ("a conversion from `null` to `any`", 6),
    ] {
        let actual = emitted
            .reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual >= count,
            "expected at least {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            emitted.reported
        );
    }

    let ordered = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "const fn take_set(s: set<any>, n: i64) -> i64 => n\n",
                "const fn take_dict(d: dict<any, i64>, n: i64) -> i64 => n\n",
                "const fn set_before_div(p: any) -> i64 => take_set([p], 1 // 0)\n",
                "const fn dict_before_div(p: any) -> i64 => take_dict([p: 1], 1 // 0)\n",
                "const fn set_before_index(p: any, items: list<any>) -> bool => {p,} == items[5]\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ordered.reported, Vec::<String>::new());
    let unit = &ordered
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("argument_00_")
            && unit.contains("argument_01_")
            && unit.contains("left_00_")
            && unit.contains("right_01_"),
        "expected EXPR-2 ordered argument evaluation when set/dict literals may fail:\n{unit}"
    );
}

/// TYPE-1, TYPE-8, TYPE-14, TYPE-16g.3, EXPR-7, EXPR-17, CTRL-10, ERR-2, ERR-4,
/// UNIT-8 (#1296 round 2): remaining unboxed/optional `any` positions refuse,
/// `delta<any?>` admits `any` and disambiguates construction, and abstract
/// structs emit `abstract_fields`.
#[test]
fn round_two_any_positions_delta_and_abstract_fields() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Link {\n",
                "    tail: Link? = null\n",
                "}\n",
                "const NONE_I64: i64? = null\n",
                "const fn with_opt_default(x: any = NONE_I64) -> bool => x == x\n",
                "const fn calls_bad_default() -> bool => with_opt_default()\n",
                "const fn bad_comp(xs: list<any?>) -> list<any> => [for x in xs: x]\n",
                "const fn bad_err(x: any) -> result<i64, str> => err(x)\n",
                "const fn bad_error_msg(x: any) -> error => error(message: x)\n",
                "const fn bad_error_code(x: any) -> error => error(message: \"m\", code: x)\n",
                "const fn bad_if_expr(p: any) -> i64 => if p { 1 } else { 0 }\n",
                "const fn bad_if_stmt(p: any) -> i64 {\n",
                "    if p { return 1 }\n",
                "    return 0\n",
                "}\n",
                "const fn bad_else_if(c: bool, p: any) -> i64 {\n",
                "    if c { return 1 } else if p { return 2 }\n",
                "    return 0\n",
                "}\n",
                "const fn bad_while(p: any) -> i64 {\n",
                "    while p { return 1 }\n",
                "    return 0\n",
                "}\n",
                "const fn bad_index_read(xs: list<i64>, p: any) -> i64 => xs[p]\n",
                "const fn bad_index_place(p: any) -> i64 {\n",
                "    var xs: list<i64> = [1]\n",
                "    xs[p] = 2\n",
                "    return xs[0]\n",
                "}\n",
                "const fn lift_link(p: Link?) -> any? => p\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    for (needle, count) in [
        ("a conversion from `i64?` to `any`", 1),
        ("a conversion from `any?` to `any`", 1),
        ("a conversion from `any` to `str`", 2),
        ("a conversion from `any` to `str?`", 1),
        ("a conversion from `any` to `bool`", 4),
        ("a conversion from `any` to `i64`", 2),
        ("a conversion from `Link?` to `any?`", 1),
    ] {
        let actual = emitted
            .reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual >= count,
            "expected at least {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            emitted.reported
        );
    }

    let ok = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "abstract struct Quote {\n",
                "    price: f64\n",
                "}\n",
                "struct Bid : Quote {}\n",
                "const fn publish(p: any) -> delta<any?> => p\n",
                "const fn publish_lit() -> delta<any?> => delta<any?>(value: 1)\n",
                "const fn publish_null() -> delta<any?> => delta<any?>(value: null)\n",
                "const fn publish_opt(p: any?) -> delta<any?> => delta<any?>(value: p)\n",
                "const fn empty_quotes(xs: list<Quote>) -> set<any> => [xs]\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ok.reported, Vec::<String>::new());
    let unit = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    let types = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/type-m.h")
        .unwrap()
        .text;
    assert!(
        unit.contains("return p_hgl;")
            && unit.contains("::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>{::hglrt::any(1)}")
            && unit.contains(
                "::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>{::std::optional<::hglrt::any>{}}"
            )
            && unit.contains(
                "::hglrt::nullable_delta<::hglrt::any, ::hglrt::any>{::std::optional<::hglrt::any>(p_hgl)}"
            ),
        "expected unambiguous delta<any?> emission:\n{unit}"
    );
    assert!(
        types.contains("struct hglrt::abstract_fields<::hgl::m_hgl::m_::Quote_hgl>")
            && types.contains("using types = ::std::tuple<::hgraph::Float>;"),
        "expected abstract_fields trait for Quote:\n{types}"
    );
}

/// TYPE-14, TYPE-16, TYPE-16g.3, EXPR-6, EXPR-16, EXPR-17, OPS-5, TST-4
/// (#1296 round 3): implicit non-`any` into `delta<any?>`, `any` in non-`any`
/// delta properties, Boolean operators/`assert`, and range bounds refuse
/// before emitting C++.
#[test]
fn round_three_any_delta_boolean_and_range_guards() {
    let emitted = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct Row {\n",
                "    x: i64\n",
                "}\n",
                "const fn implicit_i64_to_delta_opt(p: i64) -> delta<any?> => p\n",
                "const fn any_in_i64_delta(p: any) -> delta<i64?> => delta<i64?>(value: p)\n",
                "const fn any_in_struct_delta(p: any) -> delta<Row> => delta<Row>(x: p)\n",
                "const fn bad_not(p: any) -> i64 => if !p { 1 } else { 0 }\n",
                "const fn bad_and(p: any) -> bool => p && true\n",
                "const fn bad_or(p: any) -> bool => false || p\n",
                "const fn bad_range_upper(n: any) -> list<i64> => [for i in 0..<n: i]\n",
                "const fn bad_range_lower(n: any) -> list<i64> => [for i in n..<5: i]\n",
                "test bad_assert {\n",
                "    let p: any = true\n",
                "    assert p\n",
                "}\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    for (needle, count) in [
        ("a conversion from `i64` to `delta<any?>`", 1),
        ("a conversion from `any` to `i64?`", 2),
        ("a conversion from `any` to `bool`", 4),
        ("a conversion from `any` to `i64`", 2),
    ] {
        let actual = emitted
            .reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual >= count,
            "expected at least {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            emitted.reported
        );
    }
}

/// TYPE-14, TYPE-16c, TYPE-16g.3, TYPE-18, EXPR-6, OPS-5 (#1296 rounds 4-5):
/// `hgl_analyser` keeps `any?` on `delta<any?>.value` and on `any` fields of
/// struct deltas, so `type(...)` reports `"any?"`, `== null` checks
/// `.has_value()`, and `!` / `-> i64` / `-> any` refuse. Optional
/// `delta<any?>?` refuses implicit non-`any` values while admitting `any`.
#[test]
fn round_four_optional_any_delta_and_null_reads() {
    let analyser_rejected = [
        "const fn neg(d: delta<any?>) -> bool => !d.value\n",
        "const fn n(d: delta<any?>) -> i64 => d.value\n",
        "struct Row { x: any }\nconst fn neg_row(d: delta<Row>) -> bool => !d.x\n",
        "struct Row { x: any }\nconst fn n_row(d: delta<Row>) -> i64 => d.x\n",
    ];
    for snippet in analyser_rejected {
        let source = format!("module m\n{snippet}");
        let (_, _, diagnostics) = read_program(
            [("m.hgl", source.as_str())]
                .into_iter()
                .chain(hgl_analyser::CORE_FILES),
        );
        if diagnostics.has_errors() {
            continue;
        }
        let emitted = emit_with(
            &[("m.hgl", source.as_str())],
            &hgl_hgraph::runtime::provides,
        );
        assert!(
            emitted.reported.iter().any(|message| {
                message.contains("a conversion from `any` to ")
                    || message.contains("a conversion from `any?` to ")
            }),
            "expected analyser or hgraph to reject `{snippet}`, got {:?}",
            emitted.reported
        );
    }

    let refused = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct OptRow {\n",
                "    x: any?\n",
                "}\n",
                "struct Row {\n",
                "    x: any\n",
                "}\n",
                "const fn bad_row_i64(p: i64) -> delta<OptRow> => delta<OptRow>(x: p)\n",
                "const fn bad_opt_delta_i64(p: i64) -> delta<any?>? => p\n",
                "const fn bad_opt_delta_any_opt(p: any?) -> delta<any?>? => p\n",
                "const fn bad_unbox_delta_value(d: delta<any?>) -> any => d.value\n",
                "const fn bad_unbox_row_delta(d: delta<Row>) -> any => d.x\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    for (needle, count) in [
        ("a conversion from `i64` to `delta<any?>?`", 2),
        ("a conversion from `any?` to `delta<any?>?`", 1),
        ("a conversion from `any?` to `any`", 2),
    ] {
        let actual = refused
            .reported
            .iter()
            .filter(|message| message.contains(needle))
            .count();
        assert!(
            actual >= count,
            "expected at least {count} diagnostics matching `{needle}`, got {actual}:\n{:?}",
            refused.reported
        );
    }

    let ok = emit_with(
        &[(
            "m.hgl",
            concat!(
                "module m\n",
                "struct OptRow {\n",
                "    x: any?\n",
                "}\n",
                "struct Row {\n",
                "    x: any\n",
                "}\n",
                "const fn any_in_opt_row(p: any) -> delta<OptRow> => delta<OptRow>(x: p)\n",
                "const fn null_in_opt_row() -> delta<OptRow> => delta<OptRow>(x: null)\n",
                "const fn any_in_opt_delta(p: any) -> delta<any?>? => p\n",
                "const fn missing_value(d: delta<any?>) -> bool => d.value == null\n",
                "const fn present_value(d: delta<any?>) -> bool => d.value != null\n",
                "const fn missing_row_field(d: delta<Row>) -> bool => d.x == null\n",
                "const fn read_delta_value(d: delta<any?>) -> any? => d.value\n",
                "const fn tag_value(d: delta<any?>) -> str => convert<str>(type(d.value))\n",
                "const fn tag_row(d: delta<Row>) -> str => convert<str>(type(d.x))\n",
            ),
        )],
        &hgl_hgraph::runtime::provides,
    );
    assert_eq!(ok.reported, Vec::<String>::new());
    let unit = &ok
        .output
        .files
        .iter()
        .find(|file| file.path == "modules/mod-m.cpp")
        .unwrap()
        .text;
    assert!(
        unit.contains("return (!((d_hgl).value).has_value());")
            && unit.contains("return ((d_hgl).value).has_value();")
            && unit.contains("return (!((d_hgl).x_hgl).has_value());")
            && unit.contains("return p_hgl;")
            && unit.contains("\"any?\""),
        "expected optional has_value() checks, type \"any?\", and direct any -> delta<any?>? return:\n{unit}"
    );
}
