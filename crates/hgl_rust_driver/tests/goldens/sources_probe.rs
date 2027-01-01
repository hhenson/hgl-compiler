//! A `main` in place of the one that hgl writes, over the generated source `ticks`: how
//! often its cycles allocate, for the test `a_value_of_a_source_allocates_nothing`.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::Arc;

use hgl_engine::{Driver, FOREVER, Next, Run, Wiring};
use hgl_test_host::START;

thread_local! {
    /// How often this thread allocated.
    static ALLOCATIONS: Cell<u64> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: each call goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.set(ALLOCATIONS.get() + 1);
        // SAFETY: the caller's promise.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        // SAFETY: the caller's promise.
        unsafe { System.dealloc(block, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

fn main() {
    const VALUES: i64 = 1000;
    let mut wiring = Wiring::new();
    let ticks = bench_common::ticks(&mut wiring, VALUES);
    wiring.result(ticks);
    let plan = Arc::new(wiring.plan());
    println!("{} bytes of the frame", plan.frame_bytes());
    let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
    let before = ALLOCATIONS.get();
    for tick in 0..=VALUES {
        // The first evaluation begins the body, and each later one has a value.
        assert!(matches!(run.next(Driver::Simulation), Next::Cycle(now) if now == START + tick));
        run.cycle(START + tick).expect("the source does not fail");
        let value = run.root().result::<i64>().expect("it has a result").value();
        assert!(value.copied() == (tick > 0).then_some(tick));
    }
    assert!(matches!(run.next(Driver::Simulation), Next::End));
    assert_eq!(ALLOCATIONS.get() - before, 0, "allocations in the cycles");
    run.end().expect("it stops");
}
