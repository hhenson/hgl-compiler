//! The engine of the hgl-rust runtime: the library that a Rust program
//! generated from HGL runs on.
//!
//! It is no stage of the compiler, and nothing in the compiler uses it. The
//! design is in `docs/design/hgl-rust/`, `DESIGN.md` first.
//!
//! Its parts, in the order in which a program meets them:
//!
//! - [`Piece`] is the contract of a generated node (`piece`).
//! - [`Wiring`] takes the nodes of a graph and what each one reads.
//! - [`Plan`] is what comes of it: the nodes that the graph uses, their order
//!   and their places in memory. It is made once.
//! - [`Instance`] is a live copy of the graph. It starts it, walks what is due
//!   (`due`) once a cycle, and stops it.
//! - [`In`] and [`Out`] are the views through which a node reads and writes
//!   (`views`).
//! - [`memory`] holds the values of an instance and the records of a plan.
//!
//! There are no timers yet, nor nested graphs: a caller wakes the sources and
//! gives the time of each cycle.
//!
//! `unsafe` stands in `memory` and in what [`stored!`] writes, and nowhere
//! else. The crate denies it, and generated code forbids it.

mod due;
mod flow;
mod instance;
#[allow(
    unsafe_code,
    reason = "the one module that sees bytes of a block as values"
)]
pub mod memory;
mod piece;
mod plan;
#[cfg(doctest)]
mod refused;
mod stored;
mod views;
mod wiring;

pub use instance::{Failure, Instance, Phase};
pub use memory::Stored;
pub use piece::{Cx, Fault, Inputs, NodeDesc, Parts, Piece, Place};
pub use plan::Plan;
pub use views::{In, NEVER, Out, Time};
pub use wiring::{NodeId, Storage, Wire, Wiring};
