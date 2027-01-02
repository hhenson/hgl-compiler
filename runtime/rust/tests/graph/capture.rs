//! ERR-7, ERR-8. Hand-wired counterparts of the capture records in
//! runtime/hgraph/tests/capture_tests.cpp and probe.captured_function.hgl.

use std::sync::Arc;

use hgl_engine::{
    CapturedError, Cx, Dict, Failure, Fault, In, Join, Named, NodeDesc, Out, Phase, Piece, Ref,
    Wire, Wiring, stored,
};

use crate::common::branch_parts::tell;
use crate::common::branches::SWITCH;
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{Count, Div, MAP, Shown, desc, dict, drive, gives, maybe, said, say};
use crate::common::refs::{Pick, row};
use crate::common::{Alone, START};
use crate::nodes::{Pass, Quiet, fail, log, panic_in};
use crate::timed::{AsksAndFails, Breaks, Once, OnceAfter};

const CAP: &NodeDesc = &desc("capture", 1);
type Book = Dict<i64, i64>;

node! {
    /// A passive input can restart the part, but cannot run a live node.
    Attempt, 2, { count: i64 = 0 }, (x: i64, side: i64) -> i64,
    |own, out, _cx| {
        if let (Some(&x), Some(&side)) = (x.value(), side.value()) {
            own.count += 1;
            if x < 0 && side == 0 {
                return Err(Fault::new("test.negative", Self::DESC.at));
            }
            out.write(own.count);
        }
    }
    const PASSIVE: u64 = 2;
    const STOPS: bool = true;
    fn stop(&mut self, _: &(), _: (In<'_, i64>, In<'_, i64>), _: In<'_, i64>, cx: &mut Cx<'_>) -> Result<(), Fault> {
        say(format!("stop {}", cx.now() - START));
        Ok(())
    }
}

node! {
    /// One observation even when both fields tick.
    Observe, 3, {}, (value: i64, error: CapturedError) -> (),
    |_own, _out, cx| {
        let when = error.value().map(|e| {
            assert_eq!(e.failure.phase, Phase::Run);
            e.evaluation_time - START
        });
        say(format!("{} {:?} {} {when:?} {}", cx.now()-START, value.value(), value.modified(), error.modified()));
    }
    const SINK: bool = true;
}

node! {
    /// Tells of each captured error.
    TellsError, 6, {}, (error: CapturedError) -> (),
    |_own, _out, _cx| {
        assert!(error.modified());
        say("error".to_owned());
    }
    const SINK: bool = true;
}

/// ERR-7, TYPE-5. One element of a captured list is read. Nothing reads the other one or the
/// error.
#[test]
fn a_captured_list_wakes_the_reader_of_one_element() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 3), (1, 4)]);
    let c = w.capture(CAP, |p| {
        let x = p.outer(x);
        [p.node::<Pass>(1, (x,)), p.node::<Pass>(2, (x,))]
    });
    w.result(c.value[0]);
    gives::<i64>(w, &["0 3", "1 4"]);
}

/// ERR-8, TIME-3. The readers of each element and of the error hear of that alone, whichever
/// of them there are. The last walk is a second one at its time.
#[test]
fn a_captured_list_and_its_error_wake_their_own_readers() {
    for read in 1..8 {
        let mut w = Wiring::new();
        // Their own times are after all of the steps: only the wakes below play them.
        let xs = [5, -1, -1, 7, 8].map(Some);
        let x = maybe(&mut w, (100..).zip(xs).collect());
        let y = maybe(&mut w, vec![(100, Some(10)), (101, Some(20))]);
        let c = w.capture(CAP, |p| {
            let (x, y) = (p.outer(x), p.outer(y));
            [p.node::<Positive>((), (x,)), y]
        });
        let reads = |reader: usize| read & (1 << reader) != 0;
        for nth in (0..2).filter(|nth| reads(*nth)) {
            tell(&mut w, nth as i64, c.value[nth]);
        }
        if reads(2) {
            w.node::<TellsError>((), (c.error,));
        }
        let mut run = Alone::start(&Arc::new(w.plan()), START).unwrap();
        said();
        // The time, whether `y` ticks too, and what each reader is told.
        let steps = [
            (1, true, [Some("0 5"), Some("1 10"), None]),
            (2, false, [None, None, Some("error")]),
            // ERR-8.5. The new part has a value for the second element alone.
            (3, true, [Some("0 lost"), Some("1 20"), Some("error")]),
            (4, false, [Some("0 7"), Some("1 20"), None]),
            (4, false, [Some("0 8"), None, None]),
        ];
        for (nth, (time, both, told)) in steps.into_iter().enumerate() {
            run.wake(x.node());
            if both {
                run.wake(y.node());
            }
            run.cycle(START + time).unwrap();
            let told = told.into_iter().enumerate();
            let told = told.filter_map(|(reader, text)| text.filter(|_| reads(reader)));
            let mut heard = said();
            heard.sort();
            assert_eq!(heard, told.collect::<Vec<_>>(), "read {read}, step {nth}");
        }
        run.stop().unwrap();
    }
}

/// ERR-8, TIME-10, FN-16. Only the designation restarts this ref input.
#[test]
fn a_reference_lead_does_not_restart_a_capture() {
    use crate::common::refs::{Relay, row};

    let mut w = Wiring::new();
    let key = row(&mut w, "1 _ 2");
    let book = dict(
        &mut w,
        vec![(0, vec![Set(1, 0), Set(2, 20)]), (1, vec![Set(2, 99)])],
    );
    let selected = w.select(book, key);
    let c = w.capture(CAP, |p| {
        let named = p.outer_ref(selected);
        let relay = p.node::<Relay>((), (named,));
        let value = p.follow(relay);
        p.node::<Div>((), (value,))
    });
    w.node::<Observe>((), (c.value, c.error));
    w.result(c.error);
    said();
    drive(w, |_| {}, |_, _: In<'_, CapturedError>| {}).unwrap();
    assert_eq!(
        said(),
        [
            "div 0",
            "0 None false Some(0) true",
            "div 99",
            "2 Some(0) true Some(0) false",
        ]
    );
}

/// ERR-8, FN-16. A target tick is not a designation tick. An explicit
/// argument sharing that target still restarts the part in either order.
#[test]
fn a_shared_lead_restarts_only_as_an_argument() {
    use crate::common::refs::{Pick, Relay, row};

    for explicit in [None, Some(false), Some(true)] {
        let mut w = Wiring::new();
        let flag = row(&mut w, "0 _ _");
        let a = row(&mut w, "0 _ 3");
        let b = row(&mut w, "4 5 _");
        let named = w.node::<Pick>((), (flag, a, b));
        let selected = w.follow(named);
        let c = w.capture(CAP, |p| {
            if explicit == Some(false) {
                p.outer(a);
            }
            let r = p.outer_ref(selected);
            if explicit == Some(true) {
                p.outer(a);
            }
            let relay = p.node::<Relay>((), (r,));
            let value = p.follow(relay);
            p.node::<Div>((), (value,))
        });
        w.result(c.value);
        said();
        drive(w, |_| {}, |_, _: In<'_, i64>| {}).unwrap();
        if explicit.is_some() {
            assert_eq!(said(), ["div 0", "div 3"]);
        } else {
            assert_eq!(said(), ["div 0"]);
        }
    }
}

#[test]
fn passive_publication_restarts_but_a_loss_does_not() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 5), (1, -3), (5, 7)]);
    let side = maybe(
        &mut w,
        vec![(0, Some(0)), (2, None), (3, Some(1)), (4, Some(2))],
    );
    let c = w.capture(CAP, |p| {
        let (x, side) = (p.outer(x), p.outer(side));
        p.node::<Attempt>((), (x, side))
    });
    w.node::<Observe>((), (c.value, c.error));
    w.result(c.error);
    said();
    drive(
        w,
        |_| {},
        |t, e: In<'_, CapturedError>| {
            if t > 0 {
                let e = e.value().unwrap();
                assert_eq!(e.failure.code, "test.negative");
                assert_eq!(e.failure.node, Attempt::DESC);
                assert_eq!(e.evaluation_time, START + 1);
            }
        },
    )
    .unwrap();
    assert_eq!(
        said(),
        [
            "0 Some(1) true None false",
            "stop 1",
            "1 Some(1) false Some(1) true",
            "3 Some(1) true Some(1) false",
            "5 Some(2) true Some(1) false",
            "stop 5",
        ]
    );
}

#[test]
fn a_write_before_failure_and_the_error_arrive_together() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 3), (1, 3), (2, 4)]);
    let c = w.capture(CAP, |p| {
        let x = p.outer(x);
        p.node::<Breaks>(1, (x,))
    });
    w.node::<Observe>((), (c.value, c.error));
    w.result(c.value);
    fail(&["break 1"]);
    said();
    gives::<i64>(w, &["0 3", "1 3", "2 4"]);
    assert_eq!(
        said(),
        [
            "0 Some(3) true Some(0) true",
            "1 Some(3) true Some(1) true",
            "2 Some(4) true Some(1) false",
        ]
    );
}

#[test]
fn a_failed_sink_leaves_no_timer_or_value_reader() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1_i64), (2, 2)]);
    let error = w.capture_sink(CAP, true, |p| {
        let x = p.outer(x);
        p.node::<AsksAndFails>((), (x,));
    });
    w.result(error);
    let mut times = Vec::new();
    drive(
        w,
        |_| {},
        |t, e: In<'_, CapturedError>| {
            times.push(t);
            assert!(e.modified());
            assert_eq!(e.value().unwrap().failure.code, "test.fails");
        },
    )
    .unwrap();
    assert_eq!(times, [0, 2]);
}

#[test]
fn starts_and_stops_even_with_no_cycles() {
    let mut w = Wiring::new();
    let c = w.capture(CAP, |p| {
        let x = p.replay::<i64>(vec![]);
        p.node::<Breaks>(1, (x,))
    });
    w.result(c.value);
    log();
    gives::<i64>(w, &[]);
    assert_eq!(log(), ["init 1", "start 1", "stop 1"]);
}

#[test]
fn lifecycle_failures_and_panics_escape_both_boundaries() {
    for (step, phase) in [
        ("init 1", Phase::Init),
        ("start 1", Phase::Start),
        ("stop 1", Phase::Stop),
        ("panic", Phase::Run),
    ] {
        let mut w = Wiring::new();
        let c = w.capture(CAP, |p| {
            p.capture(CAP, |q| {
                let x = q.replay(vec![(0, 3)]);
                q.node::<Breaks>(1, (x,))
            })
            .value
        });
        w.result(c.error);
        fail(&[step, "break 1"]);
        panic_in(if step == "panic" { &["break 1"] } else { &[] });
        let failed = drive(w, |_| {}, |_, _: In<'_, CapturedError>| unreachable!()).unwrap_err();
        assert_eq!(failed.first.phase, phase);
        assert_eq!(failed.first.node, Breaks::DESC);
        if step == "panic" {
            assert_eq!(failed.first.code, Failure::PANIC);
        }
        panic_in(&[]);
    }
}

#[test]
fn failed_start_keeps_the_error_of_rollback_too() {
    let mut w = Wiring::new();
    let c = w.capture(CAP, |p| {
        let x = p.replay::<i64>(vec![]);
        let a = p.node::<Breaks>(1, (x,));
        p.node::<Breaks>(2, (a,))
    });
    w.result(c.error);
    fail(&["start 2", "stop 1"]);
    let failed = drive(w, |_| {}, |_, _: In<'_, CapturedError>| unreachable!()).unwrap_err();
    assert_eq!(failed.first.phase, Phase::Start);
    assert_eq!(failed.stop.unwrap().phase, Phase::Stop);
}

#[test]
fn map_finishes_due_members_and_the_successor_replaces_old_keys() {
    let mut w = Wiring::new();
    let book = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 2), Set(2, 4)]),
            (1, vec![Set(1, 0), Set(2, 6)]),
            (2, vec![Remove(1), Set(3, 1)]),
            (3, vec![Set(2, 3)]),
        ],
    );
    let c = w.capture(CAP, |p| {
        let book = p.outer(book);
        p.map(MAP, Join::Inner, (book,), |m, (x,)| {
            let d = m.node::<Div>((), (x,));
            m.node::<Count>((), (d,))
        })
    });
    w.result(c.value);
    gives::<Book>(
        w,
        &[
            "0 {1: 106, 2: 103}",
            "1 {2: 202}",
            "2 {2: 102, 3: 112} -1",
            "3 {2: 204}",
        ],
    );
}

#[test]
fn error_keeps_the_failing_member_and_raise_site() {
    let mut w = Wiring::new();
    let book = dict(&mut w, vec![(0, vec![Set(7, 0), Set(9, 2)])]);
    let c = w.capture(CAP, |p| {
        let book = p.outer(book);
        p.map(MAP, Join::Inner, (book,), |m, (x,)| m.node::<Div>((), (x,)))
    });
    w.result(c.error);
    drive(
        w,
        |_| {},
        |_, e: In<'_, CapturedError>| {
            let failure = &e.value().unwrap().failure;
            assert_eq!(failure.at, Div::DESC.at);
            assert_eq!(failure.path.to_string(), "`map`[7]");
        },
    )
    .unwrap();
}

node! {
    /// Fail on a negative input, stay silent at zero.
    Positive, 4, {}, (x: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&x) = x.value() {
            if x < 0 {
                return Err(Fault::new("test.negative", Self::DESC.at));
            }
            if x > 0 {
                out.write(x);
            }
        }
    }
}

#[test]
fn silent_successor_retains_even_vacant_keys_until_first_value() {
    let mut w = Wiring::new();
    let book = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 0)]),
            (1, vec![Set(1, -1)]),
            (2, vec![Remove(1), Set(2, 0)]),
            (3, vec![Set(2, 7)]),
            (4, vec![Set(3, 0)]),
            (5, vec![Remove(3)]),
        ],
    );
    let c = w.capture(CAP, |p| {
        let book = p.outer(book);
        p.map(MAP, Join::Inner, (book,), |m, (x,)| {
            m.node::<Positive>((), (x,))
        })
    });
    w.result(c.value);
    let mut seen = Vec::new();
    drive(
        w,
        |_| {},
        |_, v: In<'_, Book>| seen.push((Book::whole(v), v.modified())),
    )
    .unwrap();
    assert_eq!(
        seen.iter().map(|(s, _)| s.as_str()).collect::<Vec<_>>(),
        [
            "{1: -}",
            "{1: -}",
            "{1: -}",
            "{2: 7}",
            "{2: 7, 3: -}",
            "{2: 7}"
        ]
    );
    assert_eq!(seen.iter().filter(|(_, tick)| *tick).count(), 1);
}

#[test]
fn permanent_stop_belongs_to_one_member_lifetime() {
    let mut w = Wiring::new();
    let book = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 2), Set(2, 3)]),
            (1, vec![Set(1, 0)]),
            (2, vec![Set(1, 6), Set(2, 2)]),
            (3, vec![Remove(1)]),
            (4, vec![Set(1, 4)]),
        ],
    );
    let result = w.map(MAP, Join::Inner, (book,), |m, (x,)| {
        m.capture_with_restart(CAP, false, |p| {
            let x = p.outer(x);
            p.node::<Div>((), (x,))
        })
        .value
    });
    w.result(result);
    gives::<Book>(w, &["0 {1: 6, 2: 4}", "2 {2: 6}", "3 {} -1", "4 {1: 3}"]);
}

// L2. The earlier failure cuts off a due map. Neither the old member's
// timer nor its due bits can reach the fresh member with the same key.
#[test]
fn a_due_grandchild_cannot_cross_a_restart() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (2, 3), (4, 2)]);
    let book = dict(&mut w, vec![(0, vec![Set(1, 10)])]);
    let c = w.capture(CAP, |p| {
        let (x, book) = (p.outer(x), p.outer(book));
        let gate = p.node::<Breaks>(1, (x,));
        p.node::<Once>(OnceAfter { id: 2, after: 3 }, (gate,));
        p.map(MAP, Join::Inner, (book,), |m, (v,)| {
            m.node::<Once>(OnceAfter { id: 3, after: 2 }, (v,));
            m.node::<Pass>(4, (v,))
        })
    });
    w.result(c.value);
    fail(&["break 1"]);
    log();
    let mut times = Vec::new();
    drive(w, |_| {}, |t, _: In<'_, Book>| times.push(t)).unwrap();
    assert_eq!(times, [0, 2, 4, 6, 7]);
    let runs: Vec<_> = log()
        .into_iter()
        .filter(|s| s.starts_with("run 3"))
        .collect();
    assert_eq!(runs, [format!("run 3 woken at {}", START + 6)]);
}

#[test]
fn only_a_tick_in_a_later_cycle_can_restart_the_part() {
    let mut w = Wiring::new();
    let x = maybe(&mut w, vec![(1, Some(-1))]);
    let side = maybe(&mut w, vec![(1, Some(0)), (2, Some(1)), (3, Some(2))]);
    let c = w.capture(CAP, |p| {
        let (x, side) = (p.outer(x), p.outer(side));
        p.node::<Attempt>((), (x, side))
    });
    w.result(c.value);
    let mut run = Alone::start(&Arc::new(w.plan()), START).unwrap();
    run.wake(x.node());
    for (time, expected) in [(1, None), (1, None), (2, Some(1))] {
        run.wake(side.node());
        run.cycle(START + time).unwrap();
        assert_eq!(run.result::<i64>().unwrap().value().copied(), expected);
    }
    run.stop().unwrap();
}

/// ERR-8, ERR-17. Even an unused argument can start a new instance.
/// A failure of that start escapes at the original hook.
#[test]
fn restart_failure_escapes_before_the_new_evaluation() {
    let mut w = Wiring::new();
    let trigger = w.replay(vec![(2, 9_i64)]);
    let c = w.capture(CAP, |p| {
        p.outer(trigger);
        let x = p.replay(vec![(0, 3)]);
        p.node::<Breaks>(1, (x,))
    });
    w.result(c.error);
    fail(&["break 1"]);
    log();
    let failed = drive(
        w,
        |t| {
            if t == 2 {
                fail(&["start 1"]);
            }
        },
        |t, e: In<'_, CapturedError>| {
            assert_eq!(t, 0);
            assert!(e.modified());
        },
    )
    .unwrap_err();
    assert_eq!(failed.first.phase, Phase::Start);
    assert_eq!(failed.first.at.line, 1);
    assert_eq!(
        log(),
        [
            "init 1", "start 1", "break 1", "stop 1", "init 1", "start 1"
        ]
    );
}

/// MAP-10, ERR-8. A direct result port must forward key-only news to
/// splitters even while no valid entry has ever ticked.
#[test]
fn a_captured_map_port_forwards_vacant_members() {
    let mut w = Wiring::new();
    let book = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 0)]),
            (1, vec![Set(2, 0)]),
            (2, vec![Remove(1)]),
        ],
    );
    let silent = w.map(MAP, Join::Inner, (book,), |m, (x,)| {
        m.node::<Positive>((), (x,))
    });
    let c = w.capture(CAP, |p| p.outer(silent));
    let keys = w.map(MAP, Join::Inner, (c.value,), |m, _| {
        let key = m.key::<i64>();
        m.node::<Count>((), (key,))
    });
    w.result(keys);
    gives::<Book>(w, &["0 {1: 101}", "1 {2: 102}", "2 {} -1"]);
}

/// TIME-2.3, ERR-17. The unused rank-three argument puts both fields
/// after the sibling at rank two, even with restart disabled.
#[test]
fn an_unread_argument_counts_for_the_capture_rank() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 3)]);
    let one = w.node::<Pass>(1, (x,));
    let two = w.node::<Pass>(2, (one,));
    let late = w.node::<Pass>(3, (two,));
    let c = w.capture_with_restart(CAP, false, |p| {
        p.outer(late);
        let x = p.outer(x);
        p.node::<Breaks>(4, (x,))
    });
    w.result(c.error);
    let sibling = w.node::<Pass>(5, (one,));
    w.node::<Quiet>((), (sibling,));
    fail(&["break 4", "stop 4", "run 5"]);
    let failed = drive(w, |_| {}, |_, _: In<'_, CapturedError>| unreachable!()).unwrap_err();
    fail(&[]);
    assert_eq!((failed.first.phase, failed.first.at.line), (Phase::Run, 5));
    assert_eq!(failed.stop.unwrap().at.line, 4);
}

/// ERR-8. A failed stop must leave the previous error and stamp intact.
#[test]
fn failed_teardown_does_not_publish_an_error() {
    let mut w = Wiring::new();
    let x = maybe(&mut w, vec![(1, Some(3)), (2, Some(3))]);
    let c = w.capture(CAP, |p| {
        let x = p.outer(x);
        p.node::<Breaks>(1, (x,))
    });
    w.result(c.error);
    let mut run = Alone::start(&Arc::new(w.plan()), START).unwrap();
    fail(&["break 1"]);
    run.wake(x.node());
    run.cycle(START + 1).unwrap();
    fail(&["break 1", "stop 1"]);
    run.wake(x.node());
    let failure = run.cycle(START + 2).unwrap_err();
    fail(&[]);
    assert_eq!(failure.phase, Phase::Stop);
    let error = run.result::<CapturedError>().unwrap();
    assert!(!error.modified());
    assert_eq!(error.last_modified(), Some(START + 1));
    assert_eq!(error.value().unwrap().evaluation_time, START + 1);
    run.stop().unwrap();
}

node! {
    /// Publish an empty dictionary or fail before writing.
    Empty, 5, {}, (x: i64) -> Book,
    |_own, out, _cx| {
        if x.value() == Some(&0) {
            return Err(Fault::new("test.empty", Self::DESC.at));
        }
        out.clear();
    }
}

/// ERR-8.5, CTRL-13. The first valid result ticks even with no entry edits.
#[test]
fn empty_replaces_empty_on_restart() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, 0), (2, 1)]);
    let c = w.capture(CAP, |p| {
        let x = p.outer(x);
        p.node::<Empty>((), (x,))
    });
    w.result(c.value);
    gives::<Book>(w, &["0 {}", "2 {}"]);
}

/// Runs `w` and gives what its nodes told.
fn told(w: Wiring) -> Vec<String> {
    said();
    drive::<i64>(w, |_| {}, |_, _| {}).unwrap();
    said()
}

/// What the readers of a captured list of `N` tell: one for each part, and one for the
/// error if it is `read`.
fn told_of_list<const N: usize>(read: bool) -> Vec<String> {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 2), (1, 0), (2, 3)]);
    let c = w.capture(CAP, |p| {
        let x = p.outer(x);
        [p.node::<Div>((), (x,)); N]
    });
    for (number, part) in c.value.into_iter().enumerate() {
        tell(&mut w, number as i64, part);
    }
    if read {
        w.node::<TellsError>((), (c.error,));
    }
    w.result(x);
    told(w)
}

/// ERR-7, ERR-8.5, TYPE-5. Each part of `.value` ticks, however many there are, and a
/// value wakes no reader of the error. The readers of an output with parts are grouped:
/// a range of that list lost every tick of one or two parts, was out of bounds for three
/// and told of the first alone for four (#5375).
#[test]
fn every_part_of_a_captured_value_ticks() {
    fn check<const N: usize>() {
        for read in [false, true] {
            let mut expected = Vec::new();
            for (x, value) in [(2, Some(6)), (0, None), (3, Some(4))] {
                expected.push(format!("div {x}"));
                match value {
                    Some(value) => expected.extend((0..N).map(|part| format!("{part} {value}"))),
                    None if read => expected.push("error".to_owned()),
                    None => {}
                }
            }
            assert_eq!(told_of_list::<N>(read), expected, "{N} parts, {read}");
        }
    }
    check::<1>();
    check::<2>();
    check::<3>();
    check::<4>();
    check::<5>();
}

/// ERR-7, ERR-8. A part that ticks as the other one fails is told with the error.
#[test]
fn a_part_of_a_captured_value_ticks_beside_a_failure() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 3), (1, 4)]);
    let y = w.replay(vec![(0, 0), (1, 2)]);
    let c = w.capture(CAP, |p| {
        let y = p.outer(y);
        [p.outer(x), p.node::<Div>((), (y,))]
    });
    let [first, second] = c.value;
    tell(&mut w, 0, first);
    tell(&mut w, 1, second);
    w.node::<TellsError>((), (c.error,));
    w.result(x);
    assert_eq!(told(w), ["div 0", "0 3", "error", "div 2", "0 4", "1 6"]);
}

/// ERR-7. One captured composite feeds another. The mark of a grouped list is no node (#5375).
#[test]
fn a_captured_composite_feeds_another() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 2), (1, 0), (2, 3)]);
    let inner = w.capture(CAP, |p| {
        let x = p.outer(x);
        [p.node::<Div>((), (x,)); 2]
    });
    let outer = w.capture(CAP, |p| inner.value.map(|part| p.outer(part)));
    let [first, second] = outer.value;
    tell(&mut w, 0, first);
    tell(&mut w, 1, second);
    w.result(x);
    assert_eq!(
        told(w),
        ["div 2", "0 6", "1 6", "div 0", "div 3", "0 4", "1 4"]
    );
}

/// ERR-7, ERR-8. What a part published before its failure ticks with the error.
#[test]
fn parts_written_before_a_failure_tick_with_the_error() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 3), (1, 4)]);
    let c = w.capture(CAP, |p| {
        let x = p.outer(x);
        let broken = p.node::<Breaks>(1, (x,));
        [x, broken]
    });
    let [first, second] = c.value;
    tell(&mut w, 0, first);
    tell(&mut w, 1, second);
    w.node::<TellsError>((), (c.error,));
    w.result(x);
    fail(&["break 1"]);
    said();
    drive::<i64>(w, |_| {}, |_, _| {}).unwrap();
    fail(&[]);
    assert_eq!(said(), ["0 3", "1 3", "error", "0 4", "1 4"]);
}

node! {
    /// `check` of ERR-8.5: it gives nothing, and fails below zero.
    Guard, 7, {}, (x: i64) -> (),
    |_own, _out, _cx| {
        if x.value().is_some_and(|x| *x < 0) {
            return Err(Fault::new("test.negative", Self::DESC.at));
        }
    }
    const SINK: bool = true;
}

/// What the result of `w` holds after each cycle, with a `*` where it ticked.
fn held(w: Wiring) -> Vec<String> {
    let mut held = Vec::new();
    drive(
        w,
        |_| {},
        |_, value: In<'_, i64>| {
            let tick = if value.modified() { "*" } else { "" };
            let text = value.value().map_or("-".to_owned(), i64::to_string);
            held.push(text + tick);
        },
    )
    .unwrap();
    held
}

/// The ways in which a part gives the entry that it selects.
#[derive(Clone, Copy, Debug)]
enum Way {
    Selected,
    InABranch,
    /// The branch gives what was selected in the part around it.
    BeforeABranch,
    InAnotherPart,
    BeforeAnotherPart,
    AfterAnotherPart,
}

/// ERR-8.5, TIME-10, END-10. `.value` goes on with the entry that the part selected
/// outside itself: the ticks of that key alone, and its loss. A later entry of the key is
/// another one. With `restart` each tick of the dictionary starts a part that fails
/// before it has a value, which leaves that as it is.
#[test]
fn an_entry_outside_is_followed_after_the_part_has_ended() {
    use Way::{
        AfterAnotherPart, BeforeABranch, BeforeAnotherPart, InABranch, InAnotherPart, Selected,
    };

    let ways = [
        Selected,
        InABranch,
        BeforeABranch,
        InAnotherPart,
        BeforeAnotherPart,
        AfterAnotherPart,
    ];
    for (way, restart) in ways.into_iter().flat_map(|way| [(way, false), (way, true)]) {
        let mut w = Wiring::new();
        let x = w.replay(vec![(0, 1), (1, -1)]);
        let late = w.replay(vec![(0, 1), (2, -1)]);
        let key = w.replay(vec![(0, 1)]);
        let on = w.replay(vec![(0, true)]);
        let book = dict(
            &mut w,
            vec![
                (0, vec![Set(1, 10), Set(2, 20)]),
                (3, vec![Set(1, 11)]),
                (4, vec![Set(2, 21)]),
                (5, vec![Remove(1)]),
                (6, vec![Set(1, 12)]),
            ],
        );
        let c = w.capture_with_restart(CAP, restart, |p| {
            // The inner part fails first, and the outer one a cycle later.
            let fails = if matches!(way, AfterAnotherPart) {
                late
            } else {
                x
            };
            let fails = p.outer(fails);
            p.node::<Guard>((), (fails,));
            let (book, key) = (p.outer(book), p.outer(key));
            match way {
                Selected => p.select(book, key),
                InABranch => {
                    let on = p.outer(on);
                    p.if_then(CAP, on, |b| {
                        let (book, key) = (b.outer(book), b.outer(key));
                        b.select(book, key)
                    })
                }
                BeforeABranch => {
                    let (on, entry) = (p.outer(on), p.select(book, key));
                    p.if_then(CAP, on, |b| b.outer(entry))
                }
                BeforeAnotherPart => {
                    let entry = p.select(book, key);
                    p.capture_with_restart(CAP, false, |q| q.outer(entry)).value
                }
                InAnotherPart | AfterAnotherPart => {
                    let x = p.outer(x);
                    p.capture_with_restart(CAP, false, |q| {
                        if matches!(way, AfterAnotherPart) {
                            let x = q.outer(x);
                            q.node::<Guard>((), (x,));
                        }
                        let (book, key) = (q.outer(book), q.outer(key));
                        q.select(book, key)
                    })
                    .value
                }
            }
        });
        w.result(c.value);
        let mut expected = vec!["10*", "10", "11*", "11", "-", "-"];
        if matches!(way, AfterAnotherPart) {
            expected.insert(2, "10");
        }
        assert_eq!(held(w), expected, "{way:?}, restart {restart}");
    }
}

/// Where the argument that a part gives straight back comes from.
#[derive(Clone, Copy, Debug)]
enum Given {
    /// A node gives it.
    Plain,
    /// The same, and an inner part gives it on.
    PlainTwice,
    /// A branch around the part gives it on.
    Selected,
    /// Another `capture` gives on what that branch gives.
    Captured,
    /// A graph between that branch and the part takes it in.
    FromFurtherOut,
    /// An inner part gives on what that branch gives.
    SelectedTwice,
}

/// `.value` of a part that gives `price` straight back, `twice` through an inner part, and
/// then fails where `x` is below zero.
fn gives_back(w: &mut Wiring, x: Wire<i64>, price: Wire<i64>, twice: bool) -> Wire<i64> {
    let c = w.capture_with_restart(CAP, false, |p| {
        let (x, mut price) = (p.outer(x), p.outer(price));
        if twice {
            price = p.capture(CAP, |q| q.outer(price)).value;
        }
        p.node::<Guard>((), (x,));
        price
    });
    c.value
}

/// ERR-8.5, FN-16, END-4. An ordinary argument that the part gives straight back keeps the
/// value held as the part ends, which a tick in that cycle still gives. One that is a
/// reference is followed through its ticks and its losses.
#[test]
fn a_returned_argument_is_followed_only_through_a_reference() {
    use Given::{Captured, FromFurtherOut, Plain, PlainTwice, Selected, SelectedTwice};

    for given in [
        Plain,
        PlainTwice,
        Selected,
        Captured,
        FromFurtherOut,
        SelectedTwice,
    ] {
        let mut w = Wiring::new();
        let x = w.replay(vec![(0, 1), (1, -1)]);
        let on = w.replay(vec![(0, true)]);
        let steps = vec![
            (0, Some(7)),
            (1, Some(8)),
            (2, Some(9)),
            (3, None),
            (4, Some(5)),
        ];
        let mut price = maybe(&mut w, steps);
        let plain = matches!(given, Plain | PlainTwice);
        if !plain {
            price = w.if_then(CAP, on, |b| b.outer(price));
        }
        if matches!(given, Captured) {
            price = w.capture(CAP, |p| p.outer(price)).value;
        }
        let twice = matches!(given, PlainTwice | SelectedTwice);
        let value = if matches!(given, FromFurtherOut) {
            w.if_then(CAP, on, |b| {
                let (x, price) = (b.outer(x), b.outer(price));
                gives_back(b, x, price, twice)
            })
        } else {
            gives_back(&mut w, x, price, twice)
        };
        w.result(value);
        let expected = if plain {
            ["7*", "8*", "8", "8", "8"]
        } else {
            ["7*", "8*", "9*", "-", "5*"]
        };
        assert_eq!(held(w), expected, "{given:?}");
    }
}

/// ERR-8.5. A branch of the part that gives on what an inner part held of an ordinary
/// argument observes that inner `.value`, which ends with the part.
#[test]
fn a_plain_argument_of_an_inner_part_is_not_followed_through_a_branch() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, -1)]);
    let on = w.replay(vec![(0, true)]);
    let price = w.replay(vec![(0, 7), (2, 9)]);
    let c = w.capture_with_restart(CAP, false, |p| {
        let (x, on, price) = (p.outer(x), p.outer(on), p.outer(price));
        p.node::<Guard>((), (x,));
        let inner = p.capture(CAP, |q| q.outer(price)).value;
        p.if_then(CAP, on, |b| b.outer(inner))
    });
    w.result(c.value);
    assert_eq!(held(w), ["7*", "7", "7"]);
}

/// ERR-8.5, CTRL-6. So is one that the last branch of a switch gave, where the selector then
/// matches no case: that fails, and nothing has taken the place of the result.
#[test]
fn an_unmatched_switch_leaves_its_outside_endpoint() {
    for nested in [false, true] {
        let mut w = Wiring::new();
        let key = w.replay(vec![(0, 1), (1, 2)]);
        let on = w.replay(vec![(0, true)]);
        let steps = vec![(0, Some(7)), (2, Some(8)), (3, None), (4, Some(5))];
        let price = maybe(&mut w, steps);
        let c = w.capture_with_restart(CAP, false, |p| {
            let (key, on, price) = (p.outer(key), p.outer(on), p.outer(price));
            p.switch(SWITCH, key, |cases| {
                cases.case(1, |b| {
                    let (on, price) = (b.outer(on), b.outer(price));
                    if nested {
                        b.if_then(CAP, on, |b| b.outer(price))
                    } else {
                        price
                    }
                });
            })
        });
        w.result(c.value);
        assert_eq!(held(w), ["7*", "7", "8*", "-", "5*"], "nested {nested}");
    }
}

/// ERR-8.5, CTRL-6, END-10. The same of an entry that the branch selected, which ticks in
/// the cycle of the failure too. A later entry of its key is another one.
#[test]
fn an_unmatched_switch_leaves_the_entry_of_its_branch() {
    let mut w = Wiring::new();
    let key = w.replay(vec![(0, 1), (1, 2)]);
    let chosen = w.replay(vec![(0, 1)]);
    let book = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 7)]),
            (1, vec![Set(1, 6)]),
            (2, vec![Set(1, 8)]),
            (3, vec![Remove(1)]),
            (4, vec![Set(1, 5)]),
        ],
    );
    let c = w.capture_with_restart(CAP, false, |p| {
        let (key, chosen, book) = (p.outer(key), p.outer(chosen), p.outer(book));
        p.switch(SWITCH, key, |cases| {
            cases.case(1, |b| {
                let (chosen, book) = (b.outer(chosen), b.outer(book));
                b.select(book, chosen)
            });
        })
    });
    w.result(c.value);
    assert_eq!(held(w), ["7*", "6*", "8*", "-", "-"]);
}

/// ERR-8.5, CTRL-6, TYPE-5. Of a composite, each part that lies outside goes on, and what a
/// node of the branch gave stays.
#[test]
fn an_unmatched_switch_leaves_each_part() {
    let mut w = Wiring::new();
    let key = w.replay(vec![(0, 1), (1, 2)]);
    let price = w.replay(vec![(0, 7), (2, 8)]);
    let c = w.capture_with_restart(CAP, false, |p| {
        let (key, price) = (p.outer(key), p.outer(price));
        p.switch(SWITCH, key, |cases| {
            cases.case(1, |b| {
                let price = b.outer(price);
                [b.node::<Pass>(1, (price,)), price]
            });
        })
    });
    for (number, part) in c.value.into_iter().enumerate() {
        tell(&mut w, number as i64, part);
    }
    w.result(key);
    assert_eq!(told(w), ["0 7", "1 7", "1 8"]);
}

/// ERR-8.5, TIME-3. An entry that ticks in the cycle of the failure, before which the part
/// does not come to its selection, is one that `.value` observes already.
#[test]
fn an_entry_that_ticks_with_the_failure_is_followed() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, -1)]);
    let key = w.replay(vec![(0, 1)]);
    let book = dict(&mut w, vec![(0, vec![Set(1, 10)]), (1, vec![Set(1, 11)])]);
    let c = w.capture_with_restart(CAP, false, |p| {
        let (x, book, key) = (p.outer(x), p.outer(book), p.outer(key));
        p.node::<Guard>((), (x,));
        p.select(book, key)
    });
    w.result(c.value);
    assert_eq!(held(w), ["10*", "11*"]);
}

/// ERR-8.5. What a node of the part made of an entry was the part's own, and stays.
#[test]
fn an_own_endpoint_keeps_its_value() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, -1)]);
    let key = w.replay(vec![(0, 1)]);
    let book = dict(&mut w, vec![(0, vec![Set(1, 10)]), (2, vec![Set(1, 11)])]);
    let c = w.capture_with_restart(CAP, false, |p| {
        let (x, book, key) = (p.outer(x), p.outer(book), p.outer(key));
        p.node::<Guard>((), (x,));
        let entry = p.select(book, key);
        p.node::<Pass>(1, (entry,))
    });
    w.result(c.value);
    assert_eq!(held(w), ["10*", "10", "10"]);
}

/// ERR-8.5, CTRL-13. The first value of a new part takes over, and what the one before
/// observed is heard of no more.
#[test]
fn a_new_part_with_a_value_takes_over() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, -1), (3, 1)]);
    let key = w.replay(vec![(0, 1), (1, 2)]);
    let book = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 10), Set(2, 20)]),
            (2, vec![Set(1, 11)]),
            (4, vec![Set(1, 12)]),
            (5, vec![Set(2, 21)]),
        ],
    );
    let c = w.capture(CAP, |p| {
        let (x, book, key) = (p.outer(x), p.outer(book), p.outer(key));
        p.node::<Guard>((), (x,));
        p.select(book, key)
    });
    w.result(c.value);
    assert_eq!(held(w), ["10*", "10", "11*", "20*", "20", "21*"]);
}

/// ERR-8.5, TYPE-5. Each part of a composite follows or stays by what it observes, and wakes
/// its own reader. It does so through a branch too, whose parts have nodes of their own,
/// wherever the entry is selected. The last part is an ordinary argument, which only the
/// branch makes a reference.
#[test]
fn each_part_follows_its_own_endpoint() {
    for (branch, before) in [(false, false), (true, false), (true, true)] {
        let mut w = Wiring::new();
        let x = w.replay(vec![(0, 1), (1, -1)]);
        let y = w.replay(vec![(0, 5), (2, 6)]);
        let key = w.replay(vec![(0, 1)]);
        let on = w.replay(vec![(0, true)]);
        let book = dict(&mut w, vec![(0, vec![Set(1, 10)]), (3, vec![Set(1, 11)])]);
        let c = w.capture_with_restart(CAP, false, |p| {
            let (x, y) = (p.outer(x), p.outer(y));
            let (book, key) = (p.outer(book), p.outer(key));
            p.node::<Guard>((), (x,));
            if before {
                let (on, entry) = (p.outer(on), p.select(book, key));
                p.if_then(CAP, on, |b| {
                    let (entry, y) = (b.outer(entry), b.outer(y));
                    [b.node::<Pass>(1, (y,)), entry, y]
                })
            } else if branch {
                let on = p.outer(on);
                p.if_then(CAP, on, |b| {
                    let (book, key, y) = (b.outer(book), b.outer(key), b.outer(y));
                    [b.node::<Pass>(1, (y,)), b.select(book, key), y]
                })
            } else {
                [p.node::<Pass>(1, (y,)), p.select(book, key), y]
            }
        });
        for (number, part) in c.value.into_iter().enumerate() {
            tell(&mut w, number as i64, part);
        }
        w.result(x);
        let told = told(w);
        let mut expected = vec!["0 5", "1 10", "2 5", "2 6", "1 11"];
        if !branch {
            expected.retain(|told| *told != "2 6");
        }
        assert_eq!(told, expected, "branch {branch}, before {before}");
    }
}

/// ERR-8.5, MAP-10, END-3. A dictionary that the part gives back through a reference goes
/// on with its entries.
#[test]
fn a_returned_dictionary_is_followed_after_the_part_has_ended() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, -1)]);
    let on = w.replay(vec![(0, true)]);
    let book = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 10), Set(2, 20)]),
            (2, vec![Set(3, 30)]),
            (3, vec![Remove(1), Set(2, 21)]),
        ],
    );
    let c = w.capture_with_restart(CAP, false, |p| {
        let (x, on, book) = (p.outer(x), p.outer(on), p.outer(book));
        p.node::<Guard>((), (x,));
        p.if_then(CAP, on, |b| b.outer(book))
    });
    w.result(c.value);
    gives::<Book>(w, &["0 {1: 10, 2: 20}", "2 {3: 30}", "3 {2: 21} -1"]);
}

/// How the dictionary is given inside the captured part before an entry is selected.
#[derive(Clone, Copy, Debug)]
enum ChosenDict {
    /// Selected by a branch.
    Branch,
    /// Selected through two nested branches.
    NestedBranch,
    /// Returned by a live inner capture that selected it in a branch.
    InnerCapture,
    /// Returned by an inner capture that already ended before the outer one fails.
    EndedInnerCapture,
    /// Selected by a switch whose selector then matches no case.
    UnmatchedSwitch,
}

/// ERR-8.5, END-4, END-10, CTRL-6 (#5501). An entry of a dictionary copied by a branch or
/// an inner capture still follows the outside entry through ticks, withdrawals and new
/// entries of the same key.
#[test]
fn an_entry_of_a_chosen_dictionary_is_followed() {
    use ChosenDict::{Branch, EndedInnerCapture, InnerCapture, NestedBranch, UnmatchedSwitch};

    for way in [
        Branch,
        NestedBranch,
        InnerCapture,
        EndedInnerCapture,
        UnmatchedSwitch,
    ] {
        let mut w = Wiring::new();
        let x = w.replay(vec![(0, 1), (1, -1)]);
        let y = w.replay(vec![(0, 1), (1, -1)]);
        let outer_fails = if matches!(way, EndedInnerCapture) {
            w.replay(vec![(0, 1), (2, -1)])
        } else {
            x
        };
        let on = w.replay(vec![(0, true)]);
        let selector = w.replay(vec![(0, 1), (1, 2)]);
        let key = w.replay(vec![(0, 1)]);
        let mut book_steps = vec![
            (0, vec![Set(1, 7)]),
            (2, vec![Set(1, 9)]),
            (3, vec![Remove(1)]),
            (4, vec![Set(1, 5)]),
        ];
        if matches!(way, EndedInnerCapture) {
            book_steps = vec![
                (0, vec![Set(1, 7)]),
                (3, vec![Set(1, 9)]),
                (4, vec![Remove(1)]),
                (5, vec![Set(1, 5)]),
            ];
        }
        let book = dict(&mut w, book_steps);
        let c = w.capture_with_restart(CAP, false, |p| {
            let (book, key) = (p.outer(book), p.outer(key));
            if !matches!(way, UnmatchedSwitch) {
                let fails = p.outer(outer_fails);
                p.node::<Guard>((), (fails,));
            }
            let chosen = match way {
                Branch => {
                    let on = p.outer(on);
                    p.if_then(CAP, on, |b| b.outer(book))
                }
                NestedBranch => {
                    let on = p.outer(on);
                    let inner = p.if_then(CAP, on, |b| b.outer(book));
                    p.if_then(CAP, on, |b| b.outer(inner))
                }
                InnerCapture | EndedInnerCapture => {
                    let on = p.outer(on);
                    let inner_fails = matches!(way, EndedInnerCapture).then(|| p.outer(y));
                    p.capture_with_restart(CAP, false, |q| {
                        if let Some(y) = inner_fails {
                            let y = q.outer(y);
                            q.node::<Guard>((), (y,));
                        }
                        let (on, book) = (q.outer(on), q.outer(book));
                        q.if_then(CAP, on, |b| b.outer(book))
                    })
                    .value
                }
                UnmatchedSwitch => {
                    let selector = p.outer(selector);
                    p.switch(SWITCH, selector, |cases| {
                        cases.case(1, |b| b.outer(book));
                    })
                }
            };
            p.select(chosen, key)
        });
        w.result(c.value);
        let mut expected = vec!["7*", "7", "9*", "-", "-"];
        if matches!(way, EndedInnerCapture) {
            expected.insert(1, "7");
        }
        assert_eq!(held(w), expected, "{way:?}");
    }
}

/// ERR-8.5, ERR-8.1, END-4, END-10 (#5501). When the outside entry leaves in the failing
/// cycle before the branch copy runs, `.value` withdraws in that cycle and ignores a later
/// entry of the same key.
#[test]
fn an_entry_of_a_chosen_dictionary_removed_in_the_failing_cycle() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, -1)]);
    let selector = w.replay(vec![(0, 1)]);
    let key = w.replay(vec![(0, 1)]);
    let book = dict(
        &mut w,
        vec![
            (0, vec![Set(1, 7)]),
            (1, vec![Remove(1)]),
            (2, vec![Set(1, 9)]),
        ],
    );
    let c = w.capture_with_restart(CAP, false, |p| {
        let (x, selector, book, key) = (p.outer(x), p.outer(selector), p.outer(book), p.outer(key));
        p.node::<Guard>((), (x,));
        // Put the branch above Guard's rank so Guard fails before the branch copies the removal.
        let selector = p.node::<Pass>(1, (selector,));
        let chosen = p.switch(SWITCH, selector, |cases| {
            cases.case(1, |b| b.outer(book));
        });
        p.select(chosen, key)
    });
    w.result(c.value);
    assert_eq!(held(w), ["7*", "-", "-"]);
}

/// ERR-8.5 (#5899, #5501). Selecting from an inner capture that returned an ordinary
/// dictionary argument observes no outside reference, so `.value` keeps its last value.
#[test]
fn an_entry_of_a_plain_captured_dictionary_keeps_its_last_value() {
    let mut w = Wiring::new();
    let x = w.replay(vec![(0, 1), (1, -1)]);
    let key = w.replay(vec![(0, 1)]);
    let book = dict(&mut w, vec![(0, vec![Set(1, 7)]), (2, vec![Set(1, 9)])]);
    let c = w.capture_with_restart(CAP, false, |p| {
        let (x, book, key) = (p.outer(x), p.outer(book), p.outer(key));
        p.node::<Guard>((), (x,));
        let copy = p.capture_with_restart(CAP, false, |q| q.outer(book)).value;
        p.select(copy, key)
    });
    w.result(c.value);
    assert_eq!(held(w), ["7*", "7", "7"]);
}

node! {
    /// [`Pick`], which fails after it has named `high`.
    PickThenFail, 8, {}, (flag: i64, low: Named<i64>, high: Named<i64>) -> Ref<i64>,
    |_own, out, _cx| {
        if flag.modified() {
            let first = flag.value() == Some(&0);
            out.name(if first { low.get() } else { high.get() });
            if !first {
                return Err(Fault::new("test.named", Self::DESC.at));
            }
        }
    }
}

/// ERR-8.1, ERR-8.5, TIME-10. A node of the part names another endpoint in the cycle of the
/// failure, before whoever follows the reference can run. The name stands: the reader hears of
/// that endpoint at once, and of the first one no more.
#[test]
fn a_reference_named_in_the_cycle_of_the_failure_is_followed() {
    /// Where the failure is.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum At {
        /// In the node that names.
        Naming,
        /// The same in a branch.
        InABranch,
        /// In a sink after it.
        After,
        /// In a sink before it, so nothing is named.
        Before,
        /// In the node that names one of the part's own.
        Own,
    }
    for at in [At::Naming, At::InABranch, At::After, At::Before, At::Own] {
        let mut w = Wiring::new();
        let flag = row(&mut w, "0 1");
        let x = row(&mut w, "1 -1");
        let (low, high) = (row(&mut w, "7 _ _ 8"), row(&mut w, "9 _ 10"));
        let on = w.replay(vec![(0, true)]);
        let c = w.capture_with_restart(CAP, false, |p| {
            let (flag, x) = (p.outer(flag), p.outer(x));
            let (low, high) = (p.outer(low), p.outer(high));
            match at {
                At::Naming => {
                    let named = p.node::<PickThenFail>((), (flag, low, high));
                    p.follow(named)
                }
                At::InABranch => {
                    let on = p.outer(on);
                    p.if_then(CAP, on, |b| {
                        let (flag, low, high) = (b.outer(flag), b.outer(low), b.outer(high));
                        let named = b.node::<PickThenFail>((), (flag, low, high));
                        b.follow(named)
                    })
                }
                At::After => {
                    let named = p.node::<Pick>((), (flag, low, high));
                    p.node::<Guard>((), (x,));
                    p.follow(named)
                }
                At::Before => {
                    p.node::<Guard>((), (x,));
                    let named = p.node::<Pick>((), (flag, low, high));
                    p.follow(named)
                }
                At::Own => {
                    let high = p.node::<Pass>(1, (high,));
                    let named = p.node::<PickThenFail>((), (flag, low, high));
                    p.follow(named)
                }
            }
        });
        w.result(c.value);
        let expected = match at {
            At::Naming | At::InABranch | At::After => ["7*", "9*", "10*", "10"],
            At::Before => ["7*", "7", "7", "8*"],
            At::Own => ["7*", "9*", "9", "9"],
        };
        assert_eq!(held(w), expected, "{at:?}");
    }
}
