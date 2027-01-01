//! The nodes and graphs of `scalar.hgl`, the baseline programs of
//! hgl-compiler#2929 (`baseline/`), as the emitter will write them. They use the
//! public part of the engine and no `unsafe`. [`timed`] has those of `timed.hgl`.
//!
//! The tests and the bench of the engine use them, and so does the comparison
//! with hgraph's record, `crates/hgl_build_tool/tests/baseline.rs`.

use std::sync::Arc;

use hgl_engine::{
    Cx, FOREVER, Failure, Fault, In, Instance, NodeDesc, NodeId, Out, Parts, Piece, Place, Plan,
    Sched, Shared, Stored, Time, Wakes, Wire, Wiring, stored,
};

pub mod keyed;
#[macro_use]
pub mod members;
pub mod given;
pub mod keys;
pub mod mesh;
pub mod reduce;
pub mod refs;
pub mod refs_model;
pub mod refs_ways;
pub mod said;
pub mod selects;
pub mod source_audit;
#[macro_use]
pub mod sources;
pub mod timed;
pub mod waiting;
#[macro_use]
pub mod waits;
pub mod activity;
pub mod activity_model;
pub mod branch_parts;
pub mod branches;
pub mod composites;
pub mod waits_model;
pub mod windows;

/// When every run starts. A source gives its first value 1 us later.
pub const START: Time = 1_000_000;

/// A place in `scalar.hgl`.
const fn at(line: u32) -> Place {
    let file = "scalar.hgl";
    Place { file, line }
}

/// The checked `+` of the operation at `at`. The code is the test's own.
fn add(left: i64, right: i64, at: Place) -> Result<i64, Fault> {
    let overflow = Fault::new("test.overflow", at);
    left.checked_add(right).ok_or(overflow)
}

/// The checked `*`.
fn multiply(left: i64, right: i64, at: Place) -> Result<i64, Fault> {
    let overflow = Fault::new("test.overflow", at);
    left.checked_mul(right).ok_or(overflow)
}

/// `(sum * 31 + value) % 1000000007`
pub fn mixed(sum: i64, value: i64) -> Result<i64, Fault> {
    Ok(add(multiply(sum, 31, at(1))?, value, at(1))? % 1_000_000_007)
}

/// `(value + by) % 1000003`
pub fn step(value: i64, by: i64) -> Result<i64, Fault> {
    Ok(add(value, by, at(2))? % 1_000_003)
}

stored! {
    /// 1, 2, ... n, one a cycle. It has no timer: the test wakes it. See
    /// [`Ticking`].
    pub struct Ticks { at: i64 }
}
impl Piece for Ticks {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "ticks",
        at: at(10),
    };
    type Consts = i64;
    type In = ();
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Ticks { at: 0 })
    }

    fn run(
        &mut self,
        n: &i64,
        (): (),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if self.at < *n {
            self.at = add(self.at, 1, at(11))?;
            out.write(self.at);
        }
        Ok(())
    }
}

stored! {
    /// `step` as a node.
    pub struct Step {}
}
impl Piece for Step {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "step",
        at: at(20),
    };
    type Consts = i64;
    type In = (i64,);
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Step {})
    }

    fn run(
        &mut self,
        by: &i64,
        (value,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(&value) = value.value() else {
            return Ok(());
        };
        out.write(step(value, *by)?);
        Ok(())
    }
}

stored! {
    /// One value at tick `n`: the checksum of all that `value` published.
    pub struct Check { sum: i64 }
}
impl Piece for Check {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "check",
        at: at(30),
    };
    type Consts = i64;
    type In = (i64, i64);
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Check { sum: 7 })
    }

    fn run(
        &mut self,
        n: &i64,
        (value, tick): (In<'_, i64>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(tick) = tick.value() else {
            return Ok(());
        };
        if value.modified()
            && let Some(&value) = value.value()
        {
            self.sum = mixed(self.sum, value)?;
        }
        if tick == n {
            out.write(self.sum);
        }
        Ok(())
    }
}

stored! {
    /// The sum of a list at tick `n`.
    pub struct Gather {}
}
impl Piece for Gather {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "gather",
        at: at(40),
    };
    type Consts = i64;
    type In = (Parts<i64, 100>, i64);
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Gather {})
    }

    fn run(
        &mut self,
        n: &i64,
        (values, tick): ([In<'_, i64>; 100], In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if tick.value() == Some(n) && values.iter().all(|value| value.valid()) {
            let mut sum = 0;
            for value in values.iter().filter_map(|value| value.value()) {
                sum = add(sum, *value, at(41))?;
            }
            out.write(sum);
        }
        Ok(())
    }
}

stored! {
    /// Counts, and keeps a decaying mean and a high.
    pub struct Tracked { count: i64, mean: f64, high: i64 }
}
impl Piece for Tracked {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "tracked",
        at: at(50),
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Tracked {
            count: 0,
            mean: 0.0,
            high: 0,
        })
    }

    fn run(
        &mut self,
        (): &(),
        (value,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(&value) = value.value() else {
            return Ok(());
        };
        self.count = add(self.count, 1, at(51))?;
        self.mean += ((value % 1000) as f64 - self.mean) * 0.1;
        self.high = self.high.max(value);
        out.write(if self.mean > 500.0 {
            self.high - self.count
        } else {
            self.count
        });
        Ok(())
    }
}

stored! {
    /// When a [`Ticking`] ticks: first so long after the start, then with so
    /// long between, and how many times.
    pub struct Every { pub first: i64, pub gap: i64, pub times: i64 }
}

/// `times` ticks, each so long after the last, and the first after the start.
pub const fn every(gap: i64, times: i64) -> Every {
    let first = gap;
    Every { first, gap, times }
}

stored! {
    /// `while at < times { at += 1; yield gap: at }`
    pub struct Ticking { at: i64, wakes: Wakes }
}
impl Piece for Ticking {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "ticking",
        at: at(60),
    };
    const STARTS: bool = true;
    type Consts = Every;
    type In = ();
    type Out = i64;

    fn init(_: &Every) -> Result<Self, Fault> {
        Ok(Ticking {
            at: 0,
            wakes: Wakes::new(),
        })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, every: &Every, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wakes.at(cx.now() + every.first);
        Ok(())
    }

    fn run(
        &mut self,
        every: &Every,
        (): (),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if self.wakes.delivered() {
            self.at += 1;
            out.write(self.at);
            if self.at < every.times {
                self.wakes.at(cx.now() + every.gap);
            }
        }
        Ok(())
    }
}

/// Wires `length` steps in a row.
pub fn chained(wiring: &mut Wiring, value: Wire<i64>, length: i64) -> Wire<i64> {
    (0..length).fold(value, |last, by| wiring.node::<Step>(by, (last,)))
}

/// An instance with a `Sched` of its own, for a test that names each cycle and
/// each node to wake.
#[must_use]
pub struct Alone {
    instance: Instance,
    sched: Sched,
}

impl Alone {
    pub fn start(plan: &Arc<Plan>, now: Time) -> Result<Self, Failure> {
        let mut sched = Sched::new(now, FOREVER);
        let instance = Instance::start(plan, now, &mut sched).map_err(|failed| failed.first)?;
        Ok(Alone { instance, sched })
    }

    pub fn wake(&mut self, node: NodeId) {
        self.instance.wake(node);
    }

    pub fn cycle(&mut self, now: Time) -> Result<(), Failure> {
        self.instance.cycle(now, &mut self.sched)
    }

    pub fn result<T: Stored>(&self) -> Option<In<'_, T>> {
        self.instance.result()
    }

    /// What its run is given, with what it noted so far.
    pub fn given(&self) -> &Shared {
        self.sched.given()
    }

    pub fn stop(mut self) -> Result<(), Failure> {
        self.instance.end(self.sched.given())
    }
}

/// A baseline program over `n` ticks: wires it, with its result, to the source
/// that gives them.
pub type Program = fn(&mut Wiring, tick: Wire<i64>, n: i64);

/// Wires the checksum of what `made` gives as the result.
fn checked(wiring: &mut Wiring, made: Wire<i64>, tick: Wire<i64>, n: i64) {
    let sum = wiring.node::<Check>(n, (made, tick));
    wiring.result(sum);
}

pub fn control(wiring: &mut Wiring, tick: Wire<i64>, n: i64) {
    checked(wiring, tick, tick, n);
}

pub fn chain<const LENGTH: i64>(wiring: &mut Wiring, tick: Wire<i64>, n: i64) {
    let made = chained(wiring, tick, LENGTH);
    checked(wiring, made, tick, n);
}

pub fn stateful(wiring: &mut Wiring, tick: Wire<i64>, n: i64) {
    let made = wiring.node::<Tracked>((), (tick,));
    checked(wiring, made, tick, n);
}

pub fn fan_out(wiring: &mut Wiring, tick: Wire<i64>, n: i64) {
    let fanned = std::array::from_fn(|by| wiring.node::<Step>(by as i64, (tick,)));
    let sum = wiring.node::<Gather>(n, (fanned, tick));
    wiring.result(sum);
}

pub fn chain_out(wiring: &mut Wiring, tick: Wire<i64>, _: i64) {
    let made = chained(wiring, tick, 10);
    wiring.result(made);
}

pub fn stateful_out(wiring: &mut Wiring, tick: Wire<i64>, _: i64) {
    let made = wiring.node::<Tracked>((), (tick,));
    wiring.result(made);
}
