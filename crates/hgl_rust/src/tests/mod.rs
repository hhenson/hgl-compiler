//! What the transpiler writes, compared as text. The programs are analysed and
//! lowered as `hgl` does it. `crates/hgl_rust_driver` compiles and runs some
//! of them with Cargo.

mod branches;
mod candidates;
mod captures;
mod collections;
mod composites;
mod core_examples;
mod format;
mod graph_code;
mod homes;
mod hooks;
mod limits;
mod maps;
mod ordinary;
mod reductions;
mod signals;
mod sources;
mod structs;
mod traces;
mod windows;

use std::fs;

use hgl_analyser::core_base::supply_core;
use hgl_analyser::{Kept, ParsedFile, Program, analyse_with};
use hgl_diagnostics::{Diagnostics, render};
use hgl_lower::Lowered;
use hgl_parser::documentation::parse_examples;
use hgl_parser::{Entry, Limits, parse_file};
use hgl_source::SourceMap;

use crate::names::{Names, ProgramNames, crates, locals, type_name};
use crate::program::{TestPiece, krate, main, pieces};
use crate::{CALLABLE_LIMITS, Output, RETURNING_PASSES, transpile};

/// Gives `look` the lowered program of `files`, each a name and its text.
pub(crate) fn lowered<T>(files: &[(&str, &str)], look: impl FnOnce(&Lowered) -> T) -> T {
    let (seen, said) = lowering(files, look);
    assert!(!said.contains("error["), "{said}");
    seen
}

/// Parses and analyses `files` with bundled core. Returns
/// the rendered diagnostics when the front end reports an error.
pub(crate) fn analysed(files: &[(&str, &str)]) -> Result<(Program, SourceMap), String> {
    analysed_with(files, true)
}

/// Core resolved once for the programs of these tests (UNIT-11).
static KEPT: Kept = Kept::new();

/// As [`analysed`], where the compiler supplies core only if `supplied` says so. The
/// documentation examples of `files` are tests, as `hgl test` has them (SDOC-9).
fn analysed_with(files: &[(&str, &str)], supplied: bool) -> Result<(Program, SourceMap), String> {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for &(name, text) in files {
        let file = sources.add(name, text).unwrap();
        let limits = Limits::default();
        let entry = Entry::SourceFile;
        let tree = parse_file(&sources, file, entry, limits, &mut diagnostics);
        let mut read = ParsedFile::new(file, &tree).with_source(sources.file(file).clone());
        read.examples = parse_examples(&sources, file, &read.root, limits, &mut diagnostics);
        parsed.push(read);
    }
    if supplied {
        parsed.extend(supply_core(&mut sources, &mut diagnostics).unwrap());
    }
    let program = analyse_with(&parsed, &KEPT, &mut diagnostics);
    if diagnostics.has_errors() {
        return Err(render::to_string(&sources, &diagnostics));
    }
    Ok((program, sources))
}

/// As [`lowered`], and gives what lowering reports, such as a run that fails
/// admission (RUN-2). `hgl test` drops that and runs what is not blocked.
fn lowering<T>(files: &[(&str, &str)], look: impl FnOnce(&Lowered) -> T) -> (T, String) {
    let (program, sources) = analysed(files).unwrap_or_else(|said| panic!("{said}"));
    let mut diagnostics = Diagnostics::new();
    let lowered = hgl_lower::lower(
        &program,
        CALLABLE_LIMITS,
        RETURNING_PASSES,
        &mut diagnostics,
    );
    let said = render::to_string(&sources, &diagnostics);
    (look(&lowered), said)
}

/// LEX-11: a date with valid token shape still needs its fields validated.
#[test]
fn analysis_rejects_an_invalid_date_literal() {
    let files = [("m.hgl", "module m\nconst day: date = @2026-02-30\n")];
    let Err(said) = analysed(&files) else {
        panic!("accepted February 30");
    };
    assert!(
        said.contains("error[parse/date_time.invalid_field]"),
        "{said}"
    );
}

/// What is written for `files`, and each report: its line and what it is of.
pub(crate) fn written(files: &[(&str, &str)]) -> (Output, Vec<String>) {
    lowered(files, |lowered| {
        let mut diagnostics = Diagnostics::new();
        let output = transpile(lowered, &mut diagnostics);
        let said = diagnostics.as_slice().iter();
        let said = said.map(|report| said_at(lowered, report)).collect();
        (output, said)
    })
}

/// The name in the catalogue, if any, and the `LINE: WHAT` of each report on the module
/// `source`.
fn refusals(source: &str) -> Vec<(Option<&'static str>, String)> {
    lowered(&[("m.hgl", source)], |lowered| {
        let mut diagnostics = Diagnostics::new();
        transpile(lowered, &mut diagnostics);
        let reports = diagnostics.as_slice().iter();
        reports
            .map(|report| (report.unsupported_reason, said_at(lowered, report)))
            .collect()
    })
}

/// `LINE: WHAT` of a report that the target does not write something yet.
fn said_at(lowered: &Lowered, report: &hgl_diagnostics::Diagnostic) -> String {
    let what = report
        .message
        .strip_prefix("the hgl-rust target does not write ");
    let what = what.and_then(|what| what.strip_suffix(" yet")).unwrap();
    let line = lowered.program.line_of(report.primary).unwrap();
    format!("{line}: {what}")
}

/// The only file written for the module text `source`, and the reports.
pub(crate) fn module(source: &str) -> (String, Vec<String>) {
    let (output, said) = written(&[("m.hgl", source)]);
    let text = output.files.first().map(|file| file.text.clone());
    (text.unwrap_or_default(), said)
}

/// The text of the crate `name`.
pub(crate) fn crate_text<'a>(output: &'a Output, name: &str) -> &'a str {
    let path = format!("crates/{name}/src/lib.rs");
    let file = output.files.iter().find(|file| file.path == path);
    &file.unwrap_or_else(|| panic!("no {path}")).text
}

/// `text` has each of `parts`.
pub(crate) fn holds(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// Whether the crate `name`, one of `made`, uses the crate `used`.
pub(crate) fn uses(made: &[crate::Crate], name: &str, used: &str) -> bool {
    let made = made.iter().find(|made| made.name == name);
    made.unwrap().uses.iter().any(|name| name == used)
}

pub(crate) fn golden(path: &str) -> String {
    let goldens =
        hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../hgl_rust_driver/tests/goldens");
    let text = fs::read_to_string(goldens.join("scalar").join(path)).unwrap();
    text.replace("\r\n", "\n")
}

/// The golden is a program whose nodes and value functions are by hand, from before the
/// emitter wrote any. All the rest of it is what the emitter writes for its HGL.
#[test]
fn the_golden_is_what_is_written_but_for_its_nodes() {
    let (common, scalar) = (golden("hgl/common.hgl"), golden("hgl/scalar.hgl"));
    let files = [("hgl/common.hgl", &*common), ("hgl/scalar.hgl", &*scalar)];
    lowered(&files, |lowered| {
        let names = ProgramNames::of(lowered);
        let index = |path| lowered.program.module_index(path).unwrap();
        let (common, scalar) = (index("bench.common"), index("bench.scalar"));

        // The golden hand-wires the lifted piece. Compare the unchanged
        // graph callers and test bodies, and check the new dependency itself.
        let made = pieces(lowered, &names, scalar);
        let graphs: Vec<_> = made
            .declarations
            .iter()
            .filter(|piece| !piece.text.is_empty())
            .collect();
        assert_eq!(graphs.len(), 4);
        assert!(graphs[0].text.contains("fn step("));
        assert!(graphs[1].text.contains("crate::step("));
        let tests: Vec<&TestPiece> = made.tests.iter().collect();
        let (file, used) = krate(lowered, &names, scalar, &graphs, &tests);
        assert_eq!(file.path, "crates/bench_scalar/src/lib.rs");
        assert_eq!(
            used.uses,
            [
                "bench_common",
                "hgl_engine",
                "hgl_test_host",
                "hgl_value_rules"
            ]
        );
        let expected = golden(&file.path);
        for graph in &graphs[2..] {
            assert!(expected.contains(&graph.text), "{}", graph.text);
        }
        for test in &tests {
            assert!(expected.contains(&test.piece.text), "{}", test.piece.text);
        }

        // Of the other module a node alone is there: the head is the same.
        let (file, used) = krate(lowered, &names, common, &[], &[]);
        assert_eq!(used.uses, ["hgl_engine"]);
        assert!(golden(&file.path).starts_with(&file.text));

        let identity = |name: &str| format!("bench.scalar::{name}");
        let runs: Vec<_> = tests.iter().map(|test| &*test.function).collect();
        let runs: Vec<_> = runs
            .iter()
            .map(|name| {
                (
                    identity(name),
                    names.crates[scalar].clone(),
                    (*name).to_owned(),
                )
            })
            .collect();
        let (file, used) = main(&runs);
        assert_eq!(file.path, "program/src/main.rs");
        assert_eq!(file.text, golden(&file.path));
        assert_eq!(used.uses, ["bench_scalar", "hgl_test_host"]);
    });
    // The emitter writes the program whole, its source too.
    let (output, said) = written(&files);
    assert_eq!(said, [""; 0]);
    let paths: Vec<_> = output.files.iter().map(|file| &*file.path).collect();
    assert_eq!(
        paths,
        [
            "crates/bench_common/src/lib.rs",
            "crates/bench_scalar/src/lib.rs",
            // UNIT-11: what the programs reach of core.
            "crates/core_/src/lib.rs",
            "program/src/main.rs"
        ]
    );
    for test in &output.tests {
        assert!(test.blocked.is_none());
        assert_eq!(test.statements.len(), 1);
    }
}

/// TIME-6, TYPE-7, TYPE-14: a cell holds any ordinary value in the form of a local, and a
/// node takes, keeps and gives a member of an enum in the form that a connection has.
#[test]
fn cells_and_members_have_the_form_of_their_type() {
    let (text, said) = module(
        "module m
enum Side { buy = 4, sell }
fn turned(side: Side) -> Side {
    state last: Side = Side.buy
    cache seen: list<i64> = []
    cache maybe: i64? = null
    when {
        let before = last
        last = side
        seen = [len(seen)]
        if maybe == null { maybe = seen[0] }
        seen[0] += 1
        switch side {
            case .buy: { return before }
            case .sell: { return Side.buy }
        }
    }
}
",
    );
    assert!(said.is_empty(), "{said:?}");
    for part in [
        "side: Wire<::hgl_engine::types::Member>",
        "last: ::hgl_engine::types::Member, seen: ::std::vec::Vec<i64>, maybe: ::std::option::Option<i64>, } }",
        "let last: ::hgl_engine::types::Member = ::hgl_engine::types::Member::new(0, \"Side.buy\");",
        "self.seen = ",
        "&self.seen",
        // The cell itself is borrowed for the write, and not a copy of it.
        "let temp3 = &mut self.seen;",
        "::hgl_engine::collections::element_mut(temp3, temp10)",
        // The arms write the output, whose name the selector does not take.
        "temp1 if temp1 == ::hgl_engine::types::Member::new(0, \"Side.buy\") => {",
        "type Out = ::hgl_engine::types::Member;",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// CAP-8, OPS-4, TYPE-7: the level of a log is a member of core's enum, and the number of a
/// member comes of its place.
#[test]
fn a_level_and_a_number_are_of_a_member() {
    let (text, said) = module(
        "module m
enum Side { buy = 4, sell = 7 }
fn told(x: i64) -> i64 {
    inject logger
    when {
        log_message(logger, logger.level, \"at the level\")
        return x + convert<i64>(logger.level)
    }
}
fn numbered(side: Side) -> i64 { when { return convert<i64>(side) } }
",
    );
    assert!(said.is_empty(), "{said:?}");
    for part in [
        "::hgl_engine::types::Member::new(3, \"LogLevel.error\")][",
        ".level() as usize]",
        "i64::from(([",
        "([4, 7] as [i64; 2])[(",
        ").index() as usize]",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// FN-7, CTRL-5, CTRL-6: a hook runs a call for its effect, in a branch and in a block
/// too, and a block that stands as a statement keeps its own scope.
#[test]
fn a_hook_runs_calls_and_blocks_as_statements() {
    let (text, said) = module(
        "module m
fn noted(x: i64) -> i64 {
    when {
        write(\"first\")
        { let y = x + 1
            write(format(\"second {}\", y))
            42 }
        if x > 1 { write(\"third\")
            12 // x }
        switch x {
            case 1: { write(\"fourth\") }
            default: { return 0 }
        }
        return x
    }
}
",
    );
    assert!(said.is_empty(), "{said:?}");
    for part in [
        "first",
        "second",
        "third",
        "let _ = 42_i64;",
        "12_i64",
        "fourth",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// ERR-2, ERR-5, ERR-15, CAP-6: a `get` of the store is a `result` where one is held, gives
/// its failure as that of a function which gives a `result`, and ends a node otherwise.
#[test]
fn a_get_of_the_store_is_a_result() {
    let (text, said) = module(
        "module m
const fn found(store: GlobalState) -> result<i64, error> {
    let n: i64 = get<i64>(store, \"a\")
    return ok(n + 1)
}
fn held(x: i64) -> bool {
    inject global_state
    when {
        let seen = get<i64>(global_state, \"a\")
        return is_ok(seen)
    }
}
fn taken(x: i64) -> i64 {
    inject global_state
    when { return get<i64>(global_state, \"a\") }
}
",
    );
    assert!(said.is_empty(), "{said:?}");
    for part in [
        ".get::<i64>(\"a\", crate::at(3)) }) { Ok(temp3) => temp3, \
         Err(temp3) => return Ok(::hgl_engine::Outcome::Err(temp3.into())) })",
        "::hgl_engine::Outcome::from({ ",
        ".get::<i64>(\"a\", crate::at(15)) })?",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// TIME-5, TIME-9: the first value of a cell is made before any evaluation, where nothing
/// says what woke the node. The analyser leaves the call unread there, which is named where
/// it stands, and no Rust is written for it.
#[test]
fn a_first_value_does_not_ask_what_woke_the_node() {
    let (text, said) = module(
        "module m
fn woken(x: i64) -> bool {
    inject scheduler
    state woken: bool = scheduled()
    when { return woken }
}
fn doubled(x: i64) -> i64 { when { return x + x } }
",
    );
    // The analyser leaves the selector unread outside a hook.
    assert_eq!(said, ["4: an unresolved call (Unread)"]);
    assert!(text.contains("fn doubled("), "{text}");
    assert!(!text.contains("_timer_woke"), "{text}");
}

/// TIME-6: a cell is a field of the piece, made at each start from the settings and the
/// cells before it. One of a type with no form is named where it stands.
#[test]
fn a_cell_is_a_field_of_the_piece() {
    let (text, said) = module(
        "module m
fn seeded(x: i64, const seed: i64) -> i64 {
    state total: i64 = seed
    cache first: i64 = total
    when { total = first
        return total }
}
fn listed(x: i64) -> i64 {
    state seen: any = 1
    when { return x }
}
",
    );
    assert_eq!(said, ["9: the `state` cell `seen`"]);
    for part in [
        "stored! { struct Node { total: i64, first: i64, } }",
        "            let seed = *temp1;\n            let total: i64 = seed;\n            \
         let first: i64 = total;\n            Ok(Self { total, first, })\n",
        "self.total = self.first;",
        "let temp2 = self.total;",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// A module's crate can be read back to its path, and stays clear of every
/// crate that a program has anyway.
#[test]
fn two_modules_are_two_crates() {
    let paths = [
        "bench.common",
        "a.b_c",
        "a_b.c",
        "core2",
        "core",
        "test",
        "match",
        "self",
        "hgl.engine",
        "hgl.program",
        "hgl.test_host",
        "hgl.value_rules",
        "hgl.test.host",
        "hgl.value.rules",
        "a_",
        "a._b",
        "Case",
        "case",
        "tests",
    ];
    assert_eq!(
        crates(paths.into_iter()),
        [
            "bench_common",
            "a_b_1c",
            "a_1b_c",
            "core2",
            "core_",
            "test_",
            "match_",
            "self_",
            "hgl_engine_",
            "hgl_program_",
            "hgl_test_1host",
            "hgl_value_1rules",
            "hgl_test_host_",
            "hgl_value_rules_",
            "a_1",
            "a__1b",
            "Case",
            "case_",
            "tests",
        ]
    );
}

/// LEX-1, UNIT-1: Windows device names are valid modules. Their crates
/// must also stay distinct on a case-insensitive file system.
#[test]
fn device_names_are_free_as_modules() {
    let names = ["con", "PrN", "AUX", "nul", "NUL", "com0", "lpt10", "nul.x"];
    assert_eq!(
        crates(names.into_iter()),
        [
            "con_", "PrN_", "AUX_", "nul_", "NUL__", "com0", "lpt10", "nul_x"
        ]
    );
    for prefix in ["CoM", "lpt"] {
        for digit in 1..=9 {
            let name = format!("{prefix}{digit}");
            assert_eq!(crates([name.as_str()].into_iter()), [format!("{name}_")]);
        }
    }
}

/// LEX-1, UNIT-12. An HGL name stays as it is where generated Rust has no use for
/// it, and two of them never become one.
#[test]
fn a_name_is_kept_where_it_can_be() {
    let mut names = Names::default();
    let given = [
        ("a_", "a_"),
        ("_a", "_a"),
        ("a__b", "a__b"),
        ("union", "union"),
        ("temp", "temp"),
        ("match", "match_"),
        ("match_", "match__"),
        ("self", "self_"),
        ("Self", "Self_"),
        ("crate", "crate_"),
        ("wiring", "wiring_"),
        ("at", "at_"),
        ("Wire", "Wire_"),
        ("In", "In_"),
        ("None", "None_"),
        ("temp0", "temp0_"),
        ("temp0_", "temp0__"),
        ("input0", "input0_"),
        ("positions_0", "positions_0_"),
        ("member0", "member0_"),
        ("anonymous0", "anonymous0_"),
        // Another declaration of that name.
        ("a_", "a__"),
    ];
    for (hgl, rust) in given {
        assert_eq!(names.give(hgl), rust, "{hgl}");
    }
    let bodies = ["x", "in", "y", "gen", "y"];
    assert_eq!(locals(bodies.into_iter()), ["x", "in_", "y", "gen_", "y"]);
    assert_eq!(type_name("running_sum"), "RunningSum");
}

/// LEX-1, UNIT-12. Generated names share a scope with ordinary locals.
#[test]
fn synthetic_locals_are_rust_identifiers_and_keep_their_bindings() {
    let bindings = [
        "pack_entry_2",
        "$pack_entry_2",
        "$field_loop_3",
        "field_loop_3",
        "$pack_entry_2",
        "pack_entry_2",
    ];
    assert_eq!(
        locals(bindings.into_iter()),
        [
            "pack_entry_2",
            "pack_entry_2_",
            "field_loop_3",
            "field_loop_3_",
            "pack_entry_2_",
            "pack_entry_2",
        ]
    );
}

/// The helpers of two tests may have one name (TST-1), and a call finds its own.
/// A test may have the name of the function it calls.
#[test]
fn each_test_calls_its_own_helper() {
    let (text, said) = module(
        "module m\n\
         fn quiet(const n: i64) { }\n\
         test one {\n    fn own(const n: i64) { quiet(n) }\n    eval own(1)\n}\n\
         test quiet {\n    fn own(const n: i64) { quiet(2) }\n    eval own(3)\n}\n",
    );
    assert_eq!(said, [""; 0]);
    for part in [
        "\nfn own(wiring: &mut Wiring, n: i64) {\n    { let Some(_graph) = wiring.enter_graph(crate::at(4)) else { return; }; crate::quiet(wiring, n) };\n    if wiring.failure().is_some() {\n        return;\n    }\n}\n",
        "\nfn own_(wiring: &mut Wiring, n: i64) {\n    { let Some(_graph) = wiring.enter_graph(crate::at(8)) else { return; }; crate::quiet(wiring, 2) };\n    if wiring.failure().is_some() {\n        return;\n    }\n}\n",
        "    pub fn one(test",
        "            { let Some(_graph) = wiring.enter_graph(crate::at(5)) else { return; }; crate::own(wiring, 1) };\n",
        "    pub fn quiet(test",
        "            { let Some(_graph) = wiring.enter_graph(crate::at(9)) else { return; }; crate::own_(wiring, 3) };\n",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// A function that reaches a form left out is left out too, through any number
/// of calls, and one beside it is written. The test names the first form that
/// it needs, with its line.
#[test]
fn what_reaches_a_form_left_out_is_left_out() {
    let source = "module m\n\
        fn ticks(const n: i64) -> i64 {\n    \
            state seen: any = 1\n    \
            { yield 1us: n } }\n\
        fn inner(const n: i64) -> i64 => ticks(n)\n\
        fn outer(const n: i64) -> i64 => inner(n)\n\
        fn text(value: str) -> str => value\n\
        fn kept(value: i64) -> i64 => value\n\
        export fn quiet(const n: i64) { for k in 0..<n { } }\n\
        test reaches { eval outer(1) }\n\
        test runs { eval quiet(1) }\n\
        test asserts {\n    eval quiet(1)\n    assert true\n}\n\
        test given { eval kept([1]) }\n\
        test bounded { eval{length: 1us} quiet(1) }\n";
    let blocked = lowered(&[("m.hgl", source)], |lowered| {
        let output = transpile(lowered, &mut Diagnostics::new());
        let tests = output.tests.iter().map(|test| {
            let blocked = test.blocked.as_ref();
            blocked.map(|report| said_at(lowered, report))
        });
        tests.collect::<Vec<_>>()
    });
    let blocked: Vec<_> = blocked.iter().map(Option::as_deref).collect();
    assert_eq!(
        blocked,
        [Some("3: the `state` cell `seen`"), None, None, None, None,]
    );
    let (output, said) = written(&[("m.hgl", source)]);
    assert_eq!(said, ["3: the `state` cell `seen`"]);
    let text = &output.files[0].text;
    let functions = text.matches("fn ").count();
    // `text`, `kept`, `quiet`, the bounded eval’s `at` helper and four tests.
    assert_eq!(functions, 8, "{text}");
    assert!(text.contains("\nfn kept(") && text.contains("\npub fn quiet("));
    // The `main` runs those four alone.
    assert_eq!(output.files[1].text.matches("Test {").count(), 4);
    for test in [
        "::m::tests::runs",
        "::m::tests::asserts",
        "::m::tests::given",
        "::m::tests::bounded",
    ] {
        assert!(output.files[1].text.contains(test));
    }
}

/// SVC-11: a test that binds an adaptor is not run without it, whether or not
/// its runs call what it serves (item 10), are admitted (item 8) or are there
/// at all. Nor is a run that calls a service that nothing binds.
#[test]
fn a_test_with_a_service_is_blocked() {
    let source = "module m
feed prices() -> i64
adaptor still serves prices { prices = 0 }
adaptor again serves prices { prices = 1 }
fn quiet(const n: i64) { }
fn client(const n: i64) -> i64 => prices()
test runs { eval quiet(1) }
test binds {
    bind still
    eval quiet(1)
}
test only {
    bind still
}
test twice {
    bind still
    bind again
    eval quiet(1)
}
test unbound { eval client(1) }
";
    let ((output, blocked, broken), said) = lowering(&[("m.hgl", source)], |lowered| {
        let output = transpile(lowered, &mut Diagnostics::new());
        let blocked = output.tests.iter().map(|test| {
            let blocked = test.blocked.as_ref();
            blocked.map(|report| said_at(lowered, report))
        });
        let blocked: Vec<_> = blocked.collect();
        // What the last run is declined for itself, and not for its client.
        let names = ProgramNames::of(lowered);
        let made = pieces(lowered, &names, lowered.program.module_index("m").unwrap());
        let broken = made.tests.last().unwrap().piece.reach.broken.as_ref();
        let broken = broken.map(|report| said_at(lowered, report));
        (output, blocked, broken)
    });
    // The two runs that fail admission, which `hgl test` does not hear of.
    assert_eq!(said.matches("error[").count(), 2, "{said}");
    let other = |line| Some(format!("{line}: a `bind` statement in a test"));
    assert_eq!(blocked[..4], [None, other(9), other(13), other(16)]);
    assert!(blocked[4].is_some());
    assert_eq!(broken.as_deref(), Some("20: a run that reaches a service"));
    let main = &output.files.last().unwrap().text;
    assert_eq!(main.matches("Test {").count(), 1, "{main}");
    assert!(main.contains("::m::tests::runs"), "{main}");
}

/// TYPE-14, UNIT-8, CTRL-12 and EXPR-17: label the unsupported argument or graph construct
/// at the location it was written, by its name in the catalogue. FN-8, FN-17: `apply` and
/// `collect`, which nothing calls, have no function of their own and are not refused.
#[test]
fn graph_refusals_name_the_construct() {
    let source = "module m
fn apply(callback: fn(i64) -> i64, x: i64) -> i64 => callback(x)
fn collect(x: i64, items: ...i64) -> i64 => x
fn call(x: i64) -> i64 => absent(x)
fn absent(x: i64, const opt: i64? = null) -> i64 => x
fn comprehend(x: i64) -> i64 {
    let xs = [for k in [1, 2]: x + k]
    return x
}
fn wait(x: i64, const again: bool) -> i64 {
    while again { }
    return x
}
fn call_implicit(x: i64) -> i64 => implicit(x)
fn implicit(x: i64, const opt: i64?) -> i64 => x
";
    let said = refusals(source);
    let said: Vec<_> = said.iter().map(|(name, said)| (*name, &**said)).collect();
    assert_eq!(
        said,
        [(
            Some("COMPREHENSION_COLLECTION"),
            "7: a list comprehension over a collection in a graph"
        ),]
    );
}

/// TIME-9: the refusal of a question of a part carries its name in the catalogue too. Those
/// of a test body are in `traces::what_no_trace_takes_is_named`, and those of a capability
/// in `sources::the_other_sources_are_named`.
#[test]
fn a_part_refusal_carries_its_name() {
    let said = refusals(
        "module m
fn asked(poke: i64, xs: list<i64, 2>) -> bool {
    when modified(poke) { return valid(xs[poke]) }
}
",
    );
    let text = "3: a question of a part at a computed index";
    assert_eq!(said, [(Some("PART_INDEX_QUESTION"), text.to_owned())]);
}

/// TIME-5, TIME-8, TYPE-10: a refusal of an expression of a node carries its name in the
/// catalogue, with and without a detail in its text.
#[test]
fn value_refusals_have_a_name() {
    let source = "module m
fn woken(x: i64) -> bool {
    inject scheduler
    state woken: bool = scheduled()
    when { return woken }
}
const fn both(a: Scheduler, b: Scheduler) { reset(a)
    reset(b) }
fn twice(x: i64) -> i64 {
    inject scheduler
    when { both(scheduler, scheduler)
        return x }
}
fn count(xs: atomic<list<f64, 3>>) -> i64 { when { return len(xs) } }
";
    let said = refusals(source);
    let said: Vec<_> = said.iter().map(|(name, said)| (*name, &**said)).collect();
    assert_eq!(
        said,
        [
            (Some("UNRESOLVED_CALL"), "4: an unresolved call (Unread)"),
            (Some("TIMER_TWICE"), "11: a timer given twice in one call"),
            (
                Some("PASS_ENTRIES"),
                "14: `Pass::Entries` in a call of `len`"
            ),
        ]
    );
}

/// TST-3, TST-4 and TST-10: tests name the first unsupported statement.
#[test]
fn test_refusals_name_the_statement() {
    let (_, said) = module(
        "module m
fn input(const x: i64) {}
test binding { let x: any = 1
    eval input(1) }
test checking { assert true }
test raising { assert raises(\"numeric.out_of_range\") { assert true } }
",
    );
    assert_eq!(said, ["3: the local type `any`"]);
}

/// TST-3, UNIT-12, FN-3: ordinary statements are written where they stand, by the writer
/// of value functions, and what follows them reads their locals.
#[test]
fn a_test_has_its_ordinary_statements() {
    let (text, said) = module(
        "module m
fn passed(x: i64) -> i64 => x
fn input(const x: i64) {}
test ordinary {
    let input0 = 1
    var sizes: list<i64> = [1, 2]
    sizes[0] = input0
    eval input(input0)
    for size in sizes { assert eval passed([size]) == [size] }
}
",
    );
    assert_eq!(said, [""; 0]);
    for part in [
        "        test.reach(1);\n        let input0_: i64 = 1_i64;\n",
        "        let mut sizes: ::std::vec::Vec<i64> = ::std::vec::Vec::<i64>::from([1_i64, 2_i64]);",
        "let temp3 = &mut sizes;",
        "::hgl_engine::collections::element_mut(temp3, temp10)",
        "{ let Some(_graph) = wiring.enter_graph(crate::at(8)) else { return; }; crate::input(wiring, input0_) };",
        "        for size in (sizes.clone()) {\n            test.evaluate::<i64>(5, None, ",
        "cells: &[(0, size)]",
        "let input0 = wiring.replay::<i64>(vec![(0, size)]);",
    ] {
        assert!(text.contains(part), "{part}\n{text}");
    }
}

/// EXPR-2: what the arguments wire is wired in the order written, and each
/// argument stands at its parameter. A default comes after them.
#[test]
fn arguments_are_wired_as_written_and_given_by_parameter() {
    let (text, said) = module(
        "module m\n\
         fn one(value: i64) -> i64 => value\n\
         fn two(value: i64) -> i64 => value\n\
         fn pair(left: i64, right: i64, const by: i64 = -7, const rate: f64 = 1.0) -> i64 => left\n\
         fn swapped(value: i64) -> i64 => pair(right: one(value), rate: -0.5, left: two(value))\n",
    );
    assert_eq!(said, [""; 0]);
    let expected = "fn swapped(wiring: &mut Wiring, value: Wire<i64>) -> Wire<i64> {\n    \
                    let temp0 = { let Some(_graph) = wiring.enter_graph(crate::at(5)) else { return wiring.replay::<i64>(vec![]); }; crate::one(wiring, value) };\n    \
                    if wiring.failure().is_some() {\n        return wiring.replay::<i64>(vec![]);\n    }\n    \
                    let temp1 = { let Some(_graph) = wiring.enter_graph(crate::at(5)) else { return wiring.replay::<i64>(vec![]); }; crate::two(wiring, value) };\n    \
                    if wiring.failure().is_some() {\n        return wiring.replay::<i64>(vec![]);\n    }\n    \
                    { let Some(_graph) = wiring.enter_graph(crate::at(5)) else { return wiring.replay::<i64>(vec![]); }; crate::pair(wiring, temp1, temp0, -7, -0.5) }\n}\n";
    assert!(text.contains(expected), "{text}");
}

/// The values that are written where they are used: literals, with a minus or not, and
/// locals. Any other has a `let` before the call (EXPR-2).
#[test]
fn a_value_is_a_literal_or_a_local() {
    let values = [
        ("-9223372036854775808", "-9223372036854775808, 0.0, true"),
        ("9223372036854775807", "9223372036854775807, 0.0, true"),
        ("by, on: false", "by, 0.0, false"),
        ("x: 1e300", "0, 1e300, true"),
        ("x: -0.0", "0, -0.0, true"),
        ("x: 100000.0", "0, 100000.0, true"),
        ("x: 3", "0, 3.0, true"),
        ("by + 1", "default_arg_1, 0.0, true"),
    ];
    let mut source = String::from(
        "module m\n\
         fn taken(value: i64, const n: i64 = 0, const x: f64 = 0.0, const on: bool = true) \
         -> i64 => value\n",
    );
    for (index, (hgl, _)) in values.iter().enumerate() {
        source.push_str(&format!(
            "fn f{index}(value: i64, const by: i64) -> i64 => taken(value, {hgl})\n"
        ));
    }
    let (text, said) = module(&source);
    let calls = text.lines().filter_map(|line| {
        let (_, given) = line.split_once("crate::taken(wiring, value, ")?;
        given.strip_suffix(") }")
    });
    let rust: Vec<_> = values.iter().map(|(_, rust)| *rust).collect();
    assert_eq!(calls.collect::<Vec<_>>(), rust);
    assert_eq!(said, [""; 0]);
}

/// CTRL-15, EXPR-16: a loop over a range wires in each pass. Its literals are
/// `i64` also where nothing says so, and a `return` in it is Rust's.
#[test]
fn a_loop_over_a_range_is_rusts() {
    let (text, said) = module(
        "module m\n\
         fn taken(value: i64, const n: i64) -> i64 => value\n\
         fn looped(value: i64, const n: i64) -> i64 {\n    \
             var last = value\n    \
             for k in -3..<5000000000 { last = taken(last, k) }\n    \
             for k in n..<4 { return last }\n    \
             return value\n}\n",
    );
    assert_eq!(said, [""; 0]);
    let expected = "    let mut last = value;\n    \
                    for k in -3_i64..5000000000 {\n        \
                    last = { let Some(_graph) = wiring.enter_graph(crate::at(5)) else { return wiring.replay::<i64>(vec![]); }; crate::taken(wiring, last, k) };\n        \
                    if wiring.failure().is_some() {\n            return wiring.replay::<i64>(vec![]);\n        }\n    }\n    \
                    for k in n..4 {\n        return last;\n    }\n    value\n}\n";
    assert!(text.contains(expected), "{text}");
}

/// CTRL-15, FN-3, CTRL-5: a trailing `for` loop after `return` in a
/// value-returning graph ends in `;` so Rust does not take its `()` as the
/// function's result. A void graph's trailing loop needs none.
#[test]
fn a_trailing_loop_after_return_ends_with_a_semicolon() {
    let (text, said) = module(
        "module m\n\
         fn after_return(x: i64, const n: i64) -> i64 {\n    \
             return x\n    \
             for k in 0..<n { }\n\
         }\n\
         fn quiet(const n: i64) {\n    \
             for k in 0..<n { }\n\
         }\n",
    );
    assert_eq!(said, [""; 0]);
    let returning = "fn after_return(\
                     wiring: &mut Wiring, x: Wire<i64>, n: i64) -> Wire<i64> {\n    \
                     return x;\n    \
                     for k in 0_i64..n {\n    };\n}\n";
    assert!(text.contains(returning), "{text}");
    let void = "fn quiet(wiring: &mut Wiring, n: i64) {\n    \
                for k in 0_i64..n {\n    }\n}\n";
    assert!(text.contains(void), "{text}");
}

/// A crate names only what it uses. The driver gets the file of a test
/// in another part of the module (UNIT-1). No directory is in the code.
#[test]
fn a_crate_names_what_it_uses() {
    let (text, _) = module("module m\nfn kept(value: bool) -> bool => value\n");
    assert!(
        text.contains("\nuse hgl_engine::{Wire, Wiring};\n\nfn kept("),
        "{text}"
    );
    assert!(!text.contains("FILE") && !text.contains("mod tests"));

    let (output, said) = written(&[
        (
            "fixture_parent/fixture_child/m.hgl",
            "module m\nfn quiet(const n: i64) { }\n",
        ),
        (
            "fixture_parent/fixture_child/more.hgl",
            "module m part more\ntest a { eval quiet(1) }\n",
        ),
    ]);
    assert_eq!(said, [""; 0]);
    let text = &output.files[0].text;
    assert_eq!(output.tests[0].statements[0].file.index(), 1);
    assert!(text.contains("test.eval::<()>(1, |wiring| {"), "{text}");
    assert!(
        text.contains(r#"::hgl_engine::Place { file: "more.hgl", line: 2 }"#),
        "{text}"
    );
    for directory in ["fixture_parent", "fixture_child"] {
        assert!(!text.contains(directory), "{text}");
    }

    // An ordinary function needs no executable when there are no tests.
    let (output, _) = written(&[("m.hgl", "module m\nconst fn one() -> i64 => 1\n")]);
    assert_eq!(output.files.len(), 1);
    assert!(output.files[0].text.contains("fn one("));
}

/// Every other form is declined by name, where it stands, and nothing of its
/// function is written.
#[test]
fn every_other_form_is_named() {
    let (text, said) = module(
        "module m
fn expects(value: i64, const n: i64) -> i64
    expect n > 0 raises \"numeric.out_of_range\"
{
    return value
}
fn constant(const n: i64) -> i64 => n
fn above(value: i64) -> bool => value > 1
fn selects(xs: rolling_window<i64, 3>, on: bool) -> rolling_window<i64, 3> => if on { xs }
fn generic<T>(value: T) -> T => value
abstract struct Point { x: list<i64> }
fn counts(value: i64) -> i64 {
    let n = 1 + 1
    return value
}
fn chooses(value: i64, const n: i64) -> i64 {
    var last = value
    if n > 1 { last = constant(1) }
    return last
}
fn first(value: list<i64>) -> i64 => value[0]
fn instance(value: i64) -> i64 => generic(value)
",
    );
    assert_eq!(
        said,
        [
            "3: an `expect` line",
            "9: an `if` that gives a connection of `rolling_window<i64, 3>`",
            "11: the field `x: list<i64>` of the struct `Point`",
            "18: an `if` in a graph",
            "21: a part of a connection",
        ]
    );
    assert!(text.contains("fn generic_i64(") && text.contains("fn instance("));
}

/// What the module text `source` has in each of its tests, without the lines that
/// each has, and the reports.
fn evals(source: &str) -> (Vec<String>, Vec<String>) {
    let (text, said) = module(source);
    let tests = text.split("    pub fn ").skip(1);
    let tests = tests.map(|test| {
        let lines = test.lines().skip(1).map(str::trim);
        let lines = lines.filter(|line| !["", "Ok(())", "}", "})?;"].contains(line));
        lines.collect::<Vec<_>>().join("\n")
    });
    (tests.collect(), said)
}

/// CEVAL-1, CEVAL-2: a trace that is written out is the engine's `replay`, each
/// value with its time: that of its place (TST-6), or its own (TST-7). The host is
/// told the type of the result.
#[test]
fn a_trace_is_a_replay() {
    let traces = [
        ("eval passed(x: [1, _, 2])", "i64", "(0, 1), (2, 2)"),
        (
            "eval passed(x: [2us: 5, 1ms: 6])",
            "i64",
            "(2, 5), (1000, 6)",
        ),
        ("eval passed([_, _, 3, _])", "i64", "(2, 3)"),
        ("eval passed([_, _])", "i64", ""),
        ("eval passed([])", "i64", ""),
        (
            "eval passed([-1, 9223372036854775807, -9223372036854775808])",
            "i64",
            "(0, -1), (1, 9223372036854775807), (2, -9223372036854775808)",
        ),
        (
            "eval passed([253402300799999998us: 1])",
            "i64",
            "(253402300799999998, 1)",
        ),
        (
            "eval flag(x: [true, _, false])",
            "bool",
            "(0, true), (2, false)",
        ),
    ];
    let mut source =
        String::from("module m\nfn passed(x: i64) -> i64 => x\nfn flag(x: bool) -> bool => x\n");
    for (index, (eval, ..)) in traces.iter().enumerate() {
        source.push_str(&format!("test t{index} {{ {eval} }}\n"));
    }
    let (written, said) = evals(&source);
    assert_eq!(said, [""; 0]);
    let expected = traces.iter().enumerate().map(|(index, (_, ty, cells))| {
        let line = index + 4;
        let function = if *ty == "bool" { "flag" } else { "passed" };
        format!(
            "test.eval::<{ty}>(1, |wiring| {{\n\
             let input0 = wiring.replay::<{ty}>(vec![{cells}]);\n\
             let temp0 = {{ let Some(_graph) = wiring.enter_graph(crate::at({line})) else {{ return; }}; crate::{function}(wiring, input0) }};\n\
             if wiring.failure().is_some() {{\nreturn;\n\
             wiring.result(temp0);"
        )
    });
    assert_eq!(written, expected.collect::<Vec<_>>());
}

/// EXPR-2: the traces are wired in the order written, and each stands at its
/// parameter. A `const` argument that is held, as two of them might fail, is a
/// literal still.
#[test]
fn traces_are_wired_as_written_and_given_by_parameter() {
    let (written, said) = evals(
        "module m\n\
         fn first(x: i64, y: f64, const n: i64, const by: i64 = -7) -> i64 => x\n\
         fn sink(x: i64) { }\n\
         test a { eval first(n: -1, y: [0.5], x: [-2, 3]) }\n\
         test b { eval sink([1])\n    eval sink([2]) }\n",
    );
    assert_eq!(said, [""; 0]);
    let first = written[0].lines().map(str::trim).collect::<Vec<_>>();
    let traces: Vec<_> = first
        .iter()
        .filter(|line| line.contains("replay"))
        .collect();
    assert!(
        traces[0].ends_with("wiring.replay::<f64>(vec![(0, 0.5)]);"),
        "{first:?}"
    );
    assert!(traces[1].ends_with("wiring.replay::<i64>(vec![(0, -2), (1, 3)]);"));
    let name = |trace: &str| trace.split(' ').nth(1).unwrap().to_string();
    let call = format!(
        "let temp0 = {{ let Some(_graph) = wiring.enter_graph(crate::at(4)) else {{ return; }}; crate::first(wiring, {}, {}, -1, -7) }};",
        name(traces[1]),
        name(traces[0])
    );
    assert!(first.contains(&&*call), "{first:?}");
    // Each run has its own inputs, and a target with no result has none.
    assert_eq!(
        written[1],
        "test.eval::<()>(1, |wiring| {\n\
         let input0 = wiring.replay::<i64>(vec![(0, 1)]);\n{ let Some(_graph) = wiring.enter_graph(crate::at(5)) else { return; }; crate::sink(wiring, input0) };\nif wiring.failure().is_some() {\nreturn;\n\
         test.eval::<()>(2, |wiring| {\n\
         let input0 = wiring.replay::<i64>(vec![(0, 2)]);\n{ let Some(_graph) = wiring.enter_graph(crate::at(6)) else { return; }; crate::sink(wiring, input0) };\nif wiring.failure().is_some() {\nreturn;"
    );
}

/// TYPE-14, TST-5, TST-8. Both spellings of null publish, holes do not.
#[test]
fn nullable_cells_keep_their_publication_times() {
    let (tests, said) = evals(
        "module m
fn maybe(x: i64?) -> i64? => x
test nullable {
    assert eval maybe([null, _, 2]) == [delta<i64?>(), _, delta<i64?>(value: 2)]
}
",
    );
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(tests[0].matches("(0, None), (2, Some(2))").count(), 2);
}

/// The `parts` are in `text`, each after the one before it.
fn in_order(text: &str, parts: &[&str]) {
    let mut from = 0;
    for part in parts {
        let found = text[from..].find(part);
        from += found.unwrap_or_else(|| panic!("{part}\n{text}")) + part.len();
    }
}

/// TST-4, EXPR-13. The left trace, the options as they are written, and the right trace are
/// evaluated in this order. With no option a trace is checked as the eval runs.
#[test]
fn a_trace_tolerance_is_given_to_the_host() {
    let (tests, said) = evals(
        "module m
fn pass(x: f64) -> f64 => x
test after { assert eval pass([1.0]) =={rel: 0.5, abs: 0.25} [1.0] }
test before { assert [1.0] !={abs: 0.25} eval pass([1.0]) }
test exact { assert eval pass([1.0]) == [1.0] }
",
    );
    assert!(said.is_empty(), "{said:?}");
    in_order(
        &tests[0],
        &[
            "let _left = test.keep::<f64>(1, None, ::hgl_test_host::Kept::Whole, |wiring, _started| {",
            "test.reach(1);\nlet temp1: f64 = 0.5_f64;\nlet temp2: f64 = 0.25_f64;\n",
            "_left.expect(::hgl_test_host::Expected { cells: &[(0, 1.0)], negated: false, left: false, \
             within: Some(::hgl_test_host::Within { abs: temp2, rel: temp1, at: crate::at(3) }) })?;",
        ],
    );
    in_order(
        &tests[1],
        &[
            "test.reach(1);\nlet temp1: f64 = 0.25_f64;\n",
            "let _right = test.keep::<f64>(1, None, ::hgl_test_host::Kept::Whole, |wiring, _started| {",
            "_right.expect(::hgl_test_host::Expected { cells: &[(0, 1.0)], negated: true, left: true, \
             within: Some(::hgl_test_host::Within { abs: temp1, rel: 0.0, at: crate::at(4) }) })?;",
        ],
    );
    in_order(
        &tests[2],
        &[
            "test.evaluate::<f64>(1, None, Some(::hgl_test_host::Expected { cells: &[(0, 1.0)], negated: false, left: false, within: None }), |wiring| {",
        ],
    );
}

/// TST-3, TST-4, TST-16. Two evals are kept and compared, and share the names of a composite
/// result. An option makes the runs of its own statements in its turn.
#[test]
fn two_evals_are_compared_after_their_options() {
    let (tests, said) = evals(
        "module m
struct Quote { bid: f64 }
fn pass(x: f64) -> f64 => x
fn same(q: Quote) -> Quote => q
test nested {
    assert eval pass([1.0]) =={abs: {
        eval pass([2.0])
        0.1
    }} eval pass([3.0])
}
test parts { assert eval same([Quote(bid: 1.0)]) != eval same([Quote(bid: 2.0)]) }
",
    );
    assert!(said.is_empty(), "{said:?}");
    in_order(
        &tests[0],
        &[
            "let _left = test.keep::<f64>(1, None, ::hgl_test_host::Kept::Change, |wiring, _started| {",
            "(0, 1.0)",
            "let temp1: f64 = ",
            "test.eval::<f64>(1, |wiring| {",
            "(0, 2.0)",
            "let _right = test.keep::<f64>(1, None, ::hgl_test_host::Kept::Change, |wiring, _started| {",
            "(0, 3.0)",
            "_left.compare(&_right, false, Some(::hgl_test_host::Within { abs: temp1, rel: 0.0, at: crate::at(6) }))?;",
        ],
    );
    let record = |name: &str| {
        let (_, kept) = tests[1]
            .split_once(&format!("let {name} = test.keep::<"))
            .unwrap();
        kept.split_once(">(1, ").unwrap().0.to_owned()
    };
    assert_eq!(record("_left"), record("_right"));
    assert!(tests[1].contains("_left.compare(&_right, true, None)?;"));
}

/// TST-7, ERR-19: construction fails inside raises, even for literal times.
#[test]
fn early_input_fails_during_wiring() {
    let (tests, said) = evals(
        r#"module m
fn pass(x: i64) -> i64 => x
test t {
    assert raises("trace.before_start") {
        eval{start: @2026-01-01T00:00:01Z} pass([@2026-01-01T00:00:00Z: 7])
    }
}
"#,
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(tests[0].contains(r#"wiring.fail(::hgl_engine::Fault::new("trace.before_start""#));
}

/// Each other trace is declined where it stands.
/// The test beside it is written. What the lines above the tests report is left out.
#[test]
fn a_trace_of_another_form_is_named() {
    let forms = [
        (
            "eval passed(x: [253402300799999999us: 5])",
            "a time of a trace past the year 9999",
        ),
        (
            "eval passed(x: eval passed(x: [1]))",
            "a trace that is not written out",
        ),
    ];
    let mut source = String::from(
        "module m\nfn passed(x: i64) -> i64 => x\n\
         fn maybe(x: i64?) -> i64? => x\ntest good { eval maybe(x: [null]) }\n",
    );
    for (index, (eval, _)) in forms.iter().enumerate() {
        source.push_str(&format!("test t{index} {{ {eval} }}\n"));
    }
    let (written, said) = evals(&source);
    assert_eq!(written.len(), 1);
    let expected = forms.iter().zip(5..);
    let expected: Vec<_> = expected
        .map(|((_, what), line)| format!("{line}: {what}"))
        .collect();
    assert_eq!(said, expected);
}

/// CAP-6, ERR-15. A read of the store can start a block, where Rust takes a bare block for a
/// statement: a `?` or a method after it needs the parentheses.
#[test]
fn a_store_read_can_start_a_block() {
    let (text, said) = module(
        "module m
fn saved(probe: i64) -> i64 {
    inject global_state
    when {
        let last: i64? = get<i64>(global_state, \"last\")
        return if has(global_state, \"a\") { get<i64>(global_state, \"a\") } else { -1 }
    }
}
",
    );
    assert_eq!(said, [""; 0]);
    // A block can stand over several lines.
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    for read in [
        r#"({ _run.global_state().get::<i64>("last", crate::at(5)) }).ok()"#,
        r#"({ _run.global_state().get::<i64>("a", crate::at(6)) })?"#,
    ] {
        assert!(text.contains(read), "{read}\n{text}");
    }
}

/// TIME-8, TIME-3, END-9. The engine lends a node's timer once at a time. An exit of a window
/// that the node keeps itself asks which inputs are active now.
#[test]
fn a_timer_is_lent_once_and_an_exit_asks_the_activity() {
    let (_, said) = module(
        "module m
const fn both(a: Scheduler, b: Scheduler) { reset(a)
    reset(b) }
fn twice(x: i64) -> i64 {
    inject scheduler
    when { both(scheduler, scheduler)
        return x }
}
",
    );
    assert_eq!(said, ["6: a timer given twice in one call"]);
    let (text, said) = module(
        "module m
fn recent(x: i64) -> rolling_window<i64, 2us, 0us> {
    inject out
    when { passivate(x)
        out = x }
}
",
    );
    assert_eq!(said, [""; 0]);
    let left = "if !(self._activity.input_woke()) { return Ok(()); }";
    assert!(text.contains(left), "{text}");
}

/// RUN-6, CRUN-3, TST-7. A bound is any ordinary value of the test. An instant in a trace
/// is counted from the start that the run then has.
#[test]
fn a_bound_of_a_run_is_worked_out_in_the_test() {
    let (tests, said) = evals(
        "module m
fn passed(x: i64) -> i64 => x
test computed { eval{length: 1us + 1us} passed(x: [1]) }
test named {
    let begins = @2026-01-05T09:30:00Z
    eval{start: begins} passed(x: [1])
}
test instant { let begins = @2026-01-05T09:30:00Z
    eval{start: begins} passed(x: [@2026-01-05T09:30:00Z: 1]) }
",
    );
    assert_eq!(said, [""; 0]);
    assert!(
        tests[2].contains("vec![((1767605400000000 - _started), 1)]"),
        "{}",
        tests[2]
    );
    assert!(tests[0].starts_with("test.reach(1);\n"), "{}", tests[0]);
    assert!(
        tests[0].contains("length: (Some(") && tests[0].contains(")).map(|time| time.micros())"),
        "{}",
        tests[0]
    );
    assert!(
        tests[1].contains("start: (Some(begins)).map("),
        "{}",
        tests[1]
    );
}

/// TIME-3, TIME-4. Only the common requirements are tested before the
/// handlers, and an explicitly selected input wakes the node by itself.
#[test]
fn written_nodes_use_lowered_wakes_and_requirements() {
    let (text, said) = module(
        "module m
fn pick(side: bool, a: f64, b: f64) -> f64 {
    when modified(side) && valid(b, a) {
        if side { return a }
        return b
    }
}
fn choose(a: i64, b: i64, gate: bool) -> i64 {
    when modified(a) && valid(a, gate) { return a }
    when modified(b) && valid(b, gate) { return b }
}
",
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(text.contains("const PASSIVE: u64 = 0b110;"), "{text}");
    assert!(text.contains("    if !(a.valid() && b.valid())"), "{text}");
    assert!(text.contains("    if side.modified() {"), "{text}");
    assert!(text.contains("const PASSIVE: u64 = 0b100;"), "{text}");
    assert!(text.contains("    if !(gate.valid())"), "{text}");
    assert!(
        text.contains("    if a.valid() && a.modified() {"),
        "{text}"
    );
    assert!(
        text.contains("    if b.valid() && b.modified() {"),
        "{text}"
    );
}

/// GEN-8, TYPE-14. Placed literals in a hook keep their optional representation.
#[test]
fn nullable_constants_in_node_hooks() {
    let (text, said) = module(
        "module m
fn has_limit<const k: i64?>(x: i64) -> bool { when { return k != null } }
fn differs<const k: i64?>(x: i64) -> bool {
    when {
        let v: i64? = x
        return v != k
    }
}
fn present(x: i64) -> bool => has_limit<3>(x)
fn absent(x: i64) -> bool => has_limit<null>(x)
fn local_limit<const k: i64?>(x: i64) -> bool {
    when {
        let v: i64? = k
        return v != null
    }
}
fn local_null(x: i64) -> bool => local_limit<null>(x)
fn test_x(x: i64) -> bool => differs<null>(x)
",
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(text.contains("Some(3_i64)"), "{text}");
    assert!(text.contains("None::<i64>"), "{text}");
    assert!(text.contains(".is_some()"), "{text}");
}

/// A refusal names the first unsupported form, and reaches a test through
/// calls of the node. FN-16 remains outside node emission.
#[test]
fn written_nodes_name_their_first_unsupported_form() {
    let source = "module m
fn optional(maybe: i64?) -> bool {
    when { return maybe != null }
}
fn pick(side: bool, a: f64, b: f64) -> ref f64 {
    when modified(side) && valid(b, a) {
        if side { return a }
        return b
    }
}
fn with_math(x: i64) -> i64 {
    inject out
    when valid(x, out) { out += x }
}
fn calls_math(x: i64) -> i64 => with_math(x)
test uses_math { eval calls_math([1]) }
fn with_sum(x: i64) -> i64 {
    inject out
    when valid(x, out) { out += x }
}
";
    let (output, said) = written(&[("m.hgl", source)]);
    assert_eq!(
        said,
        [
            "5: a `ref` result",
            "13: a `Typed` statement",
            "19: a `Typed` statement",
        ]
    );
    let report = output.tests[0].blocked.as_ref().unwrap();
    assert_eq!(
        report.unsupported_form.as_deref(),
        Some("a `Typed` statement")
    );
    // TYPE-14, TST-14. The supported node remains in the module.
    assert!(
        output
            .files
            .iter()
            .any(|file| file.text.contains("fn optional("))
    );
    assert!(
        !output
            .files
            .iter()
            .any(|file| file.text.contains("fn uses_math("))
    );
}

/// OPS-12, NUM-11. A comparison and a custom tolerance in handlers.
#[test]
fn written_nodes_emit_comparisons() {
    let (_, said) = module(
        "module m
fn ordered(x: i64) -> i64 {
    when {
        let m = if x > 2 { x * 2 } else { 1 }
        return 12 // (m - 1)
    }
}
fn close(x: f64, y: f64) -> bool {
    when { return x =={rel: 0.01} y }
}
",
    );
    assert!(said.is_empty(), "{said:?}");
}

/// FN-8, OPS-5. Pass all expanded operands to the Boolean reduction.
#[test]
fn written_nodes_reduce_boolean_packs() {
    let (text, said) = module(
        "module m
fn both(a: bool, b: bool, c: bool) -> bool {
    when { return all_(a, b, c) }
}
",
    );
    assert!(said.is_empty(), "{said:?}");
    assert!(
        text.contains("hgl_value_rules::compare::all(values)"),
        "{text}"
    );
}

/// UNIT-11, GEN-2 and FN-3. Until core supplies null_sink, give the prelude a
/// fixture sink and verify that only the reachable specialization is emitted.
#[test]
fn a_reached_core_sink_gets_its_own_crate() {
    let core = "module core part sink_fixture
@suppress_warning(\"node.no_activation\")
fn fixture_sink<T>(input: T) { when modified([]) { } }
export fn fixture_keep<T>(input: T) { fixture_sink(input) }
export fn fixture_unused(input: i64) -> i64 => input
";
    let (output, said) = written(&[
        ("sink_fixture.hgl", core),
        (
            "m.hgl",
            "module m\nfn kept(x: i64, flag: bool) -> i64 {\n    fixture_keep(x)\n    fixture_keep(flag)\n    return x\n}\n",
        ),
    ]);
    assert!(said.is_empty(), "{said:?}");
    let m = output
        .crates
        .iter()
        .find(|krate| krate.name == "m")
        .unwrap();
    assert_eq!(m.uses, ["core_", "hgl_engine"]);
    let core_file = output
        .files
        .iter()
        .find(|file| file.path == "crates/core_/src/lib.rs")
        .unwrap();
    for suffix in ["i64", "bool"] {
        assert!(
            core_file
                .text
                .contains(&format!("pub fn fixture_keep_{suffix}("))
        );
        assert!(
            core_file
                .text
                .contains(&format!("fn fixture_sink_{suffix}("))
        );
        assert!(
            core_file
                .text
                .contains(&format!("struct Node_fixture_sink_{suffix}"))
        );
        assert!(
            core_file
                .text
                .contains(&format!("crate::fixture_sink_{suffix}(wiring, input)"))
        );
    }
    assert!(core_file.text.contains("const PASSIVE: u64 = 0b1;"));
    assert!(core_file.text.contains("const SINK: bool = true;"));
    assert!(!core_file.text.contains("fn fixture_unused("));

    let (output, said) = written(&[
        ("sink_fixture.hgl", core),
        ("m.hgl", "module m\nfn kept(x: i64) -> i64 => x\n"),
    ]);
    assert!(said.is_empty(), "{said:?}");
    assert!(output.crates.iter().all(|krate| krate.name != "core_"));
}

/// MESH-1: decline the ask, even when the result type is unsupported too.
#[test]
fn a_mesh_ask_is_declined_at_the_call() {
    let (_, said) = module(
        "module m
mesh price(id: i64) -> result<i64, error>
fn quote(id: i64) -> result<i64, error> =>
    price(id)
",
    );
    assert_eq!(said, ["4: a mesh ask"]);
}

/// MESH-1.4–5: the ask takes precedence over its enclosing graph construct.
#[test]
fn nested_mesh_asks_name_the_callback_or_branch_call() {
    let source = r#"module m
mesh price{rate: f64 = 0.0}(id: str) -> result<f64, error>
fn quotes(ids: list<str>) -> list<result<f64, error>> => map(price, ids)
fn adjusted(ids: list<str>) -> list<result<f64, error>> => map(price{rate: 0.02}, ids)
fn chosen(live: bool, id: str) -> result<f64, error> =>
    if live { price(id) } else { ok(0.0) }
"#;
    lowered(&[("m.hgl", source)], |lowered| {
        let mut diagnostics = Diagnostics::new();
        let _ = transpile(lowered, &mut diagnostics);
        for ask in ["price, ids", "price{rate: 0.02}", "price(id)"] {
            let start = source.find(ask).unwrap();
            assert!(
                diagnostics.as_slice().iter().any(|report| {
                    report.code.as_str() == "target.unsupported"
                        && report.primary.span.start as usize == start
                        && report.message.contains("mesh")
                }),
                "{ask}: {:?}",
                diagnostics.as_slice()
            );
        }
    });
}

/// FN-1, FN-6, CTRL-6, CTRL-12, TST-4, ERR-17.3. The same source is
/// compiled and recorded by the driver's generated workspace test.
#[test]
fn scalar_functions_and_tests_are_reachable() {
    let source = include_str!("../../../hgl_rust_driver/tests/goldens/desk.hgl");
    let (output, said) = written(&[("desk.hgl", source)]);
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(output.tests.len(), 4);
    for test in output.tests {
        assert!(test.blocked.is_none(), "{:?}", test.blocked);
    }
    let desk = &output.files[0].text;
    for part in [
        "test.check(",
        "crate::alarm(",
        "crate::worth(",
        "match n",
        "crate::at(27)",
        "::hgl_engine::types::Str",
    ] {
        assert!(desk.contains(part), "{part}\n{desk}");
    }
}

/// EXPR-2, ERR-9. Two settings that are worked out are so in written order.
#[test]
fn lifted_settings_are_worked_out_as_written() {
    let (text, said) = module(
        "module m
const fn adjusted(x: i64, left: i64, right: i64) -> i64 => x + left - right
fn make_adjusted(x: i64, const n: i64) -> i64 => adjusted(x,
    right: n + 1,
    left: n + 2)
",
    );
    assert_eq!(said, [""; 0]);
    let place = |slot| text.find(&format!("let default_arg_{slot} = ")).unwrap();
    assert!(place(2) < place(1), "{text}");
}

/// GEN-8, GEN-13. Check the value emitted for each computed generic argument.
fn check_float_argument(expression: &str, expected: &str) {
    let (text, said) = module(&format!(
        "module m\n\
         const fn val<const X: f64>() -> f64 => X\n\
         test t {{ assert val<{expression}>() > 0.0 }}\n"
    ));
    assert!(said.is_empty(), "{said:?}");
    assert!(text.contains(expected), "{text}");
}

#[test]
fn generic_argument_positive_infinity() {
    check_float_argument("1.0 / 0.0", "f64::INFINITY");
}

#[test]
fn generic_argument_negative_infinity() {
    check_float_argument("-1.0 / 0.0", "f64::NEG_INFINITY");
}

#[test]
fn generic_argument_nan() {
    check_float_argument("0.0 / 0.0", "f64::NAN");
}

/// EXPR-2, EXPR-13, ERR-17. The left operand of a configured `==` is worked out before the
/// node is wired, with a tolerance and without.
#[test]
fn a_configured_equality_works_out_its_left_operand_first() {
    for tolerance in ["0.0", "0.1"] {
        let (text, said) = module(&format!(
            "module m
fn f(const a: f64, y: f64) -> bool =>
    (a + 1.0)
        =={{rel: {tolerance}}} y
"
        ));
        assert_eq!(said, [""; 0], "{tolerance}");
        let (_, wired) = text.split_once("let default_arg_").unwrap();
        let (operand, _) = wired.split_once("; wiring.").unwrap();
        assert!(operand.contains("wiring.fail(fault); return "), "{text}");
    }
}

/// ERR-17, UNIT-7. Keeping the first code alone would still let a later
/// default run indefinitely. Leave the graph before evaluating that default.
#[test]
fn a_failed_default_returns_from_construction() {
    let (text, said) = module(
        "module m\n\
         const fn step() -> i64 => 1 + 1\n\
         const fn offset(x: i64, a: i64 = step(), b: i64 = step()) -> i64 => x + a + b\n\
         fn shifted(x: i64) -> i64 => offset(x)\n",
    );
    assert!(said.is_empty(), "{said:?}");
    let exit = "wiring.fail(fault); return wiring.replay::<i64>(vec![]);";
    assert_eq!(text.matches(exit).count(), 2, "{text}");
}

/// GEN-2, FN-3: a generic sink has an instance for a set and for a struct, as the
/// cheat sheet's row says. The code is that of the row's tested source.
#[test]
fn the_cheat_sheets_generic_sink_keeps_a_set_and_a_struct() {
    let page = include_str!("../../../../docs/cheat-sheet/nodes.md");
    let source = include_str!("../../../../docs/cheat-sheet/nodes.hgl").replace("\r\n", "\n");
    let row = page
        .lines()
        .find(|line| line.starts_with("| `fn retain<T>"))
        .expect("the row of the sink");
    for call in ["`retain(ids)`", "`retain(quote)`"] {
        assert!(row.contains(call), "no {call} in\n{row}");
    }

    // Each declaration, from its first words to the `}` that ends it.
    let declaration = |start: &str, end: &str| {
        let (_, rest) = source.split_once(start).expect(start);
        let (body, _) = rest.split_once(end).expect(start);
        format!("{start}{body}{end}")
    };
    let (text, said) = module(&format!(
        "module m\n{}{}{}",
        declaration("struct Level {", "\n}\n"),
        declaration(
            "@suppress_warning(\"node.no_activation\")\nfn retain<T>",
            "}\n"
        ),
        declaration("fn kept_inputs(", "\n}\n"),
    ));
    assert_eq!(said, [""; 0]);
    assert_eq!(text.matches("struct Node_retain_").count(), 2, "{text}");
}

/// FN-3, UNIT-11. A refused core instance must explain the omission at its
/// user call, once even if another graph and a test reach it.
#[test]
fn a_reached_core_refusal_is_reported() {
    let (out, said) = written(&[(
        "m.hgl",
        "module m
export fn keep(xs: dict<str, i64>) { null_sink(map(row, xs)) }
fn row(x: i64) -> dict<i64, i64> { inject out
    when { out[x] = x } }
fn again(xs: dict<str, i64>) { keep(xs) }
test t { eval again([{\"a\": 1}]) }
",
    )]);
    assert_eq!(
        said,
        ["2: the type `dict<str, dict<i64, i64>>` of the input `value`"]
    );
    assert!(out.tests[0].blocked.is_some());
}

/// RED-4: a form that lowering does not write is reported with the issue that
/// tracks it, as the hgraph target reports it (#4758).
#[test]
fn a_refusal_of_lowering_names_its_issue() {
    let source = "module m
fn sum(a: i64, b: i64) -> i64 => a + b
fn g(xs: set<i64>) -> i64 => reduce{associative: true, commutative: true}(sum, xs)
";
    let issue = "tracked by https://github.com/hhenson/hgl-compiler/issues/370";
    lowered(&[("m.hgl", source)], |lowered| {
        let mut diagnostics = Diagnostics::new();
        transpile(lowered, &mut diagnostics);
        let reports = diagnostics.as_slice();
        let refused = reports.iter().find(|report| report.notes == [issue]);
        assert!(
            refused.is_some_and(|report| report.message.contains("this form of core's `reduce`")),
            "{reports:?}"
        );
    });
}

/// UNIT-13, UNIT-14, TST-1: a module's test that reads a constant is
/// written once, with the value it has without the application (#5296).
#[test]
fn a_modules_test_reads_its_constant_without_an_application() {
    let lib = "module z\nexport operator o<T>(x: T) -> T\nimpl const fn o<T>(x: T) -> T => x\nconst base: i64 = o(3)\ntest alone { assert base == 3 }\n";
    let p = "application p\nuse z::{o}\nimpl const fn o(x: i64) -> i64 => x * 2\ntest own { assert o(3) == 6 }\nfn g() -> i64 => 1\neval g()\n";
    let (output, _) = written(&[("z.hgl", lib), ("p.hgl", p)]);
    let tests: Vec<_> = output.tests.iter().map(crate::Test::identity).collect();
    assert_eq!(tests, ["p::own", "z::alone"]);
    // The first program is the modules alone, and the second the application's.
    let files = output.files.iter();
    let with_tests: Vec<_> = files
        .filter(|file| file.text.contains("pub mod tests"))
        .map(|file| file.path.as_str())
        .collect();
    let [alone, own] = with_tests.as_slice() else {
        panic!("{with_tests:?}");
    };
    assert!(alone.contains("view0_z"), "{alone}");
    assert!(own.contains("view1_p"), "{own}");
}

/// Two applications `p` and `q` in which a constant of the module `z` differs, so that
/// each has a view of its own (UNIT-13, UNIT-14). The texts of `z`, `p` and `q`.
fn two_applications() -> [String; 3] {
    let lib = "module z\nexport operator o(x: i64) -> i64\nconst base: i64 = o(3)\ntest shared { assert true }\n";
    let app = |name: &str, by: i64| {
        format!(
            "application {name}\nuse z::{{o}}\nimpl const fn o(x: i64) -> i64 => x * {by}\ntest own {{ assert true }}\nfn g() -> i64 => 1\neval g()\n"
        )
    };
    [lib.to_owned(), app("p", 1), app("q", 7)]
}

/// UNIT-13, UNIT-14, TST-1: each application still has its tests and
/// its run diagnostic. The module's own test is registered once.
#[test]
fn tests_of_applications_with_distinct_constants() {
    let [z, p, q] = two_applications();
    let (output, reports) = written(&[("z.hgl", &z), ("p.hgl", &p), ("q.hgl", &q)]);
    let tests: Vec<_> = output.tests.iter().map(crate::Test::identity).collect();
    assert_eq!(tests, ["p::own", "q::own", "z::shared"]);
    assert_eq!(
        reports
            .iter()
            .filter(|line| line.contains("an application's run statement"))
            .count(),
        2
    );
}
