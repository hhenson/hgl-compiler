//! Which keys of the dictionaries around the members of a host select, so that
//! a key that changes wakes those who want it and no other.
//!
//! A *want* says: this node of this member hears of this key. It is the same for
//! a key that is there and for one that is not yet. A resolver asks for its key
//! while it runs, in the cycle in which it reads the dictionary, so nothing can
//! happen in between. Nothing is registered when a member starts, and what a
//! member asked for goes when it ends.
//!
//! A host inside a member hears by key too: it asks its own host for each key
//! that its members want, with the same call ([`Wants::settle`]).
//!
//! Each dictionary may have keys of another type. Whoever asks for a key or looks
//! for one knows that type, and the lists do not need it.
//!
//! No list is walked but those of one key or of one member, and what is freed is
//! used again.

use std::any::Any;
use std::hash::Hash;

use crate::memory::Stored;
use crate::numbers::ByNumber;
use crate::piece::Cx;
use crate::stored::registered;

/// What a member can ask for: a key of a dictionary, or a member of a mesh.
pub(crate) trait Wantable: Stored + Eq + Hash + Default + Clone {}
impl<K: Stored + Eq + Hash + Default + Clone> Wantable for K {}

/// The end of a list.
const NONE: u32 = u32::MAX;

/// What one who asked keeps of it: the place of its want, or nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Want(u32);

registered! {
    [] Want { Self(at) }
}

impl Want {
    /// It wants no key.
    pub(crate) const NONE: Self = Want(NONE);
}

/// One want, or a free place in the list of them.
struct Entry {
    /// The next want of the same key, and the one before. In a free place, the
    /// next free one.
    next: u32,
    before: u32,
    /// Who hears: a node of a member, by the member's slot and the node's `seq`.
    member: u32,
    node: u32,
    /// The next want of the same member.
    of_member: u32,
    /// The key, as its place in [`Wants::heads`].
    head: u32,
}

const _: () = assert!(size_of::<Entry>() == 24, "a million members have wants");

/// A key that is wanted, or was until this turn.
struct Head {
    /// Its dictionary, by the number of that among those that the host's members
    /// read by key, and its place in [`KeysOf::keys`] there.
    dict: u32,
    place: u32,
    /// The first want of it.
    first: u32,
    /// What the host itself asked for, in its own graph.
    up: Want,
    /// Whether it is in [`Wants::changed`].
    changed: bool,
}

/// The keys that are wanted of one dictionary, which are of `K`.
#[derive(Default)]
struct KeysOf<K> {
    /// Each one, with its place in [`Wants::heads`]. No order of it is seen:
    /// whoever walks it only makes nodes due.
    heads: ByNumber<K, u32>,
    /// The same keys, each at the place that its head names.
    keys: Vec<K>,
    /// The places that no head names.
    free: Vec<u32>,
}

impl<K: Wantable> KeysOf<K> {
    /// Gives a key a place, for a head that begins.
    fn place(&mut self, key: K) -> u32 {
        if let Some(place) = self.free.pop() {
            self.keys[place as usize] = key;
            return place;
        }
        self.keys.push(key);
        u32::try_from(self.keys.len() - 1).expect("fewer than 2^32 keys are wanted")
    }
}

/// The same, for who does not know the type of the keys.
trait Keys: Any + Send + Sync {
    fn count(&self) -> usize;
    /// Asks the host's own host for the key at a place.
    fn ask(&self, place: u32, up: &mut Want, dict: u32, cx: &mut Cx<'_>);
    /// Nobody wants that key any more.
    fn forget(&mut self, place: u32);
    /// Forgets all, and keeps the space.
    fn clear(&mut self);
}

impl<K: Wantable> Keys for KeysOf<K> {
    fn count(&self) -> usize {
        self.heads.len()
    }

    fn ask(&self, place: u32, up: &mut Want, dict: u32, cx: &mut Cx<'_>) {
        cx.want(up, dict, &self.keys[place as usize]);
    }

    fn forget(&mut self, place: u32) {
        let key = std::mem::take(&mut self.keys[place as usize]);
        self.heads.remove(&key);
        self.free.push(place);
    }

    fn clear(&mut self) {
        self.heads.clear();
        self.keys.clear();
        self.free.clear();
    }
}

/// Why its keys are of the type that is asked for.
const ONE_TYPE: &str = "a dictionary has keys of one type";

/// The wants for one dictionary.
#[derive(Default)]
struct OfDict {
    /// Its [`KeysOf`], once a key was wanted.
    keys: Option<Box<dyn Keys>>,
    /// Whether the dictionary was there at the host's last turn: it may be an
    /// entry itself.
    there: bool,
}

impl OfDict {
    fn keys<K: Wantable>(&self) -> Option<&KeysOf<K>> {
        let keys: &dyn Any = &**self.keys.as_ref()?;
        Some(keys.downcast_ref().expect(ONE_TYPE))
    }

    fn keys_mut<K: Wantable>(&mut self) -> &mut KeysOf<K> {
        let keys = self
            .keys
            .get_or_insert_with(|| Box::new(KeysOf::<K>::default()));
        let keys: &mut dyn Any = &mut **keys;
        keys.downcast_mut().expect(ONE_TYPE)
    }
}

/// The wants of the members of one host.
pub(crate) struct Wants {
    dicts: Vec<OfDict>,
    heads: Vec<Head>,
    free_heads: Vec<u32>,
    entries: Vec<Entry>,
    /// The first free entry.
    free: u32,
    /// The first want of each member.
    members: Vec<u32>,
    /// The keys that got their first want or lost their last one since
    /// [`settle`](Self::settle).
    changed: Vec<u32>,
}

registered! {
    [] Wants { Self { dicts, heads, free_heads, entries, free, members, changed } }
}

impl Wants {
    /// No want. It allocates nothing.
    pub(crate) fn new() -> Self {
        Wants {
            dicts: Vec::new(),
            heads: Vec::new(),
            free_heads: Vec::new(),
            entries: Vec::new(),
            free: NONE,
            members: Vec::new(),
            changed: Vec::new(),
        }
    }

    /// CTRL-2. After settlement, leave room for a change to every head
    /// across all dictionaries. One member can want several keys.
    pub(crate) fn reserve_for_flip(&mut self) {
        debug_assert!(self.changed.is_empty());
        self.changed.reserve(self.heads.len());
    }

    /// CTRL-2. After successful branch teardown the members and their
    /// enclosing subscriptions have left. Reuse the indexes without
    /// building free lists for a map that will start from scratch.
    pub(crate) fn reset(&mut self) {
        debug_assert!(self.members.iter().all(|&first| first == NONE));
        for dict in &mut self.dicts {
            if let Some(keys) = &mut dict.keys {
                keys.clear();
            }
            dict.there = false;
        }
        self.heads.clear();
        self.free_heads.clear();
        self.entries.clear();
        self.free = NONE;
        self.members.clear();
        self.changed.clear();
    }

    /// Makes the key of a dictionary what `who` hears of, a member and its node, in
    /// place of what it asked for before.
    pub(crate) fn set<K: Wantable>(
        &mut self,
        who: (u32, u32),
        want: &mut Want,
        dict: u32,
        key: &K,
    ) {
        if want.0 != NONE {
            let head = &self.heads[self.entries[want.0 as usize].head as usize];
            if head.dict == dict
                && let Some(keys) = self.dicts[dict as usize].keys::<K>()
                && keys.keys[head.place as usize] == *key
            {
                return;
            }
            self.remove(want.0);
        }
        *want = self.add(who, dict, key);
    }

    /// The node that asked hears of nothing.
    pub(crate) fn unset(&mut self, want: &mut Want) {
        if want.0 != NONE {
            self.remove(want.0);
            *want = Want::NONE;
        }
    }

    /// The place of a key that is now wanted.
    fn head<K: Wantable>(&mut self, dict: u32, key: &K) -> u32 {
        let keys = self.dicts[dict as usize].keys_mut::<K>();
        if let Some(at) = keys.heads.get(key) {
            return *at;
        }
        let head = Head {
            dict,
            place: keys.place(key.clone()),
            first: NONE,
            up: Want::NONE,
            changed: false,
        };
        let at = if let Some(at) = self.free_heads.pop() {
            self.heads[at as usize] = head;
            at
        } else {
            self.heads.push(head);
            u32::try_from(self.heads.len() - 1).expect("fewer than 2^32 keys are wanted")
        };
        keys.heads.insert(key.clone(), at);
        at
    }

    fn add<K: Wantable>(&mut self, (member, node): (u32, u32), dict: u32, key: &K) -> Want {
        let head = self.head(dict, key);
        if self.members.len() <= member as usize {
            self.members.resize(member as usize + 1, NONE);
        }
        let next = self.heads[head as usize].first;
        let entry = Entry {
            next,
            before: NONE,
            member,
            node,
            of_member: self.members[member as usize],
            head,
        };
        let at = if self.free == NONE {
            self.entries.push(entry);
            let at = u32::try_from(self.entries.len() - 1).ok();
            at.filter(|at| *at != NONE).expect("fewer than 2^32 wants")
        } else {
            let at = self.free;
            self.free = std::mem::replace(&mut self.entries[at as usize], entry).next;
            at
        };
        if next == NONE {
            self.note(head);
        } else {
            self.entries[next as usize].before = at;
        }
        self.heads[head as usize].first = at;
        self.members[member as usize] = at;
        #[cfg(test)]
        crate::trial::wants(1);
        Want(at)
    }

    /// Notes that a key got its first want, or lost its last one.
    fn note(&mut self, head: u32) {
        if !std::mem::replace(&mut self.heads[head as usize].changed, true) {
            self.changed.push(head);
        }
    }

    /// Takes a want out of the list of its member, then out of that of its key.
    fn remove(&mut self, at: u32) {
        let Entry {
            member, of_member, ..
        } = self.entries[at as usize];
        // A member has few of them: one for each selection in its graph.
        let first = &mut self.members[member as usize];
        if *first == at {
            *first = of_member;
        } else {
            let mut before = *first as usize;
            while self.entries[before].of_member != at {
                before = self.entries[before].of_member as usize;
            }
            self.entries[before].of_member = of_member;
        }
        self.unlink(at);
    }

    /// Takes a want out of the list of its key, and frees its place.
    fn unlink(&mut self, at: u32) {
        let Entry {
            next, before, head, ..
        } = self.entries[at as usize];
        if next != NONE {
            self.entries[next as usize].before = before;
        }
        if before == NONE {
            self.heads[head as usize].first = next;
            if next == NONE {
                self.note(head);
            }
        } else {
            self.entries[before as usize].next = next;
        }
        self.entries[at as usize].next = self.free;
        self.free = at;
        #[cfg(test)]
        crate::trial::wants(-1);
    }

    /// A member ends, and wants nothing more.
    pub(crate) fn leave(&mut self, member: u32) {
        let Some(first) = self.members.get_mut(member as usize) else {
            return;
        };
        let mut at = std::mem::replace(first, NONE);
        while at != NONE {
            let next = self.entries[at as usize].of_member;
            self.unlink(at);
            at = next;
        }
    }

    /// How many keys of a dictionary are wanted.
    pub(crate) fn keys(&self, dict: usize) -> usize {
        let keys = self.dicts[dict].keys.as_ref();
        keys.map_or(0, |keys| keys.count())
    }

    /// Calls `each` with each of these keys, in no promised order.
    pub(crate) fn each_key<K: Wantable>(&self, dict: usize, each: impl FnMut(&K)) {
        if let Some(keys) = self.dicts[dict].keys::<K>() {
            keys.heads.keys().for_each(each);
        }
    }

    /// Who wants a key: each member and its node.
    pub(crate) fn of<K: Wantable>(&self, dict: usize, key: &K) -> impl Iterator<Item = (u32, u32)> {
        let keys = self.dicts[dict].keys::<K>();
        let head = keys.and_then(|keys| keys.heads.get(key));
        let mut at = head.map_or(NONE, |head| self.heads[*head as usize].first);
        std::iter::from_fn(move || {
            let entry = self.entries.get(at as usize)?;
            at = entry.next;
            Some((entry.member, entry.node))
        })
    }

    /// Notes whether a dictionary is there now, and gives whether that is as
    /// before. A host says so of each before a member can ask for a key.
    pub(crate) fn there(&mut self, dict: usize, there: bool) -> bool {
        if self.dicts.len() <= dict {
            self.dicts.resize_with(dict + 1, OfDict::default);
        }
        std::mem::replace(&mut self.dicts[dict].there, there) == there
    }

    /// At the end of a turn: forgets the keys that nobody wants any more. `up`
    /// says of a dictionary which one it is to the host's own host, if that wakes
    /// the host by key. Then the host asks for the new keys there, and takes the
    /// others back.
    pub(crate) fn settle(&mut self, up: impl Fn(u32) -> Option<u32>, cx: &mut Cx<'_>) {
        while let Some(at) = self.changed.pop() {
            let head = &mut self.heads[at as usize];
            head.changed = false;
            let wanted = head.first != NONE;
            let keys = self.dicts[head.dict as usize].keys.as_mut();
            let keys = keys.expect("a dictionary with a head has keys");
            if let Some(dict) = up(head.dict) {
                if wanted {
                    keys.ask(head.place, &mut head.up, dict, cx);
                } else {
                    cx.want_none(&mut head.up);
                }
            }
            if !wanted {
                keys.forget(head.place);
                self.free_heads.push(at);
            }
        }
    }
}

/// What the wants of a host that ends were counted for.
#[cfg(test)]
impl Drop for Wants {
    fn drop(&mut self) {
        for member in 0..self.members.len() as u32 {
            self.leave(member);
        }
    }
}
