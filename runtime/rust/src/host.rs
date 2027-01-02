//! `map`: a node that holds a graph for each key.
//!
//! The host is a node of the graph around, of a kind of its own: it is no
//! [`Piece`](crate::Piece), since that cannot reach the frame that its reader
//! lies in. It keeps one *member* for each key: a frame of the plan that all of
//! them share. Its result is a dictionary whose entries are the results in
//! these frames.
//!
//! When the host is due it has a turn, in four steps:
//!
//! 1. [`Template::gather`] asks the dictionaries what changed: who has which
//!    key, and which members read something new.
//! 2. [`Template::replace`] stops the members whose key left, then starts one
//!    for each key that came (MAP-7).
//! 3. [`Template::walk_next`] walks one member that is due, until none is.
//! 4. [`Template::finish`] gives the result its tick.
//!
//! A node in a member may have to wait for a member of a graph around (#3022).
//! Then the whole walk is left in the middle, and the host is entered again at
//! the same time. So 1 and 2 run once per turn and 4 when no member is due,
//! and what a later step needs of an earlier one is kept in [`State`].

pub mod mesh;

use std::sync::Arc;

use crate::branch::{Nested, Saved};
use crate::due::Due;
use crate::failure::{Failure, Phase, Step, caught};
use crate::flow::{Flow, Job};
use crate::graph::{self, Walked};
use crate::hints::{Hint, Hints};
use crate::keep::After;
use crate::memory::{
    Called, FrameMut, Layout, Link, Lower, Node, Off, Out, Slab, Stamped, Stored, Wakes,
};
use crate::mesh::Blocks;
use crate::numbers::ByNumber;
use crate::outer::{
    ABSENT, GONE, LEFT, MOST_SPLITS, Parent, Source, Split, Splits, Tell, Up, is_slot,
};
use crate::piece::{Cx, NodeDesc};
use crate::plan::Plan;
use crate::publications::{Publications, Report};
use crate::sched::{InstanceId, RunState, Shared};
use crate::stored::registered;
use crate::table::Table;
use crate::table::endpoint::{Dict, Key};
use crate::table::slots::{Look, Seen, Slots};
use crate::views::{NEVER, News, Time};
use crate::wakes::Found as Wake;
use crate::wants::{Wantable, Wants};

/// Which keys have a member, where a `map` splits several dictionaries (MAP-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// Those that every one has: `.inner`.
    Inner,
    /// Those that any has: `.outer`.
    Outer,
    /// Those of the first: `.left`. One of explicit keys is given as the first too, and
    /// the members then read only the others.
    Left,
}

/// A slot of a host: what it knows of one key, beside what the table of the
/// result does.
#[derive(Clone, Copy, Default)]
struct Member {
    /// One bit per split for current validity, then the same bits for
    /// cycle entry (CTRL-13). The next bits mark a live member and a
    /// slot in [`State::look`]. The top ones count dictionaries with the key.
    flags: u16,
}

impl Member {
    const CURRENT: u16 = (1 << MOST_SPLITS) - 1;
    const LIVE: u16 = 1 << (2 * MOST_SPLITS);
    const LOOKED_AT: u16 = Self::LIVE << 1;
    const ONE_SOURCE: u16 = Self::LOOKED_AT << 1;
    const SOURCES: u16 = !(Self::ONE_SOURCE - 1);

    /// How many dictionaries have this key, even without a value.
    fn sources(&self) -> u8 {
        (self.flags / Self::ONE_SOURCE) as u8
    }

    /// A live member of a `mesh` need not be a key of the result.
    fn live(&self) -> bool {
        self.flags & Self::LIVE != 0
    }

    fn current(&self) -> u8 {
        (self.flags & Self::CURRENT) as u8
    }

    /// Save current validity for the next cycle without changing it.
    fn remember(&mut self) {
        let before = Self::CURRENT << MOST_SPLITS;
        self.flags = (self.flags & !before) | ((self.flags & Self::CURRENT) << MOST_SPLITS);
    }

    /// The two sets of split bits for Up, without lifecycle flags.
    fn validity(&self) -> u8 {
        (self.flags & (Self::LIVE - 1)) as u8
    }
}

/// A warmed member slot and any storage for the member's own hosts.
/// Only keys held at a successful branch exit need matching on return.
struct MemberHosts<K> {
    held: Option<K>,
    saved: Option<Saved>,
}

// By hand: `derive` would ask that `K` has it.
impl<K> Default for MemberHosts<K> {
    fn default() -> Self {
        MemberHosts {
            held: None,
            saved: None,
        }
    }
}

/// CTRL-2. What only a host inside a branch keeps for its members. Every other
/// host has no such value and pays one word for it (G2).
struct InBranch<K> {
    /// Slot buffers outlive the members.
    hosts: Vec<MemberHosts<K>>,
    /// One row per member in a fixed branch, indexed by port.
    unseen: Vec<Option<Source>>,
}

// By hand, as for `MemberHosts`.
impl<K> Default for InBranch<K> {
    fn default() -> Self {
        InBranch {
            hosts: Vec::new(),
            unseen: Vec::new(),
        }
    }
}

/// The rows of [`InBranch::unseen`]: none for a host outside a branch. It
/// borrows that field of the state alone.
fn unseen<K>(warm: &Option<Box<InBranch<K>>>) -> &[Option<Source>] {
    warm.as_ref().map_or(&[][..], |warm| warm.unseen.as_slice())
}

/// What a host keeps out of line, as few have a use for it.
#[derive(Default)]
struct Apart {
    /// Scratch shared by the members on repeated walks only.
    publications: Publications,
    /// One bit per split whose entry arrived or was replaced in this cycle, only for hosts whose
    /// members have a reference reader (MAP-8, TIME-10).
    arrivals: ByNumber<u32, u8>,
    /// To find the members through which a mesh wakes a selection (MESH-5). It lives and
    /// dies with the slab of the host.
    blocks: Blocks,
}

impl Apart {
    fn arrived(&self, slot: u32) -> u8 {
        self.arrivals.get(&slot).copied().unwrap_or(0)
    }

    fn arrive(&mut self, slot: u32, split: usize) {
        *self.arrivals.entry(slot).or_insert(0) |= 1 << split;
    }

    fn leave(&mut self, slot: u32, split: usize) {
        if let Some(arrived) = self.arrivals.get_mut(&slot) {
            *arrived &= !(1 << split);
        }
    }

    fn clear_arrived(&mut self, slot: u32) {
        self.arrivals.remove(&slot);
    }
}

/// What a host keeps from one entry to the next, also inside one turn. Its
/// lists are used again, so a turn allocates nothing once they have grown.
///
/// Beside the slots of the result's [`Table`] it has the same slots here: a key
/// takes one when any dictionary has it, and has it until none does and no
/// member is left. The slab has the same ones too.
pub(crate) struct State<K> {
    /// The time of the last turn whose steps 1 and 2 have run.
    turn: Time,
    /// Which walk gathered the marks of that turn.
    gathered: u64,
    /// A walk left in step 3 resumes there. After step 4 even a walk at
    /// the same time gathers new inputs (TIME-2).
    walking: bool,
    /// Whether the result may have changed since step 4 ran.
    changed: bool,
    /// Whether this host has seen a value or key in a qualifying split.
    /// Before that the result is not valid.
    begun: bool,
    /// Which dictionaries were there at the last turn.
    there: [bool; MOST_SPLITS],
    /// The dictionaries and whole inputs already seen by this host.
    splits: [Seen; MOST_SPLITS],
    by_key: Vec<Seen>,
    /// What most hosts never need. They pay one word for it (G2).
    apart: Option<Box<Apart>>,
    members: Vec<Member>,
    /// Only for hosts inside a branch.
    in_branch: Option<Box<InBranch<K>>>,
    /// For each member, the slot of its key in each dictionary, or [`ABSENT`],
    /// [`GONE`] or [`LEFT`].
    slots: Vec<u32>,
    /// Members to walk and slots with a split to remember at the next turn.
    due: Due,
    /// The slots for which step 2 has to look whether a member stops or starts.
    look: Vec<u32>,
    /// The slots whose member stopped. Its values are dropped at the next turn.
    ended: Vec<u32>,
    /// The wakes of the members, each as `(slot, generation)` and a node.
    hints: Hints,
    /// The first of these, as the host's own wake.
    wakes: Wakes,
    /// Which keys of the dictionaries around the members select.
    wants: Wants,
    /// The failure to report for the turn. It leaves the host at the end (MAP-12).
    failed: Option<Box<Failure>>,
    /// The first failure of a `stop` after a member that did not start. The end
    /// of the host reports it, as [`Failures::stop`](crate::Failures::stop).
    unstopped: Option<Box<Failure>>,
}

registered! {
    [K: Key] State<K> {
        Self {
            turn, gathered, walking, changed, begun, there, splits, by_key,
            apart, members, in_branch, slots, due, look, ended, hints, wakes, wants, failed, unstopped,
        }
    }
}

impl<K: Key> State<K> {
    /// The state of a host with no member. It allocates nothing.
    fn new() -> Self {
        State {
            turn: NEVER,
            gathered: 0,
            walking: false,
            changed: false,
            begun: false,
            there: [false; MOST_SPLITS],
            splits: [Seen::default(); MOST_SPLITS],
            by_key: Vec::new(),
            apart: None,
            members: Vec::new(),
            in_branch: None,
            slots: Vec::new(),
            due: Due::new(),
            look: Vec::new(),
            ended: Vec::new(),
            hints: Hints::new(),
            wakes: Wakes::new(),
            wants: Wants::new(),
            failed: None,
            unstopped: None,
        }
    }

    /// CTRL-13. Advance the splits of each changed member once per cycle.
    /// Even a stop before gather must see the preceding cycle's final bits.
    fn advance_splits(&mut self, splits: usize) {
        #[cfg(test)]
        let mut last = None;
        while let Some(slot) = self.due.take_changed() {
            #[cfg(test)]
            assert!(
                last.replace(slot).is_none_or(|prior| prior < slot),
                "slot queued twice"
            );
            let member = &mut self.members[slot as usize];
            member.remember();
            if let Some(apart) = &mut self.apart {
                apart.clear_arrived(slot);
            }
            // At most MOST_SPLITS positions. A lost key may have come back.
            let first = slot as usize * splits;
            for at in &mut self.slots[first..first + splits] {
                if !is_slot(*at) {
                    *at = ABSENT;
                }
            }
        }
    }

    /// ERR-8, CRUN-6. A lifecycle failure outranks a run fault. A panic leaves at once.
    /// `failure` came out of a member before whose call `before` stops had failed.
    fn fail(
        &mut self,
        failure: Box<Failure>,
        state: &RunState,
        before: usize,
    ) -> Result<(), Box<Failure>> {
        if failure.code == Failure::PANIC {
            if failure.phase == Phase::Stop {
                state.stop_leads(before);
            }
            return Err(failure);
        }
        let prior = self.failed.as_ref().map(|first| first.phase);
        if prior.is_none() || (prior == Some(Phase::Run) && failure.phase != Phase::Run) {
            self.failed = Some(failure);
        }
        Ok(())
    }

    /// Save nested capacity only when the member's values can be dropped.
    fn clear_member(&mut self, slab: &mut Slab, slot: u32) {
        if let Some(warm) = &mut self.in_branch
            && let Some(hosts) = warm.hosts.get_mut(slot as usize)
            && let Some(saved) = &mut hosts.saved
        {
            saved.exchange(slab, slot);
        }
        slab.clear(slot);
    }
}

/// The number of a member in the queue of its host.
fn number(slot: u32, generation: u32) -> InstanceId {
    InstanceId(u64::from(generation) << 32 | u64::from(slot))
}

/// The slot in such a number.
fn slot_of(member: InstanceId) -> u32 {
    // The lower half.
    member.0 as u32
}

/// Compares a hint for `at` with the wake of the node that it names. A member
/// that stopped has no wake, and nor has one that the slot had before.
fn find<K: Key>(
    plan: &Plan,
    (keys, slab): (&Table<K>, &mut Slab),
    members: &[Member],
    at: Time,
    hint: Hint,
) -> Wake {
    let slot = slot_of(hint.instance);
    let mut found = Wake::Nothing;
    if members[slot as usize].live() && number(slot, keys.generation(slot)) == hint.instance {
        let job = Job::Find(slab.one(slot).0, at, &mut found);
        plan.records.call(hint.node, job);
    }
    found
}

/// Finds a dictionary that a host splits, from what the host sees.
pub(crate) type Find<K> =
    Box<dyn for<'c> Fn(&Lower<'c>, Time) -> Option<&'c dyn Split<K>> + Send + Sync>;

/// Makes the [`Find`] of a link.
pub(crate) fn find_split<K: Key, V: Stored>(link: Link<Dict<K, V>>) -> Find<K> {
    Box::new(move |lower, now| Some(lower.input(link, now).place()?))
}

/// Finds in a dictionary around who wants a key of it that changed. The members
/// may read several by key, each with keys of its own type.
pub(crate) trait Wanted: Send + Sync {
    /// Calls `wake` with each member and its node that wants a key with news.
    /// `nth` is the number of the dictionary among those that are read by key.
    fn gather(
        &self,
        host: &Lower<'_>,
        now: Time,
        seen: &mut Seen,
        wants: &mut Wants,
        nth: usize,
        wake: &mut dyn FnMut(u32, u32),
    );
}

impl<K: Key, V: Stored> Wanted for Link<Dict<K, V>> {
    fn gather(
        &self,
        host: &Lower<'_>,
        now: Time,
        seen: &mut Seen,
        wants: &mut Wants,
        nth: usize,
        wake: &mut dyn FnMut(u32, u32),
    ) {
        let dict = host.input(*self, now).place();
        let keys = dict.map(|dict| dict.inside().slots());
        gather_keys::<K, _>(keys, now, seen, wants, nth, wake);
    }
}

/// The same, once the keys are found, if they are there. It goes through those
/// that changed or those that are wanted, whichever are fewer.
pub(crate) fn gather_keys<K: Wantable, S: Slots<K> + ?Sized>(
    keys: Option<&S>,
    now: Time,
    seen: &mut Seen,
    wants: &mut Wants,
    nth: usize,
    wake: &mut dyn FnMut(u32, u32),
) {
    let same = wants.there(nth, keys.is_some());
    let (replaced, touched) = keys.map_or((false, &[][..]), |keys| seen.gather(keys, now));
    let wants = &*wants;
    let mut wake = |key: &K| wants.of(nth, key).for_each(|(slot, node)| wake(slot, node));
    match keys {
        // The old entries expire on replacement too (END-10).
        _ if !same || replaced => wants.each_key(nth, wake),
        None => {}
        Some(keys) if touched.len() <= wants.keys(nth) => {
            let news = touched.iter().filter(|at| keys.is_news(**at, now));
            news.for_each(|at| wake(keys.look(*at).key));
        }
        Some(keys) => wants.each_key(nth, |key| {
            // Also a key that has left has a slot, until the next cycle.
            if keys.indexed(key).is_some_and(|at| keys.is_news(at, now)) {
                wake(key);
            }
        }),
    }
}

/// A dictionary around that the members read by key.
pub(crate) struct ByKey {
    pub(crate) dict: Box<dyn Wanted>,
    /// Its number among those of the host around this one, where that wakes this
    /// host by key too. Otherwise each tick of the dictionary does.
    pub(crate) up: Option<u32>,
}

/// What a host is, but for the type of its result. It does not change, and all
/// instances of the graph around share it.
pub(crate) struct Template<K> {
    pub(crate) desc: &'static NodeDesc,
    pub(crate) join: Join,
    /// Whether the keys are the positions of a list (MAP-6).
    pub(crate) positional: bool,
    /// The graph of a member. Its ports are first the splits, then what the
    /// members read as a whole.
    pub(crate) plan: Arc<Plan>,
    /// Hosts in each member whose storage survives a branch flip.
    pub(crate) nested: Box<[Nested]>,
    /// How to find each split dictionary.
    pub(crate) splits: Box<[Find<K>]>,
    /// What is new at each port that is no split, as the host sees it.
    pub(crate) wholes: Box<[Tell]>,
    /// The dictionaries that they read by key.
    pub(crate) by_key: Box<[ByKey]>,
    /// What is new at each port, as a member sees it.
    pub(crate) ports: Box<[Tell]>,
    /// Identity of each port in a branch. Empty elsewhere.
    pub(crate) sources: Box<[Source]>,
    /// What is new at a member's result.
    pub(crate) result: Tell,
    /// The offsets of that result's leaves, if it has parts (TYPE-5).
    pub(crate) leaves: Box<[u32]>,
    /// Where a member's key lies, if a node reads it.
    pub(crate) key: Option<Off<Node<K, ()>>>,
}

/// What the steps of a turn work on.
struct Turn<'t, K> {
    /// The walk of the enclosing instance at this time.
    walk: u64,
    now: Time,
    host: Lower<'t>,
    /// The split dictionaries, as the host sees them and as the members do. One
    /// that was an entry itself and has left is `None`.
    found: [Option<&'t dyn Split<K>>; MOST_SPLITS],
    splits: Splits<'t>,
    /// The keys of the result, and the slots of the host.
    keys: &'t mut Table<K>,
    slab: &'t mut Slab,
    own: &'t mut State<K>,
    /// What all bodies of the run reach, for the members.
    shared: &'t Shared,
}

impl<'t, K: Key> Turn<'t, K> {
    /// The keys of a split dictionary, where that is there.
    fn from(&self, split: usize) -> Option<&'t dyn Slots<K>> {
        Some(self.found[split]?.keys())
    }

    /// CTRL-2, END-4. A member started on an earlier walk can already
    /// lose an input. On failure before gather, the entry marks still
    /// belong to that earlier walk (ERR-8).
    fn started(&self, slot: u32) -> Time {
        let start = self.slab.read(slot).started();
        if start == self.now
            && self.walk != 0
            && (self.own.gathered != self.walk || !self.keys.entered(slot))
        {
            -start
        } else {
            start
        }
    }
}

/// Makes the readers of a port due that hear such news, or a split designation change
/// when `named`. Gives whether there is one.
fn wake(plan: &Plan, frame: &mut FrameMut<'_>, port: usize, news: News, named: bool) -> bool {
    let mut woke = false;
    plan.ports[port].wake(news, named, |readers| {
        woke = true;
        for &reader in readers {
            plan.levels.add(frame.due(), reader);
        }
    });
    woke
}

impl<K: Key> Template<K> {
    /// Makes the readers of a port due in a live member, and the member.
    fn wake_member(
        &self,
        slab: &mut Slab,
        due: &mut Due,
        slot: u32,
        port: usize,
        news: News,
        named: bool,
    ) {
        if wake(&self.plan, &mut slab.one(slot).0, port, news, named) {
            due.add(slot);
        }
    }

    /// Whether a key that so many dictionaries have gets a member. `first` says whether
    /// the first of them does.
    fn wants(&self, sources: u8, first: bool) -> bool {
        match self.join {
            Join::Inner => usize::from(sources) == self.splits.len(),
            Join::Outer => sources > 0,
            Join::Left => first,
        }
    }

    /// The same for the key of a slot.
    fn wanted(&self, own: &State<K>, slot: u32) -> bool {
        let first = own.slots.get(slot as usize * self.splits.len());
        let sources = own.members[slot as usize].sources();
        self.wants(sources, first.is_some_and(|at| is_slot(*at)))
    }

    /// What a path says of the member of `key`.
    fn step(&self, key: &K) -> Step {
        Step {
            node: self.desc,
            key: key.text().into(),
        }
    }

    /// Adds to a failure in a member that it was this host's, and the key.
    fn of_member(&self, mut failure: Failure, key: &K) -> Box<Failure> {
        failure.path.steps.insert(0, self.step(key));
        Box::new(failure)
    }

    /// A new turn begins a new evaluation, even at the same time.
    fn begin(&self, turn: &mut Turn<'_, K>) {
        let Turn { now, own, .. } = turn;
        if own.turn != *now {
            while let Some(slot) = own.ended.pop() {
                // Unless the slot has a member again, or its values are gone.
                if !own.members[slot as usize].live() && turn.slab.holds(slot) {
                    own.clear_member(turn.slab, slot);
                }
            }
            own.advance_splits(self.splits.len());
        }
        turn.keys.begin(*now);
        own.by_key.resize(self.by_key.len(), Seen::default());
    }

    /// CTRL-2, MAP-5/7. Give returning members slots in their old order
    /// before unmatched keys can take them. Closing gaps only moves a key
    /// down, so its frame and subscription list fit in the warmed storage.
    /// Gather still determines membership and all input news from scratch.
    fn match_members(&self, turn: &mut Turn<'_, K>) {
        let Some(warm) = &mut turn.own.in_branch else {
            return;
        };
        let hosts = &mut warm.hosts;
        let found = &turn.found;
        for old in 0..hosts.len() {
            let Some(key) = hosts[old].held.take() else {
                continue;
            };
            let sources = (0..self.splits.len())
                .filter_map(|split| found[split]?.keys().member(&key))
                .count();
            let first = found[0].is_some_and(|dict| dict.keys().member(&key).is_some());
            if self.wants(sources as u8, first) {
                let slot = turn.keys.reserve(key) as usize;
                debug_assert!(slot <= old);
                hosts.swap(old, slot);
            }
        }
        if let Some(last) = turn.keys.slots().checked_sub(1) {
            self.make_room(turn.own, last);
        }
    }

    /// Step 1. Finds who has which key, and makes due what reads something new
    /// or whose wake has come.
    fn gather(&self, turn: &mut Turn<'_, K>, parent: Option<Report<'_>>) {
        self.begin(turn);
        if parent.is_some() {
            let apart = turn.own.apart.get_or_insert_with(Box::default);
            apart.publications.clear();
        }
        let warm = turn.own.in_branch.as_ref();
        if turn.own.turn == NEVER && warm.is_some_and(|warm| !warm.hosts.is_empty()) {
            self.match_members(turn);
        }
        for split in 0..self.splits.len() {
            self.gather_split(turn, split);
        }
        self.gather_wholes(turn, parent);
        self.gather_wants(turn);
        self.gather_wakes(turn);
        turn.own.turn = turn.now;
        turn.own.gathered = turn.walk;
    }

    /// What one split dictionary touched.
    fn gather_split(&self, turn: &mut Turn<'_, K>, split: usize) {
        // MAP-5. Without the first there is no set of keys to join to.
        let counts = self.join != Join::Left || split == 0;
        if counts
            && !turn.own.begun
            && turn.found[split].is_some_and(|dict| dict.has_value_or_keys())
        {
            turn.own.begun = true;
            turn.own.changed = true;
        }
        let from = turn.from(split);
        let was_there = std::mem::replace(&mut turn.own.there[split], from.is_some());
        let (replaced, touched) = from.map_or((false, &[][..]), |keys| {
            turn.own.splits[split].gather(keys, turn.now)
        });
        if was_there && (from.is_none() || replaced) {
            // Lose the old slots before taking the new ones. Step 2 sees
            // the net membership, so a key present in both stays (MAP-7).
            for slot in 0..turn.own.members.len() as u32 {
                let place = slot as usize * self.splits.len() + split;
                if is_slot(turn.own.slots[place]) {
                    self.lose_key(turn, split, slot);
                }
            }
        }
        if let Some(from) = from {
            if !was_there || replaced {
                for at in 0..from.count() {
                    let look = from.look(at);
                    // A slot that is free is news to nobody.
                    if look.held {
                        self.gather_key(turn, split, at, look);
                    }
                }
            } else {
                for &at in touched {
                    self.gather_key(turn, split, at, from.look(at));
                }
            }
        }
    }

    /// What a split dictionary did to the key in its slot `at`.
    fn gather_key(&self, turn: &mut Turn<'_, K>, split: usize, at: u32, look: Look<'_, K>) {
        let Look {
            key,
            held,
            valid,
            news,
        } = look;
        let Some(slot) = turn.keys.follow(key, held) else {
            // It came and left again.
            return;
        };
        self.make_room(turn.own, slot);
        let own = &mut *turn.own;
        let place = &mut own.slots[slot as usize * self.splits.len() + split];
        let had = is_slot(*place);
        if !held {
            if had {
                self.lose_key(turn, split, slot);
            }
            return;
        }
        *place = at;
        let member = &mut own.members[slot as usize];
        let bit = 1 << split;
        if valid != (member.flags & bit != 0) {
            member.flags ^= bit;
            if member.live() {
                own.due.mark_changed(slot);
            }
        }
        if !had {
            member.flags += Member::ONE_SOURCE;
            look_at(&mut own.look, member, slot);
            if member.live() {
                if !self.plan.ports[split].named().is_empty() {
                    own.apart
                        .get_or_insert_with(Box::default)
                        .arrive(slot, split);
                }
                own.due.mark_changed(slot);
            }
        }
        if member.live() {
            if valid
                && !self.sources.is_empty()
                && let Some(warm) = &mut own.in_branch
            {
                warm.unseen[slot as usize * self.sources.len() + split] = None;
            }
            if turn.walk != 0
                && let Some(apart) = &mut own.apart
            {
                apart.publications.split(slot, split, news);
                if !had {
                    apart.publications.split_name(slot, split);
                }
            }
            self.wake_member(turn.slab, &mut own.due, slot, split, news, !had);
        }
    }

    /// A split dictionary has the key of a slot no more.
    fn lose_key(&self, turn: &mut Turn<'_, K>, split: usize, slot: u32) {
        let own = &mut *turn.own;
        let place = slot as usize * self.splits.len() + split;
        let member = &mut own.members[slot as usize];
        // Where the entry had no value, none is lost (END-5). A `map` over the
        // entry still hears of it, and so does a reference to an entry of it, here
        // and in the graphs inside.
        let (mark, news) = if member.flags & 1 << split != 0 {
            (GONE, News::Value)
        } else {
            (LEFT, News::Keys)
        };
        own.slots[place] = mark;
        own.due.mark_changed(slot);
        member.flags &= !(1 << split);
        member.flags -= Member::ONE_SOURCE;
        if let Some(apart) = &mut own.apart {
            apart.leave(slot, split);
        }
        look_at(&mut own.look, member, slot);
        if member.live() {
            if turn.walk != 0
                && let Some(apart) = &mut own.apart
            {
                apart.publications.split(slot, split, news);
                apart.publications.split_name(slot, split);
            }
            self.wake_member(turn.slab, &mut own.due, slot, split, news, true);
        }
    }

    /// Has a place for the slot in each list of the host.
    fn make_room(&self, own: &mut State<K>, slot: u32) {
        let members = slot as usize + 1;
        if own.members.len() < members {
            let splits = self.splits.len();
            own.members.resize(members, Member::default());
            if !self.sources.is_empty() {
                let warm = own.in_branch.get_or_insert_with(Box::default);
                warm.unseen.resize(members * self.sources.len(), None);
            }
            own.slots.resize(members * splits, ABSENT);
            own.due.grow(members);
        }
    }

    /// What the members read as a whole.
    fn gather_wholes(&self, turn: &mut Turn<'_, K>, parent: Option<Report<'_>>) {
        for (nth, tell) in self.wholes.iter().enumerate() {
            let port = self.splits.len() + nth;
            let (news, valid, named) = tell(&turn.host, turn.now, parent);
            // TIME-3, END-4. A passive value can return and leave before
            // the next read. Remember it without waking the readers.
            if turn.walk != 0
                && news == News::Value
                && valid
                && !self.sources.is_empty()
                && let Some(warm) = &mut turn.own.in_branch
            {
                for row in warm.unseen.chunks_exact_mut(self.sources.len()) {
                    row[port] = None;
                }
            }
            if !self.plan.ports[port].hears(news, named) {
                continue;
            }
            for slot in 0..turn.own.members.len() as u32 {
                #[cfg(test)]
                crate::trial::count(|counts| counts.told += 1);
                if turn.own.members[slot as usize].live() {
                    self.wake_member(turn.slab, &mut turn.own.due, slot, port, news, named);
                }
            }
        }
    }

    /// The keys that the members select from the dictionaries around.
    fn gather_wants(&self, turn: &mut Turn<'_, K>) {
        let Turn {
            now,
            host,
            slab,
            own,
            ..
        } = turn;
        let State {
            wants,
            due,
            by_key: seen,
            ..
        } = &mut **own;
        for (nth, by_key) in self.by_key.iter().enumerate() {
            let mut wake = |slot, node| self.wake_wanting(slab, due, slot, node);
            let dict = &by_key.dict;
            dict.gather(host, *now, &mut seen[nth], wants, nth, &mut wake);
        }
    }

    /// Makes a node due that [wants](Wants::of) a key, and its member. It needs
    /// nothing of the other steps: the entry of the key may have changed between
    /// two members (#3022).
    fn wake_wanting(&self, slab: &mut Slab, due: &mut Due, slot: u32, node: u32) {
        self.plan.levels.add(slab.one(slot).0.due(), node);
        due.add(slot);
    }

    /// The wakes of the members that have come.
    fn gather_wakes(&self, turn: &mut Turn<'_, K>) {
        let Turn {
            now,
            keys,
            slab,
            own,
            ..
        } = turn;
        let State {
            hints,
            members,
            due,
            ..
        } = &mut **own;
        let plan = &*self.plan;
        while let Some(hint) =
            hints.take_due(*now, |at, hint| find(plan, (keys, slab), members, at, hint))
        {
            let slot = slot_of(hint.instance);
            plan.levels.add(slab.one(slot).0.due(), hint.node);
            due.add(slot);
        }
    }

    /// Step 2. Stops the members whose key left, then starts those whose key
    /// came. It runs once per turn, after step 1. Only a panic keeps the
    /// others from their stop or start.
    fn replace(&self, turn: &mut Turn<'_, K>) -> Result<(), Box<Failure>> {
        for nth in 0..turn.own.look.len() {
            let slot = turn.own.look[nth];
            let wanted = self.wanted(turn.own, slot);
            let member = &mut turn.own.members[slot as usize];
            member.flags &= !Member::LOOKED_AT;
            if member.live() && !wanted {
                turn.own.changed = true;
                // Only removals need to keep values until the next turn.
                turn.own.ended.push(slot);
                let failed_stops = turn.shared.state.failed_stops();
                let stopped = self.stop_member(turn, slot);
                turn.keys.leave(slot);
                stopped
                    .or_else(|failure| turn.own.fail(failure, &turn.shared.state, failed_stops))?;
            }
        }
        for nth in 0..turn.own.look.len() {
            let slot = turn.own.look[nth];
            let member = &turn.own.members[slot as usize];
            if !member.live() && self.wanted(turn.own, slot) {
                turn.own.changed = true;
                let failed_stops = turn.shared.state.failed_stops();
                match self.start_member(turn, slot) {
                    // From now on it is a key of the result (MAP-10).
                    Ok(slot) => turn.keys.join(slot),
                    Err(failure) => turn.own.fail(failure, &turn.shared.state, failed_stops)?,
                }
            } else if !member.live() && member.sources() == 0 {
                // Its member stopped, or it waited here for the other dictionary.
                turn.keys.release(slot);
            }
        }
        turn.own.look.clear();
        Ok(())
    }

    /// The slot for a new member of the key that has this slot: another one if
    /// this one has had its last generation, or if its member stopped in this
    /// cycle. The values of that one stay until the next cycle (END-10).
    fn usable(&self, turn: &mut Turn<'_, K>, old: u32) -> u32 {
        if !turn.keys.retired(old) && !turn.slab.holds(old) {
            return old;
        }
        let new = turn.keys.renew(old);
        let own = &mut *turn.own;
        self.make_room(own, new);
        // Current membership and validity follow the key. The cycle history and
        // the change bit belong to the old slot.
        let follows = Member::SOURCES | Member::CURRENT;
        let was = &mut own.members[old as usize];
        let flags = was.flags & follows;
        was.flags &= !follows;
        own.members[new as usize].flags = flags;
        if let Some(apart) = &mut own.apart {
            apart.clear_arrived(old);
            apart.clear_arrived(new);
        }
        let splits = self.splits.len();
        for split in 0..splits {
            let was = &mut own.slots[old as usize * splits + split];
            let at = std::mem::replace(was, ABSENT);
            // What the old member lost, the new one never had.
            let at = if is_slot(at) { at } else { ABSENT };
            own.slots[new as usize * splits + split] = at;
        }
        new
    }

    /// Starts a member for the key that has this slot, and makes it due. Gives its
    /// slot, which may be [another](Self::usable). It needs nothing of the other
    /// steps: another member may be in the middle of its walk, and one of this
    /// key may have stopped in this turn.
    ///
    /// If it fails there is no member, and what had started in it is stopped.
    fn start_member(&self, turn: &mut Turn<'_, K>, slot: u32) -> Result<u32, Box<Failure>> {
        let (plan, now) = (&*self.plan, turn.now);
        let slot = self.usable(turn, slot);
        let key = turn.keys.key(slot);
        let made = graph::make(plan, |inits| {
            turn.slab.start(slot, now, |start| inits.run(start))
        });
        made.map_err(|failure| self.of_member(*failure, key))?;

        let own = &mut *turn.own;
        // An inner or a left join can leave gaps in the slab. Subscriptions
        // and nested hosts may also be present for only some members.
        let sparse = self.join != Join::Outer && self.splits.len() > 1;
        let match_slots = !self.nested.is_empty()
            || (!self.sources.is_empty() && (sparse || !self.by_key.is_empty()));
        if match_slots {
            let hosts = &mut own.in_branch.get_or_insert_with(Box::default).hosts;
            if hosts.len() <= slot as usize {
                hosts.resize_with(slot as usize + 1, MemberHosts::default);
            }
            if !self.nested.is_empty() {
                hosts[slot as usize]
                    .saved
                    .get_or_insert_with(|| Saved::new(&self.nested))
                    .exchange(turn.slab, slot);
            }
        }
        let (frame, _) = turn.slab.one(slot);
        // CTRL-2. This member held nothing before its start. Seed the
        // next cycle here so starting a member needs no change bit, and
        // clear any loss marks left from before the member existed.
        let splits = self.splits.len();
        let first = slot as usize * splits;
        for at in &mut own.slots[first..first + splits] {
            if !is_slot(*at) {
                *at = ABSENT;
            }
        }
        let member = &mut own.members[slot as usize];
        member.remember();
        if let Some(apart) = &mut own.apart {
            apart.clear_arrived(slot);
        }
        let up = Up {
            host: turn.host,
            parent: None,
            splits: &turn.splits,
            slots: slots_of(&own.slots, slot, splits),
            valid: member.current(),
            arrived: 0,
            started: now,
            stops: false,
        };
        let mut frame = frame.inside(&up);
        if let (Some(at), Some(of_member)) = (self.key, &plan.key) {
            let node = frame.again().split(at).1;
            Out::new(&mut node.out, now).write(key.clone());
            if turn.walk != 0
                && let Some(apart) = &mut own.apart
            {
                apart.publications.record(slot, at.link(), News::Value);
            }
            for &reader in &of_member.readers {
                plan.levels.add(frame.due(), reader);
            }
        }
        // CTRL-2. Reserve for all returning members while the time index
        // is still empty, before the first start inserts a deadline.
        // For sparse joins these hosts end at the highest started slot,
        // excluding any trailing keys still waiting for a match.
        if !self.sources.is_empty() {
            let frames = match &own.in_branch {
                Some(warm) if match_slots => warm.hosts.len(),
                _ => own.members.len(),
            };
            own.hints.reserve_for_flip(plan.nodes(), frames);
        }
        let member = &mut own.members[slot as usize];
        let number = number(slot, turn.keys.generation(slot));
        #[cfg(test)]
        crate::trial::starts(number);
        let mut cx = Cx::new(now, number, &mut own.hints, true).of(plan, turn.shared);
        cx.walk = turn.walk;
        let failed_stops = turn.shared.state.failed_stops();
        if let Err(failed) = graph::start(plan, &mut frame, &mut cx) {
            turn.shared
                .state
                .stops_inside(failed_stops, || self.step(key));
            own.hints.retire(number);
            own.ended.push(slot);
            if let Some(stop) = failed.stop {
                own.unstopped.get_or_insert(self.of_member(*stop, key));
            }
            return Err(self.of_member(failed.first, key));
        }
        // It sees each valid input now for the first time (CTRL-2).
        // Overwrite the entire row, even for a reused member slot.
        for (port, tell) in self.ports.iter().enumerate() {
            let (news, valid, named) = tell(&frame.read(), now, None);
            if let Some(&source) = self.sources.get(port)
                && let Some(warm) = &mut own.in_branch
            {
                warm.unseen[slot as usize * self.sources.len() + port] = (!valid).then_some(source);
            }
            wake(plan, &mut frame, port, news, named);
        }
        member.flags |= Member::LIVE;
        own.due.add(slot);
        turn.shared.state.count(|work| work.started += 1);
        Ok(slot)
    }

    /// Stops the member of a slot. Its values stay until the next turn.
    fn stop_member(&self, turn: &mut Turn<'_, K>, slot: u32) -> Result<(), Box<Failure>> {
        turn.shared.state.count(|work| work.stopped += 1);
        let started = turn.started(slot);
        let own = &mut *turn.own;
        own.due.remove(slot);
        own.hints.retire(number(slot, turn.keys.generation(slot)));
        own.wants.leave(slot);
        own.members[slot as usize].flags &= !Member::LIVE;
        let (frame, _) = turn.slab.one(slot);
        let up = Up {
            host: turn.host,
            parent: (!self.sources.is_empty()).then(|| Parent {
                report: None,
                unseen: slots_of(unseen(&own.in_branch), slot, self.sources.len()),
            }),
            splits: &turn.splits,
            slots: slots_of(&own.slots, slot, self.splits.len()),
            valid: own.members[slot as usize].validity(),
            arrived: own.apart.as_ref().map_or(0, |apart| apart.arrived(slot)),
            started,
            stops: true,
        };
        let mut frame = frame.inside(&up);
        let failed_stops = turn.shared.state.failed_stops();
        let ended = graph::end(
            &self.plan,
            &mut frame,
            turn.now,
            turn.walk,
            u32::MAX,
            turn.shared,
        );
        let key = turn.keys.key(slot);
        turn.shared
            .state
            .stops_inside(failed_stops, || self.step(key));
        ended.map_err(|failure| self.of_member(failure, key))
    }

    /// Step 3, for one member. `None` where none is due.
    ///
    /// It holds nothing from one member to the next: neither their number nor
    /// a view of the slab. Either may change in between.
    fn walk_next(
        &self,
        turn: &mut Turn<'_, K>,
        parent: Option<Report<'_>>,
        waiting: &mut Vec<u32>,
    ) -> Option<Result<Walked, Box<Failure>>> {
        #[cfg(test)]
        self.disturb_for_trial(turn);
        let slot = turn.own.due.next_member()?;
        let started = turn.started(slot);
        let own = &mut *turn.own;
        turn.shared.state.count(|work| work.members_visited += 1);
        let (frame, _) = turn.slab.one(slot);
        let up = Up {
            host: turn.host,
            parent: parent.map(|report| Parent {
                report: Some(report),
                unseen: slots_of(unseen(&own.in_branch), slot, self.sources.len()),
            }),
            splits: &turn.splits,
            slots: slots_of(&own.slots, slot, self.splits.len()),
            valid: own.members[slot as usize].validity(),
            arrived: own.apart.as_ref().map_or(0, |apart| apart.arrived(slot)),
            started,
            stops: false,
        };
        let mut frame = frame.inside(&up);
        let number = number(slot, turn.keys.generation(slot));
        let mut cx = Cx::new(turn.now, number, &mut own.hints, true)
            .of(&self.plan, turn.shared)
            .wanting(slot, &mut own.wants);
        cx.walk = turn.walk;
        if parent.is_some() {
            cx.publications = own.apart.as_mut().map(|apart| &mut apart.publications);
        }
        let failed_stops = turn.shared.state.failed_stops();
        let walked = graph::walk(&self.plan, &mut frame, &mut cx);
        if matches!(walked, Ok(Walked::Waits)) {
            waiting.push(slot);
        }
        // Also where it waits or failed: what it wrote stands (ERR-8).
        let (news, valid, _) = (self.result)(&frame.read(), turn.now, cx.report());
        if news != News::None && turn.keys.held(slot) {
            turn.keys.note(slot, news, valid);
            // CTRL-13. A stamp of this cycle does not say which walk gave it.
            if let Some(report) = cx.report() {
                let edited = self.leaves.iter().map(|leaf| report.part(*leaf));
                turn.keys.note_parts(slot, edited);
            }
            own.changed = true;
        }
        let key = turn.keys.key(slot);
        turn.shared
            .state
            .stops_inside(failed_stops, || self.step(key));
        Some(walked.map_err(|failure| self.of_member(*failure, key)))
    }

    /// Starts the members that a test asks for in the middle of step 3. No
    /// dictionary has their keys, and the result neither. Then it wakes those
    /// that want a key, if a test asks for that.
    #[cfg(test)]
    fn disturb_for_trial(&self, turn: &mut Turn<'_, K>) {
        for key in crate::trial::members_to_start() {
            let key = K::PARSE.unwrap()(&key.to_string()).unwrap();
            let slot = turn.keys.reserve(key);
            self.make_room(turn.own, slot);
            self.start_member(turn, slot).expect("it starts");
        }
        for key in crate::trial::keys_to_wake() {
            let State { wants, due, .. } = &mut *turn.own;
            for (slot, node) in wants.of(0, &key) {
                self.wake_wanting(turn.slab, due, slot, node);
            }
        }
    }

    /// The whole turn, or as much of it as there can be now.
    fn run(
        &self,
        turn: &mut Turn<'_, K>,
        parent: Option<Report<'_>>,
    ) -> Result<Walked, Box<Failure>> {
        if !turn.own.walking {
            self.gather(turn, parent);
            self.replace(turn)?;
            turn.own.walking = true;
        }
        // MESH-5. Drain the pass before putting any waiter back. A map
        // with no waiting member allocates nothing.
        let mut waiting = Vec::new();
        loop {
            let failed_stops = turn.shared.state.failed_stops();
            let Some(walked) = self.walk_next(turn, parent, &mut waiting) else {
                break;
            };
            match walked {
                Ok(Walked::Done) => {}
                Ok(Walked::Waits) => {
                    // A walk outside a mesh can also pause in an engine
                    // trial. Preserve its original member order.
                    if mesh::around(&turn.host).is_none() {
                        break;
                    }
                }
                Err(failure) => turn.own.fail(failure, &turn.shared.state, failed_stops)?,
            }
        }
        if !waiting.is_empty() {
            for slot in waiting {
                turn.own.due.add(slot);
            }
            return Ok(Walked::Waits);
        }
        turn.own.walking = false;
        turn.own.failed.take().map_or(Ok(Walked::Done), Err)
    }

    /// Step 4, when no member is due: the host asks for the first wake of its
    /// members and for the keys that these want.
    fn finish(&self, turn: &mut Turn<'_, K>, cx: &mut Cx<'_>) {
        let Turn {
            keys, slab, own, ..
        } = turn;
        let State {
            members,
            hints,
            wakes,
            wants,
            look,
            ..
        } = &mut **own;
        wants.settle(|dict| self.by_key[dict as usize].up, cx);
        // CTRL-2. Even when keys arrived one by one, a flip retires all
        // subscriptions at once and re-entry gathers every held key.
        if !self.sources.is_empty() {
            debug_assert!(look.is_empty());
            look.reserve(members.len());
            keys.reserve_for_flip();
            wants.reserve_for_flip();
        }
        #[cfg(test)]
        crate::trial::count(|counts| counts.member_hints = counts.member_hints.max(hints.len()));
        let first = hints.first_wake(|at, hint| {
            #[cfg(test)]
            crate::trial::count(|counts| counts.hint_lookups += 1);
            find(&self.plan, (keys, slab), members, at, hint)
        });
        wakes.pending = first.unwrap_or(NEVER);
        wakes.after(turn.now + 1, cx);
    }

    /// The end of the graph around: every member stops. None of them is walked
    /// again, and no wake of theirs comes. The first failure is returned.
    fn stop(&self, turn: &mut Turn<'_, K>) -> Result<(), Box<Failure>> {
        if turn.own.turn != turn.now {
            turn.own.advance_splits(self.splits.len());
        }
        turn.own.wakes = Wakes::new();
        let mut first = turn.own.unstopped.take().map_or(Ok(()), Err);
        // MAP-7, TIME-5. A flip or failure can precede gather. Even an
        // in-place edit can supply a split that was absent last time.
        // Skip only a table already gathered at this revision outside
        // a branch (a flip can change the binding, CTRL-2).
        let in_branch = !self.sources.is_empty();
        let mut lookup_failed = false;
        for split in 0..self.splits.len() {
            let Some(keys) = turn.from(split) else {
                continue;
            };
            if !in_branch && turn.own.splits[split] == keys.stamp() {
                continue;
            }
            for (slot, member) in turn.own.members.iter().enumerate() {
                let at = &mut turn.own.slots[slot * self.splits.len() + split];
                if member.live() {
                    let key = turn.keys.key(slot as u32);
                    // CRUN-6. Native hashing or equality can panic. Still stop
                    // every member, without reading a possibly reassigned slot.
                    let current = caught(|| keys.member(key)).unwrap_or_else(|said| {
                        // ERR-17.6. It names no member, so one stands for the lookups
                        // of all. A second one would hide the `stop` of a member.
                        if !std::mem::replace(&mut lookup_failed, true) {
                            let failure = Failure::panicked(said, self.desc, Phase::Stop);
                            turn.shared.state.stop_failed(&failure);
                            if first.is_ok() {
                                first = Err(Box::new(failure));
                            }
                        }
                        None
                    });
                    if let Some(current) = current {
                        *at = current;
                    } else if is_slot(*at) {
                        // Preserve ABSENT and earlier loss marks if still missing.
                        *at = if member.current() & 1 << split != 0 {
                            GONE
                        } else {
                            LEFT
                        };
                    }
                }
            }
        }
        for slot in 0..turn.own.members.len() as u32 {
            if turn.own.members[slot as usize].live() {
                first = first.and(self.stop_member(turn, slot));
            }
        }
        first
    }
}

/// The part of the host's list of slots that is one member's.
fn slots_of<T>(slots: &[T], slot: u32, width: usize) -> &[T] {
    &slots[slot as usize * width..][..width]
}

/// Notes that step 2 has to look at a slot.
fn look_at(look: &mut Vec<u32>, member: &mut Member, slot: u32) {
    if member.flags & Member::LOOKED_AT == 0 {
        member.flags |= Member::LOOKED_AT;
        look.push(slot);
    }
}

/// The record of a `map` over keys of `K` whose members give a `V`.
pub(crate) struct Host<K: Key, V: Stored> {
    at: Off<Node<Dict<K, V>, State<K>>>,
    /// Where a member's result lies in its frame.
    result: Link<V>,
    /// How many of its readers split the result. They are the first ones.
    splitters: usize,
    template: Template<K>,
}

impl<K: Key, V: Stored> Host<K, V> {
    pub(crate) fn new(
        at: Off<Node<Dict<K, V>, State<K>>>,
        result: Link<V>,
        splitters: usize,
        template: Template<K>,
    ) -> Self {
        Host {
            at,
            result,
            splitters,
            template,
        }
    }

    /// The host's struct as an instance of the graph around starts with it.
    fn node(layout: &Arc<Layout>, result: Link<V>) -> Node<Dict<K, V>, State<K>> {
        let slab = Slab::new(Arc::clone(layout));
        Node {
            out: Stamped::never(Dict::of_members(slab, result)),
            own: State::new(),
        }
    }

    /// A map inside a fixed branch keeps its space between visits (CTRL-2).
    /// The node made by Init supplies fresh stamps, split history and wakes.
    pub(crate) fn nested(&self) -> crate::branch::Nested {
        let layout = Arc::clone(&self.template.plan.layout);
        let result = self.result;
        crate::branch::nested(self.at, move || Self::node(&layout, result), Self::exchange)
    }

    /// On exit drop all member values, including those kept for readers
    /// after a removal. On entry the same exchanges restore empty buffers.
    fn exchange(node: &mut Node<Dict<K, V>, State<K>>, spare: &mut Node<Dict<K, V>, State<K>>) {
        use std::mem::swap;

        let (own, saved) = (&mut node.own, &mut spare.own);
        let (out, empty) = (node.out.inside_mut(), spare.out.inside_mut());
        let (keys, slab) = out.members();
        for slot in 0..own.members.len() as u32 {
            if slab.holds(slot) {
                if let Some(warm) = &mut own.in_branch
                    && let Some(hosts) = warm.hosts.get_mut(slot as usize)
                    && keys.held(slot)
                {
                    hosts.held = Some(keys.key(slot).clone());
                }
                own.wants.leave(slot);
                own.clear_member(slab, slot);
            }
        }
        if own.turn != NEVER {
            keys.reset();
            if let Some(apart) = &mut own.apart {
                apart.publications.clear();
                apart.arrivals.clear();
            }
            // Enclosing members have released their upward handles before
            // exchanging this map. Only the empty storage crosses a flip.
            own.wants.reset();
        }
        swap(out, empty);
        own.members.clear();
        if let Some(warm) = &mut own.in_branch {
            warm.unseen.clear();
        }
        own.slots.clear();
        own.look.clear();
        own.by_key.clear();
        own.ended.clear();
        while own.due.take().is_some() {}
        while own.due.take_changed().is_some() {}
        while own.hints.len() != 0 {
            own.hints.drop_first();
        }
        swap(&mut own.members, &mut saved.members);
        swap(&mut own.in_branch, &mut saved.in_branch);
        swap(&mut own.slots, &mut saved.slots);
        swap(&mut own.by_key, &mut saved.by_key);
        swap(&mut own.look, &mut saved.look);
        swap(&mut own.ended, &mut saved.ended);
        swap(&mut own.due, &mut saved.due);
        swap(&mut own.hints, &mut saved.hints);
        swap(&mut own.wants, &mut saved.wants);
        // With the slab, whose blocks it lists.
        swap(&mut own.apart, &mut saved.apart);
    }

    /// What the steps of a turn work on.
    fn turn<'t>(
        &self,
        host: Lower<'t>,
        dict: &'t mut Dict<K, V>,
        own: &'t mut State<K>,
        cx: &Cx<'t>,
    ) -> Turn<'t, K> {
        let now = cx.now();
        let (keys, slab) = dict.members();
        let (mut found, mut splits): (_, Splits<'t>) = ([None; MOST_SPLITS], [None; MOST_SPLITS]);
        for (split, find) in self.template.splits.iter().enumerate() {
            found[split] = find(&host, now);
            splits[split] = found[split].map(|dict| dict as _);
        }
        Turn {
            walk: cx.walk,
            now,
            host,
            found,
            splits,
            keys,
            slab,
            own,
            shared: cx.shared(),
        }
    }

    /// One entry of the host in the walk of the graph around.
    fn run<'p>(
        &self,
        frame: FrameMut<'_>,
        readers: &'p [u32],
        cx: &mut Cx<'_>,
        after: Option<&After<'_, Dict<K, V>>>,
    ) -> Flow<'p> {
        let now = cx.now();
        let (host, Node { out, own }) = frame.split(self.at);
        own.wakes.before(now);
        let mut out = Out::with(out, now, after);
        let mut turn = self.turn(host, out.inside(), own, cx);
        let failed = match self.template.run(&mut turn, cx.report()) {
            Ok(Walked::Done) => None,
            Ok(Walked::Waits) => return Flow::Waits,
            Err(failure) => Some(failure),
        };
        if failed.is_none() {
            self.template.finish(&mut turn, cx);
        } else {
            // It has no other turn.
            own.wakes = Wakes::new();
        }
        let settles = std::mem::take(&mut own.changed) && own.begun;
        let mut news = if settles { out.settle() } else { News::None };
        // TYPE-16. A change of size alone ticks a list that has a value.
        if self.template.positional && news == News::Keys && out.valid() {
            out.publish();
            news = News::Value;
        }
        let (keys, _) = out.inside().members();
        if settles {
            keys.publish();
        }
        keys.finish();
        if news != News::None {
            cx.record(self.at.link(), news);
        }
        // What the other members wrote stands (MAP-12, ERR-8), and the result
        // says so. But it wakes nobody.
        if let Some(failure) = failed {
            return Flow::Fail(failure);
        }
        match news {
            News::None => Flow::Idle,
            News::Keys if self.splitters == 0 => Flow::Idle,
            News::Keys => Flow::Ran(&readers[..self.splitters]),
            News::Value => Flow::Ran(readers),
        }
    }
}

impl<K: Key, V: Stored> Called for Host<K, V> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Init(start) => {
                start.make(self.at, Self::node(&self.template.plan.layout, self.result))
            }
            // Its members start in its turns.
            Job::Start(..) => {}
            Job::Run(frame, cx) => return self.run(frame, readers, cx, None),
            Job::Keep(frame, cx, kept) => {
                let after = kept.after(self.at.link());
                return self.run(frame, readers, cx, after.as_ref());
            }
            Job::Stop(frame, cx) => {
                let (host, Node { out, own }) = frame.split(self.at);
                let mut turn = self.turn(host, out.inside_mut(), own, cx);
                if let Err(failure) = self.template.stop(&mut turn) {
                    return Flow::Fail(failure);
                }
            }
            Job::Mesh(frame, way) => {
                let Node { out, own } = frame.split(self.at).1;
                let (_, slab) = out.inside_mut().members();
                let slot = way.slot(|child| {
                    let apart = own.apart.get_or_insert_with(Box::default);
                    apart.blocks.find(slab, child)
                });
                way.down(&self.template.plan, slab.one(slot).0);
                own.due.add(slot);
            }
            Job::Find(frame, hint, found) => {
                *found = frame.split(self.at).1.own.wakes.find(hint);
            }
            // The dictionary is its own, whatever its members give.
            Job::Beyond(..) => {}
            Job::Describe(node) => *node = Some(self.template.desc),
        }
        Flow::Idle
    }
}

/// Step 3 has one choice of order per host kind. Static dispatch keeps rank
/// storage and comparisons out of a map.
trait MemberOrder {
    fn next_member(&mut self) -> Option<u32>;
}

impl MemberOrder for Due {
    fn next_member(&mut self) -> Option<u32> {
        self.take()
    }
}

#[cfg(test)]
mod tests;
