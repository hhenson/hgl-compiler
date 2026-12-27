//! The four sources of the hgraph baseline, by hand (SOURCE-2 to SOURCE-4).
//! Unlike the timer fixtures these evaluate the body in the first cycle and
//! keep the change until its publication.

use hgl_engine::{
    Cx, Dict, Fault, NodeDesc, Out, Piece, Place, Source, Wakes, Wiring, Yield, stored,
};

use super::Every;
use super::keyed::{Load, checked_with};

const fn at(line: u32) -> Place {
    Place {
        file: "common.hgl",
        line,
    }
}

/// SOURCE-2. Each hand-written source starts with a fresh body and
/// schedules its first evaluation. A fixture may also check its constants.
macro_rules! source_hooks {
    ($($field:ident: $value:expr),+ $(; |$config:ident| $check:expr)?) => {
        const STARTS: bool = true;
        type In = ();

        fn init(_consts: &Self::Consts) -> Result<Self, Fault> {
            $(let $config = _consts; $check;)?
            Ok(Self {
                $($field: $value,)+
                source: Source::default(),
            })
        }

        fn wakes(&mut self) -> Option<&mut Wakes> {
            Some(self.source.wakes())
        }

        fn start(&mut self, _: &Self::Consts, cx: &mut Cx<'_>) -> Result<(), Fault> {
            self.source.start(cx);
            Ok(())
        }
    };
}

stored! {
    /// `ticks` and `slow_ticks`, one loop with a different duration.
    pub struct Counter { at: i64, source: Source<i64> }
}

impl Piece for Counter {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "ticks",
        at: at(5),
    };
    type Consts = Every;
    type Out = i64;
    source_hooks!(at: 0);

    fn run(
        &mut self,
        timing: &Every,
        (): (),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.source.resume(
            cx.now(),
            || {
                if self.at >= timing.times {
                    return Ok(None);
                }
                let delay = if self.at == 0 {
                    timing.first
                } else {
                    timing.gap
                };
                self.at += 1;
                Ok(Some(Yield::after(delay, self.at, at(9))))
            },
            |value, _| {
                out.write(value);
                Ok(())
            },
        )
    }
}

stored! {
    /// A run of consecutive keys with consecutive values, possibly just one.
    struct Delta { first: i64, count: i64, value: i64 }
}

stored! {
    /// The loop of `one_key` and `every_key` in common.hgl.
    pub struct Changes { at: i64, source: Source<Delta> }
}

impl Piece for Changes {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "changes",
        at: at(14),
    };
    type Consts = Load;
    type Out = Dict<i64, i64>;
    source_hooks!(at: 0; |load| assert!(
        !load.moves,
        "only one_key and every_key are baseline sources"
    ));

    fn run(
        &mut self,
        load: &Load,
        (): (),
        out: &mut Out<'_, Dict<i64, i64>>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.source.resume(
            cx.now(),
            || {
                if self.at >= load.n {
                    return Ok(None);
                }
                self.at += 1;
                let (first, count) = if self.at == 1 || load.every {
                    (0, load.keys)
                } else {
                    (self.at * 7919 % load.keys, 1)
                };
                let delta = Delta {
                    first,
                    count,
                    value: self.at,
                };
                Ok(Some(Yield::after(
                    1,
                    delta,
                    at(if load.every { 29 } else { 18 }),
                )))
            },
            |delta, _| {
                for offset in 0..delta.count {
                    out.set(delta.first + offset, delta.value + offset);
                }
                Ok(())
            },
        )
    }
}

/// The checksums of keyed.hgl, with both inputs driven by `yield`.
pub fn checked(load: Load, map: bool) -> Wiring {
    checked_with::<Counter, Changes>(load, map)
}
