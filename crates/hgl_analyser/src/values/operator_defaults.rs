//! Checks omitted defaults after function and candidate selection.
//!
//! The operator owns the default (GEN-6). The declaration pass binds and
//! checks the expression in its defining scope (UNIT-7). With generic
//! arguments in place, the selected parameter gives it a type (UNIT-8).

use crate::hir::TypePackArgument;
use crate::instance::InstanceDefaults;
use crate::layout_queries::LayoutChecks;
use crate::substitution::Specialization;
use crate::values::constants::FieldDefaults;
use crate::values::instance_requests::InstanceRequests;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};

use super::constants::{field_initializer, parameter_default_type};
use super::fit::{fixed_list_for_parameter, whole};
use super::operands::written_default_at;
use super::requirements::{
    IndependentSourceBodies, Made, MakingCall, MakingPath, concrete_default_calls,
    contains_location, default_arguments_settled, dependent_default_call_sites,
    emit_labeled_instance_report, past_the_limit,
};
use super::{PackTypes, Tables, Typer, Written, lifting, tables};
use crate::body::OwnerId;
use crate::declared::names_parameter;
use crate::hir::{
    self, Body, Callee, ConfigurationRead, DefaultExpr, Expr, ExprKind, Value, walk_statements_mut,
};
use crate::program::{Module, Program};
use crate::program_tables::{Entry, Obligation};
use crate::types::{Argument, Detail, FieldRef, GenericKind, Parameter, Signature, Type};
use crate::{codes, error};

/// Visit the selected calls once the declaration pass has read every default.
pub(super) fn check(
    program: &Program,
    source: &IndependentSourceBodies,
    diagnostics: &mut Diagnostics,
) -> Vec<Made> {
    let mut made = Vec::new();
    // ERR-9: what reading the declarations reported is not told again.
    let read = diagnostics.as_slice().to_vec();
    let mut visit = |value: &Expr, owner| {
        let defaults = Defaults {
            owner,
            reported: &read,
            read: read.len(),
            ..Defaults::default()
        };
        follow_defaults(program, value, &mut made, diagnostics, defaults);
    };
    // The defaults come first: a fault one has wherever it is left out is
    // told in it, and not again at each omission.
    for module in &program.modules {
        for (defaults, declaration) in module.defaults.iter().zip(&module.declarations) {
            for default in defaults.iter().flatten() {
                // Check inherited defaults at their original declarations.
                if declaration.declares_default(default) {
                    default
                        .value
                        .walk(&mut |value| visit(value, declaration.owner));
                }
            }
        }
    }
    for (unit, module) in program.modules.iter().enumerate() {
        for (declaration, body) in module.bodies.iter().enumerate() {
            let owner = module.declarations[declaration].owner;
            let mut declared = |value: &Expr| visit(value, owner);
            if let Some(body) = source.body((unit, declaration)).or(body.as_ref()) {
                hir::walk_statements(&body.statements, &mut declared);
            }
            // FN-20: each expect condition is stored separately from the body.
            if let Some(lines) = module.expectations.get(declaration) {
                for line in &lines.lines {
                    line.condition.walk(&mut declared);
                }
            }
        }
        let mut visit = |value: &Expr| visit(value, None);
        for body in module.statement_bodies() {
            hir::walk_statements(&body.statements, &mut visit);
        }
        if let Some(run) = &module.run_body {
            run.call.walk(&mut visit);
        }
        for constant in module.constants.iter().flatten() {
            constant.value.walk(&mut visit);
        }
    }
    made
}

/// Each used default is specialized once in its effective environment.
/// An explicit worklist keeps cycles and long chains out of the Rust
/// stack. As in the walk of body instances, the instances one expression
/// makes are bounded by INSTANCES (GEN-13).
#[derive(Default)]
struct Defaults<'a> {
    /// The declaration under the initial walk. Instances have already selected.
    owner: Option<OwnerId>,
    /// The uses followed, by the place of the default.
    seen: HashMap<Location, Vec<DefaultUse>>,
    /// The arguments of each declaration whose defaults are left out.
    instances: HashMap<(usize, usize), Vec<Given>>,
    /// Set once the limit is reported: nothing more is followed.
    exhausted: bool,
    pending: Vec<PendingDefault>,
    /// Path to the default whose expression the worklist is visiting.
    containing_default: Option<Rc<MakingPath>>,
    pack_conditions_only: bool,
    /// Enclosing body-instance paths, needed only if a default rejects.
    making_paths: Option<&'a dyn Fn() -> Vec<Vec<MakingCall>>>,
    /// What is reported so far.
    reported: &'a [Diagnostic],
    /// How many of those reading the declarations reported.
    read: usize,
}

/// The generic arguments and the type packs a call or a construction gives.
type Given = (Vec<Argument>, Vec<hir::TypePackArgument>);

struct PendingDefault {
    value: Expr,
    path: Rc<MakingPath>,
    dependent_calls: Vec<Location>,
}

/// Where the reports of one omitted default go.
struct Omission<'a> {
    path: &'a dyn Fn() -> Rc<MakingPath>,
    /// The call or the construction that leaves it out.
    at: Location,
    /// True for a field's default.
    field: bool,
    /// True where a fault of the default's type stays at the default: it
    /// is a configuration parameter's, or no generic argument decides it.
    keeps_type_fault: bool,
    pack_condition: bool,
    /// The default as written. A fault told elsewhere, in the `requires`
    /// of its operator for one, keeps its place.
    extent: Option<Location>,
}

#[derive(PartialEq)]
struct DefaultUse {
    owner: (usize, usize),
    generics: Vec<Argument>,
    type_packs: Vec<hir::TypePackArgument>,
    expected: Type,
}

/// A call first resolved in a forwarded pack body can omit a pack-guarded
/// default. Ordinary default checking retains its existing traversal.
pub(super) fn check_forwarded_default(
    program: &Program,
    value: &Expr,
    made: &mut Vec<Made>,
    diagnostics: &mut Diagnostics,
) {
    follow_defaults(
        program,
        value,
        made,
        diagnostics,
        Defaults {
            pack_conditions_only: true,
            ..Defaults::default()
        },
    );
}

fn follow_defaults<'a>(
    program: &'a Program,
    value: &Expr,
    made: &mut Vec<Made>,
    diagnostics: &mut Diagnostics,
    mut defaults: Defaults<'a>,
) {
    defaults.visit(program, value, diagnostics);
    defaults.owner = None;
    defaults.pack_conditions_only = false;
    while let Some(default) = defaults.pending.pop() {
        if defaults.exhausted {
            break;
        }
        concrete_default_calls(
            program,
            &default.value,
            (&default.path, &default.dependent_calls),
            made,
        );
        defaults.containing_default = Some(default.path);
        default
            .value
            .walk(&mut |value| defaults.visit(program, value, diagnostics));
    }
}

impl<'a> Defaults<'a> {
    fn visit(&mut self, program: &'a Program, value: &Expr, diagnostics: &mut Diagnostics) {
        if self.exhausted {
            return;
        }
        match &value.kind {
            ExprKind::Call {
                callee, arguments, ..
            } => {
                let supplied = |slot| {
                    arguments
                        .iter()
                        .any(|argument| argument.parameter == Some(slot))
                };
                check_declared_defaults(program, self, (callee, value.at), supplied, diagnostics);
                check_inherited_defaults(program, self, (callee, value.at), supplied, diagnostics);
            }
            ExprKind::Construct { .. } => self.check_field_defaults(program, value, diagnostics),
            ExprKind::StaticCallable(callee) => {
                if let Callee::Anonymous(function) = callee.as_ref() {
                    hir::walk_statements(&function.body.statements, &mut |value| {
                        self.visit(program, value, diagnostics);
                    });
                } else if let Some((module, index)) = callee.declaration()
                    // GEN-7e: only the final candidate supplies defaults.
                    && !self.owner.is_some_and(|owner| {
                        let deferred = program.deferred_uses.borrow();
                        deferred.of(owner).is_some_and(|uses| provisional_callback(value, uses))
                    })
                    && let Some(Detail::Callable(signature)) =
                        program.modules[module].details.get(index)
                {
                    // FN-17, FN-18: a named callback receives its ordinary
                    // arguments from its caller and omits its configuration.
                    let supplied = |slot: usize| !signature.parameters[slot].configuration;
                    check_declared_defaults(
                        program,
                        self,
                        (callee, value.at),
                        supplied,
                        diagnostics,
                    );
                    check_inherited_defaults(
                        program,
                        self,
                        (callee, value.at),
                        supplied,
                        diagnostics,
                    );
                }
            }
            _ => {}
        }
    }
}

/// GEN-7e, FN-18: a deferred reference can gain or lose configuration
/// defaults when the concrete operands select its final candidate.
fn provisional_callback(value: &Expr, deferred: &[Obligation]) -> bool {
    matches!(&value.kind, ExprKind::StaticCallable(callee) if matches!(callee.as_ref(), Callee::Candidate { .. }))
        && deferred
            .iter()
            .any(|item| item.entry == Entry::Select && contains_location(value.at, item.at))
}

/// True where an instance can resolve a default's expected type or
/// the selected configuration of a required call.
pub(super) fn selects_configuration(program: &Program, unit: &Module, declaration: usize) -> bool {
    let has_default = |operator: (usize, usize)| {
        let unit = &program.modules[operator.0];
        let Some(Detail::Callable(signature)) = unit.details.get(operator.1) else {
            return false;
        };
        let own: Vec<Location> = signature.generics.iter().map(|g| g.at).collect();
        signature.parameters.iter().any(configuration_default)
            || unit.defaults.get(operator.1).is_some_and(|defaults| {
                signature
                    .parameters
                    .iter()
                    .zip(defaults)
                    .any(|(parameter, default)| {
                        default
                            .as_ref()
                            .is_some_and(|default| default.depends_on_generics(&parameter.ty, &own))
                    })
            })
    };
    if [&unit.selecting, &unit.expect_selecting]
        .iter()
        .any(|sites| {
            sites.get(declaration).is_some_and(|calls| {
                calls
                    .iter()
                    .any(|call| has_default((call.operator.module, call.operator.declaration)))
            })
        })
    {
        return true;
    }
    fn in_body(
        program: &Program,
        body: &Body,
        has_default: &dyn Fn((usize, usize)) -> bool,
        deferred: &[Obligation],
    ) -> bool {
        let mut found = false;
        hir::walk_statements(&body.statements, &mut |value| {
            if found {
                return;
            }
            // Calls and FN-17 references select the same defaults.
            found = match crate::instance_set::called_or_referenced(value) {
                Some(Callee::Required {
                    configuration: Some(_),
                    ..
                }) => true,
                Some(Callee::Required { operator, .. }) => has_default(*operator),
                Some(Callee::Candidate {
                    operator,
                    module,
                    declaration,
                    ..
                }) => {
                    has_default(*operator)
                        || has_default((*module, *declaration))
                        || provisional_callback(value, deferred)
                }
                Some(Callee::Anonymous(function)) => {
                    in_body(program, &function.body, has_default, deferred)
                }
                Some(Callee::Unread) => matches!(value.kind, ExprKind::StaticCallable(_)),
                Some(callee) => callee.declaration().is_some_and(has_default),
                None => {
                    matches!(value.kind, ExprKind::Construct { .. })
                        && omitted_fields(program, value)
                            .any(|(_, field)| program.field_default_depends(field))
                }
            };
        });
        found
    }
    let Some(owner) = unit
        .declarations
        .get(declaration)
        .and_then(|declared| declared.owner)
    else {
        return false;
    };
    let deferred = program.deferred_uses.borrow();
    let needs_instance = |body: &Body| {
        in_body(
            program,
            body,
            &has_default,
            deferred.of(owner).map_or(&[], Vec::as_slice),
        )
    };
    unit.bodies
        .get(declaration)
        .and_then(Option::as_ref)
        .is_some_and(needs_instance)
        || unit
            .expectations
            .get(declaration)
            .is_some_and(|lines| !lines.lines.is_empty() && needs_instance(&lines.as_body()))
}

/// UNIT-8: uses the specialized body's actual candidate and argument slots.
pub(super) fn check_instance(
    program: &Program,
    callee: (usize, usize),
    (generics, requirements): (&[Argument], &[hir::Answer]),
    inputs: crate::InstanceInputs<'_>,
    made: &mut Vec<Made>,
    (diagnostics, read, making_paths): (&mut Diagnostics, usize, &dyn Fn() -> Vec<Vec<MakingCall>>),
    graph_diagnostics: &mut Diagnostics,
) -> Option<std::sync::Arc<crate::instance_set::Instance>> {
    let instance =
        program.instance(program.make_instance(callee, generics, requirements, inputs)?);
    for report in instance.faults().body.as_slice() {
        graph_diagnostics.emit(report.clone());
    }
    let mut reports = instance.faults().placing.clone();
    instance.checked.walk_calls_with_lines(&mut |value| {
        if matches!(
            value.kind,
            ExprKind::Call { .. } | ExprKind::Construct { .. }
        ) || matches!(&value.kind, ExprKind::StaticCallable(callee)
            if !matches!(callee.as_ref(), Callee::Anonymous(_)))
        {
            follow_defaults(
                program,
                value,
                made,
                &mut reports,
                Defaults {
                    making_paths: Some(making_paths),
                    reported: diagnostics.as_slice(),
                    read,
                    ..Defaults::default()
                },
            );
        }
    });
    for report in reports.as_slice() {
        if !diagnostics.as_slice().contains(report) {
            diagnostics.emit(report.clone());
        }
    }
    Some(instance)
}

/// UNIT-8: check a selected call's own omitted defaults once their
/// parameter types are concrete.
fn check_declared_defaults<'a>(
    program: &'a Program,
    checking: &mut Defaults<'a>,
    (callee, at): (&Callee, Location),
    supplied: impl Fn(usize) -> bool,
    diagnostics: &mut Diagnostics,
) {
    let Some(owner) = callee.declaration() else {
        return;
    };
    let unit = &program.modules[owner.0];
    let Some(Detail::Callable(signature)) = unit.details.get(owner.1) else {
        return;
    };
    if !signature
        .parameters
        .iter()
        .any(|parameter| parameter.has_default)
    {
        return;
    }
    let Some(defaults) = unit.defaults.get(owner.1) else {
        return;
    };
    let generics = callee.generics();
    let own: Vec<Location> = signature.generics.iter().map(|g| g.at).collect();
    let map: Vec<_> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(generics)
        .collect();
    let packs = PackTypes::new(&signature.generics, callee.type_packs());
    for (slot, (parameter, default)) in signature.parameters.iter().zip(defaults).enumerate() {
        let Some(default) = default else {
            continue;
        };
        if !default.depends_on_generics(&parameter.ty, &own)
            || supplied(slot)
            || parameter.configuration
                && program
                    .inherited_configuration_default(callee, slot)
                    .is_some()
        {
            continue;
        }
        let concrete = applied_parameter(program, parameter, &map, &packs);
        if names_parameter(&concrete.ty) || !whole(&concrete.ty) {
            continue;
        }
        checking.specialize(
            program,
            (owner, generics, callee.type_packs()),
            (
                default,
                written_default_at(program, &unit.declarations[owner.1], parameter),
                &concrete,
                at,
                follows_omitted_default(parameter, default, &own),
            ),
            false,
            diagnostics,
        );
    }
}

/// UNIT-8: check only the inherited defaults that this selected call uses.
fn check_inherited_defaults<'a>(
    program: &'a Program,
    checking: &mut Defaults<'a>,
    (callee, at): (&Callee, Location),
    supplied: impl Fn(usize) -> bool,
    diagnostics: &mut Diagnostics,
) {
    let Callee::Candidate {
        operator,
        operator_generics,
        operator_type_packs,
        module,
        declaration,
        generics,
        ..
    } = callee
    else {
        return;
    };
    let owner = &program.modules[operator.0];
    let Some(Detail::Callable(public)) = owner.details.get(operator.1) else {
        return;
    };
    if !public
        .parameters
        .iter()
        .any(|parameter| parameter.has_default)
    {
        return;
    }
    let Some(Detail::Callable(candidate)) = program.modules[*module].details.get(*declaration)
    else {
        return;
    };
    let Some(defaults) = owner.defaults.get(operator.1) else {
        return;
    };
    let map: Vec<(Location, &Argument)> = candidate
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(generics)
        .collect();
    let own = generic_locations(program, *operator);
    let supplied_packs = PackTypes::new(&candidate.generics, callee.type_packs());
    let packs = program.operator_default_packs(*operator, operator_generics, operator_type_packs);
    for ((parameter, slot), default) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(candidate))
        .zip(defaults)
    {
        let (Some(slot), Some(default)) = (slot, default) else {
            continue;
        };
        // GEN-6g, condition 2: the candidate's own default is the one used.
        if !parameter.has_default || supplied(slot) || candidate.parameters[slot].has_default {
            continue;
        }
        // GEN-6: the expression belongs to the public binder even when
        // the candidate parameter supplies its concrete expected type.
        let written = written_default_at(program, &owner.declarations[operator.1], parameter);
        let carry_path = follows_omitted_default(parameter, default, &own);
        let concrete =
            applied_parameter(program, &candidate.parameters[slot], &map, &supplied_packs);
        checking.specialize(
            program,
            (*operator, operator_generics, &packs),
            (default, written, &concrete, at, carry_path),
            matches!(candidate.parameters[slot].ty, Type::Nullable(_)),
            diagnostics,
        );
    }
}

/// UNIT-8, GEN-10: `parameter` with the type a call gives it: the call's
/// generic arguments in place, and the types of its packs, whose slots
/// among those arguments are placeholders.
pub(crate) fn applied_parameter(
    program: &Program,
    parameter: &Parameter,
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Parameter {
    let ty = packs.project(&parameter.ty, map).unwrap_or(Type::Unknown);
    Parameter {
        ty: program.resolve_instance_type(ty),
        ..parameter.clone()
    }
}

/// The fields a construction leaves out that have a default, each with
/// its place among the struct's fields (TYPE-5).
fn omitted_fields<'a>(
    program: &'a Program,
    value: &'a Expr,
) -> impl Iterator<Item = (usize, crate::types::FieldRef)> + 'a {
    let (members, arguments) = match &value.kind {
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => match program.modules[*module].details.get(*declaration) {
            Some(Detail::Struct(read)) => (&read.members[..], &arguments[..]),
            _ => (&[][..], &[][..]),
        },
        _ => (&[][..], &[][..]),
    };
    members
        .iter()
        .enumerate()
        .filter(|(slot, _)| {
            !arguments
                .iter()
                .any(|argument| argument.parameter == Some(*slot))
        })
        .filter_map(|(slot, member)| Some((slot, member.default?)))
}

impl<'a> Defaults<'a> {
    /// GEN-13: count the instance of `owner` whose defaults are left out.
    /// False where it is past the bound, which is reported once.
    fn within_limit(
        &mut self,
        program: &Program,
        owner: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        at: Location,
        diagnostics: &mut Diagnostics,
    ) -> bool {
        let instances = self.instances.entry(owner).or_default();
        if instances
            .iter()
            .any(|(given, packs)| given == generics && packs == type_packs)
        {
            return true;
        }
        if instances.len() < crate::INSTANCES
            && crate::instance_set::bounded_instance_key(owner, generics, type_packs, &[]).is_some()
        {
            instances.push((generics.to_vec(), type_packs.to_vec()));
            return true;
        }
        self.exhausted = true;
        let outermost = |path: &MakingPath| path.calls().last().map_or(at, MakingCall::at);
        let mut from: Vec<Location> = (self.making_paths.map_or_else(Vec::new, |paths| paths()))
            .iter()
            .filter_map(|path| path.last().map(MakingCall::at))
            .collect();
        if from.is_empty() {
            from.push(self.containing_default.as_deref().map_or(at, outermost));
        }
        past_the_limit(&from, owner, program, diagnostics);
        false
    }

    /// Record a use of a default. False where it was followed before.
    fn first_use(&mut self, at: Location, used: DefaultUse) -> bool {
        let uses = self.seen.entry(at).or_default();
        let first = !uses.contains(&used);
        if first {
            uses.push(used);
        }
        first
    }

    /// TYPE-5, UNIT-8: a construction evaluates the default of each field
    /// it leaves out, a value of the field's type, with the struct's
    /// arguments in place. One the construction gives is not evaluated,
    /// so nothing is asked of it.
    fn check_field_defaults(
        &mut self,
        program: &'a Program,
        value: &Expr,
        diagnostics: &mut Diagnostics,
    ) {
        let Type::Named {
            module,
            declaration,
            arguments,
            widths,
            ..
        } = &value.ty
        else {
            return;
        };
        if self.pack_conditions_only {
            return;
        }
        let omitted: Vec<_> = omitted_fields(program, value)
            .filter(|(_, field)| program.field_default_depends(*field))
            .collect();
        if omitted.is_empty() {
            return;
        }
        let Some(types) = program.field_types(&value.ty) else {
            return;
        };
        let owner = (*module, *declaration);
        let owner_packs =
            crate::key_types::retained_packs(program, owner, arguments, widths.as_deref());
        if !self.within_limit(
            program,
            owner,
            (arguments, &owner_packs),
            value.at,
            diagnostics,
        ) {
            return;
        }
        for (slot, field) in omitted {
            let expected = program.resolve_instance_type(types[slot].clone());
            let Some((applied, split)) = program
                .field_arguments(field, &value.ty)
                .filter(|_| whole(&expected) && !names_parameter(&expected))
            else {
                continue;
            };
            let Some(default) = program.declared_field_default(field) else {
                continue;
            };
            // A generic body's construction is checked in each instance.
            let own = generic_locations(program, (field.module, field.declaration));
            let Detail::Struct(structure) =
                &program.modules[field.module].details[field.declaration]
            else {
                continue;
            };
            let packs = crate::key_types::applied_packs(structure, &applied, split.as_deref());
            let slotted = structure.slotted_in(&applied, split.as_deref());
            if !default_arguments_settled(default, &own, &slotted, &packs) {
                continue;
            }
            let used = DefaultUse {
                owner: (field.module, field.declaration),
                generics: slotted.into_owned(),
                type_packs: packs,
                expected: expected.clone(),
            };
            if !self.first_use(default.value.at, used) {
                continue;
            }
            let mut reports = Diagnostics::new();
            let read = program.read_field_default(
                field,
                &applied,
                split.as_deref(),
                &expected,
                &mut reports,
            );
            let containing = self.containing_default.clone();
            let path = || {
                MakingPath::new(
                    MakingCall::new(program, owner, arguments, &owner_packs, value.at),
                    containing.clone(),
                )
            };
            self.tell(
                &reports,
                &Omission {
                    path: &path,
                    at: value.at,
                    field: true,
                    keeps_type_fault: false,
                    pack_condition: false,
                    extent: None,
                },
                diagnostics,
            );
            if let Some(read) = read {
                self.pending.push(PendingDefault {
                    value: read.value,
                    path: path(),
                    dependent_calls: dependent_default_call_sites(program, &own, &default.value),
                });
            }
        }
    }

    /// Give each report of an omitted default its place.
    ///
    /// GEN-7: the call or the construction that leaves the default out,
    /// with any enclosing instance calls, decides what the default is, so
    /// it is where the default's fault is reported. A `constant.failure`
    /// keeps the expression that fails (UNIT-8, ERR-9).
    fn tell(&self, reports: &Diagnostics, omission: &Omission<'_>, diagnostics: &mut Diagnostics) {
        for report in reports.as_slice() {
            let same = |earlier: &Diagnostic| {
                earlier.code == report.code && earlier.primary == report.primary
            };
            // ERR-9: what the declaration rejects, whatever the arguments
            // are, is not told again.
            if self.reported.iter().take(self.read).any(same) {
                continue;
            }
            let mut report = report.clone();
            if omission.pack_condition {
                let selected = report.primary;
                report.primary = omission.at;
                report = report.with_related(selected, "in the selected arm of the default");
            } else if report.code == Code::Catalogued(codes::CONSTANT_FAILURE)
                // One given to a generic value parameter is told as any other
                // argument that is refused.
                && report.rule != Some("GEN-8")
            {
                if self.reported.iter().chain(diagnostics.as_slice()).any(same) {
                    continue;
                }
                if omission.field {
                    report =
                        report.with_related(omission.at, "this construction leaves the field out");
                }
            } else if (!omission.keeps_type_fault
                || report.code != Code::Catalogued(codes::TYPE_MISMATCH))
                && (omission.extent).is_none_or(|extent| contains_location(extent, report.primary))
            {
                let path = (omission.path)();
                // GEN-7a: a use no argument of the enclosing instance
                // decides is told where it is written, and not again.
                let told = |earlier: &Diagnostic| {
                    earlier.code == report.code
                        && earlier.message == report.message
                        && (earlier.related.iter()).any(|label| label.location == report.primary)
                        && path.calls().any(|call| call.at() == earlier.primary)
                };
                let mut earlier = self.reported.iter().chain(diagnostics.as_slice());
                if !earlier.any(told) {
                    self.report_at_omission(&path, report, diagnostics);
                }
                continue;
            }
            if !diagnostics.as_slice().contains(&report) {
                diagnostics.emit(report);
            }
        }
    }

    fn report_at_omission(
        &self,
        here: &MakingPath,
        report: Diagnostic,
        diagnostics: &mut Diagnostics,
    ) {
        let mut paths = self.making_paths.map_or_else(Vec::new, |paths| paths());
        if paths.is_empty() {
            paths.push(here.calls().cloned().collect());
        } else {
            for outer in &mut paths {
                *outer = here.calls().cloned().chain(std::mem::take(outer)).collect();
            }
        }
        let paths: Vec<&[MakingCall]> = paths.iter().map(Vec::as_slice).collect();
        emit_labeled_instance_report(
            report,
            &paths,
            diagnostics,
            "the omitted default is checked here",
        );
    }

    /// Check a default in its defining scope and follow the calls it uses.
    fn specialize(
        &mut self,
        program: &'a Program,
        (owner, generics, type_packs): ((usize, usize), &[Argument], &[hir::TypePackArgument]),
        (default, written, parameter, at, carry_path): (
            &'a hir::DefaultExpr,
            Option<Written<'_>>,
            &Parameter,
            Location,
            bool,
        ),
        implicit_null: bool,
        diagnostics: &mut Diagnostics,
    ) {
        let pack_condition = default.needs_pack_specialization();
        if self.pack_conditions_only && !pack_condition {
            return;
        }
        // A generic caller can forward its own parameters here. Its
        // concrete call will visit this default with the chosen types.
        let own = generic_locations(program, owner);
        if !default_arguments_settled(default, &own, generics, type_packs)
            || !self.within_limit(program, owner, (generics, type_packs), at, diagnostics)
        {
            return;
        }
        let used = DefaultUse {
            owner,
            generics: generics.to_vec(),
            type_packs: type_packs.to_vec(),
            expected: parameter.ty.clone(),
        };
        if !self.first_use(default.value.at, used) {
            return;
        }
        let mut reports = Diagnostics::new();
        let specialized = program.specialize_parameter_default(
            default,
            owner,
            generics,
            type_packs,
            parameter,
            &mut reports,
        );
        // GEN-6g.4: use the same fallback as inherited_default, without
        // specializing this expression a second time just to check its type.
        if implicit_null
            && reports.has_errors()
            && reports
                .as_slice()
                .iter()
                .all(|report| report.category == Category::Type)
        {
            return;
        }
        if !reports.has_errors() && default.names_generic_parameter(&own) {
            with_configuration_typer(program, owner, &mut reports, |typer| {
                typer.check_default_evaluation(written, default.value.at, parameter, generics);
            });
        }
        let containing = self.containing_default.clone();
        let path = || {
            MakingPath::new(
                MakingCall::new(program, owner, generics, type_packs, at),
                containing.clone(),
            )
        };
        self.tell(
            &reports,
            &Omission {
                path: &path,
                at,
                field: false,
                keeps_type_fault: parameter.configuration || generics.is_empty(),
                pack_condition,
                extent: written.map(|node| Location {
                    file: default.value.at.file,
                    span: node.span(),
                }),
            },
            diagnostics,
        );
        if !reports.has_errors() {
            // GEN-16: the specialized expression can call a candidate
            // that was not known when its source declaration was read.
            let dependent_calls = if carry_path {
                dependent_default_call_sites(program, &own, &default.value)
            } else {
                Vec::new()
            };
            self.pending.push(PendingDefault {
                value: specialized.value,
                path: path(),
                dependent_calls,
            });
        }
    }
}

/// Where each generic parameter of a function or a struct is declared.
fn generic_locations(program: &Program, owner: (usize, usize)) -> Vec<Location> {
    match &program.modules[owner.0].details[owner.1] {
        Detail::Callable(signature) => signature.generics.iter().map(|g| g.at).collect(),
        Detail::Struct(read) => read.generics.iter().map(|g| g.at).collect(),
        _ => Vec::new(),
    }
}

/// The calls of a default that depend on the generic arguments are made by
/// the call that omits it, a configuration parameter's too (FN-18). Pack
/// guards retain their dedicated traversal.
/// `own` are the generic parameters of the function that declares it.
pub(super) fn follows_omitted_default(
    parameter: &Parameter,
    default: &hir::DefaultExpr,
    own: &[Location],
) -> bool {
    !default.needs_pack_specialization()
        && (names_parameter(&parameter.ty) || default.names_generic_parameter(own))
}

/// A configuration parameter with a default of its own.
fn configuration_default(parameter: &Parameter) -> bool {
    parameter.configuration && parameter.has_default
}

/// GEN-16: a call in a default uses the operator's own requirements,
/// with the operator's types in place and its lexical candidates visible.
pub(crate) fn operator_default_answers(
    program: &Program,
    operator: (usize, usize),
    generics: &[Argument],
    uses: &[(usize, Location)],
    diagnostics: &mut Diagnostics,
) -> Vec<hir::Answer> {
    with_configuration_typer(program, operator, diagnostics, |typer| {
        typer.answers_for_default(operator.0, operator.1, generics, uses)
    })
}

/// Apply the ordinary place rules to the substituted expression in the
/// operator's context. No syntax or nested defaults are read again.
pub(crate) fn fit_operator_default(
    program: &Program,
    operator: (usize, usize),
    mut value: Expr,
    parameter: &Parameter,
    diagnostics: &mut Diagnostics,
) -> Expr {
    let null = matches!(value.kind, ExprKind::Literal(Value::Null));
    let expected = parameter_default_type(&parameter.ty, null);
    if value.ty == *expected
        || names_parameter(expected)
        || !whole(expected)
        || names_parameter(&value.ty)
    {
        return value;
    }
    if null {
        if matches!(expected, Type::Nullable(_)) {
            value.ty = expected.clone();
        } else if !matches!(expected, Type::Unknown | Type::Signal) {
            diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!(
                    "`null` is no default of `{}`, which takes `{expected}`",
                    parameter.name
                ),
                "TYPE-14",
            ));
        }
        return value;
    }
    // TYPE-10, GEN-5d: a parameter takes a list of any size (`left_out`).
    if fixed_list_for_parameter(expected, &value.ty) {
        return value;
    }
    let place = format!("the default of `{}`", parameter.name);
    let mut value = with_configuration_typer(program, operator, diagnostics, |typer| {
        typer.fit_default(value, &parameter.ty, expected, &place)
    });
    lifting::record_value(program, &mut value);
    value
}

/// Fits supplied configuration as a value of the selected candidate's
/// parameter (FN-18). The original call still checks its public type.
pub(crate) fn fit_required_configuration(
    program: &Program,
    caller: (usize, usize),
    mut value: Expr,
    expected: &Type,
    name: &str,
    context: &ConfigurationRead,
    diagnostics: &mut Diagnostics,
) -> Expr {
    if names_parameter(expected) || !whole(expected) || names_parameter(&value.ty) {
        return value;
    }
    if matches!(value.kind, ExprKind::Literal(Value::Null)) {
        if matches!(expected, Type::Nullable(_)) {
            value.ty = expected.clone();
        } else if !matches!(expected, Type::Unknown | Type::Signal) {
            diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                value.at,
                format!(
                    "`null` cannot be given to the configuration parameter `{name}`, which takes `{expected}`"
                ),
                "TYPE-14",
            ));
        }
        return value;
    }
    fit_configuration(
        program,
        caller,
        value,
        expected,
        name,
        Some(context),
        diagnostics,
    )
}

fn fit_configuration(
    program: &Program,
    declaration: (usize, usize),
    value: Expr,
    expected: &Type,
    name: &str,
    context: Option<&ConfigurationRead>,
    diagnostics: &mut Diagnostics,
) -> Expr {
    with_configuration_typer(program, declaration, diagnostics, |typer| {
        typer.fit_with(
            value,
            expected,
            &format!("the configuration parameter `{name}`"),
            context,
        )
    })
}

fn with_configuration_typer<T>(
    program: &Program,
    declaration: (usize, usize),
    diagnostics: &mut Diagnostics,
    use_typer: impl FnOnce(&mut Typer<'_>) -> T,
) -> T {
    let owner = &program.modules[declaration.0];
    let Detail::Callable(signature) = &owner.details[declaration.1] else {
        unreachable!("configuration is read in a callable declaration");
    };
    let (written, calls) = (HashMap::new(), HashMap::new());
    let selecting = RefCell::new(Vec::new());
    let mut typer = Typer::bare(
        program,
        owner,
        &owner.declarations[declaration.1],
        signature,
        Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        },
        diagnostics,
    );
    use_typer(&mut typer)
}

/// The reading of a field's default.
#[ext(FieldDefaultReads)]
impl Program {
    /// [`Program::specialize_field_default`], with what the arguments
    /// make wrong of the default reported into `reports`: the check of a
    /// construction that leaves the field out (TYPE-5, UNIT-8).
    pub(crate) fn read_field_default(
        &self,
        field: FieldRef,
        arguments: &[Argument],
        widths: Option<&[usize]>,
        expected: &Type,
        reports: &mut Diagnostics,
    ) -> Option<DefaultExpr> {
        let owner = self.modules.get(field.module)?;
        let declared = owner.declarations.get(field.declaration)?;
        let Detail::Struct(read) = owner.details.get(field.declaration)? else {
            return None;
        };
        let member = read.fields.get(field.field)?;
        let initialized = field_initializer(self, declared, member)?;
        let map = read.single_arguments_in(arguments, widths);
        let type_packs = crate::key_types::applied_packs(read, arguments, widths);
        let packs = crate::pack_types::PackTypes::new(&read.generics, &type_packs);
        let signature = super::candidates::in_instance(&Signature::of_struct(read), &map);
        let active = !map.is_empty() || !type_packs.is_empty();
        let project = |ty: &Type| {
            self.resolve_instance_type(
                packs
                    .project(ty, &map)
                    .unwrap_or_else(|_| crate::declared::substitute_within(ty, &map)),
            )
        };
        tables::field_default(owner, initialized, active, &map, project, |defaults| {
            let mut diagnostics = Diagnostics::new();
            let env = super::Env {
                inputs: super::InstanceInputs {
                    arguments: Some(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect()),
                    pack_inputs: (!type_packs.is_empty()).then_some(super::PackInputs {
                        values: &[],
                        types: &packs,
                    }),
                    ..Default::default()
                },
                ..super::Env::new(self, owner, declared, &signature, defaults)
            };
            let mut typer = Typer::from_env(env, defaults.selecting, &mut diagnostics);
            // UNIT-8: read as the declaration reads it, as a value of
            // what the field's type publishes (TYPE-9, TYPE-11).
            let published = parameter_default_type(expected, member.null_default);
            let value = typer.expression_use(initialized, Some(published));
            let place = format!("the field `{}`", member.name);
            let value = typer.fit_default(value, expected, published, &place);
            let parameter = |at| {
                let generic = signature.generics.iter().find(|generic| generic.at == at)?;
                match &generic.kind {
                    GenericKind::Value(ty) => Some(ty.clone()),
                    _ => None,
                }
            };
            // UNIT-8 and ERR-9: an argument can make evaluation of the cold
            // default fail when the generic declaration alone could not tell.
            if !typer.results.diagnostics.has_errors()
                && typer
                    .typed_in_scope(initialized, Some(published), &parameter, &map)
                    .is_ok_and(|constant| constant.evaluation_failed())
            {
                typer.report_failed_default(value.at, &member.name);
            }
            let mut body = typer.take_default(value).into_body();
            for report in diagnostics.as_slice() {
                reports.emit(report.clone());
            }
            if diagnostics.has_errors() {
                return None;
            }
            record_field_default_lambda_arguments(&mut body, arguments);
            super::record(self, &mut body, false);
            Some(DefaultExpr::from_body(body))
        })
    }
}

/// GEN-13 and FN-17: the same lambda in a reread field default can hold
/// different values and types for different applications of its struct.
fn record_field_default_lambda_arguments(body: &mut Body, arguments: &[Argument]) {
    walk_statements_mut(&mut body.statements, &mut |expression| {
        let callee = match &mut expression.kind {
            ExprKind::Call { callee, .. } => callee,
            ExprKind::StaticCallable(callee) => std::sync::Arc::make_mut(callee),
            _ => return,
        };
        if let Callee::Anonymous(function) = callee {
            function
                .specialization
                .generics
                .extend_from_slice(arguments);
            record_field_default_lambda_arguments(&mut function.body, arguments);
        }
    });
}

/// A configuration default an implementation inherits.
#[ext(ConfigurationDefaults)]
impl Program {
    /// The operator's configuration default inherited by a candidate's parameter
    /// at `slot` (GEN-6g, condition 3). There is none where the candidate
    /// writes its own (condition 2), as for candidate-only configuration.
    pub fn inherited_configuration_default(
        &self,
        callee: &Callee,
        slot: usize,
    ) -> Option<&DefaultExpr> {
        let Callee::Candidate {
            operator,
            module,
            declaration,
            ..
        } = callee
        else {
            return None;
        };
        let (_, default) =
            self.operator_parameter_default(*operator, (*module, *declaration), slot, true)?;
        Some(default)
    }
}

/// The defaults an operator gives its candidates.
#[ext(OperatorDefaultReads)]
impl Program {
    /// GEN-4c, GEN-6g: the operator's default that a call of the candidate
    /// `callee` gives its parameter at `slot` where it is left out: a
    /// configuration parameter's, and that of a parameter in the
    /// parentheses the candidate writes no default for and which admits it.
    /// A `var` parameter admits none (FN-15), and `null` only a `signal`
    /// (TYPE-12) or one written `T?`, which has that of itself (UNIT-8).
    /// [`Program::inherited_default`] holds it to the type the call gives.
    pub(crate) fn operators_default(&self, callee: &Callee, slot: usize) -> Option<&DefaultExpr> {
        let Callee::Candidate {
            operator,
            module,
            declaration,
            ..
        } = callee
        else {
            return None;
        };
        let (_, default) =
            self.operator_parameter_default(*operator, (*module, *declaration), slot, false)?;
        Some(default)
    }

    /// GEN-6g, UNIT-8: the public slot and initializer actually inherited
    /// by a candidate parameter. Cycle checking needs the declaring slot,
    /// while specialization uses the expression written there.
    pub(crate) fn operator_parameter_default(
        &self,
        operator: (usize, usize),
        called: (usize, usize),
        slot: usize,
        configuration_only: bool,
    ) -> Option<(usize, &DefaultExpr)> {
        let owner = self.modules.get(operator.0)?;
        let Detail::Callable(public) = owner.details.get(operator.1)? else {
            return None;
        };
        let Detail::Callable(candidate) = self.modules.get(called.0)?.details.get(called.1)? else {
            return None;
        };
        let taken = candidate.parameters.get(slot)?;
        if taken.has_default || !taken.configuration && (configuration_only || taken.var) {
            return None;
        }
        let index = public
            .candidate_parameters(candidate)
            .position(|index| index == Some(slot))?;
        let default = owner.defaults.get(operator.1)?.get(index)?.as_ref()?;
        let null = matches!(default.value.kind, ExprKind::Literal(Value::Null));
        (taken.configuration || !null || taken.ty == Type::Signal).then_some((index, default))
    }

    /// GEN-6/10/17: inherited defaults use the public operator's packs,
    /// preserving reflected keys and falling back to positional tuple arguments.
    /// This applies even when the selected candidate has no generics.
    pub(crate) fn operator_default_packs(
        &self,
        operator: (usize, usize),
        generics: &[Argument],
        reflected: &[TypePackArgument],
    ) -> Vec<TypePackArgument> {
        let Detail::Callable(signature) = &self.modules[operator.0].details[operator.1] else {
            return Vec::new();
        };
        signature
            .generics
            .iter()
            .zip(generics)
            .enumerate()
            .filter_map(|(index, (generic, argument))| {
                if !matches!(generic.kind, crate::GenericKind::Pack { .. }) {
                    return None;
                }
                if let Some(pack) = reflected.iter().find(|pack| pack.parameter == index) {
                    return Some(pack.clone());
                }
                let Argument::Type(Type::Tuple(types)) = argument else {
                    return None;
                };
                Some(TypePackArgument::positional(index, types.clone()))
            })
            .collect()
    }
}
