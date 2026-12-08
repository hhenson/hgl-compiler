//! Selects the target that emits, builds and executes a checked program.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::ValueEnum;
use hgl_analyser::Program;
use hgl_diagnostics::Diagnostics;
use hgl_runner::Selection;
use hgl_source::SourceMap;

use crate::{BuildArgs, RunArgs, TestArgs, hgraph::Hgraph};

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

/// The target operations used by the CLI. Each driver reports its command's
/// result and returns the exit status.
pub(crate) trait TargetDriver {
    /// Transpiles the checked program and writes the emitted files.
    fn emit(
        &self,
        program: &Program,
        sources: &SourceMap,
        diagnostics: Diagnostics,
        out: &Path,
    ) -> ExitCode;

    /// Builds or reuses the requested artifacts without running them.
    fn build(&self, arguments: &BuildArgs) -> ExitCode;

    /// Clears generated artifacts and rebuilds them under the same lock.
    /// This is the `hgl build --clean` operation.
    fn clean(&self, arguments: &BuildArgs) -> ExitCode;

    /// Builds or reuses the selected application and runs it or describes its debug launch.
    fn run(&self, arguments: &RunArgs) -> ExitCode;

    /// Checks and runs the selected cases or describes their debug launch.
    fn test(
        &self,
        arguments: &TestArgs,
        selection: &Selection,
        paths: Option<&[PathBuf]>,
    ) -> ExitCode;

    /// Handles the private child process entry that passes on the build lock.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_build_child(&self, parent: u32, program: &Path, arguments: &[OsString]) -> ExitCode;
}
