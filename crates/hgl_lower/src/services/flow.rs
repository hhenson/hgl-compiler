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
use std::hash::Hash;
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

/// SVC-39: a repeated invocation closes a recursion even inside a loop
/// with fewer passes left. Reusing a completed walk also needs its budgets.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct Key {
    call: Rc<Invocation>,
    room: u64,
    budget: Budget,
}

/// SVC-39: share a fixed point at the same remaining depths, even
/// when different sequences of arguments lead to it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
struct Budget {
    entry: Option<RecursionEntry>,
    depths: BTreeMap<BodyId, usize>,
}

/// The invocation whose previous round a recursion can read and the
/// passes and depths available when the walk entered the group.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct RecursionEntry {
    call: Rc<Invocation>,
    room: u64,
    depths: BTreeMap<BodyId, usize>,
}

/// Strongly connected components of the calls seen so far. The body
/// graph tells which depth limits matter. The invocation graph tells
/// which calls can reach each other with the same arguments.
struct Groups<T> {
    children: HashMap<T, HashSet<T>>,
    parents: HashMap<T, Vec<T>>,
    /// Each nontrivial component names one member.
    member: HashMap<T, T>,
    /// Direct edges recorded or examined when a group grows.
    #[cfg(test)]
    visits: usize,
}

impl<T: Eq + Hash + Clone> Groups<T> {
    fn new() -> Self {
        Self {
            children: HashMap::new(),
            parents: HashMap::new(),
            member: HashMap::new(),
            #[cfg(test)]
            visits: 0,
        }
    }

    /// The representative is borrowed from the table or the argument.
    fn group<'g>(&'g self, node: &'g T) -> &'g T {
        self.member.get(node).unwrap_or(node)
    }

    #[cfg(test)]
    fn retained(&self) -> usize {
        self.children.values().map(HashSet::len).sum::<usize>()
            + self.parents.values().map(Vec::len).sum::<usize>()
            + self.member.len()
    }

    /// A new edge from `from` to `to` can only join nodes on paths
    /// back from `to` to `from`. Keep no transitive sets between calls.
    fn connect(&mut self, from: &T, to: &T) {
        if self.group(from) == self.group(to)
            || !self
                .children
                .entry(from.clone())
                .or_default()
                .insert(to.clone())
        {
            return;
        }
        self.parents
            .entry(to.clone())
            .or_default()
            .push(from.clone());
        #[cfg(test)]
        {
            self.visits += 1;
        }
        if !self.parents.contains_key(from) || !self.children.contains_key(to) {
            return;
        }

        // Find the nodes that can reach the caller. Of these, exactly
        // those reachable from the callee now belong to the same group.
        let mut ancestors = HashSet::new();
        let mut pending = vec![from];
        while let Some(node) = pending.pop() {
            if ancestors.insert(node)
                && let Some(parents) = self.parents.get(node)
            {
                #[cfg(test)]
                {
                    self.visits += parents.len();
                }
                pending.extend(parents);
            }
        }
        pending.push(to);
        while let Some(node) = pending.pop() {
            if ancestors.remove(node) {
                self.member.insert(node.clone(), from.clone());
                if let Some(children) = self.children.get(node) {
                    #[cfg(test)]
                    {
                        self.visits += children.len();
                    }
                    pending.extend(children);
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
    bodies: Groups<BodyId>,
    invocations: Groups<Rc<Invocation>>,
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
            bodies: Groups::new(),
            invocations: Groups::new(),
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
            self.bodies.retained() + self.invocations.retained(),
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

    /// Keep the depth of each enclosing body this call can revisit.
    /// Keeping just the entry to the recursion lets all orders of the
    /// same recursive calls share a round.
    fn budget(&self, call: &Rc<Invocation>) -> Budget {
        let bodies = self.bodies.group(&call.body);
        let invocations = self.invocations.group(call);
        let mut budget = Budget::default();
        for caller in &self.active {
            if self.bodies.group(&caller.call.body) == bodies {
                if budget.entry.is_none() && self.invocations.group(&caller.call) == invocations {
                    budget.entry = Some(RecursionEntry {
                        call: caller.call.clone(),
                        room: caller.room,
                        depths: budget.depths.clone(),
                    });
                }
                let depth = budget.depths.entry(caller.call.body).or_insert(0);
                *depth = (*depth + 1).min(KNOWN_DEPTH);
            }
        }
        budget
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
        let depth = self.active.iter().filter(|key| key.call.body == id);
        if depth.count() >= KNOWN_DEPTH {
            given.iter_mut().for_each(|given| given.known = None);
            generics.clear();
        }
        let known = given.iter().enumerate();
        let call = Rc::new(Invocation {
            body: id,
            given: given.iter().map(|given| given.shape.clone()).collect(),
            known: known
                .filter_map(|(index, given)| Some((index, given.known.as_ref()?.key.clone())))
                .collect(),
            generics: generics.key(self.program),
        });
        if let Some(caller) = self.active.last() {
            self.bodies.connect(&caller.call.body, &id);
            self.invocations.connect(&caller.call, &call);
        }
        // Repeating the same inputs reads the active walk's previous
        // round. Spending another level here would forget even a constant
        // argument of a recursion whose length is unknown.
        if let Some(active) = self.active.iter().find(|key| key.call == call) {
            self.recursive = true;
            return self.round.get(active).cloned().flatten();
        }
        let mut key = Key {
            room: self.room,
            budget: self.budget(&call),
            call,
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
            key.budget = self.budget(&key.call);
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

fn summary(end: Option<Exit>) -> Summary {
    let record = end.unwrap_or_default().record;
    Summary {
        calls: record.calls,
        sends: record.sends,
        outputs: record.outputs,
    }
}
