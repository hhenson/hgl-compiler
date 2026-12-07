//! The immutable inputs of a typing read, supplied by the analyser driver.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hgl_diagnostics::Location;
use hgl_source::FileId;

use super::{Anonymous, GuardedPackFaults, PackInputs, Tables, Typer};
use crate::hir::{Callee, Expr};
use crate::program::{Binding, Declaration, Module, Program};
use crate::types::{Argument, CallArguments, Signature, Type};

/// The kind of body supplied by the driver, including for nested reads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum BodyKind {
    /// A reader outside a test block or application store.
    #[default]
    Ordinary,
    /// A named simulation test (TST-3).
    Test,
    /// A named test that may also use `run` and inject `run_config` (TST-17).
    IntegrationTest,
    /// The statements before an application's run (UNIT-14).
    ApplicationStore,
}

/// Concrete arguments shared by the readers of one instance or trial.
pub(super) type InstanceArguments = Rc<[(Location, Argument)]>;

/// Inputs supplied when a read needs an instance or a restricted result view.
#[derive(Clone, Default)]
pub(super) struct InstanceInputs<'a> {
    /// What the instance supplies for the declaration's generic parameters.
    pub(super) arguments: Option<InstanceArguments>,
    /// Locations where a written generic takes a type the instance has no result for (GEN-1).
    pub(super) absent_type_uses: Option<&'a HashMap<(FileId, u32), Location>>,
    /// Written pack lookups reported only when their guard selects them (CTRL-16).
    pub(super) guarded_pack_faults: Option<&'a GuardedPackFaults>,
    /// Call results unavailable when reading a body for independent calls.
    pub(super) unsettled_results: Option<&'a HashSet<Location>>,
    /// Known const parameter values by lexical binding.
    pub(super) const_inputs: &'a [(Location, Expr)],
    /// Concrete value and type pack entries.
    pub(super) pack_inputs: Option<PackInputs<'a>>,
    /// Compile-time callbacks available to forwarded calls.
    pub(super) pack_functions: &'a [(usize, Callee)],
}

/// The lexical and instance inputs shared by reference during a body read.
#[derive(Clone)]
pub(super) struct Env<'a> {
    /// The program seen by this read.
    pub(super) program: &'a Program,
    /// The module containing the declaration.
    pub(super) module: &'a Module,
    /// The file containing the declaration.
    pub(super) file: FileId,
    /// The enclosing named declaration, also for reads of its anonymous bodies.
    pub(super) declaration: &'a Declaration,
    /// The enclosing declaration's signature.
    pub(super) signature: &'a Signature,
    /// The kind of enclosing body.
    pub(super) body: BodyKind,
    /// The innermost anonymous function's signature and lexical boundary.
    pub(super) anonymous: Option<Anonymous>,
    /// What each name resolved to (UNIT-10).
    pub(super) bindings: &'a HashMap<(FileId, u32), &'a Binding>,
    /// What each written type means.
    pub(super) written: &'a HashMap<(FileId, u32), &'a Type>,
    /// Generic arguments by the start of the call's callee (GEN-8).
    pub(super) calls: &'a HashMap<(FileId, u32), &'a CallArguments>,
    /// The test-only candidates visible in this read (TST-1).
    pub(super) test_candidates: Option<crate::TestCandidateScope>,
    /// What the concrete instance or an independent read supplies.
    pub(super) inputs: InstanceInputs<'a>,
}

impl<'a> Env<'a> {
    /// Creates the lexical environment of a declaration.
    pub(super) fn new(
        program: &'a Program,
        module: &'a Module,
        declaration: &'a Declaration,
        signature: &'a Signature,
        tables: Tables<'a>,
    ) -> Self {
        Self {
            program,
            module,
            file: module.files[declaration.file].file,
            declaration,
            signature,
            body: BodyKind::Ordinary,
            anonymous: None,
            bindings: tables.bindings,
            written: tables.written,
            calls: tables.calls,
            test_candidates: declaration
                .test_only
                .then(|| crate::TestCandidateScope::of(program, module))
                .flatten(),
            inputs: InstanceInputs::default(),
        }
    }

    /// Uses the calling test's candidates where supplied (TST-1).
    pub(super) fn with_test_candidates(
        self,
        candidates: Option<crate::TestCandidateScope>,
    ) -> Self {
        Self {
            test_candidates: candidates.or(self.test_candidates),
            ..self
        }
    }

    /// Supplies the generic arguments of an instance or a selection trial.
    pub(super) fn with_arguments(self, arguments: InstanceArguments) -> Self {
        Self {
            inputs: InstanceInputs {
                arguments: Some(arguments),
                ..self.inputs
            },
            ..self
        }
    }

    /// Whether this is a named test of either kind (TST-3).
    pub(super) fn testing(&self) -> bool {
        matches!(self.body, BodyKind::Test | BodyKind::IntegrationTest)
    }

    /// Whether this is an integration test (TST-17).
    pub(super) fn integration(&self) -> bool {
        self.body == BodyKind::IntegrationTest
    }

    /// Whether this is an application store (UNIT-14).
    pub(super) fn applying(&self) -> bool {
        self.body == BodyKind::ApplicationStore
    }

    /// The instance's generic arguments, empty for a lexical read.
    pub(super) fn instance(&self) -> &[(Location, Argument)] {
        self.inputs.arguments.as_deref().unwrap_or_default()
    }

    /// The lexical identities of the declaration's generic parameters, in signature order.
    pub(super) fn generic_locations(&self) -> Vec<Location> {
        self.signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect()
    }
}

/// Restores the enclosing environment after a nested body or selection trial.
struct EnvGuard<'read, 'a> {
    typer: &'read mut Typer<'a>,
    saved: Rc<Env<'a>>,
}

impl Drop for EnvGuard<'_, '_> {
    fn drop(&mut self) {
        std::mem::swap(&mut self.typer.env, &mut self.saved);
    }
}

impl<'a> Typer<'a> {
    /// Reads with a separate environment while retaining the surrounding flow.
    pub(super) fn with_env<R>(&mut self, env: Env<'a>, read: impl FnOnce(&mut Self) -> R) -> R {
        let saved = std::mem::replace(&mut self.env, Rc::new(env));
        let guard = EnvGuard { typer: self, saved };
        // Reborrow the reader while the guard retains the enclosing environment.
        read(&mut *guard.typer)
    }
}
