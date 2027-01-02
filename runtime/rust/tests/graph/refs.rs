//! Graphs whose nodes give references (TIME-10, END-10).

use crate::common::refs::CASES;
use crate::common::refs_model::random_refs;
use crate::common::refs_ways::{comes_back_with_another_key, leaves_without_a_value, random_ways};

#[test]
fn the_cases_give_their_rows() {
    crate::run_cases(&CASES);
}

#[test]
fn random_references_agree_with_the_model_0() {
    crate::run_model(0, random_refs);
}

#[test]
fn random_references_agree_with_the_model_1() {
    crate::run_model(1, random_refs);
}

#[test]
fn random_references_agree_with_the_model_2() {
    crate::run_model(2, random_refs);
}

#[test]
fn random_references_agree_with_the_model_3() {
    crate::run_model(3, random_refs);
}

#[test]
fn an_entry_that_leaves_without_a_value_is_heard_of_everywhere() {
    leaves_without_a_value();
}

#[test]
fn an_entry_that_comes_back_with_another_key_is_a_new_one_everywhere() {
    comes_back_with_another_key();
}

#[test]
fn every_way_to_a_dictionary_tells_the_same() {
    let (seeds, steps) = if cfg!(miri) { (1, 6) } else { (20, 1000) };
    (0..seeds).for_each(|seed| random_ways(seed, steps));
}

/// END-10, TIME-10, FN-16. Both candidates lead to the same value at the
/// switch. Only the split port follows a later occupant of the key.
fn switch_split_and_entry(flag: &str, returns: bool) {
    use crate::common::members::Act::{Remove, Set};
    use crate::common::members::{OUTER, Shown, drive};
    use crate::common::refs::{CountWakes, Pick, Relay, Sample, keyed, row};
    use hgl_engine::{Dict, In, Join, Wiring};

    #[derive(Debug)]
    enum Reader {
        Direct,
        Relayed,
        Sampled,
        Wakes,
    }
    use Reader::*;
    for reader in [Direct, Relayed, Sampled, Wakes] {
        let mut graph = Wiring::new();
        let d = keyed(
            &mut graph,
            &[&[Set(1, 100)], &[], &[Remove(1)], &[Set(1, 999)]],
        );
        let b = keyed(&mut graph, &[&[Set(1, 1)]]);
        let flag = row(&mut graph, flag);
        let take = row(&mut graph, "_ 1");
        let made = graph.map(OUTER, Join::Outer, (d, b), |outer, (split, one)| {
            let whole = outer.outer_dict(d);
            let entry = outer.select(whole, one);
            let flag = outer.outer(flag);
            let picked = outer.node::<Pick>((), (flag, entry, split));
            let followed = outer.follow(picked);
            match reader {
                Direct => followed,
                Relayed => {
                    let relay = outer.node::<Relay>((), (followed,));
                    outer.follow(relay)
                }
                Sampled => {
                    let take = outer.outer(take);
                    let sample = outer.node::<Sample>((), (take, followed));
                    outer.follow(sample)
                }
                Wakes => outer.node::<CountWakes>((), (followed,)),
            }
        });
        graph.result(made);
        let mut seen = Vec::new();
        drive(
            graph,
            |_| {},
            |_, result: In<'_, Dict<i64, i64>>| {
                seen.push(Dict::whole(result));
            },
        )
        .unwrap();
        let last = if returns { "{1: 999}" } else { "{1: -}" };
        let expected = match reader {
            Direct | Relayed => ["{1: 100}", "{1: 100}", "{1: -}", last],
            Sampled => ["{1: -}", "{1: 100}", "{1: -}", last],
            Wakes => ["{1: 1}", "{1: 2}", "{1: 2}", "{1: 2}"],
        };
        assert_eq!(seen, expected, "{reader:?}");
    }
}

#[test]
fn a_split_switched_to_an_entry_expires() {
    switch_split_and_entry("1 0", false);
}

#[test]
fn an_entry_switched_to_a_split_follows_the_next_occupant() {
    switch_split_and_entry("0 1", true);
}

/// TIME-10, FN-16, CTRL-2. `outer` brings in a value, and for a `ref` parameter what it is
/// a reference to: in a branch, in one inside another, and in a step of a `reduce`. What
/// follows the value there hears of its ticks as before.
mod brought_in {
    use crate::common::members::Act::Set;
    use crate::common::members::{desc, dict};
    use crate::common::reduce::REDUCE;
    use crate::common::refs::{CountWakes, Item, Pick, Relay, keyed, row, shows};
    use hgl_engine::{Cx, Fault, Named, NodeDesc, Out, Piece, Wire, Wiring, stored};

    const IF: &NodeDesc = &desc("if", 63);

    /// What `inside` gives in `depth` branches, one in the other, that are always taken.
    fn within(
        wiring: &mut Wiring,
        depth: usize,
        on: Wire<bool>,
        target: Wire<i64>,
        inside: fn(&mut Wiring, Wire<i64>) -> Wire<i64>,
    ) -> Wire<i64> {
        if depth == 0 {
            return inside(wiring, target);
        }
        wiring.if_then(IF, on, |branch| {
            let (on, target) = (branch.outer(on), branch.outer(target));
            within(branch, depth - 1, on, target, inside)
        })
    }

    #[test]
    fn a_branch_keeps_the_reference() {
        type Inside = fn(&mut Wiring, Wire<i64>) -> Wire<i64>;
        let rows: [(&str, Inside); 3] = [
            // `x` ticks at 1, and is named again at 2.
            ("1 _ _ 2 _", |w, target| w.node::<CountWakes>((), (target,))),
            ("5 6 _ 9 10", |w, target| w.node::<Item>((), (target,))),
            ("5 6 _ 9 10", |w, target| {
                let relay = w.node::<Relay>((), (target,));
                w.follow(relay)
            }),
        ];
        for (expected, inside) in rows {
            for depth in 0..4 {
                shows(expected, |wiring| {
                    let on = wiring.replay(vec![(0, true)]);
                    let flag = row(wiring, "0 _ 0 1 _");
                    let (x, y) = (row(wiring, "5 6 _ _ 7"), row(wiring, "9 _ _ _ 10"));
                    let picked = wiring.node::<Pick>((), (flag, x, y));
                    let target = wiring.follow(picked);
                    within(wiring, depth, on, target, inside)
                });
            }
        }
    }

    node! {
        /// `a + b`, and how often another reference woke it.
        Steps, 64, { named: i64 = 0 },
        (a: i64, b: i64, target: Named<i64>) -> i64,
        |own, out, _cx| {
            own.named += i64::from(target.modified());
            if let (Some(a), Some(b)) = (a.value(), b.value()) {
                out.write(a + b + 100 * own.named);
            }
        }
    }

    /// The reference is to an entry of a dictionary, by its key.
    #[test]
    fn a_step_of_a_reduce_keeps_the_reference() {
        shows("103 _ 203", |wiring| {
            let items = dict(wiring, vec![(0, vec![Set(1, 1), Set(2, 2)])]);
            let book = keyed(wiring, &[&[Set(1, 7), Set(2, 8)], &[Set(1, 9)]]);
            let key = row(wiring, "1 _ 2");
            let target = wiring.select(book, key);
            wiring.reduce_graph(REDUCE, items, None, |step, left, right| {
                let target = step.outer(target);
                step.node::<Steps>((), (left, right, target))
            })
        });
    }
}

/// A producer observes the stamp of the resolved designation (END-6).
mod stamps {
    use std::sync::Arc;

    use crate::common::members::Act::{Remove, Set};
    use crate::common::members::{Act, desc, drive, said, say};
    use crate::common::refs::{keyed, row};
    use crate::common::{Alone, START};
    use hgl_engine::{
        Cx, Driver, FOREVER, Failures, Fault, In, Instance, Keyed, Named, Next, NodeDesc, NodeId,
        Out, Piece, Ref, Sched, Wiring, stored,
    };

    node! {
        /// END-5, END-6. Read the retained designation time even after writing.
        Probe, 62, {},
        (select: i64, a: Named<i64>, b: Named<i64>, d: Keyed<i64, i64>) -> Ref<i64>,
        |_own, out, _cx| {
            let before = out.last_modified();
            match select.value() {
                Some(-1 | -3) => out.name(a.get()),
                Some(-2) => out.name(b.get()),
                Some(-4) => out.name(d.at(2)),
                Some(key) => out.name(d.at(*key)),
                None => out.invalidate(),
            }
            assert_eq!(out.last_modified(), before);
            say(before.map_or(-1, |time| time - START).to_string());
            // ERR-5. Fail after invalidating or naming a or d[2], before resolution.
            if matches!(select.value(), None | Some(-3 | -4)) {
                return Err(Fault::new("test.after_write", Self::DESC.at));
            }
        }
        const PASSIVE: u64 = 0b1110;
        const STOPS: bool = true;

        fn stop(
            &mut self,
            (): &(),
            _: <Self::In as hgl_engine::Inputs>::Views<'_>,
            out: In<'_, Ref<i64>>,
            _: &mut Cx<'_>,
        ) -> Result<(), Fault> {
            let last = out.last_modified().map(|time| time - START);
            say(format!("stop {} {last:?} held {}", out.valid(), out.held_before()));
            Ok(())
        }
    }

    fn probe(selection: &str, acts: &[&[Act]]) -> (Wiring, NodeId) {
        let mut w = Wiring::new();
        let select = row(&mut w, selection);
        let x = row(&mut w, "7");
        let dict = keyed(&mut w, acts);
        let probe = w.node::<Probe>((), (select, x, x, dict));
        let followed = w.follow(probe);
        w.result(followed);
        said();
        (w, select.node())
    }

    fn run(selection: &str, acts: &[&[Act]]) -> Result<(), Failures> {
        let (w, _) = probe(selection, acts);
        drive(w, |_| {}, |_, _: In<'_, i64>| {})
    }

    fn check(selection: &str, acts: &[&[Act]], expected: &[&str]) {
        run(selection, acts).unwrap();
        assert_eq!(said(), expected);
    }

    fn failed(selection: &str, expected: &[&str]) {
        let failure = run(selection, &[]).unwrap_err();
        assert_eq!(failure.first.code, "test.after_write");
        assert_eq!(failure.stop, None);
        assert_eq!(said(), expected);
    }

    /// ERR-5, TIME-7, END-6. A fault cannot restore the name from time 0.
    #[test]
    fn invalidation_before_failure_survives_at_stop() {
        failed("-1 -", &["-1", "0", "stop false None held true"]);
    }

    /// ERR-5, TIME-10. The hook sees the completed invalidation, but the
    /// failure prevents the ordinary result from following the change.
    #[test]
    fn failed_teardown_leaves_the_reader_at_its_last_publication() {
        let (w, _) = probe("-1 -", &[]);
        let mut sched = Sched::new(START, FOREVER);
        let mut run = Instance::start(&Arc::new(w.plan()), START, &mut sched).unwrap();
        let mut step = |run: &mut Instance, now| {
            assert_eq!(sched.next(run, Driver::Simulation), Next::Cycle(now));
            sched.begin(run, now).unwrap();
            run.cycle(now, &mut sched)
        };
        step(&mut run, START).unwrap();
        assert_eq!(run.result::<i64>().unwrap().value(), Some(&7));
        let failure = step(&mut run, START + 1).unwrap_err();
        assert_eq!(failure.code, "test.after_write");
        run.end(sched.given()).unwrap();
        assert_eq!(said(), ["-1", "0", "stop false None held true"]);
        let result = run.result::<i64>().unwrap();
        assert_eq!(result.value(), Some(&7));
        assert_eq!(result.last_modified(), Some(START));
    }

    /// ERR-5, TIME-7, END-6. A fault cannot hide a first or changed name.
    #[test]
    fn name_before_failure_survives_at_stop() {
        failed("-3", &["-1", "stop true Some(0) held false"]);
        failed("1 -3", &["-1", "0", "stop true Some(1) held true"]);
    }

    /// ERR-5, TIME-10, END-6. Changing the key still names nothing.
    #[test]
    fn failure_after_a_second_missing_key_keeps_the_first_time() {
        failed("1 -4", &["-1", "0", "stop true Some(0) held true"]);
    }

    /// ERR-5, TIME-10, END-6. At time 1 the first walk still names nothing.
    /// The next names x at that same time and fails before resolution.
    #[test]
    fn failure_on_a_second_walk_at_one_time_keeps_the_new_name() {
        let (w, select) = probe("1 2 -3", &[]);
        let mut run = Alone::start(&Arc::new(w.plan()), START).unwrap();
        for now in [START, START + 1] {
            run.wake(select);
            run.cycle(now).unwrap();
        }
        run.wake(select);
        assert_eq!(run.cycle(START + 1).unwrap_err().code, "test.after_write");
        run.stop().unwrap();
        assert_eq!(said(), ["-1", "0", "0", "stop true Some(1) held true"]);
    }

    /// CTRL-13, END-6, TIME-10. A departure changes the designation
    /// without another request. Only the first cycle began empty.
    #[test]
    fn stop_sees_request_history_when_only_the_resolver_ran() {
        check(
            "1",
            &[&[Set(1, 7)]],
            &["-1", "stop true Some(0) held false"],
        );
        check(
            "1",
            &[&[Set(1, 7)], &[Remove(1)]],
            &["-1", "stop true Some(1) held true"],
        );
    }

    /// TIME-10. Either parameter names the same endpoint.
    #[test]
    fn timestamp_of_an_alias() {
        check(
            "-1 -2 -1",
            &[],
            &["-1", "0", "0", "stop true Some(0) held true"],
        );
    }

    /// TIME-10. Neither key names an entry.
    #[test]
    fn timestamp_of_two_missing_keys() {
        check(
            "1 2 2",
            &[],
            &["-1", "0", "0", "stop true Some(0) held true"],
        );
    }

    /// FN-16, TIME-10, END-6. Repeating the request at 2 leaves both
    /// the body and the stop hook seeing the entry that appeared at 1.
    #[test]
    fn timestamp_at_stop_after_a_silent_entry() {
        check(
            "1 _ 1",
            &[&[], &[Set(1, 7)]],
            &["-1", "1", "stop true Some(1) held true"],
        );
    }

    /// TIME-10, FN-16. Only the resolver ran at entry and departure.
    #[test]
    fn timestamp_of_a_key_coming_and_going() {
        check(
            "1 _ 1 _ 1",
            &[&[], &[Set(1, 7)], &[], &[Remove(1)]],
            &["-1", "1", "3", "stop true Some(3) held true"],
        );
    }
}

/// FN-16, END-10. A scalar leaf of a composite entry selected by key is a resolver
/// (`Wiring::select_leaf`), so a saved reference keeps the entry it sampled, stays quiet on
/// sibling field edits, and expires when that entry leaves (#5989, #6050).
mod select_parts_refs {
    use crate::common::composites::{Quote, Split};
    use crate::common::members::Act::{Remove, Set};
    use crate::common::members::{MAP, desc};
    use crate::common::refs::{CountWakes, Follows, Pick, Sample, keyed, row, shows};
    use hgl_engine::composite::{Both, InPlace, Moved};
    use hgl_engine::{Cx, Fault, Join, NodeDesc, Out, Piece, stored};

    node! {
        /// Positive writes `bid`, negative writes `ask` as `-x` (leaving `bid` quiet).
        EditQuote, 70, {},
        (x: i64) -> InPlace<Quote>,
        |_own, out, cx| {
            let x = *x.value().expect("woke for a value");
            let mut edit = out.edit_parts::<2>(cx);
            let change = |bid, ask| Both {
                first: bid,
                rest: Both { first: ask, rest: () },
            };
            if x >= 0 {
                edit.publish(change(Moved::Given(x), Moved::Kept), Self::DESC.at)?;
            } else {
                edit.publish(change(Moved::Kept, Moved::Given(-x)), Self::DESC.at)?;
            }
        }
    }

    #[test]
    fn sampled_part_stays_with_its_entry_and_expires() {
        // Step 0: key 1 -> bid 1, key 2 -> bid 99; take samples key 1's bid -> 1.
        // Step 1: key switches 1 -> 2; saved ref stays with key 1's bid (silent).
        // Step 2: key 1 updates -> bid 5; saved ref publishes 5.
        // Step 3: key 2 updates -> bid 199; saved ref ignores key 2 (silent).
        // Step 4: key 1 removed -> saved ref expires (-).
        // Step 5: key 1 returns -> expired saved ref does not resurrect (silent).
        shows("1 _ 5 _ - _", |wiring| {
            let d = keyed(
                wiring,
                &[
                    &[Set(1, 2), Set(2, 100)],
                    &[],
                    &[Set(1, 6)],
                    &[Set(2, 200)],
                    &[Remove(1)],
                    &[Set(1, 50)],
                ],
            );
            let book = wiring.map(MAP, Join::Inner, (d,), |inner, (x,)| {
                inner.node::<Split>((), (x,))
            });
            let key = row(wiring, "1 2 _ _ _ _");
            let take = row(wiring, "1 _ _ _ _ _");
            let parts = wiring.select_parts(book, key);
            let saved = wiring.node::<Sample>((), (take, parts.first));
            wiring.follow(saved)
        });
    }

    #[test]
    fn sampled_part_ignores_sibling_edit() {
        shows("10 _ 30", |wiring| {
            let d = keyed(wiring, &[&[Set(1, 10)], &[Set(1, -20)], &[Set(1, 30)]]);
            let book = wiring.map(MAP, Join::Inner, (d,), |inner, (x,)| {
                inner.node::<EditQuote>((), (x,))
            });
            let key = row(wiring, "1 _ _");
            let take = row(wiring, "1 _ _");
            let parts = wiring.select_parts(book, key);
            let saved = wiring.node::<Sample>((), (take, parts.first));
            wiring.follow(saved)
        });
    }

    #[test]
    fn switching_between_parts_of_a_selected_entry() {
        // FN-16c. `Pick` writes only when `flag` ticks, so cycle 2 keeps key 1's sampled ask.
        shows("1 3 _", |wiring| {
            let d = keyed(wiring, &[&[Set(1, 2), Set(2, 100)], &[], &[]]);
            let book = wiring.map(MAP, Join::Inner, (d,), |inner, (x,)| {
                inner.node::<Split>((), (x,))
            });
            let key = row(wiring, "1 _ 2");
            let flag = row(wiring, "0 1 _");
            let parts = wiring.select_parts(book, key);
            let picked = wiring.node::<Pick>((), (flag, parts.first, parts.rest.first));
            wiring.follow(picked)
        });
        // `Follows` re-names on a candidate designation change, so cycle 2 moves to key 2's ask.
        shows("1 3 101", |wiring| {
            let d = keyed(wiring, &[&[Set(1, 2), Set(2, 100)], &[], &[]]);
            let book = wiring.map(MAP, Join::Inner, (d,), |inner, (x,)| {
                inner.node::<Split>((), (x,))
            });
            let key = row(wiring, "1 _ 2");
            let flag = row(wiring, "0 1 _");
            let parts = wiring.select_parts(book, key);
            let followed = wiring.node::<Follows>((), (flag, parts.first, parts.rest.first));
            wiring.follow(followed)
        });
    }

    #[test]
    fn ref_reader_of_selected_part_wakes_only_on_entry_change() {
        // Step 0: key 1 present -> wake 1.
        // Step 1: bid value edit -> silent.
        // Step 2: ask value edit -> silent.
        // Step 3: key switches to 2 -> wake 2.
        shows("1 _ _ 2", |wiring| {
            let d = keyed(
                wiring,
                &[
                    &[Set(1, 10), Set(2, 20)],
                    &[Set(1, 15)],
                    &[Set(1, -99)],
                    &[],
                ],
            );
            let book = wiring.map(MAP, Join::Inner, (d,), |inner, (x,)| {
                inner.node::<EditQuote>((), (x,))
            });
            let key = row(wiring, "1 _ _ 2");
            let parts = wiring.select_parts(book, key);
            wiring.node::<CountWakes>((), (parts.first,))
        });
    }
}

/// MAP-8, MAP-10, TIME-10. A split entry of a `map` has a reference only while its
/// dictionary holds the member's key (`NamedLink::Split`). Value ticks do not wake a `ref`
/// reader, while arrival and departure do, also inside nested branches (#5989, #6050).
mod split_refs {
    use crate::common::members::Act::{Remove, Set};
    use crate::common::members::{MAP, OUTER, Shown, desc, drive};
    use crate::common::refs::{CountRef, keyed, row};
    use hgl_engine::{Cx, Dict, Fault, In, Join, Named, NodeDesc, Out, Piece, Ref, Wiring, stored};

    const IF: &NodeDesc = &desc("if", 71);

    node! {
        /// Counts `modified(data)` on a `ref` parameter (Program 2 of #5965).
        Designations, 72, { count: i64 = 0 },
        (data: Named<i64>) -> i64,
        |own, out, _cx| {
            if data.modified() {
                own.count += 1;
                out.write(own.count);
            }
        }
    }

    node! {
        /// Follows an ordinary input `price` once `on` ticks, as `offers` does (FN-16).
        FollowPrice, 73, { follows: bool = false },
        (on: i64, _price: i64, target: Named<i64>) -> Ref<i64>,
        |own, out, _cx| {
            if own.follows && (target.modified() || !target.valid()) {
                out.name(target.get());
            }
            if on.modified() {
                own.follows = true;
                out.name(target.get());
            }
        }
        const PASSIVE: u64 = 0b010;
    }

    node! {
        /// Publishes nothing, leaving the key present with no value (MAP-10).
        Silent, 74, {},
        (_x: i64) -> i64,
        |_own, _out, _cx| {}
    }

    node! {
        /// `when modified(probe) { ... }` inspecting a passive `ref` parameter's presence
        /// (MAP-8, TIME-10, TIME-3).
        PassiveSplitPresence, 75, { runs: i64 = 0 },
        (_probe: i64, data: Named<i64>) -> i64,
        |own, out, _cx| {
            own.runs += 1;
            let code = own.runs * 100
                + i64::from(data.modified()) * 10
                + i64::from(data.valid());
            out.write(code);
        }
        const PASSIVE: u64 = 0b10;
    }

    fn run_map(wiring: Wiring) -> Vec<String> {
        let mut seen = Vec::new();
        drive(
            wiring,
            |_| {},
            |_, result: In<'_, Dict<i64, i64>>| {
                seen.push(Dict::whole(result));
            },
        )
        .unwrap();
        seen
    }

    #[test]
    fn explicit_keys_map_tracks_entry_presence() {
        let mut graph = Wiring::new();
        let keys = keyed(&mut graph, &[&[Set(1, 1), Set(2, 1)], &[], &[], &[], &[]]);
        let items = keyed(
            &mut graph,
            &[
                &[Set(2, 20)],
                &[Set(2, 25)],
                &[Set(1, 10)],
                &[Remove(1)],
                &[Set(1, 30)],
            ],
        );
        let made = graph.map(MAP, Join::Left, (keys, items), |inner, (_, data)| {
            inner.node::<Designations>((), (data,))
        });
        graph.result(made);
        assert_eq!(
            run_map(graph),
            [
                "{1: -, 2: 1}",
                "{1: -, 2: 1}",
                "{1: 1, 2: 1}",
                "{1: 1, 2: 1}",
                "{1: 2, 2: 1}",
            ]
        );
    }

    #[test]
    fn outer_and_left_joins_track_entry_presence() {
        // Outer join: key 1 starts only in `b`, arrives in `a` at 2, leaves `a` at 3.
        let mut graph = Wiring::new();
        let a = keyed(
            &mut graph,
            &[&[], &[Set(2, 10)], &[Set(1, 5)], &[Remove(1)]],
        );
        let b = keyed(&mut graph, &[&[Set(1, 1)], &[Set(1, 2)], &[], &[]]);
        let made = graph.map(OUTER, Join::Outer, (a, b), |inner, (left, _right)| {
            inner.node::<CountRef>((), (left,))
        });
        graph.result(made);
        assert_eq!(
            run_map(graph),
            [
                "{1: -}",
                "{1: -, 2: 11}",
                "{1: 11, 2: 11}",
                "{1: 20, 2: 11}",
            ]
        );

        // Left join with `FollowPrice`: starts absent (empty designation), arrives with 10,
        // updates to 15, leaves (empty), returns with 30.
        let mut graph = Wiring::new();
        let on = keyed(&mut graph, &[&[Set(1, 1)], &[], &[], &[], &[]]);
        let price = keyed(
            &mut graph,
            &[
                &[],
                &[Set(1, 10)],
                &[Set(1, 15)],
                &[Remove(1)],
                &[Set(1, 30)],
            ],
        );
        let made = graph.map(MAP, Join::Left, (on, price), |inner, (on, price)| {
            let offered = inner.node::<FollowPrice>((), (on, price, price));
            inner.follow(offered)
        });
        graph.result(made);
        assert_eq!(
            run_map(graph),
            ["{1: -}", "{1: 10}", "{1: 15}", "{1: -}", "{1: 30}"]
        );
    }

    #[test]
    fn branch_inside_map_preserves_split_presence() {
        let mut graph = Wiring::new();
        let on = graph.replay(vec![(0, true)]);
        let keys = keyed(&mut graph, &[&[Set(1, 1)], &[], &[], &[], &[]]);
        let items = keyed(
            &mut graph,
            &[
                &[],
                &[Set(1, 10)],
                &[Set(1, 20)],
                &[Remove(1)],
                &[Set(1, 30)],
            ],
        );
        let made = graph.map(MAP, Join::Left, (keys, items), |inner, (_, data)| {
            let on = inner.outer(on);
            inner.if_then(IF, on, |branch| {
                let data = branch.outer(data);
                branch.node::<CountRef>((), (data,))
            })
        });
        graph.result(made);
        assert_eq!(
            run_map(graph),
            ["{1: -}", "{1: 11}", "{1: 11}", "{1: 20}", "{1: 31}"]
        );

        // FN-16, MAP-8. A branch or nested map following an outer split as an ordinary input
        // must still wake its Resolver on value updates (10 -> 15) when inner flags stay quiet.
        let mut graph = Wiring::new();
        let on = graph.replay(vec![(0, true)]);
        let keys = keyed(&mut graph, &[&[Set(1, 1)], &[], &[], &[], &[]]);
        let items = keyed(
            &mut graph,
            &[
                &[],
                &[Set(1, 10)],
                &[Set(1, 15)],
                &[Remove(1)],
                &[Set(1, 30)],
            ],
        );
        let trigger = keyed(&mut graph, &[&[Set(1, 1)], &[], &[], &[], &[]]);
        let made = graph.map(MAP, Join::Left, (keys, items), |inner, (_, data)| {
            let on = inner.outer(on);
            let trigger = inner.outer(trigger);
            inner.if_then(IF, on, |branch| {
                let data = branch.outer(data);
                let trigger = branch.outer(trigger);
                let nested = branch.map(MAP, Join::Inner, (trigger,), |leaf, (flag,)| {
                    let price = leaf.outer(data);
                    let offered = leaf.node::<FollowPrice>((), (flag, price, price));
                    leaf.follow(offered)
                });
                let one = branch.replay(vec![(0, 1_i64)]);
                branch.select(nested, one)
            })
        });
        graph.result(made);
        assert_eq!(
            run_map(graph),
            ["{1: -}", "{1: 10}", "{1: 15}", "{1: -}", "{1: 30}"]
        );
    }

    #[test]
    fn valueless_entry_arrival_and_departure_wake_ref_reader() {
        let mut graph = Wiring::new();
        let keys = keyed(&mut graph, &[&[Set(1, 1)], &[], &[]]);
        let raw = keyed(&mut graph, &[&[], &[Set(1, 10)], &[Remove(1)]]);
        // Produces keys with no values (MAP-10).
        let empty = graph.map(MAP, Join::Inner, (raw,), |inner, (x,)| {
            inner.node::<Silent>((), (x,))
        });
        let made = graph.map(MAP, Join::Left, (keys, empty), |inner, (_, data)| {
            inner.node::<CountRef>((), (data,))
        });
        graph.result(made);
        assert_eq!(run_map(graph), ["{1: -}", "{1: 11}", "{1: 20}"]);
    }

    #[test]
    fn passive_split_ref_tracks_arrival_without_waking() {
        let expected = [
            "{1: 100}", "{1: 211}", "{1: 301}", "{1: 400}", "{1: 400}", "{1: 501}",
        ];

        // Direct passive `ref` parameter on a split entry (MAP-8, TIME-10, TIME-3).
        let mut graph = Wiring::new();
        let keys = keyed(&mut graph, &[&[Set(1, 1)]]);
        let items = keyed(
            &mut graph,
            &[
                &[],
                &[Set(1, 10)],
                &[Set(1, 20)],
                &[Remove(1)],
                &[Set(1, 30)],
                &[],
            ],
        );
        let probe = row(&mut graph, "1 2 3 4 _ 5");
        let made = graph.map(MAP, Join::Left, (keys, items), |inner, (_, data)| {
            let probe = inner.outer(probe);
            inner.node::<PassiveSplitPresence>((), (probe, data))
        });
        graph.result(made);
        assert_eq!(run_map(graph), expected);

        // Passive `Through::Name` import of an outer split into a nested map.
        let mut graph = Wiring::new();
        let keys = keyed(&mut graph, &[&[Set(1, 1)]]);
        let inner_keys = keyed(&mut graph, &[&[Set(1, 1)]]);
        let items = keyed(
            &mut graph,
            &[
                &[],
                &[Set(1, 10)],
                &[Set(1, 20)],
                &[Remove(1)],
                &[Set(1, 30)],
                &[],
            ],
        );
        let probe = row(&mut graph, "1 2 3 4 _ 5");
        let made = graph.map(MAP, Join::Left, (keys, items), |inner, (_, data)| {
            let probe = inner.outer(probe);
            let inner_keys = inner.outer(inner_keys);
            let nested = inner.map(MAP, Join::Inner, (inner_keys,), |leaf, _| {
                let data = leaf.outer(data);
                let probe = leaf.outer(probe);
                leaf.node::<PassiveSplitPresence>((), (probe, data))
            });
            let one = inner.replay(vec![(0, 1_i64)]);
            inner.select(nested, one)
        });
        graph.result(made);
        assert_eq!(run_map(graph), expected);
    }
}
