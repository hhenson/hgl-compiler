//! Fixed children of a temporal switch or if. Each has its own wiring,
//! but all ports are inputs of one host in the enclosing plan (CTRL-2).

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

use super::{Edge, Heard, Hooks, HostPlace, Kind, Sources, Uses, Wire, Wiring};
use crate::branch::{Branch, Host, Nested, State, nested};
use crate::memory::{Layout, Records, Room, Stored};
use crate::piece::NodeDesc;

/// The enclosing branch collects just the switches placed in its plan
/// (FN-3). Only the finished list of typed places goes into the plan.
pub(super) type NestedHosts = Rc<RefCell<Vec<Nested>>>;

/// Results a host can copy directly (CTRL-13). References and collections
/// need a resolver, so the private supertrait closes this list.
pub trait BranchScalar: sealed::Scalar + Stored + Copy + Default {}

mod sealed {
    /// Only the engine chooses which types have scalar delivery.
    pub trait Scalar {}
}

impl sealed::Scalar for i64 {}
impl sealed::Scalar for bool {}
impl sealed::Scalar for f64 {}
impl BranchScalar for i64 {}
impl BranchScalar for bool {}
impl BranchScalar for f64 {}

/// The alternatives of [`Wiring::switch`]. Each closure wires a graph once.
/// Use [`Wiring::outer`] inside it to read a wire of the surrounding graph.
pub struct Cases<'a, K, V> {
    around: &'a mut Wiring,
    branches: Vec<(Option<K>, Wiring)>,
    edges: Vec<Edge>,
    uses: Uses,
    result: std::marker::PhantomData<V>,
}

impl<K: Eq, V: Stored> Cases<'_, K, V> {
    /// Adds a case. Equal labels are refused at wiring (CTRL-6).
    pub fn case(&mut self, label: K, wire: impl FnOnce(&mut Wiring) -> Wire<V>) {
        self.add(Some(label), wire);
    }

    /// Adds the one alternative for unmatched values (CTRL-6).
    pub fn default(&mut self, wire: impl FnOnce(&mut Wiring) -> Wire<V>) {
        self.add(None, wire);
    }

    fn add(&mut self, label: Option<K>, wire: impl FnOnce(&mut Wiring) -> Wire<V>) {
        assert!(
            self.branches.iter().all(|(key, _)| *key != label),
            "duplicate case or default"
        );
        let mut child = self.around.child(false);
        let result = wire(&mut child);
        self.around.finish_child(&mut child);
        child.result(result);
        let (edges, uses) = child.edges_around(0, |_| false);
        self.edges.extend(edges);
        self.uses.sink |= uses.sink;
        self.uses.stops |= uses.stops;
        self.uses.clocked |= uses.clocked;
        self.branches.push((label, child));
    }
}

impl Wiring {
    /// A temporal switch with fixed cases (CTRL-2, CTRL-6, CTRL-15).
    /// The selector is an integer or boolean. Each branch gives a scalar,
    /// possibly a wire brought in with [`outer`](Self::outer).
    pub fn switch<K, V>(
        &mut self,
        desc: &'static NodeDesc,
        selector: Wire<K>,
        wire: impl FnOnce(&mut Cases<'_, K, V>),
    ) -> Wire<V>
    where
        K: BranchScalar + Eq + Into<i64>,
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
        K: BranchScalar + Eq + Into<i64>,
        V: BranchScalar,
    {
        // The record reads the selector first, then each child's ports.
        let selector = Edge::new(selector.node.of(self.layout.id()), 0);
        let mut cases = Cases {
            around: self,
            branches: Vec::new(),
            edges: vec![selector],
            uses: Uses::default(),
            result: std::marker::PhantomData,
        };
        wire(&mut cases);
        let Cases {
            branches,
            edges,
            mut uses,
            ..
        } = cases;
        if self.outer.as_ref().is_some_and(|outer| !outer.member) {
            // Even without user hooks, end the live child and drain its
            // wakes before its enclosing branch saves the storage.
            uses.stops = true;
            self.kinds.nested.get_or_insert_with(Default::default);
        }
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<K, V>>();
        let index = hosts.len() as u32;
        hosts.push(Pending {
            desc,
            branches: Cell::new(branches),
            omitted_else,
            place: HostPlace::new(uses.stops),
        });
        self.host(kind, index, edges, uses)
    }
}

/// A host waiting for the surrounding graph to place its inputs.
struct Pending<K, V> {
    desc: &'static NodeDesc,
    branches: Cell<Vec<(Option<K>, Wiring)>>,
    omitted_else: bool,
    place: HostPlace<V, State>,
}

struct Hosts<K, V>(Vec<Pending<K, V>>);

impl<K, V> Default for Hosts<K, V> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: Stored + Copy + Eq + Into<i64>, V: Stored + Copy + Default> Kind for Hosts<K, V> {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        self.0[node as usize]
            .place
            .reserve::<Host<K, V>>(readers, layout, room)
    }

    fn link(&self, node: u32, into: &mut dyn Any) {
        self.0[node as usize].place.link(into);
    }

    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let host = &self.0[node as usize];
        let at = host.place.at();
        if let Some(hosts) = &from.kinds.nested {
            hosts.borrow_mut().push(nested(at));
        }
        let selector = from.next();
        let branches = host
            .branches
            .take()
            .into_iter()
            .map(|(key, mut child)| {
                let ports = child.branch_ports(from);
                let hosts = child.kinds.nested.clone();
                let plan = child.plan();
                let result = plan.result().expect("a branch has a result");
                Branch {
                    key,
                    plan,
                    ports,
                    result,
                    nested: hosts
                        .map(|h| h.take().into_boxed_slice())
                        .unwrap_or_default(),
                }
            })
            .collect();
        to.push(
            Host::<K, V> {
                desc: host.desc,
                at,
                selector,
                branches,
                omitted_else: host.omitted_else,
            },
            readers.all,
        );
    }
}
