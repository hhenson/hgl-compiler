//! World B (#3609, hgl_std#127). Two subscriptions and an image share a
//! session. The only clock is advanced by the script. The last drain is
//! part of every replay, including the search for a shortest failing trace.
#[path = "world_data/book.rs"]
mod book;
#[path = "world_data/fair.rs"]
mod fair;
#[path = "world_data/pipe.rs"]
mod pipe;
#[path = "world_data/selection.rs"]
mod selection;
#[path = "world_data/values.rs"]
mod values;

use book::Book;
use hgl_net::{
    ChannelId, Error, SessionId, Time,
    feed::{self, Reason},
    mux::Event,
};
use pipe::Pipe;
use selection::Selection;
use std::time::Duration;
use values::Prices;

const WINDOW: u32 = 192;

struct World {
    now: Time,
    session: SessionId,
    forward: Pipe,
    back: Pipe,
    prices: Prices,
    feeds: [Selection; 2],
    book: Book,
    image: ChannelId,
    abort: Option<Reason>,
}

impl World {
    fn new(limits: feed::Settings) -> Self {
        let session = SessionId(1);
        let now = Time::default();
        let mut forward = Pipe::new(session, true, WINDOW);
        let mut back = Pipe::new(session, false, WINDOW);
        let ids = forward.open(&mut back, now, 3, true);
        let mut world = Self {
            now,
            session,
            forward,
            back,
            prices: [0; 2],
            feeds: [
                Selection::new(now, session, ids[0], feed::Settings::default()),
                Selection::new(now, session, ids[1], limits),
            ],
            book: Book::new(),
            image: ids[2],
            abort: None,
        };
        world.join();
        world
    }

    fn join(&mut self) {
        for feed in &mut self.feeds {
            feed.join(self.now, self.session, feed.channel(), self.prices);
        }
        self.book.connect(self.now);
        self.reverse(usize::MAX);
        self.check_limits(None);
    }

    fn check_limits(&mut self, reason: Option<Reason>) {
        self.feeds[0].check_limit(self.now, &mut self.forward.mux, None);
        self.feeds[1].check_limit(self.now, &mut self.forward.mux, reason);
        self.abort = reason;
    }

    fn publish(&mut self, mask: u8, value: i64) {
        for (i, slot) in self.prices.iter_mut().enumerate() {
            if mask & (1 << i) != 0 {
                *slot = value + i as i64;
            }
        }
        for feed in &mut self.feeds {
            feed.publish(self.now, self.prices, mask);
        }
    }

    fn reverse(&mut self, limit: usize) -> bool {
        let now = self.now;
        for feed in &mut self.feeds {
            feed.consume(now, &mut self.back.mux);
        }
        self.back
            .submit(now, |id, out| selection(&mut self.feeds, id).control(out));
        let records = self.back.read(now, limit);
        let quiet = records.is_empty();
        for bytes in records {
            match self.forward.mux.receive(now, &bytes).unwrap() {
                Event::Data(id, data) => {
                    selection(&mut self.feeds, id).receive(now, data);
                    self.forward.mux.taken(now, id, data.len()).unwrap();
                }
                Event::Credit(_) => {}
                Event::Granted(id) => {
                    assert_eq!(id, self.image);
                    self.forward.mux.ready(now, id).unwrap();
                }
                Event::Released(id) => {
                    assert_eq!(id, self.image);
                    self.book.released();
                }
                Event::Closed(id) => assert_eq!(id, self.feeds[1].channel()),
                other => panic!("unexpected reverse event {other:?}"),
            }
        }
        quiet
    }

    fn step(&mut self, forward: usize, back: usize) -> bool {
        let now = self.now;
        self.book.offer(now, &mut self.forward.mux, self.image);
        self.forward.submit(now, |id, out| {
            if id == self.image {
                self.book.fill(out)
            } else {
                selection(&mut self.feeds, id).fill(out)
            }
        });
        let records = self.forward.read(now, forward);
        let quiet = records.is_empty();
        for bytes in records {
            let event = self.back.mux.receive(now, &bytes).unwrap();
            match event {
                Event::Offered(id, _) => assert_eq!(id, self.image),
                Event::Data(id, data) if id != self.image => {
                    selection(&mut self.feeds, id).data(now, data)
                }
                Event::Data(id, data) | Event::Last(id, data) => {
                    assert_eq!(id, self.image);
                    let last = matches!(event, Event::Last(..));
                    self.book.data(now, data, last);
                    self.back.mux.taken(now, id, data.len()).unwrap();
                    if last {
                        self.back.mux.release(now, id).unwrap();
                    }
                }
                Event::Aborted(id, payload) => {
                    assert_eq!(id, self.feeds[1].channel());
                    self.feeds[1].end(now, Some(payload), self.abort.take().unwrap());
                }
                Event::Credit(_) => {}
                other => panic!("unexpected forward event {other:?}"),
            }
        }
        self.book.check(now);
        self.reverse(back) && quiet && self.forward.idle() && self.back.idle()
    }

    fn drain(&mut self) {
        // At most eight keys, two waiting deltas and sixteen script inputs.
        for _ in 0..128 {
            if self.step(usize::MAX, usize::MAX) {
                self.feeds[0].caught_up();
                if !self.feeds[1].paused {
                    self.feeds[1].caught_up();
                }
                assert!(self.abort.is_none());
                self.book.caught_up();
                return;
            }
        }
        panic!("no progress after stalls ended");
    }

    fn loss(&mut self, gap: bool, offline: i64) {
        let now = self.now;
        if gap {
            // Drop a whole record between serials. No explicit loss signal
            // until the receiver itself detects the hole (#3530.1).
            self.drain();
            self.publish(3, offline - 1);
            self.check_limits(None);
            self.forward
                .submit(now, |id, out| selection(&mut self.feeds, id).fill(out));
            let records = self.forward.read(now, usize::MAX);
            assert_eq!(records.len(), 2);
            assert!(matches!(
                self.back.mux.receive(now, &records[1]),
                Err(Error::Unexpected(_))
            ));
        }
        for pipe in [&mut self.forward, &mut self.back] {
            let mut ends = Vec::new();
            pipe.mux.broken(now, &Reason::Lost, |id, _| ends.push(id));
            assert_eq!(
                ends,
                [self.feeds[0].channel(), self.feeds[1].channel(), self.image]
            );
            assert_eq!(pipe.mux.queued(), 0);
        }
        for feed in &mut self.feeds {
            feed.end(now, None, Reason::Lost);
        }
        self.book.lost(now);
        self.publish(3, offline);
        self.book.edit(now, &[(0, None), (7, Some(offline))]);
        self.session.0 += 1;
        self.forward = Pipe::new(self.session, true, WINDOW);
        self.back = Pipe::new(self.session, false, WINDOW);
        let ids = self.forward.open(&mut self.back, now, 3, true);
        assert_eq!(ids[2], self.image);
        self.join();
    }
}

fn selection(feeds: &mut [Selection], id: ChannelId) -> &mut Selection {
    feeds.iter_mut().find(|f| f.channel() == id).unwrap()
}

#[derive(Clone, Copy, Debug)]
enum Action {
    Write {
        mask: u8,
        key: i64,
        remove: bool,
        value: i64,
    },
    Read(usize, usize),
    Drain,
    Break {
        gap: bool,
        offline: i64,
    },
    Stale(bool),
}

fn data(actions: &[Action]) {
    let mut world = World::new(feed::Settings::default());
    world
        .book
        .edit(world.now, &[(0, Some(10)), (1, Some(11)), (2, Some(12))]);
    for &action in actions {
        world.now = world.now.after(Duration::from_millis(1));
        match action {
            Action::Write {
                mask,
                key,
                remove,
                value,
            } => {
                world.publish(mask, value);
                let edits = [
                    (key, (!remove).then_some(value)),
                    ((key + 1) % 7, Some(-value)),
                ];
                world
                    .book
                    .edit(world.now, &edits[..if mask == 3 { 2 } else { 1 }]);
                world.check_limits(None);
            }
            Action::Read(f, b) => {
                world.step(f, b);
            }
            Action::Drain => world.drain(),
            Action::Break { gap, offline } => world.loss(gap, offline),
            Action::Stale(stale) => {
                world.drain();
                world.book.freshness(world.now, stale);
                world.drain();
            }
        }
    }
    world.drain();
}

// #3532.3. Keep outstanding work below all three limits, resume once,
// then stop the second graph. Credit and receipts stop only on its channel.
#[derive(Clone, Copy, Debug)]
enum Lag {
    Publish(u8),
    Wait(u64),
    Resume,
}

fn pressure(limits: feed::Settings, actions: &[Lag]) {
    let mut world = World::new(limits);
    world.drain();
    world.feeds[1].paused = true;
    let mut count = 0;
    let mut bytes = 0;
    let mut first = None;
    let mut dropped = None;
    for (i, action) in actions.iter().enumerate() {
        match *action {
            Lag::Publish(mask) => {
                world.publish(mask, i as i64 + 1);
                world.book.edit(world.now, &[(0, Some(i as i64))]);
                if dropped.is_none() {
                    first.get_or_insert(world.now);
                    count += 1;
                    // 5-byte feed record plus list terminator and, per
                    // changed slot, the marker, index and i64 (#3531).
                    bytes += 6 + 13 * mask.count_ones() as usize;
                }
            }
            Lag::Wait(ms) => world.now = world.now.after(Duration::from_millis(ms)),
            Lag::Resume if dropped.is_none() => {
                world.feeds[1].paused = false;
                world.drain();
                world.feeds[1].paused = true;
                count = 0;
                bytes = 0;
                first = None;
            }
            Lag::Resume => {}
        }
        let reason = if first.is_some_and(|at| world.now.since(at) >= limits.age) {
            Some(Reason::Age)
        } else if count >= limits.cycles {
            Some(Reason::Cycles)
        } else if bytes >= limits.bytes {
            Some(Reason::Bytes)
        } else {
            None
        };
        world.check_limits(if dropped.is_none() { reason } else { None });
        dropped = dropped.or(reason);
        world.drain();
        assert_eq!(world.feeds[1].broken, dropped);
        if dropped.is_none() {
            assert!(count < limits.cycles && bytes < limits.bytes);
        }
    }
}

struct Random(u64);

impl Random {
    // SplitMix64. Each trace stores its random choices before replay.
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((x ^ (x >> 31)) % n as u64) as usize
    }
}

// Bounded scripts make an exact search feasible. Enumerate subsequences
// by length, preserving their order. A greedy deletion can miss a shorter
// reproducer when dropping any one of several events hides the fault.
fn shortest<T: Copy>(trace: &[T], mut fails: impl FnMut(&[T]) -> bool) -> Vec<T> {
    for len in 0..trace.len() {
        for mask in 0..1_u32 << trace.len() {
            if mask.count_ones() as usize != len {
                continue;
            }
            let candidate: Vec<_> = trace
                .iter()
                .enumerate()
                .filter_map(|(i, &event)| (mask & (1 << i) != 0).then_some(event))
                .collect();
            if fails(&candidate) {
                return candidate;
            }
        }
    }
    trace.to_vec()
}

#[derive(Default)]
struct Failure {
    site: Option<String>,
    report: String,
}

// catch_unwind returns the payload alone. Only the panic hook sees the
// file, line and column. The hook is shared by the test binary, so capture
// only inside a replay on this test's thread and forward other panics.
fn failure(run: impl FnOnce() + std::panic::UnwindSafe) -> Option<Failure> {
    thread_local! {
        static REPLAY: std::cell::Cell<Option<Failure>> = const { std::cell::Cell::new(None) };
    }
    static INSTALL: std::sync::Once = std::sync::Once::new();
    INSTALL.call_once(|| {
        let previous = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if REPLAY.take().is_some() {
                REPLAY.set(Some(Failure {
                    site: info.location().map(ToString::to_string),
                    report: info.to_string(),
                }));
            } else {
                previous(info);
            }
        }));
    });
    let outer = REPLAY.replace(Some(Failure::default()));
    let result = std::panic::catch_unwind(run);
    let captured = REPLAY.replace(outer);
    result.err().and(captured)
}

fn check<T: Copy + std::fmt::Debug + std::panic::RefUnwindSafe>(
    seed: u64,
    name: &str,
    trace: &[T],
    run: impl Fn(&[T]) + std::panic::RefUnwindSafe,
) {
    if let Some(mut fault) = failure(|| run(trace)) {
        let minimal = shortest(trace, |candidate| {
            if let Some(replay) = failure(|| run(candidate))
                && replay.site.is_some()
                && replay.site == fault.site
            {
                fault = replay;
                return true;
            }
            false
        });
        panic!(
            "{name} seed={seed}, shortest events={minimal:?}\n{}",
            fault.report
        );
    }
}

fn run(seed: u64) {
    let mut rng = Random(seed);
    let mut actions = Vec::new();
    for i in 1..=14 {
        actions.push(match rng.below(16) {
            0 => Action::Break {
                gap: rng.below(2) == 0,
                offline: 100 + i,
            },
            1 => Action::Stale(rng.below(2) == 0),
            2 => Action::Drain,
            3..=5 => Action::Read(rng.below(260), rng.below(190)),
            6 => Action::Read(0, 0),
            7 => Action::Read(usize::MAX, usize::MAX),
            _ => Action::Write {
                mask: 1 + rng.below(3) as u8,
                key: rng.below(7) as i64,
                remove: rng.below(3) == 0,
                value: i,
            },
        });
    }
    check(seed, "data", &actions, data);

    let mut limits = feed::Settings {
        age: Duration::from_millis(10),
        ..Default::default()
    };
    match rng.below(3) {
        0 => limits.cycles = 3 + rng.below(7),
        1 => limits.bytes = 65 + rng.below(100),
        _ => {}
    }
    let mut lag = vec![Lag::Publish(1), Lag::Publish(3), Lag::Resume];
    for _ in 0..9 {
        lag.push(Lag::Publish(1 + rng.below(3) as u8));
    }
    lag.extend([Lag::Wait(9), Lag::Wait(1), Lag::Publish(3)]);
    check(seed, "pressure", &lag, |trace| pressure(limits, trace));
    let bulk = 2 + rng.below(3);
    let size = 6 * pipe::PAYLOAD + rng.below(8 * pipe::PAYLOAD);
    let cuts: Vec<_> = (0..8).map(|_| rng.below(420)).collect();
    check(seed, "fair", &cuts, |reads| fair::race(bulk, size, reads));
}

#[test]
fn fixed_seeds() {
    for seed in 0..128 {
        run(seed);
    }
}

#[test]
#[ignore = "100,000 simulated sessions (#3609)"]
fn long_run() {
    for seed in 0..100_000 {
        run(seed);
    }
}

// An add cancels while its grant travels back. Next a multi-block delta
// freezes, another change waits, then a partial reload loses its tail.
#[test]
fn waiting_edits_and_interrupted_reload() {
    use Action::*;
    check(0, "overlapping image offers", &[0, 1, 11], book::overflow);
    let turn = Read(usize::MAX, usize::MAX);
    let put = |key, value| Write {
        mask: 3,
        key,
        value,
        remove: false,
    };
    check(
        0,
        "offered edits",
        &[
            Drain,
            Write {
                mask: 1,
                key: 5,
                value: 3,
                remove: false,
            },
            Read(usize::MAX, 1),
            Write {
                mask: 1,
                key: 5,
                value: 4,
                remove: true,
            },
            Drain,
            put(0, 11),
            put(2, 12),
            put(4, 13),
            put(6, 14),
            turn,
            Read(130, 1),
            put(1, 15),
        ],
        data,
    );
    check(
        0,
        "interrupted reload",
        &[
            Drain,
            Stale(true),
            Break {
                gap: false,
                offline: 18,
            },
            turn,
            turn,
            turn,
            turn,
            turn,
            turn,
            Read(1, 0),
            Break {
                gap: false,
                offline: 19,
            },
            Stale(false),
        ],
        data,
    );
}

#[test]
fn reduction_finds_a_shorter_failure_than_greedy_deletion() {
    let shortest = shortest(&[1, 2, 3, 4], |events| {
        events.contains(&1) || events == [2, 3, 4]
    });
    assert_eq!(shortest, [1]);
}

#[test]
fn reduction_preserves_the_assertion_site() {
    // #3609, review 14507. The first site can even produce the same
    // operands as the original failure. The second site needs two events.
    let panic = std::panic::catch_unwind(|| {
        check(42, "control", &[1, 2, 3], |events| {
            if events == [1] {
                assert_eq!(events[0] + 2, 0);
            }
            if events.starts_with(&[1, 2]) {
                assert_eq!(events.len(), 0);
            }
        });
    })
    .unwrap_err();
    let report = panic.downcast_ref::<String>().unwrap();
    assert!(
        report.contains("control seed=42, shortest events=[1, 2]"),
        "{report}"
    );
    assert!(report.contains("left: 2"), "{report}");
}
