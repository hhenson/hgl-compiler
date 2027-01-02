//! Further completed walks at one time (TIME-2, TIME-3). Each explicit
//! wake plays one more step of a source, regardless of its scheduled time.

use std::sync::Arc;

use hgl_engine::composite::{self, InPlace, Leaf, Moved, Row};
use hgl_engine::{
    Activity, Cx, Dict, Fault, Join, Keyed, Named, NodeDesc, NodeId, Out, Parts, Piece, Time, Wire,
    Wiring, stored,
};

use crate::common::Alone;
use crate::common::branch_parts::tell;
use crate::common::branches::IF;
use crate::common::composites::{PartialQuote, Quote};
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{Both, INNER, MAP, Shown, Silent, desc, dict, maybe, said, say};
use crate::common::refs::{Item, Sample};

node! {
    /// Records every value notification, including a repeated publication.
    Heard, 1, {},
    (d: Dict<i64, i64>) -> (),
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
            Dict::<i64, i64>::whole(run.result().unwrap()),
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
        outer.map(INNER, Join::Inner, (silent,), |inner, _| inner.key::<i64>())
    });
    graph.result(keys);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(who.node());
    run.cycle(9).unwrap();
    for expected in ["{1: {1: 1}}", "{1: {1: 1, 2: 2}}"] {
        run.wake(d.node());
        run.cycle(10).unwrap();
        assert_eq!(
            Dict::<i64, Dict<i64, i64>>::whole(run.result().unwrap()),
            expected
        );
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
        assert_eq!(Dict::<i64, i64>::whole(run.result().unwrap()), "{1: 1}");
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

/// TIME-3, TIME-9, END-4. Neither a publication nor a loss on an earlier
/// walk makes a passive tick or an explicit wake run the body.
#[test]
fn only_this_walk_can_wake_a_switched_reader() {
    use crate::common::activity::Losses;
    use crate::common::members::value;

    let mut graph = Wiring::new();
    let on = maybe(&mut graph, vec![(1, Some(0)), (2, None), (3, Some(0))]);
    let x = value(&mut graph, vec![(1, 1), (2, 2)]);
    let result = graph.node::<Losses>((), (on, x));
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    for (node, expected) in [
        (on.node(), 10),
        (x.node(), 10),
        (on.node(), 21),
        (result.node(), 21),
        (x.node(), 21),
        (on.node(), 31),
    ] {
        run.wake(node);
        run.cycle(10).unwrap();
        assert_eq!(run.result::<i64>().unwrap().value(), Some(&expected));
    }
    run.stop().unwrap();
}

/// END-5, TIME-7, MAP-10. A new member takes a new slot. Only the net
/// loss of the key's value belongs in removed(), even after two renewals.
#[test]
fn a_renewed_key_has_one_cycle_delta() {
    let mut graph = Wiring::new();
    let d = dict(
        &mut graph,
        vec![
            (1, vec![Set(1, 10)]),
            (2, vec![Remove(1)]),
            (3, vec![Set(1, 20)]),
            (4, vec![Remove(1)]),
            (5, vec![Set(1, 0)]),
            (6, vec![Set(1, 30)]),
        ],
    );
    let result = graph.map(MAP, Join::Inner, (d,), |inner, (x,)| {
        inner.node::<Positive>((), (x,))
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    for (now, whole, change) in [
        (9, "{1: 10}", "{1: 10}"),
        (10, "{}", "{} -1"),
        (10, "{1: 20}", "{1: 20}"),
        (10, "{}", "{} -1"),
        (10, "{1: -}", "{} -1"),
        (10, "{1: 30}", "{1: 30}"),
    ] {
        run.wake(d.node());
        run.cycle(now).unwrap();
        let view = run.result::<Dict<i64, i64>>().unwrap();
        assert_eq!(Dict::whole(view), whole);
        assert_eq!(Dict::change(view), change);
    }
    run.stop().unwrap();
}

/// TIME-3, TIME-11. A passive tick on a later walk leaves the wake to the
/// alarm. Activating that input in the alarm handler cannot replay the tick.
#[test]
fn a_later_alarm_can_activate_a_passive_input() {
    use crate::common::activity::ByAlarm;
    use crate::common::members::value;

    let mut graph = Wiring::new();
    let x = value(&mut graph, vec![(0, 1), (1, 2), (2, 3)]);
    let result = graph.node::<ByAlarm>((), (x,));
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(x.node());
    run.cycle(9).unwrap();
    run.cycle(10).unwrap();
    for (node, expected) in [(x.node(), 102), (result.node(), 102), (x.node(), 3)] {
        run.wake(node);
        run.cycle(10).unwrap();
        assert_eq!(run.result::<i64>().unwrap().value(), Some(&expected));
    }
    run.stop().unwrap();
}

/// CTRL-2, TIME-3. A fresh member samples the held split on entry. On
/// subsequent walks the split and the outer port have separate reports.
#[test]
fn a_member_entering_on_a_later_walk_hears_its_inputs_once() {
    use crate::common::activity::Losses;
    use crate::common::members::value;

    let mut graph = Wiring::new();
    let d = dict(&mut graph, vec![(1, vec![Set(1, 0)]), (2, vec![Set(1, 1)])]);
    let x = value(&mut graph, vec![(1, 1), (2, 2), (3, 3)]);
    let result = graph.map(MAP, Join::Inner, (d,), |inner, (on,)| {
        let x = inner.outer(x);
        inner.node::<Losses>((), (on, x))
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(x.node());
    run.cycle(10).unwrap();
    for (node, expected) in [
        (d.node(), 11),
        (x.node(), 11),
        (d.node(), 21),
        (x.node(), 31),
    ] {
        run.wake(node);
        run.cycle(10).unwrap();
        let view = run.result::<Dict<i64, i64>>().unwrap();
        assert_eq!(view.get(1).unwrap().value(), Some(&expected));
    }
    run.stop().unwrap();
}

node! {
    /// Count active wakes of a list, a dictionary and two ref parameters.
    InputsHeard, 4, { activity: Activity = Activity::new(), count: i64 = 0 },
    (_parts: Parts<i64, 2>, _dict: Keyed<i64, i64>, _direct: Named<i64>, _name: Named<i64>, _passive: i64) -> i64,
    |own, out, _cx| {
        assert!(own.activity.input_woke());
        own.count += 1;
        out.write(own.count);
    }
    const PASSIVE: u64 = 1 << 4;
    const SWITCHED: u64 = Self::PASSIVE;
    fn activity(&mut self) -> Option<&mut Activity> {
        Some(&mut self.activity)
    }
}

/// TIME-3, TIME-10. Direct names tick once. A forwarded name hears a new
/// designation when an entry appears, and ignores value-only changes.
#[test]
fn a_later_walk_checks_each_kind_of_input() {
    use crate::common::members::value;

    let mut graph = Wiring::new();
    let a = value(&mut graph, vec![(1, 1)]);
    let b = value(&mut graph, vec![(1, 2)]);
    let rows = dict(&mut graph, vec![(1, vec![Set(1, 7)]), (2, vec![Set(2, 0)])]);
    let d = graph.map(MAP, Join::Inner, (rows,), |inner, (x,)| {
        inner.node::<Positive>((), (x,))
    });
    let source = dict(
        &mut graph,
        vec![(1, vec![Set(1, 10)]), (2, vec![Set(1, 20)])],
    );
    let key = value(&mut graph, vec![(1, 1)]);
    let selected = graph.select(source, key);
    let passive = value(&mut graph, (1..=7).map(|i| (i, i)).collect());
    let result = graph.node::<InputsHeard>((), ([a, b], d, a, selected, passive));
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 10).unwrap();
    run.cycle(10).unwrap();
    assert_eq!(run.result::<i64>().unwrap().value(), Some(&1));
    for (node, expected) in [
        (a.node(), 2),
        (b.node(), 3),
        (rows.node(), 4),
        // MAP-10. The second member has no value. Only keys changed.
        (rows.node(), 4),
        // The selection already designated nothing at start.
        (key.node(), 4),
        (source.node(), 5),
        (source.node(), 5),
    ] {
        run.wake(node);
        run.cycle(10).unwrap();
        assert_eq!(run.result::<i64>().unwrap().value(), Some(&expected));
        run.wake(passive.node());
        run.cycle(10).unwrap();
        assert_eq!(run.result::<i64>().unwrap().value(), Some(&expected));
    }
    run.stop().unwrap();
}

node! {
    /// TIME-7. Publish whole and partial price updates on successive walks.
    Prices, 8, {step: i64 = 0}, () -> Dict<i64, InPlace<Row<Leaf<i64>, 2>>>,
    |own, out, _cx| {
        use Moved::{Given, Kept};
        // TIME-3, CTRL-13. A whole write republishes the ask even
        // when a later edit on this walk withdraws only the bid.
        if own.step == 5 {
            out.put(1, InPlace::of(Row([4, 5])), Self::DESC.at)?;
        }
        let (key, change) = match own.step {
            1 => (2, [Kept, Given(3)]),
            2 => (1, [Given(4), Kept]),
            3 | 5 => (1, [Moved::Lost, Kept]),
            _ => (1, [Kept, Given(2)]),
        };
        own.step += 1;
        out.change_entry(key, Row(change), Self::DESC.at)?;
    }
}

node! {
    /// Record every publication of the chosen price.
    PriceSink, 9, {}, (price: i64) -> (),
    |_own, _out, _cx| { say(i64::whole(price)); }
    const SINK: bool = true;
}

/// TIME-1, TIME-3, TIME-10. Only the chosen field wakes the sink.
/// Equal writes publish again, and a move samples the new target.
#[test]
fn selected_price_hears_only_its_own_writes() {
    let mut graph = Wiring::new();
    let d = graph.node::<Prices>((), ());
    let key = crate::common::members::value(&mut graph, vec![(1, 1), (2, 1), (3, 2)]);
    let ask = graph.select_parts(d, key)[1];
    graph.node::<PriceSink>((), (ask,));
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    said();
    run.wake(key.node());
    for expected in [vec!["2"], vec![], vec![], vec![], vec!["2"], vec!["5"]] {
        run.wake(d.node());
        run.cycle(10).unwrap();
        assert_eq!(said(), expected);
    }
    run.wake(key.node());
    run.cycle(10).unwrap();
    assert!(said().is_empty());
    run.wake(key.node());
    run.cycle(10).unwrap();
    assert_eq!(said(), ["3"]);
    run.stop().unwrap();
}

/// TIME-3, TIME-10. A bid-only member edit leaves the selected ask quiet.
/// Publishing the same ask again still wakes its reader.
#[test]
fn selected_member_price_hears_only_its_own_writes() {
    let steps = [(10, 2, Some("3")), (10, 3, None), (10, 2, Some("3"))];
    for through_switch in [false, true] {
        for by in [By::Map, By::Gathered] {
            check_member_price(through_switch, by, steps);
        }
    }
}

/// CTRL-13, TIME-3. Both walks at 11 change only the bid. Gathering the
/// quote must not make the continuing arm publish the ask held since 10.
#[test]
fn a_switch_skips_an_older_ask_in_a_gathered_quote() {
    check_member_price(
        true,
        By::Gathered,
        [(10, 2, Some("3")), (11, 3, None), (11, 5, None)],
    );
}

fn check_member_price<const N: usize>(
    through_switch: bool,
    by: By,
    steps: [(Time, i64, Option<&str>); N],
) {
    use crate::common::branches::SWITCH;

    let mut graph = Wiring::new();
    let (source, quotes) = quotes(&mut graph, by, &steps.map(|(_, x, _)| x));
    let key = crate::common::members::value(&mut graph, vec![(1, 1)]);
    let quotes = if through_switch {
        graph.switch(SWITCH, key, |cases| {
            cases.case(1, |arm| arm.outer(quotes));
        })
    } else {
        quotes
    };
    let ask = graph.select_parts(quotes, key).rest.first;
    graph.node::<PriceSink>((), (ask,));
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    said();
    run.wake(key.node());
    for (now, _, expected) in steps {
        run.wake(source);
        run.cycle(now).unwrap();
        assert_eq!(
            said(),
            expected.as_slice(),
            "{by:?}, switch {through_switch}, time {now}"
        );
    }
    run.stop().unwrap();
}

node! {
    /// The same edits as [`PartialQuote`], in a dictionary of its own.
    Quotes, 5, {},
    (x: i64) -> Dict<i64, InPlace<Quote>>,
    |_own, out, _cx| {
        let x = *x.value().expect("it woke for a value");
        let ask = match x {
            ..0 => Moved::Lost,
            _ if x % 2 == 0 => Moved::Given(x + 1),
            _ => Moved::Kept,
        };
        let rest = composite::Both { first: ask, rest: () };
        let change = composite::Both { first: Moved::Given(x), rest };
        out.change_entry(1, change, Self::DESC.at)?;
    }
}

node! {
    /// Tells of each publication and each loss.
    Price, 6, {}, (x: i64) -> i64,
    |_own, out, _cx| {
        say(i64::whole(x));
        out.write(x.value().copied().unwrap_or(-1));
    }
}

node! {
    /// True from the first tick on. It ticks once.
    Begun, 7, {}, (d: Dict<i64, i64>) -> bool,
    |_own, out, _cx| {
        if d.valid() && !out.valid() {
            out.write(true);
        }
    }
}

/// Who gives the quotes.
#[derive(Clone, Copy, Debug)]
enum By {
    /// A node, in a dictionary of its own.
    Node,
    /// The members of a `map`.
    Map,
    /// Such members, each of which puts its result together from the parts of a node's.
    Gathered,
    /// An `if` that copies what such a `map` in it gives.
    Copy,
}

/// The quote of key 1, edited for each of `xs` as [`PartialQuote`] does, and the source to
/// wake for the next of them.
fn quotes(graph: &mut Wiring, by: By, xs: &[i64]) -> (NodeId, Wire<Dict<i64, InPlace<Quote>>>) {
    let script = (1..).zip(xs.iter().copied());
    if let By::Node = by {
        let x = crate::common::members::value(graph, script.collect());
        return (x.node(), graph.node::<Quotes>((), (x,)));
    }
    let script = script.map(|(at, x)| (at, vec![Set(1, x)]));
    let d = dict(graph, script.collect());
    let mapped = |graph: &mut Wiring, d: Wire<Dict<i64, i64>>| {
        graph.map(MAP, Join::Inner, (d,), |inner, (x,)| {
            let quote = inner.node::<PartialQuote>((), (x,));
            if let By::Gathered = by {
                let parts = inner.parts(quote);
                return inner.owned_parts::<Quote>(parts);
            }
            quote
        })
    };
    let quotes = if let By::Copy = by {
        let on = graph.node::<Begun>((), (d,));
        graph.if_then(IF, on, |branch| {
            let d = branch.outer(d);
            mapped(branch, d)
        })
    } else {
        mapped(graph, d)
    };
    (d.node(), quotes)
}

/// The time, what is given, and what the readers of the bid and of the ask are told.
type Quoted = (Time, i64, Option<&'static str>, Option<&'static str>);

/// The sources that are woken beside that of the quotes, each with its step, and one that is
/// woken alone after every step: no reader hears of that walk.
type Woken<const W: usize> = ([(usize, NodeId); W], Option<NodeId>);

/// Plays the steps, each a walk, for each way to give the quotes and a reader of each part.
/// `wire` puts the reader of the ask, or of the bid, into the graph.
fn check_quotes<const N: usize, const W: usize>(
    steps: [Quoted; N],
    wire: impl Fn(&mut Wiring, Wire<Dict<i64, InPlace<Quote>>>, bool) -> Woken<W>,
) {
    let ways = [By::Node, By::Map, By::Gathered, By::Copy];
    for (by, ask) in ways.into_iter().flat_map(|by| [(by, false), (by, true)]) {
        let mut graph = Wiring::new();
        let (source, quotes) = quotes(&mut graph, by, &steps.map(|(_, x, ..)| x));
        let (wakes, alone) = wire(&mut graph, quotes, ask);
        let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
        said();
        for (nth, (now, _, bid, asked)) in steps.into_iter().enumerate() {
            run.wake(source);
            for (_, node) in wakes.iter().filter(|(step, _)| *step == nth) {
                run.wake(*node);
            }
            run.cycle(now).unwrap();
            let told = if ask { asked } else { bid };
            let told: Vec<_> = told.into_iter().collect();
            assert_eq!(said(), told, "{by:?}, ask {ask}, step {nth}");
            if let Some(source) = alone {
                run.wake(source);
                run.cycle(now).unwrap();
                assert!(
                    said().is_empty(),
                    "{by:?}, ask {ask}, alone after step {nth}"
                );
            }
        }
        run.stop().unwrap();
    }
}

/// The same for a reader in a member that starts at the step `enters`.
fn check_part_readers<const N: usize>(enters: usize, steps: [Quoted; N]) {
    check_quotes(steps, |graph, quotes, ask| {
        // Its own time is after all of the steps: only the wake at a step plays it.
        let who = dict(graph, vec![(100, vec![Set(1, 1)])]);
        let result = graph.map(MAP, Join::Inner, (who, quotes), |inner, (_, entry)| {
            let parts = inner.entry_parts(entry);
            let part = if ask { parts.rest.first } else { parts.first };
            inner.node::<Price>((), (part,))
        });
        graph.result(result);
        ([(enters, who.node())], None)
    });
}

/// Every kind of edit, in two cycles.
const EDITS: [Quoted; 11] = [
    (10, 2, Some("2"), Some("3")),
    (10, 3, Some("3"), None),
    (10, 2, Some("2"), Some("3")),
    (10, 2, Some("2"), Some("3")),
    (10, -1, Some("-1"), Some("-")),
    (10, 5, Some("5"), None),
    (10, 4, Some("4"), Some("5")),
    (11, 7, Some("7"), None),
    (11, 9, Some("9"), None),
    (11, 6, Some("6"), Some("7")),
    (11, 9, Some("9"), None),
];

/// TIME-3, TIME-7, TIME-10, CTRL-13. A member that follows one part of its entry hears of it
/// on the walks that edit it, and not where another walk at the time edits its sibling. An
/// equal write, a loss and the first value after it count.
#[test]
fn a_part_of_an_entry_is_told_once_for_each_edit() {
    check_part_readers(0, EDITS);
}

/// TIME-3, TIME-7, TIME-10. So does a reader of `d[key]`, whoever gives the dictionary. The
/// same key again is no tick of the part.
#[test]
fn a_part_read_by_key_is_told_once_for_each_edit() {
    check_quotes(EDITS, |graph, quotes, ask| {
        // Its own times are after all of the steps: only the wakes at a step and after it
        // play them.
        let keys = (100..).zip([1; EDITS.len() + 1]).collect();
        let key = crate::common::members::value(graph, keys);
        let parts = graph.select_parts(quotes, key);
        let part = if ask { parts.rest.first } else { parts.first };
        let price = graph.node::<Price>((), (part,));
        graph.result(price);
        ([(0, key.node())], Some(key.node()))
    });
}

/// Plays the steps, each a walk at one time: the sources that it wakes, and what the
/// readers then tell.
fn check_walks<const N: usize>(graph: Wiring, steps: [(&[NodeId], &[&str]); N]) {
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    said();
    for (nth, (sources, told)) in steps.into_iter().enumerate() {
        for source in sources {
            run.wake(*source);
        }
        run.cycle(10).unwrap();
        let mut heard = said();
        heard.sort();
        assert_eq!(heard, told, "step {nth}");
    }
    run.stop().unwrap();
}

/// TIME-3, TIME-10. An edit of another entry on a later walk is no tick of the parts of the
/// selected one. Another key gives what its entry holds, also from an earlier walk.
/// CTRL-13. An edit of one part leaves the other quiet, though that was written at the same
/// time. Where the key moves on the walk of such an edit, both parts give what they hold.
#[test]
fn a_part_read_by_key_does_not_hear_of_another_entry() {
    let mut graph = Wiring::new();
    // Their own times are after all of the steps: only the wakes below play them.
    let edits = [Set(1, 2), Set(2, 4), Set(1, 7), Set(2, 9), Set(1, 11)];
    let edits = (100..).zip(edits.map(|edit| vec![edit])).collect();
    let d = dict(&mut graph, edits);
    let quotes = graph.map(MAP, Join::Inner, (d,), |inner, (x,)| {
        inner.node::<PartialQuote>((), (x,))
    });
    let key = crate::common::members::value(&mut graph, vec![(100, 1), (101, 2), (102, 1)]);
    let parts = graph.select_parts(quotes, key);
    tell(&mut graph, 0, parts.first);
    tell(&mut graph, 1, parts.rest.first);
    let steps: [(&[_], &[_]); 6] = [
        (&[d.node(), key.node()], &["0 2", "1 3"]),
        (&[d.node()], &[]),
        (&[d.node()], &["0 7"]),
        (&[key.node()], &["0 4", "1 5"]),
        (&[d.node()], &["0 9"]),
        (&[d.node(), key.node()], &["0 11", "1 3"]),
    ];
    check_walks(graph, steps);
}

/// ERR-7, TIME-3. A part of a captured value is told on the walks that publish or lose it,
/// and not where another walk at the time publishes its sibling.
#[test]
fn a_part_of_a_captured_value_is_told_once_for_each_edit() {
    let mut graph = Wiring::new();
    // Their own times are after all of the steps: only the wakes below play them.
    let x = maybe(&mut graph, vec![(100, Some(1)), (101, Some(2))]);
    let y = maybe(
        &mut graph,
        vec![(100, Some(7)), (101, Some(7)), (102, None)],
    );
    let c = graph.capture(MAP, |part| [part.outer(x), part.outer(y)]);
    for (number, part) in (0..).zip(c.value) {
        tell(&mut graph, number, part);
    }
    let steps: [(&[_], &[_]); 4] = [
        (&[x.node(), y.node()], &["0 1", "1 7"]),
        (&[y.node()], &["1 7"]),
        (&[x.node()], &["0 2"]),
        (&[y.node()], &["1 lost"]),
    ];
    check_walks(graph, steps);
}

/// ERR-7, TYPE-5, MAP-10. A member gives on one part of what it captures, and its entry ticks
/// as that part does.
#[test]
fn a_member_gives_on_a_part_of_a_captured_value() {
    let mut graph = Wiring::new();
    // Their own times are after all of the steps: only the wakes below play them.
    let y = maybe(&mut graph, vec![(100, Some(7)), (101, Some(8))]);
    let xs = dict(
        &mut graph,
        vec![(100, vec![Set(1, 1)]), (101, vec![Set(1, 2)])],
    );
    let given = graph.map(MAP, Join::Inner, (xs,), |inner, (x,)| {
        let y = inner.outer(y);
        let c = inner.capture(MAP, |part| [part.outer(x), part.outer(y)]);
        c.value[1]
    });
    graph.node::<Heard>((), (given,));
    let steps: [(&[_], &[_]); 3] = [
        (&[xs.node(), y.node()], &["{1: 7}"]),
        (&[xs.node()], &[]),
        (&[y.node()], &["{1: 8}"]),
    ];
    check_walks(graph, steps);
}

node! {
    /// Fails at its first value.
    Fails, 8, {}, (x: i64) -> (),
    |_own, _out, _cx| {
        if x.valid() {
            return Err(Fault::new("test.fails", Self::DESC.at));
        }
    }
    const SINK: bool = true;
}

/// ERR-8.5, TIME-3. The value of a captured part is told once for each edit too, while its
/// selection lives and after it has ended, on whichever walk it fails.
#[test]
fn a_captured_part_is_told_once_for_each_edit() {
    let fails: &[usize] = if cfg!(miri) { &[1, 5] } else { &[1, 2, 5, 8] };
    for &fails_at in fails {
        for late in [false, true] {
            for chosen in [false, true] {
                check_captured(fails_at, late, chosen);
            }
        }
    }
}

/// The part fails at the step `fails_at`, before its selection runs or, if `late`, after.
/// With `chosen`, the dictionary comes through a branch inside the part (#5501).
fn check_captured(fails_at: usize, late: bool, chosen: bool) {
    check_quotes(EDITS, |graph, quotes, ask| {
        // Their own times are after all of the steps: only the wakes at a step play them.
        let key = maybe(graph, vec![(100, Some(1))]);
        let fails = maybe(graph, vec![(100, Some(1))]);
        let c = graph.capture_with_restart(MAP, false, |part| {
            let (quotes, key) = (part.outer(quotes), part.outer(key));
            // TIME-2. The selection is a rank after the node that fails, or before it.
            let mut failing = part.outer(fails);
            let ranks = if late { 3 } else { 0 };
            for _ in 0..ranks {
                failing = part.node::<Positive>((), (failing,));
            }
            part.node::<Fails>((), (failing,));
            let key = part.node::<Positive>((), (key,));
            let quotes = if chosen {
                part.switch(MAP, key, |cases| {
                    cases.case(1, |b| b.outer(quotes));
                })
            } else {
                quotes
            };
            let parts = part.select_parts(quotes, key);
            if ask { parts.rest.first } else { parts.first }
        });
        let price = graph.node::<Price>((), (c.value,));
        graph.result(price);
        ([(0, key.node()), (fails_at, fails.node())], None)
    });
}

/// CTRL-2, TIME-3. A member that starts on a later walk takes the part that an earlier cycle
/// gave, once, though that walk edits only its sibling.
#[test]
fn a_member_entering_on_a_later_walk_samples_a_held_part_once() {
    let steps = [
        (10, 2, None, None),
        (11, 5, None, None),
        (11, 7, Some("7"), Some("3")),
        (11, 9, Some("9"), None),
        (11, 4, Some("4"), Some("5")),
        (12, 7, Some("7"), None),
    ];
    check_part_readers(2, steps);
}

/// TIME-3, END-4, CTRL-2, MAP-10. A result put together from an entry and an input from
/// around follows each alone. The member takes what that held before it, once, and then
/// hears of an equal write and of the loss of what the same cycle gave.
#[test]
fn a_gathered_result_follows_each_source_alone() {
    let mut graph = Wiring::new();
    // Their own times are after all of the steps: only the wakes below play them.
    let bids = vec![(100, vec![Set(1, 1)]), (101, vec![Set(1, 2)])];
    let bids = dict(&mut graph, bids);
    let asks = vec![(100, Some(3)), (101, Some(3)), (102, None), (103, Some(4))];
    let ask = maybe(&mut graph, asks);
    let quotes: Wire<Dict<i64, InPlace<Quote>>> =
        graph.map(MAP, Join::Inner, (bids,), |inner, (bid,)| {
            let rest = composite::Both {
                first: inner.outer(ask),
                rest: (),
            };
            inner.owned_parts::<Quote>(composite::Both { first: bid, rest })
        });
    let result = graph.map(MAP, Join::Inner, (quotes,), |inner, (entry,)| {
        let parts = inner.entry_parts(entry);
        inner.node::<Price>((), (parts.rest.first,))
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    said();
    let steps: [(_, &[&str]); 6] = [
        (ask.node(), &[]),
        (bids.node(), &["3"]),
        (bids.node(), &[]),
        (ask.node(), &["3"]),
        (ask.node(), &["-"]),
        (ask.node(), &["4"]),
    ];
    for (nth, (source, told)) in steps.into_iter().enumerate() {
        run.wake(source);
        run.cycle(10).unwrap();
        assert_eq!(said(), told, "step {nth}");
    }
    run.stop().unwrap();
}

/// TIME-3, TYPE-5. A result wired by hand can have more parts than a generated one, which has
/// 1024 at most. The last of them is told apart from the others too.
#[test]
fn the_last_part_of_a_long_gathered_result_is_told_alone() {
    const PARTS: usize = 1025;
    let mut graph = Wiring::new();
    // Their own times are after all of the steps: only the wakes below play them.
    let xs = vec![(100, vec![Set(1, 1)]), (101, vec![Set(1, 2)])];
    let xs = dict(&mut graph, xs);
    let last = maybe(
        &mut graph,
        vec![(100, Some(3)), (101, Some(4)), (102, None)],
    );
    let rows: Wire<Dict<i64, InPlace<Row<Leaf<i64>, PARTS>>>> =
        graph.map(MAP, Join::Inner, (xs,), |inner, (x,)| {
            let mut parts = [x; PARTS];
            parts[PARTS - 1] = inner.outer(last);
            inner.owned_parts::<Row<Leaf<i64>, PARTS>>(parts)
        });
    graph.map(MAP, Join::Inner, (rows,), |inner, (row,)| {
        let parts = inner.entry_parts(row);
        for (number, nth) in [(0, 0), (1, PARTS - 2), (2, PARTS - 1)] {
            tell(inner, number, parts[nth]);
        }
        inner.silent::<()>()
    });
    let steps: [(&[_], &[&str]); 4] = [
        (&[xs.node(), last.node()], &["0 1", "1 1", "2 3"]),
        (&[last.node()], &["2 4"]),
        (&[xs.node()], &["0 2", "1 2"]),
        (&[last.node()], &["2 lost"]),
    ];
    check_walks(graph, steps);
}
