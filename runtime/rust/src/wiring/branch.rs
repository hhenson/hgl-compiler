//! Fixed children of a temporal switch or if. Each has its own wiring,
//! but all ports are inputs of one host in the enclosing plan (CTRL-2).

use std::any::Any;
use std::cell::Cell;

use super::{Edge, Heard, Hooks, Kind, Sources, Wire, Wiring};
use crate::branch::{Branch, Host, State};
use crate::memory::{Layout, Link, Node, Off, Records, Room, Stored};
use crate::piece::NodeDesc;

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
    sink: bool,
    stops: bool,
    clocked: bool,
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
        self.sink |= !child.sinks.is_empty();
        self.stops |= uses.stops;
        self.clocked |= uses.clocked;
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
        let mut cases = Cases {
            around: self,
            branches: Vec::new(),
            edges: Vec::new(),
            sink: false,
            stops: false,
            clocked: false,
            result: std::marker::PhantomData,
        };
        wire(&mut cases);
        let Cases {
            branches,
            edges,
            sink,
            stops,
            clocked,
            ..
        } = cases;
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<K, V>>();
        let index = hosts.len() as u32;
        hosts.push(Pending {
            desc,
            branches: Cell::new(branches),
            omitted_else,
            stops,
            at: None,
        });
        let result = self.add(kind, index, [0; 2], |to| {
            to.add(selector);
            edges.into_iter().for_each(|edge| to.add_edge(edge));
        });
        // FN-3. A sink in any alternative keeps the whole host.
        let node = result.node.index;
        if sink {
            self.sinks.push(node);
        }
        if stops {
            self.stops.push(node);
        }
        if clocked {
            self.clocked.push(node);
        }
        result
    }
}

/// A host waiting for the surrounding graph to place its inputs.
struct Pending<K, V> {
    desc: &'static NodeDesc,
    branches: Cell<Vec<(Option<K>, Wiring)>>,
    omitted_else: bool,
    stops: bool,
    at: Option<Off<Node<V, State>>>,
}

struct Hosts<K, V>(Vec<Pending<K, V>>);

impl<K, V> Default for Hosts<K, V> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: Stored + Copy + Eq + Into<i64>, V: Stored + Copy + Default> Kind for Hosts<K, V> {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        let host = &mut self.0[node as usize];
        host.at = Some(layout.place());
        room.add::<Host<K, V>>(readers);
        Hooks {
            starts: false,
            stops: host.stops,
        }
    }

    fn link(&self, node: u32, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<V>>>() {
            *into = self.0[node as usize].at.map(Off::link);
        }
    }

    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let host = &self.0[node as usize];
        let selector = from.next();
        let branches = host
            .branches
            .take()
            .into_iter()
            .map(|(key, mut child)| {
                let ports = child.branch_ports(from);
                let plan = child.plan();
                let result = plan.result().expect("a branch has a result");
                Branch {
                    key,
                    plan,
                    ports,
                    result,
                }
            })
            .collect();
        to.push(
            Host::<K, V> {
                desc: host.desc,
                at: host.at.expect("every node was placed"),
                selector,
                branches,
                omitted_else: host.omitted_else,
            },
            readers.all,
        );
    }
}
