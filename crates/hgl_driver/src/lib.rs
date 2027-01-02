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
pub mod record;
pub mod replace;
pub mod report;
pub mod results;
pub mod stdout;
pub mod target;

// Re-exported, so that `hgl_driver::source` names the module in `hgl_inputs`.
pub use hgl_inputs::{EXIT_FAILED, progress, source, tree};

/// The source was rejected.
pub const EXIT_REJECTED: u8 = 1;
