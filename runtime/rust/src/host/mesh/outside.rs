//! The joined meshes as one node of a run's graph, and those who ask them from
//! outside (MESH-3, MESH-8).
//!
//! The node's output is its [`Board`]: the members, where one who asks reads
//! the result in place. The host has its turn after all that its members take
//! from the graph, and before all who ask. So a member that lives is read at
//! once. What the askers hold goes through a book, as for a `subscribe`, and
//! reaches the host in the next cycle.
//!
//! In a `map` one who asks hears of its own member alone. The table of the
//! members has a slot for each address, as a dictionary has one for each key,
//! so the lists of `wants` serve for both.

use std::sync::Arc;

use super::plans::{Address, Around, Dispatch, InstanceKey, Joined, MESH, Template};
use crate::flow::{Flow, Job};
use crate::host::{Wanted, gather_keys};
use crate::memory::{Called, FrameMut, Link, Lower, Node, Off, Stamped, Wakes};
use crate::services::send;
use crate::stored::registered;
use crate::table::slots::Seen;
use crate::views::News;
use crate::wants::{Want, Wants};
use crate::{Cx, Key, NodeDesc, Out, Place, Stored, Time};

/// The output of the host.
pub(crate) struct Board<K>(Box<Joined<K>>);
registered! { [K: Key] Board<K> { Self(joined) } }

impl<K: Key> Wanted for Link<Board<K>> {
    fn gather(
        &self,
        host: &Lower<'_>,
        now: Time,
        seen: &mut Seen,
        wants: &mut Wants,
        nth: usize,
        wake: &mut dyn FnMut(u32, u32),
    ) {
        let board = host.input(*self, now).place();
        let keys = board.map(|board| board.inside().0.keys());
        gather_keys::<Address<K>, _>(keys, now, seen, wants, nth, wake);
    }
}

/// The record of the host.
pub(crate) struct Host<K> {
    /// Beside the board it has a wake of its own: the first of its members.
    pub(crate) at: Off<Node<Board<K>, Wakes>>,
    pub(crate) select: Dispatch<K>,
    pub(crate) kinds: Box<[Arc<Template<K>>]>,
    /// The number of the book in which the askers join and leave.
    pub(crate) book: usize,
}

impl<K: Key> Host<K> {
    fn run<'p>(&self, frame: FrameMut<'_>, readers: &'p [u32], cx: &mut Cx<'_>) -> Flow<'p> {
        let now = cx.now();
        let (host, Node { out, own }) = frame.split(self.at);
        own.before(now);
        let mut out = Out::new(out, now);
        let joined = &mut *out.inside().0;
        let given = cx.given();
        if let Some(book) = given.services.borrow_mut().of::<Address<K>>(self.book) {
            book.deliver(now, |address, join| joined.request(address, join));
        }
        let around = Around {
            host,
            given,
            walk: cx.walk,
            report: cx.report(),
        };
        if let Err(failure) = joined.cycle(now, around) {
            // MESH-7. The members stop with the graph around, which ends now.
            *own = Wakes::new();
            return Flow::Fail(Box::new(failure));
        }
        joined.settle(cx);
        own.pending = joined.next_turn();
        let changed = joined.changed();
        own.after(now + 1, cx);
        if !changed {
            return Flow::Idle;
        }
        out.publish();
        cx.record(self.at.link(), News::Value);
        Flow::Ran(readers)
    }
}

impl<K: Key> Called for Host<K> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Init(start) => {
                let joined = Joined::new(Arc::clone(&self.select), &self.kinds);
                start.make(
                    self.at,
                    Node {
                        out: Stamped::never(Board(Box::new(joined))),
                        own: Wakes::new(),
                    },
                );
            }
            // Its members start in its turns.
            Job::Start(..) => {}
            // It is in the root, and gives no member's result.
            Job::Run(frame, cx) | Job::Keep(frame, cx, _) => {
                return self.run(frame, readers, cx);
            }
            Job::Stop(frame, cx) => {
                let (host, Node { out, own }) = frame.split(self.at);
                *own = Wakes::new();
                let given = cx.given();
                let joined = &mut *out.inside_mut().0;
                let around = Around {
                    host,
                    given,
                    walk: cx.walk,
                    report: None,
                };
                if let Err(failure) = joined.end(cx.now(), around) {
                    return Flow::Fail(Box::new(failure));
                }
            }
            Job::Find(frame, hint, found) => *found = frame.split(self.at).1.own.find(hint),
            Job::Mesh(..) => unreachable!("a mesh is in the root, and in no member"),
            Job::Beyond(..) => {}
            Job::Describe(node) => *node = Some(MESH),
        }
        Flow::Idle
    }
}

/// What one who asks from outside keeps.
pub(crate) struct Asker<K> {
    /// The member that it asks for.
    held: Option<Address<K>>,
    /// The one that it found there: another member of the same key is new.
    found: Option<(u32, u32)>,
    want: Want,
}
registered! { [K: Key] Asker<K> { Self { held, found, want } } }

/// The record of an ask from outside.
pub(crate) struct Ask<K, V, T> {
    pub(crate) at: Off<Node<T, Asker<K>>>,
    pub(crate) key: Link<K>,
    pub(crate) board: Link<Board<K>>,
    /// The number of the board among what the host around reads by key, where
    /// that wakes this node.
    pub(crate) by_key: Option<u32>,
    pub(crate) instance: InstanceKey,
    pub(crate) book: usize,
    pub(crate) project: fn(&V) -> T,
}

impl<K: Key, V: Stored, T: Stored + Default> Ask<K, V, T> {
    fn run<'p>(&self, frame: FrameMut<'_>, readers: &'p [u32], cx: &mut Cx<'_>) -> Flow<'p> {
        let now = cx.now();
        let (lower, Node { out, own }) = frame.split(self.at);
        let key = lower.input(self.key, now).value();
        let next = key.map(|key| Address(self.instance, key.clone()));
        // MESH-3, condition 3. The change reaches the mesh in the next cycle.
        send(self.book, &mut own.held, next, cx);
        match (&own.held, self.by_key) {
            (Some(address), Some(board)) => cx.want(&mut own.want, board, address),
            _ if own.want != Want::NONE => cx.want_none(&mut own.want),
            _ => {}
        }
        // Whoever holds it, a member that lives is read at once (condition 4).
        let board = lower.input(self.board, now).place();
        let board = board.expect("the host lies in the root").inside();
        let shown = own.held.as_ref().and_then(|held| board.0.shown(held));
        let found = shown.as_ref().map(|shown| shown.member);
        let moved = std::mem::replace(&mut own.found, found) != found;
        // On a further walk the stamp can be of an earlier one (TIME-3).
        let ticked = shown.as_ref().is_some_and(|shown| {
            shown.ticked
                && cx.report().map_or(shown.stamp == now, |report| {
                    lower.publication(self.board, report) == News::Value
                })
        });
        let mut out = Out::new(out, now);
        match shown.and_then(|shown| shown.value) {
            // CTRL-13. One that is new here ticks with what it holds.
            Some(value) if moved || ticked => {
                let value = value.downcast_ref().expect("mesh result type");
                out.write((self.project)(value));
            }
            Some(_) => {}
            None => out.invalidate(),
        }
        if !out.changed() {
            return Flow::Idle;
        }
        cx.record(self.at.link(), News::Value);
        Flow::Ran(readers)
    }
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
                    own: Asker {
                        held: None,
                        found: None,
                        want: Want::NONE,
                    },
                },
            ),
            // It is in no member of a mesh.
            Job::Run(frame, cx) | Job::Keep(frame, cx, _) => {
                return self.run(frame, readers, cx);
            }
            Job::Stop(frame, cx) => send(self.book, &mut frame.split(self.at).1.own.held, None, cx),
            Job::Describe(node) => *node = Some(DESC),
            Job::Start(..) | Job::Find(..) | Job::Mesh(..) | Job::Beyond(..) => {}
        }
        Flow::Idle
    }
}
