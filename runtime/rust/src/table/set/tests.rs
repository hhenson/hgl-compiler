//! Rust engine set checks against the core traces and a slot-free model.
//! A replica receives only publications and losses, never a whole snapshot.

use super::KeyChange::{Added, Removed};
use super::*;
use crate::common::members::Random;
use std::collections::BTreeSet;

type Members = BTreeSet<i64>;

/// Apply once by key. Repeated, spurious and cancelling changes all fail.
fn replay<'a>(held: &mut Members, changes: impl Iterator<Item = KeyChange<'a, i64>>) {
    let mut seen = Members::new();
    for change in changes {
        match change {
            Added(&key) => assert!(seen.insert(key) && held.insert(key)),
            Removed(&key) => assert!(seen.insert(key) && held.remove(&key)),
        }
    }
}

/// TIME-7. Core collection_ticks.hgl, a_whole_set_replaces_the_previous_members.
/// The third cycle has no writer. The old delta must already be invisible.
#[test]
fn adjacent_members() {
    let mut set = Set::<i64>::default();
    let mut replica = Members::new();
    let mut sums = Vec::new();
    for (now, first, held) in [
        (1, Some(1), [1, 2]),
        (2, Some(2), [2, 3]),
        (3, None, [2, 3]),
        (4, Some(4), [4, 5]),
    ] {
        if let Some(first) = first {
            set.begin(now);
            set.replace([first, first + 1]).unwrap();
            assert!(set.finish());
        }
        let keys = set.keys(now);
        for key in 1..=5 {
            assert_eq!(keys.held_before(&key), replica.contains(&key));
        }
        assert_eq!(keys.modified(), first.is_some());
        assert_eq!(keys.delta().is_some(), first.is_some());
        if let Some(delta) = keys.delta() {
            replay(&mut replica, delta);
        }
        assert_eq!(replica, Members::from(held));
        assert_eq!(keys.members().copied().collect::<Members>(), replica);
        sums.push(keys.modified().then(|| keys.members().sum::<i64>()));
    }
    assert_eq!(sums, [Some(3), Some(5), None, Some(9)]);
}

/// END-5. Core set_endpoints.hgl and hgraph keyed_tests.cpp, commands 1, 5.
#[test]
fn two_writes_give_one_net_delta() {
    let mut set = Set::<i64>::default();
    set.begin(1);
    set.apply([1], []).unwrap();
    assert!(set.finish());
    assert!(set.keys(1).delta().unwrap().eq([Added(&1)]));
    set.begin(2);
    set.apply([2, 3], []).unwrap();
    assert_eq!(set.keys(2).members().count(), 3);
    set.apply([], [1, 2]).unwrap();
    assert_eq!(set.keys(2).last_modified(), Some(1)); // END-6
    assert!(set.finish());
    let keys = set.keys(2);
    assert!(keys.members().eq([&3]));
    assert!(keys.held_before(&1));
    assert!(!keys.held_before(&2));
    assert!(!keys.held_before(&3));
    let mut replica = Members::from([1]);
    replay(&mut replica, keys.delta().unwrap());
    assert_eq!(replica, Members::from([3]));
    assert_eq!(set.table.net(2).entries, 0); // TIME-9
}

/// TYPE-16h, TIME-9, END-3 to END-6. An ignored write still gives a value.
#[test]
fn first_empty_ticks_then_quiet_writes_keep_the_stamp() {
    for removal in [None, Some(9)] {
        let mut set = Set::<i64>::default();
        assert!(!set.keys(1).valid());
        set.begin(1);
        set.apply([], removal).unwrap();
        assert!(set.keys(1).valid());
        assert_eq!(set.keys(1).last_modified(), None);
        assert!(set.finish());
        assert_eq!(set.keys(1).delta().unwrap().count(), 0);
        set.begin(2);
        set.apply([], removal).unwrap();
        assert!(!set.finish());
        assert!(set.keys(2).delta().is_none());
        assert_eq!(set.keys(2).last_modified(), Some(1));
    }

    let mut set = Set::<i64>::default();
    set.begin(1);
    set.apply([7], []).unwrap();
    set.apply([], [7]).unwrap();
    assert!(set.finish());
    assert_eq!(set.keys(1).delta().unwrap().count(), 0);
    set.begin(2);
    set.replace([4, 8]).unwrap();
    assert!(set.finish());
    for now in 3..=5 {
        set.begin(now);
        match now {
            3 => set.replace([8, 4]).unwrap(),
            4 => set.apply([4], [99]).unwrap(),
            _ => {
                set.apply([], [4]).unwrap();
                set.apply([4], []).unwrap();
            }
        }
        assert!(!set.finish());
        assert_eq!(set.keys(now).last_modified(), Some(2));
        assert!(set.keys(now).delta().is_none());
    }
}

/// END-4, TIME-7. Loss clears the delta. It differs from publishing empty.
#[test]
fn loss_and_the_write_barrier() {
    let mut set = Set::<i64>::default();
    set.begin(1);
    set.replace([1]).unwrap();
    set.invalidate();
    assert!(!set.finish());
    assert!(!set.keys(1).lost());
    set.begin(2);
    set.replace([2]).unwrap();
    assert!(set.finish());
    set.begin(3);
    set.invalidate();
    assert!(!set.keys(3).valid());
    assert_eq!(set.keys(3).last_modified(), Some(2));
    let error = Err("value.write_after_invalidate");
    assert_eq!(set.apply([], []), error);
    assert_eq!(set.apply([], [2]), error);
    assert_eq!(set.apply([4], []), error);
    assert_eq!(set.replace([]), error);
    assert_eq!(set.replace([4]), error);
    assert!(set.finish());
    let keys = set.keys(3);
    assert!(keys.lost() && !keys.modified() && !keys.valid());
    assert_eq!(keys.last_modified(), None);
    assert!(keys.held_before(&2));
    assert_eq!(keys.members().count(), 0);
    assert!(keys.delta().is_none());
    assert_eq!(keys.latest().count(), 0);
    set.begin(4);
    set.invalidate();
    assert!(!set.finish());
    assert!(!set.keys(4).lost());
    set.begin(5);
    set.apply([], [2]).unwrap();
    assert!(set.finish());
    assert_eq!(set.keys(5).delta().unwrap().count(), 0);
    set.begin(6);
    set.apply([7], []).unwrap();
    set.finish();
    set.begin(7);
    set.replace([]).unwrap();
    assert!(set.finish());
    assert!(set.keys(7).valid());
    assert!(set.keys(7).delta().unwrap().eq([Removed(&7)]));
}

/// MAP-10. Entry publications and losses alone do not tick the key set.
#[test]
fn keys_ignore_the_entry_plane() {
    let mut table = Table::<i64>::default();
    table.begin(1);
    let at = table.enter(7).unwrap();
    table.finish();
    assert!(table.keys(1).delta().unwrap().eq([Added(&7)]));
    for now in 2..=3 {
        table.begin(now);
        if now == 2 {
            table.written(at).unwrap();
        } else {
            table.invalidate(at);
        }
        assert_eq!(table.finish().entries, 1);
        let keys = table.keys(now);
        assert!(keys.contains(&7) && keys.held_before(&7));
        assert_eq!(keys.last_modified(), Some(1));
        assert!(keys.delta().is_none());
        assert_eq!(keys.latest().count(), 0);
    }
    table.begin(4);
    table.written(at).unwrap();
    table.enter(8).unwrap();
    table.finish();
    assert!(table.keys(4).delta().unwrap().eq([Added(&8)]));
    assert!(table.keys(4).latest().eq([Added(&8)]));
}

/// TIME-7, END-5. Only touched slots feed the iterators, including a
/// cancelled change. The next cycle can reuse the removed key's slot.
#[test]
fn two_walks_then_drain() {
    let mut set = Set::<i64>::default();
    let n = if cfg!(miri) { 18 } else { 10_000 };
    set.begin(1);
    set.replace(0..n).unwrap();
    set.finish();
    let slot = set.table.find(&1).unwrap();
    set.begin(2);
    set.apply([n], [1]).unwrap();
    assert!(set.finish());
    assert!(set.keys(2).held_before(&1));
    set.begin(2);
    set.apply([], [n]).unwrap();
    assert!(set.finish());
    let keys = set.keys(2);
    assert!(keys.held_before(&1) && !keys.held_before(&n));
    // Each filter's upper bound comes from its input slice.
    assert_eq!(keys.delta().unwrap().size_hint().1, Some(2));
    assert_eq!(keys.latest().size_hint().1, Some(1));
    assert!(keys.delta().unwrap().eq([Removed(&1)]));
    assert!(keys.latest().eq([Removed(&n)]));
    assert!(!set.keys(3).held_before(&1));
    set.begin(3);
    set.apply([n + 1, n + 2], []).unwrap();
    set.finish();
    assert!([n + 1, n + 2].contains(set.table.key(slot)));
    assert!(!set.keys(3).held_before(set.table.key(slot)));
    assert!(!set.keys(3).contains(&1));
    assert_eq!(set.table.words.len(), n as u32 + 1);
}

/// TIME-7, TYPE-16h. The model uses None for invalid and direct set
/// operations for every write. It knows nothing about slots or marks.
fn write(set: &mut Set<i64>, model: &mut Option<Members>, random: &mut Random) {
    for _ in 0..random.below(10) {
        let key = random.below(128);
        match random.below(32) {
            0 => {
                set.invalidate();
                *model = None;
                break;
            }
            1 => {
                let members: Members = (0..random.below(80)).map(|_| random.below(128)).collect();
                set.replace(members.iter().copied()).unwrap();
                *model = Some(members);
            }
            2 => {
                set.apply([], []).unwrap();
                model.get_or_insert_default();
            }
            3..=15 => {
                set.apply([], [key]).unwrap();
                model.get_or_insert_default().remove(&key);
            }
            _ => {
                set.apply([key], []).unwrap();
                model.get_or_insert_default().insert(key);
            }
        }
    }
}

/// TIME-7, TIME-9, END-3 to END-6. Compare each walk with its own start
/// and replay the whole cycle only once into the continuing replica.
#[test]
fn model_and_replica() {
    let mut random = Random::new(3445);
    let mut set = Set::<i64>::default();
    let mut model = None;
    let mut replica = None;
    let mut stamp = NEVER;
    for now in 1..=if cfg!(miri) { 8 } else { 1500 } {
        let original = model.clone();
        for _ in 0..2 {
            let before = model.clone();
            set.begin(now);
            write(&mut set, &mut model, &mut random);
            assert_eq!(set.keys(now).valid(), model.is_some());
            assert_eq!(set.finish(), model != before);
            if model != before {
                stamp = if model.is_some() { now } else { -now };
            }
            let keys = set.keys(now);
            assert_eq!(keys.valid(), model.is_some());
            assert_eq!(keys.last_modified(), (stamp > NEVER).then_some(stamp));
            assert_eq!(keys.modified(), stamp == now);
            assert_eq!(keys.lost(), stamp == -now);
            assert_eq!(keys.delta().is_some(), stamp == now);
            assert_eq!(set.table.net(now).entries, 0);
            for key in 0..128 {
                assert_eq!(
                    keys.held_before(&key),
                    original.as_ref().is_some_and(|m| m.contains(&key))
                );
                assert_eq!(
                    keys.contains(&key),
                    model.as_ref().is_some_and(|m| m.contains(&key))
                );
            }
            if let Some(expected) = &model {
                assert_eq!(keys.members().copied().collect::<Members>(), *expected);
                let mut walk = before.unwrap_or_default();
                replay(&mut walk, keys.latest());
                assert_eq!(walk, *expected);
                let mut cycle = original.clone().unwrap_or_default();
                if let Some(delta) = keys.delta() {
                    replay(&mut cycle, delta);
                }
                assert_eq!(cycle, *expected);
            } else {
                assert_eq!(keys.members().count(), 0);
                assert_eq!(keys.latest().count(), 0);
            }
        }
        let keys = set.keys(now);
        if keys.lost() {
            replica = None;
        } else if let Some(delta) = keys.delta() {
            replay(replica.get_or_insert_default(), delta);
        }
        assert_eq!(replica, model, "cycle {now}");
    }
}
