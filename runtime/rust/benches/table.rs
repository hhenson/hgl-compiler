//! Allocation gates and times for a single change per evaluation, without
//! the graph loop. Run with cargo bench -p hgl_engine --bench table.
//! Add -- --large to exercise the old 24-bit slot boundary.
//! Add --features table-reads to count accesses separately from timings.
//! See table/README.md for before and after measurements.
//! Table counts entry writes but keeps no payload. Both dictionaries and
//! HashMap store i64 values. Report times, never gate on the wall clock.

use std::collections::HashMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use hgl_engine::Dict as StandIn;
use hgl_engine::memory::Stamped;
use hgl_engine::table::dict::Dict;
use hgl_engine::table::{Table, dict_step};

/// Count allocations without adding a dependency to the engine.
#[path = "../alloc_count/src/lib.rs"]
mod counting;
#[path = "table/updates.rs"]
mod updates;

fn no_allocations<T>(run: impl FnOnce() -> T) -> T {
    let (value, asked) = counting::allocations(run);
    assert_eq!(asked, 0);
    value
}

fn step(table: &mut Table<i64>, now: i64, old: Option<i64>, key: i64) {
    table.begin(now);
    if let Some(old) = old {
        table.leave(table.find(&old).unwrap());
    }
    let at = table.enter(key).unwrap();
    table.written(at).unwrap();
    black_box(table.finish());
}

fn write(dict: &mut Dict<i64, i64>, now: i64, old: Option<i64>, key: i64) {
    dict.evaluate(now, |out| {
        if let Some(old) = old {
            out.remove(&old);
        }
        out.set(key, now).unwrap();
    });
}

fn allocations(size: i64) {
    let mut table = no_allocations(Table::<i64>::default);
    let mut dict = no_allocations(Dict::default);
    for k in 0..size {
        step(&mut table, k + 1, None, k);
        write(&mut dict, k + 1, None, k);
    }
    no_allocations(|| {
        dict.evaluate(size + 1, |_| {});
        assert!(dict.delta(size + 1).is_none());
        step(&mut table, size + 1, None, 0);
        write(&mut dict, size + 2, None, 0);
        assert_eq!(dict.delta(size + 2).unwrap().count(), 1);
    });
    // First churn reserves the slot alongside the one still in the delta.
    step(&mut table, size + 2, Some(0), size);
    write(&mut dict, size + 3, Some(0), size);
    no_allocations(|| {
        for k in 1..=2048 {
            step(&mut table, size + 2 + k, Some(k), size + k);
            write(&mut dict, size + 3 + k, Some(k), size + k);
        }
    });
}

fn measure(size: i64, mut change: impl FnMut(i64, Option<i64>, i64)) -> (u128, u128) {
    for k in 0..size {
        change(k + 1, None, k);
    }
    const ROUNDS: i64 = 100_000;
    let start = Instant::now();
    for k in 0..ROUNDS {
        change(size + k + 1, None, (k * 7919) % size);
    }
    let update = start.elapsed().as_nanos() / ROUNDS as u128;
    let start = Instant::now();
    for k in 0..ROUNDS {
        change(size + ROUNDS + k + 1, Some(k), size + k);
    }
    (update, start.elapsed().as_nanos() / ROUNDS as u128)
}

fn times(size: i64) {
    let mut table = Table::default();
    let t = measure(size, |now, old, key| step(&mut table, now, old, key));
    black_box(table);
    let mut old_dict = Stamped::never(StandIn::default());
    let old = measure(size, |now, old, key| {
        dict_step(&mut old_dict, now, old, key)
    });
    black_box(old_dict);
    let mut dict = Dict::default();
    let d = measure(size, |now, old, key| write(&mut dict, now, old, key));
    black_box(dict);
    let mut map = HashMap::new();
    let m = measure(size, |now, old, key| {
        if let Some(old) = old {
            map.remove(&old);
        }
        map.insert(key, now);
    });
    black_box(map);
    println!("{size:>8}  {t:?}  {old:?}  {d:?}  {m:?}");
}

fn worst_insert(name: &str, mut insert: impl FnMut(i64)) {
    let mut worst = (Duration::ZERO, 0);
    let mut growth = worst;
    for k in 0..1_000_000 {
        let start = Instant::now();
        insert(k);
        let sample = (start.elapsed(), k + 1);
        worst = worst.max(sample);
        if (k as u64).is_power_of_two() {
            growth = growth.max(sample);
        }
    }
    println!(
        "Worst {name} insert over one million: {:?} at {}",
        worst.0, worst.1
    );
    println!("Worst block growth: {:?} at {}", growth.0, growth.1);
}

/// Exercise actual index links past 24 bits, including removal and reuse.
fn large() {
    const LAST: i64 = 1 << 24;
    let mut table = Table::default();
    for k in 0..=LAST {
        step(&mut table, k + 1, None, k);
    }
    for key in [0, LAST - 1, LAST] {
        assert_eq!(table.find(&key), Some(key as u32));
    }
    step(&mut table, LAST + 2, Some(LAST), -1);
    step(&mut table, LAST + 3, None, -2);
    assert_eq!(table.find(&LAST), None);
    assert_eq!(table.find(&-2), Some(LAST as u32));
    println!("16,777,217 members and reuse of slot 16,777,216 passed.");
}

fn main() {
    for size in [1, 16, 17, 64, 1000, 10_000] {
        allocations(size);
    }
    println!("Empty, quiet tick, update and steady churn allocated nothing.");
    let (cell, slot) = Dict::<i64, f64>::slot_bytes();
    let tag = size_of::<Option<f64>>() - size_of::<f64>();
    println!(
        "Dict<i64, f64> cell {cell} B, slot {slot} B before indexing \
         (memory-types §3 estimated 32 B, Option tag and padding add {tag} B)."
    );
    if std::env::args().any(|arg| arg == "--bench") {
        updates::report();
        if !cfg!(feature = "table-reads") {
            println!("members   Table / stand-in / Dict / HashMap, ns (update, change keys)");
            for size in [16, 1000, 100_000, 1_000_000] {
                times(size);
            }
            let mut table = Table::default();
            worst_insert("Table", |k| step(&mut table, k + 1, None, k));
            black_box(table);
            let mut dict = Dict::default();
            worst_insert("Dict", |k| write(&mut dict, k + 1, None, k));
            black_box(dict);
        }
    }
    if std::env::args().any(|arg| arg == "--large") {
        large();
    }
}
