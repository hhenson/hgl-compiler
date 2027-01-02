//! Fixed scalar alternatives wired through the public engine API.

use crate::common::branches::{self, IF, SWITCH, desc};
use crate::common::members::drive;
use crate::common::refs::{row, shows};
use crate::common::waits::ran;
use crate::nodes::{
    Act::{Lose, Write},
    Join, Pass, Play, Run, fail, log, say,
};
use hgl_engine::types::Str;
use hgl_engine::{Cx, Dict, Fault, In, NodeDesc, Out, Phase, Piece, Place, Wire, Wiring, stored};

node! {
    /// Reports the loss visible to the innermost stop hook.
    LossAtStop, 1, {}, (x: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&value) = x.value() {
            out.write(value);
        }
    }
    const STOPS: bool = true;

    fn stop(
        &mut self,
        _: &(),
        (x,): (In<'_, i64>,),
        _: In<'_, i64>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        assert!(!x.valid());
        say("lost", i64::from(x.lost()), "")
    }
}

/// CTRL-2, END-4. A loss at entry was never seen by the inner branch.
/// A loss on the next walk at the same time is visible when it stops.
/// Repeating the selector changes neither answer.
#[test]
fn nested_loss_at_stop() {
    check_loss_at_stop(
        false,
        |_, inner| inner,
        |a, inner, x| {
            a.switch(SWITCH, inner, |cases| {
                cases.case(10, |b| {
                    let x = b.outer(x);
                    b.node::<LossAtStop>((), (x,))
                });
            })
        },
    );
}

/// CTRL-2, END-4. The enclosing branch's input history also applies to
/// a whole input reached through a map member at stop.
#[test]
fn member_loss_at_stop() {
    use crate::common::members::{MAP, Row};
    for late_member in [false, true] {
        check_loss_at_stop(
            late_member,
            |w, inner| w.node::<Row>((), (inner,)),
            |a, d, x| {
                let values = a.map(MAP, hgl_engine::Join::Inner, (d,), |m, (_,)| {
                    let x = m.outer(x);
                    m.node::<LossAtStop>((), (x,))
                });
                a.node::<branches::Total>((), (values,))
            },
        );
    }
}

fn check_loss_at_stop<T: hgl_engine::Stored>(
    late_member: bool,
    prepare: impl Fn(&mut Wiring, Wire<i64>) -> Wire<T>,
    wire: impl Fn(&mut Wiring, Wire<T>, Wire<i64>) -> Wire<i64>,
) {
    for (later, repeat) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut w = Wiring::new();
        let outer = w.node::<Play>(1, ());
        let inner = w.node::<Play>(2, ());
        let x = w.node::<Play>(3, ());
        let input = prepare(&mut w, inner);
        let result = w.switch(SWITCH, outer, |cases| {
            cases.case(1, |a| {
                let input = a.outer(input);
                let x = a.outer(x);
                wire(a, input, x)
            });
        });
        w.result(result);
        let mut run = Run::start(w.plan());
        let (outer, inner, x) = (outer.node(), inner.node(), x.node());
        // MAP-7. Either the branch and member enter together, or the
        // branch holds x before the first key arrives in the empty Row.
        let (enter, write) = if late_member {
            run.walk(10, &[inner, x], &[(2, Write(0)), (3, Write(7))]);
            run.walk(10, &[outer], &[(1, Write(1))]);
            (inner, (2, Write(10)))
        } else {
            run.walk(10, &[inner, x], &[(2, Write(10)), (3, Write(7))]);
            (outer, (1, Write(1)))
        };
        if later {
            run.walk(10, &[enter], &[write]);
            assert_eq!(run.result(), Some((7, 10)));
            run.walk(10, &[x], &[(3, Lose)]);
        } else {
            run.walk(10, &[enter, x], &[write, (3, Lose)]);
            assert_eq!(run.result(), late_member.then_some((0, 10)));
        }
        if repeat {
            run.walk(10, &[outer], &[(1, Write(1))]);
        }
        run.0.stop().unwrap();
        let losses: Vec<_> = log()
            .into_iter()
            .filter(|s| s.starts_with("lost "))
            .collect();
        assert_eq!(
            losses,
            [if later { "lost 1" } else { "lost 0" }],
            "late_member={late_member} later={later} repeat={repeat}"
        );
    }
}

node! {
    /// A passive sink reads x only on stop.
    PassiveStop, 2, {}, (_x: i64) -> (),
    |_own, _out, _cx| { say("unexpected", 0, "")?; }
    const PASSIVE: u64 = 1;
    const STOPS: bool = true;
    const SINK: bool = true;

    fn stop(
        &mut self,
        _: &(),
        (x,): (In<'_, i64>,),
        _: In<'_, ()>,
        _: &mut Cx<'_>,
    ) -> Result<(), Fault> {
        say("passive", i64::from(x.lost()), "")
    }
}

/// MAP-7, CTRL-2, TIME-3, END-4. The same passive input was held by
/// one member but absent when the other entered. Both see a later regain.
#[test]
fn members_remember_their_own_entry() {
    use crate::common::members::{MAP, Row};
    for regain in [false, true] {
        let mut w = Wiring::new();
        let route = w.node::<Play>(1, ());
        let number = w.node::<Play>(2, ());
        let x = w.node::<Play>(3, ());
        let d = w.node::<Row>((), (number,));
        let result = w.switch(SWITCH, route, |cases| {
            cases.case(1, |a| {
                let route = a.outer(route);
                let d = a.outer(d);
                let x = a.outer(x);
                let values = a.map(MAP, hgl_engine::Join::Inner, (d,), |m, (_,)| {
                    let route = m.outer(route);
                    let x = m.outer(x);
                    m.node::<PassiveStop>((), (x,));
                    m.node::<crate::nodes::Aside>(4, (route, x))
                });
                a.node::<branches::Total>((), (values,))
            });
        });
        w.result(result);
        let mut run = Run::start(w.plan());
        let (route, number, x) = (route.node(), number.node(), x.node());
        run.walk(
            10,
            &[route, number, x],
            &[(1, Write(1)), (2, Write(10)), (3, Write(7))],
        );
        run.walk(10, &[number, x], &[(2, Write(11)), (3, Lose)]);
        if regain {
            assert!(run.walk(10, &[x], &[(3, Write(8))]).is_empty());
            assert!(run.walk(10, &[x], &[(3, Lose)]).is_empty());
        }
        let mut reads = run.walk(10, &[route], &[(1, Write(1))]);
        reads.sort();
        let lost = "run 4 1 new - lost";
        assert_eq!(reads, [if regain { lost } else { "run 4 1 new -" }, lost]);
        run.0.stop().unwrap();
        let mut stops: Vec<_> = log()
            .into_iter()
            .filter(|s| s.starts_with("passive "))
            .collect();
        stops.sort();
        assert_eq!(
            stops,
            [if regain { "passive 1" } else { "passive 0" }, "passive 1"]
        );
    }
}

/// CTRL-2, END-4/5, TIME-3. A passive value can return and leave
/// without waking its reader before the next tick or stop.
#[test]
fn passive_loss_after_entry() {
    check_passive_loss(false, false);
    check_passive_loss(true, false);
}

/// TIME-3, END-4. A flip stops before the next walk of the old arm.
#[test]
fn passive_loss_on_flip() {
    check_passive_loss(false, true);
    check_passive_loss(true, true);
}

fn check_passive_loss(separate: bool, flip: bool) {
    let mut w = Wiring::new();
    let key = w.node::<Play>(1, ());
    let x = w.node::<Play>(2, ());
    let result = w.switch(SWITCH, key, |cases| {
        cases.case(1, |a| {
            let key = a.outer(key);
            let x = a.outer(x);
            a.node::<PassiveStop>((), (x,));
            a.node::<crate::nodes::Aside>(3, (key, x))
        });
        cases.default(|b| b.outer(key));
    });
    w.result(result);
    let mut run = Run::start(w.plan());
    let (key, x) = (key.node(), x.node());
    run.walk(10, &[x], &[(2, Write(7))]);
    run.walk(10, &[key, x], &[(1, Write(1)), (2, Lose)]);
    assert_eq!(run.walk(10, &[key], &[(1, Write(1))]), ["run 3 1 new -"]);
    assert!(run.walk(10, &[x], &[(2, Write(8))]).is_empty());
    let key_tick = (1, Write(if flip { 2 } else { 1 }));
    let events = if separate {
        assert!(run.walk(10, &[x], &[(2, Lose)]).is_empty());
        run.walk(10, &[key], &[key_tick])
    } else {
        run.walk(10, &[key, x], &[key_tick, (2, Lose)])
    };
    if flip {
        assert!(events.iter().any(|s| s == "passive 1"), "{events:?}");
    } else {
        assert_eq!(events, ["run 3 1 new - lost"]);
    }
    run.0.stop().unwrap();
    log();
}

/// CTRL-2, END-4. Two inputs can have identical loss stamps but differ in
/// whether the branch ever held them. A publication after entry counts too.
#[test]
fn stop_remembers_each_input() {
    for regain in [false, true] {
        let mut w = Wiring::new();
        let key = w.node::<Play>(1, ());
        let x = w.node::<Play>(2, ());
        let y = w.node::<Play>(3, ());
        let result = w.switch(SWITCH, key, |cases| {
            cases.case(1, |a| {
                let [x, y] = [x, y].map(|wire| {
                    let wire = a.outer(wire);
                    a.node::<LossAtStop>((), (wire,))
                });
                a.node::<Join>(4, (x, y))
            });
        });
        w.result(result);
        let mut run = Run::start(w.plan());
        let (key, x, y) = (key.node(), x.node(), y.node());
        run.walk(10, &[x, y], &[(2, Write(7)), (3, Write(8))]);
        run.walk(10, &[key, x], &[(1, Write(1)), (2, Lose)]);
        if regain {
            run.walk(10, &[x], &[(2, Write(9))]);
            run.walk(10, &[x], &[(2, Lose)]);
        }
        run.walk(10, &[y], &[(3, Lose)]);
        run.0.stop().unwrap();
        let mut losses: Vec<_> = log()
            .into_iter()
            .filter(|s| s.starts_with("lost "))
            .collect();
        losses.sort();
        assert_eq!(losses, [if regain { "lost 1" } else { "lost 0" }, "lost 1"]);
    }
}

fn map_with_stop_hooks(w: &mut Wiring) -> Wire<i64> {
    use crate::common::members::{
        Act::{Clear, Set},
        MAP, dict,
    };
    let side = w.replay(vec![
        (0, true),
        (1, false),
        (3, true),
        (5, false),
        (6, true),
    ]);
    let d = dict(
        w,
        vec![
            (0, vec![Set(1, 1), Set(2, 2)]),
            (2, vec![Clear, Set(3, 7)]),
            (4, vec![Clear]),
            (7, vec![Set(1, 9)]),
        ],
    );
    w.if_then(IF, side, |a| {
        let d = a.outer(d);
        let values = a.map(MAP, hgl_engine::Join::Inner, (d,), |m, (x,)| {
            m.node::<Pass>(5, (x,))
        });
        a.node::<branches::Total>((), (values,))
    })
}

/// CTRL-2, MAP-7. A restarted map sees only current keys, including
/// after all the keys disappeared during an earlier visit.
#[test]
fn map_restarts_with_changed_keys() {
    shows("3 - _ 7 0 - 0 9", map_with_stop_hooks);
}

/// CTRL-2, MAP-7. The old branch stops before gathering the new
/// dictionary entry. Its one live member sees it only in the stop hook.
#[test]
fn split_arrives_on_flip() {
    use crate::common::members::{
        Act::{Clear, Set},
        Finds, MAP, dict, said,
    };

    for (change, right_at_stop) in [(Clear, "-"), (Set(2, 7), "-"), (Set(1, 7), "7 0 ago new")] {
        let mut w = Wiring::new();
        let side = w.replay(vec![(0, true), (1, false)]);
        let left = dict(&mut w, vec![(0, vec![Set(1, 1)])]);
        let right = dict(&mut w, vec![(0, vec![Clear]), (1, vec![change])]);
        let result = w.if_then(IF, side, |a| {
            let left = a.outer(left);
            let right = a.outer(right);
            let values = a.map(MAP, hgl_engine::Join::Outer, (left, right), |m, (l, r)| {
                let key = m.key();
                m.node::<Finds>((), (key, l, r, key))
            });
            a.node::<branches::Total>((), (values,))
        });
        w.result(result);
        said();
        drive::<i64>(w, |_| {}, |_, _| {}).unwrap();
        assert_eq!(
            said(),
            [
                "run 1: 1 0 ago new, -, 1 0 ago new".to_owned(),
                format!("stop 1: 1 1 ago, {right_at_stop}, 1 1 ago"),
            ]
        );
    }
}

/// CTRL-2, ERR-8. Both members stop on a flip even if the first fails.
/// The failure still names the branch and the member that failed.
#[test]
fn map_stop_failure_on_flip() {
    let mut w = Wiring::new();
    let result = map_with_stop_hooks(&mut w);
    w.result(result);
    fail(&["stop 5"]);
    let failed = drive::<i64>(w, |_| {}, |_, _| {}).unwrap_err();
    fail(&[]);
    assert_eq!(failed.first.phase, Phase::Stop);
    let steps = &failed.first.path.steps;
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0].node, IF);
    assert_eq!(steps[1].node, crate::common::members::MAP);
    assert!(["1", "2"].contains(&&*steps[1].key));
    assert_eq!(log().iter().filter(|s| s.starts_with("stop 5 ")).count(), 2);
}

/// CTRL-2, CTRL-3, CTRL-6, CTRL-13. A dash is a loss, an underscore silence.
#[test]
fn scalar_samples_and_fresh_state() {
    shows("7 7 _ 8", |w| branches::shared(w, false));
    shows("7 _ 8", |w| branches::shared(w, true));
    shows("7 7", |w| branches::price(w, "7"));
    shows("7 8", |w| branches::price(w, "8"));
    shows("5 - _ 6", branches::gated);
    shows("7 9 8 10 11 7", branches::choose);
    shows("1 2 - _ 1", branches::counter);
    shows("_ 1 3 - 2", branches::in_branch);
}

/// CTRL-2, CTRL-6, CTRL-15. A text selects. Two texts with no case of their own
/// are two values, so the default starts fresh. One that repeats keeps it.
#[test]
fn a_text_selects() {
    let long = "a text that lies outside the value itself";
    shows("5 1 1 _", |w| {
        let texts = [(0, "buy"), (1, long), (2, "other"), (3, "other")];
        let side = w.replay(texts.map(|(at, text)| (at, Str::from(text))).to_vec());
        let x = row(w, "5");
        w.switch(SWITCH, side, |cases| {
            cases.case("buy".into(), |b| b.outer(x));
            cases.default(|b| {
                let x = b.outer(x);
                b.node::<crate::common::keyed::Counted>((), (x,))
            });
        })
    });
}

/// CTRL-13, ERR-4. A branch gives a text, and a failure in one names the text
/// that selected it.
#[test]
fn a_text_is_given_and_named() {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, Str::from("name")), (1, Str::from("fail"))]);
    let name = w.replay(vec![(0, Str::from("held"))]);
    let zero = row(&mut w, "0");
    let result = w.switch(SWITCH, side, |cases| {
        cases.case("name".into(), |b| b.outer(name));
        cases.default(|b| {
            let zero = b.outer(zero);
            b.node::<branches::Check>((), (zero,));
            b.outer(name)
        });
    });
    w.result(result);
    let mut seen = Vec::new();
    let failed = drive(
        w,
        |_| {},
        |_, text: In<'_, Str>| seen.push(text.value().cloned()),
    );
    assert!(seen == [Some(Str::from("held"))]);
    let steps = failed.unwrap_err().first.path.steps;
    assert_eq!(&*steps[0].key, "fail");
}

/// TIME-2 item 3, FN-3 item 5. What a branch takes and no node reads keeps its
/// producer, also through a selection inside. Its ticks
/// change no result.
#[test]
fn an_unread_argument_keeps_its_producer() {
    for nested in [false, true] {
        let mut w = Wiring::new();
        let side = w.replay(vec![(0, true)]);
        let x = row(&mut w, "7");
        let source = row(&mut w, "1 2");
        let unread = w.node::<Pass>(1, (source,));
        let result = w.if_then(IF, side, |a| {
            let (side, x, unread) = (a.outer(side), a.outer(x), a.outer(unread));
            if nested {
                a.if_then(IF, side, |b| {
                    b.outer(unread);
                    b.outer(x)
                })
            } else {
                x
            }
        });
        w.result(result);
        fail(&["run 1"]);
        let failed = drive::<i64>(w, |_| {}, |_, _| {}).unwrap_err();
        fail(&[]);
        log();
        assert_eq!(failed.first.at.line, 1, "nested {nested}");
        assert!(failed.first.path.steps.is_empty());
    }
    shows("7 _", |w| {
        let side = w.replay(vec![(0, true)]);
        let x = row(w, "7");
        let unread = row(w, "1 2");
        w.if_then(IF, side, |b| {
            b.outer(unread);
            b.outer(x)
        })
    });
}

/// TIME-2, FN-3, CTRL-14. A `var` that no branch reads before it has another value
/// keeps no producer. One that a branch reads or gives on does, also where only an
/// inner selection does so.
#[test]
fn a_held_wire_counts_where_it_is_read() {
    for (reads, runs) in [
        ("none", false),
        ("read", true),
        ("given", true),
        ("inner", true),
    ] {
        let mut w = Wiring::new();
        let side = w.replay(vec![(0, true)]);
        let x = row(&mut w, "7");
        let source = row(&mut w, "1");
        let old = w.node::<Pass>(1, (source,));
        let result = w.if_else(
            IF,
            side,
            |a| {
                let (side, x, old) = (a.outer(side), a.outer(x), a.held(old));
                match reads {
                    "read" => a.reads(old),
                    "given" => return old,
                    "inner" => {
                        a.if_then(IF, side, |b| {
                            let old = b.held(old);
                            b.reads(old);
                            b.outer(x)
                        });
                    }
                    _ => {}
                }
                x
            },
            |a| {
                a.held(old);
                a.outer(x)
            },
        );
        w.result(result);
        fail(&["run 1"]);
        let ended = drive::<i64>(w, |_| {}, |_, _| {});
        fail(&[]);
        log();
        assert_eq!(ended.is_err(), runs, "{reads}");
    }
}

/// CTRL-5, ERR-17, FN-3. Each branch that goes on has a copy of what follows the
/// selection. A failure there comes after one in the work of a later branch, and
/// one in the branch itself before. A failure leaves with its graph.
#[test]
fn what_follows_a_selection_fails_last() {
    let fault = |code| {
        let Place { file, .. } = SWITCH.at;
        Fault::new(code, Place { file, line: 1 })
    };
    for (follows, second, expected) in [
        (false, true, "first"),
        (true, true, "second"),
        (true, false, "first"),
    ] {
        let mut w = Wiring::new();
        let side = w.replay(vec![(0, true)]);
        w.if_else(
            IF,
            side,
            |b| {
                if follows {
                    b.continues(1);
                }
                b.fail(fault("first"));
                b.replay::<i64>(vec![])
            },
            |b| {
                if second {
                    b.fail(fault("second"));
                }
                b.replay(vec![])
            },
        );
        assert_eq!(w.failure().unwrap().code, expected);
    }
}

/// CTRL-5, FN-3, FN-9. Each branch that goes on has a copy of what follows the selection,
/// whose calls of the store are made once. A selection in it has copies of its own.
#[test]
fn what_follows_a_selection_acts_once() {
    fn count(w: &Wiring) -> i64 {
        let store = w.global_state();
        let seen = store.get::<i64>("seen", IF.at).unwrap();
        store.put("seen", seen + 1, IF.at).unwrap();
        seen
    }
    let mut w = Wiring::new();
    w.global_state().put("seen", 0_i64, IF.at).unwrap();
    let side = w.replay(vec![(0, true)]);
    let inner = |w: &mut Wiring| {
        assert!(w.continues(1));
        assert_eq!(count(w), 1);
        w.replay::<i64>(vec![])
    };
    let outer = |w: &mut Wiring| {
        let side = w.outer(side);
        assert!(w.continues(1));
        assert_eq!(count(w), 0);
        w.if_else(IF, side, inner, inner)
    };
    w.if_else(IF, side, outer, outer);
    assert_eq!(count(&w), 2);
}

/// CTRL-5, FN-3, ERR-17. In order, the work of every branch comes before what follows, which
/// the first has a copy of, also where a selection in a branch leads there. Each call is made
/// once. What follows a branch that fails is not wired.
#[test]
fn every_branch_comes_before_what_follows() {
    fn mark(w: &Wiring, digit: i64) {
        let store = w.global_state();
        let seen = store.get::<i64>("order", IF.at).unwrap();
        store.put("order", seen * 10 + digit, IF.at).unwrap();
    }
    for (fails, expected) in [(false, 123_456), (true, 12_345)] {
        let mut w = Wiring::new();
        w.global_state().put("order", 0_i64, IF.at).unwrap();
        let side = w.replay(vec![(0, true)]);
        let silent = |w: &mut Wiring| w.replay::<i64>(vec![]);
        // What follows the inner selection, and then the outer one.
        let inner = |w: &mut Wiring, digit| {
            mark(w, digit);
            if !w.continues(1) {
                return silent(w);
            }
            mark(w, 4);
            if w.continues(2) {
                mark(w, 6);
            }
            silent(w)
        };
        w.switch_in_order(IF, side, |cases| {
            cases.case(true, |w| {
                let side = w.outer(side);
                mark(w, 1);
                w.switch_in_order(IF, side, |cases| {
                    cases.case(true, |w| inner(w, 2));
                    cases.case(false, |w| inner(w, 3));
                })
            });
            cases.case(false, |w| {
                mark(w, 5);
                if fails {
                    w.fail(Fault::new("own", IF.at));
                    return silent(w);
                }
                if w.continues(1) {
                    mark(w, 6);
                }
                silent(w)
            });
        });
        assert_eq!(w.failure().map(|fault| fault.code), fails.then_some("own"));
        let order = w.global_state().get::<i64>("order", IF.at).unwrap();
        // The tail of the inner selection is work of its branch.
        assert_eq!(order, expected);
    }
}

/// CTRL-2, CTRL-13. The inner if loses its held true at 2us. At 3us
/// the counter starts fresh with the held input. The hgraph SDK gate
/// checks the same sequence separately (#3524).
#[test]
fn selector_returns() {
    shows("1 2 - 1", branches::returns);
}

/// CTRL-2, CAP-4. No cycle for the alarm of the old branch at 4.
#[test]
fn a_cancelled_alarm_does_not_wake_its_replacement() {
    let mut w = Wiring::new();
    let result = branches::cancelled(&mut w);
    w.result(result);
    let (cells, cycles) = ran::<i64>(w, None);
    assert_eq!(cycles, [0, 1, 2, 6]);
    assert_eq!(cells, ["0 3", "1 lost -", "2 3", "6 -1"]);
}

/// CTRL-2, MAP-7. The two instances can select independently.
#[test]
fn switch_in_each_member() {
    let mut w = Wiring::new();
    let result = branches::in_map(&mut w);
    w.result(result);
    let (cells, _) = ran::<Dict<i64, i64>>(w, None);
    assert_eq!(cells, ["0 {1: 1, 2: 7}", "1 {2: 1} -1", "2 {1: 8} -2"]);
}

/// CTRL-13. A branch that starts without a value loses the old result.
/// A repeat does not wake a reader again. Check f64 too.
#[test]
fn empty_on_entry() {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, true), (1, false), (2, false)]);
    let a = w.replay(vec![(0, 2.5)]);
    let b = w.replay(vec![(3, 2.5)]);
    let result = w.if_else(IF, side, |i| i.outer(a), |i| i.outer(b));
    w.result(result);
    let mut cells = Vec::new();
    drive(
        w,
        |_| {},
        |_, v: In<'_, f64>| cells.push((v.value().copied(), v.lost(), v.modified())),
    )
    .unwrap();
    assert_eq!(
        cells,
        [
            (Some(2.5), false, true),
            (None, true, false),
            (None, false, false),
            (Some(2.5), false, true)
        ]
    );
}

/// CTRL-6. Unmatched reports the host, after stopping the old child.
#[test]
fn unmatched() {
    let mut w = Wiring::new();
    let key = row(&mut w, "1 2");
    let result = w.switch(SWITCH, key, |cases| {
        cases.case(1, |b| {
            let input = b.outer(key);
            b.node::<Pass>(1, (input,))
        })
    });
    w.result(result);
    let failed = drive::<i64>(w, |_| {}, |_, _| {}).unwrap_err();
    assert_eq!(failed.first.code, "switch.unmatched");
    assert_eq!(failed.first.node, SWITCH);
    assert_eq!(failed.first.at, SWITCH.at);
    assert!(log().last().unwrap().starts_with("stop 1 "));
}

/// CTRL-6. Label equality is checked once in the wiring.
#[test]
#[should_panic(expected = "duplicate case")]
fn duplicate() {
    let mut w = Wiring::new();
    let key = row(&mut w, "1");
    w.switch(SWITCH, key, |cases| {
        cases.case(1, |b| b.outer(key));
        cases.case(1, |b| b.outer(key));
    });
}

/// CTRL-2. The old child stops before the next start. Even two
/// different unmatched values start fresh instances of the default.
#[test]
fn flips_run_the_hooks_in_order() {
    let mut w = Wiring::new();
    let key = w.node::<Play>(1, ());
    let x = w.node::<Play>(2, ());
    let result = w.switch(SWITCH, key, |cases| {
        cases.case(1, |b| {
            let x = b.outer(x);
            b.node::<Pass>(3, (x,))
        });
        cases.default(|b| {
            let x = b.outer(x);
            b.node::<Pass>(4, (x,))
        });
    });
    w.result(result);
    let mut run = Run::start(w.plan());
    let key = key.node();
    run.walk(10, &[key, x.node()], &[(1, Write(1)), (2, Write(7))]);
    assert_eq!(
        run.walk(11, &[key], &[(1, Write(2))]),
        [
            "stop 3 at 11, out 10",
            "init 4",
            "start 4 at 11",
            "run 4 7 new"
        ]
    );
    assert!(run.walk(12, &[key], &[(1, Write(2))]).is_empty());
    assert_eq!(
        run.walk(13, &[key], &[(1, Write(3))]),
        // The region holds no image. Rebuild even the default's plain values.
        [
            "stop 4 at 13, out 11",
            "init 4",
            "start 4 at 13",
            "run 4 7 new"
        ]
    );
    assert_eq!(run.walk(14, &[key], &[(1, Lose)]), ["stop 4 at 14, out 13"]);
    assert_eq!(run.result(), None);
    run.0.stop().unwrap();
}

/// FN-3, ERR-4. A sink keeps the unused result's host.
#[test]
fn unread_conditional() {
    let mut w = Wiring::new();
    branches::sink(&mut w);
    let tick = row(&mut w, "1 2");
    w.result(tick);
    let mut times = Vec::new();
    let failed = drive::<i64>(w, |t| times.push(t), |_, _| {}).unwrap_err();
    assert_eq!(times, [0, 1]);
    assert_eq!(failed.first.node.name, "Check");
    assert_eq!(failed.first.path.steps[0].node, IF);
}

/// ERR-8, ERR-17. The first failing stop is reported alongside a failed
/// start or walk. A failed flip stops the old child only once.
#[test]
fn child_failures_keep_their_phase_path_and_cleanup() {
    for (fault, phase) in [
        ("init 2", Phase::Init),
        ("start 2", Phase::Start),
        ("run 2", Phase::Run),
        ("stop 2", Phase::Stop),
    ] {
        let mut w = Wiring::new();
        let route = row(&mut w, "5 6");
        let result = w.switch(SWITCH, route, |cases| {
            cases.case(5, |b| {
                let x = b.outer(route);
                let x = b.node::<Pass>(1, (x,));
                b.node::<Pass>(2, (x,))
            });
            cases.default(|b| b.node::<Play>(3, ()));
        });
        w.result(result);
        fail(&[fault, "stop 1"]);
        let failed = drive::<i64>(w, |_| {}, |_, _| {}).unwrap_err();
        fail(&[]);
        assert_eq!((failed.first.phase, failed.first.at.line), (phase, 2));
        assert_eq!(failed.first.node.name, "Pass");
        assert_eq!(failed.first.path.to_string(), "`switch`[5]");
        let lines = log();
        assert!(!lines.iter().any(|s| s.starts_with("start 3")));
        if matches!(phase, Phase::Start | Phase::Run) {
            let stop = failed.stop.unwrap();
            assert_eq!((stop.phase, stop.at.line), (Phase::Stop, 1));
            assert_eq!(stop.path, failed.first.path);
        }
        let stops = lines.iter().filter(|s| s.starts_with("stop 1")).count();
        assert_eq!(stops, usize::from(phase != Phase::Init));
    }
}

/// CTRL-2, TIME-2. A second walk must distinguish an earlier sample
/// from a second publication and from a loss at the start time.
#[test]
fn further_walks_do_not_repeat_the_sample() {
    let mut w = Wiring::new();
    let key = w.node::<Play>(1, ());
    let x = w.node::<Play>(2, ());
    let result = w.switch(SWITCH, key, |cases| {
        cases.case(1, |b| b.outer(x));
        cases.default(|b| {
            let x = b.outer(x);
            b.node::<Pass>(3, (x,))
        });
    });
    let observed = w.node::<Pass>(4, (result,));
    w.result(observed);
    let mut run = Run::start(w.plan());
    let (k, x) = (key.node(), x.node());
    run.walk(10, &[k, x], &[(1, Write(1)), (2, Write(7))]);
    assert!(run.walk(10, &[k], &[(1, Write(1))]).is_empty());
    assert_eq!(run.walk(10, &[x], &[(2, Write(7))]), ["run 4 7 new"]);
    run.walk(10, &[k], &[(1, Write(2))]);
    assert!(run.walk(10, &[k], &[(1, Write(2))]).is_empty());
    assert_eq!(
        run.walk(10, &[x], &[(2, Lose)]),
        ["run 3 - lost", "run 4 - lost"]
    );
    assert_eq!(run.result(), None);
    run.0.stop().unwrap();
}

/// CTRL-2, CTRL-13. The unpaused public API agrees with the same model.
#[test]
fn random_branches() {
    super::run_model(0, branches::random);
}

/// CTRL-6, CTRL-15. A default between labels must not shift the
/// association between a label and its child plan.
#[test]
fn indexed_cases_keep_their_construction_order() {
    for ordered in [false, true] {
        let mut w = Wiring::new();
        let key = w.replay((0..=256).map(|n| (n, n)).collect());
        let values: Vec<_> = (0..=256).map(|n| w.replay(vec![(0, n)])).collect();
        let wire = |cases: &mut hgl_engine::Cases<'_, i64, Wire<i64>>| {
            for n in (0..256).rev() {
                if n == 128 {
                    cases.default(|b| b.outer(values[256]));
                }
                cases.case(n as i64, |b| b.outer(values[n]));
            }
        };
        let selected = if ordered {
            w.switch_in_order(SWITCH, key, wire)
        } else {
            w.switch(SWITCH, key, wire)
        };
        w.result(selected);
        let mut seen = Vec::new();
        drive::<i64>(w, |_| {}, |_, v| seen.push(*v.value().unwrap())).unwrap();
        assert_eq!(seen, (0..=256).collect::<Vec<_>>());
    }
}

/// CTRL-5, ERR-17. A nested branch of a later arm can do its own work.
/// Only the continuation of the outer selection has already failed.
#[test]
fn a_nested_branch_stops_at_the_failed_continuation() {
    let mut w = Wiring::new();
    let side = w.replay(vec![(0, true)]);
    let mut visited = false;
    w.if_else(
        IF,
        side,
        |b| {
            assert!(b.continues(1));
            b.fail(Fault::new("after", IF.at));
            b.replay::<i64>(vec![])
        },
        |b| {
            let inner = b.outer(side);
            b.if_then(IF, inner, |c| {
                visited = true;
                assert!(c.continues(1));
                assert!(!c.continues(2));
                c.replay(vec![])
            })
        },
    );
    assert!(visited);
    assert_eq!(w.failure().unwrap().code, "after");
}
