//! The end of one instance while the others of its run go on (ERR-8). The test
//! plays the node that would hold them. hgraph has no counterpart: it keeps
//! the captured graph and its state alive.

use std::sync::Arc;

use hgl_engine::{
    Driver, Failure, Instance, InstanceId, Instances, Next, Phase, Plan, Run, Sched, Set, Time,
    Wiring,
};

use crate::common::every;
use crate::common::refs::{keyed, row};
use crate::nodes::{fail, log};
use crate::timed::{AsksAndFails, Breaks, Once, OnceAfter, Ticking};

/// When the runs of these tests start.
const T0: Time = 100;

/// The instances that the test holds.
#[derive(Default)]
struct Held(Vec<Instance>);

impl Instances for Held {
    fn instance(&mut self, id: InstanceId) -> Option<&mut Instance> {
        self.0.iter_mut().find(|held| held.id() == id)
    }
}

/// Counts from 1, one a microsecond, and node 1 breaks at 3 if it is told to.
/// Two more nodes wake once: node 2 so long after the start, and node 3, of a
/// higher rank than the node that breaks, after 3 us.
fn part(after: i64) -> Arc<Plan> {
    let mut wiring = Wiring::new();
    let ticks = wiring.node::<Ticking>(every(1, 100), ());
    let made = wiring.node::<Breaks>(1, (ticks,));
    wiring.node::<Once>(OnceAfter { id: 2, after }, (ticks,));
    wiring.node::<Once>(OnceAfter { id: 3, after: 3 }, (made,));
    wiring.result(made);
    Arc::new(wiring.plan())
}

/// Counts from 1, one in so many microseconds.
fn other(gap: i64) -> Arc<Plan> {
    let mut wiring = Wiring::new();
    let ticks = wiring.node::<Ticking>(every(gap, 100), ());
    wiring.result(ticks);
    Arc::new(wiring.plan())
}

/// What an instance gives: its value, and when that was published, from
/// [`T0`] on.
fn value(instance: &Instance) -> Option<(i64, Time)> {
    let result = instance.result::<i64>().expect("it has a result");
    Some((*result.value()?, result.last_modified()? - T0))
}

/// Begins the cycle that follows in a simulation, and gives its time.
fn begin(sched: &mut Sched, held: &mut Held) -> Option<Time> {
    let Next::Cycle(now) = sched.next(held, Driver::Simulation) else {
        return None;
    };
    sched.begin(held, now).expect("no clock is read");
    Some(now)
}

/// Runs A and B, where A fails at 3 and is started again at 4. `drops` says
/// whether the test lets go of the first A when it ended. Gives what the end
/// of A gave.
fn a_part_ends(drops: bool) -> (Failure, Result<(), Failure>) {
    let (part, other) = (part(5), other(1));
    let mut sched = Sched::new(T0, T0 + 8);
    let start =
        |plan, now, sched: &mut Sched| Instance::start(plan, now, sched).expect("it starts");
    let mut b = Held(vec![start(&other, T0, &mut sched)]);
    let a = start(&part, T0, &mut sched);
    // A is held after B, and is told apart by its number alone.
    b.0.push(a);
    let mut held = b;
    log();

    let (mut cycles, mut ended) = (Vec::new(), None);
    while let Some(now) = begin(&mut sched, &mut held) {
        cycles.push(now - T0);
        held.0[0].cycle(now, &mut sched).expect("B does not fail");
        assert_eq!(value(&held.0[0]), Some((now - T0, now - T0)));
        if now == T0 + 3 {
            let a = &mut held.0[1];
            let failed = a.cycle(now, &mut sched).expect_err("A fails");
            ended = Some((failed, a.end(sched.given())));
            // What the failed node wrote stays, and nothing runs any more.
            assert_eq!((value(a), a.is_due()), (Some((3, 3)), false));
            a.cycle(now, &mut sched).expect("nothing is due");
            assert_eq!(log()[0], "break 1");
            fail(&[]);
            if drops {
                held.0.pop();
            }
        } else {
            for a in &mut held.0[1..] {
                a.cycle(now, &mut sched).expect("no node fails");
            }
        }
        if now == T0 + 4 {
            log();
            let new = start(&part, now, &mut sched);
            assert_eq!(value(&new), None);
            assert_eq!(log(), ["init 1", "start 1", "start 2", "start 3"]);
            held.0.push(new);
        }
        if now > T0 + 4 {
            // The new part counts from its first value.
            let new = held.0.last().expect("it is held");
            assert_eq!(value(new), Some((now - T0 - 4, now - T0)));
        }
    }
    // B had each of its cycles, and there was no other.
    assert_eq!(cycles, [1, 2, 3, 4, 5, 6, 7]);
    // The old wakes at 3 and 5 are gone. Node 3 of the new part woke at 4 + 3.
    let mut said = log();
    said.sort_unstable();
    assert_eq!(
        said,
        ["break 1".to_owned(), format!("run 3 woken at {}", T0 + 7)]
    );
    held.0
        .iter_mut()
        .for_each(|held| held.end(sched.given()).expect("it stops"));
    // The first A is not stopped again.
    let mut stopped = log();
    stopped.sort_unstable();
    assert_eq!(stopped, ["stop 1", "stop 2", "stop 3"]);
    ended.expect("A ended")
}

#[test]
fn a_part_that_fails_ends_and_the_rest_goes_on() {
    for drops in [false, true] {
        fail(&["break 1"]);
        let (failed, stopped) = a_part_ends(drops);
        assert_eq!((failed.phase, failed.node.name), (Phase::Run, "breaks"));
        assert_eq!(stopped, Ok(()));
    }
}

/// The failure of a `stop` comes back beside the first one.
#[test]
fn a_part_whose_stop_fails_ends_all_the_same() {
    fail(&["break 1", "stop 1", "stop 2"]);
    let (failed, stopped) = a_part_ends(false);
    assert_eq!((failed.phase, failed.at.line), (Phase::Run, 1));
    let stopped = stopped.expect_err("two of its nodes fail to stop");
    // The last one started is the first one stopped.
    assert_eq!((stopped.phase, stopped.at.line), (Phase::Stop, 2));
}

/// Every node that started is stopped, in reverse, also the one that failed.
#[test]
fn a_part_that_ends_stops_its_nodes() {
    let mut sched = Sched::new(T0, T0 + 100);
    let mut held = Held(vec![
        Instance::start(&part(5), T0, &mut sched).expect("it starts"),
    ]);
    log();
    fail(&["break 1", "stop 3"]);
    let failed = loop {
        let now = begin(&mut sched, &mut held).expect("it ticks");
        if let Err(failed) = held.0[0].cycle(now, &mut sched) {
            break failed;
        }
    };
    assert_eq!(failed.phase, Phase::Run);
    assert!(held.0[0].end(sched.given()).is_err());
    assert_eq!(log(), ["break 1", "stop 3", "stop 2", "stop 1"]);
    // Ending removes the pending wakes at 4 and 5 immediately.
    assert_eq!(sched.hints(), 0);
    assert_eq!(sched.next(&mut held, Driver::Simulation), Next::End);
    // A second end does nothing.
    assert_eq!((held.0[0].end(sched.given()), log().len()), (Ok(()), 0));
}

/// CRUN-6. A walk with another scheduler cannot attach that scheduler's
/// queue to an instance that started without hints.
#[test]
fn an_untimed_instance_keeps_its_scheduler_identity() {
    let mut empty = Sched::new(T0, T0 + 100);
    let mut timed = Sched::new(T0, T0 + 100);
    let mut part = Instance::start(&Arc::new(Wiring::new().plan()), T0, &mut empty).unwrap();
    let other = Instance::start(&other(4), T0, &mut timed).unwrap();
    assert_eq!(part.id(), other.id());
    assert_eq!(empty.hints(), 0);
    let walk = std::panic::AssertUnwindSafe(|| part.cycle(T0, &mut timed));
    let walked = std::panic::catch_unwind(walk);
    assert!(walked.is_err());
    part.end(empty.given()).unwrap();
    assert_eq!(timed.hints(), 1);
    drop(other);
}

/// The cycles are those of the other instance alone, also where a wake of the
/// part that ended lies between them.
#[test]
fn the_wakes_of_an_ended_part_make_no_cycle() {
    let mut sched = Sched::new(T0, T0 + 35);
    let plans = [other(10), part(5)];
    let instances = plans.map(|plan| Instance::start(&plan, T0, &mut sched).expect("it starts"));
    let mut held = Held(instances.into());
    assert_eq!(
        sched.next(&mut held, Driver::Simulation),
        Next::Cycle(T0 + 1)
    );
    held.0[1].end(sched.given()).expect("it stops");
    let mut cycles = Vec::new();
    while let Some(now) = begin(&mut sched, &mut held) {
        for held in &mut held.0 {
            held.cycle(now, &mut sched).expect("no node fails");
        }
        cycles.push(now - T0);
    }
    assert_eq!(cycles, [10, 20, 30]);
}

/// A part that starts inside a cycle has its first evaluation in it, if its
/// `start` asks for that (CAP-4).
#[test]
fn a_part_that_starts_in_a_cycle_runs_in_it() {
    let mut sched = Sched::new(T0, T0 + 100);
    let mut held = Held(vec![
        Instance::start(&other(4), T0, &mut sched).expect("it starts"),
    ]);
    let now = begin(&mut sched, &mut held).expect("it ticks");
    let mut new = Instance::start(&part(0), now, &mut sched).expect("it starts");
    assert!(new.is_due());
    log();
    new.cycle(now, &mut sched).expect("no node fails");
    assert_eq!(log(), [format!("run 2 woken at {now}")]);
    // Both go on.
    held.0[0].cycle(now, &mut sched).expect("no node fails");
    held.0.push(new);
    assert_eq!(begin(&mut sched, &mut held), Some(now + 1));
    held.0[1].cycle(now + 1, &mut sched).expect("no node fails");
    assert_eq!(value(&held.0[1]), Some((1, now + 1 - T0)));
}

/// Before the first cycle there is none under way, whatever the times of the
/// starts: no instance takes the wakes of another.
#[test]
fn a_part_that_starts_before_the_run_leaves_the_wakes_of_others() {
    let mut sched = Sched::new(100, 200);
    let mut start = |now, gap| Instance::start(&other(gap), now, &mut sched).expect("it starts");
    // They ask for 60 and 71, and both come late, in the first cycle.
    let mut held = Held(vec![start(50, 10), start(70, 1)]);
    assert_eq!(sched.hints(), 2);
    assert_eq!(sched.next(&mut held, Driver::Simulation), Next::Cycle(100));
    sched.begin(&mut held, 100).expect("no clock is read");
    for held in &mut held.0 {
        assert!(held.is_due());
        held.cycle(100, &mut sched).expect("no node fails");
        assert_eq!(held.result::<i64>().expect("it has one").value(), Some(&1));
    }
}

/// Another instance has a hint for the time of the cycle in the queue while a
/// part starts in that cycle. The part takes no hint but its own.
#[test]
fn a_part_that_starts_in_a_cycle_leaves_the_wakes_of_others() {
    let mut sched = Sched::new(T0, T0 + 100);
    let mut held = Held(vec![
        Instance::start(&other(4), T0, &mut sched).expect("it starts"),
    ]);
    let now = begin(&mut sched, &mut held).expect("it ticks");
    // Its wake is for `now`, from a start that came before.
    let early = Instance::start(&other(1), now - 1, &mut sched).expect("it starts");
    held.0.push(early);
    let before = sched.hints();
    let mut new = Instance::start(&part(0), now, &mut sched).expect("it starts");
    // The wake at `now` made its node due without a hint. The ticks and node 3
    // have theirs.
    assert!(new.is_due());
    assert_eq!(sched.hints(), before + 2);
    log();
    new.cycle(now, &mut sched).expect("no node fails");
    assert_eq!(log(), [format!("run 2 woken at {now}")]);
    held.0[0].cycle(now, &mut sched).expect("no node fails");
    // The other's wake comes late, and is not lost.
    assert_eq!(begin(&mut sched, &mut held), Some(now + 1));
    assert!(held.0[1].is_due());
}

/// After a cycle is over, a wake at its time has a cycle of its own.
#[test]
fn a_part_that_starts_after_a_cycle_gets_the_next() {
    let mut sched = Sched::new(T0, T0 + 100);
    let mut held = Held(vec![
        Instance::start(&other(4), T0, &mut sched).expect("it starts"),
    ]);
    let now = begin(&mut sched, &mut held).expect("it ticks");
    held.0[0].cycle(now, &mut sched).expect("no node fails");
    let next = sched.next(&mut held, Driver::Simulation);
    assert_eq!(next, Next::Cycle(now + 4));
    let late = Instance::start(&part(0), now, &mut sched).expect("it starts");
    assert!(!late.is_due());
    held.0.push(late);
    log();
    assert_eq!(begin(&mut sched, &mut held), Some(now + 1));
    held.0[1].cycle(now + 1, &mut sched).expect("no node fails");
    assert_eq!(log(), [format!("run 2 woken at {}", now + 1)]);
}

/// A wake that a body asked for before it failed leaves nothing in the queue.
#[test]
fn a_node_that_fails_leaves_no_hint() {
    let mut wiring = Wiring::new();
    let ticks = wiring.node::<Ticking>(every(1, 1), ());
    wiring.node::<Once>(OnceAfter { id: 1, after: 1 }, (ticks,));
    let plan = Arc::new(wiring.plan());
    let mut sched = Sched::new(T0, T0 + 100);
    fail(&["start 1"]);
    assert!(Instance::start(&plan, T0, &mut sched).is_err());
    // The previously started ticks were stopped and their hint was removed.
    assert_eq!(sched.hints(), 0);

    let mut wiring = Wiring::new();
    let x = wiring.node::<Ticking>(every(1, 1), ());
    wiring.node::<AsksAndFails>((), (x,));
    let mut run = Run::start(&Arc::new(wiring.plan()), T0, T0 + 100).expect("it starts");
    assert_eq!(run.next(Driver::Simulation), Next::Cycle(T0 + 1));
    assert!(run.cycle(T0 + 1).is_err());
    assert_eq!(run.hints(), 0);
}

/// A client that asks for these keys, in turn. The result has the keys that are held.
fn asks(keys: &str) -> Arc<Plan> {
    let mut wiring = Wiring::new();
    let assigned = keyed(&mut wiring, &[]);
    let key = row(&mut wiring, keys);
    let ((), asked) = wiring.subscription(assigned, |w, service| {
        service.call(w, key);
    });
    wiring.result(asked);
    Arc::new(wiring.plan())
}

/// The keys that the adaptor of such an instance sees.
fn asked(part: &Instance, now: Time) -> Vec<i64> {
    let keys = part.result::<Set<i64>>().expect("it has a result");
    let keys = keys.value().expect("it is valid").keys(now);
    keys.members().copied().collect()
}

/// CRUN-6. Both have the number 1, each in its own scheduler. The end of one with what the
/// other scheduler shares is refused, and takes nothing from either.
#[test]
fn a_part_ends_with_its_own_scheduler_alone() {
    let mut scheds = [(); 2].map(|()| Sched::new(T0, T0 + 10));
    let mut parts = scheds
        .each_mut()
        .map(|sched| Instance::start(&asks("7"), T0, sched).expect("it starts"));
    assert_eq!(parts[0].id(), parts[1].id());
    let end = std::panic::AssertUnwindSafe(|| parts[0].end(scheds[1].given()));
    assert!(std::panic::catch_unwind(end).is_err());
    for (part, sched) in parts.iter_mut().zip(&mut scheds) {
        assert_eq!(sched.next(part, Driver::Simulation), Next::Cycle(T0));
        sched.begin(part, T0).expect("no clock is read");
        part.cycle(T0, sched).expect("no node fails");
        assert_eq!(asked(part, T0), [7]);
        part.end(sched.given()).expect("it stops");
    }
}

/// SVC-9, CRUN-6. Both have a service with the number 0. Each gathers the keys of its own
/// clients, also once the one that started first has ended and held a key.
#[test]
fn a_part_keeps_its_books_as_another_ends() {
    let mut sched = Sched::new(T0, T0 + 10);
    let plans = [asks("7"), asks("5 _ 6")];
    let parts = plans.map(|plan| Instance::start(&plan, T0, &mut sched).expect("it starts"));
    let mut held = Held(parts.into());
    assert_eq!(begin(&mut sched, &mut held), Some(T0));
    for part in &mut held.0 {
        part.cycle(T0, &mut sched).expect("no node fails");
    }
    assert_eq!(asked(&held.0[0], T0), [7]);
    assert_eq!(asked(&held.0[1], T0), [5]);
    held.0[0].end(sched.given()).expect("it stops");
    assert_eq!(begin(&mut sched, &mut held), Some(T0 + 2));
    held.0[1].cycle(T0 + 2, &mut sched).expect("no node fails");
    assert_eq!(asked(&held.0[1], T0 + 2), [6]);
    held.0[1].end(sched.given()).expect("it stops");
}
