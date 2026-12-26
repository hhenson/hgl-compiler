//! Hand-wired reductions. The host runs its steps in dependency order within
//! one node. The dictionary already holds the leaves, including their validity.
//! Only inner results and the state of live steps need space here.

use super::{Wire, Wiring};
use crate::dict::{Dict, Entries, Seen};
use crate::stored::registered;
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
    type Acc: Stored + Copy + Default;

    /// Called on fresh state when both sides first have members.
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
    pub fn reduce<F: ReduceStep<Member = T, Acc = T>, T: Stored + Copy + Default>(
        &mut self,
        items: Wire<Dict<T>>,
        zero: Option<Wire<T>>,
    ) -> Wire<T> {
        let zero = zero.unwrap_or_else(|| self.replay(Vec::new()));
        self.node::<Tree<F>>((), (items, zero))
    }

    /// Ordered list fold (RED-5). Until there is a list in the engine, a
    /// dictionary holds its positions as keys, starting at zero. A missing
    /// position is a gap. Storage is by position, independent of slot order.
    pub fn reduce_ordered<F: ReduceStep>(
        &mut self,
        positions: Wire<Dict<F::Member>>,
        zero: Wire<F::Acc>,
    ) -> Wire<F::Acc> {
        self.node::<Chain<F>>((), (positions, zero))
    }
}

const REDUCE: &NodeDesc = &NodeDesc {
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

/// A map can lose its last value while retaining keys (MAP-10). Its
/// dictionary still carries the delta, including which step to stop.
fn source<T>(items: In<'_, Dict<T>>) -> Option<&Dict<T>> {
    let dict = items.place()?.inside();
    (items.valid() || matches!(dict.entries, Entries::Members(..))).then_some(dict)
}

/// RED-2. Only Empty permits the identity at the root. A missing mark in
/// the array means this pair is already queued for evaluation.
#[derive(Clone, Copy)]
enum Mark {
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

/// Separate arrays avoid padding a byte mark out to the size of a value.
struct Level<F: ReduceStep> {
    marks: Vec<Option<Mark>>,
    values: Vec<F::Acc>,
    steps: Steps<F>,
}

impl<F: ReduceStep> Level<F> {
    fn grow(&mut self, pairs: usize) {
        let old = self.marks.len();
        grow(&mut self.marks, pairs);
        self.marks[old..].fill(Some(Mark::Empty));
        grow(&mut self.values, pairs);
        self.steps.resize(pairs);
    }

    fn get(&self, i: usize) -> (Mark, F::Acc) {
        if i >= self.marks.len() {
            return (Mark::Empty, F::Acc::default());
        }
        (
            self.marks[i].expect("lower level is complete"),
            self.values[i],
        )
    }

    fn queue(&mut self, i: u32) -> bool {
        self.marks[i as usize].take().is_some()
    }
}

/// RED-1. A slot may be vacant, invalid, or beyond the current dictionary
/// after a replacement. In particular a stopped map member has no frame.
fn leaf<T: Stored + Copy + Default>(dict: &Dict<T>, i: usize) -> (Mark, T) {
    let slot = i as u32;
    if slot < dict.keys.slots() && dict.keys.has_value(slot) {
        (Mark::Value, *dict.entry(slot).inside())
    } else {
        (Mark::Empty, T::default())
    }
}

impl<T: Stored + Copy + Default, F: ReduceStep<Member = T, Acc = T>> Level<F> {
    /// RED-2. The step belongs to the fork of two nonempty subtrees,
    /// even when a result below it is temporarily unavailable.
    fn pair(&mut self, i: usize, (a, x): (Mark, T), (b, y): (Mark, T)) -> Result<(), Fault> {
        use Mark::{Empty, GaveNone, Value, Waits};
        let (mark, value) = match (a, b) {
            (Empty, _) => {
                self.steps.stop(i);
                (b, y)
            }
            (_, Empty) => {
                self.steps.stop(i);
                (a, x)
            }
            _ => {
                let f = self.steps.running(i);
                match (a, b) {
                    (Waits, _) | (_, Waits) => (Waits, T::default()),
                    (GaveNone, _) => (b, y),
                    (_, GaveNone) => (a, x),
                    (Value, Value) => match f.combine(x, &y)? {
                        Reduction::Value(v) => (Value, v),
                        Reduction::Waits => (Waits, T::default()),
                        Reduction::GaveNone => (GaveNone, T::default()),
                    },
                    _ => unreachable!("both subtrees have members"),
                }
            }
        };
        self.marks[i] = Some(mark);
        self.values[i] = value;
        Ok(())
    }
}

struct Tree<F: ReduceStep> {
    seen: Option<Seen>,
    levels: Vec<Level<F>>,
    due: Vec<u32>,
}

registered! {
    [F: ReduceStep] Tree<F> { Self { seen, levels, due } }
}

impl<T: Stored + Copy + Default, F: ReduceStep<Member = T, Acc = T>> Tree<F> {
    fn clear(&mut self) {
        for level in &mut self.levels {
            for i in 0..level.marks.len() {
                level.steps.stop(i);
            }
            level.marks.fill(Some(Mark::Empty));
        }
        self.due.clear();
    }

    /// RED-3. New levels see the old root on the left even if a sparse
    /// arrival crosses several powers of two. No old step moves to a new pair.
    fn grow(&mut self, dict: &Dict<T>) {
        let mut width = dict.keys.slots() as usize;
        if width <= 1 {
            return;
        }
        let pairs = width.div_ceil(2);
        if self
            .levels
            .first()
            .is_some_and(|bottom| bottom.marks.len() >= pairs)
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
                    marks: vec![Some(mark)],
                    values: vec![value],
                    steps: Steps::new(),
                });
            }
            self.levels[depth].grow(width);
            depth += 1;
        }
    }

    /// Walk from the bottom. The list of parent indices fits in the space
    /// just read. Taking a mark coalesces siblings even on an unordered delta.
    fn walk(&mut self, dict: &Dict<T>) -> Result<(), Fault> {
        for depth in 0..self.levels.len() {
            // Split the slice to read the level below while writing this one.
            let (below, rest) = self.levels.split_at_mut(depth);
            let (level, above) = rest.split_first_mut().unwrap();
            let read = |i| below.last().map_or_else(|| leaf(dict, i), |l| l.get(i));
            let mut next = 0;
            for n in 0..self.due.len() {
                let at = self.due[n];
                let left = at as usize * 2;
                level.pair(at as usize, read(left), read(left + 1))?;
                if let Some(parent) = above.first_mut()
                    && parent.queue(at / 2)
                {
                    self.due[next] = at / 2;
                    next += 1;
                }
            }
            self.due.truncate(next);
        }
        Ok(())
    }
}

fn publish<T>(out: &mut Out<'_, T>, result: Option<T>) {
    match result {
        Some(value) => out.write(value),
        None => out.invalidate(),
    }
}

impl<T: Stored + Copy + Default, F: ReduceStep<Member = T, Acc = T>> Piece for Tree<F> {
    const DESC: &'static NodeDesc = REDUCE;
    const STOPS: bool = true;
    type Consts = ();
    type In = (Dict<T>, T);
    type Out = T;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Self {
            seen: None,
            levels: Vec::new(),
            due: Vec::new(),
        })
    }

    fn run(
        &mut self,
        _: &(),
        (items, zero): (In<'_, Dict<T>>, In<'_, T>),
        out: &mut Out<'_, T>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(dict) = source(items) else {
            if self.seen.take().is_some() {
                self.clear();
            }
            publish(out, zero.value().copied());
            return Ok(());
        };
        let first = self.seen.is_none();
        let (replaced, slots) = self
            .seen
            .get_or_insert_default()
            .gather(&dict.keys, cx.now());
        if replaced {
            self.clear();
        }
        self.grow(dict);
        let all = first || replaced;
        if let Some(bottom) = self.levels.first_mut() {
            if all {
                for i in 0..bottom.marks.len() {
                    bottom.queue(i as u32);
                    self.due.push(i as u32);
                }
            } else {
                for &slot in slots {
                    if dict.keys.news(slot) == News::Value && bottom.queue(slot / 2) {
                        self.due.push(slot / 2);
                    }
                }
            }
        }
        let changed = all || !self.due.is_empty() || self.levels.is_empty() && !slots.is_empty();
        if !self.due.is_empty() {
            self.walk(dict)?;
        }
        let (mark, value) = self
            .levels
            .last()
            .map_or_else(|| leaf(dict, 0), |l| l.get(0));
        match mark {
            Mark::Empty => publish(out, zero.value().copied()),
            Mark::Value if changed => out.write(value),
            Mark::Value => (),
            Mark::Waits | Mark::GaveNone => out.invalidate(),
        }
        Ok(())
    }

    fn stop(
        &mut self,
        _: &(),
        _: (In<'_, Dict<T>>, In<'_, T>),
        _: In<'_, T>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.clear();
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

    fn acc(&self, last: u32, seed: Option<F::Acc>) -> Option<F::Acc> {
        match last {
            SEED => seed,
            BLOCKED => None,
            i => Some(self.values[i as usize]),
        }
    }

    /// RED-2, RED-5. An unavailable accumulator stops a step, as does
    /// withdrawal of its member. Only a missing member passes the prefix on.
    fn fold(
        &mut self,
        items: In<'_, Dict<F::Member>>,
        seed: Option<F::Acc>,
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
    const DESC: &'static NodeDesc = REDUCE;
    const STOPS: bool = true;
    type Consts = ();
    type In = (Dict<F::Member>, F::Acc);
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
        (items, zero): (In<'_, Dict<F::Member>>, In<'_, F::Acc>),
        out: &mut Out<'_, F::Acc>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let seed = zero.value().copied();
        let Some(dict) = source(items) else {
            if self.seen.take().is_some() {
                self.clear();
            }
            publish(out, seed);
            return Ok(());
        };
        let keys = &dict.keys;
        let first = self.seen.is_none();
        let (replaced, slots) = self.seen.get_or_insert_default().gather(keys, cx.now());
        if replaced {
            self.clear();
        }
        let all = first || replaced;
        let mut from = if all || zero.modified() || zero.lost() {
            0
        } else {
            self.last.len()
        };
        let mut length = self.last.len();
        let mut visit = |slot| {
            let key = keys.key(slot);
            assert!((0..i64::from(BLOCKED)).contains(&key), "a list position");
            let i = key as usize;
            from = from.min(i);
            if keys.has_value(slot) {
                length = length.max(i + 1);
            }
        };
        if all {
            keys.looked_at(cx.now(), true).for_each(&mut visit);
        } else {
            slots
                .iter()
                .copied()
                .filter(|&i| keys.news(i) == News::Value)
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
        _: (In<'_, Dict<F::Member>>, In<'_, F::Acc>),
        _: In<'_, F::Acc>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.clear();
        Ok(())
    }
}
