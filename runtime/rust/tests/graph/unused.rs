//! A node whose output reaches no sink and not the result is left out (FN-3,
//! as hgl_spec#643 changes it).

use std::sync::Arc;

use hgl_engine::{
    Cx, Failure, Fault, In, NodeDesc, NodeId, Out, Piece, Place, Plan, Wiring, stored,
};

use crate::common::Alone;
use crate::nodes::{Act, NullSink, Pass, Play, Run, log, play};

/// The operation that fails for a price of 0.
const DIVISION: Place = Place {
    file: "invoice.hgl",
    line: 3,
};

stored! {
    /// `10 // x`. It counts its evaluations.
    struct Charge { charged: i64 }
}
impl Piece for Charge {
    const DESC: &'static NodeDesc = &NodeDesc {
        name: "charge",
        at: Place {
            file: "invoice.hgl",
            line: 1,
        },
    };
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init((): &()) -> Result<Self, Fault> {
        Ok(Charge { charged: 0 })
    }

    fn run(
        &mut self,
        (): &(),
        (x,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let Some(x) = x.value() else { return Ok(()) };
        self.charged += 1;
        let zero = Fault::new("test.division_by_zero", DIVISION);
        out.write(10_i64.checked_div(*x).ok_or(zero)?);
        Ok(())
    }
}

/// `let amount = charge(x)`, never read, and `return x`. With `keep`, also
/// `null_sink(amount)`.
fn invoice(keep: bool) -> (Plan, NodeId) {
    let mut wiring = Wiring::new();
    let x = wiring.node::<Play>(1, ());
    let amount = wiring.node::<Charge>((), (x,));
    if keep {
        wiring.node::<NullSink>(2, (amount,));
    }
    wiring.result(x);
    (wiring.plan(), x.node())
}

/// Gives it the prices 5, 0 and 2, and stops it.
fn prices(plan: Plan, x: NodeId) -> (Vec<i64>, Option<Failure>) {
    let mut run = Run(Alone::start(&Arc::new(plan), 5).expect("it starts"));
    let mut seen = Vec::new();
    let mut failed = None;
    for (now, price) in [(10, 5), (20, 0), (30, 2)] {
        play(&[(1, Act::Write(price))]);
        run.0.wake(x);
        failed = run.0.cycle(now).err();
        if failed.is_some() {
            break;
        }
        seen.extend(run.result().map(|(value, _)| value));
    }
    run.0.stop().expect("it stops");
    (seen, failed)
}

/// What each frame of up to 64 nodes begins with: the time of its start, and
/// one word for what is due. Without a node there is no such word.
const HEAD: u64 = 16;

#[test]
fn an_unused_node_is_left_out() {
    let (plan, x) = invoice(false);
    // The source alone: a stamp and an `i64`.
    assert_eq!((plan.nodes(), plan.frame_bytes()), (1, HEAD + 16));
    assert_eq!(prices(plan, x), (vec![5, 0, 2], None));
}

#[test]
fn a_sink_keeps_what_it_reads() {
    let (plan, x) = invoice(true);
    // The source, `charge` with its count, and the stamp of the sink. Its
    // input is passive, and keeps `charge` all the same.
    assert_eq!((plan.nodes(), plan.frame_bytes()), (3, HEAD + 16 + 24 + 8));
    let (seen, failed) = prices(plan, x);
    assert_eq!(seen, [5]);
    let failed = failed.expect("it fails on 0");
    assert_eq!((failed.at, failed.node.name), (DIVISION, "charge"));
    // Nothing woke the sink. It has its hooks.
    let mut said = log();
    said.retain(|line| line.split(' ').nth(1) == Some("2"));
    assert_eq!(said, ["init 2", "start 2 at 5", "stop 2 at 20, out never"]);
}

/// No `init` and no hook, for a whole branch and its source.
#[test]
fn an_unused_branch_has_no_life() {
    let mut wiring = Wiring::new();
    let used = wiring.node::<Play>(1, ());
    let unused = wiring.node::<Play>(2, ());
    let last = wiring.node::<Pass>(3, (unused,));
    wiring.node::<Pass>(4, (last,));
    wiring.result(used);
    let mut run = Run(Alone::start(&Arc::new(wiring.plan()), 5).expect("it starts"));
    // To wake one that was left out does nothing.
    run.0.wake(unused.node());
    run.0.wake(last.node());
    run.0.cycle(10).expect("no node fails");
    run.0.stop().expect("it stops");
    assert_eq!(log(), ["init 1", "start 1 at 5", "stop 1 at 10, out never"]);
}

#[test]
fn a_graph_of_no_use_is_empty() {
    let mut wiring = Wiring::new();
    let source = wiring.node::<Play>(1, ());
    let plan = wiring.plan();
    assert_eq!((plan.nodes(), plan.frame_bytes()), (0, 8));
    let mut run = Alone::start(&Arc::new(plan), 5).expect("it starts");
    run.wake(source.node());
    run.cycle(10).expect("no node fails");
    assert!(run.result::<i64>().is_none());
    run.stop().expect("it stops");
    assert_eq!(log(), [""; 0]);
}
