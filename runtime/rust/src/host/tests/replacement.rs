//! Whole dictionaries written as entries (TYPE-16). Only a unit test
//! can build the replacement through the engine's private Evaluation.

use std::marker::PhantomData;
use std::sync::Arc;

use crate::common::Alone;
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{
    Both, Clears, Hooked, INNER, OUTER, Pair, Shown, cells, desc, dict, gives, maybe, said, say,
    value,
};
use crate::common::refs::{Item, Sample};
use crate::memory::Stamped;
use crate::views::Evaluation;
use crate::{Cx, Dict, Fault, In, Join, NodeDesc, Out, Piece, Wiring};

/// The node builds each book in a fresh place before moving it into the output.
type Books = Stamped<Dict<i64, i64>>;

impl Piece for Books {
    const DESC: &'static NodeDesc = &desc("books", 1);
    type Consts = ();
    type In = (i64,);
    type Out = Dict<i64, Dict<i64, i64>>;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Stamped::never(Dict::default()))
    }

    fn run(
        &mut self,
        _: &(),
        (key,): (In<'_, i64>,),
        out: &mut Out<'_, Self::Out>,
        cx: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let input = *key.value().unwrap();
        let key = input.abs();
        if key == 5 {
            // The replacement still holds key 1, but only key 5 was
            // touched by the last evaluation of its writer.
            Evaluation::new(self, cx.now()).set(1, 500);
            Evaluation::new(self, cx.now()).set(5, 50);
        } else if key != 0 {
            let mut book = Evaluation::new(self, cx.now());
            book.set(key, key * 100);
            if key == 3 {
                book.set(4, 400);
            }
        }
        out.set(10, std::mem::take(self.inside_mut()));
        if input < 0 {
            return Err(Fault::new("test.after_write", Self::DESC.at));
        }
        Ok(())
    }
}

/// MAP-7. A tick of the outer input must never reach the old member, even
/// when its slot is occupied by a different key.
fn split_replacement(key: i64, expected: &str) {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(0, 1), (1, key)]);
    let books = graph.node::<Books>((), (tick,));
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        let tick = outer.outer(tick);
        outer.map(INNER, Join::Inner, (book,), |inner, (x,)| {
            let tick = inner.outer(tick);
            inner.node::<Pair>((), (x, tick))
        })
    });
    graph.result(result);
    gives::<Dict<i64, Dict<i64, i64>>>(graph, &["0 {10: {1: 10001}}", expected]);
}

#[test]
fn an_empty_replacement_stops_the_old_member() {
    split_replacement(0, "1 {10: {} -1}");
}

#[test]
fn a_replacement_can_reuse_the_slot_for_another_key() {
    split_replacement(2, "1 {10: {2: 20002} -1}");
}

/// The members of a set, as the decimal digits of a number in their order.
struct Digits(PhantomData<fn(()) -> ()>);

crate::stored::registered! {
    [] Digits { Self(of) }
}

impl Piece for Digits {
    const DESC: &'static NodeDesc = &desc("digits", 2);
    type Consts = ();
    type In = (crate::Set<i64>,);
    type Out = i64;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Digits(PhantomData))
    }

    fn run(
        &mut self,
        _: &(),
        (set,): (In<'_, crate::Set<i64>>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        let mut members: Vec<_> = set.value().unwrap().members().collect();
        members.sort_unstable();
        out.write(members.iter().fold(0, |digits, key| digits * 10 + key));
        Ok(())
    }
}

/// SET-1, TYPE-16. The keys of an entry that is replaced are those of the new dictionary
/// alone, whichever of them its last evaluation touched.
fn keys_of_a_replacement(key: i64, expected: &str) {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(0, 1), (1, key)]);
    let books = graph.node::<Books>((), (tick,));
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        let keys = outer.keys(book);
        outer.node::<Digits>((), (keys,))
    });
    graph.result(result);
    gives::<Dict<i64, i64>>(graph, &["0 {10: 1}", expected]);
}

#[test]
fn an_empty_replacement_has_no_keys() {
    keys_of_a_replacement(0, "1 {10: 0}");
}

#[test]
fn a_replacement_has_its_own_keys() {
    keys_of_a_replacement(2, "1 {10: 2}");
    // Key 1 is held in both, and not touched by the last evaluation of the second.
    keys_of_a_replacement(5, "1 {10: 15}");
}

/// MAP-7, ERR-8. The writer failed after replacing the entry. The host
/// never gathered its new slots, but the stop hook still sees the loss.
#[test]
fn a_stop_before_gather_does_not_read_another_key() {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(0, 1), (1, -2)]);
    let books = graph.node::<Books>((), (tick,));
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        outer.map(INNER, Join::Inner, (book,), |inner, (x,)| {
            let key = inner.key();
            inner.node::<Hooked>((), (key, x, x))
        })
    });
    graph.result(result);
    said();
    let (_, ended) = cells(graph, Dict::<i64, Dict<i64, i64>>::change);
    let failure = ended.unwrap_err();
    assert_eq!(failure.first.code, "test.after_write");
    assert_eq!(failure.stop, None);
    assert_eq!(said(), ["start with 0", "stop 1 after 1 with None"]);
}

/// TIME-10, END-10. The selection and the saved entry both lose their
/// value. Only the selection sees the key in the next book.
#[test]
fn a_replacement_wakes_those_who_want_the_old_key() {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(0, 1), (1, 0), (2, 1)]);
    let books = graph.node::<Books>((), (tick,));
    let who = dict(&mut graph, vec![(0, vec![Set(1, 1)])]);
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        let who = outer.outer(who);
        outer.map(INNER, Join::Inner, (who,), |inner, (one,)| {
            let book = inner.outer_dict(book);
            let selected = inner.select(book, one);
            let saved = inner.node::<Sample>((), (one, selected));
            let saved = inner.follow(saved);
            inner.node::<Both>((), (selected, saved))
        })
    });
    graph.result(result);
    gives::<Dict<i64, Dict<i64, i64>>>(
        graph,
        &[
            "0 {10: {1: 20100}}",
            "1 {10: {1: 20000}}",
            "2 {10: {1: 40000}}",
        ],
    );
}

/// MAP-7, TYPE-16, ERR-8. The next book has a different key in slot zero
/// and no slot one. Both old members must see the loss, even if the writer
/// fails before the splitters get their turns.
#[test]
fn a_shorter_book_at_the_same_time_retires_both_members() {
    for next in [2, -2] {
        let mut graph = Wiring::new();
        let tick = value(&mut graph, vec![(1, 3), (2, next)]);
        let books = graph.node::<Books>((), (tick,));
        let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
            outer.map(INNER, Join::Inner, (book,), |inner, (x,)| {
                let key = inner.key();
                inner.node::<Hooked>((), (key, x, x))
            })
        });
        graph.result(result);
        let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
        run.wake(tick.node());
        run.cycle(10).unwrap();
        said();
        run.wake(tick.node());
        let done = run.cycle(10);
        if next < 0 {
            assert_eq!(done.unwrap_err().code, "test.after_write");
        } else {
            done.unwrap();
            assert_eq!(
                Dict::<i64, Dict<i64, i64>>::whole(run.result().unwrap()),
                "{10: {2: 22001}}"
            );
        }
        run.stop().unwrap();
        let mut stops = said();
        stops.retain(|line| line.starts_with("stop"));
        stops.sort();
        let mut expected = vec!["stop 3 after 1 with None", "stop 4 after 1 with None"];
        if next > 0 {
            expected.insert(0, "stop 2 after 1 with Some(200)");
        }
        assert_eq!(stops, expected);
    }
}

/// END-10. Even an identical replacement expires the saved entry. The
/// selection follows the new slot with the very same key and generation.
#[test]
fn another_book_at_the_same_time_expires_an_entry() {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(1, 1), (2, 1)]);
    let books = graph.node::<Books>((), (tick,));
    let who = dict(&mut graph, vec![(1, vec![Set(1, 1)])]);
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        let who = outer.outer(who);
        outer.map(INNER, Join::Inner, (who,), |inner, (one,)| {
            let book = inner.outer_dict(book);
            let selected = inner.select(book, one);
            let saved = inner.node::<Sample>((), (one, selected));
            let saved = inner.follow(saved);
            inner.node::<Both>((), (selected, saved))
        })
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(who.node());
    for expected in ["{10: {1: 20100}}", "{10: {1: 30000}}"] {
        run.wake(tick.node());
        run.cycle(10).unwrap();
        assert_eq!(
            Dict::<i64, Dict<i64, i64>>::whole(run.result().unwrap()),
            expected
        );
    }
    run.stop().unwrap();
}

/// Records what the split port reports at stop, including after a failure.
type StopLoss = Stamped<bool>;

impl Piece for StopLoss {
    const DESC: &'static NodeDesc = &desc("stop loss", 2);
    const STARTS: bool = true;
    const STOPS: bool = true;
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Stamped::never(false))
    }

    fn start(&mut self, _: &(), cx: &mut Cx<'_>) -> Result<(), Fault> {
        say(format!("start {}", cx.now()));
        Ok(())
    }

    fn run(
        &mut self,
        _: &(),
        (x,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let Some(value) = x.value() {
            say(format!("tick held {}", x.held_before()));
            out.write(*value);
        } else if x.lost() {
            say(format!("loss held {}", x.held_before()));
        }
        Ok(())
    }

    fn stop(
        &mut self,
        _: &(),
        (x,): (In<'_, i64>,),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        say(format!("lost {} held {}", x.lost(), x.held_before()));
        Ok(())
    }
}

/// The slots of the members that started since the last call.
fn slots() -> Vec<u32> {
    let numbers = crate::trial::numbers().into_iter();
    numbers.map(crate::host::slot_of).collect()
}

/// MAP-5, TIME-2. Key 1 is in `a` alone. It leaves, and comes back on another walk
/// at 10. The host still knows its entry in `a`, so its slot goes to no other key
/// at 11: key 2 would be joined with the entry of key 1.
#[test]
fn a_waiting_key_that_comes_back_in_a_cycle_keeps_its_slot() {
    let mut graph = Wiring::new();
    let a = vec![
        (1, vec![Set(1, 10)]),
        (2, vec![Remove(1)]),
        (3, vec![Set(1, 11)]),
    ];
    let b = vec![(1, vec![Set(2, 20)]), (2, vec![Set(1, 21)])];
    let (a, b) = (dict(&mut graph, a), dict(&mut graph, b));
    let result = graph.map(OUTER, Join::Inner, (a, b), |inner, (a, b)| {
        inner.node::<Pair>((), (a, b))
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 8).unwrap();
    for (source, now, expected) in [
        (a, 9, "{}"),
        (a, 10, "{}"),
        (a, 10, "{}"),
        (b, 11, "{}"),
        (b, 12, "{1: 1121}"),
    ] {
        run.wake(source.node());
        run.cycle(now).unwrap();
        let made = Dict::<i64, i64>::whole(run.result().unwrap());
        assert_eq!(made, expected, "at {now}");
    }
    run.stop().unwrap();
}

/// MAP-5, END-10. All members stop on one walk, and their keys come back on another
/// at the same time. The work for a key is the same, however many there are.
#[test]
fn a_batch_of_members_that_comes_back_is_linear_work() {
    let visited = |keys: i64| {
        let mut graph = Wiring::new();
        let set = |value| (0..keys).map(|key| Set(key, value)).collect();
        let gone = (0..keys).map(Remove).collect();
        let script = vec![(1, set(1)), (2, gone), (3, set(2))];
        let source = dict(&mut graph, script);
        let result = graph.map(OUTER, Join::Inner, (source,), |inner, (x,)| {
            inner.node::<Holds>((), (x,))
        });
        graph.result(result);
        let mut run = Alone::start(&Arc::new(graph.plan()), 8).unwrap();
        let mut counts = [9, 10, 10].map(|now| {
            run.wake(source.node());
            crate::trial::counts();
            run.cycle(now).unwrap();
            crate::trial::counts().touches
        });
        let made = run.result::<Dict<i64, i64>>().unwrap();
        assert_eq!(made.keys().count() as i64, keys);
        assert_eq!(made.updated().count() as i64, keys);
        run.stop().unwrap();
        counts.sort_unstable();
        counts[2]
    };
    let [few, many] = [16, 256].map(visited);
    assert_eq!(many, 16 * few);
    assert!(few <= 16 * 8, "{few} visits");
}

/// Says when it is dropped.
struct Token;

impl Drop for Token {
    fn drop(&mut self) {
        say("dropped".to_owned());
    }
}

/// A node whose state owns memory.
type Holds = Stamped<Box<Token>>;

impl Piece for Holds {
    const DESC: &'static NodeDesc = &desc("holds", 3);
    type Consts = ();
    type In = (i64,);
    type Out = i64;

    fn init(_: &()) -> Result<Self, Fault> {
        Ok(Stamped::never(Box::new(Token)))
    }

    fn run(
        &mut self,
        _: &(),
        (x,): (In<'_, i64>,),
        out: &mut Out<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        if let Some(value) = x.value() {
            out.write(*value);
        }
        Ok(())
    }
}

/// END-10. Nothing is freed inside a cycle. A key that comes back on another walk
/// at 10 has another slot, so that what its stopped member held stays until 11,
/// whether or not the slot could have another member.
#[test]
fn what_a_stopped_member_held_stays_for_the_cycle() {
    for last in [0, u32::MAX] {
        let _generations = crate::trial::allow_generations(last);
        let mut graph = Wiring::new();
        let script = vec![
            (1, vec![Set(1, 1)]),
            (2, vec![Remove(1)]),
            (3, vec![Set(1, 2)]),
            (4, vec![Set(1, 3)]),
        ];
        let source = dict(&mut graph, script);
        let result = graph.map(OUTER, Join::Inner, (source,), |inner, (x,)| {
            inner.node::<Holds>((), (x,))
        });
        graph.result(result);
        let mut run = Alone::start(&Arc::new(graph.plan()), 8).unwrap();
        said();
        slots();
        for (now, started, dropped) in [
            (9, &[0][..], &[][..]),
            (10, &[], &[]),
            (10, &[1], &[]),
            (11, &[], &["dropped"]),
        ] {
            run.wake(source.node());
            run.cycle(now).unwrap();
            assert_eq!(slots(), started, "at {now}");
            assert_eq!(said(), dropped, "at {now}");
        }
        run.stop().unwrap();
        assert_eq!(said(), ["dropped"]);
    }
}

/// END-4, CTRL-13, MAP-10. Both entries stay in the first map while
/// their values alternate. At 11 advance_splits checks the queue bound
/// and the second map must start from the last walk's two empty entries.
#[test]
fn repeated_flips_queue_each_member_once() {
    let mut graph = Wiring::new();
    let both = |value| vec![Set(1, value), Set(2, value)];
    let mut script = vec![(1, both(1))];
    for walk in 0..13 {
        script.push((2 + walk, both(walk % 2)));
    }
    script.extend([
        (15, both(1)),
        (16, vec![Remove(1), Remove(2)]),
        (17, vec![Set(1, 1)]),
        (18, vec![Set(1, 0)]),
        (19, vec![Set(1, 1), Set(3, 1)]),
        (20, vec![Set(1, 0), Set(3, 0)]),
    ]);
    let source = dict(&mut graph, script);
    let values = graph.map(OUTER, Join::Inner, (source,), |inner, (x,)| {
        inner.node::<Clears>((), (x,))
    });
    // A removal at 11 takes both splits away from the same member.
    let result = graph.map(INNER, Join::Inner, (source, values), |inner, (_, x)| {
        inner.node::<StopLoss>((), (x,))
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 8).unwrap();
    let mut step = |now| {
        run.wake(source.node());
        run.cycle(now).unwrap();
        said()
    };
    said();
    crate::trial::numbers();
    assert_eq!(
        step(9),
        ["start 9", "start 9", "tick held false", "tick held false"]
    );
    let mut first = slots();
    first.sort_unstable();
    assert_eq!(first, [0, 0, 1, 1]);
    for walk in 0..13 {
        let expected = if walk % 2 == 0 {
            "loss held true"
        } else {
            "tick held true"
        };
        assert_eq!(step(10), [expected; 2]);
    }
    assert_eq!(step(11), ["tick held false"; 2]);
    assert_eq!(step(11), ["lost true held false"; 2]);

    // A return at 11 needs a fresh slot in each map, as what the old member held
    // stays. At 12 a different key can use one that the removals released (MAP-7).
    assert_eq!(step(11), ["start 11", "tick held false"]);
    assert_eq!(slots(), [2, 2]);
    assert_eq!(step(11), ["loss held false"]);
    assert_eq!(step(12), ["start 12", "tick held false", "tick held false"]);
    let reused = slots();
    assert_eq!(reused.len(), 2);
    assert!(reused.iter().all(|slot| first.contains(slot)));
    assert_eq!(step(13), ["loss held true"; 2]);
    run.stop().unwrap();
    assert_eq!(said(), ["lost true held true"; 2]);
}

/// END-4, CTRL-2, CTRL-13, ERR-8. At 10 the first walk supplies x.
/// Lose it on the next walk, even on failure before gather. An older
/// member starts at 9 with another input keeping it alive, with or without x.
fn loss_at_stop(previous: Option<i64>, next: i64, loss: i64) {
    let mut graph = Wiring::new();
    let mut script = Vec::new();
    if let Some(key) = previous {
        script.push((1, key));
    }
    script.extend([(2, 1), (3, next)]);
    let tick = value(&mut graph, script);
    let keep = previous.map(|_| dict(&mut graph, vec![(1, vec![Set(1, 1)]), (3, vec![Remove(1)])]));
    let books = graph.node::<Books>((), (tick,));
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        if let Some(keep) = keep {
            let keep = outer.outer_dict(keep);
            outer.map(INNER, Join::Outer, (keep, book), |inner, (_, x)| {
                inner.node::<StopLoss>((), (x,))
            })
        } else {
            outer.map(INNER, Join::Inner, (book,), |inner, (x,)| {
                inner.node::<StopLoss>((), (x,))
            })
        }
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 8).unwrap();
    said();
    if let Some(keep) = keep {
        run.wake(keep.node());
        run.wake(tick.node());
        run.cycle(9).unwrap();
    }
    run.wake(tick.node());
    run.cycle(10).unwrap();
    if let Some(keep) = keep {
        run.wake(keep.node());
    }
    run.wake(tick.node());
    let done = run.cycle(loss);
    if next < 0 {
        assert_eq!(done.unwrap_err().code, "test.after_write");
    } else {
        done.unwrap();
    }
    run.stop().unwrap();
    let mut expected = match previous {
        None => vec!["start 10"],
        Some(0) => vec!["start 9"],
        Some(_) => vec!["start 9", "tick held false"],
    };
    let held = previous == Some(1);
    expected.push(if held {
        "tick held true"
    } else {
        "tick held false"
    });
    expected.push(if held || loss > 10 {
        "lost true held true"
    } else {
        "lost true held false"
    });
    assert_eq!(said(), expected, "previous {previous:?}, loss {loss}");
}

#[test]
fn a_member_removed_on_another_walk_sees_the_loss_at_stop() {
    for previous in [None, Some(0), Some(1)] {
        loss_at_stop(previous, 0, 10);
    }
}

#[test]
fn a_failure_before_gather_on_another_walk_preserves_the_loss_at_stop() {
    for previous in [None, Some(0), Some(1)] {
        loss_at_stop(previous, -2, 10);
    }
}

/// CTRL-13. The first value at 10 was held before 11, even if the
/// replacement fails before the host's first turn at 11.
#[test]
fn the_next_cycle_counts_a_split_first_seen_on_the_last_one() {
    for next in [0, -2] {
        loss_at_stop(Some(0), next, 11);
    }
}

/// CTRL-2. A member first started on the second walk never had the
/// value that the whole input lost on that walk.
#[test]
fn a_new_member_stopped_on_its_first_walk_has_lost_nothing() {
    let mut graph = Wiring::new();
    let who = dict(&mut graph, vec![(2, vec![Set(1, 1)])]);
    let x = maybe(&mut graph, vec![(1, Some(10)), (2, None)]);
    let result = graph.map(OUTER, Join::Inner, (who,), |inner, _| {
        let x = inner.outer(x);
        inner.node::<StopLoss>((), (x,))
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    said();
    run.wake(x.node());
    run.cycle(10).unwrap();
    run.wake(x.node());
    run.wake(who.node());
    run.cycle(10).unwrap();
    run.stop().unwrap();
    assert_eq!(said(), ["start 10", "lost false held false"]);
}

/// MAP-7, MAP-10, TYPE-16. Losing the old slot signals a value change.
/// The new slot has no news of its own. A reader one more host down
/// must still see the replacement through its whole port.
#[test]
fn a_quiet_replacement_slot_keeps_the_old_slots_notification() {
    let mut graph = Wiring::new();
    let tick = value(&mut graph, vec![(1, 1), (2, 5)]);
    let books = graph.node::<Books>((), (tick,));
    let who = dict(&mut graph, vec![(1, vec![Set(1, 1)])]);
    let result = graph.map(OUTER, Join::Inner, (books,), |outer, (book,)| {
        let who = outer.outer(who);
        outer.map(INNER, Join::Inner, (book,), |inner, (x,)| {
            let who = inner.outer(who);
            inner.map(INNER, Join::Inner, (who,), |leaf, _| {
                let x = leaf.outer(x);
                leaf.node::<Item>((), (x,))
            })
        })
    });
    graph.result(result);
    let mut run = Alone::start(&Arc::new(graph.plan()), 9).unwrap();
    run.wake(who.node());
    for expected in ["{10: {1: {1: 100}}}", "{10: {1: {1: 500}, 5: {1: 50}}}"] {
        run.wake(tick.node());
        run.cycle(10).unwrap();
        assert_eq!(
            Dict::<i64, Dict<i64, Dict<i64, i64>>>::whole(run.result().unwrap()),
            expected
        );
    }
    run.stop().unwrap();
}
