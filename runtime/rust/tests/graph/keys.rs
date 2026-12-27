//! `map` over keys of any type (TYPE-1, MAP-1, MAP-5): the programs of `keys.hgl`,
//! and one random program over three types of key, whose members must do the
//! same. That of numbers is checked against a model in `maps.rs`.

use std::collections::BTreeMap;

use hgl_engine::types::{Str, Value};
use hgl_engine::{Cx, Dict, Fault, In, Key, NodeDesc, Out, Piece, Wiring};

use crate::common::keys::{self, Desk, Script, over};
use crate::common::members::{MAP, Random, cells, desc};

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

/// The cells of the program over `script`, with numbers for the keys.
fn cells_of<K: Numbered>(script: &Script<i64>) -> Vec<String> {
    let steps = script.iter().map(|(time, acts)| {
        let acts = acts.iter().map(|(key, value)| (K::of(*key), *value));
        (*time, acts.collect())
    });
    let mut wiring = Wiring::new();
    let made = over::<K, Box<Seen<K>>>(&mut wiring, MAP, steps.collect());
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
