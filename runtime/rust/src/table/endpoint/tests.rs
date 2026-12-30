//! The dictionary as nodes write and read it.

use std::sync::Arc;

use super::Dict;
use crate::memory::Stamped;
use crate::outer::{ABSENT, GONE, LEFT};
use crate::table::check_slot;
use crate::views::{Evaluation, In, News, Out, Time};

/// What one evaluation does.
type Acts<'a> = &'a dyn Fn(&mut Out<'_, Dict<i64, i64>>);

/// Runs an evaluation, and gives what its readers find: whether the
/// dictionary ticked, what is new in it, and what left.
fn at(
    place: &mut Stamped<Dict<i64, i64>>,
    now: Time,
    acts: Acts<'_>,
) -> (News, Vec<(i64, i64)>, Vec<i64>) {
    acts(&mut Evaluation::new(place, now));
    let view = In::new(place, now);
    let mut updated: Vec<_> = view
        .updated()
        .filter_map(|(key, entry)| Some((key, *entry.value()?)))
        .collect();
    let mut removed: Vec<_> = view.removed().collect();
    updated.sort_unstable();
    removed.sort_unstable();
    (view.news(), updated, removed)
}

/// How many slots there are, held or not.
fn slots(place: &Stamped<Dict<i64, i64>>) -> u32 {
    place.inside().slots().count()
}

/// TIME-7, END-5: the net change of an evaluation.
#[test]
fn an_evaluation_reports_its_net_change() {
    let mut place = Stamped::never(Dict::default());
    let place = &mut place;
    let made = at(place, 1, &|out| {
        out.set(1, 10);
        out.set(2, 20);
        out.set(1, 11);
    });
    assert_eq!(made, (News::Value, vec![(1, 11), (2, 20)], vec![]));
    // Added and removed again: nothing happened.
    let made = at(place, 2, &|out| {
        out.set(3, 30);
        out.remove(3);
        out.remove(4);
    });
    assert_eq!(made, (News::None, vec![], vec![]));
    assert_eq!(In::new(place, 2).last_modified(), Some(1));
    // Removed and restored.
    let made = at(place, 3, &|out| {
        out.remove(1);
        out.set(1, 12);
    });
    assert_eq!(made, (News::Value, vec![(1, 12)], vec![]));
    let made = at(place, 4, &|out| out.remove(1));
    assert_eq!(made, (News::Value, vec![], vec![1]));
    assert!(In::new(place, 4).get(1).is_none());
    // A cycle without an evaluation.
    assert_eq!(at(place, 5, &|_| {}), (News::None, vec![], vec![]));
}

/// MAP-10. Removing a held key also works when its entry has no value.
#[test]
fn removing_a_key_with_no_value() {
    let mut place = Stamped::never(Dict::<i64, i64>::default());
    let slot = Evaluation::new(&mut place, 1)
        .edit()
        .table
        .enter(7)
        .unwrap();
    assert_eq!(place.inside().slots().member(&7), Some(slot));
    assert!(place.inside().value(slot).is_none());

    Evaluation::new(&mut place, 2).remove(7);
    assert_eq!(place.inside().slots().member(&7), None);
}

/// TIME-9: with no key it is valid, once it was published.
#[test]
fn an_empty_dictionary_is_valid() {
    let mut place = Stamped::never(Dict::default());
    let place = &mut place;
    assert!(!In::new(place, 1).valid());
    let made = at(place, 1, &|out| out.clear());
    assert_eq!(made, (News::Value, vec![], vec![]));
    let made = at(place, 2, &|out| out.set(7, 1));
    assert_eq!(made, (News::Value, vec![(7, 1)], vec![]));
    let made = at(place, 3, &|out| out.clear());
    assert_eq!(made, (News::Value, vec![], vec![7]));
    assert!(In::new(place, 3).valid());
    assert_eq!(In::new(place, 3).keys().count(), 0);
    // Its slot is used again.
    at(place, 4, &|out| out.set(8, 1));
    assert_eq!(slots(place), 1);
}

/// CTRL-2: to a graph that starts now, all entries are new.
#[test]
fn a_new_reader_finds_all_entries_new() {
    let mut place = Stamped::never(Dict::default());
    at(&mut place, 1, &|out| {
        out.set(1, 10);
        out.set(2, 20);
    });
    at(&mut place, 2, &|out| out.remove(2));
    let view = In::outside(&place, 2, 2);
    let updated: Vec<_> = view.updated().map(|(key, _)| key).collect();
    assert_eq!((updated, view.removed().count()), (vec![1], 0));
    let entry = view.get(1).expect("the key is there");
    assert_eq!((entry.modified(), entry.last_modified()), (true, Some(2)));
}

/// END-10, END-5: the generation of a slot goes up when its key has left, and
/// not when an evaluation removes the key and sets it again.
#[test]
fn an_entry_that_left_is_never_met_again() {
    let mut place = Stamped::never(Dict::default());
    let place = &mut place;
    at(place, 1, &|out| out.set(1, 10));
    let entry = place.inside().slots().entry_id(0);
    let saved = |place: &Stamped<Dict<i64, i64>>| place.inside().named(entry).is_some();
    assert!(saved(place));
    at(place, 2, &|out| {
        out.remove(1);
        out.set(1, 11);
    });
    at(place, 3, &|out| out.set(1, 12));
    assert!(saved(place));
    at(place, 4, &|out| out.remove(1));
    assert!(!saved(place));
    // Another key has the slot, and then the same one.
    at(place, 5, &|out| out.set(2, 20));
    assert!(!saved(place));
    at(place, 6, &|out| out.remove(2));
    at(place, 7, &|out| out.set(1, 13));
    assert!(!saved(place));
    let (count, entry) = (slots(place), place.inside().slots().entry_id(0));
    assert_eq!((count, entry.generation), (1, 2));
}

/// END-10: nor is it met in a later dictionary in the same place, which may have
/// fewer slots.
#[test]
fn an_entry_of_an_earlier_dictionary_is_never_met() {
    let mut place = Stamped::never(Dict::default());
    at(&mut place, 1, &|out| {
        out.set(1, 10);
        out.set(2, 20);
    });
    at(&mut place, 2, &|out| out.set(1, 11));
    let saved = [0, 1].map(|slot| place.inside().slots().entry_id(slot));
    assert!(saved.iter().all(|id| place.inside().named(*id).is_some()));
    place = Stamped::never(Dict::default());
    let met = |place: &Stamped<Dict<i64, i64>>| {
        let mut saved = saved.iter();
        saved.any(|id| place.inside().named(*id).is_some())
    };
    assert!(!met(&place));
    // Both were first written at time 1.
    at(&mut place, 1, &|out| out.set(1, 10));
    assert!(!met(&place));
    let now = place.inside().slots().entry_id(0);
    assert_eq!(
        (now.slot, now.generation),
        (saved[0].slot, saved[0].generation)
    );
    assert_ne!(now, saved[0]);
}

/// TIME-7, MAP-10. Walks have independent notifications even while
/// the cycle retains earlier publications and key changes.
#[test]
fn a_later_quiet_walk_does_not_repeat_keys() {
    let mut place = Stamped::never(Dict::<i64, i64>::default());
    let mut out = Evaluation::new(&mut place, 10);
    // A key without a value, as `out.d[key].f = v` can leave one.
    out.edit().table.enter(1).unwrap();
    assert_eq!(out.settle(), News::Keys);
    drop(out);
    let mut out = Evaluation::new(&mut place, 10);
    out.edit();
    assert_eq!(out.settle(), News::None);
    drop(out);
    assert_eq!(In::new(&place, 10).news(), News::Keys);

    at(&mut place, 11, &|out| out.set(1, 10));
    let change = at(&mut place, 11, &|out| out.set(2, 20));
    assert_eq!(change, (News::Value, vec![(1, 10), (2, 20)], vec![]));
}

/// END-10. A slot exhausted during a rewalk stays retired when
/// the next cycle releases the other slots.
#[test]
fn a_rewalk_cannot_reuse_an_exhausted_slot() {
    let _generations = crate::trial::allow_generations(1);
    let mut place = Stamped::never(Dict::default());
    for _ in 0..2 {
        at(&mut place, 1, &|out| out.set(1, 10));
        at(&mut place, 1, &|out| out.remove(1));
    }
    at(&mut place, 1, &|out| out.set(1, 11));
    at(&mut place, 2, &|out| out.set(2, 12));
    assert_eq!(slots(&place), 3);
}

/// END-10. A later walk restores the key but the old target has ended.
#[test]
fn a_returning_key_leaves_its_old_value_until_an_edit_in_a_later_cycle() {
    let value = Arc::new(());
    let mut place = Stamped::never(Dict::<i64, Box<Arc<()>>>::default());
    Evaluation::new(&mut place, 1).set(1, Box::new(value.clone()));
    let old = place.inside().slots().entry_id(0);
    Evaluation::new(&mut place, 2).remove(1);
    assert!(place.inside().named(old).is_none());
    Evaluation::new(&mut place, 2).set(1, Box::default());
    let dict = place.inside();
    assert!(dict.named(old).is_none());
    assert!(Arc::ptr_eq(dict.place(old.slot).unwrap().inside(), &value));
    assert_eq!(Arc::strong_count(&value), 2);
    Evaluation::new(&mut place, 3).remove(7);
    assert_eq!(Arc::strong_count(&value), 2);
    Evaluation::new(&mut place, 3).remove(1);
    assert_eq!(Arc::strong_count(&value), 1);
}

/// END-10. A removal undone before the evaluation ends keeps the target.
#[test]
fn restoration_in_one_evaluation_updates_the_same_target() {
    let value = Arc::new(());
    let mut place = Stamped::never(Dict::<i64, Box<Arc<()>>>::default());
    Evaluation::new(&mut place, 1).set(1, Box::new(value.clone()));
    let old = place.inside().slots().entry_id(0);
    let mut out = Evaluation::new(&mut place, 2);
    out.remove(1);
    out.set(1, Box::default());
    drop(out);
    assert!(place.inside().named(old).is_some());
    assert_eq!(Arc::strong_count(&value), 1);
}

/// END-10. Nothing is freed inside a cycle: the value that left stays where it
/// was, also where the key has another slot by then.
#[test]
fn a_value_stays_in_an_exhausted_slot_until_an_edit_in_a_later_cycle() {
    let _generations = crate::trial::allow_generations(0);
    let value = Arc::new(());
    let mut place = Stamped::never(Dict::<i64, Box<Arc<()>>>::default());
    Evaluation::new(&mut place, 1).set(1, Box::new(value.clone()));
    Evaluation::new(&mut place, 2).remove(1);
    Evaluation::new(&mut place, 2).set(1, Box::default());
    assert_eq!(place.inside().slots().count(), 2);
    assert_eq!(Arc::strong_count(&value), 2);
    Evaluation::new(&mut place, 3).remove(7);
    assert_eq!(Arc::strong_count(&value), 2);
    // The first edit of a later cycle drains the old slots.
    Evaluation::new(&mut place, 3).set(2, Box::default());
    assert_eq!(Arc::strong_count(&value), 1);
}

/// TIME-7, TIME-9, ERR-5. An entry that is set after the whole was written, in
/// one evaluation, is one of the new dictionary, however the body ends.
#[test]
fn an_edit_after_a_whole_write_is_published() {
    fn body(out: &mut Out<'_, Dict<i64, i64>>, way: u8) -> Result<(), ()> {
        out.set(1, 10);
        out.write(Dict::default());
        out.set(2, 20);
        match way {
            0 => Ok(()),
            1 => Err(()),
            _ => panic!("the body fails"),
        }
    }
    for way in 0..3 {
        let mut place = Stamped::never(Dict::default());
        let ended = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            body(&mut Evaluation::new(&mut place, 4), way)
        }));
        assert_eq!(
            ended.ok(),
            [Some(Ok(())), Some(Err(())), None][usize::from(way)]
        );
        let view = In::new(&place, 4);
        assert!(view.get(1).is_none());
        assert_eq!(view.get(2).unwrap().value(), Some(&20));
        assert_eq!(view.updated().count(), 1);
        let next = at(&mut place, 5, &|out| out.set(3, 30));
        assert_eq!(next, (News::Value, vec![(3, 30)], vec![]));
    }
}

/// The numbers from [`LEFT`] on are no slots.
#[test]
fn a_mark_is_the_number_of_no_slot() {
    check_slot(LEFT - 1);
    for slot in [LEFT, GONE, ABSENT] {
        assert!(std::panic::catch_unwind(|| check_slot(slot)).is_err());
    }
}

/// A slot that had all its generations goes to no other key.
#[test]
fn a_slot_at_its_last_generation_is_not_used_again() {
    let _generations = crate::trial::allow_generations(1);
    let mut place = Stamped::never(Dict::default());
    for time in 0..4 {
        at(&mut place, 2 * time + 1, &|out| out.set(1, 10));
        at(&mut place, 2 * time + 2, &|out| out.remove(1));
    }
    // Two entries each.
    assert_eq!(slots(&place), 2);
}

/// A key that comes back may get another slot. The one that it had is free
/// and still names it.
#[test]
fn a_free_slot_is_not_looked_at() {
    let mut place = Stamped::never(Dict::default());
    at(&mut place, 1, &|out| {
        out.set(1, 10);
        out.set(2, 20);
    });
    at(&mut place, 2, &|out| {
        out.remove(1);
        out.remove(2);
    });
    // Both slots are free. Whichever this takes, one of the two keys has its
    // old one beside it when it comes next.
    at(&mut place, 3, &|out| out.set(1, 11));
    at(&mut place, 4, &|out| out.remove(1));
    at(&mut place, 5, &|out| out.set(2, 21));
    let dict = place.inside();
    let all: Vec<_> = dict
        .looked_at(5, true)
        .map(|(_, at, _)| dict.key(at))
        .collect();
    assert_eq!((all, slots(&place)), (vec![2], 2));
}

/// ERR-5, END-10. What an evaluation did before it failed stands, and so does
/// the end of a target. The next evaluation starts anew.
#[test]
fn an_unwind_ends_the_evaluation() {
    let mut place = Stamped::never(Dict::default());
    at(&mut place, 1, &|out| out.set(1, 10));
    let entry = place.inside().slots().entry_id(0);
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut out = Evaluation::new(&mut place, 2);
        out.remove(1);
        out.set(2, 20);
        panic!("the body fails");
    }));
    assert!(failed.is_err());
    let view = In::new(&place, 2);
    assert_eq!(view.removed().collect::<Vec<_>>(), [1]);
    assert_eq!(view.updated().count(), 1);
    assert!(place.inside().named(entry).is_none());
    let made = at(&mut place, 3, &|out| out.set(1, 11));
    assert_eq!(made, (News::Value, vec![(1, 11)], vec![]));
    assert!(place.inside().named(entry).is_none());
}

/// MAP-10, TYPE-1. A key of another type than `i64`.
#[test]
fn a_text_is_a_key() {
    let text = crate::types::Str::from;
    let mut place = Stamped::never(Dict::default());
    let mut out = Evaluation::new(&mut place, 1);
    out.set(text("a"), 1);
    out.set(text("b"), 2);
    out.remove(text("a"));
    drop(out);
    let view = In::new(&place, 1);
    assert_eq!(view.get(text("b")).unwrap().value(), Some(&2));
    assert!(view.get(text("a")).is_none());
    assert!(view.keys().eq([text("b")]));
}

/// END-4, END-10, END-11. The whole loses even this walk's edits. No
/// delta survives, and the old designation never finds a returning key.
#[test]
fn invalidating_the_whole_retires_the_entries() {
    let mut place = Stamped::never(Dict::default());
    at(&mut place, 1, &|out| out.set(7, 42));
    let saved = place.inside().slots().entry_id(0);
    let lost = at(&mut place, 2, &|out| {
        out.set(8, 51);
        out.invalidate();
    });
    assert_eq!(lost, (News::Value, vec![], vec![]));
    let view = In::new(&place, 2);
    assert!(!view.valid());
    assert!(view.get(7).is_none());
    assert_eq!(view.keys().count(), 0);
    let again = at(&mut place, 3, &|out| out.invalidate());
    assert_eq!(again, (News::None, vec![], vec![]));
    at(&mut place, 4, &|out| out.set(7, 43));
    assert!(place.inside().named(saved).is_none());
    assert!(In::new(&place, 4).get(8).is_none());
}

/// END-4. A later walk of the same cycle cannot turn a whole loss into removals.
#[test]
fn an_invalid_dictionary_stays_without_deltas_on_a_second_walk() {
    let mut place = Stamped::never(Dict::default());
    at(&mut place, 1, &|out| out.set(7, 42));
    at(&mut place, 2, &|out| out.invalidate());
    let (_, updated, removed) = at(&mut place, 2, &|out| out.remove(99));
    assert!(!In::new(&place, 2).valid());
    assert_eq!((updated, removed), (vec![], vec![]));
}
