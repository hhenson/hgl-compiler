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

use std::sync::Arc;

use crate::branch::{Nested, Saved};
use crate::dict::{Dict, Entries, Fate, Keys, Seen, last_generation};
use crate::due::Due;
use crate::failure::{Failure, Phase, Step};
use crate::flow::{Flow, Job};
use crate::given::Given;
use crate::graph::{self, Walked};
use crate::hints::{Hint, Hints};
use crate::memory::{
    Called, FrameMut, Layout, Link, Lower, Node, Off, Out, Slab, Stamped, Stored, Wakes,
};
use crate::outer::{
    ABSENT, GONE, LEFT, MOST_SPLITS, Parent, Source, Split, Splits, Tell, Up, is_slot,
};
use crate::piece::{Cx, NodeDesc};
use crate::plan::Plan;
use crate::publications::{Publications, Report};
use crate::sched::InstanceId;
use crate::stored::registered;
use crate::views::{NEVER, News, Time};
use crate::wakes::Found;
use crate::wants::Wants;

/// Which keys have a member, where a `map` splits two dictionaries (MAP-5).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Join {
    /// Those that every one has: `.inner`.
    Inner,
    /// Those that any has: `.outer`.
    Outer,
}

/// A slot of a host: what it knows of one key.
/// G2. Packing saves two bytes per slot for the split change set.
/// The generation can be unaligned, so read it by value.
#[derive(Clone, Copy, Default)]
#[repr(C, packed(2))]
struct Member {
    /// How many members the slot had. With the slot it names one of them, so
    /// that a hint for an earlier one is told apart.
    generation: u32,
    /// How many dictionaries have the key.
    sources: u8,
    /// One bit per split for current validity, then the same bits for
    /// cycle entry (CTRL-13). The next bits mark a live member and a
    /// slot in [`State::look`].
    flags: u8,
}

impl Member {
    const CURRENT: u8 = (1 << MOST_SPLITS) - 1;
    const LIVE: u8 = 1 << (2 * MOST_SPLITS);
    const LOOKED_AT: u8 = Self::LIVE << 1;

    /// A live member of a `mesh` need not be a key of the result.
    fn live(&self) -> bool {
        self.flags & Self::LIVE != 0
    }

    fn current(&self) -> u8 {
        self.flags & Self::CURRENT
    }

    /// Save current validity for the next cycle without changing it.
    fn remember(&mut self) {
        let before = Self::CURRENT << MOST_SPLITS;
        self.flags = (self.flags & !before) | (self.current() << MOST_SPLITS);
    }

    /// The two sets of split bits for Up, without lifecycle flags.
    fn validity(&self) -> u8 {
        self.flags & (Self::LIVE - 1)
    }
}

/// A warmed member slot and any storage for the member's own hosts.
/// Only keys held at a successful branch exit need matching on return.
#[derive(Default)]
struct MemberHosts {
    held: Option<i64>,
    saved: Option<Saved>,
}

/// What a host keeps from one entry to the next, also inside one turn. Its
/// lists are used again, so a turn allocates nothing once they have grown.
///
/// Beside the slots of the result's [`Keys`] it has the same slots here: a key
/// takes one when any dictionary has it, and has it until none does and no
/// member is left.
pub(crate) struct State {
    /// The time of the last turn whose steps 1 and 2 have run.
    turn: Time,
    /// Which walk gathered the marks of that turn.
    gathered: u64,
    /// A walk left in step 3 resumes there. After step 4 even a walk at
    /// the same time gathers new inputs (TIME-2).
    walking: bool,
    /// Whether the result may have changed since step 4 ran.
    changed: bool,
    /// Whether a dictionary ever had a value or a key. Before that the result
    /// is not valid.
    begun: bool,
    /// Which dictionaries were there at the last turn.
    there: [bool; MOST_SPLITS],
    /// The dictionaries and whole inputs already seen by this host.
    splits: [Seen; MOST_SPLITS],
    by_key: Vec<Seen>,
    /// Scratch shared by the members on repeated walks only.
    publications: Option<Box<Publications>>,
    members: Vec<Member>,
    /// Only for hosts inside a branch. Slot buffers outlive the members.
    member_hosts: Vec<MemberHosts>,
    /// CTRL-2. One row per member in a fixed branch, indexed by port.
    unseen: Vec<Option<Source>>,
    /// For each member, the slot of its key in each dictionary, or [`ABSENT`],
    /// [`GONE`] or [`LEFT`].
    slots: Vec<u32>,
    /// Member slots with a split that lost a key or changed validity this cycle.
    /// One bit covers all splits and walks, even if every slot changes (G2, G4).
    changed_splits: Due,
    due: Due,
    /// The slots for which step 2 has to look whether a member stops or starts.
    look: Vec<u32>,
    /// The slots whose member stopped. Its values are dropped at the next turn.
    ended: Vec<u32>,
    /// How many of these have their next generation.
    raised: usize,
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
    [] State {
        Self {
            turn, gathered, walking, changed, begun, there, splits, by_key,
            publications, members, member_hosts, unseen, slots, changed_splits, due,
            look, ended, raised, hints, wakes, wants, failed, unstopped,
        }
    }
}

impl State {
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
            publications: None,
            members: Vec::new(),
            member_hosts: Vec::new(),
            unseen: Vec::new(),
            slots: Vec::new(),
            changed_splits: Due::new(),
            due: Due::new(),
            look: Vec::new(),
            ended: Vec::new(),
            raised: 0,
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
        while let Some(slot) = self.changed_splits.take() {
            #[cfg(test)]
            assert!(
                last.replace(slot).is_none_or(|prior| prior < slot),
                "slot queued twice"
            );
            let member = &mut self.members[slot as usize];
            member.remember();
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
    fn fail(&mut self, failure: Box<Failure>) -> Result<(), Box<Failure>> {
        if failure.code == Failure::PANIC {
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
        if let Some(hosts) = self.member_hosts.get_mut(slot as usize)
            && let Some(saved) = &mut hosts.saved
        {
            saved.exchange(slab, slot);
        }
        slab.clear(slot);
    }

    /// Gives the slots that ended their next generation.
    fn raise(&mut self) {
        for slot in &self.ended[self.raised..] {
            self.members[*slot as usize].generation += 1;
        }
        self.raised = self.ended.len();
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
fn find(plan: &Plan, slab: &mut Slab, members: &[Member], at: Time, hint: Hint) -> Found {
    let slot = slot_of(hint.instance);
    let member = members[slot as usize];
    let mut found = Found::Nothing;
    if member.live() && number(slot, member.generation) == hint.instance {
        let job = Job::Find(slab.one(slot).0, at, &mut found);
        plan.records.call(hint.node, job);
    }
    found
}

/// Finds a dictionary that a host splits, from what the host sees.
pub(crate) type Find = Box<dyn for<'c> Fn(&Lower<'c>, Time) -> Split<'c> + Send + Sync>;

/// Makes the [`Find`] of a link.
pub(crate) fn find_split<V: Stored>(link: Link<Dict<V>>) -> Find {
    Box::new(move |lower, now| Split::of(lower.input(link, now)))
}

/// A dictionary around that the members read by key.
pub(crate) struct ByKey {
    /// How to find it, as with one that is split.
    pub(crate) find: Find,
    /// Its number among those of the host around this one, where that wakes this
    /// host by key too. Otherwise each tick of the dictionary does.
    pub(crate) up: Option<u32>,
}

/// What a host is, but for the type of its result. It does not change, and all
/// instances of the graph around share it.
pub(crate) struct Template {
    pub(crate) desc: &'static NodeDesc,
    pub(crate) join: Join,
    /// The graph of a member. Its ports are first the splits, then what the
    /// members read as a whole.
    pub(crate) plan: Arc<Plan>,
    /// Hosts in each member whose storage survives a branch flip.
    pub(crate) nested: Box<[Nested]>,
    /// How to find each split dictionary.
    pub(crate) splits: Box<[Find]>,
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
}

/// What the steps of a turn work on.
struct Turn<'t> {
    /// The walk of the enclosing instance at this time.
    walk: u64,
    now: Time,
    host: Lower<'t>,
    splits: Splits<'t>,
    /// The keys of the result, and the slots of the host.
    keys: &'t mut Keys,
    slab: &'t mut Slab,
    own: &'t mut State,
    /// What the run is given, for the members.
    given: &'t Given,
}

impl Turn<'_> {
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

/// Makes the readers of a port due that hear such news. Gives whether there is
/// one.
fn wake(plan: &Plan, frame: &mut FrameMut<'_>, port: usize, news: News) -> bool {
    let readers = plan.ports[port].hearing(news);
    for &reader in readers {
        plan.levels.add(frame.due(), reader);
    }
    !readers.is_empty()
}

impl Template {
    /// Makes the readers of a port due in a live member, and the member.
    fn wake_member(&self, slab: &mut Slab, due: &mut Due, slot: u32, port: usize, news: News) {
        if wake(&self.plan, &mut slab.one(slot).0, port, news) {
            due.add(slot);
        }
    }

    /// Whether a key that so many dictionaries have gets a member.
    fn wants(&self, sources: u8) -> bool {
        match self.join {
            Join::Inner => usize::from(sources) == self.splits.len(),
            Join::Outer => sources > 0,
        }
    }

    /// Adds to a failure in a member that it was this host's, and the key.
    fn of_member(&self, mut failure: Failure, key: i64) -> Box<Failure> {
        let step = Step {
            node: self.desc,
            key,
        };
        failure.path.steps.insert(0, step);
        Box::new(failure)
    }

    fn splits<'c>(&self, host: &Lower<'c>, now: Time) -> Splits<'c> {
        let mut splits = [Split::NONE; MOST_SPLITS];
        for (split, find) in splits.iter_mut().zip(&self.splits) {
            *split = find(host, now);
        }
        splits
    }

    /// A new turn begins a new evaluation, even at the same time.
    fn begin(&self, turn: &mut Turn<'_>) {
        let Turn { now, own, .. } = turn;
        if own.turn != *now {
            while let Some(slot) = own.ended.pop() {
                // Unless the slot has a member again, or its values are gone.
                if !own.members[slot as usize].live() && turn.slab.holds(slot) {
                    own.clear_member(turn.slab, slot);
                }
            }
            own.raised = 0;
            own.advance_splits(self.splits.len());
        }
        let members = &own.members;
        turn.keys.begin(*now, |slot| {
            let member = &members[slot as usize];
            if member.live() || member.sources > 0 {
                Fate::Keep
            } else if member.generation == last_generation() {
                Fate::Retire
            } else {
                Fate::Free
            }
        });

        own.by_key.resize(self.by_key.len(), Seen::default());
    }

    /// CTRL-2, MAP-5/7. Give returning members slots in their old order
    /// before unmatched keys can take them. Closing gaps only moves a key
    /// down, so its frame and subscription list fit in the warmed storage.
    /// Gather still determines membership and all input news from scratch.
    fn match_members(&self, turn: &mut Turn<'_>) {
        let hosts = &mut turn.own.member_hosts;
        for old in 0..hosts.len() {
            let Some(key) = hosts[old].held.take() else {
                continue;
            };
            let sources = turn.splits[..self.splits.len()]
                .iter()
                .filter_map(Split::keys)
                .filter(|keys| keys.find(key).is_some_and(|at| keys.held(at)))
                .count();
            if self.wants(sources as u8) {
                let slot = turn.keys.slot(key) as usize;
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
    fn gather(&self, turn: &mut Turn<'_>, parent: Option<Report<'_>>) {
        self.begin(turn);
        if parent.is_some() {
            turn.own
                .publications
                .get_or_insert_with(Box::default)
                .clear();
        }
        if turn.own.turn == NEVER && !turn.own.member_hosts.is_empty() {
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
    fn gather_split(&self, turn: &mut Turn<'_>, split: usize) {
        let Split { begun, .. } = turn.splits[split];
        if begun && !turn.own.begun {
            turn.own.begun = true;
            turn.own.changed = true;
        }
        let from = turn.splits[split].keys();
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
                for at in from.looked_at(turn.now, true) {
                    self.gather_key(turn, split, from, at);
                }
            } else {
                for &at in touched {
                    self.gather_key(turn, split, from, at);
                }
            }
        }
    }

    /// What a split dictionary did to the key in its slot `at`.
    fn gather_key(&self, turn: &mut Turn<'_>, split: usize, from: &Keys, at: u32) {
        let (key, held) = (from.key(at), from.held(at));
        let slot = match turn.keys.find(key) {
            Some(slot) => slot,
            None if held => {
                let slot = turn.keys.slot(key);
                self.make_room(turn.own, slot);
                slot
            }
            // It came and left again.
            None => return,
        };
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
        let valid = from.has_value(at);
        if valid != (member.flags & bit != 0) {
            member.flags ^= bit;
            if member.live() {
                own.changed_splits.add(slot);
            }
        }
        if !had {
            member.sources += 1;
            look_at(&mut own.look, member, slot);
        }
        if member.live() {
            if valid && !self.sources.is_empty() {
                own.unseen[slot as usize * self.sources.len() + split] = None;
            }
            let news = from.news(at);
            if turn.walk != 0
                && let Some(all) = &mut own.publications
            {
                all.split(slot, split, news);
            }
            self.wake_member(turn.slab, &mut own.due, slot, split, news);
        }
    }

    /// A split dictionary has the key of a slot no more.
    fn lose_key(&self, turn: &mut Turn<'_>, split: usize, slot: u32) {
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
        own.changed_splits.add(slot);
        member.flags &= !(1 << split);
        member.sources -= 1;
        look_at(&mut own.look, member, slot);
        if member.live() {
            if turn.walk != 0
                && let Some(all) = &mut own.publications
            {
                all.split(slot, split, news);
            }
            self.wake_member(turn.slab, &mut own.due, slot, split, news);
        }
    }

    /// Has a place for the slot in each list of the host.
    fn make_room(&self, own: &mut State, slot: u32) {
        let members = slot as usize + 1;
        if own.members.len() < members {
            let splits = self.splits.len();
            // G2. Stagger the first growth after eight whole slab blocks.
            // While the result doubles to 16, members grow to 9 and the
            // split slots to 10, so neither doubles with the result.
            if members > own.members.capacity() {
                let block = crate::places::slots(crate::places::place(slot).0) as usize;
                if own.members.len() == 8 * block {
                    own.members.reserve_exact(block);
                    own.slots.reserve_exact(2 * block * splits);
                }
            } else if members * splits > own.slots.capacity() {
                // Members have since doubled to 18 blocks. Match that room
                // instead of growing to 20. Both lists then double together.
                let room = own.members.capacity() - own.members.len();
                own.slots.reserve_exact(room * splits);
            }
            own.members.resize(members, Member::default());
            if !self.sources.is_empty() {
                own.unseen.resize(members * self.sources.len(), None);
            }
            own.slots.resize(members * splits, ABSENT);
            own.changed_splits.grow(members);
            own.due.grow(members);
        }
    }

    /// What the members read as a whole.
    fn gather_wholes(&self, turn: &mut Turn<'_>, parent: Option<Report<'_>>) {
        for (nth, tell) in self.wholes.iter().enumerate() {
            let port = self.splits.len() + nth;
            let (news, valid) = tell(&turn.host, turn.now, parent);
            // TIME-3, END-4. A passive value can return and leave before
            // the next read. Remember it without waking the readers.
            if turn.walk != 0 && news == News::Value && valid && !self.sources.is_empty() {
                for row in turn.own.unseen.chunks_exact_mut(self.sources.len()) {
                    row[port] = None;
                }
            }
            if self.plan.ports[port].hearing(news).is_empty() {
                continue;
            }
            for slot in 0..turn.own.members.len() as u32 {
                #[cfg(test)]
                crate::trial::count(|counts| counts.told += 1);
                if turn.own.members[slot as usize].live() {
                    self.wake_member(turn.slab, &mut turn.own.due, slot, port, news);
                }
            }
        }
    }

    /// The keys that the members select from a dictionary around. It goes through
    /// those that changed or those that are wanted, whichever are fewer.
    fn gather_wants(&self, turn: &mut Turn<'_>) {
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
            let split = (by_key.find)(host, *now);
            let keys = split.keys();
            let same = wants.there(nth, keys.is_some());
            let (replaced, touched) =
                keys.map_or((false, &[][..]), |keys| seen[nth].gather(keys, *now));
            let wants = &*wants;
            let mut wake = |key| self.wake_wanting(slab, due, wants, nth, key);
            match keys {
                // The old entries expire on replacement too (END-10).
                _ if !same || replaced => wants.each_key(nth, wake),
                None => {}
                Some(keys) if touched.len() <= wants.keys(nth) => {
                    let news = touched.iter().filter(|at| keys.is_news(**at, *now));
                    news.for_each(|at| wake(keys.key(*at)));
                }
                Some(keys) => wants.each_key(nth, |key| {
                    if keys.find(key).is_some_and(|at| keys.is_news(at, *now)) {
                        wake(key);
                    }
                }),
            }
        }
    }

    /// Makes whoever wants a key of a dictionary due, and its member. It needs
    /// nothing of the other steps: the entry of the key may have changed between
    /// two members (#3022).
    fn wake_wanting(&self, slab: &mut Slab, due: &mut Due, wants: &Wants, dict: usize, key: i64) {
        for (slot, node) in wants.of(dict, key) {
            self.plan.levels.add(slab.one(slot).0.due(), node);
            due.add(slot);
        }
    }

    /// The wakes of the members that have come.
    fn gather_wakes(&self, turn: &mut Turn<'_>) {
        let Turn { now, slab, own, .. } = turn;
        let State {
            hints,
            members,
            due,
            ..
        } = &mut **own;
        let plan = &*self.plan;
        while let Some(hint) = hints.take_due(*now, |at, hint| find(plan, slab, members, at, hint))
        {
            let slot = slot_of(hint.instance);
            plan.levels.add(slab.one(slot).0.due(), hint.node);
            due.add(slot);
        }
    }

    /// Step 2. Stops the members whose key left, then starts those whose key
    /// came. It runs once per turn, after step 1. Only a panic keeps the
    /// others from their stop or start.
    fn replace(&self, turn: &mut Turn<'_>) -> Result<(), Box<Failure>> {
        for nth in 0..turn.own.look.len() {
            let slot = turn.own.look[nth];
            let member = &mut turn.own.members[slot as usize];
            member.flags &= !Member::LOOKED_AT;
            if member.live() && !self.wants(member.sources) {
                turn.own.changed = true;
                // Only removals need to keep values until the next turn.
                turn.own.ended.push(slot);
                let stopped = self.stop_member(turn, slot);
                turn.keys.leave(slot);
                stopped.or_else(|failure| turn.own.fail(failure))?;
            }
        }
        for nth in 0..turn.own.look.len() {
            let slot = turn.own.look[nth];
            let member = &turn.own.members[slot as usize];
            if !member.live() && self.wants(member.sources) {
                turn.own.changed = true;
                match self.start_member(turn, slot) {
                    // From now on it is a key of the result (MAP-10).
                    Ok(slot) => turn.keys.enter(slot),
                    Err(failure) => turn.own.fail(failure)?,
                }
            } else if !member.live() && member.sources == 0 {
                // The key waited here for the other dictionary, and has left.
                turn.keys.touch(slot);
            }
        }
        turn.own.look.clear();
        Ok(())
    }

    /// The slot for a new member of the key that has this slot: another one if
    /// this one has had all its generations, or if its member stopped in this
    /// turn. The values of that one stay until the next turn, and so does its
    /// generation until the end of this one.
    fn usable(&self, turn: &mut Turn<'_>, slot: u32) -> u32 {
        let used_up = turn.own.members[slot as usize].generation >= last_generation();
        if !used_up && !turn.slab.holds(slot) {
            return slot;
        }
        let new = turn.keys.renew(slot);
        let own = &mut *turn.own;
        self.make_room(own, new);
        let old = &mut own.members[slot as usize];
        // Only current values follow the key. The change bit names the old slot.
        let sources = std::mem::take(&mut old.sources);
        let valid = old.current();
        old.flags &= !Member::CURRENT;
        let member = &mut own.members[new as usize];
        (member.sources, member.flags) = (sources, valid);
        let splits = self.splits.len();
        for split in 0..splits {
            let old = &mut own.slots[slot as usize * splits + split];
            let at = std::mem::replace(old, ABSENT);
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
    fn start_member(&self, turn: &mut Turn<'_>, slot: u32) -> Result<u32, Box<Failure>> {
        let (plan, now) = (&*self.plan, turn.now);
        let slot = self.usable(turn, slot);
        let key = turn.keys.key(slot);
        let made = graph::make(plan, |inits| {
            turn.slab.start(slot, now, |start| inits.run(start))
        });
        made.map_err(|failure| self.of_member(*failure, key))?;

        let own = &mut *turn.own;
        // A two-way inner join can leave gaps in the slab. Subscriptions
        // and nested hosts may also be present for only some members.
        let sparse = self.join == Join::Inner && self.splits.len() > 1;
        let match_slots = !self.nested.is_empty()
            || (!self.sources.is_empty() && (sparse || !self.by_key.is_empty()));
        if match_slots && own.member_hosts.len() <= slot as usize {
            own.member_hosts
                .resize_with(slot as usize + 1, MemberHosts::default);
        }
        if !self.nested.is_empty() {
            own.member_hosts[slot as usize]
                .saved
                .get_or_insert_with(|| Saved::new(&self.nested))
                .exchange(turn.slab, slot);
        }
        let (frame, others) = turn.slab.one(slot);
        // CTRL-2. This member held nothing before its start. Seed the
        // next cycle here so starting a member needs no change bit.
        let member = &mut own.members[slot as usize];
        member.remember();
        let up = Up {
            host: turn.host,
            parent: None,
            splits: &turn.splits,
            slots: slots_of(&own.slots, slot, self.splits.len()),
            valid: member.current(),
            started: now,
            stops: false,
            others: Some(others),
        };
        let mut frame = frame.inside(&up);
        if let Some(of_member) = &plan.key {
            let node = frame.again().split(of_member.at).1;
            Out::new(&mut node.out, now).write(key);
            if turn.walk != 0
                && let Some(all) = &mut own.publications
            {
                all.record(slot, of_member.at.link(), News::Value);
            }
            for &reader in &of_member.readers {
                plan.levels.add(frame.due(), reader);
            }
        }
        // CTRL-2. Reserve for all returning members while the time index
        // is still empty, before the first start inserts a deadline.
        // For sparse joins member_hosts ends at the highest started slot,
        // excluding any trailing keys still waiting for a match.
        if !self.sources.is_empty() {
            let frames = if match_slots {
                own.member_hosts.len()
            } else {
                own.members.len()
            };
            own.hints
                .reserve_for_flip(plan.nodes(), plan.starts.len(), frames);
        }
        let member = &mut own.members[slot as usize];
        let number = number(slot, member.generation);
        #[cfg(test)]
        crate::trial::starts(number);
        let mut cx = Cx::new(now, number, &mut own.hints, true).of(plan, turn.given);
        cx.walk = turn.walk;
        if let Err(failed) = graph::start(plan, &mut frame, &mut cx) {
            own.ended.push(slot);
            if let Some(stop) = failed.stop {
                own.unstopped.get_or_insert(self.of_member(*stop, key));
            }
            return Err(self.of_member(failed.first, key));
        }
        // It sees each valid input now for the first time (CTRL-2).
        // Overwrite the entire row, even for a reused member slot.
        for (port, tell) in self.ports.iter().enumerate() {
            let (news, valid) = tell(&frame.read(), now, None);
            if let Some(&source) = self.sources.get(port) {
                own.unseen[slot as usize * self.sources.len() + port] = (!valid).then_some(source);
            }
            wake(plan, &mut frame, port, news);
        }
        member.flags |= Member::LIVE;
        own.due.add(slot);
        Ok(slot)
    }

    /// Stops the member of a slot. Its values stay until the next turn.
    fn stop_member(&self, turn: &mut Turn<'_>, slot: u32) -> Result<(), Box<Failure>> {
        let started = turn.started(slot);
        let own = &mut *turn.own;
        own.due.remove(slot);
        own.wants.leave(slot);
        own.members[slot as usize].flags &= !Member::LIVE;
        let (frame, _) = turn.slab.one(slot);
        let up = Up {
            host: turn.host,
            parent: (!self.sources.is_empty()).then(|| Parent {
                report: None,
                unseen: slots_of(&own.unseen, slot, self.sources.len()),
            }),
            splits: &turn.splits,
            slots: slots_of(&own.slots, slot, self.splits.len()),
            valid: own.members[slot as usize].validity(),
            started,
            stops: true,
            others: None,
        };
        let mut frame = frame.inside(&up);
        let ended = graph::end(
            &self.plan,
            &mut frame,
            turn.now,
            turn.walk,
            u32::MAX,
            turn.given,
        );
        ended.map_err(|failure| self.of_member(failure, turn.keys.key(slot)))
    }

    /// Step 3, for one member. `None` where none is due.
    ///
    /// It holds nothing from one member to the next: neither their number nor
    /// a view of the slab. Either may change in between.
    fn walk_next(
        &self,
        turn: &mut Turn<'_>,
        parent: Option<Report<'_>>,
    ) -> Option<Result<Walked, Box<Failure>>> {
        #[cfg(test)]
        self.disturb_for_trial(turn);
        let slot = turn.own.due.take()?;
        let started = turn.started(slot);
        let own = &mut *turn.own;
        #[cfg(test)]
        crate::trial::count(|counts| counts.members += 1);
        let (frame, others) = turn.slab.one(slot);
        let up = Up {
            host: turn.host,
            parent: parent.map(|report| Parent {
                report: Some(report),
                unseen: slots_of(&own.unseen, slot, self.sources.len()),
            }),
            splits: &turn.splits,
            slots: slots_of(&own.slots, slot, self.splits.len()),
            valid: own.members[slot as usize].validity(),
            started,
            stops: false,
            others: Some(others),
        };
        let mut frame = frame.inside(&up);
        let generation = own.members[slot as usize].generation;
        let number = number(slot, generation);
        let mut cx = Cx::new(turn.now, number, &mut own.hints, true)
            .of(&self.plan, turn.given)
            .wanting(slot, &mut own.wants);
        cx.walk = turn.walk;
        if parent.is_some() {
            cx.publications = own.publications.as_deref_mut();
        }
        let walked = graph::walk(&self.plan, &mut frame, &mut cx);
        if matches!(walked, Ok(Walked::Waits)) {
            own.due.add(slot);
        }
        // Also where it waits or failed: what it wrote stands (ERR-8).
        let (news, valid) = (self.result)(&frame.read(), turn.now, cx.report());
        if news != News::None && turn.keys.held(slot) {
            turn.keys.note(slot, news, valid);
            own.changed = true;
        }
        Some(walked.map_err(|failure| self.of_member(*failure, turn.keys.key(slot))))
    }

    /// Starts the members that a test asks for in the middle of step 3. No
    /// dictionary has their keys, and the result neither. Then it wakes those
    /// that want a key, if a test asks for that.
    #[cfg(test)]
    fn disturb_for_trial(&self, turn: &mut Turn<'_>) {
        for key in crate::trial::members_to_start() {
            let slot = turn.keys.slot(key);
            self.make_room(turn.own, slot);
            self.start_member(turn, slot).expect("it starts");
        }
        for key in crate::trial::keys_to_wake() {
            let State { wants, due, .. } = &mut *turn.own;
            self.wake_wanting(turn.slab, due, wants, 0, key);
        }
    }

    /// The whole turn, or as much of it as there can be now.
    fn run(&self, turn: &mut Turn<'_>, parent: Option<Report<'_>>) -> Result<Walked, Box<Failure>> {
        if !turn.own.walking {
            self.gather(turn, parent);
            self.replace(turn)?;
            turn.own.walking = true;
        }
        while let Some(walked) = self.walk_next(turn, parent) {
            match walked {
                Ok(Walked::Done) => {}
                Ok(Walked::Waits) => return Ok(Walked::Waits),
                Err(failure) => turn.own.fail(failure)?,
            }
        }
        turn.own.walking = false;
        turn.own.failed.take().map_or(Ok(Walked::Done), Err)
    }

    /// Step 4, when no member is due: the slots that ended get their next
    /// generation, and the host asks for the first wake of its members and for the
    /// keys that these want.
    fn finish(&self, turn: &mut Turn<'_>, cx: &mut Cx<'_>) {
        let Turn { slab, own, .. } = turn;
        own.raise();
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
            turn.keys.reserve_for_flip();
            wants.reserve_for_flip();
        }
        let first = hints.first_wake(|at, hint| find(&self.plan, slab, members, at, hint));
        wakes.pending = first.unwrap_or(NEVER);
        if let Some(at) = wakes.after(turn.now + 1) {
            cx.hint(at);
        }
    }

    /// The end of the graph around: every member stops. None of them is walked
    /// again, and no wake of theirs comes. The first failure is returned.
    fn stop(&self, turn: &mut Turn<'_>) -> Result<(), Box<Failure>> {
        if turn.own.turn != turn.now {
            turn.own.advance_splits(self.splits.len());
        }
        turn.own.wakes = Wakes::new();
        let mut first = turn.own.unstopped.take().map_or(Ok(()), Err);
        // CTRL-2, MAP-7. A flip can precede gather. Resolve each live
        // member against the current splits, even where it had no entry.
        // Outside branches only a replacement can invalidate an old slot.
        let in_branch = !self.sources.is_empty();
        for split in 0..self.splits.len() {
            let from = turn.splits[split];
            let Some(keys) = from.keys() else { continue };
            if !in_branch && !turn.own.splits[split].replaced(keys) {
                continue;
            }
            for (slot, member) in turn.own.members.iter().enumerate() {
                let at = &mut turn.own.slots[slot * self.splits.len() + split];
                if member.live() && (in_branch || is_slot(*at)) {
                    let key = turn.keys.key(slot as u32);
                    let current = from.slot_at_stop(key, member.current() & 1 << split != 0);
                    // Preserve ABSENT and earlier loss marks if still missing.
                    if is_slot(current) || is_slot(*at) {
                        *at = current;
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

/// The record of a `map` whose members give a `V`.
pub(crate) struct Host<V: Stored> {
    at: Off<Node<Dict<V>, State>>,
    /// Where a member's result lies in its frame.
    result: Link<V>,
    /// How many of its readers split the result. They are the first ones.
    splitters: usize,
    template: Template,
}

impl<V: Stored> Host<V> {
    pub(crate) fn new(
        at: Off<Node<Dict<V>, State>>,
        result: Link<V>,
        splitters: usize,
        template: Template,
    ) -> Self {
        Host {
            at,
            result,
            splitters,
            template,
        }
    }

    /// The host's struct as an instance of the graph around starts with it.
    fn node(layout: &Arc<Layout>, result: Link<V>) -> Node<Dict<V>, State> {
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
    fn exchange(node: &mut Node<Dict<V>, State>, spare: &mut Node<Dict<V>, State>) {
        use std::mem::swap;

        let (own, saved) = (&mut node.own, &mut spare.own);
        let (out, empty) = (node.out.inside_mut(), spare.out.inside_mut());
        let Entries::Members(slab, _) = &mut out.entries else {
            unreachable!("a map holds its members");
        };
        for slot in 0..own.members.len() as u32 {
            if slab.holds(slot) {
                if let Some(hosts) = own.member_hosts.get_mut(slot as usize)
                    && out.keys.held(slot)
                {
                    hosts.held = Some(out.keys.key(slot));
                }
                own.wants.leave(slot);
                own.clear_member(slab, slot);
            }
        }
        if own.turn != NEVER {
            out.keys.reset();
            if let Some(all) = &mut own.publications {
                all.clear();
            }
            // Enclosing members have released their upward handles before
            // exchanging this map. Only the empty storage crosses a flip.
            own.wants.reset();
        }
        swap(out, empty);
        own.members.clear();
        own.unseen.clear();
        own.slots.clear();
        own.look.clear();
        own.by_key.clear();
        while own.changed_splits.take().is_some() {}
        own.ended.clear();
        while own.due.take().is_some() {}
        while own.hints.len() != 0 {
            own.hints.drop_first();
        }
        swap(&mut own.members, &mut saved.members);
        swap(&mut own.member_hosts, &mut saved.member_hosts);
        swap(&mut own.unseen, &mut saved.unseen);
        swap(&mut own.slots, &mut saved.slots);
        swap(&mut own.by_key, &mut saved.by_key);
        swap(&mut own.changed_splits, &mut saved.changed_splits);
        swap(&mut own.look, &mut saved.look);
        swap(&mut own.ended, &mut saved.ended);
        swap(&mut own.due, &mut saved.due);
        swap(&mut own.hints, &mut saved.hints);
        swap(&mut own.wants, &mut saved.wants);
        swap(&mut own.publications, &mut saved.publications);
    }

    /// What the steps of a turn work on.
    fn turn<'t>(
        &self,
        host: Lower<'t>,
        dict: &'t mut Dict<V>,
        own: &'t mut State,
        cx: &Cx<'t>,
    ) -> Turn<'t> {
        let now = cx.now();
        let Entries::Members(slab, _) = &mut dict.entries else {
            unreachable!("nothing replaces the result of a `map`");
        };
        Turn {
            walk: cx.walk,
            now,
            host,
            splits: self.template.splits(&host, now),
            keys: &mut dict.keys,
            slab,
            own,
            given: cx.given(),
        }
    }

    /// One entry of the host in the walk of the graph around.
    fn run<'p>(&self, frame: FrameMut<'_>, readers: &'p [u32], cx: &mut Cx<'_>) -> Flow<'p> {
        let now = cx.now();
        let (host, Node { out, own }) = frame.split(self.at);
        own.wakes.before(now);
        let mut out = Out::new(out, now);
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
            own.raise();
            own.wakes = Wakes::new();
        }
        let news = if std::mem::take(&mut own.changed) && own.begun {
            out.settle()
        } else {
            News::None
        };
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

impl<V: Stored> Called for Host<V> {
    fn call<'p>(&'p self, readers: &'p [u32], job: Job<'_, '_>) -> Flow<'p> {
        match job {
            Job::Init(start) => {
                start.make(self.at, Self::node(&self.template.plan.layout, self.result))
            }
            // Its members start in its turns.
            Job::Start(..) => {}
            Job::Run(frame, cx) => return self.run(frame, readers, cx),
            Job::Stop(frame, cx) => {
                let (host, Node { out, own }) = frame.split(self.at);
                let mut turn = self.turn(host, out.inside_mut(), own, cx);
                if let Err(failure) = self.template.stop(&mut turn) {
                    return Flow::Fail(failure);
                }
            }
            Job::Find(frame, hint, found) => {
                *found = frame.split(self.at).1.own.wakes.find(hint);
            }
            Job::Describe(node) => *node = Some(self.template.desc),
        }
        Flow::Idle
    }
}

#[cfg(test)]
mod tests;
