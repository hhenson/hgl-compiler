//! How members end: with a failure or a panic in each of their steps (MAP-12),
//! and with the graph around them.

use std::cell::Cell;
use std::sync::Arc;

use hgl_engine::{
    Cx, Dict, Driver, FOREVER, Failure, Failures, Fault, In, Join, Next, NodeDesc, Out, Phase,
    Piece, Run, Wiring, stored,
};

use crate::common::START;
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{
    Act, Both, Count, Finds, Hooked, INNER, MAP, OUTER, Shown, Silent, cells, desc, dict, gives,
    over, rows, said, say, steps, value,
};

thread_local! {
    /// How many more times a [`Weak`] gets through the hook that this names.
    static LEFT: Cell<(&str, i64)> = const { Cell::new(("", 0)) };
}

/// In place of a count: the hook panics each time.
const PANICS: i64 = i64::MIN;
/// It fails each time.
const EACH: i64 = i64::MIN + 1;
/// It fails once, and then panics each time.
const THEN_PANICS: i64 = i64::MIN + 2;

/// Fails once, as the count for `hook` is used up, or does what stands in its place.
fn may_fail(hook: &'static str) -> Result<(), Fault> {
    let (named, left) = LEFT.get();
    if named != hook {
        return Ok(());
    }
    let next = match left {
        PANICS | EACH => left,
        THEN_PANICS => PANICS,
        _ => left - 1,
    };
    LEFT.set((named, next));
    match left {
        0 | EACH | THEN_PANICS => Err(Fault::new("test.weak", Weak::DESC.at)),
        PANICS => panic!("a weak {hook}"),
        _ => Ok(()),
    }
}

stored! {
    /// Gives its value. Each hook may fail. It has a dictionary of its own, so a
    /// copy of it is made anew.
    struct Weak { own: Dict<i64, i64> }
}
impl Piece for Weak {
    const DESC: &'static NodeDesc = &desc("Weak", 50);
    const STARTS: bool = true;
    const STOPS: bool = true;
    type Consts = ();
    type In = (i64, i64);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        may_fail("init")?;
        let own = Dict::default();
        Ok(Weak { own })
    }

    fn start(&mut self, (): &(), _: &mut Cx<'_>) -> Result<(), Fault> {
        may_fail("start")?;
        say("start".to_owned());
        Ok(())
    }

    fn run(
        &mut self,
        (): &(),
        (key, v): (In<'_, i64>, In<'_, i64>),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        may_fail("run")?;
        if let Some(value) = v.value() {
            let key = key.value().copied().unwrap_or(-1);
            say(format!("run {key}"));
            out.write(*value);
        }
        Ok(())
    }

    fn stop(
        &mut self,
        (): &(),
        (key, _): (In<'_, i64>, In<'_, i64>),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let key = key.value().copied().unwrap_or(-1);
        say(format!("stop {key}"));
        may_fail("stop")
    }
}

/// Runs members of two [`Weak`]s in a row whose `hook` fails after it went well
/// so many times. Gives the failure, and what the hooks told, sorted.
fn weak(hook: &'static str, after: i64, acts: Vec<(i64, Vec<Act>)>) -> (Failures, Vec<String>) {
    let mut wiring = Wiring::new();
    let d = dict(&mut wiring, acts);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let key = inner.key();
        let first = inner.node::<Weak>((), (key, v));
        inner.node::<Weak>((), (key, first))
    });
    wiring.result(made);
    said();
    LEFT.set((hook, after));
    let (_, ended) = cells(wiring, Dict::<i64, i64>::change);
    LEFT.set(("", 0));
    let mut told = said();
    told.sort_unstable();
    (ended.expect_err("it fails"), told)
}

/// Checks a failure of a [`Weak`] in the member of `key`.
#[track_caller]
fn is_weak(failure: &Failure, phase: Phase, key: i64) {
    let Failure { code, node, .. } = failure;
    assert_eq!((*code, *node), ("test.weak", Weak::DESC));
    assert_eq!((failure.phase, steps(failure)), (phase, vec![("map", key)]));
}

/// The state of a member cannot be made: half way in the first one, and in one
/// that is a copy. The member that is there runs all the same, and stops.
#[test]
fn an_init_of_a_member_fails() {
    let (failed, told) = weak("init", 1, vec![(1, vec![Set(1, 1)])]);
    is_weak(&failed.first, Phase::Init, 1);
    assert_eq!((failed.stop, told), (None, vec![]));

    let acts = vec![(1, vec![Set(1, 1)]), (2, vec![Set(1, 2), Set(2, 2)])];
    let (failed, told) = weak("init", 3, acts);
    is_weak(&failed.first, Phase::Init, 2);
    let expected = [
        "run 1", "run 1", "run 1", "run 1", "start", "start", "stop 1", "stop 1",
    ];
    assert_eq!(
        (failed.stop, told),
        (None, expected.map(str::to_owned).to_vec())
    );
}

/// The second `start` in a member fails, and the first node is stopped.
#[test]
fn a_start_of_a_member_fails() {
    let acts = vec![(1, vec![Set(1, 1)]), (2, vec![Set(1, 2), Set(2, 2)])];
    let (failed, told) = weak("start", 3, acts);
    is_weak(&failed.first, Phase::Start, 2);
    let expected = [
        "run 1", "run 1", "run 1", "run 1", "start", "start", "start", "stop 1", "stop 1", "stop 2",
    ];
    assert_eq!(
        (failed.stop, told),
        (None, expected.map(str::to_owned).to_vec())
    );
}

/// A `stop` that fails keeps none from stopping: not the other node of its
/// member, not the others that leave, and not the one that stays.
#[test]
fn a_stop_of_a_member_fails() {
    let sets = vec![Set(1, 1), Set(2, 2), Set(3, 3), Set(4, 4)];
    let acts = vec![
        (1, sets),
        (2, vec![Remove(1), Remove(2), Remove(3), Set(4, 5)]),
    ];
    let (failed, mut told) = weak("stop", 2, acts);
    assert_eq!(
        (failed.first.code, failed.first.phase),
        ("test.weak", Phase::Stop)
    );
    told.retain(|told| told.starts_with("stop"));
    let expected = [1, 1, 2, 2, 3, 3, 4, 4].map(|key| format!("stop {key}"));
    assert_eq!((failed.stop, told), (None, expected.to_vec()));
}

/// The same at the end of the run.
#[test]
fn a_stop_at_the_end_of_the_run_fails() {
    let (failed, mut told) = weak("stop", 1, vec![(1, vec![Set(1, 1), Set(2, 2)])]);
    assert_eq!(
        (failed.first.code, failed.first.phase),
        ("test.weak", Phase::Stop)
    );
    assert_eq!(failed.first.path.steps.len(), 1);
    told.retain(|told| told.starts_with("stop"));
    let expected = [1, 1, 2, 2].map(|key| format!("stop {key}"));
    assert_eq!(told, expected);
}

/// Two members fail in one cycle, and one of the two leaves (ERR-17).
#[test]
fn two_members_fail() {
    let acts = vec![
        (1, vec![Set(1, 1), Set(2, 2), Set(3, 3)]),
        (2, vec![Set(1, 0), Set(2, 0), Set(3, 4)]),
    ];
    let (cells, ended) = cells(over::<Halves>(acts), Dict::<i64, i64>::change);
    assert_eq!(cells, ["1 {1: 12, 2: 6, 3: 4}"]);
    let failed = ended.expect_err("it fails").first;
    assert!(["1", "2"].contains(&&*failed.path.steps[0].key), "{failed}");
}

/// Runs a graph as a program does, with `mode` for each `stop` of a [`Weak`], and gives both
/// failures that it ends with.
fn failures(wiring: Wiring, mode: i64) -> Failures {
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts");
    let mut cycles = || -> Result<(), Failures> {
        while let Next::Cycle(now) = run.next(Driver::Simulation) {
            run.cycle(now)?;
        }
        run.finish()
    };
    LEFT.set(("stop", mode));
    let ended = cycles();
    LEFT.set(("", 0));
    said();
    ended.expect_err("each `stop` fails")
}

/// The paths of both failures, each of the `stop` of a [`Weak`], sorted.
#[track_caller]
fn stopped(failed: &Failures) -> [Vec<(&'static str, i64)>; 2] {
    let stop = failed.stop.as_deref().expect("another `stop` failed");
    let mut paths = [&failed.first, stop].map(|failure| {
        assert_eq!((failure.code, failure.phase), ("test.weak", Phase::Stop));
        steps(failure)
    });
    paths.sort_unstable();
    paths
}

/// A map whose members are one [`Weak`] each.
fn of_one(acts: Vec<(i64, Vec<Act>)>) -> Wiring {
    let mut wiring = Wiring::new();
    let d = dict(&mut wiring, acts);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let key = inner.key();
        inner.node::<Weak>((), (key, v))
    });
    wiring.result(made);
    wiring
}

/// Three members, of which two leave in one cycle and the third stops at the end.
fn two_leave() -> Wiring {
    let sets = vec![Set(1, 1), Set(2, 2), Set(3, 3)];
    of_one(vec![(1, sets), (2, vec![Remove(1), Remove(2)])])
}

/// ERR-17.6. The `stop` of each member fails: the two that are reported are those of the
/// cycle.
#[test]
fn a_stop_that_fails_at_the_end_does_not_replace_one_before_it() {
    let failed = failures(two_leave(), EACH);
    assert_eq!(stopped(&failed), [1, 2].map(|key| vec![("map", key)]));
}

/// CRUN-6, ERR-17.6. Of the two that leave one fails, and the other panics and is reported
/// for that. The next failure is then that of the end, and not the panic again.
#[test]
fn a_panic_in_a_stop_is_not_its_own_later_failure() {
    let failed = failures(two_leave(), THEN_PANICS);
    let stop = failed.stop.expect("the third `stop` panicked");
    for failure in [&failed.first, &*stop] {
        assert_eq!((failure.code, failure.phase), (Failure::PANIC, Phase::Stop));
    }
    assert_ne!(steps(&failed.first), [("map", 3)]);
    assert_eq!(steps(&stop), [("map", 3)]);
}

/// ERR-17.6. Two nodes of one member panic with the same words at one place. Both are
/// reported, though nothing tells them apart.
#[test]
fn two_stops_that_panic_alike_are_both_reported() {
    let mut wiring = Wiring::new();
    let d = dict(&mut wiring, vec![(1, vec![Set(1, 1)])]);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let key = inner.key();
        let first = inner.node::<Weak>((), (key, v));
        inner.node::<Weak>((), (key, first))
    });
    wiring.result(made);
    let failed = failures(wiring, PANICS);
    assert_eq!(
        (failed.first.code, failed.first.phase),
        (Failure::PANIC, Phase::Stop)
    );
    assert_eq!(failed.stop.as_deref(), Some(&failed.first));
}

/// ERR-4, ERR-17.6. The `stop` of two members fails at the end of the run, and the report
/// names both keys.
#[test]
fn two_stops_at_the_end_name_their_members() {
    let failed = failures(of_one(vec![(1, vec![Set(1, 1), Set(2, 2)])]), EACH);
    assert_eq!(stopped(&failed), [1, 2].map(|key| vec![("map", key)]));
    let report = failed.to_string();
    for key in ["`map`[1]", "`map`[2]"] {
        assert!(report.contains(key), "{report}");
    }
}

/// The same for members of a member: at the end, and as they leave in a cycle, while the
/// member around them stays.
#[test]
fn two_stops_in_a_member_of_a_member_name_the_way() {
    for leave in [false, true] {
        let mut wiring = Wiring::new();
        let around = dict(&mut wiring, vec![(1, vec![Set(7, 1)])]);
        let mut acts = vec![(1, vec![Set(1, 1), Set(2, 2)])];
        if leave {
            acts.push((2, vec![Remove(1), Remove(2)]));
        }
        let d = dict(&mut wiring, acts);
        let made = wiring.map(OUTER, Join::Inner, (around,), |outer, (_,)| {
            let d = outer.outer(d);
            outer.map(INNER, Join::Inner, (d,), |inner, (v,)| {
                let key = inner.key();
                inner.node::<Weak>((), (key, v))
            })
        });
        wiring.result(made);
        let failed = failures(wiring, EACH);
        let expected = [1, 2].map(|key| vec![("outer", 7), ("inner", key)]);
        assert_eq!(stopped(&failed), expected, "leave: {leave}");
    }
}

node! {
    /// 12 by its value. For -1 it panics.
    Halves, 51, {},
    (v: i64) -> i64,
    |_own, out, _cx| {
        let v = v.value().copied().unwrap_or(1);
        assert!(v != -1, "no half of -1");
        out.write(12_i64.checked_div(v).ok_or(Fault::new("test.zero", Self::DESC.at))?);
    }
}

/// A panic two graphs in. It names the node there, and the way to it. It is what
/// is reported, whatever failed before it.
#[test]
fn a_panic_in_a_member_of_a_member() {
    let mut wiring = Wiring::new();
    // The rows are keys 0 and 1, and 0 has the value 1.
    let numbers = dict(
        &mut wiring,
        vec![(1, vec![Set(7, 31)]), (2, vec![Set(7, 41), Set(8, 1)])],
    );
    let rows = rows(&mut wiring, numbers);
    let made = wiring.map(OUTER, Join::Inner, (rows,), |inner, (row,)| {
        inner.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            let trap = inner.node::<Trap>((), (v,));
            inner.node::<Halves>((), (trap,))
        })
    });
    wiring.result(made);
    let (cells, ended) = cells(wiring, Dict::<i64, Dict<i64, i64>>::change);
    assert_eq!(cells, ["1 {7: {0: 12, 1: 4}}"]);
    let failed = ended.expect_err("it panics").first;
    assert_eq!((failed.code, failed.node), (Failure::PANIC, Halves::DESC));
    assert_eq!(steps(&failed), [("outer", 7), ("inner", 1)]);
    assert_eq!(
        failed.to_string(),
        "members.hgl:51: engine.panic, in run of `Halves` in `outer`[7] `inner`[1]: no half of -1"
    );
}

node! {
    /// Turns 4 into -1.
    Trap, 52, {},
    (v: i64) -> i64,
    |_own, out, _cx| {
        let v = v.value().copied().unwrap_or(0);
        out.write(if v == 4 { -1 } else { v });
    }
}

/// A panic leaves at once, also where another member failed before it.
#[test]
fn a_panic_is_reported_before_a_failure() {
    for (zero, minus) in [(1, 2), (2, 1)] {
        let acts = vec![(1, vec![Set(zero, 0), Set(minus, -1)])];
        let (_, ended) = cells(over::<Halves>(acts), Dict::<i64, i64>::change);
        let failed = ended.expect_err("it fails").first;
        assert_eq!(
            (failed.code, steps(&failed)),
            (Failure::PANIC, vec![("map", minus)])
        );
    }
}

/// A panic in `init`, `start` and `stop` of a member, each with its path. Those
/// that had started are stopped.
#[test]
fn a_panic_in_a_hook_of_a_member() {
    for (hook, phase) in [
        ("init", Phase::Init),
        ("start", Phase::Start),
        ("stop", Phase::Stop),
    ] {
        let acts = vec![(1, vec![Set(1, 1)]), (2, vec![Remove(1)])];
        let (failed, _) = weak(hook, PANICS, acts);
        assert_eq!(
            (failed.first.code, failed.first.phase),
            (Failure::PANIC, phase)
        );
        assert_eq!(steps(&failed.first), [("map", 1)]);
        assert_eq!(failed.first.panic, Some(format!("a weak {hook}")));
    }
}

/// The graph around ends in the middle of a cycle, before the host saw what
/// happened to its dictionary in it. A member finds its entry gone all the same
/// where the key left (MAP-7). In the result of a `map` the value is still there
/// then.
#[test]
fn a_run_that_fails_before_the_turn_of_a_map() {
    for over_a_map in [false, true] {
        let mut wiring = Wiring::new();
        let broken = value(&mut wiring, vec![(1, 1), (2, 0)]);
        // It runs after the first `map`, and before the second.
        let broken = wiring.node::<Trap>((), (broken,));
        let broken = wiring.node::<Halves>((), (broken,));
        let numbers = vec![(1, vec![Set(1, 5), Set(2, 6)]), (2, vec![Remove(1)])];
        let mut d = dict(&mut wiring, numbers);
        if over_a_map {
            d = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
                inner.node::<Trap>((), (v,))
            });
        }
        let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            let (key, base) = (inner.key(), inner.outer(broken));
            inner.node::<Hooked>((), (key, v, base))
        });
        wiring.result(made);
        said();
        let (_, ended) = cells(wiring, Dict::<i64, i64>::change);
        let failed = ended.expect_err("it fails").first;
        assert_eq!((failed.code, failed.path.steps.len()), ("test.zero", 0));
        let mut told = said();
        told.retain(|told| told.starts_with("stop"));
        told.sort_unstable();
        let expected = ["stop 1 after 1 with None", "stop 2 after 1 with Some(6)"];
        assert_eq!(told, expected);
    }
}

/// A key that comes back gets a new member, in the slot of the old one too.
#[test]
fn a_member_that_comes_back_is_new() {
    let turn = [vec![Set(1, 1)], vec![Remove(1)]];
    let acts = (1..=6).zip(turn.into_iter().cycle()).collect();
    let (cells, ended) = cells(over::<Count>(acts), Dict::<i64, i64>::change);
    assert_eq!(ended, Ok(()));
    let expected = [
        "1 {1: 101}",
        "2 {} -1",
        "3 {1: 101}",
        "4 {} -1",
        "5 {1: 101}",
        "6 {} -1",
    ];
    assert_eq!(cells, expected);
}

node! {
    /// Fails when it stops.
    Unstoppable, 53, {},
    (v: i64) -> i64,
    |_own, out, _cx| {
        out.write(v.value().copied().unwrap_or(0));
    }
    const STOPS: bool = true;

    fn stop(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Err(Fault::new("test.stop", Self::DESC.at))
    }
}

node! {
    /// Fails when it starts.
    Unstartable, 54, {},
    (v: i64) -> i64,
    |_own, out, _cx| {
        out.write(v.value().copied().unwrap_or(0));
    }
    const STARTS: bool = true;

    fn start(&mut self, (): &(), _: &mut Cx<'_>) -> Result<(), Fault> {
        Err(Fault::new("test.start", Self::DESC.at))
    }
}

/// A `start` in a member fails, and then the `stop` of a node that had started.
/// Both are reported, each with its way.
#[test]
fn a_stop_after_a_start_that_failed_fails() {
    let mut wiring = Wiring::new();
    let d = dict(&mut wiring, vec![(1, vec![Set(7, 1)])]);
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let first = inner.node::<Unstoppable>((), (v,));
        inner.node::<Unstartable>((), (first,))
    });
    wiring.result(made);
    let (_, ended) = cells(wiring, Dict::<i64, i64>::change);
    let Failures { first, stop } = ended.expect_err("it fails");
    let stop = stop.expect("a `stop` failed too");
    for (failure, code, phase) in [
        (&first, "test.start", Phase::Start),
        (&*stop, "test.stop", Phase::Stop),
    ] {
        assert_eq!((failure.code, failure.phase), (code, phase));
        assert_eq!(steps(failure), [("map", 7)]);
    }
}

node! {
    /// Fails at the second key.
    Narrow, 55, {},
    (d: Dict<i64, i64>) -> i64,
    |_own, _out, _cx| {
        if d.keys().count() > 1 {
            return Err(Fault::new("test.narrow", Self::DESC.at));
        }
    }
}

/// The graph around fails after the turn in which a member started, so that one
/// stops in its first cycle. What it finds is new to it, and nothing is lost: not
/// the entry of a key that came to the other dictionary and left again.
#[test]
fn a_member_stops_in_the_cycle_of_its_start() {
    let mut wiring = Wiring::new();
    let a = vec![(1, vec![Set(1, 1)]), (2, vec![Set(2, 2)])];
    let a = dict(&mut wiring, a);
    let b = vec![(1, vec![Set(1, 3)]), (2, vec![Set(2, 4), Remove(2)])];
    let b = dict(&mut wiring, b);
    let base = value(&mut wiring, vec![(1, 5)]);
    let made = wiring.map(MAP, Join::Outer, (a, b), |inner, (a, b)| {
        let (key, base) = (inner.key(), inner.outer(base));
        inner.node::<Finds>((), (key, a, b, base))
    });
    let narrow = wiring.node::<Narrow>((), (made,));
    wiring.result(narrow);
    said();
    let (_, ended) = cells(wiring, i64::change);
    assert_eq!(ended.expect_err("it fails").first.code, "test.narrow");
    let mut told = said();
    told.retain(|told| told.starts_with("stop"));
    told.sort_unstable();
    let expected = [
        "stop 1: 1 1 ago, 3 1 ago, 5 1 ago",
        "stop 2: 2 0 ago new, -, 5 0 ago new",
    ];
    assert_eq!(told, expected);
}

/// The graph around ends before the host saw that two keys left. Only the entry
/// that had a value is lost (END-5).
#[test]
fn a_stop_before_the_turn_loses_only_what_had_a_value() {
    let mut wiring = Wiring::new();
    let broken = value(&mut wiring, vec![(1, 1), (2, 0)]);
    let numbers = vec![
        (1, vec![Set(1, 5), Set(2, 20), Set(3, 6)]),
        (2, vec![Remove(1), Remove(2)]),
    ];
    let d = dict(&mut wiring, numbers);
    let d = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        inner.node::<Silent>((), (v,))
    });
    // It runs after the first `map`, and before the second.
    let broken = wiring.node::<Trap>((), (broken,));
    let broken = wiring.node::<Halves>((), (broken,));
    let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
        let (key, base) = (inner.key(), inner.outer(broken));
        inner.node::<Finds>((), (key, v, v, base))
    });
    wiring.result(made);
    said();
    let (_, ended) = cells(wiring, Dict::<i64, i64>::change);
    assert_eq!(ended.expect_err("it fails").first.code, "test.zero");
    let mut told = said();
    told.retain(|told| told.starts_with("stop"));
    told.sort_unstable();
    let expected = [
        "stop 1: -, -, 12 1 ago",
        "stop 2: - lost, - lost, 12 1 ago",
        "stop 3: -, -, 12 1 ago",
    ];
    assert_eq!(told, expected);
}

/// A dictionary that is itself an entry leaves, with a key that had no value. The
/// member that has the key from elsewhere lost nothing, and is not woken (END-5).
#[test]
fn a_dictionary_that_leaves_loses_only_what_had_a_value() {
    let mut wiring = Wiring::new();
    let a = vec![(1, vec![Set(7, 1)]), (2, vec![Remove(7)])];
    let a = dict(&mut wiring, a);
    let b = vec![(1, vec![Set(7, 2)]), (3, vec![Set(7, 3)])];
    let b = dict(&mut wiring, b);
    let (a, b) = (rows(&mut wiring, a), rows(&mut wiring, b));
    // A digit is below 10, so none of them gets through.
    let a = wiring.map(OUTER, Join::Inner, (a,), |inner, (row,)| {
        inner.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            inner.node::<Silent>((), (v,))
        })
    });
    let made = wiring.map(OUTER, Join::Outer, (a, b), |inner, rows| {
        inner.map(INNER, Join::Outer, rows, |inner, (a, b)| {
            inner.node::<Both>((), (a, b))
        })
    });
    wiring.result(made);
    // `Both` counts how often it ran.
    gives::<Dict<i64, Dict<i64, i64>>>(wiring, &["1 {7: {0: 10002}}", "3 {7: {0: 20003}}"]);
}

/// What the other members did in the turn that fails stands (MAP-12, ERR-8). The
/// result says so: it has a value where an entry has one.
#[test]
fn a_map_that_fails_settles_its_result() {
    // For 5 it gives nothing, and for 0 it fails.
    let of = |acts| {
        let mut wiring = Wiring::new();
        let d = dict(&mut wiring, acts);
        let made = wiring.map(MAP, Join::Inner, (d,), |inner, (v,)| {
            let silent = inner.node::<Silent>((), (v,));
            let half = inner.node::<Halves>((), (v,));
            inner.node::<First>((), (silent, half))
        });
        wiring.result(made);
        Run::start(&Arc::new(wiring.plan()), 10, 100).expect("it starts")
    };
    let result = |run: &Run| {
        let result = run.root().result::<Dict<i64, i64>>().expect("a result");
        let ticks = (result.valid(), result.modified(), result.lost());
        (ticks, Dict::whole(result))
    };

    // The first cycle, in which one member gives a value and another one fails.
    let mut run = of(vec![(1, vec![Set(1, 20), Set(2, 0)])]);
    let failed = run.cycle(11).expect_err("it fails").first;
    assert_eq!(
        (failed.code, steps(&failed)),
        ("test.zero", vec![("map", 2)])
    );
    assert_eq!(
        result(&run),
        ((true, true, false), "{1: 20, 2: -}".to_owned())
    );
    assert_eq!(run.end(), Ok(()));

    // The last value leaves, a key without one stays, and another member fails.
    let mut run = of(vec![
        (1, vec![Set(1, 20), Set(2, 5), Set(3, 5)]),
        (2, vec![Remove(1), Set(3, 0)]),
    ]);
    assert_eq!(run.cycle(11), Ok(()));
    let all = "{1: 20, 2: -, 3: -}".to_owned();
    assert_eq!(result(&run), ((true, true, false), all));
    let failed = run.cycle(12).expect_err("it fails").first;
    assert_eq!(
        (failed.code, steps(&failed)),
        ("test.zero", vec![("map", 3)])
    );
    let rest = "{2: -, 3: -}".to_owned();
    assert_eq!(result(&run), ((false, false, true), rest));
    assert_eq!(run.end(), Ok(()));
}

node! {
    /// The first of two.
    First, 56, {},
    (v: i64, _half: i64) -> i64,
    |_own, out, _cx| {
        if let Some(value) = v.value() && v.modified() {
            out.write(*value);
        }
    }
}

node! {
    /// Zero fails the outer member. The sign elsewhere adds or removes a key.
    SplitOrFail, 57, {},
    (v: i64) -> Dict<i64, i64>,
    |_own, out, _cx| {
        match v.value() {
            Some(0) => return Err(Fault::new("test.zero", Self::DESC.at)),
            Some(1) => out.set(7, 1),
            _ => out.remove(7),
        }
    }
}

/// ERR-8, CRUN-6. Only the evaluation fault can be captured. The lifecycle
/// failure must escape with its path even when the other member ran first.
fn nested_failure(hook: &'static str, phase: Phase) {
    let mut wiring = Wiring::new();
    let acts = if phase == Phase::Stop {
        vec![
            (1, vec![Set(1, -1), Set(2, 1)]),
            (2, vec![Set(1, 0), Set(2, -1)]),
        ]
    } else {
        vec![(1, vec![Set(1, 0), Set(2, 1)])]
    };
    let d = dict(&mut wiring, acts);
    let result = wiring.map(OUTER, Join::Inner, (d,), |outer, (v,)| {
        let row = outer.node::<SplitOrFail>((), (v,));
        outer.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            let key = inner.key();
            inner.node::<Weak>((), (key, v))
        })
    });
    wiring.result(result);
    LEFT.set((hook, 0));
    let (_, ended) = cells(wiring, Dict::<i64, Dict<i64, i64>>::change);
    LEFT.set(("", 0));
    let first = ended.unwrap_err().first;
    assert_eq!((first.code, first.phase), ("test.weak", phase));
    assert_eq!(steps(&first), [("outer", 2), ("inner", 7)]);
}

#[test]
fn nested_init_escapes() {
    nested_failure("init", Phase::Init);
}

#[test]
fn nested_start_escapes() {
    nested_failure("start", Phase::Start);
}

#[test]
fn nested_stop_escapes() {
    nested_failure("stop", Phase::Stop);
}

node! {
    /// END-11. Lose the whole dictionary on a loss of the key.
    Book, 60, {},
    (key: i64) -> Dict<i64, i64>,
    |_own, out, _cx| {
        match key.value() {
            Some(&key) => out.set(key, 42),
            None => out.invalidate(),
        }
    }
}

/// END-4, END-11, TIME-10, MAP-7. Selection and split both lose 7.
/// It stays gone when 8 arrives, and on return gets a fresh member.
#[test]
fn invalidating_the_whole_ends_the_member_and_selection() {
    use crate::common::members::drive;
    use crate::common::refs::row;

    let mut wiring = Wiring::new();
    let keys = row(&mut wiring, "7 - 8 7");
    let book = wiring.node::<Book>((), (keys,));
    let seven = row(&mut wiring, "7");
    let selected = wiring.select(book, seven);
    let mapped = wiring.map(MAP, Join::Inner, (book,), |inner, (v,)| {
        let key = inner.key();
        inner.node::<Hooked>((), (key, v, key))
    });
    wiring.result(mapped);
    let observed = wiring.node::<crate::nodes::Pass>(7, (selected,));
    wiring.node::<crate::nodes::Quiet>((), (observed,));
    crate::nodes::log();
    said();
    let mut rows = Vec::new();
    drive(
        wiring,
        |_| {},
        |_, result: In<'_, Dict<i64, i64>>| {
            rows.push(Dict::whole(result));
        },
    )
    .unwrap();
    assert_eq!(rows, ["{7: 4271}", "{}", "{8: 4281}", "{7: 4271, 8: 4281}"]);
    let reads: Vec<_> = crate::nodes::log()
        .into_iter()
        .filter(|s| s.starts_with("run"))
        .collect();
    assert_eq!(reads, ["run 7 42 new", "run 7 - lost", "run 7 42 new"]);
    let stops: Vec<_> = said()
        .into_iter()
        .filter(|s| s.starts_with("stop 7"))
        .collect();
    assert_eq!(
        stops,
        ["stop 7 after 1 with None", "stop 7 after 1 with Some(42)"]
    );
}

/// MAP-7, TIME-5. Right supplies a previously absent split in place.
/// A failure at the host's rank ends the run before the host gathers.
/// HGraph misses 42 here (#2151, records::engine_order_on_the_sdk).
#[test]
fn stop_finds_a_new_split_before_gather() {
    let mut wiring = Wiring::new();
    let trigger = value(&mut wiring, vec![(1, 1), (2, 0)]);
    let broken = wiring.node::<Halves>((), (trigger,));
    wiring.node::<crate::nodes::Quiet>((), (broken,));
    let left = dict(&mut wiring, vec![(1, vec![Set(7, 11)])]);
    let right = dict(
        &mut wiring,
        vec![(1, vec![Set(8, 12)]), (2, vec![Set(7, 42)])],
    );
    let made = wiring.map(OUTER, Join::Outer, (left, right), |inner, (a, b)| {
        let key = inner.key();
        inner.node::<Finds>((), (key, a, b, key))
    });
    wiring.result(made);
    said();
    let (_, ended) = cells(wiring, Dict::<i64, i64>::change);
    assert_eq!(ended.unwrap_err().first.code, "test.zero");
    let mut seven = said();
    seven.retain(|line| line.contains(" 7:"));
    assert_eq!(
        seven,
        [
            "run 7: 11 0 ago new, -, 7 0 ago new",
            "stop 7: 11 1 ago, 42 0 ago new, 7 1 ago"
        ]
    );
}

stored! {
    /// A native key whose hash can fail during an edit and again at stop.
    #[derive(Clone, Default, PartialEq, Eq)]
    pub struct Fragile { id: i64 }
}
hgl_engine::value_struct! { impl Fragile, 1, bench::keys::Fragile { id: i64 } }

thread_local! {
    static HASH_PANIC: Cell<Option<&'static str>> = const { Cell::new(None) };
}

impl std::hash::Hash for Fragile {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        if let Some(message) = HASH_PANIC.get() {
            HASH_PANIC.set(Some("refresh"));
            panic!("{message}");
        }
        self.id.hash(state);
    }
}

node! {
    /// Edit the same table after both members have started.
    FragileBook, 70, {},
    (step: i64) -> Dict<Fragile, i64>,
    |_own, out, _cx| {
        if step.value() == Some(&1) {
            out.set(Fragile { id: 7 }, 7);
            out.set(Fragile { id: 8 }, 8);
        } else {
            HASH_PANIC.set(Some("edit"));
            out.set(Fragile { id: 7 }, 42);
        }
    }
}

node! {
    /// Remember the member independently of the split available at stop.
    Remember, 71, { id: i64 = 0 },
    (v: i64) -> i64,
    |own, out, _cx| {
        own.id = *v.value().unwrap();
        out.write(own.id);
    }
    const STOPS: bool = true;

    fn stop(
        &mut self,
        (): &(),
        _: (In<'_, i64>,),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        say(format!("stop {}", self.id));
        Ok(())
    }
}

/// CRUN-6, MAP-7. A failing lookup at stop cannot skip either member.
#[test]
fn a_panicking_hash_during_refresh_still_stops_every_member() {
    let mut wiring = Wiring::new();
    let step = value(&mut wiring, vec![(1, 1), (2, 2)]);
    let book = wiring.node::<FragileBook>((), (step,));
    let made = wiring.map(MAP, Join::Inner, (book,), |inner, (v,)| {
        inner.node::<Remember>((), (v,))
    });
    wiring.result(made);
    said();
    let failed =
        crate::common::members::drive(wiring, |_| {}, |_, _: In<'_, Dict<Fragile, i64>>| {})
            .unwrap_err();
    HASH_PANIC.set(None);
    let mut stopped = said();
    stopped.sort();
    assert_eq!(stopped, ["stop 7", "stop 8"]);
    assert_eq!(failed.first.phase, Phase::Run);
    assert_eq!(failed.first.panic.as_deref(), Some("edit"));
    let stop = failed.stop.unwrap();
    assert_eq!(stop.phase, Phase::Stop);
    assert_eq!(stop.panic.as_deref(), Some("refresh"));
}

node! {
    /// How many keys the dictionary has.
    FragileCount, 72, {},
    (d: Dict<Fragile, i64>) -> i64,
    |_own, out, _cx| {
        out.write(d.keys().count() as i64);
    }
}

/// CRUN-6, ERR-17.6. A map in a branch looks up its keys as the run ends. That panics for
/// both members, and is reported once. The `stop` that fails after it is reported too.
#[test]
fn a_stop_that_fails_after_a_panicking_lookup_is_reported() {
    use crate::common::branches::IF;

    let mut wiring = Wiring::new();
    let step = value(&mut wiring, vec![(1, 1)]);
    let book = wiring.node::<FragileBook>((), (step,));
    let side = wiring.replay(vec![(0, true)]);
    let count = wiring.if_then(IF, side, |branch| {
        let book = branch.outer(book);
        let made = branch.map(MAP, Join::Inner, (book,), |inner, (v,)| {
            inner.node::<Weak>((), (v, v))
        });
        branch.node::<FragileCount>((), (made,))
    });
    wiring.result(count);
    let mut run = Run::start(&Arc::new(wiring.plan()), START, FOREVER).expect("it starts");
    while let Next::Cycle(now) = run.next(Driver::Simulation) {
        run.cycle(now).expect("no node fails");
    }
    said();
    HASH_PANIC.set(Some("refresh"));
    LEFT.set(("stop", 0));
    let ended = run.finish();
    HASH_PANIC.set(None);
    LEFT.set(("", 0));
    // Both members stopped.
    assert_eq!(said().len(), 2);

    let failed = ended.expect_err("the lookup panics");
    let nodes = |failure: &Failure| -> Vec<_> {
        let steps = failure.path.steps.iter();
        steps.map(|step| step.node.name).collect()
    };
    assert_eq!(failed.first.panic.as_deref(), Some("refresh"));
    assert_eq!((failed.first.node, failed.first.phase), (MAP, Phase::Stop));
    assert_eq!(nodes(&failed.first), ["if"]);
    let stop = failed.stop.expect("a member failed too");
    assert_eq!((stop.code, stop.phase), ("test.weak", Phase::Stop));
    assert_eq!(nodes(&stop), ["if", "map"]);
}
