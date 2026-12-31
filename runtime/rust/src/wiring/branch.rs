//! Fixed children of a temporal switch or if. Each has its own wiring,
//! but all ports are inputs of one host in the enclosing plan (CTRL-2).

use std::cell::{Cell, RefCell};

use std::collections::HashMap;
use std::rc::Rc;

use super::{Edge, Heard, HostPlace, Hosts, PendingHost, Sources, Uses, Wire, Wiring};
use crate::branch::{Branch, Host, Nested, State, nested_switch};
use crate::memory::{Records, Stored};
use crate::piece::{Fault, NodeDesc};
use crate::types::Str;
use hgl_value_rules::compare::CmpResult;
use hgl_value_rules::temporal::{CivilDateTime, Date, DateTime, Duration, Time};

/// Each branch or member collects just the hosts placed in its plan
/// (FN-3). Only the finished list of typed places goes into the plan.
pub(super) type NestedHosts = Rc<RefCell<Vec<Nested>>>;

/// Results a host can copy directly (CTRL-13). References and collections
/// need a resolver, so the private supertrait closes this list. A selection
/// with no result gives `()` (CTRL-3).
pub trait BranchScalar: sealed::Scalar + Stored + Clone + Default {}

/// What a switch selects by: a truth value, an integer or a text (CTRL-15).
pub trait Selector: sealed::Selector + Stored + Clone + Eq + std::hash::Hash {
    /// The value as the path of a failure names it (ERR-4).
    fn name(&self) -> Box<str>;
}

mod sealed {
    /// Only the engine chooses which types have scalar delivery.
    pub trait Scalar {}
    /// And which types select.
    pub trait Selector {}
}

macro_rules! scalars {
    ($($ty:ty),*) => {$(
        impl sealed::Scalar for $ty {}
        impl BranchScalar for $ty {}
    )*};
}
scalars!(
    (),
    i64,
    bool,
    f64,
    Str,
    CmpResult,
    Date,
    Time,
    DateTime,
    CivilDateTime,
    Duration
);

impl sealed::Selector for bool {}
impl Selector for bool {
    fn name(&self) -> Box<str> {
        i64::from(*self).name()
    }
}

impl sealed::Selector for i64 {}
impl Selector for i64 {
    fn name(&self) -> Box<str> {
        self.to_string().into()
    }
}

impl sealed::Selector for Str {}
impl Selector for Str {
    fn name(&self) -> Box<str> {
        self.as_str().into()
    }
}

/// The alternatives of [`Wiring::switch`]. Each closure wires a graph once.
/// Use [`Wiring::outer`] inside it to read a wire of the surrounding graph.
pub struct Cases<'a, K, V> {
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
    result: std::marker::PhantomData<V>,
}

impl<K: Selector, V: Stored> Cases<'_, K, V> {
    /// Adds a case. Equal labels are refused at wiring (CTRL-6).
    pub fn case(&mut self, label: K, wire: impl FnOnce(&mut Wiring) -> Wire<V>) {
        self.add(Some(label), wire);
    }

    /// Adds the one alternative for unmatched values (CTRL-6).
    pub fn default(&mut self, wire: impl FnOnce(&mut Wiring) -> Wire<V>) {
        self.add(None, wire);
    }

    fn add(&mut self, label: Option<K>, wire: impl FnOnce(&mut Wiring) -> Wire<V>) {
        // CTRL-6. The index follows construction order, including the default.
        let index = self.branches.len();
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
        let pending = self.late.map_or(u32::MAX, |(_, around)| around);
        child.skip_from = pending.min(self.around.skip_from).saturating_add(1);
        let result = wire(&mut child);
        self.around.finish_child(&mut child);
        // CTRL-5. The work of a later branch comes before what follows.
        if let Some(fault) = child.fault
            && let Some(around) = child.late.checked_sub(1)
            && self.late.is_none_or(|(_, first)| around < first)
        {
            self.late = Some((fault, around));
        }
        child.result(result);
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
    /// Returns false when an earlier copy has already failed and the
    /// branch should return immediately.
    pub fn continues(&mut self, selections: u32) -> bool {
        self.follows = self.follows.max(selections);
        self.follows < self.skip_from
    }

    /// A temporal switch with fixed cases (CTRL-2, CTRL-6, CTRL-15).
    /// The selector is an integer, a boolean or a text. Each branch gives a
    /// scalar, possibly a wire brought in with [`outer`](Self::outer).
    pub fn switch<K, V>(
        &mut self,
        desc: &'static NodeDesc,
        selector: Wire<K>,
        wire: impl FnOnce(&mut Cases<'_, K, V>),
    ) -> Wire<V>
    where
        K: Selector,
        V: BranchScalar,
    {
        self.conditional(desc, selector, false, wire)
    }

    /// A temporal if with an else (CTRL-13).
    pub fn if_else<V: BranchScalar>(
        &mut self,
        desc: &'static NodeDesc,
        condition: Wire<bool>,
        yes: impl FnOnce(&mut Wiring) -> Wire<V>,
        no: impl FnOnce(&mut Wiring) -> Wire<V>,
    ) -> Wire<V> {
        self.switch(desc, condition, |cases| {
            cases.case(true, yes);
            cases.case(false, no);
        })
    }

    /// A temporal if without an else. False gives no value (CTRL-3).
    pub fn if_then<V: BranchScalar>(
        &mut self,
        desc: &'static NodeDesc,
        condition: Wire<bool>,
        yes: impl FnOnce(&mut Wiring) -> Wire<V>,
    ) -> Wire<V> {
        self.conditional(desc, condition, true, |cases| cases.case(true, yes))
    }

    fn conditional<K, V>(
        &mut self,
        desc: &'static NodeDesc,
        selector: Wire<K>,
        omitted_else: bool,
        wire: impl FnOnce(&mut Cases<'_, K, V>),
    ) -> Wire<V>
    where
        K: Selector,
        V: BranchScalar,
    {
        // The record reads the selector first, then each child's ports.
        let selector = Edge::new(selector.node.of(self.layout.id()), 0);
        let mut cases = Cases {
            around: self,
            branches: Vec::new(),
            labels: HashMap::new(),
            default: None,
            edges: vec![selector],
            uses: Uses::default(),
            taken: Vec::new(),
            late: None,
            result: std::marker::PhantomData,
        };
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
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<Pending<K, V>>>();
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
        self.host(kind, index, edges, uses)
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

impl<K: Selector, V: Stored + Clone + Default> PendingHost for Pending<K, V> {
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
                let (plan, nested) = child.plan_with_hosts();
                let result = plan.result().expect("a branch has a result");
                Branch {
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
            },
            readers.all,
        );
    }
}
