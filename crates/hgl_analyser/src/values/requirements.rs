//! `requires`: whether a declaration's condition holds for the generic
//! arguments it is called or applied with, and the operations a generic
//! body may call because its requirements name them (GEN-3, GEN-7,
//! GEN-15, GEN-16). Part of the typing pass ([`super`]).

mod applied;
mod arm_facts;
pub(super) use arm_facts::ArmFacts;
pub(super) mod branch_types;
mod categories;
mod constants;
mod deferred;
mod equated;
mod excluded;
pub(super) mod fields;
mod finite;
mod forwarded;
mod identity;
use crate::constant::ConstantSubstitution;
use crate::declared::MemberTypes;
use crate::substitution::{Specialization, without_strip_null};
use crate::values::call_terms::CallKeys;
use crate::values::candidates::GivenOperands;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::tables::BranchTables;
use easy_ext::ext;
pub(crate) use identity::types_may_meet;
mod facts;
mod holds;
pub(super) mod instances;
pub(super) mod line_reports;
mod listed_keys;
mod listed_results;
mod named_operators;
mod of_callee;
mod omitted;
mod omitted_arguments;
mod options;
mod pack_instances;
mod pack_keys;
mod pack_predicates;
mod part_reads;
mod reflected_types;
mod rejections;
mod solving;
mod stated;
mod stated_types;
mod type_pass;
mod type_tests;
mod unmatched;
use super::equal_types::combinations;
pub(super) use super::fit::abstract_struct;
use crate::body::OwnerId;
use crate::body::Use;
pub(super) use crate::substitution::strip_null_where_resolved;
use applied::{
    applied_packs, arguments_by_slot, open_parameters, packed_struct, struct_applications,
};
pub(super) use branch_types::{check_branch_keys, made_in_branches};
pub(super) use constants::{
    all_known, known_constant, resolved_default_argument, resolved_default_constant,
};
use constants::{compared, one_of, unworked};
pub(in crate::values) use equated::ParameterLinks;
pub(super) use listed_results::{intersect_results, projected_results};
use of_callee::{ToldOfCallee, conjuncts_of_spreads};
pub(crate) use omitted::default_arguments_settled;
pub(super) use omitted::{
    concrete_default_calls, default_passes_arguments, dependent_default_call_sites,
};
pub(super) use omitted_arguments::{Omitted, take_defaults};
pub(super) use options::{asks_as_graph, requirement_inputs};
use options::{check_options, options_of_operator};
pub(in crate::values) use pack_instances::without_empty;
use pack_keys::StatedPack;
pub(in crate::values) use pack_keys::{declared_at, only_names};
use pack_predicates::{MemberKey, PackPredicate};
pub(super) use part_reads::{HasPart, PartUse};
pub(super) use solving::{PredicateReads, strip_null, trial_arguments, unjudged_candidate};
pub(super) use stated::{
    ArmTerm, condition_arms, declared_condition, matching_condition, matching_requirement,
    proposal_arms,
};
pub(super) use unmatched::Incomplete;
use unmatched::first_operand;
pub(crate) use unmatched::warn_unmatched;

pub(crate) use categories::Categories;
pub(super) use categories::category_disjunction;
pub(super) use fields::{field_types, field_view, named_subject, over_fields, tests_its_body};
use finite::FiniteDomains;
pub(in crate::values) use instances::unmet_reported;
use instances::{
    ConstArguments, argument_fails, fixed_result, forwarded_parameter, given_in, instance_limit,
    limit_reported, made_by, pack_types, packs_pass_on, passes_on, plain_forwarding, reflects,
};
pub(in crate::values) use instances::{
    Made, MakingPath, PACK_GROWTH, PackShape, contains_location, cycle, cycle_flip, cycle_reported,
    emit_instance_report, made_forwarded_callee, passes_value_on, past_pack_growth_limit,
    past_the_limit, rejected_instance, report_instance_result_uses, unmet_within,
};
pub(crate) use instances::{
    MakingCall, emit_labeled_instance_report, has_generic_value_label, instance_name,
};
pub(in crate::values) use rejections::{past_part_nesting, rejected_call, rejected_reading};
use solving::TrialFacts;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::rc::Rc;
use type_pass::{each_holds, type_pass};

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
use super::candidates::{Given, unreadable};
use super::constants::equal_operands;
use super::dependent_packs::PackTypes;
use super::fit::{no_context, placed, whole};
use super::forwarded_packs::visit_anonymous_bodies;
use super::inference::{fixed, mentions, unsaid};
use super::operands::ungrouped;
pub(super) use super::operands::{conjoined_terms, pack_view, view_operands};
use super::pack_lengths::pack_lengths;
use super::read_state::PackEntry;
use super::requests::{Requested, from_place};
use crate::constant::requirement_connective;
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
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, Signature, Type,
};
use crate::{codes, error};
use facts::{
    CategorySubject, category_facts, conjoined_relations, guaranteed_member, implied_terms,
};
pub(super) use facts::{EachMemberSet, category_holds, each_member_sets, result_sets};
pub(super) use holds::{
    CandidateOption, Condition, GuardFacts, LawAnswer, given_law_unmet, holds, required,
};
use holds::{
    ConstraintKey, LAW_UNKNOWN, PackScope, Told, after_unresolved, answered, constraint_constant,
    constraint_key, declared_value_type, holds_with_packs, law_unknown, queried_parameter,
    requires_holds,
};
use named_operators::{
    Read, Requirement, RequirementType, Stating, names_operator, read_requirement, required_calls,
};
pub(super) use named_operators::{
    Required, StatedUse, determined_public_result, named_operator, result_for_inputs,
};
use stated_types::{MemberChoices, StatedMemberTypes, StatedPackKey, StatedPackMember};

/// GEN-3: a predicate site and its trial answer, if known.
type PredicateAnswer = (crate::body::Site, Option<bool>);

/// GEN-7c: a part of a callee's condition that the caller's `requires`
/// settles, and whether it holds or fails for everything the caller admits.
pub(super) type StatedPart = (crate::body::Site, bool);

/// What `stated` says of the part at `site`. A part left to the instance
/// counts as holding here, also where the caller states the opposite: the
/// instance judges it.
fn stated_answer(stated: &[StatedPart], site: crate::body::Site) -> Option<bool> {
    let answers = stated.iter().filter(|(at, _)| *at == site);
    // `true` is the greater of the two.
    answers.map(|(_, held)| *held).max()
}

/// The parts at `sites` as ones that hold.
fn stated_to_hold(
    sites: impl IntoIterator<Item = crate::body::Site>,
) -> impl Iterator<Item = StatedPart> {
    sites.into_iter().map(|site| (site, true))
}

/// GEN-3, GEN-7c: occurrences under opposite negations need a single
/// consistent answer for each binding of the caller.
#[derive(Default)]
struct Reflection {
    views: Option<Vec<reflected_types::View>>,
    favourable: Vec<PredicateAnswer>,
    both_ways: Vec<Vec<crate::body::Site>>,
}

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
        let mut applications = Vec::new();
        for (at, ty) in program.owner_types(owner, branches) {
            let mut found = Vec::new();
            struct_applications(ty, &mut found);
            if !found.is_empty() {
                applications.push((at, found));
            }
        }
        // CTRL-16, GEN-7a condition 5: even a concrete requirement can
        // belong to an arm or loop that only the instance composes.
        let places: Vec<_> = applications
            .iter()
            .filter_map(|(at, found)| {
                found
                    .iter()
                    .any(|(callee, _, _)| required(program, *callee).is_some())
                    .then_some(*at)
            })
            .collect();
        let selection = if places.is_empty() {
            None
        } else {
            declaration_index(program, self.env.declaration).map(|callee| {
                branch_types::InstanceBranches::at_declaration(program, callee, &places)
            })
        };
        let generic = !self.env.signature.generics.is_empty();
        for (at, found) in applications {
            let check = selection.as_ref().is_none_or(|branches| {
                branches.composes(at) && !(generic && branches.awaits_instance(at))
            });
            self.check_applications_at(at, &found, check);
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
        // CTRL-16, GEN-7j: select the inner arms before checking spreads
        // or requirements, using the bindings of this reading's pass.
        let written = program.types_in_branch(site, |key| {
            within(key) && self.composes_in_branch(site, key)
        });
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
        if !instance && self.modes.judges_for_instances() {
            program.judged_branches.borrow_mut().insert(site);
        }
        let sized = !program.judged_branches.borrow().contains(&site);
        if sized && instance && !self.branch_types_stand(site, &written, &within, &given) {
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
        self.check_applications_at(at, &found, true);
    }

    /// GEN-3, GEN-7c: check forwarding even when the instance walk
    /// will check the requirements of the selected applications.
    fn check_applications_at(
        &mut self,
        at: Location,
        found: &[applied::StructApplication],
        check_requires: bool,
    ) {
        for (position, (struct_, arguments, widths)) in found.iter().enumerate() {
            let deferred = arguments.iter().any(|argument| match argument {
                Argument::Type(ty) => crate::constant::type_has_deferred_query(ty),
                Argument::Constant(constant) => {
                    crate::constant::has_deferred_type_query(&constant.value)
                }
                Argument::NoResult => false,
            });
            // Two identical applications in one annotation have distinct
            // written entries. Count earlier occurrences only on failure.
            self.struct_forwards_fit(at, *struct_, arguments, widths.as_deref(), || {
                found[..position]
                    .iter()
                    .filter(|prior| **prior == found[position])
                    .count()
            });
            if check_requires && !deferred && required(self.env.program, *struct_).is_some() {
                self.struct_requires_met(at, *struct_, arguments, widths.as_deref(), false);
            }
        }
    }

    /// GEN-3, GEN-10d: supply separate pack bindings where the arguments
    /// alone would give a different struct application.
    pub(super) fn struct_requires_met(
        &mut self,
        at: Location,
        callee: (usize, usize),
        arguments: &[Argument],
        widths: Option<&[usize]>,
        inferred: bool,
    ) {
        let packs = crate::key_types::construction_packs(
            self.env.program,
            callee,
            arguments,
            widths,
            inferred,
        );
        if packs.is_empty() {
            self.requires_met(at, callee, arguments);
        } else {
            let slots = requirement_slots(self.env.program, callee, arguments, &packs);
            self.pack_requires_met(at, callee, &slots, &packs);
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
    pub(super) fn bindings(&self) -> Vec<(Location, Argument)> {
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
        // GEN-3b.5: use the combinations checked at body entry. Another
        // parameter's finite choices can rule out a candidate here.
        if self.flow.nothing_left() {
            return None;
        }
        let condition = self.env.declaration.written_condition(self.env.program)?;
        let own = self.env.generic_locations();
        let related =
            self.related_parameters(&condition, &self.env.signature.generics, [parameter]);
        let named: Vec<_> = own
            .iter()
            .copied()
            .filter(|at| related.contains(at))
            .collect();
        let trials = self
            .flow
            .stated_trials(&named)
            .unwrap_or_else(|| vec![Vec::new()]);

        // A positive disjunction can bound a parameter without supplying
        // a trial at body entry. Complete only the missing finite choices.
        // Each trial of a group binds the same parameters.
        let first = trials.first()?;
        let mut extra = Vec::new();
        for at in named {
            if first.iter().any(|(given, _)| *given == at) {
                continue;
            }
            if let Some(types) = self.type_bound(&condition, at, &own) {
                let choices: Vec<_> = types.into_iter().map(Argument::Type).collect();
                extra.push((at, choices));
            } else if at == parameter {
                return None;
            }
        }
        let left = self.flow.types_left(parameter);
        if extra.is_empty() {
            return Some(left);
        }
        // Borrow each argument so the product only copies references.
        let borrowed: Vec<_> = extra
            .iter()
            .map(|(at, choices)| (*at, choices.iter().collect()))
            .collect();
        let choices = combinations(&borrowed);
        if trials.len().saturating_mul(choices.len()) > crate::INSTANCES {
            // An incomplete product supplies no extra evidence. Only
            // discard choices that the requirement excludes on their own.
            if !left.is_empty() {
                return Some(left);
            }
            let mut types = self.type_bound(&condition, parameter, &own)?;
            types.retain(|ty| self.admits_trial(&[(parameter, Argument::Type(ty.clone()))]));
            return Some(types);
        }
        let mut types = Vec::new();
        let mut trial: Vec<(Location, &Argument)> = Vec::new();
        for stated in &trials {
            trial.clear();
            for (at, argument) in stated {
                trial.push((*at, argument));
            }
            let given = trial.len();
            for choice in &choices {
                trial.truncate(given);
                trial.extend_from_slice(choice);
                if self.admits_trial(&trial)
                    && let Some((_, Argument::Type(ty))) =
                        trial.iter().find(|(at, _)| *at == parameter)
                    && !types.contains(ty)
                {
                    types.push(ty.clone());
                }
            }
        }
        Some(types)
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
        let own = self.stated_for();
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
                    self.check_stated_requirements(
                        at,
                        callee,
                        (generics, &[]),
                        &condition,
                        laws,
                        &Reflection::default(),
                    );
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
            // for each instance ([`super::instance_walk::instances_hold`]).
            None if prove() => {
                return self.check_stated_requirements(
                    at,
                    callee,
                    (generics, &[]),
                    &condition,
                    laws,
                    &Reflection::default(),
                );
            }
            // GEN-13: a requirement tested past [`REQUIRING`] is why it
            // is not told, and the call is not taken to hold. A struct
            // applied with the declaration's own parameters, `Only<T>?`
            // in `Outer<T>`, is told for each instance ([`super::instance_walk::instances_hold`]).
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
        (judgeable(program, callee, generics, &[])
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
            judge: &judge,
            open: None,
        };
        let laws =
            match Self::consistent_answers(&both_ways, &mut Vec::new(), &laws, &mut |answers| {
                self.met_with_answers(&mut search, answers)
            }) {
                AnswersFound::Met(laws) => laws,
                // One that is refused is reported with the first answers that
                // what the body states does not settle, if there are any.
                AnswersFound::Unmet(_) => search.open.unwrap_or_else(|| {
                    let each = vec![Some(true); both_ways.len()];
                    answered(&laws, &both_ways, &each)
                }),
            };
        judge(self, &laws);
    }

    /// GEN-3, GEN-18: try one answer per repeated predicate. If the
    /// favourable answers fail, find which choices caused the refusal
    /// so the search can skip choices that cannot change the result.
    fn consistent_answers(
        both_ways: &[Vec<crate::body::Site>],
        chosen: &mut Vec<Option<bool>>,
        favourable: &[PredicateAnswer],
        met: &mut dyn FnMut(&[PredicateAnswer]) -> bool,
    ) -> AnswersFound {
        let answers = answered(favourable, both_ways, chosen);
        if !met(&answers) {
            // The choices that make it so whatever the others are.
            let mut needed = chosen.clone();
            for asked in 0..needed.len() {
                let choice = needed[asked].take();
                let without = answered(favourable, both_ways, &needed);
                if met(&without) {
                    needed[asked] = choice;
                }
            }
            let turns_on = (0..needed.len()).filter(|asked| needed[*asked].is_some());
            return AnswersFound::Unmet(turns_on.collect());
        }
        let next = chosen.len();
        if next == both_ways.len() {
            return AnswersFound::Met(answers);
        }
        let mut turns_on = BTreeSet::new();
        for answer in [true, false] {
            chosen.push(Some(answer));
            let found = Self::consistent_answers(both_ways, chosen, favourable, met);
            chosen.pop();
            match found {
                AnswersFound::Unmet(other) if other.contains(&next) => turns_on.extend(other),
                found => return found,
            }
        }
        turns_on.remove(&next);
        AnswersFound::Unmet(turns_on)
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
        self.check_pack_requirements(at, callee, (generics, type_packs), laws, |_, report| report)
    }

    /// Check a pack requirement with the call site's reporter for a false condition.
    pub(super) fn check_pack_requirements(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        laws: &[LawAnswer],
        rejected: impl FnOnce(&mut Self, Diagnostic) -> Diagnostic,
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
            self.reflected_requirements(at, callee, (generics, type_packs), laws);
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
        let own = self.stated_for();
        // GEN-7c: one entry stands for a pack passed on, which cannot refute
        // what the body states of two, `!(each T { each X { X == T } })`.
        let given = (generics, type_packs);
        let states = || {
            let stated = self.stated_parts(callee, given, &condition);
            stated.iter().any(|(_, held)| *held)
        };
        let held = held.filter(|held| *held || !packs_pass_on(type_packs, &own) || !states());
        let report = match held {
            Some(true) => {
                self.leave_provisional(provisional, &condition, at);
                return true;
            }
            Some(false) => rejected(self, unmet(program, callee, at, &condition)),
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
                    &Reflection::default(),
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
            // GEN-7a.1, GEN-17a: a tuple equality may leave only the
            // callback keys unproved. Use the call site's rejection, so
            // a failed public requirement still reports no candidate.
            None if type_packs.iter().any(|pack| pack.pending_keys.is_some()) => {
                rejected(self, unmet(program, callee, at, &condition))
            }
            None => self
                .unresolved_reflected_result(at, callee, generics)
                .unwrap_or_else(|| {
                    untold_with_reason(
                        program,
                        callee,
                        at,
                        &condition,
                        "this compiler cannot judge the condition for these type packs",
                    )
                }),
        };
        self.reject(report, callee, generics, type_packs);
        true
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
                &mut |_, _| {},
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
        let map: Vec<_> = generics
            .iter()
            .map(|parameter| parameter.at)
            .zip(arguments.iter())
            .collect();
        let constant = |node: &SourceUse, ty: Option<&Type>| {
            self.requirement_constant(node, ty, generics, &map)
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
                named_types: &[],
                reads: None,
                field: None,
                stated: &[],
                deferred: &[],
                reflected_views: &[],
                value_types: &[],
                used_value_type: None,
                options: &[],
                constant: &constant,
                equal: &equal,
                callable: &|_| None,
                quantified: &|_, _, _| None,
                field_category: &|_, _| None,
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
    pub(super) fn members_named(&self, combination: &[(Location, Argument)]) -> Vec<String> {
        combination
            .iter()
            .map(|(at, member)| {
                let parameter = self
                    .env
                    .signature
                    .generics
                    .iter()
                    .map(|generic| (generic.at, generic.name.as_str()))
                    .chain(
                        self.flow
                            .fields()
                            .iter()
                            .map(|field| (field.at, field.label.as_str())),
                    )
                    .find(|(known, _)| known == at)
                    .map_or("_", |(_, name)| name);
                let member = match member {
                    // GEN-13b: a trial of type(N) does not give N a value.
                    Argument::Type(ty) if self.value_parameter(*at).is_some() => {
                        return format!("`type({parameter})` = `{ty}`");
                    }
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
        pending: &Reflection,
    ) -> bool {
        let before = self.results.diagnostics.len();
        let ordinary =
            self.check_requirement_trials(at, callee, arguments, condition, laws, pending);
        // GEN-7e, GEN-16: the types a trial lists may each select another
        // candidate for a requirement of the callee. Each instance reads
        // the call again and answers it with its own.
        if self.results.diagnostics.len() == before && names_operator(self.env.program, condition) {
            self.defer_use(condition, crate::program_tables::Entry::Select, at);
        }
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
        pending: &Reflection,
    ) -> bool {
        let program = self.env.program;
        let own = self.stated_for();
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
        let choices = self.call_trials(&domains, &relevant, &dependencies, &values);
        let (memberships, past_limit) = (choices.memberships, choices.past_limit);
        let mut combinations = choices.trials;
        let mut stated = self.stated_parts(callee, (generics, type_packs), condition);
        // GEN-7c, condition 6: what the callee asks of an operator is judged
        // in each instance.
        stated.extend(stated_to_hold(
            self.conjuncts_of_operators(callee, (generics, type_packs))
                .iter()
                .map(SourceUse::site),
        ));
        stated.extend(stated_to_hold(
            self.conjuncts_of_field_names(callee, (generics, type_packs))
                .iter()
                .chain(&conjuncts_of_spreads(
                    program,
                    callee,
                    (generics, type_packs),
                ))
                .chain(&self.conjuncts_of_selected_types(callee, (generics, type_packs)))
                .map(SourceUse::site),
        ));
        stated.extend(stated_to_hold(self.left_to_instance.iter().copied()));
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
        // OnceCell delays the product of value types until a trial needs it.
        let value_trials = std::cell::OnceCell::new();
        let mut remaining = crate::INSTANCES;
        let limit = || untold_with_reason(program, callee, at, condition, TRIAL_LIMIT);
        if combinations.len() > remaining {
            self.report_branch_admission(limit());
            return !reflected;
        }
        // Past the limit a trial may be one that the `requires` excludes.
        // Where the call is not proved, what the trials observed and reported is
        // taken back: the limit is the reason.
        let speculative = past_limit.then(|| self.mark());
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
                if let Some(mark) = speculative {
                    self.take_back(mark, false);
                    self.report_branch_admission(limit());
                    return !reflected;
                }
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
                if let Some(mark) = speculative {
                    self.take_back(mark, false);
                }
                self.report_branch_admission(limit());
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
                        _ => given_in((program, &self.constants), argument, &given, &own),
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
                let reports = self.results.diagnostics.len();
                // GEN-7c.2: when a value type still has choices, leave
                // reflection open until each of those choices is tried.
                let wait_for_types = !pending.favourable.is_empty()
                    && value_trials
                        .get_or_init(|| self.stated_type_trials(generics))
                        .is_some();
                let empty = Reflection::default();
                let held = self.binding_holds(
                    callee,
                    (&placed_generics, &placed_packs),
                    laws,
                    (&stated, if wait_for_types { &empty } else { pending }),
                    (&[], None),
                );
                if held == Some(Some(true)) {
                    return None;
                }
                // GEN-7c.2: try the value types alongside this ordinary
                // choice. Cache the domains, never a verdict for another choice.
                if self.solver.cycles() == cycles_before
                    && self.solver.past_requiring() == before
                    && self.results.diagnostics.len() == reports
                    && let Some(trials) =
                        value_trials.get_or_init(|| self.stated_type_trials(generics))
                {
                    let Some(rest) = remaining.checked_sub(trials.len().saturating_sub(1)) else {
                        return Some(Err(()));
                    };
                    remaining = rest;
                    let mark = self.mark();
                    if self.prove_stated_types(
                        callee,
                        (&placed_generics, &placed_packs),
                        trials,
                        laws,
                        (&stated, pending),
                    ) && self.results.diagnostics.len() == reports
                    {
                        return None;
                    }
                    self.take_back(mark, false);
                }
                Some(Ok((held, before)))
            });
            let Some(outcome) = failed else {
                continue;
            };
            if let Some(mark) = speculative {
                self.take_back(mark, false);
                self.report_branch_admission(limit());
                return !reflected;
            }
            let Ok((held, before)) = outcome else {
                self.report_branch_admission(limit());
                return !reflected;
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

    /// GEN-7c, GEN-17: try this binding with reflection left open.
    /// Only an unknown verdict needs a second pass that gives unresolved
    /// reflected predicates the answers most favourable to the caller.
    fn binding_holds(
        &mut self,
        callee: (usize, usize),
        given: (&[Argument], &[hir::TypePackArgument]),
        laws: &[LawAnswer],
        (stated, pending): (&[StatedPart], &Reflection),
        (value_types, used_value_type): (&[(usize, Type)], Option<&Cell<bool>>),
    ) -> Option<Option<bool>> {
        let judge = |typer: &mut Self,
                     deferred: &[PredicateAnswer],
                     reflected_views: &[hir::TypePackArgument]| {
            typer
                .requires_for_trial(
                    callee,
                    given,
                    None,
                    TrialFacts {
                        laws,
                        stated,
                        deferred,
                        reflected_views,
                        value_types,
                        used_value_type,
                        ..TrialFacts::default()
                    },
                )
                .map(|(_, held, _)| held)
        };
        let held = judge(self, &[], &[]);
        if held != Some(None) || pending.favourable.is_empty() {
            return held;
        }
        // GEN-10a: one choice of input types serves every witness and
        // universal check, including every pass of an enclosing quantifier.
        if let Some(views) = &pending.views
            && let Some(trials) = reflected_types::trials(self, callee, given, views)
        {
            for selection in &trials.selections {
                let mark = self.mark();
                let result = judge(self, &trials.other, selection);
                if result == Some(Some(true)) {
                    return result;
                }
                self.take_back(mark, false);
            }
            return held;
        }
        if pending.both_ways.is_empty() {
            return judge(self, &pending.favourable, &[]);
        }
        let found = Self::consistent_answers(
            &pending.both_ways,
            &mut Vec::new(),
            &pending.favourable,
            &mut |answers| {
                let mark = self.mark();
                let met = judge(self, answers, &[]) == Some(Some(true));
                self.take_back(mark, false);
                met
            },
        );
        match found {
            AnswersFound::Met(answers) => judge(self, &answers, &[]),
            AnswersFound::Unmet(_) => held,
        }
    }

    /// GEN-7c: try direct value-type evidence on the arguments of the
    /// call after substituting the ordinary D3 trial.
    fn prove_stated_types(
        &mut self,
        callee: (usize, usize),
        (generics, packs): (&[Argument], &[hir::TypePackArgument]),
        trials: &[Vec<(usize, Type)>],
        laws: &[LawAnswer],
        (stated, pending): (&[StatedPart], &Reflection),
    ) -> bool {
        let program = self.env.program;
        let own = self.env.generic_locations();
        let used_value_type = Cell::new(false);
        trials.iter().all(|types| {
            let mut types = types.clone();
            plain_forwarding(program, callee, generics, &mut types, &own)
                && self.binding_holds(
                    callee,
                    (generics, packs),
                    laws,
                    (stated, pending),
                    (&types, Some(&used_value_type)),
                ) == Some(Some(true))
        }) && (used_value_type.get() || !pending.favourable.is_empty())
    }

    /// Reports a `requires` that does not hold, or is not told for a
    /// constant this compiler does not work out, for an instance a call
    /// at `at` makes: `callee` with `generics`, called at `made` in the
    /// body of what `at` calls ([`super::instance_walk::instances_hold`]). `path` gives the calls
    /// from that body's instance out to `at`, which the report names from
    /// the outside in (GEN-7p). True where the application is rejected: it
    /// makes no instance, and what its fields apply is not judged (ERR-9).
    fn instance_met(
        &mut self,
        (at, made): (Location, Location),
        callee: (usize, usize),
        (generics, packs): (&[Argument], &[hir::TypePackArgument]),
        path: &dyn Fn() -> Vec<MakingCall>,
    ) -> bool {
        let past_requiring = self.solver.past_requiring();
        let misdeclared = self.solver.misdeclared();
        let cycles_before = self.solver.cycles();
        let slots = requirement_slots(self.env.program, callee, generics, packs);
        let Some((condition, held, unvalued)) =
            self.requires_told_with_packs(callee, &slots, packs, None)
        else {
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
                None if judgeable(program, callee, generics, packs)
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
        let both_ways =
            super::law_calls::paired_sites(self.env.program, callee, |site, parameter, wanted| {
                if arguments.iter().any(|arg| arg.parameter == Some(parameter)) {
                    return None;
                }
                for (_, answer) in laws.iter_mut().filter(|(at, _)| *at == site) {
                    *answer = Some(wanted);
                }
                Some(wanted)
            });
        (laws, both_ways)
    }

    /// GEN-3: as for laws, only predicates asked both ways need a choice.
    fn reflection_answers(&self, leaves: Vec<(SourceUse, bool)>) -> Reflection {
        let mut pending = Reflection {
            views: Some(Vec::new()),
            ..Reflection::default()
        };
        // GEN-10a: each existential can use a different witness. Within
        // one witness, repeated questions about the entry must agree.
        let mut work = vec![(leaves, true)];
        while let Some((leaves, outer)) = work.pop() {
            let mut predicates = Vec::new();
            let mut groups: Vec<Vec<(crate::body::Site, bool)>> = Vec::new();
            for (node, wanted) in leaves {
                let body = self.witness_predicates(&node);
                if outer && let Some(views) = &mut pending.views {
                    let view = body.as_ref().and_then(|predicates| {
                        reflected_types::View::read(self.env.program, &node, predicates)
                    });
                    if let Some(view) = view {
                        views.push(view);
                    } else {
                        pending.views = None;
                    }
                }
                if let Some(body) = body {
                    work.push((body, false));
                }
                let site = (node.site(), wanted);
                pending.favourable.push((node.site(), Some(wanted)));
                match predicates
                    .iter()
                    .position(|other| self.same_reflected_predicate(&node, other))
                {
                    Some(index) => groups[index].push(site),
                    None => {
                        predicates.push(node);
                        groups.push(vec![site]);
                    }
                }
            }
            pending
                .both_ways
                .extend(super::law_calls::opposite_sites(groups));
        }
        pending
    }

    /// GEN-10a: a witness makes an any body true or an each body false.
    /// Keep predicates independent of the unknown entry out of the choices.
    fn witness_predicates(&self, node: &SourceUse) -> Option<Vec<(SourceUse, bool)>> {
        let existential = node.quantifier()? == CollectionMode::Any;
        let bound = Location::new(node.view().at().file, node.quantifier_name()?.span);
        let (_, pack) = pack_view(node.iteration_domain()?)?;
        let Binding::Local { at: source, .. } = self.binding(&pack)? else {
            return None;
        };
        let leaves = super::law_calls::wanted_leaves(&node.iteration_body()?, &|part| {
            let domain = part.iteration_domain();
            let read = domain.as_ref().unwrap_or(part);
            crate::body::walk::references(read.body(), read.used).any(|name| {
                matches!(self.env.program.binding_of(read.owner, name), Some(Binding::Local { at, .. })
                    if *at == bound || at == source)
            })
        });
        Some(
            leaves
                .into_iter()
                .map(|(leaf, positive)| (leaf, positive == existential))
                .collect(),
        )
    }

    /// GEN-7c, GEN-18b: check independent conditions and laws while
    /// reflection still waits for the caller's pack.
    fn reflected_requirements(
        &mut self,
        at: Location,
        callee: (usize, usize),
        (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
        laws: &[LawAnswer],
    ) {
        let program = self.env.program;
        let Some((parameters, condition)) = required(program, callee) else {
            return;
        };
        // GEN-17: on an instance reread the spread already has concrete
        // entries, but its callback can still name the original pack.
        let mut placed = type_packs.to_vec();
        if let Some(inputs) = self.env.inputs.type_packs {
            for pack in &mut placed {
                inputs.place_forwarded(pack);
            }
        }
        let given = (generics, placed.as_slice());
        let mut stated = self.stated_parts(callee, given, &condition);
        stated.extend(stated_to_hold(self.left_to_instance.iter().copied()));
        let mut parts = Vec::new();
        conjoined_terms(
            &condition,
            &|part| part.predicate() != Some(Predicate::And),
            &mut parts,
        );
        let cycles_before = self.solver.cycles();
        let mut pending = Vec::new();
        let mut prove = false;
        let refused = parts.iter().any(|part| {
            // GEN-3: the pack reader leaves only the reflected view
            // unknown. A written entry can settle even a negated disjunction.
            let held = self
                .requires_for_trial(
                    callee,
                    given,
                    None,
                    TrialFacts {
                        stated: &stated,
                        laws,
                        part: Some(part),
                        supplied_packs: true,
                        ..TrialFacts::default()
                    },
                )
                .and_then(|(_, held, _)| held);
            if let Some(held) = held {
                return !held;
            }
            let reflected = |at| {
                placed.iter().any(|pack| {
                    pack.forwarded_from.is_some()
                        && !pack.holds_its_source()
                        && parameters
                            .get(pack.parameter)
                            .is_some_and(|parameter| parameter.at == at)
                })
            };
            // GEN-18b: an unstated law cannot wait for reflection.
            let asks_law = part
                .operations()
                .any(|node| laws.iter().any(|(site, _)| *site == node.site()));
            if !asks_law {
                // GEN-7c: in !(A || B), deferring B still requires !A.
                // Enter a quantifier over a known domain to keep the
                // independent obligations in its body as well.
                let leaves = super::law_calls::wanted_leaves(part, &|node| {
                    node.iteration_domain()
                        .as_ref()
                        .unwrap_or(node)
                        .generic_reads(program)
                        .any(reflected)
                });
                pending.extend(leaves);
            }
            prove = true;
            false
        });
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
        if prove {
            let pending = self.reflection_answers(pending);
            self.check_stated_requirements(at, callee, given, &condition, laws, &pending);
        }
    }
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
    use crate::body::Slot;
    for (unit, module) in program.modules.iter().enumerate() {
        let conditions = module
            .declarations
            .iter()
            .enumerate()
            .flat_map(|(index, declaration)| {
                [Slot::Requires, Slot::OrderCondition]
                    .into_iter()
                    .filter_map(move |slot| {
                        let (generics, clause) = holds::required_at(program, (unit, index), slot)?;
                        Some((declaration, generics, clause))
                    })
            });
        for (declaration, generics, clause) in conditions {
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

/// The laws of parameters that a call binds no function to, which have
/// either answer there (GEN-18, FN-8d).
struct LawSearch<'s, 'a> {
    /// The call.
    at: Location,
    callee: (usize, usize),
    generics: &'s [Argument],
    type_packs: &'s [hir::TypePackArgument],
    /// Judges the call with these answers, and reports it where refused.
    judge: &'s dyn Fn(&mut Typer<'a>, &[LawAnswer]),
    /// The first answers that leave the condition open and that the body's
    /// own `requires` does not settle.
    open: Option<Vec<LawAnswer>>,
}

/// What [`Typer::consistent_answers`] comes to.
enum AnswersFound {
    /// The call is met with these answers.
    Met(Vec<PredicateAnswer>),
    /// It is met with none, for the choices made for these predicates.
    Unmet(BTreeSet<usize>),
}

/// GEN-7c.2: no proof when the search cannot cover the admitted choices.
pub(super) const TRIAL_LIMIT: &str =
    "the analyser's limit on combinations of stated requirements was reached";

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
fn judgeable(
    program: &Program,
    callee: (usize, usize),
    generics: &[Argument],
    packs: &[hir::TypePackArgument],
) -> bool {
    all_known(generics)
        && (!packs.is_empty()
            || packed_struct(program, callee).is_none()
            || applied_packs(program, callee, generics).is_some())
}

/// GEN-10d: convert flat struct arguments to declaration slots once,
/// before trials, stated requirements and rejection records use them.
/// Without separate packs the solver itself settles written spreads.
pub(super) fn requirement_slots<'a>(
    program: &Program,
    callee: (usize, usize),
    arguments: &'a [Argument],
    packs: &[hir::TypePackArgument],
) -> Cow<'a, [Argument]> {
    if !packs.is_empty()
        && let Some(read) = packed_struct(program, callee)
    {
        return read.slotted_in(arguments, read.pack_widths(packs).as_deref());
    }
    Cow::Borrowed(arguments)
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
