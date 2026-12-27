//! The programs of `keyed.hgl`, the baseline programs of hgl-compiler#2929 with
//! a dictionary, as the emitter will write them.

use hgl_engine::{
    Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, Place, Wakes, Wire, Wiring, stored,
};

use super::{Every, Ticking, every, step};

/// A place in `keyed.hgl`.
const fn at(line: u32) -> Place {
    let file = "keyed.hgl";
    Place { file, line }
}

stored! {
    /// What a [`Changes`] gives: `n` ticks, the first one with all of `keys`
    /// keys.
    pub struct Load {
        pub(super) n: i64,
        pub(super) keys: i64,
        pub(super) moves: bool,
        pub(super) every: bool,
    }
}

/// Then one key changes at a time.
pub const fn one_key(n: i64, keys: i64) -> Load {
    let (moves, every) = (false, false);
    Load {
        n,
        keys,
        moves,
        every,
    }
}

/// Then every key changes each time.
pub const fn every_key(n: i64, keys: i64) -> Load {
    let every = true;
    Load {
        every,
        ..one_key(n, keys)
    }
}

/// Then the oldest key leaves each time, and a new one comes.
pub const fn moving(n: i64, keys: i64) -> Load {
    let moves = true;
    Load {
        moves,
        ..one_key(n, keys)
    }
}

stored! {
    /// `one_key`, `every_key`, and one more.
    pub struct Changes { at: i64, wakes: Wakes }
}
impl Piece for Changes {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "changes",
        at: at(10),
    };
    const STARTS: bool = true;
    type Consts = Load;
    type In = ();
    type Out = Dict<i64, i64>;

    fn init(_: &Load) -> Result<Self, Fault> {
        Ok(Changes {
            at: 0,
            wakes: Wakes::new(),
        })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, _: &Load, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wakes.at(cx.now() + 1);
        Ok(())
    }

    fn run(
        &mut self,
        load: &Load,
        (): (),
        out: &mut Out<'_, Dict<i64, i64>>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.at += 1;
        let (at, keys) = (self.at, load.keys);
        if at == 1 || load.every {
            (0..keys).for_each(|key| out.set(key, at + key));
        } else if load.moves {
            out.remove(at - 2);
            out.set(at - 2 + keys, at);
        } else {
            out.set((at * 7919) % keys, at);
        }
        if at < load.n {
            self.wakes.at(cx.now() + 1);
        }
        Ok(())
    }
}

stored! {
    /// `check_dict`: one value at tick `n`, a checksum of all that `value`
    /// published. The order of the keys does not count.
    pub struct CheckDict { sum: i64 }
}
impl Piece for CheckDict {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "check_dict",
        at: at(20),
    };
    type Consts = i64;
    type In = (Dict<i64, i64>, i64);
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(CheckDict { sum: 7 })
    }

    fn run(
        &mut self,
        n: &i64,
        (value, tick): (In<'_, Dict<i64, i64>>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(tick) = tick.value() else {
            return Ok(());
        };
        if value.modified() {
            for (key, item) in value.updated() {
                let item = item.value().copied().unwrap_or_default();
                self.sum = (self.sum + key * 31 + item) % 1_000_000_007;
            }
        }
        if tick == n {
            out.write(self.sum);
        }
        Ok(())
    }
}

stored! {
    /// How often `value` ticked.
    pub struct Counted { count: i64 }
}
impl Piece for Counted {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "counted",
        at: at(30),
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Counted { count: 0 })
    }

    fn run(
        &mut self,
        (): &(),
        (value,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if value.valid() {
            self.count += 1;
            out.write(self.count);
        }
        Ok(())
    }
}

stored! {
    /// `step` of two connections, as a node.
    pub struct Sum {}
}
impl Piece for Sum {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "step",
        at: at(40),
    };
    type Consts = ();
    type In = (i64, i64);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Sum {})
    }

    fn run(
        &mut self,
        (): &(),
        (left, right): (In<'_, i64>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let (Some(&left), Some(&right)) = (left.value(), right.value()) {
            out.write(step(left, right)?);
        }
        Ok(())
    }
}

/// `child(value) => step(step(value, 1), counted(value))`
pub fn child(wiring: &mut Wiring, value: Wire<i64>) -> Wire<i64> {
    let stepped = wiring.node::<super::Step>(1, (value,));
    let counted = wiring.node::<Counted>((), (value,));
    wiring.node::<Sum>((), (stepped, counted))
}

/// `map(child, d)`
pub fn mapped(wiring: &mut Wiring, dict: Wire<Dict<i64, i64>>) -> Wire<Dict<i64, i64>> {
    const MAP: &NodeDesc = &NodeDesc {
        name: "map",
        at: at(50),
    };
    wiring.map(MAP, Join::Inner, (dict,), |inner, (value,)| {
        child(inner, value)
    })
}

/// A source, with a `map` over it or without, and the checksum as the result.
pub fn checked(load: Load, map: bool) -> Wiring {
    checked_with::<Ticking, Changes>(load, map)
}

/// Wire the same graph over either the timer fixtures or the SOURCE-3 bodies.
pub(super) fn checked_with<T, D>(load: Load, map: bool) -> Wiring
where
    T: Piece<Consts = Every, In = (), Out = i64>,
    D: Piece<Consts = Load, In = (), Out = Dict<i64, i64>>,
{
    let mut wiring = Wiring::new();
    let n = load.n;
    let tick = wiring.node::<T>(every(1, n), ());
    let mut dict = wiring.node::<D>(load, ());
    if map {
        dict = mapped(&mut wiring, dict);
    }
    let sum = wiring.node::<CheckDict>(n, (dict, tick));
    wiring.result(sum);
    wiring
}
