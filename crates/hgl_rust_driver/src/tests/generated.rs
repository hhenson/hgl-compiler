//! Programs that the transpiler writes whole, through `hgl test`: compiled with
//! Cargo and run. No node of HGL is written yet: what gives their graphs a value is
//! the engine's own `replay` of a trace. `arithmetic` is of the nodes that calls of
//! core's natives are.
//!
//! The HGL of `tests/goldens/traces` is such a program, and `hgraph.txt` beside it is
//! hgraph's record of it, made in that directory with
//! `hgl test hgl --target hgraph --record hgraph.txt`.

use super::*;

mod arithmetic;

/// Names that Rust or the generated code has a use for, as functions,
/// parameters, locals and tests; a function, a parameter and a local that
/// nothing uses; and a statement that nothing reaches.
const NAMES: &str = "module names.all

use a.b_c as first
use a_b.c as second
use core2 as third
use hgl.engine as fourth
use tests as fifth
use nul as sixth

fn match(self: i64, Self: f64, crate: bool, const wiring: i64, const at: i64 = 2) -> i64 => self
fn at(Wire: i64, In: i64) -> i64 => In
fn wiring(value: i64) -> i64 => value
fn self(FILE: i64) -> i64 => FILE
fn None(Some: i64) -> i64 => Some
fn Ok(value: i64) -> i64 => value
fn a_(value: i64) -> i64 => value
fn _a(value: i64) -> i64 => value
fn a__b(value: i64) -> i64 => value
fn bench_common(value: i64) -> i64 => value

fn left(value: i64) -> i64 {
    return value
    let after = a_(value)
    return after
}

fn bound(value: i64, x: f64, on: bool, unread: i64) -> i64 {
    let Err = value
    var temp0 = match(None(Err), x, on, -1)
    temp0 = at(In: wiring(self(temp0)), Wire: Ok(value))
    let a_ = a_(temp0)
    let _a = _a(a_)
    let a__b = a__b(_a)
    let never = bench_common(a__b)
    for crate in 0..<3 {
        let gen = match(a__b, x, on, crate)
        temp0 = gen
    }
    for i in 7..<9 { let gen = wiring(temp0)
        temp0 = gen }
    return temp0
}

fn all(const n: i64) {
    first::quiet(n)
    second::quiet(n)
    third::quiet(n)
    fourth::quiet(n)
    fifth::quiet(n)
    sixth::quiet(n)
    for k in 0..<n { first::quiet(k) }
}

test at { eval all(3) }
test all { eval all(-9223372036854775808)
    eval all(0) }
test None { }
";

/// A module `path` with one function that can be called from another.
fn quiet(path: &str) -> String {
    format!("module {path}\n\nexport fn quiet(const n: i64) {{ }}\n")
}

/// Writes `files`, each a path and its text, runs `hgl test` on them, and gives its
/// status and the record. The workspace is then in `w`.
fn ran(directory: &Path, files: &[(&str, &str)]) -> (ExitCode, String) {
    let root = directory.join("hgl");
    fs::create_dir(&root).unwrap();
    for (path, text) in files {
        fs::write(root.join(path), text).unwrap();
    }
    let record = directory.join("record.txt");
    let status = test(
        &arguments(&root, &directory.join("w")),
        &Selection::default(),
        None,
        Some(RecordFile::create(&record, TARGET).unwrap()),
    );
    (status.unwrap(), fs::read_to_string(&record).unwrap())
}

/// The record of `files`, whose tests all pass: see [`ran`].
fn record(directory: &Path, files: &[(&str, &str)]) -> String {
    let (status, record) = ran(directory, files);
    // An `ExitCode` has no `==`.
    assert_eq!(format!("{status:?}"), format!("{:?}", ExitCode::SUCCESS));
    record
}

/// CEVAL-1 to CEVAL-3, TST-6, TST-7: every trace publishes what it does on hgraph, and
/// at the same times.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_record_of_the_traces_is_hgraphs() {
    let goldens = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/goldens/traces");
    let read = |path: &str| fs::read_to_string(goldens.join(path)).unwrap();
    let directory = scratch();
    let made = record(directory.path(), &[("traces.hgl", &read("hgl/traces.hgl"))]);
    let expected = read("hgraph.txt").replacen("target hgraph\n", "target hgl-rust\n", 1);
    assert_eq!(made, expected);
    // Nor does Cargo or the compiler warn of anything.
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}

/// A test that is not written keeps no other from running. The status says that one
/// was not run.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_test_that_is_not_written_leaves_the_others_to_run() {
    let source = "module m\n\
        fn passed(x: i64) -> i64 => x\n\
        fn more(x: i64) -> bool => x > 1\n\
        test runs { eval passed(x: [_, 7]) }\n\
        test waits { eval more(x: [1]) }\n\
        test also_runs { eval passed(x: [8]) }\n";
    let directory = scratch();
    let (status, record) = ran(directory.path(), &[("m.hgl", source)]);
    assert_eq!(
        format!("{status:?}"),
        format!("{:?}", ExitCode::from(EXIT_FAILED))
    );
    assert_eq!(
        record,
        "target hgl-rust\n\
         test m::runs\neval 4\ncell 1 7\nended\npassed\n\
         test m::waits\nnot run\n\
         test m::also_runs\neval 6\ncell 0 8\nended\npassed\n"
    );
}

/// LEX-1, UNIT-2: a graph imported through an alias may come from a module
/// named `Result`. Both the test and the lifted addition (FN-6) return
/// Rust's `Result` in different scopes.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_graph_from_result_does_not_shadow_the_test_return_type() {
    for module in ["Provider", "Result"] {
        let directory = scratch();
        let consumer = format!(
            "module consumer\n\
             use {module} as provider\n\
             test smoke {{ eval provider::quiet(1) }}\n\
             fn increment(x: i64) -> i64 => x + 1\n\
             test lifted {{ eval increment([2]) }}\n"
        );
        let made = record(
            directory.path(),
            &[
                ("provider.hgl", &quiet(module)),
                ("consumer.hgl", &consumer),
            ],
        );
        assert_eq!(
            made,
            "target hgl-rust\n\
             test consumer::smoke\neval 3\nended\npassed\n\
             test consumer::lifted\neval 5\ncell 0 3\nended\npassed\n"
        );
    }
}

/// LEX-1, UNIT-1: every HGL name becomes a Rust one that compiles, with no warning, and
/// a call reaches its own function where a local has its name (UNIT-12).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn any_name_compiles_and_nothing_is_warned_of() {
    let directory = scratch();
    let record = record(
        directory.path(),
        &[
            ("names.hgl", NAMES),
            ("one.hgl", &quiet("a.b_c")),
            ("two.hgl", &quiet("a_b.c")),
            ("three.hgl", &quiet("core2")),
            ("four.hgl", &quiet("hgl.engine")),
            ("five.hgl", &quiet("tests")),
            ("six.hgl", &quiet("nul")),
        ],
    );
    let runs = "target hgl-rust\n\
                test names.all::at\neval 54\nended\npassed\n\
                test names.all::all\neval 55\nended\neval 56\nended\npassed\n\
                test names.all::None\npassed\n";
    assert_eq!(record, runs);
    let workspace = directory.path().join("w");
    for name in [
        "a_b_1c",
        "a_1b_c",
        "core2",
        "hgl_engine_",
        "tests",
        "names_all",
        "nul_",
    ] {
        assert!(workspace.join("crates").join(name).is_dir(), "{name}");
    }
    // Cargo says again what it said of a crate that is up to date.
    assert_eq!(built_by_hand(&workspace), "");
}

/// CRUN-2, CRUN-3, CEVAL-2: the last admissible cycle publishes. A
/// replay that starts at the exclusive bound publishes nothing.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_eval_with_no_bounds_stops_before_latest_end() {
    let source = "module m\n\
        fn passed(x: i64) -> i64 => x\n\
        test at_latest_end { eval passed([9223286399999998us: 1]) }\n\
        test before { eval passed([9223286399999997us: 2, 9223286399999998us: 3]) }\n";
    let directory = scratch();
    assert_eq!(
        record(directory.path(), &[("m.hgl", source)]),
        "target hgl-rust\n\
         test m::at_latest_end\neval 3\nended\npassed\n\
         test m::before\neval 4\ncell 9223286399999997 2\nended\npassed\n"
    );
}

/// ERR-1, TST-3: the statement that failed has its own column, even
/// where another eval is on the same line. The record keeps the HGL line.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_failure_names_the_right_eval_on_one_line() {
    let source = "module m\n\
        fn div0(x: i64) -> i64 => 1 // x\n\
        test one { eval div0([0]); eval div0([1]) }\n\
        test two { eval div0([1]); eval div0([0]) }\n";
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    // LEX-4, LEX-6 require separate lines. Compile with line breaks,
    // then give the driver a source map with the same byte offsets
    // but both statements on one line.
    fs::write(&file, source.replace(';', "\n")).unwrap();
    let arguments = arguments(&file, &directory.path().join("w"));
    let (_, prepared) = Checked::prepare(&arguments);
    let mut sources = SourceMap::new();
    let id = sources.add("m.hgl", source).unwrap();
    assert_eq!(id, prepared.report.cases[0].file);
    let checked = Checked {
        output: transpiled(&prepared.program.unwrap(), &mut Diagnostics::new()),
        report: prepared.report,
        sources,
        arguments,
    };
    let (_, ran) = checked.run(&checked.output).unwrap();
    assert_eq!(ran.len(), 2);
    for ((outcome, ending), (line, column)) in ran.iter().zip([(3, 12), (4, 28)]) {
        assert_eq!(
            said(outcome),
            format!(
                "m.hgl:{line}:{column}: m.hgl:2: numeric.division_by_zero, in run of `floordiv_`"
            )
        );
        assert_eq!(*ending, format!("failed {line}"));
    }
}

/// CTRL-15, FN-3, CTRL-5: a trailing `for` loop after `return` in a
/// value-returning graph compiles cleanly and matches hgraph's record.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_trailing_loop_after_return_compiles_and_matches_hgraph() {
    let source = "module m\n\
        fn after_return(x: i64, const n: i64) -> i64 {\n    \
            return x\n    \
            for k in 0..<n { }\n\
        }\n\
        test t { eval after_return([1], 3) }\n";
    let directory = scratch();
    assert_eq!(
        record(directory.path(), &[("m.hgl", source)]),
        "target hgl-rust\n\
         test m::t\neval 6\ncell 0 1\nended\npassed\n"
    );
    assert_eq!(built_by_hand(&directory.path().join("w")), "");
}
