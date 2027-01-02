//! The immutable inputs of a typing read, supplied by the analyser driver.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hgl_diagnostics::Location;
use hgl_source::FileId;

use super::dependent_packs::{MemberFault, PackTypes};
use super::{Anonymous, GuardedPackFaults, PackInputs, Tables, Typer};
use crate::body::{OwnerId, TermKey, Use};
use crate::hir::{Callee, EndpointOperation, Expr};
use crate::program::{Declaration, Module, Phase, Program};
use crate::substitution::Specialization;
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
    /// A `bind` of a named test of either kind, one of the test's own
    /// statements read alone (TST-3, SVC-11).
    TestBind,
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
    pub(super) absent_type_uses: Option<&'a HashMap<TermKey, Location>>,
    /// Written pack lookups reported only when their guard selects them (CTRL-16).
    pub(super) guarded_pack_faults: Option<&'a GuardedPackFaults>,
    /// The written types that are read as unknown, as a size in each is at
    /// fault, with what each is but for that (ERR-9).
    pub(super) faulty_sizes: Option<&'a HashMap<TermKey, Type>>,
    /// Annotations in unjudged branches of a default whose written type can
    /// still fail a size check once a loop pass supplies its bindings
    /// (ERR-9, GEN-7j, #5925).
    pub(super) branch_size_candidates: Option<&'a HashSet<TermKey>>,
    /// Call results unavailable when reading a body for independent calls.
    pub(super) unsettled_results: Option<&'a HashSet<crate::body::Site>>,
    /// The nullable types the declared body settled for its calls' result
    /// parameters, each with that parameter of the callee, by call (GEN-8).
    pub(super) settled_results: Option<&'a HashMap<Location, (Location, Type)>>,
    /// The types with the parts of a key that the declared body gave the type
    /// parameters of its calls' callees, by call and parameter (TYPE-25.7).
    pub(super) settled_keys: Option<&'a crate::program::KeyArguments>,
    /// Known const parameter values by lexical binding.
    pub(super) const_inputs: &'a [(Location, Expr)],
    /// GEN-7j: a branch trial can know some entries and still need
    /// declaration typing for other packs or an open key.
    pub(super) partial_pack_entries: bool,
    /// Concrete value and type pack entries.
    pub(super) pack_inputs: Option<PackInputs<'a>>,
    /// The type packs of the instance (GEN-10, GEN-17).
    pub(super) type_packs: Option<&'a PackTypes<'a>>,
    /// Compile-time callbacks available to forwarded calls.
    pub(super) pack_functions: &'a [(usize, Callee)],
    /// A field's default read only for a constant key (EXPR-9). A key in it
    /// reads no further default so, which could be this one again.
    pub(super) key_default: bool,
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
    /// The exact scope of a cold query outside any declaration or instantiation.
    pub(super) query_root: Option<crate::body::Site>,
    /// The enclosing declaration's signature.
    pub(super) signature: &'a Signature,
    /// The kind of enclosing body.
    pub(super) body: BodyKind,
    /// The innermost anonymous function's signature and lexical boundary.
    pub(super) anonymous: Option<Anonymous>,
    /// What each written type means.
    pub(super) annotations: &'a HashMap<TermKey, &'a Type>,
    /// Generic arguments by their owning application (GEN-8).
    pub(super) applications: &'a HashMap<TermKey, &'a CallArguments>,
    /// The view of the program's candidates in this read (TST-1, UNIT-14).
    pub(super) test_candidates: Option<crate::TestCandidateScope>,
    /// What the concrete instance or an independent read supplies.
    pub(super) inputs: InstanceInputs<'a>,
}

impl<'a> Env<'a> {
    /// The written type in this reading, projected for an instance (GEN-7).
    pub(super) fn written_of(&self, owner: OwnerId, used: Use) -> Option<&'a Type> {
        self.written_at(self.tree().annotation_key(owner, used))
    }

    /// The written type of `key` in this reading.
    pub(super) fn written_at(&self, key: TermKey) -> Option<&'a Type> {
        self.annotations.get(&key).copied()
    }

    /// GEN-3, ERR-9: the type written at `key`, for the structs it applies:
    /// also one that [`Self::written_at`] gives as unknown for a faulty size.
    pub(super) fn applied_at(&self, key: TermKey) -> Option<&'a Type> {
        let faulty = self.inputs.faulty_sizes.and_then(|types| types.get(&key));
        faulty.or_else(|| self.written_at(key))
    }

    /// GEN-8: explicit arguments in this lexical or concrete reading.
    pub(super) fn call_of(&self, owner: OwnerId, used: Use) -> Option<&'a CallArguments> {
        self.call_at(self.tree().annotation_key(owner, used))
    }

    /// GEN-8: the explicit arguments of the application `key`.
    pub(super) fn call_at(&self, key: TermKey) -> Option<&'a CallArguments> {
        self.applications.get(&key).copied()
    }

    /// Position of this declaration in the module, if it has one.
    pub(super) fn declaration_index(&self) -> Option<usize> {
        self.module
            .declarations
            .iter()
            .position(|declaration| std::ptr::eq(declaration, self.declaration))
    }

    /// The phase of the declaration being read, or none for a stand-in.
    pub(super) fn declaration_phase(&self) -> Option<Phase> {
        self.module
            .phases
            .get(self.declaration_index()?)
            .copied()
            .flatten()
    }

    /// CTRL-16: a pack member fault held until its branch is read.
    pub(super) fn guarded_fault(
        &self,
        owner: OwnerId,
        used: Use,
    ) -> Option<&'a (Location, MemberFault)> {
        self.inputs
            .guarded_pack_faults?
            .get(&self.tree().annotation_key(owner, used))
    }

    /// GEN-1: a use that requires an absent result to supply a type.
    pub(super) fn absent_type(&self, owner: OwnerId, used: Use) -> Option<Location> {
        self.inputs
            .absent_type_uses?
            .get(&self.tree().annotation_key(owner, used))
            .copied()
    }

    /// The immutable tree shared by lexical and instance reads.
    pub(super) fn tree(&self) -> &'a crate::body::BodyStore {
        &self.program.body_tree
    }

    /// The declaration, statement, or cold-query occurrence being read.
    pub(super) fn read_root(&self) -> crate::body::Site {
        self.query_root.unwrap_or_else(|| {
            let owner = self.declaration.typing_owner();
            crate::body::Site {
                owner,
                origin: self.tree().owner(owner).at,
            }
        })
    }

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
            query_root: None,
            signature,
            body: BodyKind::Ordinary,
            anonymous: None,
            annotations: tables.annotations,
            applications: tables.applications,
            test_candidates: crate::TestCandidateScope::of(program, module, declaration.test_only),
            inputs: InstanceInputs::default(),
        }
    }

    /// Uses the view of the calling test or application where supplied
    /// (TST-1, UNIT-14).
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

    /// Supplies the type packs of an instance (GEN-7e, GEN-17).
    pub(super) fn with_type_packs(self, packs: &'a PackTypes<'a>) -> Self {
        Self {
            inputs: InstanceInputs {
                type_packs: Some(packs),
                ..self.inputs
            },
            ..self
        }
    }

    /// True when a body read in `other` reads as one read in this: the
    /// same declaration, anonymous scope and inputs, the instance's or a
    /// trial's arguments compared by value (GEN-3, GEN-7), the rest by
    /// identity. Used to reuse a memoised reading (`super::readings`).
    ///
    /// An anonymous function's body is read in a scope of its own, which
    /// takes from the enclosing one only where its locals begin
    /// (`first_local`): with `scope_result` false, the enclosing scope's
    /// result is not compared (FN-7, CTRL-5).
    pub(super) fn reads_as(&self, other: &Self, scope_result: bool) -> bool {
        // `ptr::eq` compares where two references point, not what they hold.
        fn same<T: ?Sized>(a: Option<&T>, b: Option<&T>) -> bool {
            match (a, b) {
                (Some(a), Some(b)) => std::ptr::eq(a, b),
                (None, None) => true,
                _ => false,
            }
        }
        let (mine, theirs) = (&self.inputs, &other.inputs);
        std::ptr::eq(self.program, other.program)
            && std::ptr::eq(self.module, other.module)
            && self.file == other.file
            && std::ptr::eq(self.declaration, other.declaration)
            && std::ptr::eq(self.signature, other.signature)
            && self.body == other.body
            && match (&self.anonymous, &other.anonymous) {
                (Some(mine), Some(theirs)) if !scope_result => {
                    mine.first_local == theirs.first_local
                }
                (mine, theirs) => mine == theirs,
            }
            && std::ptr::eq(self.annotations, other.annotations)
            && std::ptr::eq(self.applications, other.applications)
            && self.test_candidates == other.test_candidates
            && mine.arguments.as_deref() == theirs.arguments.as_deref()
            && mine.partial_pack_entries == theirs.partial_pack_entries
            && same(mine.absent_type_uses, theirs.absent_type_uses)
            && same(mine.guarded_pack_faults, theirs.guarded_pack_faults)
            && same(mine.faulty_sizes, theirs.faulty_sizes)
            && same(mine.branch_size_candidates, theirs.branch_size_candidates)
            && same(mine.unsettled_results, theirs.unsettled_results)
            && std::ptr::eq(mine.const_inputs, theirs.const_inputs)
            && same(
                mine.pack_inputs.map(|inputs| inputs.values),
                theirs.pack_inputs.map(|inputs| inputs.values),
            )
            && same(
                mine.pack_inputs.map(|inputs| inputs.types),
                theirs.pack_inputs.map(|inputs| inputs.types),
            )
            && std::ptr::eq(mine.pack_functions, theirs.pack_functions)
    }

    /// Whether this is a named test of either kind (TST-3).
    pub(super) fn testing(&self) -> bool {
        matches!(self.body, BodyKind::Test | BodyKind::IntegrationTest)
    }

    /// Whether an `assert` stands among a test's own statements here, its
    /// `bind`s included and its anonymous functions not (TST-3).
    pub(super) fn asserting(&self) -> bool {
        (self.testing() || self.body == BodyKind::TestBind) && self.anonymous.is_none()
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

    /// `ty` with what the instance gives each generic parameter in place.
    pub(super) fn instance_type(&self, ty: &Type) -> Type {
        let map: Vec<_> = self.instance().iter().map(|(at, arg)| (*at, arg)).collect();
        self.program.specialize_type(ty, &map)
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
    /// The endpoint operation `name` is where it is read, in a hook
    /// (TIME-9). `scheduled()` asks the node the hook is of, and an
    /// anonymous function is none, wherever it is written.
    pub(super) fn hook_operation(&self, name: &str) -> Option<EndpointOperation> {
        self.modes.hook()?;
        EndpointOperation::language_form(name).filter(|operation| {
            *operation != EndpointOperation::Scheduled || self.env.anonymous.is_none()
        })
    }

    /// Reads with a separate environment while retaining the surrounding flow.
    pub(super) fn with_env<R>(&mut self, env: Env<'a>, read: impl FnOnce(&mut Self) -> R) -> R {
        let saved = std::mem::replace(&mut self.env, Rc::new(env));
        let guard = EnvGuard { typer: self, saved };
        // Reborrow the reader while the guard retains the enclosing environment.
        read(&mut *guard.typer)
    }
}
