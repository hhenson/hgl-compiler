//! References (TIME-10, FN-16, END-10): a node names an endpoint, and whoever
//! reads the reference observes that endpoint.
//!
//! What a reference can name is known when the graph is wired: its *candidates*,
//! those of the `ref` parameters ([`Named`]) and of the dictionaries ([`Keyed`])
//! of its node, each once. A designation ([`To`]) is a number in that
//! list, and for the entry of a dictionary which one it is ([`EntryId`]). So it
//! holds no address, and no offset is made from it.
//!
//! One [`Resolver`] for each reference, a node of the engine's own, stands after
//! the reference and its candidates. It has two results: the value of what is
//! named, which plain readers read as any other output, and the designation in
//! its concrete form, for the `ref` parameters. `d[key]` in a graph is a resolver
//! too, whose source is the key.

mod fields;
pub use fields::{Fields, Selected};

use std::marker::PhantomData;

use crate::flow::{Flow, Job};
use crate::memory::{Called, In, Link, Lower, Node, Off, Out, Stamped, Stored, Time};
use crate::piece::{Cx, NodeDesc, Place};
use crate::publications::Report;
use crate::stored::registered;
use crate::table::EntryId;
use crate::table::endpoint::Dict;
use crate::views::News;
use crate::wants::{Want, Wanted};

/// What a reference names. `at` is the number of a candidate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum To {
    /// Nothing: the empty designation.
    #[default]
    Nothing,
    /// The candidate itself.
    At(u32),
    /// One entry of the candidate. It ends with the entry, and a later one of its
    /// key is another (END-10).
    Entry { at: u32, entry: EntryId },
    /// Whatever entry the key has in the candidate. Only the source of a resolver
    /// says so: what `ref` parameters see is the entry of now.
    Key { at: u32, key: i64 },
    /// The entry that it named has left. Nobody was told, as that is no write, and
    /// the next write is a change, whatever it names (END-10).
    Expired,
}

registered! {
    [] To {
        Self::Nothing,
        Self::At(at),
        Self::Entry { at, entry },
        Self::Key { at, key },
        Self::Expired,
    }
}

// Each resolver has one in its frame, and so has each node that names.
const _: () = assert!(size_of::<To>() == 24, "a designation is a small value");

impl To {
    /// Translate the input's candidate number to the forwarding node's
    /// list, where several inputs may share one candidate (FN-16).
    fn forwarded(self, indices: &[u32]) -> Self {
        let index = |at: u32| indices[at as usize];
        match self {
            // Whoever passes on what has expired names nothing.
            To::Nothing | To::Expired => To::Nothing,
            To::At(at) => To::At(index(at)),
            To::Entry { at, entry } => To::Entry {
                at: index(at),
                entry,
            },
            To::Key { at, key } => To::Key { at: index(at), key },
        }
    }
}

/// The result `ref T` of a node: the [`Out`](crate::Piece::Out) of a piece whose
/// readers follow what it [names](Out::name).
///
/// The default names nothing. A node may not keep one in its state (TYPE-12).
pub struct Ref<T> {
    pub(crate) to: To,
    of: PhantomData<fn(T) -> T>,
}

registered! {
    [T: 'static] Ref<T> { Self { to, of } }
}

// By hand: `derive` would ask that `T` has them.
impl<T> Clone for Ref<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Ref<T> {}
impl<T> Default for Ref<T> {
    fn default() -> Self {
        Ref::new(To::Nothing)
    }
}

impl<T> Ref<T> {
    pub(crate) fn new(to: To) -> Self {
        Ref {
            to,
            of: PhantomData,
        }
    }
}

impl<T: Stored> Out<'_, Ref<T>> {
    /// Names an endpoint: `return` of a `ref` parameter, or of an entry. The
    /// designation that the result had before the evaluation is quiet (END-10),
    /// also if another one was named in between (END-5). One that has expired is
    /// never equal to what is named now, so the first write after that is not.
    pub fn name(&mut self, what: Ref<T>) {
        if !self.changed() {
            self.named = self.value().map(|had| had.to);
        }
        self.write(what);
        if self.named == Some(what.to) {
            self.take_back();
        }
    }
}

/// A `ref` parameter, as the type of an input and as what the body is given.
///
/// It is wired with an ordinary [`Wire`](crate::Wire) of a `T`. The node does not
/// wake for the ticks of what is named, and sees nothing of it.
pub struct Named<T> {
    to: Option<To>,
    modified: bool,
    lost: bool,
    of: PhantomData<fn(T) -> T>,
}

impl<T> Named<T> {
    /// Whether it holds a reference, whatever that names.
    pub fn valid(&self) -> bool {
        self.to.is_some()
    }

    /// Whether it was given another one in this cycle.
    pub fn modified(&self) -> bool {
        self.modified
    }

    /// Whether it lost its reference in this cycle, which wakes the node (END-4).
    pub(crate) fn lost(&self) -> bool {
        self.lost
    }

    /// What it names, for [`Out::name`]. Without a reference that is nothing
    /// (FN-16).
    pub fn get(&self) -> Ref<T> {
        Ref::new(self.to.unwrap_or_default())
    }
}

/// A dictionary whose entries the node may name, as the type of an input. The
/// body is given its `dict`, as any input, and `at(key)`, the entry of a key.
///
/// It is wired with the [`Wire`](crate::Wire) of the dictionary. Its keys are
/// `i64`, as those are what a designation can hold yet (#3724).
pub struct Keyed<T>(PhantomData<fn(T) -> T>);

/// What the body is given for a [`Keyed`].
///
/// It is `pub` in a private module, as the sealed trait `Inputs` names it.
pub struct KeyedIn<'c, T> {
    /// The dictionary, as any input.
    pub dict: In<'c, Dict<i64, T>>,
    /// The number of its candidate.
    base: u32,
}

impl<T> KeyedIn<'_, T> {
    /// `d[key]`: whatever entry the key has, also one that comes later.
    pub fn at(&self, key: i64) -> Ref<T> {
        let at = self.base;
        Ref::new(To::Key { at, key })
    }
}

/// Where a [`Named`] is found.
pub enum NamedLink<T> {
    /// The one candidate of an ordinary connection.
    Direct(u32),
    /// The input designation and its candidates in this node's list.
    Forward {
        /// Where the designation lies.
        cell: Link<Ref<T>>,
        /// Indexed by the input designation's candidate number.
        indices: Box<[u32]>,
    },
}

impl<T: Stored> NamedLink<T> {
    pub(crate) fn view(&self, lower: &Lower<'_>, now: Time) -> Named<T> {
        let (to, modified, lost) = match self {
            // It was given when the graph started, and stays (TIME-10).
            Self::Direct(at) => (Some(To::At(*at)), lower.started() == now, false),
            Self::Forward { cell, indices } => {
                let cell = lower.input(*cell, now);
                let to = cell.value().map(|cell| cell.to.forwarded(indices));
                (to, cell.modified(), cell.lost())
            }
        };
        Named {
            to,
            modified,
            lost,
            of: PhantomData,
        }
    }
}

/// Where a [`Keyed`] is found.
pub struct KeyedLink<T> {
    pub(crate) base: u32,
    pub(crate) dict: Link<Dict<i64, T>>,
}

impl<T: Stored> KeyedLink<T> {
    pub(crate) fn view<'c>(&self, lower: &Lower<'c>, now: Time) -> KeyedIn<'c, T> {
        KeyedIn {
            dict: lower.input(self.dict, now),
            base: self.base,
        }
    }
}

/// What a resolver may be told to follow.
pub(crate) enum Candidate<T> {
    /// An output.
    At(Link<T>),
    /// A dictionary, by its entries. If it lies around the graph and wakes its
    /// readers by key, its number among those that do.
    Dict(Link<Dict<i64, T>>, Option<u32>),
    /// One of another type, which a `Ref<T>` does not name.
    Other,
}

/// Where a resolver learns what to follow.
pub(crate) enum Source<T> {
    /// The result of a node.
    Named(Link<Ref<T>>),
    /// `d[key]` in a graph, where `d` is the one candidate.
    Key(Link<i64>),
}

impl<T: Stored> Source<T> {
    /// What to follow, or `None` for no reference, and whether that was said in
    /// this walk.
    fn read(&self, lower: &Lower<'_>, now: Time, report: Option<Report<'_>>) -> (Option<To>, bool) {
        match self {
            Source::Named(link) => {
                let named = lower.input(*link, now);
                let said = report.map_or_else(
                    || named.modified(),
                    |report| lower.publication(*link, report) == News::Value,
                );
                (named.value().map(|named| named.to), said)
            }
            // It always designates something: nothing, where the key has no
            // value (TIME-10). And it is selected anew each time.
            Source::Key(link) => {
                let key = lower.input(*link, now).value();
                let to = key.map_or(To::Nothing, |key| To::Key { at: 0, key: *key });
                (Some(to), true)
            }
        }
    }
}

/// A resolver keeps the designation, a separate stamp for the producer's
/// stop hook (ERR-5, END-6) and the key it wants.
pub(crate) type Follower<T> = Node<Ref<T>, Node<(), Want>>;

/// The record of the resolver of one reference.
pub(crate) struct Resolver<T: Stored> {
    pub(crate) at: Off<Node<T, Follower<T>>>,
    pub(crate) source: Source<T>,
    pub(crate) candidates: Box<[Candidate<T>]>,
    /// The readers are first those of the value, up to `values`, and then those of
    /// the designation, from `names` on. In between are those of both.
    pub(crate) values: usize,
    pub(crate) names: usize,
}

/// What a run of a resolver changed.
struct Changed {
    value: bool,
    name: bool,
}

/// The result of comparing the current request with the retained designation.
struct Selection<'c, T> {
    found: Option<To>,
    target: Option<&'c Stamped<T>>,
    moved: bool,
}

impl<T: Selected> Resolver<T> {
    /// The dictionary that is candidate `at`, with its number. It may be an entry
    /// itself, and gone.
    fn dict<'c>(
        &self,
        lower: &Lower<'c>,
        now: Time,
        at: u32,
    ) -> (Option<&'c Dict<i64, T>>, Option<u32>) {
        let Candidate::Dict(link, by_key) = self.candidates[at as usize] else {
            unreachable!("only a dictionary has entries");
        };
        let place = lower.input(link, now).place();
        (place.map(Stamped::inside), by_key)
    }

    /// The concrete form of what the source says. `had` is what this found last.
    fn find(&self, lower: &Lower<'_>, now: Time, asked: To, said: bool, had: Option<To>) -> To {
        match asked {
            To::Entry { at, entry } => {
                let dict = self.dict(lower, now, at).0;
                if dict.is_some_and(|dict| dict.slots().holds(entry)) {
                    asked
                } else if said {
                    To::Nothing
                } else {
                    // And so until the node names something again: no later entry
                    // is this one.
                    To::Expired
                }
            }
            To::Key { at, key } => {
                let Some(dict) = self.dict(lower, now, at).0 else {
                    return To::Nothing;
                };
                let keys = dict.slots();
                // The one from before needs no look-up.
                if let Some(To::Entry { at: same, entry }) = had
                    && same == at
                    && keys.holds(entry)
                    && *keys.look(entry.slot).key == key
                {
                    return To::Entry { at, entry };
                }
                // Also one without a value: it is a key of the dictionary (MAP-10).
                keys.member(&key).map_or(To::Nothing, |slot| {
                    let entry = keys.entry_id(slot);
                    To::Entry { at, entry }
                })
            }
            To::Nothing | To::At(_) | To::Expired => asked,
        }
    }

    /// The endpoint, if it is there.
    fn target<'c>(&self, lower: &Lower<'c>, now: Time, to: To) -> Option<&'c Stamped<T>> {
        match to {
            To::Nothing | To::Expired => None,
            To::At(at) => {
                let Candidate::At(link) = self.candidates[at as usize] else {
                    unreachable!("what is named whole is an output");
                };
                lower.input(link, now).place()
            }
            To::Entry { at, entry } => self.dict(lower, now, at).0?.named(entry),
            To::Key { .. } => unreachable!("a resolver finds the entry of a key"),
        }
    }

    /// A candidate can wake this resolver for another key. A stamp from a
    /// previous walk must not repeat the selected value (TIME-2, TIME-3).
    fn published(&self, lower: &Lower<'_>, now: Time, to: To, report: Report<'_>) -> bool {
        match to {
            To::At(at) => {
                let Candidate::At(link) = self.candidates[at as usize] else {
                    unreachable!("the target is an output");
                };
                lower.publication(link, report) == News::Value
            }
            To::Entry { at, entry } => {
                let Candidate::Dict(link, _) = self.candidates[at as usize] else {
                    unreachable!("the target is an entry");
                };
                lower.publication(link, report) == News::Value
                    && self
                        .dict(lower, now, at)
                        .0
                        .is_some_and(|dict| dict.slots().look(entry.slot).news == News::Value)
            }
            _ => false,
        }
    }

    /// The key whose changes concern what is followed, if its dictionary wakes
    /// by key. In the frame of the dictionary the resolver is one of its readers.
    fn wanted(&self, lower: &Lower<'_>, now: Time, asked: Option<To>, found: To) -> Option<Wanted> {
        let at = match (asked, found) {
            (Some(To::Key { at, .. }), _) | (_, To::Entry { at, .. }) => at,
            _ => return None,
        };
        let Candidate::Dict(_, Some(by_key)) = self.candidates[at as usize] else {
            return None;
        };
        let key = match (asked, found) {
            // Also one that the dictionary has not.
            (Some(To::Key { key, .. }), _) => key,
            (_, To::Entry { entry, .. }) => {
                *self.dict(lower, now, at).0?.slots().look(entry.slot).key
            }
            _ => return None,
        };
        Some((by_key, key))
    }

    /// TIME-10, END-10. Compare the endpoints without publishing a value.
    fn select<'c>(
        &self,
        lower: &Lower<'c>,
        now: Time,
        asked: Option<To>,
        said: bool,
        had: Option<To>,
    ) -> Selection<'c, T> {
        let found = asked.map(|asked| self.find(lower, now, asked, said, had));
        let target = found.and_then(|found| self.target(lower, now, found));
        // Aliases such as `pick(flag, x, x)` are quiet (TIME-10). A split port
        // and an entry can share a place but only the entry expires (END-10).
        let moved = found != had
            && found != Some(To::Expired)
            && match (had, found) {
                (Some(before @ To::At(_)), Some(To::At(_)))
                | (Some(before @ To::Entry { .. }), Some(To::Entry { .. })) => {
                    let before = self.target(lower, now, before);
                    !matches!((before, target), (Some(a), Some(b)) if std::ptr::eq(a, b))
                }
                _ => true,
            };
        Selection {
            found,
            target,
            moved,
        }
    }

    /// ERR-5, TIME-7, END-6. A failure may interrupt a walk before resolution.
    /// Only the producer's hook sees this comparison. No reader is woken.
    fn stop_stamp(&self, lower: &Lower<'_>, now: Time, cell: &Stamped<Ref<T>>) -> Time {
        let Source::Named(link) = self.source else {
            unreachable!("only a reference producer has a stop hook");
        };
        let request = lower.output(link);
        let Some(asked) = In::new(request, now).value() else {
            return request.stamp();
        };
        let had = In::new(cell, now).value().map(|name| name.to);
        // END-10. Losing a held entry is silent. A later forwarding of an
        // expired input asks for Nothing explicitly (see To::forwarded).
        let said = had != Some(asked.to) && had != Some(To::Expired);
        let selection = self.select(lower, now, Some(asked.to), said, had);
        if selection.moved { now } else { cell.stamp() }
    }

    fn run(&self, lower: &Lower<'_>, node: &mut Node<T, Follower<T>>, cx: &mut Cx<'_>) -> Changed {
        #[cfg(test)]
        crate::trial::count(|counts| counts.resolved += 1);
        let now = cx.now();
        let Node { out: cell, own } = &mut node.own;
        let mut name = Out::new(cell, now);
        let want = &mut own.own;
        let mut value = Out::new(&mut node.out, now);
        value.mesh_result(lower, self.at.link());
        name.mesh_result(lower, self.at.second());
        let (asked, said) = self.source.read(lower, now, cx.report());
        let had = name.value().map(|had| had.to);
        let Selection {
            found,
            target,
            moved,
        } = self.select(lower, now, asked, said, had);
        match found {
            Some(found) if moved => name.write(Ref::new(found)),
            // Keep the current path, including silent expiry (FN-16, END-10).
            Some(found) => name.inside().to = found,
            None => name.invalidate(),
        }
        // An endpoint that is new to the readers ticks with what it holds.
        let published = |target: &Stamped<T>| {
            target.stamp() == now
                && cx.report().is_none_or(|report| {
                    self.published(
                        lower,
                        now,
                        found.expect("a target has a designation"),
                        report,
                    )
                })
        };
        match target.filter(|target| target.stamp() > crate::NEVER) {
            Some(target) if moved || published(target) => {
                T::deliver(&mut value, Some(target.inside()), moved);
            }
            Some(_) => {}
            None if value.valid() => T::deliver(&mut value, None, false),
            None => {}
        }
        let wanted = self.wanted(lower, now, asked, found.unwrap_or_default());
        if wanted.is_some() || *want != Want::NONE {
            cx.want(want, wanted);
        }
        Changed {
            value: value.changed(),
            name: name.changed(),
        }
    }
}

impl<T: Selected> Called for Resolver<T> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        const DESC: &NodeDesc = &NodeDesc {
            name: "reference",
            at: Place { file: "", line: 0 },
        };
        match job {
            Job::Init(start) => {
                let own = Node {
                    out: Stamped::never(Ref::default()),
                    own: Node {
                        out: Stamped::never(()),
                        own: Want::NONE,
                    },
                };
                let out = Stamped::never(T::default());
                start.make(self.at, Node { out, own });
            }
            Job::Run(frame, cx) => {
                let (lower, node) = frame.split(self.at);
                let Changed { value, name } = self.run(&lower, node, cx);
                if value {
                    cx.record(self.at.link(), News::Value);
                }
                if name {
                    cx.record(self.at.resolution().0, News::Value);
                }
                return match (value, name) {
                    (true, true) => Flow::Ran(readers),
                    (true, false) => Flow::Ran(&readers[..self.values]),
                    (false, true) => Flow::Ran(&readers[self.names..]),
                    (false, false) => Flow::Idle,
                };
            }
            Job::Stop(frame, cx) => {
                let (lower, node) = frame.split(self.at);
                let stamp = self.stop_stamp(&lower, cx.now(), &node.own.out);
                node.own.own.out.replace_stamp(stamp);
            }
            Job::Describe(node) => *node = Some(DESC),
            Job::Start(..) | Job::Mesh(..) | Job::Find(..) => {}
        }
        Flow::Idle
    }
}
