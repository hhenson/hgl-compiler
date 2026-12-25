//! The hgl-rust target: an analysed program to Rust against the engine in
//! `runtime/rust`. The design is in `docs/design/hgl-rust/`.
//!
//! This is a transpiler, the last stage of the pipeline. It takes the lowered
//! program and gives Rust source: a crate for each module, and the `main` of
//! one executable that runs the program's tests. Building and running belong
//! to the adjacent `hgl_rust_driver`, which also writes the manifests.
//!
//! **It writes nothing yet.** [`transpile`] says so for each module, and no
//! test can be run. Slice R2 of the plan (`docs/design/hgl-rust/PLAN.md`) fills
//! it. The form it will write is the hand-made program in
//! `crates/hgl_rust_driver/tests/goldens/scalar`, on which the driver is
//! tested until then.

pub mod runtime;

use std::time::Duration;

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use hgl_lower::Lowered;
use hgl_lower::instances::CallableLimits;

/// The name `--target` takes for this target.
pub const TARGET: &str = "hgl-rust";

/// FN-17: the bounds on copied callable bodies. They are the hgraph target's,
/// so that `check` and `test` accept the same programs on both.
pub const CALLABLE_LIMITS: CallableLimits = CallableLimits {
    size: 200_000,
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
    /// The generated crates: one for each module, and [`PROGRAM`] where a test
    /// can be run.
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
    /// Where each of its statements starts, in their order. The generated code
    /// tells the test host the line of the statement it runs, a line of the HGL
    /// source, and a failure is reported at the statement there.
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
/// `lowered` is made under [`CALLABLE_LIMITS`] and [`RETURNING_PASSES`]. For now
/// every test is blocked, and each module but core's is reported to
/// `diagnostics` as not written.
pub fn transpile(lowered: &Lowered, diagnostics: &mut Diagnostics) -> Output {
    let program = lowered.program;
    let core = program.core();
    let mut output = Output::default();
    for (index, module) in program.modules.iter().enumerate() {
        let Some(at) = module.path_at() else {
            continue;
        };
        let what = if module.application {
            "application"
        } else {
            "module"
        };
        let unwritten = Diagnostic::error(
            Category::Build,
            Code::Local(codes::UNSUPPORTED),
            at,
            format!(
                "the {TARGET} target does not write {what} `{}` yet",
                module.path
            ),
        );
        output.tests.extend(module.tests.iter().map(|test| {
            Test {
                module: module.path.clone(),
                name: test.name.clone(),
                integration: test.integration,
                // A duration literal is never negative (LEX-7).
                timeout: test
                    .timeout
                    .map(|micros| Duration::from_micros(micros.unsigned_abs())),
                blocked: Some(unwritten.clone()),
                statements: Vec::new(),
            }
        }));
        if Some(index) != core {
            diagnostics.emit(unwritten);
        }
    }
    output
}
