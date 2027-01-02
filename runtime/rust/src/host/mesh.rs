//! Hand-wired mesh host, beside the map host (mesh.md §§2–3).
//!
//! [`Graphs`] runs whole plans, including asks in nested hosts. [`Mesh`]
//! retains the two-piece keyed-feed interface and its work counters.
//! Both share the same ordering of strongly connected components.

mod order;
mod outside;
mod path;
mod plans;
pub use crate::reserve::Limit;
pub(crate) use outside::{Ask, Asker, Board, Host};
pub(crate) use path::{Blocks, Way, around, path_to};
pub(crate) use plans::{
    ALIAS, ASK, Access, Address, Dispatch, Port, Ports, Retention, SnapshotField, Template,
};
pub use plans::{Alias, Graphs, InstanceKey, Instances, Moving, Work};

use std::collections::{BTreeMap, HashMap, hash_map::Entry};

use super::MemberOrder;
use crate::{NEVER, Time};
use order::{Links, Ranked};

/// A publication by a member's computation.
pub enum Output<V, E> {
    /// Keep the previous result without a tick.
    Hold,
    /// Withdraw a value, waking readers without a tick (TIME-3).
    Lose,
    /// Publish, even if the value compares equal to the previous one.
    Publish(Result<V, E>),
}

/// A view of a live member. The value can be absent even after it starts.
pub struct Sample<'a, V, E> {
    /// What the member currently shows. An error is a value.
    pub value: Option<Result<&'a V, &'a E>>,
    /// Time of the last tick, negative for a loss, zero before either.
    pub stamp: Time,
}

/// A hand-written member. Its state is made once per lifetime and dropped
/// when the last client or inline reader goes away.
pub trait Member: Sized {
    /// Includes the mesh instance when several share one host.
    type Key: Copy + Ord;
    /// Keyed sources, supplied anew each cycle.
    type Feed: ?Sized;
    /// The successful result, read in place by other members.
    type Value: 'static;
    /// The program's error type, shared by ordinary errors and circles.
    type Error: 'static;

    /// Start the member for this key.
    fn start(key: Self::Key) -> Self;

    /// Append the keys asked for in line, in selection order. Called on
    /// creation and when the data choosing the keys changes.
    fn select(key: Self::Key, feed: &Self::Feed, asks: &mut Vec<Self::Key>);

    /// Error for this member's mesh when its reads close a circle.
    fn circle(key: Self::Key) -> Self::Error;

    /// Run once when due, including while a circle hides this result.
    fn compute<'a>(
        &mut self,
        now: Time,
        key: Self::Key,
        feed: &Self::Feed,
        inputs: impl ExactSizeIterator<Item = Sample<'a, Self::Value, Self::Error>>,
    ) -> Output<Self::Value, Self::Error>;
}

/// What changed in the keyed sources of one member.
#[derive(Clone, Copy)]
pub enum Change<K> {
    /// Wake its computation.
    Tick(K),
    /// Look again at its selections. An unchanged list alone wakes nobody.
    Select(K),
}

/// Work in one virtual cycle, independent of the wall clock.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct Counts {
    /// Members made on request or in line.
    pub starts: usize,
    /// Members retired, including dependencies of retired members.
    pub stops: usize,
    /// Selection pieces run.
    pub selections: usize,
    /// Computations run, including those with a hidden result.
    pub computations: usize,
    /// Members visited to count external holds before and after selection.
    pub hold_visits: usize,
}

struct Frame<M: Member> {
    key: M::Key,
    clients: usize,
    repairing: bool,
    suspended: bool,
    reselect: bool,
    own: Option<Result<M::Value, M::Error>>,
    circle: Option<M::Error>,
    stamp: Time,
    selected: Time,
}

impl<M: Member> Frame<M> {
    fn sample(&self) -> Sample<'_, M::Value, M::Error> {
        Sample {
            value: match &self.circle {
                Some(error) => Some(Err(error)),
                None => self.own.as_ref().map(Result::as_ref),
            },
            stamp: self.stamp,
        }
    }

    // Install every new error before the first internal read. On repair
    // ranks ensure the member runs before any reader sees its own value.
    fn prepare(&mut self, now: Time, circle: bool) -> bool {
        if circle && self.circle.is_none() {
            self.circle = Some(M::circle(self.key));
            self.stamp = now;
            return true;
        }
        if !circle && self.circle.take().is_some() {
            self.repairing = true;
        }
        false
    }

    fn publish(&mut self, now: Time, output: Output<M::Value, M::Error>) -> bool {
        let changed = std::mem::take(&mut self.repairing);
        let held = changed || self.own.is_some();
        let tick = matches!(output, Output::Publish(_));
        match output {
            Output::Hold => {}
            Output::Lose => self.own = None,
            Output::Publish(value) => self.own = Some(value),
        }
        if self.circle.is_some() {
            // The visible error was published in prepare, before any walk.
            return false;
        }
        if self.own.is_none() {
            if !held {
                return false;
            }
            self.stamp = -now;
        } else if tick || changed {
            self.stamp = now;
        } else {
            return false;
        }
        true
    }
}

/// One host of joined meshes. Requests made after a turn reach the next
/// turn together (SVC-9, SVC-23). Slots cannot be reused within a turn.
pub struct Mesh<M: Member> {
    now: Time,
    requests: BTreeMap<M::Key, isize>,
    index: BTreeMap<M::Key, u32>,
    frames: Vec<Option<Frame<M>>>,
    states: Vec<Option<M>>,
    links: Vec<Links>,
    free: Vec<u32>,
    select: Vec<u32>,
    wake: Vec<u32>,
    check: Vec<u32>,
    due: Ranked,
}

impl<M: Member> Default for Mesh<M> {
    fn default() -> Self {
        Self {
            now: NEVER,
            requests: BTreeMap::new(),
            index: BTreeMap::new(),
            frames: Vec::new(),
            states: Vec::new(),
            links: Vec::new(),
            free: Vec::new(),
            select: Vec::new(),
            wake: Vec::new(),
            check: Vec::new(),
            due: Ranked::default(),
        }
    }
}

impl<M: Member> Mesh<M> {
    /// Join once per client. A living member can already be sampled
    /// (SVC-37), even where only an inline reader held it.
    pub fn request(&mut self, key: M::Key) -> Option<Sample<'_, M::Value, M::Error>> {
        *self.requests.entry(key).or_default() += 1;
        self.read(key)
    }

    /// End one client's request. Must balance a join.
    pub fn release(&mut self, key: M::Key) {
        *self.requests.entry(key).or_default() -= 1;
    }

    /// Sample a requested key without adding another client.
    pub fn read(&self, key: M::Key) -> Option<Sample<'_, M::Value, M::Error>> {
        Some(self.frame(*self.index.get(&key)?).sample())
    }

    fn frame(&self, slot: u32) -> &Frame<M> {
        self.frames[slot as usize].as_ref().expect("live member")
    }

    /// Advance one host turn in virtual time. Supply both changes if the
    /// same key has a value tick and new selection data.
    pub fn cycle(
        &mut self,
        now: Time,
        feed: &M::Feed,
        changes: impl IntoIterator<Item = Change<M::Key>>,
    ) -> Counts {
        assert!(now > self.now);
        self.now = now;
        let mut counts = Counts::default();
        for (key, delta) in std::mem::take(&mut self.requests) {
            if delta == 0 {
                continue;
            }
            let s = self.ensure(key, 0, &mut counts);
            let frame = self.frames[s as usize].as_mut().unwrap();
            frame.clients = frame
                .clients
                .checked_add_signed(delta)
                .expect("unbalanced release");
            if frame.clients == 0 {
                self.check.push(s);
            }
        }
        // Client releases arrive before source ticks. Keep the old links
        // intact so an inline ask can resume the subgraph in this turn.
        for s in self.abandoned(&mut counts) {
            self.frames[s as usize].as_mut().unwrap().suspended = true;
        }
        for change in changes {
            let (Change::Tick(key) | Change::Select(key)) = change;
            if let Some(&s) = self.index.get(&key) {
                match change {
                    Change::Tick(_) => self.wake.push(s),
                    Change::Select(_) => self.select.push(s),
                }
            }
        }
        self.discover(feed, &mut counts);
        self.retire(&mut counts);
        for s in self.wake.drain(..) {
            if let Some(frame) = &mut self.frames[s as usize] {
                let i = s as usize;
                if frame.prepare(now, self.links[i].leader.is_some()) {
                    // Even a reader already on this circle needs the new
                    // input for its hidden result. Queue before any member
                    // runs so this cannot wake a member a second time.
                    order::wake_readers(&mut self.links, i, &mut self.due);
                }
                self.links[i].queue(s, &mut self.due);
            }
        }
        while let Some(s) = self.due.next_member() {
            self.compute(s, feed);
            counts.computations += 1;
        }
        counts
    }

    fn ensure(&mut self, key: M::Key, rank: i64, counts: &mut Counts) -> u32 {
        if let Some(&s) = self.index.get(&key) {
            return s;
        }
        let s = self.free.pop().unwrap_or_else(|| {
            let s = u32::try_from(self.frames.len()).expect("mesh slot limit");
            self.frames.push(None);
            self.states.push(None);
            self.links.push(Links::default());
            s
        });
        self.index.insert(key, s);
        self.states[s as usize] = Some(M::start(key));
        self.frames[s as usize] = Some(Frame {
            key,
            clients: 0,
            repairing: false,
            suspended: false,
            reselect: false,
            own: None,
            circle: None,
            stamp: NEVER,
            selected: NEVER,
        });
        self.links[s as usize].rank = rank;
        self.select.push(s);
        self.wake.push(s);
        counts.starts += 1;
        s
    }

    fn discover(&mut self, feed: &M::Feed, counts: &mut Counts) {
        let mut asks = Vec::new();
        let mut inputs = Vec::new();
        let mut changed = Vec::new();
        while let Some(s) = self.select.pop() {
            let i = s as usize;
            let frame = self.frames[i].as_mut().unwrap();
            if frame.suspended {
                frame.reselect = true;
                continue;
            }
            if frame.selected == self.now {
                continue;
            }
            frame.selected = self.now;
            counts.selections += 1;
            M::select(frame.key, feed, &mut asks);
            let rank = self.links[i].rank;
            inputs.clear();
            for key in asks.drain(..) {
                let t = self.ensure(key, rank - 1, counts);
                self.resume(t);
                inputs.push(t);
            }
            if inputs == self.links[i].inputs {
                continue;
            }
            self.wake.push(s);
            if self.links[i].leader.is_some()
                || inputs.iter().any(|&t| self.links[t as usize].rank >= rank)
            {
                changed.push(s);
            }
            std::mem::swap(&mut inputs, &mut self.links[i].inputs);
            for (place, &t) in inputs.iter().enumerate() {
                self.links[t as usize].readers.remove(&(s, place));
                self.check.push(t);
            }
            for place in 0..self.links[i].inputs.len() {
                let t = self.links[i].inputs[place];
                self.links[t as usize].readers.insert((s, place));
            }
        }
        order::reorder(&mut self.links, &changed, &mut self.wake);
    }

    fn resume(&mut self, s: u32) {
        if !self.frame(s).suspended {
            return;
        }
        let mut pending = vec![s];
        while let Some(t) = pending.pop() {
            let frame = self.frames[t as usize].as_mut().unwrap();
            if !frame.suspended {
                continue;
            }
            frame.suspended = false;
            if std::mem::take(&mut frame.reselect) {
                self.select.push(t);
            }
            pending.extend_from_slice(&self.links[t as usize].inputs);
        }
    }

    fn outside_holds(&self, s: u32) -> usize {
        let link = &self.links[s as usize];
        let readers = if let Some(root) = link.leader {
            link.readers
                .iter()
                .filter(|&&(r, _)| self.links[r as usize].leader != Some(root))
                .count()
        } else {
            link.readers.len()
        };
        readers + usize::from(self.frame(s).clients != 0)
    }

    // Simulate releases against an immutable graph. Count each component's
    // outside holds once per pass, after applying all client and edge edits.
    // A check only seeds the search. Each edge from a component found to be
    // abandoned then subtracts one hold, even if several target one member.
    fn abandoned(&self, counts: &mut Counts) -> Vec<u32> {
        let mut pending: Vec<_> = self.check.iter().map(|&s| (s, false)).collect();
        let mut remaining = HashMap::new();
        let mut abandoned = Vec::new();
        while let Some((s, released)) = pending.pop() {
            let root = self.links[s as usize].leader.unwrap_or(s);
            let group = self.links[root as usize].members(&root);
            let holds = match remaining.entry(root) {
                // A second seed reports no new loss of an outside edge.
                Entry::Occupied(_) if !released => continue,
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    counts.hold_visits += group.len();
                    entry.insert(group.iter().map(|&t| self.outside_holds(t)).sum::<usize>())
                }
            };
            if released {
                *holds -= 1;
            }
            if *holds != 0 {
                continue;
            }
            abandoned.extend_from_slice(group);
            for &t in group {
                for &input in &self.links[t as usize].inputs {
                    if self.links[input as usize].leader != Some(root) {
                        pending.push((input, true));
                    }
                }
            }
        }
        abandoned
    }

    fn retire(&mut self, counts: &mut Counts) {
        for t in self.abandoned(counts) {
            let i = t as usize;
            let frame = self.frames[i].take().unwrap();
            self.index.remove(&frame.key);
            self.states[i] = None;
            let links = std::mem::take(&mut self.links[i]);
            for (place, input) in links.inputs.into_iter().enumerate() {
                self.links[input as usize].readers.remove(&(t, place));
            }
            self.free.push(t);
            counts.stops += 1;
        }
        self.check.clear();
    }

    // A separate state column lets the computation borrow every result in
    // place, even its own circle error. No result needs Clone.
    fn compute(&mut self, s: u32, feed: &M::Feed) {
        let i = s as usize;
        self.links[i].taken();
        let inputs = self.links[i]
            .inputs
            .iter()
            .map(|&t| self.frames[t as usize].as_ref().unwrap().sample());
        let state = self.states[i].as_mut().unwrap();
        let key = self.frames[i].as_ref().unwrap().key;
        let output = state.compute(self.now, key, feed, inputs);
        let frame = self.frames[i].as_mut().unwrap();
        if frame.publish(self.now, output) {
            order::wake_readers(&mut self.links, i, &mut self.due);
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod graph_tests;
#[cfg(test)]
mod outside_tests;
#[cfg(test)]
pub(crate) use graph_tests::moving_reader;
