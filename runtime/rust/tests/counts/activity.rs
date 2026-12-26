//! What nodes that switch their inputs run, allocate and hold (TIME-3, TIME-9).

use std::cell::Cell;
use std::sync::Arc;

use hgl_engine::{
    Activity, Cx, FOREVER, Fault, Join, NodeDesc, Out, Piece, Place, Run, Scheduler, Timer, Wiring,
    stored,
};

use super::common::keyed::{Changes, every_key};
use super::common::{START, Ticking, every};
use super::{MAP, NOTHING, counted, walk};

thread_local! {
    static BODIES: Cell<u64> = const { Cell::new(0) };
}

const DESC: &NodeDesc = &NodeDesc {
    name: "switches",
    at: Place {
        file: "activity.rs",
        line: 1,
    },
};

/// Writes a node that counts its bodies.
macro_rules! switches {
    (
        $(#[$doc:meta])*
        $name:ident { $($field:ident: $type:ty = $init:expr),* }, $in:ty,
        |$own:ident, $cx:ident| $body:block
        $($more:tt)*
    ) => {
        stored! { $(#[$doc])* struct $name { $($field: $type),* } }
        impl Piece for $name {
            const DESC: &'static NodeDesc = DESC;
            const SINK: bool = true;
            type Consts = ();
            type In = $in;
            type Out = i64;

            fn init((): &()) -> Result<Self, Fault> {
                Ok($name { $($field: $init),* })
            }

            fn run(
                &mut self,
                (): &(),
                _: <Self::In as hgl_engine::Inputs>::Views<'_>,
                _: &mut Out<'_, i64>,
                $cx: &mut Cx<'_>,
            ) -> Result<(), Fault> {
                BODIES.set(BODIES.get() + 1);
                let $own = self;
                $body
                Ok(())
            }

            $($more)*
        }
    };
}

switches!(
    /// Passive from its first tick on.
    Once { activity: Activity = Activity::new() }, (i64,),
    |own, _cx| { own.activity.passivate(0); }
    const SWITCHED: u64 = 1;

    fn activity(&mut self) -> Option<&mut Activity> {
        Some(&mut self.activity)
    }
);
switches!(
    /// The same without it.
    Always {},
    (i64,),
    |_own, _cx| {}
);
switches!(
    /// Switches its input at each second tick, by a wake of its own.
    Turns { activity: Activity = Activity::new(), timer: Scheduler = Scheduler::new() }, (i64,),
    |own, cx| {
        if own.activity.is_active(0) {
            own.activity.passivate(0);
            own.timer.after(3, None, false, cx, DESC.at)?;
        } else {
            own.activity.activate(0);
        }
    }
    const SWITCHED: u64 = 1;

    fn activity(&mut self) -> Option<&mut Activity> {
        Some(&mut self.activity)
    }

    fn timer(&mut self) -> Option<Timer<'_>> {
        Some(Timer::Scheduler(&mut self.timer))
    }
);

/// A graph that ticks at each microsecond, with one of these nodes.
fn ticked<P: Piece<Consts = (), In = (i64,), Out = i64>>() -> Run {
    let mut wiring = Wiring::new();
    let tick = wiring.node::<Ticking>(every(1, i64::MAX), ());
    wiring.node::<P>((), (tick,));
    Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts")
}

/// The bodies that so many cycles run, which allocate nothing.
#[track_caller]
fn bodies(run: &mut Run, cycles: i64) -> u64 {
    BODIES.set(0);
    assert_eq!(counted(|| walk(run, cycles)), ((), NOTHING));
    BODIES.get()
}

#[test]
fn a_million_ticks_of_a_passive_input_run_no_body() {
    let ticks = if cfg!(miri) { 50 } else { 1_000_000 };
    let mut run = ticked::<Once>();
    walk(&mut run, 1);
    assert_eq!(bodies(&mut run, ticks), 0);
    run.end().expect("it stops");
}

/// It is passive for the ticks at 1 and 2 after the one that it hears, and its timer is
/// due with that at 3.
#[test]
fn switching_an_input_allocates_nothing() {
    let turns = if cfg!(miri) { 5 } else { 1000 };
    let mut run = ticked::<Turns>();
    walk(&mut run, 40);
    assert_eq!(bodies(&mut run, 4 * turns), 2 * turns as u64);
    run.end().expect("it stops");
}

/// The members of a `map` that passivated what they map.
#[test]
fn members_that_are_passive_run_no_body() {
    let (keys, cycles) = if cfg!(miri) { (3, 10) } else { (100, 1000) };
    let mut wiring = Wiring::new();
    let d = wiring.node::<Changes>(every_key(cycles + 20, keys), ());
    wiring.map(MAP, Join::Inner, (d,), |inner, (value,)| {
        inner.node::<Once>((), (value,))
    });
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts");
    walk(&mut run, 10);
    assert_eq!(bodies(&mut run, cycles), 0);
    run.end().expect("it stops");
}

/// What it says of its inputs lies in the frame, and nothing of it in the plan.
#[test]
fn an_activity_takes_8_bytes_of_the_frame() {
    fn sizes<P: Piece<Consts = (), In = (i64,), Out = i64>>(nodes: u64) -> (u64, i64) {
        let (plan, made) = counted(|| {
            let mut wiring = Wiring::new();
            let tick = wiring.node::<Ticking>(every(1, 1), ());
            for _ in 0..nodes {
                wiring.node::<P>((), (tick,));
            }
            wiring.plan()
        });
        (plan.frame_bytes(), made.bytes)
    }
    let nodes = if cfg!(miri) { 10 } else { 1000 };
    let [with, without] = [sizes::<Once>(nodes), sizes::<Always>(nodes)];
    assert_eq!(with.0 - without.0, 8 * nodes);
    assert_eq!(with.1, without.1, "the bytes of the plan");
}
