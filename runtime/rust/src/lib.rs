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
//!   (`due`) once a cycle, and ends it. The rest of a run goes on without it.
//! - [`Wakes`] is the timer of a node, and [`Sched`] what the instances of a run
//!   share: the time, and hints (`hints`) of where a wake may be. It chooses
//!   the next cycle.
//! - [`Run`] is a graph with its own `Sched`: what a program runs.
//! - [`Failure`] is the report of a node that failed or panicked.
//! - [`In`] and [`Out`] are the views through which a node reads and writes
//!   (`views`).
//! - [`memory`] holds the values of an instance and the records of a plan.
//!
//! There are no nested graphs yet, nothing comes in from outside, and nothing
//! waits: a caller that follows a clock gives its time.
//!
//! A panic in a node ends the graph as a failure does, with every `stop`. So
//! the engine needs `panic = "unwind"`, the default. It does not compile under
//! `abort`.
//!
//! `unsafe` stands in `memory` and in what [`stored!`] writes, and nowhere
//! else. The crate denies it, and generated code forbids it.

mod due;
mod failure;
mod flow;
mod hints;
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
mod run;
mod sched;
mod stored;
mod views;
mod wakes;
mod wiring;

pub use failure::{Failure, Failures, Path, Phase};
pub use instance::Instance;
pub use memory::{Stored, Wakes};
pub use piece::{Cx, Fault, Inputs, NodeDesc, Parts, Piece, Place};
pub use plan::Plan;
pub use run::Run;
pub use sched::{Driver, FOREVER, InstanceId, Instances, Next, Refusal, Sched};
pub use views::{In, NEVER, Out, Time};
pub use wiring::{NodeId, Storage, Wire, Wiring};
