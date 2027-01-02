//! Walks the defaults that calls and constructions leave out, after body
//! typing, in layer 14.
//!
//! Each used default is checked with the arguments of the call that omits
//! it, and the calls it makes are followed (UNIT-8, TYPE-5, GEN-16). What
//! an operator's default is and how it fits its place is in
//! [`super::operator_defaults`]. The types a default writes are held to
//! GEN-7's I10 and I11 there too, by [`super::instance_types`].

use crate::instance::{DefaultInputs, InstanceDefaults};
use crate::layout_queries::LayoutChecks;
use crate::substitution::Specialization;
use crate::values::constants::{FieldDefaults, RangePasses, field_initializer, with_field_default};
use crate::values::instance_requests::InstanceRequests;
use crate::values::operands::SourceOperands;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};

use super::fit::whole;
use super::instance_walk::{IndependentSourceBodies, made_by};
use super::lifting::fixed_list_extent;
use super::operands::{SourceUse, written_default_at};
use super::operator_defaults::{
    ConfigurationDefaults, FieldDefaultReads, OperatorDefaultReads, applied_parameter,
    follows_omitted_default, omitted_fields, provisional_callback, with_configuration_typer,
};
use super::requirements::branch_types::{BranchInstance, InstanceBranches};
use super::requirements::{
    Made, MakingCall, MakingPath, contains_location, default_arguments_settled,
    default_passes_arguments, emit_omission_report, extend_with_omissions, naming_instances,
    past_the_limit, resolved_default_argument, settled_argument,
};
use super::tables::{self, BranchTables};
use super::{PackTypes, Typer, Written};
use crate::body::{OwnerId, Site};
use crate::codes;
use crate::declared::names_parameter;
use crate::hir::{self, Callee, Expr, ExprKind, Node, Stmt};
use crate::program::{Home, Program, Typed};
use crate::types::{Argument, Constant, ConstantValue, Detail, FieldRef, Parameter, Type};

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
        for (home, typed) in module.typed() {
            match (home, typed) {
                // Read above, with the declaration's owner.
                (Home::Declaration(_) | Home::Default(..) | Home::Expect(_), _) => {}
                (_, Typed::Body(body)) => hir::walk_statements(&body.statements, &mut visit),
                (_, Typed::Run(run)) => run.call.walk(&mut visit),
                (_, Typed::Value(constant)) => constant.value.walk(&mut visit),
                (_, Typed::Expectations(_)) => {}
            }
        }
    }
    made
}

/// Each used default is specialized once in its effective environment.
/// An explicit worklist keeps cycles and long chains out of the Rust
/// stack. As in the walk of body instances, the instances one expression
/// makes are bounded by INSTANCES (GEN-13).
#[derive(Default)]
pub(super) struct Defaults<'a> {
    /// The declaration under the initial walk. Instances have already selected.
    owner: Option<OwnerId>,
    /// The uses followed, by the place of the default, each with its place in
    /// `inside`.
    seen: HashMap<Location, Vec<(DefaultUse, usize)>>,
    /// For each use followed, the use whose default makes it.
    inside: Vec<Option<usize>>,
    /// The omissions that need a default which is followed already.
    repeated: Vec<RepeatedOmission>,
    /// What was told of each use, as reported before it got its place.
    faults: Vec<(usize, Diagnostic)>,
    /// The arguments of each declaration whose defaults are left out.
    instances: HashMap<(usize, usize), Vec<Given>>,
    /// The declaration that exhausted the instance budget.
    exhausted: Option<(usize, usize)>,
    /// GEN-39d.1 needs the selected expressions after checking, without
    /// repeating the diagnostic and warning passes.
    coverage: Option<Coverage>,
    pending: Vec<PendingDefault>,
    /// Path to the default whose expression the worklist is visiting.
    containing_default: Option<Rc<MakingPath>>,
    /// The place in `inside` of the use of that default.
    containing_use: Option<usize>,
    pack_conditions_only: bool,
    /// Enclosing body-instance paths, needed only if a default rejects.
    making_paths: Option<&'a dyn Fn() -> Vec<Vec<MakingCall>>>,
    /// What is reported so far.
    reported: &'a [Diagnostic],
    /// How many of those reading the declarations reported.
    read: usize,
}

struct Coverage {
    scope: Option<crate::TestCandidateScope>,
    pending: Vec<CoverageInitializer>,
}

/// An omitted default queued for coverage, with the declaration instance
/// that used it so each root expression keeps its own instance budget.
pub(super) struct CoverageInitializer {
    owner: (usize, usize),
    given: Given,
    pub(super) default: hir::DefaultExpr,
}

/// The generic arguments and the type packs a call or a construction gives.
type Given = (Vec<Argument>, Vec<hir::TypePackArgument>);

struct PendingDefault {
    value: Expr,
    /// Its place among the uses followed.
    used: usize,
    path: Rc<MakingPath>,
    dependent_calls: Vec<Location>,
    /// The structs that the types in its selected arms apply (GEN-3).
    applied: Vec<Made>,
}

/// A call or a construction that leaves out a default which is followed from an
/// earlier one: another route to what that default has wrong (GEN-7p).
struct RepeatedOmission {
    /// The use that is followed.
    used: usize,
    /// What the call makes an instance of, with what it gives.
    callee: (usize, usize),
    given: Given,
    at: Location,
    /// The default that makes the call, and its use.
    containing: Option<Rc<MakingPath>>,
    inside: Option<usize>,
}

/// Where the reports of one omitted default go.
struct Omission<'a> {
    /// The place of the use among those followed.
    used: usize,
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
    /// The tests' view that a test's own default is read in (TST-1).
    tests: Option<crate::TestCandidateScope>,
    expected: Type,
}

/// A call first resolved in a forwarded pack body can omit a pack-guarded
/// default. Ordinary default checking retains its existing traversal.
///
/// `at` is the call written outside every generic body, and `here` the calls
/// from it to the body that makes the call `value`. What the default makes is
/// told at `at`, with the whole path (GEN-7p). The caller gives its own path to
/// what is added to `diagnostics`.
pub(super) fn check_forwarded_default(
    program: &Program,
    value: &Expr,
    (at, here): (Location, &Rc<MakingPath>),
    made: &mut Vec<Made>,
    diagnostics: &mut Diagnostics,
) {
    let first = made.len();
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
    for call in &mut made[first..] {
        // GEN-7a: one without a path depends on no argument of the call, and
        // is told where it is written.
        if let Some(via) = &call.via {
            call.via = Some(via.inside(here));
            call.at = at;
        }
    }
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
        if defaults.exhausted.is_some() {
            break;
        }
        concrete_default_calls(
            program,
            &default.value,
            (&default.path, &default.dependent_calls),
            made,
        );
        made.extend(default.applied);
        defaults.containing_default = Some(default.path);
        defaults.containing_use = Some(default.used);
        default
            .value
            .walk(&mut |value| defaults.visit(program, value, diagnostics));
    }
    defaults.name_other_routes(program, diagnostics);
}

// FN-14: in a walk that already descends into anonymous functions,
// only named references can omit configuration at the reference itself.
fn can_omit(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::Call { .. } | ExprKind::Construct { .. }
    ) || matches!(&value.kind, ExprKind::StaticCallable(callee)
            if !matches!(callee.as_ref(), Callee::Anonymous(_)))
}

impl<'a> Defaults<'a> {
    /// GEN-39d.1, TST-1: collect omissions once per program view.
    pub(super) fn for_coverage(scope: Option<crate::TestCandidateScope>) -> Self {
        Self {
            coverage: Some(Coverage {
                scope,
                pending: Vec::new(),
            }),
            ..Self::default()
        }
    }

    /// UNIT-8: use the same supplied slots, inherited defaults and bounds
    /// as checking. The caller already walks anonymous bodies (FN-14).
    pub(super) fn collect(&mut self, program: &'a Program, value: &Expr) -> Option<(usize, usize)> {
        if can_omit(value) {
            self.visit(program, value, &mut Diagnostics::new());
        }
        self.exhausted
    }

    /// Clear the per-root instance budget while keeping deduplication across
    /// the view (GEN-13, GEN-39d.1).
    pub(super) fn reset_budget(&mut self) {
        self.instances.clear();
    }

    /// Take all queued root initializers for coverage.
    pub(super) fn take_initializers(&mut self) -> Vec<CoverageInitializer> {
        self.coverage
            .as_mut()
            .map_or_else(Vec::new, |coverage| std::mem::take(&mut coverage.pending))
    }

    /// Start a new root budget seeded with the instance that omitted `item`.
    pub(super) fn seed_budget(&mut self, item: &CoverageInitializer) {
        self.instances.clear();
        self.instances
            .entry(item.owner)
            .or_default()
            .push(item.given.clone());
    }

    /// Take the next initializer for the caller's iterative type walk.
    pub(super) fn next_initializer(&mut self) -> Option<hir::DefaultExpr> {
        self.coverage
            .as_mut()?
            .pending
            .pop()
            .map(|item| item.default)
    }

    fn scope(&self, callee: &Callee) -> Option<crate::TestCandidateScope> {
        self.coverage
            .as_ref()
            .map_or_else(|| callee.test_candidates(), |coverage| coverage.scope)
    }

    fn visit(&mut self, program: &'a Program, value: &Expr, diagnostics: &mut Diagnostics) {
        if self.exhausted.is_some() {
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
        if can_omit(value) {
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
    extend_with_omissions(diagnostics, &reports);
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
    let given = DefaultInputs {
        generics,
        type_packs: callee.type_packs(),
        test_candidates: checking.scope(callee),
    };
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
        // TST-1: a default that names no generic parameter is judged where it
        // is written, and one of a test's own function again in its view.
        if !default.depends_on_generics(&parameter.ty, &own)
            && given.tests_view(program, owner, default).is_none()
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
            (owner, given),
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
            (
                *operator,
                DefaultInputs {
                    generics: operator_generics,
                    type_packs: &packs,
                    test_candidates: checking.scope(callee),
                },
            ),
            (default, written, &concrete, at, carry_path),
            matches!(candidate.parameters[slot].ty, Type::Nullable(_)),
            diagnostics,
        );
    }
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
        let limits = &program.limits;
        if instances.len() < program.most_instances()
            && crate::instance_set::bounded_instance_key(limits, owner, generics, type_packs, &[])
                .is_some()
        {
            instances.push((generics.to_vec(), type_packs.to_vec()));
            return true;
        }
        self.exhausted = Some(owner);
        if self.coverage.is_some() {
            return false;
        }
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

    /// Record a use of the default at `default`, which the call at `at` makes
    /// with an instance of `callee`. Gives its place among the uses, or `None`
    /// where it was followed before: the call is then another route to it.
    fn first_use(
        &mut self,
        default: Location,
        used: DefaultUse,
        (callee, at): ((usize, usize), Location),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
    ) -> Option<usize> {
        let uses = self.seen.entry(default).or_default();
        let Some(&(_, followed)) = uses.iter().find(|(earlier, _)| *earlier == used) else {
            let place = self.inside.len();
            uses.push((used, place));
            self.inside.push(self.containing_use);
            return Some(place);
        };
        if self.coverage.is_none() {
            self.repeated.push(RepeatedOmission {
                used: followed,
                callee,
                given: (generics.to_vec(), type_packs.to_vec()),
                at,
                containing: self.containing_default.clone(),
                inside: self.containing_use,
            });
        }
        None
    }

    /// The use at `place`, and each whose default leads to it.
    fn uses_out(&self, place: Option<usize>) -> impl Iterator<Item = usize> {
        std::iter::successors(place, |&place| self.inside[place])
    }

    /// GEN-7p, condition 3, ERR-9: a default is followed once, for the first
    /// omission that needs it. Adds the other routes to what was told of it.
    /// They are added after the walk, since a longer route can reach a default
    /// that is judged already.
    fn name_other_routes(&self, program: &Program, diagnostics: &mut Diagnostics) {
        if self.repeated.is_empty() {
            return;
        }
        for (used, fault) in &self.faults {
            let added = self.other_routes(program, *used);
            // Every route of one walk ends at the call that the walk began
            // with. A report that does not name it is of another walk.
            let Some(root) = added.last().map(MakingCall::at) else {
                continue;
            };
            let of_this_walk = |told: &Diagnostic| {
                let labelled = |at: Location| told.related.iter().any(|label| label.location == at);
                told.code == fault.code
                    && told.message == fault.message
                    && labelled(fault.primary)
                    && (told.primary == root || labelled(root))
            };
            let told: Vec<_> = (diagnostics.as_slice().iter().enumerate())
                .filter(|(_, told)| of_this_walk(told))
                .map(|(index, _)| index)
                .collect();
            // From the last: an amendment can take out a report after it.
            for index in told.into_iter().rev() {
                diagnostics.amend(index, |told| naming_instances(told, added.iter()));
            }
        }
    }

    /// The calls on each route to the use at `used` but the first.
    fn other_routes(&self, program: &Program, used: usize) -> Vec<MakingCall> {
        let mut named: HashSet<usize> = self.uses_out(Some(used)).collect();
        let mut left: Vec<_> = self.repeated.iter().collect();
        let mut added = Vec::new();
        loop {
            let before = left.len();
            left.retain(|route| {
                if !named.contains(&route.used) {
                    return true;
                }
                // A recursion is no other route to the default.
                if !self.uses_out(route.inside).any(|out| out == route.used) {
                    let (generics, packs) = (&route.given.0, &route.given.1);
                    let call = MakingCall::new(program, route.callee, generics, packs, route.at);
                    added.push(call);
                    let outer = route.containing.iter().flat_map(|path| path.calls());
                    added.extend(outer.cloned());
                    named.extend(self.uses_out(route.inside));
                }
                false
            });
            if left.len() == before {
                return added;
            }
        }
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
            let writer = (field.module, field.declaration);
            let slotted = slotted.into_owned();
            let used = DefaultUse {
                owner: writer,
                generics: slotted.clone(),
                type_packs: packs.clone(),
                tests: None,
                expected: expected.clone(),
            };
            let given = (&arguments[..], &owner_packs[..]);
            let Some(used) = self.first_use(default.value.at, used, (owner, value.at), given)
            else {
                continue;
            };
            let mut reports = Diagnostics::new();
            let mut read = program.read_field_default(
                field,
                &applied,
                split.as_deref(),
                &expected,
                &mut reports,
            );
            if let Some(coverage) = &mut self.coverage {
                if let Some(default) = read {
                    coverage.pending.push(CoverageInitializer {
                        owner,
                        given: (arguments.to_vec(), owner_packs.clone()),
                        default,
                    });
                }
                continue;
            }
            if let Some(checked) = &read
                && let Some(written) = written_field_default(program, field)
            {
                let given = (&slotted[..], &packs[..]);
                let applied = (&applied[..], split.as_deref());
                let unjudged =
                    unjudged_field_parts(program, field, applied, (written, &checked.value));
                check_written_types(program, writer, (written, unjudged), given, &mut reports);
                if reports.has_errors() {
                    read = None;
                }
            }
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
                    used,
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
                    used,
                    path: path(),
                    dependent_calls: dependent_default_call_sites(program, &own, &default.value),
                    applied: Vec::new(),
                });
            }
        }
    }

    /// Give each report of an omitted default its place.
    ///
    /// GEN-7: the call or the construction that leaves the default out,
    /// with any enclosing instance calls, decides what the default is, so
    /// it is where the default's fault is reported. A `constant.failure`
    /// keeps the expression that fails (UNIT-8, ERR-9). The size of a list or a
    /// window is part of a type and no such expression: where a call's arguments
    /// make it fail, the call is told (TYPE-10, TYPE-11).
    fn tell(
        &mut self,
        reports: &Diagnostics,
        omission: &Omission<'_>,
        diagnostics: &mut Diagnostics,
    ) {
        for report in reports.as_slice() {
            let size = !omission.field && matches!(report.rule, Some("TYPE-10" | "TYPE-11"));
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
                && !size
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
                self.faults.push((omission.used, report.clone()));
                // GEN-7p, condition 3: one told at the outside call is the same
                // error by another route, which it names.
                let outside = path.calls().last().map(MakingCall::at);
                let by_another_route = |earlier: &Diagnostic| {
                    self.making_paths.is_none() && Some(earlier.primary) == outside && told(earlier)
                };
                let another = (diagnostics.as_slice().iter()).position(by_another_route);
                if let Some(index) = another {
                    diagnostics.amend(index, |earlier| naming_instances(earlier, path.calls()));
                } else if !(self.reported.iter().chain(diagnostics.as_slice())).any(told) {
                    self.report_at_omission(&path, &report, diagnostics);
                }
                continue;
            }
            diagnostics.emit(report);
        }
    }

    fn report_at_omission(
        &self,
        here: &MakingPath,
        report: &Diagnostic,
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
        emit_omission_report(report, &paths, diagnostics);
    }

    /// Check a default in its defining scope and follow the calls it uses.
    fn specialize(
        &mut self,
        program: &'a Program,
        (owner, given): ((usize, usize), DefaultInputs<'_>),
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
        let DefaultInputs {
            generics,
            type_packs,
            ..
        } = given;
        let tests = given.tests_view(program, owner, default);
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
            tests,
            expected: parameter.ty.clone(),
        };
        let call = (owner, at);
        let Some(used) = self.first_use(default.value.at, used, call, (generics, type_packs))
        else {
            return;
        };
        let mut reports = Diagnostics::new();
        let specialized =
            program.specialize_parameter_default(default, owner, given, parameter, &mut reports);
        if let Some(coverage) = &mut self.coverage {
            if !reports.has_errors() {
                coverage.pending.push(CoverageInitializer {
                    owner,
                    given: (generics.to_vec(), type_packs.to_vec()),
                    default: specialized,
                });
            }
            return;
        }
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
        let unit = &program.modules[owner.0];
        let declared = &unit.declarations[owner.1];
        let view = given.test_candidates;
        let callee = (
            owner,
            crate::TestCandidateScope::of_writer(program, view, unit, declared),
        );
        let given = (generics, type_packs);
        let mut applied = Vec::new();
        let mut faults = Diagnostics::new();
        // GEN-7j: a branch that a test of a type selects is judged where it is
        // selected.
        if let Some(written) = written {
            applied = check_selected_arms(program, callee, written, given, &mut faults);
            if faults.has_errors() {
                reports = without_repeats(&reports, &faults);
            }
        }
        let judged = !reports.has_errors() && !faults.has_errors();
        if judged && default.names_generic_parameter(&own) {
            with_configuration_typer(program, (owner, tests), &mut reports, |typer| {
                typer.check_default_evaluation(written, default.value.at, parameter, generics);
            });
        }
        if judged
            && !reports.has_errors()
            && let Some(written) = written
        {
            let default = (written, tables::unjudged_branches(program, written.owner));
            check_written_types(program, owner, default, given, &mut reports);
        }
        let containing = self.containing_default.clone();
        let path = || {
            MakingPath::new(
                MakingCall::new(program, owner, generics, type_packs, at),
                containing.clone(),
            )
        };
        let omission = |arm_fault: bool| Omission {
            used,
            path: &path,
            at,
            field: false,
            keeps_type_fault: !arm_fault && (parameter.configuration || generics.is_empty()),
            // A fault of a type in an arm is told with the path to it.
            pack_condition: pack_condition && !arm_fault,
            extent: written.map(|node| Location {
                file: default.value.at.file,
                span: node.span(),
            }),
        };
        self.tell(&reports, &omission(false), diagnostics);
        self.tell(&faults, &omission(true), diagnostics);
        if !reports.has_errors() && !faults.has_errors() {
            self.enqueue_specialized_default(
                program,
                (owner, tests),
                (default, &own, carry_path),
                (specialized, used, path(), applied),
            );
        }
    }

    /// Records warning reads and queues a cleanly specialized default for
    /// downstream call checking (ERR-10, FN-7, GEN-16).
    fn enqueue_specialized_default(
        &mut self,
        program: &'a Program,
        (owner, tests): ((usize, usize), Option<crate::TestCandidateScope>),
        (default, own, carry_path): (&'a hir::DefaultExpr, &[Location], bool),
        (specialized, used, path, mut applied): (
            hir::DefaultExpr,
            DefaultUse,
            Rc<MakingPath>,
            Vec<Made>,
        ),
    ) {
        let mut reports = Diagnostics::new();
        // ERR-10, FN-7: a callback in an arm this call selects is typed
        // only here, not where the default is declared (CTRL-16).
        with_configuration_typer(program, (owner, tests), &mut reports, |typer| {
            let locals = &specialized.locals;
            typer.results.record_warning_reads(locals, |visit| {
                specialized.value.walk(visit);
            });
        });
        // GEN-16: the specialized expression can call a candidate
        // that was not known when its source declaration was read.
        let dependent_calls = if carry_path {
            dependent_default_call_sites(program, own, &default.value)
        } else {
            Vec::new()
        };
        for made in &mut applied {
            let (generics, packs) = (&made.generics, &made.type_packs);
            let call = MakingCall::new(program, made.callee, generics, packs, made.at);
            made.via = Some(MakingPath::new(call, Some(Rc::clone(&path))));
        }
        self.pending.push(PendingDefault {
            value: specialized.value,
            used,
            path,
            dependent_calls,
            applied,
        });
    }
}

/// UNIT-8, GEN-7 I10 and I11: the types that the default `written` writes, as
/// the call or the construction that leaves it out makes them: how many
/// arguments each struct application has (GEN-10c), and a `signal` in one
/// (TYPE-12). `owner` is the declaration that writes the default, `unjudged`
/// the parts of it that are not judged here, and the arguments are what it is
/// given, one for each generic parameter.
fn check_written_types(
    program: &Program,
    owner: (usize, usize),
    (written, unjudged): (Written<'_>, Vec<Site>),
    (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
    reports: &mut Diagnostics,
) {
    let declared = match &program.modules[owner.0].details[owner.1] {
        Detail::Callable(signature) => &signature.generics,
        Detail::Struct(read) => &read.generics,
        _ => return,
    };
    if declared.is_empty() {
        return;
    }
    let types: Vec<_> = program.site_types(written.site(), unjudged).collect();
    if types.is_empty() {
        return;
    }
    let map: Vec<(Location, &Argument)> = declared
        .iter()
        .map(|generic| generic.at)
        .zip(generics)
        .collect();
    let packs = PackTypes::new(declared, type_packs);
    // CTRL-16: an arm on a pack's key counts only where the call selects it.
    let places: Vec<_> = types.iter().map(|(at, _)| *at).collect();
    let branches = InstanceBranches::of(program, owner, &map, &packs, &places);
    super::instance_types::branch_types(
        program,
        types.into_iter().filter(|(at, _)| branches.composes(*at)),
        (&map, &packs),
        |ty| packs.project(ty, &map).ok(),
        reports,
    );
}

/// UNIT-8, GEN-7j: the types in the arms of the default `written` that a test
/// of a type selects, judged for the call that leaves it out. The instance walk
/// judges those of the body ([`InstanceBranches::without_defaults`]). Gives the
/// structs that they apply, whose `requires` the walk reads (GEN-3).
fn check_selected_arms(
    program: &Program,
    callee: ((usize, usize), Option<crate::TestCandidateScope>),
    written: Written<'_>,
    given: (&[Argument], &[hir::TypePackArgument]),
    reports: &mut Diagnostics,
) -> Vec<Made> {
    let mut applied = Vec::new();
    let default = tables::place(program, written.site());
    let arms = program.unjudged_branch_places(written.owner);
    if !arms.iter().any(|&arm| contains_location(default, arm)) {
        return applied;
    }
    let Some(instance) = BranchInstance::of(program, callee, given, &[]) else {
        return applied;
    };
    let (map, packs) = (&instance.map[..], &instance.packs);
    let branches = instance.branches.in_default(program, default);
    let faults = branches.reports(program, callee.0, map, packs);
    if faults.has_errors() {
        reports.extend(faults.as_slice().iter().cloned());
    } else {
        branches.applied_in_branches(program, instance.scope, (map, packs), &mut applied);
    }
    applied
}

/// ERR-9: `reports`, those of reading a default, but for each that `faults`,
/// those of the types in its selected arms, tells too. Any other report has a
/// cause of its own: the reading takes a type with a size at fault as unknown
/// ([`tables::Projected::forget_faulty_sizes`]), and tells nothing of its use.
fn without_repeats(reports: &Diagnostics, faults: &Diagnostics) -> Diagnostics {
    let repeats = |report: &Diagnostic| {
        (faults.as_slice().iter())
            .any(|fault| report.primary == fault.primary && report.code == fault.code)
    };
    let mut kept = Diagnostics::new();
    kept.extend((reports.as_slice().iter().filter(|report| !repeats(report))).cloned());
    kept
}

/// CTRL-16: the parts of the default of `field` that [`check_written_types`]
/// leaves unjudged. [`InstanceBranches`] reads no struct, so they are the arms
/// that only an instance selects, and the body of each loop but an ordinary
/// one that may have a pass. What a loop is over is read before any pass, and
/// is judged. `checked` is the default as read with the arguments `applied`.
fn unjudged_field_parts(
    program: &Program,
    field: FieldRef,
    applied: (&[Argument], Option<&[usize]>),
    (written, checked): (Written<'_>, &Expr),
) -> Vec<Site> {
    let mut unjudged = tables::selected_branches(program, written.owner);
    let iterations = tables::iterations(program, written.owner);
    if iterations.is_empty() {
        return unjudged;
    }
    let loops = loops_of(checked);
    let mut silent = Diagnostics::new();
    let ordinary = with_field_default(program, field, applied, false, &mut silent, |typer, _| {
        let ordinary = |node: &SourceUse| {
            let at = node.at();
            loops
                .iter()
                .any(|found| found.at == at && found.may_pass(typer, node))
        };
        iterations.iter().map(ordinary).collect::<Vec<_>>()
    })
    .unwrap_or_default();
    unjudged.extend(
        iterations
            .iter()
            .enumerate()
            .filter(|(index, _)| !ordinary.get(*index).is_some_and(|ordinary| *ordinary))
            .filter_map(|(_, node)| node.iteration_body())
            .map(|body| tables::branch_site(program, body.owner, body.used)),
    );
    unjudged
}

/// A loop that is one in a default as read with its arguments, so its body is
/// read once for every pass. One over a struct's fields or a pack's keys is
/// none there: it is its passes, written out (CTRL-15, GEN-17).
struct OrdinaryLoop<'a> {
    at: Location,
    sequence: &'a Expr,
    /// The number of passes, where the reading has it (EXPR-17).
    count: Option<&'a Constant>,
}

impl OrdinaryLoop<'_> {
    /// CTRL-12, CTRL-15: whether the loop, written at `node`, has a pass or
    /// is not known to have none.
    fn may_pass(&self, typer: &Typer<'_>, node: &SourceUse) -> bool {
        if let Some(count) = self.count {
            return !matches!(count.value, ConstantValue::Int(0));
        }
        if matches!(self.sequence.kind, ExprKind::Range { .. }) {
            // EXPR-16: a bound that is a local, or that an operator of the
            // program's own gives (GEN-4a), proves no number of passes.
            let bounds = node
                .iteration_domain()
                .filter(|_| typer.bounds_answered_by_core(self.sequence))
                .and_then(|domain| typer.range_bounds(&domain));
            return !matches!(bounds, Some(RangePasses::Known(passes)) if passes.is_empty());
        }
        !matches!(
            self.sequence.ty,
            Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown | Type::Hole
        )
    }
}

/// The loops of `checked`, statements and loop forms (CTRL-12, EXPR-17).
fn loops_of(checked: &Expr) -> Vec<OrdinaryLoop<'_>> {
    let mut found = Vec::new();
    checked.walk_nodes(&mut |node| match node {
        Node::Statement(Stmt::For { sequence, at, .. }) => found.push(OrdinaryLoop {
            at: *at,
            sequence,
            count: fixed_list_extent(&sequence.ty),
        }),
        Node::Expression(Expr {
            kind:
                ExprKind::ListComprehension {
                    sequence,
                    collection_size,
                    ..
                },
            ty,
            at,
            ..
        }) => found.push(OrdinaryLoop {
            at: *at,
            sequence,
            count: fixed_list_extent(ty).or(collection_size.as_deref()),
        }),
        _ => {}
    });
    found
}

/// Where the default of `field` is written, if its struct writes one.
fn written_field_default(program: &Program, field: FieldRef) -> Option<Written<'_>> {
    let unit = program.modules.get(field.module)?;
    let declared = unit.declarations.get(field.declaration)?;
    let Detail::Struct(read) = unit.details.get(field.declaration)? else {
        return None;
    };
    field_initializer(program, declared, read.fields.get(field.field)?)
}

/// Where each generic parameter of a function or a struct is declared.
fn generic_locations(program: &Program, owner: (usize, usize)) -> Vec<Location> {
    match &program.modules[owner.0].details[owner.1] {
        Detail::Callable(signature) => signature.generics.iter().map(|g| g.at).collect(),
        Detail::Struct(read) => read.generics.iter().map(|g| g.at).collect(),
        _ => Vec::new(),
    }
}

/// Only calls specialization makes, rather than calls already known
/// when the written default was checked, get an omitted-default path.
fn dependent_default_call_sites(
    program: &Program,
    declared: &[Location],
    expression: &Expr,
) -> Vec<Location> {
    let mut calls = Vec::new();
    made_by(program, expression, &mut calls);
    calls
        .into_iter()
        .filter(|call| default_passes_arguments(call, declared))
        .map(|call| call.at)
        .collect()
}

/// The calls an omitted, specialized default makes with resolved arguments
/// and evidence. Follow these as ordinary instances, including helper bodies
/// that can themselves omit an inherited default (GEN-16, UNIT-8).
fn concrete_default_calls(
    program: &Program,
    expression: &Expr,
    (path, dependent_calls): (&Rc<MakingPath>, &[Location]),
    made: &mut Vec<Made>,
) {
    fn concrete(answer: &hir::Answer) -> bool {
        match answer {
            hir::Answer::Candidate {
                generics,
                requirements,
                ..
            } => {
                generics.iter().all(resolved_default_argument) && requirements.iter().all(concrete)
            }
            hir::Answer::Stated(_) | hir::Answer::Unread => false,
        }
    }
    let mut calls = Vec::new();
    made_by(program, expression, &mut calls);
    made.extend(calls.into_iter().filter_map(|mut call| {
        if call.required.is_some()
            || !(call.generics.iter().enumerate())
                .all(|(index, argument)| settled_argument(index, argument, &call.type_packs))
            || !call.answers.iter().all(concrete)
        {
            return None;
        }
        if dependent_calls.contains(&call.at) {
            call.via = Some(MakingPath::new(
                MakingCall::new(
                    program,
                    call.callee,
                    &call.generics,
                    &call.type_packs,
                    call.at,
                ),
                Some(path.clone()),
            ));
        }
        Some(call)
    }));
}
