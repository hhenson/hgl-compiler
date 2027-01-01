//! Judges the modules' declarations as each application sees them
//! (UNIT-14, GEN-5).
//!
//! Each application is a program of its own: the modules and that
//! application. The driver pass reads a module's body once, in the ordinary
//! view, which has the first application's candidates
//! ([`TestCandidateScope`]). Where another application has other candidates
//! for an operator the body calls, the body is read here again as that
//! application sees it, so that what is reported does not depend on which
//! application comes first.
//!
//! A constant or default can also decide a type (UNIT-13, GEN-8).
//! Tell the pipeline when the applications need independent signatures, and
//! when the modules' own tests do ([`unlike_released`]).

use crate::values::instance_requests::InstanceRequests;
use crate::values::part_equalities::PartEqualities;
use std::cell::{Cell, RefCell};
use std::collections::HashSet;

use hgl_diagnostics::{Diagnostic, Diagnostics, Location, Severity};

use crate::body::OwnerId;
use crate::hir::{Answer, Body, Callee, DefaultExpr};
use crate::program::{Module, Phase, Program};
use crate::types::{Argument, Detail, Signature};
use crate::{InstanceInputs, TestCandidateScope};

use super::expectations::has_lines;
use super::fit::whole;
use super::{Env, Tables, Typer, lifting, tables};
use crate::instance_set::{called_or_referenced, walk_body_calls};

/// Reads each module's declarations in the view of every application but
/// the first, whose candidates the driver pass had. Returns true if a
/// constant or default needs a separate reading.
pub(super) fn check(program: &Program, diagnostics: &mut Diagnostics) -> bool {
    let views: Vec<_> = TestCandidateScope::applications(program).collect();
    if views.is_empty() {
        return false;
    }
    // The declarations that call an operator an application, or a test,
    // has a candidate of: only these can select otherwise in another view.
    let selecting = program.private_operator_uses.borrow().clone();

    for view in views {
        for (index, module) in program.modules.iter().enumerate() {
            if module.application {
                continue;
            }
            for (position, declaration) in module.declarations.iter().enumerate() {
                if declaration.test_only {
                    continue;
                }
                if selecting.contains(&declaration.typing_owner()) {
                    let reports = body_reports(program, (index, position), view);
                    report_in_view(program, view, &reports, diagnostics);
                }
                let mut reports = Diagnostics::new();
                let at = (index, position);
                let otherwise = selects_otherwise(program, &selecting, at, view, &mut reports);
                report_in_view(program, view, &reports, diagnostics);
                if otherwise {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether a value that the modules' tests read is another one with the
/// candidates of the modules alone, which those tests see (UNIT-14, TST-1).
/// `read` holds the declarations that the tests reach.
///
/// The driver pass read each value with the first application's candidates.
/// A constant that has no value without them is another one too. A default
/// has none only where a call leaves it out, and the call reports that.
pub(crate) fn unlike_released(program: &Program, read: &HashSet<OwnerId>) -> bool {
    let Some(view) = TestCandidateScope::shared(program) else {
        return false;
    };
    let selecting = program.private_operator_uses.borrow().clone();
    // Only the answer is kept: the tests' program makes its own readings.
    let _apart = program.read_apart();
    program.modules.iter().enumerate().any(|(index, module)| {
        !module.application
            && (module.declarations.iter().enumerate()).any(|(position, declaration)| {
                if declaration.test_only
                    || !declaration.owner.is_some_and(|owner| read.contains(&owner))
                {
                    return false;
                }
                let mut reports = Diagnostics::new();
                let at = (index, position);
                selects_otherwise(program, &selecting, at, view, &mut reports)
                    || module.constants[position].is_some() && reports.has_errors()
            })
    })
}

/// Whether a value that the declaration at `(index, position)` is written
/// with selects otherwise in `view` than in the ordinary reading. What the
/// reading in `view` reports is put in `reports`.
fn selects_otherwise(
    program: &Program,
    selecting: &HashSet<OwnerId>,
    (index, position): (usize, usize),
    view: TestCandidateScope,
    reports: &mut Diagnostics,
) -> bool {
    let module = &program.modules[index];
    let owner = module.declarations[position].typing_owner();
    let values = Values::of(module, position);
    if !values
        .kept()
        .any(|value| selecting.contains(&owner) || reaches(program, selecting, value))
    {
        return false;
    }
    let read = values.read_in(program, module, position, view, reports);
    values.0.iter().zip(read).any(|(kept, read)| {
        let (Some(kept), Some(read)) = (kept, read) else {
            return false;
        };
        let kept = (*kept).clone().into_body();
        !same_selections(program, view, (kept, read.into_body()))
    })
}

/// The value a constant is written with, or the defaults a declaration
/// writes, each at its place in the declaration.
struct Values<'a>(Vec<Option<&'a DefaultExpr>>);

impl<'a> Values<'a> {
    fn of(module: &'a Module, position: usize) -> Self {
        if let Some(constant) = &module.constants[position] {
            return Self(vec![Some(constant)]);
        }
        // GEN-6: a default a candidate takes from its operator is read
        // with the operator.
        let declaration = &module.declarations[position];
        Self(
            module.defaults[position]
                .iter()
                .map(|default| {
                    default
                        .as_ref()
                        .filter(|default| declaration.declares_default(default))
                })
                .collect(),
        )
    }

    fn kept(&self) -> impl Iterator<Item = &'a DefaultExpr> + '_ {
        self.0.iter().copied().flatten()
    }

    /// The same values, read in `view`.
    fn read_in(
        &self,
        program: &Program,
        module: &Module,
        position: usize,
        view: TestCandidateScope,
        diagnostics: &mut Diagnostics,
    ) -> Vec<Option<DefaultExpr>> {
        let (written, calls) = tables(module);
        let selecting = RefCell::new(Vec::new());
        let found = Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        };
        let declaration = &module.declarations[position];
        let of_struct;
        let empty;
        let signature = match &module.details[position] {
            Detail::Callable(signature) => signature,
            Detail::Struct(read) => {
                of_struct = Signature::of_struct(read);
                &of_struct
            }
            _ => {
                empty = Signature {
                    generics: Vec::new(),
                    parameters: Vec::new(),
                    result: None,
                    reference: false,
                };
                &empty
            }
        };
        let env = Env::new(program, module, declaration, signature, found)
            .with_test_candidates(Some(view));
        let typer = Typer::read(env, found.selecting, diagnostics);
        let read = match &module.details[position] {
            Detail::Constant(ty) => vec![typer.constant(ty)],
            Detail::Callable(_) => typer.defaults(),
            Detail::Struct(read) => typer.field_defaults(read),
            _ => Vec::new(),
        };
        read.into_iter()
            .map(|value| {
                let mut body = value?.into_body();
                lifting::record(program, &mut body, false);
                Some(DefaultExpr::from_body(body))
            })
            .collect()
    }
}

/// The body of `declaration` read where it is declared, as `view` sees it,
/// with what it and the `expect` lines report put in `diagnostics`. `None`
/// for a declaration whose body was not read in the ordinary view.
pub(crate) fn declared_in_view(
    program: &Program,
    (module, declaration): (usize, usize),
    view: TestCandidateScope,
    diagnostics: &mut Diagnostics,
) -> Option<Body> {
    let unit = &program.modules[module];
    let Detail::Callable(signature) = &unit.details[declaration] else {
        return None;
    };
    unit.bodies[declaration].as_ref()?;
    let (written, calls) = tables(unit);
    let selecting = RefCell::new(Vec::new());
    let found = Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let declared = &unit.declarations[declaration];
    let phase = unit.phases[declaration];
    // GEN-7, TYPE-18: what a generic body leaves to its instances is left
    // here too. The ordinary reading has recorded it.
    let (type_fit, field_loop, keys) = (Cell::new(false), Cell::new(false), RefCell::default());
    let env = Env::new(program, unit, declared, signature, found).with_test_candidates(Some(view));
    let mut typer = Typer::read(env, found.selecting, diagnostics);
    let generic = !signature.generics.is_empty();
    typer.results.collect_deferrals(
        declaration,
        &type_fit,
        &field_loop,
        generic.then_some(&keys),
    );
    let mut body = typer.body_at_phase(phase)?;
    lifting::record(program, &mut body, phase == Some(Phase::Graph));
    if has_lines(program, declared) {
        let env =
            Env::new(program, unit, declared, signature, found).with_test_candidates(Some(view));
        Typer::from_env(env, found.selecting, diagnostics).expectations(phase);
    }
    Some(body)
}

/// What reading the body of a declaration reports in `view`: where it is
/// declared, a generic body too, whether or not a call makes an instance of
/// it (GEN-7). The walk of the instances judges each the application makes.
fn body_reports(
    program: &Program,
    (module, declaration): (usize, usize),
    view: TestCandidateScope,
) -> Diagnostics {
    let mut reports = Diagnostics::new();
    let generic = matches!(
        &program.modules[module].details[declaration],
        Detail::Callable(signature) if !signature.generics.is_empty()
    );
    if generic {
        declared_in_view(program, (module, declaration), view, &mut reports);
        return reports;
    }
    let inputs = InstanceInputs {
        test_candidates: Some(view),
        ..InstanceInputs::default()
    };
    if let Some(id) = program.make_instance((module, declaration), &[], &[], inputs) {
        reports.clone_from(&program.instance(id).faults().body);
    }
    reports
}

/// Emits the errors of `reports` that are not reported yet, where they are
/// written or at a call of the application that reaches them (ERR-9).
fn report_in_view(
    program: &Program,
    view: TestCandidateScope,
    reports: &Diagnostics,
    diagnostics: &mut Diagnostics,
) {
    for report in reports.as_slice() {
        if report.severity == Severity::Error && !told(report, diagnostics) {
            diagnostics.emit(report.clone().with_note(format!(
                "with the candidates that application `{}` sees",
                program.modules[view.module()].path
            )));
        }
    }
}

/// Whether an error is reported already where `report` is, or at a call that
/// reaches it (ERR-9).
pub(crate) fn told(report: &Diagnostic, diagnostics: &Diagnostics) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.severity == Severity::Error
            && (earlier.primary == report.primary
                || earlier.code == report.code
                    && earlier
                        .related
                        .iter()
                        .any(|label| label.location == report.primary))
    })
}

/// Whether evaluating `value` can reach one of the declarations `selecting`.
fn reaches(program: &Program, selecting: &HashSet<OwnerId>, value: &DefaultExpr) -> bool {
    let mut seen = HashSet::new();
    let mut waiting = called(&value.clone().into_body());
    while let Some((_, callee)) = waiting.pop() {
        let Some((module, declaration)) = callee.declaration() else {
            continue;
        };
        if !seen.insert((module, declaration)) {
            continue;
        }
        let unit = &program.modules[module];
        if selecting.contains(&unit.declarations[declaration].typing_owner()) {
            return true;
        }
        if let Some(body) = &unit.bodies[declaration] {
            waiting.extend(called(body));
        }
    }
    false
}

/// Each function a body calls or names, in order, with where it does.
fn called(body: &Body) -> Vec<(Location, Callee)> {
    let mut found = Vec::new();
    walk_body_calls(body, &mut |value| {
        if let Some(callee) = called_or_referenced(value) {
            found.push((value.at, callee.clone()));
        }
    });
    found
}

/// Whether two readings of one value, the ordinary one and the one in
/// `view`, select the same declarations, at any depth of what they call.
fn same_selections(program: &Program, view: TestCandidateScope, readings: (Body, Body)) -> bool {
    let mut seen = HashSet::new();
    let mut waiting = vec![readings];
    while let Some((ordinary, viewed)) = waiting.pop() {
        let (ordinary, viewed) = (called(&ordinary), called(&viewed));
        if ordinary.len() != viewed.len() {
            return false;
        }
        for ((at, ordinary), (_, viewed)) in ordinary.iter().zip(&viewed) {
            if ordinary.declaration() != viewed.declaration()
                || !same_answers(requirements(ordinary), requirements(viewed))
                || !same_equalities(program, view, viewed, *at)
            {
                return false;
            }
            let Some(declaration) = viewed.declaration() else {
                continue;
            };
            // An open type is judged where an instance decides it.
            if viewed
                .generics()
                .iter()
                .any(|argument| matches!(argument, Argument::Type(ty) if !whole(ty)))
            {
                continue;
            }
            let instance = |callee: &Callee, scope| {
                let inputs = InstanceInputs {
                    type_packs: callee.type_packs(),
                    test_candidates: scope,
                    ..InstanceInputs::default()
                };
                program.make_instance(declaration, callee.generics(), requirements(callee), inputs)
            };
            if let (Some(ordinary), Some(viewed)) =
                (instance(ordinary, None), instance(viewed, Some(view)))
                && seen.insert(viewed)
            {
                waiting.push((
                    program.instance(ordinary).body().clone(),
                    program.instance(viewed).body().clone(),
                ));
            }
        }
    }
    true
}

/// What answers the requirements of the declaration `callee` selects.
fn requirements(callee: &Callee) -> &[Answer] {
    match callee {
        Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
            requirements
        }
        _ => &[],
    }
}

/// Whether two answers name the same candidates (GEN-16).
fn same_answers(ordinary: &[Answer], viewed: &[Answer]) -> bool {
    ordinary.len() == viewed.len()
        && ordinary
            .iter()
            .zip(viewed)
            .all(|(ordinary, viewed)| match (ordinary, viewed) {
                (
                    Answer::Candidate {
                        module,
                        declaration,
                        requirements,
                        ..
                    },
                    Answer::Candidate {
                        module: in_module,
                        declaration: viewed,
                        requirements: inner,
                        ..
                    },
                ) => {
                    (module, declaration) == (in_module, viewed)
                        && same_answers(requirements, inner)
                }
                (ordinary, viewed) => ordinary == viewed,
            })
}

/// OPS-2: whether core's structural `==`, where `callee` is it, compares
/// the parts of its operands by the same candidates in both views.
fn same_equalities(
    program: &Program,
    view: TestCandidateScope,
    callee: &Callee,
    at: Location,
) -> bool {
    if callee.declaration() != program.structural_equality() {
        return true;
    }
    let [Argument::Type(ty)] = callee.generics() else {
        return true;
    };
    let parts = |scope| -> Vec<_> {
        program
            .part_calls(ty, scope, at)
            .iter()
            .map(|call| called_or_referenced(call).and_then(Callee::declaration))
            .collect()
    };
    parts(None) == parts(Some(view))
}
