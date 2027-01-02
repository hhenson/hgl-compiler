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
//! - A node may have a [`Timer`]: a source its [`Wakes`], and any other node a
//!   [`Scheduler`] (its wakes are in `pending`) or an [`Alarm`]. [`Sched`] is what
//!   the instances of a run share: the time, and hints (`hints`) of where a wake
//!   may be. It chooses the next cycle.
//! - A node that switches its inputs on and off as it runs holds an [`Activity`]
//!   (`activity`).
//! - [`Run`] is a graph with its own `Sched`: what a program runs.
//! - [`Given`] is what a run is given: its clock, its log (`log`) and its store
//!   ([`Store`]). A node reaches them through [`Cx`]. [`RunConfig`] gives the bounds of a
//!   run. With the feature `work-counts` a [`Run`] says how much [`Work`] it did (`work`).
//! - [`Failure`] is the report of a node that failed or panicked.
//! - [`In`] and [`Out`] are the views through which a node reads and writes
//!   (`views`).
//! - [`memory`] holds the values of an instance and the records of a plan.
//!
//! - [`Wiring::capture`] stops a failed child, retains its outputs and
//!   by default starts a fresh child on the next input publication. What the
//!   result observed outside the child it goes on observing (`beyond`).
//! - [`CapturedError`] is an `error` of HGL as a value (`error`), and [`Outcome`] a
//!   `result` whose failure is one.
//! - [`Wiring::map`] is a node that holds a graph for each key (`host`). The
//!   graphs of a run and those of a `map` start, walk and end alike (`graph`),
//!   and `outer` is what the inner ones see of those around.
//! - [`Layouts`] holds what wiring makes for the calls on one round of a
//!   dispatch, each layout once and by number (`layouts`).
//! - [`Ref`] is a result that names an endpoint, and [`Wiring::follow`] what
//!   leads its readers there (`refs`). A member of a `map` that follows a key of
//!   a dictionary around it wakes for that key alone (`wants`).
//! - [`Feed`] and [`Wiring::subscription`] link service clients to an
//!   adaptor. A subscription gathers one set of keys across the root and
//!   its members, with [`Wiring::feedback_subscription`] for a delayed input.
//! - [`Wiring::mesh`] is a node that holds the members of joined meshes
//!   (`host/mesh`). They ask each other in line, and an [`Asks`] is for
//!   everybody else, whose keys reach the mesh in the next cycle.
//! - [`Source`] drives a source body from one [`Yield`] to the next.
//! - [`composite`] has the structs, tuples and fixed lists that a node reads or
//!   gives, each part in place, and [`Wiring::parts`] the parts of an output.
//! - [`collections`] has the changes of a set or a dictionary as ordinary values: what
//!   a node publishes, a trace gives and a test records.
//! - [`StructWire`] is a connection of a struct while a graph is built (`shape`):
//!   it keeps the leaf under an abstract parent, and is no node.
//! - [`Wiring::replay`] is a source of the engine's own: it publishes the values
//!   of a list, each at its time (`replay`). A test gives its traces so.
//!
//! Nothing comes in from outside, and nothing waits: a caller that follows a clock gives its time to [`Driver`].
//!
//! A panic in a node ends the graph as a failure does, with every `stop`. So
//! the engine needs `panic = "unwind"`, the default. It does not compile under
//! `abort`.
//!
//! The four files that implement `memory` interpret the bytes of a frame.
//! The macros and type registrations in `stored.rs` establish which types
//! can lie there. These are the two places that write `unsafe` in the engine.
//! The crate denies it elsewhere, and generated code forbids it.
//!
//! Linux CI runs this crate's tests under Miri with the nightly named in
//! `runtime/rust/miri-nightly`. To raise the date, change that file. The step
//! `engine-miri` tries it: in the pull request's own gate, or by name while a
//! single change only compiles.

/// The programs of the tests in `tests/`, for those that need the engine's own
/// [`trial`]. They name it as another crate does.
#[cfg(test)]
extern crate self as hgl_engine;
mod activity;
mod alarm;
mod beyond;
mod branch;
mod capture;
pub mod collections;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
#[allow(unsafe_code, reason = "`stored!` writes it, in another crate unseen")]
#[allow(dead_code, reason = "these tests take some of the programs")]
mod common;
pub mod composite;
mod config;
mod due;
mod error;
mod failure;
mod flow;
mod fold;
mod given;
mod graph;
mod hints;
mod host;
mod instance;
mod keep;
mod layouts;
mod log;
#[allow(
    unsafe_code,
    reason = "the one module that sees bytes of a block as values"
)]
pub mod memory;
mod numbers;
mod outer;
mod pending;
mod piece;
mod places;
mod plan;
mod probe;
mod publications;
mod refs;
#[cfg(doctest)]
mod refused;
mod replay;
mod reserve;
mod roles;
mod run;
mod sched;
mod scheduler;
mod services;
mod shape;
mod source;
mod store;
#[allow(unsafe_code, reason = "establishes which types may lie in a frame")]
mod stored;
#[doc(hidden)]
pub mod table;
mod tolerance;
#[cfg(test)]
mod trial;
pub mod types;
mod views;
mod wakes;
mod wants;
mod whole;
pub mod window;
mod wiring;
mod work;

pub use activity::Activity;
pub use alarm::Alarm;
pub use branch::{BranchResult, BranchWires};
pub use config::{Bounds, RunConfig, Settings, StackStart};
pub use error::{CapturedError, Outcome};
pub use failure::{Detail, Failure, Failures, Path, Phase, Step};
pub use given::{Clock, ComputerClock, Given, HostClock};
pub use host::{Join, mesh};
pub use instance::Instance;
pub use layouts::{LayoutNumber, Layouts};
pub use log::{Level, LogRecord, Logger, Said};
pub use memory::{Stored, Wakes};
pub use piece::{Cx, Fault, Inputs, NodeDesc, Parts, Piece, Place};
pub use plan::Plan;
pub use refs::{Fields, Keyed, Named, Ref, Selected};
pub use run::{ClockSource, Run};
pub use sched::{Driver, FOREVER, InstanceId, Instances, Next, Refusal, Sched, Shared};
pub use scheduler::Scheduler;
pub use services::{Feed, Subscription};
pub use shape::{StructPart, StructType, StructWire, UnknownStruct};
pub use source::{Late, Source, Yield};
pub use store::Store;
pub use table::endpoint::{Dict, Exits, Key};
pub use table::set::Set;
pub use tolerance::Tolerance;
pub use views::{In, NEVER, Out, Time};
pub use wakes::Timer;
pub use wiring::Captured;
pub use wiring::{Asks, Implementations};
pub use wiring::{Cases, Connection, Selector, Signal};
pub use wiring::{NodeId, Splits, Storage, Wire, Wiring};
pub use wiring::{ReduceStep, Reduction};
pub use work::Work;
