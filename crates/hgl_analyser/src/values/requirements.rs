//! `requires`: whether a declaration's condition holds for the generic
//! arguments it is called or applied with, and the operations a generic
//! body may call because its requirements name them (GEN-3, GEN-7,
//! GEN-15, GEN-16). Part of the typing pass ([`super`]).

mod applied;
mod branch_types;
mod categories;
mod constants;
mod deferred;
mod equated;
mod excluded;
mod fields;
mod finite;
mod forwarded;
mod identity;
use crate::constant::ConstantSubstitution;
use crate::declared::MemberTypes;
use crate::substitution::Specialization;
use crate::values::call_terms::CallKeys;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::tables::BranchTables;
use easy_ext::ext;
pub(crate) use identity::types_may_meet;
mod instances;
mod line_reports;
mod listed_keys;
mod of_callee;
mod omitted;
mod omitted_arguments;
mod options;
mod pack_keys;
mod rejections;
mod solving;
mod stated;
mod type_pass;
mod type_tests;
mod unmatched;
use crate::body::OwnerId;
use crate::body::Use;
use applied::{applied_packs, arguments_by_slot, open_parameters, packed_struct};
pub(super) use branch_types::{check_branch_keys, made_in_branches};
pub(super) use constants::{
    all_known, known_constant, resolved_default_argument, resolved_default_constant,
};
use constants::{compared, one_of, unworked};
use of_callee::{ToldOfCallee, conjuncts_of_spreads};
pub(crate) use omitted::default_arguments_settled;
use omitted::default_passes_arguments;
pub(super) use omitted::{concrete_default_calls, dependent_default_call_sites};
pub(super) use omitted_arguments::{Omitted, take_defaults, try_take_defaults};
pub(super) use options::{asks_as_graph, requirement_inputs};
use options::{check_options, options_of_operator};
use pack_keys::StatedPack;
pub(super) use solving::{
    strip_null, strip_null_where_resolved, trial_arguments, unjudged_candidate,
};
pub(super) use stated::{abstract_struct, matching_condition, matching_requirement};
pub(super) use unmatched::Incomplete;
use unmatched::first_operand;
pub(crate) use unmatched::warn_unmatched;

pub(crate) use categories::Categories;
pub(super) use categories::category_disjunction;
pub(super) use fields::{field_types, field_view, named_subject, over_fields, tests_its_body};
use finite::{FiniteDomains, combinations};
use instances::{
    ConstArguments, argument_fails, fixed_result, forwarded_parameter, given_in, instance_limit,
    limit_reported, made_by, pack_types, packs_pass_on, passes_on, plain_forwarding, reflects,
    unmet_reported,
};
pub(in crate::values) use instances::{
    IndependentSourceBodies, Made, MakingPath, PACK_GROWTH, PackShape, check_bind_instances,
    check_constant_calls, contains_location, cycle, cycle_flip, cycle_reported,
    emit_instance_report, independent_source_bodies, instances_hold, made_forwarded_callee,
    passes_value_on, past_pack_growth_limit, past_the_limit, rejected_instance,
    report_instance_result_uses, unmet_within,
};
pub(crate) use instances::{MakingCall, emit_labeled_instance_report, instance_name};
pub(in crate::values) use rejections::{past_part_nesting, rejected_call, rejected_reading};
use solving::TrialFacts;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use type_pass::type_pass;

use super::SourceUse;
pub(super) use super::requirement_solver::Unvalued;
use super::requirement_solver::{Asking, Tested, Unjudged};
use crate::body::{
    Term, TokenSite,
    terms::{
        CollectionMode, CoreName, Head, Literal, NameKey, Operand, Predicate, Primitive,
        Role as InputRole, TypeConstructor,
    },
};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location, Severity};
use hgl_source::FileId;

use super::Typer;
use super::call_terms::Wanted;
use super::candidates::{AtInstance, Given, unreadable};
use super::constants::equal_operands;
use super::dependent_packs::PackTypes;
use super::fit::{no_context, placed, whole};
use super::forwarded_packs::{visit_anonymous_bodies, walk_nested_calls};
use super::inference::{fixed, mentions, unsaid};
use super::operands::ungrouped;
pub(super) use super::operands::{pack_view, view_operands};
use super::pack_lengths::pack_lengths;
use super::read_state::PackEntry;
use super::requests::{Requested, from_place};
use crate::constant::Scope;
use crate::declared::{
    names_parameter, same_type, substitute_with_members, substitute_within, weight,
};
use crate::hir::{self, Callee, Expr, ExprKind, ValueCategory};
pub(super) use crate::instance_set::bounded_instance_key;
use crate::instance_set::{ARGUMENTS, InstanceKey, NESTING};
use crate::pack_types::type_pack_bounds;
use crate::program::{
    Binding, Declaration, DeclarationKind, LocalKind, OperatorRef, Phase, Program, Role,
};
use crate::type_facts::plain_value_type;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind, Signature,
    Type,
};
use crate::{codes, error};

/// The operands of a `requires`.
#[ext(RequirementSource)]
impl SourceUse {
    /// GEN-3: a comparison or membership between requirement operands.
    pub(super) fn relation(&self) -> bool {
        matches!(
            self.predicate(),
            Some(Predicate::Equal | Predicate::NotEqual | Predicate::Membership | Predicate::Is)
        )
    }

    /// FN-7, GEN-16: types written directly on parameters or operands. GEN-17
    /// also permits an index when it resolves to a pack member.
    pub(super) fn source_type(&self) -> bool {
        if !self.direct() {
            return false;
        }
        match self.term() {
            Term::Ref(NameKey::Builtin(_)) => true,
            Term::Apply {
                head: Head::Primitive(Primitive::Type(kind)),
                ..
            } => !matches!(kind, TypeConstructor::Pack | TypeConstructor::Function(_)),
            _ => self.named_type(),
        }
    }

    /// GEN-17: a direct pack index in a requirement.
    pub(super) fn index_operand(&self) -> bool {
        self.direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::GetItem),
                    ..
                }
            )
    }

    /// GEN-3: a category literal on the right of a relation.
    pub(super) fn category_operand(&self) -> bool {
        matches!(self.term(), Term::Atom(Literal::Category(_)))
    }

    /// GEN-13, EXPR-1: a type query, written inside any grouping.
    pub(super) fn type_query_operand(&self) -> bool {
        self.ungrouped().direct()
            && matches!(
                self.term(),
                Term::Apply {
                    head: Head::Primitive(Primitive::TypeQuery),
                    ..
                }
            )
    }

    /// GEN-13: the unqualified name in a direct type query.
    pub(super) fn queried_name(&self) -> Option<SourceUse> {
        if !self.type_query_operand() {
            return None;
        }
        let subject = ungrouped(self.operand(Operand::Sole)?);
        (subject.is_name() && !subject.qualified()).then_some(subject)
    }

    /// GEN-16: the written argument types, excluding the callee and result.
    pub(super) fn requirement_operands(&self) -> impl Iterator<Item = SourceUse> {
        self.view()
            .inputs()
            .iter()
            .filter(|i| i.role == InputRole::Positional)
            .filter_map(|i| self.view().child_use(i.value).map(super::Written::retain))
    }

    /// GEN-16: an absent arrow leaves the result unconstrained. A written
    /// arrow without a readable type makes the entire requirement unreadable.
    pub(super) fn requirement_result(
        &self,
        read: impl FnOnce(&SourceUse) -> Option<Type>,
    ) -> Option<Option<Type>> {
        let Some(input) = self
            .view()
            .inputs()
            .iter()
            .find(|input| input.role == InputRole::Operand(Operand::Result))
        else {
            return Some(None);
        };
        read(&self.child(input.value)?).map(Some)
    }

    /// GEN-10 and GEN-15: the surrounding quantifiers and connectives.
    pub(super) fn enclosing_conditions(&self) -> impl Iterator<Item = SourceUse> {
        self.body()
            .parents
            .ancestors(self.used.term)
            .map(|used| self.to(used))
    }
}

impl<'a> Typer<'a> {
    /// GEN-3: each type written in the declaration being read is held
    /// to the `requires` of the structs it applies, at any depth.
    ///
    /// The type is read as it is written. GEN-2: "A struct application
    /// supplies all or none". Where it writes generic arguments each is
    /// read where it stands, as a call's is; where it writes none each
    /// parameter has its default. An argument that is written is never
    /// taken for the default.
    pub(super) fn applications(&mut self) {
        let program = self.env.program;
        let owner = self.env.declaration.typing_owner();
        let branches = super::tables::type_test_branches(program, owner);
        for (at, ty) in program.owner_types(owner, branches) {
            self.check_struct_applications(at, ty);
        }
    }

    /// GEN-7j, condition 2: holds the types written in `branch`, which a test
    /// of a type has selected, to the `requires` of the structs they apply
    /// (GEN-3) and to the sizes they give (TYPE-10, TYPE-11). They are those
    /// of this reading, an instance's or the declaration's.
    pub(super) fn branch_types(&mut self, branch: &SourceUse) {
        let program = self.env.program;
        let site = super::tables::branch_site(program, branch.owner, branch.used);
        let within = program.written_in_branch(site);
        let written = program.types_in_branch(site, &within);
        // CTRL-16, GEN-17: sizes and keys depend on the same loop pass.
        let instance = !self.env.instance().is_empty();
        let given: Vec<_> = self
            .env
            .instance()
            .iter()
            .chain(self.flow.bound())
            .chain(self.flow.field_passes())
            .cloned()
            .collect();
        let given: Vec<_> = given.iter().map(|(at, given)| (*at, given)).collect();
        // The sizes of a branch that the declaration reads are held with the
        // rest of its body's ([`Program::judged_branches`]).
        if !instance && !self.modes.naming_tests() {
            program.judged_branches.borrow_mut().insert(site);
        }
        let sized = !program.judged_branches.borrow().contains(&site);
        if sized && instance && !self.branch_types_stand(site.owner, &written, &within, &given) {
            return;
        }
        for (key, written) in written.types {
            if let Some(ty) = self.env.written_at(key) {
                let ty = self.project_pack_pass_type(ty, written.at);
                self.check_struct_applications(written.at, &ty);
                if sized {
                    self.follow_branch_type(written.at, &ty);
                }
            }
            if !sized {
                continue;
            }
            let name = &self.env.declaration.name;
            if let Some(report) = super::sizes::branch_size(program, written, &given, name) {
                self.results.diagnostics.emit(report);
            }
        }
        for (key, _) in written.given {
            let Some(call) = self.env.call_at(key) else {
                continue;
            };
            for (at, argument) in &call.arguments {
                if let Argument::Type(ty) = argument {
                    let ty = self.project_pack_pass_type(ty, *at);
                    self.check_struct_applications(*at, &ty);
                    if sized {
                        self.follow_branch_type(*at, &ty);
                    }
                }
            }
        }
    }

    /// GEN-3: holds each struct `ty`, written at `at`, applies to its
    /// `requires`, at any depth.
    ///
    /// Each argument is held as the value it is (`crate::constant`),
    /// however the type writes it, or as the default it takes. One whose
    /// `type(...)` is still deferred is checked once
    /// `resolve_deferred_in_type` resolves it (TYPE-18).
    pub(super) fn check_struct_applications(&mut self, at: Location, ty: &Type) {
        let mut found = Vec::new();
        struct_applications(ty, &mut found);
        for (position, (struct_, arguments)) in found.iter().enumerate() {
            let deferred = arguments.iter().any(|argument| match argument {
                Argument::Type(ty) => crate::constant::type_has_deferred_query(ty),
                Argument::Constant(constant) => {
                    crate::constant::has_deferred_type_query(&constant.value)
                }
                Argument::NoResult => false,
            });
            // Two identical applications in one annotation have distinct
            // written entries. Count earlier occurrences only on failure.
            self.struct_forwards_fit(at, *struct_, arguments, || {
                found[..position]
                    .iter()
                    .filter(|prior| **prior == found[position])
                    .count()
            });
            if !deferred && required(self.env.program, *struct_).is_some() {
                self.requires_met(at, *struct_, arguments);
            }
        }
    }

    /// The generic value parameters of the declaration being read that
    /// its `requires` binds, each where it is declared with the constant
    /// it is bound to ([`Typer::bound`]).
    ///
    /// GEN-3: "A positive conjunctive equality may bind one unresolved
    /// generic from known data; under negation/disjunction it only tests
    /// already-resolved data." An equality of a generic value parameter
    /// with a constant, `M == .slow` or `.slow == M`, alone or joined to
    /// the rest by `&&`, binds the parameter to the constant's value as
    /// one of the parameter's type; one under `!` or `||`, and a
    /// membership, binds nothing.
    fn bindings(&self) -> Vec<(Location, Argument)> {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return Vec::new();
        };
        let mut relations = Vec::new();
        conjoined_relations(&condition, &mut relations);
        let own: Vec<Location> = self.env.generic_locations();
        let mut bound: Vec<(Location, Argument)> = Vec::new();
        // GEN-3, GEN-6: a positive bool term states the same bound as
        // `flag == true`, and its negation as `flag == false`.
        fn bool_terms(node: &SourceUse, found: &mut Vec<(TokenSite, bool)>) {
            let node = &node.condition_term();
            match node.predicate() {
                Some(Predicate::And) => {
                    for side in node.parts() {
                        bool_terms(&side, found);
                    }
                }
                None if matches!(node.term(), Term::Ref(_)) => {
                    if let Some(name) = node.name() {
                        found.push((name, true));
                    }
                }
                Some(Predicate::Not) => {
                    let Some(inside) = node
                        .operand(Operand::Sole)
                        .map(|part| part.condition_term())
                    else {
                        return;
                    };
                    if matches!(inside.term(), Term::Ref(_))
                        && let Some(name) = inside.name()
                    {
                        found.push((name, false));
                    }
                }
                _ => {}
            }
        }
        let mut terms = Vec::new();
        bool_terms(&condition, &mut terms);
        for (name, value) in terms {
            if let Some(generic) = self.env.signature.generics.iter().find(|generic| {
                generic.name == name.text.as_ref()
                    && matches!(
                        generic.kind,
                        GenericKind::Value(Type::Scalar(crate::types::Scalar::Bool))
                    )
            }) {
                bound.push((
                    generic.at,
                    Argument::Constant(Constant {
                        text: value.to_string(),
                        value: ConstantValue::Bool(value),
                    }),
                ));
            }
        }
        for relation in relations {
            if relation.predicate() != Some(Predicate::Equal) {
                continue;
            }
            let Some((at, constant)) = self.equal_constant(&relation, &own) else {
                continue;
            };
            if finite::other_signed_zero(&constant).is_some()
                || bound.iter().any(|(known, _)| *known == at)
            {
                continue;
            }
            bound.push((at, Argument::Constant(constant)));
        }
        bound
    }

    /// The generic value parameter of the declaration being read, of those
    /// at `own`, that `relation`, an equality, compares with a constant, and
    /// that constant as a value of its type (GEN-3c).
    fn equal_constant(
        &self,
        relation: &SourceUse,
        own: &[Location],
    ) -> Option<(Location, Constant)> {
        let (ref left, ref right) = relation.predicate_pair()?;
        let (generic, constant) = match (
            self.own_value_parameter(left),
            self.own_value_parameter(right),
        ) {
            (Some(generic), None) => (generic, right),
            (None, Some(generic)) => (generic, left),
            _ => return None,
        };
        let GenericKind::Value(ty) = &generic.kind else {
            return None;
        };
        let value = self.source_constant(constant, Some(ty)).ok()?;
        (crate::constant::worked_out(&value) && !value.names_one_of(own)).then(|| {
            let text = constant.text().trim().to_string();
            (generic.at, Constant { text, value })
        })
    }

    /// SOURCE-2 and GEN-7: the known type bound on a yield time's
    /// parameter, where its declaration states a finite set of types.
    pub(super) fn yield_time_types(&self, parameter: Location) -> Option<Vec<Type>> {
        let condition = self.env.declaration.written_condition(self.env.program)?;
        let own: Vec<Location> = self.env.generic_locations();
        self.type_bound(&condition, parameter, &own)
    }

    /// The type that `member` of a membership writes, and what it is with
    /// `map` in place, where that is known. `None` for a member of another kind.
    pub(super) fn listed_type(
        &self,
        member: &SourceUse,
        map: &[(Location, &Argument)],
        own: &[Location],
    ) -> Option<(&Type, Option<Type>)> {
        if !member.source_type() {
            return None;
        }
        let written = &(self.env.program).written_of(member.owner, member.used)?.ty;
        let ty = placed(substitute_within(written, map), own);
        Some((written, Some(ty).filter(whole)))
    }

    /// The types an operator's requirement admits for its result, with
    /// the call's generic arguments `map` in place: for `operator
    /// convert<T, V, O>(value: V) -> O requires O in {T, result<T,
    /// error>}` called as `convert<f64>(count)`, an `f64` and a
    /// `result<f64, error>`. `None` when the operator states none, or
    /// one of them still names a generic parameter.
    ///
    /// The requirement is read where it is `O in {types}` for the bare
    /// parameter `O` the result is, alone or joined to others by `&&`:
    /// where several are so joined, the result is in every set.
    pub(super) fn result_intersection(
        &self,
        operator: OperatorRef,
        public: &Signature,
        map: &[(Location, &Argument)],
        own: &[Location],
        mut origins: Option<&mut super::reports::ResultOrigins>,
    ) -> Option<Vec<Type>> {
        let sets = self.result_memberships(operator, public)?;
        // An incomplete set contributes neither types nor origins.
        let mut types_of = |set: &SourceUse| -> Option<Vec<Type>> {
            let mut types = Vec::new();
            let mut slots = Vec::new();
            for member in set.parts() {
                let (written, ty) = self.listed_type(&member, map, own)?;
                if origins.is_some() {
                    slots.push(super::requests::output_parameter(public, written));
                }
                let ty = ty?;
                // GEN-1a: an alternative that is no type asks nothing.
                if super::held::result_of_a_connection(self.env.program, &ty) {
                    slots.pop();
                    continue;
                }
                types.push(ty);
            }
            if let Some(origins) = origins.as_deref_mut() {
                origins.record(&types, slots);
            }
            Some(types)
        };
        // Requirements joined by `&&` all hold: the result is in every
        // set.
        let mut among: Option<Vec<Type>> = None;
        for set in &sets {
            let Some(types) = types_of(set) else {
                continue;
            };
            among = Some(match among {
                None => types,
                Some(mut among) => {
                    among.retain(|ty| types.contains(ty));
                    among
                }
            });
        }
        among
    }

    /// Reports a `requires` that does not hold where a function is
    /// called, or a struct applied, with `generics` for its generic
    /// parameters. `at` is the call or the type, and `given` what it
    /// says of the generic value parameters.
    ///
    /// GEN-3: "A call of a function whose `requires` does not hold with
    /// the generic arguments the call resolves is rejected, and so is
    /// an application of a struct whose `requires` does not hold with
    /// its arguments." Nothing is reported where it cannot be told
    /// ([`requires_holds`]). A named operator requirement is told for a
    /// generic parameter of the declaration being read too: it holds
    /// where that declaration states it (GEN-7). `false` keeps an
    /// unproved reflected argument symbolic after reporting its failure.
    pub(super) fn requires_met(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
    ) -> bool {
        self.requires_met_with_laws(at, callee, generics, &[])
    }

    /// The same check with the GEN-18 answers of the functions this call
    /// gives ([`Typer::function_laws`]). A law of the body's own parameter
    /// is known only where its declaration states it (GEN-18b), beside
    /// what that states of its generic parameters (GEN-7c).
    pub(super) fn requires_met_with_laws(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
        laws: &[LawAnswer],
    ) -> bool {
        // GEN-16: a `requires` that names no operator requirement begins
        // no whole test of its own, so a repeat an earlier test met must
        // not name its cycle here: the records of a whole test belong to
        // that test's report. A test underway keeps its own.
        self.solver.clear_idle_rejections();
        let past_requiring = self.solver.past_requiring();
        let open_types = self.solver.open_types();
        let provisional = self.solver.provisional();
        let misdeclared = self.solver.misdeclared();
        let cycles_before = self.solver.cycles();
        let Some(ToldOfCallee {
            condition,
            held,
            unvalued,
        }) = self.requires_told_of_callee(at, callee, (generics, &[]), None, laws)
        else {
            return true;
        };
        let program = self.env.program;
        let own = self.env.generic_locations();
        // GEN-7c: callable bodies must justify struct applications as
        // well as function calls. A struct field or an unresolved pack
        // projection can still depend on the instance that supplies it.
        let prove = || {
            let function =
                program.modules[callee.0].declarations[callee.1].kind != DeclarationKind::Struct;
            if function
                || self.solver.open_types() > open_types && names_operator(program, &condition)
            {
                return passes_on(generics, &own) || reflects(generics, &own);
            }
            self.env.declaration.kind != DeclarationKind::Struct
                && (instances::reflects_where(generics, &own, |pack, key, by_position| {
                    guaranteed_member(program, pack, key, by_position)
                }) || self.env.signature.generics.iter().any(|parameter| {
                    !matches!(parameter.kind, GenericKind::Pack { .. })
                        && passes_on(generics, &[parameter.at])
                }))
        };
        // A construction that writes its generic arguments,
        // `Sized<str>(value: "x")`, writes a type, of which the same
        // has been reported ([`applications`]). A second application
        // written at the same place is rejected all the same (GEN-3).
        if unmet_reported(self.results.diagnostics, at) {
            if held == Some(false) {
                self.record_rejected(at, callee, generics, &[]);
            } else if held.is_none() {
                // GEN-7, CTRL-12: another reading of the site reported;
                // this one is decided all the same, its report left out
                // as a repeat (ERR-9), so that a part check of it finds it
                // rejected where it is.
                if prove() {
                    let before = self.results.diagnostics.len();
                    self.check_stated_requirements(at, callee, (generics, &[]), &condition, laws);
                    self.results.drop_diagnostics(before);
                } else if self.solver.past_requiring() == past_requiring {
                    // One no report of its own would leave to the instances
                    // of the declaration is rejected here too (#1740).
                    let why = (laws, unvalued, misdeclared);
                    if self
                        .undecided(at, callee, generics, &condition, why)
                        .is_some()
                    {
                        self.record_rejected(at, callee, generics, &[]);
                    }
                }
            }
            return true;
        }
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began: the
        // call is reported no `requires.unmet` beside it.
        if self.solver.cycles() > cycles_before {
            return true;
        }
        match held {
            Some(false) => {
                let mut report = unmet(program, callee, at, &condition);
                // GEN-16: the test that began at this call's requirement
                // left a candidate out as a repeat: the report names the
                // candidate and the requirement that came back to it.
                if let Some(note) = self.cycle_note() {
                    report = report.with_rule("GEN-3, GEN-16").with_note(note);
                }
                self.reject(report, callee, generics, &[]);
            }
            // GEN-7: a generic body "is judged once, where it is declared,
            // by what its `requires` states, and never again for the
            // generic arguments a call of it gives" (hhenson/hgl_spec#144:
            // so is a call in it of another generic function).
            // GEN-7c, GEN-16: so is a struct's named operator requirement
            // that no one candidate answers for every type. One not told
            // for a candidate's own `requires`, or past the bound, is told
            // for each instance ([`instances_hold`]).
            None if prove() => {
                return self.check_stated_requirements(
                    at,
                    callee,
                    (generics, &[]),
                    &condition,
                    laws,
                );
            }
            // GEN-13: a requirement tested past [`REQUIRING`] is why it
            // is not told, and the call is not taken to hold. A struct
            // applied with the declaration's own parameters, `Only<T>?`
            // in `Outer<T>`, is told for each instance ([`instances_hold`]).
            None if self.solver.past_requiring() > past_requiring
                && !passes_on(generics, &own)
                && !reflects(generics, &own) =>
            {
                self.report_past_requiring(past_requiring, at);
            }
            None => {
                let why = (laws, unvalued, misdeclared);
                if let Some(report) = self.undecided(at, callee, generics, &condition, why) {
                    self.reject(report, callee, generics, &[]);
                }
            }
            Some(true) => self.leave_provisional(provisional, &condition, at),
        }
        true
    }

    /// The rejection of the call or application of `callee` given
    /// `generics` whose `requires`, `condition`, is not told, for a reason
    /// no instance of the declaration being read can settle: a law it does
    /// not state, a constant this compiler does not work out, or a
    /// condition it cannot judge with every argument known. `None` where
    /// the condition is left to the instances, or rejected where it is
    /// written. `misdeclared` is the count of misdeclared candidates met
    /// before the condition was tested.
    fn undecided(
        &self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
        condition: &SourceUse,
        (laws, unvalued, misdeclared): (&[LawAnswer], Option<Unvalued>, u32),
    ) -> Option<Diagnostic> {
        let program = self.env.program;
        // GEN-18b: a law the body does not state is not known in it,
        // also where the call names no generic parameter of its own.
        if law_unknown(laws) {
            return Some(untold_with_reason(
                program,
                callee,
                at,
                condition,
                LAW_UNKNOWN,
            ));
        }
        if let Some(why) = unvalued
            && !passes_on(generics, &self.env.generic_locations())
        {
            return Some(why.report(program, callee, at, condition));
        }
        (judgeable(program, callee, generics)
            && self.solver.misdeclared() == misdeclared
            && !rejected_where_written(self.results.diagnostics, condition))
        .then(|| unjudged(program, callee, at, condition))
    }

    /// GEN-7b, GEN-7e: a call at `at` whose `requires`, `condition`, holds
    /// by a candidate that a narrower one may outrank is left to each
    /// instance, which answers the requirement with its own. `before` is
    /// the count of such answers before the condition was tested.
    fn leave_provisional(&self, before: u32, condition: &SourceUse, at: Location) {
        if self.solver.provisional() > before {
            self.defer_use(condition, crate::program_tables::Entry::Select, at);
        }
    }

    /// GEN-3, GEN-18 condition 2, FN-17e condition 2: the `requires` of
    /// `callee` where it is itself given as an argument, with the functions
    /// that `arguments` are known to bind to its own parameters. There are
    /// none where it is read, before the call binds them.
    ///
    /// The law of a parameter bound to none, as one that a pack leaves out
    /// (FN-8d), has either answer: the call is refused only where the
    /// condition holds with neither. One law of one parameter has one answer
    /// through the whole condition. A body that gives that parameter a
    /// function is judged in its instance ([`given_law_unmet`]).
    pub(super) fn given_on_requires_met(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        arguments: &[hir::Argument],
    ) {
        let judge = |typer: &mut Self, laws: &[LawAnswer]| {
            if type_packs.is_empty() {
                typer.requires_met_with_laws(at, callee, generics, laws);
            } else {
                typer.pack_requires_met_with_laws(at, callee, generics, type_packs, laws);
            }
        };
        let (laws, both_ways) = self.laws_where_unbound(callee, arguments);
        if both_ways.is_empty() {
            return judge(self, &laws);
        }
        let mut search = LawSearch {
            at,
            callee,
            generics,
            type_packs,
            both_ways,
            judge: &judge,
            open: None,
        };
        let laws = match self.answer_laws(&mut search, &mut Vec::new(), &laws) {
            LawsFound::Met(laws) => laws,
            // One that is refused is reported with the first answers that
            // what the body states does not settle, if there are any.
            LawsFound::Unmet(_) => search.open.unwrap_or_else(|| {
                let each = vec![Some(true); search.both_ways.len()];
                answered(&laws, &search.both_ways, &each)
            }),
        };
        judge(self, &laws);
    }

    /// Answers the laws of `search` after those `chosen`, until the call is
    /// met with one answer for each. `favourable` has the answer at each site
    /// that lets the condition hold: a condition refused with those at the
    /// sites not yet chosen is refused whatever they are chosen to be. So a
    /// law is tried the other way only where a refusal turns on it, and laws
    /// that a condition joins by `&&` are not tried in every combination.
    fn answer_laws(
        &mut self,
        search: &mut LawSearch<'_, 'a>,
        chosen: &mut Vec<Option<bool>>,
        favourable: &[LawAnswer],
    ) -> LawsFound {
        let laws = answered(favourable, &search.both_ways, chosen);
        if !self.met_with_answers(search, &laws) {
            // The choices that make it so whatever the others are.
            let mut needed = chosen.clone();
            for asked in 0..needed.len() {
                let choice = needed[asked].take();
                let without = answered(favourable, &search.both_ways, &needed);
                if self.met_with_answers(search, &without) {
                    needed[asked] = choice;
                }
            }
            let turns_on = (0..needed.len()).filter(|asked| needed[*asked].is_some());
            return LawsFound::Unmet(turns_on.collect());
        }
        let next = chosen.len();
        if next == search.both_ways.len() {
            return LawsFound::Met(laws);
        }
        let mut turns_on = BTreeSet::new();
        for answer in [true, false] {
            chosen.push(Some(answer));
            let found = self.answer_laws(search, chosen, favourable);
            chosen.pop();
            match found {
                LawsFound::Unmet(other) if other.contains(&next) => turns_on.extend(other),
                found => return found,
            }
        }
        turns_on.remove(&next);
        LawsFound::Unmet(turns_on)
    }

    /// Whether the call that `search` is for is met with `laws`. Nothing is
    /// reported or recorded.
    fn met_with_answers(&mut self, search: &mut LawSearch<'_, 'a>, laws: &[LawAnswer]) -> bool {
        let mark = self.mark();
        let told = self.requires_told_of_callee(
            search.at,
            search.callee,
            (search.generics, search.type_packs),
            None,
            laws,
        );
        self.take_back(mark, false);
        if let Some(ToldOfCallee {
            held: Some(held), ..
        }) = told
        {
            return held;
        }
        // GEN-7c: one not told is judged by what the body states.
        let mark = self.mark();
        let reported = self.results.diagnostics.len();
        (search.judge)(self, laws);
        let met = self.results.diagnostics.len() == reported;
        self.take_back(mark, false);
        if !met {
            search.open.get_or_insert_with(|| laws.to_vec());
        }
        met
    }

    /// GEN-3 and GEN-10: a function that receives resolved type packs
    /// must have a requirement known to hold for those types. Report
    /// both a false condition and a form this pass cannot judge. An
    /// unproved reflected member returns `false` as `requires_met` does.
    pub(super) fn pack_requires_met(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) -> bool {
        self.pack_requires_met_with_laws(at, callee, generics, type_packs, &[])
    }

    /// The same check with the GEN-18 answers of the functions this call
    /// gives, as [`Typer::requires_met_with_laws`] has them.
    pub(super) fn pack_requires_met_with_laws(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
        laws: &[LawAnswer],
    ) -> bool {
        if type_packs
            .iter()
            .any(|pack| pack.forwarded_from.is_some() && !pack.holds_its_source())
        {
            // GEN-10 tuple captures keep a marker and must prove the
            // callee's requirements under the body's own constraints.
            // GEN-17: a function parameter's reflected shape is supplied
            // by the caller of the enclosing declaration. A law of the
            // function is not: the body states it or has it not (GEN-18b).
            self.forwarded_laws_met(at, callee, (generics, type_packs), laws);
            return true;
        }
        let member_fault = std::cell::RefCell::new(None);
        let past_requiring = self.solver.past_requiring();
        let provisional = self.solver.provisional();
        let cycles_before = self.solver.cycles();
        let Some(ToldOfCallee {
            condition,
            held,
            unvalued,
        }) = self.requires_told_of_callee(
            at,
            callee,
            (generics, type_packs),
            Some(&member_fault),
            laws,
        )
        else {
            return true;
        };
        if let Some(fault) = member_fault.into_inner() {
            self.pack_member_fault(at, &fault);
            return true;
        }
        // A repeat is not reported, but is rejected all the same (GEN-3).
        if unmet_reported(self.results.diagnostics, at) {
            if held == Some(false) {
                self.record_rejected(at, callee, generics, type_packs);
            }
            return true;
        }
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began.
        if self.solver.cycles() > cycles_before {
            return true;
        }
        let program = self.env.program;
        let own: Vec<_> = self.env.generic_locations();
        let report = match held {
            Some(true) => {
                self.leave_provisional(provisional, &condition, at);
                return true;
            }
            Some(false) => unmet(program, callee, at, &condition),
            None if passes_on(generics, &own)
                || reflects(generics, &own)
                || packs_pass_on(type_packs, &own) =>
            {
                return self.check_stated_requirements(
                    at,
                    callee,
                    (generics, type_packs),
                    &condition,
                    laws,
                );
            }
            // GEN-13: a requirement tested past [`REQUIRING`] is why.
            None if self.solver.past_requiring() > past_requiring => {
                self.report_past_requiring(past_requiring, at);
                return true;
            }
            None if law_unknown(laws) => {
                untold_with_reason(program, callee, at, &condition, LAW_UNKNOWN)
            }
            None if let Some(why) = unvalued => why.report(program, callee, at, &condition),
            None => untold_with_reason(
                program,
                callee,
                at,
                &condition,
                "this compiler cannot judge the condition for these type packs",
            ),
        };
        self.reject(report, callee, generics, type_packs);
        true
    }

    /// Reports `report`, which rejects the call or application of
    /// `callee` given `generics` and `type_packs` (GEN-3), and records the
    /// rejection: the instance walks leave the call out by this decision,
    /// made with every fact the call gave, its static functions' laws
    /// among them (GEN-18), and do not judge it again (ERR-9).
    fn reject(
        &mut self,
        report: Diagnostic,
        callee: (usize, usize),
        generics: &[Argument],
        type_packs: &[hir::TypePackArgument],
    ) {
        self.record_rejected(report.primary, callee, generics, type_packs);
        if report.code == Code::Catalogued(codes::REQUIRES_UNMET) {
            self.report_branch_admission(report);
        } else {
            self.results.diagnostics.emit(report);
        }
    }

    /// GEN-10, ERR-9: an existential known to be false rejects the call
    /// before its missing binding is reported as an unresolved result.
    pub(super) fn pack_requires_rejects(
        &mut self,
        at: Location,
        callee: (usize, usize),
        generics: &[Option<Argument>],
        type_packs: &[hir::TypePackArgument],
    ) -> bool {
        if type_packs
            .iter()
            .any(|pack| pack.forwarded_from.is_some() || pack.infer_from_arguments)
        {
            return false;
        }
        let Some((parameters, condition)) = required(self.env.program, callee) else {
            return false;
        };
        let mut conjuncts = Vec::new();
        super::quantifiers::positive(&condition, &mut conjuncts);
        // GEN-10f: the view of a struct's fields needs no pack.
        if !conjuncts.iter().any(|node| {
            node.quantifier() == Some(CollectionMode::Any)
                && (!type_packs.is_empty() || over_fields(node))
        }) {
            return false;
        }
        let raw_generics = generics;
        let generics: Vec<_> = raw_generics
            .iter()
            .map(|argument| argument.clone().unwrap_or(Argument::Type(Type::Unknown)))
            .collect();
        let cycles_before = self.solver.cycles();
        let direct_false = matches!(
            self.requires_told_with_packs(callee, &generics, type_packs, None),
            Some((_, Some(false), _))
        );
        if self.solver.cycles() > cycles_before {
            return false;
        }
        if !direct_false {
            let declared = &self.env.program.modules[callee.0].declarations[callee.1];
            let mut trial = raw_generics.to_vec();
            if !self.offered_requirement_bindings(
                declared,
                parameters,
                (type_packs, &[]),
                type_packs,
                &mut trial,
            ) {
                return false;
            }
        }
        if unmet_reported(self.results.diagnostics, at) {
            // A repeat is not reported, but is rejected all the same.
            self.record_rejected(at, callee, &generics, type_packs);
        } else {
            let report = unmet(self.env.program, callee, at, &condition);
            self.reject(report, callee, &generics, type_packs);
        }
        true
    }

    /// Evaluates whether `declaration`'s `requires` holds (`Some(true)`), is
    /// refuted (`Some(false)`), or remains open (`None`) under a trial
    /// generic binding `found` and `packs` without mutating solver state
    /// (GEN-3c, GEN-10b).
    fn condition_holds_for_binding(
        &self,
        target: (usize, usize),
        condition: &SourceUse,
        generics: &[GenericParameter],
        packs: &[hir::TypePackArgument],
        found: &[Option<Argument>],
    ) -> Option<bool> {
        let program = self.env.program;
        let arguments = solving::trial_arguments(generics, found);
        let arguments = solving::resolved_arguments(&arguments);
        // GEN-16: decide named calls using this witness, including calls
        // under negation and inside quantifiers. Keep the active chain so
        // a recursive trial still sees the enclosing GEN-15b cycle.
        let mut calls = false;
        condition.visit(|part| {
            calls |= part.condition_term().predicate() == Some(Predicate::Call);
            !calls
        });
        if calls {
            let selecting = RefCell::default();
            let mut diagnostics = hgl_diagnostics::Diagnostics::new();
            let mut trial = Typer::from_env((*self.env).clone(), &selecting, &mut diagnostics);
            trial.flow = self.flow.clone();
            trial.modes = self.modes.clone();
            trial.solver = self.solver.clone();
            let mark = trial.mark();
            let cycles = trial.solver.cycles();
            let held =
                trial.condition_part_holds(target, (&arguments, packs), (&[], &[]), condition);
            let cycled = trial.solver.cycles() != cycles;
            return if trial.take_back(mark, false) && !cycled {
                held
            } else {
                None
            };
        }
        let constant = |node: &SourceUse, ty: Option<&Type>| -> Option<ConstantValue> {
            self.source_constant(node, ty).ok()
        };
        let equal = |left: &SourceUse, right: &SourceUse, given: &[(Location, &Argument)]| {
            equal_operands((left, right), generics, given, (program, &self.constants))
        };
        let caller_pack = |pack: Location| self.stated_pack(pack);
        let unvalued = Cell::new(None);
        requires_holds(
            program,
            target,
            &arguments,
            condition,
            &Told {
                stated: &[],
                value_types: &[],
                used_value_type: None,
                options: &[],
                constant: &constant,
                equal: &equal,
                callable: &|_| None,
                quantified: &|_, _, _| None,
                unvalued: &unvalued,
                open_alternatives: false,
                type_packs: packs,
                caller_pack: &caller_pack,
                member_fault: None,
                nested_member: None,
            },
        )
    }

    /// Each member of `combination`, by the generic parameter it is of:
    /// `` `T` = `str` ``.
    fn members_named(&self, combination: &[(Location, Argument)]) -> Vec<String> {
        combination
            .iter()
            .map(|(at, member)| {
                let parameter = self
                    .env
                    .signature
                    .generics
                    .iter()
                    .find(|generic| generic.at == *at)
                    .map_or("_", |generic| generic.name.as_str());
                let member = match member {
                    Argument::Type(ty) => ty.to_string(),
                    Argument::Constant(constant) => constant.text.clone(),
                    Argument::NoResult => "none".to_string(),
                };
                format!("`{parameter}` = `{member}`")
            })
            .collect()
    }

    /// The rejection of a call at `at`, in the generic body being read, of
    /// `callee` with `generics`, which pass on the body's own generic
    /// parameters, where what the body's `requires` states of those does
    /// not make the callee's `requires`, `condition`, known to hold.
    /// `None` where it does.
    ///
    /// GEN-7: "It is judged once, where it is declared, by what its
    /// `requires` states" (hhenson/hgl_spec#144: a call of another generic
    /// function whose `requires` the body's own stated requirements do not
    /// make known to hold rejects where the body is declared). What the
    /// body states: an equality that binds a parameter (GEN-3), or a bound
    /// on the type of a value parameter (GEN-7c, GEN-13), and a
    /// membership, every member of which, and every combination of them
    /// for two parameters, must make the callee's `requires` hold. So under
    /// `requires Y in {i64, f64}` a call of `inner<X>` under `requires X in
    /// {i64, f64}` holds, and under a superset it does not; under
    /// `requires Y == 1.0` one of `one_only` under `requires X == 1.0`
    /// holds. A named operator requirement the callee states is answered
    /// by the body's own (GEN-16).
    fn check_stated_requirements(
        &mut self,
        at: Location,
        callee: (usize, usize),
        arguments: (&[Argument], &[hir::TypePackArgument]),
        condition: &SourceUse,
        laws: &[LawAnswer],
    ) -> bool {
        // GEN-7c: retain ordinary D3 admission and try the new evidence
        // only for a call that the ordinary proof could not admit.
        let before = self.results.diagnostics.len();
        let cycles = self.solver.cycles();
        let past_requiring = self.solver.past_requiring();
        let ordinary = self.check_requirement_trials(at, callee, arguments, condition, laws);
        // GEN-7e, GEN-16: the types a trial lists may each select another
        // candidate for a requirement of the callee. Each instance reads
        // the call again and answers it with its own.
        if self.results.diagnostics.len() == before && names_operator(self.env.program, condition) {
            self.defer_use(condition, crate::program_tables::Entry::Select, at);
        }
        let reports = &self.results.diagnostics.as_slice()[before..];
        if reports.len() != 1
            || reports[0].code != Code::Catalogued(codes::REQUIRES_UNMET)
            || self.solver.cycles() != cycles
            || self.solver.past_requiring() != past_requiring
        {
            return ordinary;
        }
        let Some(trials) = self.stated_type_trials(arguments.0) else {
            return ordinary;
        };
        let original = reports[0].clone();
        self.results.drop_diagnostics(before);
        let mark = self.mark();
        let stated = self.prove_stated_types(callee, arguments, &trials, laws);
        if stated && self.results.diagnostics.len() == before {
            return true;
        }
        self.take_back(mark, false);
        self.report_branch_admission(original);
        ordinary
    }

    /// `judge`, with which generic parameters of `callee` the call it is of
    /// leaves to their own defaults, `slots`, for the reports of them.
    pub(super) fn with_defaulted<R>(
        &mut self,
        callee: (usize, usize),
        slots: &[usize],
        judge: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let outer = self.defaulted.replace((callee, slots.to_vec()));
        let judged = judge(self);
        self.defaulted = outer;
        judged
    }

    /// What [`Self::with_defaulted`] says of `callee`.
    fn defaulted_of(&self, callee: (usize, usize)) -> Vec<usize> {
        let judged = self.defaulted.iter().filter(|(of, _)| *of == callee);
        judged.flat_map(|(_, slots)| slots).copied().collect()
    }

    fn check_requirement_trials(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        condition: &SourceUse,
        laws: &[LawAnswer],
    ) -> bool {
        let program = self.env.program;
        let own: Vec<Location> = self.env.generic_locations();
        let evidence_types = generics
            .iter()
            .filter_map(|argument| match argument {
                Argument::Type(ty) => Some(ty),
                _ => None,
            })
            .chain(type_packs.iter().flat_map(|pack| &pack.types))
            .collect::<Vec<_>>();
        let values: Vec<_> = own
            .iter()
            .copied()
            .filter(|at| passes_value_on(generics, *at))
            .collect();
        let dependencies = self.stated_member_dependencies(&evidence_types, &values);
        let reflected = evidence_types.iter().any(|ty| {
            ty.any_part(
                &|part| matches!(part, Type::PackMember { pack, .. } if own.contains(pack)),
                &|_| false,
            )
        });
        let relevant: Vec<_> = own
            .iter()
            .copied()
            .filter(|parameter| {
                passes_on(generics, &[*parameter]) || packs_pass_on(type_packs, &[*parameter])
            })
            .collect();
        let domains = self.finite_domains();
        let memberships: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(parameter, choices)| {
                relevant.contains(parameter)
                    || (!choices.is_empty() && dependencies.contains(parameter))
            })
            .collect();
        let mut combinations = self.admitted_trials(&domains, &memberships);
        let mut stated = self.stated_parts(callee, (generics, type_packs), condition);
        // GEN-7c, condition 6: what the callee asks of an operator is judged
        // in each instance.
        stated.extend(
            self.conjuncts_of_operators(callee, (generics, type_packs))
                .iter()
                .map(SourceUse::site),
        );
        stated.extend(
            self.conjuncts_of_field_names(callee, (generics, type_packs))
                .iter()
                .chain(&conjuncts_of_spreads(program, callee, generics))
                .chain(&self.conjuncts_of_selected_types(callee, (generics, type_packs)))
                .map(SourceUse::site),
        );
        if !memberships.is_empty() && combinations.is_empty() {
            self.report_branch_admission(untold_with_reason(
                program,
                callee,
                at,
                condition,
                "no combination satisfies the stated finite requirements",
            ));
            return !reflected;
        }
        if memberships.is_empty() {
            combinations.push(Vec::new());
        }
        let bound = self.flow.bound().to_vec();
        let name = &program.modules[callee.0].declarations[callee.1].name;
        let body = &self.env.declaration.name;
        let mut remaining = crate::INSTANCES;
        if combinations.len() > remaining {
            self.report_branch_admission(untold_with_reason(
                program,
                callee,
                at,
                condition,
                TRIAL_LIMIT,
            ));
            return !reflected;
        }
        for combination in &combinations {
            let given: Vec<(Location, &Argument)> = bound
                .iter()
                .chain(combination)
                .map(|(at, argument)| (*at, argument))
                .collect();
            let projected = domains.with_trial_keys(&given);
            let domains = projected.as_ref().unwrap_or(&domains);
            let Some(member_choices) =
                self.stated_member_choices(&evidence_types, &given, &relevant, &values, domains)
            else {
                continue;
            };
            // ERR-9: "Failure during argument evaluation precedes later
            // admission checks": a generic argument worked out from the
            // body's parameters that fails for what the body admits.
            let made = Made {
                rejected: false,
                callee,
                generics: generics.to_vec(),
                type_packs: type_packs.to_vec(),
                defaulted: self.defaulted_of(callee),
                constants: ConstArguments::default(),
                answers: Vec::new(),
                laws: Vec::new(),
                test_candidates: self.env.test_candidates,
                required: None,
                at,
                via: None,
            };
            if let Some(report) = argument_fails(program, &made, &given, &own, &self.constants) {
                self.results.diagnostics.emit(if combination.is_empty() {
                    report
                } else {
                    report.with_note(format!(
                        "for {}, which the `requires` of `{body}` admits",
                        self.members_named(combination).join(" and ")
                    ))
                });
                return true;
            }
            let mut member_trials = domains.member_trials(&member_choices);
            if member_choices.is_empty() {
                member_trials.push(Vec::new());
            }
            let Some(rest) = remaining.checked_sub(member_trials.len()) else {
                self.report_branch_admission(untold_with_reason(
                    program,
                    callee,
                    at,
                    condition,
                    TRIAL_LIMIT,
                ));
                return !reflected;
            };
            remaining = rest;
            let cycles_before = self.solver.cycles();
            let failed = member_trials.iter().find_map(|members| {
                let member_type = |pack, _: &str, key: &Constant| {
                    members.iter().find_map(|((at, stated), ty)| {
                        (*at == pack && stated.value.same(&key.value) == Some(true))
                            .then(|| ty.clone())
                    })
                };
                let bound = members.iter().map(|(_, ty)| weight(ty)).max().unwrap_or(1);
                let project = |ty: &Type| {
                    // GEN-7: a parameter of the body no trial chooses a type
                    // for keeps its identity ([`identity`]).
                    substitute_with_members(ty, &given, &member_type, bound)
                };
                let placed_generics = generics
                    .iter()
                    .map(|argument| match argument {
                        Argument::Type(ty) => Argument::Type(project(ty)),
                        _ => given_in(program, argument, &given, &own),
                    })
                    .collect::<Vec<_>>();
                let placed_packs = type_packs
                    .iter()
                    .cloned()
                    .map(|mut pack| {
                        pack.infer_from_arguments = false;
                        pack.place_types(project);
                        pack
                    })
                    .collect::<Vec<_>>();
                let before = self.solver.past_requiring();
                let held = self
                    .requires_for_trial(
                        callee,
                        (&placed_generics, &placed_packs),
                        None,
                        TrialFacts {
                            stated: &stated,
                            laws,
                            ..TrialFacts::default()
                        },
                    )
                    .map(|(_, held, _)| held);
                (held != Some(Some(true))).then_some((held, before))
            });
            let Some((held, before)) = failed else {
                continue;
            };
            // GEN-16: a cycle found under a member's trial is its
            // rejection, already reported where the test began.
            if self.solver.cycles() > cycles_before {
                return !reflected;
            }
            // GEN-13: where the member's trial is not told for a
            // requirement tested past [`REQUIRING`], that is the reason,
            // as it is at a call that gives the member itself.
            if held != Some(Some(false)) && self.report_past_requiring(before, at) {
                return !reflected;
            }
            let members = self.members_named(combination);
            let message = match (held, members.is_empty()) {
                (Some(Some(false)), false) => format!(
                    "the `requires` of `{name}` does not hold for this call for {}, which the \
                     `requires` of `{body}` admits",
                    members.join(" and ")
                ),
                (_, false) => format!(
                    "the `requires` of `{name}` is not known to hold for this call for {}, which \
                     the `requires` of `{body}` admits",
                    members.join(" and ")
                ),
                (Some(Some(false)), true) => format!(
                    "the `requires` of `{name}` does not hold for this call with what the \
                     `requires` of `{body}` binds"
                ),
                (_, true) => format!(
                    "the `requires` of `{name}` is not known to hold for this call under what the \
                     `requires` of `{body}` states"
                ),
            };
            let declared_in = &program.modules[callee.0];
            let declared = &declared_in.declarations[callee.1];
            // GEN-3, ERR-9: this reading's call is rejected, as one whose
            // `requires` does not hold is, so a part check of it, kept to
            // be replayed, finds it so (CTRL-12).
            self.record_rejected(at, callee, generics, type_packs);
            let mut report = error(
                Category::Constraint,
                codes::REQUIRES_UNMET,
                at,
                message,
                "GEN-7",
            )
            .with_related(
                Location::new(declared_in.files[declared.file].file, condition.span()),
                "the condition that is not known to hold",
            )
            .with_note(format!(
                "a generic body is judged once, where it is declared, by what its \
                         `requires` states (GEN-7): state of `{body}`'s generic parameters what \
                         makes this hold"
            ));
            if law_unknown(laws) {
                report = report.with_note(format!(
                    "{LAW_UNKNOWN}: state by itself, in the `requires` of `{body}`, the law \
                     asked of the function it gives (GEN-18)"
                ));
            }
            self.report_branch_admission(report);
            return !reflected;
        }
        if !combinations.is_empty() && remaining == crate::INSTANCES {
            self.report_branch_admission(untold_with_reason(
                program,
                callee,
                at,
                condition,
                "no combination satisfies the stated reflected member bounds",
            ));
            return !reflected;
        }
        true
    }

    /// GEN-7c: try direct value-type evidence on the arguments of the
    /// call. The ordinary D3 trials are independent of this proof.
    fn prove_stated_types(
        &mut self,
        callee: (usize, usize),
        (generics, packs): (&[Argument], &[hir::TypePackArgument]),
        trials: &[Vec<(usize, Type)>],
        laws: &[LawAnswer],
    ) -> bool {
        let program = self.env.program;
        let own = self.env.generic_locations();
        let used_value_type = Cell::new(false);
        let left: Vec<crate::body::Site> = self
            .conjuncts_of_operators(callee, (generics, packs))
            .iter()
            .chain(&self.conjuncts_of_field_names(callee, (generics, packs)))
            .chain(&conjuncts_of_spreads(program, callee, generics))
            .chain(&self.conjuncts_of_selected_types(callee, (generics, packs)))
            .map(SourceUse::site)
            .collect();
        trials.iter().all(|types| {
            plain_forwarding(program, callee, generics, types, &own)
                && self
                    .requires_for_trial(
                        callee,
                        (generics, packs),
                        None,
                        TrialFacts {
                            laws,
                            stated: &left,
                            value_types: types,
                            used_value_type: Some(&used_value_type),
                            ..TrialFacts::default()
                        },
                    )
                    .is_some_and(|(_, held, _)| held == Some(true))
        }) && used_value_type.get()
    }

    /// GEN-7c: read direct type bounds on forwarded values. They
    /// stay independent of the ordinary type and reflected member trials.
    fn stated_type_trials(&self, generics: &[Argument]) -> Option<Vec<Vec<(usize, Type)>>> {
        let own = self.env.generic_locations();
        let forwarded: Vec<_> = generics
            .iter()
            .enumerate()
            .filter_map(|(slot, argument)| {
                let at = forwarded_parameter(argument)?;
                own.contains(&at).then_some((slot, at))
            })
            .collect();
        let computed: Vec<_> = generics
            .iter()
            .enumerate()
            .filter_map(|(slot, argument)| {
                let Argument::Constant(constant) = argument else {
                    return None;
                };
                if forwarded_parameter(argument).is_some() || !constant.value.names_one_of(&own) {
                    return None;
                }
                Some((
                    slot,
                    self.inferred_value_type(&constant.value, &|at| self.value_parameter(at))?,
                ))
            })
            .collect();
        if forwarded.is_empty() {
            return (!computed.is_empty()).then_some(vec![computed]);
        }
        // GEN-7c item 2: a declared type can supply a single-type domain.
        // A concrete list is evidence only for a directly forwarded
        // value in an unmarked struct slot (see plain_forwarding).
        let mut bounds: Vec<(Location, Vec<Type>)> = Vec::new();
        for (_, at) in &forwarded {
            if bounds.iter().any(|(source, _)| source == at) {
                continue;
            }
            let parameter = self
                .env
                .signature
                .generics
                .iter()
                .find(|parameter| parameter.at == *at)?;
            let GenericKind::Value(mark) = &parameter.kind else {
                return None;
            };
            let types = match &parameter.stated_types {
                Some(types) if *mark == Type::Unknown => types.clone(),
                _ if !plain_value_type(mark) && !constants::known_list(mark) => return None,
                Some(types) => types
                    .iter()
                    .filter(|ty| same_type(ty, mark) == Some(true))
                    .cloned()
                    .collect(),
                None => vec![mark.clone()],
            };
            bounds.push((*at, types));
        }
        let trials = combinations(&bounds);
        if trials.is_empty() || trials.len() > crate::INSTANCES {
            return None;
        }
        Some(
            trials
                .into_iter()
                .map(|trial| {
                    forwarded
                        .iter()
                        .filter_map(|(slot, at)| {
                            let (_, ty) = trial.iter().find(|(source, _)| source == at)?;
                            Some((*slot, ty.clone()))
                        })
                        .chain(computed.iter().cloned())
                        .collect()
                })
                .collect(),
        )
    }

    /// Positive equality and membership constrain a GEN-17 member's
    /// type. An `each` over the same pack's keys or types constrains every
    /// member (GEN-10).
    fn stated_pack_members(&self) -> Vec<StatedPackMember> {
        if !self
            .env
            .signature
            .generics
            .iter()
            .any(|slot| matches!(slot.kind, GenericKind::Pack { .. }))
        {
            return Vec::new();
        }
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return Vec::new();
        };
        self.pack_members_in(&condition)
    }

    /// GEN-7c: gather bounds that hold throughout a condition.
    fn pack_members_in(&self, condition: &SourceUse) -> Vec<StatedPackMember> {
        let mut terms = Vec::new();
        conjoined_terms(
            condition,
            &|kind| {
                kind.relation()
                    || kind.quantifier() == Some(CollectionMode::All)
                    || kind.predicate() == Some(Predicate::Or)
            },
            &mut terms,
        );
        let mut members = Vec::new();
        for term in terms {
            if term.predicate() == Some(Predicate::Or) {
                if let Some((left, right)) = term.predicate_pair() {
                    members.extend(self.either_pack_members(&left, &right));
                }
                continue;
            }
            if term.relation() {
                members.extend(self.stated_member_bound(&term));
                continue;
            }
            // An existential `any` never proves an arbitrary member's type.
            let Some(bound) = term.quantifier_name() else {
                continue;
            };
            let (Some((view, name)), Some(body)) = (
                term.iteration_domain().and_then(pack_view),
                term.iteration_body(),
            ) else {
                continue;
            };
            let of_types = view.bare_name() == Some("types");
            if self.binding(&view).is_some() {
                continue;
            }
            let Some(Binding::Local { at, .. }) = self.binding(&name) else {
                continue;
            };
            let Some(pack) = self
                .env
                .signature
                .generics
                .iter()
                .find(|generic| generic.at == *at)
            else {
                continue;
            };
            let bound = Location::new(self.env.file, bound.span);
            let mut relations = Vec::new();
            conjoined_relations(&body, &mut relations);
            for relation in relations {
                // GEN-10: the name bound over `types(Ts)` is each member's type.
                if of_types {
                    let types = self.stated_element_bound(&relation, bound);
                    members.extend(types.map(|types| StatedPackMember {
                        pack: pack.at,
                        key: StatedPackKey::Every(bound),
                        types,
                    }));
                    continue;
                }
                let Some(mut member) = self.stated_member_bound(&relation) else {
                    continue;
                };
                if member.pack == pack.at
                    && matches!(member.key, StatedPackKey::One(ref key) if matches!(key.value, ConstantValue::Parameter { at, .. } if at == bound))
                {
                    member.key = StatedPackKey::Every(bound);
                    members.push(member);
                }
            }
        }
        members
    }

    /// GEN-3, GEN-7c, GEN-10: if both alternatives bound every member
    /// of the same pack, each member must come from the union.
    fn either_pack_members(&self, left: &SourceUse, right: &SourceUse) -> Vec<StatedPackMember> {
        let left = self.closed_pack_bounds(left);
        let right = self.closed_pack_bounds(right);
        left.into_iter()
            .filter_map(|(pack, key, mut types)| {
                let (_, _, other) = right.iter().find(|(at, _, _)| *at == pack)?;
                for ty in other {
                    if !types.iter().any(|known| same_type(known, ty) == Some(true)) {
                        types.push(ty.clone());
                    }
                }
                Some(StatedPackMember {
                    pack,
                    key: StatedPackKey::Every(key),
                    types: StatedMemberTypes::Alternatives(types),
                })
            })
            .collect()
    }

    /// Resolve branch-local singleton bounds before joining the alternatives.
    /// Closed types can be compared even when the quantified keys have
    /// different binding sites.
    fn closed_pack_bounds(&self, condition: &SourceUse) -> Vec<(Location, Location, Vec<Type>)> {
        let own = self.env.generic_locations();
        let mut relations = Vec::new();
        conjoined_relations(condition, &mut relations);
        let bindings: Vec<_> = relations
            .iter()
            .filter(|relation| {
                matches!(
                    relation.predicate(),
                    Some(Predicate::Equal | Predicate::Membership)
                )
            })
            .filter_map(|relation| {
                let (at, choices) = self.stated_membership(relation, &own, false)?;
                match choices.as_slice() {
                    [Argument::Type(ty)] if type_tests::closed(ty) => {
                        Some((at, Argument::Type(ty.clone())))
                    }
                    _ => None,
                }
            })
            .collect();
        let given: Vec<_> = bindings.iter().map(|(at, ty)| (*at, ty)).collect();
        let mut bounds: Vec<(Location, Location, Vec<Type>)> = Vec::new();
        for member in self.pack_members_in(condition) {
            let StatedPackKey::Every(key) = member.key else {
                continue;
            };
            let types: Vec<_> = member
                .types
                .values()
                .iter()
                .map(|ty| substitute_within(ty, &given))
                .collect();
            if !types
                .iter()
                .all(|ty| type_tests::closed(ty) && !self.names_a_pack(ty))
            {
                continue;
            }
            if let Some((_, _, known)) = bounds.iter_mut().find(|(pack, _, _)| *pack == member.pack)
            {
                known.retain(|ty| {
                    types
                        .iter()
                        .any(|other| same_type(ty, other) != Some(false))
                });
            } else {
                bounds.push((member.pack, key, types));
            }
        }
        bounds
    }

    /// The member and type bound stated in one GEN-3 relation.
    fn stated_member_bound(&self, relation: &SourceUse) -> Option<StatedPackMember> {
        if relation.predicate() == Some(Predicate::Membership) {
            return self.stated_member_membership(relation);
        }
        if relation.predicate() != Some(Predicate::Equal) {
            return None;
        }
        let (left, right) = relation.predicate_pair()?;
        let left = self.env.written_of(left.owner, left.used)?;
        let right = self.env.written_of(right.owner, right.used)?;
        // A relation to another member does not read either member's type.
        let readable = |given| {
            whole(given) && !given.any_part(&|ty| matches!(ty, Type::PackMember { .. }), &|_| false)
        };
        let (pack, key, given) = match (left, right) {
            (Type::PackMember { pack, key, .. }, given) if readable(given) => (pack, key, given),
            (given, Type::PackMember { pack, key, .. }) if readable(given) => (pack, key, given),
            _ => return None,
        };
        Some(StatedPackMember {
            pack: *pack,
            key: StatedPackKey::One(key.clone()),
            types: StatedMemberTypes::Equal(given.clone()),
        })
    }

    /// The types one GEN-3 relation states for the name that a quantifier
    /// over `types(Ts)` binds at `bound`: `T == i64`, `T in {i64, str}`.
    fn stated_element_bound(
        &self,
        relation: &SourceUse,
        bound: Location,
    ) -> Option<StatedMemberTypes> {
        let (left, right) = relation.predicate_pair()?;
        let written = |node: &SourceUse| self.env.written_of(node.owner, node.used);
        let element = |node: &SourceUse| matches!(written(node), Some(Type::Parameter { at, .. }) if *at == bound);
        // A type that names a member, of this pack or another, reads neither.
        let readable = |node: &SourceUse| {
            written(node)
                .filter(|ty| whole(ty) && !mentions(ty, &[bound]))
                .filter(|ty| {
                    !ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
                })
                .cloned()
        };
        match relation.predicate()? {
            Predicate::Equal if element(&left) => readable(&right).map(StatedMemberTypes::Equal),
            Predicate::Equal if element(&right) => readable(&left).map(StatedMemberTypes::Equal),
            Predicate::Membership if element(&left) && right.constraint_set() => {
                let types: Vec<_> = right
                    .parts()
                    .map(|ty| readable(&ty))
                    .collect::<Option<_>>()?;
                (!types.is_empty()).then_some(StatedMemberTypes::Alternatives(types))
            }
            _ => None,
        }
    }

    /// Ordinary parameters that supply a reflected member's stated type
    /// or key. Their memberships also constrain a call using that member
    /// (GEN-3, GEN-7, GEN-17).
    pub(super) fn stated_member_dependencies(
        &self,
        types: &[&Type],
        values: &[Location],
    ) -> Vec<Location> {
        let bounds = self.stated_pack_members();
        if bounds.is_empty() {
            return Vec::new();
        }
        let ordinary: Vec<_> = self
            .env
            .signature
            .generics
            .iter()
            .map(|slot| slot.at)
            .filter(|at| types.iter().any(|ty| mentions(ty, &[*at])))
            .collect();
        let (_, keys) = self.stated_member_keys(types, &ordinary, values, &bounds, &|_| None);
        let used: Vec<_> = bounds
            .iter()
            .filter(|member| {
                keys.iter().any(|(pack, key)| {
                    *pack == member.pack
                        && match &member.key {
                            StatedPackKey::One(stated) => {
                                stated.value.same(&key.value) != Some(false)
                            }
                            StatedPackKey::Every(_) => true,
                        }
                })
            })
            .collect();
        self.env.signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .filter(|at| {
                let one = &[*at];
                used.iter().any(|member| {
                    member.types.values().iter().any(|ty| mentions(ty, one))
                        || matches!(&member.key, StatedPackKey::One(key) if key.value.names_one_of(one))
                })
            })
            .collect()
    }

    /// The keys read by this call come first. Also include keys whose stated
    /// bounds can exclude an ordinary argument, so all parameters bounded
    /// through that same key participate in the trial.
    fn stated_member_keys(
        &self,
        types: &[&Type],
        ordinary: &[Location],
        values: &[Location],
        bounds: &[StatedPackMember],
        constant_at: &impl Fn(Location) -> Option<ConstantValue>,
    ) -> (usize, Vec<(Location, Constant)>) {
        let remember = |keys: &mut Vec<(Location, Constant)>, pack, key: &Constant| {
            let value = key.value.substituted(constant_at);
            if !keys
                .iter()
                .any(|(at, known)| *at == pack && known.value.same(&value) == Some(true))
            {
                keys.push((
                    pack,
                    Constant {
                        text: key.text.clone(),
                        value,
                    },
                ));
            }
        };
        let keys = RefCell::new(Vec::new());
        for ty in types {
            ty.any_part(
                &|part| {
                    if let Type::PackMember { pack, key, .. } = part
                        && self
                            .env
                            .signature
                            .generics
                            .iter()
                            .any(|slot| slot.at == *pack)
                    {
                        remember(&mut keys.borrow_mut(), *pack, key);
                    }
                    false
                },
                &|_| false,
            );
        }
        let mut keys = keys.into_inner();
        let used = keys.len();
        // A named key in the declaration can rule out an ordinary binding
        // even if the call uses just that parameter. An each alone promises
        // no key: an empty pack satisfies it as well.
        for bound in bounds {
            let binds_type = bound.types.values().iter().any(|ty| mentions(ty, ordinary));
            match &bound.key {
                StatedPackKey::One(key) if binds_type || key.value.names_one_of(values) => {
                    remember(&mut keys, bound.pack, key);
                }
                StatedPackKey::Every(_) if binds_type => {
                    for named in bounds {
                        if named.pack == bound.pack
                            && let StatedPackKey::One(key) = &named.key
                        {
                            remember(&mut keys, named.pack, key);
                        }
                    }
                }
                _ => {}
            }
        }
        (used, keys)
    }

    /// The finite choices a body states for the reflected members a
    /// call uses. Keep the key as well as the pack (GEN-3, GEN-7, GEN-17).
    /// None means the given ordinary bindings contradict a member's bounds.
    pub(super) fn stated_member_choices(
        &self,
        types: &[&Type],
        given: &[(Location, &Argument)],
        relevant: &[Location],
        values: &[Location],
        domains: &FiniteDomains,
    ) -> Option<Vec<MemberChoices>> {
        let mut bounds = self.stated_pack_members();
        domains.add_member_bounds(&mut bounds, given, relevant)?;
        if bounds.is_empty() {
            return Some(Vec::new());
        }
        let constant_at = |at| match given.iter().find(|(declared, _)| *declared == at)?.1 {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        };
        let (used, keys) = self.stated_member_keys(types, relevant, values, &bounds, &constant_at);
        let mut choices = Vec::new();
        for (index, (pack, key)) in keys.into_iter().enumerate() {
            let matching = bounds
                .iter()
                .filter(|member| {
                    member.pack == pack
                        && match &member.key {
                            StatedPackKey::One(stated) => {
                                stated.value.substituted(&constant_at).same(&key.value)
                                    == Some(true)
                            }
                            StatedPackKey::Every(_) => true,
                        }
                })
                .map(|member| {
                    member
                        .types
                        .values()
                        .iter()
                        .map(|ty| {
                            let ty = substitute_within(ty, given);
                            match member.key {
                                StatedPackKey::One(_) => ty,
                                StatedPackKey::Every(bound) => substitute_within(
                                    &ty,
                                    &[(bound, &Argument::Constant(key.clone()))],
                                ),
                            }
                        })
                        .collect()
                })
                .collect();
            let types = self.intersect_member_bounds(matching)?;
            // Unused keys establish reachability only. Multiplying by their
            // possible types would repeat the same check of this call.
            if index < used && !types.is_empty() {
                choices.push(((pack, key), types));
            }
        }
        Some(choices)
    }

    /// Intersect all positive bounds stated for one reflected pack member
    /// regardless of conjunction order (GEN-3, GEN-7, GEN-10). Concrete
    /// bounds narrow the candidate set before open ones; open bounds never
    /// discard a type that an unresolved normalizing or open form can later
    /// become. An open type common to every bound is sufficient only if
    /// the remaining alternatives cannot supply another member type.
    /// An unproved member supplies no choices. Disjoint concrete bounds
    /// rule out this ordinary binding entirely.
    fn intersect_member_bounds(&self, bounds: Vec<Vec<Type>>) -> Option<Vec<Type>> {
        let is_concrete = |ty: &Type| {
            whole(ty)
                && !ty.any_part(
                    &|part| {
                        matches!(part, Type::Parameter { .. } | Type::PackMember { .. })
                            || matches!(
                                part,
                                Type::Function(template) if template.named_pack.is_some()
                            )
                    },
                    &|constant| constant.value.key().is_none(),
                )
        };
        let (mut closed, open): (Vec<Vec<Type>>, Vec<Vec<Type>>) = bounds
            .into_iter()
            .partition(|set| set.iter().all(is_concrete));
        let (base, closed_rest, open_rest) = if !closed.is_empty() {
            let first = closed.remove(0);
            // Only a definite mismatch excludes a trial. Equality can also
            // return unknown, which supplies no proof either way.
            if first.iter().all(|ty| {
                closed
                    .iter()
                    .any(|set| set.iter().all(|other| same_type(ty, other) == Some(false)))
            }) {
                return None;
            }
            (first, closed, open)
        } else if !open.is_empty() {
            // GEN-3, GEN-7: {T, str} and {T, f64} imply T even if T
            // itself becomes str or f64. Consider a member outside the
            // common alternatives: it must occur in every remaining set.
            let common: Vec<_> = open[0]
                .iter()
                .filter(|ty| {
                    open.iter()
                        .all(|set| set.iter().any(|other| same_type(ty, other) == Some(true)))
                })
                .cloned()
                .collect();
            let remaining: Vec<Vec<_>> = open
                .iter()
                .map(|set| {
                    set.iter()
                        .filter(|ty| {
                            !common
                                .iter()
                                .any(|known| same_type(ty, known) == Some(true))
                        })
                        .collect()
                })
                .collect();
            let exhausted = remaining.iter().any(|set| {
                set.iter().all(|ty| {
                    is_concrete(ty)
                        && remaining.iter().any(|other| {
                            other.iter().all(|candidate| {
                                same_type(ty, candidate) == Some(false)
                                    && (is_concrete(candidate)
                                        || !self.types_may_meet(ty, candidate))
                            })
                        })
                })
            });
            if !exhausted {
                return Some(Vec::new());
            }
            (common, Vec::new(), Vec::new())
        } else {
            return Some(Vec::new());
        };
        let mut intersected = Vec::new();
        for ty in base {
            if closed_rest.iter().all(|other| {
                other
                    .iter()
                    .any(|candidate| same_type(&ty, candidate) == Some(true))
            }) && open_rest.iter().all(|other| {
                other
                    .iter()
                    .any(|candidate| self.types_may_meet(&ty, candidate))
            }) && !intersected
                .iter()
                .any(|existing| same_type(existing, &ty) == Some(true))
            {
                intersected.push(ty);
            }
        }
        Some(intersected)
    }

    /// [`identity::types_may_meet`], a pack being one of the enclosing generics
    /// or a parameter not found among them.
    fn types_may_meet(&self, left: &Type, right: &Type) -> bool {
        let is_pack = |at: Location| {
            let generics = &self.env.signature.generics;
            (generics.iter().find(|generic| generic.at == at))
                .is_none_or(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        };
        identity::types_may_meet(left, right, &is_pack)
    }

    /// A positive membership of a named member in a finite set of types.
    fn stated_member_membership(&self, relation: &SourceUse) -> Option<StatedPackMember> {
        let (member, set) = relation.predicate_pair()?;
        if !set.constraint_set() {
            return None;
        }
        let Type::PackMember { pack, key, .. } = self.env.written_of(member.owner, member.used)?
        else {
            return None;
        };
        let types: Vec<_> = set
            .parts()
            .map(|item| {
                let ty = self.env.written_of(item.owner, item.used)?;
                (whole(ty) && !ty.any_part(&|ty| matches!(ty, Type::PackMember { .. }), &|_| false))
                    .then(|| (*ty).clone())
            })
            .collect::<Option<_>>()?;
        (!types.is_empty()).then_some(StatedPackMember {
            pack: *pack,
            key: StatedPackKey::One(key.clone()),
            types: StatedMemberTypes::Alternatives(types),
        })
    }

    /// Reports a `requires` that does not hold, or is not told for a
    /// constant this compiler does not work out, for an instance a call
    /// at `at` makes: `callee` with `generics`, called at `made` in the
    /// body of what `at` calls ([`instances_hold`]). `path` gives the calls
    /// from that body's instance out to `at`, which the report names from
    /// the outside in (GEN-7p). True where the application is rejected: it
    /// makes no instance, and what its fields apply is not judged (ERR-9).
    fn instance_met(
        &mut self,
        (at, made): (Location, Location),
        callee: (usize, usize),
        generics: &[Argument],
        path: &dyn Fn() -> Vec<MakingCall>,
    ) -> bool {
        let past_requiring = self.solver.past_requiring();
        let misdeclared = self.solver.misdeclared();
        let cycles_before = self.solver.cycles();
        let Some((condition, held, unvalued)) = self.requires_told(callee, generics) else {
            return false;
        };
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began.
        if self.solver.cycles() > cycles_before {
            return false;
        }
        let program = self.env.program;
        let report = match held {
            Some(false) => unmet(program, callee, at, &condition),
            // GEN-13: a requirement tested past [`REQUIRING`] is why it
            // is not told, at the application that makes the instance. A
            // call rejected already is not told of the bound too (ERR-9).
            None => match self.past_requiring_since(past_requiring, at) {
                Some(report)
                    if !limit_reported(self.results.diagnostics, at)
                        && !unmet_reported(self.results.diagnostics, at) =>
                {
                    report
                }
                Some(_) => return false,
                None if let Some(why) = unvalued => why.report(program, callee, at, &condition),
                None if judgeable(program, callee, generics)
                    && self.solver.misdeclared() == misdeclared
                    && !rejected_where_written(self.results.diagnostics, &condition) =>
                {
                    unjudged(program, callee, at, &condition)
                }
                None => return false,
            },
            Some(true) => return false,
        };
        let rejected = report.code == Code::Catalogued(codes::REQUIRES_UNMET);
        let name = &program.modules[callee.0].declarations[callee.1].name;
        let applied = format!(
            "`{name}` is called here, with the generic arguments this call gives the \
             function it calls"
        );
        line_reports::tell_application(report, (made, applied), path(), self.results.diagnostics);
        rejected
    }

    /// Whether the `requires` of `callee` holds with `generics` for its
    /// generic parameters: the condition, whether it holds (`None` where
    /// that is not told), and whether a constant it compares is one this
    /// compiler does not work out ([`Condition::unvalued`]). `None` for a
    /// callee that states no `requires`.
    /// GEN-18: what each law the `requires` of `callee` asks says of the
    /// function this call gives, by the site of its predicate. Empty where
    /// the condition names no law.
    pub(super) fn function_laws(
        &self,
        callee: (usize, usize),
        arguments: &[hir::Argument],
    ) -> Vec<LawAnswer> {
        super::law_calls::function_laws(self.env.program, callee, arguments, |law, callback| {
            self.law_value(law, callback)
        })
    }

    /// GEN-18: [`Typer::function_laws`] where `callee` is itself given as an
    /// argument. The law of a parameter that `arguments` give no function has
    /// at each site the answer that lets the condition hold. Beside them, the
    /// sites of each such law that is asked both plainly and under a `!`,
    /// where those answers differ.
    fn laws_where_unbound(
        &self,
        callee: (usize, usize),
        arguments: &[hir::Argument],
    ) -> (Vec<LawAnswer>, Vec<Vec<crate::body::Site>>) {
        let mut laws = self.function_laws(callee, arguments);
        let module = &self.env.program.modules[callee.0];
        let Detail::Callable(signature) = &module.details[callee.1] else {
            return (laws, Vec::new());
        };
        let Some(condition) = module.declarations[callee.1].requirement(self.env.program) else {
            return (laws, Vec::new());
        };
        // Each law asked, and beside it the sites that ask it.
        let mut asked: Vec<(usize, crate::laws::Law)> = Vec::new();
        let mut sites: Vec<Vec<(crate::body::Site, bool)>> = Vec::new();
        for (node, wanted) in super::law_calls::wanted(&condition) {
            let Some((law, name)) =
                crate::laws::query(module, (node.owner, node.body()), node.used)
            else {
                continue;
            };
            let Some(parameter) = crate::laws::parameter(signature, &name) else {
                continue;
            };
            if arguments
                .iter()
                .any(|argument| argument.parameter == Some(parameter))
            {
                continue;
            }
            for (_, answer) in laws.iter_mut().filter(|(site, _)| *site == node.site()) {
                *answer = Some(wanted);
            }
            let site = (node.site(), wanted);
            match asked.iter().position(|of| *of == (parameter, law)) {
                Some(of) => sites[of].push(site),
                None => {
                    asked.push((parameter, law));
                    sites.push(vec![site]);
                }
            }
        }
        let both_ways = sites
            .iter()
            .filter(|sites| sites.iter().any(|(_, wanted)| *wanted != sites[0].1))
            .map(|sites| sites.iter().map(|(site, _)| *site).collect())
            .collect();
        (laws, both_ways)
    }

    /// The `requires` of `callee`, where it asks a law, at a call that passes
    /// on a pack that only the body's own caller supplies. What turns on that
    /// pack waits for the caller. A condition false whatever the pack is does
    /// not (GEN-3), nor does one on a law that the `requires` cannot hold
    /// without and the body does not state (GEN-18b).
    fn forwarded_laws_met(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        laws: &[LawAnswer],
    ) {
        if laws.is_empty() {
            return;
        }
        let program = self.env.program;
        let Some((_, condition)) = required(program, callee) else {
            return;
        };
        let cycles_before = self.solver.cycles();
        // GEN-17: a quantifier over the pack can be false of the part of it
        // that is known here, so it is left untold.
        let refused = self.condition_refuses(callee, (generics, type_packs), &[], &condition);
        // A repeat is not reported, but is rejected all the same (GEN-3).
        if unmet_reported(self.results.diagnostics, at) {
            if refused {
                self.record_rejected(at, callee, generics, type_packs);
            }
            return;
        }
        // GEN-16: a cycle found under the test of this `requires` is
        // its rejection, already reported where the test began.
        if self.solver.cycles() > cycles_before {
            return;
        }
        if refused {
            let report = unmet(program, callee, at, &condition);
            self.reject(report, callee, generics, type_packs);
            return;
        }
        let mut asked = Vec::new();
        conjoined_terms(
            &condition,
            &|term| {
                term.predicate() != Some(Predicate::And)
                    && term
                        .operations()
                        .any(|node| laws.iter().any(|(site, _)| *site == node.site()))
            },
            &mut asked,
        );
        for part in &asked {
            let held = self.condition_part_holds(callee, (generics, type_packs), (laws, &[]), part);
            let report = match held {
                Some(true) => continue,
                Some(false) => unmet(program, callee, at, &condition),
                None => untold_with_reason(program, callee, at, &condition, LAW_UNKNOWN),
            };
            self.reject(report, callee, generics, type_packs);
            return;
        }
    }

    /// What a requirement asks of its operator's result, as the call it
    /// names would (GEN-8): the operator's result with its arrow, the
    /// types it is supplied with and the operator's defaults in place,
    /// or its arrow where those say nothing. The outer `None` is for a
    /// requirement no call meets: a default that call would take does
    /// not fit (GEN-13), or its arrow is not what the operator's result
    /// is with those in place.
    fn asked_by(&self, requirement: &Requirement) -> Option<Option<Type>> {
        let operator = requirement.operator;
        let arrow = requirement.result.as_ref();
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Some(arrow.cloned());
        };
        let options = &requirement.asking.options;
        let mut found = options_of_operator(public, options);
        let said = found.iter().any(Option::is_some);
        from_place(public, arrow, &mut found);
        let supplied = requirement_inputs(public, &requirement.operands, options);
        let Requested { place, unfit, .. } =
            self.output_requested(operator, public, found, &supplied, said);
        if unfit.is_some() {
            return None;
        }
        // An arrow the call's own output cannot be: see `callable`.
        if let (Some(place), Some(arrow)) = (&place, arrow)
            && !self.admits(arrow, place)
        {
            return None;
        }
        Some(place.or_else(|| arrow.cloned()))
    }

    /// What the enclosing declaration's requirements may speak for:
    /// its generic parameters, and the field value of each loop being
    /// read over a value of one (GEN-7, GEN-10).
    fn stated_for(&self) -> Vec<Location> {
        self.env
            .signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .chain(self.flow.field_items().iter().map(|(item, _, _)| *item))
            .collect()
    }

    /// The named operator requirements the enclosing declaration
    /// states as positive conjuncts, after distributing negations.
    ///
    /// GEN-16: "a named operator requirement tests callability with the
    /// supplied types. A result arrow constrains that operator's result
    /// type". The name is an operator when it is bound to one; a
    /// requirement supplied with what is no type is not read here.
    fn requirements(&self) -> Vec<Requirement> {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return Vec::new();
        };
        let mut calls = Vec::new();
        required_calls(&condition, &mut calls);
        let mut found: Vec<Requirement> = calls
            .iter()
            .enumerate()
            .filter_map(|(index, call)| {
                let (operator, operands, result, asking) = self.requirement_of(call, &[])?;
                Some(Requirement {
                    index,
                    operator,
                    operands,
                    result,
                    asking,
                })
            })
            .collect();
        // GEN-10: the requirements the whole condition cannot hold
        // without, of the field value of each loop over a value of `S`
        // being read. They follow the others, which `answers` gives in
        // order.
        let mut index = calls.len();
        for (item, name, over) in self.flow.field_items() {
            let Type::Parameter { at: subject, .. } = over else {
                continue;
            };
            let field = Type::Parameter {
                name: name.clone(),
                at: *item,
            };
            for (operator, operands, result, asking) in
                self.field_guarantees(&condition, *subject, &field)
            {
                found.push(Requirement {
                    index,
                    operator,
                    operands,
                    result,
                    asking,
                });
                index += 1;
            }
        }
        found
    }

    /// GEN-7, GEN-10: the named operator requirements that the enclosing
    /// declaration states of a member of its own packs that `types` name, by
    /// an `each` over the pack's types or keys. Of a member the pack may not
    /// have it states nothing. No position among the declaration's
    /// requirements answers one: each instance does (GEN-7e).
    fn member_requirements(&self, types: &[&Type]) -> Vec<Requirement> {
        let program = self.env.program;
        let members = RefCell::new(Vec::new());
        for ty in types {
            ty.any_part(
                &|part| {
                    let mut members = members.borrow_mut();
                    if let Type::PackMember {
                        pack,
                        key,
                        by_position,
                        ..
                    } = part
                        && guaranteed_member(program, *pack, key, *by_position)
                        && !members.contains(part)
                    {
                        members.push(part.clone());
                    }
                    false
                },
                &|_| false,
            );
        }
        let members = members.into_inner();
        let Some(condition) = (!members.is_empty())
            .then(|| self.env.declaration.written_condition(program))
            .flatten()
        else {
            return Vec::new();
        };
        let mut quantifiers = Vec::new();
        conjoined_terms(
            &condition,
            &|node| node.quantifier() == Some(CollectionMode::All),
            &mut quantifiers,
        );
        let mut found = Vec::new();
        for each in quantifiers {
            let (Some((view, name)), Some(body), Some(bound)) = (
                each.iteration_domain().and_then(pack_view),
                each.iteration_body(),
                each.quantifier_name(),
            ) else {
                continue;
            };
            let Some(Binding::Local { at: over, .. }) = self.binding(&name) else {
                continue;
            };
            if self.binding(&view).is_some() {
                continue;
            }
            for member in &members {
                let Type::PackMember { pack, key, .. } = member else {
                    continue;
                };
                if pack != over {
                    continue;
                }
                let one = if view.bare_name() == Some("types") {
                    Argument::Type(member.clone())
                } else {
                    Argument::Constant(key.clone())
                };
                let binding = [(Location::new(self.env.file, bound.span), one)];
                let stated = self.stated_guarantees(&body, &binding);
                found.extend(
                    stated
                        .into_iter()
                        .map(|(operator, operands, result, asking)| Requirement {
                            index: usize::MAX,
                            operator,
                            operands,
                            result,
                            asking,
                        }),
                );
            }
        }
        found
    }

    /// GEN-7, GEN-16: whether the enclosing declaration states that
    /// `operator` does not take these types: `!(add_(T, T) -> T)` alone
    /// in its `requires`, or joined to the rest by `&&`.
    pub(in crate::values) fn states_unmet(
        &self,
        (operator, asking): (OperatorRef, &Asking),
        operands: &[(SourceUse, Type)],
        result: Option<&Type>,
    ) -> bool {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return false;
        };
        let mut calls = Vec::new();
        refused_calls(&condition, &mut calls);
        calls.iter().any(|call| {
            self.requirement_of(call, &[])
                .is_some_and(|(stated, types, arrow, stated_asking)| {
                    stated == operator
                        && stated_asking.options == asking.options
                        && types.iter().eq(operands.iter().map(|(_, ty)| ty))
                        && arrow.as_ref() == result
                })
        })
    }

    /// The operator a constraint call written in the enclosing
    /// declaration's `requires` names, the types it is supplied with and
    /// the type its arrow states, with `binding` in place of a
    /// quantifier's name. `None` for one that names no operator, or is
    /// supplied with what is no type.
    fn requirement_of(&self, call: &SourceUse, binding: &[(Location, Argument)]) -> Option<Tested> {
        // What the `read` pass said a type written here means, with a
        // quantifier's name in place.
        self.requirement_read(call, &|node| {
            let ty = self.env.written_of(node.owner, node.used)?;
            let map: Vec<(Location, &Argument)> = binding
                .iter()
                .map(|(at, argument)| (*at, argument))
                .collect();
            Some(strip_null_where_resolved(substitute_within(ty, &map)))
        })
    }

    /// The same of a constraint call written in any declaration, with the
    /// types written in it as `type_at` reads them.
    fn requirement_read(
        &self,
        call: &SourceUse,
        type_at: &dyn Fn(&SourceUse) -> Option<Type>,
    ) -> Option<Tested> {
        let program = self.env.program;
        let (module, declarations) = self.named_declarations(call)?;
        let declaration = declarations.iter().copied().find(|&declaration| {
            program.modules[module].declarations[declaration].kind == DeclarationKind::Operator
        })?;
        let mut operands = Vec::new();
        for part in call.requirement_operands() {
            if !part.source_type() && !part.index_operand() {
                return None;
            }
            operands.push(type_at(&part)?);
        }
        let result = call.requirement_result(type_at)?;
        let operator = OperatorRef {
            module,
            declaration,
        };
        // GEN-16b, condition 5: which kind of candidate the body's own
        // requirement asks for says nothing of a use it states.
        let asking = self.asking(
            (false, operator),
            call,
            &type_at,
            Some((&operands, result.as_ref())),
            (&self.env.signature.generics, &[]),
        )?;
        Some((operator, operands, result, asking))
    }

    /// GEN-10: the named operator requirements `node` cannot hold
    /// without, of `field`, a field of a value of the generic parameter
    /// declared at `subject`: those of an `each` over
    /// `field_types(S)`, `S` bound to that parameter, with its name in
    /// place of `field`. A conjunction has both sides', and a
    /// disjunction those both alternatives have, compared as resolved
    /// operations: the quantifier's name and how each is written do
    /// not matter.
    fn field_guarantees(&self, node: &SourceUse, subject: Location, field: &Type) -> Vec<Tested> {
        Self::guarantees(node, true, &|node| {
            if node.quantifier() == Some(CollectionMode::All) {
                let (Some((_, name)), Some(body)) = (
                    node.iteration_domain().and_then(field_view),
                    node.iteration_body(),
                ) else {
                    return Vec::new();
                };
                // The parameter the name is bound to, however it is
                // spelled: `s::Row` names no generic parameter `Row`.
                let bound_to = match self.binding(&name) {
                    Some(Binding::Local {
                        at,
                        kind: LocalKind::GenericParameter,
                    }) => Some(*at),
                    _ => None,
                };
                let Some(bound) = node.quantifier_name() else {
                    return Vec::new();
                };
                if bound_to != Some(subject) {
                    return Vec::new();
                }
                let binding = [(
                    Location::new(self.env.file, bound.span),
                    Argument::Type(field.clone()),
                )];
                self.stated_guarantees(&body, &binding)
            } else {
                Vec::new()
            }
        })
    }

    /// GEN-10: the named operator requirements the body of a quantifier
    /// cannot hold without, its name bound by `binding`. A conjunction
    /// has both sides', and a disjunction those both alternatives
    /// resolve to alike.
    fn stated_guarantees(&self, node: &SourceUse, binding: &[(Location, Argument)]) -> Vec<Tested> {
        Self::guarantees(node, true, &|node| {
            if node.predicate() == Some(Predicate::Call) {
                self.requirement_of(node, binding).into_iter().collect()
            } else {
                Vec::new()
            }
        })
    }

    /// GEN-10h: distribute negation over connectives before collecting
    /// positive facts. Alternatives retain only their common guarantees.
    fn guarantees(
        node: &SourceUse,
        positive: bool,
        leaf: &dyn Fn(&SourceUse) -> Vec<Tested>,
    ) -> Vec<Tested> {
        let node = &node.condition_term();
        match node.predicate() {
            Some(Predicate::Not) => node
                .operand(Operand::Sole)
                .map_or_else(Vec::new, |inner| Self::guarantees(&inner, !positive, leaf)),
            Some(Predicate::And | Predicate::Or) => {
                let Some((left, right)) = node.predicate_pair() else {
                    return Vec::new();
                };
                let mut left = Self::guarantees(&left, positive, leaf);
                let right = Self::guarantees(&right, positive, leaf);
                if (node.predicate() == Some(Predicate::And)) == positive {
                    left.extend(right);
                } else {
                    left.retain(|guarantee| right.contains(guarantee));
                }
                left
            }
            _ if positive => leaf(node),
            _ => Vec::new(),
        }
    }

    /// What the enclosing declaration's requirements say of a call of
    /// `operator` with the arguments `given`: `Some` when one of them
    /// is that call.
    ///
    /// GEN-7: "A generic body is checked under its stated
    /// requirements". A requirement is the call when it names the
    /// operator and is supplied with the arguments' types, each in its
    /// place: under `requires add_(T, T) -> T`, `add_(lhs, rhs)` of two
    /// `T` is a `T`, and so is `add_(rhs: b, lhs: a)`. An argument with
    /// no type of its own, a sequence or a tuple written out, is tried
    /// as the type the requirement supplies in its place: `[a] + [b]`
    /// under `requires add_(list<T>, list<T>) -> list<T>`.
    ///
    /// A requirement speaks for types of which one names a generic
    /// parameter of the declaration, its result's among them: any
    /// other call selects its candidate here, as it does in a body
    /// that has no generic parameter. `requested` is the output the
    /// call itself asks for, through the generic arguments it writes
    /// and the operator's defaults (GEN-8): a requirement that gives
    /// another is not this call. `expected` is the type the call's
    /// place expects, which chooses among requirements supplied alike.
    /// `written` is the operator's generic arguments as far as the call
    /// writes them, `make<T>()`: the requirement is one those agree
    /// with.
    ///
    /// GEN-7b, conditions 5 and 7: a use that gives an option, one that only
    /// requirements with options state, and one that several state with
    /// different results are none of this. Nor is one of an operator of which
    /// a candidate takes a place, nor one in the value code of a graph.
    /// [`Typer::stated_use`] says what those come to, and each instance
    /// selects their candidate.
    pub(super) fn required(
        &mut self,
        operator: OperatorRef,
        given: &[&Given],
        (requested, expected): (Option<&Type>, Option<&Type>),
        written: Option<&[Option<Argument>]>,
    ) -> Option<Required> {
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return None;
        };
        if given
            .iter()
            .any(|argument| argument.key.public_parameter(public).is_none())
        {
            return None;
        }
        // GEN-16b, condition 5: what answers a graph's requirement may be a
        // temporal candidate, and an anonymous value function takes a value
        // one.
        if !self.modes.graph() && self.env.declaration_phase() == Some(Phase::Graph) {
            return None;
        }
        let mut stating = self.stating(operator, given, (requested, expected), written);
        // GEN-16g, condition 3: where the candidate that an instance selects
        // takes a place, what the body gives it is one (FN-15). A `var` mark
        // is the candidate's, so the instance tells.
        if stating.is_empty()
            || options::takes_place(self.env.program, self.env.test_candidates, operator)
        {
            return None;
        }
        let asked = self.call_asking((operator, public), given.iter().copied());
        if !asked.options.is_empty() {
            return None;
        }
        if stating.iter().any(|said| said.asking.options.is_empty())
            && let Some(at) = first_operand(public, given)
        {
            self.note_stated(
                operator,
                at,
                stating
                    .iter()
                    .map(|said| (said.required.index, said.asking.options.is_empty())),
            );
        }
        stating.retain(|said| said.asking.options.is_empty());
        let result = said_result(&stating).ok()?;
        stating
            .into_iter()
            .map(|said| said.required)
            .find(|required| required.result == result)
    }

    /// GEN-7b, conditions 4 to 7: what a use of `operator` that a
    /// requirement of the body states gives there, whatever options either
    /// names. The requirements that name the options of the use decide its
    /// type, and where none does, all that state it. It is unknown where
    /// those write different results or none. `None` where no requirement states the use. `written` is as
    /// for [`Typer::required`].
    pub(super) fn stated_use(
        &mut self,
        (operator, public): (OperatorRef, &Signature),
        given: &[Given],
        (requested, expected): (Option<&Type>, Option<&Type>),
        written: Option<&[Option<Argument>]>,
    ) -> Option<StatedUse> {
        let operands: Vec<&Given> = given
            .iter()
            .filter(|argument| argument.key.generic_parameter(public).is_none())
            .collect();
        let mut stating = self.stating(operator, &operands, (requested, expected), written);
        if stating.is_empty() {
            return None;
        }
        let mut options = self.call_asking((operator, public), given).options;
        let mut named = HashSet::new();
        let mut incomplete = None;
        let mut unmatched = Vec::new();
        // GEN-7b.7: an exact match takes precedence over a contextual fit.
        if stating.iter().any(|said| said.asking.options == options) {
            named.extend(options.iter().map(|option| option.name.clone()));
            unmatched = stating
                .extract_if(.., |said| said.asking.options != options)
                .collect();
        } else {
            // GEN-16i: fit each option once per requirement. Keep the first
            // requirement's fitting types for the suggested correction.
            let mut first = true;
            let mut fitting = Vec::new();
            // Extract the complete matches so the original requirements
            // remain available for the diagnostic if none matches.
            let matching: Vec<_> = stating
                .extract_if(.., |said| {
                    let mut count = 0;
                    for (index, option) in options.iter().enumerate() {
                        if let Some(expected) =
                            said.asking.options.iter().find(|o| o.name == option.name)
                            && self.option_fits(option, expected, given)
                        {
                            named.insert(option.name.clone());
                            count += 1;
                            if first && expected != option {
                                fitting.push((index, expected.clone()));
                            }
                        }
                    }
                    first = false;
                    count == options.len() && count == said.asking.options.len()
                })
                .collect();
            if matching.is_empty() {
                for (index, expected) in fitting {
                    options[index] = expected;
                }
                incomplete = Incomplete::of(options, &stating);
            } else {
                unmatched = std::mem::replace(&mut stating, matching);
            }
        }
        // GEN-16i, conditions 3 and 4: credit the matches with the options
        // given, or keep the incomplete requirements credited if none fits.
        if let Some(at) = first_operand(public, &operands) {
            self.note_stated(
                operator,
                at,
                stating
                    .iter()
                    .map(|said| (said.required.index, true))
                    .chain(unmatched.iter().map(|said| (said.required.index, false))),
            );
        }
        let gives = said_result(&stating)
            .ok()
            .flatten()
            .unwrap_or(Type::Unknown);
        let first = stating.into_iter().next()?;
        Some(StatedUse {
            gives,
            operands: first.required.operands,
            named,
            incomplete,
        })
    }

    /// The requirements of the body that state a call of `operator` with the
    /// arguments `given`, whatever options either names (GEN-7b): see
    /// [`Typer::required`] for the others.
    fn stating(
        &mut self,
        operator: OperatorRef,
        given: &[&Given],
        (requested, expected): (Option<&Type>, Option<&Type>),
        written: Option<&[Option<Argument>]>,
    ) -> Vec<Stating> {
        let own = self.stated_for();
        if own.is_empty() {
            return Vec::new();
        }
        let Some(Detail::Callable(public)) = self.env.program.modules[operator.module]
            .details
            .get(operator.declaration)
        else {
            return Vec::new();
        };
        let requirements = self.requirements();
        if !requirements
            .iter()
            .any(|requirement| requirement.operator == operator)
        {
            return Vec::new();
        }
        self.note_apart((operator, public), given, &requirements);
        // EXPR-2: "Named arguments use the selected public callable's
        // parameter names". Each argument is given to one of the
        // operator's own parameters, by its position or by that
        // parameter's name (GEN-4). A name the operator does not
        // declare is an option of a candidate, which has no place here.
        let mut places: Vec<RequiredPlace> = Vec::with_capacity(given.len());
        for argument in given {
            let Some(parameter) = argument.key.public_parameter(public) else {
                continue;
            };
            // One read as the type of its place whose first reading
            // stands was reported itself: the call is not judged here.
            if argument.by_place && !argument.retried {
                return Vec::new();
            }
            // A requirement names ordinary operands (GEN-16). Their
            // positions skip the configuration slots from FN-18.
            let operand = (!public.parameters[parameter].configuration).then(|| {
                public.parameters[..parameter]
                    .iter()
                    .filter(|parameter| !parameter.configuration)
                    .count()
            });
            places.push(RequiredPlace { operand, parameter });
        }
        // Past the function's bound no argument is tried, and the call
        // is left to be not judged where its candidates are read.
        if self.rereads == 0 && given.iter().any(|argument| argument.retried) {
            return Vec::new();
        }
        // What the call's place expects, where that is known.
        let wanted = expected.filter(|expected| !no_context(expected));
        let mut found: Vec<Stating> = Vec::new();
        // The argument given to each place, in the operator's order.
        let mut ordered: Vec<_> = given
            .iter()
            .filter(|argument| argument.key.public_parameter(public).is_some())
            .zip(&places)
            .filter_map(|(&argument, place)| Some((place.operand?, argument)))
            .collect();
        ordered.sort_unstable_by_key(|&(operand, _)| operand);
        if ordered
            .iter()
            .enumerate()
            .any(|(index, &(operand, _))| index != operand)
        {
            return Vec::new();
        }
        for requirement in requirements {
            // One that names a generic parameter of the declaration,
            // among the types it is supplied with or in its result:
            // `make() -> T`.
            let generic = requirement
                .operands
                .iter()
                .chain(&requirement.result)
                .any(|ty| mentions(ty, &own))
                // Or only in an option: `paced{mode: M}(i64)` (GEN-16h).
                || requirement
                    .asking
                    .options
                    .iter()
                    .any(|option| match &option.given {
                        Argument::Type(ty) => mentions(ty, &own),
                        Argument::Constant(constant) => constant.value.names_one_of(&own),
                        _ => false,
                    });
            if requirement.operator != operator
                || requirement.operands.len() != ordered.len()
                || !generic
            {
                continue;
            }
            // GEN-8: what the call requests is what it gets. Under
            // `requires window(T) -> list<T, 5>`, a `window(value)` that
            // takes the operator's default of three is another call, and
            // so is a `window<T, 5>(value)` under `requires window(T)`,
            // which asks for that default.
            let Some(asks) = self.asked_by(&requirement) else {
                continue;
            };
            if let Some(requested) = requested
                && !asks
                    .as_ref()
                    .is_some_and(|asks| self.admits(requested, asks))
            {
                continue;
            }
            // GEN-8: "A call may supply its generic arguments as a
            // generic constructor does". With them in place, what the
            // operator's own signature says of a parameter or of the
            // result is what the requirement says of it.
            if let Some(written) = written {
                // What the call does not write is left open, and agrees
                // with any: with `operator make<A, B>() -> tuple<A, B>`,
                // `make<T>()` asks for a `tuple<T, _>`, which a
                // requirement `make() -> tuple<U, T>` is not.
                let explicit: Vec<Argument> = written
                    .iter()
                    .zip(&public.generics)
                    .map(|(argument, generic)| {
                        argument.clone().unwrap_or_else(|| match generic.kind {
                            GenericKind::Value(_) => Argument::Constant(unsaid()),
                            _ => Argument::Type(Type::Unknown),
                        })
                    })
                    .collect();
                let map: Vec<(Location, &Argument)> =
                    fixed(&public.generics).zip(&explicit).collect();
                let agrees = public
                    .parameters
                    .iter()
                    .filter(|parameter| !parameter.configuration)
                    .zip(&requirement.operands)
                    .all(|(parameter, operand)| {
                        self.admits(&substitute_within(&parameter.ty, &map), operand)
                    })
                    && match (&public.result, &requirement.result) {
                        (Some(declared), Some(result)) => {
                            self.admits(&substitute_within(declared, &map), result)
                        }
                        _ => true,
                    };
                if !agrees {
                    continue;
                }
            }
            let mut supplied = true;
            for (operand, &(_, argument)) in requirement.operands.iter().zip(&ordered) {
                supplied &= if argument.retried {
                    // Read again as the type supplied; what the trial
                    // reports is taken back.
                    argument
                        .node
                        .as_ref()
                        .is_some_and(|node| self.fits_place(node, operand, false))
                } else {
                    *operand == argument.value.ty
                };
                if !supplied {
                    break;
                }
            }
            if !supplied {
                continue;
            }
            // What the call gives: what its arrow states, or where it
            // states none what the operator's defaults make its result, or
            // what the operator declares for the types supplied.
            let result = requirement
                .result
                .or(asks)
                .or_else(|| declared_result(public, &requirement.operands));
            // GEN-5: "Match candidates against the requested output
            // before inputs". Of two requirements supplied alike, the
            // one that gives what the call's place expects is the
            // call: under `convert(T) -> i64 && convert(T) -> f64`
            // a place that expects an `f64` takes the second.
            let gives = match (wanted, result.as_ref()) {
                (Some(wanted), Some(result)) => self.admits(wanted, result),
                _ => true,
            };
            let required = Required {
                index: requirement.index,
                result,
                operands: requirement.operands,
                places: places.clone(),
            };
            found.push(Stating {
                required,
                asking: requirement.asking,
                gives,
            });
        }
        // With none that gives it, those supplied alike stand, and their
        // type is reported where it does not fit.
        if found.iter().any(|said| said.gives) {
            found.retain(|said| said.gives);
        }
        found
    }

    /// GEN-7b, conditions 4 and 5: whether the body's `requires` states the
    /// use, at `at`, of `operator` as a function that takes `operands` and
    /// gives `result`, whatever options the requirement names. It gives no
    /// option: beside it is what `requires.incomplete` says of the use, where
    /// each that states it names one (GEN-16i, condition 2).
    pub(super) fn states_function(
        &self,
        (operator, at): (OperatorRef, Location),
        operands: &[&Type],
        result: Option<&Type>,
    ) -> (bool, Option<Incomplete>) {
        let requirements = self.requirements();
        let stating = requirements.into_iter().filter(|requirement| {
            requirement.operator == operator
                && requirement.operands.iter().eq(operands.iter().copied())
                && requirement.matches_callback_result(result)
        });
        let stating: Vec<Stating> = stating
            .map(|requirement| Stating {
                required: Required {
                    index: requirement.index,
                    result: requirement.result,
                    operands: requirement.operands,
                    places: Vec::new(),
                },
                asking: requirement.asking,
                gives: true,
            })
            .collect();
        let complete = stating.iter().any(|said| said.asking.options.is_empty());
        self.note_stated(
            operator,
            at,
            stating.iter().map(|said| {
                (
                    said.required.index,
                    !complete || said.asking.options.is_empty(),
                )
            }),
        );
        let incomplete = (!complete).then(|| Incomplete::of(Vec::new(), &stating));
        (!stating.is_empty(), incomplete.flatten())
    }
}

/// What the requirements that state a use say of it ([`Typer::stated_use`]).
pub(super) struct StatedUse {
    /// The type of the use, unknown where they do not give one.
    pub(super) gives: Type,
    /// The types the first of them is supplied with.
    pub(super) operands: Vec<Type>,
    /// The options of the use that one of them names with the same type or
    /// constant.
    pub(super) named: HashSet<String>,
    /// GEN-16i, condition 2: what `requires.incomplete` says of the use,
    /// where none names its options.
    pub(super) incomplete: Option<Incomplete>,
}

/// A requirement of the body that states a use of its operator (GEN-7b).
struct Stating {
    /// What it says of the use.
    required: Required,
    /// The options it names.
    asking: Asking,
    /// Whether it gives what the use's place expects.
    gives: bool,
}

/// GEN-7b, condition 7: the one result that `stating` write, `None` where
/// they write none. `Err` where they write more than one, and so say nothing
/// of the type: the order they are written in decides nothing. Where none
/// gives what the use's place expects, none states the use (condition 4): the
/// first is what the report of that names.
fn said_result(stating: &[Stating]) -> Result<Option<Type>, ()> {
    if let Some(first) = stating.first().filter(|said| !said.gives) {
        return Ok(first.required.result.clone());
    }
    let mut results = stating
        .iter()
        .filter_map(|said| said.required.result.as_ref());
    let Some(first) = results.next() else {
        return Ok(None);
    };
    if results.all(|result| result == first) {
        Ok(Some(first.clone()))
    } else {
        Err(())
    }
}

/// GEN-6d, GEN-16: the result that every candidate which meets a
/// requirement supplied with the types `operands` gives, as the operator
/// declares it: the `Point` of `as_point<T>(value: T) -> Point`, and the
/// `T` of `first<V>(items: list<V>) -> V` under `requires first(list<T>)`.
///
/// `None` where candidates may differ, and each instance tells (GEN-7g):
///
/// - A declared `R?` or `result<R, error>`, for which one may give an R.
/// - One that names a generic no operand decides, or decides only where
///   the operand may be widened (GEN-16c): under `requires listed(T)` a
///   `listed<V>(value: V) -> list<V>` may have a candidate that takes a
///   `T?`, or a struct that `T` inherits from, and gives a list of those.
fn declared_result(public: &Signature, operands: &[Type]) -> Option<Type> {
    if matches!(public.result, Some(Type::Nullable(_) | Type::Result { .. })) {
        return None;
    }
    result_for_inputs(public, operands)
}

/// GEN-6d, FN-17b: substitute generics fixed by exact input patterns.
/// A callback can take this declared type or a permitted plain payload.
pub(super) fn result_for_inputs<'a>(
    public: &Signature,
    operands: impl IntoIterator<Item = &'a Type>,
) -> Option<Type> {
    let result = public.result.as_ref()?;
    if let Some(result) = determined_public_result(public) {
        return Some(result);
    }
    // What stands within one of these is not widened.
    let exact: Vec<(&Type, &Type)> = public
        .parameters
        .iter()
        .zip(requirement_inputs(public, operands, &[]))
        .filter_map(|(parameter, operand)| Some((&parameter.ty, operand?)))
        .filter(|(pattern, _)| {
            matches!(
                super::fit::not_null(Some(pattern)),
                Some(
                    Type::List { .. }
                        | Type::Set(_)
                        | Type::Dict { .. }
                        | Type::Tuple(_)
                        | Type::Named { .. }
                )
            )
        })
        .collect();
    let mut found = vec![None; public.generics.len()];
    for (pattern, operand) in &exact {
        super::unification::infer(pattern, operand, &public.generics, &mut found);
    }
    let decided: Vec<(Location, &Argument)> = public
        .generics
        .iter()
        .zip(&found)
        .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
        .collect();
    // A size or a pack, and a type nothing above decides, is left open.
    let open: Vec<Location> = public
        .generics
        .iter()
        .zip(&found)
        .filter(|(generic, argument)| {
            !matches!(argument, Some(Argument::Type(_)))
                || matches!(generic.kind, GenericKind::Pack { .. })
        })
        .map(|(generic, _)| generic.at)
        .collect();
    let agrees = exact.iter().all(|(pattern, operand)| {
        same_type(&substitute_within(pattern, &decided), operand) == Some(true)
    });
    if !agrees || mentions(result, &open) {
        return None;
    }
    let given = substitute_within(result, &decided);
    whole(&given).then_some(given)
}

/// The public result fixed independently of the operator's generics. An open
/// or operand-dependent result cannot supply an arbitrary arrowed result
/// (GEN-7, GEN-16).
pub(super) fn determined_public_result(public: &Signature) -> Option<Type> {
    let result = public.result.as_ref()?;
    let own: Vec<Location> = fixed(&public.generics).collect();
    (!mentions(result, &own) && whole(result)).then(|| result.clone())
}

/// A requirement as it is read at a call ([`Typer::requirements_read`]):
/// the operator it names, the types it is supplied with, each with
/// where it is written, the type its arrow states, and what else it asks.
type Read = (OperatorRef, Vec<(SourceUse, Type)>, Option<Type>, Asking);

type RequirementType<'a> = dyn Fn(&SourceUse) -> Option<Type> + 'a;

/// The operator a constraint call names (GEN-16), through the binding
/// `resolve` gave its callee. `None` for a predicate, which names no
/// operator, and for a callee that binds no declaration.
fn named_operator(program: &Program, call: &SourceUse) -> Option<OperatorRef> {
    let Binding::Declarations {
        module,
        declarations,
    } = program.binding_of(call.owner, call.used)?
    else {
        return None;
    };
    let declaration = declarations.iter().copied().find(|&declaration| {
        program.modules[*module].declarations[declaration].kind == DeclarationKind::Operator
    })?;
    Some(OperatorRef {
        module: *module,
        declaration,
    })
}

/// Read a GEN-16 requirement of the declaration `owner` using the types in
/// scope at this occurrence, and `bound`, what its generic parameters are.
pub(super) fn read_requirement(
    typer: &Typer<'_>,
    owner: (usize, usize),
    call: &SourceUse,
    written: &RequirementType<'_>,
    scope: (&[GenericParameter], &[(Location, &Argument)]),
) -> Option<Read> {
    let operator = named_operator(typer.env.program, call)?;
    let mut operands = Vec::new();
    for part in call.requirement_operands() {
        if !part.source_type() && !part.index_operand() {
            return None;
        }
        let ty = written(&part)?;
        operands.push((part, ty));
    }
    let result = call.requirement_result(written)?;
    let temporal = asks_as_graph(typer.env.program, owner);
    let asking = typer.asking((temporal, operator), call, written, None, scope)?;
    Some((operator, operands, result, asking))
}

/// GEN-16: "a named operator requirement tests callability with the
/// supplied types", and "a requirement supplies types, and no place".
/// Reject an operand of a named operator requirement that is written as
/// a value, `answer(7)`, or a set, `answer({i64, str})`, where the
/// requirement is written.
///
/// A call that names no operator is a predicate, which is not a
/// requirement (GEN-18), and a predicate's name is one nothing binds
/// ([`crate::laws::requirement`]). A call of anything else the program
/// binds, a function or a struct, is rejected at its name: GEN-16 "grants
/// no arbitrary function calls". A name that stands where a type does and is
/// none is reported by the pass that reads it (UNIT-10), and a pack
/// member `Ps[key]` is a type where the read table resolved it (GEN-17).
/// An index built on a name that nothing binds is left to the read that
/// reports the name (UNIT-10): it supplies nothing, so it is no value
/// either.
pub(crate) fn check_requirement_operands(program: &Program, diagnostics: &mut Diagnostics) {
    for (unit, module) in program.modules.iter().enumerate() {
        for (index, declaration) in module.declarations.iter().enumerate() {
            let Some((generics, clause)) = required(program, (unit, index)) else {
                continue;
            };
            let file = module.files[declaration.file].file;
            let uncallable = |name: &TokenSite, rule| {
                crate::local_error(
                    Category::Constraint,
                    codes::local::REQUIREMENT_CALLEE,
                    Location::new(file, name.span),
                    format!(
                        "a `requires` calls an operator or a constraint predicate, \
                         and `{}` is neither",
                        name.text
                    ),
                    rule,
                )
            };
            for node in clause.operations() {
                // GEN-3: nor does an operand call one, `small(n) == 1`. A
                // constructed member, `Side(1)`, is a constant (TYPE-7).
                if let Some(callee) = node.callee()
                    && names_function(program, &callee)
                    && let Some(name) = callee.name()
                {
                    diagnostics.emit(uncallable(&name, "GEN-3"));
                }
            }
            for call in clause.operations().filter(|node| node.constraint_call()) {
                if named_operator(program, &call).is_none() {
                    // GEN-16a, GEN-18: a law takes no options, even empty
                    // braces. Keep its argument in the law's value scope.
                    if call.configured()
                        && crate::laws::requirement(module, (call.owner, call.body()), call.used)
                            .is_some()
                    {
                        diagnostics.emit(crate::local_error(
                            Category::Constraint,
                            codes::local::REQUIREMENT_CALLEE,
                            call.at(),
                            "a law predicate takes no options".to_string(),
                            "GEN-16a",
                        ));
                    } else if program.binding_of(call.owner, call.used).is_some()
                        && let Some(name) = call.name()
                    {
                        diagnostics.emit(uncallable(&name, "GEN-16"));
                    }
                    continue;
                }
                if let Some(operator) = named_operator(program, &call) {
                    let scope =
                        crate::TestCandidateScope::of(program, module, declaration.test_only);
                    check_options(
                        program,
                        (file, generics, scope),
                        (operator, &call),
                        diagnostics,
                    );
                }
                for operand in call.requirement_operands() {
                    // GEN-17: a resolved pack member supplies a type.
                    // UNIT-10: leave an unbound index to name resolution.
                    if operand.source_type() && !names_value_parameter(program, generics, &operand)
                        || operand.index_operand()
                            && (program.written_of(operand.owner, operand.used).is_some()
                                || !indexes_a_bound_name(program, &operand))
                    {
                        continue;
                    }
                    let what = if operand.constraint_set() {
                        "a set"
                    } else {
                        "a value"
                    };
                    diagnostics.emit(error(
                        Category::Constraint,
                        codes::REQUIREMENT_OPERAND,
                        Location::new(file, operand.span()),
                        format!("a named operator requirement supplies types, and this is {what}"),
                        "GEN-16",
                    ));
                }
            }
        }
    }
}

/// Whether `callee` names a function the program declares, and so no
/// operator, type or constant (FN-1).
fn names_function(program: &Program, callee: &SourceUse) -> bool {
    matches!(
        program.binding_of(callee.owner, callee.used),
        Some(Binding::Declarations { module, declarations })
            if declarations.iter().any(|&named| matches!(
                program.modules[*module].declarations[named].kind,
                DeclarationKind::Function(_) | DeclarationKind::Mesh | DeclarationKind::Dispatch | DeclarationKind::NativeFunction(_)
            ))
    )
}

/// GEN-13, GEN-16: whether `operand` is the name of a generic value
/// parameter, one of `generics`: a value, where a type is supplied.
fn names_value_parameter(
    program: &Program,
    generics: &[GenericParameter],
    operand: &SourceUse,
) -> bool {
    matches!(
        program.binding_of(operand.owner, operand.used),
        Some(Binding::Local { at, .. }) if generics.iter().any(|generic| {
            generic.at == *at && matches!(generic.kind, GenericKind::Value(_))
        })
    )
}

/// GEN-16 and UNIT-10: whether `operand`, an index written where a named
/// operator requirement supplies a type, is built on a name the program
/// binds. An index built on a name that nothing binds is already reported
/// where the name is read, `name.unknown`, and gives no basis for saying
/// the operand is a value. An index of any other shape is no name of the
/// program and stays a value.
fn indexes_a_bound_name(program: &Program, operand: &SourceUse) -> bool {
    operand
        .operand(Operand::Base)
        .is_some_and(|base| base.is_name() && program.binding_of(base.owner, base.used).is_some())
}

/// Why FMT-5 finds no conversion to text ([`Typer::text_converter`]).
pub(super) enum Unconverted {
    /// No one candidate of `convert` gives the text.
    NoCandidate,
    /// Which candidate does cannot be told.
    Untold,
}

/// A named operator requirement of a declaration (GEN-16): `add_(T, T)
/// -> T` requires that `add_` is callable with two values of `T`, and
/// that it gives a `T`.
struct Requirement {
    /// Its position among the constraint calls that hold wherever the
    /// declaration's `requires` does ([`required_calls`]).
    index: usize,
    /// The operator named.
    operator: OperatorRef,
    /// The types it is supplied with, in order.
    operands: Vec<Type>,
    /// The result its arrow states, when it has one.
    result: Option<Type>,
    /// The options it names (GEN-16h), and which candidates it asks for.
    asking: Asking,
}

impl Requirement {
    /// FN-17b, GEN-7b.4: a stated arrow must agree with the callback.
    /// Without one, states_callback already checked the public result.
    fn matches_callback_result(&self, result: Option<&Type>) -> bool {
        self.result.as_ref().is_none_or(|stated| {
            result.is_some_and(|expected| crate::declared::agree(expected, stated))
        })
    }
}

/// The requirement of the enclosing declaration that a call is
/// (GEN-7): see [`Typer::required`].
pub(super) struct Required {
    /// Its position among the declaration's requirements
    /// ([`Requirement::index`]).
    pub(super) index: usize,
    /// The result its arrow states, when it has one.
    pub(super) result: Option<Type>,
    /// The types it is supplied with, in the operator's order.
    pub(super) operands: Vec<Type>,
    /// Each argument's two positions, in written argument order.
    pub(super) places: Vec<RequiredPlace>,
}

/// Where one argument of a call that a requirement supplies goes.
#[derive(Clone)]
pub(super) struct RequiredPlace {
    /// Position among the requirement's ordinary operands (GEN-16).
    /// A configuration argument has no operand position (FN-18).
    pub(super) operand: Option<usize>,
    /// Index in the public signature, including configuration (FN-18).
    pub(super) parameter: usize,
}

/// GEN-16: whether `condition` cannot hold without a named operator
/// requirement.
fn names_operator(program: &Program, condition: &SourceUse) -> bool {
    let mut calls = Vec::new();
    required_calls(condition, &mut calls);
    calls
        .iter()
        .any(|call| named_operator(program, call).is_some())
}

/// The constraint calls of a condition that hold wherever the condition
/// does, including under a double negation (GEN-15, GEN-10h).
fn required_calls(node: &SourceUse, calls: &mut Vec<SourceUse>) {
    implied_terms(
        node,
        true,
        &|term| term.predicate() == Some(Predicate::Call),
        calls,
    );
}

/// The constraint calls that hold nowhere a condition does: each under a
/// `!` that is the condition itself or a side of its `&&` (GEN-15).
fn refused_calls(node: &SourceUse, calls: &mut Vec<SourceUse>) {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => calls.extend(
            node.operand(Operand::Sole)
                .map(|inner| inner.condition_term())
                .filter(|inner| inner.predicate() == Some(Predicate::Call)),
        ),
        Some(Predicate::And) => {
            for side in node.parts() {
                refused_calls(&side, calls);
            }
        }
        _ => {}
    }
}

/// A pack and key paired with the member types admitted for this trial.
type MemberChoices = ((Location, Constant), Vec<Type>);

/// A reflected member type stated by a positive requirement (GEN-17).
struct StatedPackMember {
    pack: Location,
    key: StatedPackKey,
    types: StatedMemberTypes,
}

enum StatedMemberTypes {
    Equal(Type),
    Alternatives(Vec<Type>),
}

impl StatedMemberTypes {
    fn values(&self) -> &[Type] {
        match self {
            Self::Equal(ty) => std::slice::from_ref(ty),
            Self::Alternatives(types) => types,
        }
    }
}

/// One declared key, or the key parameter of a universal requirement.
enum StatedPackKey {
    One(Constant),
    Every(Location),
}

/// The types a candidate's `requires` admits for every member of one of
/// its type packs: the set of `each arg in arg_keys(As) { As[arg] in
/// {...} }` (GEN-3, GEN-17). Each type may name the member's key, `arg`,
/// whose declaration is at `key`.
pub(super) struct EachMemberSet {
    /// The type pack the set constrains.
    pub(super) pack: Location,
    /// The declaration site of the pack whose keys the quantifier visits
    /// (GEN-10): the set holds of a member only under a key that pack has.
    pub(super) visited: Option<Location>,
    /// The quantified key, to be replaced by a member's own key.
    pub(super) key: Location,
    /// The types written in the set, as the candidate declares them.
    pub(super) types: Vec<Type>,
}

/// Each [`EachMemberSet`] a candidate's `requires` states, among the
/// terms that hold wherever the condition does.
pub(super) fn each_member_sets(
    program: &Program,
    module: usize,
    candidate: &Declaration,
) -> Vec<EachMemberSet> {
    let Some(condition) = candidate.written_condition(program) else {
        return Vec::new();
    };
    let declared_in = &program.modules[module];
    let file = declared_in.files[candidate.file].file;
    let written = |node: &SourceUse| {
        program
            .written_of(node.owner, node.used)
            .map(|entry| &entry.ty)
    };
    let mut terms = Vec::new();
    conjoined_terms(
        &condition,
        &|kind| kind.quantifier() == Some(CollectionMode::All),
        &mut terms,
    );
    let mut sets = Vec::new();
    for term in terms {
        // `each` itself is the first name, and the key the second.
        let Some(key) = term.quantifier_name() else {
            continue;
        };
        let key = Location::new(file, key.span);
        let (Some((view, visited)), Some(body)) = (
            term.iteration_domain().and_then(pack_view),
            term.iteration_body(),
        ) else {
            continue;
        };
        if view.bare_name() != Some("arg_keys") {
            continue;
        }
        let mut relations = Vec::new();
        conjoined_relations(&body, &mut relations);
        for relation in relations {
            if relation.predicate() != Some(Predicate::Membership) {
                continue;
            }
            let Some((member, set)) = relation.predicate_pair() else {
                continue;
            };
            if !set.constraint_set() {
                continue;
            }
            let Some(Type::PackMember {
                pack,
                key: member_key,
                ..
            }) = written(&member)
            else {
                continue;
            };
            if !matches!(member_key.value, ConstantValue::Parameter { at, .. } if at == key) {
                continue;
            }
            let Some(types) = set
                .parts()
                .map(|item| written(&item).cloned())
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            sets.push(EachMemberSet {
                pack: *pack,
                visited: match program.binding_of(visited.owner, visited.used) {
                    Some(Binding::Local { at, .. }) => Some(*at),
                    _ => None,
                },
                key,
                types,
            });
        }
    }
    sets
}

/// The relations of a condition that hold wherever the condition does
/// (GEN-15).
fn conjoined_relations(node: &SourceUse, relations: &mut Vec<SourceUse>) {
    conjoined_terms(node, &|kind| kind.relation(), relations);
}

/// Positive conjuncts implied by the condition. This supplies evidence
/// for admission only. GEN-3 bindings still require a written conjunction.
fn implied_terms(
    node: &SourceUse,
    positive: bool,
    take: &dyn Fn(&SourceUse) -> bool,
    terms: &mut Vec<SourceUse>,
) {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => {
            if let Some(inner) = node.operand(Operand::Sole) {
                implied_terms(&inner, !positive, take, terms);
            }
        }
        Some(Predicate::And | Predicate::Or)
            if (node.predicate() == Some(Predicate::And)) == positive =>
        {
            for side in node.parts() {
                implied_terms(&side, positive, take, terms);
            }
        }
        _ if positive && take(node) => terms.push(node.clone()),
        _ => {}
    }
}

/// Select terms only from the condition itself and the sides of `&&`.
pub(super) fn conjoined_terms(
    node: &SourceUse,
    take: &dyn Fn(&SourceUse) -> bool,
    terms: &mut Vec<SourceUse>,
) {
    let node = &node.condition_term();
    if take(node) {
        terms.push(node.clone());
    } else if node.predicate() == Some(Predicate::And) {
        for side in node.parts() {
            conjoined_terms(&side, take, terms);
        }
    }
}

/// The set of each requirement `name in {...}` in `node`: the relation
/// itself, the sides of an `&&`, and those in parentheses. Each must
/// hold, so the name is in every one of them.
pub(super) fn result_sets(
    program: &Program,
    node: &SourceUse,
    parameter: Location,
    sets: &mut Vec<SourceUse>,
) {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Membership | Predicate::Is | Predicate::Equal | Predicate::NotEqual) => {
            let Some((ref left, ref right)) = node.predicate_pair() else {
                return;
            };
            let named = left.named_type()
                && matches!(
                    program.binding_of(left.owner, left.used),
                    Some(Binding::Local { at, .. }) if *at == parameter
                )
                && right.constraint_set()
                && node.predicate() == Some(Predicate::Membership);
            if named {
                sets.push(right.clone());
            }
        }
        Some(Predicate::And) => {
            for side in node.parts() {
                result_sets(program, &side, parameter, sets);
            }
        }
        _ => {}
    }
}

/// GEN-3: whether `ty` is in one of `categories`. Only a nominal
/// declaration has a category, and a struct's is told by whether it is
/// abstract. An unresolved parameter can use facts stated by its own
/// declaration's requirement.
pub(super) fn category_holds(program: &Program, ty: &Type, categories: Categories) -> Option<bool> {
    if let Some(known) = Categories::of(program, ty) {
        return Some(known.is_some_and(|category| category.within(categories)));
    }
    let (at, subject) = match ty {
        Type::Parameter { at, .. } => (*at, CategorySubject::Parameter(*at)),
        Type::PackMember {
            pack,
            key,
            by_position,
            ..
        } => (
            *pack,
            CategorySubject::Member {
                pack: *pack,
                key,
                guaranteed: guaranteed_member(program, *pack, key, *by_position),
            },
        ),
        _ => return None,
    };
    for (index, module) in program.modules.iter().enumerate() {
        for (position, declaration) in module.declarations.iter().enumerate() {
            let Some((parameters, condition)) = required(program, (index, position)) else {
                continue;
            };
            if parameters.iter().any(|generic| generic.at == at) {
                let file = declaration.at.file;
                // A stated set within those asked holds; one apart from
                // them does not, and neither does one that excludes them.
                return category_facts(&condition, program, file, subject, true)
                    .into_iter()
                    .find_map(|(stated, positive)| {
                        if positive && stated.within(categories) {
                            Some(true)
                        } else if positive && stated.intersection(categories).is_empty()
                            || !positive && categories.within(stated)
                        {
                            Some(false)
                        } else {
                            None
                        }
                    });
            }
        }
    }
    None
}

/// The symbolic type whose declaration may state a category (GEN-3, GEN-17).
#[derive(Clone, Copy)]
enum CategorySubject<'a> {
    Parameter(Location),
    Member {
        pack: Location,
        key: &'a Constant,
        guaranteed: bool,
    },
}

/// GEN-7, GEN-10 and GEN-17a: only an existing member inherits universal facts.
/// A non-negative key must be below the pack's effective minimum; a negative
/// key counts from the end within that minimum when selected by position from
/// a tuple expansion (`by_position`) or from a pack declared by position.
fn guaranteed_member(program: &Program, pack: Location, key: &Constant, by_position: bool) -> bool {
    let ConstantValue::Int(position) = key.value else {
        return false;
    };
    let Some((minimum, _)) = pack_lengths(program, pack) else {
        return false;
    };
    if position >= 0 {
        u64::try_from(position).is_ok_and(|position| position < minimum)
    } else {
        (by_position || !super::pack_lengths::keyed_by_name(program, pack))
            && position.unsigned_abs() <= minimum
    }
}

/// Facts implied by a true clause: the subject is in one of a set of
/// categories (`true`), or in none of them (`false`). Conjunction collects
/// facts; a disjunction keeps what both alternatives say, so
/// `S in struct || S in abstract struct` states a struct of either kind
/// (GEN-3). Negation reverses these operations rather than turning a
/// non-struct into an enum.
fn category_facts(
    node: &SourceUse,
    program: &Program,
    file: FileId,
    subject: CategorySubject<'_>,
    positive: bool,
) -> Vec<(Categories, bool)> {
    let node = &node.condition_term();
    match node.predicate() {
        Some(Predicate::Not) => node.operand(Operand::Sole).map_or_else(Vec::new, |inner| {
            category_facts(&inner, program, file, subject, !positive)
        }),
        Some(Predicate::And | Predicate::Or) => {
            let Some((left, right)) = node.predicate_pair() else {
                return Vec::new();
            };
            let mut left = category_facts(&left, program, file, subject, positive);
            let right = category_facts(&right, program, file, subject, positive);
            if (node.predicate() == Some(Predicate::And)) == positive {
                left.extend(right);
                return left;
            }
            // Either side holds: in one of A or in one of B is in one of
            // both sets; in none of A or in none of B is in none of what
            // they share.
            let mut either = Vec::new();
            for &(stated, inside) in &left {
                for &(other, also) in &right {
                    let fact = match (inside, also) {
                        (true, true) => (stated.union(other), true),
                        (false, false) if !stated.intersection(other).is_empty() => {
                            (stated.intersection(other), false)
                        }
                        _ => continue,
                    };
                    if !either.contains(&fact) {
                        either.push(fact);
                    }
                }
            }
            either
        }
        None if positive && node.quantifier() == Some(CollectionMode::All) => {
            let at = match subject {
                CategorySubject::Parameter(at)
                | CategorySubject::Member {
                    pack: at,
                    guaranteed: true,
                    ..
                } => at,
                CategorySubject::Member {
                    guaranteed: false, ..
                } => return Vec::new(),
            };
            let (Some(view), Some(body)) = (node.iteration_domain(), node.iteration_body()) else {
                return Vec::new();
            };
            let names_subject = |name: &SourceUse| {
                matches!(
                    program.binding_of(name.owner, name.used),
                    Some(Binding::Local { at: declared, .. }) if *declared == at
                )
            };
            // GEN-10: over a type that is no struct an `each` over
            // `field_types(S)` does not hold, so where it must hold `S`
            // is a struct, abstract or not.
            if let Some((_, name)) = field_view(view.clone()) {
                return if names_subject(&name) {
                    vec![(Categories::ANY_STRUCT, true)]
                } else {
                    Vec::new()
                };
            }
            let Some((view, name)) = pack_view(view) else {
                return Vec::new();
            };
            if view.bare_name() != Some("types") || !names_subject(&name) {
                return Vec::new();
            }
            let Some(bound) = node.quantifier_name() else {
                return Vec::new();
            };
            category_facts(
                &body,
                program,
                file,
                CategorySubject::Parameter(Location::new(file, bound.span)),
                true,
            )
        }
        Some(relation @ (Predicate::Membership | Predicate::Is)) => {
            let Some((left, right)) = node.predicate_pair() else {
                return Vec::new();
            };
            // GEN-3e: what is an S is a struct of either kind where S is
            // abstract, and otherwise S itself. What is none is anything.
            let stated = if relation == Predicate::Is {
                let right = right.ungrouped();
                let parent = program.written_of(right.owner, right.used);
                match parent.and_then(|parent| Categories::of(program, &parent.ty)) {
                    Some(Some(Categories::ABSTRACT_STRUCT)) if positive => Categories::ANY_STRUCT,
                    Some(Some(category)) if positive => category,
                    _ => return Vec::new(),
                }
            } else if right.category_operand() {
                Categories::written(&right)
            } else {
                return Vec::new();
            };
            let matches = match subject {
                CategorySubject::Parameter(at) => matches!(
                    program.binding_of(left.owner, left.used),
                    Some(Binding::Local { at: declared, .. }) if *declared == at
                ),
                // GEN-17: a category asserted for one reflected key is
                // evidence only for that member.
                CategorySubject::Member { pack, key, .. } => program
                    .written_of(left.owner, left.used)
                    .is_some_and(|written| {
                        matches!(
                            &written.ty,
                            Type::PackMember { pack: written_pack, key: member_key, .. }
                                if *written_pack == pack
                                    && member_key.value.same(&key.value) == Some(true)
                        )
                    }),
            };
            if !matches {
                return Vec::new();
            }
            vec![(stated, positive)]
        }
        _ => Vec::new(),
    }
}

/// Compares two operands as constants, given what the generic parameters
/// and the names a quantifier binds stand for (GEN-3, GEN-10).
pub(super) type EqualOperands<'a> =
    dyn Fn(&SourceUse, &SourceUse, &[(Location, &Argument)]) -> Option<bool> + 'a;

/// What a candidate's condition is checked against at a call.
pub(super) struct Condition<'c> {
    /// Declaration identities used to prove category facts of symbolic types.
    pub(super) program: &'c Program,
    /// The value an option has at the call: what the call gives it, or
    /// its default. `None` when it is no constant this pass reads.
    pub(super) value_of: &'c dyn Fn(&str) -> Option<ConstantValue>,
    /// GEN-7b: the parts of the condition that the declaration around the
    /// call states too, which hold for every generic argument it admits.
    pub(super) stated: &'c [crate::body::Site],
    /// What a constant the condition compares the option named with
    /// comes to, as a value of the option's type (`crate::constant`).
    /// `None` when it is no constant this pass reads.
    pub(super) constant: &'c dyn Fn(&SourceUse, &str) -> Option<ConstantValue>,
    /// Whether two operands are equal constants, computed ones included,
    /// with the call's values and a quantifier's keys in place. `None`
    /// where that is not told.
    pub(super) equal: &'c EqualOperands<'c>,
    /// What a generic parameter of the candidate stands for at the
    /// call. `None` for a name that is no generic parameter of it.
    pub(super) type_of: &'c dyn Fn(&str) -> Option<Type>,
    /// The type a value parameter named so is declared with, `const N:
    /// list<i64>`, whatever value it is given (GEN-13b). `None` for one
    /// written without a type, and for one whose type is not known.
    pub(super) declared: &'c dyn Fn(&str) -> Option<Type>,
    /// What a type written in the condition means, the candidate's
    /// generic parameters in place. `None` for what is no type, or is
    /// not known.
    pub(super) annotation: &'c dyn Fn(&SourceUse) -> Option<Type>,
    /// Whether a named operator requirement written in the condition
    /// holds at the call (GEN-16). `None` when it cannot be told.
    pub(super) callable: &'c dyn Fn(&SourceUse) -> Option<bool>,
    /// The type an operand means, which may name a generic parameter of the
    /// caller: what the caller's `requires` states of it answers a category
    /// and a parent (GEN-3b, GEN-3e).
    pub(super) caller_type: &'c dyn Fn(&SourceUse) -> Option<Type>,
    /// Set where a comparison is not told because a value it compares
    /// is one this compiler does not work out: a constant held by its
    /// name, or one not worked out. Such a constant is not taken as
    /// known, so a `requires` not told for it is not taken to hold.
    pub(super) unvalued: &'c std::cell::Cell<Option<Unvalued>>,
    /// Whether an alternative that names `strip_null(T)` of an unsupplied
    /// T leaves its set untold. A call leaves it out of the set
    /// (GEN-3); a declaration judged with its other parameters open may
    /// yet admit it (GEN-3b, condition 5).
    pub(super) open_alternatives: bool,
}

impl Unvalued {
    /// ERR-9: a failed option can belong to an unguarded candidate.
    fn failed_option(at: Location) -> Diagnostic {
        error(
            Category::Type,
            codes::CONSTANT_FAILURE,
            at,
            "evaluating an option in the requirement fails for these arguments".to_string(),
            "ERR-9",
        )
    }

    /// ERR-9, GEN-8c: a known failure precedes candidate admission.
    fn report(
        self,
        program: &Program,
        callee: (usize, usize),
        at: Location,
        condition: &SourceUse,
    ) -> Diagnostic {
        if self == Self::FailedOption {
            Self::failed_option(at)
                .with_related(condition.at(), "the requirement that gives the option")
        } else {
            untold(program, callee, at, condition)
        }
    }
}

impl Condition<'_> {
    fn note_unvalued(&self, why: Unvalued) {
        self.unvalued.set(self.unvalued.get().max(Some(why)));
    }
}

/// GEN-3: [`strip_null`], or with `keep` [`strip_null_where_resolved`]. A
/// `?` within a part of T is untouched: `strip_null(list<i64?>)` is
/// `list<i64?>`.
fn without_strip_null(ty: Type, keep: bool) -> Option<Type> {
    // The common case, a type that names no `strip_null`, is returned
    // whole. The rebuild below then runs only on a type written in a
    // `requires`, whose nesting the parser bounds; it calls itself for
    // parts, so a type grown deep by instances is not walked here.
    if !ty.any_part(&|part| matches!(part, Type::StripNull(_)), &|_| false) {
        return Some(ty);
    }
    let part = |ty: Type| without_strip_null(ty, keep).map(Box::new);
    match ty {
        Type::StripNull(inner) => {
            let inner = without_strip_null(*inner, keep)?;
            let resolved = !inner.any_part(
                &|part| {
                    matches!(
                        part,
                        Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown
                    )
                },
                &|_| false,
            );
            if resolved {
                Some(match inner {
                    Type::Nullable(payload) => *payload,
                    other => other,
                })
            } else {
                keep.then(|| Type::StripNull(Box::new(inner)))
            }
        }
        Type::Named {
            name,
            module,
            declaration,
            kind,
            arguments,
        } => Some(Type::Named {
            name,
            module,
            declaration,
            kind,
            arguments: arguments
                .into_iter()
                .map(|argument| match argument {
                    Argument::Type(ty) => without_strip_null(ty, keep).map(Argument::Type),
                    argument => Some(argument),
                })
                .collect::<Option<Vec<_>>>()?,
        }),
        Type::Tuple(elements) => Some(Type::Tuple(
            elements
                .into_iter()
                .map(|ty| without_strip_null(ty, keep))
                .collect::<Option<Vec<_>>>()?,
        )),
        Type::List { element, size } => Some(Type::List {
            element: part(*element)?,
            size,
        }),
        Type::Set(inner) => Some(Type::Set(part(*inner)?)),
        Type::Expansion { pack, pattern } => Some(Type::Expansion {
            pack,
            pattern: part(*pattern)?,
        }),
        Type::Endpoint(inner) => Some(Type::Endpoint(part(*inner)?)),
        // TYPE-9: formed again with what its payload now is, so that
        // `atomic<strip_null(bool?)>` is a `bool`, as `atomic<bool>` is.
        Type::Atomic(inner) => Some(Type::atomic(*part(*inner)?)),
        // TYPE-16a: a resolved scalar is its own delta.
        Type::Delta(inner) => Some(Type::delta(*part(*inner)?)),
        Type::Nullable(inner) => Some(Type::Nullable(part(*inner)?)),
        Type::Dict { key, value } => Some(Type::Dict {
            key: part(*key)?,
            value: part(*value)?,
        }),
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => Some(Type::RollingWindow {
            value: part(*value)?,
            maximum,
            minimum,
        }),
        Type::Result { value, error } => Some(Type::Result {
            value: part(*value)?,
            error: part(*error)?,
        }),
        Type::Function(function) => Some(Type::Function(Box::new(crate::types::FunctionType {
            value: function.value,
            parameters: function
                .parameters
                .into_iter()
                .map(|parameter| {
                    let ty = match parameter {
                        crate::types::FunctionParameter::Fixed { name, ty } => {
                            crate::types::FunctionParameter::Fixed {
                                name,
                                ty: without_strip_null(ty, keep)?,
                            }
                        }
                        other => other,
                    };
                    Some(ty)
                })
                .collect::<Option<Vec<_>>>()?,
            named_pack: function.named_pack,
            // GEN-3: an unresolved T in the result supplies no type
            // for the whole form, as it does in a parameter's type.
            result: match function.result {
                Some(result) => Some(without_strip_null(result, keep)?),
                None => None,
            },
            result_admits_none: function.result_admits_none,
            reference: function.reference,
        }))),
        other => Some(other),
    }
}

/// [`same_type`] of two types a condition compares, noting in `of` where
/// it is not told for a constant in either that is not worked out:
/// `FBox<C>` beside `FBox<2.0>`, `C` computed by a call.
fn typed_alike(left: &Type, right: &Type, of: &Condition) -> Option<bool> {
    // ERR-9's unknown type agrees with any type for recovery. That
    // agreement cannot prove a requirement; a known mismatch still can.
    let told = match same_type(left, right) {
        Some(true) if !whole(left) || !whole(right) => None,
        answer => answer,
    };
    let unworked_in = |ty: &Type| ty.any_part(&|_| false, &|constant| unworked(&constant.value));
    if told.is_none() && (unworked_in(left) || unworked_in(right)) {
        of.note_unvalued(Unvalued::Constant);
    }
    told
}

/// The generic parameters of a function or a struct that states a
/// `requires`, and the condition it states. `None` for one that states
/// none.
fn required(
    program: &Program,
    (module, declaration): (usize, usize),
) -> Option<(&[GenericParameter], SourceUse)> {
    let declared_in = &program.modules[module];
    let parameters: &[GenericParameter] = match declared_in.details.get(declaration)? {
        Detail::Callable(signature) => &signature.generics,
        Detail::Struct(read) => &read.generics,
        _ => return None,
    };
    let declared = &declared_in.declarations[declaration];
    Some((parameters, declared.written_condition(program)?))
}

/// An option of a candidate, by its name, with its type and the value a
/// call gives it, a default included (GEN-6).
pub(super) type CandidateOption = (String, Type, ConstantValue);

/// GEN-15b, GEN-16f: inputs to a guard that may need another reading
/// if its candidate ties after ranking.
pub(super) struct GuardFacts {
    /// GEN-18 answers from the static callbacks.
    pub(super) laws: Vec<(crate::body::Site, Option<bool>)>,
    /// GEN-7c parts supplied by the caller's requirements.
    pub(super) stated: Vec<crate::body::Site>,
    /// GEN-6 option values, including defaults.
    pub(super) options: Vec<CandidateOption>,
}

type QuantifiedCall<'a> =
    dyn Fn(&SourceUse, &RequirementType<'_>, &[PackEntry]) -> Option<bool> + 'a;

/// What the place a `requires` is tested at says of it, beyond the
/// generic arguments ([`requires_holds`]).
struct Told<'t> {
    /// GEN-7c: the parts of the condition the caller states too.
    stated: &'t [crate::body::Site],
    /// GEN-7c: the stated type of each forwarded value by callee slot.
    value_types: &'t [(usize, Type)],
    /// GEN-7c: whether the proof used any of those types.
    used_value_type: Option<&'t Cell<bool>>,
    /// The options of a candidate that are no generic parameters of it,
    /// each with its type and the value the call gives it (GEN-6).
    options: &'t [CandidateOption],
    /// What a constant written in the condition comes to as a value of
    /// the type given (`crate::constant`), read where the declaration
    /// is written. `None` where it is no constant read so.
    constant: &'t dyn Fn(&SourceUse, Option<&Type>) -> Option<ConstantValue>,
    /// See [`Condition::equal`], given every generic argument.
    equal: &'t EqualOperands<'t>,
    /// Whether a named operator requirement holds (GEN-16). `None`
    /// when it cannot be told.
    callable: &'t dyn Fn(&SourceUse) -> Option<bool>,
    /// Read a requirement using this iteration's bound type or key.
    quantified: &'t QuantifiedCall<'t>,
    /// See [`Condition::unvalued`].
    unvalued: &'t std::cell::Cell<Option<Unvalued>>,
    /// See [`Condition::open_alternatives`].
    open_alternatives: bool,
    /// The types each pack parameter takes at the call (GEN-10).
    type_packs: &'t [hir::TypePackArgument],
    /// See [`PackScope::caller_pack`].
    caller_pack: &'t CallerPack<'t>,
    /// A failed pack member lookup while judging this condition.
    member_fault: Option<&'t std::cell::RefCell<Option<super::dependent_packs::MemberFault>>>,
    /// A nested admission fault whose answer the current subtree still needs.
    nested_member: Option<&'t Cell<Option<Unjudged>>>,
}

/// GEN-6: what the operator's condition says of the types and values
/// bound by the candidate's declared parameters. Callability requirements
/// and options the declaration leaves open still need call-site facts.
pub(super) fn declared_requirement(
    scope: &Scope,
    operator: (usize, usize),
    arguments: &[Argument],
) -> Option<bool> {
    let (_, condition) = required(scope.program, operator)?;
    declared_condition(scope, operator, arguments, &condition)
}

/// [`declared_requirement`] of `condition` alone, a part of the `requires` of
/// the declaration `owner`.
pub(super) fn declared_condition(
    scope: &Scope,
    owner: (usize, usize),
    arguments: &[Argument],
    condition: &SourceUse,
) -> Option<bool> {
    requires_holds(
        scope.program,
        owner,
        arguments,
        condition,
        &Told {
            stated: &[],
            value_types: &[],
            used_value_type: None,
            options: &[],
            constant: &|node, ty| crate::constant::read((node.owner, node.used), ty, scope).ok(),
            equal: &|left, right, given| {
                let scope = Scope {
                    arguments: given,
                    ..*scope
                };
                crate::constant::equal((left.owner, left.used), (right.owner, right.used), &scope)
            },
            callable: &|_| None,
            quantified: &|_, _, _| None,
            unvalued: &std::cell::Cell::new(None),
            open_alternatives: true,
            type_packs: &[],
            caller_pack: &|_| StatedPack::default(),
            member_fault: None,
            nested_member: None,
        },
    )
}

/// Locates `(module_index, declaration_index)` for `target` in `program`.
fn declaration_index(program: &Program, target: &Declaration) -> Option<(usize, usize)> {
    program.modules.iter().enumerate().find_map(|(m, unit)| {
        unit.declarations
            .iter()
            .position(|d: &Declaration| {
                std::ptr::eq(d, target) || (d.at == target.at && d.name == target.name)
            })
            .map(|d| (m, d))
    })
}

/// Whether `condition`, the `requires` of `declaration` of `module`,
/// holds with `generics` for the declaration's generic parameters
/// (GEN-3). `None` when it cannot be told: a generic argument is not
/// known, or names a generic parameter of the declaration it is
/// written in, which is no one type.
fn requires_holds(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    condition: &SourceUse,
    place: &Told,
) -> Option<bool> {
    let (parameters, _) = required(program, (module, declaration))?;
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    // GEN-10d: a struct's application writes its pack's types among the
    // other arguments.
    let slotted = match declared_in.details.get(declaration) {
        Some(Detail::Struct(read)) => read.slotted(generics),
        _ => Cow::Borrowed(generics),
    };
    let generics = slotted.as_ref();
    // The generic value parameter of the declaration named `name`, by
    // its position.
    let option = |name: &str| {
        parameters.iter().position(|generic| {
            matches!(generic.kind, GenericKind::Value(_)) && generic.name == name
        })
    };
    // GEN-3: the value it has is the constant the generic arguments give
    // it, a default included.
    let given = |name: &str| place.options.iter().find(|(option, _, _)| option == name);
    let value_of = |name: &str| -> Option<ConstantValue> {
        if let Some((_, _, value)) = given(name) {
            return Some(value.clone());
        }
        match generics.get(option(name)?)? {
            Argument::Constant(constant) => Some(constant.value.clone()),
            Argument::Type(_) | Argument::NoResult => None,
        }
    };
    let own: Vec<Location> = parameters.iter().map(|generic| generic.at).collect();
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(generics).collect();
    let value_type = |query: &SourceUse| {
        let parameter = queried_parameter(program, query)?;
        let index = parameters
            .iter()
            .position(|generic| generic.at == parameter)?;
        let ty = place
            .value_types
            .iter()
            .find_map(|(slot, ty)| (*slot == index).then(|| (*ty).clone()))?;
        if let Some(used) = place.used_value_type {
            used.set(true);
        }
        Some(ty)
    };
    // A type of the caller's is no one type here ([`identity`]).
    let told = |ty: Type| (whole(&ty) && !names_parameter(&ty)).then_some(ty);
    let type_of = |name: &str| -> Option<Type> {
        let index = parameters.iter().position(|generic| generic.name == name)?;
        match generics.get(index)? {
            Argument::Type(ty) => told(ty.clone()),
            Argument::Constant(_) | Argument::NoResult => None,
        }
    };
    let file = declared_in.files[declared.file].file;
    let pack = |view: &SourceUse, pack: &SourceUse| -> Option<&hir::TypePackArgument> {
        // `types` here is the language's pack view. A resolved name
        // belongs to a different declaration.
        if program.binding_of(view.owner, view.used).is_some() {
            return None;
        }
        let Binding::Local { at, .. } = program.binding_of(pack.owner, pack.used)? else {
            return None;
        };
        let parameter = parameters.iter().position(|generic| generic.at == *at)?;
        // GEN-17: a pack the caller's own pack completes is known once the
        // caller is: what it says of this pack is unknown, and the rest of
        // the condition is still tested.
        place
            .type_packs
            .iter()
            .find(|pack| pack.parameter == parameter)
            .filter(|pack| pack.forwarded_from.is_none() || pack.holds_its_source())
    };
    let takes_names = |pack: &hir::TypePackArgument| {
        let Some(Detail::Callable(signature)) = declared_in.details.get(declaration) else {
            return false;
        };
        pack_keys::takes_names(signature, parameters[pack.parameter].at)
    };
    let pack_types = super::dependent_packs::PackTypes::new(parameters, place.type_packs);
    let projected = |node: &SourceUse, keys: &[ConstraintKey<'_>]| -> Option<Type> {
        let read = program.written_of(node.owner, node.used)?;
        // GEN-10b, GEN-15a: inside a quantifier, keep a bare value
        // parameter on the constant comparison path. Its written name
        // alone is not a symbolic type.
        if !keys.is_empty()
            && let Type::Parameter { at, .. } = &read.ty
            && parameters
                .iter()
                .any(|generic| generic.at == *at && matches!(generic.kind, GenericKind::Value(_)))
        {
            return None;
        }
        let mut map = map.clone();
        map.extend(keys.iter().map(|key| (key.at, &key.argument)));
        // GEN-10: tuple operands expand captures even without an indexed
        // PackMember; a pack's ordinary generic slot is deliberately unknown.
        match pack_types.project(&read.ty, &map) {
            Ok(ty) => Some(ty),
            Err(fault) => {
                if let Some(target) = place.member_fault {
                    target.borrow_mut().get_or_insert(fault);
                }
                None
            }
        }
    };
    // GEN-10: a known outer shape can rule out a quantified entry
    // without resolving every nested generic. same_type keeps a
    // possible match unknown; this check never contributes a binding.
    let keyed_type = |node: &SourceUse, keys: &[ConstraintKey<'_>]| {
        // GEN-3d: an unresolved strip_null(T) supplies no concrete type.
        let ty = strip_null(projected(node, keys)?)?;
        if keys.is_empty() {
            told(placed(ty, &own))
        } else {
            Some(ty)
        }
    };
    let symbolic = |node: &SourceUse, keys: &[ConstraintKey<'_>]| {
        let read = &program.written_of(node.owner, node.used)?.ty;
        // GEN-3d, GEN-7c: keep strip_null(U) when the caller supplies U,
        // including through a pack member selected by a quantifier's key.
        identity::supplied(read, parameters, (generics, place.type_packs))
            .then(|| projected(node, keys))?
            .and_then(|ty| without_strip_null(ty, true))
            .filter(identity::symbolic)
    };
    let written = |node: &SourceUse| keyed_type(node, &[]);
    let named = |name: &SourceUse| named_subject(program, name);
    let callable = |call: &SourceUse, keys: &[ConstraintKey<'_>]| {
        // GEN-10, GEN-16: a pack expands in `Packed<E, ...Ts, A>` too.
        let written = |operand: &SourceUse| {
            let ty = placed(keyed_type(operand, keys)?, &own);
            (whole(&ty) && !names_parameter(&ty)).then_some(ty)
        };
        let entries: Vec<PackEntry> = keys.iter().filter_map(|key| key.entry.clone()).collect();
        (place.quantified)(call, &written, &entries)
    };
    // A constant the condition compares an option with is a value of
    // the option's type (EXPR-5), its generic parameters in place.
    let constant = |node: &SourceUse, name: &str| -> Option<ConstantValue> {
        if let Some((_, ty, _)) = given(name) {
            return (place.constant)(node, Some(ty));
        }
        let ty = match &parameters[option(name)?].kind {
            GenericKind::Value(ty) => placed(substitute_within(ty, &map), &own),
            _ => return None,
        };
        (place.constant)(node, Some(&ty))
    };
    let equal = |left: &SourceUse, right: &SourceUse, keys: &[(Location, &Argument)]| {
        (place.equal)(left, right, &[map.as_slice(), keys].concat())
    };
    let caller_type = |node: &SourceUse| {
        (node.named_type())
            .then(|| node.name())
            .flatten()
            .and_then(|name| {
                parameters
                    .iter()
                    .position(|generic| generic.name == name.text.as_ref())
            })
            .and_then(|index| generics.get(index))
            .and_then(|argument| match argument {
                Argument::Type(ty) => Some(ty.clone()),
                Argument::Constant(_) | Argument::NoResult => None,
            })
            .or_else(|| {
                let read = program.written_of(node.owner, node.used)?;
                pack_types.project(&read.ty, &map).ok()
            })
    };
    // GEN-7c: a few forms are read by every instance. Any other condition is
    // read below, all of it.
    let packs = (pack_types.bindings(), &pack as &_);
    if let Some(held) = listed_keys::listed(program, condition, place.stated, packs, &map) {
        return held;
    }
    holds_with_packs(
        condition,
        &Condition {
            program,
            stated: &[],
            value_of: &value_of,
            constant: &constant,
            equal: &equal,
            type_of: &type_of,
            declared: &|name| match given(name) {
                Some((_, ty, _)) => told(ty.clone()),
                None => declared_value_type(program, &parameters[option(name)?], &map),
            },
            annotation: &written,
            callable: place.callable,
            caller_type: &caller_type,
            unvalued: place.unvalued,
            open_alternatives: place.open_alternatives,
        },
        Some(&PackScope {
            file,
            pack: &pack,
            annotation: &keyed_type,
            symbolic: &symbolic,
            stated: place.stated,
            callable: &callable,
            constant: place.constant,
            caller_pack: place.caller_pack,
            takes_names: &takes_names,
            named: &named,
            value_type: &value_type,
            nested_member: place.nested_member,
        }),
        &[],
    )
}

/// What a requirement's GEN-18 predicate, by its site, says of the
/// function a call gives: `None` where that is not known.
pub(super) type LawAnswer = (crate::body::Site, Option<bool>);

/// The laws of parameters that a call binds no function to, which have
/// either answer there (GEN-18, FN-8d).
struct LawSearch<'s, 'a> {
    /// The call.
    at: Location,
    callee: (usize, usize),
    generics: &'s [Argument],
    type_packs: &'s [hir::TypePackArgument],
    /// The sites of each law asked both plainly and under a `!`: it has one
    /// answer at all of them.
    both_ways: Vec<Vec<crate::body::Site>>,
    /// Judges the call with these answers, and reports it where refused.
    judge: &'s dyn Fn(&mut Typer<'a>, &[LawAnswer]),
    /// The first answers that leave the condition open and that the body's
    /// own `requires` does not settle.
    open: Option<Vec<LawAnswer>>,
}

/// What [`Typer::answer_laws`] comes to.
enum LawsFound {
    /// The call is met with these answers.
    Met(Vec<LawAnswer>),
    /// It is met with none, for the choices made of these laws.
    Unmet(BTreeSet<usize>),
}

/// `laws` with what is `chosen` for the laws asked at `sites`, in their order.
fn answered(
    laws: &[LawAnswer],
    sites: &[Vec<crate::body::Site>],
    chosen: &[Option<bool>],
) -> Vec<LawAnswer> {
    let mut laws = laws.to_vec();
    for (sites, choice) in sites.iter().zip(chosen) {
        for (_, answer) in laws.iter_mut().filter(|(site, _)| sites.contains(site)) {
            *answer = choice.or(*answer);
        }
    }
    laws
}

/// GEN-7c.2: no proof when the search cannot cover the admitted choices.
pub(super) const TRIAL_LIMIT: &str =
    "the analyser's limit on combinations of stated requirements was reached";

/// Why a condition is not told for want of a law (GEN-18b).
const LAW_UNKNOWN: &str = "the function's declared law is not known for this call";

/// Whether a law the condition asks is not known for the function given.
fn law_unknown(laws: &[LawAnswer]) -> bool {
    laws.iter().any(|(_, answer)| answer.is_none())
}

/// GEN-18 conditions 2 to 4, FN-19b condition 4: the rejection of `call`, in
/// the body of an instance that `functions` were given to, where it calls one
/// of them with a function whose law its `requires` asks and does not hold.
/// The body that names its parameter `f` knows nothing of that `requires`
/// (FN-17e), so `f(plus, ...args)` is judged where `f` is known.
pub(super) fn given_law_unmet(
    program: &Program,
    call: &Expr,
    functions: &[(usize, Callee)],
    test_candidates: Option<crate::TestCandidateScope>,
) -> Option<Diagnostic> {
    let ExprKind::Call {
        callee:
            Callee::Function {
                module,
                declaration,
                generics,
                type_packs,
                ..
            },
        arguments,
        ..
    } = &call.kind
    else {
        return None;
    };
    let target = (*module, *declaration);
    let unit = &program.modules[target.0];
    let item = &unit.declarations[target.1];
    let given = functions
        .iter()
        .any(|(_, function)| function.declaration() == Some(target));
    if !given || item.requirement(program).is_none() {
        return None;
    }
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    let (written, applications) = super::tables(unit);
    let selecting = RefCell::new(Vec::new());
    let found = super::Tables {
        annotations: &written,
        applications: &applications,
        selecting: &selecting,
    };
    let env =
        super::Env::new(program, unit, item, &empty, found).with_test_candidates(test_candidates);
    // What the reading itself reports has been told where `f` was given.
    let mut unread = Diagnostics::new();
    let mut typer = Typer::from_env(env, found.selecting, &mut unread);
    let laws = typer.function_laws(target, arguments);
    if laws.is_empty() {
        return None;
    }
    let (condition, held, _) =
        typer.requires_told_with_laws(target, generics, type_packs, None, &laws)?;
    (held == Some(false)).then(|| unmet(program, target, call.at, &condition))
}

/// The rejection of a call of a function, or an application of a
/// struct, at `at`, whose `requires`, `condition`, does not hold
/// (GEN-3).
fn unmet(
    program: &Program,
    (module, declaration): (usize, usize),
    at: Location,
    condition: &SourceUse,
) -> hgl_diagnostics::Diagnostic {
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    let what = match declared.kind {
        DeclarationKind::Struct => "application",
        _ => "call",
    };
    unmet_at(program, (module, declaration), at, condition, what, "GEN-3")
}

/// Build a false-requirement diagnostic for a call, application, or request.
pub(super) fn unmet_at(
    program: &Program,
    (module, declaration): (usize, usize),
    at: Location,
    condition: &SourceUse,
    what: &str,
    rule: &'static str,
) -> hgl_diagnostics::Diagnostic {
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    error(
        Category::Constraint,
        codes::REQUIRES_UNMET,
        at,
        format!(
            "the `requires` of `{}` does not hold for this {what}",
            declared.name
        ),
        rule,
    )
    .with_related(
        Location::new(declared_in.files[declared.file].file, condition.span()),
        "the condition that does not hold",
    )
}

/// The rejection of a call of a function, or an application of a
/// struct, at `at`, whose `requires`, `condition`, is not told for a
/// constant this compiler does not work out: such a constant is not
/// taken as known (UNIT-13), so the `requires` is not taken to hold
/// (GEN-3).
fn untold(
    program: &Program,
    (module, declaration): (usize, usize),
    at: Location,
    condition: &SourceUse,
) -> hgl_diagnostics::Diagnostic {
    untold_with_reason(
        program,
        (module, declaration),
        at,
        condition,
        "this compiler does not work out a constant it compares",
    )
}

/// True where `condition` has been rejected where it is written, as one
/// that reads a parameter is (GEN-3): a call it is then not told for is
/// not reported beside it (ERR-9).
pub(super) fn rejected_where_written(diagnostics: &Diagnostics, condition: &SourceUse) -> bool {
    let written = condition.at();
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.severity == Severity::Error
            && earlier.primary.file == written.file
            && written.span.start <= earlier.primary.span.start
            && earlier.primary.span.end <= written.span.end
    })
}

/// Whether a `requires` of `callee` not told for `generics` is one this
/// compiler cannot judge: every argument is known. Where a struct's
/// arguments do not say what its type pack holds, the application has
/// another fault, or is read again once they do (GEN-3, GEN-10).
fn judgeable(program: &Program, callee: (usize, usize), generics: &[Argument]) -> bool {
    all_known(generics)
        && (packed_struct(program, callee).is_none()
            || applied_packs(program, callee, generics).is_some())
}

/// The rejection of a call or an application whose generic arguments are
/// all known and whose `requires` is still not told: a condition this
/// compiler does not judge is not taken to hold (GEN-3).
fn unjudged(
    program: &Program,
    callee: (usize, usize),
    at: Location,
    condition: &SourceUse,
) -> hgl_diagnostics::Diagnostic {
    untold_with_reason(
        program,
        callee,
        at,
        condition,
        "this compiler cannot judge the condition for these generic arguments",
    )
}

/// A condition that cannot be judged has the diagnostic of an unmet
/// requirement and says why this compiler cannot tell whether it holds.
pub(super) fn untold_with_reason(
    program: &Program,
    (module, declaration): (usize, usize),
    at: Location,
    condition: &SourceUse,
    reason: &str,
) -> hgl_diagnostics::Diagnostic {
    let declared_in = &program.modules[module];
    let declared = &declared_in.declarations[declaration];
    let what = match declared.kind {
        DeclarationKind::Struct => "application",
        _ => "call",
    };
    error(
        Category::Constraint,
        codes::REQUIRES_UNMET,
        at,
        format!(
            "the `requires` of `{}` is not known to hold for this {what}: {reason}",
            declared.name
        ),
        "GEN-3",
    )
    .with_related(
        Location::new(declared_in.files[declared.file].file, condition.span()),
        "the condition that is not told",
    )
}

/// Every struct a type applies, at any depth, with the generic
/// arguments it gives it: none for a struct that takes none.
fn struct_applications(ty: &Type, found: &mut Vec<((usize, usize), Vec<Argument>)>) {
    match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            kind,
            ..
        } => {
            if *kind == NamedKind::Struct {
                found.push(((*module, *declaration), arguments.clone()));
            }
            for argument in arguments {
                if let Argument::Type(argument) = argument {
                    struct_applications(argument, found);
                }
            }
        }
        Type::Tuple(elements) => elements
            .iter()
            .for_each(|element| struct_applications(element, found)),
        Type::List { element, .. } => struct_applications(element, found),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. } => struct_applications(inner, found),
        Type::Dict { key, value } => {
            struct_applications(key, found);
            struct_applications(value, found);
        }
        Type::RollingWindow { value, .. } => struct_applications(value, found),
        Type::Result { value, error } => {
            struct_applications(value, found);
            struct_applications(error, found);
        }
        Type::Function(function) => function
            .types()
            .for_each(|ty| struct_applications(ty, found)),
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => {}
    }
}

/// Whether a candidate's condition holds at a call. `None` when it
/// cannot be told: the condition is of a form this pass does not read,
/// an option's value is no constant, or a type in it is not known.
///
/// GEN-6: a candidate compares "the option with constants: `requires
/// zero == .error`, `requires zero in {.ieee, .nan}`". GEN-3: a
/// condition "may use type/category membership, equalities": of a
/// generic parameter, `T == i64` or `T in {i64, f64}`. GEN-15:
/// "negation binds before conjunction, which binds before disjunction".
pub(super) fn holds(node: &SourceUse, of: &Condition) -> Option<bool> {
    holds_with_packs(node, of, None, &[])
}

/// A compile-time key bound by a GEN-17 quantifier.
#[derive(Clone)]
struct ConstraintKey<'a> {
    name: &'a str,
    at: Location,
    argument: Argument,
    /// GEN-10: the pack entry the name is bound to on a pass over `types(Ps)`.
    entry: Option<PackEntry>,
    /// Whether this pass uses a concrete pack key.
    exact: bool,
}

impl ConstraintKey<'_> {
    fn value(&self) -> Option<&ConstantValue> {
        match &self.argument {
            Argument::Constant(constant) => Some(&constant.value),
            Argument::Type(_) | Argument::NoResult => None,
        }
    }
}

/// GEN-17: the innermost quantifier binding of an operand.
fn constraint_key<'a, 'b>(
    operand: &SourceUse,
    keys: &'a [ConstraintKey<'b>],
) -> Option<&'a ConstraintKey<'b>> {
    let name = operand.bare_name()?;
    keys.iter().rev().find(|key| key.name == name)
}

/// GEN-17: read a quantifier key, a generic value, or a written constant.
fn constraint_constant(
    operand: &SourceUse,
    bound: Option<&ConstraintKey<'_>>,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
) -> Option<ConstantValue> {
    bound
        .and_then(ConstraintKey::value)
        .cloned()
        .or_else(|| operand.bare_name().and_then(|name| (of.value_of)(name)))
        .or_else(|| (scope?.constant)(operand, None))
}

type PackView<'a> = dyn Fn(&SourceUse, &SourceUse) -> Option<&'a hir::TypePackArgument> + 'a;
type KeyedType<'a> = dyn Fn(&SourceUse, &[ConstraintKey<'_>]) -> Option<Type> + 'a;
type KeyedCall<'a> = dyn Fn(&SourceUse, &[ConstraintKey<'_>]) -> Option<bool> + 'a;
type CallerPack<'a> = dyn Fn(Location) -> StatedPack + 'a;
type ScopedConstant<'a> = dyn Fn(&SourceUse, Option<&Type>) -> Option<ConstantValue> + 'a;

/// The known packs and written types of a declaration being specialized.
struct PackScope<'a> {
    file: FileId,
    pack: &'a PackView<'a>,
    annotation: &'a KeyedType<'a>,
    /// A written type that names a generic parameter of the caller.
    symbolic: &'a KeyedType<'a>,
    /// See [`Told::stated`].
    stated: &'a [crate::body::Site],
    callable: &'a KeyedCall<'a>,
    constant: &'a ScopedConstant<'a>,
    /// What the caller says of a type pack of its own.
    caller_pack: &'a CallerPack<'a>,
    /// Whether an entry of a pack of this declaration may be under a name.
    takes_names: &'a dyn Fn(&hir::TypePackArgument) -> bool,
    /// The type a name written in the condition declares, a struct
    /// that takes no generic argument (GEN-10's `field_types(Row)`).
    named: &'a dyn Fn(&SourceUse) -> Option<Type>,
    /// GEN-7c: read a forwarded value's type using the caller's trial.
    value_type: &'a dyn Fn(&SourceUse) -> Option<Type>,
    /// See [`Told::nested_member`].
    nested_member: Option<&'a Cell<Option<Unjudged>>>,
}

/// GEN-13: the specialized type of a marked slot in a trial.
fn declared_value_type(
    program: &Program,
    parameter: &GenericParameter,
    given: &[(Location, &Argument)],
) -> Option<Type> {
    let GenericKind::Value(ty) = &parameter.kind else {
        return None;
    };
    let ty = program.specialize_type(ty, given);
    (whole(&ty) && !names_parameter(&ty)).then_some(ty)
}

/// GEN-13: a value parameter's type can be known before its value.
fn queried_type(
    operand: &SourceUse,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
) -> Option<Type> {
    scope
        .and_then(|scope| (scope.value_type)(operand))
        .or_else(|| {
            // GEN-13b: the type it is declared with, or else that of the
            // value the call gives it, a list or a tuple included. A
            // parameter of the caller has first to fit (GEN-7c).
            let name = queried_option(operand)?;
            let value = (of.value_of)(&name)?;
            let given = matches!(value, ConstantValue::Named { .. }) || known_constant(&value);
            (given.then(|| (of.declared)(&name)).flatten())
                .or_else(|| crate::constant::given_type(of.program, &value))
        })
}

/// GEN-3, GEN-13: whether the type `left` writes or describes is in one
/// of the categories `category` holds.
fn category_membership(
    left: &SourceUse,
    category: Categories,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    // The option is the lone name; the read pass has checked that it
    // names one.
    fn option(operand: &SourceUse) -> Option<&str> {
        operand.named_type().then(|| operand.bare_name()).flatten()
    }
    // GEN-13: `type(e)` is a `Type`: the category is held by
    // the type it describes, and told only where that is
    // resolved. An unevaluated query is not told.
    if left.type_query_operand() {
        let ty = queried_type(left, of, scope).or_else(|| match (scope?.constant)(left, None)? {
            ConstantValue::Type(ty) => Some(*ty),
            _ => None,
        });
        return category_holds(of.program, &ty?, category);
    }
    if option(left).and_then(|name| (of.value_of)(name)).is_some()
        || (!left.named_type()
            && !left.source_type()
            && scope.is_some_and(|scope| (scope.constant)(left, None).is_some()))
    {
        return Some(false);
    }
    let ty = option(left)
        .and_then(|name| {
            keys.iter()
                .rev()
                .find(|key| key.name == name)
                .and_then(|key| match &key.argument {
                    Argument::Type(ty) => Some(ty.clone()),
                    _ => None,
                })
        })
        .or_else(|| option(left).and_then(|name| (of.type_of)(name)))
        .or_else(|| (scope?.annotation)(left, keys));
    if let Some(ty) = ty
        && let Some(held) = category_holds(of.program, &ty, category)
    {
        return Some(held);
    }
    category_holds(of.program, &(of.caller_type)(left)?, category)
}

/// The verdict for a condition with any resolved type packs in scope.
fn holds_with_packs(
    node: &SourceUse,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let Some(member) = scope.and_then(|scope| scope.nested_member) else {
        return holds_subtree(node, of, scope, keys);
    };
    // Preserve a sibling's fault, but keep this subtree's fault only
    // while its own answer is still needed (GEN-15, GEN-17b.5).
    let earlier = member.take();
    let held = holds_subtree(node, of, scope, keys);
    let nested = member.take();
    member.set(earlier.or(nested.filter(|_| held.is_none())));
    held
}

fn holds_subtree(
    node: &SourceUse,
    of: &Condition,
    scope: Option<&PackScope<'_>>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let node = &node.condition_term();
    if of.stated.contains(&node.site())
        || scope.is_some_and(|scope| scope.stated.contains(&node.site()))
    {
        return Some(true);
    }
    match node.predicate() {
        Some(Predicate::Not) => {
            holds_with_packs(&node.operand(Operand::Sole)?, of, scope, keys).map(|held| !held)
        }
        None if node.quantifier().is_some() => each_holds(node, of, scope?, keys),
        None if matches!(node.term(), Term::Ref(_)) => {
            let name = node.name()?;
            match (of.value_of)(name.text.as_ref()) {
                Some(ConstantValue::Bool(value)) => Some(value),
                value => {
                    of.note_unvalued(match value {
                        Some(value) if unworked(&value) => Unvalued::Constant,
                        _ => Unvalued::Option,
                    });
                    None
                }
            }
        }
        // GEN-16: a named operator requirement.
        Some(Predicate::Call) => (of.callable)(node).or_else(|| {
            if keys.is_empty() {
                return None;
            }
            (scope?.callable)(node, keys)
        }),
        Some(Predicate::And | Predicate::Or) => {
            // GEN-3: `T in struct || T in abstract struct` asks whether T
            // is in either category, which a struct of either kind known
            // only as that answers where neither side alone is told.
            if let Some((left, categories)) = category_disjunction(node) {
                return category_membership(&left, categories, of, scope, keys);
            }
            // Recovery can leave either side missing. The first written
            // operand can still settle the connective on its own.
            let mut sides = [Operand::Left, Operand::Right]
                .into_iter()
                .filter_map(|slot| node.operand(slot));
            let left = holds_with_packs(&sides.next()?, of, scope, keys);
            let both = node.predicate() == Some(Predicate::And);
            if left == Some(!both) {
                return left;
            }
            let right = holds_with_packs(&sides.next()?, of, scope, keys);
            match (left, right) {
                (Some(left), Some(right)) if both => Some(left && right),
                (Some(left), Some(right)) => Some(left || right),
                // One side settles it whatever the other is.
                (Some(false), _) | (_, Some(false)) if both => Some(false),
                (Some(true), _) | (_, Some(true)) if !both => Some(true),
                _ => None,
            }
        }
        Some(Predicate::Membership | Predicate::Is | Predicate::Equal | Predicate::NotEqual) => {
            // EXPR-1: grouping an operand changes nothing it names.
            let (left, right) = node.predicate_pair()?;
            let (ref left, ref right) = (left.ungrouped(), right.ungrouped());
            // The option is the lone name; the read pass has checked
            // that it names one.
            let option = SourceUse::bare_name;
            // GEN-3: two operands of which one is computed, `n + 1 == 3`.
            let equal = |left: &SourceUse, right: &SourceUse| {
                let keys: Vec<_> = keys.iter().map(|key| (key.at, &key.argument)).collect();
                (of.equal)(left, right, &keys)
            };
            let within = node.predicate() == Some(Predicate::Membership);
            if within && right.category_operand() {
                return category_membership(left, Categories::written(right), of, scope, keys);
            }
            let key =
                |operand: &SourceUse| constraint_key(operand, keys).and_then(ConstraintKey::value);
            let constant = |operand: &SourceUse| {
                constraint_constant(operand, constraint_key(operand, keys), of, scope)
            };
            if within
                && let Some((view, pack)) = pack_view(right.clone())
                && view.bare_name() == Some("arg_keys")
            {
                let scope = scope?;
                let left_key = constant(left)?;
                if !matches!(left_key, ConstantValue::Str(_) | ConstantValue::Int(_)) {
                    return None;
                }
                let pack = (scope.pack)(&view, &pack)?;
                // The general quantifier reader uses a representative key
                // to compare forwarded pack members.
                let bound = constraint_key(left, keys);
                if bound.is_some_and(|key| !key.exact) {
                    return Some(pack.member(&left_key).is_some());
                }
                let names = (scope.takes_names)(pack);
                return pack_keys::has_key(pack, &left_key, names, scope.caller_pack);
            }
            if matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            ) {
                let equal = node.predicate() == Some(Predicate::Equal);
                if let Some((known, operand)) = key(left)
                    .map(|key| (key, right))
                    .or_else(|| key(right).map(|key| (key, left)))
                {
                    return compared(known, &constant(operand)?, of).map(|same| same == equal);
                }
            }
            // GEN-3, GEN-17a: a key a quantifier binds is a constant, and a
            // set that holds one is a set of constants: `w in {k}`, `"a" in
            // {k, "b"}`. What is sought is then no type, though a value
            // parameter is read as the type it stands for below.
            if within && right.constraint_set() && right.parts().any(|part| key(&part).is_some()) {
                let value = constant(left)?;
                return one_of((right.parts()).map(|part| compared(&value, &constant(&part)?, of)));
            }
            // TYPE-18: the type that a generic value parameter of `Type`
            // describes at the call.
            let described = |operand: &SourceUse| match (of.value_of)(option(operand)?)? {
                ConstantValue::Type(ty) => Some(*ty),
                _ => None,
            };
            let written = |operand: &SourceUse| {
                (of.annotation)(operand)
                    .or_else(|| (of.type_of)(option(operand)?))
                    .or_else(|| (scope?.value_type)(operand))
                    .or_else(|| (scope?.annotation)(operand, keys))
                    .or_else(|| described(operand))
            };
            // `K == i64` with `const K: Type`: "Two types are equal, by
            // `==`, where they are one type" (TYPE-18).
            let equal = |left: &SourceUse, right: &SourceUse| {
                equal(left, right).or_else(|| {
                    let (ty, other) = described(left)
                        .map(|ty| (ty, right))
                        .or_else(|| described(right).map(|ty| (ty, left)))?;
                    typed_alike(&written(other)?, &ty, of)
                })
            };
            if let Some(held) = scope.and_then(|scope| identity::one_type(node, scope, keys)) {
                return Some(held);
            }
            // GEN-3e: a struct, or one that inherits from it. A type of the
            // caller's is judged by what the caller states of it (GEN-7c).
            let of_caller = |operand: &SourceUse| {
                written(operand)
                    .or_else(|| queried_type(operand, of, scope))
                    .or_else(|| (scope?.symbolic)(operand, keys))
                    .or_else(|| {
                        (keys.is_empty())
                            .then(|| (of.caller_type)(operand))?
                            .filter(whole)
                    })
            };
            if node.predicate() == Some(Predicate::Is) {
                return stated::is_or_inherits_as_stated(
                    of.program,
                    &of_caller(left)?,
                    &of_caller(right)?,
                );
            }
            if let Some(held) = stated::stated_equality(node, of.program, &of_caller) {
                return Some(held);
            }
            // A generic parameter of the candidate: the condition is of
            // the type it stands for. `T == i64`, `T in {i64, f64}`.
            // Each is told as a constant's equality is, in three answers
            // ([`same_type`]): `FBox<X>` is not known to be `FBox<2.0>`
            // while `X` is not given.
            // GEN-13: `type(N)` of a value parameter is the ordinary type
            // of the value the call gives it, and says nothing of what
            // that value is. A declaration-time trial can supply just
            // its type (GEN-7c).
            let judged = |ty: &Type| -> Option<bool> {
                if matches!(
                    node.predicate(),
                    Some(Predicate::Equal | Predicate::NotEqual)
                ) {
                    typed_alike(&written(right)?, ty, of)
                        .map(|same| same == (node.predicate() == Some(Predicate::Equal)))
                } else if within && right.constraint_set() {
                    let mut found = Some(false);
                    let mut remaining = false;
                    for member in right.parts() {
                        let same = if let Some(member) = written(&member) {
                            typed_alike(&member, ty, of)
                        } else if let Some(member) = of_caller(&member) {
                            // GEN-7b, GEN-7c: strip_null(U) may be i64 in an
                            // instance, but list<strip_null(U)> cannot be.
                            let is_pack = |at| of.program.is_type_pack(at);
                            (!identity::types_may_meet(ty, &member, &is_pack)).then_some(false)
                        } else if member.operations().any(|part| {
                            matches!(
                                part.term(),
                                Term::Apply {
                                    head: Head::Primitive(Primitive::Type(
                                        TypeConstructor::StripNull
                                    )),
                                    ..
                                }
                            )
                        }) {
                            // GEN-3d: only an unsupplied type leaves this
                            // alternative out of the set at a call.
                            if of.open_alternatives {
                                found = None;
                            }
                            continue;
                        } else {
                            None
                        };
                        remaining = true;
                        // One not told, a generic parameter of the caller,
                        // leaves the members after it to settle the set.
                        match same {
                            Some(true) => return Some(true),
                            Some(false) => {}
                            None => found = None,
                        }
                    }
                    if !remaining {
                        return None;
                    }
                    found
                } else {
                    None
                }
            };
            if let Some(ty) = option(left)
                .and_then(|name| (of.type_of)(name))
                .or_else(|| queried_type(left, of, scope))
                .or_else(|| (scope?.annotation)(left, keys))
            {
                return judged(&ty);
            }
            if (matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            )) && let Some(ty) = option(right)
                .and_then(|name| (of.type_of)(name))
                .or_else(|| queried_type(right, of, scope))
                .or_else(|| (scope?.annotation)(right, keys))
            {
                return typed_alike(&written(left)?, &ty, of)
                    .map(|same| same == (node.predicate() == Some(Predicate::Equal)));
            }
            // GEN-3: a type written with the parameters in it, `list<T>` or
            // `tuple<...Ts>`, is the one it means with the call's in place.
            if let Some(ty) = (of.annotation)(left) {
                return judged(&ty);
            }
            // What an operand that is a constant comes to as a value of
            // the option `name`'s type: the value another option has at
            // the call where it names one (GEN-3: "equalities, the
            // membership of a constant in a set of constants", of two
            // options too: `N == M`, `N in {M, 5}`), and otherwise the
            // constant it is.
            let operand = |operand: &SourceUse, name: &str| -> Option<ConstantValue> {
                option(operand)
                    .and_then(|other| (of.value_of)(other))
                    .or_else(|| (of.constant)(operand, name))
            };
            if matches!(
                node.predicate(),
                Some(Predicate::Equal | Predicate::NotEqual)
            ) {
                // The option is the operand that has a value at the call:
                // the left where both do.
                let left_value = option(left).filter(|name| (of.value_of)(name).is_some());
                let right_value = option(right).filter(|name| (of.value_of)(name).is_some());
                let named = match (left_value, right_value) {
                    (Some(name), _) => Some((name, right)),
                    (None, Some(name)) => Some((name, left)),
                    (None, None) => None,
                };
                // The language's `==` (`ConstantValue::equals`). GEN-3:
                // "An equality of two constants there is the `==` a
                // program evaluates, and not their sameness (UNIT-13):
                // with `const k: f64`, `requires k == 0.0` holds where `k`
                // is `-0.0`." Where the value is not known, whether it
                // holds is not either.
                named
                    .and_then(|(name, constant)| {
                        compared(&(of.value_of)(name)?, &operand(constant, name)?, of)
                    })
                    .or_else(|| equal(left, right))
                    .map(|same| same == (node.predicate() == Some(Predicate::Equal)))
            } else if within {
                if !right.constraint_set() {
                    return None;
                }
                let named = option(left).and_then(|name| Some((name, (of.value_of)(name)?)));
                // GEN-3: "the membership of a constant in a set of
                // constants": it holds where it is one of them, and does
                // not where it is known to be none.
                one_of(right.parts().map(|member| {
                    named
                        .as_ref()
                        .and_then(|(name, value)| compared(value, &operand(&member, name)?, of))
                        .or_else(|| equal(left, &member))
                }))
            } else {
                None
            }
        }
        _ => None,
    }
}

/// GEN-13: the name `N` of a requirement operand `type(N)`, the query of
/// one name, which constrains the ordinary type of a value parameter.
pub(super) fn queried_option(operand: &SourceUse) -> Option<String> {
    Some(operand.queried_name()?.name()?.text.to_string())
}

/// GEN-7c: identify the binding a type query supplies evidence for.
fn queried_parameter(program: &Program, query: &SourceUse) -> Option<Location> {
    let subject = query.queried_name()?;
    let Binding::Local {
        at,
        kind: LocalKind::GenericParameter,
    } = program.binding_of(subject.owner, subject.used)?
    else {
        return None;
    };
    Some(*at)
}

/// GEN-10: test every selected type, with the quantifier's name bound
/// to that member. One false test settles the verdict even where
/// another is untold. An empty pack has no false or untold test.
fn each_holds(
    node: &SourceUse,
    of: &Condition,
    scope: &PackScope<'_>,
    keys: &[ConstraintKey<'_>],
) -> Option<bool> {
    let existential = node.quantifier() == Some(CollectionMode::Any);
    let bound = node.quantifier_name()?;
    let iterable = node.iteration_domain()?;
    let body = node.iteration_body()?;
    if let Some((_, subject)) = field_view(iterable.clone()) {
        // GEN-10: the type the view is of: a name an enclosing
        // quantifier binds, or a generic parameter of the declaration.
        // `alias::Row` is only a declaration of the module aliased.
        let name = subject.bare_name();
        let ty = name
            .and_then(|name| {
                keys.iter()
                    .rev()
                    .find(|key| key.name == name)
                    .and_then(|key| match &key.argument {
                        Argument::Type(ty) => Some(ty.clone()),
                        Argument::Constant(_) | Argument::NoResult => None,
                    })
            })
            .or_else(|| name.and_then(|name| (of.type_of)(name)))
            .or_else(|| (scope.named)(&subject))?;
        // "Over a type that is no struct neither quantifier holds."
        let Some(types) = field_types(of.program, &ty)? else {
            return Some(false);
        };
        let mut held = Some(!existential);
        for ty in &types {
            match type_pass(&body, of, scope, keys, (bound, ty), None) {
                Some(value) if value == existential => return Some(value),
                Some(_) => {}
                None => held = None,
            }
        }
        return held;
    }
    let (view, pack) = pack_view(iterable)?;
    let pack_at = match of.program.binding_of(pack.owner, pack.used) {
        Some(Binding::Local { at, .. }) => Some(*at),
        _ => None,
    };
    let pack = (scope.pack)(&view, &pack)?;
    let mut held = Some(!existential);
    if view.bare_name() == Some("arg_keys") {
        let at = Location::new(scope.file, bound.span);
        let exact = pack_keys::exact(pack);
        // GEN-10a: an empty pack has no passes. For a mixed capture, keep
        // the representative keys aligned with the types used by projection.
        if !exact
            && !pack.keys_from_arguments
            && pack.types.iter().all(|ty| {
                pack.element_source(ty)
                    .0
                    .is_some_and(|source| (scope.caller_pack)(source).is_empty())
            })
        {
            return held;
        }
        if let Some((operand, present)) = pack_keys::quantified_operand(node) {
            let bound = constraint_key(&operand, keys);
            // GEN-17: a representative key cannot witness membership.
            if bound.is_some_and(|key| !key.exact) {
                return None;
            }
            if !exact
                && let Some(value @ (ConstantValue::Int(_) | ConstantValue::Str(_))) =
                    constraint_constant(&operand, bound, of, Some(scope))
            {
                let names = (scope.takes_names)(pack);
                return pack_keys::has_key(pack, &value, names, scope.caller_pack)
                    .map(|has| has == present);
            }
        }
        let mut nested = keys.to_vec();
        for (position, key) in pack.keys.iter().enumerate() {
            let value = match key {
                hir::PackKey::Name(name) => ConstantValue::Str(name.clone()),
                hir::PackKey::Position(position) => {
                    ConstantValue::Int(i64::try_from(*position).ok()?)
                }
            };
            nested.push(ConstraintKey {
                name: bound.text.as_ref(),
                at,
                argument: Argument::Constant(Constant {
                    text: bound.text.as_ref().to_string(),
                    value,
                }),
                // GEN-17: the pass's key names an entry of the pack, which
                // the nullable-tie replay reads as it reads the pack.
                entry: pack_at.map(|pack| PackEntry {
                    name: at,
                    pack,
                    position,
                    key: Some(key.clone()),
                }),
                exact,
            });
            // GEN-17: written operands such as Field<key> take this
            // pass's key before falling back to an enclosing type binding.
            let written = |operand: &SourceUse| {
                (scope.annotation)(operand, &nested).or_else(|| (of.annotation)(operand))
            };
            let here = Condition {
                annotation: &written,
                ..*of
            };
            let checked = holds_with_packs(&body, &here, Some(scope), &nested);
            nested.pop();
            match checked {
                Some(value) if value == existential => return Some(value),
                Some(_) => {}
                None => held = None,
            }
        }
        return held;
    }
    for (position, ty) in pack.types.iter().enumerate() {
        let (source, ty) = pack.element_source(ty);
        let bounds = source.and_then(|at| type_pack_bounds(of.program, at));
        if bounds.is_some_and(|(_, maximum)| maximum == Some(0)) {
            continue;
        }
        let entry = pack_at.map(|pack| (pack, position));
        match type_pass(&body, of, scope, keys, (bound, ty), entry) {
            Some(value) if value == existential => {
                // A decisive any-true or each-false answer needs an
                // actual element. A symbolic pack may still be empty.
                if source.is_some() && bounds.is_none_or(|(minimum, _)| minimum == 0) {
                    held = None;
                } else {
                    return Some(value);
                }
            }
            Some(_) => {}
            None => held = None,
        }
    }
    held
}

#[cfg(test)]
mod tests {
    use super::strip_null;
    use crate::types::{FunctionParameter, FunctionType, Scalar, Type};

    /// A value function of one `i64` input, with the result `result`.
    fn function(result: Option<Type>) -> Type {
        Type::Function(Box::new(FunctionType {
            value: true,
            parameters: vec![FunctionParameter::Fixed {
                name: None,
                ty: Type::Scalar(Scalar::I64),
            }],
            named_pack: None,
            result,
            result_admits_none: false,
            reference: false,
        }))
    }

    /// GEN-3: where a T of `strip_null(T)` is not resolved, the whole
    /// type it stands in supplies none, a function type included: the
    /// result is not merely dropped, which would make a function with
    /// no result of the form.
    #[test]
    fn an_unresolved_strip_null_in_a_function_result_supplies_no_type() {
        let unresolved = function(Some(Type::StripNull(Box::new(Type::Unknown))));
        assert_eq!(strip_null(unresolved), None);
        let stripped = function(Some(Type::StripNull(Box::new(Type::Nullable(Box::new(
            Type::Scalar(Scalar::I64),
        ))))));
        assert_eq!(
            strip_null(stripped),
            Some(function(Some(Type::Scalar(Scalar::I64))))
        );
    }
}
