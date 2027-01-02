//! Fixed children of a temporal switch or if. Each has its own wiring,
//! but all ports are inputs of one host in the enclosing plan (CTRL-2).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use super::{Edge, Heard, HostPlace, Hosts, PendingHost, Sources, Uses, Wire, Wiring};
use crate::branch::{Branch, BranchResult, BranchWires, Host, Nested, State, nested_switch};
use crate::memory::{Records, Stored};
use crate::piece::{Fault, NodeDesc};
use crate::types::{Member, Str};
use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::once::{Selection, around};

/// Each branch or member collects just the hosts placed in its plan
/// (FN-3). Only the finished list of typed places goes into the plan.
pub(super) type NestedHosts = Rc<RefCell<Vec<Nested>>>;

/// What a switch selects by: a truth value, an integer, a text or a
/// member of an enum (CTRL-15).
pub trait Selector: sealed::Selector + Stored + Clone + Eq + std::hash::Hash {
    /// The value as the path of a failure names it (ERR-4).
    fn name(&self) -> Box<str>;
}

mod sealed {
    /// Only the engine chooses which types select.
    pub trait Selector {}
}

/// The [`Selector::name`] of a value of the type.
macro_rules! name {
    (bool, $value:expr) => {
        i64::from(*$value).name()
    };
    (i64, $value:expr) => {
        $value.to_string().into()
    };
    (Str, $value:expr) => {
        $value.as_str().into()
    };
    (Member, $value:expr) => {
        Member::name(*$value).into()
    };
    (CmpResult, $value:expr) => {
        format!("{:?}", $value).to_lowercase().into()
    };
}

/// Writes [`Selector`] for each `select` of `roles!`.
macro_rules! role {
    ($ty:tt select) => {
        impl sealed::Selector for $ty {}
        impl Selector for $ty {
            fn name(&self) -> Box<str> {
                name!($ty, self)
            }
        }
    };
    ($ty:tt $other:ident) => {};
}
crate::roles!(role);

/// CTRL-5, FN-3. A selection, as what is wired in one of its branches knows it.
#[derive(Clone)]
pub(super) struct Chosen {
    /// By which what is wired again makes its calls once.
    selection: Selection,
    /// Whether its branches are wired only up to what follows it
    /// ([`Wiring::switch_in_order`]).
    rehearses: bool,
}

/// The alternatives of [`Wiring::switch`]. Each closure wires a graph once.
/// Use [`Wiring::outer`] inside it to read a wire of the surrounding graph.
pub struct Cases<'a, K, W> {
    around: &'a mut Wiring,
    branches: Vec<Wiring>,
    labels: HashMap<K, usize>,
    default: Option<usize>,
    edges: Vec<Edge>,
    uses: Uses,
    /// All that the branches take, whether a node reads it or not ([`Wiring::taken`]).
    taken: Vec<Edge>,
    /// The first failure in what follows the selection, and how many more
    /// selections around it that follows ([`Wiring::continues`]).
    late: Option<(Fault, u32)>,
    chosen: Chosen,
    /// How many branches have begun.
    begun: usize,
    result: std::marker::PhantomData<W>,
}

impl<'a, K: Selector, W: BranchWires> Cases<'a, K, W> {
    fn new(around: &'a mut Wiring, chosen: Chosen) -> Self {
        Cases {
            around,
            branches: Vec::new(),
            labels: HashMap::new(),
            default: None,
            edges: Vec::new(),
            uses: Uses::default(),
            taken: Vec::new(),
            late: None,
            chosen,
            begun: 0,
            result: std::marker::PhantomData,
        }
    }

    /// Adds a case. Equal labels are refused at wiring (CTRL-6).
    pub fn case(&mut self, label: K, wire: impl FnOnce(&mut Wiring) -> W) {
        self.add(Some(label), wire);
    }

    /// Adds the one alternative for unmatched values (CTRL-6).
    pub fn default(&mut self, wire: impl FnOnce(&mut Wiring) -> W) {
        self.add(None, wire);
    }

    fn add(&mut self, label: Option<K>, wire: impl FnOnce(&mut Wiring) -> W) {
        // CTRL-6. The index follows construction order, including the default.
        let index = self.begun;
        let previous = match label {
            Some(key) => self.labels.insert(key, index),
            None => self.default.replace(index),
        };
        assert!(previous.is_none(), "duplicate case or default");
        // ERR-17. Nothing wired after a failure can show.
        if self.around.fault.is_some() {
            return;
        }
        let mut child = self.around.child(None);
        // CTRL-5. A later arm can still fail before the pending failure.
        // Stop only where it reaches another copy of the failed work.
        let pending = self.late.as_ref().map_or(u32::MAX, |(_, around)| *around);
        child.skip_from = pending.min(self.around.skip_from).saturating_add(1);
        child.selections.clone_from(&self.around.selections);
        child.selections.push(self.chosen.clone());
        let outside = around();
        self.chosen.selection.branch(index);
        self.begun += 1;
        let result = wire(&mut child);
        // The branch ends, and a copy of what follows the selection with it.
        drop(outside);
        self.around.finish_child(&mut child);
        // FN-3. Its calls and its failure are kept, and its graph is wired again.
        if self.chosen.rehearses {
            return;
        }
        // CTRL-5. The work of a later branch comes before what follows.
        if let Some(fault) = &child.fault
            && let Some(around) = child.late.checked_sub(1)
            && self.late.as_ref().is_none_or(|(_, first)| around < *first)
        {
            self.late = Some((fault.clone(), around));
        }
        child.branch_result(result);
        self.taken.extend(child.taken());
        let (edges, uses) = child.edges_around(0, |_| false);
        self.edges.extend(edges);
        self.uses.sink |= uses.sink;
        self.uses.stops |= uses.stops;
        self.uses.clocked |= uses.clocked;
        self.branches.push(child);
    }
}

impl Wiring {
    /// CTRL-5. What is wired from here on follows that many of the selections
    /// around this branch, the innermost first. Each branch that goes on has a
    /// copy of it. So a failure in it is not the first one while a later branch
    /// of theirs fails in its own work (ERR-17).
    /// Returns false when an earlier copy has already failed, or where a
    /// selection that it follows is only rehearsed
    /// ([`switch_in_order`](Self::switch_in_order)). The branch should then
    /// return immediately.
    pub fn continues(&mut self, selections: u32) -> bool {
        let around = self.selections.len();
        let left = &self.selections[around.saturating_sub(selections as usize)..];
        // One that it leaves can have nothing of its own after it, so each one counts.
        if left.iter().any(|chosen| chosen.rehearses) {
            return false;
        }
        self.follows = self.follows.max(selections);
        let goes_on = self.follows < self.skip_from;
        // FN-3. Of the calls that show, such as `write`, a later copy makes none again.
        if goes_on && let Some(chosen) = left.first() {
            chosen.selection.follows();
        }
        goes_on
    }

    /// A temporal switch with fixed cases (CTRL-2, CTRL-6, CTRL-15).
    /// The selector is an integer, a boolean, a text or a member of an enum. Each
    /// branch gives a wire of a scalar, a nullable, an `atomic` composite, a set or a
    /// dictionary, or those of the parts of a composite. Several results are such parts. Any of them may be one brought in with
    /// [`outer`](Self::outer).
    pub fn switch<K, W>(
        &mut self,
        desc: &'static NodeDesc,
        selector: Wire<K>,
        wire: impl FnOnce(&mut Cases<'_, K, W>),
    ) -> W
    where
        K: Selector,
        W: BranchWires,
    {
        self.conditional(desc, selector, false, Selection::new(), wire)
    }

    /// [`switch`](Self::switch), where the calls that a later branch makes as it is
    /// wired, or its failure, can show beside those of what follows the selection
    /// (CTRL-5, FN-3). The source has the work of all the branches first, and then what
    /// follows, of which the first branch that goes on has a copy. So each branch is
    /// wired up to that in turn, which makes its calls. Then each is wired whole, and
    /// its calls give what they gave. `wire` is called for both.
    ///
    /// A branch that is wired again rehearses no selection in it again: a graph is
    /// wired at most once more for each selection that it stands in.
    pub fn switch_in_order<K, W>(
        &mut self,
        desc: &'static NodeDesc,
        selector: Wire<K>,
        wire: impl Fn(&mut Cases<'_, K, W>),
    ) -> W
    where
        K: Selector,
        W: BranchWires,
    {
        let selection = Selection::new();
        if !selection.wired_before() {
            let chosen = Chosen {
                selection: selection.clone(),
                rehearses: true,
            };
            wire(&mut Cases::new(self, chosen));
        }
        self.conditional(desc, selector, false, selection, wire)
    }

    /// A temporal if with an else (CTRL-13).
    pub fn if_else<W: BranchWires>(
        &mut self,
        desc: &'static NodeDesc,
        condition: Wire<bool>,
        yes: impl FnOnce(&mut Wiring) -> W,
        no: impl FnOnce(&mut Wiring) -> W,
    ) -> W {
        self.switch(desc, condition, |cases| {
            cases.case(true, yes);
            cases.case(false, no);
        })
    }

    /// A temporal if without an else. False gives no value (CTRL-3).
    pub fn if_then<W: BranchWires>(
        &mut self,
        desc: &'static NodeDesc,
        condition: Wire<bool>,
        yes: impl FnOnce(&mut Wiring) -> W,
    ) -> W {
        self.conditional(desc, condition, true, Selection::new(), |cases| {
            cases.case(true, yes);
        })
    }

    fn conditional<K, W>(
        &mut self,
        desc: &'static NodeDesc,
        selector: Wire<K>,
        omitted_else: bool,
        selection: Selection,
        wire: impl FnOnce(&mut Cases<'_, K, W>),
    ) -> W
    where
        K: Selector,
        W: BranchWires,
    {
        // The record reads the selector first, then each child's ports.
        let selector = Edge::new(selector.node.of(self.layout.id()), 0);
        let chosen = Chosen {
            selection,
            rehearses: false,
        };
        let mut cases = Cases::new(self, chosen);
        cases.edges.push(selector);
        wire(&mut cases);
        let Cases {
            branches,
            labels,
            default,
            mut edges,
            mut uses,
            taken,
            late,
            ..
        } = cases;
        if let Some((fault, around)) = late
            && self.fault.is_none()
        {
            self.fault = Some(fault);
            self.late = around.max(self.follows);
        }
        if self.kinds.nested.is_some() {
            // Even without user hooks, end the live child and drain its
            // wakes before its enclosing branch saves the storage.
            uses.stops = true;
        }
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<Pending<K, W::Out>>>();
        let index = hosts.len() as u32;
        hosts.push(Pending {
            desc,
            branches: Cell::new(branches),
            labels: Cell::new(labels),
            default,
            omitted_else,
            place: HostPlace::new(uses.stops),
        });
        // TIME-2, FN-3. The host depends on all that a branch takes, read or not:
        // that has its rank, and stays in the graph.
        // These come last, as the record reads only what is before them.
        Self::keep_arguments(&mut edges, taken);
        // In a branch itself, so does that one, whatever becomes of this result.
        for edge in &edges {
            self.take(edge.node());
        }
        let whole = self.host(kind, index, edges, uses);
        // CTRL-13. Its readers move between the connections of its branches.
        self.graph.mark_reference(whole.node.index);
        W::followed(whole, self)
    }
}

/// A host waiting for the surrounding graph to place its inputs.
struct Pending<K, V> {
    desc: &'static NodeDesc,
    branches: Cell<Vec<Wiring>>,
    labels: Cell<HashMap<K, usize>>,
    default: Option<usize>,
    omitted_else: bool,
    place: HostPlace<V, State<K>>,
}

impl<K: Selector, V: BranchResult> PendingHost for Pending<K, V> {
    type Output = V;
    type State = State<K>;
    type Record = Host<K, V>;
    fn place(&mut self) -> &mut HostPlace<Self::Output, Self::State> {
        &mut self.place
    }
    fn placed(&self) -> &HostPlace<Self::Output, Self::State> {
        &self.place
    }
    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let at = self.place.at();
        if let Some(hosts) = &from.kinds.nested {
            hosts.borrow_mut().push(nested_switch(at));
        }
        let selector = from.next();
        let branches: Box<[_]> = self
            .branches
            .take()
            .into_iter()
            .map(|mut child| {
                let ports = child.branch_ports(from);
                let (mut plan, nested) = child.plan_with_hosts();
                let result = plan.take_result();
                Branch::<V> {
                    plan,
                    ports,
                    result,
                    nested,
                }
            })
            .collect();
        to.push(
            Host::<K, V> {
                desc: self.desc,
                at,
                selector,
                frame_bytes: branches
                    .iter()
                    .map(|b| b.plan.frame_bytes())
                    .max()
                    .unwrap_or(0),
                branches,
                labels: self.labels.take(),
                default: self.default,
                omitted_else: self.omitted_else,
                splitters: readers.splitters,
            },
            readers.all,
        );
    }
}
