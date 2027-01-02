//! Finite domains for declaration-time checking of generic calls (GEN-3,
//! GEN-7, GEN-17). Conjoined equalities link ordinary parameters and projected
//! pack members. Each admitted assignment is tried once per equality class.

use super::{
    ArmTerm, Categories, MemberChoices, PackPredicate, RequirementSource, StatedMemberTypes,
    StatedPackKey, StatedPackMember, category_holds, conjoined_relations, conjoined_terms,
    implied_terms, pack_view, solving::resolved_argument, stated_types::declared_value_types,
    strip_null_where_resolved, type_tests,
};
use crate::body::terms::{CollectionMode, Predicate};
use crate::constant::{ConstantSubstitution, QueryType};
use crate::declared::{names_parameter, same_type, substitute_within};
use crate::hir::{Expr, LocalId};
use crate::program::Binding;
use crate::substitution::{WEIGHT, stored_type_weight, stored_weight};
use crate::type_facts::{mentions_any, plain_value_type, stays_atomic};
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, Scalar, Type,
};
use crate::values::Typer;
use crate::values::equal_types::{EqualTypes, Slots, combinations};
use crate::values::fit::whole;
use crate::values::inference::mentions;
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::read_flow::nullable_payload;
use crate::values::{Fact, SourceUse, Written, operands::ungrouped};
use hgl_diagnostics::Location;
use std::borrow::{Borrow, Cow};
use std::rc::Rc;

/// A stated relation, whether it holds positively (`false` for a negated `!=`,
/// which means `==`), and inside an `each`, its binder and loop location.
struct DomainRelation {
    term: SourceUse,
    positive: bool,
    field: Option<(Location, Location)>,
}

impl DomainRelation {
    /// The positive predicate stated by this relation (`!(a != b)` is `a == b`).
    fn predicate(&self) -> Option<Predicate> {
        match (self.term.predicate(), self.positive) {
            (Some(predicate), true) => Some(predicate),
            (Some(Predicate::NotEqual), false) => Some(Predicate::Equal),
            _ => None,
        }
    }
}

/// The type that a trial gives the member of a pack at a key.
type MemberType = ((Location, Constant), Type);

impl Typer<'_> {
    /// ERR-12, TYPE-14: a guard proves presence only for a nullable value.
    pub(in crate::values) fn null_tests(&self, condition: &Expr) -> (Vec<Fact>, Vec<Fact>) {
        let nullable = |ty: &Type| nullable_payload(self.omission_removed(ty)).is_some();
        self.null_tests_with(condition, nullable)
    }

    /// TYPE-18: replay runs outside the hook and its guards. Capture the
    /// proved struct (EXPR-34) or the held value (FN-12, FN-20) here.
    fn captured_local_type(&self, local: LocalId) -> Cow<'_, Type> {
        if let Some(proved) = self.flow.proved_struct(local) {
            return Cow::Borrowed(proved);
        }
        // ERR-14: a whole-input alias reads the input under its bounds,
        // but only a guard of the written name can refine that read.
        let input = self.held_input(local).unwrap_or(local);
        let (ty, _) = self.read_type_by(input, local);
        if self.reads_payload(input) {
            return Cow::Owned(crate::values::held::held_type(
                self.env.program,
                self.omission_removed(&ty),
            ));
        }
        ty
    }

    /// Read under the declaration's bounds (ERR-12, TYPE-14). A `let`
    /// that holds the input has facts of its own (ERR-14), so use the
    /// name by which the local is read.
    pub(in crate::values) fn read_type_by(
        &self,
        local: LocalId,
        name: LocalId,
    ) -> (Cow<'_, Type>, bool) {
        let ty = &self.flow.locals()[local].ty;
        let present = self.flow.proves_presence(name);
        if present && let Some(read) = nullable_payload(self.omission_removed(ty)) {
            return (read, true);
        }
        (Cow::Borrowed(ty), present)
    }

    /// TYPE-18: read a cold operand with the types visible to the body.
    pub(in crate::values) fn type_query_operand(&mut self, query: &SourceUse) -> (Type, QueryType) {
        self.type_query_operand_with(query, |typer, local| typer.captured_local_type(local))
    }

    /// TYPE-18: remember the cold operands in a written expression.
    pub(in crate::values) fn remember_type_queries_in(&mut self, node: &SourceUse) {
        self.remember_type_queries_with(node, |typer, local| typer.captured_local_type(local));
    }

    /// TYPE-18, GEN-8: evaluate a deferred constant in the body's lexical scope.
    pub(in crate::values) fn resolve_deferred_constant(
        &mut self,
        expr_at: Location,
        written: Option<Written<'_>>,
        expected: Option<&Type>,
        place: Option<&str>,
    ) -> ConstantValue {
        self.resolve_deferred_constant_with(
            expr_at,
            written,
            expected,
            place,
            (
                |typer, local| typer.captured_local_type(local),
                |typer, node, text, place, at| {
                    typer.report_repeated_argument(node, text, place, at)
                },
            ),
        )
    }

    /// TYPE-9, TYPE-14, GEN-7d: a generic input whose admitted shapes are
    /// all non-ordinary has an omission marker, including during checking
    /// of the generic body.
    pub(in crate::values) fn omission_removed<'t>(&self, ty: &'t Type) -> &'t Type {
        let ty = ty.omission_removed_with(&|payload| {
            let shape = match payload {
                Type::Nullable(inner) => inner.as_ref(),
                other => other,
            };
            stays_atomic(payload)
                || category_holds(self.env.program, shape, Categories::ANY_STRUCT) == Some(true)
        });
        let Type::Nullable(payload) = ty else {
            return ty;
        };
        // TYPE-12: the fields of a struct may make it non-ordinary.
        let omits = |ty: &Type| super::super::omission_removed(self.env.program, ty) != ty;
        // GEN-7d, GEN-17: each admitted choice fixes the keys it names, so the
        // choices say more than the type does while a key is open.
        let projections = self.atomic_input_projections(ty);
        let omitted = if projections.is_empty() {
            omits(ty)
        } else {
            projections.iter().all(omits)
        };
        if omitted { payload } else { ty }
    }

    /// GEN-7d: projected shapes for an optional input under each admitted
    /// finite choice, where an `atomic` or a struct in it names a parameter: a
    /// struct's argument or key can decide what its `?` is (TYPE-12, GEN-17).
    /// No shapes where the proof is unavailable.
    pub(in crate::values) fn atomic_input_projections(&self, ty: &Type) -> Vec<Type> {
        if !matches!(ty, Type::Nullable(_))
            || !ty.any_part(
                &|part| match part {
                    Type::Atomic(inner) => names_parameter(inner),
                    Type::Named { .. } => mentions_any(part),
                    _ => false,
                },
                &|_| false,
            )
        {
            return Vec::new();
        }
        let domains = self.finite_domains();
        let memberships: Vec<_> = domains
            .memberships()
            .into_iter()
            .filter(|(at, _)| mentions(ty, &[*at]))
            .collect();
        if memberships.is_empty() {
            return Vec::new();
        }
        let trials = self.admitted_trials(&domains, &memberships);
        if trials.len() > crate::INSTANCES {
            return Vec::new();
        }
        trials
            .iter()
            .map(|trial| {
                let map: Vec<_> = trial.iter().map(|(at, argument)| (*at, argument)).collect();
                substitute_within(ty, &map)
            })
            .collect()
    }

    /// The finite choices that hold throughout this declaration's requirements.
    pub(in crate::values) fn finite_domains(&self) -> FiniteDomains {
        self.domains(false)
    }

    /// [`Self::finite_domains`], with the one type that `T is S` leaves where
    /// S is no abstract struct (GEN-3e, condition 3). Only a conversion is
    /// judged by it (GEN-7d).
    pub(super) fn conversion_domains(&self) -> FiniteDomains {
        self.domains(true)
    }

    /// Collect the implied relations and pair each quantified name with
    /// the selected field it constrains (GEN-10h).
    fn domain_relations(
        &self,
        condition: &SourceUse,
        own: &mut Vec<Location>,
    ) -> Vec<DomainRelation> {
        let mut stated = Vec::new();
        implied_terms(condition, true, &|term| term.relation(), &mut stated);
        let mut relations: Vec<_> = stated
            .into_iter()
            .map(|term| DomainRelation {
                term,
                positive: true,
                field: None,
            })
            .collect();
        // GEN-10h: each loop selects its own field. Only positive universal
        // bounds on this loop's subject constrain that selection.
        for field in self.flow.fields() {
            let Type::Parameter { at: subject, .. } = &field.over else {
                continue;
            };
            for fact in self.field_conditions(condition, *subject) {
                if !fact.term.relation() {
                    continue;
                }
                let name = fact.at();
                if !own.contains(&name) {
                    own.push(name);
                }
                relations.push(DomainRelation {
                    term: fact.term,
                    positive: true,
                    field: Some((name, field.at)),
                });
            }
        }
        relations
    }

    fn domains(&self, exact: bool) -> FiniteDomains {
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            // GEN-7c, condition 2: `const N: T` is stated without a `requires`.
            let mut domains = FiniteDomains::default();
            self.add_value_types(&mut domains, &[], &[]);
            return domains;
        };
        let mut domains = self.domains_in(&condition, exact, None);
        // GEN-10h: the cached field bound and operator selection both
        // consume these domains before a helper's combined trials.
        for field in self.flow.fields() {
            if let Some(index) = domains.group(&FiniteSlot::Parameter(field.at))
                && let Some(choices) = &mut domains.groups[index].choices
                && choices.len() <= crate::INSTANCES
            {
                choices.retain(|choice| self.admits_trial(&[(field.at, choice.clone())]));
            }
        }
        domains
    }

    /// GEN-3b.5, GEN-7d, GEN-13b: true where the relations of `arm` leave a
    /// parameter or the type of a value no surviving choice, either by an
    /// empty intersection or because every finite candidate is ruled out by
    /// the arm's exclusions (such as `type(N) == i64 && type(N) != i64`).
    pub(super) fn arm_contradictory(&self, arm: &[ArmTerm]) -> bool {
        let own = self.env.generic_locations();
        let relations: Vec<_> = arm
            .iter()
            .filter(|(term, holds)| {
                (*holds && term.relation())
                    || (!*holds && term.predicate() == Some(Predicate::NotEqual))
            })
            .map(|(term, holds)| DomainRelation {
                term: term.clone(),
                positive: *holds,
                field: None,
            })
            .collect();
        let domains = self.domains_of_relations(relations, &own, false, None, None);
        if domains.contradictory() {
            return true;
        }
        let singletons: Vec<(Location, &Argument)> = domains
            .groups
            .iter()
            .filter_map(|group| match group.choices.as_deref() {
                Some([only]) => Some((group, only)),
                _ => None,
            })
            .flat_map(|(group, only)| {
                group.slots.iter().filter_map(move |slot| match slot {
                    FiniteSlot::Parameter(at) | FiniteSlot::ValueType(at) => Some((*at, only)),
                    FiniteSlot::Member(..) => None,
                })
            })
            .collect();
        for group in &domains.groups {
            let Some(choices) = group.choices.as_deref() else {
                continue;
            };
            if choices.len() > crate::INSTANCES {
                continue;
            }
            let slots: Vec<Location> = group
                .slots
                .iter()
                .filter_map(|slot| match slot {
                    FiniteSlot::Parameter(at) | FiniteSlot::ValueType(at) => Some(*at),
                    FiniteSlot::Member(..) => None,
                })
                .collect();
            if slots.is_empty() {
                continue;
            }
            let survives = choices.iter().any(|choice| {
                let mut trial: Vec<(Location, &Argument)> =
                    slots.iter().map(|&at| (at, choice)).collect();
                for &(at, value) in &singletons {
                    if !trial.iter().any(|(seen, _)| *seen == at) {
                        trial.push((at, value));
                    }
                }
                self.admits_trial_in(&trial, arm)
            });
            if !survives {
                return true;
            }
        }
        false
    }

    /// Read one condition. A disjunction branch supplies the pack bounds
    /// it has already collected, so named keys use evidence from that branch.
    fn domains_in(
        &self,
        condition: &SourceUse,
        exact: bool,
        members: Option<&[StatedPackMember]>,
    ) -> FiniteDomains {
        let mut own = self.env.generic_locations();
        let relations = self.domain_relations(condition, &mut own);
        self.domains_of_relations(relations, &own, exact, members, Some(condition))
    }

    fn domains_of_relations(
        &self,
        relations: Vec<DomainRelation>,
        own: &[Location],
        exact: bool,
        members: Option<&[StatedPackMember]>,
        condition: Option<&SourceUse>,
    ) -> FiniteDomains {
        let mut domains = FiniteDomains::default();
        let mut present = Vec::new();
        let mut dependent = Vec::new();
        // Each `T is S` whose S names a parameter: what is left for that one
        // tells whether S is an abstract struct.
        let mut open_exact: Vec<(Location, Type)> = Vec::new();
        self.add_value_types(&mut domains, &relations, own);
        for relation in relations {
            let field = relation.field;
            let named = |at: Location| match field {
                Some((name, item)) if name == at => item,
                _ => at,
            };
            let predicate = relation.predicate();
            let is = predicate == Some(Predicate::Is);
            if relation.positive
                && (exact || !is)
                && let Some((at, choices)) =
                    self.stated_membership(&relation.term, own, true, field.map(|(name, _)| name))
            {
                let at = named(at);
                if let (true, [Argument::Type(only)]) = (is, choices.as_slice()) {
                    if mentions(only, own) {
                        open_exact.push((at, only.clone()));
                        continue;
                    }
                    if !self.exact_alone(only) {
                        continue;
                    }
                }
                let alternatives: Vec<_> = choices
                    .iter()
                    .map(|choice| TypeAlternative::of(choice, own))
                    .collect();
                if !(alternatives.iter()).all(|one| matches!(one, TypeAlternative::Fixed(_))) {
                    dependent.push((at, alternatives));
                } else {
                    domains.restrict(FiniteSlot::Parameter(at), admitted_identities(choices));
                }
                continue;
            }
            // GEN-3c, NUM-5: `M == 0.0` admits both zeros, as `M in {0.0}`
            // does. Any other constant is bound to M ([`Typer::bindings`]).
            if relation.positive
                && predicate == Some(Predicate::Equal)
                && let Some((at, constant)) = self.equal_constant(&relation.term, own)
                && other_signed_zero(&constant).is_some()
            {
                let zeros = admitted_identities(vec![Argument::Constant(constant)]);
                domains.restrict(FiniteSlot::Parameter(at), zeros);
                continue;
            }
            let Some((left, right)) = relation.term.predicate_pair() else {
                continue;
            };
            if predicate == Some(Predicate::Membership)
                && let Some(member) = self.present_member(&left, &right)
            {
                present.push(member);
                continue;
            }
            if predicate == Some(Predicate::Equal) {
                self.restrict_equal_types(
                    (&left, &right),
                    field,
                    own,
                    exact,
                    &mut domains,
                    &mut dependent,
                );
            } else if relation.positive
                && let Some(StatedPackMember {
                    pack,
                    key: StatedPackKey::One(key),
                    types: StatedMemberTypes::Alternatives(types),
                    ..
                }) = self.stated_member_membership(&relation.term)
                && types.iter().all(|ty| !mentions(ty, own))
            {
                domains.restrict(
                    FiniteSlot::Member(pack, key),
                    types.into_iter().map(Argument::Type).collect(),
                );
            }
        }
        if !present.is_empty() {
            let collected;
            let members = match members {
                Some(members) => members,
                None => {
                    collected = self.stated_pack_members();
                    &collected
                }
            };
            self.apply_present_member_bounds(&mut domains, &present, own, members);
        }
        // GEN-3e.3: `T is U` leaves the types of U once each that is left is
        // known to be no abstract struct. One such bound can settle another.
        loop {
            let mut bounded = domains.clone();
            self.bound_booleans(&mut bounded, &dependent);
            bounded.add_dependent_memberships(dependent.clone());
            let waiting = open_exact.len();
            if let Some(condition) = condition {
                open_exact.retain(|(at, only)| {
                    let alone = self.exact_as_left(condition, &bounded, only);
                    if alone {
                        let only = Argument::Type(only.clone());
                        dependent.push((*at, vec![TypeAlternative::of(&only, own)]));
                    }
                    !alone
                });
            }
            if open_exact.len() == waiting {
                return bounded;
            }
        }
    }

    /// Record a type equality relation (`T == U` or `T == Concrete`) in `domains`
    /// or `dependent`.
    fn restrict_equal_types(
        &self,
        (left, right): (&SourceUse, &SourceUse),
        field: Option<(Location, Location)>,
        own: &[Location],
        exact: bool,
        domains: &mut FiniteDomains,
        dependent: &mut Vec<(Location, Vec<TypeAlternative>)>,
    ) {
        let written = |node: &SourceUse| {
            let node = node.ungrouped();
            self.env.written_of(node.owner, node.used)
        };
        let (Some(left), Some(right)) = (written(left), written(right)) else {
            return;
        };
        let named = |at: Location| match field {
            Some((name, item)) if name == at => item,
            _ => at,
        };
        let restrict = |domains: &mut FiniteDomains, slot, ty: &Type| {
            if whole(ty) && !mentions(ty, own) {
                domains.restrict(slot, vec![Argument::Type(ty.clone())]);
            }
        };
        let slot = |ty: &Type| match FiniteSlot::from_type(ty) {
            Some(FiniteSlot::Parameter(at)) => Some(FiniteSlot::Parameter(named(at))),
            other => other,
        };
        match (slot(left), slot(right)) {
            (Some(a), Some(b)) => domains.join(a, b),
            // GEN-7d.1: `T == list<U>` says as much as `T in {list<U>}`.
            (Some(FiniteSlot::Parameter(at)), None)
                if exact && mentions(right, own) && !self.names_a_pack(right) =>
            {
                let written = Argument::Type(right.clone());
                dependent.push((at, vec![TypeAlternative::of(&written, own)]));
            }
            (None, Some(FiniteSlot::Parameter(at)))
                if exact && mentions(left, own) && !self.names_a_pack(left) =>
            {
                let written = Argument::Type(left.clone());
                dependent.push((at, vec![TypeAlternative::of(&written, own)]));
            }
            (Some(slot), None) => restrict(domains, slot, right),
            (None, Some(slot)) => restrict(domains, slot, left),
            (None, None) => {}
        }
    }

    /// GEN-13b, GEN-7c, condition 2: what `relations` and the signature say of
    /// the type of a value parameter. `type(N) == T`, `type(M) == type(N)` and
    /// `const N: T` make two types one. A list says something only where each
    /// type in it is plain: a value of any other type can be passed on as one of
    /// another.
    fn add_value_types(
        &self,
        domains: &mut FiniteDomains,
        relations: &[DomainRelation],
        own: &[Location],
    ) {
        let slot = |node: &SourceUse| {
            let node = node.ungrouped();
            if let Some(at) = super::queried_parameter(self.env.program, &node) {
                return own.contains(&at).then_some(FiniteSlot::ValueType(at));
            }
            let slot = FiniteSlot::from_type(self.env.written_of(node.owner, node.used)?)?;
            let (FiniteSlot::Parameter(at) | FiniteSlot::Member(at, _)) = &slot else {
                return None;
            };
            (own.contains(at) && self.own_value_parameter(&node).is_none()).then_some(slot)
        };
        let plain = |node: &SourceUse| {
            let node = node.ungrouped();
            let ty = self.env.written_of(node.owner, node.used)?;
            let ty = strip_null_where_resolved(ty.clone());
            plain_value_type(&ty).then_some(Argument::Type(ty))
        };
        for relation in relations.iter().filter(|relation| relation.field.is_none()) {
            let Some((left, right)) = relation.term.predicate_pair() else {
                continue;
            };
            let others: Vec<_> = match relation.predicate() {
                Some(Predicate::Equal) => vec![right],
                Some(Predicate::Membership) if right.ungrouped().constraint_set() => {
                    right.ungrouped().parts().collect()
                }
                _ => continue,
            };
            let asks = |node: &SourceUse| node.ungrouped().type_query_operand();
            if !asks(&left) && !others.iter().any(asks) {
                continue;
            }
            if let [other] = others.as_slice()
                && let (Some(one), Some(other)) = (slot(&left), slot(other))
            {
                domains.join(one, other);
                continue;
            }
            let (subject, listed) = match others.as_slice() {
                [other] if asks(other) => (slot(other), vec![&left]),
                _ => (slot(&left), others.iter().collect()),
            };
            let types: Option<Vec<_>> = listed.into_iter().map(plain).collect();
            if let (Some(subject @ FiniteSlot::ValueType(_)), Some(types)) = (subject, types) {
                domains.restrict(subject, types);
            }
        }
        for generic in &self.env.signature.generics {
            let GenericKind::Value(declared) = &generic.kind else {
                continue;
            };
            let value = FiniteSlot::ValueType(generic.at);
            if let Some(linked) = FiniteSlot::from_type(declared) {
                domains.join(value, linked);
            } else if plain_value_type(declared) && domains.group(&value).is_some() {
                domains.restrict(value, vec![Argument::Type(declared.clone())]);
            }
        }
    }

    /// GEN-3e, condition 3: whether `T is only` holds for that type alone.
    /// Read as resolved: `strip_null(Shape?)` is the abstract `Shape`
    /// (GEN-3d).
    fn exact_alone(&self, only: &Type) -> bool {
        let only = strip_null_where_resolved(only.clone());
        category_holds(self.env.program, &only, Categories::ABSTRACT_STRUCT) == Some(false)
    }

    /// GEN-3b.5, GEN-3e: [`Self::exact_alone`] of `only`, which names
    /// parameters, with each combination that the `requires` leaves for them
    /// in place.
    fn exact_as_left(&self, condition: &SourceUse, domains: &FiniteDomains, only: &Type) -> bool {
        let generics = &self.env.signature.generics;
        let named: Vec<_> = (generics.iter().map(|generic| generic.at))
            .filter(|at| mentions(only, &[*at]))
            .collect();
        let memberships = domains.memberships();
        if !(named.iter()).all(|at| memberships.iter().any(|(of, _)| of == at)) {
            return false;
        }
        let exact_with = |choices: &[(Location, Vec<Argument>)]| {
            let trials = self.admitted_trials(domains, choices);
            !trials.is_empty()
                && trials.len() <= crate::INSTANCES
                && trials.iter().all(|trial| {
                    let given: Vec<_> = trial.iter().map(|(at, one)| (*at, one)).collect();
                    self.exact_alone(&substitute_within(only, &given))
                })
        };
        let of = |wanted: &dyn Fn(&Location) -> bool| -> Vec<_> {
            (memberships.iter().filter(|(at, _)| wanted(at)).cloned()).collect()
        };
        // What the named parameters can be on their own often tells, and
        // keeps a long chain of `A is B && B is C` from multiplying the
        // choices of each before the first two are joined.
        exact_with(&of(&|at| named.contains(at))) || {
            let related = self.related_parameters(condition, generics, named.iter().copied());
            exact_with(&of(&|at| related.contains(at)))
        }
    }

    /// GEN-3, GEN-7c, condition 2: a `const t: bool` that an alternative names,
    /// as `A in {Box<t>}` does, is `true` or `false` without a condition that
    /// says so.
    fn bound_booleans(
        &self,
        domains: &mut FiniteDomains,
        dependent: &[(Location, Vec<TypeAlternative>)],
    ) {
        for generic in &self.env.signature.generics {
            let named = || {
                let mut alternatives = dependent.iter().flat_map(|(_, one)| one);
                alternatives.any(|one| one.parameters().contains(&generic.at))
            };
            if generic.kind != GenericKind::Value(Type::Scalar(Scalar::Bool))
                || !named()
                || domains.parameter_choices(generic.at).is_some()
            {
                continue;
            }
            let values = [true, false].map(|value| {
                Argument::Constant(Constant {
                    text: value.to_string(),
                    value: ConstantValue::Bool(value),
                })
            });
            domains.restrict(FiniteSlot::Parameter(generic.at), values.to_vec());
        }
    }

    /// Positive equality and membership constrain a GEN-17 member's
    /// type. An `each` over the same pack's keys or types constrains every
    /// member (GEN-10).
    pub(super) fn stated_pack_members(&self) -> Vec<StatedPackMember> {
        if !self
            .env
            .signature
            .generics
            .iter()
            .any(|slot| matches!(slot.kind, GenericKind::Pack { .. }))
        {
            return Vec::new();
        }
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return Vec::new();
        };
        let mut members = self.pack_members_in(&condition);
        members.extend(self.entry_members());
        members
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
            let Some(pack) = self.viewed_pack(&view, &name) else {
                continue;
            };
            let bound = Location::new(self.env.file, bound.span);
            // GEN-10: the name bound over `types(Ts)` is each member's type.
            if of_types {
                let mut relations = Vec::new();
                conjoined_relations(&body, &mut relations);
                for relation in relations {
                    let types = self.stated_element_bound(&relation, bound);
                    members.extend(types.map(|types| StatedPackMember {
                        pack: pack.at,
                        key: StatedPackKey::Every(bound),
                        types,
                        unless: Vec::new(),
                    }));
                }
            } else if let Some(each) = self.pack_predicate(&term) {
                self.keyed_bounds(&each, &body, &[], &mut members);
            }
        }
        members
    }

    /// GEN-10, GEN-15: the bounds that `node`, a part of the body of `each`,
    /// states of the member under its key. They are of the keys that fail each
    /// of `unless`, the other sides of the `||` around it:
    /// `k == 0 || Us[k] in {str} && Us[k] == str` has two, of each key but 0.
    fn keyed_bounds(
        &self,
        each: &PackPredicate,
        node: &SourceUse,
        unless: &[SourceUse],
        members: &mut Vec<StatedPackMember>,
    ) {
        let node = node.condition_term();
        match (node.predicate(), node.predicate_pair()) {
            (Some(Predicate::And), Some((left, right))) => {
                self.keyed_bounds(each, &left, unless, members);
                self.keyed_bounds(each, &right, unless, members);
            }
            (Some(Predicate::Or), Some((left, right))) => {
                for (side, other) in [(&left, &right), (&right, &left)] {
                    let unless = [unless, std::slice::from_ref(other)].concat();
                    self.keyed_bounds(each, side, &unless, members);
                }
            }
            _ if node.relation() => {
                let Some(mut member) = self.stated_member_bound(&node) else {
                    return;
                };
                let of_key = matches!(&member.key, StatedPackKey::One(key)
                    if matches!(key.value, ConstantValue::Parameter { at, .. } if at == each.bound));
                if member.pack == each.pack && of_key {
                    member.key = StatedPackKey::Every(each.bound);
                    member.unless = (unless.iter())
                        .map(|body| PackPredicate {
                            name: each.name.clone(),
                            body: body.clone(),
                            ..*each
                        })
                        .collect();
                    members.push(member);
                }
            }
            _ => {}
        }
    }

    /// GEN-10, GEN-15: whether `member`, what an `each` states of the keys that
    /// it asks nothing else of, is stated of `key`.
    pub(super) fn bounds_key(
        &self,
        member: &StatedPackMember,
        given: &[(Location, &Argument)],
        key: &Constant,
        by_position: bool,
    ) -> bool {
        (member.unless.iter())
            .all(|other| !other.admits(self, given, key, by_position, &Type::Unknown))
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
                    unless: Vec::new(),
                })
            })
            .collect()
    }

    /// Resolve branch-local singleton bounds before joining the alternatives.
    /// Closed types can be compared even when the quantified keys have
    /// different binding sites.
    fn closed_pack_bounds(&self, condition: &SourceUse) -> Vec<(Location, Location, Vec<Type>)> {
        let members = self.pack_members_in(condition);
        let domains = self.domains_in(condition, false, Some(&members));
        let given: Vec<_> = domains
            .parameter_memberships()
            .filter_map(|(at, choices)| match choices {
                [one @ Argument::Type(ty)] if type_tests::closed(ty) => Some((at, one)),
                _ => None,
            })
            .collect();
        let mut bounds: Vec<(Location, Location, Vec<Type>)> = Vec::new();
        for member in members {
            let StatedPackKey::Every(key) = member.key else {
                continue;
            };
            if !member.unless.is_empty() {
                continue;
            }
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
    pub(super) fn stated_member_bound(&self, relation: &SourceUse) -> Option<StatedPackMember> {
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
            unless: Vec::new(),
        })
    }

    /// The types one GEN-3 relation states for the name that a quantifier
    /// over `types(Ts)` binds at `bound`: `T == i64`, `T in {i64, str}`.
    pub(super) fn stated_element_bound(
        &self,
        relation: &SourceUse,
        bound: Location,
    ) -> Option<StatedMemberTypes> {
        if relation.predicate() == Some(Predicate::NotEqual) {
            return None;
        }
        Self::compared_element_types(relation, bound, |node| {
            self.env.written_of(node.owner, node.used)
        })
    }

    /// GEN-3, GEN-10a: types distinguished by an entry test. An inequality
    /// distinguishes the same type as an equality without stating a bound.
    pub(super) fn compared_element_types<'t>(
        relation: &SourceUse,
        bound: Location,
        written: impl Fn(&SourceUse) -> Option<&'t Type>,
    ) -> Option<StatedMemberTypes> {
        let (left, right) = relation.predicate_pair()?;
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
            Predicate::Equal | Predicate::NotEqual if element(&left) => {
                readable(&right).map(StatedMemberTypes::Equal)
            }
            Predicate::Equal | Predicate::NotEqual if element(&right) => {
                readable(&left).map(StatedMemberTypes::Equal)
            }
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

    /// A positive named key in arg_keys(Ps) guarantees that Ps[key] exists
    /// (GEN-17). The universal on its own also admits an empty pack.
    fn present_member(&self, left: &SourceUse, right: &SourceUse) -> Option<(Location, Constant)> {
        let (view, name) = pack_view(right.clone())?;
        let left = ungrouped(left.clone());
        if view.bare_name() != Some("arg_keys") || !(left.named_type() || left.is_name()) {
            return None;
        }
        let Binding::Local { at, .. } = self.binding(&name)? else {
            return None;
        };
        let pack = self
            .env
            .signature
            .generics
            .iter()
            .find(|slot| slot.at == *at && matches!(slot.kind, GenericKind::Pack { .. }))?;
        let key = self.typed_value(left.view(), None).ok()?;
        if !matches!(key.ty(), Some(Type::Scalar(Scalar::I64 | Scalar::Str))) {
            return None;
        }
        Some((
            pack.at,
            Constant {
                text: left.text().to_string(),
                value: key.value,
            },
        ))
    }

    fn apply_present_member_bounds(
        &self,
        domains: &mut FiniteDomains,
        present: &[(Location, Constant)],
        own: &[Location],
        members: &[StatedPackMember],
    ) {
        for member in members {
            let StatedPackKey::Every(bound) = member.key else {
                continue;
            };
            for (_, key) in present.iter().filter(|(pack, key)| {
                *pack == member.pack && self.bounds_key(member, &[], key, false)
            }) {
                let slot = FiniteSlot::Member(member.pack, key.clone());
                if let StatedMemberTypes::Equal(Type::Parameter { at, .. }) = &member.types {
                    domains.join(slot, FiniteSlot::Parameter(*at));
                } else {
                    let given = Argument::Constant(key.clone());
                    let types: Vec<_> = member
                        .types
                        .values()
                        .iter()
                        .map(|ty| substitute_within(ty, &[(bound, &given)]))
                        .collect();
                    if types.iter().all(|ty| whole(ty) && !mentions(ty, own)) {
                        domains.restrict(slot, types.into_iter().map(Argument::Type).collect());
                    }
                }
            }
        }
    }
}

/// Each positive equality connects two declaration identities. Distinct
/// reflected keys share evidence only when the declaration equates them.
#[derive(Clone)]
enum FiniteSlot {
    Parameter(Location),
    Member(Location, Constant),
    /// The type of a value parameter, `type(N)` (GEN-13b).
    ValueType(Location),
}

impl FiniteSlot {
    fn from_type(ty: &Type) -> Option<Self> {
        match ty {
            Type::Parameter { at, .. } => Some(Self::Parameter(*at)),
            Type::PackMember { pack, key, .. } => Some(Self::Member(*pack, key.clone())),
            _ => None,
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Parameter(a), Self::Parameter(b)) | (Self::ValueType(a), Self::ValueType(b)) => {
                a == b
            }
            (Self::Member(a, k), Self::Member(b, j)) => {
                a == b && k.value.same(&j.value) == Some(true)
            }
            _ => false,
        }
    }
}

#[derive(Clone, Default)]
struct FiniteDomain {
    slots: Vec<FiniteSlot>,
    choices: Option<Vec<Argument>>,
}

impl FiniteDomain {
    /// GEN-13b: the type of a value of this class, where no list bounds it: the
    /// parameter or the pack member that it is linked to, or a type that stands
    /// for no other. An empty span is where no name is written.
    fn linked_type(&self, generics: &[GenericParameter]) -> Option<Type> {
        let name = |at: &Location| {
            let generic = generics.iter().find(|generic| generic.at == *at)?;
            Some(generic.name.clone())
        };
        let written = self.slots.iter().find_map(|slot| match slot {
            FiniteSlot::Parameter(at) => Some(Type::Parameter {
                name: name(at)?,
                at: *at,
            }),
            FiniteSlot::Member(pack, key) => Some(crate::values::pack_lengths::pack_member_at(
                (*pack, &name(pack)?),
                &key.text,
                key.value.clone(),
            )),
            FiniteSlot::ValueType(_) => None,
        });
        written.or_else(|| {
            let Some(FiniteSlot::ValueType(at)) = self.slots.first() else {
                return None;
            };
            let at = Location::new(at.file, hgl_source::Span::empty(at.span.start));
            let name = "type".to_string();
            Some(Type::Parameter { name, at })
        })
    }

    fn intersect(bound: &mut Option<Vec<Argument>>, choices: Vec<Argument>) {
        if let Some(bound) = bound {
            bound.retain(|arg| {
                choices
                    .iter()
                    .any(|other| equal_members(arg, other) != Some(false))
            });
            // Equal values may still be distinct constants when the body
            // computes with them (NUM-5, UNIT-13). Keep each stated sign.
            for choice in choices {
                if let Argument::Constant(value) = &choice
                    && bound
                        .iter()
                        .any(|arg| equal_members(arg, &choice) == Some(true))
                    && !bound.iter().any(|arg| {
                        matches!(arg, Argument::Constant(other)
                        if other.value.same(&value.value) == Some(true))
                    })
                {
                    bound.push(choice);
                }
            }
        } else {
            *bound = Some(choices);
        }
    }
}

/// Every instance identity a finite membership of constants, or an equality
/// with one, admits.
///
/// Each uses language equality (GEN-3, UNIT-13), so a written zero
/// admits both signed zeros while they stay two constants (NUM-5,
/// UNIT-13), and so two instances of a generic declaration (GEN-13). The
/// body is checked under each (GEN-7): `positive<1.0 / M>` holds for
/// `M = 0.0` and fails for `M = -0.0`.
pub(in crate::values) fn admitted_identities(choices: Vec<Argument>) -> Vec<Argument> {
    let mut admitted = choices;
    let mut opposite = Vec::new();
    for choice in &admitted {
        let Argument::Constant(constant) = choice else {
            continue;
        };
        let Some(other) = other_signed_zero(constant) else {
            continue;
        };
        let known = admitted.iter().chain(&opposite).any(|known| {
            matches!((known, &other), (Argument::Constant(known), Argument::Constant(other))
                if known.value.same(&other.value) == Some(true))
        });
        if !known {
            opposite.push(other);
        }
    }
    admitted.extend(opposite);
    admitted
}

/// The other signed-zero identity of a written `f64` zero, if it is one.
pub(super) fn other_signed_zero(constant: &Constant) -> Option<Argument> {
    let ConstantValue::Float(value) = &constant.value else {
        return None;
    };
    if *value != 0.0 {
        return None;
    }
    let (text, value) = if value.is_sign_negative() {
        ("0.0", 0.0)
    } else {
        ("-0.0", -0.0)
    };
    Some(Argument::Constant(Constant {
        text: text.to_string(),
        value: ConstantValue::Float(value),
    }))
}

/// A written membership uses language equality for constant values (GEN-3,
/// UNIT-13). This includes equal signed zeros and excludes NaN.
fn equal_members(left: &Argument, right: &Argument) -> Option<bool> {
    match (left, right) {
        (Argument::Type(left), Argument::Type(right)) => same_type(left, right),
        (Argument::Constant(left), Argument::Constant(right)) => left.value.equals(&right.value),
        _ => Some(left == right),
    }
}

/// One member of a set of types. A bare type parameter of this declaration
/// depends on its own domain, and so does a type written with some, `list<U>`,
/// on the domain of each.
#[derive(Clone)]
enum TypeAlternative {
    Parameter(Location),
    Written(Type, Vec<Location>),
    Fixed(Argument),
}

impl TypeAlternative {
    fn of(choice: &Argument, own: &[Location]) -> Self {
        match choice {
            Argument::Type(Type::Parameter { at, .. }) if own.contains(at) => Self::Parameter(*at),
            Argument::Type(ty) if mentions(ty, own) => {
                let named = own.iter().copied().filter(|at| mentions(ty, &[*at]));
                Self::Written(ty.clone(), named.collect())
            }
            _ => Self::Fixed(resolved_argument(choice.clone())),
        }
    }

    /// The parameters of this declaration that the alternative names.
    fn parameters(&self) -> &[Location] {
        match self {
            Self::Parameter(at) => std::slice::from_ref(at),
            Self::Written(_, named) => named,
            Self::Fixed(_) => &[],
        }
    }
}

/// GEN-3b: the subject and all parameters its alternatives depend on.
fn membership_parameters(
    subject: Location,
    alternatives: &[TypeAlternative],
) -> impl Iterator<Item = Location> + '_ {
    let named = alternatives.iter().flat_map(TypeAlternative::parameters);
    std::iter::once(subject).chain(named.copied())
}

/// `ty` with what `given` binds in place, read as a call of the declaration
/// reads it (GEN-3).
fn with_bound(ty: &Type, given: &[(Location, &Argument)], room: &mut usize) -> Option<Argument> {
    // GEN-7d, GEN-10: charge all copies before substitution, including
    // those of a long argument common to every trial of a written type.
    *room = room.checked_sub(stored_type_weight(ty, given))?;
    Some(Argument::Type(strip_null_where_resolved(
        substitute_within(ty, given),
    )))
}

/// Size of a product before any of its combinations are copied.
fn trial_count<K, V>(groups: &[(K, Vec<V>)]) -> usize {
    groups
        .iter()
        .fold(1usize, |all, (_, one)| all.saturating_mul(one.len()))
}

/// A conjunction's finite bounds on ordinary parameters and named members.
/// Absence of a finite bound differs from an empty intersection (GEN-3, GEN-7).
#[derive(Clone, Default)]
pub(in crate::values) struct FiniteDomains {
    groups: Vec<FiniteDomain>,
    dependent: Vec<(Location, Vec<TypeAlternative>)>,
}

impl FiniteDomains {
    /// GEN-7d.1, GEN-10h.1: keep exact type relationships for parameters
    /// and selected fields even when there are no finite choices to enumerate.
    /// `None` where nothing satisfies all of them (GEN-3b.5).
    /// `equal` has the values that the `requires` equates.
    pub(super) fn equal_types(
        &self,
        mut equal: Vec<(Argument, Argument)>,
        slots: &Slots<'_>,
    ) -> Option<EqualTypes> {
        let parameter = |at: Location| {
            let (_, own) = slots.parameters.iter().find(|(slot, _)| *slot == at)?;
            Some(own.clone())
        };
        for group in &self.groups {
            let mut own = group.slots.iter().filter_map(|slot| match slot {
                FiniteSlot::Parameter(at) => parameter(*at),
                FiniteSlot::Member(..) | FiniteSlot::ValueType(_) => None,
            });
            if let Some(first) = own.next() {
                equal.extend(own.map(|other| (first.clone(), other)));
            }
        }
        for (at, alternatives) in &self.dependent {
            if let [TypeAlternative::Written(ty, _)] = alternatives.as_slice()
                && whole(ty)
                && let Some(subject) = parameter(*at)
            {
                // `P == list<T> && P == list<i64>`: the one type listed for P
                // is equal to what is written for it as well.
                if let Some([only @ Argument::Type(_)]) = self.parameter_choices(*at) {
                    equal.push((subject.clone(), only.clone()));
                }
                equal.push((subject, Argument::Type(ty.clone())));
            }
        }
        let known = EqualTypes::of(equal, slots)?;
        let listed = |at| self.parameter_choices(at).map(<[_]>::to_vec);
        known.admit(listed, slots).then_some(known)
    }

    fn group(&self, slot: &FiniteSlot) -> Option<usize> {
        self.groups
            .iter()
            .position(|domain| domain.slots.iter().any(|member| member.same(slot)))
    }

    fn insert(&mut self, slot: FiniteSlot) -> usize {
        if let Some(group) = self.group(&slot) {
            return group;
        }
        self.groups.push(FiniteDomain {
            slots: vec![slot],
            choices: None,
        });
        self.groups.len() - 1
    }

    fn join(&mut self, left: FiniteSlot, right: FiniteSlot) {
        let first = self.insert(left);
        let second = self.insert(right);
        if first == second {
            return;
        }
        let (first, second) = (first.min(second), first.max(second));
        let other = self.groups.remove(second);
        self.groups[first].slots.extend(other.slots);
        if let Some(choices) = other.choices {
            FiniteDomain::intersect(&mut self.groups[first].choices, choices);
        }
    }

    /// Bounds `slot` by `choices`. A type is kept as it is read, so that a
    /// trial supplies `bool` for `atomic<strip_null(bool?)>` (GEN-3d, TYPE-9).
    fn restrict(&mut self, slot: FiniteSlot, choices: Vec<Argument>) {
        let choices = choices.into_iter().map(resolved_argument).collect();
        let index = self.insert(slot);
        FiniteDomain::intersect(&mut self.groups[index].choices, choices);
    }

    /// Expand T in {U, f64} or T in {list<U>, f64} only when every named alternative has a
    /// nonempty finite domain. Repeated intersections can narrow a source
    /// after it was first read, so propagate until all bounds are stable.
    fn add_dependent_memberships(
        &mut self,
        mut memberships: Vec<(Location, Vec<TypeAlternative>)>,
    ) {
        if memberships.is_empty() {
            return;
        }
        let independent = self.groups.clone();
        loop {
            self.propagate_memberships(&memberships);
            // An impossible source supplies no evidence. If a later
            // intersection ruled it out, withdraw all bounds that relied
            // on it. Independent facts about the subject still hold.
            let before = memberships.len();
            memberships.retain(|(_, alternatives)| {
                !alternatives.iter().any(|alternative| {
                    self.alternative_choices(alternative)
                        .is_some_and(|choices| choices.is_empty())
                })
            });
            if before == memberships.len() {
                break;
            }
            self.groups.clone_from(&independent);
        }
        self.dependent = memberships;
    }

    fn propagate_memberships(&mut self, memberships: &[(Location, Vec<TypeAlternative>)]) {
        loop {
            let mut changed = false;
            for (parameter, alternatives) in memberships {
                if let Some(other) = self.only_possible_parameter(*parameter, alternatives) {
                    let left = self.insert(FiniteSlot::Parameter(*parameter));
                    let right = self.insert(FiniteSlot::Parameter(other));
                    if left != right {
                        self.join(
                            FiniteSlot::Parameter(*parameter),
                            FiniteSlot::Parameter(other),
                        );
                        changed = true;
                    }
                }
                let Some(choices) = self.expand_alternatives(alternatives) else {
                    continue;
                };
                let index = self.insert(FiniteSlot::Parameter(*parameter));
                let bound = &mut self.groups[index].choices;
                let before = bound.as_ref().map(Vec::len);
                FiniteDomain::intersect(bound, choices);
                changed |= before != bound.as_ref().map(Vec::len);
            }
            if !changed {
                break;
            }
        }
    }

    /// If T cannot be any alternative other than U, this membership
    /// establishes T == U. In particular T in {U} always links them.
    fn only_possible_parameter(
        &self,
        at: Location,
        alternatives: &[TypeAlternative],
    ) -> Option<Location> {
        let choices = self.parameter_choices(at);
        let mut required = None;
        for alternative in alternatives {
            let values = self.alternative_choices(alternative);
            if let (Some(choices), Some(values)) = (choices, values)
                && !choices.iter().any(|ty| {
                    values
                        .iter()
                        .any(|other| equal_members(ty, other) != Some(false))
                })
            {
                continue;
            }
            let TypeAlternative::Parameter(at) = alternative else {
                return None;
            };
            let at = *at;
            if required.is_some_and(|prior| prior != at) {
                return None;
            }
            required = Some(at);
        }
        required
    }

    /// Finite choices after intersecting the bounds on this slot.
    pub(in crate::values) fn parameter_choices(&self, at: Location) -> Option<&[Argument]> {
        let index = self.group(&FiniteSlot::Parameter(at))?;
        self.groups[index].choices.as_deref()
    }

    fn alternative_choices<'a>(
        &'a self,
        alternative: &'a TypeAlternative,
    ) -> Option<Cow<'a, [Argument]>> {
        match alternative {
            TypeAlternative::Parameter(at) => self.parameter_choices(*at).map(Cow::Borrowed),
            TypeAlternative::Written(ty, named) => self.written_choices(ty, named).map(Cow::Owned),
            TypeAlternative::Fixed(other) => Some(Cow::Borrowed(std::slice::from_ref(other))),
        }
    }

    /// The types that `ty` can be, one for each choice of the parameters it
    /// names. No bound follows if a domain is missing, there are too many
    /// trials, or their combined storage exceeds the limit (GEN-7d, GEN-10).
    fn written_choices(&self, ty: &Type, named: &[Location]) -> Option<Vec<Argument>> {
        let choices = named
            .iter()
            .map(|at| Some((*at, self.parameter_choices(*at)?.iter().collect::<Vec<_>>())))
            .collect::<Option<Vec<_>>>()?;
        if trial_count(&choices) > crate::INSTANCES {
            return None;
        }
        // Parameters of one class have one choice between them.
        let trials = self.trials(
            &choices,
            |at| self.group(&FiniteSlot::Parameter(*at)),
            |one, other| equal_members(one, other),
        );
        let mut room = WEIGHT;
        trials
            .iter()
            .map(|trial| with_bound(ty, trial, &mut room))
            .collect()
    }

    fn expand_alternatives(&self, alternatives: &[TypeAlternative]) -> Option<Vec<Argument>> {
        let mut choices = Vec::new();
        // GEN-7d, GEN-10: several alternatives may each fit alone.
        // Charge their union once per distinct choice. Move written
        // choices and copy borrowed ones only after they fit.
        let mut room = WEIGHT;
        let mut keep = |value: Cow<'_, Argument>| {
            if !choices
                .iter()
                .any(|known| equal_members(known, &value) == Some(true))
            {
                room = room.checked_sub(stored_weight(&value, &[]))?;
                choices.push(value.into_owned());
            }
            Some(())
        };
        for alternative in alternatives {
            let values = self.alternative_choices(alternative)?;
            if values.is_empty() {
                return None;
            }
            match values {
                Cow::Owned(values) => values.into_iter().try_for_each(|v| keep(Cow::Owned(v)))?,
                Cow::Borrowed(values) => values.iter().try_for_each(|v| keep(Cow::Borrowed(v)))?,
            }
        }
        Some(choices)
    }

    /// GEN-3b.5: whether the bounds on one class have no type or constant in
    /// common, so that no combination is left. [`Self::memberships`] lists only
    /// ordinary parameters and does not tell this of a pack member, or of the
    /// type of a value (GEN-13b).
    pub(in crate::values) fn contradictory(&self) -> bool {
        let mut choices = self.groups.iter().map(|domain| &domain.choices);
        choices.any(|choices| choices.as_ref().is_some_and(Vec::is_empty))
    }

    /// GEN-10h, GEN-7d: a selected field has no generic read in the
    /// declaration. Keep it in the same trial as the types that constrain it.
    pub(super) fn link_trial_parameters(&self, links: &mut super::equated::ParameterLinks) {
        for domain in &self.groups {
            links.connect(domain.slots.iter().filter_map(|slot| match slot {
                FiniteSlot::Parameter(at) => Some(*at),
                FiniteSlot::Member(..) | FiniteSlot::ValueType(_) => None,
            }));
        }
        // GEN-7d.1: `T == list<U>` relates the choices of T and U
        // without putting the two types in the same equality class.
        for (subject, alternatives) in &self.dependent {
            links.connect(membership_parameters(*subject, alternatives));
        }
    }

    /// The finite alternatives of each ordinary parameter relevant to a trial.
    pub(in crate::values) fn memberships(&self) -> Vec<(Location, Vec<Argument>)> {
        self.parameter_memberships()
            .map(|(at, choices)| (at, choices.to_vec()))
            .collect()
    }

    /// GEN-3e, GEN-7d, GEN-10: share each argument across the struct
    /// and conversion trials that select it. Conversion trials can
    /// outlive these temporary finite domains.
    pub(super) fn shared_memberships(&self) -> Vec<(Location, Vec<Rc<Argument>>)> {
        let mut memberships = Vec::new();
        for domain in &self.groups {
            let Some(choices) = &domain.choices else {
                continue;
            };
            // Aliases in this class also select from the same allocation.
            let shared: Vec<_> = choices.iter().cloned().map(Rc::new).collect();
            for slot in &domain.slots {
                if let FiniteSlot::Parameter(at) = slot {
                    memberships.push((*at, shared.clone()));
                }
            }
        }
        memberships
    }

    /// Finite ordinary parameter domains, borrowed while the caller reads them.
    pub(super) fn parameter_memberships(&self) -> impl Iterator<Item = (Location, &[Argument])> {
        self.groups
            .iter()
            .filter_map(|domain| Some((domain.choices.as_deref()?, &domain.slots)))
            .flat_map(|(choices, slots)| {
                slots.iter().filter_map(move |slot| match slot {
                    FiniteSlot::Parameter(at) => Some((*at, choices)),
                    FiniteSlot::Member(..) | FiniteSlot::ValueType(_) => None,
                })
            })
    }

    /// A trial can make two source keys denote the same member. Unite their
    /// classes before checking any of the call's ordinary or reflected slots.
    pub(in crate::values) fn with_trial_keys(
        &self,
        given: &[(Location, &Argument)],
    ) -> Option<Self> {
        if !given
            .iter()
            .any(|(_, arg)| matches!(arg, Argument::Constant(_)))
        {
            return None;
        }
        let constant_at = |at| {
            given.iter().find_map(|(other, arg)| match arg {
                Argument::Constant(value) if *other == at => Some(value.value.clone()),
                _ => None,
            })
        };
        let mut projected = Self::default();
        for domain in &self.groups {
            let mut slots = domain.slots.iter().map(|slot| match slot {
                FiniteSlot::Member(pack, key) => FiniteSlot::Member(
                    *pack,
                    Constant {
                        text: key.text.clone(),
                        value: key.value.substituted(&constant_at),
                    },
                ),
                other => other.clone(),
            });
            let Some(first) = slots.next() else { continue };
            for next in slots {
                projected.join(first.clone(), next);
            }
            if let Some(choices) = &domain.choices {
                projected.restrict(first, choices.clone());
            }
        }
        Some(projected)
    }

    /// Propagate each class's finite bounds and the ordinary types fixed for
    /// this trial to its reflected slots. Keep an empty bound on its keys so
    /// it rules out the trial only when the call uses that evidence (GEN-7).
    pub(super) fn add_member_bounds(
        &self,
        bounds: &mut Vec<StatedPackMember>,
        given: &[(Location, &Argument)],
        relevant: &[Location],
    ) -> Option<()> {
        for domain in &self.groups {
            if domain.slots.len() < 2
                || !domain
                    .slots
                    .iter()
                    .any(|slot| matches!(slot, FiniteSlot::Member(..)))
            {
                continue;
            }
            let mut choices = domain.choices.clone();
            for (at, value) in given {
                if domain
                    .slots
                    .iter()
                    .any(|slot| matches!(slot, FiniteSlot::Parameter(other) if other == at))
                {
                    FiniteDomain::intersect(&mut choices, vec![(*value).clone()]);
                }
            }
            let Some(choices) = choices else { continue };
            if choices.is_empty()
                && domain
                    .slots
                    .iter()
                    .any(|slot| matches!(slot, FiniteSlot::Parameter(at) if relevant.contains(at)))
            {
                return None;
            }
            let types: Vec<_> = choices
                .into_iter()
                .filter_map(|choice| match choice {
                    Argument::Type(ty) => Some(ty),
                    _ => None,
                })
                .collect();
            for slot in &domain.slots {
                if let FiniteSlot::Member(pack, key) = slot {
                    bounds.push(StatedPackMember {
                        pack: *pack,
                        key: StatedPackKey::One(key.clone()),
                        types: StatedMemberTypes::Alternatives(types.clone()),
                        unless: Vec::new(),
                    });
                }
            }
        }
        Some(())
    }

    /// Joint bindings of ordinary arguments consistent with the equalities.
    /// Borrow lets the same checks read owned call arguments and the
    /// shared arguments of struct and conversion trials. Cloning an Rc
    /// copies a handle.
    pub(in crate::values) fn ordinary_trials<V: Clone + Borrow<Argument>>(
        &self,
        choices: &[(Location, Vec<V>)],
    ) -> Vec<Vec<(Location, V)>> {
        if choices.iter().any(|(_, values)| values.is_empty()) {
            return Vec::new();
        }
        let mut trials = self.trials(
            choices,
            |at| self.group(&FiniteSlot::Parameter(*at)),
            |left, right| equal_members(left.borrow(), right.borrow()),
        );
        // The callers diagnose an over-limit product. It is incomplete and
        // cannot supply evidence for eliminating any combination.
        if trials.len() > crate::INSTANCES || self.dependent.is_empty() || trials.is_empty() {
            return trials;
        }
        trials.retain(|trial| self.admits_memberships(trial, &[]));
        let hidden = self.hidden_choices(choices);
        if hidden.is_empty() || trials.is_empty() {
            return trials;
        }
        // A visible assignment is admitted when at least one assignment of
        // the omitted parameters satisfies the same memberships (GEN-3,
        // GEN-7). Count both parts against the existing proof budget. If the
        // finer proof is unavailable, keep every directly admitted trial.
        let mut count = trials.len();
        for (_, values) in &hidden {
            count = count.saturating_mul(values.len());
            if count > crate::INSTANCES {
                return trials;
            }
        }
        let witnesses = combinations(&hidden);
        trials.retain(|trial| {
            witnesses
                .iter()
                .any(|witness| self.admits_memberships(trial, witness))
        });
        trials
    }

    /// Find the finite ordinary classes connected to the call by memberships.
    /// An unbounded alternative permits an unknown type; a contradictory
    /// class supplies no independent evidence for a call using other slots.
    fn hidden_choices<V>(&self, visible: &[(Location, Vec<V>)]) -> Vec<(Location, Vec<&Argument>)> {
        let mut reached = vec![false; self.groups.len()];
        for (at, _) in visible {
            if let Some(group) = self.group(&FiniteSlot::Parameter(*at)) {
                reached[group] = true;
            }
        }
        let mut hidden = Vec::new();
        loop {
            let before = hidden.len();
            for (subject, alternatives) in &self.dependent {
                let parameters = membership_parameters(*subject, alternatives);
                let finite_group = |at| {
                    let index = self.group(&FiniteSlot::Parameter(at))?;
                    let choices = self.groups[index].choices.as_deref()?;
                    (!choices.is_empty()).then_some((at, index, choices))
                };
                let Some(groups) = parameters.map(finite_group).collect::<Option<Vec<_>>>() else {
                    continue;
                };
                if groups.iter().any(|(_, group, _)| reached[*group]) {
                    for (at, group, choices) in groups {
                        if !reached[group] {
                            hidden.push((at, choices.iter().collect::<Vec<_>>()));
                            reached[group] = true;
                        }
                    }
                }
            }
            if before == hidden.len() {
                return hidden;
            }
        }
    }

    fn admits_memberships<V: Borrow<Argument>>(
        &self,
        trial: &[(Location, V)],
        witness: &[(Location, &Argument)],
    ) -> bool {
        let value = |at| {
            let group = self.group(&FiniteSlot::Parameter(at))?;
            let visible = trial.iter().map(|(key, value)| (*key, value.borrow()));
            visible
                .chain(witness.iter().copied())
                .find_map(|(other, value)| {
                    let member = FiniteSlot::Parameter(other);
                    self.groups[group]
                        .slots
                        .iter()
                        .any(|slot| slot.same(&member))
                        .then_some(value)
                })
        };
        self.dependent.iter().all(|(subject, alternatives)| {
            let Some(subject) = value(*subject) else {
                return true;
            };
            alternatives.iter().any(|alternative| {
                // Only this trial's choice is live during a comparison.
                let mut room = WEIGHT;
                let other = match alternative {
                    TypeAlternative::Parameter(at) => value(*at).map(Cow::Borrowed),
                    TypeAlternative::Written(ty, named) => named
                        .iter()
                        .map(|at| Some((*at, value(*at)?)))
                        .collect::<Option<Vec<_>>>()
                        .and_then(|given| with_bound(ty, &given, &mut room))
                        .map(Cow::Owned),
                    TypeAlternative::Fixed(other) => Some(Cow::Borrowed(other)),
                };
                other.is_none_or(|other| equal_members(subject, &other) != Some(false))
            })
        })
    }

    /// GEN-13b: the pack members whose types the values of the parameters at
    /// `forwarded` have: the `Ps[key]` of `type(N) == Ps[key]`.
    pub(super) fn linked_members(
        &self,
        forwarded: &[Location],
        generics: &[GenericParameter],
    ) -> Vec<Type> {
        let linked = forwarded.iter().filter_map(|at| {
            let group = self.group(&FiniteSlot::ValueType(*at))?;
            self.groups[group].linked_type(generics)
        });
        linked
            .filter(|ty| matches!(ty, Type::PackMember { .. }))
            .collect()
    }

    /// GEN-7c, GEN-13b: the types that the values of the parameters at
    /// `forwarded` can have together, where `given` and `members` are the types
    /// of a trial. One that nothing lists is the type it is linked to, or one
    /// type of its own, equal to nothing but itself. One of no class has the
    /// type that its `const` writes. `None` where nothing is said of one, where
    /// its type is not plain, or where none is of a class.
    ///
    /// Past the limit there is one combination more than it, as
    /// [`combinations`] gives.
    pub(super) fn value_type_trials(
        &self,
        forwarded: &[Location],
        generics: &[GenericParameter],
        (given, members): (&[(Location, &Argument)], &[MemberType]),
    ) -> Option<Vec<Vec<(Location, Type)>>> {
        let group = |at: &Location| self.group(&FiniteSlot::ValueType(*at));
        if forwarded.iter().all(|at| group(at).is_none()) {
            return None;
        }
        let bounds = forwarded.iter().map(|at| {
            let Some(of_class) = group(at) else {
                let generic = generics.iter().find(|generic| generic.at == *at)?;
                let types = declared_value_types(generic)?;
                return types.iter().all(plain_value_type).then_some((*at, types));
            };
            let domain = &self.groups[of_class];
            let tried = domain.slots.iter().find_map(|slot| match slot {
                FiniteSlot::Parameter(at) => {
                    let (_, given) = given.iter().find(|(of, _)| of == at)?;
                    match given {
                        Argument::Type(ty) => Some(ty.clone()),
                        _ => None,
                    }
                }
                FiniteSlot::Member(pack, key) => {
                    let of = |((at, known), _): &&MemberType| {
                        at == pack && known.value.same(&key.value) == Some(true)
                    };
                    members.iter().find(of).map(|(_, ty)| ty.clone())
                }
                FiniteSlot::ValueType(_) => None,
            });
            let types = match (tried, &domain.choices) {
                (Some(ty), _) => vec![ty],
                (None, Some(choices)) => (choices.iter())
                    .map(|choice| match choice {
                        Argument::Type(ty) => Some(ty.clone()),
                        _ => None,
                    })
                    .collect::<Option<_>>()?,
                (None, None) => return Some((*at, vec![domain.linked_type(generics)?])),
            };
            types.iter().all(plain_value_type).then_some((*at, types))
        });
        let bounds: Vec<_> = bounds.collect::<Option<_>>()?;
        Some(self.trials(&bounds, group, same_type))
    }

    /// Joint bindings of the reflected members the call reads.
    pub(in crate::values) fn member_trials(
        &self,
        choices: &[MemberChoices],
    ) -> Vec<Vec<((Location, Constant), Type)>> {
        self.trials(
            choices,
            |(pack, key)| self.group(&FiniteSlot::Member(*pack, key.clone())),
            same_type,
        )
    }

    /// Whether `choices` have more combinations than can be tried, told
    /// without listing any. Parameters of one class have one choice between
    /// them, as in [`Self::ordinary_trials`].
    pub(super) fn past_limit(&self, choices: &[(Location, Vec<Argument>)]) -> bool {
        let groups = Self::grouped(
            choices,
            |at| self.group(&FiniteSlot::Parameter(*at)),
            equal_members,
        );
        trial_count(&groups) > crate::INSTANCES
    }

    /// Enumerate once per class, then assign that choice to each used slot.
    /// Independent classes still form a product, subject to the usual limit.
    fn trials<K: Clone, V: Clone>(
        &self,
        choices: &[(K, Vec<V>)],
        group_of: impl Fn(&K) -> Option<usize>,
        same: impl Fn(&V, &V) -> Option<bool>,
    ) -> Vec<Vec<(K, V)>> {
        combinations(&Self::grouped(choices, group_of, same))
            .into_iter()
            .map(|trial| {
                trial
                    .into_iter()
                    .flat_map(|(keys, value)| keys.into_iter().map(move |key| (key, value.clone())))
                    .collect()
            })
            .collect()
    }

    /// The keys of each class that `choices` use, with the choices they share.
    fn grouped<K: Clone, V: Clone>(
        choices: &[(K, Vec<V>)],
        group_of: impl Fn(&K) -> Option<usize>,
        same: impl Fn(&V, &V) -> Option<bool>,
    ) -> Vec<(Vec<K>, Vec<V>)> {
        let mut groups: Vec<(Option<usize>, Vec<K>, Vec<V>)> = Vec::new();
        for (key, values) in choices {
            let group = group_of(key);
            if let Some((_, keys, bound)) = groups
                .iter_mut()
                .find(|(id, _, _)| group.is_some() && *id == group)
            {
                bound.retain(|value| values.iter().any(|other| same(value, other) != Some(false)));
                keys.push(key.clone());
            } else {
                groups.push((group, vec![key.clone()], values.clone()));
            }
        }
        groups
            .into_iter()
            .map(|(_, keys, values)| (keys, values))
            .collect()
    }
}

/// GEN-7d, GEN-10: propagation must stop before a tuple doubles the
/// text in a finite choice, even when its ordinary type weight is small.
#[test]
fn finite_choices_count_repeated_text_before_copying() {
    use hgl_source::{SourceMap, Span};

    let file = SourceMap::new().add("m.hgl", "P").unwrap();
    let at = Location::new(file, Span::new(0, 1));
    let parameter = Type::Parameter {
        name: "P".into(),
        at,
    };
    let tag = crate::values::equal_types::text_tag(500_000);
    let mut domains = FiniteDomains::default();
    domains.restrict(FiniteSlot::Parameter(at), vec![Argument::Type(tag)]);
    let choices = |n| domains.written_choices(&Type::Tuple(vec![parameter.clone(); n]), &[at]);
    assert!(choices(1).is_some());
    assert!(choices(2).is_none());
}

/// GEN-7d, GEN-10: each tuple fits by itself. Two trials or two
/// alternatives retaining the same long payload exceed one budget (#4989).
#[test]
fn finite_choices_share_storage_across_trials_and_alternatives() {
    use hgl_source::{SourceMap, Span};

    let file = SourceMap::new().add("m.hgl", "PT").unwrap();
    let p = Location::new(file, Span::new(0, 1));
    let t = Location::new(file, Span::new(1, 2));
    let tuple = Type::Tuple(vec![
        Type::Parameter {
            name: "T".into(),
            at: t,
        },
        Type::Parameter {
            name: "P".into(),
            at: p,
        },
    ]);
    let mut domains = FiniteDomains::default();
    let tag = crate::values::equal_types::text_tag(350_000);
    domains.restrict(FiniteSlot::Parameter(p), vec![Argument::Type(tag)]);
    let integer = Argument::Type(Type::Scalar(Scalar::I64));
    let text = Argument::Type(Type::Scalar(Scalar::Str));
    domains.restrict(
        FiniteSlot::Parameter(t),
        vec![integer.clone(), text.clone()],
    );
    assert!(domains.written_choices(&tuple, &[t, p]).is_none());
    // Both inputs still reach admission, sharing the single Tag.
    let trials = domains.ordinary_trials(&domains.shared_memberships());
    assert_eq!(trials.len(), 2);
    let tag = |i: usize| &trials[i].iter().find(|(at, _)| *at == p).unwrap().1;
    assert!(Rc::ptr_eq(tag(0), tag(1)));
    for choice in [integer, text] {
        let mut single = domains.clone();
        single.restrict(FiniteSlot::Parameter(t), vec![choice]);
        let written = TypeAlternative::Written(tuple.clone(), vec![t, p]);
        let repeated = [written.clone(), written.clone()];
        assert_eq!(single.expand_alternatives(&repeated).unwrap().len(), 1);
        let distinct = [written, TypeAlternative::Parameter(p)];
        assert!(single.expand_alternatives(&distinct).is_none());
    }
}

/// GEN-3e, GEN-7d, GEN-10: the struct proof inspects the same allocation
/// for every choice of an unrelated parameter (#4989).
#[test]
fn struct_trials_borrow_one_type_across_choices() {
    use hgl_source::{SourceMap, Span};

    let file = SourceMap::new().add("m.hgl", "PT").unwrap();
    let at = |i| Location::new(file, Span::new(i, i + 1));
    let mut domains = FiniteDomains::default();
    domains.restrict(
        FiniteSlot::Parameter(at(0)),
        vec![Argument::Type(crate::values::equal_types::text_tag(40_000))],
    );
    let choices = [Scalar::I64, Scalar::Str].map(|kind| Argument::Type(Type::Scalar(kind)));
    domains.restrict(FiniteSlot::Parameter(at(1)), choices.into());
    let members = domains.shared_memberships();
    let Argument::Type(tag) = members[0].1[0].as_ref() else {
        unreachable!("P is the struct");
    };
    let trials = domains.ordinary_trials(&members);
    assert_eq!(trials.len(), 2);
    assert!(Typer::every_trial_type(&trials, at(0), |ty| std::ptr::eq(
        ty, tag
    )));
}
