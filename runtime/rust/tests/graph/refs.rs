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
