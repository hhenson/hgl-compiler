//! What only the engine's own tests can see of a `map`: walks that are left in
//! the middle, a member that starts in the middle of a turn, and how much work a
//! turn is. What a program sees is in `tests/graph/maps.rs`.

use std::ops::Deref;

use crate::common::keyed::{checked, every_key, moving, one_key};
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{
    Finds, Hooked, Later, MAP, Pair, SMALL, Sampled, Shown, Silent, Size, dict, hooked, over,
    random, random_nested, said, value,
};
use crate::trial::{self, Counts, drive_working};
use crate::{Dict, In, Join, Wiring, Work};

mod activity;
mod given;
mod refs;
mod replacement;
mod waits;

/// One node in so many waits, whatever graph it is in.
const WAITS: &[u64] = if cfg!(miri) { &[3] } else { &[2, 3, 7] };

/// Runs `run` while nodes wait at random, wherever they are. What it checks must
/// come out the same.
fn with_waits(seed: u64, mut run: impl FnMut()) {
    for &nodes in WAITS {
        let _waits = trial::wait_one_in(Some(nodes), seed);
        run();
    }
}

/// Run each named case in table order for every seed.
fn named_cases(cases: &[(&str, fn())]) {
    let seeds = if cfg!(miri) { 1 } else { 50 };
    for seed in 0..seeds {
        for (name, runs) in cases {
            println!("{name} with seed {seed}");
            with_waits(seed, runs);
        }
    }
}

/// Each of four tests runs a consecutive group of seeds for its model.
fn random_cases<T>(part: u64, model: fn(u64, i64) -> T) {
    let (seeds, steps) = if cfg!(miri) { (1, 15) } else { (5, 1500) };
    for seed in 100 + part * seeds..100 + (part + 1) * seeds {
        with_waits(seed, || {
            model(seed, steps);
        });
    }
}

#[test]
fn waits_do_not_change_the_small_programs() {
    named_cases(&SMALL);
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
        let _generations = trial::allow_generations(last);
        for seed in 0..seeds {
            random(seed, steps);
            random_nested(seed, steps);
        }
    }
}

/// The number of a member names no other one, whatever became of its slot.
#[test]
fn no_two_members_have_the_same_number() {
    let steps = if cfg!(miri) { 20 } else { 500 };
    for last in [1, 3, u32::MAX] {
        let _generations = trial::allow_generations(last);
        trial::numbers();
        random(1, steps);
        let mut numbers = trial::numbers();
        let all = numbers.len();
        numbers.sort_unstable();
        numbers.dedup();
        assert!(all > 5 && numbers.len() == all, "{all} members");
    }
}

/// What the walks of one cycle did: the work that the run counted, and what only a trial
/// counts.
#[derive(Clone, Copy, Debug)]
struct Cycle {
    members: usize,
    nodes: usize,
    filtered: usize,
    trial: Counts,
}

/// Rust looks for a field that a `Cycle` has not, such as `told`, in what this gives.
impl Deref for Cycle {
    type Target = Counts;

    fn deref(&self) -> &Counts {
        &self.trial
    }
}

/// Runs a graph to its end, and gives for each cycle the change of its result, if
/// it had one, with what the walks did. `before` is called before each cycle, with its time.
fn counted<T: Shown>(wiring: Wiring, mut before: impl FnMut(i64)) -> Vec<(String, Cycle)> {
    let mut cycles = Vec::new();
    let mut sofar = Work::default();
    let begins = |time| {
        before(time);
        trial::counts();
    };
    let ended = drive_working(wiring, begins, |work, _, result: In<'_, T>| {
        let counts = Cycle {
            members: (work.members_visited - sofar.members_visited) as usize,
            nodes: (work.evaluated - sofar.evaluated) as usize,
            filtered: (work.filtered - sofar.filtered) as usize,
            trial: trial::counts(),
        };
        sofar = work;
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
        let _waits = trial::wait_one_in(Some(3), seed);
        let cycles = counted::<Dict<i64, i64>>(wiring, |time| {
            if time == 2 {
                trial::start_members(1, &more);
            }
        });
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
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, _| inner.key::<i64>());
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |time| {
        if time == 2 {
            trial::start_members(0, &[7]);
        }
    });
    let texts: Vec<_> = cycles.iter().map(|(text, _)| text.as_str()).collect();
    assert_eq!(texts, ["{1: 1}", ""]);
    assert_eq!(cycles[1].1.members, 1);
}

/// TIME-3: what only passive inputs of the members read does not wake the host.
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
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
    // The source alone.
    assert_eq!(cycles[1].1.nodes, 1);
}

/// How many keys the next two tests have.
const MANY: i64 = if cfg!(miri) { 10 } else { 1000 };

/// Where one key changes, no other member is looked at because of a value from
/// outside that only passive inputs read (TIME-3).
#[test]
fn a_passive_connection_from_outside_is_told_to_no_member() {
    let mut wiring = Wiring::new();
    let all = (0..MANY).map(|key| Set(key, 1)).collect();
    let d = vec![(1, all), (2, vec![Set(3, 2)]), (3, vec![Set(3, 3)])];
    let d = dict(&mut wiring, d);
    let passive = value(&mut wiring, vec![(1, 10), (2, 20)]);
    let active = value(&mut wiring, vec![(1, 0), (3, 0)]);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let (passive, active) = (inner.outer(passive), inner.outer(active));
        let sum = inner.node::<Sampled>((), (v, passive));
        inner.node::<Pair>((), (sum, active))
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
    assert_eq!(cycles[1].0, "{3: 2200}");
    assert_eq!((cycles[1].1.members, cycles[1].1.told), (1, 0));
    // One that an active input reads is told to all.
    assert_eq!(cycles[2].1.told, MANY as usize);
}

/// The same of a dictionary from outside that the members read as a whole, where
/// a key without a value comes: only a `map` over it would hear that (MAP-10).
#[test]
fn a_key_without_a_value_from_outside_is_told_to_no_member() {
    let mut wiring = Wiring::new();
    let all = (0..MANY).map(|key| Set(key, 1)).collect();
    let d = dict(&mut wiring, vec![(1, all), (2, vec![Set(3, 2)])]);
    let other = dict(
        &mut wiring,
        vec![(1, vec![Set(1, 20)]), (2, vec![Set(2, 5)])],
    );
    let other = wiring.map(MAP, Join::Inner, (other,), |inner, (v,)| {
        inner.node::<Silent>((), (v,))
    });
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let other = inner.outer(other);
        inner.node::<Size>((), (v, other))
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
    // It sees the key all the same.
    assert_eq!(cycles[1].0, "{3: 22}");
    assert_eq!(cycles[1].1.told, 0);
}

/// CRUN-4, MAP-10. Retiring later wakes must not build up work behind the
/// earliest member wake (DESIGN §2).
#[test]
fn bounded_member_timer_retirement() {
    let n = if cfg!(miri) { 10 } else { 1000 };
    let mut wiring = Wiring::new();
    let mut changes = vec![(0, vec![Set(1, 3 * n)])];
    for tick in 1..=n {
        let start = 2 * tick - 1;
        changes.push((start, vec![Set(2, 4 * n - start)]));
        changes.push((start + 1, vec![Remove(2)]));
    }
    changes.push((2 * n + 1, vec![Remove(1)]));
    let d = dict(&mut wiring, changes);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (delay,)| {
        inner.node::<crate::common::timed::Asks>((), (delay,))
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
    assert_eq!(cycles.len() as i64, 2 * n + 2);
    assert_eq!(cycles[0].1.member_hints, 1);
    let (pairs, final_cycles) = cycles[1..].as_chunks::<2>();
    for pair in pairs {
        assert_eq!(pair[0].1.member_hints, 2);
        assert_eq!(pair[1].1.member_hints, 1);
        assert_eq!(pair[1].1.hint_lookups, 1);
    }
    let [(_, final_cycle)] = final_cycles else {
        panic!("expected one final removal cycle");
    };
    assert_eq!((final_cycle.member_hints, final_cycle.hint_lookups), (0, 0));
}

/// A key whose member stopped gets another one in the same turn, as a `mesh` may
/// ask (#3022). It takes another slot: it has a number of its own, its wake
/// comes, and that of the old member does not.
#[test]
fn a_member_starts_in_the_turn_in_which_one_of_its_key_stopped() {
    for last in [1, u32::MAX] {
        let _generations = trial::allow_generations(last);
        let mut wiring = Wiring::new();
        let d = dict(
            &mut wiring,
            vec![
                (1, vec![Set(1, 1), Set(2, 2)]),
                (3, vec![Remove(1)]),
                (9, vec![Set(3, 3)]),
            ],
        );
        let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            let key = inner.key();
            inner.node::<Later>((), (key, v))
        });
        wiring.result(made);
        said();
        trial::numbers();
        let mut woke = Vec::new();
        let mut cycles = counted::<Dict<i64, i64>>(wiring, |time| {
            woke.extend(said().into_iter().map(|told| (told, time)));
            if time == 3 {
                trial::start_members(0, &[1]);
            }
        });
        // What was told in a cycle is read before the next one.
        let expected = [
            ("stop 1", 4),
            ("woke 2: 2 3 ago", 6),
            // The entry left before it started, so it lost none.
            ("woke 1: -", 9),
        ];
        let expected = expected.map(|(told, time)| (told.to_owned(), time));
        assert_eq!(woke, expected);
        let mut rest = said();
        rest.sort_unstable();
        assert_eq!(rest, ["stop 1", "stop 2", "stop 3", "woke 3: 3 3 ago"]);
        // It is no key of the result.
        assert!(cycles.remove(1).0.ends_with("{} -1"));
        let mut numbers = trial::numbers();
        assert_eq!(numbers.len(), 4);
        numbers.sort_unstable();
        numbers.dedup();
        assert_eq!(numbers.len(), 4, "two members have one number");
    }
}

/// A `map` whose members have a `stop` only in nodes that nothing uses has none.
#[test]
fn an_unused_stop_in_a_member_is_none() {
    for (used, stops) in [(false, 0), (true, 1)] {
        let mut wiring = Wiring::new();
        let d = dict(&mut wiring, vec![]);
        let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            let key = inner.key();
            let hooked = inner.node::<Hooked>((), (key, v, v));
            if used { hooked } else { key }
        });
        wiring.result(made);
        assert_eq!(wiring.plan().stops.len(), stops);
    }
    let none = over::<Silent>(vec![]).plan();
    assert_eq!(none.stops.len(), 0);
}

/// A key that gets another slot takes along what the host knows of its entries:
/// that they have a value, which the member finds lost when they leave.
#[test]
fn a_key_with_another_slot_keeps_what_is_known_of_it() {
    // Each slot has one member.
    let _generations = trial::allow_generations(0);
    let mut wiring = Wiring::new();
    let a = vec![
        (1, vec![Set(1, 1)]),
        (2, vec![Remove(1)]),
        (3, vec![Set(1, 2)]),
        (4, vec![Remove(1)]),
    ];
    // It keeps the slot while `a` has not the key.
    let b = vec![(1, vec![Set(1, 3)])];
    let (a, b) = (dict(&mut wiring, a), dict(&mut wiring, b));
    let made = wiring.map(MAP, Join::Inner, (a, b), |inner, (a, b)| {
        let key = inner.key();
        inner.node::<Finds>((), (key, a, b, b))
    });
    wiring.result(made);
    said();
    trial::numbers();
    counted::<Dict<i64, i64>>(wiring, |_| {});
    let slots = trial::numbers().into_iter().map(super::slot_of);
    assert_eq!(slots.collect::<Vec<_>>(), [0, 1]);
    let expected = [
        "run 1: 1 0 ago new, 3 0 ago new, 3 0 ago new",
        "stop 1: - lost, 3 1 ago, 3 1 ago",
        "run 1: 2 0 ago new, 3 0 ago new, 3 0 ago new",
        "stop 1: - lost, 3 1 ago, 3 1 ago",
    ];
    assert_eq!(said(), expected);
}
