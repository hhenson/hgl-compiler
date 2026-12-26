//! Allocation gates and times for a single change per evaluation, without
//! the graph loop. Run with cargo bench -p hgl_engine --bench table.
//! Add -- --large to exercise the old 24-bit slot boundary.
//! Table counts entry writes but keeps no payload. Dict and HashMap store
//! an i64 value. Report elapsed times, never gate on the wall clock.

use std::collections::HashMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use hgl_engine::Dict;
use hgl_engine::memory::Stamped;
use hgl_engine::table::{Table, dict_step};

/// This separate executable counts calls to the system allocator, as
/// tests/counts.rs does. The engine's table itself forbids unsafe code.
mod counting {
    #![allow(unsafe_code)]

    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static MADE: Cell<u64> = const { Cell::new(0) };
    }

    struct Counting;

    // SAFETY: pass every allocation and deallocation unchanged to System.
    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            MADE.set(MADE.get() + 1);
            // SAFETY: the caller supplied the layout.
            unsafe { System.alloc(layout) }
        }

        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            // SAFETY: the block and its layout came from System.
            unsafe { System.dealloc(ptr, layout) }
        }

        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            MADE.set(MADE.get() + 1);
            // SAFETY: the caller's block, layout and requested size.
            unsafe { System.realloc(ptr, layout, size) }
        }
    }

    #[global_allocator]
    static ALLOCATOR: Counting = Counting;

    pub(super) fn no_allocations<T>(run: impl FnOnce() -> T) -> T {
        let before = MADE.get();
        let value = run();
        assert_eq!(MADE.get(), before);
        value
    }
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

fn allocations(size: i64) {
    use counting::no_allocations;
    let mut table = no_allocations(Table::<i64>::default);
    for k in 0..size {
        step(&mut table, k + 1, None, k);
    }
    no_allocations(|| step(&mut table, size + 1, None, 0));
    // First churn reserves the slot alongside the one still in the delta.
    step(&mut table, size + 2, Some(0), size);
    no_allocations(|| {
        for k in 1..=2048 {
            step(&mut table, size + 2 + k, Some(k), size + k);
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
    let mut dict = Stamped::never(Dict::default());
    let d = measure(size, |now, old, key| dict_step(&mut dict, now, old, key));
    black_box(dict);
    let mut map = HashMap::new();
    let m = measure(size, |now, old, key| {
        if let Some(old) = old {
            map.remove(&old);
        }
        map.insert(key, now);
    });
    black_box(map);
    println!("{size:>8}  {t:?}  {d:?}  {m:?}");
}

fn worst_insert() {
    let mut table = Table::default();
    let mut worst = (Duration::ZERO, 0);
    let mut growth = worst;
    for k in 0..1_000_000 {
        let start = Instant::now();
        step(&mut table, k + 1, None, k);
        let sample = (start.elapsed(), k + 1);
        worst = worst.max(sample);
        if (k as u64).is_power_of_two() {
            growth = growth.max(sample);
        }
    }
    black_box(table);
    println!(
        "Worst Table insert over one million: {:?} at {}",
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
    println!("Empty, update and steady churn allocated nothing.");
    if std::env::args().any(|arg| arg == "--bench") {
        println!("members   Table / Dict / HashMap, ns (update, change keys)");
        for size in [16, 1000, 100_000, 1_000_000] {
            times(size);
        }
        worst_insert();
    }
    if std::env::args().any(|arg| arg == "--large") {
        large();
    }
}
