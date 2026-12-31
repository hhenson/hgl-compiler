//! Counts the evaluations of the members of a generated `map`, cycle by cycle. The
//! test `a_cycle_evaluates_the_members_with_something_new` puts the counter in.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use hgl_engine::collections::{DictDelta, DictEdit};
use hgl_engine::{Dict, FOREVER, Run, Wiring};
use hgl_test_host::START;
use m::EVALUATIONS;

const KEYS: i64 = 1000;

fn main() {
    let changed = |updated: Vec<(i64, i64)>, removed: Vec<i64>| {
        DictEdit::Delta(DictDelta { updated, removed })
    };
    let mut wiring = Wiring::new();
    let entries = wiring.replay_edits::<Dict<i64, i64>>(vec![
        (
            0,
            DictEdit::Whole((0..KEYS).map(|key| (key, key)).collect()),
        ),
        (1, changed(vec![(7, 1)], vec![])),
        (4, changed(vec![(KEYS, 1)], vec![3])),
    ]);
    let by = wiring.replay(vec![(0, 2), (3, 3)]);
    let result = m::all(&mut wiring, entries, by);
    wiring.result(result);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    // All start, one changes, none does, what they share does, one comes and one goes.
    for (offset, expected) in [(0, KEYS), (1, 1), (2, 0), (3, KEYS), (4, 1)] {
        run.cycle(START + offset).unwrap();
        let evaluated = EVALUATIONS.swap(0, Ordering::Relaxed);
        assert_eq!(evaluated as i64, expected, "cycle {offset}");
    }
    run.end().unwrap();
}
