//! What the services of a program need of a target, decided once for
//! every target. Part of lowering.
//!
//! * [`flow`]: which connections reach which in a graph that calls or
//!   serves them (SVC-23, SVC-25, SVC-39).

pub mod flow;
