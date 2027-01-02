//! Registers the compiler's target drivers and supplies the CLI's target names.
//! The selected driver emits, builds and executes a checked program.

use clap::ValueEnum;
use hgl_driver::target::TargetDriver;
use hgl_hgraph_driver::Hgraph;
use hgl_rust_driver::HglRust;

/// The compiler version displayed with the default target's SDK pin.
pub const COMPILER_VERSION: &str = hgl_hgraph_driver::COMPILER_VERSION_WITH_SDK;

/// The target selected by the command line. `ValueEnum` supplies the names
/// accepted by `--target`.
#[derive(Clone, Copy, Default, ValueEnum)]
pub enum Target {
    /// C++ against hgraph's C++ API, built with the SDK that
    /// the bundle provides or `HGL_HGRAPH_SDK` and `HGL_HGRAPH_DEPS` name.
    #[default]
    Hgraph,
    /// Experimental Rust target against the engine the compiler carries.
    /// It emits Cargo workspaces and runs tests for the supported subset.
    #[value(hide = true)]
    HglRust,
}

impl Target {
    /// Returns the driver that handles commands for this target.
    pub fn driver(self) -> &'static dyn TargetDriver {
        match self {
            Self::Hgraph => &Hgraph,
            Self::HglRust => &HglRust,
        }
    }
}
