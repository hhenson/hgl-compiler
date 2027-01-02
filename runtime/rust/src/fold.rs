//! The tree `reduce` over a dictionary whose function is a graph or a node (RED-2,
//! RED-3, RED-9). Each step is a frame of one plan, as a member of a `map` is.
//!
//! ```text
//! slots of the dictionary   0   1   2   3   4
//! level 0                   pair 0  pair 1  pair 2
//! level 1                       pair 0      pair 1
//! level 2                             pair 0          --> the result
//! ```
//!
//! The leaves are the slots of the dictionary, so a key that comes or goes moves no
//! other (`dynamic-children.md` 4). A pair has a step while both its sides have a
//! value, and else passes on the side that has one. What a pair gives lies here with
//! its stamp. So the step above reads it in place, as it reads an entry of the
//! dictionary at the lowest level.
//!
//! When the host is due it gathers which pairs have something new: a leaf, a wake of
//! a step, or a connection around that the steps read. It then goes from the lowest
//! level up, so a step runs after those whose result it takes. A change visits one
//! pair on each level.
//!
//! [`ReduceStep`](crate::ReduceStep) is for a function of ordinary values, which needs
//! no frame.

use std::sync::Arc;

use crate::failure::{Failure, Step};
use crate::flow::{Flow, Job};
use crate::graph::{self, Walked};
use crate::hints::{Hint, Hints};
use crate::keep::After;
use crate::memory::{Called, FrameMut, Link, Lower, Node, Off, Out, Slab, Stamped, Stored, Wakes};
use crate::outer::{Divided, GONE, MOST_SPLITS, Splits, Tell, Up};
use crate::piece::{Cx, NodeDesc};
use crate::plan::Plan;
use crate::sched::{InstanceId, Shared};
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::table::slots::Seen;
use crate::views::{In, NEVER, News, Time};
use crate::wakes::Found;

/// What a pair gives (RED-2). Only [`Empty`](Self::Empty) at the top takes the `zero`.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mark {
    /// No valid member lies below.
    #[default]
    Empty,
    /// The result of the step, or the one side that has a value.
    Value,
    /// There are members, and a step has no result for them.
    GaveNone,
}

const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const SIDES: u8 = LEFT | RIGHT;
/// The pair is in the list of its level.
const QUEUED: u8 = 4;

/// In [`Pair::step`]: none runs.
const NO_STEP: u32 = u32::MAX;

struct Pair {
    mark: Mark,
    /// The sides with something new, and [`QUEUED`].
    changed: u8,
    /// The slot of its step.
    step: u32,
}

impl Default for Pair {
    fn default() -> Self {
        Pair {
            mark: Mark::Empty,
            changed: 0,
            step: NO_STEP,
        }
    }
}

/// What the pairs of a level give, in the form in which a step reads its sides.
struct Values<V>(Vec<Stamped<V>>);

impl<V: Stored> Divided for Values<V> {
    fn held(&self, at: u32) -> bool {
        (at as usize) < self.0.len()
    }

    fn entry(&self, at: u32) -> Option<&(dyn std::any::Any + Send + Sync)> {
        self.0.get(at as usize).map(|value| value as _)
    }
}

struct Level<V> {
    pairs: Vec<Pair>,
    values: Values<V>,
    /// The pairs to visit, and how many of them were. A walk that waits goes on there.
    due: Vec<u32>,
    visited: usize,
}

impl<V: Stored + Default> Level<V> {
    fn new() -> Self {
        Level {
            pairs: Vec::new(),
            values: Values(Vec::new()),
            due: Vec::new(),
            visited: 0,
        }
    }

    fn grow(&mut self, pairs: usize) {
        if self.pairs.len() < pairs {
            self.pairs.resize_with(pairs, Pair::default);
            let blank = || Stamped::never(V::default());
            self.values.0.resize_with(pairs, blank);
            // Even a change of every pair then allocates nothing.
            self.due.reserve(pairs - self.due.len());
        }
    }
}

impl<V> Level<V> {
    fn queue(&mut self, pair: u32, sides: u8) {
        let changed = &mut self.pairs[pair as usize].changed;
        if *changed & QUEUED == 0 {
            self.due.push(pair);
        }
        *changed |= QUEUED | sides;
    }
}

/// Which side of the pair above it `child` is.
fn side_of(child: u32) -> u8 {
    if child.is_multiple_of(2) { LEFT } else { RIGHT }
}

/// The pair whose step has a slot of the slab.
struct Seat {
    level: u32,
    pair: u32,
    /// Raised at each start, so that no wake of an earlier step counts.
    generation: u32,
    live: bool,
}

struct Steps {
    slab: Slab,
    seats: Vec<Seat>,
    free: Vec<u32>,
    hints: Hints,
    /// The first failure of a `stop` after a step that did not start.
    unstopped: Option<Box<Failure>>,
}

registered! {
    [] Steps { Self { slab, seats, free, hints, unstopped } }
}

impl Steps {
    /// A slot for a new step of that pair.
    fn seat(&mut self, level: usize, pair: u32) -> u32 {
        let seat = self.free.pop().unwrap_or_else(|| {
            self.seats.push(Seat {
                level: 0,
                pair: 0,
                generation: 0,
                live: false,
            });
            (self.seats.len() - 1) as u32
        });
        let of = &mut self.seats[seat as usize];
        (of.level, of.pair) = (level as u32, pair);
        of.generation = of.generation.wrapping_add(1);
        seat
    }

    /// The step in a slot, in the queue of the wakes.
    fn number(&self, seat: u32) -> InstanceId {
        number(seat, &self.seats[seat as usize])
    }
}

fn number(seat: u32, of: &Seat) -> InstanceId {
    InstanceId(u64::from(of.generation) << 32 | u64::from(seat))
}

/// Compares a hint for `at` with the wake of the node that it names.
fn find(plan: &Plan, slab: &mut Slab, seats: &[Seat], at: Time, hint: Hint) -> Found {
    // The lower half.
    let seat = hint.instance.0 as u32;
    let of = &seats[seat as usize];
    let mut found = Found::Nothing;
    if of.live && number(seat, of) == hint.instance {
        let job = Job::Find(slab.one(seat).0, at, &mut found);
        plan.records.call(hint.node, job);
    }
    found
}

/// What the host keeps from one evaluation to the next.
pub(crate) struct State<V> {
    /// The dictionary as it was read last. `None` while there is none.
    seen: Option<Seen>,
    levels: Vec<Level<V>>,
    steps: Steps,
    /// The first of the wakes of the steps, as the host's own.
    wakes: Wakes,
    /// A walk was left in the middle, and has gathered already.
    walking: bool,
    /// Whether the top may have changed since the host published.
    changed: bool,
}

registered! {
    [V: Stored] State<V> { Self { seen, levels, steps, wakes, walking, changed } }
}

/// What one visit of the host works on.
struct Turn<'t, K, V> {
    now: Time,
    host: Lower<'t>,
    /// The dictionary, where it has a value or a key.
    dict: Option<&'t Stamped<Dict<K, V>>>,
    shared: &'t Shared,
}

/// What lies at `at` below a pair: a pair of the level `below`, or a leaf.
fn side<'a, K: Key, V: Stored>(
    turn: &Turn<'a, K, V>,
    below: Option<&'a Level<V>>,
    at: u32,
) -> (Mark, Option<&'a V>) {
    let value = match below {
        None => turn.dict.and_then(|dict| dict.inside().value(at)),
        Some(level) => match level.pairs.get(at as usize) {
            Some(pair) if pair.mark == Mark::Value => Some(level.values.0[at as usize].inside()),
            Some(pair) => return (pair.mark, None),
            None => None,
        },
    };
    (value.map_or(Mark::Empty, |_| Mark::Value), value)
}

/// The same, for the views of a step: both its sides lie in one place.
fn sides<'a, K: Key, V: Stored>(turn: &Turn<'a, K, V>, below: Option<&'a Level<V>>) -> Splits<'a> {
    let from: Option<&'a dyn Divided> = match below {
        None => turn.dict.map(|dict| dict as _),
        Some(level) => Some(&level.values),
    };
    [from; MOST_SPLITS]
}

/// Both sides have a value, and had one before this cycle where the step had started.
const BOTH_VALID: u8 = u8::MAX >> (8 - 2 * MOST_SPLITS);

/// The record of the host.
pub(crate) struct Host<K: Key, V: Stored> {
    pub(crate) desc: &'static NodeDesc,
    pub(crate) at: Off<Node<V, State<V>>>,
    pub(crate) items: Link<Dict<K, V>>,
    pub(crate) zero: Option<Link<V>>,
    pub(crate) plan: Plan,
    /// What is new at each port, as the host sees it but for the two sides, which come
    /// first, and as a step does.
    pub(crate) ports: Box<[(Option<Tell>, Tell)]>,
    /// Where a step has its result.
    pub(crate) result: Link<V>,
}

impl<K: Key, V: Stored + Clone + Default> Host<K, V> {
    fn turn<'t>(&self, host: Lower<'t>, cx: &Cx<'t>) -> Turn<'t, K, V> {
        let items = host.input(self.items, cx.now());
        Turn {
            now: cx.now(),
            host,
            dict: items.delta_source().and(items.place()),
            shared: cx.shared(),
        }
    }

    /// What a step sees around it.
    fn up<'c>(
        turn: &Turn<'c, K, V>,
        (splits, slots): (&'c Splits<'c>, &'c [u32]),
        started: Time,
        stops: bool,
    ) -> Up<'c> {
        Up {
            host: turn.host,
            parent: None,
            splits,
            slots,
            valid: BOTH_VALID,
            arrived: 0,
            started,
            stops,
        }
    }

    /// What a path says of the step in a seat: of which pair it is.
    fn step(&self, of: &Seat) -> Step {
        Step {
            node: self.desc,
            key: format!("level {} pair {}", of.level, of.pair).into(),
        }
    }

    /// ERR-4. Adds to a failure in a step that it was this host's, and of which pair.
    fn inside(&self, mut failure: Failure, of: &Seat) -> Box<Failure> {
        failure.path.steps.insert(0, self.step(of));
        Box::new(failure)
    }

    /// RED-2, CTRL-2. A fresh step, which sees both sides now for the first time.
    fn start(
        &self,
        turn: &Turn<'_, K, V>,
        steps: &mut Steps,
        from: (&Splits<'_>, &[u32]),
        (level, pair): (usize, u32),
    ) -> Result<u32, Box<Failure>> {
        let (plan, now) = (&self.plan, turn.now);
        let seat = steps.seat(level, pair);
        let made = graph::make(plan, |inits| {
            steps.slab.start(seat, now, |start| inits.run(start))
        });
        made.map_err(|failure| self.inside(*failure, &steps.seats[seat as usize]))?;
        let number = steps.number(seat);
        let up = Self::up(turn, from, now, false);
        let mut frame = steps.slab.one(seat).0.inside(&up);
        let mut cx = Cx::new(now, number, &mut steps.hints, true).of(plan, turn.shared);
        let failed_stops = turn.shared.state.failed_stops();
        if let Err(failed) = graph::start(plan, &mut frame, &mut cx) {
            steps.hints.retire(number);
            let of = &steps.seats[seat as usize];
            turn.shared
                .state
                .stops_inside(failed_stops, || self.step(of));
            steps.unstopped = failed.stop.map(|failure| self.inside(*failure, of));
            return Err(self.inside(failed.first, of));
        }
        for ((_, tell), port) in self.ports.iter().zip(plan.ports.iter()) {
            let (news, _, named) = tell(&frame.read(), now, None);
            port.wake(news, named, |readers| {
                for &reader in readers {
                    plan.levels.add(frame.due(), reader);
                }
            });
        }
        steps.seats[seat as usize].live = true;
        Ok(seat)
    }

    /// Stops a step. Nothing reads its frame after that: what it gave was copied.
    fn stop(
        &self,
        turn: &Turn<'_, K, V>,
        steps: &mut Steps,
        from: (&Splits<'_>, &[u32]),
        seat: u32,
    ) -> Result<(), Box<Failure>> {
        let number = steps.number(seat);
        steps.hints.retire(number);
        steps.seats[seat as usize].live = false;
        let started = steps.slab.read(seat).started();
        let up = Self::up(turn, from, started, true);
        let mut frame = steps.slab.one(seat).0.inside(&up);
        let failed_stops = turn.shared.state.failed_stops();
        let ended = graph::end(&self.plan, &mut frame, turn.now, 0, u32::MAX, turn.shared);
        steps.slab.clear(seat);
        steps.free.push(seat);
        let of = &steps.seats[seat as usize];
        turn.shared
            .state
            .stops_inside(failed_stops, || self.step(of));
        ended.map_err(|failure| self.inside(failure, of))
    }

    /// Evaluates a step whose sides in `changed` have something new. Gives whether its
    /// result was published or lost, and the result. `None` where the step waits.
    fn walk(
        &self,
        turn: &Turn<'_, K, V>,
        steps: &mut Steps,
        from: (&Splits<'_>, &[u32]),
        (seat, changed): (u32, u8),
    ) -> Result<Option<(bool, Option<V>)>, Box<Failure>> {
        let plan = &self.plan;
        let number = steps.number(seat);
        let started = steps.slab.read(seat).started();
        let up = Self::up(turn, from, started, false);
        let mut frame = steps.slab.one(seat).0.inside(&up);
        for (side, port) in [LEFT, RIGHT].into_iter().zip(plan.ports.iter()) {
            if changed & side != 0 {
                for &reader in port.hearing(News::Value) {
                    plan.levels.add(frame.due(), reader);
                }
            }
        }
        let mut cx = Cx::new(turn.now, number, &mut steps.hints, true).of(plan, turn.shared);
        let failed_stops = turn.shared.state.failed_stops();
        let walked = graph::walk(plan, &mut frame, &mut cx);
        let of = &steps.seats[seat as usize];
        turn.shared
            .state
            .stops_inside(failed_stops, || self.step(of));
        if walked.map_err(|failure| self.inside(*failure, of))? == Walked::Waits {
            return Ok(None);
        }
        let lower = frame.read();
        let result = lower.input(self.result, turn.now);
        let ticked = result.news() == News::Value;
        Ok(Some((ticked, result.value().cloned())))
    }

    /// RED-2. Visits one pair. Gives whether the pair above has to be visited too, or
    /// `None` where its step waits.
    fn pair(
        &self,
        turn: &Turn<'_, K, V>,
        levels: &mut [Level<V>],
        steps: &mut Steps,
        (depth, nth): (usize, u32),
    ) -> Result<Option<bool>, Box<Failure>> {
        use Mark::{Empty, GaveNone, Value};
        let (below, rest) = levels.split_at_mut(depth);
        let (below, level) = (below.last(), &mut rest[0]);
        let slots = [nth * 2, nth * 2 + 1];
        let [(a, left), (b, right)] = slots.map(|at| side(turn, below, at));
        let splits = sides(turn, below);
        let pair = &mut level.pairs[nth as usize];
        // A walk that waits has told the step of them already.
        let changed = pair.changed & SIDES;
        pair.changed &= !SIDES;
        let (mark, value, wrote) = if (a, b) == (Value, Value) {
            let mut told = changed;
            if pair.step == NO_STEP {
                pair.step = self.start(turn, steps, (&splits, &slots), (depth, nth))?;
                told = 0;
            }
            let from = (&splits, &slots[..]);
            let Some((ticked, value)) = self.walk(turn, steps, from, (pair.step, told))? else {
                return Ok(None);
            };
            let mark = if value.is_some() { Value } else { GaveNone };
            (mark, value, ticked)
        } else {
            let ran = pair.step != NO_STEP;
            if ran {
                let seat = std::mem::replace(&mut pair.step, NO_STEP);
                self.stop(turn, steps, (&splits, &lost(slots, [a, b])), seat)?;
            }
            match (a, b) {
                (Value, _) => (Value, left.cloned(), ran || changed & LEFT != 0),
                (_, Value) => (Value, right.cloned(), ran || changed & RIGHT != 0),
                (Empty, Empty) => (Empty, None, false),
                _ => (GaveNone, None, false),
            }
        };
        // END-4. An equal value ticks too. A repeated absence is quiet.
        let tells = wrote && mark == Value || mark != pair.mark;
        pair.mark = mark;
        if tells && let Some(value) = value {
            Out::new(&mut level.values.0[nth as usize], turn.now).write(value);
        }
        Ok(Some(tells))
    }

    /// RED-3. A level for each power of two, each with room for the slots below. A new
    /// one has the old top as its first side. No step moves to another pair.
    fn grow(turn: &Turn<'_, K, V>, levels: &mut Vec<Level<V>>, slots: usize) {
        let (mut width, mut depth) = (slots, 0);
        while width > 1 {
            width = width.div_ceil(2);
            if depth == levels.len() {
                let (mark, top) = side(turn, levels.last(), 0);
                let top = top.cloned();
                let mut level = Level::new();
                level.grow(1);
                level.pairs[0].mark = mark;
                if let Some(top) = top {
                    Out::new(&mut level.values.0[0], turn.now).write(top);
                }
                levels.push(level);
            }
            levels[depth].grow(width);
            depth += 1;
        }
    }

    /// Finds the pairs to visit.
    fn gather(&self, turn: &Turn<'_, K, V>, own: &mut State<V>) -> Result<(), Box<Failure>> {
        let Some(dict) = turn.dict else {
            if own.seen.take().is_some() {
                own.changed = true;
                let stopped = self.stop_all(turn, own);
                own.levels.clear();
                return stopped;
            }
            return Ok(());
        };
        let State {
            seen,
            levels,
            steps,
            changed,
            ..
        } = own;
        let keys = dict.inside().slots();
        // TIME-7. Of a dictionary that was replaced every slot is new.
        let first = seen.is_none();
        let (replaced, touched) = seen.get_or_insert_default().gather(keys, turn.now);
        let all = first || replaced;
        Self::grow(turn, levels, keys.count() as usize);
        let mut told = touched
            .iter()
            .copied()
            .filter(|&slot| keys.look(slot).news == News::Value);
        match levels.first_mut() {
            Some(bottom) if all => {
                for pair in 0..bottom.pairs.len() as u32 {
                    bottom.queue(pair, SIDES);
                }
            }
            Some(bottom) => told.for_each(|slot| bottom.queue(slot / 2, side_of(slot))),
            // One slot alone is the result itself.
            None => *changed |= all || told.next().is_some(),
        }
        let (plan, now) = (&self.plan, turn.now);
        let Steps {
            slab, seats, hints, ..
        } = steps;
        while let Some(hint) = hints.take_due(now, |at, hint| find(plan, slab, seats, at, hint)) {
            // The lower half.
            let seat = hint.instance.0 as u32;
            plan.levels.add(slab.one(seat).0.due(), hint.node);
            let Seat { level, pair, .. } = seats[seat as usize];
            levels[level as usize].queue(pair, 0);
        }
        for ((outside, _), port) in self.ports.iter().zip(plan.ports.iter()) {
            let Some(tell) = outside else { continue };
            let (news, _, named) = tell(&turn.host, now, None);
            if !port.hears(news, named) {
                continue;
            }
            for (seat, of) in seats.iter().enumerate().filter(|(_, of)| of.live) {
                let mut frame = slab.one(seat as u32).0;
                port.wake(news, named, |readers| {
                    for &reader in readers {
                        plan.levels.add(frame.due(), reader);
                    }
                });
                levels[of.level as usize].queue(of.pair, 0);
            }
        }
        Ok(())
    }

    /// RED-9. Visits the pairs, the lowest level first.
    fn visit(&self, turn: &Turn<'_, K, V>, own: &mut State<V>) -> Result<Walked, Box<Failure>> {
        for depth in 0..own.levels.len() {
            while let Some(&nth) = own.levels[depth].due.get(own.levels[depth].visited) {
                let visited = self.pair(turn, &mut own.levels, &mut own.steps, (depth, nth))?;
                let Some(tells) = visited else {
                    return Ok(Walked::Waits);
                };
                let level = &mut own.levels[depth];
                level.visited += 1;
                level.pairs[nth as usize].changed = 0;
                if !tells {
                    continue;
                }
                match own.levels.get_mut(depth + 1) {
                    Some(above) => above.queue(nth / 2, side_of(nth)),
                    None => own.changed = true,
                }
            }
            let level = &mut own.levels[depth];
            level.due.clear();
            level.visited = 0;
        }
        Ok(Walked::Done)
    }

    /// CRUN-6. Stops every step, and gives the first failure.
    fn stop_all(&self, turn: &Turn<'_, K, V>, own: &mut State<V>) -> Result<(), Box<Failure>> {
        let mut first = own.steps.unstopped.take().map_or(Ok(()), Err);
        for seat in 0..own.steps.seats.len() {
            let Seat {
                level, pair, live, ..
            } = own.steps.seats[seat];
            if !live {
                continue;
            }
            let below = own.levels[..level as usize].last();
            let slots = [pair * 2, pair * 2 + 1];
            let marks = slots.map(|at| side(turn, below, at).0);
            let (splits, slots) = (sides(turn, below), lost(slots, marks));
            let stopped = self.stop(turn, &mut own.steps, (&splits, &slots), seat as u32);
            first = first.and(stopped);
        }
        first
    }

    /// One evaluation in the graph around.
    fn run<'p>(
        &self,
        frame: FrameMut<'_>,
        readers: &'p [u32],
        cx: &mut Cx<'_>,
        after: Option<&After<'_, V>>,
    ) -> Flow<'p> {
        // The graph around can be walked again at one time (TIME-2). The steps do not
        // know yet what an earlier walk told them, so only the first may come here.
        assert!(
            cx.walk == 0,
            "a `reduce` by a graph is not evaluated in a later walk of a cycle yet"
        );
        let now = cx.now();
        let (host, Node { out, own }) = frame.split(self.at);
        let turn = self.turn(host, cx);
        if !own.walking {
            own.wakes.before(now);
            if let Err(failure) = self.gather(&turn, own) {
                return Flow::Fail(failure);
            }
            own.walking = true;
        }
        match self.visit(&turn, own) {
            Ok(Walked::Done) => own.walking = false,
            Ok(Walked::Waits) => return Flow::Waits,
            Err(failure) => return Flow::Fail(failure),
        }
        let Steps {
            slab, seats, hints, ..
        } = &mut own.steps;
        let first = hints.first_wake(|at, hint| find(&self.plan, slab, seats, at, hint));
        own.wakes.pending = first.unwrap_or(NEVER);
        own.wakes.after(now + 1, cx);

        let items = host.input(self.items, now);
        let zero = self.zero.map(|zero| host.input(zero, now));
        let asked =
            items.news() == News::Value || zero.is_some_and(|zero| zero.news() == News::Value);
        let changed = std::mem::take(&mut own.changed);
        let mut out = Out::with(out, now, after);
        match side(&turn, own.levels.last(), 0) {
            // RED-2, RED-6. Only without a valid member.
            (Mark::Empty, _) if changed || asked => match zero.and_then(In::value) {
                Some(zero) => out.write(zero.clone()),
                None => out.invalidate(),
            },
            (Mark::Value, Some(value)) if changed => out.write(value.clone()),
            (Mark::Empty | Mark::Value, _) => {}
            (Mark::GaveNone, _) => out.invalidate(),
        }
        if out.changed() {
            Flow::Ran(readers)
        } else {
            Flow::Idle
        }
    }
}

/// The slots of the sides of a step that stops: a side that lost its value is gone.
fn lost(slots: [u32; 2], marks: [Mark; 2]) -> [u32; 2] {
    let [a, b] = slots;
    [(a, marks[0]), (b, marks[1])].map(|(slot, mark)| if mark == Mark::Value { slot } else { GONE })
}

impl<K: Key, V: Stored + Clone + Default> Called for Host<K, V> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Init(start) => {
                let steps = Steps {
                    slab: Slab::new(Arc::clone(&self.plan.layout)),
                    seats: Vec::new(),
                    free: Vec::new(),
                    hints: Hints::new(),
                    unstopped: None,
                };
                let own = State {
                    seen: None,
                    levels: Vec::new(),
                    steps,
                    wakes: Wakes::new(),
                    walking: false,
                    changed: false,
                };
                let out = Stamped::never(V::default());
                start.make(self.at, Node { out, own });
            }
            // The steps start in its evaluations.
            Job::Start(..) => {}
            Job::Run(frame, cx) => return self.run(frame, readers, cx, None),
            // CTRL-13. Keep the old result for a reader in a mesh that moves away.
            Job::Keep(frame, cx, kept) => {
                let after = kept.after(self.at.link());
                return self.run(frame, readers, cx, after.as_ref());
            }
            Job::Stop(frame, cx) => {
                let (host, node) = frame.split(self.at);
                let turn = self.turn(host, cx);
                if let Err(failure) = self.stop_all(&turn, &mut node.own) {
                    return Flow::Fail(failure);
                }
            }
            Job::Find(frame, hint, found) => {
                *found = frame.split(self.at).1.own.wakes.find(hint);
            }
            Job::Mesh(..) => unreachable!("a step of a `reduce` asks no mesh"),
            Job::Beyond(..) => {}
            Job::Describe(node) => *node = Some(self.desc),
        }
        Flow::Idle
    }
}

#[cfg(test)]
mod tests {
    use crate::common::reduce::random_graphs;
    use crate::trial;

    /// RED-9. A walk that is left in the middle of a step goes on with that step: none
    /// starts twice, and no change is told twice or lost.
    #[test]
    fn paused_steps() {
        let (seeds, cycles) = if cfg!(miri) { (1, 25) } else { (20, 500) };
        for seed in 0..seeds {
            let _waits = trial::wait_one_in(Some(3), seed);
            random_graphs(seed, cycles);
        }
    }
}
