#![forbid(unsafe_code)]
#![allow(
    dead_code,
    non_snake_case,
    unreachable_code,
    unused_assignments,
    unused_mut,
    unused_variables
)]
//! Module `bench.scalar`. Written by the hgl compiler. Do not edit.

use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Wire, Wiring, stored};

const FILE: &str = "scalar.hgl";

const fn at(line: u32) -> Place {
    Place { file: FILE, line }
}

/// The execution failure of an operation at `at` (NUM-2, NUM-3).
fn failed(fault: hgl_value_rules::Fault, at: Place) -> Fault {
    Fault::new(fault.code(), at)
}

fn step(value: i64, by: i64) -> Result<i64, Fault> {
    let sum = hgl_value_rules::add(value, by).map_err(|fault| failed(fault, at(6)))?;
    hgl_value_rules::modulo(sum, 1000003).map_err(|fault| failed(fault, at(6)))
}

stored! {
    /// `step` as a node.
    struct Step {}
}

impl Piece for Step {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "step",
        at: at(6),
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
        if let Some(value) = value.value() {
            out.write(step(*value, *by)?);
        }
        Ok(())
    }
}

fn chained(wiring: &mut Wiring, value: Wire<i64>, length: i64) -> Wire<i64> {
    let mut last = value;
    for k in 0_i64..length {
        last = wiring.node::<Step>(k, (last,));
    }
    last
}

pub fn chain(wiring: &mut Wiring, n: i64, length: i64) -> Wire<i64> {
    let tick = ::bench_common::ticks(wiring, n);
    if wiring.failure().is_some() {
        return wiring.replay::<i64>(vec![]);
    }
    let temp0 = {
        let Some(_graph) = wiring.enter_graph(crate::at(17)) else {
            return wiring.replay::<i64>(vec![]);
        };
        crate::chained(wiring, tick, length)
    };
    if wiring.failure().is_some() {
        return wiring.replay::<i64>(vec![]);
    }
    ::bench_common::check(wiring, temp0, tick, n)
}

pub fn chain_out(wiring: &mut Wiring, n: i64, length: i64) -> Wire<i64> {
    let temp0 = ::bench_common::ticks(wiring, n);
    if wiring.failure().is_some() {
        return wiring.replay::<i64>(vec![]);
    }
    let made = {
        let Some(_graph) = wiring.enter_graph(crate::at(20)) else {
            return wiring.replay::<i64>(vec![]);
        };
        crate::chained(wiring, temp0, length)
    };
    if wiring.failure().is_some() {
        return wiring.replay::<i64>(vec![]);
    }
    made
}

pub mod tests {
    use hgl_test_host::{Running, TestResult};

    pub fn chain_10(test: &mut Running<'_>) -> TestResult {
        test.eval::<i64>(1, |wiring| {
            let temp0 = {
                let Some(_graph) = wiring.enter_graph(crate::at(24)) else {
                    return;
                };
                crate::chain(wiring, 1000, 10)
            };
            if wiring.failure().is_some() {
                return;
            }
            wiring.result(temp0);
        })?;
        Ok(())
    }

    pub fn chain_out_10(test: &mut Running<'_>) -> TestResult {
        test.eval::<i64>(1, |wiring| {
            let temp0 = {
                let Some(_graph) = wiring.enter_graph(crate::at(25)) else {
                    return;
                };
                crate::chain_out(wiring, 1000, 10)
            };
            if wiring.failure().is_some() {
                return;
            }
            wiring.result(temp0);
        })?;
        Ok(())
    }
}
