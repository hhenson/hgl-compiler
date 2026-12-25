//! How members end: with a failure or a panic in each of their steps (MAP-12),
//! and with the graph around them.

use std::cell::Cell;

use hgl_engine::{
    Cx, Dict, Failure, Failures, Fault, In, Join, NodeDesc, Out, Phase, Piece, Wiring, stored,
};

use crate::common::members::Act::{Remove, Set};
use crate::common::members::{
    Act, Count, Hooked, INNER, MAP, OUTER, Shown, cells, desc, dict, over, rows, said, say, steps,
    value,
};

thread_local! {
    /// How many more times a [`Weak`] gets through the hook that this names.
    static LEFT: Cell<(&str, i64)> = const { Cell::new(("", 0)) };
}

/// Fails, or panics, once the count for `hook` is used up.
fn may_fail(hook: &'static str) -> Result<(), Fault> {
    let (named, left) = LEFT.get();
    if named != hook {
        return Ok(());
    }
    LEFT.set((named, left.saturating_sub(1)));
    match left {
        0 => Err(Fault::new("test.weak", Weak::DESC.at)),
        // Where it is to panic, it does so each time.
        i64::MIN => panic!("a weak {hook}"),
        _ => Ok(()),
    }
}

stored! {
    /// Gives its value. Each hook may fail. It has a dictionary of its own, so a
    /// copy of it is made anew.
    struct Weak { own: Dict<i64> }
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
    let (_, ended) = cells(wiring, Dict::<i64>::change);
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
    let (cells, ended) = cells(over::<Halves>(acts), Dict::<i64>::change);
    assert_eq!(cells, ["1 {1: 12, 2: 6, 3: 4}"]);
    let failed = ended.expect_err("it fails").first;
    assert!([1, 2].contains(&failed.path.steps[0].key), "{failed}");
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
    let (cells, ended) = cells(wiring, Dict::<Dict<i64>>::change);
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
        let (_, ended) = cells(over::<Halves>(acts), Dict::<i64>::change);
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
        let (failed, _) = weak(hook, i64::MIN, acts);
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
        let (_, ended) = cells(wiring, Dict::<i64>::change);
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
    let (cells, ended) = cells(over::<Count>(acts), Dict::<i64>::change);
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
