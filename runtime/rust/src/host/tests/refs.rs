//! What only the engine's own tests can see of references: walks that are left in
//! the middle, how much work a change is, and which keys are wanted. What a
//! program sees is in `tests/graph/refs.rs`.

use super::{counted, named_cases, random_cases, with_waits};
use crate::common::members::Act::{Remove, Set};
use crate::common::members::{Act, INNER, MAP, OUTER, Pair, Row, Silent, Size, dict, drive, value};
use crate::common::refs::{
    Above, AwayAndBack, CASES, Item, Pick, Relay, Sample, SecondIn, SecondOf, row,
};
use crate::common::refs_model::random_refs;
use crate::common::refs_ways::{comes_back_with_another_key, leaves_without_a_value, random_ways};
use crate::common::selects::chosen_by_name;
use crate::trial;
use crate::{Dict, In, Join, Stored, Wiring};

#[test]
fn waits_do_not_change_the_cases() {
    named_cases(&CASES);
}

#[test]
fn waits_do_not_change_random_references_0() {
    random_cases(0, random_refs);
}

#[test]
fn waits_do_not_change_random_references_1() {
    random_cases(1, random_refs);
}

#[test]
fn waits_do_not_change_random_references_2() {
    random_cases(2, random_refs);
}

#[test]
fn waits_do_not_change_random_references_3() {
    random_cases(3, random_refs);
}

#[test]
fn waits_do_not_change_what_is_told_of_an_entry_that_leaves() {
    let (seeds, steps) = if cfg!(miri) { (1, 10) } else { (10, 500) };
    for seed in 0..seeds {
        with_waits(seed, leaves_without_a_value);
        with_waits(seed, comes_back_with_another_key);
        with_waits(seed, || random_ways(seed, steps));
    }
}

/// A slot of a dictionary that had all its entries goes to no other key, so no
/// saved designation meets a later one. No program can see it.
#[test]
fn a_slot_has_so_many_entries_and_no_more() {
    let (seeds, steps) = if cfg!(miri) { (1, 12) } else { (5, 500) };
    for last in [1, 3] {
        let _generations = trial::allow_generations(last);
        for seed in 0..seeds {
            random_refs(seed, steps);
        }
    }
}

/// `map(fn(k) => item(d[k]), who)`
fn chosen(who: Vec<(i64, Vec<Act>)>, d: Vec<(i64, Vec<Act>)>) -> Wiring {
    let mut wiring = Wiring::new();
    let (who, d) = (dict(&mut wiring, who), dict(&mut wiring, d));
    let made = wiring.map(MAP, Join::Inner, (who,), |inner, (key,)| {
        let d = inner.outer_dict(d);
        let selected = inner.select(d, key);
        inner.node::<Item>((), (selected,))
    });
    wiring.result(made);
    wiring
}

/// A key wakes the members that select it and runs their resolvers, however many
/// there are of others. It is the same where the key comes or goes.
#[test]
fn a_key_that_ticks_runs_its_readers_and_no_other() {
    let others = if cfg!(miri) { 5 } else { 2000 };
    for readers in if cfg!(miri) { [1, 3] } else { [10, 1000] }
        .into_iter()
        .chain([1])
    {
        // The first ones select key 1, one more the key 5, and the rest key 2.
        let key = |member: i64| match member {
            _ if member < readers => 1,
            _ if member == readers => 5,
            _ => 2,
        };
        let who = (0..readers + others).map(|member| Set(member, key(member)));
        let d: [(&[Act], i64); 9] = [
            (&[Set(1, 10), Set(2, 20), Set(3, 30)], readers + others),
            (&[Set(1, 11)], readers),
            // Nobody selects these.
            (&[Set(3, 31)], 0),
            (&[Set(4, 40)], 0),
            (&[Remove(3), Remove(4)], 0),
            (&[Remove(1)], readers),
            (&[Set(5, 50)], 1),
            (&[Set(1, 12)], readers),
            (&[Set(1, 13), Set(3, 32), Set(5, 51)], readers + 1),
        ];
        let script = (0..).zip(d).map(|(time, (acts, _))| (time, acts.to_vec()));
        let wiring = chosen(vec![(0, who.collect())], script.collect());
        let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
        assert_eq!(cycles.len(), d.len());
        for ((_, counts), (acts, runs)) in cycles.iter().zip(d) {
            let made = (counts.resolved, counts.members);
            assert_eq!(made, (runs as usize, runs as usize), "{acts:?}");
            assert_eq!(counts.told, 0);
        }
    }
}

/// The same for members of members: the host around wakes only the hosts that want
/// the key, and those only the members that do.
#[test]
fn a_key_that_ticks_wakes_the_members_of_members_that_read_it() {
    let mut wiring = Wiring::new();
    // The digits of a number select keys.
    let numbers = [(1, 121), (2, 22), (3, 333), (4, 4)].map(|(key, number)| Set(key, number));
    let numbers = dict(&mut wiring, vec![(0, numbers.to_vec())]);
    let d = vec![
        (0, vec![Set(1, 10), Set(2, 20), Set(3, 30), Set(5, 50)]),
        (1, vec![Set(1, 11)]),
        (2, vec![Set(2, 21)]),
        (3, vec![Set(4, 40)]),
        (4, vec![Set(5, 51), Set(6, 60)]),
    ];
    let d = dict(&mut wiring, d);
    let made = wiring.map(OUTER, Join::Inner, (numbers,), |inner, (number,)| {
        let d = inner.outer_dict(d);
        let row = inner.node::<Row>((), (number,));
        inner.map(INNER, Join::Inner, (row,), |inner, (key,)| {
            let d = inner.outer_dict(d);
            let selected = inner.select(d, key);
            inner.node::<Item>((), (selected,))
        })
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64, Dict<i64, i64>>>(wiring, |_| {});
    let made = cycles[1..].iter();
    let made: Vec<_> = made
        .map(|(_, counts)| (counts.resolved, counts.members))
        .collect();
    // Resolvers, and members of both depths.
    assert_eq!(made, [(2, 1 + 2), (3, 2 + 3), (1, 1 + 1), (0, 0)]);
}

/// The accepted limit: an endpoint around that is a candidate by itself, and no
/// entry, runs the resolver of every member when it ticks, whatever is named.
#[test]
fn a_fixed_candidate_from_outside_runs_the_resolver_of_every_member() {
    let members = if cfg!(miri) { 5 } else { 1000 };
    let mut wiring = Wiring::new();
    let who = (0..members).map(|member| Set(member, member % 2)).collect();
    let who = dict(&mut wiring, vec![(0, who)]);
    let bid = value(&mut wiring, vec![(0, 1), (1, 2)]);
    let ask = value(&mut wiring, vec![(0, 3)]);
    let made = wiring.map(MAP, Join::Inner, (who,), |inner, (flag,)| {
        let (bid, ask) = (inner.outer(bid), inner.outer(ask));
        let picked = inner.node::<Pick>((), (flag, bid, ask));
        let picked = inner.follow(picked);
        inner.node::<Item>((), (picked,))
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
    let counts = cycles[1].1;
    println!("{} of {members} resolvers run", counts.resolved);
    assert_eq!(counts.resolved, members as usize);
    // The readers of the others see nothing: two sources, the host, all
    // resolvers, and the readers of `bid`.
    let readers = (members + 1) / 2;
    assert_eq!(counts.nodes as i64, 1 + 1 + members + readers);
}

/// A dictionary that members read by key and as a whole wakes all of them, and one
/// that comes in twice is one.
#[test]
fn a_dictionary_read_in_both_ways_is_told_once() {
    let mut wiring = Wiring::new();
    let who = vec![(0, vec![Set(1, 1), Set(2, 2), Set(3, 3)])];
    let d = vec![(0, vec![Set(1, 10), Set(2, 20)]), (1, vec![Set(1, 11)])];
    let (who, d) = (dict(&mut wiring, who), dict(&mut wiring, d));
    let made = wiring.map(MAP, Join::Inner, (who,), |inner, (key,)| {
        let (by_key, again) = (inner.outer_dict(d), inner.outer_dict(d));
        let selected = inner.select(by_key, key);
        inner.node::<Size>((), (selected, again))
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
    assert_eq!(cycles[1].0, "{1: 31, 2: 40, 3: 20}");
    assert_eq!((cycles[1].1.told, cycles[1].1.resolved), (3, 1));
}

/// An entry that leaves without a value is told once: later turns of the host around
/// run no resolver for it.
#[test]
fn an_entry_that_left_without_a_value_is_told_once() {
    let mut wiring = Wiring::new();
    let numbers = dict(
        &mut wiring,
        vec![(0, vec![Set(1, 3)]), (1, vec![Remove(1)])],
    );
    let ticks = (0..4).map(|time| (time, vec![Set(1, time)])).collect();
    let ticks = dict(&mut wiring, ticks);
    let one = dict(&mut wiring, vec![(0, vec![Set(1, 0)])]);
    let entries = wiring.map(MAP, Join::Inner, (numbers,), |inner, (number,)| {
        let row = inner.node::<Row>((), (number,));
        inner.map(INNER, Join::Inner, (row,), |inner, (v,)| {
            inner.node::<Silent>((), (v,))
        })
    });
    let made = wiring.map(OUTER, Join::Outer, (entries, ticks), |inner, (d, tick)| {
        let one = inner.outer(one);
        inner.map(INNER, Join::Inner, (one,), |inner, (key,)| {
            let (d, tick) = (inner.outer(d), inner.outer(tick));
            let selected = inner.select(d, key);
            inner.node::<Pair>((), (tick, selected))
        })
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64, Dict<i64, i64>>>(wiring, |_| {});
    let resolved: Vec<_> = cycles.iter().map(|(_, counts)| counts.resolved).collect();
    assert_eq!(resolved, [1, 1, 0, 0]);
}

/// How many wants there are after each cycle of a graph, and that none is left
/// when it has ended.
fn wanted<T: Stored>(wiring: Wiring) -> Vec<isize> {
    let mut wanted = Vec::new();
    let count = |_, _: In<'_, T>| wanted.push(trial::wanted());
    assert_eq!(drive(wiring, |_| {}, count), Ok(()));
    assert_eq!(trial::wanted(), 0);
    wanted
}

/// One want for each selection of a live member, and one for each key that a nested
/// host wants. A want that stays after its last reader has left changes no value, so
/// nothing else would see it.
#[test]
fn wants_live_with_their_members() {
    // Of a member that left, what a host in it holds goes with its values: in the
    // next turn of the host around. Nobody looks there any more.
    let steps: [(&[Act], isize); 10] = [
        // The keys 1 and 2 for member 1, and 2 twice for member 2.
        (&[Set(1, 12), Set(2, 22)], (2 + 2) + (2 + 1)),
        // Nothing moves.
        (&[Set(1, 12)], (2 + 2) + (2 + 1)),
        (&[Set(1, 11)], (2 + 1) + (2 + 1)),
        (&[Remove(2)], (2 + 1) + 2),
        // Members of members leave, and one selects another key.
        (&[Set(1, 3)], 1 + 1),
        (&[Set(1, 0)], 0),
        // No entry has the key 9.
        (&[Set(1, 9), Set(3, 999)], (1 + 1) + (3 + 1)),
        (&[Remove(1), Set(3, 990)], 1 + (2 + 1)),
        (&[Remove(3)], 2),
        (&[Set(4, 0)], 0),
    ];
    for waits in [None, Some(2)] {
        let mut wiring = Wiring::new();
        let who = (0..)
            .zip(steps)
            .map(|(time, (acts, _))| (time, acts.to_vec()));
        let who = dict(&mut wiring, who.collect());
        let d = vec![(0, vec![Set(1, 10), Set(2, 20), Set(3, 30)])];
        let d = dict(&mut wiring, d);
        let made = wiring.map(OUTER, Join::Inner, (who,), |inner, (number,)| {
            let d = inner.outer_dict(d);
            let row = inner.node::<Row>((), (number,));
            inner.map(INNER, Join::Inner, (row,), |inner, (key,)| {
                let d = inner.outer_dict(d);
                inner.select(d, key)
            })
        });
        wiring.result(made);
        let _waits = trial::wait_one_in(waits, 5);
        let wanted = wanted::<Dict<i64, Dict<i64, i64>>>(wiring);
        assert_eq!(wanted, steps.map(|(_, count)| count));
    }
}

/// A member that keeps an entry wants its key as long as the entry is there. In the
/// frame of the dictionary nothing is wanted.
#[test]
fn a_saved_entry_is_wanted_until_it_goes() {
    let mut wiring = Wiring::new();
    let who = dict(&mut wiring, vec![(0, vec![Set(1, 1)])]);
    let d = vec![
        (0, vec![Set(1, 10)]),
        (2, vec![Remove(1)]),
        (3, vec![Set(1, 11)]),
    ];
    let d = dict(&mut wiring, d);
    let take = value(&mut wiring, vec![(1, 1), (4, 1)]);
    let one = value(&mut wiring, vec![(0, 1)]);
    let here = wiring.select(d, one);
    let made = wiring.map(MAP, Join::Inner, (who,), |inner, (key,)| {
        let (d, take, here) = (
            inner.outer_dict(d),
            inner.outer(take),
            inner.outer_ref(here),
        );
        let selected = inner.select(d, key);
        let [selected, here] = [selected, here].map(|target| {
            let sampled = inner.node::<Sample>((), (take, target));
            inner.follow(sampled)
        });
        inner.node::<Pair>((), (selected, here))
    });
    wiring.result(made);
    assert_eq!(wanted::<Dict<i64, i64>>(wiring), [1, 3, 1, 1, 3]);
}

/// A passive `ref` parameter wakes nothing, also at a start: neither a cycle nor a
/// node is there for it (TIME-3, TIME-4, CRUN-4). An active one is new then.
#[test]
fn a_passive_reference_wakes_no_node_at_the_start() {
    let run = |active: bool| {
        let mut wiring = Wiring::new();
        let (take, target) = (row(&mut wiring, "_ _ 1 _"), row(&mut wiring, "_ 5 _ 6"));
        let named = if active {
            wiring.node::<Relay>((), (target,))
        } else {
            wiring.node::<Sample>((), (take, target))
        };
        let followed = wiring.follow(named);
        let item = wiring.node::<Item>((), (followed,));
        wiring.result(item);
        let mut times = Vec::new();
        let cycles = counted::<i64>(wiring, |time| times.push(time));
        let nodes = cycles
            .into_iter()
            .map(|(text, counts)| (text, counts.nodes));
        times.into_iter().zip(nodes).collect::<Vec<_>>()
    };
    let of = |time, text: &str, nodes| (time, (text.to_owned(), nodes));
    // The source and the resolver, with the node that names and the reader at 2.
    let passive = [of(1, "", 2), of(2, "5", 4), of(3, "6", 3)];
    assert_eq!(run(false), passive);
    assert_eq!(run(true), [of(0, "", 2), of(1, "5", 3), of(3, "6", 3)]);
}

/// The same in members that start.
#[test]
fn a_passive_reference_wakes_no_node_of_a_member_that_starts() {
    let mut wiring = Wiring::new();
    let who = vec![
        (0, vec![Set(1, 1), Set(2, 2), Set(3, 3)]),
        (3, vec![Set(4, 4)]),
    ];
    let who = dict(&mut wiring, who);
    let (take, target) = (row(&mut wiring, "_ _ 1"), row(&mut wiring, "_ 5 _"));
    let made = wiring.map(MAP, Join::Inner, (who,), |inner, _| {
        let (take, target) = (inner.outer(take), inner.outer(target));
        let sampled = inner.node::<Sample>((), (take, target));
        let sampled = inner.follow(sampled);
        inner.node::<Item>((), (sampled,))
    });
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
    let nodes = cycles.iter().map(|(_, counts)| counts.nodes);
    // A source and the host, then the resolvers, and then all of the members. The
    // last one finds `take` valid at its start (CTRL-2).
    assert_eq!(nodes.collect::<Vec<_>>(), [2, 2 + 3, 2 + 3 * 3, 2 + 3]);
}

/// A parameter of another type is nothing that a reference can name, neither for
/// its own followers nor for those of a reference that is made from it: no later
/// resolver reads it, in the same graph or in a member. Unused nodes before it give
/// it each number that a node in the member has, and some that none has.
#[test]
fn an_endpoint_of_another_type_is_no_candidate_further_on() {
    for (before, inside) in (0..12).flat_map(|before| [(before, false), (before, true)]) {
        let mut wiring = Wiring::new();
        for _ in 0..before {
            row(&mut wiring, "1 1 1 1");
        }
        let inputs = ["1 2 3 _", "1 _ _ _", "5 _ _ 7"];
        let [other, above, v] = inputs.map(|cells| row(&mut wiring, cells));
        let above = wiring.node::<Above>((), (above,));
        let named = wiring.node::<SecondOf>((), (other, above));
        let above = wiring.follow(named);
        let cycles = if inside {
            let who = dict(&mut wiring, vec![(0, vec![Set(1, 1)])]);
            let made = wiring.map(MAP, Join::Inner, (who,), |inner, _| {
                let (above, v) = (inner.outer_ref(above), inner.outer(v));
                let named = inner.node::<SecondIn>((), (above, v));
                let v = inner.follow(named);
                inner.node::<Item>((), (v,))
            });
            wiring.result(made);
            counted::<Dict<i64, i64>>(wiring, |_| {})
        } else {
            let named = wiring.node::<SecondIn>((), (above, v));
            let v = wiring.follow(named);
            let item = wiring.node::<Item>((), (v,));
            wiring.result(item);
            counted::<i64>(wiring, |_| {})
        };
        let host = usize::from(inside);
        // Both resolvers, none while only the other one ticks, and that of `v`.
        let made = cycles.iter().map(|(_, counts)| counts.resolved);
        let which = format!("{before} before, inside: {inside}");
        assert_eq!(made.collect::<Vec<_>>(), [2, 0, 0, 1], "{which}");
        let nodes = cycles[1..].iter().map(|(_, counts)| counts.nodes);
        assert_eq!(nodes.collect::<Vec<_>>(), [1, 1, 3 + host]);
        let texts = [&cycles[0].0, &cycles[3].0];
        let expected = if inside {
            ["{1: 5}", "{1: 7}"]
        } else {
            ["5", "7"]
        };
        assert_eq!(texts, expected);
    }
}

/// A node that names another endpoint and then the one from before has changed
/// nothing, and its resolver does not run (END-5).
#[test]
fn a_reference_away_and_back_runs_no_resolver() {
    let mut wiring = Wiring::new();
    let inputs = ["1 1 2 2 1", "10 _ _ _ _", "20 _ _ _ _"];
    let [sel, a, b] = inputs.map(|cells| row(&mut wiring, cells));
    let named = wiring.node::<AwayAndBack>((), (sel, a, b));
    let followed = wiring.follow(named);
    let item = wiring.node::<Item>((), (followed,));
    wiring.result(item);
    let cycles = counted::<i64>(wiring, |_| {});
    let made = cycles.iter().map(|(_, counts)| counts.resolved);
    assert_eq!(made.collect::<Vec<_>>(), [1, 0, 1, 0, 1]);
}

/// The same where both are entries. The node itself sees that it changed nothing.
#[test]
fn an_entry_away_and_back_runs_no_resolver() {
    let mut wiring = Wiring::new();
    let sel = row(&mut wiring, "1 1 2 2 1");
    let d = dict(&mut wiring, vec![(0, vec![Set(1, 10), Set(2, 20)])]);
    let [a, b] = [1, 2].map(|key| {
        let key = value(&mut wiring, vec![(0, key)]);
        wiring.select(d, key)
    });
    let named = wiring.node::<AwayAndBack>((), (sel, a, b));
    let followed = wiring.follow(named);
    let item = wiring.node::<Item>((), (followed,));
    wiring.result(item);
    let cycles = counted::<i64>(wiring, |_| {});
    let made = cycles.iter().map(|(_, counts)| counts.resolved);
    // With those of the two entries at the start.
    assert_eq!(made.collect::<Vec<_>>(), [1 + 2, 0, 1, 0, 1]);
}

/// A key of text wakes those that select it, and no other, as a number does.
#[test]
fn a_key_of_text_runs_the_resolvers_of_its_readers() {
    let mut wiring = Wiring::new();
    let who = (1..=5).map(|member| Set(member, member % 2)).collect();
    let who = dict(&mut wiring, vec![(0, who)]);
    let d = vec![
        (0, vec![Set(0, 10), Set(1, 11)]),
        (1, vec![Set(0, 12)]),
        (2, vec![Set(1, 13)]),
        (3, vec![Set(2, 14)]),
        (4, vec![Remove(0)]),
    ];
    let d = dict(&mut wiring, d);
    let made = chosen_by_name(&mut wiring, who, d, 3);
    wiring.result(made);
    let cycles = counted::<Dict<i64, i64>>(wiring, |_| {});
    let texts: Vec<_> = cycles.iter().map(|(text, _)| text.as_str()).collect();
    let first = "{1: 11, 2: 10, 3: 11, 4: 10, 5: 11}";
    assert_eq!(
        texts[..4],
        [first, "{2: 12, 4: 12}", "{1: 13, 3: 13, 5: 13}", ""]
    );
    let resolved = cycles.iter().map(|(_, counts)| counts.resolved);
    assert_eq!(resolved.collect::<Vec<_>>(), [5, 2, 3, 0, 2]);
}

/// "Wake whoever wants this key" stands alone: it can be called between two
/// members, as a `mesh` will do (#3022). Who hears runs in the same turn, also one
/// that had its walk.
#[test]
fn a_key_can_wake_who_wants_it_between_two_members() {
    let who = (1..=4).map(|member| Set(member, member % 2)).collect();
    let d = vec![(0, vec![Set(0, 10), Set(1, 11)]), (1, vec![Set(0, 12)])];
    let cycles = counted::<Dict<i64, i64>>(chosen(vec![(0, who)], d), |time| {
        if time == 1 {
            // After the first of the members 2 and 4.
            trial::wake_wanting(1, &[1, 0, 7]);
        }
    });
    assert_eq!(cycles[1].0, "{2: 12, 4: 12}");
    // One of the two, then 1 to 4: the resolver of each runs, and finds the same.
    assert_eq!(cycles[1].1.resolved, 1 + 4);
    assert_eq!(cycles[1].1.members, 1 + 4);
}
