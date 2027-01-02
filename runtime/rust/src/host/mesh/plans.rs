//! MESH-2, MESH-4 to MESH-7. A plan per implementation and one
//! order for all of them. Holds include reads set aside from the order.
//!
//! [`Joined`] is what one run has of the joined meshes. A test drives it by
//! hand through [`Graphs`]. In the graph of a run it is the output of a node
//! (`outside`), which gives it the graph around in each turn.

use std::any::Any;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::num::NonZeroUsize;
use std::sync::Arc;

use super::super::{Wanted, number, slot_of};
use super::order::{self, Links};
use super::path::{Path, Way};
use crate::config::Settings;
use crate::failure::caught;
use crate::flow::Job;
use crate::graph::{self, Walked};
use crate::hints::{Hint, Hints};
use crate::keep::{Kept, Snapshot, Value};
use crate::memory::{Frame, Layout, Lower, Node, Off, Others, Slab};
use crate::outer::{Divided, MOST_SPLITS, Parent, Source, Splits, Tell, Up, tell};
use crate::publications::{Publications, Report};
use crate::reserve::{Limit, reserve};
use crate::sched::{RunState, Shared};
use crate::services::{Books, Closes, LENT, OwnBooks};
use crate::table::Table;
use crate::table::slots::Seen;
use crate::views::News;
use crate::wakes::Found;
use crate::wants::Wants;
use crate::{
    Cx, Failure, Failures, Given, Key, NEVER, NodeDesc, Out, Phase, Place, Plan, Step, Store,
    Stored, Time, Wire, Wiring,
};

/// The instance named by a wired ask (MESH-9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct InstanceKey(usize);
crate::stored::registered! { [] InstanceKey { Self(index) } }

impl InstanceKey {
    /// Index in order of first encounter in the wiring table.
    pub fn index(self) -> usize {
        self.0
    }
}

/// MESH-9. One registry for the meshes joined in line. O is the
/// program's identity for fixed options, including any type arguments.
pub struct Instances<O> {
    bound: usize,
    names: HashMap<&'static str, HashMap<(String, O), InstanceKey>>,
    count: usize,
}
impl<O: Eq + Hash> Instances<O> {
    /// Set the implementation bound per declaration.
    pub fn new(bound: usize) -> Self {
        Self {
            bound,
            names: HashMap::new(),
            count: 0,
        }
    }
    /// Reserve before following calls inside the plan. Only the first
    /// visit returns true, so a recursive call can use the same number.
    pub fn intern(
        &mut self,
        mesh: &'static str,
        path: &str,
        options: O,
        at: &'static str,
    ) -> Result<(InstanceKey, bool), Limit> {
        let names = self.names.entry(mesh).or_default();
        let name = (path.to_owned(), options);
        reserve(names, self.bound, name, at, || {
            let id = InstanceKey(self.count);
            self.count += 1;
            id
        })
    }
}

/// What names a member (MESH-2).
#[derive(Default, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Address<K>(pub(crate) InstanceKey, pub(crate) K);
crate::stored::registered! { [K: Key] Address<K> { Self(instance, key) } }

pub(crate) const MESH: &NodeDesc = &NodeDesc {
    name: "mesh",
    at: Place { file: "", line: 0 },
};

const IN_LINE: NodeDesc = NodeDesc {
    name: "mesh ask",
    at: Place { file: "", line: 0 },
};
/// What an ask in line says of itself.
pub(crate) static ASK: NodeDesc = IN_LINE;
/// MESH-5. The same of one that gives a designation. A failure names both alike, and
/// the address of the `static` tells them apart.
pub(crate) static ALIAS: NodeDesc = IN_LINE;

/// What a path says of a member of the mesh.
fn member_step<K: Key>(key: &K) -> Step {
    let key = caught(|| key.text()).unwrap_or_else(|_| "<unprintable>".into());
    Step {
        node: MESH,
        key: key.into(),
    }
}

// ERR-17. Preserve the inner path when prepending the mesh member.
fn member_error<K: Key>(mut failure: Failure, key: &K) -> Failure {
    failure.path.steps.insert(0, member_step(key));
    failure
}

/// MESH-5. A result that names the frame actually holding V. The
/// designation stays inside the host and never owns or copies V.
pub struct Alias<V>(
    pub(crate) u32,
    pub(crate) std::marker::PhantomData<fn(V) -> V>,
);
crate::stored::registered! { [V: Stored] Alias<V> { Self(slot, marker) } }
impl<V> Default for Alias<V> {
    fn default() -> Self {
        Self(0, std::marker::PhantomData)
    }
}

/// A value that a moving selection can compare across endpoints.
/// Whole publications transfer ownership on replacement. A collection
/// edited in place supplies an independent view of its earlier contents.
pub trait Moving: Stored + Sized {
    /// Copy the visible state at the previous publication time, if needed.
    #[doc(hidden)]
    const SNAPSHOT: Option<fn(&Self, Time) -> Self> = None;
}

// Both are replaced whole.
impl<T: Stored> Moving for Option<T> {}
impl<T: 'static + Send + Sync + ?Sized> Moving for Box<T> {}

/// Private copy of a mesh record field or dictionary entry. Record
/// implementations preserve child stamps without opting into capture.
pub(crate) trait SnapshotField {
    fn snapshot_field(&self) -> Self;
}

impl<T: Clone> SnapshotField for T {
    fn snapshot_field(&self) -> Self {
        self.clone()
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Retention(Option<Snapshot>);

impl Retention {
    pub(crate) fn of<V: Moving>() -> Self {
        fn snapshot<V: Moving>(old: &Value, stamp: Time) -> Box<Value> {
            let value = old.downcast_ref::<V>().expect("moving result type");
            Box::new(V::SNAPSHOT.expect("in-place result")(value, stamp))
        }
        Self(V::SNAPSHOT.is_some().then_some(snapshot::<V>))
    }
}
pub(crate) type Dispatch<K> = Arc<dyn Fn(InstanceKey, &K) -> usize + Send + Sync>;
type Circle<K> = Box<dyn Fn(&K) -> Box<Value> + Send + Sync>;
type Resolve = fn(&Value) -> u32;
type ResultOf = for<'a> fn(&Plan, Lower<'a>) -> (Time, &'a Value);

/// CTRL-13. The one node of an implementation whose value a moving reader can
/// want as it goes: the one that gives the members' result.
#[derive(Clone, Copy)]
struct Keeping {
    node: u32,
    /// The offset of that result: an output of the node, or a part of one.
    result: u32,
}

/// One implementation. All runs of the graph share it.
pub(crate) struct Template<K> {
    plan: Plan,
    result: ResultOf,
    /// What a walk of a member did to its result.
    news: Tell,
    /// `None` for an alias: its frame holds a designation, and the value lies at
    /// the endpoint.
    keeping: Option<Keeping>,
    alias: Option<Resolve>,
    circle: Circle<K>,
    ports: Box<[Port]>,
    /// The dictionaries around that its members read by key.
    by_key: Box<[Box<dyn Wanted>]>,
}

/// One value of the graph around that the members read.
pub(crate) struct Port {
    /// What is new there, as the host sees it and as a member does.
    pub(crate) outside: Tell,
    pub(crate) inside: Tell,
    pub(crate) source: Source,
}

/// What a member of an implementation takes from the graph around: nothing,
/// where there is none.
#[derive(Default)]
pub(crate) struct Ports {
    pub(crate) wholes: Box<[Port]>,
    pub(crate) by_key: Box<[Box<dyn Wanted>]>,
}

impl<K: Key> Template<K> {
    /// MESH-6. `circle` gives the value that a member shows on a circle. V
    /// need not be Copy or Clone. Panics if the plan gives no V.
    pub(crate) fn new<V: Stored>(plan: Plan, ports: Ports, circle: fn(&K) -> V) -> Self {
        fn output<'a, T: Stored>(plan: &Plan, frame: Lower<'a>) -> (Time, &'a Value) {
            let out = frame.output(plan.result::<T>().unwrap());
            (out.stamp(), out.inside())
        }
        let (result, news, alias, keeping): (ResultOf, Tell, Option<Resolve>, Option<Keeping>) =
            if plan.result_is::<Alias<V>>() {
                let link = plan.result::<Alias<V>>().unwrap();
                let giver = graph::node_of(&plan, plan.holder(link.offset()));
                assert!(
                    std::ptr::eq(giver, &ALIAS),
                    "forwarding requires a direct mesh_alias result"
                );
                (
                    output::<Alias<V>>,
                    tell(link),
                    Some(|v| v.downcast_ref::<Alias<V>>().unwrap().0),
                    None,
                )
            } else {
                let link = plan.result::<V>().expect("mesh result");
                (
                    output::<V>,
                    tell(link),
                    None,
                    Some(Keeping {
                        node: plan.holder(link.offset()),
                        result: link.offset(),
                    }),
                )
            };
        let Ports { wholes, by_key } = ports;
        Self {
            plan,
            result,
            news,
            keeping,
            alias,
            circle: Box::new(move |key| Box::new(circle(key))),
            ports: wholes,
            by_key,
        }
    }
}

/// The members of one implementation in one run.
struct Implementation<K> {
    of: Arc<Template<K>>,
    slab: Slab,
    free: Vec<u32>,
    next: u32,
    /// Which keys of the dictionaries around the members select, each member
    /// by its slot in the host.
    wants: Wants,
    seen: Vec<Seen>,
}

impl<K> Implementation<K> {
    fn new(of: Arc<Template<K>>) -> Self {
        Self {
            slab: Slab::new(of.plan.layout.clone()),
            free: Vec::new(),
            next: 0,
            wants: Wants::new(),
            seen: vec![Seen::default(); of.by_key.len()],
            of,
        }
    }
}

struct Edge {
    path: Path,
    input: Option<usize>,
    target: u32,
    held: Option<u32>,
    /// The turn in which it was last asked for.
    asked: u64,
    pending: bool,
    /// MESH-6, condition 6. A captured part had this ask and failed on a
    /// circle. It holds its target no more, but counts as a read of this turn.
    gone: bool,
}

#[derive(Default)]
struct Member {
    kind: usize,
    local: u32,
    clients: usize,
    live: bool,
    queued: Option<i64>,
    due: bool,
    /// The turn that last found it on a circle.
    confirmed: u64,
    /// The turn in which its visible result last ticked or was lost. A cycle
    /// can have several, so the stamp alone does not tell.
    published: u64,
    /// The walk in which it started, at the time that its frame has.
    begun: u64,
    /// CTRL-2, END-4. The ports that had no value for it since then. It cannot
    /// have lost one there, though the stamp says that one was.
    unseen: Vec<Option<Source>>,
    /// MESH-6, condition 6. Until then it shows the `err` of a broken circle.
    mends: Time,
    stamp: Time,
    source: Option<u32>,
    // Count concrete endpoints, even across chains of aliases.
    moving: usize,
    snapshot: Option<Snapshot>,
    circle: Option<Box<Value>>,
    edges: HashMap<usize, Edge>,
    // Parallel to Links.inputs. Swap-removal moves at most one index.
    active: Vec<usize>,
    /// How many selections it has had. Each has a number of its own.
    places: usize,
    holders: BTreeSet<(u32, usize)>,
}

impl Member {
    /// The members that its asks hold (MESH-4).
    fn holds(&self) -> impl Iterator<Item = u32> + '_ {
        let edges = self.edges.values();
        edges.filter(|edge| !edge.gone).map(|edge| edge.target)
    }
}

struct Ask<K> {
    address: Address<K>,
    path: Path,
    place: usize,
    waited: bool,
    moving: Option<Retention>,
    held: Option<u32>,
}

pub(crate) struct Reading<'a> {
    pub(crate) value: Option<&'a Value>,
    pub(crate) changed: bool,
    pub(crate) source: u32,
    pub(crate) previous: Option<&'a Value>,
}

/// What the selections of a member wrote in one walk. The host applies it when
/// the exclusive borrow of the frame has ended.
///
/// It is lent to the graphs of the member with the books of the run's instance,
/// and needs no lock of its own. The [`View`] beside it is only read, as threads
/// may share what a frame sees around it.
struct Journal<K> {
    asks: Vec<Ask<K>>,
    /// A map or branch can stop an ask without evaluating it, even across nested
    /// stops. These are the places whose edges the member lets go of.
    departed: Vec<usize>,
    /// See [`Member::places`].
    places: usize,
}

impl<K: Key> Closes for Journal<K> {}

/// What a selection finds around the member that it is in.
pub(crate) trait Access: Sync {
    /// Reads a member, and notes that in the journal. `place` is the number of
    /// the selection, which its first ask gives it, from 1 on. `path` gives the way
    /// down to it, which only a new one needs.
    fn ask<'a>(
        &'a self,
        state: &RunState,
        instance: InstanceKey,
        key: &dyn Any,
        path: &dyn Fn() -> Path,
        place: &mut Option<NonZeroUsize>,
        moving: Option<Retention>,
    ) -> Option<Reading<'a>>;
    /// The selection at `place` holds its member no more.
    fn depart(&self, state: &RunState, place: NonZeroUsize);
}

struct View<'a, K> {
    reader: u32,
    turn: u64,
    keys: &'a Table<Address<K>>,
    members: &'a [Member],
    links: &'a [Links],
    before: &'a [Implementation<K>],
    after: &'a [Implementation<K>],
    plan: &'a Plan,
    result: ResultOf,
    previous: &'a HashMap<u32, Box<Value>>,
    /// The other frames of the same implementation.
    others: Others<'a>,
}

impl<K> View<'_, K> {
    fn value(&self, s: u32) -> &Value {
        let m = &self.members[s as usize];
        if let Some(error) = &m.circle {
            return &**error;
        }
        self.frame_value(s)
    }

    fn frame_value(&self, s: u32) -> &Value {
        let m = &self.members[s as usize];
        if m.kind == self.before.len() {
            return (self.result)(self.plan, self.others.read(m.local)).1;
        }
        let other = if m.kind < self.before.len() {
            &self.before[m.kind]
        } else {
            &self.after[m.kind - self.before.len() - 1]
        };
        (other.of.result)(&other.of.plan, other.slab.read(m.local)).1
    }
}

/// The mesh itself stands where a `map` has the dictionaries that it splits. So
/// only the members of a mesh have a place for it.
impl<K: Key> Divided for View<'_, K> {
    fn held(&self, _: u32) -> bool {
        false
    }
    fn entry(&self, _: u32) -> Option<&(dyn Any + Send + Sync)> {
        None
    }
    fn mesh(&self) -> Option<&dyn Access> {
        Some(self)
    }
}

impl<K: Key> Access for View<'_, K> {
    fn depart(&self, state: &RunState, place: NonZeroUsize) {
        #[cfg(test)]
        crate::trial::count(|counts| counts.mesh += 1);
        let depart = |books: &mut Books| books.lent::<Journal<K>>().departed.push(place.get());
        state.in_books(depart).expect(LENT);
    }
    fn ask<'a>(
        &'a self,
        state: &RunState,
        instance: InstanceKey,
        key: &dyn Any,
        path: &dyn Fn() -> Path,
        place: &mut Option<NonZeroUsize>,
        moving: Option<Retention>,
    ) -> Option<Reading<'a>> {
        #[cfg(test)]
        crate::trial::count(|counts| counts.mesh += 1);
        let place = *place.get_or_insert_with(|| {
            let number = |books: &mut Books| {
                let places = &mut books.lent::<Journal<K>>().places;
                *places += 1;
                NonZeroUsize::new(*places).expect("fewer selections than numbers")
            };
            state.in_books(number).expect(LENT)
        });
        let place = place.get();
        // The edge of a selection keeps its path, also as the target changes.
        let known = self.members[self.reader as usize]
            .edges
            .contains_key(&place);
        let path = if known { Path::new() } else { path() };
        let address = Address(
            instance,
            key.downcast_ref::<K>().expect("mesh key type").clone(),
        );
        let i = self.reader as usize;
        let reader = &self.links[i];
        let target = self.keys.find(&address).filter(|&s| {
            let link = &self.links[s as usize];
            self.members[s as usize].live
                && (link.rank < reader.rank
                    || (reader.leader.is_some() && reader.leader == link.leader))
        });
        let reading = target.map(|s| {
            let m = &self.members[s as usize];
            let changed = m.published == self.turn
                || self.members[i]
                    .edges
                    .get(&place)
                    .is_none_or(|edge| edge.target != s || edge.pending);
            let source = m.source.unwrap_or(s);
            let value = (m.stamp > NEVER).then(|| self.value(source));
            // Follow the endpoint previously seen by this selection, never
            // today's path through an intermediate alias (CTRL-13).
            let previous = self.members[i]
                .edges
                .get(&place)
                .and_then(|edge| edge.held)
                .filter(|&old| old != source)
                .and_then(|old| {
                    if let Some(saved) = self.previous.get(&old) {
                        return Some(&**saved);
                    }
                    let prior = &self.members[old as usize];
                    // A self-read can only have seen the circle error.
                    // It lives outside the frame currently being written.
                    if prior.published != self.turn
                        && let Some(error) = &prior.circle
                    {
                        return Some(&**error);
                    }
                    (old != self.reader).then(|| self.frame_value(old))
                });
            Reading {
                value,
                changed,
                source,
                previous,
            }
        });
        let ask = Ask {
            address,
            path,
            place,
            waited: reading.is_none(),
            moving,
            held: reading
                .as_ref()
                .filter(|_| moving.is_some())
                .and_then(|r| r.value.map(|_| r.source)),
        };
        let note = |books: &mut Books| books.lent::<Journal<K>>().asks.push(ask);
        state.in_books(note).expect(LENT);
        reading
    }
}

/// Work in a turn. A pause is one unfinished walk, however many
/// selections a nested map made in that pass.
#[derive(Default, Debug)]
pub struct Work {
    /// Frames started.
    pub starts: usize,
    /// Frames stopped.
    pub stops: usize,
    /// Walks that reached the end.
    pub completed: usize,
    /// Walks left with a selection due.
    pub pauses: usize,
    /// Members checked for rank changes, including the fast path.
    pub rank_visits: usize,
    /// Selections visited for delivery, edits and reordering.
    pub edge_visits: usize,
    /// Displaced results or collection snapshots saved for moving readers.
    pub retained: usize,
}

/// What a turn sees around the host: the graph that it is a node of, and what
/// all bodies of the run reach.
#[derive(Clone, Copy)]
pub(crate) struct Around<'t> {
    pub(crate) host: Lower<'t>,
    pub(crate) shared: &'t Shared,
    /// Which walk of the graph around it is at this time (TIME-2), and what
    /// was published in that so far, where it is not the first.
    pub(crate) walk: u64,
    pub(crate) report: Option<Report<'t>>,
}

impl<'t> Around<'t> {
    /// What a member that started then sees of its host, but for the others.
    fn up(self, started: Time, unseen: &'t [Option<Source>], stops: bool) -> Up<'t> {
        Up {
            host: self.host,
            parent: Some(Parent {
                report: self.report,
                unseen,
            }),
            splits: &[None; MOST_SPLITS],
            slots: &[],
            valid: 0,
            arrived: 0,
            started,
            stops,
        }
    }

    /// CTRL-2, END-4. The start of a member, negated where that was in an
    /// earlier walk at the time `now`: it can have lost an input since.
    fn started(self, start: Time, begun: u64, now: Time) -> Time {
        if start == now && begun != self.walk {
            -start
        } else {
            start
        }
    }
}

/// A living member, as one who asks from outside finds it (MESH-3).
pub(crate) struct Shown<'a> {
    /// Its slot and generation. No other member of the run has both.
    pub(crate) member: (u32, u32),
    /// When its result last ticked, or lost its value, negated.
    pub(crate) stamp: Time,
    /// Whether that was in the last turn of the mesh.
    pub(crate) ticked: bool,
    pub(crate) value: Option<&'a Value>,
}

/// The joined meshes of one run (MESH-8). K can be a tagged key for several.
pub(crate) struct Joined<K> {
    select: Dispatch<K>,
    kinds: Vec<Implementation<K>>,
    keys: Table<Address<K>>,
    members: Vec<Member>,
    links: Vec<Links>,
    requests: Vec<(Address<K>, isize)>,
    due: BTreeSet<(i64, u32)>,
    retiring: BTreeSet<u32>,
    /// The asks that are [gone](Edge::gone), by the member that made them.
    broken: Vec<(u32, usize)>,
    /// The members of the circles that these broke, with their generations.
    /// Each shows its own result in the cycle that mends them.
    repairs: Vec<(u32, u32)>,
    /// When that is. There is one also where none of these members is left.
    mends_at: Option<Time>,
    now: Time,
    /// The number of the turn. A graph that is walked again gives a second one
    /// at one time.
    turn: u64,
    /// What the members published, where the graph is walked again.
    publications: Option<Box<Publications>>,
    hints: Hints,
    work: Work,
    previous: HashMap<u32, Box<Value>>,
    /// Lent while a member is walked.
    journal: Option<Box<Journal<K>>>,
    /// To the selections of the members.
    way: Way,
    /// Whether this turn did anything that one outside can see.
    changed: bool,
    /// ERR-17. A stop that failed after a member that did not start.
    unstopped: Option<Failure>,
}

/// Hand-wired joined meshes, driven by hand. The dispatch table chooses a
/// plan number once at member creation. [`Wiring::mesh`] puts the same into
/// the graph of a run.
pub struct Graphs<K> {
    joined: Joined<K>,
    shared: Shared,
    globals: Store,
    running: bool,
    /// A graph with no node, in place of the one around.
    root: Frame,
}

impl<K: Key> Graphs<K> {
    /// Begin a host and supply its hand-written implementation table.
    pub fn new(select: impl Fn(InstanceKey, &K) -> usize + Send + Sync + 'static) -> Self {
        let layout = Arc::new(Layout::new(Settings::default()));
        let mut root = Frame::empty(layout.size());
        root.make(&layout, 1, |_| Ok::<_, ()>(())).unwrap();
        // The turns have no instance around them, and lend their journal in its stead.
        let shared = Shared::new(Given::simulation());
        shared.state.enter(Arc::new(OwnBooks::new(&[])));
        Self {
            joined: Joined::new(Arc::new(select), &[]),
            shared,
            globals: Store::default(),
            running: false,
            root,
        }
    }

    /// Wire against the same global state as the preceding implementations
    /// (FN-9). Each run starts with one copy of the finished store.
    pub fn wire<V: Stored>(
        &mut self,
        build: impl FnOnce(&mut Wiring, Wire<K>) -> Wire<V>,
        circle: fn(&K) -> V,
    ) -> usize {
        assert!(!self.running, "wire before starting the mesh");
        let plan = Wiring::mesh_member(&mut self.globals, build);
        self.implementation(plan, circle)
    }

    /// Add an implementation, giving the error value shown on a circle
    /// (MESH-6). V need not be Copy or Clone. A plan forwarding V must
    /// return the wire from [`Wiring::mesh_alias`] directly. Registration
    /// panics for a different producer of the designation type.
    pub fn implementation<V: Stored>(&mut self, mut plan: Plan, circle: fn(&K) -> V) -> usize {
        assert!(!self.running, "wire before starting the mesh");
        if plan.clocked {
            self.shared.given.times_cycles();
        }
        self.globals.include(std::mem::take(&mut plan.globals));
        let template = Template::new(plan, Ports::default(), circle);
        let kinds = &mut self.joined.kinds;
        kinds.push(Implementation::new(Arc::new(template)));
        kinds.len() - 1
    }

    /// Join at the next turn (MESH-4).
    pub fn request(&mut self, instance: InstanceKey, key: K) {
        self.joined.request(Address(instance, key), true)
    }
    /// Release a matching request at the next turn.
    pub fn release(&mut self, instance: InstanceKey, key: K) {
        self.joined.request(Address(instance, key), false)
    }

    /// A live member's visible stamp and borrowed value. A negative
    /// stamp is the time of loss, negated (MESH-6).
    pub fn read<V: Stored>(&self, instance: InstanceKey, key: &K) -> Option<(Time, Option<&V>)> {
        let shown = self.joined.shown(&Address(instance, key.clone()))?;
        let value = shown
            .value
            .map(|value| value.downcast_ref().expect("mesh result type"));
        Some((shown.stamp, value))
    }

    /// Advance one turn in virtual time. On failure stop every frame,
    /// including a member whose map was waiting (ERR-8, MESH-4).
    pub fn cycle(&mut self, now: Time) -> Result<Work, Failure> {
        assert!(now > self.joined.now);
        // ERR-8. To copy a value of the store can run native code.
        let begun = caught(|| {
            if !self.running {
                self.shared.given.store = self.globals.snapshot();
                self.running = true;
            }
            // CAP-8. Members start inside the turn and share its clock.
            self.shared.given.begins(Phase::Run)
        })
        .unwrap_or_else(|said| Err(Failure::panicked(said, MESH, Phase::Run)));
        let around = Around {
            host: self.root.read(),
            shared: &self.shared,
            walk: 0,
            report: None,
        };
        if let Err(failure) = begun.and_then(|()| self.joined.cycle(now, around)) {
            let _ = self.end();
            return Err(failure);
        }
        Ok(std::mem::take(&mut self.joined.work))
    }

    /// Stop all remaining members once, even if a stop fails.
    pub fn end(&mut self) -> Result<(), Failure> {
        let around = Around {
            host: self.root.read(),
            shared: &self.shared,
            walk: 0,
            report: None,
        };
        let ended = self.joined.end(self.joined.now, around);
        self.running = false;
        ended
    }
}

/// Whether the wake of a member that a hint names is still to come.
fn find<K: Key>(
    keys: &Table<Address<K>>,
    members: &[Member],
    kinds: &mut [Implementation<K>],
    at: Time,
    hint: Hint,
) -> Found {
    let s = slot_of(hint.instance);
    let mut found = Found::Nothing;
    if keys.held(s) && number(s, keys.generation(s)) == hint.instance {
        let m = &members[s as usize];
        let kind = &mut kinds[m.kind];
        let job = Job::Find(kind.slab.one(m.local).0, at, &mut found);
        kind.of.plan.records.call(hint.node, job);
    }
    found
}

impl<K: Key> Joined<K> {
    /// No member yet.
    pub(crate) fn new(select: Dispatch<K>, kinds: &[Arc<Template<K>>]) -> Self {
        Self {
            select,
            kinds: kinds.iter().cloned().map(Implementation::new).collect(),
            keys: Table::default(),
            members: Vec::new(),
            links: Vec::new(),
            requests: Vec::new(),
            due: BTreeSet::new(),
            retiring: BTreeSet::new(),
            broken: Vec::new(),
            repairs: Vec::new(),
            mends_at: None,
            now: NEVER,
            turn: 0,
            publications: None,
            hints: Hints::new(),
            work: Work::default(),
            previous: HashMap::new(),
            journal: None,
            way: Way::default(),
            changed: false,
            unstopped: None,
        }
    }

    /// One who asks from outside joins or leaves a key, for the next turn.
    pub(crate) fn request(&mut self, address: Address<K>, join: bool) {
        self.requests.push((address, if join { 1 } else { -1 }))
    }

    /// The members, for one who hears of theirs by key.
    pub(crate) fn keys(&self) -> &Table<Address<K>> {
        &self.keys
    }

    /// Whether the last turn did anything that one outside can see.
    pub(crate) fn changed(&self) -> bool {
        self.changed
    }

    /// MESH-3, condition 4. The member that an ask names, if it lives.
    pub(crate) fn shown(&self, address: &Address<K>) -> Option<Shown<'_>> {
        let slot = self.keys.find(address)?;
        let m = &self.members[slot as usize];
        let value = (m.stamp > NEVER).then(|| {
            let m = &self.members[m.source.unwrap_or(slot) as usize];
            let Implementation { of, slab, .. } = &self.kinds[m.kind];
            m.circle
                .as_deref()
                .unwrap_or_else(|| (of.result)(&of.plan, slab.read(m.local)).1)
        });
        Some(Shown {
            member: (slot, self.keys.generation(slot)),
            stamp: m.stamp,
            ticked: m.published == self.turn,
            value,
        })
    }

    /// The visible result of a member ticked or lost its value.
    fn note(&mut self, s: u32) {
        let valid = self.members[s as usize].stamp > NEVER;
        self.members[s as usize].published = self.turn;
        self.keys.note(s, News::Value, valid);
        self.changed = true;
    }

    fn queue(&mut self, slot: u32) {
        let member = &mut self.members[slot as usize];
        member.due = true;
        if let Some(old) = member.queued.take() {
            self.due.remove(&(old, slot));
        }
        if member.live {
            let rank = self.links[slot as usize].rank;
            self.due.insert((rank, slot));
            member.queued = Some(rank);
        }
    }

    fn ensure(
        &mut self,
        around: Around<'_>,
        address: Address<K>,
        rank: i64,
    ) -> Result<u32, Failure> {
        if let Some(slot) = self.keys.find(&address) {
            self.resume(slot);
            return Ok(slot);
        }
        let kind = caught(|| {
            let kind = (self.select)(address.0, &address.1);
            assert!(kind < self.kinds.len(), "unknown mesh implementation");
            kind
        })
        .map_err(|said| member_error(Failure::panicked(said, MESH, Phase::Init), &address.1))?;
        let slot = self.keys.enter(address).expect("new member");
        if slot as usize == self.members.len() {
            self.members.push(Member::default());
            self.links.push(Links::default());
        }
        let Implementation {
            of,
            slab,
            free,
            next,
            ..
        } = &mut self.kinds[kind];
        let plan = &of.plan;
        let local = free.pop().unwrap_or_else(|| {
            let new = *next;
            *next += 1;
            new
        });
        let made = graph::make(plan, |inits| {
            slab.start(local, self.now, |start| inits.run(start))
        });
        if let Err(failure) = made {
            free.push(local);
            let failure = member_error(*failure, &self.keys.key(slot).1);
            self.keys.leave(slot);
            return Err(failure);
        }
        let failed_stops = around.shared.state.failed_stops();
        let started = caught(|| {
            let up = around.up(self.now, &[], false);
            let mut frame = slab.one(local).0.inside(&up);
            if let Some(key) = &plan.key {
                let at = *key
                    .at
                    .downcast_ref::<Off<Node<K, ()>>>()
                    .expect("member key");
                Out::new(&mut frame.again().split(at).1.out, self.now)
                    .write(self.keys.key(slot).1.clone());
                if around.report.is_some()
                    && let Some(all) = &mut self.publications
                {
                    all.record(slot, at.link(), News::Value);
                }
                for &node in &key.readers {
                    plan.levels.add(frame.due(), node);
                }
            }
            let id = number(slot, self.keys.generation(slot));
            let mut cx = Cx::new(self.now, id, &mut self.hints, true).of(plan, around.shared);
            cx.walk = around.walk;
            graph::start(plan, &mut frame, &mut cx)?;
            // MESH-2, CTRL-2. It sees each valid input now for the first time.
            let mut unseen = Vec::with_capacity(of.ports.len());
            for (port, hearers) in of.ports.iter().zip(&plan.ports) {
                let (news, valid, named) = (port.inside)(&frame.read(), self.now, None);
                unseen.push((!valid).then_some(port.source));
                hearers.wake(news, named, |nodes| {
                    for &node in nodes {
                        plan.levels.add(frame.due(), node);
                    }
                });
            }
            Ok(unseen)
        })
        .unwrap_or_else(|said| {
            let first = Failure::panicked(said, MESH, Phase::Start);
            Err(Failures::new(first, Ok(())))
        });
        let unseen = match started {
            Ok(unseen) => unseen,
            Err(Failures { first, stop }) => {
                let key = &self.keys.key(slot).1;
                let state = &around.shared.state;
                state.stops_inside(failed_stops, || member_step(key));
                let failure = member_error(first, key);
                // ERR-17. The start failure takes precedence over cleanup.
                if let Some(stop) = stop {
                    self.unstopped.get_or_insert(member_error(*stop, key));
                }
                let _ = self.release_frame(slot, kind, local);
                return Err(failure);
            }
        };
        self.members[slot as usize] = Member {
            kind,
            local,
            live: true,
            begun: around.walk,
            unseen,
            ..Member::default()
        };
        self.links[slot as usize].rank = rank;
        self.work.starts += 1;
        self.changed = true;
        self.queue(slot);
        Ok(slot)
    }

    // A member that loses its last hold can come back with its entire
    // unfinished walk. Its timers and due bits stay in place (MESH-4).
    fn resume(&mut self, s: u32) {
        if self.members[s as usize].live {
            return;
        }
        let mut stack = vec![s];
        while let Some(t) = stack.pop() {
            let m = &mut self.members[t as usize];
            if m.live {
                continue;
            }
            m.live = true;
            self.retiring.remove(&t);
            self.work.edge_visits += m.edges.len();
            stack.extend(m.holds());
            if m.due {
                self.queue(t)
            }
        }
    }

    // Only the region below a lost hold can become unreachable. Include
    // aside edges here: they ceased to order, but still hold their keys.
    fn suspend(&mut self, mut lost: Vec<u32>) {
        let mut region = HashSet::new();
        while let Some(s) = lost.pop() {
            let m = &self.members[s as usize];
            if m.live && m.clients == 0 && region.insert(s) {
                self.work.edge_visits += m.edges.len();
                lost.extend(m.holds());
            }
        }
        for &s in &region {
            let m = &self.members[s as usize];
            for &(r, _) in &m.holders {
                self.work.edge_visits += 1;
                if !region.contains(&r) && self.members[r as usize].live {
                    lost.push(s);
                    break;
                }
            }
        }
        while let Some(s) = lost.pop() {
            if region.remove(&s) {
                self.work.edge_visits += self.members[s as usize].edges.len();
                lost.extend(self.members[s as usize].holds());
            }
        }
        for s in region {
            let m = &mut self.members[s as usize];
            m.live = false;
            self.retiring.insert(s);
            if let Some(rank) = m.queued.take() {
                self.due.remove(&(rank, s));
            }
        }
    }

    fn signal(&mut self, r: u32, place: usize) {
        let m = &mut self.members[r as usize];
        let kind = &mut self.kinds[m.kind];
        let edge = m.edges.get_mut(&place).expect("a reader has its edge");
        let frame = kind.slab.one(m.local).0;
        self.way.wake(&kind.of.plan, frame, &mut edge.path);
        self.queue(r)
    }

    fn publish(&mut self, s: u32) {
        let i = s as usize;
        let readers = std::mem::take(&mut self.links[i].readers);
        for &(r, place) in &readers {
            self.work.edge_visits += 1;
            // A read already made this turn either saw this publication
            // or is still waiting for it. It cannot wake a second time.
            if self.members[r as usize].edges[&place].asked != self.turn {
                self.signal(r, place);
            }
        }
        self.links[i].readers = readers;
    }

    fn detach(&mut self, s: u32, p: usize) {
        let i = s as usize;
        let m = &mut self.members[i];
        let edge = m.edges.get_mut(&p).unwrap();
        if let Some(at) = edge.input.take() {
            self.work.edge_visits += 1;
            self.links[edge.target as usize].readers.remove(&(s, p));
            self.links[i].inputs.swap_remove(at);
            m.active.swap_remove(at);
            if let Some(moved) = m.active.get(at) {
                m.edges.get_mut(moved).unwrap().input = Some(at);
            }
        }
    }

    fn attach(&mut self, s: u32, p: usize) {
        let i = s as usize;
        let m = &mut self.members[i];
        let edge = m.edges.get_mut(&p).unwrap();
        edge.input = Some(m.active.len());
        m.active.push(p);
        self.links[i].inputs.push(edge.target);
        self.links[edge.target as usize].readers.insert((s, p));
        self.work.edge_visits += 1;
    }

    // mesh.md §3. Lowering the target preserves every incoming rank
    // constraint. Its own inputs must stay strictly below the new rank.
    fn lower(&mut self, s: u32, target: u32) -> bool {
        let i = target as usize;
        let rank = self.links[s as usize].rank;
        if self.links[i].rank < rank {
            return true;
        }
        self.work.rank_visits += 1;
        if s == target || self.links[i].leader.is_some() {
            return false;
        }
        for &t in &self.links[i].inputs {
            self.work.edge_visits += 1;
            if self.links[t as usize].rank >= rank - 1 {
                return false;
            }
        }
        self.links[i].rank = rank - 1;
        if self.members[i].due {
            self.queue(target)
        }
        true
    }

    // MESH-5. An uphill ask can change the rank of a member that
    // is already queued. Reinsert only the affected due members.
    fn rank(&mut self, changed: &[u32]) {
        for s in order::reorder(&mut self.links, changed, &mut Vec::new()) {
            self.work.rank_visits += 1;
            self.work.edge_visits +=
                self.links[s as usize].inputs.len() + self.links[s as usize].readers.len();
            if self.members[s as usize].due {
                self.queue(s)
            }
        }
    }

    fn aside(&mut self, edges: Vec<(u32, usize)>) {
        let mut changed = BTreeSet::new();
        for (s, p) in edges {
            self.detach(s, p);
            self.signal(s, p);
            changed.insert(s);
        }
        let changed: Vec<_> = changed.into_iter().collect();
        self.rank(&changed);
    }

    // MESH-6. When a previous circle becomes due, question all
    // internal reads together. Its errors remain visible until repair.
    fn recheck(&mut self, root: u32) {
        let mut edges = Vec::new();
        for &s in &self.links[root as usize].group {
            self.work.edge_visits += self.links[s as usize].readers.len();
            for &(reader, p) in &self.links[s as usize].readers {
                if self.links[reader as usize].leader == Some(root) {
                    edges.push((reader, p));
                }
            }
        }
        self.aside(edges);
    }

    // MESH-5, MESH-6. Walk backwards from the new reader on every
    // path through the provisional component. Stop at the first old
    // edge on each path. It still holds its target but no longer
    // orders it. Only a component proved by today's reads is a circle.
    fn order(&mut self, s: u32) -> Result<(), Failure> {
        self.rank(&[s]);
        while let Some(root) = self.links[s as usize].leader {
            let mut seen = BTreeSet::new();
            let mut stack = vec![s];
            let mut edges = Vec::new();
            while let Some(t) = stack.pop() {
                if !seen.insert(t) {
                    continue;
                }
                self.work.edge_visits += self.links[t as usize].readers.len();
                for &(r, p) in &self.links[t as usize].readers {
                    if self.links[r as usize].leader != Some(root) {
                        continue;
                    }
                    if self.members[r as usize].edges[&p].asked == self.turn {
                        stack.push(r);
                    } else {
                        edges.push((r, p));
                    }
                }
            }
            if !edges.is_empty() {
                self.aside(edges);
                continue;
            }
            for t in seen {
                let m = &mut self.members[t as usize];
                m.confirmed = self.turn;
                if m.circle.is_none() {
                    let key = &self.keys.key(t).1;
                    m.circle = Some(caught(|| (self.kinds[m.kind].of.circle)(key)).map_err(
                        |said| member_error(Failure::panicked(said, MESH, Phase::Run), key),
                    )?);
                    m.source = None;
                    m.stamp = self.now;
                    self.note(t);
                    self.publish(t);
                }
            }
            break;
        }
        Ok(())
    }

    fn release_previous(&mut self, held: Option<u32>) {
        if let Some(source) = held
            && self.keys.held(source)
        {
            let m = &mut self.members[source as usize];
            m.moving -= 1;
            if m.moving == 0 {
                m.snapshot = None;
            }
        }
    }

    fn remove_edge(&mut self, s: u32, p: usize) -> u32 {
        self.detach(s, p);
        let target = self.members[s as usize].edges.remove(&p).unwrap().target;
        self.members[target as usize].holders.remove(&(s, p));
        target
    }

    // MESH-4, MESH-6, MESH-7. A part that held this ask has stopped, so the
    // target loses the hold. On a circle that can only be a captured part
    // that failed: whatever else stops an ask does so before the asks of
    // the turn, and those of earlier turns are set aside by then. The read
    // then keeps its circle whole until the turn ends (`mend`).
    fn depart(&mut self, s: u32, p: usize) -> Option<u32> {
        let i = s as usize;
        let edge = self.members[i].edges.get_mut(&p)?;
        let target = edge.target;
        let held = edge.held.take();
        let leader = self.links[i].leader;
        let circle = leader.is_some() && self.links[target as usize].leader == leader;
        edge.gone = circle && edge.input.is_some();
        let gone = edge.gone;
        self.release_previous(held);
        if gone {
            self.members[target as usize].holders.remove(&(s, p));
            self.broken.push((s, p));
        } else {
            self.remove_edge(s, p);
        }
        Some(target)
    }

    // MESH-6, condition 6. The turn is over. Take the asks that are gone out
    // of the order. Gives who made them, and all who were on their circles.
    fn mend(&mut self) -> (BTreeSet<u32>, BTreeSet<u32>) {
        let broken = std::mem::take(&mut self.broken);
        // The parts of one circle can all fail. Visit its members once.
        let mut roots = BTreeSet::new();
        for (s, _) in &broken {
            let link = &self.links[*s as usize];
            let root = link.leader.expect("the circle stays until now");
            roots.insert(root);
        }
        let mut circles = BTreeSet::new();
        for root in roots {
            circles.extend(&self.links[root as usize].group);
        }
        let mut readers = BTreeSet::new();
        for (s, p) in broken {
            self.remove_edge(s, p);
            readers.insert(s);
        }
        (readers, circles)
    }

    // MESH-4/5. Only the asks made or stopped during this walk can
    // change a hold. A steady leg keeps both of its list entries.
    fn apply(
        &mut self,
        around: Around<'_>,
        s: u32,
        mut journal: Box<Journal<K>>,
    ) -> Result<(), Failure> {
        let i = s as usize;
        let mut lost = Vec::new();
        let mut uphill = false;
        for ask in journal.asks.drain(..) {
            self.work.edge_visits += 1;
            let p = ask.place;
            let target = self.ensure(around, ask.address, self.links[i].rank - 1)?;
            let old = self.members[i].edges.get(&p).and_then(|edge| edge.held);
            // Waiting replaces the ordering edge but the selection still
            // needs the endpoint it saw on the preceding turn.
            let held = if ask.waited { old } else { ask.held };
            if held != old {
                self.release_previous(old);
                if let Some(source) = held {
                    let m = &mut self.members[source as usize];
                    m.moving += 1;
                    m.snapshot = ask.moving.expect("moving reader").0;
                }
            }
            let mut path = ask.path;
            if let Some(edge) = self.members[i].edges.get_mut(&p) {
                if edge.target == target {
                    edge.asked = self.turn;
                    edge.held = held;
                    edge.pending &= ask.waited;
                    if edge.input.is_none() {
                        uphill |= !self.lower(s, target);
                        self.attach(s, p);
                    }
                    continue;
                }
                // The same selection, whose hops may be looked up already.
                path = std::mem::take(&mut edge.path);
                lost.push(self.remove_edge(s, p));
            }
            uphill |= !self.lower(s, target);
            self.members[i].edges.insert(
                p,
                Edge {
                    path,
                    target,
                    held,
                    input: None,
                    asked: self.turn,
                    pending: ask.waited,
                    gone: false,
                },
            );
            self.members[target as usize].holders.insert((s, p));
            self.attach(s, p);
        }
        for p in journal.departed.drain(..) {
            self.work.edge_visits += 1;
            lost.extend(self.depart(s, p));
        }
        // Its space serves for the next walk of the turn.
        self.journal = Some(journal);
        if uphill {
            self.order(s)?;
        }
        lost.retain(|&t| {
            self.members[t as usize]
                .holders
                .range((s, 0)..=(s, usize::MAX))
                .next()
                .is_none()
        });
        if !lost.is_empty() {
            self.suspend(lost);
        }
        Ok(())
    }

    fn walk(&mut self, around: Around<'_>, s: u32) -> Result<(), Failure> {
        let i = s as usize;
        let m = &self.members[i];
        let (before, rest) = self.kinds.split_at_mut(m.kind);
        let (kind, after) = rest.split_first_mut().unwrap();
        let Implementation {
            of, slab, wants, ..
        } = kind;
        let plan = &of.plan;
        let (frame, others) = slab.one(m.local);
        let all = self.publications.as_deref();
        let report = all
            .filter(|_| around.report.is_some())
            .map(|all| all.frame(s));
        // CTRL-13. Whether a moving reader could still need the result that this
        // walk changes, and nobody kept it yet in this turn. That of a member on a
        // circle is the error, which lies apart.
        let keeps = m.moving != 0
            && (of.news)(&frame.read(), self.now, report).0 != News::Value
            && (of.result)(plan, frame.read()).0 > NEVER
            && (m.circle.is_none() || m.published == self.turn)
            && !self.previous.contains_key(&s);
        let keeping = of.keeping.filter(|_| keeps);
        let kept = keeping.map(|keeping| (keeping.node, Kept::new(keeping.result, m.snapshot)));
        let view = View {
            reader: s,
            turn: self.turn,
            keys: &self.keys,
            members: &self.members,
            links: &self.links,
            before,
            after,
            plan,
            result: of.result,
            previous: &self.previous,
            others,
        };
        let started = around.started(frame.read().started(), m.begun, self.now);
        let splits: Splits<'_> = [Some(&view), None, None, None];
        let up = Up {
            splits: &splits,
            ..around.up(started, &m.unseen, false)
        };
        let mut frame = frame.inside(&up);
        let id = number(s, self.keys.generation(s));
        let mut cx = Cx::new(self.now, id, &mut self.hints, true)
            .of(plan, around.shared)
            .wanting(s, wants);
        cx.walk = around.walk;
        if around.report.is_some() {
            cx.publications = self.publications.as_deref_mut();
        }
        let failed_stops = around.shared.state.failed_stops();
        let mut journal = self.journal.take().unwrap_or_else(|| {
            Box::new(Journal {
                asks: Vec::new(),
                departed: Vec::new(),
                places: 0,
            })
        });
        journal.places = m.places;
        let state = &around.shared.state;
        state.in_books(|books| books.lend(journal)).expect(LENT);
        let walked = match &kept {
            Some((node, kept)) => graph::walk_keeping(plan, &mut frame, &mut cx, (*node, kept)),
            None => graph::walk(plan, &mut frame, &mut cx),
        };
        let journal = state.in_books(Books::give_back::<Journal<K>>).expect(LENT);
        let (news, _, _) = (of.news)(&frame.read(), self.now, cx.report());
        let (stamp, result) = (of.result)(plan, frame.read());
        let source = of.alias.map(|resolve| resolve(result));
        self.members[i].places = journal.places;
        if let Some(old) = kept.and_then(|(_, kept)| kept.into_value()) {
            self.work.retained += 1;
            self.previous.insert(s, old);
        }
        let key = &self.keys.key(s).1;
        state.stops_inside(failed_stops, || member_step(key));
        let walked = walked.map_err(|f| member_error(*f, key))?;
        self.apply(around, s, journal)?;
        if walked == Walked::Waits {
            self.work.pauses += 1;
            self.queue(s);
        } else {
            self.work.completed += 1;
            let m = &mut self.members[i];
            if self.links[i].leader.is_none()
                && m.mends <= self.now
                && (m.circle.is_some() || news == News::Value)
            {
                if let Some(error) = m.circle.take() {
                    if m.moving != 0 {
                        self.work.retained += 1;
                        self.previous.insert(s, error);
                    } else {
                        caught(|| drop(error)).map_err(|said| {
                            member_error(
                                Failure::panicked(said, MESH, Phase::Run),
                                &self.keys.key(s).1,
                            )
                        })?;
                    }
                }
                m.source = source;
                m.stamp = if stamp > NEVER { self.now } else { -self.now };
                self.note(s);
                self.publish(s);
            }
        }
        Ok(())
    }

    fn alarms(&mut self) {
        let now = self.now;
        while let Some(hint) = self.hints.take_due(now, |at, hint| {
            find(&self.keys, &self.members, &mut self.kinds, at, hint)
        }) {
            let s = slot_of(hint.instance);
            self.wake(s, &[hint.node]);
        }
    }

    /// Makes nodes of a member due, and the member.
    fn wake(&mut self, s: u32, nodes: &[u32]) {
        let m = &self.members[s as usize];
        let kind = &mut self.kinds[m.kind];
        let mut frame = kind.slab.one(m.local).0;
        for &node in nodes {
            kind.of.plan.levels.add(frame.due(), node);
        }
        self.queue(s);
    }

    /// MESH-2, condition 3. What the members take from the graph around: a
    /// `feed`, and the entries that they select of a `subscribe`. One that is
    /// let go of in this turn keeps what it hears, in case it comes back.
    fn gather(&mut self, around: Around<'_>) {
        let host = &around.host;
        let now = self.now;
        let mut news = Vec::new();
        for (nth, kind) in self.kinds.iter().enumerate() {
            let ports = kind.of.ports.iter().zip(&kind.of.plan.ports);
            for (at, (port, hearers)) in ports.enumerate() {
                let (what, valid, named) = (port.outside)(host, now, around.report);
                // Before a further walk no member started at this time. A loss
                // proves that there was a value.
                if around.report.is_some() && (valid || what == News::Value) {
                    for m in &mut self.members {
                        if m.kind == nth
                            && let Some(unseen) = m.unseen.get_mut(at)
                        {
                            *unseen = None;
                        }
                    }
                }
                hearers.wake(what, named, |hearing| {
                    news.push((nth, hearing.to_vec()));
                });
            }
        }
        if !news.is_empty() {
            for s in 0..self.members.len() as u32 {
                if self.keys.held(s) {
                    for (kind, nodes) in &news {
                        if self.members[s as usize].kind == *kind {
                            self.wake(s, nodes);
                        }
                    }
                }
            }
        }
        let mut wanting = Vec::new();
        for Implementation {
            of, wants, seen, ..
        } in &mut self.kinds
        {
            for (nth, dict) in of.by_key.iter().enumerate() {
                let mut wake = |s, node| wanting.push((s, node));
                dict.gather(host, now, &mut seen[nth], wants, nth, &mut wake);
            }
        }
        for (s, node) in wanting {
            self.wake(s, &[node]);
        }
    }

    // Slab::clear marks the slot empty before running destructors.
    // Detach it first so neither rollback nor end can retry this frame.
    fn release_frame(&mut self, s: u32, index: usize, local: u32) -> Result<(), Failure> {
        self.hints.retire(number(s, self.keys.generation(s)));
        self.keys.leave(s);
        self.changed = true;
        let kind = &mut self.kinds[index];
        kind.wants.leave(s);
        let cleared = caught(|| kind.slab.clear(local));
        kind.free.push(local);
        cleared.map_err(|said| {
            member_error(
                Failure::panicked(said, MESH, Phase::Stop),
                &self.keys.key(s).1,
            )
        })
    }

    fn stop(&mut self, around: Around<'_>, s: u32) -> Result<(), Failure> {
        let i = s as usize;
        let m = std::mem::take(&mut self.members[i]);
        for (p, e) in m.edges {
            if e.held != Some(s) {
                self.release_previous(e.held);
            }
            self.work.edge_visits += 1;
            self.links[e.target as usize].readers.remove(&(s, p));
            self.members[e.target as usize].holders.remove(&(s, p));
        }
        self.links[i] = Links::default();
        let kind = &mut self.kinds[m.kind];
        let frame = kind.slab.one(m.local).0;
        let started = around.started(frame.read().started(), m.begun, self.now);
        let up = around.up(started, &m.unseen, true);
        let failed_stops = around.shared.state.failed_stops();
        let ended = graph::end(
            &kind.of.plan,
            &mut frame.inside(&up),
            self.now,
            around.walk,
            u32::MAX,
            around.shared,
        );
        let key = &self.keys.key(s).1;
        let state = &around.shared.state;
        state.stops_inside(failed_stops, || member_step(key));
        let ended = ended.map_err(|failure| member_error(failure, key));
        let cleared = self.release_frame(s, m.kind, m.local);
        let dropped = caught(|| drop(m.circle)).map_err(|said| {
            member_error(
                Failure::panicked(said, MESH, Phase::Stop),
                &self.keys.key(s).1,
            )
        });
        // ERR-17.6. These follow the failures of the nodes, which are noted already.
        for failure in [&cleared, &dropped]
            .into_iter()
            .filter_map(|r| r.as_ref().err())
        {
            state.stop_failed(failure);
        }
        self.work.stops += 1;
        ended.and(cleared).and(dropped)
    }

    fn turn(&mut self, around: Around<'_>) -> Result<(), Failure> {
        self.gather(around);
        // MESH-6, condition 6. Who is on no circle now shows its own result.
        // A further walk in the cycle of the circle leaves it as it is.
        if self.mends_at.is_some_and(|at| at <= self.now) {
            self.mends_at = None;
            for (s, generation) in std::mem::take(&mut self.repairs) {
                if self.keys.held(s) && self.keys.generation(s) == generation {
                    self.queue(s);
                }
            }
        }
        let mut deltas = Vec::<(Address<K>, isize)>::new();
        let mut entries = HashMap::new();
        for (key, delta) in self.requests.drain(..) {
            let p = *entries.entry(key.clone()).or_insert_with(|| {
                deltas.push((key, 0));
                deltas.len() - 1
            });
            deltas[p].1 += delta;
        }
        let mut lost = Vec::new();
        for (key, delta) in deltas {
            if delta == 0 {
                continue;
            }
            let s = self.ensure(around, key, 0)?;
            let m = &mut self.members[s as usize];
            m.clients = m
                .clients
                .checked_add_signed(delta)
                .expect("balanced requests");
            if m.clients == 0 {
                lost.push(s);
            }
        }
        self.suspend(lost);
        self.alarms();
        while let Some((_, s)) = self.due.pop_first() {
            let i = s as usize;
            self.members[i].queued = None;
            // MESH-6. Recheck a previous circle only when it is due.
            if let Some(root) = self.links[i].leader
                && self.members[i].confirmed != self.turn
            {
                self.recheck(root);
                continue;
            }
            self.members[i].due = false;
            self.walk(around, s)?;
        }
        if !self.broken.is_empty() {
            self.mends_at = Some(self.now + 1);
        }
        let (readers, circles) = self.mend();
        for s in std::mem::take(&mut self.retiring) {
            self.stop(around, s)?;
        }
        // A circle that lost a member lost it by an ask that is gone, so all
        // that is left of it reaches one of these.
        let readers: Vec<_> = readers.into_iter().filter(|s| self.keys.held(*s)).collect();
        if !readers.is_empty() {
            self.rank(&readers);
        }
        for s in circles {
            if self.keys.held(s) {
                self.members[s as usize].mends = self.now + 1;
                self.repairs.push((s, self.keys.generation(s)));
            }
        }
        Ok(())
    }

    /// One turn, in virtual time. There is one in each walk of the graph around
    /// that reaches the host (TIME-2). After a failure the caller [ends](Self::end)
    /// the members, also one whose map was waiting (ERR-8, MESH-4).
    pub(crate) fn cycle(&mut self, now: Time, around: Around<'_>) -> Result<(), Failure> {
        assert!(now >= self.now, "a turn lies before the last one");
        self.now = now;
        self.turn += 1;
        if around.report.is_some() {
            self.publications.get_or_insert_with(Box::default).clear();
        }
        self.work = Work::default();
        self.changed = false;
        self.keys.begin(now);
        let mut result = caught(|| self.turn(around))
            .unwrap_or_else(|said| Err(Failure::panicked(said, MESH, Phase::Run)));
        for (slot, old) in self.previous.drain() {
            let dropped = caught(|| drop(old)).map_err(|said| {
                member_error(
                    Failure::panicked(said, MESH, Phase::Run),
                    &self.keys.key(slot).1,
                )
            });
            result = result.and(dropped);
        }
        self.keys.finish();
        // G5. A turn that asked much leaves no space behind.
        if let Some(journal) = &mut self.journal {
            journal.asks = Vec::new();
            journal.departed = Vec::new();
        }
        result
    }

    /// After a turn: forgets the keys that no member selects any more.
    pub(crate) fn settle(&mut self, cx: &mut Cx<'_>) {
        for Implementation { of, wants, .. } in &mut self.kinds {
            if !of.by_key.is_empty() {
                // The host is in the root, where no host around wakes it by key.
                wants.settle(|_| None, cx);
            }
        }
    }

    /// When the host has its next turn, for a wake of a member or to mend a
    /// circle (MESH-6, condition 6), or `NEVER`.
    pub(crate) fn next_turn(&mut self) -> Time {
        let wakes = self
            .hints
            .first_wake(|at, hint| find(&self.keys, &self.members, &mut self.kinds, at, hint));
        self.mends_at
            .into_iter()
            .chain(wakes)
            .min()
            .unwrap_or(NEVER)
    }

    /// Stops all members that are left once, even if a stop fails (CRUN-6).
    /// `now` is the time of the last cycle.
    pub(crate) fn end(&mut self, now: Time, around: Around<'_>) -> Result<(), Failure> {
        self.now = now;
        let mut result = self.unstopped.take().map_or(Ok(()), Err);
        let slots: Vec<_> = self.keys.members().collect();
        for s in slots {
            result = result.and(self.stop(around, s));
        }
        self.due.clear();
        self.retiring.clear();
        self.broken.clear();
        self.repairs.clear();
        self.mends_at = None;
        self.requests.clear();
        self.hints = Hints::new();
        result
    }
}

// TIME-11, MESH-4. Only the surviving member keeps its future wake.
#[test]
fn retiring_members_unlink_their_pending_hints() {
    let mut host = Graphs::new(|_, _: &i64| 0);
    let id = InstanceKey::default();
    host.wire(|w, _| w.replay(vec![(0, 1_i64), (1000, 2)]), |_| -1);
    host.request(id, 0);
    for turn in 1..=64 {
        host.request(id, 1);
        host.cycle(2 * turn - 1).unwrap();
        assert_eq!(host.joined.hints.len(), 2);
        host.release(id, 1);
        host.cycle(2 * turn).unwrap();
        assert_eq!(host.joined.hints.len(), 1);
    }
    host.cycle(1001).unwrap();
    assert_eq!(host.read::<i64>(id, &0), Some((1001, Some(&2))));
    assert_eq!(host.joined.hints.len(), 0);
    host.end().unwrap();
}
