//! S1–S7 from memory-types §5. The reference model has no slots or
//! generations. A recorder and a second dictionary see only public deltas.

use super::*;
use crate::common::members::Random;
use crate::table::set::{KeyChange, Set};
use crate::types::{put, view};
use std::collections::{BTreeMap, BTreeSet};

type Members = BTreeSet<i64>;

#[derive(Clone, Default)]
struct Model {
    live: bool,
    keys: Members,
    // Generated value number and time of the last completed write.
    values: BTreeMap<i64, (i64, Time)>,
}

impl Model {
    fn valid(&self) -> bool {
        self.live && (self.keys.is_empty() || !self.values.is_empty())
    }

    // S1, S6. TIME-1, MAP-10. Check the whole and individual entries.
    fn check<V: Value>(&self, dict: &Dict<i64, V>, now: Time, make: fn(i64) -> V) {
        assert_eq!(dict.valid(), self.valid());
        let keys = dict.keys(now);
        assert_eq!(keys.valid(), self.live);
        assert_eq!(keys.members().copied().collect::<Members>(), self.keys);
        assert_eq!(dict.values().count(), self.values.len());
        for &k in &self.keys {
            let entry = dict.entry(&k, now);
            match self.values.get(&k) {
                Some(&(n, _)) => assert!(entry.value().unwrap().equal(&make(n))),
                None => assert!(entry.value().is_none()),
            }
        }
    }

    fn set(&mut self, k: i64, n: i64, now: Time, writes: &mut Members) {
        self.live = true;
        self.keys.insert(k);
        self.values.insert(k, (n, now));
        writes.insert(k);
    }

    // TIME-7. Check after each primitive, before the epilogue runs.
    fn walk<V: Value>(
        &mut self,
        out: &mut Write<'_, i64, V>,
        now: Time,
        make: fn(i64) -> V,
        rng: &mut Random,
    ) -> Members {
        let mut writes = Members::new();
        self.check(out.read(), now, make);
        for _ in 0..rng.below(if cfg!(miri) { 6 } else { 12 }) {
            let k = rng.below(96);
            let n = rng.below(8);
            match rng.below(64) {
                0 => {
                    out.invalidate();
                    *self = Self::default();
                    break;
                }
                1..=2 => {
                    let fresh: BTreeMap<_, _> = (0..rng.below(40))
                        .map(|_| (rng.below(96), rng.below(8)))
                        .collect();
                    let whole: Vec<_> = fresh.iter().map(|(&k, &n)| (k, make(n))).collect();
                    out.replace(&whole).unwrap();
                    *self = Self {
                        live: true,
                        ..Self::default()
                    };
                    for (k, n) in fresh {
                        self.set(k, n, now, &mut writes);
                    }
                }
                3..=9 => {
                    out.invalidate_entry(k);
                    self.values.remove(&k);
                    assert_eq!(out.set(k, make(n)), ERROR);
                    break;
                }
                10..=18 => {
                    out.enter(k).unwrap();
                    self.live = true;
                    self.keys.insert(k);
                }
                19..=30 => {
                    out.remove(&k);
                    self.keys.remove(&k);
                    self.values.remove(&k);
                }
                31..=39 => {
                    let other = (k + 1) % 96;
                    out.apply(&[(k, make(n))], &[other]).unwrap();
                    self.keys.remove(&other);
                    self.values.remove(&other);
                    self.set(k, n, now, &mut writes);
                }
                40..=42 => {
                    out.apply(&[], &[1000]).unwrap();
                    self.live = true;
                }
                _ => {
                    out.set(k, make(n)).unwrap();
                    self.set(k, n, now, &mut writes);
                }
            }
            self.check(out.read(), now, make);
        }
        writes
    }

    // S2. TIME-7, END-5. A repeat counts whenever the final value is present.
    fn diff<V: Value>(&self, old: &Self, writes: &Members, make: fn(i64) -> V) -> Delta<V> {
        let added = self.keys.difference(&old.keys).copied().collect();
        let gone = old.keys.difference(&self.keys).copied().collect();
        let updated = self
            .values
            .iter()
            .filter(|(k, _)| writes.contains(k))
            .map(|(&k, &(n, _))| (k, make(n)))
            .collect();
        let removed = old
            .values
            .keys()
            .filter(|k| !self.values.contains_key(k))
            .copied()
            .collect();
        (added, gone, updated, removed)
    }
}

type Delta<V> = (Vec<i64>, Vec<i64>, Vec<(i64, V)>, Vec<i64>);
// The signs distinguish loss, silence and publication (even empty).
type Record<V> = (i64, i64, Delta<V>);

fn collect<'a, V: Value>(
    keys: impl Iterator<Item = KeyChange<'a, i64>>,
    entries: impl Iterator<Item = Change<'a, i64, V>>,
) -> Delta<V> {
    let mut result = Delta::<V>::default();
    for key in keys {
        match key {
            KeyChange::Added(&k) => result.0.push(k),
            KeyChange::Removed(&k) => result.1.push(k),
        }
    }
    for entry in entries {
        match entry {
            Updated(&k, v) => result.2.push((k, v.clone())),
            Removed(&k) => result.3.push(k),
        }
    }
    // Compare sorted vectors so a duplicate cannot disappear.
    result.0.sort_unstable();
    result.1.sort_unstable();
    result.2.sort_unstable_by_key(|(k, _)| *k);
    result.3.sort_unstable();
    result
}

// S3. END-3, END-4. Whole loss suppresses that plane's delta.
fn visible<V>(mut delta: Delta<V>, current: &Model) -> Delta<V> {
    if !current.live {
        delta.0.clear();
        delta.1.clear();
    }
    if !current.valid() {
        delta.2.clear();
        delta.3.clear();
    }
    delta
}

// S4. Cross the 3a layout with the actual public changes on both planes.
fn record<V: Value>(dict: &Dict<i64, V>, now: Time) -> Vec<u8> {
    let keys = dict.keys(now);
    let key_delta = keys.delta();
    let values = dict.delta(now);
    let key_event = i64::from(key_delta.is_some()) - i64::from(keys.lost());
    let value_event = i64::from(values.is_some()) - i64::from(dict.lost(now));
    let delta = collect(
        key_delta.into_iter().flatten(),
        values.into_iter().flatten(),
    );
    let mut bytes = Vec::new();
    put(&(key_event, value_event, delta), &mut bytes).unwrap();
    bytes
}

// S5, S7. MAP-10. A replica of the whole value omits invalid children.
// The independent key reader still has them.
struct Replica<V> {
    keys: Set<i64>,
    values: Dict<i64, V>,
}

impl<V: Value> Replica<V> {
    fn new() -> Self {
        Self {
            keys: Set::default(),
            values: Dict::default(),
        }
    }

    fn apply(&mut self, now: Time, (keys, values, delta): Record<V>) {
        let (added, gone, updated, removed) = delta;
        self.keys.begin(now);
        match keys {
            1 => self.keys.apply(added, gone).unwrap(),
            -1 => self.keys.invalidate(),
            _ => {}
        }
        self.keys.finish();
        self.values.evaluate(now, |out| match values {
            1 => out.apply(&updated, &removed).unwrap(),
            -1 => out.invalidate(),
            _ => {}
        });
    }

    fn check(&self, now: Time, model: &Model, make: fn(i64) -> V) {
        let keys = self.keys.keys(now);
        assert_eq!(keys.valid(), model.live);
        assert_eq!(keys.members().copied().collect::<Members>(), model.keys);
        assert_eq!(self.values.valid(), model.valid());
        assert_eq!(self.values.values().count(), model.values.len());
        for (&k, &(n, _)) in &model.values {
            assert!(self.values.entry(&k, now).value().unwrap().equal(&make(n)));
        }
    }
}

fn event(before: bool, after: bool, changes: u32) -> i64 {
    i64::from(after && (!before || changes > 0)) - i64::from(before && !after)
}

fn laws<V: Value>(make: fn(i64) -> V) {
    let mut rng = Random::new(3569);
    let mut dict = Dict::default();
    let mut model = Model::default();
    let mut replica = Replica::new();
    let mut recording = Vec::new();
    for now in 1..=if cfg!(miri) { 3 } else { 600 } {
        let start = model.clone();
        let mut writes = Members::new();
        let mut expected = (0, 0);
        for _ in 0..=rng.below(3) {
            let before = model.clone();
            let changed = dict.evaluate(now, |out| model.walk(out, now, make, &mut rng));
            model.check(&dict, now, make);
            let delta = model.diff(&before, &changed, make);
            let counts = counts(&delta);
            let key_event = event(before.live, model.live, counts.keys);
            let value_event = event(before.valid(), model.valid(), counts.entries);
            if key_event != 0 {
                expected.0 = key_event;
            }
            if value_event != 0 {
                expected.1 = value_event;
            }
            assert!(
                collect(dict.keys(now).latest(), dict.latest(now)).equal(&visible(delta, &model))
            );
            for k in 0..96 {
                let child = dict.entry(&k, now);
                assert_eq!(child.held_before(), start.values.contains_key(&k));
                assert_eq!(child.last_modified(), model.values.get(&k).map(|x| x.1));
                assert_eq!(dict.keys(now).held_before(&k), start.keys.contains(&k));
            }
            writes.extend(changed);
        }
        let net = model.diff(&start, &writes, make);
        assert_eq!(dict.table.net(now), counts(&net));
        let bytes = record(&dict, now);
        let read = Record::<V>::own(view::<Record<V>>(&bytes).unwrap());
        assert_eq!((read.0, read.1), expected);
        assert!(read.2.equal(&visible(net, &model)));
        replica.apply(now, read);
        replica.check(now, &model, make);
        recording.push(bytes);
    }
    let mut replay = Replica::new();
    for (index, bytes) in recording.iter().enumerate() {
        replay.apply(
            index as Time + 1,
            Record::<V>::own(view::<Record<V>>(bytes).unwrap()),
        );
    }
    replay.check(recording.len() as Time, &model, make);
}

fn counts<V>((added, gone, updated, removed): &Delta<V>) -> Net {
    Net {
        keys: (added.len() + gone.len()) as u32,
        entries: (updated.len() + removed.len()) as u32,
    }
}

#[test]
fn scalar_text_and_struct_follow_the_seven_laws() {
    laws(|n| n as f64);
    laws(|n| Str::from(format!("a long non-inline symbol {n} €").as_str()));
    laws(|n| Quote {
        symbol: Str::from(if n % 2 == 0 { "bid" } else { "ask" }),
        prices: vec![n as f64; n as usize],
        volume: (n > 2).then_some(n),
    });
}
