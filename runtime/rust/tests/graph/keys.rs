//! `map` over keys of any type (TYPE-1, MAP-1, MAP-5): the programs of `keys.hgl`,
//! and random programs over three types of key, which must do the same. Those of
//! numbers are checked against a model in `maps.rs` and `refs_model`.

use std::collections::BTreeMap;
use std::marker::PhantomData;

use hgl_engine::types::{Str, Value};
use hgl_engine::{
    Cx, Dict, Fault, In, Join, Key, Keyed, NodeDesc, Out, Piece, Ref, Time, Wire, Wiring, stored,
};

use crate::common::keys::{self, Desk, Script, over, play};
use crate::common::members::{INNER, MAP, OUTER, Random, cells, desc, maybe};
use crate::common::refs::{CountRef, Relay, Sample};

/// A key that stands for a number.
trait Numbered: Key {
    fn of(number: i64) -> Self;
    fn number(&self) -> i64;
}

impl Numbered for i64 {
    fn of(number: i64) -> Self {
        number
    }

    fn number(&self) -> i64 {
        *self
    }
}

/// Each third one is longer than a `Str` keeps in its own bytes.
impl Numbered for Str {
    fn of(number: i64) -> Self {
        let long = "a name that has its own allocation ";
        let name = if number % 3 == 0 { long } else { "" };
        format!("{name}{number}").as_str().into()
    }

    fn number(&self) -> i64 {
        let number = self.as_str().rsplit(' ').next();
        number.and_then(|text| text.parse().ok()).expect("a number")
    }
}

/// Many have one part in common.
impl Numbered for Desk {
    fn of(number: i64) -> Self {
        Desk {
            city: Str::of(number / 4),
            floor: number % 4,
        }
    }

    fn number(&self) -> i64 {
        self.city.number() * 4 + self.floor
    }
}

/// `v * 10_000 + key * 100 + seen`
struct Seen<K> {
    seen: i64,
    key: Option<K>,
}

impl<K: Numbered> Piece for Box<Seen<K>> {
    const DESC: &'static NodeDesc = &desc("seen", 90);
    type Consts = ();
    type In = (K, i64);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Box::new(Seen { seen: 0, key: None }))
    }

    fn run(
        &mut self,
        (): &(),
        (key, v): (In<'_, K>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let key = key.value().expect("a member has its key");
        // MAP-5. A member has one key for its life.
        assert!(self.key.get_or_insert_with(|| key.clone()) == key);
        if let Some(v) = v.value() {
            self.seen += 1;
            out.write(v * 10_000 + key.number() * 100 + self.seen);
        }
        Ok(())
    }
}

/// The same script with keys of `K`.
fn keyed_by<K: Numbered>(script: &Script<i64>) -> Script<K> {
    let steps = script.iter().map(|(time, acts)| {
        let acts = acts.iter().map(|(key, value)| (K::of(*key), *value));
        (*time, acts.collect())
    });
    steps.collect()
}

/// The cells of the program over `script`, with numbers for the keys.
fn cells_of<K: Numbered>(script: &Script<i64>) -> Vec<String> {
    let mut wiring = Wiring::new();
    let made = over::<K, Box<Seen<K>>>(&mut wiring, MAP, keyed_by(script));
    wiring.result(made);
    let (cells, ended) = cells(wiring, |input: In<'_, Dict<K, i64>>| {
        let entry = |(key, entry): (K, In<'_, i64>)| (key.number(), entry.value().copied());
        let updated: BTreeMap<_, _> = input.updated().map(entry).collect();
        let mut removed: Vec<_> = input.removed().map(|key| key.number()).collect();
        removed.sort_unstable();
        let held = input.keys().map(|key| {
            let entry = input.get(key.clone()).expect("the key is there");
            (key.number(), entry.value().copied())
        });
        let held: BTreeMap<_, _> = held.collect();
        format!("{updated:?} -{removed:?} of {held:?}")
    });
    assert_eq!(ended, Ok(()));
    cells
}

#[test]
fn members_do_the_same_whatever_the_type_of_their_key() {
    let (seeds, steps) = if cfg!(miri) { (1, 20) } else { (12, 400) };
    for seed in 0..seeds {
        let mut random = Random::new(seed);
        let step = |time| {
            let act = |_| {
                let key = random.below(40);
                (key, (random.below(3) != 0).then(|| random.below(1000)))
            };
            (time, (0..4).map(act).collect())
        };
        let script: Script<i64> = (0..steps).map(step).collect();
        let numbers = cells_of::<i64>(&script);
        assert!(numbers.len() as i64 > steps / 2, "of seed {seed}");
        assert_eq!(cells_of::<Str>(&script), numbers, "of seed {seed}");
        assert_eq!(cells_of::<Desk>(&script), numbers, "of seed {seed}");
    }
}

/// `when { return d[key] }`, after it named another entry, which counts for
/// nothing (END-5).
struct EntryOf<K>(PhantomData<fn() -> K>);

impl<K: Numbered> Piece for Box<EntryOf<K>> {
    const DESC: &'static NodeDesc = &desc("entry_of", 91);
    const PASSIVE: u64 = 0b100;
    type Consts = ();
    type In = (K, i64, Keyed<K, i64>);
    type Out = Ref<i64>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Box::new(EntryOf(PhantomData)))
    }

    fn run(
        &mut self,
        (): &(),
        (key, _, d): <Self::In as hgl_engine::Inputs>::Views<'_>,
        out: &mut Out<'_, Ref<i64>>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let Some(key) = key.value() {
            out.name(d.at(K::of(0)));
            out.name(d.at(key.clone()));
        }
        Ok(())
    }
}

node! {
    /// How often it woke, then each input in three digits: 0 without a value.
    Row, 92, { count: i64 = 0 },
    (a: i64, b: i64, c: i64, d: i64, e: i64) -> i64,
    |own, out, _cx| {
        own.count += 1;
        let digits = [a, b, c, d, e].map(|input| input.value().map_or(0, |value| value % 999 + 1));
        out.write(digits.into_iter().fold(own.count, |row, digits| row * 1000 + digits));
    }
}

/// The sources of the references, in the graph at hand.
struct Around<K> {
    d: Wire<Dict<K, i64>>,
    take: Wire<i64>,
    /// What a reference around names.
    named: Wire<i64>,
}

impl<K: Numbered> Around<K> {
    fn inside(&self, inner: &mut Wiring) -> Self {
        Around {
            d: inner.outer_dict(self.d),
            take: inner.outer(self.take),
            named: inner.outer_ref(self.named),
        }
    }

    /// Selects by `key` in the graph and in a node, keeps an entry, and follows the
    /// reference around.
    fn row(&self, wiring: &mut Wiring, key: Wire<K>) -> Wire<i64> {
        let selected = wiring.select(self.d, key);
        let entry = wiring.node::<Box<EntryOf<K>>>((), (key, self.take, self.d));
        let entry = wiring.follow(entry);
        let kept = wiring.node::<Sample>((), (self.take, selected));
        let kept = wiring.follow(kept);
        let passed = wiring.node::<Relay>((), (self.named,));
        let passed = wiring.follow(passed);
        let told = wiring.node::<CountRef>((), (entry,));
        wiring.node::<Row>((), (selected, entry, kept, passed, told))
    }
}

/// What a random program of references is given: `who` has the members, `d` what
/// they select from, `keys` what the root selects, and `take` when an entry is kept.
struct Selecting {
    who: Script<i64>,
    d: Script<i64>,
    keys: Vec<(Time, i64)>,
    take: Vec<(Time, Option<i64>)>,
}

/// Its cells: those of the root, of its members, and of members of members. The
/// wants of these go through both hosts.
fn selections_of<K: Numbered>(given: &Selecting) -> [Vec<String>; 3] {
    [0, 1, 2].map(|depth| {
        let mut wiring = Wiring::new();
        let who = play(&mut wiring, keyed_by::<K>(&given.who));
        let d = play(&mut wiring, keyed_by::<K>(&given.d));
        let keys = given.keys.iter().map(|(time, key)| (*time, K::of(*key)));
        let key = wiring.replay(keys.collect());
        let take = maybe(&mut wiring, given.take.clone());
        let named = wiring.select(d, key);
        let around = Around { d, take, named };
        if depth == 0 {
            let made = around.row(&mut wiring, key);
            wiring.result(made);
            return ended(cells(wiring, |row: In<'_, i64>| {
                format!("{:?}", row.value())
            }));
        }
        if depth == 1 {
            let made = wiring.map(MAP, Join::Inner, (who,), |inner, _| {
                let (around, key) = (around.inside(inner), inner.key());
                around.row(inner, key)
            });
            wiring.result(made);
            return ended(cells(wiring, rows::<K>));
        }
        let made = wiring.map(OUTER, Join::Inner, (who,), |outer, _| {
            let (around, who) = (around.inside(outer), outer.outer(who));
            outer.map(INNER, Join::Inner, (who,), |inner, _| {
                let (around, key) = (around.inside(inner), inner.key());
                around.row(inner, key)
            })
        });
        wiring.result(made);
        ended(cells(wiring, |all: In<'_, Dict<K, Dict<K, i64>>>| {
            let row = |(key, row): (K, In<'_, Dict<K, i64>>)| (key.number(), rows(row));
            let updated: BTreeMap<_, _> = all.updated().map(row).collect();
            format!("{updated:?} -{:?}", numbers(all.removed()))
        }))
    })
}

fn ended((cells, ended): (Vec<String>, Result<(), hgl_engine::Failures>)) -> Vec<String> {
    assert_eq!(ended, Ok(()));
    cells
}

/// The keys as numbers, in their order.
fn numbers<K: Numbered>(keys: impl Iterator<Item = K>) -> Vec<i64> {
    let mut numbers: Vec<_> = keys.map(|key| key.number()).collect();
    numbers.sort_unstable();
    numbers
}

/// What changed in a dictionary of rows.
fn rows<K: Numbered>(rows: In<'_, Dict<K, i64>>) -> String {
    let entry = |(key, entry): (K, In<'_, i64>)| (key.number(), entry.value().copied());
    let updated: BTreeMap<_, _> = rows.updated().map(entry).collect();
    format!("{updated:?} -{:?}", numbers(rows.removed()))
}

/// TIME-10, END-10, FN-16, TYPE-1. The key by which a graph or a node selects an
/// entry may be of any type, at every depth.
#[test]
fn references_do_the_same_whatever_the_type_of_the_key() {
    let (seeds, steps) = if cfg!(miri) { (1, 12) } else { (8, 300) };
    for seed in 0..seeds {
        let mut random = Random::new(seed);
        let mut script = |keys: u64, one_in: u64| -> Script<i64> {
            let step = |time| {
                let act = |_| {
                    let key = random.below(keys);
                    (key, (random.below(3) != 0).then(|| random.below(900)))
                };
                let acts = (0..2).map(act).collect();
                (random.below(one_in) == 0).then_some((time, acts))
            };
            (0..steps).filter_map(step).collect()
        };
        // The members select keys that `d` may lack, and `d` has others.
        let (who, d) = (script(5, 4), script(7, 1));
        let keys = (0..steps).step_by(3).map(|time| (time, random.below(7)));
        let keys = keys.collect();
        let take = (0..steps).step_by(5).map(|time| (time, Some(time)));
        let take = take.collect();
        let given = Selecting { who, d, keys, take };
        let numbers = selections_of::<i64>(&given);
        for cells in &numbers {
            assert!(
                cells.len() as i64 > steps / 6 || cfg!(miri),
                "of seed {seed}"
            );
        }
        assert_eq!(selections_of::<Str>(&given), numbers, "of seed {seed}");
        assert_eq!(selections_of::<Desk>(&given), numbers, "of seed {seed}");
    }
}

/// FN-16, TYPE-1. One node may name entries of dictionaries whose keys are of
/// several types, and each candidate keeps its own.
#[test]
fn one_reference_names_entries_by_keys_of_two_types() {
    let desk = |floor| Desk {
        city: "Bern".into(),
        floor,
    };
    let mut wiring = Wiring::new();
    let which = wiring.replay(vec![(0, 1), (1, 2), (3, 3), (5, 1)]);
    let texts = vec![
        (0, vec![(Str::from("a"), Some(10))]),
        (2, vec![(Str::from("a"), Some(11))]),
    ];
    let desks = vec![
        (0, vec![(desk(1), Some(20))]),
        (2, vec![(desk(1), Some(21))]),
        (4, vec![(desk(2), Some(22))]),
    ];
    let (texts, desks) = (play(&mut wiring, texts), play(&mut wiring, desks));
    let named = wiring.node::<OneOfTwo>((), (which, texts, desks));
    let followed = wiring.follow(named);
    wiring.result(followed);
    let cells = ended(cells(wiring, |cell: In<'_, i64>| {
        format!("{:?}", cell.value())
    }));
    // Desk 2 is not there yet as it is named at 3.
    let expected = ["0 Some(10)", "1 Some(20)", "2 Some(21)", "3 lost None"];
    assert_eq!(cells[..4], expected);
    assert_eq!(cells[4..], ["4 Some(22)", "5 Some(11)"]);
}

node! {
    /// 1 names `"a"` of `texts`, and 2 and 3 the desks on floors 1 and 2.
    OneOfTwo, 93, {},
    (which: i64, texts: Keyed<Str, i64>, desks: Keyed<Desk, i64>) -> Ref<i64>,
    |_own, out, _cx| {
        let desk = |floor| Desk { city: "Bern".into(), floor };
        match which.value() {
            Some(1) => out.name(texts.at("a".into())),
            Some(which) => out.name(desks.at(desk(which - 1))),
            None => {}
        }
    }
    const PASSIVE: u64 = 0b110;
}

/// A failure names the place of its `map` in the program.
#[test]
fn the_maps_are_at_their_lines() {
    let source = include_str!("../baseline/keys.hgl");
    for (map, name) in [
        (keys::BY_TEXT, "by_text"),
        (keys::JOINED, "joined"),
        (keys::BY_DESK, "by_desk"),
    ] {
        let line = source.lines().nth(map.at.line as usize - 1).unwrap();
        assert!(line.starts_with(&format!("export fn {name}(")), "{line}");
        assert!(line.contains("=> map"), "{line}");
    }
}

/// hgraph's record of `keys.hgl` has the whole of it.
#[test]
fn the_programs_run_to_their_last_cell() {
    let last = |made: &[String]| made.last().cloned().expect("a cell");
    let mut wiring = Wiring::new();
    let made = keys::struct_keys(&mut wiring);
    wiring.result(made);
    let (cells, ended) = cells(wiring, |input: In<'_, Dict<Desk, i64>>| {
        let mut held: Vec<_> = input.keys().map(|key| key.text()).collect();
        held.sort_unstable();
        held.join(" ")
    });
    assert_eq!(ended, Ok(()));
    let desks = r#"3 Desk(city: "Bern", floor: 1) Desk(city: "Bern", floor: 2)"#;
    assert_eq!(last(&cells), desks);
}
