//! What only the engine's own tests can see of a `map`: walks that are left in
//! the middle, a member that starts in the middle of a turn, and how much work a
//! turn is. What a program sees is in `tests/graph/maps.rs`.

use crate::common::keyed::{checked, every_key, moving, one_key};
use crate::common::members::Act::Set;
use crate::common::members::{
    MAP, SMALL, Sampled, Shown, dict, drive, hooked, random, random_nested, said, value,
};
use crate::trial::{self, Counts};
use crate::{Dict, In, Join, Wiring};

/// One node in so many waits, whatever graph it is in.
const WAITS: &[u64] = if cfg!(miri) { &[3] } else { &[2, 3, 7] };

/// Runs `run` while nodes wait at random, wherever they are. What it checks must
/// come out the same.
fn with_waits(seed: u64, mut run: impl FnMut()) {
    for &nodes in WAITS {
        trial::wait_one_in(Some(nodes), seed);
        run();
    }
    trial::wait_one_in(None, 0);
}

#[test]
fn waits_do_not_change_the_small_programs() {
    let seeds = if cfg!(miri) { 1 } else { 50 };
    for seed in 0..seeds {
        for (name, runs) in SMALL {
            println!("{name} with seed {seed}");
            with_waits(seed, runs);
        }
    }
}

/// How many seeds, and how many cycles of each.
const RUNS: (u64, i64) = if cfg!(miri) { (2, 20) } else { (40, 2000) };

#[test]
fn waits_do_not_change_random_members() {
    (0..RUNS.0).for_each(|seed| with_waits(seed, || random(seed, RUNS.1)));
}

/// These take the longest, so four tests share the seeds.
fn nested(part: u64) {
    let seeds = (0..RUNS.0).filter(|seed| seed % 4 == part);
    seeds.for_each(|seed| with_waits(seed, || random_nested(seed, RUNS.1)));
}

#[test]
fn waits_do_not_change_random_members_of_members_0() {
    nested(0);
}

#[test]
fn waits_do_not_change_random_members_of_members_1() {
    nested(1);
}

#[test]
fn waits_do_not_change_random_members_of_members_2() {
    nested(2);
}

#[test]
fn waits_do_not_change_random_members_of_members_3() {
    nested(3);
}

/// A slot that had all its members goes to no other key, and its key gets
/// another slot. No program can see it.
#[test]
fn a_slot_has_so_many_members_and_no_more() {
    let (seeds, steps, lasts) = if cfg!(miri) {
        (1, 12, &[1][..])
    } else {
        (10, 500, &[1, 3][..])
    };
    for &last in lasts {
        trial::allow_generations(last);
        for seed in 0..seeds {
            random(seed, steps);
            random_nested(seed, steps);
        }
    }
    trial::allow_generations(u32::MAX);
}

/// The number of a member names no other one, whatever became of its slot.
#[test]
fn no_two_members_have_the_same_number() {
    let steps = if cfg!(miri) { 20 } else { 500 };
    for last in [1, 3, u32::MAX] {
        trial::allow_generations(last);
        trial::numbers();
        random(1, steps);
        let mut numbers = trial::numbers();
        let all = numbers.len();
        numbers.sort_unstable();
        numbers.dedup();
        assert!(all > 5 && numbers.len() == all, "{all} members");
    }
    trial::allow_generations(u32::MAX);
}

/// Runs a graph to its end, and gives for each cycle the change of its result, if
/// it had one, with what the walks did. `before` is called before each cycle, with its time.
fn counted<T: Shown>(wiring: Wiring, mut before: impl FnMut(i64)) -> Vec<(String, Counts)> {
    let mut cycles = Vec::new();
    let begins = |time| {
        before(time);
        trial::counts();
    };
    let ended = drive(wiring, begins, |_, result: In<'_, T>| {
        let counts = trial::counts();
        let ticked = result.modified() || result.lost();
        let text = if ticked {
            T::change(result)
        } else {
            String::new()
        };
        cycles.push((text, counts));
    });
    assert_eq!(ended, Ok(()));
    cycles
}

/// A member can start while another one is in the middle of its walk, and with it
/// many more, so that the slab grows. It is no key of the result, and lives until
/// the end. A `mesh` will do so (#3022).
#[test]
fn members_start_in_the_middle_of_a_walk() {
    let more: Vec<i64> = (100..if cfg!(miri) { 110 } else { 300 }).collect();
    let mut waited = 0;
    for seed in 0..if cfg!(miri) { 6 } else { 20 } {
        let d = vec![
            (1, vec![Set(1, 1), Set(2, 2)]),
            (2, vec![Set(1, 3), Set(2, 4)]),
        ];
        let wiring = hooked(d, vec![(1, 0), (3, 5)]);
        said();
        trial::wait_one_in(Some(3), seed);
        let cycles = counted::<Dict<i64>>(wiring, |time| {
            if time == 2 {
                trial::start_members(1, &more);
            }
        });
        trial::wait_one_in(None, 0);
        let texts: Vec<_> = cycles.iter().map(|(text, _)| text.as_str()).collect();
        assert_eq!(
            texts,
            ["{1: 101, 2: 201}", "{1: 302, 2: 402}", "{1: 353, 2: 453}"]
        );
        // Each is walked once, and once more for each time that it waited.
        let members = 2 + more.len();
        assert!(cycles[1].1.members >= members && cycles[2].1.members >= members);
        waited += usize::from(cycles[1].1.members > members);
        let mut told = said();
        told.retain(|told| told.starts_with("stop"));
        assert_eq!(told.len(), members);
        for key in &more {
            assert!(told.contains(&format!("stop {key} after 0 with None")));
        }
    }
    assert!(waited > 0, "no member waited");
}

/// The nodes around the `map` of [`checked`]: two sources, it and the check.
const AROUND: usize = 4;

/// The members that are due are walked, and in them the three nodes that are.
/// Nothing else is.
#[test]
fn a_turn_walks_what_is_due_and_nothing_else() {
    for keys in if cfg!(miri) { [1, 3, 5] } else { [1, 5, 70] } {
        for (load, due) in [
            (one_key(4, keys), 1),
            (every_key(4, keys), keys as usize),
            (moving(4, keys), 1),
        ] {
            let cycles = counted::<i64>(checked(load, true), |_| {});
            assert_eq!(cycles.len(), 4);
            for (_, counts) in &cycles[1..] {
                assert_eq!(counts.members, due);
                assert_eq!(counts.nodes, AROUND + 3 * due);
            }
        }
    }
}

/// The work of one key that changes is the same among many, but for one level
/// of words: one word more to add a member, one to find it and one to take it.
#[test]
fn one_key_is_the_same_work_among_many() {
    let sizes = if cfg!(miri) {
        [3, 70]
    } else {
        [10_000, 1_000_000]
    };
    let [few, many] = sizes.map(|keys| {
        let cycles = counted::<i64>(checked(one_key(3, keys), true), |_| {});
        cycles[1].1
    });
    println!("{few:?} and {many:?}");
    assert_eq!((few.members, few.nodes), (many.members, many.nodes));
    assert!((1..=3).contains(&(many.words - few.words)));
}

/// A member that starts in the middle of a turn is no key of the result. What
/// it gives is no tick of it.
#[test]
fn a_member_with_no_key_is_not_in_the_result() {
    let mut wiring = Wiring::new();
    let d = vec![(1, vec![Set(1, 1)]), (2, vec![Set(1, 2)])];
    let d = dict(&mut wiring, d);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, _| inner.key());
    wiring.result(made);
    let cycles = counted::<Dict<i64>>(wiring, |time| {
        if time == 2 {
            trial::start_members(0, &[7]);
        }
    });
    let texts: Vec<_> = cycles.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(texts, ["{1: 1}", ""]);
    assert_eq!(cycles[1].1.members, 1);
}

/// END-11: what only passive inputs of the members read does not wake the host.
#[test]
fn a_passive_connection_from_outside_wakes_no_host() {
    let mut wiring = Wiring::new();
    let d = dict(&mut wiring, vec![(1, vec![Set(1, 1)])]);
    let base = value(&mut wiring, vec![(1, 10), (2, 20)]);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let base = inner.outer(base);
        inner.node::<Sampled>((), (v, base))
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64>>(wiring, |_| {});
    // The source alone.
    assert_eq!(cycles[1].1.nodes, 1);
}
