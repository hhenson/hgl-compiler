//! The nodes of `timed.hgl`: timers and failures (hgl-compiler#3026).

use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Piece, Place, Time, Wakes, stored};

use super::said::say;

pub const MS: Time = 1000;
pub const S: Time = 1000 * MS;

/// Where these nodes, and those of the tests, are declared.
pub const AT: Place = Place {
    file: "timed.hgl",
    line: 1,
};

/// The place of an operation, or of a node, by its line.
const fn at(line: u32) -> Place {
    Place {
        file: "timers.hgl",
        line,
    }
}

stored! {
    /// Asks for a wake so long after each value it reads, 0 to cancel. It
    /// gives 1 when it is woken.
    pub struct Asks { wakes: Wakes }
}
impl Piece for Asks {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "asks",
        at: AT,
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Asks {
            wakes: Wakes::new(),
        })
    }
    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
    fn run(
        &mut self,
        (): &(),
        (after,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if after.modified() {
            match after.value() {
                Some(0) | None => self.wakes.clear(),
                Some(after) => self.wakes.at(cx.now() + after),
            }
        }
        if self.wakes.delivered() {
            out.write(1);
        }
        Ok(())
    }
}

/// The input lists of the tests. A node takes one by its index, as a `const`
/// argument lies in the plan.
#[derive(Clone, Copy)]
pub enum List {
    /// `[1, _, 2, _, _, 3]`
    Alarm,
    /// `[_, 1]`
    Late,
    /// `[1, 0]`
    OneZero,
    /// `[1, 0]` too, for a second source beside it.
    Both,
    /// The offsets that [`Asks`] turns into wakes. Moved later: only 1 + 6.
    Later,
    /// Moved earlier, from 0 + 9 to 1 + 2.
    Earlier,
    /// Moved earlier, then asked for again at 4, for 4 + 20.
    Again,
    /// Cancelled at 1.
    Cleared,
    /// Asked for before the time and at it.
    Dropped,
}

impl List {
    fn values(index: i64) -> &'static [Option<i64>] {
        const ALL: [&[Option<i64>]; 9] = [
            &[Some(1), None, Some(2), None, None, Some(3)],
            &[None, Some(1)],
            &[Some(1), Some(0)],
            &[Some(1), Some(0)],
            &[Some(3), Some(6)],
            &[Some(9), Some(2)],
            &[Some(9), Some(2), None, None, Some(20)],
            &[Some(5), Some(0)],
            &[Some(-1), Some(4), Some(-3)],
        ];
        ALL[index as usize]
    }
}

stored! {
    /// A source that gives a list, one position each microsecond from the
    /// start on.
    pub struct Given { at: i64, wakes: Wakes }
}

impl Given {
    /// Asks for the next position that has a value.
    fn ask(&mut self, list: i64, now: Time) {
        let rest = &List::values(list)[self.at as usize..];
        if let Some(gap) = rest.iter().position(Option::is_some) {
            self.at += gap as i64;
            self.wakes.at(now + gap as i64);
        }
    }
}

impl Piece for Given {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "given",
        at: AT,
    };
    const STARTS: bool = true;
    type Consts = i64;
    type In = ();
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Given {
            at: 0,
            wakes: Wakes::new(),
        })
    }
    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
    fn start(&mut self, list: &i64, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.ask(*list, cx.now());
        Ok(())
    }
    fn run(
        &mut self,
        list: &i64,
        (): (),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if self.wakes.delivered() {
            if let Some(value) = List::values(*list)[self.at as usize] {
                out.write(value);
            }
            self.at += 1;
            self.ask(*list, cx.now() + 1);
        }
        Ok(())
    }
}

stored! {
    /// `when modified(x) { schedule(scheduler, 30s, tag: "idle") }` and
    /// `when scheduled() { return 1 }`
    pub struct Idle { wakes: Wakes }
}
impl Piece for Idle {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "idle",
        at: at(1),
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Idle {
            wakes: Wakes::new(),
        })
    }
    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
    fn run(
        &mut self,
        (): &(),
        (x,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if x.modified() {
            self.wakes.at(cx.now() + 30 * S);
        }
        if self.wakes.delivered() {
            out.write(1);
        }
        Ok(())
    }
}

stored! {
    /// `inject alarm`, `when modified(x) { schedule(alarm, 2us); return x }`
    /// and `when scheduled() { return -1 }`. An alarm is told from the inputs:
    /// where one ticked or was lost, it is not the alarm's turn (TIME-11).
    pub struct Alarmed { wakes: Wakes }
}
impl Piece for Alarmed {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "alarmed",
        at: at(2),
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Alarmed {
            wakes: Wakes::new(),
        })
    }
    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
    fn run(
        &mut self,
        (): &(),
        (x,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if x.modified() {
            self.wakes.at(cx.now() + 2);
            x.value().into_iter().for_each(|x| out.write(*x));
        } else if self.wakes.delivered() && !x.lost() {
            out.write(-1);
        }
        Ok(())
    }
}

stored! {
    /// `start { schedule(scheduler, 0s) }` and `when scheduled() { return 5 }`
    pub struct AtStart { wakes: Wakes }
}
impl Piece for AtStart {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "at_start",
        at: at(3),
    };
    const STARTS: bool = true;
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(AtStart {
            wakes: Wakes::new(),
        })
    }
    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
    fn start(&mut self, (): &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wakes.at(cx.now());
        Ok(())
    }
    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if self.wakes.delivered() {
            out.write(5);
        }
        Ok(())
    }
}

stored! {
    /// `12 // x`
    pub struct Divides {}
}
impl Piece for Divides {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "divides",
        at: at(4),
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Divides {})
    }
    fn run(
        &mut self,
        (): &(),
        (x,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(x) = x.value() else { return Ok(()) };
        out.write(12_i64.checked_div(*x).ok_or(DIVISION)?);
        Ok(())
    }
}
const DIVISION: Fault = Fault::new("numeric.division_by_zero", at(40));

stored! {
    /// Adds 0 to a value, but overflows for 0.
    pub struct Over {}
}
impl Piece for Over {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "over",
        at: at(5),
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Over {})
    }
    fn run(
        &mut self,
        (): &(),
        (x,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(&x) = x.value() else { return Ok(()) };
        let more = if x == 0 { i64::MAX } else { 0 };
        let sum = (x + 1)
            .checked_add(more)
            .ok_or(Fault::new("numeric.overflow", at(50)))?;
        out.write(sum - 1);
        Ok(())
    }
}

stored! {
    /// `start { log(12 // by) }` and `stop { log }`, by the divisor.
    pub struct Hooked {}
}
impl Piece for Hooked {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "hooked",
        at: at(6),
    };
    const STARTS: bool = true;
    const STOPS: bool = true;
    type Consts = i64;
    type In = (i64,);
    type Out = i64;

    fn init(_: &i64) -> Result<Self, Fault> {
        Ok(Hooked {})
    }
    fn start(&mut self, by: &i64, _: &mut Cx<'_>) -> Result<(), Fault> {
        12_i64.checked_div(*by).ok_or(DIVISION)?;
        say("started", *by, "")
    }
    fn run(
        &mut self,
        _: &i64,
        _: (In<'_, i64>,),
        _: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Ok(())
    }
    fn stop(
        &mut self,
        by: &i64,
        _: (In<'_, i64>,),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        say("stopped", *by, "")
    }
}

stored! {
    /// `x + y`
    pub struct Sum {}
}
impl Piece for Sum {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "sum",
        at: at(7),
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
        (x, y): (In<'_, i64>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let (Some(&x), Some(&y)) = (x.value(), y.value()) {
            out.write(super::add(x, y, at(70))?);
        }
        Ok(())
    }
}
