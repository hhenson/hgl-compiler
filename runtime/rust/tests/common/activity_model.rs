//! Random runs of nodes that switch their inputs on and off, against a model (TIME-3,
//! TIME-9, TIME-11, END-4): in a graph, in a member of a `map`, and in a member of a
//! member. Each reads a value behind a reference, one without, and the reference itself,
//! which moves, is taken away and comes back.
//!
//! What a node switches depends on which node it is, on the time, and on what is active.
//! It is the same for the node and for the model. What is compared is each evaluation
//! with what woke it, what it finds and what is active before and after, and the list of
//! the cycles. A body that runs for a passive input alone is a line that the model has
//! not.

use std::collections::{BTreeMap, BTreeSet};

use hgl_engine::{
    Activity, Alarm, Cx, Dict, Fault, In, Join, Named, NodeDesc, Out, Piece, Ref, Scheduler, Time,
    Timer, Wire, Wiring, stored,
};

use super::START;
use super::activity::desc;
use super::members::{INNER, OUTER, Random, Row, dict, digits, drive, maybe, said, say};
use super::refs_model::{
    At, BID, Endpoint, KEY, KEYS, Last, Plus, Reference, World, line, renumber,
};
use super::waits::Ask::{self, After};
use super::waits_model::{
    Asked, Asking, FURTHEST, Pending, alarm_finds, ask_alarm, ask_scheduler, asked, asks, chance,
    found, scheduler_finds, seen_at,
};

// --- What a node switches ---

/// The inputs that a node switches: the value behind the reference, the bid, and the
/// reference. The first input is where the node is.
const SWITCHED: u32 = 0b1110;

/// What a node does in an evaluation.
struct Does {
    /// Which inputs it switches, in this order, and whether on or off.
    switches: Vec<(u32, bool)>,
    asks: Vec<Ask>,
}

/// What a node does with these inputs active. One that would hear of nothing any more
/// asks for a wake, or switches one on if it has no timer.
fn does(asked: &Asked, at: i64, now: Time, active: u32, timed: bool) -> Does {
    let mut random = chance(asked, at, now - START, 2);
    let mut left = active;
    let count = random.below(4);
    let mut switches: Vec<_> = (0..count)
        .map(|_| (1 + random.below(3) as u32, random.below(5) < 2))
        .collect();
    for &(input, on) in &switches {
        left = if on {
            left | 1 << input
        } else {
            left & !(1 << input)
        };
    }
    let mut asks = if timed {
        asks(asked, at, now, false)
    } else {
        Vec::new()
    };
    if left & SWITCHED == 0 && timed && now - START < asked.until {
        asks.push(After(1 + random.below(FURTHEST), None));
    } else if left & SWITCHED == 0 && !timed {
        switches.push((1 + random.below(3) as u32, true));
    }
    Does { switches, asks }
}

/// What it asks for in its `start`. One that is passive by declaration asks for a wake.
fn starts(asked: &Asked, now: Time, passive: u64, timed: bool) -> Vec<Ask> {
    let mut all = if timed {
        asks(asked, 0, now, true)
    } else {
        Vec::new()
    };
    if timed && !passive as u32 & SWITCHED == 0 {
        all.push(After(
            chance(asked, 0, now - START, 3).below(FURTHEST),
            None,
        ));
    }
    all
}

// --- The nodes ---

/// Writes a node that switches its inputs. `$timer` is its timer, or `()`.
macro_rules! switcher {
    (
        $(#[$doc:meta])*
        $name:ident, $passive:literal, $timer:ty = $new:expr,
        $asks:path, $finds:path, $timed:literal, { $($timer_fn:tt)* }
    ) => {
        stored! { $(#[$doc])* pub struct $name { activity: Activity, timer: $timer } }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &desc(stringify!($name), 50);
            const PASSIVE: u64 = $passive;
            const SWITCHED: u64 = SWITCHED as u64;
            const SINK: bool = true;
            const STARTS: bool = true;
            const STOPS: bool = true;
            const DROPS: bool = true;
            type Consts = Asked;
            type In = (i64, i64, i64, Named<i64>);
            type Out = ();

            fn init(_: &Asked) -> Result<Self, Fault> {
                let activity = Activity::new();
                Ok($name { activity, timer: $new })
            }

            fn activity(&mut self) -> Option<&mut Activity> {
                Some(&mut self.activity)
            }

            $($timer_fn)*

            fn start(&mut self, asked: &Asked, cx: &mut Cx<'_>) -> Result<(), Fault> {
                for ask in starts(asked, cx.now(), $passive, $timed) {
                    $asks(ask, &mut self.timer, cx)?;
                }
                Ok(())
            }

            fn run(
                &mut self,
                asked: &Asked,
                (at, value, bid, named): <Self::In as hgl_engine::Inputs>::Views<'_>,
                _: &mut Out<'_, ()>,
                cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                let at = *at.value().expect("a graph knows where it is");
                let before = (active(&self.activity), $finds(&self.timer));
                let does = does(asked, at, cx.now(), before.0, $timed);
                for (input, on) in does.switches {
                    if on {
                        self.activity.activate(input);
                    } else {
                        self.activity.passivate(input);
                    }
                }
                for ask in does.asks {
                    $asks(ask, &mut self.timer, cx)?;
                }
                let what = text(
                    [&seen_at(value), &seen_at(bid), named_text(named.valid(), named.modified())],
                    self.activity.input_woke(),
                    before,
                    (active(&self.activity), $finds(&self.timer)),
                );
                say(line(cx.now() - START, at, asked.letter as u8 as char, &what));
                Ok(())
            }

            fn stop(
                &mut self,
                asked: &Asked,
                (at, ..): <Self::In as hgl_engine::Inputs>::Views<'_>,
                _: In<'_, ()>,
                cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                let at = *at.value().expect("a graph knows where it is");
                let what = format!("stops with {:b}", active(&self.activity));
                say(line(cx.now() - START, at, asked.letter as u8 as char, &what));
                Ok(())
            }
        }
    };
}

/// Writes one with a scheduler, one with an alarm, and one with neither.
macro_rules! switchers {
    ($passive:literal: $scheduler:ident, $alarm:ident, $neither:ident) => {
        switcher!(
            /// With a scheduler.
            $scheduler,
            $passive,
            Scheduler = Scheduler::new(),
            ask_scheduler,
            scheduler_finds,
            true,
            {
                fn timer(&mut self) -> Option<Timer<'_>> {
                    Some(Timer::Scheduler(&mut self.timer))
                }
            }
        );
        switcher!(
            /// With an alarm.
            $alarm,
            $passive,
            Alarm = Alarm::new(),
            ask_alarm,
            alarm_finds,
            true,
            {
                fn timer(&mut self) -> Option<Timer<'_>> {
                    Some(Timer::Alarm(&mut self.timer))
                }
            }
        );
        switcher!(
            /// With neither.
            $neither,
            $passive,
            () = (),
            ask_nothing,
            nothing_found,
            false,
            {}
        );
    };
}
switchers!(0b0001: Active, ActiveAlarm, ActiveAlone);
switchers!(0b1011: BidOnly, BidOnlyAlarm, BidOnlyAlone);
switcher!(
    /// With a scheduler, and all of its inputs passive by declaration.
    Passive,
    0b1111,
    Scheduler = Scheduler::new(),
    ask_scheduler,
    scheduler_finds,
    true,
    {
        fn timer(&mut self) -> Option<Timer<'_>> {
            Some(Timer::Scheduler(&mut self.timer))
        }
    }
);
switcher!(
    /// The same with an alarm.
    PassiveAlarm,
    0b1111,
    Alarm = Alarm::new(),
    ask_alarm,
    alarm_finds,
    true,
    {
        fn timer(&mut self) -> Option<Timer<'_>> {
            Some(Timer::Alarm(&mut self.timer))
        }
    }
);

fn ask_nothing(_: Ask, (): &mut (), _: &Cx<'_>) -> Result<(), Fault> {
    unreachable!("it has no timer")
}

fn nothing_found((): &()) -> String {
    "no timer".to_owned()
}

/// A bit for each of its inputs that is active.
fn active(activity: &Activity) -> u32 {
    let active = (0..4).filter(|input| activity.is_active(*input));
    active.fold(0, |all, input| all | 1 << input)
}

/// What an evaluation tells.
fn text(seen: [&str; 3], woke: bool, before: (u32, String), after: (u32, String)) -> String {
    let [value, bid, named] = seen;
    let states = [before, after].map(|(active, timer)| format!("{active:04b} {timer}"));
    let [before, after] = states;
    format!("{value}, {bid}, {named}; input {woke}; {before}; {after}")
}

fn named_text(valid: bool, modified: bool) -> &'static str {
    match (valid, modified) {
        (_, true) => "named anew",
        (true, false) => "named",
        (false, false) => "names nothing",
    }
}

/// Which timer a node has.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Scheduler,
    Alarm,
    Neither,
}

/// The nodes of a graph: the timer of each, and what is passive by declaration.
const LETTERS: [(char, Kind, u64); 8] = [
    ('a', Kind::Scheduler, 0b0001),
    ('b', Kind::Alarm, 0b0001),
    ('c', Kind::Neither, 0b0001),
    ('d', Kind::Scheduler, 0b1011),
    ('e', Kind::Alarm, 0b1011),
    ('f', Kind::Neither, 0b1011),
    ('g', Kind::Scheduler, 0b1111),
    ('h', Kind::Alarm, 0b1111),
];

// --- The model ---

/// How much a run had, so that a test can tell that it had enough.
#[derive(Debug, Default)]
pub struct Seen {
    /// Bodies that ran.
    pub evaluations: usize,
    /// Times that only a passive input of a node had news.
    pub filtered: usize,
    /// Evaluations of a timer in which a passive input ticked or lost its value.
    pub beside: usize,
    /// Evaluations that nothing but a loss made.
    pub lost: usize,
    /// Members that started where one with the same key had been.
    pub again: usize,
}

struct Node {
    active: u32,
    pending: Pending,
}

/// A graph with a node for each of [`LETTERS`].
struct Graph {
    at: i64,
    reference: Reference,
    bid: Option<i64>,
    first: bool,
    nodes: [Node; LETTERS.len()],
}

/// What a graph names in a cycle: see [`Route`].
fn route(number: Option<i64>) -> Option<Endpoint> {
    match number {
        None | Some(0) => None,
        Some(BY_BID) => Some(Endpoint::Value(BID)),
        Some(key) => Some(Endpoint::Key(key)),
    }
}

/// The number that is no key of `d`, and stands for the bid.
const BY_BID: i64 = KEYS as i64 + 1;

/// A run of the model.
struct Run {
    seed: u64,
    until: Time,
    lines: Vec<String>,
    had: Seen,
}

/// What an input has in a cycle, as [`seen_at`] tells it, and whether that is news.
fn input(value: Option<i64>, ticked: bool, had: bool) -> (String, bool, bool) {
    match value {
        Some(value) if ticked => (value.to_string(), true, false),
        Some(value) => (format!("still {value}"), false, false),
        None if had => ("lost".to_owned(), true, true),
        None => ("nothing".to_owned(), false, false),
    }
}

impl Run {
    fn ask(kind: Kind, pending: &mut Pending, ask: Ask, now: Time, starts: bool) {
        let clock = None;
        let asking = Asking { now, starts, clock };
        match kind {
            Kind::Scheduler => pending.ask(ask, asking),
            Kind::Alarm => pending.ask_alarm(ask, asking),
            Kind::Neither => unreachable!("it asks for nothing"),
        };
    }

    fn start(&self, at: i64, now: Time) -> Graph {
        let nodes = LETTERS.map(|(letter, kind, passive)| {
            let mut pending = Pending::default();
            let asked = asked(self.seed, letter, self.until);
            for ask in starts(&asked, START + now, passive, kind != Kind::Neither) {
                Self::ask(kind, &mut pending, ask, now, true);
            }
            let active = !passive as u32 & 0b1111;
            Node { active, pending }
        });
        Graph {
            at,
            reference: Reference::default(),
            bid: None,
            first: true,
            nodes,
        }
    }

    /// One cycle of a graph whose number is `number`.
    fn cycle(&mut self, graph: &mut Graph, now: Time, world: &World, number: Option<i64>) {
        let had = graph.reference.shown.is_some();
        let mut lost_name = false;
        let mut ticked = false;
        match route(number) {
            Some(names) => graph.reference.cycle(world, Some(names), |what| {
                ticked |= !what.starts_with("ref") && what != "lost";
            }),
            None => (lost_name, _) = graph.reference.lose(),
        }
        let (named, moved) = (route(number).is_some(), graph.reference.moved);
        let value = input(graph.reference.shown, ticked, had);
        let had_bid = std::mem::replace(&mut graph.bid, world.value(BID));
        let bid = world.told(BID, graph.first).is_some();
        let bid = input(graph.bid, bid, had_bid.is_some());
        graph.first = false;
        let named_text = named_text(named, moved);
        // The bits are those of the inputs.
        let bits = |bits: [bool; 3]| {
            (1..)
                .zip(bits)
                .fold(0, |all, (n, b)| all | u32::from(b) << n)
        };
        let news = bits([value.1, bid.1, moved || lost_name]);
        let losses = bits([value.2, bid.2, lost_name]);
        for (node, (letter, kind, _)) in graph.nodes.iter_mut().zip(LETTERS) {
            let due = node.pending.take(now);
            let woke = node.active & news != 0;
            if !(due || woke) {
                self.had.filtered += usize::from(news != 0);
                continue;
            }
            self.had.evaluations += 1;
            self.had.beside += usize::from(!woke && news != 0);
            self.had.lost += usize::from(!due && node.active & news & !losses == 0);
            let finds = |pending: &Pending| match kind {
                Kind::Scheduler => found(due, pending.next()),
                Kind::Alarm => format!("due {due}"),
                Kind::Neither => nothing_found(&()),
            };
            let before = (node.active, finds(&node.pending));
            let asked = asked(self.seed, letter, self.until);
            let timed = kind != Kind::Neither;
            let does = does(&asked, graph.at, START + now, node.active, timed);
            for (input, on) in does.switches {
                let bit = 1 << input;
                node.active = if on {
                    node.active | bit
                } else {
                    node.active & !bit
                };
            }
            for ask in does.asks {
                Self::ask(kind, &mut node.pending, ask, now, false);
            }
            let after = (node.active, finds(&node.pending));
            let what = text([&value.0, &bid.0, named_text], woke, before, after);
            self.lines.push(line(now, graph.at, letter, &what));
        }
    }

    fn stop(&mut self, graph: &Graph, now: Time) {
        for (letter, ..) in LETTERS {
            self.lines.push(line(now, graph.at, letter, "stops with 0"));
        }
    }
}

/// A member of the outer `map`, as the model has it.
struct Member {
    graph: Graph,
    /// Its own members, by the digits of its number.
    inner: BTreeMap<i64, Graph>,
}

impl Member {
    fn graphs(&self) -> impl Iterator<Item = &Graph> {
        [&self.graph].into_iter().chain(self.inner.values())
    }
}

// --- The graph ---

node! {
    /// Names the entry of a key of `d`, or the bid for [`BY_BID`]. For 0 and without a
    /// number it takes its reference away.
    Route, 51, {},
    (number: i64, selected: Named<i64>, bid: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        match number.value() {
            None | Some(0) => out.invalidate(),
            Some(&BY_BID) => out.name(bid.get()),
            Some(_) => out.name(selected.get()),
        }
    }
}

/// What a graph is given: where it is, the bid, and `d`.
#[derive(Clone, Copy)]
struct Sources {
    at: Wire<i64>,
    bid: Wire<i64>,
    d: Wire<Dict<i64, i64>>,
}

impl Sources {
    /// The same in a graph inside, but for where that is.
    fn inside(self, inner: &mut Wiring, at: Wire<i64>) -> Self {
        let (bid, d) = (inner.outer(self.bid), inner.outer_dict(self.d));
        Sources { at, bid, d }
    }
}

/// Wires the nodes of [`LETTERS`] over what `number` leads to.
fn switchers(wiring: &mut Wiring, from: Sources, number: Wire<i64>, seed: u64, until: Time) {
    let Sources { at, bid, d } = from;
    let selected = wiring.select(d, number);
    let routed = wiring.node::<Route>((), (number, selected, bid));
    let routed = wiring.follow(routed);
    let inputs = (at, routed, bid, routed);
    let asked = |letter| asked(seed, letter, until);
    wiring.node::<Active>(asked('a'), inputs);
    wiring.node::<ActiveAlarm>(asked('b'), inputs);
    wiring.node::<ActiveAlone>(asked('c'), inputs);
    wiring.node::<BidOnly>(asked('d'), inputs);
    wiring.node::<BidOnlyAlarm>(asked('e'), inputs);
    wiring.node::<BidOnlyAlone>(asked('f'), inputs);
    wiring.node::<Passive>(asked('g'), inputs);
    wiring.node::<PassiveAlarm>(asked('h'), inputs);
}

/// One run. The graph reads by a number of its own. The outer `map` has a member for each
/// number in a dictionary, which reads by the last digit of it, and that one for each
/// digit that is not 0.
pub fn random_activity(seed: u64, steps: Time) -> Seen {
    let mut random = Random::new(seed);
    let mut world = World::default();
    let (mut bid, mut key) = (Vec::new(), Vec::new());
    let (mut d, mut who) = (Vec::new(), Vec::new());
    let mut numbers = BTreeMap::new();
    let mut members: BTreeMap<i64, Member> = BTreeMap::new();
    let mut left = BTreeSet::new();
    let mut cycles = Vec::new();
    let mut run = Run {
        seed,
        until: steps,
        lines: Vec::new(),
        had: Seen::default(),
    };
    let mut root = run.start(1, 0);
    // The sources are quiet at the end, and what is pending comes.
    for now in 0..steps + FURTHEST as Time + 2 {
        world.begin();
        let mut ticks = false;
        let quiet = now >= steps;
        if !quiet && random.below(4) == 0 {
            let value = (random.below(4) != 0).then(|| random.below(100));
            bid.push((now, value));
            world.write(BID, value);
            ticks = true;
        }
        if !quiet && random.below(6) == 0 {
            let value = (random.below(8) != 0).then(|| random.below(KEYS + 2));
            key.push((now, value));
            world.write(KEY, value);
            ticks = true;
        }
        if !quiet && random.below(4) == 0 {
            d.push((now, world.change(&mut random)));
            ticks = true;
        }
        if !quiet && random.below(8) == 0 {
            let acts = renumber(&mut random, &mut numbers, &mut BTreeSet::new());
            who.push((now, acts));
            ticks = true;
        }
        let due = |graph: &Graph| {
            let next = |node: &Node| node.pending.next() == Some(now);
            graph.nodes.iter().any(next)
        };
        let wakes = due(&root) || members.values().any(|member| member.graphs().any(due));
        // The source of where the root is ticks at 0.
        if !(ticks || wakes || now == 0) {
            continue;
        }
        cycles.push(now);

        run.cycle(&mut root, now, &world, world.value(KEY));
        members.retain(|key, member| {
            let stays = numbers.contains_key(key);
            if !stays {
                left.insert(*key);
                member.graphs().for_each(|graph| run.stop(graph, now));
            }
            stays
        });
        for (&key, &number) in &numbers {
            let member = members.entry(key).or_insert_with(|| {
                run.had.again += usize::from(left.contains(&key));
                Member {
                    graph: run.start(100 + key, now),
                    inner: BTreeMap::new(),
                }
            });
            run.cycle(&mut member.graph, now, &world, Some(number % 10));
            for (nth, digit) in digits(number) {
                if digit == 0 {
                    if let Some(graph) = member.inner.remove(&nth) {
                        run.stop(&graph, now);
                    }
                    continue;
                }
                let at = 200 + key * 10 + nth;
                let graph = member.inner.entry(nth);
                let graph = graph.or_insert_with(|| run.start(at, now));
                run.cycle(graph, now, &world, Some(digit));
            }
        }
    }
    let last = *cycles.last().expect("one at 0");
    let graphs = members.values().flat_map(Member::graphs).chain([&root]);
    graphs.for_each(|graph| run.stop(graph, last));

    let mut wiring = Wiring::new();
    let graph = &mut wiring;
    let (bid, key) = (maybe(graph, bid), maybe(graph, key));
    let (d, who) = (dict(graph, d), dict(graph, who));
    let at = maybe(graph, vec![(0, Some(1))]);
    let sources = Sources { at, bid, d };
    switchers(graph, sources, key, seed, steps);
    let made = graph.map(OUTER, Join::Inner, (who,), |graph, (number,)| {
        let member = graph.key();
        let at = graph.node::<Plus>(100, (member,));
        let sources = sources.inside(graph, at);
        let last = graph.node::<Last>((), (number,));
        switchers(graph, sources, last, seed, steps);
        let row = graph.node::<Row>((), (number,));
        graph.map(INNER, Join::Inner, (row,), |graph, (digit,)| {
            let (member, key) = (graph.outer(member), graph.key());
            let at = graph.node::<At>((), (member, key));
            let at = graph.node::<Plus>(200, (at,));
            let sources = sources.inside(graph, at);
            switchers(graph, sources, digit, seed, steps);
            at
        })
    });
    wiring.result(made);
    said();
    let mut made_cycles = Vec::new();
    let after = |_, _: In<'_, Dict<i64, Dict<i64, i64>>>| {};
    let ended = drive(wiring, |now| made_cycles.push(now), after);
    assert_eq!(ended, Ok(()));
    let mut made = said();
    let mut expected = run.lines;
    made.sort_unstable();
    expected.sort_unstable();
    if let Some(nth) = (0..made.len().max(expected.len())).find(|&n| made.get(n) != expected.get(n))
    {
        let part = |lines: &[String]| {
            let from = nth.saturating_sub(5).min(lines.len());
            lines[from..lines.len().min(nth + 5)].join("\n  ")
        };
        panic!(
            "with seed {seed}, the engine\n  {}\nand the model\n  {}",
            part(&made),
            part(&expected)
        );
    }
    assert_eq!(made_cycles, cycles, "the cycles with seed {seed}");
    run.had
}
