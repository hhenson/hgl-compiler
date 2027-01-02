//! Shared command inputs, program preparation, and reporting for the CLI
//! and its targets. This crate calls the front-end stages and defines the
//! target interface used after checking or when reusing a cached build.

pub mod case_outcome;
pub mod case_results;
pub mod cases;
pub mod checked;
pub mod digest;
pub mod launch;
pub mod notice;
pub mod program;
pub mod progress;
pub mod record;
pub mod replace;
pub mod report;
pub mod results;
pub mod source;
pub mod stdout;
pub mod target;
pub mod tree;

/// The source was rejected.
pub const EXIT_REJECTED: u8 = 1;
/// The command could not run.
pub const EXIT_FAILED: u8 = 2;
