//! The programs of `keys.hgl`: `map` over a dictionary whose keys are texts, or a
//! struct of the program's own (TYPE-1, MAP-1).
//!
//! The source is generic in the key. `stored!` defines no generic struct, but a
//! `Box` may lie in a graph whatever it holds, so the nodes that are generic are
//! boxes of a plain struct.

use std::marker::PhantomData;

use hgl_engine::types::Str;
use hgl_engine::{
    Cx, Dict, Fault, In, Join, Key, NodeDesc, Out, Piece, Place, Time, Wire, Wiring, stored,
    value_struct,
};

const fn desc(name: &'static str, line: u32) -> NodeDesc {
    let file = "keys.hgl";
    let at = Place { file, line };
    NodeDesc { name, at }
}

stored! {
    /// A place in a building: a key of two parts, of two types.
    #[derive(Clone, Default, PartialEq, Eq, Hash)]
    pub struct Desk { pub city: Str, pub floor: i64 }
}
value_struct! { impl Desk, 1, bench::keys::Desk { city: Str, floor: i64 } }

/// The calls of `map` in `by_text`, `joined` and `by_desk`.
pub const BY_TEXT: &NodeDesc = &desc("map", 12);
pub const JOINED: &NodeDesc = &desc("map", 21);
pub const BY_DESK: &NodeDesc = &desc("map", 36);

/// The edits of one cycle: an entry is written, or removed with `None`.
type Edits<K> = Vec<(K, Option<i64>)>;

/// What a source does, and when, in microseconds after the start.
pub type Script<K> = Vec<(Time, Edits<K>)>;

/// Applies the edits that it reads. It is a type for each `K`, as a node has one
/// output type.
struct Edit<K>(PhantomData<fn() -> K>);

impl<K: Key> Piece for Box<Edit<K>> {
    const DESC: &'static NodeDesc = &desc("edit", 1);
    type Consts = ();
    type In = (Box<Edits<K>>,);
    type Out = Dict<K, i64>;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Box::new(Edit(PhantomData)))
    }

    fn run(
        &mut self,
        (): &(),
        (edits,): (In<'_, Box<Edits<K>>>,),
        out: &mut Out<'_, Self::Out>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        for (key, value) in edits.value().into_iter().flat_map(|edits| edits.iter()) {
            match value {
                Some(value) => out.set(key.clone(), *value),
                None => out.remove(key.clone()),
            }
        }
        Ok(())
    }
}

/// Wires a source that plays `script`.
pub fn play<K: Key>(wiring: &mut Wiring, script: Script<K>) -> Wire<Dict<K, i64>> {
    let cells = script
        .into_iter()
        .map(|(time, edits)| (time, Box::new(edits)));
    let edits = wiring.replay(cells.collect());
    wiring.node::<Box<Edit<K>>>((), (edits,))
}

/// 1 for the key that the programs look for.
fn is_north(key: &Str) -> i64 {
    i64::from(key.as_str() == "north")
}

node! {
    /// `tagged` of `keys.hgl`.
    Tagged, 5, { seen: i64 = 0 },
    (key: Str, v: i64) -> i64,
    |own, out, _cx| {
        if let (Some(key), Some(v)) = (key.value(), v.value()) {
            own.seen += 1;
            out.write(v * 100 + own.seen * 10 + is_north(key));
        }
    }
}

node! {
    /// `both` of `keys.hgl`.
    Both, 14, {},
    (key: Str, a: i64, b: i64) -> i64,
    |_own, out, _cx| {
        if let Some(key) = key.value() {
            let [a, b] = [a, b].map(|side| side.value().copied().unwrap_or(0));
            out.write(a * 100 + b * 10 + is_north(key));
        }
    }
}

node! {
    /// `at_desk` of `keys.hgl`.
    AtDesk, 29, { seen: i64 = 0 },
    (key: Desk, v: i64) -> i64,
    |own, out, _cx| {
        if let (Some(key), Some(v)) = (key.value(), v.value()) {
            own.seen += 1;
            out.write(v * 1000 + key.floor * 10 + own.seen);
        }
    }
}

/// `map(P, d)` at `map`, for a `P` that takes the key and the entry.
pub fn over<K, P>(wiring: &mut Wiring, map: &'static NodeDesc, d: Script<K>) -> Wire<Dict<K, i64>>
where
    K: Key,
    P: Piece<Consts = (), In = (K, i64), Out = i64>,
{
    let d = play(wiring, d);
    wiring.map(map, Join::Inner, (d,), |inner, (v,)| {
        let key = inner.key();
        inner.node::<P>((), (key, v))
    })
}

/// A key that is longer than a `Str` keeps in its own bytes.
const STREET: &str = "a street with a name too long for the inline text";

/// A key as its text, with what is written to its entry.
type Written<'a> = (&'a str, Option<i64>);

/// The changes that the list of a test makes, by the text of the key.
fn texts(script: &[(Time, &[Written<'_>])]) -> Script<Str> {
    let entry = |(key, value): &Written<'_>| (Str::from(*key), *value);
    let step = |(time, acts): &(Time, &[_])| (*time, acts.iter().map(entry).collect());
    script.iter().map(step).collect()
}

/// `text_keys`. A list that gives a whole dictionary is written as the change
/// that it makes, here and below.
pub fn text_keys(wiring: &mut Wiring) -> Wire<Dict<Str, i64>> {
    let d = texts(&[
        (0, &[("north", Some(1)), ("south", Some(2))]),
        (1, &[(STREET, Some(3)), ("north", None)]),
        (3, &[("north", Some(4)), (STREET, Some(5)), ("south", None)]),
        (5, &[("", Some(6)), ("north", None)]),
    ]);
    over::<Str, Tagged>(wiring, BY_TEXT, d)
}

/// `text_keys_joined`.
pub fn text_keys_joined(wiring: &mut Wiring) -> Wire<Dict<Str, i64>> {
    let a = texts(&[
        (0, &[("north", Some(1)), ("south", Some(2))]),
        (1, &[("north", None)]),
        (3, &[("north", Some(4))]),
    ]);
    let b = texts(&[
        (0, &[("south", Some(5))]),
        (1, &[("north", Some(7)), ("south", None)]),
        (4, &[("north", None)]),
    ]);
    let (a, b) = (play(wiring, a), play(wiring, b));
    wiring.map(JOINED, Join::Outer, (a, b), |inner, (a, b)| {
        let key = inner.key();
        inner.node::<Both>((), (key, a, b))
    })
}

/// `struct_keys`.
pub fn struct_keys(wiring: &mut Wiring) -> Wire<Dict<Desk, i64>> {
    let desk = |city: &str, floor| Desk {
        city: city.into(),
        floor,
    };
    let d = vec![
        (
            0,
            vec![(desk("Bern", 1), Some(1)), (desk("Bern", 2), Some(2))],
        ),
        (1, vec![(desk("Rome", 1), Some(3)), (desk("Bern", 1), None)]),
        (
            3,
            vec![
                (desk("Bern", 1), Some(4)),
                (desk("Bern", 2), Some(5)),
                (desk("Rome", 1), None),
            ],
        ),
    ];
    over::<Desk, AtDesk>(wiring, BY_DESK, d)
}
