//! MESH-2, MESH-4 to MESH-6. A plan per implementation and one
//! order for all of them. Holds include reads set aside from the order.

use std::any::Any;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Mutex, Weak};

use super::order::{self, Links};
use crate::flow::Job;
use crate::graph::{self, Walked};
use crate::hints::Hints;
use crate::memory::{Frame, FrameMut, Layout, Lower, Node, Off, Others, Slab};
use crate::outer::Up;
use crate::table::Table;
use crate::wakes::Found;
use crate::{Cx, Failure, Given, Key, NEVER, Out, Plan, Stored, Time};

/// The instance named by a wired ask (MESH-9).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct InstanceKey(usize);
crate::stored::registered! { [] InstanceKey { Self(index) } }

/// Wiring failed at the ask that exceeded the per-declaration bound.
#[derive(Debug, PartialEq, Eq)]
pub struct Limit {
    /// Catalogued diagnostic (MESH-9).
    pub code: &'static str,
    /// Call site supplied by the wiring.
    pub at: &'static str,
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
        if let Some(&id) = names.get(&name) {
            return Ok((id, false));
        }
        if names.len() >= self.bound {
            return Err(Limit {
                code: "graph.instance_limit",
                at,
            });
        }
        let id = InstanceKey(self.count);
        self.count += 1;
        names.insert(name, id);
        Ok((id, true))
    }
}

#[derive(Default, Clone, PartialEq, Eq, Hash)]
struct Address<K>(InstanceKey, K);
crate::stored::registered! { [K: Key] Address<K> { Self(instance, key) } }

type Value = dyn Any + Send + Sync;
type Dispatch<K> = Box<dyn Fn(InstanceKey, &K) -> usize + Send + Sync>;
type Circle<K> = Box<dyn Fn(&K) -> Box<Value> + Send + Sync>;
type ResultOf = for<'a> fn(&Plan, Lower<'a>) -> (Time, &'a Value);
struct Implementation<K> {
    plan: Plan,
    slab: Slab,
    result: ResultOf,
    circle: Circle<K>,
    free: Vec<u32>,
    next: u32,
}

type Path = Vec<(u32, u32)>;
struct Edge {
    path: Path,
    lease: Weak<()>,
    target: u32,
    asked: Time,
    aside: bool,
    pending: bool,
}

#[derive(Default)]
struct Member {
    kind: usize,
    local: u32,
    clients: usize,
    live: bool,
    queued: Option<i64>,
    due: bool,
    confirmed: Time,
    stamp: Time,
    circle: Option<Box<Value>>,
    edges: Vec<Edge>,
    holders: BTreeSet<u32>,
}

struct Ask<K> {
    address: Address<K>,
    path: Path,
    lease: Weak<()>,
    waited: bool,
}

pub(crate) struct Reading<'a> {
    pub(crate) value: Option<&'a Value>,
    pub(crate) changed: bool,
}

/// The only operations available during a walk. The journal is applied
/// after the exclusive frame borrow ends. Shared frame views can
/// cross a scoped thread boundary (memory S7).
pub(crate) trait Access: Sync {
    fn ask<'a>(
        &'a self,
        others: Others<'a>,
        instance: InstanceKey,
        key: &dyn Any,
        path: Path,
        lease: Weak<()>,
    ) -> Option<Reading<'a>>;
}

struct View<'a, K> {
    reader: u32,
    now: Time,
    keys: &'a Table<Address<K>>,
    members: &'a [Member],
    links: &'a [Links],
    before: &'a [Implementation<K>],
    after: &'a [Implementation<K>],
    plan: &'a Plan,
    result: ResultOf,
    // Index the old selections once, even when a map asks for
    // hundreds of keys in one pass. Each weak handle keeps its
    // allocation unique until this edge is removed. Only its address
    // is used for equality. No pointer is recovered from the index.
    places: HashMap<usize, usize>,
    asks: Mutex<Vec<Ask<K>>>,
}

impl<K: Key> Access for View<'_, K> {
    fn ask<'a>(
        &'a self,
        others: Others<'a>,
        instance: InstanceKey,
        key: &dyn Any,
        path: Path,
        lease: Weak<()>,
    ) -> Option<Reading<'a>> {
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
            let changed = m.stamp.abs() == self.now
                || self.places.get(&lease.as_ptr().addr()).is_none_or(|&p| {
                    let edge = &self.members[i].edges[p];
                    edge.target != s || edge.pending
                });
            let value = if let Some(error) = &m.circle {
                Some(&**error)
            } else if m.stamp <= NEVER {
                None
            } else if m.kind == self.before.len() {
                Some((self.result)(self.plan, others.read(m.local)).1)
            } else {
                let other = if m.kind < self.before.len() {
                    &self.before[m.kind]
                } else {
                    &self.after[m.kind - self.before.len() - 1]
                };
                Some((other.result)(&other.plan, other.slab.read(m.local)).1)
            };
            Reading { value, changed }
        });
        self.asks.lock().expect("mesh ask journal").push(Ask {
            address,
            path,
            lease,
            waited: reading.is_none(),
        });
        reading
    }
}

/// Mark each host on the path and the actual selection in the last frame.
pub(crate) fn wake(plan: &Plan, mut frame: FrameMut<'_>, path: &[(u32, u32)]) {
    let node = path[0].0;
    plan.levels.add(frame.due(), node);
    if path.len() > 1 {
        plan.records.call(node, Job::Mesh(frame, path));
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
}

/// Hand-wired joined meshes. K can be a tagged key for several meshes.
/// The dispatch table chooses a plan number once at member creation.
pub struct Graphs<K> {
    select: Dispatch<K>,
    kinds: Vec<Implementation<K>>,
    keys: Table<Address<K>>,
    members: Vec<Member>,
    links: Vec<Links>,
    requests: Vec<(Address<K>, isize)>,
    due: BTreeSet<(i64, u32)>,
    retiring: BTreeSet<u32>,
    now: Time,
    hints: Hints,
    given: Given,
    root: Frame,
    work: Work,
}

impl<K: Key> Graphs<K> {
    /// Begin a host and supply its hand-written implementation table.
    pub fn new(select: impl Fn(InstanceKey, &K) -> usize + Send + Sync + 'static) -> Self {
        let layout = Arc::new(Layout::new());
        let mut root = Frame::empty(layout.size());
        root.make(&layout, 1, |_| Ok::<_, ()>(())).unwrap();
        Self {
            select: Box::new(select),
            kinds: Vec::new(),
            keys: Table::default(),
            members: Vec::new(),
            links: Vec::new(),
            requests: Vec::new(),
            due: BTreeSet::new(),
            retiring: BTreeSet::new(),
            now: NEVER,
            hints: Hints::new(),
            given: Given::simulation(),
            root,
            work: Work::default(),
        }
    }

    /// Add an implementation, giving the error value shown on a circle
    /// (MESH-6). V need not be Copy or Clone.
    pub fn implementation<V: Stored>(&mut self, plan: Plan, circle: fn(&K) -> V) -> usize {
        plan.result::<V>().expect("mesh result");
        let index = self.kinds.len();
        self.kinds.push(Implementation {
            slab: Slab::new(plan.layout.clone()),
            plan,
            result: |plan, frame| {
                let out = frame.output(plan.result::<V>().unwrap());
                (out.stamp(), out.inside())
            },
            circle: Box::new(move |key| Box::new(circle(key))),
            free: Vec::new(),
            next: 0,
        });
        index
    }

    /// Join at the next turn (MESH-4).
    pub fn request(&mut self, instance: InstanceKey, key: K) {
        self.requests.push((Address(instance, key), 1))
    }
    /// Release a matching request at the next turn.
    pub fn release(&mut self, instance: InstanceKey, key: K) {
        self.requests.push((Address(instance, key), -1))
    }

    /// A live member's visible stamp and borrowed value. A negative
    /// stamp is the time of loss, negated (MESH-6).
    pub fn read<V: Stored>(&self, instance: InstanceKey, key: &K) -> Option<(Time, Option<&V>)> {
        let slot = self.keys.find(&Address(instance, key.clone()))?;
        let m = &self.members[slot as usize];
        let kind = &self.kinds[m.kind];
        let value = (m.stamp > NEVER).then(|| {
            let value = m
                .circle
                .as_deref()
                .unwrap_or_else(|| (kind.result)(&kind.plan, kind.slab.read(m.local)).1);
            value.downcast_ref().expect("mesh result type")
        });
        Some((m.stamp, value))
    }

    fn queue(&mut self, s: u32) {
        let i = s as usize;
        let m = &mut self.members[i];
        m.due = true;
        if let Some(old) = m.queued.take() {
            self.due.remove(&(old, s));
        }
        if m.live {
            let rank = self.links[i].rank;
            self.due.insert((rank, s));
            m.queued = Some(rank);
        }
    }

    fn ensure(&mut self, address: Address<K>, rank: i64) -> Result<u32, Failure> {
        if let Some(s) = self.keys.find(&address) {
            self.resume(s);
            return Ok(s);
        }
        let index = (self.select)(address.0, &address.1);
        let s = self.keys.enter(address).expect("new member");
        let i = s as usize;
        if i == self.members.len() {
            self.members.push(Member::default());
            self.links.push(Links::default());
        }
        let kind = &mut self.kinds[index];
        let plan = &kind.plan;
        let local = kind.free.pop().unwrap_or_else(|| {
            let n = kind.next;
            kind.next += 1;
            n
        });
        let made = graph::make(plan, |inits| {
            kind.slab.start(local, self.now, |start| inits.run(start))
        });
        if let Err(failure) = made {
            self.keys.leave(s);
            return Err(*failure);
        }
        let mut frame = kind.slab.one(local).0;
        if let Some(key) = &plan.key {
            let at = *key
                .at
                .downcast_ref::<Off<Node<K, ()>>>()
                .expect("member key");
            Out::new(&mut frame.again().split(at).1.out, self.now)
                .write(self.keys.key(s).1.clone());
            for &node in &key.readers {
                plan.levels.add(frame.due(), node);
            }
        }
        let id = super::super::number(s, self.keys.generation(s));
        let mut cx = Cx::new(self.now, id, &mut self.hints, true).of(plan, &self.given);
        if let Err(failed) = graph::start(plan, &mut frame, &mut cx) {
            kind.slab.clear(local);
            self.keys.leave(s);
            return Err(failed.first);
        }
        self.members[i] = Member {
            kind: index,
            local,
            live: true,
            ..Member::default()
        };
        self.links[i].rank = rank;
        self.work.starts += 1;
        self.queue(s);
        Ok(s)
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
            stack.extend(m.edges.iter().map(|e| e.target));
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
                lost.extend(m.edges.iter().map(|e| e.target));
            }
        }
        for &s in &region {
            let m = &self.members[s as usize];
            if m.holders
                .iter()
                .any(|r| !region.contains(r) && self.members[*r as usize].live)
            {
                lost.push(s);
            }
        }
        while let Some(s) = lost.pop() {
            if region.remove(&s) {
                lost.extend(self.members[s as usize].edges.iter().map(|e| e.target));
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
        let m = &self.members[r as usize];
        let kind = &mut self.kinds[m.kind];
        wake(&kind.plan, kind.slab.one(m.local).0, &m.edges[place].path);
        self.queue(r)
    }

    fn publish(&mut self, s: u32) {
        let i = s as usize;
        let readers = std::mem::take(&mut self.links[i].readers);
        for &(r, place) in &readers {
            // A read already made this turn either saw this publication
            // or is still waiting for it. It cannot wake a second time.
            if self.members[r as usize].edges[place].asked != self.now {
                self.signal(r, place);
            }
        }
        self.links[i].readers = readers;
    }

    fn unlink(&mut self, s: u32) {
        let i = s as usize;
        self.links[i].inputs.clear();
        for (place, e) in self.members[i].edges.iter().enumerate() {
            self.links[e.target as usize].readers.remove(&(s, place));
        }
    }

    fn link(&mut self, s: u32) {
        let i = s as usize;
        for (place, e) in self.members[i].edges.iter().enumerate() {
            if !e.aside {
                self.links[i].inputs.push(e.target);
                self.links[e.target as usize].readers.insert((s, place));
            }
        }
    }

    // MESH-5. An uphill ask can change the rank of a member that
    // is already queued. Reinsert only the affected due members.
    fn rank(&mut self, changed: &[u32]) {
        for s in order::reorder(&mut self.links, changed, &mut Vec::new()) {
            if self.members[s as usize].due {
                self.queue(s)
            }
        }
    }

    fn aside(&mut self, edges: Vec<(u32, usize)>) {
        let mut changed = BTreeSet::new();
        for (s, p) in edges {
            self.members[s as usize].edges[p].aside = true;
            self.signal(s, p);
            changed.insert(s);
        }
        let changed: Vec<_> = changed.into_iter().collect();
        for &s in &changed {
            self.unlink(s);
            self.link(s);
        }
        self.rank(&changed);
    }

    // MESH-6. When a previous circle becomes due, question all
    // internal reads together. Its errors remain visible until repair.
    fn recheck(&mut self, root: u32) {
        let mut edges = Vec::new();
        for &s in &self.links[root as usize].group {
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
    fn order(&mut self, s: u32) {
        self.rank(&[s]);
        while let Some(root) = self.links[s as usize].leader {
            let mut seen = BTreeSet::new();
            let mut stack = vec![s];
            let mut edges = Vec::new();
            while let Some(t) = stack.pop() {
                if !seen.insert(t) {
                    continue;
                }
                for &(r, p) in &self.links[t as usize].readers {
                    if self.links[r as usize].leader != Some(root) {
                        continue;
                    }
                    if self.members[r as usize].edges[p].asked == self.now {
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
                m.confirmed = self.now;
                if m.circle.is_none() {
                    m.circle = Some((self.kinds[m.kind].circle)(&self.keys.key(t).1));
                    m.stamp = self.now;
                    self.publish(t);
                }
            }
            break;
        }
    }

    fn apply(
        &mut self,
        s: u32,
        asks: Vec<Ask<K>>,
        mut places: HashMap<usize, usize>,
    ) -> Result<(), Failure> {
        let i = s as usize;
        if asks.is_empty()
            && self.members[i]
                .edges
                .iter()
                .all(|e| e.lease.strong_count() != 0)
        {
            return Ok(());
        }
        let rank = self.links[i].rank;
        self.unlink(s);
        let mut old = std::mem::take(&mut self.members[i].edges);
        let mut lost = Vec::new();
        for edge in &old {
            if self.members[edge.target as usize].holders.remove(&s) {
                lost.push(edge.target);
            }
        }
        old.retain(|e| e.lease.strong_count() != 0);
        if old.len() != places.len() {
            places.clear();
            places.extend(
                old.iter()
                    .enumerate()
                    .map(|(p, e)| (e.lease.as_ptr().addr(), p)),
            );
        }
        let mut uphill = false;
        for ask in asks {
            let target = self.ensure(ask.address, rank - 1)?;
            let mut edge = Edge {
                target,
                path: ask.path,
                lease: ask.lease,
                asked: self.now,
                aside: false,
                pending: ask.waited,
            };
            if let Some(&p) = places.get(&edge.lease.as_ptr().addr()) {
                let prior = &old[p];
                edge.pending &= prior.pending || prior.target != target;
                uphill |= (prior.target != target || prior.aside)
                    && self.links[target as usize].rank >= rank;
                old[p] = edge;
            } else {
                uphill |= self.links[target as usize].rank >= rank;
                old.push(edge);
            }
        }
        for edge in &old {
            self.members[edge.target as usize].holders.insert(s);
        }
        lost.retain(|&t| !self.members[t as usize].holders.contains(&s));
        self.members[i].edges = old;
        self.link(s);
        if uphill {
            self.order(s);
        }
        if !lost.is_empty() {
            self.suspend(lost);
        }
        Ok(())
    }

    fn walk(&mut self, s: u32) -> Result<(), Failure> {
        let i = s as usize;
        let m = &self.members[i];
        let (before, rest) = self.kinds.split_at_mut(m.kind);
        let (kind, after) = rest.split_first_mut().unwrap();
        let plan = &kind.plan;
        let view = View {
            reader: s,
            now: self.now,
            keys: &self.keys,
            members: &self.members,
            links: &self.links,
            before,
            after,
            plan,
            result: kind.result,
            places: m
                .edges
                .iter()
                .enumerate()
                .map(|(p, e)| (e.lease.as_ptr().addr(), p))
                .collect(),
            asks: Mutex::default(),
        };
        let (frame, others) = kind.slab.one(m.local);
        let up = Up {
            host: self.root.read(),
            parent: None,
            splits: &[None, None],
            slots: &[],
            valid: 0,
            started: frame.read().started(),
            stops: false,
            others: Some(others),
            mesh: Some(&view),
            step: (0, 0),
        };
        let mut frame = frame.inside(&up);
        let id = super::super::number(s, self.keys.generation(s));
        let mut cx = Cx::new(self.now, id, &mut self.hints, true).of(plan, &self.given);
        let walked = graph::walk(plan, &mut frame, &mut cx).map_err(|f| *f)?;
        let stamp = (kind.result)(plan, frame.read()).0;
        let asks = view.asks.into_inner().expect("mesh ask journal");
        let places = view.places;
        self.apply(s, asks, places)?;
        if walked == Walked::Waits {
            self.work.pauses += 1;
            self.queue(s);
        } else {
            self.work.completed += 1;
            let m = &mut self.members[i];
            if self.links[i].leader.is_none()
                && (m.circle.take().is_some() || stamp.abs() == self.now)
            {
                m.stamp = if stamp > NEVER { self.now } else { -self.now };
                self.publish(s);
            }
        }
        Ok(())
    }

    fn alarms(&mut self) {
        let now = self.now;
        while let Some(hint) = self.hints.take_due(now, |at, hint| {
            let s = super::super::slot_of(hint.instance);
            let mut found = Found::Nothing;
            if self.keys.held(s)
                && super::super::number(s, self.keys.generation(s)) == hint.instance
            {
                let m = &self.members[s as usize];
                let kind = &mut self.kinds[m.kind];
                kind.plan.records.call(
                    hint.node,
                    Job::Find(kind.slab.one(m.local).0, at, &mut found),
                );
            }
            found
        }) {
            let s = super::super::slot_of(hint.instance);
            let m = &self.members[s as usize];
            let kind = &mut self.kinds[m.kind];
            kind.plan
                .levels
                .add(kind.slab.one(m.local).0.due(), hint.node);
            self.queue(s);
        }
    }

    fn stop(&mut self, s: u32) -> Result<(), Failure> {
        let i = s as usize;
        self.unlink(s);
        let m = std::mem::take(&mut self.members[i]);
        for e in m.edges {
            self.members[e.target as usize].holders.remove(&s);
        }
        self.links[i] = Links::default();
        let kind = &mut self.kinds[m.kind];
        let ended = graph::end(
            &kind.plan,
            &mut kind.slab.one(m.local).0,
            self.now,
            0,
            u32::MAX,
            &self.given,
        );
        kind.slab.clear(m.local);
        kind.free.push(m.local);
        self.keys.leave(s);
        self.work.stops += 1;
        ended
    }

    fn turn(&mut self) -> Result<(), Failure> {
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
            let s = self.ensure(key, 0)?;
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
                && self.members[i].confirmed != self.now
            {
                self.recheck(root);
                continue;
            }
            self.members[i].due = false;
            self.walk(s)?;
        }
        for s in std::mem::take(&mut self.retiring) {
            self.stop(s)?;
        }
        Ok(())
    }

    /// Advance one turn in virtual time. On failure stop every frame,
    /// including a member whose map was waiting (ERR-8, MESH-4).
    pub fn cycle(&mut self, now: Time) -> Result<Work, Failure> {
        assert!(now > self.now);
        self.now = now;
        self.keys.begin(now);
        let result = self.turn();
        self.keys.finish();
        if let Err(failure) = result {
            let _ = self.end();
            return Err(failure);
        }
        Ok(std::mem::take(&mut self.work))
    }

    /// Stop all remaining members once, even if a stop fails.
    pub fn end(&mut self) -> Result<(), Failure> {
        let mut result = Ok(());
        let slots: Vec<_> = self.keys.members().collect();
        for s in slots {
            result = result.and(self.stop(s));
        }
        self.due.clear();
        self.retiring.clear();
        self.requests.clear();
        self.hints = Hints::new();
        result
    }
}
