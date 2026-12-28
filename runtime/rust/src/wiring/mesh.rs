//! Inline mesh selections are plan records, so a pause retains the due
//! bits of the enclosing branch, map and member (MESH-2, MESH-5).

use std::any::TypeId;
use std::sync::Arc;

use super::{Heard, HostPlace, Hosts, PendingHost, Sources, Wire, Wiring};
use crate::flow::{Flow, Job};
use crate::memory::{Called, Link, Node, Off, Records, Stamped};
use crate::mesh::{Alias, InstanceKey, Lease, Moving, Retention};
use crate::{Key, NodeDesc, Out, Place, Plan, Stored};

impl Wiring {
    /// Wire one implementation once. Its members share the plan, including
    /// its key node, but have separate frames (MESH-4).
    pub fn mesh_plan<K: Key, V: Stored>(
        build: impl FnOnce(&mut Wiring, Wire<K>) -> Wire<V>,
    ) -> Plan {
        let mut globals = crate::Store::default();
        let mut plan = Self::mesh_member(&mut globals, build);
        plan.globals = globals.into_entries();
        plan
    }

    pub(crate) fn mesh_member<K: Key, V: Stored>(
        globals: &mut crate::Store,
        build: impl FnOnce(&mut Wiring, Wire<K>) -> Wire<V>,
    ) -> Plan {
        let mut wiring = Wiring::new().child(Some(TypeId::of::<K>()));
        std::mem::swap(globals, &mut wiring.globals);
        let key = wiring.key();
        let result = build(&mut wiring, key);
        wiring.result(result);
        std::mem::swap(globals, &mut wiring.globals);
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
        self.selection(
            instance,
            key,
            None,
            Arc::new(move |value, _, _| project(value)),
        )
    }

    /// MESH-5. Use as the result of a mesh plan registered for V.
    /// A chain forwards one designation, even for non-Clone values.
    pub fn mesh_alias<K: Key, V: Stored>(
        &mut self,
        instance: InstanceKey,
        key: Wire<K>,
    ) -> Wire<Alias<V>> {
        let wire = self.selection(
            instance,
            key,
            None,
            Arc::new(|_: &V, _, source| Alias(source, std::marker::PhantomData)),
        );
        self.mesh_aliases.push(wire.node.index);
        wire
    }

    /// CTRL-13. On a move, also borrow the previously designated
    /// endpoint as it was before this turn, even if it publishes
    /// again or loses its last reader during the move. Whole outputs
    /// need no clone. Dictionary entries can implement `Clone` or be
    /// [`Fields`](crate::Fields) records with cloneable leaves. A map
    /// copies the previous entries while keeping its member frames live.
    pub fn ask_moving<K: Key, V: Moving, T: Stored + Default>(
        &mut self,
        instance: InstanceKey,
        key: Wire<K>,
        project: fn(&V, Option<&V>) -> T,
    ) -> Wire<T> {
        self.selection(
            instance,
            key,
            Some(Retention::of::<V>()),
            Arc::new(move |value, previous, _| project(value, previous)),
        )
    }

    fn selection<K: Key, V: Stored, T: Stored + Default>(
        &mut self,
        instance: InstanceKey,
        key: Wire<K>,
        moving: Option<Retention>,
        project: Projection<V, T>,
    ) -> Wire<T> {
        let (kind, Hosts(all)) = self.kinds.of::<Hosts<Selection<K, V, T>>>();
        let index = all.len() as u32;
        all.push(Selection {
            instance,
            moving,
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

type State = Option<Box<Lease>>;
crate::stored::registered! { [] SelectionState { Self(lease) } }
struct SelectionState(State);

type Projection<V, T> = Arc<dyn Fn(&V, Option<&V>, u32) -> T + Send + Sync>;
struct Selection<K, V, T> {
    instance: InstanceKey,
    moving: Option<Retention>,
    project: Projection<V, T>,
    place: HostPlace<T, SelectionState>,
    key: std::marker::PhantomData<K>,
}
impl<K: Key, V: Stored, T: Stored + Default> PendingHost for Selection<K, V, T> {
    type Output = T;
    type State = SelectionState;
    type Record = Ask<K, V, T>;
    fn place(&mut self) -> &mut HostPlace<Self::Output, Self::State> {
        &mut self.place
    }
    fn placed(&self) -> &HostPlace<Self::Output, Self::State> {
        &self.place
    }
    fn record(&self, from: &mut Sources<'_>, readers: Heard<'_>, to: &mut Records) {
        to.push(
            Ask::<K, V, T> {
                at: self.place.at(),
                key: from.next(),
                instance: self.instance,
                moving: self.moving,
                project: self.project.clone(),
            },
            readers.all,
        );
    }
}

struct Ask<K, V, T> {
    at: Off<Node<T, SelectionState>>,
    key: Link<K>,
    instance: InstanceKey,
    moving: Option<Retention>,
    project: Projection<V, T>,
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
                out.mesh_result(&lower, self.at.link());
                if let Some(key) = lower.input(self.key, now).value() {
                    let mut path = vec![(cx.node, 0)];
                    let mut up = lower.up.expect("an inline ask has a member");
                    while up.mesh.is_none() {
                        path.push(up.step);
                        up = up.host.up.expect("an inline ask has a member");
                    }
                    path.reverse();
                    let mesh = up.mesh.unwrap();
                    let lease = own.0.get_or_insert_with(|| Box::new(mesh.lease()));
                    let Some(read) = mesh.ask(
                        up.others.unwrap(),
                        self.instance,
                        key,
                        path,
                        lease.place,
                        self.moving,
                    ) else {
                        return Flow::Waits;
                    };
                    if !read.changed {
                        return Flow::Idle;
                    }
                    if let Some(value) = read.value {
                        out.write((self.project)(
                            value.downcast_ref().expect("mesh result type"),
                            read.previous
                                .map(|v| v.downcast_ref().expect("previous result type")),
                            read.source,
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
