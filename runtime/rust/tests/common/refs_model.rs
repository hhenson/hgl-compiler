//! Random runs of references against a model (TIME-10, END-4, END-10): in a graph,
//! in a member of a `map`, and in a member of a member.
//!
//! The model knows an entry by its key and by which life of that key it is. It
//! knows no slots, generations or wants, and computes each reference anew in each
//! cycle. What is compared is what each reader saw, and when each follower of a
//! reference woke.

use std::collections::{BTreeMap, BTreeSet};

use hgl_engine::{
    Cx, Dict, Fault, In, Join, Named, NodeDesc, Out, Piece, Time, Wire, Wiring, stored,
};

use super::START;
use super::members::Act::{Clear, Remove, Set};
use super::members::{
    Act, INNER, OUTER, Random, Row, Script, dict, digits, drive, maybe, said, say,
};
use super::refs::{Entry, Pick, Relay, Sample, desc};

// --- What tells ---

stored! {
    /// The letter of a reader.
    pub struct Letter { letter: i64 }
}

/// Writes a sink that tells what it finds at its second input. The first says in
/// which graph it is, and wakes nothing.
macro_rules! teller {
    ($(#[$doc:meta])* $name:ident, $in:ty, |$input:ident| $what:expr) => {
        stored! { $(#[$doc])* pub struct $name {} }
        impl Piece for $name {
            const DESC: &'static NodeDesc = &desc(stringify!($name), 30);
            const PASSIVE: u64 = 1;
            const SINK: bool = true;
            type Consts = Letter;
            type In = (i64, $in);
            type Out = ();

            fn init(_: &Letter) -> Result<Self, Fault> {
                Ok($name {})
            }

            fn run(
                &mut self,
                letter: &Letter,
                (at, $input): <Self::In as hgl_engine::Inputs>::Views<'_>,
                _: &mut Out<'_, ()>,
                cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                let at = *at.value().expect("a graph knows where it is");
                let letter = letter.letter as u8 as char;
                say(line(cx.now() - START, at, letter, &$what));
                Ok(())
            }
        }
    };
}
teller!(
    /// What an ordinary reader sees.
    Reads,
    i64,
    |input| seen(input)
);
teller!(
    /// That a follower of the reference woke.
    Follows,
    Named<i64>,
    |input| format!("ref {} {}", input.valid(), input.modified())
);

pub(super) fn seen(input: In<'_, i64>) -> String {
    match input.value() {
        Some(value) if input.modified() => value.to_string(),
        Some(_) => "woken for nothing".to_owned(),
        None if input.lost() => "lost".to_owned(),
        None => "nothing".to_owned(),
    }
}

/// Lines are in the order of the cycles when they are sorted. No order inside a
/// cycle is promised.
pub(super) fn line(now: Time, at: i64, letter: char, what: &str) -> String {
    format!("{now:05} {at:03} {letter} {what}")
}

stored! {
    /// Adds a number: which graph a member is in.
    pub struct Plus {}
}
impl Piece for Plus {
    const DESC: &'static NodeDesc = &desc("plus", 33);
    type Consts = i64;
    type In = (i64,);
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Plus {})
    }

    fn run(
        &mut self,
        by: &i64,
        (value,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let Some(value) = value.value() {
            out.write(value + by);
        }
        Ok(())
    }
}

node! {
    /// Which key of `d` a number selects: its last digit.
    Last, 31, {},
    (number: i64) -> i64,
    |_own, out, _cx| {
        if let Some(number) = number.value() {
            out.write(number % 10);
        }
    }
}

node! {
    /// Where a member of a member is.
    At, 32, {},
    (outer: i64, key: i64) -> i64,
    |_own, out, _cx| {
        if let (Some(outer), Some(key)) = (outer.value(), key.value()) {
            out.write(outer * 10 + key);
        }
    }
}

// --- The model ---

/// The values that sources write, by their place in [`World::values`].
pub(super) const BID: usize = 0;
const ASK: usize = 1;
const FLAG: usize = 2;
const OTHER_FLAG: usize = 3;
const TAKE: usize = 4;
pub(super) const KEY: usize = 5;
const VALUES: usize = 6;

/// The keys of `d` are 1 to this.
pub(super) const KEYS: u64 = 6;

/// What a reference names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Endpoint {
    Nothing,
    Value(usize),
    /// One life of a key.
    Entry(i64, u32),
    /// Whatever entry the key has.
    Key(i64),
    Expired,
}

struct Held {
    value: i64,
    life: u32,
    ticked: bool,
}

/// All that the sources hold in one cycle.
#[derive(Default)]
pub(super) struct World {
    values: [Option<i64>; VALUES],
    ticked: [bool; VALUES],
    held: BTreeMap<i64, Held>,
    lives: u32,
}

impl World {
    /// No value ticks yet in this cycle.
    pub(super) fn begin(&mut self) {
        self.ticked = [false; VALUES];
        for held in self.held.values_mut() {
            held.ticked = false;
        }
    }

    pub(super) fn value(&self, nth: usize) -> Option<i64> {
        self.values[nth]
    }

    /// Writes a value, or takes it away.
    pub(super) fn write(&mut self, nth: usize, value: Option<i64>) {
        self.values[nth] = value;
        self.ticked[nth] = value.is_some();
    }

    /// Does something to `d` at random. Gives the acts.
    pub(super) fn change(&mut self, random: &mut Random) -> Vec<Act> {
        let key = |random: &mut Random| random.below(KEYS) + 1;
        let acts = acts(random, key, |random| 100 + random.below(100));
        // A key that is there before and after the evaluation never left.
        let lives: BTreeMap<_, _> = self.held.iter().map(|(k, h)| (*k, h.life)).collect();
        for act in &acts {
            match *act {
                Clear => self.held.clear(),
                Remove(key) => drop(self.held.remove(&key)),
                Set(key, value) => {
                    let life = lives.get(&key).copied().unwrap_or_else(|| {
                        self.lives += 1;
                        self.lives
                    });
                    let ticked = true;
                    let held = Held {
                        value,
                        life,
                        ticked,
                    };
                    self.held.insert(key, held);
                }
            }
        }
        acts
    }

    /// A value that ticks now, or that a graph sees for the first time.
    pub(super) fn told(&self, value: usize, first: bool) -> Option<i64> {
        self.values[value].filter(|_| first || self.ticked[value])
    }

    /// What is named by this in this cycle.
    fn find(&self, named: Endpoint) -> Endpoint {
        match named {
            Endpoint::Key(key) => {
                let held = self.held.get(&key);
                held.map_or(Endpoint::Nothing, |held| Endpoint::Entry(key, held.life))
            }
            Endpoint::Entry(key, life) if self.held.get(&key).is_none_or(|h| h.life != life) => {
                Endpoint::Expired
            }
            named => named,
        }
    }

    /// The value there, and whether it ticks.
    fn read(&self, named: Endpoint) -> (Option<i64>, bool) {
        match named {
            Endpoint::Value(value) => (self.values[value], self.ticked[value]),
            Endpoint::Entry(key, _) => (Some(self.held[&key].value), self.held[&key].ticked),
            _ => (None, false),
        }
    }
}

/// A reference, and what follows it.
#[derive(Default)]
pub(super) struct Reference {
    /// What its node said last.
    said: Option<Endpoint>,
    names: Option<Endpoint>,
    /// Whether a follower of the reference wakes in this cycle.
    pub(super) moved: bool,
    pub(super) shown: Option<i64>,
}

impl Reference {
    /// What a `ref` parameter that is given this passes on.
    fn get(&self) -> Endpoint {
        match self.names {
            None | Some(Endpoint::Expired) => Endpoint::Nothing,
            Some(names) => names,
        }
    }

    /// Its node takes the reference away (END-4). Gives whether there was one, which
    /// wakes a follower, and a value, whose loss wakes a reader.
    pub(super) fn lose(&mut self) -> (bool, bool) {
        self.moved = false;
        self.said = None;
        (self.names.take().is_some(), self.shown.take().is_some())
    }

    /// One cycle, in which its node says `said` or nothing. Tells what its reader
    /// sees and when its follower wakes.
    pub(super) fn cycle(
        &mut self,
        world: &World,
        said: Option<Endpoint>,
        mut tell: impl FnMut(&str),
    ) {
        self.said = said.or(self.said);
        let Some(named) = self.said else { return };
        let mut names = world.find(named);
        if said.is_none() && self.names == Some(Endpoint::Expired) {
            names = Endpoint::Expired;
        }
        // The end is no write, so no follower wakes (END-10).
        self.moved = names != Endpoint::Expired && self.names != Some(names);
        self.names = Some(names);
        if self.moved {
            tell("ref true true");
        }
        let (value, ticked) = world.read(names);
        let had = std::mem::replace(&mut self.shown, value);
        match value {
            Some(value) if self.moved || ticked => tell(&value.to_string()),
            None if had.is_some() => tell("lost"),
            _ => {}
        }
    }
}

/// The references of a graph that selects by a key of its own: see [`references`].
#[derive(Default)]
struct Graph {
    selects: Reference,
    entry: Reference,
    picks: Reference,
    samples: Reference,
    relays: Reference,
    fixed: Reference,
    outside: Reference,
}

impl Graph {
    /// One cycle. `key` is what it selects, and `ticks` whether that was written.
    fn cycle(
        &mut self,
        world: &World,
        key: Option<i64>,
        ticks: bool,
        first: bool,
        around: &Reference,
        tell: &mut impl FnMut(char, &str),
    ) {
        let mut run = |reference: &mut Reference, letter: char, said| {
            reference.cycle(world, said, |what| tell(letter, what));
        };
        let selects = key.map_or(Endpoint::Nothing, Endpoint::Key);
        run(&mut self.selects, 's', Some(selects));
        let entry = key.filter(|_| ticks).map(Endpoint::Key);
        run(&mut self.entry, 'n', entry);
        let picks = world.told(OTHER_FLAG, first).map(|flag| match flag {
            0 => around.get(),
            _ => self.selects.get(),
        });
        run(&mut self.picks, 'e', picks);
        let samples = world.told(TAKE, first).map(|_| self.picks.get());
        run(&mut self.samples, 't', samples);
        let relays = self.picks.moved.then(|| self.picks.get());
        run(&mut self.relays, 'r', relays);
        run(&mut self.fixed, 'u', first.then_some(Endpoint::Value(BID)));
        let there = around.moved || (first && around.names.is_some());
        let outside = there.then(|| around.get());
        run(&mut self.outside, 'o', outside);
    }
}

/// The sources of a graph, as wires of it.
#[derive(Clone, Copy)]
struct Sources {
    /// Where the graph is.
    at: Wire<i64>,
    bid: Wire<i64>,
    flag: Wire<i64>,
    take: Wire<i64>,
    d: Wire<Dict<i64, i64>>,
    /// What a reference around names.
    around: Wire<i64>,
}

impl Sources {
    /// The same in a graph inside, but for where that is.
    fn inside(self, inner: &mut Wiring, at: Wire<i64>) -> Self {
        Sources {
            at,
            bid: inner.outer(self.bid),
            flag: inner.outer(self.flag),
            take: inner.outer(self.take),
            d: inner.outer_dict(self.d),
            around: inner.outer_ref(self.around),
        }
    }
}

/// Wires a reader of a reference, and a follower of it. Both tell.
pub(super) fn told(wiring: &mut Wiring, at: Wire<i64>, letter: char, wire: Wire<i64>) {
    let letter = || Letter {
        letter: i64::from(u32::from(letter)),
    };
    wiring.node::<Reads>(letter(), (at, wire));
    wiring.node::<Follows>(letter(), (at, wire));
}

/// Wires the references of a [`Graph`]. Gives what is named by the pick and by the
/// sample.
fn references(wiring: &mut Wiring, from: Sources, key: Wire<i64>) -> (Wire<i64>, Wire<i64>) {
    let selects = wiring.select(from.d, key);
    let entry = wiring.node::<Entry>((), (key, from.d));
    let entry = wiring.follow(entry);
    let picks = wiring.node::<Pick>((), (from.flag, from.around, selects));
    let picks = wiring.follow(picks);
    let samples = wiring.node::<Sample>((), (from.take, picks));
    let samples = wiring.follow(samples);
    let relays = wiring.node::<Relay>((), (picks,));
    let relays = wiring.follow(relays);
    // Its parameter is given an ordinary connection.
    let fixed = wiring.node::<Relay>((), (from.bid,));
    let fixed = wiring.follow(fixed);
    let outside = wiring.node::<Relay>((), (from.around,));
    let outside = wiring.follow(outside);
    for (letter, wire) in [
        ('s', selects),
        ('n', entry),
        ('e', picks),
        ('t', samples),
        ('r', relays),
        ('u', fixed),
        ('o', outside),
    ] {
        told(wiring, from.at, letter, wire);
    }
    (picks, samples)
}

/// Does something to a dictionary at random: `set` and `remove` are told in the
/// same order. Gives the acts.
fn acts(
    random: &mut Random,
    mut key: impl FnMut(&mut Random) -> i64,
    mut value: impl FnMut(&mut Random) -> i64,
) -> Vec<Act> {
    let mut act = |random: &mut Random| match random.below(24) {
        0 => Clear,
        1..8 => Remove(key(random)),
        _ => Set(key(random), value(random)),
    };
    let count = random.below(4);
    (0..=count).map(|_| act(random)).collect()
}

/// Does something at random to the numbers of the outer members. Gives the acts,
/// and in `written` the keys that got a number.
pub(super) fn renumber(
    random: &mut Random,
    numbers: &mut BTreeMap<i64, i64>,
    written: &mut BTreeSet<i64>,
) -> Vec<Act> {
    // Three digits, so that some have fewer.
    let number = |random: &mut Random| (0..3).fold(0, |n, _| n * 10 + random.below(8));
    let acts = acts(random, |random| random.below(5), number);
    for act in &acts {
        match *act {
            Clear => numbers.clear(),
            Remove(key) => drop(numbers.remove(&key)),
            Set(key, number) => {
                numbers.insert(key, number);
                written.insert(key);
            }
        }
    }
    acts
}

/// A member of the outer `map`, as the model has it.
#[derive(Default)]
struct Member {
    graph: Graph,
    /// Its own members, by the digits of its number.
    inner: BTreeMap<i64, Graph>,
}

/// One run. The outer `map` has a member for each number in a dictionary, and that
/// one for each digit of the number that is not 0.
pub fn random_refs(seed: u64, steps: Time) {
    let mut random = Random::new(seed);
    let mut world = World::default();
    let mut values: [Script<Option<i64>>; VALUES] = Default::default();
    let (mut d, mut who) = (Script::new(), Script::new());
    let mut numbers: BTreeMap<i64, i64> = BTreeMap::new();
    let (mut first_pick, mut root) = (Reference::default(), Graph::default());
    let mut members: BTreeMap<i64, Member> = BTreeMap::new();
    let mut expected = Vec::new();
    for now in 0..steps {
        world.begin();
        for (nth, script) in values.iter_mut().enumerate() {
            let often = if nth <= ASK { 2 } else { 4 };
            if random.below(often) != 0 {
                continue;
            }
            let value = match nth {
                _ if random.below(6) == 0 => None,
                BID | ASK => Some(random.below(100)),
                KEY => Some(random.below(KEYS) + 1),
                _ => Some(random.below(2)),
            };
            script.push((now, value));
            world.write(nth, value);
        }
        if random.below(2) == 0 {
            let acts = world.change(&mut random);
            d.push((now, acts));
        }
        let mut written = BTreeSet::new();
        if random.below(3) == 0 {
            let acts = renumber(&mut random, &mut numbers, &mut written);
            who.push((now, acts));
        }

        let mut tell = |at: i64, letter: char, what: &str| {
            expected.push(line(now, at, letter, what));
        };
        let picks = world.told(FLAG, false).map(|flag| match flag {
            0 => Endpoint::Value(BID),
            _ => Endpoint::Value(ASK),
        });
        first_pick.cycle(&world, picks, |what| tell(0, 'p', what));
        let (key, ticks) = (world.values[KEY], world.ticked[KEY]);
        root.cycle(
            &world,
            key,
            ticks,
            now == 0,
            &first_pick,
            &mut |letter, what| {
                tell(0, letter, what);
            },
        );
        members.retain(|key, _| numbers.contains_key(key));
        for (&key, &number) in &numbers {
            let first = !members.contains_key(&key);
            let ticks = first || written.contains(&key);
            let Member { graph, inner } = members.entry(key).or_default();
            let at = 100 + key;
            let around = &root.picks;
            graph.cycle(
                &world,
                Some(number % 10),
                ticks,
                first,
                around,
                &mut |letter, what| tell(at, letter, what),
            );
            for (nth, digit) in digits(number) {
                if digit == 0 {
                    inner.remove(&nth);
                    continue;
                }
                let first = !inner.contains_key(&nth);
                let (at, member) = (200 + key * 10 + nth, inner.entry(nth).or_default());
                member.cycle(
                    &world,
                    Some(digit),
                    first || ticks,
                    first,
                    around,
                    &mut |letter, what| tell(at, letter, what),
                );
            }
        }
    }

    let mut wiring = Wiring::new();
    let graph = &mut wiring;
    let [bid, ask, first_flag, flag, take, key] = values.map(|script| maybe(graph, script));
    let (d, who) = (dict(graph, d), dict(graph, who));
    let at = maybe(graph, vec![(0, Some(0))]);
    let around = graph.node::<Pick>((), (first_flag, bid, ask));
    let around = graph.follow(around);
    told(graph, at, 'p', around);
    let sources = Sources {
        at,
        bid,
        flag,
        take,
        d,
        around,
    };
    let (picks, _) = references(graph, sources, key);
    let around = picks;
    let sources = Sources { around, ..sources };
    let made = graph.map(OUTER, Join::Inner, (who,), |graph, (number,)| {
        let member = graph.key();
        let base = graph.node::<Plus>(100, (member,));
        let sources = sources.inside(graph, base);
        let last = graph.node::<Last>((), (number,));
        references(graph, sources, last);
        let row = graph.node::<Row>((), (number,));
        graph.map(INNER, Join::Inner, (row,), |graph, (digit,)| {
            let (member, key) = (graph.outer(member), graph.key());
            let at = graph.node::<At>((), (member, key));
            let at = graph.node::<Plus>(200, (at,));
            let sources = sources.inside(graph, at);
            references(graph, sources, digit).1
        })
    });
    wiring.result(made);
    said();
    let ended = drive(wiring, |_| {}, |_, _: In<'_, Dict<i64, Dict<i64, i64>>>| {});
    assert_eq!(ended, Ok(()));
    let mut made = said();
    made.sort_unstable();
    expected.sort_unstable();
    if made == expected {
        return;
    }
    let same = made.iter().zip(&expected).take_while(|(a, b)| a == b);
    let same = same.count();
    let from = same.saturating_sub(5);
    let part = |lines: &[String]| lines[from..lines.len().min(same + 5)].join("\n  ");
    panic!(
        "with seed {seed}, the engine\n  {}\nand the model\n  {}",
        part(&made),
        part(&expected)
    );
}
