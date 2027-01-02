//! What only the engine's own tests do to a walk: they count its steps, let any
//! node wait, and start a member or wake one in the middle of a turn.
//!
//! No node waits yet, as no graph's members read each other (#3022). A host
//! must be able to be left and entered again all the same, and without a trial
//! that would be a guess.

use std::cell::{Cell, RefCell};
use std::thread::LocalKey;

use crate::common::START;
use crate::common::members::drive_seeing;
use crate::piece::NodeDesc;
use crate::sched::InstanceId;
use crate::{Bounds, Driver, FOREVER, Failures, Given, In, Shared, Stored, Time, Wiring, Work};

/// What the walks of this thread did, beside the work that each run counts
/// ([`Work`](crate::Work)).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// Words of the due sets that were looked at.
    pub(crate) words: usize,
    /// Nonzero due words at entry to teardown and words changed by it.
    pub(crate) pending_words: usize,
    pub(crate) cleared_words: usize,
    /// Individual due word accesses during teardown, excluding gathering.
    pub(crate) end_accesses: usize,
    /// Slots that a host went through to tell its members of a value from
    /// outside that they read as a whole.
    pub(crate) told: usize,
    /// Nodes that were asked what woke them: see [`was_woken`].
    pub(crate) asked: usize,
    /// Candidate translation entries retained in the plan (TIME-10).
    pub(crate) translations: usize,
    /// Runs of the resolver of a reference.
    pub(crate) resolved: usize,
    /// Entries that the schedulers read of their pending wakes.
    pub(crate) wakes: usize,
    /// Peak number of member hints retained at a host's finish.
    pub(crate) member_hints: usize,
    /// Member hint lookups at a host's finish.
    pub(crate) hint_lookups: usize,
    /// Entries of the tables' lists of touched slots that were visited.
    pub(crate) touches: usize,
    /// Slots of sets and dictionaries that a walk over a whole one gave.
    pub(crate) walked: usize,
    /// What was done for a mesh: a value to keep, a journal that was lent, an ask
    /// or its end, and each step to a selection that is woken.
    pub(crate) mesh: usize,
    /// Steps to find the slots of members on the way to a selection: blocks that were
    /// listed and lookups in the list.
    pub(crate) probes: usize,
    /// Leaves of a result that a graph was asked for as a `capture` failed.
    pub(crate) reached: usize,
}

thread_local! {
    static WATCH_END: Cell<bool> = const { Cell::new(false) };
    static COUNTS: Cell<Counts> = const {
        Cell::new(Counts {
            words: 0, asked: 0, told: 0, translations: 0, resolved: 0, wakes: 0,
            member_hints: 0, hint_lookups: 0, touches: 0, walked: 0, mesh: 0, probes: 0,
            reached: 0,
            pending_words: 0, cleared_words: 0, end_accesses: 0,
        })
    };
    /// See [`wants`].
    static WANTS: Cell<isize> = const { Cell::new(0) };
    /// See [`blocks`].
    static BLOCKS: Cell<isize> = const { Cell::new(0) };
    /// The state of the random numbers, and one of how many nodes waits.
    static WAITS: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
    /// See [`last_generation`].
    static LAST: Cell<u32> = const { Cell::new(u32::MAX) };
    /// See [`max_slots`].
    static MAX_SLOTS: Cell<u32> = const { Cell::new(u32::MAX) };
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

/// Asks a node that is due what a node that switches its inputs asks: whether one that
/// is not passive has news, or its timer is due. For one that switches none the answer
/// is yes, as it would not be due otherwise. So each kind of input whose news the
/// filter does not know is found here. A node that only asks for its activity switches
/// none. One that the test woke itself (`by_hand`) has no news, and is not asked.
pub(crate) fn was_woken(
    by_hand: bool,
    node: &NodeDesc,
    switches: bool,
    woke: impl FnOnce() -> bool,
) {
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

/// Counts blocks of slabs that were listed for the way to a selection, or no longer are.
pub(crate) fn blocks(by: isize) {
    BLOCKS.set(BLOCKS.get() + by);
}

/// How many blocks the hosts of this thread have listed.
pub(crate) fn listed() -> isize {
    BLOCKS.get()
}

/// Restores the enclosing trial on this thread, also during unwinding.
/// A borrowed Cell in the marker keeps the guard from crossing threads.
#[must_use = "keep the guard for the duration of the trial"]
pub(crate) struct Restore<T: Copy + 'static> {
    key: &'static LocalKey<Cell<T>>,
    previous: T,
    thread: std::marker::PhantomData<&'static Cell<T>>,
}

impl<T: Copy> Restore<T> {
    fn set(key: &'static LocalKey<Cell<T>>, value: T) -> Self {
        Self {
            key,
            previous: key.replace(value),
            thread: std::marker::PhantomData,
        }
    }
}

impl<T: Copy> Drop for Restore<T> {
    fn drop(&mut self) {
        self.key.set(self.previous);
    }
}

/// Compare the actual words across teardown. A slice fill bypasses
/// due::word, so its writes must also be visible to the count gate.
pub(crate) fn watch_end() -> Restore<bool> {
    Restore::set(&WATCH_END, true)
}

pub(crate) fn before_end(words: &[u64]) -> Option<(usize, Vec<u64>)> {
    WATCH_END
        .get()
        .then(|| (COUNTS.get().words, words.to_vec()))
}

pub(crate) fn after_end((accesses, before): (usize, Vec<u64>), words: &[u64]) {
    count(|counts| {
        counts.end_accesses += counts.words - accesses;
        counts.pending_words += before.iter().filter(|&&word| word != 0).count();
        counts.cleared_words += before.iter().zip(words).filter(|(a, b)| a != b).count();
    });
}

/// For this trial, one node in so many waits before it is evaluated, or none.
pub(crate) fn wait_one_in(nodes: Option<u64>, seed: u64) -> Restore<Option<(u64, u64)>> {
    Restore::set(&WAITS, nodes.map(|nodes| (seed | 1, nodes)))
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

/// For this trial, a slot has at most so many members.
pub(crate) fn allow_generations(last: u32) -> Restore<u32> {
    Restore::set(&LAST, last)
}

/// How many slots a table may hold: as many as fit below [`LEFT`](crate::outer::LEFT), or
/// fewer where [`allow_slots`] says so.
pub(crate) fn max_slots() -> u32 {
    MAX_SLOTS.get()
}

/// For this trial, a table holds at most so many slots.
pub(crate) fn allow_slots(limit: u32) -> Restore<u32> {
    Restore::set(&MAX_SLOTS, limit)
}

/// Notes the number of a member that starts.
pub(crate) fn starts(number: InstanceId) {
    NUMBERS.with_borrow_mut(|numbers| numbers.push(number));
}

/// The numbers of the members that started since the last call.
pub(crate) fn numbers() -> Vec<InstanceId> {
    NUMBERS.take()
}

/// Runs a graph to its end as [`drive`](crate::common::members::drive) does. `after` has the
/// work of the run so far as well.
pub(crate) fn drive_working<T: Stored>(
    wiring: Wiring,
    before: impl FnMut(Time),
    mut after: impl FnMut(Work, Time, In<'_, T>),
) -> Result<(), Failures> {
    let bounds = Bounds {
        start: START,
        end: FOREVER,
    };
    let given = Given::simulation();
    let after =
        |shared: &Shared, time, result: In<'_, T>| after(shared.state.work.get(), time, result);
    drive_seeing(bounds, Driver::Simulation, given, wiring, before, after)
}

mod tests {
    use std::sync::Arc;

    use crate::common::given::WritesOnUpdate;
    use crate::common::members::Act::Set;
    use crate::common::members::{MAP, dict};
    use crate::common::{Alone, Ticks, chained};
    use crate::{FOREVER, Instance, Join, Sched, Wiring};

    /// The first instances of two runs have one number. A wake by hand in one of them is
    /// kept while the other starts and runs, and excuses no node of that one.
    #[test]
    fn a_wake_by_hand_is_of_its_run() {
        let mut wiring = Wiring::new();
        let source = wiring.node::<Ticks>(9, ());
        let last = chained(&mut wiring, source, 3);
        wiring.result(last);
        let plan = Arc::new(wiring.plan());
        let (source, last) = (source.node(), last.node());
        let start = || {
            let mut sched = Sched::new(5, FOREVER);
            let made = Instance::start(&plan, 5, &mut sched);
            (made.expect("it starts"), sched)
        };

        let (mut first, mut of_first) = start();
        first.wake(source);
        let (mut second, mut of_second) = start();
        assert_eq!(first.id(), second.id());
        second.wake(source);
        second.cycle(6, &mut of_second).expect("the test woke it");
        first.cycle(6, &mut of_first).expect("the test woke it");

        first.wake(last);
        second.add_due(plan.seq(last).expect("it is used"));
        let failure = second.cycle(7, &mut of_second);
        let said = failure.expect_err("nothing woke it").panic;
        assert_eq!(said.as_deref(), Some("nothing woke `step`"));
        first.cycle(7, &mut of_first).expect("the test woke it");
    }

    /// The members of a `map` have numbers of their own, and the second has that of the
    /// first instance of a run. It runs before `last`, and has a node with the `seq` of
    /// that.
    #[test]
    fn a_wake_by_hand_is_of_no_member() {
        let mut wiring = Wiring::new();
        let acts = vec![Set(0, 1), Set(1, 2), Set(2, 3)];
        let who = dict(&mut wiring, vec![(0, acts)]);
        let made = wiring.map(MAP, Join::Inner, (who,), |inner, (x,)| {
            chained(inner, x, 20)
        });
        wiring.result(made);
        let source = wiring.node::<Ticks>(9, ());
        let last = chained(&mut wiring, source, 6);
        wiring.node::<WritesOnUpdate>((), (last,));
        let mut run = Alone::start(&Arc::new(wiring.plan()), 5).expect("it starts");
        run.wake(who.node());
        run.wake(last.node());
        run.cycle(5).expect("the test woke both");
    }

    /// Restore both controls after a panic and after normal return,
    /// including the exact position of the random stream.
    #[test]
    fn trial_settings_survive_unwinding() {
        use super::{WAITS, allow_generations, last_generation, wait_one_in, waits};

        let settings = || (WAITS.get(), last_generation());
        let original = settings();
        {
            let _waits = wait_one_in(Some(3), 5);
            let _last = allow_generations(7);
            waits();
            let outer = settings();
            let failed = std::panic::catch_unwind(|| {
                let _waits = wait_one_in(Some(2), 11);
                let _last = allow_generations(1);
                waits();
                panic!("end the inner trial");
            });
            assert!(failed.is_err());
            assert_eq!(settings(), outer);
        }
        assert_eq!(settings(), original);
    }
}
