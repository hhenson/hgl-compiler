//! A `main` in place of the one that hgl writes, over two generated sources: how often
//! their cycles allocate, for the test `a_value_of_a_source_allocates_nothing`.

mod alloc_count;

use std::sync::Arc;

use alloc_count::allocations;
use hgl_engine::{Driver, FOREVER, Next, Run, Wire, Wiring};
use hgl_test_host::START;

const VALUES: i64 = 1000;

/// Runs `source`, whose value at each `tick` after the first cycle is `expected`, and
/// gives how often the cycles after the first `warm` ones allocate.
fn cycles(source: fn(&mut Wiring, i64) -> Wire<i64>, warm: i64, expected: fn(i64) -> i64) -> u64 {
    let mut wiring = Wiring::new();
    let values = source(&mut wiring, VALUES);
    wiring.result(values);
    let plan = Arc::new(wiring.plan());
    println!("{} bytes of the frame", plan.frame_bytes());
    let mut run = Run::start(&plan, START, FOREVER).expect("it starts");
    let mut cycle = |tick: i64| {
        let now = START + tick;
        assert!(matches!(run.next(Driver::Simulation), Next::Cycle(next) if next == now));
        run.cycle(now).expect("the source does not fail");
        let value = run.root().result::<i64>().expect("it has a result").value();
        assert!(value.copied() == (tick > 0).then(|| expected(tick)));
    };
    (0..warm).for_each(&mut cycle);
    let ((), asked) = allocations(|| (warm..=VALUES).for_each(&mut cycle));
    assert!(matches!(run.next(Driver::Simulation), Next::End));
    run.end().expect("it stops");
    asked
}

fn main() {
    assert_eq!(cycles(bench_common::ticks, 0, |tick| tick), 0);
    // The first evaluation makes the list. No pass through it, or through a row of it,
    // copies one.
    for source in [
        bench_common::cycled,
        bench_common::rows,
        bench_common::cells,
    ] {
        assert_eq!(cycles(source, 1, |tick| 2 - tick % 2), 0);
    }
}
