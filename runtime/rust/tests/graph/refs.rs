//! Graphs whose nodes give references (TIME-10, END-10).

use crate::common::refs::CASES;
use crate::common::refs_model::random_refs;
use crate::common::refs_ways::{comes_back_with_another_key, leaves_without_a_value, random_ways};

#[test]
fn the_cases_give_their_rows() {
    for (name, runs) in CASES {
        println!("{name}");
        runs();
    }
}

/// How many seeds each of four tests has, and how many cycles.
const RUNS: (u64, i64) = if cfg!(miri) { (1, 25) } else { (15, 2000) };

/// The seeds are shared by four tests, which run at the same time.
fn random(part: u64) {
    let (seeds, steps) = RUNS;
    (part * seeds..(part + 1) * seeds).for_each(|seed| random_refs(seed, steps));
}

#[test]
fn random_references_agree_with_the_model_0() {
    random(0);
}

#[test]
fn random_references_agree_with_the_model_1() {
    random(1);
}

#[test]
fn random_references_agree_with_the_model_2() {
    random(2);
}

#[test]
fn random_references_agree_with_the_model_3() {
    random(3);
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
    let (seeds, steps) = if cfg!(miri) { (1, 15) } else { (20, 1000) };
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
            |_, result: In<'_, Dict<i64>>| {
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
