//! The Rust engine publishes what hgraph does, cell by cell: the baseline
//! programs of `runtime/rust/tests/baseline` (hgl-compiler#3041).
//!
//! `hgraph.txt` there is hgraph's record of them. This runs each on the engine,
//! wired by hand from the nodes that the engine's own tests use, writes the
//! engine's record in the same form (`docs/architecture/runner.md`, "The record
//! of a run"), and has `hgl_build_tool compare-records` compare the two. It is
//! a test of this crate and not of the engine's, as the tool is built here.

#![forbid(unsafe_code)]

use std::env::consts::EXE_SUFFIX;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use common::timed::{Alarmed, AtStart, Divides, Given, Hooked, Idle, List, MS, Over, Sum};
use common::{Program, START, Ticking, every};
use hgl_engine::{Driver, FOREVER, Failures, Next, Plan, Run, Wire, Wiring};

#[path = "../../../runtime/rust/tests/common/mod.rs"]
#[expect(
    dead_code,
    reason = "the engine's own tests drive a graph in more ways"
)]
mod common;

/// A test of a baseline module: its name, how it is wired, and the code that
/// its `assert raises` expects.
type Case = (&'static str, fn(&mut Wiring), Option<&'static str>);

const DIVISION: Option<&str> = Some("numeric.division_by_zero");

/// The tests of `scalar.hgl`.
const SCALAR: &[Case] = &[
    ("control_1000", |w| ticked(w, common::control), None),
    ("chain_1", |w| ticked(w, common::chain::<1>), None),
    ("chain_10", |w| ticked(w, common::chain::<10>), None),
    ("chain_100", |w| ticked(w, common::chain::<100>), None),
    ("stateful_1000", |w| ticked(w, common::stateful), None),
    ("fan_out_1000", |w| ticked(w, common::fan_out), None),
    ("chain_out_10", |w| ticked(w, common::chain_out), None),
    (
        "stateful_out_1000",
        |w| ticked(w, common::stateful_out),
        None,
    ),
];

/// The tests of `timed.hgl`.
const TIMED: &[Case] = &[
    ("idle_1000", |w| ticked(w, idle), None),
    ("slow_3", slow, None),
    ("alarm_and_input", alarm_and_input, None),
    ("wake_at_start", wake_at_start, None),
    ("division_by_zero", division_by_zero, DIVISION),
    ("failure_of_lower_rank", failure_of_lower_rank, DIVISION),
    ("failing_start", failing_start, DIVISION),
];

/// Wires a program over the ticks that `n: 1000` gives.
fn ticked(wiring: &mut Wiring, program: Program) {
    let n = 1000;
    let tick = wiring.node::<Ticking>(every(1, n), ());
    program(wiring, tick, n);
}

fn given(wiring: &mut Wiring, list: List) -> Wire<i64> {
    wiring.node::<Given>(list as i64, ())
}

fn idle(wiring: &mut Wiring, tick: Wire<i64>, _: i64) {
    let made = wiring.node::<Idle>((), (tick,));
    wiring.result(made);
}

fn slow(wiring: &mut Wiring) {
    let made = wiring.node::<Ticking>(every(10 * MS, 3), ());
    wiring.result(made);
}

fn alarm_and_input(wiring: &mut Wiring) {
    let x = given(wiring, List::Alarm);
    let made = wiring.node::<Alarmed>((), (x,));
    wiring.result(made);
}

fn wake_at_start(wiring: &mut Wiring) {
    let x = given(wiring, List::Late);
    let made = wiring.node::<AtStart>((), (x,));
    wiring.result(made);
}

fn division_by_zero(wiring: &mut Wiring) {
    let x = given(wiring, List::OneZero);
    let made = wiring.node::<Divides>((), (x,));
    wiring.result(made);
}

/// `pass` is a step by 0.
fn failure_of_lower_rank(wiring: &mut Wiring) {
    let x = given(wiring, List::OneZero);
    let passed = common::chained(wiring, x, 1);
    let passed = common::chained(wiring, passed, 1);
    let over = wiring.node::<Over>((), (passed,));
    let y = given(wiring, List::Both);
    let divided = wiring.node::<Divides>((), (y,));
    let made = wiring.node::<Sum>((), (over, divided));
    wiring.result(made);
}

fn failing_start(wiring: &mut Wiring) {
    let x = given(wiring, List::Late);
    let good = wiring.node::<Hooked>(1, (x,));
    let made = wiring.node::<Hooked>(0, (good,));
    wiring.result(made);
}

/// Simulates a graph, and writes a `cell` for each value that its `i64` result
/// publishes.
fn simulate(plan: &Arc<Plan>, record: &mut String) -> Result<(), Failures> {
    let mut run = Run::start(plan, START, FOREVER)?;
    while let Next::Cycle(now) = run.next(Driver::Simulation) {
        let done = run.cycle(now);
        // What a cycle published before it failed is in the record too.
        let result = run.root().result::<i64>().expect("it has a result");
        if result.modified()
            && let Some(value) = result.value()
        {
            writeln!(record, "cell {} {value}", now - START).unwrap();
        }
        done?;
    }
    run.end().map_err(|first| Failures { first, stop: None })
}

/// Writes the record of the tests of a module.
fn record(name: &str, cases: &[Case], record: &mut String) {
    let source = fs::read_to_string(baseline().join(format!("{name}.hgl"))).unwrap();
    for (test, wire, raises) in cases {
        // Each test is on one line, that of its `eval`.
        let start = format!("test {test} {{");
        let line = source.lines().position(|line| line.starts_with(&start));
        let line = 1 + line.unwrap_or_else(|| panic!("{name}.hgl has no test {test}"));
        writeln!(record, "test bench.{name}::{test}\neval {line}").unwrap();
        let mut wiring = Wiring::new();
        wire(&mut wiring);
        let failed = simulate(&Arc::new(wiring.plan()), record).err();
        let code = failed.map(|failed| failed.first.code);
        match code {
            Some(code) => writeln!(record, "broke {code}").unwrap(),
            None => record.push_str("ended\n"),
        }
        if code == *raises {
            record.push_str("passed\n");
        } else {
            writeln!(record, "failed {line}").unwrap();
        }
    }
}

/// The engine's record of every program that it has nodes for.
fn engines_record() -> String {
    let mut made = "target hgl-rust\n".to_owned();
    record("scalar", SCALAR, &mut made);
    record("timed", TIMED, &mut made);
    made
}

fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn baseline() -> PathBuf {
    workspace().join("runtime/rust/tests/baseline")
}

/// The `hgl_build_tool` to run: see [`tool_of`].
fn tool() -> PathBuf {
    let program = std::env::current_exe().expect("the test program's path");
    tool_of(&program, Path::new(env!("CARGO_BIN_EXE_hgl_build_tool")))
}

/// The tool in the directory above that of the test program `program`, or
/// `built`, Cargo's path of it, where there is none.
///
/// Packed test programs (`recipe.toml`) have theirs there, with the paths in it
/// made those of the tester. The one at `built` is then the builder's: it may
/// still be on the host, but it reads its lists at a path that is not there.
fn tool_of(program: &Path, built: &Path) -> PathBuf {
    let above = program.parent().and_then(Path::parent);
    above
        .map(|above| above.join(format!("hgl_build_tool{EXE_SUFFIX}")))
        .filter(|packed| packed.is_file())
        .unwrap_or_else(|| built.to_path_buf())
}

/// Compares hgraph's record with `record`, kept as `name`: the exit status and
/// what was said.
fn compared(name: &str, record: &str) -> (Option<i32>, String) {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&path, record).unwrap();
    let accepted = workspace().join("crates/hgl_hgraph/ci/accepted_differences.toml");
    let output = Command::new(tool())
        .arg("compare-records")
        .args([&baseline().join("hgraph.txt"), &path])
        .arg("--accepted")
        .arg(accepted)
        .output()
        .expect("the tool runs");
    let said = [output.stdout, output.stderr].concat();
    (
        output.status.code(),
        String::from_utf8_lossy(&said).into_owned(),
    )
}

/// Every program the engine has nodes for gives hgraph's cells at hgraph's
/// times, or breaks as it does. The others are on the engine's list,
/// `runtime/rust/ci/unsupported_cases.toml`.
#[test]
fn the_engine_publishes_what_hgraph_does() {
    let (status, said) = compared("baseline.txt", &engines_record());
    assert_eq!(status, Some(0), "left is hgraph, right the engine\n{said}");
    let ran = SCALAR.len() + TIMED.len();
    assert!(
        said.starts_with(&format!("tests: {ran} compared, 0 different,")),
        "{said}"
    );
}

/// The comparison sees one wrong value and one wrong time.
#[test]
fn a_changed_cell_is_named_with_its_test_line_and_time() {
    let record = engines_record();
    for (name, cell, wrong, test, time) in [
        (
            "wrong_value.txt",
            "cell 7 52\n",
            "cell 7 53\n",
            "bench.scalar::chain_out_10",
            7,
        ),
        (
            "wrong_time.txt",
            "cell 20000 2\n",
            "cell 20001 2\n",
            "bench.timed::slow_3",
            20_000,
        ),
    ] {
        assert_eq!(record.matches(cell).count(), 1, "{cell}");
        let start = record.find(&format!("test {test}\n")).expect("it ran");
        let line = record[start..].lines().nth(1).expect("it has a run");
        let line = line.strip_prefix("eval ").expect("a run has a line");
        let (status, said) = compared(name, &record.replace(cell, wrong));
        assert_eq!(status, Some(1), "{said}");
        let named =
            format!("{test}: line {line}, at {time}us\n    left:  {cell}    right: {wrong}tests: ");
        assert!(said.starts_with(&named), "{said}");
    }
}

/// The packed tool goes before the builder's, also where both are there.
#[test]
fn the_tool_above_the_program_goes_before_cargos() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("baseline_tool");
    // Left over from an earlier run, perhaps.
    fs::remove_dir_all(&root).ok();
    let name = format!("hgl_build_tool{EXE_SUFFIX}");
    let (packed, built) = (root.join("packed"), root.join("built"));
    for directory in [&packed.join("tests"), &built] {
        fs::create_dir_all(directory).unwrap();
    }
    let program = packed.join("tests/baseline");
    let (packed, built) = (packed.join(&name), built.join(&name));
    fs::write(&built, "").unwrap();
    assert_eq!(tool_of(&program, &built), built);
    fs::write(&packed, "").unwrap();
    assert_eq!(tool_of(&program, &built), packed);
}
