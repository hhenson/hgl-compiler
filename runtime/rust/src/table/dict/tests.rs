//! Engine dictionary traces at the boundary of a writer evaluation.
//! The randomized store and recording checks are in `laws`.

use super::Change::{Removed, Updated};
use super::*;
use crate::table::{GENERATION, MARKS, Net, RETIRED, check_slot};
use crate::value_struct;

mod gather;
mod laws;

value_struct! {
    struct Quote, 1, tests::Quote { symbol: Str, prices: Vec<f64>, volume: Option<i64> }
}

const ERROR: Result<(), &str> = Err("value.write_after_invalidate");

/// END-10, END-11. Only the first walk removes a key. The second
/// bars writes without spending the last generation of the slot.
#[test]
fn absent_invalidation_preserves_the_last_generation() {
    let mut d = Dict::<i64, i64>::default();
    d.evaluate(1, |out| out.set(7, 1)).unwrap();
    let at = d.table.find(&7).unwrap();
    d.table.slots[at].word.state |= !MARKS - GENERATION;
    let old = d.table.id(at);
    d.evaluate(2, |out| out.remove(&7));
    assert_eq!(d.table.slots[at].word.generation(), old.generation + 1);
    d.evaluate(2, |out| {
        out.invalidate_entry(7);
        assert_eq!(out.set(7, 2), ERROR);
    });
    assert_eq!(d.table.slots[at].word.state & RETIRED, 0);
    assert!(d.entry(&7, 2).held_before());
    assert!(d.delta(2).unwrap().eq([Removed(&7)]));
    d.evaluate(3, |out| out.set(8, 3)).unwrap();
    assert_eq!(d.table.find(&8), Some(at));
    assert_eq!(d.table.resolve(old), None);
    d.evaluate(4, |out| out.remove(&8));
    assert_ne!(d.table.slots[at].word.state & RETIRED, 0);
}

/// END-10, END-11. Restoring membership after a completed removal
/// carries this walk's write barrier to the new slot.
#[test]
fn a_returning_key_keeps_its_write_barrier() {
    let mut d = Dict::<i64, i64>::default();
    // A second valid entry keeps the dictionary's delta readable (MAP-10).
    d.evaluate(1, |out| out.replace(&[(7, 1), (8, 2)])).unwrap();
    let old = d.id(&7).unwrap();
    d.evaluate(2, |out| out.remove(&7));
    d.evaluate(2, |out| {
        out.invalidate_entry(7);
        out.enter(7).unwrap();
        assert_eq!(out.set(7, 2), ERROR);
    });
    assert!(d.table.resolve(old).is_none());
    assert!(d.keys(2).contains(&7));
    assert!(d.entry(&7, 2).lost());
    assert!(d.delta(2).unwrap().eq([Removed(&7)]));
    d.evaluate(2, |out| out.set(7, 3)).unwrap();
    assert!(d.delta(2).unwrap().eq([Updated(&7, &3)]));
}

/// END-10. A designation can be taken even between an add and a
/// removal. A later invalidation must not hide the actual removal.
#[test]
fn a_transient_member_still_ends_its_generation() {
    let mut d = Dict::<i64, i64>::default();
    let old = d.evaluate(1, |out| {
        out.enter(7).unwrap();
        let table = &out.read().table;
        let id = table.id(table.find(&7).unwrap());
        out.remove(&7);
        out.invalidate_entry(7);
        id
    });
    d.evaluate(1, |out| out.set(7, 2)).unwrap();
    assert_eq!(d.table.resolve(old), None);
}

/// TIME-7, END-3 to END-6, END-11. Failed writes must not publish a
/// prefix, restore a removed key or erase an earlier completed write.
#[test]
fn explicit_invalidation_bars_only_the_invalidated_place() {
    let mut d = Dict::<i64, i64>::default();
    d.evaluate(1, |out| {
        out.invalidate_entry(1);
        assert_eq!(out.set(1, 3), ERROR);
    });
    assert!(!d.valid() && !d.keys(1).valid());
    assert_eq!(d.table.slots[0].word.generation(), 0);
    d.evaluate(2, |out| out.replace(&[(1, 5), (2, 8)])).unwrap();
    d.evaluate(3, |out| {
        out.invalidate_entry(1);
        assert_eq!(out.read().entry(&1, 3).value(), None);
        assert_eq!(out.read().entry(&1, 3).last_modified(), Some(2));
        assert_eq!(out.set(1, 4), ERROR);
        out.remove(&1);
        assert_eq!(out.set(1, 4), ERROR);
        assert!(!out.read().keys(3).contains(&1));
        out.set(3, 7).unwrap();
        let blocked = [(4, 9), (1, 6)];
        assert_eq!(out.apply(&blocked, &[2]), ERROR);
        assert_eq!(out.replace(&blocked), ERROR);
        assert_eq!(out.read().entry(&2, 3).value(), Some(&8));
        assert_eq!(out.read().entry(&3, 3).value(), Some(&7));
        assert!(!out.read().keys(3).contains(&4));
        out.apply(&[(2, 8)], &[1]).unwrap();
        out.replace(&[(2, 8), (3, 7)]).unwrap();
    });
    assert!(d.entry(&1, 3).lost());
    assert_eq!(d.entry(&2, 3).last_modified(), Some(3));
    d.evaluate(4, |out| {
        out.set(1, 5).unwrap();
        out.invalidate();
        out.invalidate();
        assert!(!out.read().valid());
        assert_eq!(out.read().last_modified(), Some(3));
        assert_eq!(out.apply(&[], &[9]), ERROR);
        assert_eq!(out.replace(&[]), ERROR);
        assert_eq!(out.set(9, 5), ERROR);
    });
    assert!(d.lost(4) && d.keys(4).lost());
    assert!(d.delta(4).is_none());
    assert_eq!(d.latest(4).count(), 0);
    assert!(!d.entry(&1, 4).lost());
    assert!(d.entry(&2, 4).lost());
    d.evaluate(5, |out| out.apply(&[], &[9])).unwrap();
    assert_eq!(d.delta(5).unwrap().count(), 0);
    d.evaluate(6, |out| out.replace(&[])).unwrap();
    assert!(d.delta(6).is_none());
    assert_eq!(d.last_modified(), Some(5));
}

/// ERR-5, TIME-7, END-6, END-10. Completion runs on failure and unwind.
/// A remove followed by a write within the evaluation retains identity.
#[test]
fn failed_writer_stamps_only_completed_writes() {
    let mut d = Dict::<i64, f64>::default();
    d.evaluate(1, |out| out.replace(&[(1, 5.), (2, 6.)]))
        .unwrap();
    let id = d.table.id(d.table.find(&1).unwrap());
    let result = d.evaluate(2, |out| {
        out.remove(&1);
        out.set(1, 7.)?;
        assert_eq!(out.read().entry(&1, 2).last_modified(), Some(1));
        assert_eq!(out.read().entry(&1, 2).value(), Some(&7.));
        Err("failure between writes")?;
        out.set(2, 8.)
    });
    assert_eq!(result, Err("failure between writes"));
    assert_eq!(d.table.resolve(id), d.table.find(&1));
    assert_eq!(d.entry(&1, 2).last_modified(), Some(2));
    assert_eq!(d.entry(&2, 2).last_modified(), Some(1));
    assert!(d.delta(2).unwrap().eq([Updated(&1, &7.)]));
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        d.evaluate(3, |out| {
            out.remove(&2);
            panic!("unwind before the next write");
        });
    }));
    assert!(failed.is_err());
    assert!(d.delta(3).unwrap().eq([Removed(&2)]));
    assert!(d.entry(&2, 3).held_before() && d.entry(&2, 3).lost());
}

/// MAP-10, TIME-9, TYPE-14, END-7. Membership, null and absence are
/// distinct. A child with no value can keep its key through a gap.
#[test]
fn null_is_a_value_and_a_loss_can_keep_the_key() {
    let mut d = Dict::<Str, Option<i64>>::default();
    let key = Str::from("A");
    d.evaluate(1, |out| out.enter(key.clone())).unwrap();
    assert!(d.keys(1).modified() && !d.valid());
    d.evaluate(2, |out| out.set(key.clone(), None)).unwrap();
    assert!(d.valid() && !d.keys(2).modified());
    assert_eq!(d.entry(&key, 2).value(), Some(&None));
    assert!(d.delta(2).unwrap().eq([Updated(&key, &None)]));
    d.evaluate(3, |out| {
        out.enter(Str::from("B")).unwrap();
        out.invalidate_entry(key.clone());
    });
    assert!(d.lost(3) && d.keys(3).contains(&key));
    assert_eq!(d.values().count(), 0);
    d.evaluate(4, |out| out.replace(&[])).unwrap();
    assert!(d.valid() && d.keys(4).modified());
    assert!(d.delta(4).unwrap().next().is_none());
}

/// END-8, END-11, MAP-10, TYPE-16c. The second key stays live through
/// a loss. A later walk updates the first without repeating that loss.
#[test]
fn a_lost_value_leaves_its_key_in_place() {
    let mut d = Dict::<i64, i64>::default();
    d.evaluate(1, |out| out.replace(&[(1, 8), (2, 9)])).unwrap();
    d.evaluate(2, |out| out.invalidate_entry(2));
    assert!(d.valid() && d.keys(2).contains(&2));
    assert!(d.keys(2).delta().is_none());
    assert!(d.delta(2).unwrap().eq([Removed(&2)]));
    assert!(d.values().eq([(&1, &8)]));
    d.evaluate(2, |out| out.set(1, 8)).unwrap();
    assert!(d.latest(2).eq([Updated(&1, &8)]));
    assert_eq!(d.delta(2).unwrap().count(), 2);
    d.evaluate(3, |out| out.invalidate_entry(2));
    assert!(d.delta(3).is_none() && !d.entry(&2, 3).lost());
    assert!(!d.entry(&2, 3).held_before());
}

/// END-10, END-5. Retirement moves the baseline too. The bytes of a
/// removed value remain until the drain and no later key sees its stamp.
#[test]
fn retirement_rewalk_and_drain() {
    let mut d = Dict::<i64, Str>::default();
    let long = Str::from("a removed payload longer than the inline space");
    d.evaluate(1, |out| out.set(1, long.clone())).unwrap();
    let at = d.table.find(&1).unwrap();
    d.table.slots[at].word.state |= !MARKS;
    let id = d.table.id(at);
    d.evaluate(2, |out| out.remove(&1));
    let kept = d.table.slots[at].entry.place().unwrap();
    assert!(kept.inside().equal(&long));
    assert!(d.entry(&1, 2).held_before());
    d.evaluate(2, |out| out.enter(1)).unwrap();
    assert!(d.entry(&1, 2).held_before());
    d.evaluate(2, |out| out.set(1, long.clone())).unwrap();
    assert!(d.entry(&1, 2).held_before());
    assert!(d.table.resolve(id).is_none());
    assert_eq!(
        d.table.net(2),
        Net {
            keys: 0,
            entries: 1
        }
    );
    assert_eq!(d.delta(2).unwrap().count(), 1);
    d.evaluate(3, |out| out.remove(&1));
    assert!(d.table.slots[at].entry.place().is_none());
    let slots = d.table.slots.len();
    d.evaluate(4, |out| {
        out.set(9, long).unwrap();
        assert_eq!(out.read().entry(&9, 4).last_modified(), None);
    });
    assert_eq!(d.table.slots.len(), slots);
    assert!(!d.entry(&9, 4).held_before());
    // Nor before the first cycle, of a key that is not there.
    assert!(!d.entry(&77, NEVER).held_before());
}

/// TIME-7, END-6. The low bit follows the cycle through a second walk.
#[test]
fn first_publication_then_loss_then_publication() {
    let mut d = Dict::default();
    for now in [1, FOREVER - 1] {
        d.evaluate(now, |out| out.set(1_i64, now)).unwrap();
        let held = now != 1;
        assert_eq!(d.entry(&1, now).held_before(), held);
        d.evaluate(now, |out| out.invalidate_entry(1));
        assert_eq!(d.entry(&1, now).held_before(), held);
        assert_eq!(d.table.net(now).entries, u32::from(held));
        d.evaluate(now, |out| out.set(1, now)).unwrap();
        assert_eq!(d.entry(&1, now).held_before(), held);
        assert_eq!(d.entry(&1, now).last_modified(), Some(now));
        d.evaluate(now, |_| {});
        assert_eq!(d.latest(now).count(), 0);
        assert_eq!(d.delta(now).unwrap().count(), 1);
        assert!(d.entry(&1, now + 1).held_before());
    }
}

/// END-10. A 24-bit generation does not limit the slot number.
#[test]
fn slot_numbers_extend_beyond_24_bits() {
    check_slot(1 << 24);
    check_slot(crate::outer::LEFT - 1);
}

/// END-10. The same check guards actual allocations.
#[test]
#[should_panic(expected = "table slot limit exceeded")]
fn the_first_reserved_number_fails_by_name() {
    check_slot(crate::outer::LEFT);
}

/// END-10, TIME-7, MAP-10. Bound writes preserve the key plane and must
/// never target a foreign table, an absent member or a recycled slot.
#[test]
fn bound_writes_check_identity_and_invalidation() {
    let mut d = Dict::<i64, i64>::default();
    let mut other = Dict::<i64, i64>::default();
    other.evaluate(1, |out| out.set(1, 9)).unwrap();
    assert_eq!(d.id(&1), None);
    d.evaluate(1, |out| out.enter(1)).unwrap();
    let id = d.id(&1).unwrap();
    d.evaluate(2, |out| {
        assert_eq!(out.set_at(other.id(&1).unwrap(), 5), Ok(false));
        assert_eq!(out.set_at(id, 7), Ok(true));
        assert_eq!(out.read().entry(&1, 2).last_modified(), None);
        out.remove(&1);
        assert_eq!(out.set_at(id, 8), Ok(false));
        out.enter(1).unwrap();
        assert_eq!(out.set_at(id, 9), Ok(true));
    });
    assert!(d.delta(2).unwrap().eq([Updated(&1, &9)]));
    assert!(!d.keys(2).modified());
    assert_eq!(d.entry(&1, 2).last_modified(), Some(2));
    d.evaluate(2, |out| {
        out.invalidate_entry(1);
        assert_eq!(out.set_at(id, 8), Err("value.write_after_invalidate"));
    });
    d.evaluate(3, |out| {
        assert_eq!(out.set_at(id, 8), Ok(true));
        out.remove(&1);
    });
    d.evaluate(4, |out| {
        out.set(2, 10).unwrap();
        assert_eq!(out.read().id(&2).unwrap().slot, id.slot);
        assert_eq!(out.set_at(id, 11), Ok(false));
        assert_eq!(out.read().entry(&2, 4).value(), Some(&10));
        out.invalidate();
        assert_eq!(out.set_at(id, 12), Err("value.write_after_invalidate"));
    });
}

/// END-5, MAP-10. Once splits settle, the writer, drain and delta reader
/// need no index access for a live member bound by identity.
#[cfg(feature = "table-reads")]
#[test]
fn bound_update_skips_index() {
    use crate::table::reads;
    let mut d = Dict::<i64, i64>::default();
    for k in 0..1000 {
        d.evaluate(k + 1, |out| out.set(k, k)).unwrap();
    }
    assert!(!d.table.index.growing());
    let id = d.id(&123).unwrap();
    reads::start();
    d.evaluate(1001, |out| out.set(123, 42)).unwrap();
    assert!(d.delta(1001).unwrap().eq([Updated(&123, &42)]));
    let [_, keys, values, stamps, index, touched, _] = reads::totals();
    assert_eq!((keys, values, stamps, touched), (2, 1, 1, 3));
    assert!(index > 0);
    reads::start();
    d.evaluate(1002, |out| assert_eq!(out.set_at(id, 43), Ok(true)));
    assert!(d.delta(1002).unwrap().eq([Updated(&123, &43)]));
    let [_, keys, values, stamps, index, touched, _] = reads::totals();
    assert_eq!((keys, values, stamps, index, touched), (1, 1, 1, 0, 3));
}

/// END-10. A bound write skips lookup but still pays for a pending split.
#[cfg(feature = "table-reads")]
#[test]
fn bound_update_counts_split_reads() {
    use crate::table::reads;

    let mut d = Dict::<i64, i64>::default();
    // All 17 members lie in bucket zero on both sides of the first split.
    let keys = (0_i64..).filter(|k| hash(k) & 3 == 0).take(17);
    d.evaluate(1, |out| {
        for k in keys {
            out.set(k, k).unwrap();
        }
    });
    assert!(d.table.index.growing());
    let id = d.id(&0).unwrap();
    let before = d.table.index.moves;
    reads::start();
    d.evaluate(2, |out| assert_eq!(out.set_at(id, 42), Ok(true)));
    let [words, keys, _, _, index, _, _] = reads::totals();
    let moved = (d.table.index.moves - before) as u64;
    assert_eq!(moved, 4);
    // Five overflow links on promotion, three already moved. Each move
    // reads the pending bucket and the destination bucket. The two links read
    // a slot hash too, and those of the inline members were read together.
    assert_eq!(index, 2 * moved + 2);
    assert_eq!(keys, 0);
    assert_eq!(words, 17 + 3 + 2); // drain, resolve/edit/finish, links
    assert!(d.delta(2).unwrap().eq([Updated(&0, &42)]));
}
