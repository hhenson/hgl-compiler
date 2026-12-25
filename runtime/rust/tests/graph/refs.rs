//! Graphs whose nodes give references (TIME-10, END-10).

use crate::common::refs::CASES;
use crate::common::refs_model::random_refs;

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
