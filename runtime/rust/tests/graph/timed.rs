//! Nodes with a timer, and the record of a run that they make.

use std::sync::Arc;

use hgl_engine::{
    Cx, Driver, FOREVER, Failures, Fault, In, Next, NodeDesc, Out, Piece, Place, Plan, Run, Time,
    Wakes, stored,
};

use crate::common::START;
pub use crate::common::Ticking;
use crate::nodes::say;

pub const MS: Time = 1000;
pub const S: Time = 1000 * MS;

/// Where these nodes are declared.
const AT: Place = Place {
    file: "timed.hgl",
    line: 1,
};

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

stored! {
    /// A node, by its number in the log, that wakes once, so long after the
    /// start.
    pub struct OnceAfter { pub id: i64, pub after: i64 }
}

stored! {
    /// See [`OnceAfter`]. Its input is passive.
    pub struct Once { wakes: Wakes }
}
impl Piece for Once {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "once",
        at: AT,
    };
    const PASSIVE: u64 = 1;
    const STARTS: bool = true;
    const STOPS: bool = true;
    const SINK: bool = true;
    type Consts = OnceAfter;
    type In = (i64,);
    type Out = ();

    fn init(_: &OnceAfter) -> Result<Self, Fault> {
        Ok(Once {
            wakes: Wakes::new(),
        })
    }
    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
    fn start(&mut self, once: &OnceAfter, cx: &mut Cx<'_>) -> Result<(), Fault> {
        self.wakes.at(cx.now() + once.after);
        say("start", once.id, "")
    }
    fn run(
        &mut self,
        once: &OnceAfter,
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let woken = if self.wakes.delivered() { " woken" } else { "" };
        say("run", once.id, &format!("{woken} at {}", cx.now()))
    }
    fn stop(
        &mut self,
        once: &OnceAfter,
        _: (In<'_, i64>,),
        _: In<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        assert!(!self.wakes.delivered(), "an evaluation is over");
        say("stop", once.id, "")
    }
}

stored! {
    /// Asks for a wake and fails in the same evaluation.
    pub struct AsksAndFails { wakes: Wakes }
}
impl Piece for AsksAndFails {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "asks_and_fails",
        at: AT,
    };
    const SINK: bool = true;
    type Consts = ();
    type In = (i64,);
    type Out = ();

    fn init((): &()) -> Result<Self, Fault> {
        Ok(AsksAndFails {
            wakes: Wakes::new(),
        })
    }
    fn wakes(&mut self) -> Option<&mut Wakes> {
        Some(&mut self.wakes)
    }
    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: &mut Out<'_, ()>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.wakes.at(cx.now() + 5);
        Err(Fault::new("test.fails", AT))
    }
}

stored! {
    /// Gives its input on. After a 3 it takes the step `break`, which a test
    /// may tell to fail or to panic.
    pub struct Breaks {}
}
impl Piece for Breaks {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "breaks",
        at: AT,
    };
    const STARTS: bool = true;
    const STOPS: bool = true;
    type Consts = i64;
    type In = (i64,);
    type Out = i64;

    fn init(id: &i64) -> Result<Self, Fault> {
        say("init", *id, "")?;
        Ok(Breaks {})
    }
    fn start(&mut self, id: &i64, _: &mut Cx<'_>) -> Result<(), Fault> {
        say("start", *id, "")
    }
    fn run(
        &mut self,
        id: &i64,
        (value,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(value) = value.value() else {
            return Ok(());
        };
        out.write(*value);
        if *value == 3 {
            say("break", *id, "")
        } else {
            Ok(())
        }
    }
    fn stop(
        &mut self,
        id: &i64,
        _: (In<'_, i64>,),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        say("stop", *id, "")
    }
}

/// What a run did.
pub struct Record {
    /// Its record, as `hgl test --record` writes it (#3001): `cell`, then
    /// `ended` or `broke`.
    pub lines: Vec<String>,
    /// The time of each cycle since the start.
    pub cycles: Vec<Time>,
    /// The most hints that waited at one time.
    pub hints: usize,
    pub failed: Option<Failures>,
}

/// Simulates a graph as test 0.
pub fn simulate(plan: Plan) -> Record {
    let mut record = Record {
        lines: Vec::new(),
        cycles: Vec::new(),
        hints: 0,
        failed: None,
    };
    let done = cycles(&Arc::new(plan), &mut record);
    record.lines.push(match &done {
        Ok(()) => "ended 0".to_owned(),
        Err(failed) => format!("broke 0 {}", failed.first.code),
    });
    record.failed = done.err();
    record
}

fn cycles(plan: &Arc<Plan>, record: &mut Record) -> Result<(), Failures> {
    let mut run = Run::start(plan, START, FOREVER)?;
    record.hints = run.hints();
    while let Next::Cycle(now) = run.next(Driver::Simulation) {
        record.cycles.push(now - START);
        run.cycle(now)?;
        record.hints = record.hints.max(run.hints());
        if let Some(result) = run.root().result::<i64>()
            && result.modified()
            && let Some(value) = result.value()
        {
            record.lines.push(format!("cell 0 {} {value}", now - START));
        }
    }
    run.end().map_err(|first| Failures { first, stop: None })
}
