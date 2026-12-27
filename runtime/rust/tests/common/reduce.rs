//! The two reductions of `keyed.hgl` by hand (RED-1 to RED-7).

use hgl_engine::{Fault, ReduceStep, Reduction, Wiring};

use super::members::{Act::Set, dict, value};
use super::{Ticking, checked, every};

/// The `i64` addition of both `add_` (RED-7) and `plus` over these small inputs.
#[derive(Default)]
pub struct Plus;

impl ReduceStep for Plus {
    type Member = i64;
    type Acc = i64;

    fn combine(&mut self, a: i64, b: &i64) -> Result<Reduction<i64>, Fault> {
        Ok(Reduction::Value(a + b))
    }
}

/// `reduced_8` (RED-3) or `folded` (RED-5). The two lists are represented
/// by their positions. The tick schedules and checksum match `keyed.hgl`.
pub fn baseline(wiring: &mut Wiring, ordered: bool) {
    let (size, stride) = if ordered { (5, 7919) } else { (8, 1) };
    let n = 12;
    let mut script = vec![(1, (0..size).map(|i| Set(i, i)).collect())];
    for at in 2..=n {
        script.push((at, vec![Set((at * stride) % size, at)]));
    }
    let entries = dict(wiring, script);
    let tick = wiring.node::<Ticking>(every(1, n), ());
    let result = if ordered {
        let zero = value(wiring, vec![(1, 0)]);
        wiring.reduce_ordered::<Plus>(entries, zero)
    } else {
        wiring.reduce::<Plus, _>(entries, None)
    };
    checked(wiring, result, tick, n);
}
