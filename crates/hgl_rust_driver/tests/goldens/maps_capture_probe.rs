//! Puts a generated `map` in a `capture`, and reads what each gives, cycle by cycle, for
//! the test `a_captured_map_restarts_with_fresh_members`.

use std::sync::Arc;

use hgl_engine::collections::{DictDelta, DictEdit};
use hgl_engine::{CapturedError, Dict, FOREVER, NodeDesc, Phase, Place, Run, Wiring};
use hgl_test_host::START;

const CAPTURE: &NodeDesc = &NodeDesc {
    name: "capture",
    at: Place {
        file: "maps_capture_probe.rs",
        line: 1,
    },
};

/// A run of the captured `map`, which gives its value or, with `errors`, its error.
fn run(errors: bool) -> Run {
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
    let captured = wiring.capture(CAPTURE, |child| {
        let entries = child.outer(entries);
        m::portions(child, entries)
    });
    if errors {
        wiring.result(captured.error);
    } else {
        wiring.result(captured.value);
    }
    Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap()
}

fn main() {
    // Member 1 fails in the second cycle, where member 2 still publishes. The third
    // starts all again: the count of member 2 is 1, as that of the new member 3.
    let mut values = run(false);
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

    let mut errors = run(true);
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
}
