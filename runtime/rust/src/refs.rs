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
mod key;
pub use fields::{Fields, Selected};
pub(crate) use key::AnyKey;
use key::HeldKey;

use std::any::Any;
use std::marker::PhantomData;

use crate::beyond::{self, Beyond, Endpoint};
use crate::composite::{EntryParts, InPlace, Seen};
use crate::flow::{Flow, Job};
use crate::keep::Kept;
use crate::memory::{Called, FrameMut, In, Link, Lower, Node, Off, Out, Stamped, Stored, Time};
use crate::piece::{Cx, NodeDesc, Place};
use crate::publications::Report;
use crate::stored::registered;
use crate::table::EntryId;
use crate::table::endpoint::{Dict, Key};
use crate::views::News;
use crate::wants::Want;

/// What a reference names. `at` is the number of a candidate.
///
/// `K` is the form in which it has a key: a [`HeldKey`] in the result of a node,
/// and a `&dyn Any` for the resolver that looks it up. What a resolver gives has
/// no key: that is a `To<i64>`, which can be copied and needs no `drop`.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum To<K> {
    /// Nothing: the empty designation.
    Nothing,
    /// The candidate itself.
    At(u32),
    /// One entry of the candidate. It ends with the entry, and a later one of its
    /// key is another (END-10).
    Entry { at: u32, entry: EntryId },
    /// Whatever entry the key has in the candidate. Only the source of a resolver
    /// says so: what `ref` parameters see is the entry of now.
    Key { at: u32, key: K },
    /// The entry that it named has left. Nobody was told, as that is no write, and
    /// the next write is a change, whatever it names (END-10).
    Expired,
}

registered! {
    [K: Stored] To<K> {
        Self::Nothing,
        Self::At(at),
        Self::Entry { at, entry },
        Self::Key { at, key },
        Self::Expired,
    }
}

// Each resolver has one in its frame, and so has each node that names.
const _: () = assert!(
    size_of::<To<i64>>() == 24 && size_of::<To<HeldKey>>() == 24,
    "a designation is a small value"
);

impl<K> To<K> {
    /// The same with the key in another form, or `None` if it has a key without
    /// that form.
    fn keyed<'k, L>(&'k self, form: impl FnOnce(&'k K) -> Option<L>) -> Option<To<L>> {
        Some(match self {
            To::Nothing => To::Nothing,
            To::At(at) => To::At(*at),
            To::Entry { at, entry } => To::Entry {
                at: *at,
                entry: *entry,
            },
            To::Key { at, key } => To::Key {
                at: *at,
                key: form(key)?,
            },
            To::Expired => To::Expired,
        })
    }
}

impl To<HeldKey> {
    /// The same without an allocation, or `None` if its key has one.
    fn plain(&self) -> Option<To<i64>> {
        self.keyed(HeldKey::number)
    }
}

impl To<i64> {
    /// Translate the input's candidate number to the forwarding node's
    /// list, where several inputs may share one candidate (FN-16).
    fn forwarded(self, indices: &Translation) -> Self {
        let index = |at: u32| match indices {
            Translation::Shift(start) => *start + at,
            Translation::Table(numbers) => numbers[at as usize],
        };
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
    to: To<HeldKey>,
    of: PhantomData<fn(T) -> T>,
}

registered! {
    [T: 'static] Ref<T> { Self { to, of } }
}

// By hand: `derive` would ask that `T` has them.
impl<T> Clone for Ref<T> {
    fn clone(&self) -> Self {
        Ref::new(self.to.clone())
    }
}
impl<T> Default for Ref<T> {
    fn default() -> Self {
        Ref::new(To::Nothing)
    }
}

impl<T> Ref<T> {
    fn new(to: To<HeldKey>) -> Self {
        Ref {
            to,
            of: PhantomData,
        }
    }

    /// What it names, for the resolver that follows it.
    fn asked(&self) -> Option<To<&dyn Any>> {
        self.to.keyed(|key| Some(key.any()))
    }
}

impl<T: Stored> Out<'_, Ref<T>> {
    /// Names an endpoint: `return` of a `ref` parameter, or of an entry. The
    /// designation that the result had before the evaluation is quiet (END-10),
    /// also if another one was named in between (END-5). One that has expired is
    /// never equal to what is named now, so the first write after that is not.
    pub fn name(&mut self, what: Ref<T>) {
        let same = if self.changed() {
            // A key with an allocation is not kept past the first write. Then the
            // resolver runs once more, and finds that nothing moved.
            let named = what.to.plain();
            named.is_some() && self.named == named
        } else {
            let had = self.value().map(|had| &had.to);
            let (before, same) = (had.and_then(To::plain), had == Some(&what.to));
            self.named = before;
            same
        };
        self.write(what);
        if same {
            self.take_back();
        }
    }
}

/// What a resolver found, for the `ref` parameters that are given it: the
/// designation in its concrete form, so never by key.
///
/// It is `pub` in a private module, as [`NamedLink`] names it.
pub struct Name<T> {
    to: To<i64>,
    of: PhantomData<fn(T) -> T>,
}

registered! {
    [T: 'static] Name<T> { Self { to, of } }
}

impl<T> Name<T> {
    fn new(to: To<i64>) -> Self {
        Name {
            to,
            of: PhantomData,
        }
    }
}

/// A `ref` parameter, as the type of an input and as what the body is given.
///
/// It is wired with an ordinary [`Wire`](crate::Wire) of a `T`. The node does not
/// wake for the ticks of what is named, and sees nothing of it.
pub struct Named<T> {
    to: Option<To<i64>>,
    modified: bool,
    lost: bool,
    of: PhantomData<fn(T) -> T>,
}

// By hand: `derive` would ask that `T` has them.
impl<T> Clone for Named<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T> Copy for Named<T> {}

/// TIME-9, TIME-10. Every question is of the reference, and none of what it names.
impl<T> Seen for Named<T> {
    fn valid(&self) -> bool {
        Named::valid(self)
    }

    fn modified(&self) -> bool {
        Named::modified(self)
    }

    fn changed(&self) -> bool {
        Named::modified(self) || self.lost()
    }

    fn all_valid(&self) -> bool {
        Named::valid(self)
    }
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
        let to = self.to.as_ref();
        let to = to.and_then(|to| to.keyed(|key| Some(HeldKey::new(*key))));
        Ref::new(to.unwrap_or(To::Nothing))
    }
}

/// A dictionary whose entries the node may name, as the type of an input. The
/// body is given its `dict`, as any input, and `at(key)`, the entry of a key.
///
/// It is wired with the [`Wire`](crate::Wire) of the dictionary.
pub struct Keyed<K, T>(PhantomData<fn(K) -> T>);

/// What the body is given for a [`Keyed`].
///
/// It is `pub` in a private module, as the sealed trait `Inputs` names it.
pub struct KeyedIn<'c, K, T> {
    /// The dictionary, as any input.
    pub dict: In<'c, Dict<K, T>>,
    /// The number of its candidate.
    base: u32,
}

impl<K: Key, T> KeyedIn<'_, K, T> {
    /// `d[key]`: whatever entry the key has, also one that comes later. A key that
    /// is no `i64` takes an allocation.
    pub fn at(&self, key: K) -> Ref<T> {
        Ref::new(To::Key {
            at: self.base,
            key: HeldKey::new(key),
        })
    }
}

/// TIME-10, FN-16. How a forwarded candidate is numbered by its reader.
pub enum Translation {
    /// A consecutive block beginning at this number, zero for identity.
    Shift(u32),
    /// The reader's number for each candidate in input order.
    Table(Box<[u32]>),
}

/// Where a [`Named`] is found.
pub enum NamedLink<T> {
    /// The one candidate of an ordinary connection.
    Direct(u32),
    /// A split entry of a `map`, which has a reference only while its dictionary has the
    /// member's key (MAP-8, TIME-10).
    Split {
        /// The candidate number of the split port.
        at: u32,
        /// Where the entry lies, to ask whether the dictionary has the key.
        link: Link<T>,
    },
    /// The input designation and its candidates in this node's list.
    Forward {
        /// Where the designation lies.
        cell: Link<Name<T>>,
        /// Translate the input designation into this node's numbering.
        indices: Translation,
    },
}

impl<T: Stored> NamedLink<T> {
    pub(crate) fn view(&self, lower: &Lower<'_>, now: Time) -> Named<T> {
        let (to, modified, lost) = match self {
            // It was given when the graph started, and stays (TIME-10).
            Self::Direct(at) => (Some(To::At(*at)), lower.started() == now, false),
            // MAP-8, TIME-10. Present only while the split dictionary has the key.
            Self::Split { at, link } => {
                let (present, modified, lost) = lower.split_presence(*link, now);
                (present.then_some(To::At(*at)), modified, lost)
            }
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
pub struct KeyedLink<K, T> {
    pub(crate) base: u32,
    pub(crate) dict: Link<Dict<K, T>>,
}

impl<K: Key, T: Stored> KeyedLink<K, T> {
    pub(crate) fn view<'c>(&self, lower: &Lower<'c>, now: Time) -> KeyedIn<'c, K, T> {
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
    Dict(Box<dyn Entries<T>>, Option<u32>),
    /// One of another type, which a `Ref<T>` does not name.
    Other,
}

/// Why a key has the type that a dictionary looks for: the wiring gives both.
const ITS_KEY: &str = "a key is looked up in the dictionary that it was wired with";

/// Of which key a resolver hears.
pub(crate) enum Hears<'k> {
    /// This one, whether the dictionary has it or not.
    Key(&'k dyn Any),
    /// The one that has this entry.
    Of(EntryId),
}

/// A dictionary that a resolver may be told to follow by its entries. The
/// resolver knows of what type these are, and not of what type the keys. The
/// dictionary may be an entry itself, and gone.
pub(crate) trait Entries<T>: Send + Sync {
    /// Whether the entry is still there.
    fn holds(&self, lower: &Lower<'_>, now: Time, entry: EntryId) -> bool;
    /// The entry of a key, also one without a value: it is a key of the dictionary
    /// (MAP-10). `had` is the one from before, which needs no look-up.
    fn find(
        &self,
        lower: &Lower<'_>,
        now: Time,
        key: &dyn Any,
        had: Option<EntryId>,
    ) -> Option<EntryId>;
    /// Where the value of an entry lies, if it is there.
    fn target<'c>(&self, lower: &Lower<'c>, now: Time, entry: EntryId) -> Option<&'c Stamped<T>>;
    /// Whether the entry was published on this walk (TIME-2, TIME-3).
    fn published(&self, lower: &Lower<'_>, now: Time, entry: EntryId, report: Report<'_>) -> bool;
    /// The entry for who observes it after the resolver has ended (ERR-8.5).
    fn endpoint(&self, entry: EntryId) -> Beyond<T>;
    /// Asks the host for the changes of a key of this dictionary, which has the
    /// number `dict` there. Gives whether there is such a key.
    fn want(
        &self,
        lower: &Lower<'_>,
        hears: Hears<'_>,
        dict: u32,
        want: &mut Want,
        cx: &mut Cx<'_>,
    ) -> bool;
}

/// The dictionary at `link`, if it is there.
fn dict_at<'c, K: Key, T: Stored>(
    link: Link<Dict<K, T>>,
    lower: &Lower<'c>,
    now: Time,
) -> Option<&'c Dict<K, T>> {
    lower.input(link, now).place().map(Stamped::inside)
}

impl<K: Key, T: Stored> Entries<T> for Link<Dict<K, T>> {
    fn holds(&self, lower: &Lower<'_>, now: Time, entry: EntryId) -> bool {
        dict_at(*self, lower, now).is_some_and(|dict| dict.slots().holds(entry))
    }

    fn find(
        &self,
        lower: &Lower<'_>,
        now: Time,
        key: &dyn Any,
        had: Option<EntryId>,
    ) -> Option<EntryId> {
        let key: &K = key.downcast_ref().expect(ITS_KEY);
        let keys = dict_at(*self, lower, now)?.slots();
        if let Some(entry) = had
            && keys.holds(entry)
            && keys.look(entry.slot).key == key
        {
            return Some(entry);
        }
        keys.member(key).map(|slot| keys.entry_id(slot))
    }

    fn target<'c>(&self, lower: &Lower<'c>, now: Time, entry: EntryId) -> Option<&'c Stamped<T>> {
        dict_at(*self, lower, now)?.named(entry)
    }

    fn published(&self, lower: &Lower<'_>, now: Time, entry: EntryId, report: Report<'_>) -> bool {
        let told = Some(lower.publication(*self, report));
        dict_at(*self, lower, now).is_some_and(|dict| dict.ticked(told, entry))
    }

    fn endpoint(&self, entry: EntryId) -> Beyond<T> {
        Some(Box::new(beyond::Entry { dict: *self, entry }))
    }

    fn want(
        &self,
        lower: &Lower<'_>,
        hears: Hears<'_>,
        dict: u32,
        want: &mut Want,
        cx: &mut Cx<'_>,
    ) -> bool {
        let key: &K = match hears {
            Hears::Key(key) => key.downcast_ref().expect(ITS_KEY),
            Hears::Of(entry) => {
                let Some(there) = dict_at(*self, lower, cx.now()) else {
                    return false;
                };
                there.slots().look(entry.slot).key
            }
        };
        cx.want(want, dict, key);
        true
    }
}

/// One leaf `nth` of each composite entry of a dictionary, as [`Entries`] for a resolver
/// (FN-16, END-10). Each entry keeps its lifetime, and only edits of leaf `nth` publish.
pub(crate) struct EntryPartDict<K, P> {
    pub(crate) dict: Link<Dict<K, InPlace<P>>>,
    pub(crate) nth: u32,
}

impl<K: Key, P: EntryParts, T: Stored> Entries<T> for EntryPartDict<K, P> {
    fn holds(&self, lower: &Lower<'_>, now: Time, entry: EntryId) -> bool {
        self.dict.holds(lower, now, entry)
    }

    fn find(
        &self,
        lower: &Lower<'_>,
        now: Time,
        key: &dyn Any,
        had: Option<EntryId>,
    ) -> Option<EntryId> {
        self.dict.find(lower, now, key, had)
    }

    fn target<'c>(&self, lower: &Lower<'c>, now: Time, entry: EntryId) -> Option<&'c Stamped<T>> {
        let place = dict_at(self.dict, lower, now)?.named(entry)?;
        let parts = In::new(place, now).value()?;
        let mut nth = self.nth;
        let leaf: &Stamped<T> = parts
            .0
            .leaf(&mut nth)?
            .downcast_ref()
            .expect("a leaf has the type of its wire");
        Some(leaf)
    }

    fn published(&self, lower: &Lower<'_>, now: Time, entry: EntryId, report: Report<'_>) -> bool {
        let told = Some(lower.publication(self.dict, report));
        lower
            .input(self.dict, now)
            .leaf_ticked(told, entry, self.nth)
    }

    fn endpoint(&self, entry: EntryId) -> Beyond<T> {
        Some(Box::new(beyond::EntryPart {
            dict: self.dict,
            entry,
            nth: self.nth,
        }))
    }

    fn want(
        &self,
        lower: &Lower<'_>,
        hears: Hears<'_>,
        dict: u32,
        want: &mut Want,
        cx: &mut Cx<'_>,
    ) -> bool {
        self.dict.want(lower, hears, dict, want, cx)
    }
}

/// Finds the key by which a graph selects, or `None` where that has no value.
pub(crate) type FindKey =
    Box<dyn for<'c> Fn(&Lower<'c>, Time) -> Option<&'c dyn Any> + Send + Sync>;

/// Makes the [`FindKey`] of a link.
pub(crate) fn find_key<K: Key>(link: Link<K>) -> FindKey {
    Box::new(move |lower, now| Some(lower.input(link, now).value()?))
}

/// Where a resolver learns what to follow.
pub(crate) enum Source<T> {
    /// The result of a node.
    Named(Link<Ref<T>>),
    /// `d[key]` in a graph, where `d` is the one candidate.
    Key(FindKey),
}

impl<T: Stored> Source<T> {
    /// What to follow, or `None` for no reference, and whether that was said in
    /// this walk.
    fn read<'c>(
        &self,
        lower: &Lower<'c>,
        now: Time,
        report: Option<Report<'_>>,
    ) -> (Option<To<&'c dyn Any>>, bool) {
        match self {
            Source::Named(link) => {
                let named = lower.input(*link, now);
                let said = report.map_or_else(
                    || named.modified(),
                    |report| lower.publication(*link, report) == News::Value,
                );
                (named.value().and_then(Ref::asked), said)
            }
            // It always designates something: nothing, where the key has no
            // value (TIME-10). And it is selected anew each time.
            Source::Key(find) => {
                let to = find(lower, now).map_or(To::Nothing, |key| To::Key { at: 0, key });
                (Some(to), true)
            }
        }
    }
}

/// A resolver keeps the designation, a separate stamp for the producer's
/// stop hook (ERR-5, END-6) and the key it wants.
pub(crate) type Follower<T> = Node<Name<T>, Node<(), Want>>;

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
    found: Option<To<i64>>,
    target: Option<&'c Stamped<T>>,
    moved: bool,
}

impl<T: Selected> Resolver<T> {
    /// The dictionary that is candidate `at`.
    fn entries(&self, at: u32) -> &dyn Entries<T> {
        let Candidate::Dict(entries, _) = &self.candidates[at as usize] else {
            unreachable!("only a dictionary has entries");
        };
        &**entries
    }

    /// The concrete form of what the source says. `had` is what this found last.
    fn find(
        &self,
        lower: &Lower<'_>,
        now: Time,
        asked: To<&dyn Any>,
        said: bool,
        had: Option<To<i64>>,
    ) -> To<i64> {
        match asked {
            To::Nothing => To::Nothing,
            To::At(at) => To::At(at),
            To::Entry { at, entry } => {
                if self.entries(at).holds(lower, now, entry) {
                    To::Entry { at, entry }
                } else if said {
                    To::Nothing
                } else {
                    // And so until the node names something again: no later entry
                    // is this one.
                    To::Expired
                }
            }
            To::Key { at, key } => {
                let had = match had {
                    Some(To::Entry { at: same, entry }) if same == at => Some(entry),
                    _ => None,
                };
                let entry = self.entries(at).find(lower, now, key, had);
                entry.map_or(To::Nothing, |entry| To::Entry { at, entry })
            }
            To::Expired => To::Expired,
        }
    }

    /// The endpoint, if it is there.
    fn target<'c>(&self, lower: &Lower<'c>, now: Time, to: To<i64>) -> Option<&'c Stamped<T>> {
        match to {
            To::Nothing | To::Expired => None,
            To::At(at) => {
                let Candidate::At(link) = self.candidates[at as usize] else {
                    unreachable!("what is named whole is an output");
                };
                lower.input(link, now).place()
            }
            To::Entry { at, entry } => self.entries(at).target(lower, now, entry),
            To::Key { .. } => unreachable!("a resolver finds the entry of a key"),
        }
    }

    /// ERR-8.5. The endpoint for who observes it after this resolver has ended.
    fn beyond(&self, to: To<i64>) -> Beyond<T> {
        match to {
            To::At(at) => match &self.candidates[at as usize] {
                Candidate::At(link) => link.again(),
                _ => None,
            },
            To::Entry { at, entry } => self.entries(at).endpoint(entry),
            To::Nothing | To::Expired | To::Key { .. } => None,
        }
    }

    /// A candidate can wake this resolver for another key. A stamp from a
    /// previous walk must not repeat the selected value (TIME-2, TIME-3).
    fn published(&self, lower: &Lower<'_>, now: Time, to: To<i64>, report: Report<'_>) -> bool {
        match to {
            To::At(at) => {
                let Candidate::At(link) = self.candidates[at as usize] else {
                    unreachable!("the target is an output");
                };
                lower.publication(link, report) == News::Value
            }
            To::Entry { at, entry } => self.entries(at).published(lower, now, entry, report),
            _ => false,
        }
    }

    /// Asks for the changes of the key that concern what is followed, if its
    /// dictionary wakes by key, and for no other. In the frame of the dictionary
    /// the resolver is one of its readers.
    fn hear(
        &self,
        lower: &Lower<'_>,
        asked: Option<To<&dyn Any>>,
        found: Option<To<i64>>,
        want: &mut Want,
        cx: &mut Cx<'_>,
    ) {
        let wanted = match (asked, found) {
            // Also one that the dictionary has not.
            (Some(To::Key { at, key }), _) => Some((at, Hears::Key(key))),
            (_, Some(To::Entry { at, entry })) => Some((at, Hears::Of(entry))),
            _ => None,
        };
        if let Some((at, hears)) = wanted
            && let Candidate::Dict(entries, Some(dict)) = &self.candidates[at as usize]
            && entries.want(lower, hears, *dict, want, cx)
        {
            return;
        }
        if *want != Want::NONE {
            cx.want_none(want);
        }
    }

    /// TIME-10, END-10. Compare the endpoints without publishing a value.
    fn select<'c>(
        &self,
        lower: &Lower<'c>,
        now: Time,
        asked: Option<To<&dyn Any>>,
        said: bool,
        had: Option<To<i64>>,
    ) -> Selection<'c, T> {
        let found = asked.map(|asked| self.find(lower, now, asked, said, had));
        // TIME-10. A name-only forwarder retains the chosen identity,
        // independent of later choices by any earlier resolver.
        if self.candidates.is_empty() {
            return Selection {
                found,
                target: None,
                moved: found != had,
            };
        }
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
    fn stop_stamp(&self, lower: &Lower<'_>, now: Time, cell: &Stamped<Name<T>>) -> Time {
        let Source::Named(link) = &self.source else {
            unreachable!("only a reference producer has a stop hook");
        };
        let request = lower.output(*link);
        let Some(asked) = In::new(request, now).value() else {
            return request.stamp();
        };
        let had = In::new(cell, now).value().map(|name| name.to);
        // END-10. Losing a held entry is silent. A later forwarding of an
        // expired input asks for Nothing explicitly (see To::forwarded). Only a
        // named entry depends on `said`, so what a key gives here has no effect.
        let said = had != asked.to.plain() && had != Some(To::Expired);
        let selection = self.select(lower, now, asked.asked(), said, had);
        if selection.moved { now } else { cell.stamp() }
    }

    fn run(
        &self,
        lower: &Lower<'_>,
        node: &mut Node<T, Follower<T>>,
        cx: &mut Cx<'_>,
        kept: Option<&Kept>,
    ) -> Changed {
        #[cfg(test)]
        crate::trial::count(|counts| counts.resolved += 1);
        let now = cx.now();
        let Node { out: cell, own } = &mut node.own;
        let after = kept.and_then(|kept| kept.after(self.at.second()));
        let mut name = Out::with(cell, now, after.as_ref());
        let want = &mut own.own;
        let after = kept.and_then(|kept| kept.after(self.at.link()));
        let mut value = Out::with(&mut node.out, now, after.as_ref());
        let (asked, said) = self.source.read(lower, now, cx.report());
        let had = name.value().map(|had| had.to);
        let Selection {
            found,
            target,
            moved,
        } = self.select(lower, now, asked, said, had);
        match found {
            Some(found) if moved => name.write(Name::new(found)),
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
        self.hear(lower, asked, found, want, cx);
        Changed {
            value: value.changed(),
            name: name.changed(),
        }
    }

    /// One evaluation, with who hears of it.
    fn turn<'p>(
        &self,
        frame: FrameMut<'_>,
        readers: &'p [u32],
        cx: &mut Cx<'_>,
        kept: Option<&Kept>,
    ) -> Flow<'p> {
        let (lower, node) = frame.split(self.at);
        let Changed { value, name } = self.run(&lower, node, cx, kept);
        if value {
            cx.record(self.at.link(), News::Value);
        }
        if name {
            cx.record(self.at.second(), News::Value);
        }
        match (value, name) {
            (true, true) => Flow::Ran(readers),
            (true, false) => Flow::Ran(&readers[..self.values]),
            (false, true) => Flow::Ran(&readers[self.names..]),
            (false, false) => Flow::Idle,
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
                    out: Stamped::never(Name::new(To::Nothing)),
                    own: Node {
                        out: Stamped::never(()),
                        own: Want::NONE,
                    },
                };
                let out = Stamped::never(T::default());
                start.make(self.at, Node { out, own });
            }
            Job::Run(frame, cx) => return self.turn(frame, readers, cx, None),
            Job::Keep(frame, cx, kept) => return self.turn(frame, readers, cx, Some(kept)),
            Job::Stop(frame, cx) => {
                let (lower, node) = frame.split(self.at);
                let stamp = self.stop_stamp(&lower, cx.now(), &node.own.out);
                node.own.own.out.replace_stamp(stamp);
            }
            Job::Describe(node) => *node = Some(DESC),
            Job::Beyond(frame, _, into) => {
                let name = &frame.split(self.at).1.own.out;
                if name.stamp() > crate::NEVER {
                    beyond::tell(self.beyond(name.inside().to), into);
                }
            }
            Job::Start(..) | Job::Mesh(..) | Job::Find(..) => {}
        }
        Flow::Idle
    }
}
