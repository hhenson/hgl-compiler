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
//! No list is walked but those of one key or of one member, and what is freed is
//! used again.

use crate::numbers::ByNumber;
use crate::piece::Cx;
use crate::stored::registered;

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

/// A key of a dictionary, by the number of that dictionary among those that the
/// host's members read by key.
pub(crate) type Wanted = (u32, i64);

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
    key: i64,
    dict: u32,
    /// The first want of it.
    first: u32,
    /// What the host itself asked for, in its own graph.
    up: Want,
    /// Whether it is in [`Wants::changed`].
    changed: bool,
}

/// The wants for one dictionary.
#[derive(Default)]
struct OfDict {
    /// Each key that is wanted, with its place in [`Wants::heads`]. No order of
    /// it is seen: whoever walks it only makes nodes due.
    heads: ByNumber<i64, u32>,
    /// Whether the dictionary was there at the host's last turn: it may be an
    /// entry itself.
    there: bool,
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
            dict.heads.clear();
            dict.there = false;
        }
        self.heads.clear();
        self.free_heads.clear();
        self.entries.clear();
        self.free = NONE;
        self.members.clear();
        self.changed.clear();
    }

    /// Makes `wanted` what a node of a member hears of, in place of what it
    /// asked for before.
    pub(crate) fn set(&mut self, member: u32, node: u32, want: &mut Want, wanted: Option<Wanted>) {
        if want.0 != NONE {
            let head = &self.heads[self.entries[want.0 as usize].head as usize];
            if wanted == Some((head.dict, head.key)) {
                return;
            }
            self.remove(want.0);
        }
        *want = wanted.map_or(Want::NONE, |wanted| self.add(member, node, wanted));
    }

    /// The place of a key that is now wanted.
    fn head(&mut self, (dict, key): Wanted) -> u32 {
        let heads = &mut self.dicts[dict as usize].heads;
        *heads.entry(key).or_insert_with(|| {
            let head = Head {
                key,
                dict,
                first: NONE,
                up: Want::NONE,
                changed: false,
            };
            if let Some(at) = self.free_heads.pop() {
                self.heads[at as usize] = head;
                return at;
            }
            self.heads.push(head);
            u32::try_from(self.heads.len() - 1).expect("fewer than 2^32 keys are wanted")
        })
    }

    fn add(&mut self, member: u32, node: u32, wanted: Wanted) -> Want {
        let head = self.head(wanted);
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
        self.dicts[dict].heads.len()
    }

    /// Calls `each` with each of these keys, in no promised order.
    pub(crate) fn each_key(&self, dict: usize, each: impl FnMut(i64)) {
        self.dicts[dict].heads.keys().copied().for_each(each);
    }

    /// Who wants a key: each member and its node.
    pub(crate) fn of(&self, dict: usize, key: i64) -> impl Iterator<Item = (u32, u32)> {
        let head = self.dicts[dict].heads.get(&key);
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
            if let Some(dict) = up(head.dict) {
                cx.want(&mut head.up, wanted.then_some((dict, head.key)));
            }
            if !wanted {
                self.dicts[head.dict as usize].heads.remove(&head.key);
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
