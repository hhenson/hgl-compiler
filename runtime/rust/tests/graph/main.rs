//! Graphs on the engine, wired by hand in the calls that generated code will
//! make. Everything here is outside the engine and forbids `unsafe`: what is
//! public is enough to write a program.

#![forbid(unsafe_code)]

mod activity;
#[path = "../common/mod.rs"]
#[macro_use]
#[expect(dead_code, reason = "the counts and the bench have the rest")]
mod common;
mod drivers;
mod ending;
mod given;
mod hooks;
mod map_ends;
mod maps;
mod misuse;
mod nodes;
mod order;
mod panics;
mod programs;
mod refs;
mod rewalk;
mod timed;
mod timers;
mod traces;
mod unused;
mod waits;
mod waking;
