//! Times of wiring and walking a graph: a report, not a gate
//! (`docs/design/hgl-rust/DESIGN.md`, 2).
//!
//! ```text
//! cargo bench -p hgl_engine --bench graph -- [--rounds N] [--timers N] [--keys N] [NODES ...]
//! ```
//!
//! For each number of nodes it gives the least time of the rounds, in
//! nanoseconds a node: of each part up to the end of the first cycle, of those
//! together (`first`), and of a later cycle (`warm`). The graph is one source,
//! read by chains of 16 nodes of 16 types, so that neighbours differ.
//!
//! Then the timers: 100,000 nodes, or `--timers N`, that each set their timer
//! again whenever it fires. It gives the nanoseconds for each hint that is
//! pushed and fired, with the evaluation of its node and its part of a cycle,
//! where all are due at one time, ten at a time, and each at its own.
//!
//! Then the graphs of a `map`, with three nodes a member, or the sizes of
//! `--keys N`. It gives the nanoseconds of a cycle in which one key changes, of
//! each key where all change, of one key that leaves while another comes, and of
//! each key in the first cycle: once with the `map`, and once without it, for
//! what the source, the check and a tick take in both.
//!
//! Then a mesh of chains, reporting start per member and a tick of three.
//!
//! Then the members that select from a dictionary around them, `d[k]`, with the
//! nanoseconds of a cycle: with the `map` and without it, and the difference for
//! each member that has something to do. `--keys N` is the most members and keys.
//!
//! Service times include the source and the map. Every member changes
//! its subscription key or reads the same feed on every measured cycle.
//!
//! Then the nodes that wait: the nanoseconds of a cycle in which one member of
//! 100,000, or of `--keys N`, is woken and waits again, and of a call that moves a
//! wake with a tag where so many are pending.
//!
//! Then the nodes that passivated their input: the nanoseconds that a tick of it takes
//! for each, in one graph and in the members of a `map`, 10,000 or `--keys N`.
//!
//! Last what a run is given: the nanoseconds of a `get` and of a `put` of an `i64`, among
//! 10 keys of its store, and of a cycle of one node, with and without a read of the clock.

#![forbid(unsafe_code)]

use std::hint::black_box;
use std::sync::Arc;
use std::time::Instant;

use common::activity::Once;
use common::keyed::{Changes, CheckDict, Load, every_key, mapped, moving, one_key};
use common::members::{Act, dict, value};
use common::selects::{Turn, chosen, churn};
use common::waiting::{Alarmed, MOVES, Wait, Waiter, Waiting, waiting};
use common::{Alone, Every, START, Ticking, Ticks, every};
use hgl_engine::{
    Cx, Driver, FOREVER, Fault, Feed, In, Join, Next, NodeDesc, Out, Piece, Place, Run, Wire,
    Wiring, stored,
};

#[path = "../tests/common/mod.rs"]
#[expect(dead_code, reason = "of the baseline programs this takes the nodes")]
mod common;
#[path = "graph/mesh.rs"]
mod mesh;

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
    let mut run = Alone::start(&plan, START).expect("it starts");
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

/// The nanoseconds a hint of `timers` nodes, of which so many share a time.
fn hints(timers: i64, share: i64) -> f64 {
    let mut wiring = Wiring::new();
    let gap = (timers + share - 1) / share;
    for timer in 0..timers {
        let first = 1 + timer / share;
        let times = i64::MAX;
        let ticks = wiring.node::<Ticking>(Every { first, gap, times }, ());
        wiring.node::<Sink>((), (ticks,));
    }
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts");
    // Once around to grow the queue. Then for some million hints.
    let rounds = (1_000_000 / timers).max(2);
    let mut walk = |until| {
        while let Next::Cycle(now) = run.next(Driver::Simulation)
            && now <= START + until
        {
            run.cycle(now).expect("no node fails");
        }
    };
    walk(gap);
    let begin = Instant::now();
    walk(gap * (1 + rounds));
    let time = begin.elapsed().as_nanos() as f64 / (timers * rounds) as f64;
    run.end().expect("it stops");
    time
}

/// The nanoseconds of the first cycle and of a later one, of a `map` or of what
/// is around it alone.
fn cycles(load: Load, map: bool, cycles: i64) -> [f64; 2] {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Changes>(load, ());
    let tick = wiring.node::<Ticks>(i64::MAX, ());
    let dict = if map {
        mapped(&mut wiring, source)
    } else {
        source
    };
    let sum = wiring.node::<CheckDict>(-1, (dict, tick));
    wiring.result(sum);
    let mut run = Alone::start(&Arc::new(wiring.plan()), START).expect("it starts");
    let mut walk = |from, to| {
        let begin = Instant::now();
        for time in from..to {
            run.wake(source.node());
            run.wake(tick.node());
            run.cycle(START + time).expect("no node fails");
        }
        begin.elapsed().as_nanos() as f64 / (to - from) as f64
    };
    let first = walk(1, 2);
    // The lists grow in the cycles before.
    let warm = 2 + cycles / 4;
    walk(2, warm);
    let later = walk(warm, warm + cycles);
    black_box(run.stop()).expect("it stops");
    [first, later]
}

/// Prints the rows of the `map`. `keys` replaces the sizes, for a short run.
fn maps(keys: Option<i64>, rounds: i64) {
    type Changing = fn(i64, i64) -> Load;
    let row = |name: &str, load: Changing, keys: i64, count, part: usize, share: i64| {
        let least = [false, true].map(|map| {
            let times = (0..rounds).map(|_| cycles(load(i64::MAX, keys), map, count)[part]);
            times.fold(f64::INFINITY, f64::min) / share as f64
        });
        println!("{name}\t{keys}\t{:.1}\t{:.1}", least[0], least[1]);
    };
    println!("\nmap\tkeys\twithout\twith");
    let or = |size: i64| keys.unwrap_or(size);
    for keys in [100, 10_000, 1_000_000] {
        row("one changes", one_key, or(keys), 100_000, 1, 1);
    }
    row("all, a key", every_key, or(100), 10_000, 1, or(100));
    row("one goes, one comes", moving, or(10_000), 100_000, 1, 1);
    row(
        "first cycle, a key",
        one_key,
        or(1_000_000),
        1,
        0,
        or(1_000_000),
    );
}

/// What the members of [`selects`] do, and how many of each there are.
struct Selecting {
    name: &'static str,
    members: i64,
    who: Turn,
    keys: i64,
    d: Turn,
    /// How many members have something to do in a cycle.
    busy: i64,
}

/// The nanoseconds of a cycle after the first ones.
fn selecting(of: &Selecting, map: bool, cycles: i64) -> f64 {
    let mut wiring = Wiring::new();
    let tick = wiring.node::<Ticking>(common::every(1, i64::MAX), ());
    let who = churn(&mut wiring, of.members, of.keys, of.who);
    let d = churn(&mut wiring, of.keys, i64::MAX, of.d);
    // Without the `map` both sources tick all the same.
    let made = if map { chosen(&mut wiring, who, d) } else { d };
    let sum = wiring.node::<CheckDict>(-1, (made, tick));
    wiring.result(sum);
    if !map {
        let kept = wiring.node::<CheckDict>(-1, (who, tick));
        wiring.node::<Sink>((), (kept,));
    }
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts");
    let mut walk = |cycles| {
        let begin = Instant::now();
        for _ in 0..cycles {
            let Next::Cycle(now) = run.next(Driver::Simulation) else {
                unreachable!("the sources go on");
            };
            run.cycle(now).expect("no node fails");
        }
        begin.elapsed().as_nanos() as f64 / cycles as f64
    };
    walk(2 + cycles / 4);
    let time = walk(cycles);
    run.end().expect("it stops");
    time
}

/// Prints the rows of the selections.
fn selects(keys: Option<i64>, rounds: i64) {
    let most = |size: i64| keys.map_or(size, |keys| size.min(keys));
    let (many, some) = (most(100_000), most(10_000));
    let row = |name, (members, who), (keys, d), busy| {
        let of = Selecting {
            name,
            members,
            who,
            keys,
            d,
            busy,
        };
        let cycles = (3_000_000 / of.busy).clamp(200, 30_000);
        let [without, with] = [false, true].map(|map| {
            let times = (0..rounds).map(|_| selecting(&of, map, cycles));
            times.fold(f64::INFINITY, f64::min)
        });
        println!(
            "{}\t{members}\t{keys}\t{without:.0}\t{with:.0}\t{:.1}",
            of.name,
            (with - without) / of.busy as f64
        );
    };
    println!("\nselects\tmembers\tkeys\twithout\twith\ta member");
    let quiet = Turn::Quiet;
    row("one key, 1 reader", (1, quiet), (1, Turn::First), 1);
    let few = (some / 10).max(1);
    let readers = some / few;
    row(
        "one key, 10 readers",
        (some, quiet),
        (few, Turn::Each),
        readers,
    );
    let few = most(100);
    let readers = many / few;
    row(
        "one key, 1000 readers",
        (many, quiet),
        (few, Turn::Each),
        readers,
    );
    row(
        "one key of many, 1 reader",
        (many, quiet),
        (many, Turn::Each),
        1,
    );
    row(
        "another key than the one",
        (1, quiet),
        (many, Turn::Last),
        1,
    );
    row("every key", (some, quiet), (few, Turn::All), some);
    row(
        "one takes another key",
        (many, Turn::Each),
        (many, quiet),
        1,
    );
    row("one goes, one comes", (many, Turn::Moves), (many, quiet), 1);
}

/// The nanoseconds of a cycle in which one of so many members is woken.
fn woken<P>(members: i64, wait: Wait) -> f64
where
    P: Piece<Consts = Waiting, In = (i64,), Out = i64>,
{
    let mut wiring = Wiring::new();
    let acts = (0..members).map(|key| Act::Set(key, key)).collect();
    let d = dict(&mut wiring, vec![(0, acts)]);
    let made = waiting::<P>(&mut wiring, d, Waiting::new(wait, members, 0));
    wiring.result(made);
    // Once around, so that each has its room.
    after(wiring, 1 + members, 200_000)
}

/// The nanoseconds of a call that moves one of so many wakes: those of a cycle with
/// [`MOVES`] of them, less those of a cycle with none.
fn moved(pending: i64) -> f64 {
    let [with, without] = [Wait::Moves, Wait::Untagged].map(|wait| {
        let mut wiring = Wiring::new();
        let first = value(&mut wiring, vec![(0, 0)]);
        let made = wiring.node::<Waiter>(Waiting::new(wait, 1, pending), (first,));
        wiring.result(made);
        after(wiring, 1000, 10_000)
    });
    (with - without) / MOVES as f64
}

/// The nanoseconds of each of `cycles`, after `before` others.
fn after(wiring: Wiring, before: i64, cycles: i64) -> f64 {
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts");
    let mut walk = |cycles| {
        let begin = Instant::now();
        for _ in 0..cycles {
            let Next::Cycle(now) = run.next(Driver::Simulation) else {
                unreachable!("they wait again");
            };
            run.cycle(now).expect("no node fails");
        }
        begin.elapsed().as_nanos() as f64 / cycles as f64
    };
    walk(before);
    let time = walk(cycles);
    run.end().expect("it stops");
    time
}

/// SVC-4, CSVC-6. Report elapsed time only. The tick gate is in services/tests.
fn services(keys: Option<i64>, rounds: i64) {
    let n = keys.unwrap_or(10_000);
    let cycles = (1_000_000 / n.max(1000)).max(1);
    println!("\nservice\tmembers\tns/cycle");
    for name in ["feed", "subscribe"] {
        let times = (0..rounds).map(|_| {
            let mut w = Wiring::new();
            if name == "feed" {
                let who = churn(&mut w, n, n, Turn::Quiet);
                let feed = Feed::post(w.node::<Ticking>(every(1, i64::MAX), ()));
                let result = w.map(Sink::DESC, Join::Inner, (who,), |child, _| {
                    let price = feed.in_member(child).read();
                    child.node::<common::refs::Item>((), (price,))
                });
                w.result(result);
            } else {
                let who = churn(&mut w, n, 2 * n, Turn::All);
                let prices = churn(&mut w, 2 * n, 2 * n, Turn::Quiet);
                let (_, keys) = w.subscription(prices, |w, service| {
                    w.map(Sink::DESC, Join::Inner, (who,), |child, (key,)| {
                        service.in_member(child).call(child, key)
                    })
                });
                w.result(keys);
            }
            after(w, 2, cycles)
        });
        println!("{name}\t{n}\t{:.1}", times.fold(f64::INFINITY, f64::min));
    }
}

/// The nanoseconds of a cycle in which a value ticks that `readers` have passivated.
fn passive(readers: i64) -> f64 {
    let mut wiring = Wiring::new();
    let tick = wiring.node::<Ticking>(every(1, i64::MAX), ());
    wiring.node::<Uses>(Uses::NOTHING, (tick,));
    for _ in 0..readers {
        let made = wiring.node::<Once>((), (tick,));
        wiring.node::<Sink>((), (made,));
    }
    after(wiring, 1000, 20_000)
}

/// The same for the members of a `map`, each with a reader of one value from around.
fn passive_members(members: i64) -> f64 {
    let mut wiring = Wiring::new();
    let who = (0..members).map(|key| Act::Set(key, 1)).collect();
    let who = dict(&mut wiring, vec![(0, who)]);
    let tick = wiring.node::<Ticking>(every(1, i64::MAX), ());
    wiring.node::<Uses>(Uses::NOTHING, (tick,));
    let made = wiring.map(Sink::DESC, Join::Inner, (who,), |inner, _| {
        let tick = inner.outer(tick);
        inner.node::<Once>((), (tick,))
    });
    wiring.result(made);
    after(wiring, 10, (2_000_000 / members.max(1000)).max(1))
}

/// Prints the rows of the nodes that passivated their input.
fn passives(keys: Option<i64>, rounds: i64) {
    let least = |time: &dyn Fn() -> f64| (0..rounds).map(|_| time()).fold(f64::INFINITY, f64::min);
    let nobody = least(&|| passive(0));
    println!("\na passive reader\treaders\tns/tick");
    for readers in [1, 10, 100] {
        let time = least(&|| passive(readers)) - nobody;
        println!("in a graph\t{readers}\t{:.1}", time / readers as f64);
    }
    let members = keys.unwrap_or(10_000);
    let time = least(&|| passive_members(members)) - nobody;
    println!("in members\t{members}\t{:.1}", time / members as f64);
}

/// The keys of the store, and so how often a node uses it in an evaluation.
const NAMES: [&str; 10] = [
    "orders",
    "last price",
    "limits by account",
    "seen",
    "a",
    "b",
    "session",
    "count",
    "previous",
    "the name of a key that is longer than most",
];

stored! {
    /// Uses the store, or does nothing: see its `const`.
    struct Uses {}
}
impl Uses {
    const NOTHING: i64 = 0;
    const GET: i64 = 1;
    const PUT: i64 = 2;
}

stored! {
    /// Reads how long the cycle takes.
    struct Clocked {}
}

/// Writes a sink with one input.
macro_rules! sink {
    ($name:ident, $line:literal, $clocked:literal, |$what:ident, $x:ident, $cx:ident| $body:block) => {
        impl Piece for $name {
            const DESC: &'static NodeDesc = &NodeDesc {
                name: stringify!($name),
                at: Place { file: "bench.hgl", line: $line },
            };
            const SINK: bool = true;
            const CLOCKED: bool = $clocked;
            type Consts = i64;
            type In = (i64,);
            type Out = ();

            fn init(_: &i64) -> Result<Self, Fault> {
                Ok($name {})
            }

            fn run(
                &mut self,
                $what: &i64,
                ($x,): (In<'_, i64>,),
                _: &mut Out<'_, ()>,
                $cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                $body
                Ok(())
            }
        }
    };
}
sink!(Uses, 80, false, |what, x, cx| {
    let (store, at) = (cx.global_state(), Self::DESC.at);
    let x = *x.value().expect("it ticks");
    for key in NAMES {
        match *what {
            Uses::GET => {
                black_box(store.get::<i64>(key, at)?);
            }
            Uses::PUT => store.put(key, x, at)?,
            _ => {}
        }
    }
});
sink!(Clocked, 81, true, |_what, _x, cx| {
    black_box(cx.clock().cycle_time());
});

/// The nanoseconds of a cycle with a source and this sink.
fn cycle_of<P: Piece<Consts = i64, In = (i64,), Out = ()>>(what: i64) -> f64 {
    let mut wiring = Wiring::new();
    for key in NAMES {
        let put = wiring.global_state().put(key, 0_i64, Uses::DESC.at);
        put.expect("no key has a type yet");
    }
    let tick = wiring.node::<Ticking>(every(1, i64::MAX), ());
    wiring.node::<P>(what, (tick,));
    after(wiring, 1000, 20_000)
}

/// Prints the rows of what a run is given.
fn given(rounds: i64) {
    let least = |time: &dyn Fn() -> f64| (0..rounds).map(|_| time()).fold(f64::INFINITY, f64::min);
    let nothing = least(&|| cycle_of::<Uses>(Uses::NOTHING));
    println!("\nthe store\tns/call");
    for (name, what) in [("get", Uses::GET), ("put", Uses::PUT)] {
        let time = least(&|| cycle_of::<Uses>(what)) - nothing;
        println!("{name}\t{:.1}", time / NAMES.len() as f64);
    }
    println!("\nthe clock\tns/cycle");
    println!("not read\t{nothing:.0}");
    println!("read once\t{:.0}", least(&|| cycle_of::<Clocked>(0)));
}

/// Prints the rows of the nodes that wait.
fn waits(keys: Option<i64>, rounds: i64) {
    let least = |time: &dyn Fn() -> f64| (0..rounds).map(|_| time()).fold(f64::INFINITY, f64::min);
    let members = keys.unwrap_or(100_000);
    println!("\none is woken\tmembers\tns/cycle");
    for wait in [Wait::Untagged, Wait::Tag] {
        let time = least(&|| woken::<Waiter>(members, wait));
        println!("scheduler, {wait:?}\t{members}\t{time:.0}");
    }
    let time = least(&|| woken::<Alarmed>(members, Wait::Untagged));
    println!("alarm\t{members}\t{time:.0}");
    println!("\na tag moves\tpending\tns/call");
    for pending in [1, 10, 10_000] {
        println!("scheduler\t{pending}\t{:.1}", least(&|| moved(pending)));
    }
}

fn main() {
    let mut rounds = 7;
    let mut timers = 100_000;
    let mut keys = None;
    let mut sizes = Vec::new();
    // `cargo bench` adds an option of its own, `--bench`.
    let mut words = std::env::args().skip(1).filter(|word| word != "--bench");
    while let Some(word) = words.next() {
        let mut number = || {
            let number = words.next().and_then(|number| number.parse().ok());
            number.expect("the option takes a number")
        };
        if word == "--rounds" {
            rounds = number();
        } else if word == "--timers" {
            timers = number();
        } else if word == "--keys" {
            keys = Some(number());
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
    println!("\n{timers} timers\tns/hint");
    for (name, share) in [("one time", timers), ("ten a time", 10), ("own times", 1)] {
        let times = (0..rounds).map(|_| hints(timers, share));
        println!("{name}\t{:.1}", times.fold(f64::INFINITY, f64::min));
    }
    maps(keys, rounds);
    mesh::report(keys, rounds);
    selects(keys, rounds);
    services(keys, rounds);
    waits(keys, rounds);
    passives(keys, rounds);
    given(rounds);
}
