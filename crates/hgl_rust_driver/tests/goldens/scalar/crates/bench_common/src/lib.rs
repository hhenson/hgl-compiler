#![forbid(unsafe_code)]
#![allow(
    dead_code,
    non_snake_case,
    unreachable_code,
    unused_assignments,
    unused_mut,
    unused_variables
)]
//! Module `bench.common`. Written by the hgl compiler. Do not edit.

use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Wakes, Wire, Wiring, stored};

const FILE: &str = "common.hgl";

const fn at(line: u32) -> Place {
    Place { file: FILE, line }
}

/// The execution failure of an operation at `at` (NUM-2, NUM-3).
fn failed(fault: hgl_value_rules::Fault, at: Place) -> Fault {
    let code = match fault {
        hgl_value_rules::Fault::OutOfRange => "numeric.out_of_range",
        hgl_value_rules::Fault::ZeroDivisor => "numeric.division_by_zero",
    };
    Fault::new(code, at)
}

stored! {
    /// `ticks`: its state, and what its next `yield` gives.
    pub struct Ticks { at: i64, wakes: Wakes }
}

impl Ticks {
    /// From one `yield` to the next.
    fn go_on(&mut self, n: i64, cx: &mut Cx<'_>) -> Result<(), Fault> {
        if self.at < n {
            self.at = hgl_value_rules::add(self.at, 1).map_err(|fault| failed(fault, at(8)))?;
            self.wakes.at(cx.now() + 1);
        }
        Ok(())
    }
}

impl Piece for Ticks {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "ticks",
        at: at(5),
    };
    const STARTS: bool = true;
    type Consts = i64;
    type In = ();
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Ticks {
            at: 0,
            wakes: Wakes::new(),
        })
    }

    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }

    fn start(&mut self, n: &i64, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.go_on(*n, cx)
    }

    fn run(
        &mut self,
        n: &i64,
        (): (),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if self.wakes.delivered() {
            out.write(self.at);
            self.go_on(*n, cx)?;
        }
        Ok(())
    }
}

pub fn ticks(wiring: &mut Wiring, n: i64) -> Wire<i64> {
    wiring.node::<Ticks>(n, ())
}

pub fn mixed(sum: i64, value: i64) -> Result<i64, Fault> {
    let product = hgl_value_rules::multiply(sum, 31).map_err(|fault| failed(fault, at(14)))?;
    let sum = hgl_value_rules::add(product, value).map_err(|fault| failed(fault, at(14)))?;
    hgl_value_rules::modulo(sum, 1000000007).map_err(|fault| failed(fault, at(14)))
}

stored! {
    /// `check`: its state.
    pub struct Check { sum: i64 }
}

impl Piece for Check {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "check",
        at: at(17),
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
            && let Some(value) = value.value()
        {
            self.sum = mixed(self.sum, *value)?;
        }
        if tick == n {
            out.write(self.sum);
        }
        Ok(())
    }
}

pub fn check(wiring: &mut Wiring, value: Wire<i64>, tick: Wire<i64>, n: i64) -> Wire<i64> {
    wiring.node::<Check>(n, (value, tick))
}
