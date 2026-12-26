//! The table laws from memory-types §5, at the boundary before entries
//! acquire their own payloads and stamps. The model stores membership and
//! validity only. A publication of a valid entry, even a repeat, counts.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

use super::*;
use crate::common::members::Random;

type Model<K> = BTreeMap<K, bool>;
type Delta<K> = BTreeMap<K, Change>;

/// Engine-core A7. Frame storage is aligned like u128 (memory::BLOCK_ALIGN).
/// Only the heap buckets may need stronger alignment.
#[test]
fn collection_headers_fit_frame_alignment() {
    for alignment in [
        align_of::<Table<i64>>(),
        align_of::<dict::Dict<i64, f64>>(),
        align_of::<set::Set<i64>>(),
    ] {
        assert!(
            alignment <= align_of::<u128>(),
            "collection alignment {alignment}"
        );
    }
}

/// S1 and S6. Check both directions, including lookups through a split.
fn agrees<K: Default + Eq + Hash + Ord>(table: &Table<K>, model: &Model<K>) -> bool {
    table.members().count() == model.len()
        && table.held as usize == model.len()
        && table.valid as usize == model.values().filter(|&&v| v).count()
        && model.iter().all(|(key, &valid)| {
            table
                .find(key)
                .is_some_and(|at| table.key(at) == key && table.valid(at) == valid)
        })
}

/// S2. TIME-7, MAP-10. Derive the delta from snapshots, without marks.
fn difference<K: Clone + Ord>(old: &Model<K>, new: &Model<K>, writes: &BTreeSet<K>) -> Delta<K> {
    let mut delta = Delta::new();
    for k in old.keys().chain(new.keys()) {
        let key = old.contains_key(k) != new.contains_key(k);
        let entry = if new.get(k) == Some(&true) {
            writes.contains(k)
        } else {
            old.get(k) == Some(&true)
        };
        if key || entry {
            delta.insert(k.clone(), Change { key, entry });
        }
    }
    delta
}

/// S3. A lost count must be visible even when another slot still ticks.
fn counts<K>(delta: &Delta<K>) -> Net {
    Net {
        keys: delta.values().filter(|d| d.key).count() as u32,
        entries: delta.values().filter(|d| d.entry).count() as u32,
    }
}

/// S4. Test-only layout: length-prefixed key text and two signed changes
/// (absent, unchanged, present). No slot number crosses the boundary.
fn record<K: ToString + Default + Eq + Hash>(table: &Table<K>, now: Time) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (at, d) in table.changes(now) {
        let text = table.key(at).to_string();
        bytes.extend((text.len() as u32).to_le_bytes());
        bytes.extend(text.bytes());
        for (changed, present) in [(d.key, table.held(at)), (d.entry, table.valid(at))] {
            bytes.push(if changed { 1 + u8::from(present) } else { 0 });
        }
    }
    bytes
}

/// S4, S5, S7. Read the changes, and apply them to an independent replica.
fn apply<K: Clone + Ord + std::str::FromStr>(mut bytes: &[u8], replica: &mut Model<K>) -> Delta<K> {
    let mut delta = Delta::new();
    while !bytes.is_empty() {
        let len = u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize;
        let (text, rest) = bytes[4..].split_at(len);
        let k: K = std::str::from_utf8(text).unwrap().parse().ok().unwrap();
        let (key, entry) = (rest[0], rest[1]);
        bytes = &rest[2..];
        assert!(
            delta
                .insert(
                    k.clone(),
                    Change {
                        key: key != 0,
                        entry: entry != 0
                    }
                )
                .is_none()
        );
        if key == 1 {
            replica.remove(&k).unwrap();
        } else {
            if key == 2 {
                assert!(replica.insert(k.clone(), false).is_none());
            }
            if entry != 0 {
                *replica.get_mut(&k).unwrap() = entry == 2;
            }
        }
    }
    delta
}

/// S1–S7. TIME-7, END-4, END-5, MAP-10. Each walk begins with a fresh
/// snapshot. The model has no slots, free list, index or delayed clearing.
fn laws<K>(make: impl Fn(i64) -> K)
where
    K: Eq + Hash + Clone + Default + Ord + Debug + ToString + std::str::FromStr,
{
    let mut random = Random::new(3275);
    let mut table = Table::<K>::empty();
    let mut model = Model::new();
    let mut replica = Model::new();
    let mut recording = Vec::new();
    let mut stamps = (0, 0);
    for now in 1..=if cfg!(miri) { 12 } else { 1500 } {
        let old = model.clone();
        let mut writes = BTreeSet::new();
        table.begin(now);
        assert!(agrees(&table, &old)); // S6
        assert_eq!(table.changes(now).count(), 0);
        let mut published = false;
        let mut invalid = false;
        for _ in 0..1 + random.below(10) {
            let key = make(random.below(160));
            match random.below(128) {
                0 => {
                    table.invalidate_all();
                    model.clear();
                    invalid = true;
                    published = true;
                }
                1 => {
                    // TIME-7: whole write, including empty, overlap and omissions.
                    table.clear().unwrap();
                    model.clear();
                    for _ in 0..random.below(12) {
                        let k = make(random.below(160));
                        let at = table.enter(k.clone()).unwrap();
                        table.written(at).unwrap();
                        model.insert(k.clone(), true);
                        writes.insert(k);
                    }
                    published = true;
                }
                2..=24 => {
                    if let Some(at) = table.find(&key) {
                        table.leave(at);
                        model.remove(&key);
                        published = true;
                    }
                }
                25..=45 => {
                    let at = table.enter(key.clone()).unwrap();
                    model.insert(key, false);
                    if random.below(5) == 0 {
                        table.invalidate(at);
                        assert_eq!(table.written(at), Err("value.write_after_invalidate"));
                        published = true;
                        break;
                    }
                    table.lost(at);
                    published = true;
                }
                46..=63 => {
                    table.enter(key.clone()).unwrap();
                    model.entry(key).or_insert(false);
                    published = true;
                }
                _ => {
                    let at = table.enter(key.clone()).unwrap();
                    table.written(at).unwrap();
                    writes.insert(key.clone());
                    model.insert(key, true);
                    published = true;
                }
            }
            assert!(agrees(&table, &model), "S1 at {now}");
            if invalid {
                break;
            }
        }
        let delta = difference(&old, &model, &writes);
        let expected = counts(&delta);
        assert_eq!(table.finish(), expected);
        assert_eq!(table.net(now), expected);
        if published {
            let valid = !invalid && (model.is_empty() || model.values().any(|v| *v));
            for (stamp, live, changed) in [
                (&mut stamps.0, !invalid, expected.keys),
                (&mut stamps.1, valid, expected.entries),
            ] {
                match (live, *stamp > 0, changed) {
                    (true, false, _) | (true, true, 1..) => *stamp = now,
                    (false, true, _) => *stamp = -now,
                    _ => {}
                }
            }
        }
        assert_eq!(table.stamps(), stamps, "S3 at {now}");
        let bytes = record(&table, now);
        assert_eq!(apply(&bytes, &mut replica), delta, "S2/S4 at {now}");
        assert_eq!(replica, model, "S5 at {now}");
        recording.push(bytes);
        assert_eq!(table.changes(now + 1).count(), 0);
    }
    let mut replay = Model::new();
    for bytes in recording {
        apply(&bytes, &mut replay);
    }
    assert_eq!(replay, model, "S7");
}

#[test]
fn integer_and_owned_text_keys_follow_the_seven_laws() {
    laws(|n| n);
    laws(|n| format!("price {n} €"));
}

/// TIME-7, MAP-10, END-10. Local notifications on each walk, cumulative
/// marks for the cycle. Expiry is per evaluation, not per time.
#[test]
fn rewalks_and_replacements() {
    let mut t = Table::<i64>::default();
    t.begin(1);
    let at = t.enter(7).unwrap();
    assert_eq!(
        t.finish(),
        Net {
            keys: 1,
            entries: 0
        }
    );
    assert_eq!(t.stamps(), (1, 0));
    let id = t.id(at);
    let rev = t.revision();
    t.begin(1);
    assert_eq!(t.finish(), Net::default());
    assert_ne!(rev, t.revision());
    assert!(t.latest(1).is_empty());
    assert!(!t.latest_change(at, 1).key);
    assert_eq!(t.net(1).keys, 1);
    t.begin(1);
    t.written(at).unwrap();
    assert_eq!(
        t.finish(),
        Net {
            keys: 0,
            entries: 1
        }
    );
    assert_eq!(
        t.net(1),
        Net {
            keys: 1,
            entries: 1
        }
    );
    t.begin(2);
    t.leave(at);
    assert_eq!(t.enter(7), Ok(at));
    t.written(at).unwrap();
    assert_eq!(
        t.finish(),
        Net {
            keys: 0,
            entries: 1
        }
    );
    assert_eq!(t.resolve(id), Some(at));
    t.begin(2);
    t.leave(at);
    assert_eq!(
        t.finish(),
        Net {
            keys: 1,
            entries: 1
        }
    );
    t.begin(2);
    assert_eq!(t.enter(7), Ok(at));
    assert_eq!(
        t.finish(),
        Net {
            keys: 1,
            entries: 0
        }
    );
    assert_eq!(
        t.net(2),
        Net {
            keys: 0,
            entries: 1
        }
    );
    assert_eq!(t.resolve(id), None);
    assert_eq!(
        t.latest_change(at, 2),
        Change {
            key: true,
            entry: false
        }
    );
    let mut replacement = Table::<i64>::default();
    replacement.begin(1);
    assert_eq!(replacement.enter(7), Ok(at));
    replacement.finish();
    assert_eq!(replacement.resolve(id), None);
    assert_ne!(replacement.revision().0, rev.0);
}

/// END-4, END-5. Explicit invalidation, loss and removal differ.
#[test]
fn invalidations_and_quiet_restores() {
    let mut t = Table::<i64>::default();
    t.begin(1);
    let at = t.enter(1).unwrap();
    t.leave(at);
    assert_eq!(t.finish(), Net::default());
    assert_eq!(t.stamps(), (1, 1));
    t.begin(2);
    let at = t.enter(1).unwrap();
    t.written(at).unwrap();
    t.finish();
    t.begin(3);
    t.invalidate(at);
    t.leave(at);
    t.enter(1).unwrap();
    assert_eq!(t.written(at), Err("value.write_after_invalidate"));
    t.finish();
    assert_eq!(t.stamps(), (2, -3));
    t.begin(3);
    t.written(at).unwrap();
    t.finish();
    assert_eq!(t.stamps(), (2, 3));
    t.begin(4);
    t.invalidate_all();
    assert_eq!(t.enter(1), Err("value.write_after_invalidate"));
    assert_eq!(t.clear(), Err("value.write_after_invalidate"));
    t.finish();
    assert_eq!(t.stamps(), (-4, -4));
    t.begin(5);
    t.invalidate_all();
    t.finish();
    assert_eq!(t.stamps(), (-4, -4));
    t.begin(6);
    t.clear().unwrap();
    t.finish();
    assert_eq!(t.stamps(), (6, 6));
}

/// END-10. At exhaustion even the same key takes a fresh slot on a
/// rewalk. Its original baseline still determines the TIME-7 cycle delta.
#[test]
fn last_generation_never_wraps() {
    let mut t = Table::<i64>::default();
    t.begin(1);
    let old = t.enter(1).unwrap();
    t.written(old).unwrap();
    t.finish();
    t.slots[old].word.state |= !MARKS;
    let saved = t.id(old);
    t.begin(2);
    t.leave(old);
    t.finish();
    t.begin(2);
    let fresh = t.enter(1).unwrap();
    assert_ne!(fresh, old);
    t.written(fresh).unwrap();
    t.finish();
    assert_eq!(t.resolve(saved), None);
    assert_eq!(
        t.net(2),
        Net {
            keys: 0,
            entries: 1
        }
    );
    assert_eq!(t.changes(2).count(), 1);
    t.begin(3);
    assert_ne!(t.enter(2).unwrap(), old);
    assert_eq!(t.find(&1), Some(fresh));
    t.finish();
}

#[derive(Default, Eq, PartialEq)]
struct Collision(i64);

impl Hash for Collision {
    fn hash<H: std::hash::Hasher>(&self, h: &mut H) {
        h.write_u64(0);
    }
}

/// Even a whole chain in one bucket moves in steps. Both the old
/// tail and the new heads must be readable and removable throughout.
#[test]
fn bounded_splits_continue_on_updates() {
    let mut t = Table::<Collision>::empty();
    t.begin(1);
    for k in 0..=if cfg!(miri) { 16 } else { 512 } {
        let moves = t.index.moves;
        let at = t.enter(Collision(k)).unwrap();
        assert!(t.index.moves - moves <= if k == 16 { 21 } else { 5 });
        assert_eq!(t.index.capacity() == 0, k < 16);
        assert_eq!(t.find(&Collision(0)), Some(0));
        if k >= 16 && (k as u64).is_power_of_two() {
            assert!(t.index.growing());
            assert_eq!(t.find(&Collision(k)), Some(at));
            for _ in 0..=k {
                if !t.index.growing() {
                    break;
                }
                let moves = t.index.moves;
                t.written(at).unwrap();
                assert!(t.index.moves - moves <= 4);
            }
            assert!(!t.index.growing());
        }
    }
    t.finish();
}

/// END-5. Drain unlinks from either side of an unfinished split. A
/// whole write advances only one batch regardless of how many slots leave.
#[test]
fn drain_during_a_split() {
    let mut t = Table::<Collision>::empty();
    t.begin(1);
    for key in 0..=32 {
        t.enter(Collision(key)).unwrap();
    }
    assert!(t.index.growing());
    let moves = t.index.moves;
    t.clear().unwrap();
    assert!(t.index.moves - moves <= 4);
    t.finish();
    t.begin(2);
    for key in 0..=32 {
        assert!(t.find(&Collision(key)).is_none());
        t.enter(Collision(key)).unwrap();
    }
    t.finish();
    assert_eq!(t.slots.len(), 33);
    for key in 0..=32 {
        assert!(t.find(&Collision(key)).is_some());
    }
}

/// END-10. The first block stops moving at 64. Later blocks never move.
#[test]
fn slot_storage_stays_put() {
    let mut t = Table::<i64>::default();
    t.begin(1);
    let mut addresses = Vec::new();
    for k in 0..if cfg!(miri) { 132 } else { 10_000 } {
        let at = t.enter(k).unwrap();
        if at == 63 || at >= 64 && at.is_power_of_two() {
            addresses.push((at, std::ptr::from_ref(t.key(at))));
        }
    }
    for (at, address) in addresses {
        assert_eq!(std::ptr::from_ref(t.key(at)), address);
    }
}

/// Deliberate corruptions. Each predicate must first pass on the intact table.
#[test]
fn the_laws_detect_planted_faults() {
    let mut t = Table::<i64>::default();
    t.begin(1);
    let at = t.enter(1).unwrap();
    t.written(at).unwrap();
    t.finish();
    let saved = t.id(at);
    let expected = difference(
        &Model::new(),
        &Model::from([(1, true)]),
        &BTreeSet::from([1]),
    );
    assert_eq!(t.net(1), counts(&expected));
    t.net.keys = 0;
    assert_ne!(t.net(1), counts(&expected)); // S3, lost net count

    t.begin(2);
    t.leave(at);
    let stale = t.slots[at].word;
    t.enter(1).unwrap();
    t.written(at).unwrap();
    let model = Model::from([(1, true)]);
    assert!(agrees(&t, &model));
    let restored = std::mem::replace(&mut t.slots[at].word, stale);
    assert!(!agrees(&t, &model)); // S1, old marks after restore
    t.slots[at].word = restored;
    t.leave(at);
    t.finish();
    t.begin(3);
    t.enter(2).unwrap();
    assert_eq!(t.resolve(saved), None);
    t.slots[at].word.state -= GENERATION;
    assert_eq!(t.resolve(saved), Some(at)); // END-10, generation not raised

    let mut split = Table::<Collision>::empty();
    split.begin(1);
    for k in 0..=16 {
        split.enter(Collision(k)).unwrap();
    }
    assert!(split.index.growing());
    assert_eq!(split.find(&Collision(0)), Some(0));
    split.index.forget_tail();
    assert_eq!(split.find(&Collision(0)), None); // S1, lost half of a split
}
