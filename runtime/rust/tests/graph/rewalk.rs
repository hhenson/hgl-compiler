//! Further completed walks at one time (TIME-2, TIME-3). Each explicit
//! wake plays one more step of a source, regardless of its scheduled time.

use std::sync::Arc;

use hgl_engine::{Cx, Dict, Fault, Join, NodeDesc, Out, Piece, Wiring, stored};

use crate::common::Alone;
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{Both, INNER, MAP, Shown, Silent, desc, dict, maybe, said, say};
use crate::common::refs::{Item, Sample};

node! {
    /// Records every value notification, including a repeated publication.
    Heard, 1, {},
    (d: Dict<i64>) -> (),
    |_own, _out, _cx| {
        say(Dict::whole(d));
    }
    const SINK: bool = true;
}

/// MAP-7, MAP-10. A second publication reaches both the member and the
/// reader of its result. A removal ends it before another key gets the slot.
#[test]
fn repeated_writes_to_one_slot_reach_a_splitter() {
    for update in [false, true] {
        let mut graph = Wiring::new();
        let mut script = vec![(1, vec![Set(1, 10)])];
        if update {
            script.push((2, vec![Set(1, 20)]));
        }
        script.extend([(3, vec![Remove(1)]), (4, vec![Set(2, 30)])]);
        let d = dict(&mut graph, script);
        let result = graph.map(MAP, Join::Inner, (d,), |inner, (x,)| {
            inner.node::<Item>((), (x,))
        });
        graph.node::<Heard>((), (result,));
        let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
        said();
        let mut step = |now, expected| {
            run.wake(d.node());
            run.cycle(now).unwrap();
            assert_eq!(said(), [expected]);
        };
        step(10, "{1: 10}");
        if update {
            step(10, "{1: 20}");
        }
        step(10, "{}");
        step(11, "{2: 30}");
        run.stop().unwrap();
    }
}

/// END-10, TIME-10. Both a selection and the entry saved on the first
/// walk follow the update and loss. Only the selection follows re-entry.
#[test]
fn repeated_writes_to_one_slot_reach_wants() {
    let mut graph = Wiring::new();
    let who = dict(&mut graph, vec![(1, vec![Set(1, 1)])]);
    let d = dict(
        &mut graph,
        vec![
            (1, vec![Set(1, 10)]),
            (2, vec![Set(1, 20)]),
            (3, vec![Remove(1)]),
            (4, vec![Set(1, 30)]),
        ],
    );
    let result = graph.map(MAP, Join::Inner, (who,), |inner, (one,)| {
        let d = inner.outer_dict(d);
        let selected = inner.select(d, one);
        let saved = inner.node::<Sample>((), (one, selected));
        let saved = inner.follow(saved);
        inner.node::<Both>((), (selected, saved))
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(who.node());
    for expected in [11010, 22020, 30000, 43000] {
        run.wake(d.node());
        run.cycle(10).unwrap();
        assert_eq!(
            Dict::<i64>::whole(run.result().unwrap()),
            format!("{{1: {expected}}}")
        );
    }
    run.stop().unwrap();
}

node! {
    /// A zero invalidates the previous result (END-4).
    Positive, 2, {},
    (x: i64) -> i64,
    |_own, out, _cx| {
        match x.value() {
            Some(0) => out.invalidate(),
            Some(&v) => out.write(v),
            None => {}
        }
    }
}

/// MAP-10. The cycle still has one published entry after walk two, but
/// another member now holds it.
#[test]
fn cancelling_tick_counts_still_wake_the_reader() {
    let mut graph = Wiring::new();
    let d = dict(
        &mut graph,
        vec![
            (0, vec![Set(1, 0), Set(2, 0)]),
            (1, vec![Set(1, 10)]),
            (2, vec![Set(1, 0), Set(2, 20)]),
        ],
    );
    let result = graph.map(MAP, Join::Inner, (d,), |inner, (x,)| {
        inner.node::<Positive>((), (x,))
    });
    graph.node::<Heard>((), (result,));
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    said();
    for now in [9, 10, 10] {
        run.wake(d.node());
        run.cycle(now).unwrap();
    }
    assert_eq!(said(), ["{1: 10, 2: -}", "{1: -, 2: 20}"]);
    run.stop().unwrap();
}

node! {
    /// END-4. A loss after a publication must be visible as a loss.
    Loss, 3, {},
    (x: i64) -> i64,
    |_own, out, _cx| {
        assert!(x.modified() || x.lost());
        out.write(x.value().copied().unwrap_or(-1));
    }
}

/// END-4. The same whole port delivers two values and their loss.
#[test]
fn a_whole_input_can_publish_and_invalidate_at_one_time() {
    let mut graph = Wiring::new();
    let who = dict(&mut graph, vec![(1, vec![Set(1, 1)])]);
    let x = maybe(&mut graph, vec![(1, Some(10)), (2, Some(20)), (3, None)]);
    let result = graph.map(MAP, Join::Inner, (who,), |inner, _| {
        let x = inner.outer(x);
        inner.node::<Loss>((), (x,))
    });
    graph.node::<Heard>((), (result,));
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    said();
    run.wake(who.node());
    for _ in 0..3 {
        run.wake(x.node());
        run.cycle(10).unwrap();
    }
    assert_eq!(said(), ["{1: 10}", "{1: 20}", "{1: -1}"]);
    run.stop().unwrap();
}

/// MAP-10. The whole port to a nested splitter delivers both changes of
/// keys even though neither publishes a value.
#[test]
fn a_whole_input_can_deliver_keys_twice() {
    let mut graph = Wiring::new();
    let who = dict(&mut graph, vec![(0, vec![Set(1, 1)])]);
    let d = dict(&mut graph, vec![(1, vec![Set(1, 1)]), (2, vec![Set(2, 1)])]);
    let silent = graph.map(MAP, Join::Inner, (d,), |inner, (x,)| {
        inner.node::<Silent>((), (x,))
    });
    let keys = graph.map(MAP, Join::Inner, (who,), |outer, _| {
        let silent = outer.outer(silent);
        outer.map(INNER, Join::Inner, (silent,), |inner, _| inner.key())
    });
    graph.result(keys);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(who.node());
    run.cycle(9).unwrap();
    for expected in ["{1: {1: 1}}", "{1: {1: 1, 2: 2}}"] {
        run.wake(d.node());
        run.cycle(10).unwrap();
        assert_eq!(Dict::<Dict<i64>>::whole(run.result().unwrap()), expected);
    }
    run.stop().unwrap();
}

/// END-10. An expiry invalidates the value without publishing another name.
#[test]
fn a_saved_entry_expires_without_a_second_designation() {
    use crate::common::refs::CountWakes;

    let mut graph = Wiring::new();
    let who = dict(&mut graph, vec![(1, vec![Set(1, 1)])]);
    let d = dict(
        &mut graph,
        vec![(1, vec![Set(1, 10)]), (2, vec![Remove(1)])],
    );
    let result = graph.map(MAP, Join::Inner, (who,), |inner, (one,)| {
        let d = inner.outer_dict(d);
        let selected = inner.select(d, one);
        let saved = inner.node::<Sample>((), (one, selected));
        let saved = inner.follow(saved);
        inner.node::<CountWakes>((), (saved,))
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(who.node());
    for _ in 0..2 {
        run.wake(d.node());
        run.cycle(10).unwrap();
        assert_eq!(Dict::<i64>::whole(run.result().unwrap()), "{1: 1}");
    }
    run.stop().unwrap();
}

/// TIME-3. A resolver that reads the whole dictionary hears the second
/// write too. Its value reader hears only the first.
#[test]
fn a_write_to_another_key_does_not_repeat_a_selection() {
    let mut graph = Wiring::new();
    let d = dict(
        &mut graph,
        vec![(1, vec![Set(1, 10)]), (2, vec![Set(2, 20)])],
    );
    let one = crate::common::members::value(&mut graph, vec![(1, 1)]);
    let selected = graph.select(d, one);
    let result = graph.node::<Both>((), (selected, selected));
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(one.node());
    for _ in 0..2 {
        run.wake(d.node());
        run.cycle(10).unwrap();
        assert_eq!(i64::whole(run.result().unwrap()), "11010");
    }
    run.stop().unwrap();
}
