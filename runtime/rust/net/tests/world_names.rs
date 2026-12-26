//! World A (#3608). One virtual millisecond per step, inputs before timers.
//! Each process publishes one name and reads its neighbour's. Process 1
//! can also claim name 0. Only a discovered binding starts a data link.
//! The seed fixes the topology, transit times, traffic and retry jitter.
//! The printed events are the external inputs, at absolute steps.

#[path = "world_names/discovery.rs"]
mod discovery;
#[path = "world_names/pair.rs"]
mod pair;

use discovery::Discovery;
use hgl_net::locator::{Delivery, Owner};
use hgl_net::{ProcessId, Time};
use pair::Pair;
use std::time::Duration;

fn ms(steps: u64) -> Duration {
    Duration::from_millis(steps)
}
const NAMES: [&str; 6] = ["a", "b", "c", "d", "e", "f"];

// SplitMix64. Use the high bits also for the link's retry sampler.
struct Random(u64);

impl Random {
    fn sample(&mut self) -> u32 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((x ^ (x >> 31)) >> 32) as u32
    }

    fn pick(&mut self, n: usize) -> usize {
        self.sample() as usize % n
    }

    fn delay(&mut self) -> Duration {
        ms(1 + self.pick(2) as u64)
    }
}

#[derive(Clone, Copy, Debug)]
enum Fault {
    Lose(usize),
    Silence(usize),
    Disconnect(usize),
    Isolate(usize),
    Crash(usize),
    Locator,
    Claim,
}

type Event = (u64, Fault);

struct World {
    discovery: Discovery,
    pairs: Vec<Pair>,
    random: Random,
    // Last successful application delivery per reader.
    reads: Vec<Option<(Owner, Time)>>,
}

impl World {
    fn new(seed: u64) -> Self {
        let n = 3 + seed as usize % 4;
        Self {
            discovery: Discovery::new(n),
            pairs: vec![],
            random: Random(seed),
            reads: vec![None; n],
        }
    }

    fn fault(&mut self, now: Time, fault: Fault) {
        match fault {
            Fault::Lose(i) | Fault::Silence(i) => {
                for pair in &mut self.pairs {
                    if pair.contains(i) {
                        pair.cut(now, i, matches!(fault, Fault::Silence(_)));
                    }
                }
            }
            Fault::Crash(i) => {
                self.discovery.crash(now, i);
                self.reads[i] = None;
                for pair in &mut self.pairs {
                    if pair.contains(i) {
                        pair.restart(now, i, self.discovery.id(i));
                    }
                }
            }
            Fault::Locator => self.discovery.outage(now),
            Fault::Claim => self.discovery.claim(now, &mut self.random),
            Fault::Disconnect(i) => self.discovery.disconnect(now, i),
            Fault::Isolate(i) => self.discovery.isolate(now, i),
        }
    }

    fn binding(&self, reader: usize) -> Option<(usize, Owner)> {
        let d = &self.discovery;
        let name = NAMES[(reader + 1) % self.reads.len()];
        let owner = d.clients[reader].known(name)?;
        let writer = d.slot(owner.process);
        (d.id(writer) == owner.process && d.clients[writer].serving(name) == Some(owner.grant))
            .then(|| (writer, owner.clone()))
    }

    fn connect(&mut self, now: Time) {
        for reader in 0..self.reads.len() {
            if let Some((writer, _)) = self.binding(reader) {
                let mut slots = [reader, writer];
                slots.sort();
                assert_ne!(slots[0], slots[1]);
                if let Some(pair) = self.pairs.iter_mut().find(|p| p.slots == slots) {
                    pair.enabled = true;
                } else {
                    self.pairs
                        .push(Pair::new(slots, slots.map(|i| self.discovery.id(i))));
                }
            }
        }
        for p in &mut self.pairs {
            p.step(now, &mut self.random);
        }
    }

    fn step(&mut self, now: Time) {
        self.discovery.step(now, &mut self.random);
        self.connect(now);
        for reader in 0..self.reads.len() {
            let name = NAMES[(reader + 1) % self.reads.len()];
            if let Some((writer, owner)) = self.binding(reader) {
                let pair = self
                    .pairs
                    .iter_mut()
                    .find(|p| p.contains(reader) && p.contains(writer))
                    .unwrap();
                if self.random.pick(3) == 0
                    || self.reads[reader]
                        .as_ref()
                        .is_none_or(|(last, t)| last != &owner || now.since(*t) >= ms(7))
                {
                    pair.send(now, writer, owner, &mut self.random);
                }
            }
            for pair in &mut self.pairs {
                for owner in pair.arrived(reader) {
                    let client = &mut self.discovery.clients[reader];
                    let update = Delivery::Update(owner.grant.0);
                    let accepted = client.enqueue(now, name, &owner, update);
                    if client.known(name) == Some(&owner) {
                        accepted.unwrap();
                        assert_eq!(client.take(now, name), Some(update));
                        self.reads[reader] = Some((owner, now));
                    } else {
                        assert!(accepted.is_err(), "retired route delivered");
                    }
                }
            }
        }
    }

    // #3608.4–5. Require every name, even after process replacement.
    fn recovered(&self, since: Time) {
        self.discovery.recovered();
        for (reader, read) in self.reads.iter().enumerate() {
            let (writer, owner) = self.binding(reader).expect("missing reader binding");
            let pair = self
                .pairs
                .iter()
                .find(|p| p.contains(reader) && p.contains(writer))
                .unwrap();
            assert!(pair.connected(), "reader has no usable pair");
            assert!(
                read.as_ref()
                    .is_some_and(|(o, t)| *o == owner && *t >= since),
                "no fresh application delivery"
            );
        }
    }
}

// In ms from fault injection: 16 for isolation/restart and old sessions,
// 16 for reconnect, collection, replay and a revoked fresh claim, 24 for
// two sequential challenges and grant recheck, 24 for link expiry, retry
// and the five delayed handshake legs, 16 for application traffic.
const BOUND: u64 = 96;

fn run(seed: u64, events: &[Event]) -> World {
    let mut world = World::new(seed);
    let last = events.last().map_or(0, |e| e.0);
    let mut inputs = events.iter().copied().peekable();
    for step in 0..=last + BOUND {
        let now = Time(ms(step));
        while let Some((_, fault)) = inputs.next_if(|(at, _)| *at == step) {
            world.fault(now, fault);
        }
        world.step(now);
    }
    world.recovered(Time(ms(last)));
    world
}

// Exhaust all shorter subsequences by length. Greedy deletion can get
// stuck at a larger example when two faults mask each other.
fn shortest(events: &[Event], fails: impl Fn(&[Event]) -> bool) -> Vec<Event> {
    for size in 0..events.len() {
        for bits in 0..1usize << events.len() {
            if bits.count_ones() as usize == size {
                let subset: Vec<_> = events
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &e)| (bits & (1 << i) != 0).then_some(e))
                    .collect();
                if fails(&subset) {
                    return subset;
                }
            }
        }
    }
    events.to_vec()
}

fn check(seed: u64, events: &[Event]) {
    replay(seed, events, |seed, trace| {
        run(seed, trace);
    });
}

fn replay(seed: u64, events: &[Event], scenario: fn(u64, &[Event])) {
    let failure = |trace: &[Event]| {
        std::panic::catch_unwind(|| scenario(seed, trace))
            .err()
            .map(|e| {
                let message = e
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| e.downcast_ref::<&str>().copied())
                    .unwrap_or("panic");
                message.lines().next().unwrap_or_default().to_owned()
            })
    };
    if let Some(reason) = failure(events) {
        let minimal = shortest(events, |trace| failure(trace).as_ref() == Some(&reason));
        panic!("seed {seed}, shortest events {minimal:?}, {reason}");
    }
}

fn simulate(seed: u64) {
    let mut rng = Random(!seed);
    let n = 3 + seed as usize % 4;
    let mut events = vec![
        (0, Fault::Claim),
        (0, Fault::Isolate(0)),
        (0, Fault::Lose(rng.pick(n))),
        (0, Fault::Silence(rng.pick(n))),
        (0, Fault::Disconnect(rng.pick(n))),
        (0, Fault::Crash(rng.pick(n))),
        (0, Fault::Locator),
        (0, Fault::Crash(rng.pick(n))),
        (0, Fault::Locator),
    ];
    for (at, _) in &mut events {
        *at = 1 + rng.pick(64) as u64;
    }
    events.sort_by_key(|e| e.0);
    check(seed, &events);
}

// #3608.3. With no other faults a rival must lose to an answer at
// the deadline, and win if both direct checks go into silence.
#[test]
fn contest_with_and_without_an_answer() {
    let contest = [(24, Fault::Isolate(0)), (24, Fault::Claim)];
    for events in [&contest[..], &contest[1..]] {
        replay(0, events, |seed, trace| {
            let world = run(seed, trace);
            if trace.iter().any(|(_, f)| matches!(f, Fault::Claim)) {
                world
                    .discovery
                    .contest(trace.iter().any(|(_, f)| matches!(f, Fault::Isolate(_))));
            }
        });
    }
}

// #3608.4. Every reader consumes fresh bytes during the outage itself.
// Check exact paths and grants until all watches have been replayed.
#[test]
fn uninterrupted_service_without_discovery() {
    replay(3, &[(24, Fault::Locator)], |seed, events| {
        let mut w = World::new(seed);
        for step in 0..24 {
            w.step(Time(ms(step)));
        }
        w.recovered(Time::default());
        let paths: Vec<_> = w.pairs.iter().map(Pair::path).collect();
        let routes: Vec<_> = (0..w.reads.len()).map(|i| w.binding(i).unwrap()).collect();
        for step in 24..=24 + BOUND {
            let now = Time(ms(step));
            if let Some(&(at, f)) = events.first()
                && step == at
            {
                w.fault(now, f);
            }
            w.step(now);
            assert!(w.pairs.iter().map(Pair::path).eq(paths.iter().copied()));
            for (i, route) in routes.iter().enumerate() {
                assert_eq!(w.binding(i).as_ref(), Some(route));
                if step == 35 && !events.is_empty() {
                    assert!(!w.discovery.clients[i].connected());
                    assert!(
                        w.reads[i].as_ref().unwrap().1 >= Time(ms(26)),
                        "service stalled during locator loss"
                    );
                }
            }
        }
        w.recovered(Time(ms(36)));
    });
}

#[test]
fn shortest_keeps_absolute_times_and_escapes_a_local_minimum() {
    let events = [(2, Fault::Claim), (3, Fault::Locator), (7, Fault::Crash(0))];
    // Deleting the first input first would leave an irreducible pair.
    let result = shortest(&events, |trace| {
        trace.iter().any(|(_, f)| matches!(f, Fault::Claim)) || trace.len() == 2
    });
    assert!(matches!(result.as_slice(), [(2, Fault::Claim)]));
}

#[test]
fn fixed_worlds() {
    for seed in 0..128 {
        simulate(seed);
    }
}

#[test]
fn crash_at_every_step() {
    // Sweep from cold start through collection, discovery, simultaneous
    // dials, application traffic, a contest and its resolution.
    for step in 0..=42 {
        for fault in [Fault::Locator, Fault::Crash(0), Fault::Crash(1)] {
            let mut events = [(22, Fault::Claim), (step, fault)];
            events.sort_by_key(|e| e.0);
            check(7, &events);
        }
    }
}

#[test]
#[ignore = "100,000 worlds, run with cargo test --release -p hgl_net --test world_names -- --ignored"]
fn long_worlds() {
    for seed in 0..100_000 {
        simulate(seed);
    }
}
