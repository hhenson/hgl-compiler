//! Graphs on the engine, wired by hand in the calls that generated code will
//! make. Everything here is outside the engine and forbids `unsafe`: what is
//! public is enough to write a program.

#![forbid(unsafe_code)]

#[path = "../common/mod.rs"]
mod common;
mod drivers;
mod ending;
mod hooks;
mod misuse;
mod nodes;
mod order;
mod panics;
mod programs;
mod timed;
mod timers;
mod unused;
mod waking;
