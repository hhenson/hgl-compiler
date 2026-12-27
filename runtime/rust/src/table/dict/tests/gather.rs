//! TIME-2, TIME-7. Run the same trace on the output of a node and on the table's
//! dictionary itself. Compare keys and publications, never the slot numbers.

use super::{Dict, Updated};
use crate::memory::Stamped;
use crate::table::slots::Seen;
use crate::views::{Evaluation, In, News, Time};

struct Stores {
    output: Stamped<crate::Dict<i64, i64>>,
    new: Dict<i64, i64>,
}

#[derive(Default)]
struct Reader {
    old: Seen,
    new: Seen,
}

impl Stores {
    fn new() -> Self {
        Self {
            output: Stamped::never(crate::Dict::default()),
            new: Dict::default(),
        }
    }

    fn set(&mut self, now: Time, key: i64, value: i64) {
        Evaluation::new(&mut self.output, now).set(key, value);
        self.new.evaluate(now, |out| out.set(key, value)).unwrap();
    }

    // These walks publish or remove entries. None means a loss.
    fn check(
        &self,
        reader: &mut Reader,
        now: Time,
        replaced: bool,
        expected: &[(i64, Option<i64>)],
    ) {
        let keys = self.output.inside().slots();
        let table = &self.new.table;
        assert_eq!(reader.old.replaced(keys), replaced);
        assert_eq!(reader.new.replaced(table), replaced);
        let (old_replaced, old) = reader.old.gather(keys, now);
        let (new_replaced, new) = reader.new.gather(table, now);
        assert_eq!((old_replaced, new_replaced), (replaced, replaced));
        let old = old.iter().map(|&at| {
            assert_eq!(keys.look(at).news, News::Value);
            let key = *keys.look(at).key;
            let entry = In::new(&self.output, now).get(key);
            (key, entry.and_then(|value| value.value().copied()))
        });
        let changes = new.iter().map(|&at| {
            assert!(table.latest_change(at, now).entry);
            (*table.key(at), self.new.value(at).copied())
        });
        assert_eq!(old.collect::<Vec<_>>(), expected);
        assert_eq!(changes.collect::<Vec<_>>(), expected);
        if !expected.is_empty() {
            assert!(std::ptr::eq(new, table.latest(now)));
        }
    }

    fn updates(&self, now: Time, expected: &[(i64, i64)]) {
        let view = In::new(&self.output, now);
        assert!(view.removed().next().is_none());
        let mut old: Vec<_> = view
            .updated()
            .map(|(k, v)| (k, *v.value().unwrap()))
            .collect();
        let mut new: Vec<_> = self
            .new
            .delta(now)
            .unwrap()
            .map(|change| {
                let Updated(k, v) = change else {
                    panic!("unexpected removal")
                };
                (*k, *v)
            })
            .collect();
        old.sort_unstable();
        new.sort_unstable();
        assert_eq!(old, expected);
        assert_eq!(new, expected);
    }
}

/// TIME-2, TIME-7. A rewalk does not replay A or hide it from cycle readers.
#[test]
fn gather_delivers_each_writer_revision_once() {
    let mut stores = Stores::new();
    let mut readers = [Reader::default(), Reader::default()];
    for (key, value) in [(1, 11), (2, 22)] {
        stores.set(10, key, value);
        for reader in &mut readers {
            stores.check(reader, 10, false, &[(key, Some(value))]);
            stores.check(reader, 10, false, &[]);
        }
    }
    stores.updates(10, &[(1, 11), (2, 22)]);

    Evaluation::new(&mut stores.output, 10).remove(3);
    stores.new.evaluate(10, |_| {});
    for reader in &mut readers {
        stores.check(reader, 10, false, &[]);
    }
    stores.updates(10, &[(1, 11), (2, 22)]);
}

/// END-10, TYPE-16. A replacement can have the same time and writer revision.
#[test]
fn gather_detects_replacement_at_equal_revision() {
    let mut reader = Reader::default();
    let mut first = Stores::new();
    first.set(10, 1, 11);
    first.check(&mut reader, 10, false, &[(1, Some(11))]);
    let mut second = Stores::new();
    second.set(10, 2, 22);
    second.check(&mut reader, 10, true, &[(2, Some(22))]);
    second.check(&mut reader, 10, false, &[]);
    // A new reader in the following cycle must not receive yesterday's walk.
    second.check(&mut Reader::default(), 11, false, &[]);
}

/// END-5, END-10, TIME-7. Loss and publication on two walks end the old
/// designation but leave just one publication in the cycle delta.
#[test]
fn gather_keeps_renewal_separate_from_cycle_delta() {
    let mut stores = Stores::new();
    let mut reader = Reader::default();
    stores.set(9, 1, 11);
    stores.check(&mut reader, 9, false, &[(1, Some(11))]);
    let keys = stores.output.inside().slots();
    let old = keys.entry_id(keys.member(&1).unwrap());
    let new = stores.new.id(&1).unwrap();

    Evaluation::new(&mut stores.output, 10).remove(1);
    stores.new.evaluate(10, |out| out.remove(&1));
    stores.check(&mut reader, 10, false, &[(1, None)]);
    stores.check(&mut reader, 10, false, &[]);
    stores.set(10, 1, 12);
    stores.check(&mut reader, 10, false, &[(1, Some(12))]);
    stores.check(&mut reader, 10, false, &[]);
    assert!(stores.output.inside().named(old).is_none());
    assert!(stores.new.table.resolve(new).is_none());
    stores.updates(10, &[(1, 12)]);
}

/// MAP-10. A member without a value wakes a key reader exactly once.
#[test]
fn gather_includes_a_key_without_an_entry_value() {
    let mut dict = Dict::<i64, i64>::default();
    let mut reader = Seen::default();
    dict.evaluate(10, |out| out.enter(7)).unwrap();
    let table = &dict.table;
    let (replaced, slots) = reader.gather(table, 10);
    assert!(!replaced);
    let &[at] = slots else {
        panic!("expected one key")
    };
    assert_eq!(*table.key(at), 7);
    assert!(table.held(at) && !table.valid(at));
    let change = table.latest_change(at, 10);
    assert!(change.key && !change.entry);
    assert!(dict.delta(10).is_none());
    assert_eq!(reader.gather(table, 10), (false, &[][..]));
}
