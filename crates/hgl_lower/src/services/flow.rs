//! Which connections reach which in a graph that calls or serves services
//! (SVC-23, SVC-25, SVC-39). Part of [`super`].
//!
//! ```text
//! an adaptor's body, or the call of a run's entry --[Flows]--> Summary
//! ```
//!
//! A [`Summary`] says, of each output an adaptor assigns and of each call
//! of a service, what reaches it: the inputs the adaptor serves and what
//! the services it calls give. Whether an output depends on an input
//! (SVC-23 item 1) is read from one summary, and a cycle of a run's
//! connections (SVC-39) from those of its entry and its adaptors together.
//! This module decides neither. It takes no plan of a run: a call is told
//! from another by what it names and where it is written.
//!
//! What it follows:
//!
//! * A graph called is followed inside, with what reaches the arguments of
//!   that call, so an argument that a graph ignores reaches nothing.
//! * A node, a lifted call and an operator join all they take to the whole
//!   of what they give.
//! * A child selected by structure is followed alone (EXPR-7). A
//!   dictionary and a growing list are one connection.
//! * An assignment into a place rebinds the root to what it was with that
//!   child replaced (EXPR-15).
//! * The selector of a temporal `if`, of a `switch` and of a `map` leads to
//!   all that its children give and send.
//! * A channel call gives arrivals, which come from nothing here (SVC-25),
//!   and nor do `status` and `error` of a channel.
//!
//! A condition that is an ordinary value chooses in wiring what is composed
//! (CTRL-1). Where the value is known the walk takes its branch. Where it
//! is not, what both branches agree on is [`Certainty::Certain`] and the
//! rest [`Certainty::Possible`], as is what depends on a number of passes
//! that only the building of the graph gives. A call does not say what it
//! leaves in the place given to a `var` parameter (FN-15), so that value is
//! not known after it. A path said to be certain is in every graph the body
//! builds. One said to be possible may be in none.
//!
//! * `shape` is what reaches one connection, by child;
//! * `state` is what the walk holds at one point, and how paths join;
//! * `walk` reads statements and expressions;
//! * `calls` reads calls, and what composes a temporal child.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use hgl_analyser::hir::{Body, Expr, LocalId, TypePackArgument};
use hgl_analyser::{Argument as GenericArgument, Program};
use hgl_diagnostics::Location;

use super::{BodyId, Id};
use crate::instances::Instances;

mod calls;
mod generics;
mod shape;
mod state;
mod walk;

pub use shape::{Certainty, Flow, Source};

use generics::Generics;
use shape::Shape;
use state::{Exit, Known, Path, State};

/// A call of a service or a channel, by its place in [`Flows::calls`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CallId(usize);

/// A call of a service or a channel: what it names, and where it is
/// written. One place in a body that two graphs compose for two generic
/// arguments is two.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ServiceCall {
    /// The interface.
    pub interface: Id,
    /// Its generic arguments (SVC-3b).
    pub generics: Vec<GenericArgument>,
    /// The types of its type pack.
    pub type_packs: Vec<TypePackArgument>,
    /// The path the call writes, or the function given (SVC-3 item 2,
    /// SVC-3a). With none it is the default instance, or for a channel
    /// the one at the path its adaptor is bound at (SVC-12).
    pub path: Option<String>,
    /// Where it is written.
    pub at: Location,
}

/// How a temporal child is judged: a branch of an `if` or a `switch` over
/// a connection, a member of a `map` or a `reduce`, or a `capture`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Children {
    /// Each connection in it is followed alone, as the language has it
    /// (SVC-39).
    Followed,
    /// An outermost child is one vertex, as a target may have it: all it
    /// reads leads to all it gives and sends. What a channel call in it is
    /// given straight from outside is not read by the child, as a target
    /// puts that send beside it.
    Whole,
}

/// What a graph does with services.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct Summary {
    /// Each call of a service or a channel that it composes, in the graphs
    /// it calls too, and whether it always does.
    pub calls: BTreeMap<CallId, Certainty>,
    /// What reaches the key, the request or the value that each call sends
    /// (SVC-39 item 2). A call that sends nothing has no entry.
    pub sends: BTreeMap<CallId, Flow>,
    /// What reaches each output that an adaptor assigns: of a service, and
    /// of a channel it serves, whose output SVC-23 item 2 does not judge.
    pub outputs: BTreeMap<Id, Flow>,
}

/// One set of facts a body is walked with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Invocation {
    body: BodyId,
    /// What reaches each parameter.
    given: Vec<Shape>,
    /// The text of each parameter whose value is known.
    known: Vec<(usize, String)>,
    /// Known generic arguments active while walking a declared body.
    generics: Vec<(Location, String)>,
}

/// SVC-39: an active invocation closes a recursion even when a loop has
/// spent some passes. A completed walk is specific to its remaining room.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Visit {
    call: Rc<Invocation>,
    room: u64,
}

/// SVC-39: the depths spent in bodies this walk can call, and any
/// extra passes or depth an active call has when read by recursion.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Budget {
    depths: BTreeMap<BodyId, usize>,
    rooms: BTreeMap<usize, u64>,
    outer_depths: BTreeMap<(usize, BodyId), usize>,
}

/// The visit and the enclosing budgets its result depends on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    visit: Visit,
    budget: Budget,
}

/// A stable number for the invocation and the least room it has been
/// called with, including calls that read an active invocation.
struct Seen {
    number: usize,
    least: u64,
    /// Greatest starting depths from which a walk ran out of knowns.
    limited: BTreeMap<BodyId, usize>,
}

/// The direct calls between walks. Keep no transitive sets.
#[derive(Default)]
struct Calls {
    children: HashMap<Visit, HashSet<Visit>>,
    seen: HashMap<Rc<Invocation>, Seen>,
    distinct: HashMap<BodyId, usize>,
    #[cfg(test)]
    visits: usize,
}

impl Calls {
    fn record(&mut self, caller: Option<&Key>, visit: &Visit) {
        let number = self.seen.len();
        let seen = self.seen.entry(visit.call.clone()).or_insert_with(|| {
            *self.distinct.entry(visit.call.body).or_default() += 1;
            Seen {
                number,
                least: visit.room,
                limited: BTreeMap::new(),
            }
        });
        seen.least = seen.least.min(visit.room);
        if let Some(caller) = caller {
            let children = self.children.entry(caller.visit.clone()).or_default();
            let _added = children.insert(visit.clone());
            #[cfg(test)]
            if _added {
                self.visits += 1;
            }
        }
    }

    /// An active call reached with more depth left can keep facts
    /// that this path lost. Remember which body's depth ran out.
    fn limit(&mut self, id: BodyId, active: &[Key]) {
        let mut depth = 0;
        for key in active {
            let call = &key.visit.call;
            if depth > 0 {
                let seen = self.seen.get_mut(call).unwrap();
                let old = seen.limited.entry(id).or_default();
                *old = depth.max(*old);
            }
            if call.body == id {
                depth += 1;
            }
        }
    }

    /// Restrict the key to calls the invocation can actually make.
    /// A cycle of bodies alone says nothing about a decreasing argument.
    fn budget(&mut self, visit: &Visit, active: &[Key], groups: &Groups) -> Budget {
        let mut budget = Budget::default();
        let group = groups.group(visit.call.body);
        let mut callbacks = HashMap::new();
        let mut depths = BTreeMap::new();
        for key in active {
            let caller = &key.visit;
            let body = caller.call.body;
            if groups.group(body) != group {
                continue;
            }
            let seen = &self.seen[&caller.call];
            let outer: Vec<_> = seen
                .limited
                .iter()
                .filter_map(|(&id, &limit)| {
                    let depth = depths.get(&id).copied().unwrap_or(0);
                    (depth < limit).then_some((id, depth))
                })
                .collect();
            if caller.room > seen.least || !outer.is_empty() {
                callbacks.insert(&caller.call, (seen.number, caller.room, outer));
            }
            // Always keep this body's own depth stable across the walk.
            // For another body, no path can exhaust its depth before
            // KNOWN_DEPTH distinct invocations exist: a repeat closes it.
            if body == visit.call.body || self.distinct[&body] >= KNOWN_DEPTH {
                let depth = depths.entry(body).or_insert(0);
                *depth = (*depth + 1).min(KNOWN_DEPTH);
            }
        }
        if callbacks.is_empty() && depths.is_empty() {
            return budget;
        }
        let mut pending = vec![visit];
        let mut reached = HashSet::new();
        while let Some(next) = pending.pop() {
            if !reached.insert(next) {
                continue;
            }
            if let Some(depth) = depths.remove(&next.call.body) {
                budget.depths.insert(next.call.body, depth);
            }
            if let Some(&(number, room, ref outer)) = callbacks.get(&next.call) {
                for &(id, depth) in outer {
                    budget.outer_depths.insert((number, id), depth);
                }
                if room > next.room {
                    budget.rooms.insert(number, room);
                }
                // The active call reads the previous round and stops here.
                continue;
            }
            if callbacks.is_empty() && depths.is_empty() {
                break;
            }
            if let Some(children) = self.children.get(next) {
                #[cfg(test)]
                {
                    self.visits += children.len();
                }
                pending.extend(
                    children
                        .iter()
                        .filter(|child| groups.group(child.call.body) == group),
                );
            }
        }
        budget
    }
}

/// One direction of a search for a new cycle. Advancing one edge at a
/// time lets the smaller side finish without scanning the larger one.
struct Search<'a> {
    graph: &'a HashMap<BodyId, HashSet<BodyId>>,
    reached: HashSet<BodyId>,
    pending: Vec<std::collections::hash_set::Iter<'a, BodyId>>,
}

impl<'a> Search<'a> {
    fn new(graph: &'a HashMap<BodyId, HashSet<BodyId>>, start: BodyId) -> Self {
        Self {
            graph,
            reached: HashSet::from([start]),
            pending: graph.get(&start).map(HashSet::iter).into_iter().collect(),
        }
    }

    fn advance(&mut self) -> bool {
        while let Some(edges) = self.pending.last_mut() {
            if let Some(&next) = edges.next() {
                if self.reached.insert(next)
                    && let Some(more) = self.graph.get(&next)
                {
                    self.pending.push(more.iter());
                }
                return true;
            }
            self.pending.pop();
        }
        false
    }
}

/// Strongly connected components of the observed body calls. Only
/// bodies in the same component can spend an enclosing body's budgets.
#[derive(Default)]
struct Groups {
    children: HashMap<BodyId, HashSet<BodyId>>,
    parents: HashMap<BodyId, HashSet<BodyId>>,
    member: HashMap<BodyId, BodyId>,
    #[cfg(test)]
    visits: usize,
}

impl Groups {
    fn group(&self, node: BodyId) -> BodyId {
        self.member.get(&node).copied().unwrap_or(node)
    }

    fn connect(&mut self, from: BodyId, to: BodyId) {
        if self.group(from) == self.group(to) || !self.children.entry(from).or_default().insert(to)
        {
            return;
        }
        self.parents.entry(to).or_default().insert(from);
        #[cfg(test)]
        {
            self.visits += 1;
        }
        if !self.parents.contains_key(&from) || !self.children.contains_key(&to) {
            return;
        }

        // Only nodes on paths from the callee back to the caller can
        // join the group. Intersect the two searches on the smaller side.
        let mut up = Search::new(&self.parents, from);
        let mut down = Search::new(&self.children, to);
        let (mut candidates, start, graph) = loop {
            if !up.advance() {
                break (up.reached, to, &self.children);
            }
            #[cfg(test)]
            {
                self.visits += 1;
            }
            if !down.advance() {
                break (down.reached, from, &self.parents);
            }
            #[cfg(test)]
            {
                self.visits += 1;
            }
        };
        let mut pending = vec![start];
        while let Some(node) = pending.pop() {
            if candidates.remove(&node) {
                self.member.insert(node, from);
                if let Some(edges) = graph.get(&node) {
                    #[cfg(test)]
                    {
                        self.visits += edges.len();
                    }
                    pending.extend(edges);
                }
            }
        }
    }
}

/// What a call gives one parameter.
#[derive(Debug, Clone, Default)]
struct Given {
    shape: Shape,
    known: Option<Known>,
}

/// The passes of composition loops that are walked one by one, those of a
/// loop inside another multiplied. Past it a pass stands for any.
const PASSES: u64 = 1 << 10;

/// How often a graph that calls itself is walked with the values it is
/// given known. Past it they are taken as unknown, so the walk ends.
const KNOWN_DEPTH: usize = 16;

/// The rounds after which the summaries of graphs that call each other are
/// joined with the round before, so that they settle.
const ROUNDS: usize = 16;

/// Reads what reaches what in the graphs of one program.
pub struct Flows<'a> {
    /// Bodies composed, excluding cache hits.
    #[cfg(test)]
    walks: usize,
    program: &'a Program,
    instances: &'a Instances,
    children: Children,
    calls: Vec<ServiceCall>,
    /// The bodies whose walk is final. `None` for one that never ends.
    finished: HashMap<Key, Option<Exit>>,
    /// What is known so far of the bodies being walked, which call each
    /// other.
    round: HashMap<Key, Option<Exit>>,
    /// Those of them walked in this round.
    walked: HashSet<Key>,
    active: Vec<Key>,
    bodies: Groups,
    invocations: Calls,
    /// True where this round read a body before its walk ended.
    recursive: bool,
    changed: bool,
    /// What is left of [`PASSES`] in the loops the walk is in.
    room: u64,
    /// Known generic arguments active for the declared body being walked.
    generics: Generics,
}

impl<'a> Flows<'a> {
    /// Reads the graphs of `program`, with a temporal child as `children`
    /// says.
    pub fn new(program: &'a Program, instances: &'a Instances, children: Children) -> Flows<'a> {
        Flows {
            #[cfg(test)]
            walks: 0,
            program,
            instances,
            children,
            calls: Vec::new(),
            finished: HashMap::new(),
            round: HashMap::new(),
            walked: HashSet::new(),
            active: Vec::new(),
            bodies: Groups::default(),
            invocations: Calls::default(),
            recursive: false,
            changed: false,
            room: PASSES,
            generics: Generics::default(),
        }
    }

    /// Body walks, edge visits and entries retained for recursion groups.
    #[cfg(test)]
    pub(crate) fn work(&self) -> (usize, usize, usize) {
        (
            self.walks,
            self.bodies.visits + self.invocations.visits,
            self.bodies
                .children
                .values()
                .map(HashSet::len)
                .sum::<usize>()
                + self
                    .bodies
                    .parents
                    .values()
                    .map(HashSet::len)
                    .sum::<usize>()
                + self.bodies.member.len()
                + self
                    .invocations
                    .children
                    .values()
                    .map(HashSet::len)
                    .sum::<usize>()
                + self.invocations.seen.len()
                + self.invocations.distinct.len()
                + self
                    .invocations
                    .seen
                    .values()
                    .map(|seen| seen.limited.len())
                    .sum::<usize>(),
        )
    }

    /// Each call met so far, at its [`CallId`].
    pub fn calls(&self) -> &[ServiceCall] {
        &self.calls
    }

    /// The call `id`.
    pub fn call(&self, id: CallId) -> &ServiceCall {
        &self.calls[id.0]
    }

    /// What `body` does, an adaptor's say, with the values of the
    /// `options` that are known: each a parameter's local, which is its
    /// position, and value code that reads no local. `None` where it has
    /// no body in HGL.
    pub fn graph(&mut self, body: BodyId, options: &[(LocalId, Rc<Expr>)]) -> Option<Summary> {
        self.graph_with_generics(body, options, &[])
    }

    /// [`Flows::graph`] with known generic arguments for a declared body that
    /// has no monomorphised instance (SVC-23, SVC-39).
    pub(super) fn graph_with_generics(
        &mut self,
        body: BodyId,
        options: &[(LocalId, Rc<Expr>)],
        generics: &[GenericArgument],
    ) -> Option<Summary> {
        let program = self.program;
        let composed = match body {
            BodyId::Declared((module, declaration)) => {
                program.modules[module].bodies.get(declaration)?.as_ref()?
            }
            BodyId::Instance(position) => &self.instances.at(position)?.body,
        };
        let count = options.iter().map(|(parameter, _)| parameter + 1).max();
        let mut given = vec![Given::default(); count.unwrap_or(0)];
        for (parameter, value) in options {
            given[*parameter].known = self.known(value, None);
        }
        let active = match body {
            BodyId::Declared(declaration) if !generics.is_empty() => {
                Generics::of(program, declaration, generics, &Generics::default())
            }
            _ => Generics::default(),
        };
        Some(summary(self.body(body, composed, given, active)))
    }

    /// What the call of a run's entry does.
    pub fn entry(&mut self, call: &Expr) -> Summary {
        let mut path = Path::at(State::default());
        self.expression(call, &mut path);
        summary(path.finish())
    }

    /// What `body` does with what it is `given`. `None` where no path
    /// through it ends, as far as this round knows.
    ///
    /// A graph that calls itself is walked again until its summary stays
    /// the same. In the first round the inner call has no path that ends,
    /// so a branch with it says nothing beside one that does.
    fn body(
        &mut self,
        id: BodyId,
        body: &'a Body,
        mut given: Vec<Given>,
        mut generics: Generics,
    ) -> Option<Exit> {
        let depth = self.active.iter().filter(|key| key.visit.call.body == id);
        let limited = depth.count() >= KNOWN_DEPTH;
        if limited {
            given.iter_mut().for_each(|given| given.known = None);
            generics.clear();
        }
        let exit = self.walk(id, body, given, generics);
        // Forgetting constants cannot weaken a dependency that is
        // still certain on every path. Only distinguish callbacks
        // when more depth could recover information, even on a hit.
        if limited && exit.as_ref().is_some_and(may_refine) {
            self.invocations.limit(id, &self.active);
        }
        exit
    }

    /// Resolve a call after applying the known depth limit.
    fn walk(
        &mut self,
        id: BodyId,
        body: &'a Body,
        given: Vec<Given>,
        generics: Generics,
    ) -> Option<Exit> {
        let known = given.iter().enumerate();
        let call = Rc::new(Invocation {
            body: id,
            given: given.iter().map(|given| given.shape.clone()).collect(),
            known: known
                .filter_map(|(index, given)| Some((index, given.known.as_ref()?.key.clone())))
                .collect(),
            generics: generics.key(self.program),
        });
        let visit = Visit {
            call,
            room: self.room,
        };
        if let Some(caller) = self.active.last() {
            self.bodies.connect(caller.visit.call.body, id);
        }
        self.invocations.record(self.active.last(), &visit);
        // Repeating the same inputs reads the active walk's previous
        // round. Spending another level here would forget even a constant
        // argument of a recursion whose length is unknown.
        if let Some(active) = self.active.iter().find(|key| key.visit.call == visit.call) {
            self.recursive = true;
            return self.round.get(active).cloned().flatten();
        }
        let mut key = Key {
            budget: self.invocations.budget(&visit, &self.active, &self.bodies),
            visit,
        };
        if let Some(done) = self.finished.get(&key) {
            return done.clone();
        }
        if self.walked.contains(&key) {
            return self.round.get(&key).cloned().flatten();
        }
        let root = self.active.is_empty();
        for round in 0.. {
            if root {
                (self.recursive, self.changed) = (false, false);
                self.walked.clear();
            }
            self.active.push(key.clone());
            let previous = std::mem::replace(&mut self.generics, generics.clone());
            #[cfg(test)]
            {
                self.walks += 1;
            }
            let mut next = self.compose(body, given.clone());
            self.generics = previous;
            self.active.pop();
            // This walk may have found a new path back to a caller.
            // Include that caller before sharing the result.
            key.budget = self
                .invocations
                .budget(&key.visit, &self.active, &self.bodies);
            let before = self.round.get(&key).cloned().flatten();
            if round >= ROUNDS {
                next = state::either(next, before.clone(), |a, b| a.join(b, shape::Join::Choice));
            }
            self.changed |= next != before;
            self.round.insert(key.clone(), next.clone());
            self.walked.insert(key.clone());
            if !root {
                return next;
            }
            if !self.recursive || !self.changed {
                for key in self.walked.drain() {
                    let done = self.round.get(&key).cloned().flatten();
                    self.finished.insert(key, done);
                }
                self.round.clear();
                return next;
            }
        }
        unreachable!("the rounds end only by a return")
    }

    /// Walks `body` once. A parameter is the local of its position.
    fn compose(&mut self, body: &Body, given: Vec<Given>) -> Option<Exit> {
        let mut state = State::default();
        for (local, given) in given.into_iter().enumerate() {
            state.bind(local, given.shape, given.known);
        }
        let mut path = Path::at(state);
        self.statements(&body.statements, &mut path);
        path.finish()
    }
}

/// A result that could be more precise with known arguments.
fn may_refine(exit: &Exit) -> bool {
    fn uncertain(shape: &Shape) -> bool {
        match shape {
            Shape::Leaf(flow) => flow.sources().any(|source| {
                flow.depends(source) == Some(Certainty::Possible)
                    || flow.step(source) == Some(Certainty::Possible)
            }),
            Shape::Each(child) => uncertain(child),
            Shape::Parts(parts) => parts.iter().any(uncertain),
        }
    }
    exit.record != state::Record::default() || uncertain(&exit.result)
}

fn summary(end: Option<Exit>) -> Summary {
    let record = end.unwrap_or_default().record;
    Summary {
        calls: record.calls,
        sends: record.sends,
        outputs: record.outputs,
    }
}
