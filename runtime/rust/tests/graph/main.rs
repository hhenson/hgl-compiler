//! Graphs on the engine, wired by hand in the calls that generated code will
//! make. Everything here is outside the engine and forbids `unsafe`: what is
//! public is enough to write a program.

#![forbid(unsafe_code)]

#[path = "../common/mod.rs"]
#[macro_use]
#[expect(dead_code, reason = "the counts and the bench have the rest")]
mod common;
mod activity;
mod branch_parts;
mod branches;
mod capture;
mod composites;
mod drivers;
mod ending;
mod given;
mod hooks;
mod keys;
mod map_ends;
mod map_forms;
mod maps;
mod mesh;
mod misuse;
mod nodes;
mod order;
mod panics;
mod programs;
mod reduce;
mod reduce_graphs;
mod refs;
mod rewalk;
mod selections;
mod signals;
mod sources;
mod timed;
mod timers;
mod traces;
mod unused;
mod waits;
mod waking;
mod windows;

/// Print each case just before running it, in table order.
fn run_cases(cases: &[(&str, fn())]) {
    for (name, run) in cases {
        println!("{name}");
        run();
    }
}

/// Each of four tests runs a consecutive range of seeds for its model.
fn run_model(part: u64, run: impl Fn(u64, i64)) {
    let (seeds, steps) = if cfg!(miri) { (1, 10) } else { (15, 2000) };
    for seed in part * seeds..(part + 1) * seeds {
        run(seed, steps);
    }
}
