//! What the walk of a body holds at one point of it, and how the paths
//! through a selection become one again.

use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

use hgl_analyser::hir::{Expr, LocalId};
use hgl_diagnostics::Location;

use super::shape::{Certainty, Child, Construct, Flow, Join, Shape};
use super::{CallId, Id};

/// An ordinary value that is known before the graph is built.
#[derive(Debug, Clone)]
pub(super) struct Known {
    /// Its text, by which two equal values are one wherever each is written.
    pub(super) key: String,
    pub(super) value: Rc<Expr>,
}

impl PartialEq for Known {
    fn eq(&self, other: &Known) -> bool {
        self.key == other.key
    }
}

/// What the graph composed so far does with services.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Record {
    pub(super) calls: BTreeMap<CallId, Certainty>,
    pub(super) sends: BTreeMap<CallId, Flow>,
    pub(super) outputs: BTreeMap<Id, Flow>,
    /// What some node takes: a failure of it can come of any (ERR-7).
    pub(super) taken: Flow,
}

impl Record {
    fn join(self, other: Record, join: Join) -> Record {
        Record {
            calls: join.certainties(self.calls, other.calls),
            sends: join.flows(self.sends, other.sends),
            outputs: join.flows(self.outputs, other.outputs),
            taken: join.flow(self.taken, other.taken),
        }
    }

    fn close(self, reads: &Flow) -> Record {
        fn close<K: Ord>(flows: BTreeMap<K, Flow>, reads: &Flow) -> BTreeMap<K, Flow> {
            let flows = flows.into_iter();
            flows.map(|(key, flow)| (key, flow.close(reads))).collect()
        }
        Record {
            calls: self.calls,
            sends: close(self.sends, reads),
            outputs: close(self.outputs, reads),
            taken: self.taken.close(reads),
        }
    }
}

/// A body at one of its ends.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Exit {
    pub(super) result: Shape,
    pub(super) record: Record,
    /// What the child open at that end reads.
    reads: Flow,
    /// The first `return` that ends it here, while the body is walked.
    at: Option<Location>,
}

impl Exit {
    pub(super) fn join(self, other: Exit, join: Join) -> Exit {
        Exit {
            result: join.shape(self.result, other.result),
            record: self.record.join(other.record, join),
            reads: join.flow(self.reads, other.reads),
            at: either(self.at, other.at, earlier),
        }
    }

    fn possible(self) -> Exit {
        self.join(Exit::default(), Join::Choice)
    }

    pub(super) fn close(self) -> Exit {
        let reads = self.reads;
        Exit {
            result: self.result.map(&|flow| flow.close(&reads)),
            record: self.record.close(&reads),
            reads: Flow::default(),
            at: None,
        }
    }
}

/// The one of two places that is written first.
fn earlier(a: Location, b: Location) -> Location {
    let key = |at: Location| (at.file, at.span);
    if key(b) < key(a) { b } else { a }
}

/// Joins what two paths give, where one that is not there says nothing.
pub(super) fn either<T>(a: Option<T>, b: Option<T>, join: impl FnOnce(T, T) -> T) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(join(a, b)),
        (a, b) => a.or(b),
    }
}

/// The temporal child being composed, the outermost one: it is one node
/// (SVC-23 item 1, SVC-39 item 6).
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Opened {
    /// What it reads of what is made outside it.
    reads: Flow,
    /// What makes it, or the `return` that what is composed here follows.
    child: Child,
}

/// A point of a body that is reached.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct State {
    pub(super) bindings: BTreeMap<LocalId, Shape>,
    pub(super) known: BTreeMap<LocalId, Known>,
    /// The locals assigned since the selection being composed began.
    assigned: BTreeSet<LocalId>,
    pub(super) record: Record,
    /// The selectors this point stands under. Each leads to all that is
    /// given and sent from here (SVC-23 item 1: a temporal `if` reads its
    /// condition as a node reads an argument).
    pub(super) gate: Flow,
    child: Option<Opened>,
    /// What the other branches of the selections this point stands in
    /// have returned (CTRL-5). They are composed beside it.
    beside: Option<Exit>,
}

impl State {
    pub(super) fn bind(&mut self, local: LocalId, shape: Shape, known: Option<Known>) {
        self.bindings.insert(local, shape);
        match known {
            Some(known) => self.known.insert(local, known),
            None => self.known.remove(&local),
        };
    }

    pub(super) fn assign(&mut self, local: LocalId, shape: Shape, known: Option<Known>) {
        self.bind(local, shape, known);
        self.assigned.insert(local);
    }

    /// The value of `local` is not known from here on.
    pub(super) fn forget(&mut self, local: LocalId) {
        self.known.remove(&local);
    }

    /// Notes that the open child, if there is one, reads `flow`.
    pub(super) fn read(&mut self, flow: &Flow) {
        if let Some(child) = &mut self.child {
            child.reads.add(&flow.clone().without_child());
        }
    }

    /// The known locals, as the analyser's constant reader takes them.
    pub(super) fn known_locals(&self) -> Vec<(LocalId, Rc<Expr>)> {
        let known = self.known.iter();
        known
            .map(|(&local, known)| (local, known.value.clone()))
            .collect()
    }

    /// The body's end here, where it gives `result` at the `return` `at`.
    fn exit(self, result: Option<Shape>, at: Option<Location>) -> Exit {
        let exit = Exit {
            result: result.unwrap_or_default().gated(&self.gate),
            record: self.record,
            reads: self.child.map(|child| child.reads).unwrap_or_default(),
            at,
        };
        match self.beside {
            Some(beside) => exit.join(beside, Join::Both),
            None => exit,
        }
    }

    fn join(mut self, mut other: State, join: Join) -> State {
        let bindings = join.maps(self.bindings, other.bindings, |a, b| {
            either(a, b, |a, b| join.shape(a, b))
        });
        self.known
            .retain(|local, known| other.known.get(local) == Some(known));
        self.assigned.append(&mut other.assigned);
        let child = either(self.child, other.child, |mut a, b| {
            // CTRL-1, SVC-39: only the composed ordinary arm contributes
            // its captures. Temporal siblings still join with Both.
            a.reads = join.flow(a.reads, b.reads);
            a.child = a.child.min(b.child);
            a
        });
        let beside = match (self.beside, other.beside) {
            (Some(a), Some(b)) => Some(a.join(b, join)),
            (Some(one), None) | (None, Some(one)) if join == Join::Choice => Some(one.possible()),
            (a, b) => a.or(b),
        };
        State {
            bindings,
            known: self.known,
            assigned: self.assigned,
            record: self.record.join(other.record, join),
            gate: join.flow(self.gate, other.gate),
            child,
            beside,
        }
    }
}

/// The ways through a body so far: the point the walk is at, if a path
/// goes on, and the ends of those that do not.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Path {
    pub(super) state: Option<State>,
    pub(super) exits: Option<Exit>,
}

impl Path {
    pub(super) fn at(state: State) -> Path {
        Path {
            state: Some(state),
            exits: None,
        }
    }

    /// CTRL-5: the body ends here with `result`, at the `return` `at` where
    /// one is written.
    pub(super) fn leave(&mut self, result: Option<Shape>, at: Option<Location>) {
        if let Some(state) = self.state.take() {
            let exit = state.exit(result, at);
            self.exits = either(self.exits.take(), Some(exit), |a, b| {
                a.join(b, Join::Choice)
            });
        }
    }

    /// What the whole body does. `None` where no path ends.
    pub(super) fn finish(mut self) -> Option<Exit> {
        self.leave(None, None);
        self.exits.map(Exit::close)
    }

    /// Joins two paths of which one is composed (CTRL-1).
    pub(super) fn choice(self, other: Path) -> Path {
        Path {
            state: either(self.state, other.state, |a, b| a.join(b, Join::Choice)),
            exits: either(self.exits, other.exits, |a, b| a.join(b, Join::Choice)),
        }
    }

    /// Takes the path that a wiring choice among `arms` leaves, each from
    /// this one's point. The value is the arm's that is composed.
    pub(super) fn chosen(&mut self, arms: Vec<(Shape, Path)>) -> Shape {
        let mut value: Option<Shape> = None;
        let mut joined = Path::default();
        for (given, arm) in arms {
            if arm.state.is_some() {
                value = either(value, Some(given), |a, b| Join::Choice.shape(a, b));
            }
            joined = joined.choice(arm);
        }
        self.state = joined.state;
        self.exits = either(self.exits.take(), joined.exits, |a, b| {
            a.join(b, Join::Choice)
        });
        value.unwrap_or_default()
    }

    /// Begins a temporal selection by `selector`, whose children read
    /// `reads` too, and gives the point each branch starts from. They are
    /// `child` where no child is open yet: the outermost opens here.
    pub(super) fn select(
        &mut self,
        selector: &Flow,
        reads: &Flow,
        child: Child,
    ) -> Option<Entered> {
        let entry = self.state.take()?;
        let mut start = entry.clone();
        start.assigned.clear();
        start.gate.add(selector);
        if start.child.is_none() {
            start.child = Some(Opened {
                reads: Flow::default(),
                child,
            });
            start.gate.add(&Flow::inside(child));
        }
        start.read(selector);
        start.read(reads);
        Some(Entered {
            entry,
            start,
            selector: selector.clone(),
        })
    }

    /// Ends the selection that `entered` began, whose branches gave
    /// `arms`: every one is composed (CTRL-2). What follows a selection
    /// that may return is among its branches (CTRL-5), so it stays under
    /// the selector and in the child.
    pub(super) fn selected(&mut self, entered: Entered, arms: Vec<(Shape, Path)>) -> Shape {
        let Entered {
            mut entry,
            start,
            selector,
        } = entered;
        // A branch that no path leaves says nothing.
        let arms: Vec<_> = arms
            .into_iter()
            .filter(|(_, arm)| arm.state.is_some() || arm.exits.is_some())
            .collect();
        let going_on = arms.iter().filter(|(_, arm)| arm.state.is_some()).count();
        // A selection inside a branch leaves its returns beside the point
        // it goes on from.
        let returns = arms.iter().any(|(_, arm)| {
            let nested = arm
                .state
                .as_ref()
                .is_some_and(|at| at.beside != entry.beside);
            arm.exits.is_some() || nested
        });
        let left = arms.iter().flat_map(|(_, arm)| {
            let beside = arm.state.as_ref().and_then(|at| at.beside.as_ref());
            arm.exits.iter().chain(beside)
        });
        let left = left.filter_map(|end| end.at).reduce(earlier);
        if !arms.is_empty() && arms.iter().all(|(_, arm)| arm.exits.is_some()) {
            let ends = arms.iter().filter_map(|(_, arm)| arm.exits.clone());
            let ends = ends.reduce(|a, b| a.join(b, Join::Both));
            self.exits = either(self.exits.take(), ends, |a, b| a.join(b, Join::Choice));
        }
        let mut state: Option<State> = None;
        let mut value: Option<Shape> = None;
        let mut beside: Option<Exit> = None;
        for (given, arm) in arms {
            let both = |a: Exit, b: Exit| a.join(b, Join::Both);
            match (arm.state, arm.exits) {
                (Some(mut point), Some(end)) if going_on > 1 => {
                    // It is not known that this branch goes on.
                    point.record = point.record.join(Record::default(), Join::Choice);
                    for local in &point.assigned {
                        if let Some(shape) = point.bindings.remove(local) {
                            let shape = Join::Choice.shape(shape, Shape::default());
                            point.bindings.insert(*local, shape);
                        }
                    }
                    state = either(state, Some(point), |a, b| a.join(b, Join::Both));
                    let given = Join::Choice.shape(given, Shape::default());
                    value = either(value, Some(given), |a, b| Join::Both.shape(a, b));
                    beside = either(beside, Some(end.possible()), both);
                }
                (Some(point), _) => {
                    state = either(state, Some(point), |a, b| a.join(b, Join::Both));
                    value = either(value, Some(given), |a, b| Join::Both.shape(a, b));
                }
                (None, Some(end)) => beside = either(beside, Some(end), both),
                (None, None) => {}
            }
        }
        let Some(mut state) = state else {
            return Shape::default();
        };
        state.beside = either(state.beside, beside, |a, b| a.join(b, Join::Both));
        let mut gate = selector;
        if let Some(opened) = &start.child {
            gate.add(&Flow::inside(opened.child));
        }
        for local in &state.assigned {
            if let Some(shape) = state.bindings.remove(local) {
                // CTRL-14, SVC-23: a branch can forward the incoming
                // binding without an explicit read. The joined shape
                // retains it only on paths that did not replace it,
                // with the certainty of the ordinary choices inside.
                // CTRL-5: a returning selection exports no bindings.
                // Its continuation reads a binding only if it uses it.
                if !returns
                    && let Some(child) = &mut state.child
                    && entry.bindings.contains_key(local)
                {
                    child.reads.add(&shape.whole().without_child());
                }
                state.bindings.insert(*local, shape.gated(&gate));
            }
        }
        state
            .bindings
            .retain(|local, _| entry.bindings.contains_key(local));
        state.assigned.append(&mut entry.assigned);
        let mut value = value.unwrap_or_default().gated(&gate);
        if !returns {
            state.gate = entry.gate;
            if entry.child.is_none()
                && let Some(child) = state.child.take()
            {
                let close = |flow: Flow| flow.close(&child.reads);
                value = value.map(&close);
                state.record = state.record.close(&child.reads);
                state.beside = state.beside.map(|end| Exit {
                    result: end.result.map(&close),
                    record: end.record.close(&child.reads),
                    reads: end.reads,
                    at: end.at,
                });
                state.bindings = state
                    .bindings
                    .into_iter()
                    .map(|(local, shape)| (local, shape.map(&close)))
                    .collect();
            }
        } else if entry.child.is_none()
            && let (Some(at), Some(opened)) = (left, &mut state.child)
        {
            // CTRL-5: no `if` or `switch` stands around what follows here.
            // The `return` is what puts it in the child.
            opened.child = Child {
                construct: Construct::Return,
                at,
            };
            state.gate.name_child(opened.child);
        }
        self.state = Some(state);
        value
    }
}

/// A temporal selection being composed.
pub(super) struct Entered {
    /// The point before it.
    entry: State,
    /// The point each branch starts from.
    pub(super) start: State,
    selector: Flow,
}
