//! MESH-2, MESH-3, MESH-6 to MESH-8. Joined meshes in the graph of a run:
//! asks from outside, members that are clients of services, and `capture`.
//! A number below zero stands for the `err` of a circle.

use std::cell::Cell;
use std::sync::Arc;

use hgl_engine::mesh::{InstanceKey, Instances};
use hgl_engine::{
    Asks, CapturedError, Cx, Dict, Driver, FOREVER, Failure, Fault, Feed, In, Join, Next, NodeDesc,
    Out, Phase, Piece, Run, Set, Wire, Wiring, stored,
};

use crate::common::branches::{IF, Total};
use crate::common::members::Act::{Remove, Set as Put};
use crate::common::members::{Div, MAP, Pair, Row, Shown, desc, drive, gives, maybe, said, say};
use crate::common::refs::{keyed, row, shows};
use crate::common::{Alone, START};

const CAP: &NodeDesc = &desc("capture", 1);

fn id() -> InstanceKey {
    InstanceKey::default()
}

fn same(value: &i64) -> i64 {
    *value
}

fn error(key: &i64) -> i64 {
    -1 - key
}

/// Asks from outside, in the graph at hand.
fn ask(asks: Asks<'_, i64>, graph: &mut Wiring, key: Wire<i64>) -> Wire<i64> {
    asks.ask(graph, id(), key, same)
}

/// A second mesh, joined to that of [`id`].
fn book() -> InstanceKey {
    let mut all = Instances::new(1);
    let (price, _) = all.intern("price", "", (), "test").unwrap();
    assert_eq!(price, id());
    all.intern("book", "", (), "test").unwrap().0
}

node! {
    /// Tells of each tick of a price, also of a second one at one time.
    Told, 14, {}, (price: i64) -> (),
    |_own, _out, _cx| {
        say(i64::whole(price));
    }
    const SINK: bool = true;
}

node! {
    /// Ten times the key of the member. It tells when that starts and stops.
    Lives, 10, { key: i64 = 0 }, (key: i64) -> i64,
    |own, out, cx| {
        if let Some(&key) = key.value() {
            own.key = key;
            say(format!("start {key} at {}", cx.now() - START));
            out.write(key * 10);
        }
    }
    const SINK: bool = true;
    const STOPS: bool = true;
    fn stop(&mut self, _: &(), _: (In<'_, i64>,), _: In<'_, i64>, cx: &mut Cx<'_>) -> Result<(), Fault> {
        say(format!("stop {} at {}", self.key, cx.now() - START));
        Ok(())
    }
}

node! {
    /// `when { return price }`: it takes the plain value, and raises an `err`.
    Needed, 11, {}, (price: i64) -> i64,
    |_own, out, _cx| {
        if let Some(&price) = price.value() {
            if price < 0 {
                return Err(Fault::new("mesh.circle", Self::DESC.at));
            }
            out.write(price);
        }
    }
}

node! {
    /// A price that is based on another one, or on none.
    Based, 12, {}, (own: i64, base: i64, kept: i64) -> i64,
    |_own, out, _cx| {
        if let Some(own) = own.value() {
            if !base.valid() {
                out.write(*own);
            } else if let Some(kept) = kept.value() {
                out.write(own + kept);
            }
        }
    }
}

node! {
    /// Tells whether a service is asked for the key 3.
    Served, 13, {}, (keys: Set<i64>) -> (),
    |_own, _out, cx| {
        let asked = keys.value().is_some_and(|keys| keys.keys(cx.now()).contains(&3));
        say(format!("3 is {}asked for at {}", if asked { "" } else { "not " }, cx.now() - START));
    }
    const SINK: bool = true;
}

node! {
    /// Tells what it finds at a quote that wakes it not, as the clock ticks and
    /// as it stops.
    Quoted, 15, {}, (quote: i64, _clock: i64) -> i64,
    |_own, _out, _cx| {
        say(format!("{} lost {}", i64::whole(quote), quote.lost()));
    }
    const PASSIVE: u64 = 1;
    const STOPS: bool = true;
    fn stop(&mut self, _: &(), (quote, _): (In<'_, i64>, In<'_, i64>), _: In<'_, i64>, _: &mut Cx<'_>) -> Result<(), Fault> {
        say(format!("stop {} lost {}", i64::whole(quote), quote.lost()));
        Ok(())
    }
}

/// Only [`Lives`] in each member.
fn lives(
    w: &mut Wiring,
    askers: impl for<'s> FnOnce(&mut Wiring, Asks<'s, i64>) -> Wire<i64>,
) -> Wire<i64> {
    w.mesh(
        |_, _: &i64| 0,
        |all| {
            all.add(|w, key| w.node::<Lives>((), (key,)), error);
        },
        askers,
    )
}

/// The same, and the mesh [`book`], whose members ask in line for the keys of a
/// script. One outside asks for its member 0 as `zero` says.
fn read_by_book<R>(
    w: &mut Wiring,
    script: Vec<(i64, i64)>,
    zero: &str,
    askers: impl for<'s> FnOnce(&mut Wiring, Asks<'s, i64>) -> R,
) -> R {
    let (book, zero) = (book(), row(w, zero));
    w.mesh(
        move |mesh, _: &i64| usize::from(mesh != book),
        |all| {
            all.add(
                |w, _| {
                    let key = w.replay(script);
                    w.ask(id(), key, same)
                },
                error,
            );
            all.add(|w, key| w.node::<Lives>((), (key,)), error);
        },
        |w, asks| {
            // Nobody reads it, and it holds the member (MESH-3, condition 5).
            asks.ask(w, book, zero, same);
            askers(w, asks)
        },
    )
}

/// MESH-3. The first row of the table: a key without a member. And the last:
/// the last asker lets go.
#[test]
fn a_new_key_waits_for_a_cycle_and_so_does_a_release() {
    said();
    shows("_ 30 _ -", |w| {
        let key = row(w, "3 _ _ null");
        lives(w, |w, asks| ask(asks, w, key))
    });
    assert_eq!(said(), ["start 3 at 1", "stop 3 at 4"]);
}

/// MESH-3. The second row: the member lives for another asker, or for a
/// member. There is one tick, and none when the request arrives.
#[test]
fn a_member_that_lives_is_read_at_once() {
    said();
    shows("_ _ 30 _", |w| {
        let (first, late) = (row(w, "3 _ _ _ _"), row(w, "_ _ 3"));
        lives(w, |w, asks| {
            ask(asks, w, first);
            ask(asks, w, late)
        })
    });
    assert_eq!(said(), ["start 3 at 1", "stop 3 at 2"]);
    shows("_ _ 50 _", |w| {
        let late = row(w, "_ _ 5");
        read_by_book(w, vec![(0, 5)], "0", |w, asks| ask(asks, w, late))
    });
    assert_eq!(said().iter().filter(|s| s.starts_with("start")).count(), 1);
}

/// MESH-3. The third row. Nothing starts or stops for it.
#[test]
fn two_askers_exchange_their_keys() {
    for second in [false, true] {
        said();
        let expected = if second { "_ 20 10" } else { "_ 10 20" };
        shows(expected, |w| {
            let (a, b) = (row(w, "1 _ 2"), row(w, "2 _ 1"));
            lives(w, |w, asks| {
                let (a, b) = (ask(asks, w, a), ask(asks, w, b));
                if second { b } else { a }
            })
        });
        let mut told = said();
        told.sort_unstable();
        assert_eq!(
            told,
            ["start 1 at 1", "start 2 at 1", "stop 1 at 2", "stop 2 at 2"]
        );
    }
}

/// MESH-3, MESH-4. The fourth row: the last reader inside lets go in the cycle
/// in which one outside asks. The request is still on its way, so the member
/// that comes is a new one.
#[test]
fn the_last_reader_inside_lets_go_as_one_outside_asks() {
    said();
    shows("_ _ _ _ 50", |w| {
        let late = row(w, "_ _ _ 5");
        read_by_book(w, vec![(0, 5), (2, 6)], "0", |w, asks| ask(asks, w, late))
    });
    let told = said();
    assert_eq!(
        told[..4],
        [
            "start 5 at 1",
            "start 6 at 3",
            "stop 5 at 3",
            "start 5 at 4"
        ]
    );
}

/// MESH-4. One cycle earlier the request arrives as that reader lets go, and
/// the member stays.
#[test]
fn a_request_that_arrives_in_time_keeps_the_member() {
    said();
    shows("_ _ 50 _", |w| {
        let late = row(w, "_ _ 5");
        read_by_book(w, vec![(0, 5), (2, 6)], "0", |w, asks| ask(asks, w, late))
    });
    let told = said();
    assert_eq!(told[..2], ["start 5 at 1", "start 6 at 3"]);
    assert_eq!(told.iter().filter(|s| s.starts_with("stop 5")).count(), 1);
}

/// MESH-2, MESH-3. Clients in a `map`, in a branch and in a `capture` share
/// one member with a member of another mesh that asks in line. The part fails
/// in 5, and the member lives until the last of the four lets go. Nobody reads
/// three of these asks (condition 5).
#[test]
fn askers_everywhere_share_one_member() {
    said();
    let mut w = Wiring::new();
    let who = keyed(&mut w, &[&[Put(1, 5)], &[], &[], &[Remove(1)]]);
    let side = w.replay(vec![(0, true), (4, false)]);
    let five = row(&mut w, "5");
    let fault = row(&mut w, "1 _ _ _ _ -1");
    let made = read_by_book(&mut w, vec![(0, 5)], "0 _ _ _ _ _ null", |w, asks| {
        w.if_then(IF, side, |b| {
            let five = b.outer(five);
            ask(asks.in_member(b), b, five)
        });
        w.capture(CAP, |p| {
            let (five, fault) = (p.outer(five), p.outer(fault));
            ask(asks.in_member(p), p, five);
            p.node::<Needed>((), (fault,))
        });
        w.map(MAP, Join::Inner, (who,), |m, (key,)| {
            ask(asks.in_member(m), m, key)
        })
    });
    w.result(made);
    let mut first = Vec::new();
    drive(
        w,
        |_| {},
        |time, prices: In<'_, Dict<i64, i64>>| {
            if let Some(price) = prices.get(1).and_then(|price| price.value()) {
                first.push((time, *price));
            }
        },
    )
    .unwrap();
    assert_eq!(first, [(1, 50)]);
    assert_eq!(said(), ["start 5 at 1", "stop 5 at 7"]);
}

/// MAP-7, MESH-3. A member of a `map` that comes, goes or changes its key.
#[test]
fn a_map_follows_the_members_that_its_entries_name() {
    let mut w = Wiring::new();
    let who = keyed(
        &mut w,
        &[
            &[Put(1, 1), Put(2, 2)],
            &[],
            &[Put(1, 2), Put(3, 1)],
            &[Remove(2), Put(3, 7)],
        ],
    );
    let made = w.mesh(
        |_, _: &i64| 0,
        |all| {
            all.add(|w, key| w.node::<Lives>((), (key,)), error);
        },
        |w, asks| {
            w.map(MAP, Join::Inner, (who,), |m, (key,)| {
                let price = ask(asks.in_member(m), m, key);
                m.node::<Pair>((), (key, price))
            })
        },
    );
    w.result(made);
    let mut seen = Vec::new();
    drive(
        w,
        |_| {},
        |time, prices: In<'_, Dict<i64, i64>>| {
            let price = |key| prices.get(key).and_then(|price| price.value()).copied();
            seen.push((time, [1, 2, 3].map(price)));
        },
    )
    .unwrap();
    assert_eq!(
        seen,
        [
            (0, [None; 3]),
            (1, [Some(110), Some(220), None]),
            (2, [Some(220), Some(220), Some(110)]),
            // `Pair` keeps what it gave while the price of 7 has no value.
            (3, [Some(220), None, Some(110)]),
            (4, [Some(220), None, Some(770)]),
        ]
    );
    said();
}

/// MESH-2, condition 3. A `feed` reaches a member in its cycle, and a later
/// member samples it.
#[test]
fn members_read_a_feed() {
    for (key, expected) in [("1", "_ 107 _ 109"), ("_ _ 2 _", "_ _ _ 209")] {
        shows(expected, |w| {
            let feed = Feed::post(row(w, "7 _ _ 9"));
            let key = row(w, key);
            w.mesh(
                |_, _: &i64| 0,
                |all| {
                    all.add(
                        |w, key| {
                            let rate = feed.in_member(w).read();
                            w.node::<Pair>((), (key, rate))
                        },
                        error,
                    );
                },
                |w, asks| ask(asks, w, key),
            )
        });
    }
}

/// MESH-2, condition 3, SVC-9. A member is a client from its start to its
/// stop, and the host has its turn before the keys are gathered (MESH-8).
#[test]
fn a_member_is_a_client_of_a_subscribe() {
    said();
    shows("_ 30 31 _ -", |w| {
        let quotes = keyed(
            w,
            &[&[Put(3, 30), Put(4, 40)], &[Put(4, 41)], &[Put(3, 31)]],
        );
        let key = row(w, "3 _ _ _ null");
        let (price, keys) = w.subscription(quotes, |w, quote| {
            w.mesh(
                |_, _: &i64| 0,
                |all| {
                    all.add(|w, key| quote.in_member(w).call(w, key), error);
                },
                |w, asks| ask(asks, w, key),
            )
        });
        w.node::<Served>((), (keys,));
        price
    });
    assert_eq!(
        said(),
        [
            "3 is not asked for at 0",
            "3 is asked for at 1",
            "3 is not asked for at 5",
        ]
    );
}

/// The same in a `map` in the member. A quote wakes the entry that selects it.
#[test]
fn an_entry_in_a_member_is_a_client_too() {
    shows("_ 50 51 _", |w| {
        let quotes = keyed(
            w,
            &[&[Put(2, 20), Put(3, 30)], &[], &[Put(2, 21)], &[Put(9, 1)]],
        );
        let key = row(w, "23");
        let (price, _) = w.subscription(quotes, |w, quote| {
            w.mesh(
                |_, _: &i64| 0,
                |all| {
                    all.add(
                        |w, key| {
                            let quote = quote.in_member(w);
                            let legs = w.node::<Row>((), (key,));
                            let quotes = w.map(MAP, Join::Inner, (legs,), |m, (leg,)| {
                                quote.in_member(m).call(m, leg)
                            });
                            w.node::<Total>((), (quotes,))
                        },
                        error,
                    );
                },
                |w, asks| ask(asks, w, key),
            )
        });
        price
    });
}

/// `steady` of MESH-6, with the services as dictionaries. A base that is not
/// there is `""`.
fn steady(w: &mut Wiring, asked: i64, others: &[i64]) -> Wire<i64> {
    let base = keyed(
        w,
        &[&[Put(2, 1)], &[], &[], &[Put(1, 2)], &[], &[], &[Put(2, 1)]],
    );
    let own = keyed(w, &[&[Put(1, 1), Put(2, 10)]]);
    let asked = w.replay(vec![(0, asked)]);
    let others: Vec<_> = others.iter().map(|key| w.replay(vec![(0, *key)])).collect();
    let ((price, _), _) = w.subscription(base, |w, base_of| {
        w.subscription(own, |w, own_of| {
            w.mesh(
                |_, _: &i64| 0,
                |all| {
                    all.add(
                        |w, key| {
                            w.node::<Lives>((), (key,));
                            let own = own_of.in_member(w).call(w, key);
                            let base = base_of.in_member(w).call(w, key);
                            let kept = w.capture(CAP, |p| {
                                let base = p.outer(base);
                                let price = p.ask(id(), base, same);
                                p.node::<Needed>((), (price,))
                            });
                            w.node::<Based>((), (own, base, kept.value))
                        },
                        error,
                    );
                },
                |w, asks| {
                    for key in others {
                        ask(asks, w, key);
                    }
                    ask(asks, w, asked)
                },
            )
        })
    });
    price
}

/// MESH-6, condition 6, its example. In 3 each reads the other, and both parts
/// fail. The member 1 stops, as only the part of 2 had asked for it. In 4 the
/// member 2 is on no circle. In 6 its base ticks, so a new part asks for 1
/// again, and that closes the circle again.
#[test]
fn a_capture_breaks_the_circle_that_it_reads() {
    said();
    shows("_ 11 _ -3 11 _ -3 11", |w| steady(w, 2, &[]));
    assert_eq!(
        said(),
        [
            "start 2 at 1",
            "start 1 at 1",
            "stop 1 at 3",
            "start 1 at 6",
            "stop 1 at 6",
            "stop 2 at 7",
        ]
    );
}

/// The same where both are asked for. Whichever part fails first, both members
/// give the `err` in that cycle. Later 1 asks for nobody, so 2 has a price.
#[test]
fn both_members_of_a_broken_circle_give_the_err_once() {
    shows("_ 11 _ -3 11 _ 11", |w| steady(w, 2, &[1]));
    shows("_ 1 _ -2 1 _ _", |w| steady(w, 1, &[2]));
    said();
}

/// MESH-6. Another ask closes the same circle and is not captured. The cycle
/// that follows finds it closed still, so nothing ticks and it is the last.
#[test]
fn a_circle_with_another_way_round_stays() {
    shows("_ -1 _", |w| {
        let key = row(w, "0");
        w.mesh(
            |_, key: &i64| usize::from(*key != 0),
            |all| {
                all.add(
                    |w, _| {
                        let next = w.replay(vec![(0, 1)]);
                        let kept = w.capture(CAP, |p| {
                            let next = p.outer(next);
                            let price = p.ask(id(), next, same);
                            p.node::<Needed>((), (price,))
                        });
                        let price = w.ask(id(), next, same);
                        w.node::<Based>((), (price, next, kept.value))
                    },
                    error,
                );
                all.add(
                    |w, _| {
                        let next = w.replay(vec![(0, 0)]);
                        w.ask(id(), next, same)
                    },
                    error,
                );
            },
            |w, asks| ask(asks, w, key),
        )
    });
}

/// MESH-7, condition 3, ERR-8. The part of the asker fails, and its ask goes
/// with it. The member did not fail: it stops as nobody holds it. A tick of
/// the mesh starts no new part, and a new key does.
#[test]
fn a_capture_around_an_ask_from_outside_holds_the_asker_alone() {
    said();
    let mut w = Wiring::new();
    let key = row(&mut w, "0 _ _ 1");
    let part = w.mesh(
        |_, _: &i64| 0,
        |all| {
            all.add(|w, key| w.node::<Lives>((), (key,)), error);
        },
        |w, asks| {
            w.capture(CAP, |p| {
                let key = p.outer(key);
                let price = ask(asks.in_member(p), p, key);
                p.node::<Div>((), (price,))
            })
        },
    );
    w.result(part.error);
    let mut failed = Vec::new();
    drive(
        w,
        |_| {},
        |time, error: In<'_, CapturedError>| {
            if error.modified() {
                failed.push((time, error.value().unwrap().failure.path.steps.len()));
            }
        },
    )
    .unwrap();
    assert_eq!(failed, [(1, 0)]);
    assert_eq!(
        said(),
        [
            "start 0 at 1",
            "div 0",
            "stop 0 at 2",
            "start 1 at 4",
            "div 10",
            "stop 1 at 4",
        ]
    );
}

/// MESH-7, conditions 2 and 3. A failure in the member that is asked for ends
/// the run, though the ask stands in a `capture`. The asker waits then, and
/// each member stops once.
#[test]
fn a_failure_in_a_member_passes_the_capture_of_its_asker() {
    said();
    let mut w = Wiring::new();
    let key = row(&mut w, "7");
    let price = w.mesh(
        |_, key: &i64| usize::from(*key != 7),
        |all| {
            all.add(
                |w, key| {
                    w.node::<Lives>((), (key,));
                    let next = w.replay(vec![(0, 0)]);
                    let part = w.capture(CAP, |p| {
                        let next = p.outer(next);
                        let price = p.ask(id(), next, same);
                        p.node::<Needed>((), (price,))
                    });
                    w.node::<Pair>((), (part.value, part.value))
                },
                error,
            );
            all.add(
                |w, key| {
                    let price = w.node::<Lives>((), (key,));
                    w.node::<Div>((), (price,))
                },
                error,
            );
        },
        |w, asks| ask(asks, w, key),
    );
    w.result(price);
    let failed = drive(w, |_| {}, |_, _: In<'_, i64>| {}).unwrap_err();
    assert_eq!(failed.first.code, "numeric.division_by_zero");
    assert_eq!(failed.first.path.to_string(), "`mesh`[0]");
    assert_eq!(failed.stop, None);
    let mut told = said();
    told.sort_unstable();
    assert_eq!(
        told,
        [
            "div 0",
            "start 0 at 1",
            "start 7 at 1",
            "stop 0 at 1",
            "stop 7 at 1",
        ]
    );
}

/// ERR-8, MESH-7, condition 2. A `capture` in the member holds its own failure,
/// and the readers go on with what `.value` held.
#[test]
fn a_capture_in_a_member_keeps_the_last_value() {
    said();
    shows("_ 3 _ _ 2", |w| {
        let feed = Feed::post(maybe(w, vec![(0, Some(4)), (2, Some(0)), (4, Some(6))]));
        let key = row(w, "1");
        w.mesh(
            |_, _: &i64| 0,
            |all| {
                all.add(
                    |w, _| {
                        let lots = feed.in_member(w).read();
                        w.capture(CAP, |p| {
                            let lots = p.outer(lots);
                            p.node::<Div>((), (lots,))
                        })
                        .value
                    },
                    error,
                );
            },
            |w, asks| ask(asks, w, key),
        )
    });
    assert_eq!(said(), ["div 4", "div 0", "div 6"]);
}

/// MESH-8. Between two meshes that are not joined, one has its turn after the
/// other. What one who asks the first reads can be the key for the second, and
/// that takes another cycle.
#[test]
fn a_key_from_one_mesh_asks_another() {
    let mut w = Wiring::new();
    let key = row(&mut w, "3");
    let first = lives(&mut w, |w, asks| ask(asks, w, key));
    let second = lives(&mut w, |w, asks| ask(asks, w, first));
    w.result(second);
    gives::<i64>(w, &["2 300"]);
    said();
}

/// Members that give a value of their own, and ask for a member in a `capture`
/// that fails on the `err` of a circle. `own` gives that value and the key.
fn with_kept(
    w: &mut Wiring,
    asked: Wire<i64>,
    own: impl FnOnce(&mut Wiring, Wire<i64>) -> (Wire<i64>, Wire<i64>),
) -> Wire<i64> {
    w.mesh(
        |_, _: &i64| 0,
        |all| {
            all.add(
                |w, key| {
                    let (own, target) = own(w, key);
                    let none = w.replay(vec![]);
                    let kept = w.capture(CAP, |p| {
                        let target = p.outer(target);
                        let price = p.ask(id(), target, same);
                        p.node::<Needed>((), (price,))
                    });
                    w.node::<Based>((), (own, none, kept.value))
                },
                error,
            );
        },
        |w, asks| ask(asks, w, asked),
    )
}

/// MESH-6, condition 6. The part of 2 asks for 2 itself. The part of 1 reads the
/// `err` of 2 and fails too, so 2 stops and nobody of the circle is left. The
/// cycle one step later comes all the same.
#[test]
fn a_broken_circle_makes_a_cycle_though_none_of_it_is_left() {
    said();
    let mut w = Wiring::new();
    let key = row(&mut w, "1");
    let price = with_kept(&mut w, key, |w, key| {
        let own = w.node::<Lives>((), (key,));
        (own, w.replay(vec![(0, 2)]))
    });
    w.result(price);
    let mut cycles = Vec::new();
    drive(
        w,
        |_| {},
        |time, price: In<'_, i64>| cycles.push((time, price.modified(), price.value().copied())),
    )
    .unwrap();
    assert_eq!(
        cycles,
        [(0, false, None), (1, true, Some(10)), (2, false, Some(10))]
    );
    assert_eq!(
        said(),
        ["start 1 at 1", "start 2 at 1", "stop 2 at 1", "stop 1 at 2"]
    );
}

/// TIME-2, TIME-3. The graph is walked again at one time. A second tick of a
/// `feed` reaches the member, one that reads it in line, and both who ask, once
/// each. So does the first one, where only the second walk brings it.
#[test]
fn a_mesh_has_a_turn_in_each_walk_that_reaches_it() {
    let mut w = Wiring::new();
    let who = keyed(&mut w, &[&[Put(1, 3)]]);
    let zero = row(&mut w, "0");
    let quote = row(&mut w, "10 20 30 40");
    let feed = Feed::post(quote);
    let price = w.mesh(
        |_, key: &i64| usize::from(*key != 0),
        |all| {
            all.add(
                |w, _| {
                    let key = w.replay(vec![(0, 3)]);
                    w.ask(id(), key, same)
                },
                error,
            );
            all.add(
                |w, key| {
                    let quote = feed.in_member(w).read();
                    w.node::<Pair>((), (key, quote))
                },
                error,
            );
        },
        |w, asks| {
            w.map(MAP, Join::Inner, (who,), |m, (key,)| {
                let price = ask(asks.in_member(m), m, key);
                m.node::<Told>((), (price,));
                price
            });
            let price = ask(asks, w, zero);
            w.node::<Told>((), (price,));
            price
        },
    );
    w.result(price);
    let mut run = Alone::start(&Arc::new(w.plan()), 9).unwrap();
    run.wake(who.node());
    run.wake(zero.node());
    run.cycle(9).unwrap();
    said();
    let mut step = |now, tick: bool, expected: &[&str]| {
        if tick {
            run.wake(quote.node());
        }
        run.cycle(now).unwrap();
        assert_eq!(said(), expected, "at {now}");
    };
    step(10, true, &["310", "310"]);
    step(10, true, &["320", "320"]);
    step(11, false, &[]);
    step(11, true, &["330", "330"]);
    step(12, true, &["340", "340"]);
    step(12, false, &[]);
    run.stop().unwrap();
}

/// CTRL-2, END-4. The member starts in the first walk at 10. It lost what it had
/// there, and not a value that went before it came: neither in a further walk
/// at that time nor as it stops.
#[test]
fn a_member_loses_only_what_it_had() {
    type Steps = &'static [(bool, bool)];
    let cases: [(&str, bool, Steps, &[&str]); 3] = [
        // The loss is in the walk that starts it.
        (
            "1 null",
            true,
            &[(true, true), (false, true)],
            &["- lost false", "- lost false", "stop - lost false"],
        ),
        // It is in the next one.
        (
            "1 null",
            true,
            &[(false, true), (true, true)],
            &["1 lost false", "- lost true", "stop - lost true"],
        ),
        // The value comes and goes in two walks that do not wake the reader.
        (
            "1 null",
            false,
            &[(false, true), (true, false), (true, false), (false, true)],
            &["- lost false", "- lost true", "stop - lost true"],
        ),
    ];
    for (quotes, before, walks, expected) in cases {
        let mut w = Wiring::new();
        let key = row(&mut w, "1");
        let quote = row(&mut w, quotes);
        let clock = row(&mut w, "1 2");
        let (feed, time) = (Feed::post(quote), Feed::post(clock));
        let price = w.mesh(
            |_, _: &i64| 0,
            |all| {
                all.add(
                    |w, _| {
                        let (quote, clock) = (feed.in_member(w).read(), time.in_member(w).read());
                        w.node::<Quoted>((), (quote, clock))
                    },
                    error,
                );
            },
            |w, asks| ask(asks, w, key),
        );
        w.result(price);
        let mut run = Alone::start(&Arc::new(w.plan()), 9).unwrap();
        run.wake(key.node());
        if before {
            run.wake(quote.node());
        }
        run.cycle(9).unwrap();
        said();
        for &(quoted, ticks) in walks {
            if quoted {
                run.wake(quote.node());
            }
            if ticks {
                run.wake(clock.node());
            }
            run.cycle(10).unwrap();
        }
        run.stop().unwrap();
        assert_eq!(said(), expected);
    }
}

/// MESH-6, condition 6, TIME-2. A further walk in the cycle that closes the
/// circle leaves the `err`. The next cycle shows what the graph gives.
#[test]
fn a_further_walk_mends_no_broken_circle() {
    let mut w = Wiring::new();
    let key = row(&mut w, "1");
    let quote = row(&mut w, "10 20 30");
    let feed = Feed::post(quote);
    let price = with_kept(&mut w, key, |w, key| (feed.in_member(w).read(), key));
    w.node::<Told>((), (price,));
    w.result(price);
    let mut run = Alone::start(&Arc::new(w.plan()), 9).unwrap();
    run.wake(key.node());
    run.cycle(9).unwrap();
    said();
    let steps: [(i64, &[&str]); 3] = [(10, &["-2"]), (10, &[]), (11, &["30"])];
    for (now, expected) in steps {
        run.wake(quote.node());
        run.cycle(now).unwrap();
        assert_eq!(said(), expected, "at {now}");
    }
    run.stop().unwrap();
}

/// Panics as it is dropped, where it says so.
#[derive(Default)]
pub struct Brittle(bool);
impl Drop for Brittle {
    fn drop(&mut self) {
        // A second panic, as a test fails, would end the process.
        assert!(!self.0 || std::thread::panicking(), "a brittle drop");
    }
}

stored! {
    /// What a member of the mesh below gives, and what it shows on a circle.
    #[derive(Default)]
    pub struct Held { key: i64, brittle: Box<Brittle> }
}

thread_local! {
    /// How many [`Ends`] stopped, and whether the first leaves a frame that panics as it is
    /// dropped.
    static ENDED: Cell<(u32, bool)> = const { Cell::new((0, false)) };
}

node! {
    /// The first `stop` goes well, and each one after it fails, whatever the order of the
    /// members.
    Ends, 16, { key: i64 = 0, brittle: Box<Brittle> = Box::default() }, (key: i64, _price: i64) -> Held,
    |own, out, _cx| {
        if let Some(&key) = key.value() {
            own.key = key;
            out.write(Held { key, brittle: Box::default() });
        }
    }
    const STOPS: bool = true;
    fn stop(&mut self, _: &(), _: (In<'_, i64>, In<'_, i64>), _: In<'_, Held>, _: &mut Cx<'_>) -> Result<(), Fault> {
        say(format!("`mesh`[{}]", self.key));
        let (before, frame) = ENDED.get();
        ENDED.set((before + 1, frame));
        if before > 0 {
            return Err(Fault::new("test.stop", Self::DESC.at));
        }
        self.brittle.0 = frame;
        Ok(())
    }
}

/// CRUN-6, ERR-17.6. The member that stops first does so well, and then the drop of its
/// circle or of its frame panics. The `stop` of the other member fails after it, and both
/// are reported. The order of the members is not promised.
#[test]
fn a_stop_that_fails_after_a_panicking_cleanup_is_reported() {
    for frame in [false, true] {
        said();
        ENDED.set((0, frame));
        let mut w = Wiring::new();
        let keys = [1, 2].map(|key| w.replay(vec![(0, key)]));
        let held = |held: &Held| held.key;
        let circle = |key: &i64| Held {
            key: error(key),
            brittle: Box::new(Brittle(true)),
        };
        let [a, b] = w.mesh(
            move |_, _: &i64| usize::from(frame),
            |all| {
                // Each member asks for itself.
                all.add(
                    |w, key| {
                        let price = w.ask(id(), key, held);
                        w.node::<Ends>((), (key, price))
                    },
                    circle,
                );
                // None does, so there is no circle.
                all.add(|w, key| w.node::<Ends>((), (key, key)), circle);
            },
            |w, asks| keys.map(|key| asks.ask(w, id(), key, held)),
        );
        let pair = w.node::<Pair>((), (a, b));
        w.result(pair);
        let mut run = Run::start(&Arc::new(w.plan()), START, FOREVER).expect("it starts");
        while let Next::Cycle(now) = run.next(Driver::Simulation) {
            run.cycle(now).expect("no node fails");
        }
        let failed = run.finish().expect_err("two members fail");
        let stopped = said();
        assert_eq!(stopped.len(), 2);

        let panic = failed.first;
        assert_eq!((panic.code, panic.phase), (Failure::PANIC, Phase::Stop));
        assert_eq!(panic.panic.as_deref(), Some("a brittle drop"));
        assert_eq!(panic.path.to_string(), stopped[0]);
        let stop = failed.stop.expect("the other member failed too");
        assert_eq!((stop.code, stop.phase), ("test.stop", Phase::Stop));
        assert_eq!(stop.path.to_string(), stopped[1]);
    }
}
