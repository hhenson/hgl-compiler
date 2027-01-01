//! Which operator candidates a call sees (GEN-5, TST-1, UNIT-14).
//!
//! Selection is program-wide, but some candidates are private to one use
//! of the program. The candidates of all named tests are visible within
//! their module's test runs alone (TST-1). An application's "declarations
//! are private" (UNIT-14): each application is a program of its own, made
//! of the modules and that application.

use crate::program::{Declaration, DeclarationKind, Module, OperatorRef, Program, Role};
use crate::types::Type;

/// The view a body is read in, where it is not the ordinary one: a
/// module's testing run, one application, or the modules alone.
///
/// The ordinary view, written `None`, has the candidates of the modules
/// and those of the program's first application. A program with one
/// application, or whose applications declare no candidate, needs no
/// other view for them. A module's constant is read once, in the ordinary
/// view: where the modules' tests need another value, they have a program of
/// their own (`Program::application_views`).
///
/// It records candidate visibility only. An operator, type or helper that
/// a named test declares still belongs to that lexical test.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TestCandidateScope {
    module: usize,
    view: View,
}

/// What a scope's module is read for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum View {
    /// Only module candidates, for a definition shared by entries (UNIT-14).
    Shared,
    /// Its tests: the candidates they declare are visible (TST-1), and a
    /// comparison of two values of an abstract struct can meet their types.
    Tests,
    /// Its run, for an application (UNIT-14).
    Application,
}

impl TestCandidateScope {
    /// The view of a declaration of `module`: of its tests where `test`
    /// says the declaration is for testing alone.
    pub fn of(program: &Program, module: &Module, test: bool) -> Option<Self> {
        if !test && !module.application {
            return None;
        }
        // The position of `module` itself: a program in error can have
        // several modules of one path.
        let index = || {
            let start = program.module_index(&module.path)?;
            let offset = program.modules[start..]
                .iter()
                .take_while(|candidate| candidate.path == module.path)
                .position(|candidate| std::ptr::eq(candidate, module));
            Some(offset.map_or(start, |offset| start + offset))
        };
        if test
            && (declares_test_candidates(module)
                || declares_types(module, true) && compares_held_types(program))
        {
            return Some(Self {
                module: index()?,
                view: View::Tests,
            });
        }
        // The ordinary view differs from this module's own by the candidates of
        // the first application and of this one.
        let first = &program.modules[first_application(program)?];
        let ordinary = std::ptr::eq(first, module);
        let candidates = !ordinary
            && (declares_candidates(first) || module.application && declares_candidates(module));
        // OPS-14: a comparison can meet the types of the application, which
        // the modules' own code has not, and no other application has.
        let types = || {
            module.application
                && declares_types(module, false)
                && (!ordinary || declares_modules(program))
                && compares_held_types(program)
        };
        if !candidates && !types() {
            return None;
        }
        Some(Self {
            module: index()?,
            view: if test { View::Tests } else { View::Application },
        })
    }

    /// UNIT-14: check shared code without attributing the first
    /// application's private candidates to all callers. With none, the
    /// ordinary candidate view already has exactly the module candidates.
    pub fn shared(program: &Program) -> Option<Self> {
        let first = first_application(program)?;
        if !declares_candidates(&program.modules[first]) {
            return None;
        }
        Some(Self {
            module: first,
            view: View::Shared,
        })
    }

    /// The views of the program's applications but the first, whose candidates
    /// the ordinary view has.
    pub fn applications(program: &Program) -> impl Iterator<Item = Self> + '_ {
        program
            .modules
            .iter()
            .filter(|module| module.application)
            .skip(1)
            .filter_map(|module| Self::of(program, module, false))
    }

    /// The view of the module at `module` as it is released: the candidates
    /// of the modules, and no application's or test's. `None` where the
    /// ordinary view is that one.
    pub fn released(program: &Program, module: usize) -> Option<Self> {
        let first = first_application(program)?;
        // `sees` admits an application's candidate to that application's
        // own view alone, and `module` is none.
        (!program.modules[module].application && declares_candidates(&program.modules[first]))
            .then_some(Self {
                module,
                view: View::Application,
            })
    }

    /// Whether a call read in the view `scope` sees `candidate`, a
    /// candidate that the module at `module` declares.
    pub fn sees(
        program: &Program,
        scope: Option<Self>,
        module: usize,
        candidate: &Declaration,
    ) -> bool {
        if candidate.test_owner.is_some() {
            return scope
                == Some(Self {
                    module,
                    view: View::Tests,
                });
        }
        Self::sees_module(program, scope, module)
    }

    /// Whether the view `scope` has what the module at `module` declares
    /// outside its tests: an application's "declarations are private" (UNIT-14).
    fn sees_module(program: &Program, scope: Option<Self>, module: usize) -> bool {
        !program.modules[module].application
            || match scope {
                Some(scope) => scope.view != View::Shared && scope.module == module,
                None => first_application(program) == Some(module),
            }
    }

    /// True for the view of a module's testing run (TST-1).
    pub fn is_tests(self) -> bool {
        self.view == View::Tests
    }

    /// Whether the view `scope` has each type that `ty` names, at any depth: a
    /// test's in its module's tests alone (TST-1), and an application's in that
    /// application alone (UNIT-14). The ordinary view, which the modules' own
    /// code is read in, has the first application's only where that application
    /// has no view of its own.
    pub fn sees_type(program: &Program, scope: Option<Self>, ty: &Type) -> bool {
        let unseen = |(module, declaration): (usize, usize)| {
            let tests = Self {
                module,
                view: View::Tests,
            };
            if program.modules[module].declarations[declaration].test_only {
                scope != Some(tests)
            } else {
                !Self::sees_module(program, scope, module)
                    || scope.is_none()
                        && Self::of(program, &program.modules[module], false).is_some()
            }
        };
        !ty.names_declaration(&unseen)
    }

    /// The position of the testing module or application in
    /// `Program::modules`. For a shared view this is the first
    /// application whose private candidates are being excluded.
    pub fn module(self) -> usize {
        self.module
    }

    /// The part of an instance's key and name that tells the view apart.
    pub fn text(self) -> String {
        self.describe(self.module)
    }

    /// Names the view without depending on the order of the program's modules.
    pub(crate) fn source_text(self, program: &Program) -> String {
        self.describe(&program.modules[self.module].path)
    }

    fn describe(self, module: impl std::fmt::Display) -> String {
        match self.view {
            View::Shared => "module candidates".to_string(),
            View::Tests => format!("test candidates[{module}]"),
            View::Application => format!("application candidates[{module}]"),
        }
    }
}

/// GEN-5: the candidates of `operator` that the program declares, with
/// their module and position: the value ones, and the temporal ones too
/// where `all`. Which of them a call sees is for
/// [`TestCandidateScope::sees`].
pub fn operator_candidates(
    program: &Program,
    operator: OperatorRef,
    all: bool,
) -> impl Iterator<Item = (usize, usize, &Declaration)> {
    (program.modules.iter().enumerate()).flat_map(move |(module, declared)| {
        (declared.declarations.iter().enumerate())
            .filter(move |(_, candidate)| match candidate.kind.candidate() {
                Some((Role::Value, Some(of))) => of == operator,
                Some((Role::Temporal, Some(of))) => all && of == operator,
                _ => false,
            })
            .map(move |(declaration, candidate)| (module, declaration, candidate))
    })
}

/// The application whose candidates the ordinary view has.
fn first_application(program: &Program) -> Option<usize> {
    program.modules.iter().position(|module| module.application)
}

/// Whether a named test of `module` declares a candidate (TST-1).
pub fn declares_test_candidates(module: &Module) -> bool {
    module.declarations.iter().any(|declaration| {
        declaration.test_owner.is_some() && declaration.kind.candidate().is_some()
    })
}

/// Whether `module` declares a struct or an enum, in its tests where `test`,
/// and else outside them.
fn declares_types(module: &Module, test: bool) -> bool {
    module.declarations.iter().any(|declaration| {
        declaration.test_only == test
            && matches!(
                declaration.kind,
                DeclarationKind::Struct | DeclarationKind::Enum
            )
    })
}

/// Whether the program has a module beside its applications and core, whose code
/// the applications share.
fn declares_modules(program: &Program) -> bool {
    let core = program.core();
    (program.modules.iter().enumerate())
        .any(|(index, module)| !module.application && Some(index) != core)
}

/// Whether the program declares an abstract struct, and a candidate that can
/// compare a part of a value held as one (OPS-14). What compares two such
/// values then names the types that they can hold, so each test run and each
/// application whose types differ has comparisons of its own (TST-1, UNIT-14).
fn compares_held_types(program: &Program) -> bool {
    let core = program.core();
    let declares = |wanted: &dyn Fn(&Declaration) -> bool| {
        (program.modules.iter().enumerate())
            .any(|(index, unit)| Some(index) != core && unit.declarations.iter().any(wanted))
    };
    declares(&|declaration| {
        matches!(declaration.name.as_str(), "compare_" | "eq_")
            && declaration.kind.candidate().is_some()
    }) && declares(&|declaration| {
        let owner = |owner| &program.body_tree.owner(owner).declaration;
        matches!(declaration.kind, DeclarationKind::Struct)
            && declaration
                .owner
                .is_some_and(|id| owner(id).abstract_struct)
    })
}

/// Whether `module` declares a candidate outside its tests.
fn declares_candidates(module: &Module) -> bool {
    module.declarations.iter().any(|declaration| {
        declaration.test_owner.is_none() && declaration.kind.candidate().is_some()
    })
}

/// Remove roots for test-view specialization after source checking (TST-1).
/// A production command still diagnoses all written bodies. When a module's
/// tests have a view of their own, only its production roots reach the target.
pub fn omit_test_artifacts(program: &mut Program) {
    program
        .dispatch_tables
        .retain(|table| table.program.1.is_none());
    let viewed: Vec<bool> = program
        .modules
        .iter()
        .map(|module| TestCandidateScope::of(program, module, true).is_some())
        .collect();
    for (module, viewed) in program.modules.iter_mut().zip(viewed) {
        if !viewed {
            continue;
        }
        module.test_bodies.fill(None);
        for (index, declaration) in module.declarations.iter().enumerate() {
            if declaration.test_only {
                module.bodies[index] = None;
                module.constants[index] = None;
                module.defaults[index].clear();
                module.selecting[index].clear();
                module.expect_selecting[index].clear();
                module.default_selecting[index].clear();
                module.graph_return_checks[index] = None;
            }
        }
    }
}
