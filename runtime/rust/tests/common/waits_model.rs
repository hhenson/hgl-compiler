//! Random runs of nodes that wait, against a model (CAP-4, CAP-5, TIME-8,
//! TIME-11): in a graph, in a member of a `map`, and in a member of a member. Each
//! reads through a reference, whose target moves, leaves and comes back.
//!
//! Every second run is in real time, by a clock that runs ahead, falls behind and is set
//! back. Its wakes come late, and each at its own time.
//!
//! What a node asks for depends on which node it is and on the time alone. So the
//! node and the model ask for the same, and a wake too many or too few does not
//! change what is asked for later. The model keeps its wakes in ordered sets. What
//! is compared is each evaluation, with all that a timer tells there, the list of the
//! cycles, and the records of the wakes that were dropped.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};

use hgl_engine::{
    Alarm, Bounds, Cx, Dict, Driver, FOREVER, Fault, Given, In, Join, Level, Named, NodeDesc, Out,
    Piece, Ref, Scheduler, Time, Timer, Wire, Wiring, stored,
};

use super::START;
use super::given::{LATE, Records, Script};
use super::members::{INNER, OUTER, Random, Row, dict, digits, drive_given, maybe, said, say};
use super::refs_model::{
    At, BID, Endpoint, KEY, KEYS, Last, Plus, Reference, World, line, renumber, seen,
};
use super::waits::Ask::{After, AfterClock, At as AtTime, AtClock, Cancel, Reset};
use super::waits::{Ask, desc};

// --- What is asked for ---

stored! {
    /// Which node it is in its graph, and when it asks for nothing any more.
    pub struct Asked { pub(super) seed: i64, pub(super) letter: i64, pub(super) until: Time }
}

const TAGS: [Option<&str>; 6] = [
    None,
    None,
    Some(""),
    Some("a"),
    Some("a tag that is longer than most of them, 1"),
    Some("a tag that is longer than most of them, 2"),
];

/// The furthest that a wake is asked for.
pub(super) const FURTHEST: u64 = 9;

/// How far the clock of a run in real time is ahead at most, and behind.
const AHEAD: u64 = 12;
const BEHIND: Time = 6;

/// What that clock says in the cycle at `now`.
fn clock_at(seed: u64, now: Time) -> Time {
    let mut random = Random::new(seed.wrapping_mul(1009).wrapping_add(now as u64));
    random.below(2);
    random.below(2);
    now - BEHIND + random.below(AHEAD + BEHIND as u64 + 1)
}

/// The random numbers of a node at a time, the same for the node and for the model.
/// `what` tells apart what they are for.
pub(super) fn chance(asked: &Asked, at: i64, now: Time, what: i64) -> Random {
    let node = [asked.seed, asked.letter, at, now, what];
    let seed = node.iter().fold(0, |seed: u64, part| {
        (seed ^ *part as u64).wrapping_mul(0x0100_0000_01B3) >> 1
    });
    let mut random = Random::new(seed);
    // The first ones depend on little of the seed.
    random.below(2);
    random.below(2);
    random
}

/// What a node asks for in an evaluation, or in its `start`.
pub(super) fn asks(asked: &Asked, at: i64, now: Time, starts: bool) -> Vec<Ask> {
    let now = now - START;
    if now >= asked.until {
        return Vec::new();
    }
    let mut random = chance(asked, at, now, i64::from(starts));
    let least = i64::from(!starts);
    let count = random.below(4);
    (0..count)
        .map(|_| {
            let tag = TAGS[random.below(TAGS.len() as u64) as usize];
            match random.below(18) {
                0 => Reset,
                1..=2 => Cancel(tag),
                3..=6 => AtTime(random.below(FURTHEST + 2) - 2, tag),
                7..=9 => AtClock(random.below(FURTHEST + 2) - 2, tag),
                10..=12 => AfterClock(least + random.below(FURTHEST), tag),
                _ => After(least + random.below(FURTHEST), tag),
            }
        })
        .collect()
}

// --- The nodes ---

/// Writes a node that waits. It reads one input that wakes it and one that does
/// not, after where it is. It tells what it finds, before what it asks for and
/// after that.
macro_rules! waiter {
    ($(#[$doc:meta])* $name:ident, $kind:ident, $asks:path, $finds:path) => {
        stored! { $(#[$doc])* pub struct $name { timer: $kind } }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &desc(stringify!($name), 50);
            const PASSIVE: u64 = 0b101;
            const SINK: bool = true;
            const STARTS: bool = true;
            const STOPS: bool = true;
            const DROPS: bool = true;
            type Consts = Asked;
            type In = (i64, i64, i64);
            type Out = ();

            fn init(_: &Asked) -> Result<Self, Fault> {
                let timer = $kind::new();
                Ok($name { timer })
            }

            fn timer(&mut self) -> Option<Timer<'_>> {
                Some(Timer::$kind(&mut self.timer))
            }

            fn start(&mut self, asked: &Asked, cx: &mut Cx<'_>) -> Result<(), Fault> {
                // It has no inputs yet, and so does not know where it is.
                for ask in asks(asked, 0, cx.now(), true) {
                    $asks(ask, &mut self.timer, cx)?;
                }
                Ok(())
            }

            fn run(
                &mut self,
                asked: &Asked,
                (at, active, passive): <Self::In as hgl_engine::Inputs>::Views<'_>,
                _: &mut Out<'_, ()>,
                cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                let at = *at.value().expect("a graph knows where it is");
                let inputs = [seen_at(active), seen_at(passive)].join(", ");
                let before = $finds(&self.timer);
                for ask in asks(asked, at, cx.now(), false) {
                    $asks(ask, &mut self.timer, cx)?;
                }
                let after = $finds(&self.timer);
                let what = format!("{inputs}; {before}; {after}");
                say(line(cx.now() - START, at, asked.letter as u8 as char, &what));
                Ok(())
            }

            fn stop(
                &mut self,
                asked: &Asked,
                (at, _, _): <Self::In as hgl_engine::Inputs>::Views<'_>,
                _: In<'_, ()>,
                cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                let at = *at.value().expect("a graph knows where it is");
                let what = format!("stops; {}", $finds(&self.timer));
                say(line(cx.now() - START, at, asked.letter as u8 as char, &what));
                Ok(())
            }
        }
    };
}
waiter!(
    /// With a scheduler.
    Waits,
    Scheduler,
    ask_scheduler,
    scheduler_finds
);
waiter!(
    /// With an alarm.
    Alarms,
    Alarm,
    ask_alarm,
    alarm_finds
);

pub(super) fn ask_scheduler(ask: Ask, scheduler: &mut Scheduler, cx: &Cx<'_>) -> Result<(), Fault> {
    ask.of(scheduler, cx, Waits::DESC.at)
}

/// An alarm has no tags and no wall clock, and nothing takes its wake back.
pub(super) fn ask_alarm(ask: Ask, alarm: &mut Alarm, cx: &Cx<'_>) -> Result<(), Fault> {
    match ask {
        After(delay, _) | AfterClock(delay, _) => alarm.after(delay, cx, Alarms::DESC.at)?,
        AtTime(after, _) | AtClock(after, _) => alarm.at(cx.now() + after, cx),
        Cancel(_) | Reset => {}
    }
    Ok(())
}

pub(super) fn scheduler_finds(scheduler: &Scheduler) -> String {
    let next = scheduler.next_scheduled_time();
    assert_eq!(next.is_some(), scheduler.is_scheduled());
    found(scheduler.is_scheduled_now(), next.map(|time| time - START))
}

pub(super) fn alarm_finds(alarm: &Alarm) -> String {
    format!("due {}", alarm.is_due())
}

/// What a scheduler tells.
pub(super) fn found(now: bool, next: Option<Time>) -> String {
    format!("now {now} next {next:?}")
}

/// What an input shows, whether it woke the node or not.
pub(super) fn seen_at(input: In<'_, i64>) -> String {
    match input.value() {
        Some(value) if !input.modified() => format!("still {value}"),
        _ => seen(input),
    }
}

// --- The model ---

/// The wakes of a node.
#[derive(Default)]
pub(super) struct Pending {
    tagged: BTreeMap<&'static str, Time>,
    untagged: BTreeSet<Time>,
    /// How many were dropped.
    dropped: u64,
}

/// When a node asks: the time, whether that is in its `start`, and what the clock says in
/// real time.
#[derive(Clone, Copy)]
pub(super) struct Asking {
    pub(super) now: Time,
    pub(super) starts: bool,
    pub(super) clock: Option<Time>,
}

impl Pending {
    pub(super) fn next(&self) -> Option<Time> {
        let all = self.tagged.values().chain(&self.untagged);
        all.min().copied()
    }

    /// Takes what is due.
    pub(super) fn take(&mut self, now: Time) -> bool {
        let due = self.next().is_some_and(|next| next <= now);
        self.tagged.retain(|_, time| *time > now);
        self.untagged.retain(|time| *time > now);
        due
    }

    /// Gives the time that was asked for, where the wake is dropped.
    pub(super) fn ask(&mut self, ask: Ask, asking: Asking) -> Option<Time> {
        let Asking { now, starts, clock } = asking;
        let first = now + i64::from(!starts);
        let (time, tag) = match (ask, clock) {
            (After(after, tag) | AtTime(after, tag), _)
            | (AfterClock(after, tag) | AtClock(after, tag), None) => (now + after, tag),
            (AfterClock(after, tag), Some(clock)) => (now.max(clock) + after, tag),
            (AtClock(after, tag), Some(clock)) => {
                let at = now + after;
                (if at < first { at } else { at.max(clock) }, tag)
            }
            (Cancel(Some(tag)), _) => {
                self.tagged.remove(tag);
                return None;
            }
            (Cancel(None), _) => {
                self.untagged.pop_first();
                return None;
            }
            (Reset, _) => {
                self.tagged.clear();
                self.untagged.clear();
                return None;
            }
        };
        if time < first {
            self.dropped += 1;
            return Some(time);
        }
        match tag {
            Some(tag) => drop(self.tagged.insert(tag, time)),
            None => drop(self.untagged.insert(time)),
        }
        None
    }

    /// The same for an alarm, which keeps the earliest of what it is asked for.
    pub(super) fn ask_alarm(&mut self, ask: Ask, asking: Asking) -> Option<Time> {
        match ask {
            After(after, _) | AtTime(after, _) | AfterClock(after, _) | AtClock(after, _) => {
                let dropped = self.ask(AtTime(after, None), asking);
                let first = self.untagged.first().copied();
                self.untagged = first.into_iter().collect();
                dropped
            }
            Cancel(_) | Reset => None,
        }
    }
}

/// What a node finds at an input in a cycle.
#[derive(Default)]
struct Input {
    reference: Reference,
    /// The text of a tick or a loss.
    event: Option<String>,
}

impl Input {
    fn cycle(&mut self, world: &World, names: Endpoint) {
        let Input { reference, event } = self;
        *event = None;
        reference.cycle(world, Some(names), |what| {
            // What a follower of the reference sees is not an event of the value.
            if !what.starts_with("ref") {
                *event = Some(what.to_owned());
            }
        });
    }

    fn seen(&self) -> String {
        match (&self.event, self.reference.shown) {
            (Some(event), _) => event.clone(),
            (None, Some(value)) => format!("still {value}"),
            (None, None) => "nothing".to_owned(),
        }
    }
}

/// A graph with a node for each of [`LETTERS`]: see [`waiters`].
struct Graph {
    at: i64,
    input: Input,
    pending: [Pending; LETTERS.len()],
}

/// The nodes of a graph: whether each has an alarm, and whether its input wakes it.
const LETTERS: [(char, bool, bool); 4] = [
    ('a', true, true),
    ('b', true, false),
    ('v', false, true),
    ('w', false, false),
];

pub(super) fn asked(seed: u64, letter: char, until: Time) -> Asked {
    let (seed, letter) = (seed as i64, i64::from(u32::from(letter)));
    Asked {
        seed,
        letter,
        until,
    }
}

/// What all graphs of a run share.
struct Run<'r> {
    seed: u64,
    until: Time,
    real_time: bool,
    lines: &'r RefCell<Vec<String>>,
    /// The records of its log.
    records: &'r RefCell<Vec<String>>,
}

impl Run<'_> {
    fn asks(&self, letter: char, at: i64, now: Time, starts: bool) -> Vec<Ask> {
        let asked = asked(self.seed, letter, self.until);
        asks(&asked, at, START + now, starts)
    }

    fn ask(&self, pending: &mut Pending, alarm: bool, ask: Ask, now: Time, starts: bool) {
        let clock = self.real_time.then(|| clock_at(self.seed, now));
        let asking = Asking { now, starts, clock };
        let dropped = if alarm {
            pending.ask_alarm(ask, asking)
        } else {
            pending.ask(ask, asking)
        };
        if let Some(time) = dropped.filter(|_| pending.dropped == 1) {
            let said = format!("Dropped({})", START + time);
            self.record(now, "Warning", alarm, &said);
        }
    }

    fn record(&self, now: Time, level: &str, alarm: bool, said: &str) {
        let node = if alarm { "Alarms" } else { "Waits" };
        let record = format!("{} {level} {node} {said}", START + now);
        self.records.borrow_mut().push(record);
    }

    fn start(&self, at: i64, now: Time) -> Graph {
        let mut pending: [Pending; LETTERS.len()] = Default::default();
        for (pending, (letter, alarm, _)) in pending.iter_mut().zip(LETTERS) {
            for ask in self.asks(letter, 0, now, true) {
                self.ask(pending, alarm, ask, now, true);
            }
        }
        let input = Input::default();
        Graph { at, input, pending }
    }

    fn tell(&self, now: Time, at: i64, letter: char, what: &str) {
        self.lines.borrow_mut().push(line(now, at, letter, what));
    }

    fn cycle(&self, graph: &mut Graph, now: Time, world: &World, names: Endpoint) {
        let Graph { at, input, pending } = graph;
        input.cycle(world, names);
        for (pending, (letter, alarm, active)) in pending.iter_mut().zip(LETTERS) {
            let ticked = active && input.event.is_some();
            let due = pending.take(now);
            if !(due || ticked) {
                continue;
            }
            let finds = |pending: &Pending| match alarm {
                // Also where an input took the evaluation: the body asks that first.
                true => format!("due {due}"),
                false => found(due, pending.next()),
            };
            let before = finds(pending);
            for ask in self.asks(letter, *at, now, false) {
                self.ask(pending, alarm, ask, now, false);
            }
            let after = finds(pending);
            let first = if active {
                input.seen()
            } else {
                "nothing".to_owned()
            };
            let what = format!("{first}, {}; {before}; {after}", input.seen());
            self.tell(now, *at, letter, &what);
        }
    }

    /// It can still read what is pending, also what is due now.
    fn stop(&self, graph: &Graph, now: Time) {
        for (pending, (letter, alarm, _)) in graph.pending.iter().zip(LETTERS) {
            let finds = match alarm {
                true => "due false".to_owned(),
                false => found(false, pending.next()),
            };
            self.tell(now, graph.at, letter, &format!("stops; {finds}"));
            if pending.dropped > 1 {
                let said = format!("MoreDropped({})", pending.dropped - 1);
                self.record(now, "Info", alarm, &said);
            }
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
    /// `if valid(key) { selected } else { bid }`, as references.
    KeyOr, 51, {},
    (key: i64, selected: Named<i64>, bid: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        out.name(if key.value().is_some() { selected.get() } else { bid.get() });
    }
}

/// What a graph is given: where it is, an input that never ticks, and `d`.
#[derive(Clone, Copy)]
struct Sources {
    at: Wire<i64>,
    silent: Wire<i64>,
    d: Wire<Dict<i64, i64>>,
}

/// Wires the nodes of [`LETTERS`] over an input.
fn waiters(wiring: &mut Wiring, from: Sources, input: Wire<i64>, seed: u64, until: Time) {
    for (letter, alarm, active) in LETTERS {
        let first = if active { input } else { from.silent };
        let (asked, inputs) = (asked(seed, letter, until), (from.at, first, input));
        if alarm {
            wiring.node::<Alarms>(asked, inputs);
        } else {
            wiring.node::<Waits>(asked, inputs);
        }
    }
}

/// How much a run had, so that a test can tell that it had enough.
#[derive(Debug, Default)]
pub struct Seen {
    pub evaluations: usize,
    /// Cycles that no source made.
    pub woken: usize,
    /// Nodes that stopped with a wake pending.
    pub left: usize,
    /// Nodes that told of wakes that were dropped, as they stopped.
    pub dropped: usize,
}

/// One run. The graph reads a value by a key of its own. The outer `map` has a
/// member for each number in a dictionary, and that one for each digit of the
/// number that is not 0. A digit is the key that its graph reads.
pub fn random_waits(seed: u64, steps: Time) -> Seen {
    let mut random = Random::new(seed);
    let mut world = World::default();
    let (mut bid, mut key) = (Vec::new(), Vec::new());
    let (mut d, mut who) = (Vec::new(), Vec::new());
    let mut numbers = BTreeMap::new();
    let mut members: BTreeMap<i64, Member> = BTreeMap::new();
    let (lines, mut cycles) = (RefCell::new(Vec::new()), Vec::new());
    let mut had = Seen::default();
    let records = RefCell::new(Vec::new());
    let real_time = seed % 2 == 1;
    let run = Run {
        seed,
        until: steps,
        real_time,
        lines: &lines,
        records: &records,
    };
    let mut root = run.start(1, 0);
    // The sources are quiet at the end, and what is pending comes.
    for now in 0..steps + (AHEAD + FURTHEST) as Time + 2 {
        world.begin();
        let mut ticks = false;
        let quiet = now >= steps;
        if !quiet && random.below(5) == 0 {
            let value = (random.below(6) != 0).then(|| random.below(100));
            bid.push((now, value));
            world.write(BID, value);
            ticks = true;
        }
        if !quiet && random.below(8) == 0 {
            let value = (random.below(6) != 0).then(|| random.below(KEYS) + 1);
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
        let due = |graph: &Graph| graph.pending.iter().any(|wakes| wakes.next() == Some(now));
        let wakes = due(&root) || members.values().any(|member| member.graphs().any(due));
        // The source of where the root is ticks at 0.
        if !(ticks || wakes || now == 0) {
            continue;
        }
        cycles.push(now);
        had.woken += usize::from(!ticks);

        // Without a key it reads the bid.
        let names = world.value(KEY).map_or(Endpoint::Value(BID), Endpoint::Key);
        run.cycle(&mut root, now, &world, names);
        members.retain(|key, member| {
            let stays = numbers.contains_key(key);
            if !stays {
                member.graphs().for_each(|graph| run.stop(graph, now));
            }
            stays
        });
        for (&key, &number) in &numbers {
            let member = members.entry(key).or_insert_with(|| Member {
                graph: run.start(100 + key, now),
                inner: BTreeMap::new(),
            });
            let names = Endpoint::Key(number % 10);
            run.cycle(&mut member.graph, now, &world, names);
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
                run.cycle(graph, now, &world, Endpoint::Key(digit));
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
    let (at, silent) = (maybe(graph, vec![(0, Some(1))]), maybe(graph, vec![]));
    let selected = graph.select(d, key);
    let input = graph.node::<KeyOr>((), (key, selected, bid));
    let input = graph.follow(input);
    let sources = Sources { at, silent, d };
    waiters(graph, sources, input, seed, steps);
    let made = graph.map(OUTER, Join::Inner, (who,), |graph, (number,)| {
        let member = graph.key();
        let at = graph.node::<Plus>(100, (member,));
        let (silent, d) = (graph.outer(silent), graph.outer_dict(d));
        let sources = Sources { at, silent, d };
        let last = graph.node::<Last>((), (number,));
        let input = graph.select(d, last);
        waiters(graph, sources, input, seed, steps);
        let row = graph.node::<Row>((), (number,));
        graph.map(INNER, Join::Inner, (row,), |graph, (digit,)| {
            let (member, key) = (graph.outer(member), graph.key());
            let at = graph.node::<At>((), (member, key));
            let at = graph.node::<Plus>(200, (at,));
            let (silent, d) = (graph.outer(silent), graph.outer_dict(d));
            let sources = Sources { at, silent, d };
            let input = graph.select(d, digit);
            waiters(graph, sources, input, seed, steps);
            at
        })
    });
    wiring.result(made);
    said();
    let (clock, log) = (Script::new(START + clock_at(seed, 0)), Records::default());
    let (given, driver) = if real_time {
        (Given::real_time(), LATE)
    } else {
        (Given::simulation(), Driver::Simulation)
    };
    let given = log.of(given.clock(clock.clone()), Level::Debug);
    let bounds = Bounds {
        start: START,
        end: FOREVER,
    };
    let mut made_cycles = Vec::new();
    let before = |now| {
        made_cycles.push(now);
        clock.times().utc = START + clock_at(seed, now);
    };
    let after = |_, _: In<'_, Dict<i64, Dict<i64, i64>>>| {};
    let ended = drive_given(bounds, driver, given, wiring, before, after);
    assert_eq!(ended, Ok(()));
    let mut made = said();
    let mut expected = lines.into_inner();
    had.evaluations = made.iter().filter(|line| !line.contains("stops")).count();
    let stops = made.iter().filter(|line| line.contains("stops"));
    had.left = stops.filter(|line| line.contains("Some")).count();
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
    // Those of one cycle come in any order.
    let (mut log, mut expected) = (log.take(), records.into_inner());
    had.dropped = log.iter().filter(|line| line.contains("More")).count();
    log.sort_unstable();
    expected.sort_unstable();
    assert_eq!(log, expected, "the records with seed {seed}");
    let times = |cycles: &[Time], other: &[Time]| -> Vec<Time> {
        let more = cycles.iter().filter(|time| !other.contains(time));
        more.take(5).copied().collect()
    };
    assert_eq!(
        (times(&made_cycles, &cycles), times(&cycles, &made_cycles)),
        (vec![], vec![]),
        "the cycles that only the engine has, and only the model, with seed {seed}"
    );
    assert_eq!(made_cycles, cycles);
    had
}
