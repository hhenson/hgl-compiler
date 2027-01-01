//! Reads what generated graphs with a `capture` give, cycle by cycle, for the test
//! `a_captured_error_names_the_line_of_the_source`.

use std::sync::Arc;

use hgl_engine::collections::{DictDelta, DictEdit};
use hgl_engine::{CapturedError, Dict, FOREVER, Phase, Run, Wire, Wiring};
use hgl_test_host::START;

/// A run of the graph that `wire` makes of the entries of a dictionary.
fn members(wire: impl FnOnce(&mut Wiring, Wire<Dict<i64, i64>>)) -> Run {
    let changed = |updated: Vec<(i64, i64)>, removed: Vec<i64>| {
        DictEdit::Delta(DictDelta { updated, removed })
    };
    let mut wiring = Wiring::new();
    let entries = wiring.replay_edits::<Dict<i64, i64>>(vec![
        (0, DictEdit::Whole([(1, 2), (2, 4)].into_iter().collect())),
        (1, changed(vec![(1, 0), (2, 6)], vec![])),
        (2, changed(vec![(3, 1)], vec![1])),
        (3, changed(vec![(2, 3)], vec![])),
    ]);
    wire(&mut wiring, entries);
    started(wiring)
}

fn started(wiring: Wiring) -> Run {
    Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap()
}

fn main() {
    // Member 1 fails in the second cycle, where member 2 still publishes. The third
    // starts all again: the count of member 2 is 1, as that of the new member 3.
    let mut values = members(|wiring, entries| {
        let kept = m::kept(wiring, entries);
        wiring.result(kept);
    });
    for (offset, updated, removed) in [
        (0, vec![(1, 106), (2, 103)], vec![]),
        (1, vec![(2, 202)], vec![]),
        (2, vec![(2, 102), (3, 112)], vec![1]),
        (3, vec![(2, 204)], vec![]),
    ] {
        values.cycle(START + offset).unwrap();
        let given = values.root().result::<Dict<i64, i64>>().unwrap();
        let entries = given.updated();
        let mut entries: Vec<_> = entries
            .map(|(key, entry)| (key, *entry.value().unwrap()))
            .collect();
        entries.sort_unstable();
        assert_eq!(entries, updated, "cycle {offset}");
        let gone: Vec<i64> = given.removed().collect();
        assert_eq!(gone, removed, "cycle {offset}");
    }
    values.end().unwrap();

    let mut errors = members(|wiring, entries| {
        let caught = m::caught(wiring, entries);
        wiring.result(caught);
    });
    for offset in 0..4 {
        errors.cycle(START + offset).unwrap();
        let error = errors.root().result::<CapturedError>().unwrap();
        assert_eq!(error.modified(), offset == 1, "cycle {offset}");
        if let Some(error) = error.value() {
            assert_eq!(error.evaluation_time, START + 1);
            assert_eq!(error.failure.code, "numeric.division_by_zero");
            assert_eq!(error.failure.phase, Phase::Run);
            assert_eq!(error.failure.node.name, "portion");
            // The line of the division.
            assert_eq!(error.failure.at.line, 6);
            assert_eq!(error.failure.path.to_string(), "`map`[1]");
        } else {
            assert_eq!(offset, 0);
        }
    }
    errors.end().unwrap();

    // One that the program made is at the line where its value was expected, and the
    // division in the function at its own.
    let mut wiring = Wiring::new();
    let x = wiring.replay::<i64>(vec![(0, -1), (1, 0)]);
    let refused = m::refused(&mut wiring, x);
    wiring.result(refused);
    let mut run = started(wiring);
    for (offset, message, line) in [(0, "below zero", 24), (1, "a division by zero", 20)] {
        run.cycle(START + offset).unwrap();
        let error = run.root().result::<CapturedError>().unwrap();
        assert!(error.modified(), "cycle {offset}");
        let error = error.value().unwrap();
        assert_eq!(error.message().as_str(), message);
        assert_eq!(error.failure.at.line, line, "cycle {offset}");
        assert_eq!(error.node().as_str(), "strict");
    }
    run.end().unwrap();

    // A false `expect` is at its call, and the first of two operands that fail is the one
    // written first.
    let x = |wiring: &mut Wiring| wiring.replay::<i64>(vec![(0, 0)]);
    let mut wiring = Wiring::new();
    let given = x(&mut wiring);
    let unexpected = m::unexpected(&mut wiring, given);
    wiring.result(unexpected);
    fails_at(wiring, "numeric.out_of_range", 35);
    let mut wiring = Wiring::new();
    let given = x(&mut wiring);
    let unmade = m::unmade(&mut wiring, given);
    wiring.result(unmade);
    fails_at(wiring, "numeric.division_by_zero", 43);

    // Raised again it has the line of the call, and that of the `expect`.
    let mut wiring = Wiring::new();
    let given = x(&mut wiring);
    let reraised = m::reraised(&mut wiring, given);
    wiring.result(reraised);
    let failure = started(wiring).cycle(START).unwrap_err().first;
    assert_eq!((failure.at.line, failure.node.name), (35, "again"));
    let said = failure.to_string();
    assert!(
        said.contains("expect x > 0, at ") && said.ends_with(":32"),
        "{said}"
    );
}

/// The error that the first cycle gives has `code`, and is at `line`.
fn fails_at(wiring: Wiring, code: &str, line: u32) {
    let mut run = started(wiring);
    run.cycle(START).unwrap();
    let error = run.root().result::<CapturedError>().unwrap();
    let failure = &error.value().unwrap().failure;
    assert_eq!((failure.code, failure.at.line), (code, line));
    run.end().unwrap();
}
