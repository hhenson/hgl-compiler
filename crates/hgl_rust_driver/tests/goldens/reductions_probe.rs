//! Counts the calls and the memory of generated reductions, cycle by cycle. The test
//! `a_change_calls_the_function_once_a_level` puts the counter of the calls in.

mod alloc_count;

use std::collections::BTreeSet;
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

/// What one cycle does to the dictionary.
struct Change {
    offset: i64,
    updated: Vec<(i64, i64)>,
    removed: Vec<i64>,
}

/// What happens after the first cycle. In cycle 3 nothing does.
fn changes(keys: i64) -> Vec<Change> {
    let change = |offset, updated, removed| Change {
        offset,
        updated,
        removed,
    };
    // One in a hundred, half of them beside another.
    let burst = (0..keys / 200).flat_map(|nth| [nth * 200, nth * 200 + 1]);
    vec![
        change(1, vec![(7, 1)], vec![]),
        // In different halves of the tree.
        change(2, vec![(3, 1), (keys - 1, 1)], vec![]),
        change(4, vec![(7, 2)], vec![]),
        change(5, vec![], vec![5]),
        change(6, vec![(5, 1)], vec![]),
        change(7, burst.map(|key| (key, 3)).collect(), vec![]),
    ]
}

/// A run over `keys` members, each of its own number at first, which then change.
fn start(keys: i64, wire: impl FnOnce(&mut Wiring, Wire<Book>) -> Wire<i64>) -> Run {
    let mut wiring = Wiring::new();
    let whole = (0..keys).map(|key| (key, key)).collect();
    let mut edits = vec![(0, DictEdit::Whole(whole))];
    edits.extend(changes(keys).into_iter().map(|change| {
        let Change {
            offset,
            updated,
            removed,
        } = change;
        (offset, DictEdit::Delta(DictDelta { updated, removed }))
    }));
    let entries = wiring.replay_edits::<Book>(edits);
    let result = wire(&mut wiring, entries);
    wiring.result(result);
    Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap()
}

/// The pairs above the slots `changed` whose two sides are there, each once, where all of
/// `held` are: a slot is a key here, as no key goes for good.
fn pairs_above(changed: &[i64], held: &[Option<i64>]) -> usize {
    let mut below: Vec<bool> = held.iter().map(Option::is_some).collect();
    let mut touched: BTreeSet<usize> = changed.iter().map(|key| *key as usize).collect();
    let mut pairs = 0;
    while below.len() > 1 {
        touched = touched.iter().map(|at| at / 2).collect();
        let there = |at: usize| below.get(at).is_some_and(|there| *there);
        pairs += touched
            .iter()
            .filter(|at| there(**at * 2) && there(**at * 2 + 1))
            .count();
        below = (0..below.len().div_ceil(2))
            .map(|at| there(at * 2) || there(at * 2 + 1))
            .collect();
    }
    pairs
}

/// RED-3: the sum after each cycle, and the calls that it took.
fn calls(name: &str, wire: impl FnOnce(&mut Wiring, Wire<Book>) -> Wire<i64>) {
    let mut run = start(KEYS, wire);
    let mut held: Vec<Option<i64>> = (0..KEYS).map(Some).collect();
    let mut changes = changes(KEYS).into_iter().peekable();
    for offset in 0..=7 {
        let mut changed: Vec<i64> = Vec::new();
        if offset == 0 {
            changed.extend(0..KEYS);
        } else if let Some(change) = changes.next_if(|change| change.offset == offset) {
            for (key, value) in change.updated {
                held[key as usize] = Some(value);
                changed.push(key);
            }
            for key in change.removed {
                held[key as usize] = None;
                changed.push(key);
            }
        }
        run.cycle(START + offset).unwrap();
        let called = EVALUATIONS.swap(0, Ordering::Relaxed);
        println!("{name}, cycle {offset}: {called} calls");
        assert_eq!(
            called,
            pairs_above(&changed, &held),
            "{name}, cycle {offset}"
        );
        assert!(
            changed.len() != 1 || called <= LEVELS,
            "{name}, cycle {offset}"
        );
        let sum: i64 = held.iter().flatten().sum();
        let result = run.root().result::<i64>().unwrap();
        assert_eq!(result.value(), Some(&sum), "{name}, cycle {offset}");
        assert_eq!(
            result.modified(),
            !changed.is_empty(),
            "{name}, cycle {offset}"
        );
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
    calls("value function", m::by_value);
    calls("node", m::by_node);
    memory();
}
