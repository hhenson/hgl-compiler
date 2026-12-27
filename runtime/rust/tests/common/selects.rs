//! Members that select from a dictionary around them, for the counts and the
//! bench: `map(fn(k) => item(d[k]), who)`.

use hgl_engine::{Cx, Dict, Fault, Join, NodeDesc, Out, Piece, Wakes, Wire, Wiring, stored};

use super::members::{INNER, MAP};
use super::refs::{Item, desc};

/// What a [`Churn`] does in each cycle after the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turn {
    /// Nothing.
    Quiet,
    /// It sets key 0.
    First,
    /// It sets its last key.
    Last,
    /// It sets one key after the other.
    Each,
    /// It sets all keys.
    All,
    /// The oldest key leaves, and a new one comes.
    Moves,
}

stored! {
    /// See [`churn`].
    pub struct Load { keys: i64, values: i64, turn: i64 }
}

/// A dictionary with so many keys from 0 on. The value of a key is the key and
/// the number of the cycle, below `values`.
pub fn churn(wiring: &mut Wiring, keys: i64, values: i64, turn: Turn) -> Wire<Dict<i64, i64>> {
    let turn = turn as i64;
    let load = Load { keys, values, turn };
    wiring.node::<Churn>(load, ())
}

stored! {
    /// The source of [`churn`].
    pub struct Churn { at: i64, wakes: Wakes }
}
impl Piece for Churn {
    const DESC: &'static NodeDesc = &desc("churn", 40);
    const STARTS: bool = true;
    type Consts = Load;
    type In = ();
    type Out = Dict<i64, i64>;

    fn init(_: &Load) -> Result<Self, Fault> {
        let wakes = Wakes::new();
        Ok(Churn { at: 0, wakes })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, _: &Load, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wakes.at(cx.now());
        Ok(())
    }

    fn run(
        &mut self,
        load: &Load,
        (): (),
        out: &mut Out<'_, Dict<i64, i64>>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let (at, keys) = (self.at, load.keys);
        self.at += 1;
        let mut set = |key: i64| out.set(key, (key + at) % load.values);
        const FIRST: i64 = Turn::First as i64;
        const LAST: i64 = Turn::Last as i64;
        const EACH: i64 = Turn::Each as i64;
        const ALL: i64 = Turn::All as i64;
        const MOVES: i64 = Turn::Moves as i64;
        match load.turn {
            _ if at == 0 => (0..keys).for_each(set),
            FIRST => set(0),
            LAST => set(keys - 1),
            EACH => set(at * 7919 % keys),
            ALL => (0..keys).for_each(set),
            MOVES => {
                set(at - 1 + keys);
                out.remove(at - 1);
            }
            _ => {}
        }
        self.wakes.at(cx.now() + 1);
        Ok(())
    }
}

/// `map(fn(k) => item(d[k]), who)`
pub fn chosen(
    wiring: &mut Wiring,
    who: Wire<Dict<i64, i64>>,
    d: Wire<Dict<i64, i64>>,
) -> Wire<Dict<i64, i64>> {
    wiring.map(MAP, Join::Inner, (who,), |inner, (key,)| {
        let d = inner.outer_dict(d);
        let selected = inner.select(d, key);
        inner.node::<Item>((), (selected,))
    })
}

/// The same without the selection: `map(item, who)`.
pub fn owned(wiring: &mut Wiring, who: Wire<Dict<i64, i64>>) -> Wire<Dict<i64, i64>> {
    wiring.map(MAP, Join::Inner, (who,), |inner, (value,)| {
        inner.node::<Item>((), (value,))
    })
}

/// `map(fn(row) => map(fn(k) => item(d[k]), row), rows)`, where each row has the
/// keys `who`.
pub fn chosen_inside(
    wiring: &mut Wiring,
    rows: Wire<Dict<i64, i64>>,
    who: Wire<Dict<i64, i64>>,
    d: Wire<Dict<i64, i64>>,
) -> Wire<Dict<i64, Dict<i64, i64>>> {
    wiring.map(MAP, Join::Inner, (rows,), |inner, _| {
        let (who, d) = (inner.outer(who), inner.outer_dict(d));
        inner.map(INNER, Join::Inner, (who,), |inner, (key,)| {
            let d = inner.outer_dict(d);
            let selected = inner.select(d, key);
            inner.node::<Item>((), (selected,))
        })
    })
}
