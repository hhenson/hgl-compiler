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
//! * An outside ask sends its key and reads the host's result. It carries
//!   dependence across the call as a subscribe does (MESH-3, SVC-23).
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

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;

use hgl_analyser::hir::{Body, Expr, LocalId, TypePackArgument};
use hgl_analyser::{Argument as GenericArgument, Program};
use hgl_diagnostics::Location;

use super::{BodyId, Id};
use crate::instances::Instances;
use crate::meshes::View;
use crate::numbered::Numbered;

mod calls;
mod generics;
mod shape;
mod state;
mod walk;

pub use shape::{Certainty, Flow, Source};

use generics::Generics;
use shape::Shape;
use state::{Exit, Known, Path, State};

/// A call of a service, a channel or a mesh, by its place in [`Flows::calls`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CallId(usize);

/// A call of a service, a channel or a mesh: what it names, and where it is
/// written. One place in a body that two graphs compose for two generic
/// arguments is two.
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub struct ServiceCall {
    /// The interface or mesh. All paths of a mesh share one host, so
    /// its path is omitted here (MESH-8).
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
    /// Each call of a service, a channel or a mesh that it composes, in the graphs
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
    /// GEN-39d: even a nested dispatch can change this body's summary.
    view: Option<View>,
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

/// The previous round is read under this key. Repeated calls from
/// this frame can also share the search for their relevant budgets.
struct Frame {
    key: Key,
    /// Whether the call into this frame is on a dispatch round (GEN-39g).
    on_round: bool,
    budgets: HashMap<Visit, (usize, Budget)>,
}

/// Budgets under which this invocation has given a conditional answer.
/// Only those answers can gain certainty from an active call.
struct Seen {
    number: usize,
    /// Longest chain including this call, capped at KNOWN_DEPTH.
    height: usize,
    /// The common conditional answer, if all such walks agree.
    common: Option<Exit>,
    room: u64,
    depths: BTreeMap<BodyId, usize>,
}

/// Direct calls made during composition, including calls that read an
/// active body. Only search them for budgets that could change an answer.
#[derive(Default)]
struct Calls {
    children: HashMap<Visit, HashSet<Visit>>,
    seen: HashMap<Rc<Invocation>, Seen>,
    distinct: HashMap<BodyId, usize>,
    /// Paths ending without recursion, computed once per visit.
    base: HashMap<Visit, Option<Exit>>,
    /// A new outgoing edge can change a search only if the search
    /// examined that node. Interleaved calls elsewhere stay cheap.
    examined: HashSet<Visit>,
    revision: usize,
    #[cfg(test)]
    visits: usize,
}

impl Calls {
    fn record(&mut self, caller: Option<&Frame>, visit: &Visit) {
        let number = self.seen.len();
        // A vacant entry is the first sighting of these inputs.
        if let Entry::Vacant(entry) = self.seen.entry(visit.call.clone()) {
            entry.insert(Seen {
                number,
                height: 1,
                common: None,
                room: PASSES,
                depths: BTreeMap::new(),
            });
            let count = self.distinct.entry(visit.call.body).or_default();
            *count += 1;
            if *count == KNOWN_DEPTH {
                self.invalidate();
            }
        }
        let Some(caller) = caller else { return };
        let from = &caller.key.visit;
        if self
            .children
            .entry(from.clone())
            .or_default()
            .insert(visit.clone())
        {
            if self.examined.contains(from) {
                self.invalidate();
            }
            #[cfg(test)]
            {
                self.visits += 1;
            }
        }
    }

    /// Include a child's height even on a cache hit. Recursion has
    /// no finite bound, so it always warrants a depth check.
    fn returned(&mut self, parent: Option<&Frame>, child: &Visit) {
        if let Some(parent) = parent {
            let height = (self.seen[&child.call].height + 1).min(KNOWN_DEPTH);
            let caller = self.seen.get_mut(&parent.key.visit.call).unwrap();
            caller.height = caller.height.max(height);
        }
    }

    fn invalidate(&mut self) {
        self.revision += 1;
        self.examined.clear();
    }

    /// Record the budgets of the whole walk. A cached child can have
    /// lost precision just as a child composed here can.
    fn conditional(&mut self, key: &Key, exit: &Exit) {
        let seen = self.seen.get_mut(&key.visit.call).unwrap();
        if seen.room == PASSES && seen.depths.is_empty() {
            seen.common = Some(exit.clone());
        } else if seen.common.as_ref().is_some_and(|old| old != exit) {
            seen.common = None;
        }
        // An invocation cannot finish while it is also active. Its
        // changes can only affect searches in a future frame.
        seen.room = seen.room.min(key.visit.room);
        for (&body, &depth) in &key.budget.depths {
            let old = seen.depths.entry(body).or_default();
            *old = depth.max(*old);
        }
    }

    /// Keep depths of reachable bodies and the extra budget of any
    /// reachable active call that can refine a conditional answer.
    fn budget(&mut self, visit: &Visit, active: &mut [Frame]) -> Budget {
        if let Some((revision, budget)) = active.last().and_then(|frame| frame.budgets.get(visit))
            && *revision == self.revision
        {
            return budget.clone();
        }
        let mut budget = Budget::default();
        let mut callbacks = HashMap::new();
        let mut depths = BTreeMap::new();
        for frame in active.iter() {
            let caller = &frame.key.visit;
            let body = caller.call.body;
            let seen = &self.seen[&caller.call];
            let outer: Vec<_> = seen
                .depths
                .iter()
                .filter_map(|(&id, &limit)| {
                    let depth = depths.get(&id).copied().unwrap_or(0);
                    (depth < limit && self.distinct[&id] >= KNOWN_DEPTH).then_some((id, depth))
                })
                .collect();
            if (caller.room > seen.room || !outer.is_empty())
                && !(seen.common.is_some() && self.base.get(caller) == Some(&seen.common))
            {
                callbacks.insert(&caller.call, (seen.number, caller, outer));
            }
            // A repeat closes recursion. It takes KNOWN_DEPTH distinct
            // invocations to exhaust another body's depth.
            if body == visit.call.body || self.distinct[&body] >= KNOWN_DEPTH {
                let depth = depths.entry(body).or_insert(0);
                *depth = (*depth + 1).min(KNOWN_DEPTH);
            }
        }
        if let Some(depth) = depths.remove(&visit.call.body) {
            budget.depths.insert(visit.call.body, depth);
        }
        // Even if every level called the same body, a shallow walk
        // cannot spend the depth left by these callers.
        let height = self.seen[&visit.call].height;
        depths.retain(|_, depth| *depth + height > KNOWN_DEPTH);
        if callbacks.is_empty() && depths.is_empty() {
            return budget;
        }
        let mut pending = vec![visit];
        let mut reached = HashSet::new();
        while let Some(mut next) = pending.pop() {
            if let Some(depth) = depths.remove(&next.call.body) {
                budget.depths.insert(next.call.body, depth);
            }
            if let Some(&(number, caller, ref outer)) = callbacks.get(&next.call) {
                for &(id, depth) in outer {
                    budget.outer_depths.insert((number, id), depth);
                }
                if caller.room > next.room {
                    budget.rooms.insert(number, caller.room);
                }
                // A callback reads the active visit, including any
                // further callbacks on which that visit depends.
                next = caller;
            } else if let Some(frame) = active
                .iter()
                .find(|frame| frame.key.visit.call == next.call)
            {
                next = &frame.key.visit;
            }
            if !reached.insert(next) {
                continue;
            }
            self.examined.insert(next.clone());
            if let Some(children) = self.children.get(next) {
                #[cfg(test)]
                {
                    self.visits += children.len();
                }
                pending.extend(children);
            }
        }
        if let Some(frame) = active.last_mut() {
            frame
                .budgets
                .insert(visit.clone(), (self.revision, budget.clone()));
        }
        budget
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

/// The paths that can end before a recursive call returns (SVC-39).
/// A helper can itself use helpers. Share their exits only during
/// this base walk, whose starting body determines where recursion stops.
#[derive(Default)]
struct BaseWalk {
    /// The innermost body owns the dispatch sites in this walk (GEN-39g).
    active: Vec<BodyId>,
    helpers: HashMap<Visit, Option<Exit>>,
}

/// Reads what reaches what in the graphs of one program.
pub struct Flows<'a> {
    /// Bodies composed, excluding cache hits.
    #[cfg(test)]
    walks: usize,
    program: &'a Program,
    instances: &'a Instances,
    children: Children,
    view: Option<View>,
    /// The calls met, by where each is written.
    calls: Numbered<Location, ServiceCall>,
    /// The bodies whose walk is final. `None` for one that never ends.
    finished: HashMap<Key, Option<Exit>>,
    /// What is known so far of the bodies being walked, which call each
    /// other.
    round: HashMap<Key, Option<Exit>>,
    /// Those of them walked in this round.
    walked: HashSet<Key>,
    active: Vec<Frame>,
    invocations: Calls,
    base: BaseWalk,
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
            view: None,
            calls: Numbered::default(),
            finished: HashMap::new(),
            round: HashMap::new(),
            walked: HashSet::new(),
            active: Vec::new(),
            invocations: Calls::default(),
            base: BaseWalk::default(),
            recursive: false,
            changed: false,
            room: PASSES,
            generics: Generics::default(),
        }
    }

    /// GEN-39d: use the dispatch tables of this application or test.
    /// Without a view, programs are alternative wiring choices.
    pub fn set_view(&mut self, view: View) {
        if !self.program.dispatch_tables.is_empty() {
            self.view = Some(view);
        }
    }

    /// Body walks, edges recorded or examined and retained entries.
    #[cfg(test)]
    pub(crate) fn work(&self) -> (usize, usize, usize) {
        let calls = &self.invocations;
        let retained = calls.children.values().map(HashSet::len).sum::<usize>()
            + calls.seen.len()
            + calls.distinct.len()
            + calls.base.len()
            + calls.examined.len()
            + calls
                .seen
                .values()
                .map(|seen| seen.depths.len())
                .sum::<usize>();
        (self.walks, calls.visits, retained)
    }

    /// Each call met so far, at its [`CallId`].
    pub fn calls(&self) -> &[ServiceCall] {
        self.calls.values()
    }

    /// The call `id`.
    pub fn call(&self, id: CallId) -> &ServiceCall {
        &self.calls.values()[id.0]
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
        Some(summary(self.body(body, composed, given, active, false)))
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
        on_round: bool,
    ) -> Option<Exit> {
        if self.base.active.contains(&id) {
            return None;
        }
        let depth = self
            .active
            .iter()
            .filter(|frame| frame.key.visit.call.body == id);
        if depth.count() >= KNOWN_DEPTH {
            given.iter_mut().for_each(|given| given.known = None);
            generics.clear();
        }
        let known = given.iter().enumerate();
        let call = Rc::new(Invocation {
            view: self.view,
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
        if !self.base.active.is_empty() {
            if let Some(exit) = self.base.helpers.get(&visit) {
                return exit.clone();
            }
            let previous = std::mem::replace(&mut self.generics, generics);
            let exit = self.base_paths(id, body, given);
            self.generics = previous;
            self.base.helpers.insert(visit, exit.clone());
            return exit;
        }
        self.invocations.record(self.active.last(), &visit);
        let result = self.resolve(&visit, body, given, generics, on_round);
        self.invocations.returned(self.active.last(), &visit);
        result
    }

    /// Follow calls through other bodies, cutting a return to any
    /// body already on this path even when the arguments have changed.
    fn base_paths(&mut self, id: BodyId, body: &'a Body, given: Vec<Given>) -> Option<Exit> {
        self.base.active.push(id);
        #[cfg(test)]
        {
            self.walks += 1;
        }
        let exit = self.compose(body, given);
        self.base.active.pop();
        exit
    }

    /// Read a completed visit or compose it to a fixed point.
    fn resolve(
        &mut self,
        visit: &Visit,
        body: &'a Body,
        given: Vec<Given>,
        generics: Generics,
        on_round: bool,
    ) -> Option<Exit> {
        // Repeating the same inputs reads the active walk's previous
        // round. Spending another level here would forget even a constant
        // argument of a recursion whose length is unknown.
        if let Some(start) = self
            .active
            .iter()
            .position(|frame| frame.key.visit.call == visit.call)
        {
            self.recursive = true;
            self.invocations.seen.get_mut(&visit.call).unwrap().height = KNOWN_DEPTH;
            // GEN-39g.6: a layout reference keeps wiring alive even if
            // an ordinary helper is the first invocation to repeat. Count
            // the closing call and the calls after the first invocation.
            // The edge into that invocation lies outside the cycle.
            return self
                .round
                .get(&self.active[start].key)
                .cloned()
                .unwrap_or_else(|| {
                    let layout = on_round || self.active[start + 1..].iter().any(|f| f.on_round);
                    layout.then(Exit::default)
                });
        }
        let mut key = Key {
            budget: self.invocations.budget(visit, &mut self.active),
            visit: visit.clone(),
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
            let previous = std::mem::replace(&mut self.generics, generics.clone());
            // A branch that terminates without a recursive call is
            // present at every round. If those paths alone already give
            // the conditional answer, a callback cannot sharpen it.
            let seen = &self.invocations.seen[&key.visit.call];
            if seen.common.is_some()
                && (seen.room < key.visit.room || !seen.depths.is_empty())
                && !self.invocations.base.contains_key(&key.visit)
            {
                let base = self.base_paths(visit.call.body, body, given.clone());
                self.base.helpers.clear();
                self.invocations.base.insert(key.visit.clone(), base);
            }
            self.active.push(Frame {
                key: key.clone(),
                on_round,
                budgets: HashMap::new(),
            });
            #[cfg(test)]
            {
                self.walks += 1;
            }
            let mut next = self.compose(body, given.clone());
            self.generics = previous;
            self.active.pop();
            // This walk may have found a new path back to a caller.
            // Include that caller before sharing the result.
            key.budget = self.invocations.budget(&key.visit, &mut self.active);
            let before = self.round.get(&key).cloned().flatten();
            if round >= ROUNDS {
                next = state::either(next, before.clone(), |a, b| a.join(b, shape::Join::Choice));
            }
            if let Some(exit) = next.as_ref().filter(|exit| may_refine(exit)) {
                self.invocations.conditional(&key, exit);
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
    fn uncertain(flow: &Flow) -> bool {
        flow.sources().any(|source| {
            flow.depends(source) == Some(Certainty::Possible)
                || flow.step(source) == Some(Certainty::Possible)
        })
    }
    fn shape_uncertain(shape: &Shape) -> bool {
        match shape {
            Shape::Leaf(flow) => uncertain(flow),
            Shape::Each(child) => shape_uncertain(child),
            Shape::Parts(parts) => parts.iter().any(shape_uncertain),
        }
    }
    let record = &exit.record;
    shape_uncertain(&exit.result)
        || uncertain(&record.taken)
        || record.calls.values().any(|how| *how == Certainty::Possible)
        || record.sends.values().any(uncertain)
        || record.outputs.values().any(uncertain)
}

fn summary(end: Option<Exit>) -> Summary {
    let record = end.unwrap_or_default().record;
    Summary {
        calls: record.calls,
        sends: record.sends,
        outputs: record.outputs,
    }
}
