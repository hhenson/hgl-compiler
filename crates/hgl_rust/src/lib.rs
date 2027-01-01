//! The hgl-rust target: an analysed program to Rust against the engine in
//! `runtime/rust`. The design is in `docs/design/hgl-rust/`.
//!
//! This is a transpiler, the last stage of the pipeline. It takes the lowered
//! program and gives Rust source: a crate for each module, and the `main` of
//! one executable that runs the program's tests. Building and running belong
//! to the adjacent `hgl_rust_driver`, which also writes the manifests.
//!
//! Graphs, scalar value functions, basic written nodes, ordinary assertions,
//! literal trace comparisons and `assert raises` share the same scalar rules.
//! Unsupported pieces are reported where they stand and left out with their callers.
//!
//! - `names`: the Rust names of crates, functions, tests and locals.
//! - `collections`: the Rust types of sets and dictionaries.
//! - `composites`: the Rust types of structs, tuples and fixed lists.
//! - `graphs`: a graph's function, with the nodes of its lifted calls, and the call
//!   an `eval` makes. A connection of a struct is written in `graphs::structs`, and
//!   an `if` or a `switch` over a connection in `graphs::branches`, one with several
//!   results in `graphs::results`, a `map` over dictionaries in `graphs::maps`, and a
//!   `capture` in `graphs::captures`. What a graph does with the run's
//!   store is in `graphs::store`.
//! - `homes`: the crate in which each function is written.
//! - `natives`: core's native candidates that are written, and the Rust of each.
//! - `nodes`: a written node's interface, guards and hooks. What it keeps is written in
//!   `nodes::cells`, and what it has of its run in `nodes::capabilities`. A call of `format` is
//!   written in `nodes::format`, a read of a list or a window in `nodes::lists`, and
//!   a part of an input or a value put together in `nodes::parts`, and what is read
//!   and published of a set or a dictionary in `nodes::keyed`, and what changes a local in
//!   place in `nodes::changes`. `nodes::repr` has the
//!   Rust types of ordinary values, and `nodes::ordinary` what makes, reads and compares
//!   those that hold others. `nodes::outcomes` has an `error` and a `result`, and
//!   `nodes::sources` the sources.
//! - `program`: which pieces can be written, the crates and the `main`.
//! - `reasons`: the named refusals. `graphs`, `graphs::loops`, `graphs::test_body`,
//!   `nodes::capabilities`, `nodes::parts` and `nodes::values` refuse with them alone, but
//!   for what the other submodules give as text, and `program` refuses with one what no crate
//!   can hold.
//! - `windows`: the Rust types of rolling windows.
//! - [`runtime`]: the sources that `hgl` carries.
//!
//! It reads no expression and no callee of the typed tree (`tests/boundary.rs`).

mod collections;
mod composites;
mod designations;
mod graphs;
mod homes;
mod names;
mod natives;
mod nodes;
mod program;
mod reasons;
// The engine's own file: its limits are written there alone.
#[path = "../../../runtime/rust/src/roles.rs"]
mod roles;
pub mod runtime;
#[cfg(test)]
mod tests;
mod windows;

use std::time::Duration;

use hgl_diagnostics::{Diagnostic, Diagnostics, Location};
use hgl_lower::Lowered;
use hgl_lower::instances::CallableLimits;

/// The name `--target` takes for this target.
pub const TARGET: &str = "hgl-rust";

/// FN-17: the bounds on copied callable bodies. They are the hgraph target's,
/// so that `check` and `test` accept the same programs on both.
pub const CALLABLE_LIMITS: CallableLimits = CallableLimits {
    size: 200_000,
    total: 2_000_000,
    depth: 512,
    growth: 64,
};

/// CTRL-5: the passes of loops that return that one graph may hold, the hgraph
/// target's too.
pub const RETURNING_PASSES: usize = 128;

/// The codes of this target's own diagnostics, which are local to the compiler.
pub mod codes {
    /// A form the target does not write yet.
    pub const UNSUPPORTED: &str = "target.unsupported";
}

/// The package of the executable, whose `main` runs the program's tests.
pub const PROGRAM: &str = "hgl_program";

/// One file the target writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Where it goes in the workspace, with `/` between its parts.
    pub path: String,
    /// Its text.
    pub text: String,
}

/// What the target wrote for a program.
#[derive(Debug, Clone, Default)]
pub struct Output {
    /// The sources: those of each crate, and the `main`. The driver adds the
    /// manifests and the carried crates.
    pub files: Vec<File>,
    /// The generated crates: one for each module of which something is
    /// written, and [`PROGRAM`] where a test can be run.
    pub crates: Vec<Crate>,
    /// The named tests of the program, in the order of its modules and then as
    /// declared, those that cannot be run among them.
    pub tests: Vec<Test>,
}

/// A generated crate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crate {
    /// Its package.
    pub name: String,
    /// The packages it uses, generated or carried ([`runtime::CRATES`]), and no
    /// other: Cargo warns of one that is not used.
    pub uses: Vec<String>,
}

impl Crate {
    /// Its directory in the workspace.
    pub fn directory(&self) -> String {
        directory(&self.name)
    }
}

/// The directory of a package, generated or carried, in the workspace.
pub fn directory(package: &str) -> String {
    let mut carried = runtime::CRATES.iter();
    match carried.find(|carried| carried.name == package) {
        Some(carried) => carried.directory.to_string(),
        None if package == PROGRAM => "program".to_string(),
        None => format!("crates/{package}"),
    }
}

/// A named test as the target wrote it.
#[derive(Debug, Clone)]
pub struct Test {
    /// The path of its module.
    pub module: String,
    /// Its name.
    pub name: String,
    /// True for an integration test (TST-17), which has a time limit.
    pub integration: bool,
    /// The limit `@timeout(...)` gives the test, where it writes one.
    pub timeout: Option<Duration>,
    /// The first form the test needs that the target does not write yet.
    /// `None` for a test that can be run.
    pub blocked: Option<Diagnostic>,
    /// Where each statement starts, in order. The generated test tells
    /// the host its statement number, counting from one (ERR-1, TST-3).
    pub statements: Vec<Location>,
}

impl Test {
    /// What names the test (TST-15): `module.path::name`.
    pub fn identity(&self) -> String {
        format!("{}::{}", self.module, self.name)
    }

    /// How long the test may run, by the host clock (TST-17): an integration
    /// test for what `@timeout(...)` says, or one minute. `None` for one with
    /// no limit.
    pub fn limit(&self) -> Option<Duration> {
        self.integration
            .then(|| self.timeout.unwrap_or(hgl_analyser::INTEGRATION_LIMIT))
    }
}

/// Writes the lowered program as Rust.
///
/// `lowered` is made under the limits that its caller gives ([`Lowered::limits`]). Each
/// form that is not written is reported to `diagnostics` where it stands, and
/// blocks the tests that reach it. One in a function of core is reported at the
/// call that a program or a test of core makes (UNIT-11).
pub fn transpile(lowered: &Lowered, diagnostics: &mut Diagnostics) -> Output {
    program::output(lowered, diagnostics)
}
