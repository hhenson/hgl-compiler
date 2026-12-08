//! Selects the target that emits, builds and executes a checked program.

use clap::ValueEnum;
use hgl_driver::target::TargetDriver;
use hgl_hgraph_driver::Hgraph;

/// The target selected by the command line. `ValueEnum` supplies the names
/// accepted by `--target`.
#[derive(Clone, Copy, Default, ValueEnum)]
pub(crate) enum Target {
    /// C++ against hgraph's C++ API, built with the SDK that
    /// the bundle provides or `HGL_HGRAPH_SDK` and `HGL_HGRAPH_DEPS` name.
    #[default]
    Hgraph,
}

impl Target {
    /// Returns the driver that handles commands for this target.
    pub(crate) fn driver(self) -> &'static dyn TargetDriver {
        match self {
            Self::Hgraph => &Hgraph,
        }
    }
}
