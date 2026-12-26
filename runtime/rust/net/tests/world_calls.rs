//! #3617, #3532.6. Two callers on one feed binding, above the value codec.
//! Replay with HGL_CALL_SEED=<decimal> cargo test -p hgl_net --test world_calls.
//! Time, block boundaries and delivery order are all inputs to the test.

use hgl_net::codec::{Event, Mode, Reader, Scalar, Schema, Source, Target, Type, Writer};
use hgl_net::feed::{Binding, Bytes, Calls, Completion, Message, Request, Settings};
use hgl_net::{ChannelId, Error, Grant, ProcessId, SessionId, Time};
use std::collections::BTreeMap;
use std::time::Duration;

const SLOTS: usize = 4;

#[derive(Clone, Copy)]
struct Number(i64);

impl Source for Number {
    fn scalar(&self) -> Result<Scalar<'_>, Error> {
        Ok(Scalar::I64(self.0))
    }
}

#[derive(Default)]
struct Decoded(Option<i64>);

impl Target for Decoded {
    fn event(&mut self, event: Event<'_>) -> Result<(), Error> {
        match event {
            Event::Begin(Type::I64, Mode::Value) | Event::End => {}
            Event::Scalar(Scalar::I64(n)) if self.0.is_none() => self.0 = Some(n),
            _ => return Err(Error::Malformed("expected one integer")),
        }
        Ok(())
    }
}

fn encode(schema: &Schema<'_>, n: i64) -> Bytes {
    let mut writer = Writer::new(schema);
    writer.start(Number(n));
    let mut bytes = [0; 8];
    let progress = writer.write(&mut bytes).unwrap();
    assert!(progress.done && progress.used == bytes.len());
    bytes.into()
}

fn decode(schema: &Schema<'_>, bytes: &[u8]) -> i64 {
    let mut reader = Reader::new(schema, Mode::Value);
    let mut target = Decoded::default();
    let progress = reader.read(bytes, &mut target).unwrap();
    assert_eq!(progress.used, bytes.len());
    reader.finish().unwrap();
    target.0.unwrap()
}

// Only complete messages reach Calls. A cut drops the rest of a block
// in flight and the owner discards the unfinished assembly on loss.
fn transfer(mut message: Message, width: usize, cut: Option<usize>) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut block = [0; 6];
    loop {
        let (n, done) = message.fill(&mut block[..width]);
        assert!(n > 0);
        if cut == Some(bytes.len()) {
            assert!(n >= 2);
            bytes.extend_from_slice(&block[..n / 2]);
            return None;
        }
        bytes.extend_from_slice(&block[..n]);
        if done {
            assert!(cut.is_none());
            return Some(bytes);
        }
        assert_eq!(n, width);
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Pending,
    Answer(i64),
    Error(i64),
    Cancelled,
    Timeout,
    Lost,
}

// The oracle stores typed results by (binding, caller, number). It has no
// wire tags or queue order. CSVC-17 permits either waiting response first.
struct Round<'a> {
    schema: &'a Schema<'a>,
    binding: Binding,
    ends: [Calls; 2],
    expected: [BTreeMap<u64, Outcome>; 2],
    late: Vec<(usize, Vec<u8>)>,
    width: usize,
    start: Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Ask(u64),
    Full,
    Stale,
    Prepare(u64, bool),
    Cancel(u64),
    Reply(u64),
    Expire { deferred: Option<u64> },
    Consume,
    Last { acted: bool, cut: Option<usize> },
    Lose,
    Drain,
}

impl<'a> Round<'a> {
    fn new(schema: &'a Schema<'a>, channel: u64, width: usize) -> Self {
        let binding = Binding {
            provider: ProcessId(1),
            grant: Grant(1),
            session: SessionId(1),
            channel: ChannelId(channel),
        };
        let settings = Settings {
            calls: SLOTS,
            ..Settings::default()
        };
        Self {
            schema,
            binding,
            ends: std::array::from_fn(|_| Calls::new(settings, binding)),
            expected: Default::default(),
            late: vec![],
            width,
            start: Time(Duration::from_millis(channel * 20)),
        }
    }

    fn question(&self, side: usize, n: u64) -> i64 {
        (self.binding.channel.0 * 100 + side as u64 * 10 + n) as i64
    }

    fn deliver(&mut self, at: Time, side: usize, n: u64, bytes: &[u8]) {
        let service = &mut self.ends[1 - side];
        let Some(Request::Ask { number, body }) = service.receive(at, self.binding, bytes).unwrap()
        else {
            panic!("missing service request");
        };
        assert_eq!(number, n);
        assert_eq!(service.receive(at, self.binding, bytes), Ok(None));
        assert_eq!(decode(self.schema, &body), self.question(side, n));
    }

    fn consume(&mut self, side: usize) {
        let (n, actual) = match self.ends[side].poll().expect("missing terminal event") {
            Completion::Answer(n, body) => (n, Outcome::Answer(decode(self.schema, &body))),
            Completion::Error(n, body) => (n, Outcome::Error(decode(self.schema, &body))),
            Completion::Cancelled(n) => (n, Outcome::Cancelled),
            Completion::Timeout(n) => (n, Outcome::Timeout),
            Completion::Lost(unknown) => (unknown.number, Outcome::Lost),
        };
        assert_eq!(self.expected[side].remove(&n), Some(actual), "call {n}");
    }

    fn full(&mut self, side: usize, now: Time) {
        let body = encode(self.schema, 0);
        assert!(matches!(
            self.ends[side].ask(now, body),
            Err(Error::TooLong { .. })
        ));
    }

    // Return None when deleting a step during minimization removed a prerequisite.
    fn play(&mut self, steps: &[(usize, Step)], old: Option<&Self>) -> Option<()> {
        let mut replies = BTreeMap::new();
        let mut served = [0; 2];
        let mut lost = [false; 2];
        let due = self.start.after(Duration::from_millis(5));
        let later = due.after(Duration::from_millis(1));
        let mut now = self.start;
        let width = self.width;
        let wire = |message| transfer(message, width, None).unwrap();
        for &(side, step) in steps {
            let peer = 1 - side;
            match step {
                Step::Ask(n) => {
                    (served[side] + 1 == n).then_some(())?;
                    let body = encode(self.schema, self.question(side, n));
                    let (number, message) = self.ends[side].ask(now, body).unwrap();
                    assert_eq!(number, n);
                    self.expected[side].insert(n, Outcome::Pending);
                    let bytes = wire(message);
                    self.deliver(now, side, n, &bytes);
                    served[side] = n;
                    if n == 1 {
                        self.late.push((peer, bytes));
                    }
                }
                Step::Full => {
                    (self.expected[side].len() == SLOTS).then_some(())?;
                    self.full(side, now);
                }
                Step::Stale => {
                    let old = old?;
                    (served == [1, 1]).then_some(())?;
                    for (to, bytes) in &old.late {
                        if *to == side {
                            assert!(self.ends[side].receive(now, old.binding, bytes).is_err());
                        }
                    }
                    self.ends[side].lost(now, old.binding);
                    assert_eq!(self.ends[side].poll(), None);
                }
                Step::Prepare(n, error) => {
                    (served[side] >= n).then_some(())?;
                    let value = self.question(side, n) + 1000;
                    let result = if error {
                        Err(encode(self.schema, -value))
                    } else {
                        Ok(encode(self.schema, value))
                    };
                    let bytes = wire(self.ends[peer].answer(now, n, result).unwrap());
                    if n == 1 {
                        self.late.push((side, bytes.clone()));
                    }
                    replies.insert((side, n), (bytes, error));
                }
                // CSVC-25,26,35. At the original deadline cancellation wins
                // over a reply already in flight, and a reply beats expiry.
                Step::Cancel(n) => {
                    now = due;
                    replies.get(&(side, n))?;
                    let bytes = wire(self.ends[side].cancel(now, n).unwrap());
                    assert_eq!(self.ends[peer].receive(now, self.binding, &bytes), Ok(None));
                    self.expected[side].insert(n, Outcome::Cancelled);
                    if n == 1 {
                        self.late.push((peer, bytes));
                    }
                }
                Step::Reply(n) => {
                    now = now.max(due);
                    let (bytes, error) = replies.remove(&(side, n))?;
                    for _ in 0..2 {
                        assert_eq!(self.ends[side].receive(now, self.binding, &bytes), Ok(None));
                    }
                    let value = self.question(side, n) + 1000;
                    let slot = self.expected[side].get_mut(&n)?;
                    if *slot == Outcome::Pending {
                        *slot = if error {
                            Outcome::Error(-value)
                        } else {
                            Outcome::Answer(value)
                        };
                    }
                }
                Step::Expire { deferred } => {
                    now = due;
                    for n in 1..=served[side] {
                        if deferred == Some(n) {
                            continue;
                        }
                        let slot = self.expected[side].get_mut(&n)?;
                        let cancel = self.ends[side].timeout(now, n);
                        if *slot == Outcome::Pending {
                            let bytes = wire(cancel.unwrap());
                            // A prepared answer already retired the work at the service.
                            let expected =
                                (!replies.contains_key(&(side, n))).then_some(Request::Cancel(n));
                            assert_eq!(
                                self.ends[peer].receive(now, self.binding, &bytes),
                                Ok(expected)
                            );
                            assert_eq!(
                                self.ends[peer].receive(now, self.binding, &bytes),
                                Ok(None)
                            );
                            *slot = Outcome::Timeout;
                        } else {
                            assert!(cancel.is_none());
                        }
                    }
                }
                Step::Consume => {
                    now = later;
                    (self.expected[side].len() == SLOTS
                        && self.expected[side].values().any(|v| *v != Outcome::Pending))
                    .then_some(())?;
                    self.consume(side);
                }
                Step::Last { acted, cut } => {
                    now = later;
                    (served[side] == 4 && self.expected[side].len() == SLOTS - 1).then_some(())?;
                    let value = self.question(side, 5);
                    let (n, ask) = self.ends[side]
                        .ask(now, encode(self.schema, value))
                        .unwrap();
                    assert_eq!(n, 5);
                    self.expected[side].insert(5, Outcome::Pending);
                    self.full(side, now);
                    let message = if acted {
                        self.deliver(now, side, 5, &wire(ask));
                        let answer = Ok(encode(self.schema, value + 1000));
                        self.ends[peer].answer(now, 5, answer).unwrap()
                    } else {
                        ask
                    };
                    // The other message remains unsent when the channel breaks.
                    if cut.is_some() {
                        assert!(transfer(message, self.width, cut).is_none());
                    }
                }
                Step::Lose => {
                    now = later;
                    for _ in 0..2 {
                        self.ends[side].lost(now, self.binding);
                    }
                    for slot in self.expected[side].values_mut() {
                        if *slot == Outcome::Pending {
                            *slot = Outcome::Lost;
                        }
                    }
                    lost[side] = true;
                }
                Step::Drain => {
                    lost[side].then_some(())?;
                    now = later.after(Duration::from_millis(5));
                    for n in 1..=5 {
                        assert!(self.ends[side].timeout(now, n).is_none());
                    }
                    while !self.expected[side].is_empty() {
                        self.consume(side);
                    }
                    assert_eq!(self.ends[side].poll(), None);
                    // #3532.6. Free every slot so capacity cannot mask an open binding.
                    assert!(matches!(
                        self.ends[side].ask(now, encode(self.schema, 0)),
                        Err(Error::Unexpected(_))
                    ));
                }
            }
        }
        Some(())
    }
}

// Each round has two successful deliveries (a value and an application
// error), a cancelled in-flight reply, a timeout and one unresolved ask
// per caller. Switch the cancelled number so stale #1 meets a live #1.
struct Seed(u64);

impl Seed {
    fn pick(&mut self, count: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1);
        (self.0 >> 32) as usize % count
    }

    fn both(&mut self) -> [usize; 2] {
        let first = self.pick(2);
        [first, 1 - first]
    }

    fn schedule(&mut self, channel: u64, width: usize) -> Vec<(usize, Step)> {
        use Step::*;
        let mut steps = vec![];
        let cancel = if channel % 2 == 1 { 1 } else { 2 };
        let other = 3 - cancel;
        for n in 1..=4 {
            for side in self.both() {
                steps.push((side, Ask(n)));
            }
            if n == 1 && channel > 1 {
                for side in self.both() {
                    steps.push((side, Stale));
                }
            }
        }
        // This side gets an error for #3 and a value on a longer deadline.
        let deferred = self.pick(2);
        for side in self.both() {
            steps.push((side, Full));
            for n in [3, 2, 1] {
                steps.push((side, Prepare(n, (side == deferred) == (n == 3))));
            }
        }
        for side in self.both() {
            steps.push((side, Cancel(cancel)));
        }
        // Keep the two winning replies in reverse request order. Vary
        // where the late reply races them, and interleave the two callers.
        let mut arrivals = [[3, other, cancel]; 2];
        for order in &mut arrivals {
            order[self.pick(3)..].rotate_right(1);
        }
        for (a, b) in arrivals[0].into_iter().zip(arrivals[1]) {
            for side in self.both() {
                let n = [a, b][side];
                if side != deferred || n != other {
                    steps.push((side, Reply(n)));
                }
            }
        }
        for side in self.both() {
            steps.push((
                side,
                Expire {
                    deferred: (side == deferred).then_some(other),
                },
            ));
        }
        for step in [Full, Consume] {
            for side in self.both() {
                steps.push((side, step));
            }
        }
        // No poll between accepting this value and breaking the channel.
        steps.push((deferred, Reply(other)));
        // One peer did the work. The other never saw the question.
        // Cut either a reply or a question after at least one whole block.
        let acted = self.pick(2);
        let [first, second] = self.both();
        steps.push((
            first,
            Last {
                acted: acted == first,
                cut: None,
            },
        ));
        steps.push((
            second,
            Last {
                acted: acted == second,
                cut: Some((1 + self.pick(3)) * width),
            },
        ));
        for step in [Lose, Drain] {
            for side in self.both() {
                steps.push((side, step));
            }
        }
        steps
    }
}

fn run(seed: u64) {
    let schema = Schema::new(Type::I64, &[], Default::default()).unwrap();
    let mut rng = Seed(seed);
    let mut old = None;
    for channel in 1..=3 {
        let width = 2 + rng.pick(5);
        let mut steps = rng.schedule(channel, width);
        let replay = |steps: &[_]| {
            // Only completed rounds escape. Each retry gets two fresh endpoints.
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let mut round = Round::new(&schema, channel, width);
                round.play(steps, old.as_ref())?;
                Some(round)
            }))
        };
        match replay(&steps) {
            Ok(Some(round)) => old = Some(round),
            Ok(None) => panic!("invalid schedule seed={seed} channel={channel} {steps:?}"),
            Err(failure) => {
                // Hold previous traffic fixed. Remove one event at a time
                // until no deletion reproduces the original failure.
                let why = |e: &Box<dyn std::any::Any + Send>| {
                    e.downcast_ref::<String>()
                        .cloned()
                        .or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string()))
                };
                let mut i = 0;
                while i < steps.len() {
                    let step = steps.remove(i);
                    if replay(&steps).is_err_and(|e| why(&e) == why(&failure)) {
                        i = 0;
                    } else {
                        steps.insert(i, step);
                        i += 1;
                    }
                }
                panic!(
                    "HGL_CALL_SEED={seed} channel={channel} width={width} minimized={steps:?} {:?}",
                    why(&failure)
                );
            }
        }
    }
}

#[test]
fn calls_in_both_directions_across_loss() {
    if let Ok(seed) = std::env::var("HGL_CALL_SEED") {
        run(seed.parse().unwrap());
    } else {
        for seed in [0, 1, 2, 3, 17, 25, 26, 35, 3532, 3617, 65535, u64::MAX] {
            run(seed);
        }
    }
}

#[test]
#[ignore = "100,000 scripted schedules"]
fn long_run() {
    for seed in 0..100_000 {
        run(seed);
    }
}
