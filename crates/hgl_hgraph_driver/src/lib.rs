//! Drives the hgraph transpiler and builds or runs its native artifacts.
//! The driver owns the SDK, toolchain, workspace, and process lifecycle.

mod hgraph;
#[cfg(all(test, unix))]
#[path = "../../hgl_driver/tests/support/executable.rs"]
mod test_executable;

use hgl_driver::program::{chosen_application, prepare_program};
use hgl_driver::report::{
    count, print_empty_test_selection, print_outcomes, print_problems, print_report,
    print_test_prevention, report, write_problems,
};
use hgl_driver::source::{Parsed, ProgramSources, parse_test_sources};
use hgl_driver::target::{BuildArgs, BuildFormat, LimitArgs, RunArgs, TestArgs};
use hgl_driver::{EXIT_FAILED, EXIT_REJECTED, case_outcome, replace, target};

pub use hgraph::Hgraph;

/// The compiler version displayed with this target's pinned SDK tag.
pub const COMPILER_VERSION_WITH_SDK: &str = concat!(
    env!("CARGO_PKG_VERSION"),
    " (hgraph ",
    env!("HGL_HGRAPH_TAG"),
    ")"
);
