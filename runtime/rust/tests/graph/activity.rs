//! Nodes that switch their inputs on and off as they run (TIME-3, TIME-9).

use std::sync::Arc;

use hgl_engine::{
    Activity, Cx, Failure, Fault, In, NodeDesc, Out, Phase, Piece, Place, Wiring, stored,
};

use crate::common::activity::CASES;
use crate::common::activity_model::random_activity;
use crate::common::refs::row;
use crate::common::{Alone, START, Ticks};
use crate::timed::simulate;

#[test]
fn the_cases_give_their_rows_in_their_cycles() {
    crate::run_cases(&CASES);
}

fn random(part: u64) {
    crate::run_model(part, |seed, steps| {
        let had = random_activity(seed, steps);
        println!("seed {seed}: {had:?}");
        let enough = had.evaluations > 10_000
            && had.filtered > 1000
            && had.beside > 1000
            && had.lost > 100
            && had.again > 10;
        assert!(enough || cfg!(miri), "seed {seed}: {had:?}");
    });
}

#[test]
fn random_activity_agrees_with_the_model_0() {
    random(0);
}

#[test]
fn random_activity_agrees_with_the_model_1() {
    random(1);
}

#[test]
fn random_activity_agrees_with_the_model_2() {
    random(2);
}

#[test]
fn random_activity_agrees_with_the_model_3() {
    random(3);
}

stored! {
    /// What a [`Wrong`] calls.
    pub struct Calls { how: i64 }
}

stored! {
    /// Switches an input that it does not say it switches. The second is one that it may.
    pub struct Wrong { activity: Activity }
}
impl Piece for Wrong {
    const DESC: &'static NodeDesc = &desc("wrong", 1);
    const SWITCHED: u64 = 0b10;
    type Consts = Calls;
    type In = (i64, i64);
    type Out = i64;

    fn init(_: &Calls) -> Result<Self, Fault> {
        let activity = Activity::new();
        Ok(Wrong { activity })
    }

    fn activity(&mut self) -> Option<&mut Activity> {
        Some(&mut self.activity)
    }

    fn run(
        &mut self,
        calls: &Calls,
        _: (In<'_, i64>, In<'_, i64>),
        _: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        self.activity.passivate(1);
        self.activity.activate(1);
        match calls.how {
            0 => self.activity.activate(0),
            1 => self.activity.passivate(0),
            // It has no such input.
            2 => self.activity.passivate(2),
            _ => self.activity.activate(64),
        }
        Ok(())
    }
}

const fn desc(name: &'static str, line: u32) -> NodeDesc {
    let at = Place {
        file: "wrong.hgl",
        line,
    };
    NodeDesc { name, at }
}

node! {
    /// A passive bit above the engine's mask, without a switchable input.
    BadPassive, 1, {},
    (_x: i64) -> i64,
    |_own, _out, _cx| {}
    const PASSIVE: u64 = 1 << 16;
}

node! {
    /// A switchable bit above the engine's mask.
    BadSwitched, 1, { activity: Activity = Activity::new() },
    (_x: i64) -> i64,
    |_own, _out, _cx| {}
    const SWITCHED: u64 = 1 << 63;
    fn activity(&mut self) -> Option<&mut Activity> {
        Some(&mut self.activity)
    }
}

/// END-5, TIME-5, TIME-9. Validate both declarations at init, before
/// narrowing, including when the node has no activity field.
#[test]
fn an_input_mask_cannot_name_an_absent_input() {
    fn check<P: Piece<Consts = (), In = (i64,), Out = i64>>() {
        let mut wiring = Wiring::new();
        let x = row(&mut wiring, "1");
        let made = wiring.node::<P>((), (x,));
        wiring.result(made);
        let failed = simulate(wiring.plan()).failed.expect("it fails").first;
        assert_eq!((failed.code, failed.phase), (Failure::PANIC, Phase::Init));
        assert!(
            failed
                .panic
                .unwrap()
                .contains("activity outside the node's inputs")
        );
    }
    check::<BadPassive>();
    check::<BadSwitched>();
}

/// It is a fault of the emitter, and no wrong answer.
#[test]
fn a_node_says_which_inputs_it_switches() {
    for how in 0..4 {
        let mut wiring = Wiring::new();
        let [a, b] = ["1", "1"].map(|cells| row(&mut wiring, cells));
        let made = wiring.node::<Wrong>(Calls { how }, (a, b));
        wiring.result(made);
        let failed = simulate(wiring.plan()).failed.expect("it fails").first;
        let found = (failed.node.name, failed.code, failed.phase);
        assert_eq!(found, ("wrong", Failure::PANIC, Phase::Run));
        let said = failed.panic.expect("it says why");
        assert!(said.ends_with("`Piece::SWITCHED`"), "{said}");
    }
}

stored! {
    /// Says that it switches an input, and gives no activity.
    pub struct Forgets {}
}
impl Piece for Forgets {
    const DESC: &'static NodeDesc = &desc("forgets", 1);
    const SWITCHED: u64 = 1;
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Forgets {})
    }

    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Ok(())
    }
}

#[test]
fn a_node_that_switches_an_input_has_an_activity() {
    let mut wiring = Wiring::new();
    let x = row(&mut wiring, "1");
    let made = wiring.node::<Forgets>((), (x,));
    wiring.result(made);
    let failed = simulate(wiring.plan()).failed.expect("it fails").first;
    let found = (failed.node.name, failed.code, failed.phase);
    assert_eq!(found, ("forgets", Failure::PANIC, Phase::Init));
    let said = failed.panic.expect("it says why");
    assert!(said.contains("`Piece::activity`"), "{said}");
}

stored! {
    /// How often it ran. It switches its input off at once.
    pub struct Counts { activity: Activity, ran: i64 }
}
impl Piece for Counts {
    const DESC: &'static NodeDesc = &desc("counts", 1);
    const SWITCHED: u64 = 1;
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        let activity = Activity::new();
        Ok(Counts { activity, ran: 0 })
    }

    fn activity(&mut self) -> Option<&mut Activity> {
        Some(&mut self.activity)
    }

    fn run(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        // END-5, TIME-5, TIME-9. Only the declared input starts active.
        assert!(self.activity.is_active(0));
        assert!(!self.activity.is_active(1));
        assert!(!self.activity.is_active(15));
        self.activity.passivate(0);
        self.ran += 1;
        out.write(self.ran);
        Ok(())
    }
}

/// TIME-3: a wake from outside is no news of an input. Nothing changes, and the output
/// keeps the time of its last tick.
#[test]
fn a_node_that_is_woken_for_nothing_does_not_run() {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Ticks>(9, ());
    let made = wiring.node::<Counts>((), (source,));
    wiring.result(made);
    let mut run = Alone::start(&Arc::new(wiring.plan()), START).expect("it starts");
    for (time, woken) in [(1, source.node()), (2, made.node()), (3, source.node())] {
        run.wake(woken);
        run.cycle(START + time).expect("no node fails");
        let result = run.result::<i64>().expect("it has a result");
        let found = (result.value(), result.last_modified());
        assert_eq!(found, (Some(&1), Some(START + 1)));
    }
}
