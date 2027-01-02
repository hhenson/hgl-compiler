//! Programs that the transpiler writes whole, through `hgl test`: compiled with
//! Cargo and run. Graphs get their inputs from the engine's replay of a trace.
//! The arithmetic cases cover lifted natives, and the node cases cover
//! written handlers and their publications.
//!
//! The HGL of `tests/goldens/traces` is such a program, and `hgraph.txt` beside it is
//! hgraph's record of it, made in that directory with
//! `hgl test hgl --target hgraph --record hgraph.txt`.

use std::collections::BTreeMap;

use hgl_driver::case_results::CaseResult;
use hgl_runner::{CaseKind, PreparedRun};

use super::*;

mod arithmetic;
mod branches;
mod candidates;
mod capabilities;
mod captures;
mod composites;
mod graph_code;
mod homes;
mod hooks;
mod inventory;
mod keyed;
mod lines;
mod maps;
mod nodes;
mod ordinary;
mod reductions;
mod references;
mod shapes;
mod signals;
mod sinks;
mod sources;
mod windows;

/// Builds and runs a native probe over emitted graph functions.
fn run_probe(directory: &Path, output: &mut Output, source: &str) {
    emitted(output, MAIN).text = source.into();
    let program = output
        .crates
        .iter_mut()
        .find(|made| made.name == hgl_rust::PROGRAM)
        .unwrap();
    program.uses.push("hgl_engine".into());

    shared_runtime::write_to(directory);
    let workspace = Workspace::open(Some(directory), &[]).unwrap();
    let built = workspace
        .build(output, None, hgl_driver::target::Optimisation::None)
        .unwrap();
    let ran = std::process::Command::new(built.executable)
        .output()
        .unwrap();
    println!("{}", String::from_utf8_lossy(&ran.stdout));
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
}

/// Counts how often the hook of a generated function runs, for a probe to read from
/// `EVALUATIONS` of its crate. `path` is the module's file, and `function` the start of
/// the function's declaration there, such as `fn scaled(`.
fn count_evaluations(output: &mut Output, path: &str, function: &str) {
    const ENTRY: &str = ") -> Result<(), Fault> {\n";
    let text = &mut emitted(output, path).text;
    let from = text.find(function).unwrap();
    let entry = from + text[from..].find(ENTRY).unwrap() + ENTRY.len();
    text.insert_str(
        entry,
        "crate::EVALUATIONS.fetch_add(1, ::std::sync::atomic::Ordering::Relaxed);\n",
    );
    text.push_str(
        "\n/// How often the hook ran.\n\
         pub static EVALUATIONS: ::std::sync::atomic::AtomicUsize = ::std::sync::atomic::AtomicUsize::new(0);\n",
    );
}

/// The generated file `path`.
fn emitted<'a>(output: &'a mut Output, path: &str) -> &'a mut File {
    let mut files = output.files.iter_mut();
    files.find(|file| file.path == path).unwrap()
}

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

/// The file with the outcome of each case of [`ran`], beside the workspace.
const RESULTS: &str = "results.json";

/// Writes `files`, each a path and its text, runs `hgl test` on them, and gives its
/// status and the record. The workspace is then in `w`, and the outcomes in [`RESULTS`].
fn ran(directory: &Path, files: &[(&str, &str)]) -> (ExitCode, String) {
    ran_selected(directory, files, &Selection::default())
}

/// The same for the tests that `selection` takes. An integration test runs only where it is
/// named (TST-17).
fn ran_selected(
    directory: &Path,
    files: &[(&str, &str)],
    selection: &Selection,
) -> (ExitCode, String) {
    shared_runtime::write_to(&directory.join("w"));
    tested(directory, files, selection)
}

/// The same with no engine crates in the workspace yet. It needs Cargo only where a test
/// can run.
fn tested(directory: &Path, files: &[(&str, &str)], selection: &Selection) -> (ExitCode, String) {
    let root = directory.join("hgl");
    write_files(&root, files);
    let record = directory.join("record.txt");
    let mut arguments = arguments(&root, &directory.join("w"));
    arguments.results_json = Some(directory.join(RESULTS));
    let status = test(
        &arguments,
        selection,
        None,
        Some(RecordFile::create(&record, TARGET).unwrap()),
    );
    (status.unwrap(), fs::read_to_string(&record).unwrap())
}

/// Writes `files`, each a path and its text, in the new directory `root`.
fn write_files(root: &Path, files: &[(&str, &str)]) {
    fs::create_dir(root).unwrap();
    for (path, text) in files {
        fs::write(root.join(path), text).unwrap();
    }
}

/// Builds `made` in `workspace` and runs its test `name` alone, which passes. Gives what the
/// process wrote to its streams. Its results lie beside the workspace.
fn streams_of(made: &Checked, workspace: &Path, name: &str) -> std::process::Output {
    let built = Workspace::open(Some(workspace), &[])
        .unwrap()
        .build(&made.output, None, Optimisation::None)
        .unwrap();
    let output = std::process::Command::new(built.executable)
        .arg(workspace.with_file_name("results"))
        .arg(name)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    output
}

/// The record of `files`, whose tests all pass: see [`ran`].
fn record(directory: &Path, files: &[(&str, &str)]) -> String {
    passed(directory, ran(directory, files))
}

/// The record of a run in `directory` whose tests all passed.
fn passed(directory: &Path, (status, record): (ExitCode, String)) -> String {
    // An `ExitCode` has no `==`.
    assert_eq!(
        format!("{status:?}"),
        format!("{:?}", ExitCode::SUCCESS),
        "{}\n{}",
        not_passed(&record),
        reasons(directory)
    );
    record
}

/// Why tests of the run in `directory` did not pass, which a record does not say: what the
/// target, the build or the program said, once, after the tests that it is of.
fn reasons(directory: &Path) -> String {
    let Ok(results) = fs::read(directory.join(RESULTS)) else {
        return "the run wrote no results: its output says why".to_owned();
    };
    let results: Vec<CaseResult> = serde_json::from_slice(&results).unwrap();
    // A build that fails has one reason for every test.
    let mut told: Vec<(String, Vec<String>)> = Vec::new();
    for result in results {
        let Some(reason) = result.reason else {
            continue;
        };
        let name = format!("{}::{}", result.site.module, result.site.name);
        match told.iter_mut().find(|(known, _)| *known == reason) {
            Some((_, names)) => names.push(name),
            None => told.push((reason, vec![name])),
        }
    }
    let told = told.iter();
    let told = told.map(|(reason, names)| format!("{}: {reason}", names.join(", ")));
    told.collect::<Vec<_>>().join("\n")
}

/// TST-15: the message of a run that did not pass says why each test was not run, and a
/// reason that several have once. No test can run, so Cargo is not started.
#[test]
fn a_test_that_is_not_run_says_why() {
    let source = "module m
fn held(x: i64) -> i64 {
    state seen: any = 1
    when { return x }
}
test first { assert eval held([1]) == [1] }
test second { assert eval held([2]) == [2] }
";
    let directory = scratch();
    let files = [("m.hgl", source)];
    let (status, record) = tested(directory.path(), &files, &Selection::default());
    assert_eq!(
        format!("{status:?}"),
        format!("{:?}", ExitCode::from(EXIT_FAILED))
    );
    assert_eq!(
        not_passed(&record),
        "m::first\nnot run\nm::second\nnot run\n"
    );
    let said = reasons(directory.path());
    assert!(said.starts_with("m::first, m::second: "), "{said}");
    assert_eq!(said.matches("the `state` cell `seen`").count(), 1, "{said}");
}

/// The part of `record` that is of the tests that did not pass.
fn not_passed(record: &str) -> String {
    let tests = record.split("\ntest ").skip(1);
    let rest = tests.filter(|test| !test.trim_end().ends_with("\npassed"));
    rest.collect::<Vec<_>>().join("\n")
}

/// Where the record `made` first differs from `expected`: the test, and the two lines. A
/// test that only one of them has is named itself, and not the one beside it.
fn first_difference(made: &str, expected: &str) -> Option<String> {
    // How often a header is still to come. A record can have a name twice.
    let left = |rest: &std::str::Lines<'_>, header: &str| {
        let headers = rest.clone().filter(|line| *line == header);
        headers.count()
    };
    let is_header = |line: &&str| line.starts_with("test ");
    let (mut ours, mut theirs) = (made.lines(), expected.lines());
    let mut test = "";
    loop {
        let (our, their) = (ours.next(), theirs.next());
        if our != their {
            test = match (our.filter(is_header), their.filter(is_header)) {
                // Ours is one too many where `expected` has no more of it than `made` has
                // after it, and the test that was expected is still to come.
                (Some(extra), Some(next))
                    if left(&ours, extra) >= left(&theirs, extra)
                        && left(&ours, next) > left(&theirs, next) =>
                {
                    extra
                }
                (Some(_), Some(missing)) => missing,
                (None, Some(missing)) if our.is_none() => missing,
                (Some(extra), None) if their.is_none() => extra,
                // One of them has more lines of the test that both are in.
                _ => test,
            };
            return Some(format!("{test}: {our:?}, and {their:?} was expected"));
        }
        let line = our?;
        if is_header(&line) {
            test = line;
        }
    }
}

#[test]
fn a_difference_of_two_records_names_its_test_and_lines() {
    let record = "target hgraph\ntest m::a\neval 2\npassed\ntest m::b\neval 5\nfailed 5\n";
    assert_eq!(first_difference(record, record), None);
    let moved = record.replace("eval 5", "eval 6");
    assert_eq!(
        first_difference(&moved, record).unwrap(),
        "test m::b: Some(\"eval 6\"), and Some(\"eval 5\") was expected"
    );
    assert_eq!(not_passed(record), "m::b\neval 5\nfailed 5\n");

    // A test that is missing, last or before another, or that is there and should not be.
    let (without, _) = record.split_once("test m::b").unwrap();
    let third = "test m::c\neval 8\npassed\n";
    let named = |made: &str, expected: &str| {
        let text = first_difference(made, expected).unwrap();
        text.split_once(": ").unwrap().0.to_owned()
    };
    assert_eq!(named(without, record), "test m::b");
    assert_eq!(named(record, without), "test m::b");
    let (made, expected) = (format!("{without}{third}"), format!("{record}{third}"));
    assert_eq!(named(&made, &expected), "test m::b");
    assert_eq!(named(&expected, &made), "test m::b");
    // One of two with the same name.
    let (first, rest) = without.split_once("test m::a").unwrap();
    let twice = format!("{first}test m::a{rest}test m::a{rest}test m::b\neval 5\nfailed 5\n");
    assert_eq!(named(&twice, record), "test m::a");
    assert_eq!(named(record, &twice), "test m::a");
    // One with another name is missed by the name that it should have.
    let renamed = expected.replace("test m::b", "test m::d");
    assert_eq!(named(&renamed, &expected), "test m::b");
    // A line more or less in a test is of that test, also where the next one starts.
    let longer = expected.replace("failed 5\n", "failed 5\nended\n");
    assert_eq!(named(&longer, &expected), "test m::b");
    assert_eq!(named(&expected, &longer), "test m::b");
}

/// Holds the program `source` to `expected`, hgraph's record of it. Nor does
/// Cargo or the compiler warn of anything.
fn one_record_on_both_targets(source: &str, expected: &str) {
    let directory = scratch();
    let made = record(directory.path(), &[("shared.hgl", source)]);
    let expected = expected.replacen("target hgraph\n", "target hgl-rust\n", 1);
    assert_eq!(first_difference(&made, &expected), None);
    assert_eq!(made, expected);
}

/// The same for the program in [`inventory`] that has the record `fixture`.
fn matches_its_record(fixture: &str) {
    let fixture = inventory::of(fixture);
    one_record_on_both_targets(&fixture.source(), &fixture.expected());
}

/// ERR-17. Holds the program in [`inventory`] that has the record `fixture`, with the test
/// `uncaught` after it, to that record of both. The program is in a file `name` here. Of its
/// `count` tests the last one alone fails, and says `fault`, with the line that failed.
fn ends_uncaught(name: &str, uncaught: &str, (count, fault): (usize, &str), fixture: &str) {
    let fixture = inventory::of(fixture);
    let source = fixture.source();
    let directory = scratch();
    let file = directory.path().join(name);
    fs::write(&file, format!("{source}\n{uncaught}\n")).unwrap();
    let (outcomes, record) = recorded(&file, directory.path());
    assert_eq!(outcomes.len(), count);
    let (last, others) = outcomes.split_last().unwrap();
    for outcome in others {
        assert!(matches!(outcome, CaseOutcome::Passed), "{outcome:?}");
    }
    assert!(said(last).contains(fault), "{last:?}");
    assert_eq!(record, fixture.expected());
}

/// Each executable case of the program at `root`, with what keeps it from being built, if
/// anything does: the target blocks its test or writes none. The error is what the check
/// reports. It needs no Cargo.
fn executable_cases(root: &Path) -> Result<BTreeMap<String, Option<String>>, String> {
    executable_cases_of(Checked::prepare(&arguments(root, root)))
}

/// The same for a program that is checked.
fn executable_cases_of(
    (sources, prepared): (SourceMap, PreparedRun),
) -> Result<BTreeMap<String, Option<String>>, String> {
    let Some(program) = prepared.program else {
        let problems = prepared.report.problems.iter();
        let mut text: String = problems
            .map(|problem| format!("{}\n", problem.message))
            .collect();
        let surviving = &prepared.report.surviving;
        text.push_str(&hgl_diagnostics::render::to_string(&sources, surviving));
        return Err(text);
    };
    let output = transpiled(&program, &mut Diagnostics::new());
    let cases = prepared.report.cases.iter();
    let cases = cases.filter(|case| case.kind == CaseKind::Executable);
    let cases: BTreeMap<_, _> = cases
        .map(|case| {
            let mut tests = output.tests.iter();
            let reason = match tests.find(|test| test.identity() == case.identity) {
                None => Some(format!("the target wrote no test {}", case.identity)),
                Some(test) => test.blocked.as_ref().map(|blocked| {
                    let outcome = CaseOutcome::blocked(blocked, &sources);
                    said(&outcome).to_owned()
                }),
            };
            (case.identity.clone(), reason)
        })
        .collect();
    assert!(!cases.is_empty(), "no executable cases in the program");
    Ok(cases)
}

/// The executable cases of the program at `root` that the target does not write, with the
/// reason of each.
fn unwritten(root: &Path) -> Result<Vec<(String, String)>, String> {
    let cases = executable_cases(root)?.into_iter();
    Ok(cases
        .filter_map(|(case, reason)| Some((case, reason?)))
        .collect())
}

/// Builds the record fixtures in one workspace, with one crate per
/// module. Each module's complete record is checked against its own golden.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn record_fixtures_match_hgraph() {
    let fixtures = [
        // CTRL-2, CTRL-3, CTRL-6, CTRL-13, CTRL-15: with and without `else`, by a text,
        // one in another, back to a branch with state, a selector that repeats its value
        // and an input that has no value yet. The test `branches_on_the_sdk` of `hgl_cli`
        // holds hgraph to the same file.
        ("branches.hgl", "demo.branches", "branches.txt"),
        // TYPE-16c, FN-6, FN-11, FN-15, LIST-1, LIST-2, COLL-4, COLL-5, COLL-11, SET-1,
        // EXPR-3, EXPR-18, ERR-6: what a change has, a call lifted over a collection, a local
        // changed in place, and keys that have parts. The test
        // `collection_changes_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
        ("changes.hgl", "demo.collection_changes", "changes.txt"),
        // END-3, ERR-14, TYPE-16c to TYPE-16i, TST-5: what a scalar and a composite published
        // and lost, and a change of each that is written. The test
        // `composite_deltas_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
        ("deltas.hgl", "demo.composite_deltas", "deltas/deltas.txt"),
        // TYPE-5, TYPE-9, TIME-1, TIME-7, TIME-9, EXPR-7, CTRL-12: what a node reads of
        // each and gives, and what a graph reads of that. The test
        // `fixed_parts_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
        ("composites.hgl", "demo.fixed_parts", "composites.txt"),
        // TIME-1, TIME-7, TIME-10, TYPE-9, TYPE-16, TST-5: what a node and a graph read and
        // write of an entry that has parts, whole and by a part. The test
        // `entry_parts_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
        ("entries.hgl", "demo.entry_parts", "entries.txt"),
        // FMT-2, FMT-4 to FMT-9, FN-6, EXPR-2, OPS-4, OPS-6, OUT-1, DBG-1: in a value
        // function that a graph lifts, lifted itself, in a written node and beside a
        // `null`, of values of parts, and what a process writes. The test
        // `formatted_text_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
        ("format.hgl", "desk.text", "format/format.txt"),
        // TIME-7, TIME-10, END-5, END-8, TYPE-16, COLL-1, CTRL-12, TST-5: what a node reads
        // of each and publishes, and a graph that follows one entry. The test
        // `keyed_parts_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
        ("keyed.hgl", "demo.keyed_parts", "keyed.txt"),
        // FN-1, TYPE-5, TYPE-10, TYPE-14, EXPR-7, EXPR-8, OPS-2, OPS-12, UNIT-13, ERR-6: what a
        // value function takes and gives, how two values are compared, and a constant that is
        // computed. The test `ordinary_values_on_the_sdk` of `hgl_cli` holds hgraph to the same
        // file.
        ("ordinary.hgl", "demo.ordinary_values", "ordinary.txt"),
        // FN-15, LIST-1, LIST-2, COLL-4, TYPE-16c, END-3: a call that changes a place inside
        // a local, and what the change of an entry with parts has. The test
        // `places_and_changes_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
        ("places.hgl", "demo.places_and_changes", "places.txt"),
        // TST-4, TYPE-2, LEX-11, LEX-12: a date, a time and a datetime is its literal in a
        // set, a dictionary, a list, a tuple, a struct and an `atomic`. The test
        // `temporal_records_on_the_sdk` of `hgl_cli` holds hgraph to the same file.
        (
            "temporal_records.hgl",
            "demo.temporal_records",
            "temporal_records/hgraph.txt",
        ),
        // TYPE-11, TIME-9, END-5, END-9, EXPR-7, COLL-1, ERR-14: by count and by
        // duration, what a node gives and another reads, and each read that fails.
        // The test `rolling_windows_on_the_sdk` of `hgl_cli` holds hgraph to the same
        // file.
        ("windows.hgl", "desk.windows", "windows.txt"),
    ];
    let directory = scratch();
    let sources = fixtures.map(|(file, _, record)| (file, inventory::of(record).source()));
    let files = sources
        .each_ref()
        .map(|(file, source)| (*file, source.as_str()));
    let (status, made) = ran(directory.path(), &files);
    let body = made.strip_prefix("target hgl-rust\n").unwrap();
    // Records start each case with its fully qualified name. Keep the full
    // case text and order within each module, including duplicate names.
    let mut modules = std::collections::BTreeMap::<_, String>::new();
    let mut module = None;
    for line in body.split_inclusive('\n') {
        if let Some(name) = line.strip_prefix("test ") {
            let (name, _) = name.split_once("::").unwrap();
            module = Some(name);
        }
        let module = module.expect("record must start with a test name");
        modules.entry(module).or_default().push_str(line);
    }
    // Each fixture that differs is named, and not the first alone.
    let mut different = Vec::new();
    for (file, module, record) in fixtures {
        let expected = inventory::of(record).expected();
        let expected = expected.strip_prefix("target hgl-rust\n").unwrap();
        let made = modules.remove(module).unwrap_or_default();
        if made != expected {
            let what = first_difference(&made, expected);
            different.push(format!(
                "{file}: {}",
                what.as_deref().unwrap_or("line ends")
            ));
        }
    }
    assert!(different.is_empty(), "{}", different.join("\n"));
    assert!(modules.is_empty(), "unexpected record modules: {modules:?}");
    assert_eq!(format!("{status:?}"), format!("{:?}", ExitCode::SUCCESS));
}

/// CEVAL-1 to CEVAL-3, TST-6, TST-7: every trace publishes what it does on hgraph, and
/// at the same times.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn the_record_of_the_traces_is_hgraphs() {
    let fixture = inventory::of("traces/hgraph.txt");
    let files = fixture.files();
    let files: Vec<_> = files.iter().map(|(name, text)| (*name, &**text)).collect();
    let made = record(scratch().path(), &files);
    assert_eq!(made, fixture.expected());
}

/// A test that is not written keeps no other from running. The status says that one
/// was not run.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_test_that_is_not_written_leaves_the_others_to_run() {
    let source = "module m\n\
        fn passed(x: i64) -> i64 => x\n\
        fn recent(x: i64) -> rolling_window<i64, 3> { when { return x } }\n\
        fn size(xs: rolling_window<i64, 3>) -> i64 { when { return len(xs) } }\n\
        fn taken(on: bool, xs: rolling_window<i64, 3>) -> i64 => if on { size(xs) }\n\
        fn more(x: i64) -> i64 => taken(x > 1, recent(x))\n\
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
         test m::runs\neval 7\ncell 1 7\nended\npassed\n\
         test m::waits\nnot run\n\
         test m::also_runs\neval 9\ncell 0 8\nended\npassed\n"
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
}

/// Two structs of one name in two modules, and a node that can publish inside the last of
/// six arguments, where it asks whether its result was invalidated. `tests/format.rs` of
/// `hgl_rust` reads the code written for the same files.
const SHARED_NAMES: [(&str, &str); 4] = [
    (
        "a.hgl",
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/shared_names/a.hgl"),
    ),
    (
        "b.hgl",
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/shared_names/b.hgl"),
    ),
    (
        "m.hgl",
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/shared_names/m.hgl"),
    ),
    (
        "late.hgl",
        hgl_test_paths::fixture!("crates/hgl_rust_driver/tests/goldens/shared_names/late.hgl"),
    ),
];

/// FN-3, END-4. The target writes each test of them.
#[test]
fn shared_names_are_written() {
    let directory = scratch();
    for (path, text) in SHARED_NAMES {
        fs::write(directory.path().join(path), text).unwrap();
    }
    assert_eq!(unwritten(directory.path()), Ok(Vec::new()));
}

/// The same, compiled and run: two lifted calls of `format` keep the type of their own
/// module, and no argument of a call hides what says that the result was invalidated.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn shared_names_keep_their_own_meaning() {
    record(scratch().path(), &SHARED_NAMES);
}

/// ERR-14, TYPE-11, TYPE-16g: of a window of nullable values, no departure is a failed read
/// (0), a null that left is no change (1), and a number that left is one (2).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_null_that_left_a_window_is_no_change() {
    let source = "module m\n\
        fn pair(x: i64?) -> rolling_window<i64?, 2, 1> { when { return x } }\n\
        fn left(w: rolling_window<i64?, 2, 1>) -> i64 {\n\
            when modified(w) {\n\
                let gone: result<delta<i64?>?, error> = removed_value(w)\n\
                if is_ok(gone) {\n\
                    if gone.value == null { return 1 }\n\
                    return 2\n\
                }\n\
                return 0\n\
            }\n\
        }\n\
        fn departures(x: i64?) -> i64 => left(pair(x))\n\
        test each { assert eval departures([null, 7, 8, 9]) == [0, 0, 1, 2] }\n";
    let made = record(scratch().path(), &[("m.hgl", source)]);
    assert!(
        made.ends_with("cell 0 0\ncell 1 0\ncell 2 1\ncell 3 2\nended\npassed\n"),
        "{made}"
    );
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
    shared_runtime::write_to(&directory.path().join("w"));
    // LEX-4, LEX-6 require separate lines. Compile with line breaks,
    // then give the driver a source map with the same byte offsets
    // but both statements on one line.
    let mut checked = Checked::from_source(directory.path(), &source.replace(';', "\n"));
    checked.sources = SourceMap::new();
    let id = checked.sources.add("m.hgl", source).unwrap();
    assert_eq!(id, checked.report.cases[0].file);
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
}

/// Run a generated program and keep both the reports and the full record.
fn recorded(file: &Path, directory: &Path) -> (Vec<CaseOutcome>, String) {
    let args = arguments(file, &directory.join("w"));
    let checked = Checked::prepare(&args);
    recorded_of(&args, checked, directory)
}

/// The same for the program of `args` that is checked.
fn recorded_of(
    args: &TestArgs,
    (sources, prepared): (SourceMap, PreparedRun),
    directory: &Path,
) -> (Vec<CaseOutcome>, String) {
    shared_runtime::write_to(&directory.join("w"));
    let Some(program) = prepared.program else {
        let _ = print_report(&sources, &prepared.report, None);
        panic!("could not check the program in {}", directory.display());
    };
    let output = transpiled(&program, &mut Diagnostics::new());
    let tests: Vec<_> = prepared
        .report
        .cases
        .iter()
        .map(|case| test_case(case, &output, &sources))
        .collect();
    let cases: Vec<_> = tests.iter().collect();
    let (_, ran) = build_and_run(args, &output, &cases, true).unwrap();
    let record = directory.join("record.txt");
    let (outcomes, entries): (_, Vec<_>) = cases
        .iter()
        .zip(ran)
        .map(|(case, (outcome, record))| (outcome, (case.identity.as_str(), record)))
        .unzip();
    RecordFile::create(&record, TARGET)
        .unwrap()
        .write(&entries)
        .unwrap();
    (outcomes, fs::read_to_string(record).unwrap())
}

/// ERR-17.5, TST-10: the report names the eval that failed while the
/// assertion keeps its own line in the report and record.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_bounds_failure_names_the_eval_inside_raises() {
    let directory = scratch();
    let file = directory.path().join("bounds.hgl");
    let source = r#"module m
fn pass(x: i64) -> i64 => x
test wrong_code {
    assert raises("numeric.division_by_zero") {
        eval{start: @1970-01-01T00:00Z} pass([1])
    }
}
"#;
    fs::write(&file, source).unwrap();
    let (outcomes, record) = recorded(&file, directory.path());
    assert_eq!(
        said(&outcomes[0]),
        format!(
            "{}:4:5: the block raised bounds.hgl:5: run.bounds, in start of `run`, and `numeric.division_by_zero` was expected",
            file.display()
        )
    );
    assert_eq!(
        record,
        "target hgl-rust\ntest m::wrong_code\neval 4\nbroke run.bounds\nfailed 4\n"
    );
}

/// TST-4, TST-5, TST-7, TST-16, CEVAL-2, EXPR-2, RUN-4: what a test works out for a trace,
/// when that fails, and a recording that is compared, replayed and given to a value
/// function. The test `recordings_on_the_sdk` of `hgl_cli` holds hgraph to the same record.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn recordings_match_the_sdk() {
    matches_its_record("recordings/hgraph.txt");
}

/// TST-3, TST-5, TST-7, RUN-6, ERR-17: a whole value that a test works out is given to each
/// part of its type. A failure of a cell, a time or a bound is reported in its statement,
/// with the place of what failed.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn computed_traces_run_and_fail_in_place() {
    let directory = scratch();
    let file = directory.path().join("computed.hgl");
    let source = r#"module m
const fn per_lot(lots: i64) -> i64 => 14 // lots
const fn over(n: i64) -> i64 => 9223372036854775807 + n
const fn lasting(lots: i64) -> duration => if 14 // lots > 1 { 2us } else { 1us }
struct Quote {
    bid: f64
    ask: f64
}
fn passed(x: i64) -> i64 => x
fn kept(ids: set<i64>) -> set<i64> { when { return ids } }
fn booked(book: dict<str, i64>) -> dict<str, i64> { when { return book } }
fn quoted(quote: Quote) -> Quote { when { return quote } }
fn pair(xs: list<i64, 2>) -> list<i64, 2> { when { return xs } }
fn rows(book: dict<str, list<i64, 2>>) -> dict<str, list<i64, 2>> { when { return book } }
fn scaled(x: i64, const scale: i64, const by: i64) -> i64 => x * scale + by
test wholes {
    let ids = {1, 2}
    assert eval kept(ids: [ids]) == [{per_lot(7), 1}]
    let book = {"a": 1}
    assert eval booked(book: [book]) == [{"a": per_lot(14)}]
    let quote = Quote(bid: 1.0, ask: 2.0)
    assert eval quoted(quote: [quote]) == [Quote(bid: 1.0, ask: 2.0)]
    assert eval pair(xs: [[per_lot(14), 2]]) == [[1, per_lot(7)]]
    let sides: dict<str, list<i64, 2>> = {"a": [1, 2]}
    assert eval rows(book: [sides]) == [sides]
}
test sets {
    let seen = eval kept(ids: [{1,}, {1, 2}])
    assert seen == [{1,}, {1, 2}]
}
test written_order {
    var n = 2
    n += 1
    assert eval scaled(scale: n, by: per_lot(14), x: [per_lot(7), n]) == [7, 10]
    assert raises("numeric.division_by_zero") {
        eval kept(ids: [delta<set<i64>>(removed: {per_lot(0),}, added: {over(1),})])
    }
    assert raises("numeric.out_of_range") {
        eval kept(ids: [delta<set<i64>>(removed: {over(1),}, added: {per_lot(0),})])
    }
    let opening = @2026-01-05T09:30:00Z
    assert raises("numeric.out_of_range") {
        eval{start: opening} passed(x: [253402300799999998us: 1])
    }
}
test input { eval passed(x: [per_lot(0)]) }
test expectation { assert eval passed(x: [1]) == [per_lot(0)] }
test key {
    var lots = 0
    eval passed(x: [lasting(lots): 1])
}
test bound { eval{length: lasting(0)} passed(x: [1]) }
test order {
    var lots = 1
    eval passed(x: [lasting(lots): 1, lasting(lots + 1): 2])
}
"#;
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes[..3], [const { CaseOutcome::Passed }; 3]);
    let zero = "numeric.division_by_zero";
    let failures = [
        (46, 2, zero),
        (47, 2, zero),
        (50, 4, zero),
        (52, 4, zero),
        (55, 55, "an error with no code"),
    ];
    assert_eq!(outcomes.len(), 3 + failures.len());
    for (outcome, (statement, place, what)) in outcomes[3..].iter().zip(failures) {
        let said = said(outcome);
        assert!(
            said.contains(&format!("computed.hgl:{statement}:")),
            "{said}"
        );
        assert!(
            said.contains(&format!("computed.hgl:{place}: {what}")),
            "{said}"
        );
    }
}

/// TST-3, TST-4, TST-10: the same program and record as the SDK test.
/// A mismatch ends just that test. A caught failure retains its partial record.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn assertions_match_the_sdk() {
    let fixture = inventory::of("assertions/hgraph.txt");
    let file = fixture.program();
    let directory = scratch();
    let (outcomes, record) = recorded(&file, directory.path());
    assert!(matches!(outcomes[1], CaseOutcome::Difference(_)));
    assert_eq!(
        said(&outcomes[1]),
        format!(
            "{}:8:5: the traces differ at 2us from the start: the eval has 3, and the trace written out has 4",
            file.display()
        )
    );
    assert_eq!(record, fixture.expected());
}

/// TST-4, TST-7, CEVAL-2: expected keys can precede the start, while replay
/// inputs must be at or after it.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn an_epoch_expectation_compares_by_time() {
    let directory = scratch();
    let file = directory.path().join("epoch.hgl");
    let source = r#"module m
fn pass(x: i64) -> i64 => x
test unequal {
    assert eval pass([0us: 1]) != [@1970-01-01T00:00Z: 1]
}
test mismatch {
    assert eval pass([0us: 1]) == [@1970-01-01T00:00Z: 1]
}
test equal {
    assert eval pass([0us: 1]) == [@1970-01-01T00:00:00.000001Z: 1]
}
test early_input {
    eval pass([@1970-01-01T00:00Z: 1])
}
"#;
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes.len(), 4, "{outcomes:?}");
    assert_eq!(outcomes[0], CaseOutcome::Passed);
    assert_eq!(
        outcomes[1],
        CaseOutcome::Difference(format!(
            "{}:7:5: the traces differ at -1us from the start: the eval has nothing, and the trace written out has 1",
            file.display()
        ))
    );
    assert_eq!(outcomes[2], CaseOutcome::Passed);
    assert!(
        // TST-7, ERR-19: the input fails while constructing the eval.
        matches!(&outcomes[3], CaseOutcome::Failed(detail)
            if detail.contains("trace.before_start")),
        "{:?}",
        outcomes[3]
    );
}

/// TST-4, NUM-4, EXPR-13. Each number of the data is within the tolerance, and a mismatch
/// gives the two and the options. A bad option fails for empty traces as well.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn traces_compare_within_a_tolerance() {
    let directory = scratch();
    let file = directory.path().join("tolerance.hgl");
    let source = r#"module m
struct Quote {
    bid: f64
    ask: f64
}
struct Book {
    prices: dict<str, f64>
    venues: set<str>
}
fn kept(b: atomic<Book>) -> atomic<Book> => b
fn third(x: f64) -> f64 => x / 3.0
fn count(x: i64) -> i64 => x
fn quote(p: f64) -> Quote { when { return Quote(bid: p - 1.0, ask: p + 1.0) } }
fn latest(id: str, price: f64) -> dict<str, f64> {
    inject out
    when { out[id] = price }
}
const fn inverse(x: i64) -> f64 => 1.0 * (12 // x)
test near {
    assert eval third([1.0, _, 2.0]) =={abs: 0.01} [0.33, _, 0.67]
    assert eval third([1.0, _, 2.0]) != [0.33, _, 0.67]
    assert eval third([1.0, _, 2.0]) !={rel: 1.0} [0.33, 0.0, 0.67]
    assert [0us: 0.33, 2us: 0.67] =={rel: 0.05} eval third([0us: 1.0, 2us: 2.0])
    assert eval count([100]) =={abs: inverse(12)} [101]
}
test parts {
    assert eval quote([2.0]) =={abs: 0.5} [Quote(bid: 1.5, ask: 3.0)]
    assert eval quote([2.0]) =={abs: 0.5} [delta<Quote>(bid: 1.5, ask: 3.0)]
    assert eval latest(["a", "b"], [1.0, 2.0]) =={abs: 0.5} [
        {"a": 1.5}, delta<dict<str, f64>>(updated: {"b": 2.5}),
    ]
    assert eval latest(["a", "b"], [1.0, 2.0]) !={abs: 9.0} [
        {"a": 1.0}, delta<dict<str, f64>>(updated: {"c": 2.0}),
    ]
    assert eval kept([Book(prices: {"a": 1.0, "b": 2.0}, venues: {"x", "y"})]) =={abs: 0.5} [Book(prices: {"b": 2.5, "a": 1.5}, venues: {"y", "x"})]
    assert eval kept([Book(prices: {"a": 1.0}, venues: {"x", "y"})]) !={abs: 0.25} [Book(prices: {"a": 1.5}, venues: {"x", "y"})]
}
test bad {
    assert raises("numeric.invalid_tolerance") { assert eval third([]) =={abs: -1.0} [] }
    assert raises("numeric.invalid_tolerance") { assert [] !={rel: -1.0} eval third([]) }
    assert raises("numeric.division_by_zero") { assert eval third([]) =={abs: inverse(0)} [] }
}
test far {
    assert eval third([1.0]) =={abs: 0.01} [0.5]
}
"#;
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(
        outcomes[..3],
        [
            CaseOutcome::Passed,
            CaseOutcome::Passed,
            CaseOutcome::Passed
        ]
    );
    assert_eq!(
        outcomes[3],
        CaseOutcome::Difference(format!(
            "{}:44:5: the traces differ at 0s from the start: the eval has 0.3333333333333333, and \
             the trace written out has 0.5: 0.3333333333333333 and 0.5 are not within abs: 0.01, rel: 0.0",
            file.display()
        ))
    );
}

/// TST-3, TST-4, CTRL-10. A comparison is a value too: under a `let`, in `&&`, as the
/// condition of an `if` and in a branch, and in a cell, an argument and a bound of another
/// run (TST-5). One that is not evaluated makes no run, and a failure of one is that of its
/// statement.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_comparison_of_traces_is_a_value() {
    let directory = scratch();
    let file = directory.path().join("close.hgl");
    let source = r#"module demo.close
fn pass(x: f64) -> f64 => x
fn divides(x: i64) -> i64 => 12 // x
fn booked(book: dict<str, f64>) -> dict<str, f64> => book
fn echo(on: bool) -> bool => on
fn gated(x: i64, const on: bool) -> i64 { when { if on { return x } } }
test close_enough {
    let seen = eval pass([1.0])
    let close = seen =={abs: 0.5} [1.5]
    assert close
    assert (seen !={abs: 0.1} [1.5]) && close
    assert !(seen == [1.5]) && seen == eval pass([1.0])
    if seen =={abs: 0.5} [1.5] { assert close } else { assert false }
    assert (if close { eval pass([2.0]) =={rel: 0.5} [3.0] } else { false })
    assert close || eval divides([0]) == [1]
    var near = 0
    for expected in [1.0, 1.5, 2.0] {
        if seen =={abs: 0.5} [expected] { near += 1 }
    }
    assert near == 2
}
test collections {
    let close = eval booked([{"a": 1.0}, {"a": 1.0, "b": 2.0}]) =={abs: 0.5} [
        delta<dict<str, f64>>(updated: {"a": 1.5}), {"a": 1.5, "b": 2.5},
    ]
    assert close
}
test failures {
    assert raises("numeric.invalid_tolerance") { assert eval pass([]) =={abs: -1.0} [] || true }
    assert raises("numeric.division_by_zero") { let same = eval divides([0]) == [1] }
    let seen = eval pass([1.0])
    assert raises("numeric.invalid_tolerance") { assert eval echo([true]) == [seen =={abs: -1.0} [1.0]] }
    assert raises("numeric.invalid_tolerance") { eval echo([seen =={abs: -1.0} [1.0]]) }
}
test cells {
    let seen = eval pass([1.0])
    assert eval echo([true]) == [(seen =={abs: 0.5} [1.5])]
    assert eval echo([true, false]) == [eval pass([2.0]) == [2.0], seen == [2.0]]
    assert eval echo([true]) == [seen =={abs: {
        assert eval pass([2.0]) == [2.0]
        0.5
    }} [1.5]]
    assert eval echo([seen =={abs: 0.5} [1.5], seen != [1.0]]) == [true, false]
    assert eval gated([7], on: seen == [1.0]) == [7]
    assert eval{length: if seen == [1.0] { 1us } else { 2us }} pass([1.0, 2.0]) == [1.0]
}
test far {
    let seen = eval pass([1.0])
    assert seen =={abs: 0.1} [1.5] || false
}
"#;
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    let (last, passed) = outcomes.split_last().unwrap();
    assert_eq!(passed, [const { CaseOutcome::Passed }; 4]);
    let said = said(last);
    assert!(said.contains("close.hgl:49:"), "{said}");
    assert!(said.contains("the assertion is false"), "{said}");
}

/// TST-3, TST-4, EXPR-13. What an option does comes after the left trace, before the right
/// one, and not where the left one fails. hgraph runs the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn options_are_evaluated_between_the_traces() {
    let source =
        include_str!("../../../hgl_cli/tests/hgraph/fixtures/temporal/demo.tolerance_order.hgl");
    record(scratch().path(), &[("demo.tolerance_order.hgl", source)]);
}

/// TST-4, TST-16. Two evals are compared by their instants and their changes.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn two_evals_are_compared() {
    let directory = scratch();
    let file = directory.path().join("recordings.hgl");
    let source = r#"module m
struct Quote { bid: f64 }
fn pass(x: f64) -> f64 => x
fn quote(p: f64) -> Quote { when { return Quote(bid: p) } }
fn booked(book: dict<str, f64>) -> dict<str, f64> => book
fn numbered(ids: set<i64>) -> set<i64> => ids
fn listed(xs: list<f64>) -> list<f64> => xs
test recordings {
    assert eval pass([1.0, 2.0]) =={abs: 0.2} eval pass([1.1, 2.1])
    assert eval pass([1.0, 2.0]) !={abs: 0.01} eval pass([1.1, 2.1])
    assert eval pass([5.0]) == eval pass([0s: 5.0])
    assert eval quote([2.0]) =={abs: 0.5} eval quote([2.5])
    assert eval booked([{"a": 1.0}]) =={abs: 0.5} eval booked([{"a": 1.5}])
    assert eval booked([{"a": 1.0}]) !={abs: 9.0} eval booked([{"b": 1.0}])
    assert eval numbered([{1, 2}]) == eval numbered([{2, 1}])
    assert eval listed([[1.0, 2.0]]) =={rel: 0.5} eval listed([[1.0, 3.0]])
    assert raises("numeric.invalid_tolerance") { assert eval pass([]) =={abs: -1.0} eval pass([]) }
}
test starts {
    assert eval{start: @2026-01-01T00:00:00Z} pass([1.0]) !={abs: 1.0} eval pass([1.0])
    assert eval{start: @2026-01-01T00:00:00Z} pass([1us: 1.0]) == eval{start: @2026-01-01T00:00:00.000001Z} pass([0us: 1.0])
}
test kept {
    let seen = eval booked([{"a": 1.0}])
    let quoted = eval quote([2.0])
    assert seen =={abs: 0.5} [{"a": 1.5}]
    assert [{"a": 1.5}] !={abs: 0.25} seen
    assert seen =={abs: 0.5} eval booked([{"a": 1.5}])
    assert quoted == eval quote([2.0])
}
test far {
    assert eval pass([1.0]) =={rel: 0.1} eval pass([2.0])
}
"#;
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    let (last, passed) = outcomes.split_last().unwrap();
    assert_eq!(passed, [const { CaseOutcome::Passed }; 3]);
    assert_eq!(
        *last,
        CaseOutcome::Difference(format!(
            "{}:32:5: the traces differ at 0s from the start: the left one has 1.0, and the right one \
             has 2.0: 1.0 and 2.0 are not within abs: 0.0, rel: 0.1",
            file.display()
        ))
    );
}

/// TST-4, TST-6, TST-7, TST-9 to TST-11, CRUN-2, CRUN-3.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn trace_shapes_bounds_and_escaping_failures() {
    let source = r#"module m
fn pass(x: i64) -> i64 => x
fn flag(x: bool) -> bool => x
fn divides(x: i64) -> i64 => 12 // x
test short { assert eval pass([1, 2]) == [1] }
test long { assert eval pass([1]) == [1, _, 2] }
test silent { assert eval pass([_, 2]) == [0, 2] }
test timed { assert eval pass([1s: 2]) == [2s: 2] }
test same { assert eval flag([false]) != [false, _] }
test nothing { assert raises("numeric.division_by_zero") { eval divides([1]) } }
test other { assert raises("numeric.out_of_range") { eval divides([0]) } }
test before {
    eval divides([0])
    assert raises("numeric.division_by_zero") { eval divides([0]) }
}
test nested {
    assert raises("numeric.division_by_zero") {
        assert raises("numeric.out_of_range") { eval divides([0]) }
    }
}
test two {
    assert raises("numeric.division_by_zero") {
        eval divides([2])
        eval divides([0])
        eval pass([99])
    }
    assert eval pass([0, _, _]) == [0]
}
test bounds {
    assert eval{length: 2us} pass([0us: 1, 2us: 3]) == [0us: 1]
    assert eval{start: @2026-01-01T01:00+01:00, end: @2026-01-01T00:00:00.000001Z} pass([1, 2]) == [1]
    assert eval{length: 0us} pass([1]) == []
    assert eval{start: @2300-01-01T00:00:00Z} pass([1]) == []  # RUN-5, CRUN-3
    assert eval{start: @2026-01-01T00:00Z} pass([@2026-01-01T00:00:02Z: 3]) == [2s: 3]
    assert eval{start: @2026-01-01T00:00Z} pass([2s: 3]) == [@2026-01-01T00:00:02Z: 3]
    assert raises("run.end_and_length") { eval{end: @2026-01-01T00:00Z, length: 1us} pass([1]) }
    assert raises("run.bounds") { eval{start: @1970-01-01T00:00Z} pass([1]) }
}
test different { assert eval flag([false, _, true]) != [true, _, false] }
"#;
    let directory = scratch();
    let (status, record) = ran(directory.path(), &[("m.hgl", source)]);
    assert_eq!(format!("{status:?}"), format!("{:?}", ExitCode::FAILURE));
    assert_eq!(
        record
            .lines()
            .filter(|line| line.starts_with("failed "))
            .collect::<Vec<_>>(),
        [
            "failed 5",
            "failed 6",
            "failed 7",
            "failed 8",
            "failed 9",
            "failed 10",
            "failed 11",
            "failed 13",
            "failed 17"
        ],
        "{record}"
    );
    assert!(record.contains("test m::two\neval 22\ncell 0 6\nended\neval 22\nbroke numeric.division_by_zero\neval 27\ncell 0 0\nended\npassed\n"), "{record}");
    assert!(
        record.ends_with(
            "broke run.bounds\npassed\n\
             test m::different\neval 39\ncell 0 false\ncell 2 true\nended\npassed\n"
        ),
        "{record}"
    );
}

/// FN-6, TST-4, TST-10, ERR-17.3. The operation inside the lifted
/// function keeps its own line, including through a loop and a switch.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn scalar_value_functions_and_assertions() {
    ends_uncaught(
        "desk.hgl",
        "test uncaught { eval count([0]) }",
        (5, "desk.hgl:27: numeric.division_by_zero"),
        "desk.txt",
    );
}

/// TST-3, EXPR-3, CTRL-6, CTRL-10, CTRL-12, IDX-4: the ordinary statements of a test,
/// among its runs and assertions. EXPR-18: a compound assignment evaluates its place
/// once, and reads it after the right operand. The test `statements_of_a_test_on_the_sdk` of
/// `hgl_cli` holds hgraph to the same file.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn statements_of_a_test_have_one_record_on_both_targets() {
    matches_its_record("statements.txt");
}

/// TST-3, ERR-17: a failure in an ordinary statement ends its test, and is reported
/// at that statement. So is a false assertion inside one. TST-11: no `raises` takes
/// that (`not_caught`). ERR-6: a compound assignment to an absent key fails (`no_key`).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_failed_statement_is_reported_at_its_place() {
    let source = r#"module m
const fn divided(x: i64) -> i64 => 12 // x
test fails {
    let zero = 0
    let value = divided(zero)
}
test unmatched {
    let n = 3
    switch n { case 1: divided(1) }
}
test false_inside {
    let n = 3
    if n > 2 { assert n == 4 }
}
test false_in_a_condition {
    assert ({
        let n = 1
        assert n == 2
        true
    })
}
test not_caught { # TST-11
    assert raises("numeric.division_by_zero") {
        assert ({
            assert false
            true
        })
    }
}
test failure_in_a_condition {
    assert ({
        assert divided(0) == 1
        true
    })
}
test no_key { # ERR-6
    var book: dict<str, i64> = {"a": 1}
    book["b"] += 1
}
"#;
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    let expected = [
        ("m.hgl:5:9: ", "m.hgl:2: numeric.division_by_zero"),
        ("m.hgl:9:5: ", "m.hgl:9: switch.unmatched"),
        ("m.hgl:13:5: ", "the assertion is false"),
        ("m.hgl:16:5: ", "the assertion is false"),
        ("m.hgl:23:5: ", "the assertion is false"),
        ("m.hgl:31:5: ", "m.hgl:2: numeric.division_by_zero"),
        ("m.hgl:38:5: ", "m.hgl:38: value.missing_key"),
    ];
    assert_eq!(outcomes.len(), expected.len());
    for (outcome, (place, what)) in outcomes.iter().zip(expected) {
        assert!(matches!(outcome, CaseOutcome::Failed(_)), "{outcome:?}");
        let said = said(outcome);
        assert!(said.contains(place) && said.contains(what), "{said}");
    }
}

/// UNIT-7, UNIT-8, FN-6, FN-11, OPS-3, OPS-5, NUM-12, ERR-17.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn scalar_defaults_packs_comparisons_and_policies() {
    let source = r#"module m
const fn choose<T>(fallback: T = 1) -> T => fallback
const fn helper<T>() -> T => choose<T>()
const fn with_default<T>(fallback: T = helper<T>()) -> T => fallback
const fn offset(value: i64, step: i64 = 1 + 1) -> i64 => value + step
fn shifted(value: i64) -> i64 => offset(value)
fn three(a: bool, b: bool, c: bool) -> bool => a && b && c
fn either(a: bool, b: bool) -> bool => any_(a, false, b)
fn order(a: i64, b: i64) -> CmpResult => a <=> b
const fn below(outcome: CmpResult) -> bool => outcome == CmpResult.less
fn less(a: i64, b: i64) -> bool => below(a <=> b)
fn quotient(x: i64, y: i64) -> f64 => x /{zero: .fail} y
const fn checked(x: i64, y: i64 = 0) -> f64 => x /{zero: .fail} y
const fn bad(n: i64 = 1 // choose<i64>(0)) -> i64 => n
const fn guarded(value: i64, step: i64 = bad()) -> i64 => value + step
const fn fitted<T>(value: T, fallback: T = 1) -> T => fallback
fn widened(x: f64, y: f64) -> f64 => fitted<f64>(x, y)
const fn overflow() -> i64 => 9223372036854775807 + choose<i64>(1)
const fn ordered(tick: i64, left: i64 = overflow(), right: i64 = bad()) -> i64 => tick + left + right
fn reversed(tick: i64, l: i64, r: i64) -> i64 => ordered(tick, right: r, left: l)
fn inner(x: i64) -> i64 => guarded(x)
fn outer(x: i64) -> i64 {
    let first = inner(x)
    return ordered(first)
}

test defaults {
    assert with_default<i64>() == 1
    assert eval offset(value: [1]) == [3]
    assert eval shifted([1]) == [3]
    assert eval offset([1, 2], [_, 5]) == [3, 7]
    assert raises("numeric.division_by_zero") { assert bad() == 0 }
    assert eval widened([2.0, 3.0], [_, 4.0]) == [1.0, 4.0]
    assert raises("numeric.division_by_zero") { eval reversed([1, 2], [_, 3], [_, 4]) }
    assert eval reversed([_, 2], [_, 3], [1, 4]) == [_, 9]
    assert raises("numeric.division_by_zero") { eval outer([1]) }
    assert eval guarded([1], [5]) == [6]
    assert raises("numeric.division_by_zero") { eval guarded([1, 2], [_, 5]) }
    assert raises("numeric.division_by_zero") { eval guarded(value: [1]) }
}
test operands {
    assert eval three([false, _, true], [true, _, _], [_, true, _]) == [_, false, true]
    assert eval either([true, false], [false, _]) == [true, false]
    assert eval order([1, _, 3], [2, 1, _]) == [CmpResult.less, CmpResult.equivalent, CmpResult.greater]
    assert eval less([1, 3], [2, _]) == [true, false]
}
test policies {
    assert (1.0 /{zero: .nan} 0.0 <=> 0.0) == CmpResult.unordered
    assert raises("numeric.division_by_zero") { assert checked(1) == 0.0 }
    assert raises("numeric.division_by_zero") { eval quotient([3], [0]) }
    assert eval quotient([3], [2]) == [1.5]
}
test uncaught_default { eval guarded(value: [1]) }
test uncaught_policy { eval quotient([3], [0]) }
"#;
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, text) = recorded(&file, directory.path());
    assert_eq!(outcomes.len(), 5);
    for outcome in &outcomes[..3] {
        assert!(matches!(outcome, CaseOutcome::Passed), "{outcome:?}");
    }
    for (outcome, line) in outcomes[3..].iter().zip([14, 12]) {
        assert!(
            said(outcome).contains(&format!("m.hgl:{line}: numeric.division_by_zero")),
            "{outcome:?}"
        );
    }
    assert!(
        text.contains(
            "cell 0 CmpResult.less\ncell 1 CmpResult.equivalent\ncell 2 CmpResult.greater\n"
        ),
        "{text}"
    );
    assert!(text.contains("broke numeric.division_by_zero"), "{text}");
}

/// FN-3, RUN-4. A range can recurse during construction. Completed calls
/// in successive passes no longer count toward the bound.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn wiring_bounds_active_graph_calls() {
    let source = r#"module m
fn again(x: i64) -> i64 {
    var last = x
    for i in 0..<1 { last = again(last) }
    return last
}
fn pass(x: i64) -> i64 => x
fn many(x: i64) -> i64 {
    var last = x
    for i in 0..<1024 { last = pass(last) }
    return last
}
test depth { eval again([1]) }
test siblings { assert eval many([7]) == [7] }
"#;
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    let failure = said(&outcomes[0]);
    assert!(
        failure.contains("m.hgl:4: graph.depth_limit, in build"),
        "{failure}"
    );
    assert_eq!(outcomes[1], CaseOutcome::Passed);
}

/// FN-3, RUN-4. A program nested 100 deep is within the bound, built with no optimisation.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_program_nested_100_deep_runs() {
    let mut source = String::from(
        "module m\nfn n0(x: i64) -> i64 => x\ntest nested { assert eval n99([7]) == [7] }\n",
    );
    for graph in 1..100 {
        let called = graph - 1;
        source.push_str(&format!("fn n{graph}(x: i64) -> i64 => n{called}(x)\n"));
    }
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, &source).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes, [CaseOutcome::Passed]);
}

/// A lifted value function with a condition of its own, and one that makes text of a part
/// that has one.
const LIFTED_EXPECT: &str = r#"module m
const fn positive(x: i64) -> i64
    expect x > 0 raises "numeric.out_of_range"
{ return x }
fn g(x: i64) -> i64 => positive(x)
test bad { eval g([0]) }
struct Lot { size: i64 }
impl const fn convert(value: Lot) -> str
    expect value.size > 0 raises "numeric.out_of_range"
{ return "lot" }
const fn listed(x: Lot) -> str =>
    convert<str>([x])
fn h(x: Lot) -> str => listed(x)
test bad_part { eval h([Lot(size: 0)]) }
"#;

/// FN-12, FN-20. The target writes both calls.
#[test]
fn a_lifted_expect_is_written() {
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, LIFTED_EXPECT).unwrap();
    assert_eq!(unwritten(&file), Ok(Vec::new()));
}

/// FN-20, ERR-17.3. A lifted value function fails at its call, and the report names the
/// condition and its line. So does the conversion of a part of a text (FMT-5).
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_lifted_expect_reports_the_condition() {
    let directory = scratch();
    let file = directory.path().join("m.hgl");
    fs::write(&file, LIFTED_EXPECT).unwrap();
    let (outcomes, _) = recorded(&file, directory.path());
    assert_eq!(outcomes.len(), 2);
    for (outcome, [call, written, declared]) in outcomes.iter().zip([
        [
            "m.hgl:5: numeric.out_of_range",
            "expect x > 0",
            ", at m.hgl:3",
        ],
        [
            "m.hgl:12: numeric.out_of_range",
            "expect value.size > 0",
            ", at m.hgl:9",
        ],
    ]) {
        let failure = said(outcome);
        for part in [call, written, declared] {
            assert!(failure.contains(part), "{part}\n{failure}");
        }
    }
}

/// FN-3, RUN-4. Exercise owned local snapshots and cumulative stack growth
/// independently of how Rust lays out the heap-backed rows.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn large_graph_frames_stop_before_the_call_limit() {
    let mut parameters = String::new();
    let mut locals = String::new();
    let mut arguments = String::new();
    for i in 0..32 {
        parameters.push_str(&format!(", row{i}: list<i64, 1024>"));
        locals.push_str(&format!("    let saved{i} = row{i}\n"));
        arguments.push_str(&format!(", saved{i}"));
    }
    let source = format!(
        "module wide
export fn again(x: i64{parameters}) -> i64 {{
    var last = x
{locals}    for i in 0..<1 {{ last = again(last{arguments}) }}
    return last
}}
test linked {{ assert true }}
"
    );
    check_large_graph(&source, &", &row".repeat(32), true);
}

/// FN-3, RUN-4. At opt-level zero, copying one array for each outgoing
/// argument would reserve over 16 MiB on entry, even before the loop.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn one_call_can_forward_a_large_input_many_times() {
    let parameters = (0..2100)
        .map(|i| format!(", row{i}: list<i64, 1024>"))
        .collect::<String>();
    // EXPR-7, CTRL-1. Each index or choice has its own lowered temporary.
    for (inputs, forwarded, argument, input) in [
        ("rows: list<i64, 1024>", "rows", "rows", "&row"),
        (
            "rows: list<list<i64, 1024>, 1>",
            "rows",
            "rows[0]",
            "&[row]",
        ),
        (
            "a: list<i64, 1024>, b: list<i64, 1024>, const flag: bool",
            "a, b, flag",
            "if flag { a } else { b }",
            "&row, &row, true",
        ),
    ] {
        let arguments = format!(", {argument}").repeat(2100);
        let source = format!(
            "module wide
fn consume_rows(x: i64{parameters}) -> i64 => x
export fn again(x: i64, {inputs}) -> i64 {{
    var last = x
    for i in 0..<1 {{ last = again(last, {forwarded}) }}
    return consume_rows(last{arguments})
}}
test linked {{ assert true }}
"
        );
        check_large_graph(&source, &format!(", {input}"), false);
    }
}

/// Supply the rows from Rust so the probe measures the generated graph
/// independently of the code for replaying a large trace.
fn check_large_graph(source: &str, rows: &str, grow_stack: bool) {
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), source).output;
    if grow_stack {
        // Leave 256 KiB live at each level. Without the growth check,
        // the probe's stack runs out before the limit of 512 calls.
        let text = &mut emitted(&mut output, "crates/wide/src/lib.rs").text;
        let start = text.find("pub fn again(").unwrap();
        let body = start + text[start..].find('{').unwrap() + 1;
        text.insert_str(
            body,
            "let frame = [0_u8; 256 * 1024]; std::hint::black_box(&frame);",
        );
    }
    let line = source
        .lines()
        .position(|line| line.contains("last = again("))
        .unwrap()
        + 1;
    let probe = format!(
        r#"
fn main() {{
    let settings = hgl_engine::Settings::default();
    let stack = settings.host_stack_bytes;
    std::thread::Builder::new().stack_size(stack).spawn(move || {{
        let mut wiring = hgl_engine::Wiring::with(settings);
        let x = wiring.replay(vec![(0, 1_i64)]);
        let row = [x; 1024];
        wide::again(&mut wiring, x{rows});
        let failure = wiring.failure().unwrap();
        assert_eq!(failure.code, "graph.depth_limit");
        assert_eq!(failure.at.line, {line});
        assert_eq!(failure.phase, hgl_engine::Phase::Build);
    }}).unwrap().join().unwrap();
}}
"#
    );
    run_probe(directory.path(), &mut output, &probe);
}

/// FN-3, CTRL-5, ERR-17. Both paths wire the recursive loop. A failure
/// in the first copy must end the other copy before it recurses again.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn a_failed_continuation_is_not_wired_twice() {
    let source = r#"module m
fn wired(x: i64) -> i64 => x
export fn copied(n: i64, ended: bool, x: i64) -> i64 {
    var last = x
    if ended {
        last = wired(x)
        if ended { return x }
    } else { last = wired(last) }
    for i in 0..<1 { last = copied(n, ended, last) }
    return last
}
test depth { eval copied([1], [false], [7]) }
"#;
    let directory = scratch();
    let mut output = Checked::from_source(directory.path(), source).output;
    // Fail promptly if a regression starts exploring both subtrees at each
    // level. The probe itself makes the outermost call without a guard.
    let text = &mut emitted(&mut output, "crates/m/src/lib.rs").text;
    let start = text.find("pub fn copied(").unwrap();
    let body = start + text[start..].find('{').unwrap() + 1;
    text.insert_str(
        body,
        r#"
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CALLS: AtomicUsize = AtomicUsize::new(0);
        assert!(CALLS.fetch_add(1, Ordering::Relaxed) < 513);
    "#,
    );
    run_probe(
        directory.path(),
        &mut output,
        r#"
fn main() {
    let settings = hgl_engine::Settings::default();
    let stack = settings.host_stack_bytes;
    std::thread::Builder::new().stack_size(stack).spawn(move || {
        let mut wiring = hgl_engine::Wiring::with(settings);
        let n = wiring.replay(vec![(0, 1_i64)]);
        let ended = wiring.replay(vec![(0, false)]);
        let x = wiring.replay(vec![(0, 7_i64)]);
        m::copied(&mut wiring, n, ended, x);
        let failure = wiring.failure().unwrap();
        assert_eq!(failure.code, "graph.depth_limit");
        assert_eq!(failure.phase, hgl_engine::Phase::Build);
    }).unwrap().join().unwrap();
}
"#,
    );
}
