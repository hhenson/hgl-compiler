//! What a command reads before it analyses: source discovery, the library
//! tree of each file, the parsed program with core, and the progress shown.
//!
//! ```text
//! roots --[hgl_inputs: find, read, parse]--> (hgl_analyser) --> ... --> [hgl_driver]
//! ```
//!
//! `hgl_driver` gives these modules on under its own name, for the CLI and
//! the targets. They are a crate of their own, below lowering, so that the
//! tests of `hgl_analyser` and `hgl_runner` read a program as the commands do
//! and do not build `hgl_lower` (#5591).

pub mod progress;
pub mod source;
pub mod tree;

/// The command could not run.
pub const EXIT_FAILED: u8 = 2;
