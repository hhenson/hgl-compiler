//! The programs of `keys.hgl`: `map` over a dictionary whose keys are texts, or a
//! struct of the program's own (TYPE-1, MAP-1).
//!
//! The source is generic in the key. `stored!` defines no generic struct, but a
//! `Box` may lie in a graph whatever it holds, so the nodes that are generic are
//! boxes of a plain struct.

use hgl_engine::types::Str;
use hgl_engine::{
    Cx, Dict, Fault, In, Join, Key, NodeDesc, Out, Piece, Place, Time, Wakes, Wire, Wiring, stored,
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

const MAP: &NodeDesc = &desc("map", 12);
const JOINED: &NodeDesc = &desc("map", 20);

/// What a source does, and when, in microseconds after the start: an entry is
/// written, or removed with `None`.
pub type Script<K> = Vec<(Time, Vec<(K, Option<i64>)>)>;

/// A source that plays a script. The script is its `const`.
pub struct Play {
    at: usize,
    from: Time,
    wakes: Wakes,
}

/// The source for keys of `K`: a type of its own, as a node has one output type.
pub struct PlayOf<K>(Play, std::marker::PhantomData<fn() -> K>);

impl<K: Key> PlayOf<K> {
    /// Asks for the wake of the next step.
    fn wait(&mut self, script: &Script<K>) {
        if let Some((time, _)) = script.get(self.0.at) {
            self.0.wakes.at(self.0.from + time);
        }
    }
}

impl<K: Key> Piece for Box<PlayOf<K>> {
    const DESC: &'static NodeDesc = &desc("play", 1);
    const STARTS: bool = true;
    type Consts = Box<Script<K>>;
    type In = ();
    type Out = Dict<K, i64>;

    fn init(_: &Self::Consts) -> Result<Self, Fault> {
        let play = Play {
            at: 0,
            from: 0,
            wakes: Wakes::new(),
        };
        Ok(Box::new(PlayOf(play, std::marker::PhantomData)))
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.0.wakes)
    }

    fn start(&mut self, script: &Self::Consts, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.0.from = cx.now();
        self.wait(script);
        Ok(())
    }

    fn run(
        &mut self,
        script: &Self::Consts,
        (): (),
        out: &mut Out<'_, Self::Out>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        for (key, value) in &script[self.0.at].1 {
            match value {
                Some(value) => out.set(key.clone(), *value),
                None => out.remove(key.clone()),
            }
        }
        self.0.at += 1;
        self.wait(script);
        Ok(())
    }
}

/// Wires a source that plays `script`.
pub fn play<K: Key>(wiring: &mut Wiring, script: Script<K>) -> Wire<Dict<K, i64>> {
    wiring.node::<Box<PlayOf<K>>>(Box::new(script), ())
}

/// 1 for the key that the programs look for.
fn is_north(key: &Str) -> i64 {
    i64::from(key.as_str() == "north")
}

stored! {
    /// `tagged` of `keys.hgl`.
    pub struct Tagged { seen: i64 }
}
impl Piece for Tagged {
    const DESC: &'static NodeDesc = &desc("tagged", 5);
    type Consts = ();
    type In = (Str, i64);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Tagged { seen: 0 })
    }

    fn run(
        &mut self,
        (): &(),
        (key, v): (In<'_, Str>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let (Some(key), Some(v)) = (key.value(), v.value()) {
            self.seen += 1;
            out.write(v * 100 + self.seen * 10 + is_north(key));
        }
        Ok(())
    }
}

stored! {
    /// `both` of `keys.hgl`.
    pub struct Both {}
}
impl Piece for Both {
    const DESC: &'static NodeDesc = &desc("both", 14);
    type Consts = ();
    type In = (Str, i64, i64);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Both {})
    }

    fn run(
        &mut self,
        (): &(),
        (key, a, b): (In<'_, Str>, In<'_, i64>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let Some(key) = key.value() {
            let or_zero = |side: In<'_, i64>| side.value().copied().unwrap_or(0);
            out.write(or_zero(a) * 100 + or_zero(b) * 10 + is_north(key));
        }
        Ok(())
    }
}

stored! {
    /// `at_desk` of `keys.hgl`.
    pub struct AtDesk { seen: i64 }
}
impl Piece for AtDesk {
    const DESC: &'static NodeDesc = &desc("at_desk", 29);
    type Consts = ();
    type In = (Desk, i64);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(AtDesk { seen: 0 })
    }

    fn run(
        &mut self,
        (): &(),
        (key, v): (In<'_, Desk>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let (Some(key), Some(v)) = (key.value(), v.value()) {
            self.seen += 1;
            out.write(v * 1000 + key.floor * 10 + self.seen);
        }
        Ok(())
    }
}

/// `map(P, d)`, for a `P` that takes the key and the entry.
pub fn over<K, P>(wiring: &mut Wiring, d: Script<K>) -> Wire<Dict<K, i64>>
where
    K: Key,
    P: Piece<Consts = (), In = (K, i64), Out = i64>,
{
    let d = play(wiring, d);
    wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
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
    over::<Str, Tagged>(wiring, d)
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
    over::<Desk, AtDesk>(wiring, d)
}
