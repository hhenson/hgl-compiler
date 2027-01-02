//! One fixed child, with independent value and error notifications (ERR-7).

use std::any::Any;
use std::cell::Cell;
use std::rc::Rc;

use super::{Edge, Heard, Hooks, HostPlace, Kind, Sources, Wire, Wiring};
use crate::branch::{BranchResult, BranchWires};
use crate::capture::{Host, State};
use crate::flow::{Flow, Job};
use crate::memory::{Called, Layout, Link, Node, Off, Records, Room, Stored};
use crate::{CapturedError, NodeDesc};

/// The two independent outputs of [`Wiring::capture`]. `W` is the connection of the
/// child's result: a [`Wire`], or that of each part of a composite.
#[derive(Clone, Copy)]
pub struct Captured<W> {
    /// Publications of the child, including those before a failure, and after one those
    /// of an endpoint outside the child that its result observed.
    pub value: W,
    /// Each captured failure, held across restarts.
    pub error: Wire<CapturedError>,
}

impl Wiring {
    /// Capture a child graph. Use [`outer`](Self::outer) for each argument.
    /// An evaluation failure ends it until the next input publication.
    pub fn capture<W: BranchWires>(
        &mut self,
        desc: &'static NodeDesc,
        wire: impl FnOnce(&mut Wiring) -> W,
    ) -> Captured<W> {
        self.capture_with_restart(desc, true, wire)
    }

    /// As [`capture`](Self::capture), with an explicit restart policy.
    pub fn capture_with_restart<W: BranchWires>(
        &mut self,
        desc: &'static NodeDesc,
        restart: bool,
        wire: impl FnOnce(&mut Wiring) -> W,
    ) -> Captured<W> {
        self.boundary(desc, restart, |child| {
            let result = wire(child);
            child.branch_result(result);
        })
    }

    /// Capture an outputless graph of sinks. Only its error can be read.
    pub fn capture_sink(
        &mut self,
        desc: &'static NodeDesc,
        restart: bool,
        wire: impl FnOnce(&mut Wiring),
    ) -> Wire<CapturedError> {
        self.boundary::<Wire<()>>(desc, restart, wire).error
    }

    fn boundary<W: BranchWires>(
        &mut self,
        desc: &'static NodeDesc,
        restart: bool,
        wire: impl FnOnce(&mut Wiring),
    ) -> Captured<W> {
        let mut child = self.child(None);
        wire(&mut child);
        self.finish_child(&mut child);
        let rank = self.child_rank(&child);
        let given = child.result.iter().flat_map(|result| &result.nodes);
        let given: Vec<_> = given.map(|&node| child.graph.is_reference(node)).collect();
        let (edges, mut uses) = child.argument_edges(0, Some(restart), |_| false);
        uses.stops = true;
        let error = Rc::new(Cell::new(None));
        let (kind, Hosts(hosts)) = self.kinds.of::<Hosts<W::Out>>();
        let index = hosts.len() as u32;
        hosts.push(Pending {
            desc,
            restart,
            child: Cell::new(Some(child)),
            place: HostPlace::new(true),
            error: error.clone(),
        });
        let value: Wire<W::Out> = self.host(kind, index, edges, uses);
        self.graph.nodes[value.node.index as usize].rank = rank;
        if !restart {
            self.graph.terminal.push(value.node.index);
        }
        // Reuse the secondary reader group of a resolver. A capture
        // never resolves a designation at this output.
        let (kind, Errors(errors)) = self.kinds.of::<Errors>();
        let index = errors.len() as u32;
        errors.push(Projection {
            desc,
            error,
            at: None,
        });
        let error: Wire<CapturedError> = self.add(kind, index, [0; 2], |to| {
            to.add_edge(Edge::new(value.node.index, Edge::NAMES));
            // Both fields are published at the host's rank (TIME-2).
            to.rank -= 1;
        });
        let value = W::of(value, self);
        // FN-16. Where the part gives a reference, so does `.value`.
        let mut given = given.into_iter();
        value.nodes(&mut |node, _| {
            if given.next() == Some(true) {
                self.graph.mark_reference(node.index);
            }
        });
        Captured { value, error }
    }
}

type ErrorPlace = Rc<Cell<Option<Link<CapturedError>>>>;

struct Pending<V> {
    desc: &'static NodeDesc,
    restart: bool,
    child: Cell<Option<Wiring>>,
    place: HostPlace<V, Node<CapturedError, State>>,
    error: ErrorPlace,
}

#[derive(Default)]
struct Hosts<V>(Vec<Pending<V>>);

impl<V: BranchResult> Kind for Hosts<V> {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        let host = &mut self.0[node as usize];
        let mut hooks = host.place.reserve::<Host<V>>(readers, layout, room);
        hooks.starts = true;
        host.error.set(Some(host.place.at().second()));
        hooks
    }

    fn link(&self, node: u32, into: &mut dyn Any) {
        self.0[node as usize].place.link(into);
    }

    fn parts(&self, node: u32, nth: u32, show: &mut dyn FnMut(u32, &dyn Any)) {
        if let Some(at) = self.0[node as usize].place.at {
            <V as Stored>::parts(at.link(), Some(nth), show);
        }
    }

    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let host = &self.0[node as usize];
        let mut child = host.child.take().expect("one plan per capture");
        let ports = child.capture_ports(from);
        let plain = child.plain_ports(&ports);
        let mut plan = child.plan();
        let result = plan.has_result().then(|| plan.take_result());
        // Error, key, value. Every combination the host can announce
        // is one contiguous range, including a failure after a write.
        // The lists of a composite are in order: its parts, then the error.
        let errors = readers.only_names;
        let mut ordered = readers.all.to_vec();
        if !readers.grouped {
            ordered.rotate_right(errors);
        }
        to.push(
            Host::<V> {
                desc: host.desc,
                at: host.place.at(),
                restart: host.restart,
                result,
                plan,
                ports,
                plain,
                errors,
                grouped: readers.grouped,
                splitters: readers.splitters,
            },
            &ordered,
        );
    }
}

// The projection has a rank and readers, but the stamp and value
// themselves belong to the host. Pruning it leaves the host intact.
struct Projection {
    desc: &'static NodeDesc,
    error: ErrorPlace,
    at: Option<Off<()>>,
}

#[derive(Default)]
struct Errors(Vec<Projection>);

impl Kind for Errors {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        self.0[node as usize].at = Some(layout.place());
        room.add::<Notify>(readers);
        Hooks {
            starts: false,
            stops: false,
        }
    }

    fn link(&self, node: u32, into: &mut dyn Any) {
        if let Some(into) = into.downcast_mut::<Option<Link<CapturedError>>>() {
            *into = self.0[node as usize].error.get();
        }
    }

    fn record(&self, node: u32, _: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let projection = &self.0[node as usize];
        to.push(
            Notify(
                projection.at.expect("the projection was placed"),
                projection.desc,
            ),
            readers.all,
        );
    }
}

struct Notify(Off<()>, &'static NodeDesc);

impl Called for Notify {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Init(start) => start.make(self.0, ()),
            Job::Run(..) | Job::Keep(..) => return Flow::Ran(readers),
            Job::Describe(desc) => *desc = Some(self.1),
            Job::Start(..) | Job::Stop(..) | Job::Find(..) | Job::Mesh(..) | Job::Beyond(..) => {}
        }
        Flow::Idle
    }
}
