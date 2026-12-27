//! Inline mesh selections are plan records, so a pause retains the due
//! bits of the enclosing branch, map and member (MESH-2, MESH-5).

use std::any::{Any, TypeId};
use std::sync::Arc;

use super::{Heard, Hooks, HostPlace, Kind, Sources, Wire, Wiring};
use crate::flow::{Flow, Job};
use crate::memory::{Called, Layout, Link, Node, Off, Records, Room, Stamped};
use crate::mesh::InstanceKey;
use crate::{Key, NodeDesc, Out, Place, Plan, Stored};

impl Wiring {
    /// Wire one implementation once. Its members share the plan, including
    /// its key node, but have separate frames (MESH-4).
    pub fn mesh_plan<K: Key, V: Stored>(
        build: impl FnOnce(&mut Wiring, Wire<K>) -> Wire<V>,
    ) -> Plan {
        let mut wiring = Wiring::new().child(Some(TypeId::of::<K>()));
        let key = wiring.key();
        let result = build(&mut wiring, key);
        wiring.result(result);
        wiring.plan()
    }

    /// MESH-5. Ask for a result of type V. The projection reads the value
    /// in the selected frame. Only its output has to live in this frame.
    pub fn ask<K: Key, V: Stored, T: Stored + Default>(
        &mut self,
        instance: InstanceKey,
        key: Wire<K>,
        project: fn(&V) -> T,
    ) -> Wire<T> {
        let (kind, Selections(all)) = self.kinds.of::<Selections<K, V, T>>();
        let index = all.len() as u32;
        all.push(Selection {
            instance,
            project,
            place: HostPlace::new(true),
            key: std::marker::PhantomData,
        });
        let wire = self.add(kind, index, [0; 2], |edges| edges.add(key));
        self.stops.push(wire.node.index);
        wire
    }
}

// A stop releases the hold even when a map retains the slot's values
// until the next cycle. Each new branch entry gets its own identity.
struct Lease(Arc<()>);
type State = Option<Box<Lease>>;
crate::stored::registered! { [] SelectionState { Self(lease) } }
struct SelectionState(State);

struct Selection<K, V, T> {
    instance: InstanceKey,
    project: fn(&V) -> T,
    place: HostPlace<T, SelectionState>,
    key: std::marker::PhantomData<K>,
}
struct Selections<K, V, T>(Vec<Selection<K, V, T>>);

impl<K, V, T> Default for Selections<K, V, T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<K: Key, V: Stored, T: Stored + Default> Kind for Selections<K, V, T> {
    fn place(&mut self, node: u32, readers: usize, layout: &mut Layout, room: &mut Room) -> Hooks {
        self.0[node as usize]
            .place
            .reserve::<Ask<K, V, T>>(readers, layout, room)
    }
    fn link(&self, node: u32, into: &mut dyn Any) {
        self.0[node as usize].place.link(into);
    }
    fn record(&self, node: u32, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        let selection = &self.0[node as usize];
        to.push(
            Ask::<K, V, T> {
                at: selection.place.at(),
                key: from.next(),
                instance: selection.instance,
                project: selection.project,
            },
            readers.all,
        );
    }
}

struct Ask<K, V, T> {
    at: Off<Node<T, SelectionState>>,
    key: Link<K>,
    instance: InstanceKey,
    project: fn(&V) -> T,
}

impl<K: Key, V: Stored, T: Stored + Default> Called for Ask<K, V, T> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        const DESC: &NodeDesc = &NodeDesc {
            name: "mesh ask",
            at: Place { file: "", line: 0 },
        };
        match job {
            Job::Init(start) => start.make(
                self.at,
                Node {
                    out: Stamped::never(T::default()),
                    own: SelectionState(None),
                },
            ),
            Job::Describe(node) => *node = Some(DESC),
            Job::Stop(frame, _) => frame.split(self.at).1.own.0 = None,
            Job::Run(frame, cx) => {
                let (lower, Node { out, own }) = frame.split(self.at);
                let now = cx.now();
                let mut out = Out::new(out, now);
                if let Some(key) = lower.input(self.key, now).value() {
                    let mut path = vec![(cx.node, 0)];
                    let mut up = lower.up.expect("an inline ask has a member");
                    while up.mesh.is_none() {
                        path.push(up.step);
                        up = up.host.up.expect("an inline ask has a member");
                    }
                    path.reverse();
                    let lease = own.0.get_or_insert_with(|| Box::new(Lease(Arc::new(()))));
                    let Some(read) = up.mesh.unwrap().ask(
                        up.others.unwrap(),
                        self.instance,
                        key,
                        path,
                        Arc::downgrade(&lease.0),
                    ) else {
                        return Flow::Waits;
                    };
                    if !read.changed {
                        return Flow::Idle;
                    }
                    if let Some(value) = read.value {
                        out.write((self.project)(
                            value.downcast_ref().expect("mesh result type"),
                        ));
                    } else {
                        out.invalidate()
                    }
                } else {
                    own.0 = None;
                    out.invalidate();
                }
                if out.changed() {
                    return Flow::Ran(readers);
                }
            }
            Job::Start(..) | Job::Find(..) | Job::Mesh(..) => {}
        }
        Flow::Idle
    }
}
