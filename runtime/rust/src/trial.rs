//! What only the engine's own tests do to a walk: they count its steps, let any
//! node wait, and start a member or wake one in the middle of a turn.
//!
//! No node waits yet, as no graph's members read each other (#3022). A host
//! must be able to be left and entered again all the same, and without a trial
//! that would be a guess.

use std::cell::{Cell, RefCell};

use crate::piece::NodeDesc;
use crate::sched::InstanceId;

/// What the walks of this thread did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// Words of the due sets that were looked at.
    pub(crate) words: usize,
    /// Members that were walked.
    pub(crate) members: usize,
    /// Nodes that were evaluated.
    pub(crate) nodes: usize,
    /// Slots that a host went through to tell its members of a value from
    /// outside that they read as a whole.
    pub(crate) told: usize,
    /// Nodes whose body did not run, as only a passive input had news.
    pub(crate) filtered: usize,
    /// Nodes that were asked what woke them: see [`was_woken`].
    pub(crate) asked: usize,
    /// Runs of the resolver of a reference.
    pub(crate) resolved: usize,
    /// Entries that the schedulers read of their pending wakes.
    pub(crate) wakes: usize,
}

thread_local! {
    static COUNTS: Cell<Counts> = const {
        Cell::new(Counts {
            words: 0, members: 0, nodes: 0, filtered: 0, asked: 0, told: 0, resolved: 0, wakes: 0,
        })
    };
    /// The nodes that a test woke itself, and that did not run since: see
    /// [`wakes_by_hand`].
    static BY_HAND: RefCell<Vec<(InstanceId, u32)>> = const { RefCell::new(Vec::new()) };
    /// See [`wants`].
    static WANTS: Cell<isize> = const { Cell::new(0) };
    /// The state of the random numbers, and one of how many nodes waits.
    static WAITS: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
    /// See [`last_generation`].
    static LAST: Cell<u32> = const { Cell::new(u32::MAX) };
    static NUMBERS: RefCell<Vec<InstanceId>> = const { RefCell::new(Vec::new()) };
    static STARTS: RefCell<(usize, Vec<i64>)> = const { RefCell::new((0, Vec::new())) };
    static WAKES: RefCell<(usize, Vec<i64>)> = const { RefCell::new((0, Vec::new())) };
}

pub(crate) fn count(add: impl FnOnce(&mut Counts)) {
    let mut counts = COUNTS.get();
    add(&mut counts);
    COUNTS.set(counts);
}

/// What was counted since the last call.
pub(crate) fn counts() -> Counts {
    COUNTS.take()
}

/// Notes that the test itself wakes a node: that wake has no news. The next evaluation
/// of the node is the one that is not asked.
pub(crate) fn wakes_by_hand(instance: InstanceId, node: u32) {
    BY_HAND.with_borrow_mut(|woken| woken.push((instance, node)));
}

/// An instance starts. Another run may have had one with its number.
pub(crate) fn forgets_wakes_by_hand(instance: InstanceId) {
    BY_HAND.with_borrow_mut(|woken| woken.retain(|(of, _)| *of != instance));
}

/// Asks a node that is due what a node that switches its inputs asks: whether one that
/// is not passive has news, or its timer is due. For one that switches none the answer
/// is yes, as it would not be due otherwise. So each kind of input whose news the
/// filter does not know is found here. A node that only asks for its activity switches
/// none.
pub(crate) fn was_woken(
    at: Option<(InstanceId, u32)>,
    node: &NodeDesc,
    switches: bool,
    woke: impl FnOnce() -> bool,
) {
    let by_hand = BY_HAND.with_borrow_mut(|woken| {
        let before = woken.len();
        woken.retain(|woken| Some(*woken) != at);
        woken.len() < before
    });
    if by_hand {
        return;
    }
    count(|counts| counts.asked += 1);
    let woke = woke();
    assert!(woke || switches, "nothing woke `{}`", node.name);
}

/// Counts wants that came, or went.
pub(crate) fn wants(by: isize) {
    WANTS.set(WANTS.get() + by);
}

/// How many wants the hosts of this thread have.
pub(crate) fn wanted() -> isize {
    WANTS.get()
}

/// From now on, one node in so many waits before it is evaluated, or none.
pub(crate) fn wait_one_in(nodes: Option<u64>, seed: u64) {
    WAITS.set(nodes.map(|nodes| (seed | 1, nodes)));
}

/// Whether the next node waits.
pub(crate) fn waits() -> bool {
    let Some((mut state, nodes)) = WAITS.get() else {
        return false;
    };
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    WAITS.set(Some((state, nodes)));
    state.is_multiple_of(nodes)
}

/// Hosts take so many members, and before the one after that the host at hand
/// starts one more for each of these keys.
pub(crate) fn start_members(after: usize, keys: &[i64]) {
    STARTS.set((after, keys.to_vec()));
}

/// The keys of those members, once it is time.
pub(crate) fn members_to_start() -> Vec<i64> {
    STARTS.with_borrow_mut(due)
}

/// In the same way, the host at hand wakes whoever wants these keys of its first
/// dictionary that is read by key.
pub(crate) fn wake_wanting(after: usize, keys: &[i64]) {
    WAKES.set((after, keys.to_vec()));
}

/// These keys, once it is time.
pub(crate) fn keys_to_wake() -> Vec<i64> {
    WAKES.with_borrow_mut(due)
}

/// Counts down, and then gives the keys.
fn due((after, keys): &mut (usize, Vec<i64>)) -> Vec<i64> {
    if *after == 0 {
        return std::mem::take(keys);
    }
    *after -= 1;
    Vec::new()
}

/// How many members or entries a slot may have: as many as there are numbers, or fewer
/// where [`allow_generations`] says so.
pub(crate) fn last_generation() -> u32 {
    LAST.get()
}

/// From now on, a slot has at most so many members.
pub(crate) fn allow_generations(last: u32) {
    LAST.set(last);
}

/// Notes the number of a member that starts.
pub(crate) fn starts(number: InstanceId) {
    NUMBERS.with_borrow_mut(|numbers| numbers.push(number));
}

/// The numbers of the members that started since the last call.
pub(crate) fn numbers() -> Vec<InstanceId> {
    NUMBERS.take()
}
