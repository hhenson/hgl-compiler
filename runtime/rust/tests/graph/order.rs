//! The order of evaluation inside one graph (TIME-2, ERR-17).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use hgl_engine::{Cx, Fault, In, NodeDesc, Out, Phase, Piece, Place, Storage, Wiring, stored};

use crate::common::Alone;
use crate::nodes::{Act, Join, Pass, Play, Quiet, Run, TOLD, fail, log};

/// The one of rank 3 is wired first and lies first in memory.
#[test]
fn the_failure_of_the_lower_rank_is_reported() {
    for storage in [Storage::DepthFirst, Storage::Wired] {
        let mut wiring = Wiring::new();
        let source = wiring.node::<Play>(10, ());
        let first = wiring.node::<Pass>(11, (source,));
        let second = wiring.node::<Pass>(12, (first,));
        let deep = wiring.node::<Pass>(13, (second,));
        let near = wiring.node::<Pass>(21, (source,));
        let made = wiring.node::<Join>(30, (deep, near));
        wiring.result(made);
        wiring.store(storage);
        let mut run = Run::start(wiring.plan());
        run.walk(10, &[source.node()], &[(10, Act::Write(1))]);

        fail(&["run 13", "run 21"]);
        run.0.wake(deep.node());
        run.0.wake(near.node());
        let failed = run.0.cycle(20).expect_err("two nodes fail");
        assert_eq!((failed.code, failed.at.line), (TOLD, 21));
        assert_eq!((failed.node.name, failed.phase), ("Pass", Phase::Run));
        assert_eq!(
            failed.to_string(),
            "nodes.hgl:21: test.told_to_fail, in run of `Pass`"
        );
        // The other was not evaluated.
        assert_eq!(log(), ["run 21 1"]);
        fail(&[]);
    }
}

#[test]
fn the_last_node_of_a_diamond_runs_once() {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Play>(1, ());
    let left = wiring.node::<Pass>(2, (source,));
    let right = wiring.node::<Pass>(3, (left,));
    let made = wiring.node::<Join>(4, (left, right));
    let twice = wiring.node::<Join>(5, (made, made));
    wiring.result(twice);
    let mut run = Run::start(wiring.plan());
    let said = run.walk(10, &[source.node()], &[(1, Act::Write(3))]);
    let expected = [
        "run 2 3 new",
        "run 3 3 new",
        "run 4 3 new 3 new",
        "run 5 6 new 6 new",
    ];
    assert_eq!(said, expected);
    assert_eq!(run.result(), Some((12, 10)));
}

/// TIME-2. Walk on at the same time from a higher rank, as a mesh will do (#3022).
#[test]
fn a_graph_is_walked_twice_at_one_time() {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Play>(1, ());
    let near = wiring.node::<Pass>(2, (source,));
    wiring.node::<Quiet>((), (near,));
    let other = wiring.node::<Play>(3, ());
    let deep = (4..7).fold(other, |last, id| wiring.node::<Pass>(id, (last,)));
    let after = wiring.node::<Pass>(7, (deep,));
    let made = wiring.node::<Join>(8, (after, other));
    wiring.result(made);
    let mut run = Run::start(wiring.plan());
    run.walk(10, &[other.node()], &[(3, Act::Write(5))]);

    // The first walk ends at the rank-2 sink.
    let said = run.walk(20, &[source.node()], &[(1, Act::Write(1))]);
    assert_eq!(said, ["run 2 1 new"]);
    assert_eq!(run.result(), Some((10, 10)));

    // The second walk starts at rank 4 and reaches only its reader.
    let said = run.walk(20, &[after.node()], &[]);
    assert_eq!(said, ["run 7 5", "run 8 5 new 5"]);
    assert_eq!(run.result(), Some((10, 20)));
}

stored! {
    struct HoldsConsts {}
}

impl Piece for HoldsConsts {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "HoldsConsts",
        at: Place {
            file: file!(),
            line: line!(),
        },
    };
    type Consts = Box<dyn Send + Sync>;
    type In = (i64, i64);
    type Out = ();

    fn init(_: &Self::Consts) -> Result<Self, Fault> {
        Ok(Self {})
    }

    fn run(
        &mut self,
        _: &Self::Consts,
        _: (In<'_, i64>, In<'_, i64>),
        _: &mut Out<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        Ok(())
    }
}

#[test]
fn a_foreign_second_wire_leaves_the_graph_usable() {
    let mut wiring = Wiring::new();
    let unused = wiring.node::<Play>(1, ());
    wiring.node::<Quiet>((), (unused,));
    let source = wiring.node::<Play>(2, ());
    let previous = wiring.node::<Pass>(3, (source,));
    let foreign = Wiring::new().node::<Play>(4, ());
    let consts = Arc::new(());
    let held = Arc::downgrade(&consts);
    let failed = catch_unwind(AssertUnwindSafe(|| {
        wiring.node::<HoldsConsts>(Box::new(consts), (unused, foreign));
    }));
    assert!(failed.is_err());
    assert!(held.upgrade().is_none());

    let made = wiring.node::<Join>(6, (previous, previous));
    wiring.result(made);
    let mut run = Run::start(wiring.plan());
    let said = run.walk(10, &[source.node()], &[(2, Act::Write(3))]);
    assert_eq!(said, ["run 3 3 new", "run 6 3 new 3 new"]);
    let said = run.walk(20, &[unused.node()], &[(1, Act::Write(7))]);
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(run.result(), Some((6, 10)));
}

#[test]
#[should_panic(expected = "a cycle lies before the last one")]
fn time_does_not_go_back() {
    let mut wiring = Wiring::new();
    wiring.node::<Play>(1, ());
    let mut run = Alone::start(&Arc::new(wiring.plan()), 5).expect("it starts");
    let _ = run.cycle(4);
}

/// TIME-2, ERR-17. Two reference producers put the failing reader at
/// rank 3. The three ordinary passes put its competitor at rank 4.
#[test]
fn following_a_reference_adds_no_rank() {
    use crate::common::members::drive;
    use crate::common::refs::{Relay, row};

    let mut wiring = Wiring::new();
    let source = row(&mut wiring, "1");
    let mut followed = source;
    for _ in 0..2 {
        let relay = wiring.node::<Relay>((), (followed,));
        followed = wiring.follow(relay);
    }
    let near = wiring.node::<Pass>(3, (followed,));
    let deep = (10..=13).fold(source, |last, id| wiring.node::<Pass>(id, (last,)));
    let result = wiring.node::<Join>(20, (near, deep));
    wiring.result(result);
    fail(&["run 3", "run 13"]);
    let failed = drive(wiring, |_| {}, |_, _: hgl_engine::In<'_, i64>| {}).unwrap_err();
    fail(&[]);
    assert_eq!((failed.first.code, failed.first.at.line), (TOLD, 3));
}

/// TIME-2 item 3, ERR-17. Even an unread whole argument at rank 3
/// puts the host after the competing failure at rank 2.
#[test]
fn an_unread_argument_counts_for_the_map_rank() {
    use crate::common::members::{Act::Set, MAP, drive};
    use crate::common::refs::{keyed, row};
    use hgl_engine::Dict;

    let mut wiring = Wiring::new();
    let d = keyed(&mut wiring, &[&[Set(7, 42)]]);
    let source = row(&mut wiring, "1");
    let one = wiring.node::<Pass>(1, (source,));
    let late = wiring.node::<Pass>(2, (one,));
    let late = wiring.node::<Pass>(3, (late,));
    wiring.node::<Quiet>((), (late,));
    let result = wiring.map(MAP, hgl_engine::Join::Inner, (d,), |inner, (v,)| {
        let _unused = inner.outer(late);
        inner.node::<Pass>(4, (v,))
    });
    wiring.result(result);
    let before = wiring.node::<Pass>(5, (one,));
    wiring.node::<Quiet>((), (before,));
    fail(&["run 4", "run 5"]);
    let failed = drive(wiring, |_| {}, |_, _: In<'_, Dict<i64, i64>>| {}).unwrap_err();
    fail(&[]);
    assert_eq!((failed.first.code, failed.first.at.line), (TOLD, 5));
}

/// FN-3 item 5, TIME-2 item 3, ERR-7. Even when the child ignores
/// its second argument, that producer can fail outside the host.
#[test]
fn unused_host_arguments_still_fail() {
    use crate::common::members::{Act::Set, MAP, drive};
    use crate::common::refs::{keyed, row};
    use hgl_engine::Dict;

    for capture in [false, true] {
        let mut w = Wiring::new();
        let x = row(&mut w, "0");
        let unused = w.node::<Pass>(7, (x,));
        fail(&["run 7"]);
        let failed = if capture {
            let c = w.capture_with_restart(MAP, false, |child| {
                let first = child.outer(x);
                child.outer(unused);
                first
            });
            w.result(c.value);
            drive::<i64>(w, |_| {}, |_, _| panic!("unexpected output"))
        } else {
            let d = keyed(&mut w, &[&[Set(1, 7)]]);
            let first = w.map(MAP, hgl_engine::Join::Inner, (d,), |child, (v,)| {
                child.outer(unused);
                child.node::<Pass>(8, (v,))
            });
            w.result(first);
            drive::<Dict<i64, i64>>(w, |_| {}, |_, _| panic!("unexpected output"))
        }
        .unwrap_err();
        fail(&[]);
        assert_eq!((failed.first.code, failed.first.at.line), (TOLD, 7));
    }
}
