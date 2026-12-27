//! A native test host over the same generated module as the HGL record.
//! The quiet piece has a counter at the entrance to Piece::run. For timing,
//! both versions of gated use the same replay inputs and engine.

mod alloc_count;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Instant;

use alloc_count::allocations;
use bench_nodes::{EVALUATIONS, gated, inverted, pick, quiet, widen};
use hgl_engine::{
    Cx, Driver, FOREVER, Fault, In, Next, NodeDesc, Out, Piece, Place, Run, Wire, Wiring, stored,
};
use hgl_test_host::START;

/// TIME-3. A passive publication and a cycle with no publication leave the
/// hook untouched. Check allocations in each kind of cycle independently.
fn activity() {
    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, 1), (1, 2)]);
    let flag = wiring.replay(vec![(0, true), (3, false)]);
    let result = quiet(&mut wiring, x, flag);
    wiring.result(result);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    for (offset, evaluations, published) in
        [(0, 1, true), (1, 1, false), (2, 1, false), (3, 2, false)]
    {
        let (result, count) = allocations(|| run.cycle(START + offset));
        result.unwrap();
        assert_eq!(count, 0, "cycle {offset}");
        assert_eq!(
            EVALUATIONS.load(Ordering::Relaxed),
            evaluations,
            "cycle {offset}"
        );
        assert_eq!(run.root().result::<i64>().unwrap().modified(), published);
    }
    run.end().unwrap();
}

/// FN-3. The same declaration shares equal endpoints and all settings.
/// Reordering endpoints and changing either setting make a distinct node.
fn bindings() {
    let mut wiring = Wiring::new();
    let x = wiring.replay(vec![(0, true)]);
    let y = wiring.replay(vec![(0, true)]);
    let first = inverted(&mut wiring, x, y, true, false).node();
    assert!(first == inverted(&mut wiring, x, y, true, false).node());
    assert!(first != inverted(&mut wiring, x, y, true, true).node());
    assert!(first != inverted(&mut wiring, x, y, false, false).node());
    assert!(first != inverted(&mut wiring, y, x, true, false).node());
}

/// TIME-4, NUM-1. Read the selected real and a widened integer directly
/// from the engine. The HGL test host currently records i64 and bool.
fn reals() {
    let mut wiring = Wiring::new();
    let flag = wiring.replay(vec![(0, true), (2, false)]);
    let a = wiring.replay(vec![(0, 1.25), (1, 3.75)]);
    let b = wiring.replay(vec![(1, -2.5)]);
    let result = pick(&mut wiring, flag, a, b);
    wiring.result(result);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    for expected in [None, None, Some(-2.5)] {
        let Next::Cycle(now) = run.next(Driver::Simulation) else {
            panic!("expected a cycle")
        };
        run.cycle(now).unwrap();
        assert_eq!(
            run.root().result::<f64>().unwrap().value().copied(),
            expected
        );
    }
    run.end().unwrap();

    let mut wiring = Wiring::new();
    let input = wiring.replay(vec![(0, true)]);
    let result = widen(&mut wiring, input);
    wiring.result(result);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    run.cycle(START).unwrap();
    assert_eq!(
        run.root().result::<f64>().unwrap().value(),
        Some(&9_007_199_254_740_992.0)
    );
    run.end().unwrap();
}

stored! { struct HandGated {} }

impl Piece for HandGated {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "gated",
        at: Place {
            file: "nodes.hgl",
            line: 4,
        },
    };
    type Consts = ();
    type In = (i64, i64, bool);
    type Out = i64;
    const PASSIVE: u64 = 0b100;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Self {})
    }

    fn run(
        &mut self,
        _: &(),
        (x, y, flag): (In<'_, i64>, In<'_, i64>, In<'_, bool>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if x.modified() && flag.value() == Some(&true) {
            out.write(*x.value().unwrap());
        } else if y.modified() {
            out.write(*y.value().unwrap());
        }
        Ok(())
    }
}

type Graph = fn(&mut Wiring, Wire<i64>, Wire<i64>, Wire<bool>) -> Wire<i64>;

/// Warm the first cycles before timing the rest. The measurement covers
/// replay and the driver alongside evaluation of either piece.
fn timing(graph: Graph) -> f64 {
    const WARMUP: i64 = 1_000;
    const CYCLES: i64 = 100_000;
    let mut wiring = Wiring::new();
    let x = wiring.replay((0..CYCLES).map(|n| (n, n)).collect());
    let y = wiring.replay((0..CYCLES).map(|n| (n, -n)).collect());
    let flag = wiring.replay(vec![(0, true), (CYCLES / 2, false)]);
    let result = graph(&mut wiring, x, y, flag);
    wiring.result(result);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).unwrap();
    let mut cycle = || {
        let Next::Cycle(now) = run.next(Driver::Simulation) else {
            panic!("expected a cycle")
        };
        run.cycle(now).unwrap();
    };
    for _ in 0..WARMUP {
        cycle();
    }
    let start = Instant::now();
    for _ in WARMUP..CYCLES {
        cycle();
    }
    let nanos = start.elapsed().as_nanos() as f64 / (CYCLES - WARMUP) as f64;
    assert_eq!(
        run.root().result::<i64>().unwrap().value(),
        Some(&-(CYCLES - 1))
    );
    run.end().unwrap();
    nanos
}

fn main() {
    activity();
    bindings();
    reals();
    println!("allocations in each measured cycle: 0");
    let mut emitted = Vec::new();
    let mut hand = Vec::new();
    let manual: Graph = |wiring, x, y, flag| wiring.node::<HandGated>((), (x, y, flag));
    for round in 0..5 {
        if round % 2 == 0 {
            emitted.push(timing(gated));
            hand.push(timing(manual));
        } else {
            hand.push(timing(manual));
            emitted.push(timing(gated));
        }
    }
    emitted.sort_by(f64::total_cmp);
    hand.sort_by(f64::total_cmp);
    println!(
        "gated warm cycles, median of five: {:.1} ns generated, {:.1} ns by hand",
        emitted[2], hand[2]
    );
}
