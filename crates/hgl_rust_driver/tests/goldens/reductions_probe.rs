//! Counts the calls and the memory of generated reductions, cycle by cycle. The test
//! `a_change_calls_the_function_once_a_level` puts the counter of the calls in.

mod alloc_count;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use hgl_engine::collections::{DictDelta, DictEdit};
use hgl_engine::{Dict, FOREVER, Run, Wire, Wiring};
use hgl_test_host::START;
use m::EVALUATIONS;

/// Ten levels of pairs.
const KEYS: i64 = 1000;
const LEVELS: usize = 10;
/// So many that what the host has beside its lists does not count.
const MANY: i64 = 100_000;

type Book = Dict<i64, i64>;

/// A run over `keys` members, of which some then change.
fn start(keys: i64, wire: impl FnOnce(&mut Wiring, Wire<Book>) -> Wire<i64>) -> Run {
    let changed = |updated: Vec<(i64, i64)>, removed: Vec<i64>| {
        DictEdit::Delta(DictDelta { updated, removed })
    };
    let mut wiring = Wiring::new();
    let whole = (0..keys).map(|key| (key, key)).collect();
    let entries = wiring.replay_edits::<Book>(vec![
        (0, DictEdit::Whole(whole)),
        (1, changed(vec![(7, 1)], vec![])),
        // In different halves of the tree.
        (2, changed(vec![(3, 1), (keys - 1, 1)], vec![])),
        (4, changed(vec![(7, 2)], vec![])),
        (5, changed(vec![], vec![5])),
        (6, changed(vec![(5, 1)], vec![])),
    ]);
    let result = wire(&mut wiring, entries);
    wiring.result(result);
    Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap()
}

fn calls() {
    let mut run = start(KEYS, m::by_node);
    for (offset, most) in [
        (0, KEYS as usize - 1),
        (1, LEVELS),
        (2, 2 * LEVELS - 1),
        (3, 0),
        (4, LEVELS),
        // The step of the member that left does not run, and those above it do.
        (5, LEVELS - 1),
        (6, LEVELS),
    ] {
        run.cycle(START + offset).unwrap();
        let evaluated = EVALUATIONS.swap(0, Ordering::Relaxed);
        println!("cycle {offset}: {evaluated} calls");
        assert!(evaluated <= most, "cycle {offset}: {evaluated}");
        assert!(offset == 3 || evaluated > 0, "cycle {offset}");
    }
    run.end().unwrap();
}

fn memory() {
    // The dictionary is there before the reduction, so that what a cycle asks for as the
    // reduction begins is the reduction's.
    let mut run = start(MANY, |wiring, entries| {
        let on = wiring.replay(vec![(0, false), (3, true)]);
        m::while_on(wiring, entries, on)
    });
    run.cycle(START).unwrap();
    let change = |run: &mut Run, offset| {
        let (done, asked) = alloc_count::allocations(|| run.cycle(START + offset));
        done.unwrap();
        asked
    };
    let alone = change(&mut run, 1);
    run.cycle(START + 2).unwrap();
    let (done, _, bytes) = alloc_count::measure(|| run.cycle(START + 3));
    done.unwrap();
    println!("{} bytes a key", bytes as f64 / MANY as f64);
    assert!(bytes > 8 * MANY as usize, "{bytes}");
    assert!(bytes <= 16 * MANY as usize, "{bytes}");
    assert_eq!(change(&mut run, 4), alone);
    run.end().unwrap();
}

fn main() {
    calls();
    memory();
}
