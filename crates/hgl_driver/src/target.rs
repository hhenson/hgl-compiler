//! Target-independent inputs and operations for the CLI's target drivers.

#[cfg(any(target_os = "linux", target_os = "macos"))]
use std::ffi::OsString;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hgl_analyser::Program;
use hgl_analyser::denied::Denied;
use hgl_diagnostics::Diagnostics;
use hgl_parser::Limits;
use hgl_runner::Selection;
use hgl_source::SourceMap;

use crate::replace::Replacement;
use crate::tree::{SourcePath, SourceTrees};

/// The compiler's limits supplied to a command: of its sources and of lowering.
#[derive(Clone, Copy)]
pub struct LimitArgs {
    /// Maximum nesting of expressions, types, and blocks.
    pub nesting_limit: usize,
    /// Maximum syntax tree depth.
    pub tree_depth_limit: usize,
    /// How much lowering writes out (FN-17, CTRL-5), from the command's
    /// options. Each driver lowers under it.
    pub lowering: hgl_lower::Limits,
}

impl LimitArgs {
    /// The source limits, as the parser takes them.
    pub fn limits(self) -> Limits {
        Limits {
            nesting: self.nesting_limit,
            tree_depth: self.tree_depth_limit,
        }
    }
}

/// The project whose providers are prepared.
pub struct PrepareArgs {
    /// The directory of its `hgl.toml`, which its providers are kept under.
    pub directory: PathBuf,
    /// The name of a manifest. A directory below that has one of its own is
    /// another tree.
    pub manifest: &'static str,
    /// The library cache, where there is one. It may lie in the project,
    /// and is never changed (LIB-11).
    pub cache: Option<PathBuf>,
}

/// The optimisation applied to a generated program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Optimisation {
    /// Compile without optimisation.
    None,
    /// Balance compilation time and runtime performance.
    Normal,
    /// Use the target's highest standard optimisation level.
    Full,
}

impl Optimisation {
    /// The CLI spelling, also used to identify cached builds.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Normal => "normal",
            Self::Full => "full",
        }
    }
}

/// The inputs of a build, including a rebuild that first cleans its workspace.
pub struct BuildArgs {
    /// Source roots of the program, each with its tree (LIB-12).
    pub roots: Vec<SourcePath>,
    /// Build the test executables as well.
    pub tests: bool,
    /// Export the generated sources' compilation database.
    pub compile_commands: bool,
    /// Persistent workspace to use in place of the default cache location.
    pub out: Option<PathBuf>,
    /// Include native debug symbols and source locations.
    pub debug: bool,
    /// Format for the build report.
    pub format: BuildFormat,
    /// Application to describe or apply replacements to.
    pub application: Option<String>,
    /// Entry argument replacements (RUN-2).
    pub arguments: Vec<Replacement>,
    /// Run configuration supplied to the application (RUN-6).
    pub config: Vec<Replacement>,
    /// Limits for reading the program's sources.
    pub limits: LimitArgs,
    /// The checks `--deny` asked for.
    pub denied: Vec<Denied>,
    /// The most jobs the native build runs at once, where the command gives it.
    pub jobs: Option<NonZeroUsize>,
    /// Build C++ module units without a precompiled header.
    pub no_pch: bool,
    /// Optimisation of the generated program.
    pub optimisation: Optimisation,
}

/// How a target describes build results.
pub enum BuildFormat {
    /// A human-readable summary.
    Text,
    /// A machine-readable build description.
    Json,
}

/// The inputs of an application run or debug launch.
pub struct RunArgs {
    /// Source roots of the program, each with its tree (LIB-12).
    pub roots: Vec<SourcePath>,
    /// Application to run, or the program's sole application by default.
    pub application: Option<String>,
    /// Entry argument replacements (RUN-2).
    pub arguments: Vec<Replacement>,
    /// Run configuration supplied to the application (RUN-6).
    pub config: Vec<Replacement>,
    /// Parent directory for a debug launch workspace.
    pub debug_build: Option<PathBuf>,
    /// Persistent workspace to use in place of the default cache location.
    pub keep: Option<PathBuf>,
    /// Limits for reading the program's sources.
    pub limits: LimitArgs,
    /// The checks `--deny` asked for.
    pub denied: Vec<Denied>,
    /// The most jobs the native build runs at once, where the command gives it.
    pub jobs: Option<NonZeroUsize>,
    /// Build C++ module units without a precompiled header.
    pub no_pch: bool,
    /// Optimisation of the generated program.
    pub optimisation: Optimisation,
}

/// The build inputs for a run of the selected test cases.
pub struct TestArgs {
    /// Source roots of the program, each with its tree (LIB-12).
    pub roots: Vec<SourcePath>,
    /// Persistent workspace for a test debug launch plan.
    pub debug_build: Option<PathBuf>,
    /// Persistent workspace to use in place of the default cache location.
    pub keep: Option<PathBuf>,
    /// The file to write what each run of a test published to.
    pub record: Option<PathBuf>,
    /// Where to write the case outcomes, when requested.
    pub results_json: Option<PathBuf>,
    /// Limits for reading the program's sources.
    pub limits: LimitArgs,
    /// The checks `--deny` asked for.
    pub denied: Vec<Denied>,
    /// The most jobs the native build runs at once, where the command gives it.
    pub jobs: Option<NonZeroUsize>,
    /// Build C++ module units without a precompiled header.
    pub no_pch: bool,
    /// Optimisation of the generated program.
    pub optimisation: Optimisation,
}

/// The target operations used by the CLI. Each driver reports its command's
/// result and returns the exit status.
pub trait TargetDriver {
    /// The default limits for instancing static function arguments (FN-17). No
    /// target has others, and no command reads them here: each gives its own.
    fn callable_limits(&self) -> hgl_analyser::CallableLimits {
        hgl_lower::Limits::default().callable
    }

    /// The default number of passes of a graph's loops that return (CTRL-5),
    /// which no command reads here either.
    fn returning_passes(&self) -> usize {
        hgl_lower::Limits::default().returning_passes
    }

    /// Transpiles the checked program, lowered under the command's `limits`
    /// (FN-17, CTRL-5), and writes the emitted files.
    /// `trees` gives the tree of each file of `sources`.
    fn emit(
        &self,
        program: &Program,
        sources: &SourceMap,
        trees: &SourceTrees,
        limits: &hgl_lower::Limits,
        diagnostics: Diagnostics,
        out: &Path,
    ) -> ExitCode;

    /// Reports an unsupported prepare command before the CLI reads the sources.
    fn check_prepare(&self) -> Result<(), ExitCode> {
        Ok(())
    }

    /// Writes what the author of the project's native value functions
    /// implements for this target, in the tree of `project` (NATIVE-7). It
    /// writes no library's: `trees` gives the tree of each file.
    fn prepare(
        &self,
        program: &Program,
        sources: &SourceMap,
        trees: &SourceTrees,
        project: &PrepareArgs,
        diagnostics: Diagnostics,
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
        paths: Option<&[SourcePath]>,
    ) -> ExitCode;

    /// Handles the private child process entry that passes on the build lock.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_build_child(&self, parent: u32, program: &Path, arguments: &[OsString]) -> ExitCode;
}
