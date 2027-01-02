//! The rejection of one reading of a call, for the part checks ([`super`]):
//! which readings of a site the typer rejected, each by what it gave the
//! callee (GEN-3, ERR-9, CTRL-12), the report of one, and the bound a part
//! check follows declared equalities to (GEN-13d).

use hgl_diagnostics::{Code, Diagnostic, Diagnostics, Location, Severity};

use super::{Program, Typer, instance_limit, mentions, pack_types, unmet_reported};
use crate::program::DeclarationKind;
use crate::types::{Argument, Detail, GenericKind, Type};
use crate::values::fit::{rejected, rejected_arguments};
use crate::{codes, hir};

impl Typer<'_> {
    /// Records that the call or application of `callee` at `at`, given
    /// `generics` and `type_packs`, is rejected (GEN-3), whether or not
    /// it is reported: a second application written at a location where
    /// a `requires.unmet` is reported already is rejected too, though its
    /// report is left out as a repeat (ERR-9).
    pub(in crate::values) fn record_rejected(
        &self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) {
        self.record_rejection(at, callee, (generics, type_packs), None, false);
    }

    /// [`Typer::record_rejected`], for an error that is reported in the
    /// `requires` of `callee`, where it is written, and not at `at` (ERR-9).
    pub(super) fn record_rejected_in_callee(
        &self,
        at: Location,
        callee: (usize, usize),
        given: (&[Argument], &[hir::TypePackArgument]),
    ) {
        self.record_rejection(at, callee, given, None, true);
    }

    /// [`Typer::record_rejected`], of the one reading of the site that
    /// gave the arguments of types `arguments` (CTRL-12): its arguments
    /// did not fit the callee.
    pub(in crate::values) fn record_rejected_reading(
        &self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        arguments: &[Type],
    ) {
        let arguments = Some(arguments.to_vec());
        self.record_rejection(at, callee, (generics, type_packs), arguments, false);
    }

    /// GEN-8: a reflected operator call can leave part of its result
    /// unresolved even after its callback and both packs have settled.
    pub(super) fn unresolved_reflected_result(
        &self,
        at: Location,
        (module, declaration): (usize, usize),
        arguments: &[Argument],
    ) -> Option<Diagnostic> {
        let unit = &self.env.program.modules[module];
        let declared = &unit.declarations[declaration];
        if declared.kind != DeclarationKind::Operator {
            return None;
        }
        let Detail::Callable(signature) = &unit.details[declaration] else {
            return None;
        };
        let result = signature.result.as_ref()?;
        let unresolved: Vec<_> = signature
            .generics
            .iter()
            .zip(arguments)
            .filter(|(generic, argument)| {
                matches!(generic.kind, GenericKind::Type)
                    && matches!(argument, Argument::Type(Type::Unknown | Type::Hole))
                    && mentions(result, &[generic.at])
            })
            .map(|(generic, _)| generic.name.as_str())
            .collect();
        (!unresolved.is_empty())
            .then(|| crate::values::reports::unresolved_call(&declared.name, at, unresolved))
    }

    /// Reports `report`, which rejects the call or application of
    /// `callee` given `generics` and `type_packs` (GEN-3), and records the
    /// rejection: the instance walks leave the call out by this decision,
    /// made with every fact the call gave, its static functions' laws
    /// among them (GEN-18), and do not judge it again (ERR-9).
    pub(super) fn reject(
        &mut self,
        report: Diagnostic,
        callee: (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) {
        self.record_rejected(report.primary, callee, generics, type_packs);
        if self.tuple_index_repeats(&report) {
            return;
        }
        if matches!(
            report.code,
            Code::Catalogued(codes::REQUIRES_UNMET | codes::OPERATOR_NO_CANDIDATE)
        ) {
            self.report_branch_admission(report);
        } else {
            self.results.diagnostics.emit(report);
        }
    }

    /// Rejects an application at a place where another `requires.unmet` is
    /// reported. Its own is left out as a repeat (ERR-9). An index outside a
    /// tuple is another fault, and is reported (EXPR-7).
    pub(super) fn reject_beside_unmet(
        &mut self,
        report: Diagnostic,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
    ) {
        if report.code == Code::Catalogued(codes::TUPLE_INDEX) {
            self.reject(report, callee, generics, type_packs);
        } else {
            self.record_rejected(report.primary, callee, generics, type_packs);
        }
    }

    /// True where `report` is the `tuple.index` of an application that is
    /// reported already, or the limit that leaves it untold (GEN-13). A
    /// construction that writes its generic arguments is judged as a type and
    /// as a construction, which start at one place. The index, its value and
    /// the tuple's bounds, which the message gives, tell it from another
    /// application there.
    fn tuple_index_repeats(&self, report: &Diagnostic) -> bool {
        matches!(
            report.code,
            Code::Catalogued(codes::TUPLE_INDEX | codes::INSTANCE_LIMIT)
        ) && self.results.diagnostics.as_slice().iter().any(|earlier| {
            earlier.code == report.code
                && earlier.primary.file == report.primary.file
                && earlier.primary.span.start == report.primary.span.start
                && earlier.message == report.message
                && earlier.related == report.related
        })
    }

    fn record_rejection(
        &self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        arguments: Option<Vec<Type>>,
        reported_in_callee: bool,
    ) {
        let instance = crate::program::RejectedInstance {
            at,
            callee,
            generics: rejected_arguments(generics.to_vec()),
            type_packs: closed_packs(type_packs),
            arguments,
            reported_in_callee,
        };
        self.env.program.reject_instance(instance);
    }
}

/// True where the typer rejected this reading of the call of `callee` at
/// `at`, given `generics` and `type_packs`: as [`rejected_instance`], or
/// by an error within the call, its arguments not fitting the callee
/// there. Each reading of one site, as a field loop's for each field, has
/// its own verdict by what it gives the callee (GEN-3, ERR-9, CTRL-12).
pub(in crate::values) fn rejected_reading(
    program: &Program,
    (callee, at): ((usize, usize), Location),
    (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
    arguments: &[Type],
    diagnostics: &Diagnostics,
) -> bool {
    let errors_within = || {
        diagnostics.as_slice().iter().any(|report| {
            report.severity == Severity::Error
                && report.primary.file == at.file
                && at.span.start <= report.primary.span.start
                && report.primary.span.end <= at.span.end
        })
    };
    (unmet_reported(diagnostics, at) || errors_within() || rejected_in_callee(program, callee, at))
        && recorded_rejection(
            program,
            (callee, at),
            (generics, type_packs),
            Some(arguments),
        )
}

/// True where `value` is a call the typer rejected, by what it gave its
/// callee (GEN-3, ERR-9, CTRL-12). The error that rejects it lies at
/// `value`'s own span, which is the span of the argument that holds it:
/// it is the inner call's, and says nothing of the call it is an argument
/// of (`same(p.a, pass_pair(p.a, item))`).
pub(in crate::values) fn rejected_call(program: &Program, value: &hir::Expr) -> bool {
    let hir::ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return false;
    };
    let Some(declaration) = callee.declaration() else {
        return false;
    };
    // Avoid copying arguments when this site has no rejected reading.
    if !program.rejected_instances.borrow().iter().any(|call| {
        call.callee == declaration
            && call.at.file == value.at.file
            && call.at.span.start == value.at.span.start
    }) {
        return false;
    }
    let given: Vec<Type> = arguments
        .iter()
        .map(|argument| argument.value.ty.clone())
        .collect();
    recorded_rejection(
        program,
        (declaration, value.at),
        (callee.generics(), callee.type_packs()),
        Some(&given),
    )
}

/// [`pack_types`] of a rejected call, as [`rejected_arguments`] has its other
/// arguments: the call is closed after its rejection is recorded.
fn closed_packs(type_packs: &[hir::TypePackArgument]) -> Vec<(usize, Vec<Type>)> {
    let mut packs = pack_types(type_packs);
    for (_, types) in &mut packs {
        *types = std::mem::take(types).into_iter().map(rejected).collect();
    }
    packs
}

/// True where an application of `callee` at `at` is rejected by an error
/// reported in the `requires` of `callee`, so that none is at `at` (ERR-9).
pub(super) fn rejected_in_callee(program: &Program, callee: (usize, usize), at: Location) -> bool {
    program.rejected_instances.borrow().iter().any(|rejected| {
        rejected.reported_in_callee
            && rejected.callee == callee
            && rejected.at.file == at.file
            && rejected.at.span.start == at.span.start
    })
}

/// True where the typer recorded the rejection of this call
/// ([`Program::rejected_instances`]).
pub(super) fn recorded_rejection(
    program: &Program,
    (callee, at): ((usize, usize), Location),
    (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
    arguments: Option<&[Type]>,
) -> bool {
    if program.rejected_instances.borrow().is_empty() {
        return false;
    }
    let generics = rejected_arguments(generics.to_vec());
    let type_packs = closed_packs(type_packs);
    program.rejected_instances.borrow().iter().any(|rejected| {
        rejected.at.file == at.file
            && rejected.at.span.start == at.span.start
            && rejected.callee == callee
            && rejected.generics == generics
            && rejected.type_packs == type_packs
            // A rejection of one reading by its arguments is that reading's
            // alone: another that gives the callee the same generic
            // arguments, and fits it, is not rejected by it (CTRL-12).
            && rejected
                .arguments
                .as_deref()
                .is_none_or(|own| arguments == Some(own))
    })
}

/// Report the GEN-13d bound on the equalities a part check follows: the
/// declared equality of `callee` is reached through the parts of types
/// each new, as `Box<T>` requiring a comparison of a `Box<list<T>>`.
pub(in crate::values) fn past_part_nesting(
    at: Location,
    (module, declaration): (usize, usize),
    program: &Program,
    diagnostics: &mut Diagnostics,
) {
    let name = &program.modules[module].declarations[declaration].name;
    instance_limit(
        &[at],
        format!(
            "the parts this comparison compares reach the equality `{name}` through a type \
             that keeps growing, past what this compiler follows: {} visits at once, {} in a \
             row each heavier than the last, or a type whose weight, or the weight its \
             substitution is estimated to come to, is past {}",
            crate::values::requirement_solver::REQUIRING,
            crate::values::part_equalities::GROWING,
            crate::declared::WEIGHT
        ),
        diagnostics,
    );
}
