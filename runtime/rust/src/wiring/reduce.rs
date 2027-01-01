//! Reductions by a function of ordinary values. The host runs its steps in
//! dependency order within one node. The dictionary already holds the leaves,
//! including their validity. Only inner results and the state of live steps need
//! space here.
//!
//! A step that is a graph has a host of its own (`crate::fold`), and a list of a
//! fixed size is folded by nodes of the graph around (`folds`).

use std::marker::PhantomData;

use super::{Wire, Wiring};
use crate::stored::registered;
use crate::table::endpoint::{Dict, Key};
use crate::table::slots::{Look, Seen};
use crate::views::News;
use crate::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Stored};

/// What a combining function gives on this evaluation (RED-2).
pub enum Reduction<T> {
    /// Its current result.
    Value(T),
    /// A lifted call is waiting for an input to be whole (FN-12).
    Waits,
    /// It ran but has no result, including after invalidation.
    GaveNone,
}

/// One instance of the combining function (RED-1, RED-2). `Default`
/// supplies blank storage, including for unused positions. A pure function
/// needs no fields. Each live step keeps its state across evaluations.
pub trait ReduceStep: Default + Send + Sync + 'static {
    /// The type of a member.
    type Member: Stored;
    /// The type of the accumulator, also the member type in a tree.
    type Acc: Stored + Clone + Default;
    /// The `reduce` itself, for reports.
    const DESC: &'static NodeDesc = REDUCE;

    /// Called on fresh state when both inputs first have values.
    fn start(&mut self) {}

    /// Called once before discarding a live step's state.
    fn stop(&mut self) {}

    /// Evaluates with two valid inputs. The callback decides whether a
    /// partially valid input suffices (RED-2).
    fn combine(
        &mut self,
        left: Self::Acc,
        right: &Self::Member,
    ) -> Result<Reduction<Self::Acc>, Fault>;
}

impl Wiring {
    /// Tree reduction over dictionary values (RED-1, RED-3, RED-4). The
    /// caller supplies an associative, commutative function. Its optional
    /// identity is read only with no valid members (RED-2, RED-6).
    pub fn reduce<F: ReduceStep<Member = T, Acc = T>, T: Stored + Clone + Default>(
        &mut self,
        items: Wire<Dict<impl Key, T>>,
        zero: Option<Wire<T>>,
    ) -> Wire<T> {
        let zero = zero.unwrap_or_else(|| self.replay(Vec::new()));
        self.tree::<F, _, _>(items, zero)
    }

    /// Names the type of the keys, which the caller of `reduce` need not.
    fn tree<F: ReduceStep<Member = T, Acc = T>, T: Stored + Clone + Default, K: Key>(
        &mut self,
        items: Wire<Dict<K, T>>,
        zero: Wire<T>,
    ) -> Wire<T> {
        self.node::<Tree<F, K>>((), (items, zero))
    }

    /// Ordered list fold (RED-5). Until there is a list in the engine, a
    /// dictionary holds its positions as keys, starting at zero. A missing
    /// position is a gap. Storage is by position, independent of slot order.
    pub fn reduce_ordered<F: ReduceStep>(
        &mut self,
        positions: Wire<Dict<i64, F::Member>>,
        zero: Wire<F::Acc>,
    ) -> Wire<F::Acc> {
        let seed = self.node::<WatchSeed<F::Acc>>((), (zero,));
        self.node::<Chain<F>>((), (positions, seed))
    }
}

pub(super) const REDUCE: &NodeDesc = &NodeDesc {
    name: "reduce",
    at: Place {
        file: file!(),
        line: line!(),
    },
};

/// Allow some room for appends without doubling every level at once.
fn grow<T: Default>(array: &mut Vec<T>, length: usize) {
    if length > array.capacity() {
        array.reserve_exact(length + array.len() / 8 - array.len());
    }
    array.resize_with(length, T::default);
}

/// RED-2. Only Empty permits the identity at the root.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Mark {
    #[default]
    Empty,
    Value,
    Waits,
    GaveNone,
}

/// Keep the live bit apart from the callback. An `Option<F>` around a
/// single i64 of state would need another eight bytes just for its tag.
struct Steps<F> {
    state: Vec<F>,
    live: Vec<bool>,
}

impl<F: ReduceStep> Steps<F> {
    fn new() -> Self {
        Self {
            state: Vec::new(),
            live: Vec::new(),
        }
    }

    fn resize(&mut self, length: usize) {
        for i in length..self.live.len() {
            self.stop(i);
        }
        grow(&mut self.state, length);
        grow(&mut self.live, length);
    }

    fn running(&mut self, i: usize) -> &mut F {
        if !self.live[i] {
            self.state[i].start();
            self.live[i] = true;
        }
        &mut self.state[i]
    }

    /// CRUN-6. The graph sees one reduction record. Finish each live
    /// step before resuming the first panic for the graph to report.
    fn end<'a>(groups: impl IntoIterator<Item = &'a mut Self>) {
        let mut first = Ok(());
        for steps in groups {
            for (live, step) in steps.live.iter_mut().zip(&mut steps.state) {
                if std::mem::take(live) {
                    // `and` runs every stop. `caught` makes later panic
                    // payloads safe to drop when keeping the first.
                    first = first.and(crate::failure::caught(|| step.stop()));
                }
            }
        }
        if let Err(panic) = first {
            std::panic::resume_unwind(panic);
        }
    }

    fn stop(&mut self, i: usize) {
        // `take` leaves a blank slot for the next lifetime.
        if std::mem::take(&mut self.live[i]) {
            std::mem::take(&mut self.state[i]).stop();
        }
    }
}

registered! {
    [F: ReduceStep] Steps<F> { Self { state, live } }
}

/// Keep the old mark until evaluation. One bit for each side that
/// changed also tells whether the pair is already queued (TIME-2).
#[derive(Default)]
struct Pair {
    mark: Mark,
    changed: u8,
}

const LEFT: u8 = 1;
const RIGHT: u8 = 2;

/// Separate arrays avoid padding each pair out to the size of a value.
struct Level<F: ReduceStep> {
    pairs: Vec<Pair>,
    values: Vec<F::Acc>,
    steps: Steps<F>,
}

impl<F: ReduceStep> Level<F> {
    fn grow(&mut self, pairs: usize) {
        grow(&mut self.pairs, pairs);
        grow(&mut self.values, pairs);
        self.steps.resize(pairs);
    }

    fn get(&self, i: usize) -> (Mark, F::Acc) {
        if i >= self.pairs.len() {
            return (Mark::Empty, F::Acc::default());
        }
        (self.pairs[i].mark, self.values[i].clone())
    }

    fn queue(&mut self, child: u32) -> bool {
        let pair = &mut self.pairs[(child / 2) as usize];
        let first = pair.changed == 0;
        pair.changed |= if child.is_multiple_of(2) { LEFT } else { RIGHT };
        first
    }
}

/// RED-1. A slot may be vacant, invalid, or beyond the current dictionary
/// after a replacement. In particular a stopped map member has no frame.
fn leaf<T: Stored + Clone + Default>(dict: &Dict<impl Key, T>, i: usize) -> (Mark, T) {
    let value = dict.value(i as u32);
    value.map_or_else(
        || (Mark::Empty, T::default()),
        |value| (Mark::Value, value.clone()),
    )
}

impl<T: Stored + Clone + Default, F: ReduceStep<Member = T, Acc = T>> Level<F> {
    /// RED-2. A step lives while both inputs have values. The step
    /// itself may give none, which stops its parent alone.
    fn pair(&mut self, i: usize, (a, x): (Mark, T), (b, y): (Mark, T)) -> Result<bool, Fault> {
        use Mark::{Empty, GaveNone, Value, Waits};
        let pair = &mut self.pairs[i];
        let changed = std::mem::take(&mut pair.changed);
        let was_running = self.steps.live[i];
        let (mark, value, wrote) = if (a, b) == (Value, Value) {
            match self.steps.running(i).combine(x, &y)? {
                Reduction::Value(v) => (Value, v, true),
                Reduction::Waits => (Waits, T::default(), false),
                Reduction::GaveNone => (GaveNone, T::default(), false),
            }
        } else {
            self.steps.stop(i);
            match (a, b) {
                (Waits, _) | (_, Waits) => (Waits, T::default(), false),
                (Value, _) => (Value, x, was_running || changed & LEFT != 0),
                (_, Value) => (Value, y, was_running || changed & RIGHT != 0),
                (Empty, Empty) => (Empty, T::default(), false),
                _ => (GaveNone, T::default(), false),
            }
        };
        // END-4. An equal write still ticks. Repeated absence is quiet,
        // but a different kind of absence can change the result above.
        let notify = wrote || mark != pair.mark;
        pair.mark = mark;
        self.values[i] = value;
        Ok(notify)
    }
}

struct Tree<F: ReduceStep, K> {
    seen: Option<Seen>,
    levels: Vec<Level<F>>,
    due: Vec<u32>,
    of: PhantomData<fn(K) -> K>,
}

registered! {
    [F: ReduceStep, K: Key] Tree<F, K> { Self { seen, levels, due, of } }
}

impl<T: Stored + Clone + Default, F: ReduceStep<Member = T, Acc = T>, K: Key> Tree<F, K> {
    fn clear(&mut self) {
        for level in &mut self.levels {
            for (i, pair) in level.pairs.iter_mut().enumerate() {
                level.steps.stop(i);
                *pair = Pair::default();
            }
        }
        self.due.clear();
    }

    /// RED-3. New levels see the old root on the left even if a sparse
    /// arrival crosses several powers of two. No old step moves to a new pair.
    fn grow(&mut self, dict: &Dict<K, T>) {
        let mut width = dict.slots().count() as usize;
        if width <= 1 {
            return;
        }
        let pairs = width.div_ceil(2);
        if self
            .levels
            .first()
            .is_some_and(|bottom| bottom.pairs.len() >= pairs)
        {
            return;
        }
        // Even an all-keys tick fits once the slots have been added.
        if self.due.capacity() < pairs {
            self.due.reserve_exact(pairs + pairs / 8);
        }
        let mut depth = 0;
        while width > 1 {
            width = width.div_ceil(2);
            if depth == self.levels.len() {
                let (mark, value) = self
                    .levels
                    .last()
                    .map_or_else(|| leaf(dict, 0), |l| l.get(0));
                self.levels.push(Level {
                    pairs: vec![Pair { mark, changed: 0 }],
                    values: vec![value],
                    steps: Steps::new(),
                });
            }
            self.levels[depth].grow(width);
            depth += 1;
        }
    }

    /// Walk from the bottom. The list of parent indices fits in the space
    /// just read. Return whether the root changed or published a value.
    fn walk(&mut self, dict: &Dict<K, T>) -> Result<bool, Fault> {
        for depth in 0..self.levels.len() {
            // Split the slice to read the level below while writing this one.
            let (below, rest) = self.levels.split_at_mut(depth);
            let (level, above) = rest.split_first_mut().unwrap();
            let read = |i| below.last().map_or_else(|| leaf(dict, i), |l| l.get(i));
            let mut next = 0;
            for n in 0..self.due.len() {
                let at = self.due[n];
                let left = at as usize * 2;
                if !level.pair(at as usize, read(left), read(left + 1))? {
                    continue;
                }
                let Some(parent) = above.first_mut() else {
                    self.due.clear();
                    return Ok(true);
                };
                if parent.queue(at) {
                    self.due[next] = at / 2;
                    next += 1;
                }
            }
            self.due.truncate(next);
            if next == 0 {
                break;
            }
        }
        Ok(false)
    }
}

fn publish<T: Stored>(out: &mut Out<'_, T>, result: Option<T>) {
    match result {
        Some(value) => out.write(value),
        None => out.invalidate(),
    }
}

impl<T: Stored + Clone + Default, F: ReduceStep<Member = T, Acc = T>, K: Key> Piece for Tree<F, K> {
    const DESC: &'static NodeDesc = F::DESC;
    const STOPS: bool = true;
    type Consts = ();
    type In = (Dict<K, T>, T);
    type Out = T;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Self {
            seen: None,
            levels: Vec::new(),
            due: Vec::new(),
            of: PhantomData,
        })
    }

    fn run(
        &mut self,
        _: &(),
        (items, zero): (In<'_, Dict<K, T>>, In<'_, T>),
        out: &mut Out<'_, T>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(dict) = items.delta_source() else {
            if self.seen.take().is_some() {
                self.clear();
            }
            publish(out, zero.value().cloned());
            return Ok(());
        };
        let first = self.seen.is_none();
        let (replaced, slots) = self
            .seen
            .get_or_insert_default()
            .gather(dict.slots(), cx.now());
        self.grow(dict);
        // TIME-7, RED-2. Rescan every pair on replacement. Only the
        // pairs that lose an input stop their steps in Level::pair.
        let all = first || replaced;
        if let Some(bottom) = self.levels.first_mut() {
            if all {
                for (i, pair) in bottom.pairs.iter_mut().enumerate() {
                    pair.changed = LEFT | RIGHT;
                    self.due.push(i as u32);
                }
            } else {
                for &slot in slots {
                    if dict.slots().look(slot).news == News::Value && bottom.queue(slot) {
                        self.due.push(slot / 2);
                    }
                }
            }
        }
        let changed = if self.levels.is_empty() {
            all || slots
                .iter()
                .any(|&slot| dict.slots().look(slot).news == News::Value)
        } else {
            !self.due.is_empty() && self.walk(dict)?
        };
        let (mark, value) = self
            .levels
            .last()
            .map_or_else(|| leaf(dict, 0), |l| l.get(0));
        match mark {
            Mark::Empty => publish(out, zero.value().cloned()),
            Mark::Value if changed => out.write(value),
            Mark::Value => (),
            Mark::Waits | Mark::GaveNone => out.invalidate(),
        }
        Ok(())
    }

    fn stop(
        &mut self,
        _: &(),
        _: (In<'_, Dict<K, T>>, In<'_, T>),
        _: In<'_, T>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Steps::end(self.levels.iter_mut().map(|level| &mut level.steps));
        Ok(())
    }
}

/// TIME-2, TIME-3. This node hears only the seed. Stamp each notification,
/// including a loss or an equal write, with its walk within the cycle.
/// The ordinary input stamp alone covers every walk at that time.
struct WatchSeed<T>(PhantomData<fn(T) -> T>);

#[derive(Default)]
struct Seed<T> {
    value: Option<T>,
    walk: u64,
}

registered! {
    [T: Stored] WatchSeed<T> { Self(marker) }
}
registered! {
    [T: Stored] Seed<T> { Self { value, walk } }
}

impl<T: Stored + Clone + Default> Piece for WatchSeed<T> {
    const DESC: &'static NodeDesc = REDUCE;
    type Consts = ();
    type In = (T,);
    type Out = Seed<T>;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Self(PhantomData))
    }

    fn run(
        &mut self,
        _: &(),
        (zero,): (In<'_, T>,),
        out: &mut Out<'_, Seed<T>>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        out.write(Seed {
            value: zero.value().cloned(),
            walk: cx.walk,
        });
        Ok(())
    }
}

/// RED-5. The last resulting position up to and including each index.
/// A gap copies just this index. The seed precedes the first position.
const SEED: u32 = u32::MAX;
const BLOCKED: u32 = SEED - 1;

struct Chain<F: ReduceStep> {
    seen: Option<Seen>,
    last: Vec<u32>,
    values: Vec<F::Acc>,
    steps: Steps<F>,
}

registered! {
    [F: ReduceStep] Chain<F> { Self { seen, last, values, steps } }
}

impl<F: ReduceStep> Chain<F> {
    fn clear(&mut self) {
        self.steps.resize(0);
        self.values.clear();
        self.last.clear();
    }

    fn acc(&self, last: u32, seed: Option<&F::Acc>) -> Option<F::Acc> {
        match last {
            SEED => seed.cloned(),
            BLOCKED => None,
            i => Some(self.values[i as usize].clone()),
        }
    }

    /// RED-2, RED-5. An unavailable accumulator stops a step, as does
    /// withdrawal of its member. Only a missing member passes the prefix on.
    fn fold(
        &mut self,
        items: In<'_, Dict<i64, F::Member>>,
        seed: Option<&F::Acc>,
        from: usize,
    ) -> Result<Option<F::Acc>, Fault> {
        let mut last = if from == 0 { SEED } else { self.last[from - 1] };
        for i in from..self.last.len() {
            let item = items.get(i as i64).and_then(In::value);
            let acc = self.acc(last, seed);
            if let (Some(left), Some(right)) = (acc, item) {
                let step = self.steps.running(i);
                last = match step.combine(left, right)? {
                    Reduction::Value(value) => {
                        self.values[i] = value;
                        i as u32
                    }
                    Reduction::Waits | Reduction::GaveNone => BLOCKED,
                };
            } else {
                self.steps.stop(i);
            }
            self.last[i] = last;
        }
        Ok(self.acc(last, seed))
    }
}

impl<F: ReduceStep> Piece for Chain<F> {
    const DESC: &'static NodeDesc = F::DESC;
    const STOPS: bool = true;
    type Consts = ();
    type In = (Dict<i64, F::Member>, Seed<F::Acc>);
    type Out = F::Acc;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Self {
            seen: None,
            last: Vec::new(),
            values: Vec::new(),
            steps: Steps::new(),
        })
    }

    fn run(
        &mut self,
        _: &(),
        (items, zero): (In<'_, Dict<i64, F::Member>>, In<'_, Seed<F::Acc>>),
        out: &mut Out<'_, F::Acc>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let seed = zero.value().and_then(|input| input.value.as_ref());
        let seeded = zero.modified() && zero.value().is_some_and(|input| input.walk == cx.walk);
        let Some(dict) = items.delta_source() else {
            if self.seen.take().is_some() {
                self.clear();
            }
            publish(out, seed.cloned());
            return Ok(());
        };
        let keys = dict.slots();
        let first = self.seen.is_none();
        let (replaced, slots) = self.seen.get_or_insert_default().gather(keys, cx.now());
        // RED-5. A replacement changes the slots. Positions that still
        // have both inputs keep their steps across the rescan.
        let all = first || replaced;
        let mut from = if all || seeded { 0 } else { self.last.len() };
        let mut length = if all { 0 } else { self.last.len() };
        let mut visit = |look: Look<'_, i64>| {
            let key = *look.key;
            assert!((0..i64::from(BLOCKED)).contains(&key), "a list position");
            let i = key as usize;
            from = from.min(i);
            if look.valid {
                length = length.max(i + 1);
            }
        };
        if all {
            let looks = (0..keys.count()).map(|slot| keys.look(slot));
            looks.filter(|look| look.held).for_each(&mut visit);
        } else {
            let looks = slots.iter().map(|&slot| keys.look(slot));
            looks
                .filter(|look| look.news == News::Value)
                .for_each(&mut visit);
        }
        // Shortening the list also drops the withdrawn steps. Later
        // appends need only the prefix that remains.
        while length > from && !items.get((length - 1) as i64).is_some_and(In::valid) {
            length -= 1;
        }
        grow(&mut self.last, length);
        self.steps.resize(length);
        grow(&mut self.values, length);
        publish(out, self.fold(items, seed, from)?);
        Ok(())
    }

    fn stop(
        &mut self,
        _: &(),
        _: (In<'_, Dict<i64, F::Member>>, In<'_, Seed<F::Acc>>),
        _: In<'_, F::Acc>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Steps::end([&mut self.steps]);
        Ok(())
    }
}
