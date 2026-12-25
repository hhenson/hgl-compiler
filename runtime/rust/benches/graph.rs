//! Times of wiring and walking a graph: a report, not a gate
//! (`docs/design/hgl-rust/DESIGN.md`, 2).
//!
//! ```text
//! cargo bench -p hgl_engine --bench graph -- [--rounds N] [NODES ...]
//! ```
//!
//! For each number of nodes it gives the least time of the rounds, in
//! nanoseconds a node: of each part up to the end of the first cycle, of those
//! together (`first`), and of a later cycle (`warm`). The graph is one source,
//! read by chains of 16 nodes of 16 types, so that neighbours differ.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use common::{START, Ticks};
use hgl_engine::{Cx, Fault, In, Instance, NodeDesc, Out, Piece, Place, Wire, Wiring, stored};

#[path = "../tests/common/mod.rs"]
#[expect(dead_code, reason = "of the baseline programs this takes the nodes")]
mod common;

/// Writes the types of step, and `chain`, which wires one of each in a row.
macro_rules! steps {
    ($($name:ident $line:literal),*) => {
        $(
            stored! {
                /// A step like the others, in a type of its own.
                struct $name {}
            }
            impl Piece for $name {
                const DESC: &'static NodeDesc = &NodeDesc {
                    name: stringify!($name),
                    at: Place { file: "bench.hgl", line: $line },
                };
                type Consts = i64;
                type In = (i64,);
                type Out = i64;

                fn init(_: &i64) -> Result<Self, Fault> {
                    Ok($name {})
                }

                fn run(
                    &mut self,
                    by: &i64,
                    (value,): (In<'_, i64>,),
                    out: &mut Out<'_, i64>,
                    _: &mut Cx<'_>,
                ) -> Result<(), Fault> {
                    let Some(&value) = value.value() else { return Ok(()) };
                    out.write(common::step(value, *by + $line)?);
                    Ok(())
                }
            }
        )*

        fn chain(wiring: &mut Wiring, value: Wire<i64>, by: i64) -> Wire<i64> {
            $(let value = wiring.node::<$name>(by, (value,));)*
            value
        }
    };
}
steps!(
    S1 1, S2 2, S3 3, S4 4, S5 5, S6 6, S7 7, S8 8, S9 9, S10 10, S11 11, S12 12, S13 13, S14 14,
    S15 15, S16 16
);

stored! {
    /// Keeps a chain in the graph.
    struct Sink {}
}
impl Piece for Sink {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "sink",
        at: Place {
            file: "bench.hgl",
            line: 17,
        },
    };
    // It is not woken, so it is no part of what a cycle costs.
    const PASSIVE: u64 = 1;
    const SINK: bool = true;
    type Consts = ();
    type In = (i64,);
    type Out = ();

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Sink {})
    }

    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Ok(())
    }
}

/// The parts of a round, in the order in which they run.
const PARTS: [&str; 6] = ["wire", "plan", "start", "cycle", "first", "warm"];

/// The nanoseconds a node of one round, for each of [`PARTS`]. `first` is the
/// sum of those before it.
fn round(chains: i64) -> [f64; PARTS.len()] {
    let nodes = (chains * 16) as f64;
    let mut begin = Instant::now();
    let mut lap = || {
        let end = Instant::now();
        let time = end - std::mem::replace(&mut begin, end);
        time.as_nanos() as f64 / nodes
    };
    let mut wiring = Wiring::new();
    let tick = wiring.node::<Ticks>(i64::MAX, ());
    for by in 0..chains {
        let last = chain(&mut wiring, tick, by);
        wiring.node::<Sink>((), (last,));
    }
    let wire = lap();
    let plan = Arc::new(wiring.plan());
    let planned = lap();
    let mut run = Instance::start(&plan, START).expect("it starts");
    let start = lap();
    let mut walk = |time| {
        run.wake(tick.node());
        run.cycle(START + time).expect("no node fails");
    };
    walk(1);
    let cycle = lap();
    // Enough cycles for some 10 million evaluations.
    let cycles = (10_000_000 / (chains * 16)).max(2);
    (2..2 + cycles).for_each(walk);
    let warm = lap() / cycles as f64;
    black_box(run.stop()).expect("it stops");
    let first = wire + planned + start + cycle;
    [wire, planned, start, cycle, first, warm]
}

fn main() {
    let mut rounds = 7;
    let mut sizes = Vec::new();
    // `cargo bench` adds an option of its own, `--bench`.
    let mut words = std::env::args().skip(1).filter(|word| word != "--bench");
    while let Some(word) = words.next() {
        if word == "--rounds" {
            let count = words.next().expect("--rounds takes a number");
            rounds = count.parse().expect("--rounds takes a number");
        } else {
            sizes.push(word.parse().expect("a number of nodes"));
        }
    }
    if sizes.is_empty() {
        sizes = vec![1024, 1_000_000, 10_000_000];
    }
    println!("nodes\t{}", PARTS.join("\t"));
    for nodes in sizes {
        let chains = (nodes / 16_i64).max(1);
        let mut least = [f64::INFINITY; PARTS.len()];
        for _ in 0..rounds {
            for (least, time) in least.iter_mut().zip(round(chains)) {
                *least = least.min(time);
            }
        }
        let least = least.map(|time| format!("{time:.1}"));
        println!("{}\t{}", chains * 16, least.join("\t"));
    }
}
