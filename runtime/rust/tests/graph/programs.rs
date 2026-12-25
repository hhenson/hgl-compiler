//! The baseline programs give what hgraph gave, cell by cell. hgraph's values
//! are of hgl `d36fa74f` with hgraph 0.9.41 (hgl-compiler#3025).

use std::sync::Arc;

use hgl_engine::{Fault, Storage, Wiring};

use crate::common::{
    Alone, Program, START, Ticks, chain, chain_out, control, fan_out, mixed, stateful,
    stateful_out, step,
};

/// Miri takes long, so there a run is short. Its cells are then compared with
/// the model only.
const TICKS: i64 = if cfg!(miri) { 12 } else { 1000 };

/// The record of a run, as `hgl test --record` writes it (#3001): a line for
/// each cell that the result published, `cell TEST TIME TEXT` with the
/// microseconds since the start, then `ended TEST`.
fn record(test: usize, program: Program, storage: Storage) -> Vec<String> {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Ticks>(TICKS, ());
    program(&mut wiring, source, TICKS);
    wiring.store(storage);
    let plan = Arc::new(wiring.plan());
    let mut run = Alone::start(&plan, START).expect("it starts");
    let mut lines = Vec::new();
    for time in 1..=TICKS {
        run.wake(source.node());
        run.cycle(START + time).expect("no node fails");
        let result = run.result::<i64>().expect("it has a result");
        if result.modified()
            && let Some(value) = result.value()
        {
            lines.push(format!("cell {test} {time} {value}"));
        }
    }
    run.stop().expect("it stops");
    lines.push(format!("ended {test}"));
    lines
}

/// Runs a program with both orders of memory, and compares each record with
/// that of `model`: what the result publishes at each tick.
fn runs(test: usize, program: Program, model: impl FnMut(i64) -> Option<i64>) -> Vec<String> {
    let made = record(test, program, Storage::DepthFirst);
    assert_eq!(made, record(test, program, Storage::Wired));
    let values = (1..=TICKS).zip((1..=TICKS).map(model));
    let cells = values.filter_map(|(time, value)| Some(format!("cell {test} {time} {}", value?)));
    let expected: Vec<_> = cells.chain([format!("ended {test}")]).collect();
    assert_eq!(made, expected);
    made
}

/// The model of a program that ends in `check`.
fn checked(mut value: impl FnMut(i64) -> i64) -> impl FnMut(i64) -> Option<i64> {
    let mut sum = 7;
    move |tick| {
        sum = no_fault(mixed(sum, value(tick)));
        (tick == TICKS).then_some(sum)
    }
}

fn no_fault(value: Result<i64, Fault>) -> i64 {
    value.expect("it does not overflow")
}

/// The model of so many steps in a row.
fn chained(tick: i64, length: i64) -> i64 {
    (0..length).fold(tick, |value, by| no_fault(step(value, by)))
}

/// The model of `tracked`.
fn tracked() -> impl FnMut(i64) -> i64 {
    let (mut count, mut mean, mut high) = (0, 0.0, 0);
    move |tick| {
        count += 1;
        mean += ((tick % 1000) as f64 - mean) * 0.1;
        high = tick.max(high);
        if mean > 500.0 { high - count } else { count }
    }
}

/// Compares a record with hgraph's: how many cells, and the last one.
fn is_hgraphs(record: &[String], cells: usize, last: &str) {
    if TICKS == 1000 {
        assert_eq!(record.len(), cells + 1);
        assert_eq!(record[cells - 1], last);
    }
}

#[test]
fn control_gives_hgraphs_cell() {
    let record = runs(0, control, checked(|tick| tick));
    is_hgraphs(&record, 1, "cell 0 1000 943450445");
}

#[test]
fn chain_of_1_gives_hgraphs_cell() {
    let record = runs(1, chain::<1>, checked(|tick| chained(tick, 1)));
    is_hgraphs(&record, 1, "cell 1 1000 943450445");
}

#[test]
fn chain_of_10_gives_hgraphs_cell() {
    let record = runs(2, chain::<10>, checked(|tick| chained(tick, 10)));
    is_hgraphs(&record, 1, "cell 2 1000 480594357");
}

#[test]
fn chain_of_100_gives_hgraphs_cell() {
    let record = runs(3, chain::<100>, checked(|tick| chained(tick, 100)));
    is_hgraphs(&record, 1, "cell 3 1000 29281115");
}

#[test]
fn stateful_gives_hgraphs_cell() {
    let record = runs(4, stateful, checked(tracked()));
    is_hgraphs(&record, 1, "cell 4 1000 107107236");
}

#[test]
fn fan_out_gives_hgraphs_cell() {
    let sum = |tick| (0..100).map(|by| no_fault(step(tick, by))).sum();
    let record = runs(5, fan_out, |tick| (tick == TICKS).then(|| sum(tick)));
    is_hgraphs(&record, 1, "cell 5 1000 104950");
}

#[test]
fn chain_out_gives_hgraphs_cells() {
    let record = runs(6, chain_out, |tick| Some(chained(tick, 10)));
    assert_eq!(record[0], "cell 6 1 46");
    is_hgraphs(&record, 1000, "cell 6 1000 1045");
}

#[test]
fn stateful_out_gives_hgraphs_cells() {
    let mut value = tracked();
    let record = runs(7, stateful_out, |tick| Some(value(tick)));
    assert_eq!(record[0], "cell 7 1 1");
    is_hgraphs(&record, 1000, "cell 7 1000 0");
}
