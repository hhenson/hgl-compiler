//! Finite domains for declaration-time checking of generic calls (GEN-3,
//! GEN-7, GEN-17). Conjoined equalities link ordinary parameters and projected
//! pack members. Each admitted assignment is tried once per equality class.

use std::borrow::Cow;

use super::{
    MemberChoices, StatedMemberTypes, StatedPackKey, StatedPackMember, conjoined_terms, pack_view,
    queried_parameter, strip_null,
};
use crate::body::terms::{CollectionMode, Predicate};
use crate::declared::{same_type, substitute_within};
use crate::program::Binding;
use crate::types::{Argument, Constant, ConstantValue, GenericKind, Scalar, Type};
use crate::values::Typer;
use crate::values::candidates::combinations;
use crate::values::fit::whole;
use crate::values::inference::mentions;
use crate::values::{SourceUse, operands::ungrouped};
use hgl_diagnostics::Location;

impl Typer<'_> {
    /// The finite choices that hold throughout this declaration's requirements.
    pub(in crate::values) fn finite_domains(&self) -> FiniteDomains {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return FiniteDomains::default();
        };
        self.domains_under(&condition)
    }

    /// GEN-7c and GEN-15: where a disjunction states bounds on a value
    /// parameter's type, the call must hold under each alternative.
    pub(super) fn call_domains(&self) -> Vec<FiniteDomains> {
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return vec![FiniteDomains::default()];
        };
        if !condition.operations().any(|part| part.type_query_operand()) {
            return vec![self.domains_under(&condition)];
        }
        // Each pending branch has its own conjunction. Splitting an OR
        // under an AND keeps the terms already shared by both sides.
        let mut pending = vec![(vec![condition.clone()], Vec::new())];
        let mut branches = Vec::new();
        while let Some((mut terms, mut branch)) = pending.pop() {
            while let Some(node) = terms.pop() {
                let node = node.condition_term();
                match (node.predicate(), node.predicate_pair()) {
                    (Some(Predicate::And), Some((left, right))) => {
                        terms.extend([right, left]);
                    }
                    (Some(Predicate::Or), Some((left, right))) => {
                        if branches.len() + pending.len() + 2 > crate::INSTANCES {
                            return vec![self.domains_under(&condition)];
                        }
                        let mut right_terms = terms.clone();
                        right_terms.push(right);
                        pending.push((right_terms, branch.clone()));
                        terms.push(left);
                    }
                    _ => branch.push(node),
                }
            }
            branches.push(self.domains_under_terms(&branch));
        }
        branches
    }

    fn domains_under(&self, condition: &SourceUse) -> FiniteDomains {
        let mut terms = Vec::new();
        conjoined_terms(
            condition,
            &|term| term.relation() || term.quantifier() == Some(CollectionMode::All),
            &mut terms,
        );
        self.domains_under_terms(&terms)
    }

    fn domains_under_terms(&self, terms: &[SourceUse]) -> FiniteDomains {
        let mut domains = FiniteDomains {
            pack_members: self.stated_pack_member_terms(terms),
            ..FiniteDomains::default()
        };
        let own: Vec<_> = self
            .env
            .signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let mut present = Vec::new();
        let mut dependent = Vec::new();
        for relation in terms.iter().filter(|term| term.relation()) {
            if let Some((at, choices)) = self.stated_membership(relation, &own, true) {
                let ordinary = |choice: &Argument| match choice {
                    Argument::Type(Type::Parameter { at, .. }) if own.contains(at) => Some(*at),
                    _ => None,
                };
                if choices.iter().any(|choice| ordinary(choice).is_some()) {
                    let alternatives = choices
                        .into_iter()
                        .map(|choice| match ordinary(&choice) {
                            Some(at) => TypeAlternative::Slot(FiniteSlot::Parameter(at)),
                            None => TypeAlternative::Fixed(choice),
                        })
                        .collect();
                    dependent.push((FiniteSlot::Parameter(at), alternatives));
                } else {
                    domains.restrict(FiniteSlot::Parameter(at), admitted_identities(choices));
                }
                continue;
            }
            let Some((left, right)) = relation.predicate_pair() else {
                continue;
            };
            if relation.predicate() == Some(Predicate::Membership)
                && let Some(member) = self.present_member(&left, &right)
            {
                present.push(member);
                continue;
            }
            let written = |node: &SourceUse| self.env.written_of(node.owner, node.used);
            let query = |node: &SourceUse| {
                let at = queried_parameter(self.env.program, node)?;
                self.env
                    .signature
                    .generics
                    .iter()
                    .any(|parameter| {
                        parameter.at == at && matches!(parameter.kind, GenericKind::Value(_))
                    })
                    .then_some(FiniteSlot::ValueType(at))
            };
            let slot = |node: &SourceUse| {
                query(node).or_else(|| written(node).and_then(FiniteSlot::from_type))
            };
            let fixed = |node: &SourceUse| {
                let ty = strip_null(written(node)?.clone())?;
                (whole(&ty) && !mentions(&ty, &own)).then_some(Argument::Type(ty))
            };
            let stripped = |node: &SourceUse| {
                let Type::StripNull(inner) = written(node)? else {
                    return None;
                };
                FiniteSlot::from_type(inner).map(TypeAlternative::StripNull)
            };
            if relation.predicate() == Some(Predicate::Equal) {
                match (slot(&left), slot(&right)) {
                    (Some(a), Some(b)) => {
                        // GEN-7c and GEN-17: a positive equality to a
                        // reflected type needs the referenced key to exist.
                        match (&a, &b) {
                            (FiniteSlot::ValueType(_), FiniteSlot::Member(pack, key))
                            | (FiniteSlot::Member(pack, key), FiniteSlot::ValueType(_)) => {
                                present.push((*pack, key.clone()));
                            }
                            _ => {}
                        }
                        domains.join(a, b);
                    }
                    (Some(slot), None) => {
                        if let Some(choice) = fixed(&right) {
                            domains.restrict(slot, vec![choice]);
                        } else if let Some(choice) = stripped(&right) {
                            dependent.push((slot, vec![choice]));
                        }
                    }
                    (None, Some(slot)) => {
                        if let Some(choice) = fixed(&left) {
                            domains.restrict(slot, vec![choice]);
                        } else if let Some(choice) = stripped(&left) {
                            dependent.push((slot, vec![choice]));
                        }
                    }
                    (None, None) => {}
                }
            } else if relation.predicate() == Some(Predicate::Membership)
                && right.constraint_set()
                && let Some(subject) = slot(&left)
                && (matches!(subject, FiniteSlot::ValueType(_))
                    || right.parts().any(|part| query(&part).is_some()))
            {
                let alternatives = right
                    .parts()
                    .map(|part| {
                        slot(&part)
                            .map(TypeAlternative::Slot)
                            .or_else(|| fixed(&part).map(TypeAlternative::Fixed))
                            .or_else(|| stripped(&part))
                    })
                    .collect::<Option<Vec<_>>>();
                if let Some(alternatives) = alternatives {
                    dependent.push((subject, alternatives));
                }
            } else if let Some(StatedPackMember {
                pack,
                key: StatedPackKey::One(key),
                types: StatedMemberTypes::Alternatives(types),
            }) = self.stated_member_membership(relation)
                && let Some(types) = types
                    .into_iter()
                    .map(strip_null)
                    .collect::<Option<Vec<_>>>()
                && types.iter().all(|ty| !mentions(ty, &own))
            {
                domains.restrict(
                    FiniteSlot::Member(pack, key),
                    types.into_iter().map(Argument::Type).collect(),
                );
            }
        }
        if !present.is_empty() {
            self.apply_present_member_bounds(&mut domains, &present, &own);
        }
        domains.add_dependent_memberships(dependent);
        domains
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
    ) {
        for member in domains.pack_members.clone() {
            let StatedPackKey::Every(bound) = member.key else {
                continue;
            };
            for (_, key) in present.iter().filter(|(pack, _)| *pack == member.pack) {
                let slot = FiniteSlot::Member(member.pack, key.clone());
                if let StatedMemberTypes::Equal(Type::Parameter { at, .. }) = &member.types {
                    domains.join(slot, FiniteSlot::Parameter(*at));
                } else {
                    let given = Argument::Constant(key.clone());
                    let types = member
                        .types
                        .values()
                        .iter()
                        .map(|ty| strip_null(substitute_within(ty, &[(bound, &given)])))
                        .collect::<Option<Vec<_>>>();
                    if let Some(types) = types
                        && types.iter().all(|ty| whole(ty) && !mentions(ty, own))
                    {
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
pub(super) enum FiniteSlot {
    /// A type or value parameter's ordinary binding.
    Parameter(Location),
    /// GEN-13: the type of a value parameter, independent of its value.
    ValueType(Location),
    /// GEN-17: a type at a particular reflected pack key.
    Member(Location, Constant),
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

/// Every instance identity a finite membership of constants admits.
///
/// A membership uses language equality (GEN-3, UNIT-13), so a written zero
/// admits both signed zeros while they stay two constants (NUM-5,
/// UNIT-13), and so two instances of a generic declaration (GEN-13). The
/// body is checked under each (GEN-7): `positive<1.0 / M>` holds for
/// `M = 0.0` and fails for `M = -0.0`.
fn admitted_identities(choices: Vec<Argument>) -> Vec<Argument> {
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
fn other_signed_zero(constant: &Constant) -> Option<Argument> {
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

/// A named type alternative depends on its own domain.
enum TypeAlternative {
    Slot(FiniteSlot),
    StripNull(FiniteSlot),
    Fixed(Argument),
}

/// GEN-3d: apply strip_null to the type supplied by a finite trial.
fn stripped_argument(argument: &Argument) -> Option<Argument> {
    let Argument::Type(ty) = argument else {
        return None;
    };
    strip_null(Type::StripNull(Box::new(ty.clone()))).map(Argument::Type)
}

type MemberTrial = Vec<((Location, Constant), Type)>;

/// A conjunction's finite bounds on ordinary parameters and named members.
/// Absence of a finite bound differs from an empty intersection (GEN-3, GEN-7).
#[derive(Default)]
pub(in crate::values) struct FiniteDomains {
    /// Reflected bounds stated in the same conjunctive branch as these domains.
    pub(super) pack_members: Vec<StatedPackMember>,
    groups: Vec<FiniteDomain>,
    dependent: Vec<(FiniteSlot, Vec<TypeAlternative>)>,
}

impl FiniteDomains {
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

    fn restrict(&mut self, slot: FiniteSlot, choices: Vec<Argument>) {
        let index = self.insert(slot);
        FiniteDomain::intersect(&mut self.groups[index].choices, choices);
    }

    /// Expand T in {U, f64} only when every named alternative has a
    /// nonempty finite domain. Repeated intersections can narrow a source
    /// after it was first read, so propagate until all bounds are stable.
    fn add_dependent_memberships(
        &mut self,
        mut memberships: Vec<(FiniteSlot, Vec<TypeAlternative>)>,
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

    fn propagate_memberships(&mut self, memberships: &[(FiniteSlot, Vec<TypeAlternative>)]) {
        loop {
            let mut changed = false;
            for (parameter, alternatives) in memberships {
                if let Some(other) = self.only_possible_slot(parameter, alternatives) {
                    let left = self.insert(parameter.clone());
                    let right = self.insert(other.clone());
                    if left != right {
                        self.join(parameter.clone(), other.clone());
                        changed = true;
                    }
                }
                let Some(choices) = self.expand_alternatives(alternatives) else {
                    continue;
                };
                let index = self.insert(parameter.clone());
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
    fn only_possible_slot<'a>(
        &self,
        subject: &FiniteSlot,
        alternatives: &'a [TypeAlternative],
    ) -> Option<&'a FiniteSlot> {
        let choices = self.slot_choices(subject);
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
            let TypeAlternative::Slot(at) = alternative else {
                return None;
            };
            if required.is_some_and(|prior: &FiniteSlot| !prior.same(at)) {
                return None;
            }
            required = Some(at);
        }
        required
    }

    fn slot_choices(&self, slot: &FiniteSlot) -> Option<&[Argument]> {
        let index = self.group(slot)?;
        self.groups[index].choices.as_deref()
    }

    fn alternative_choices<'a>(
        &'a self,
        alternative: &'a TypeAlternative,
    ) -> Option<Cow<'a, [Argument]>> {
        match alternative {
            TypeAlternative::Slot(at) => self.slot_choices(at).map(Cow::Borrowed),
            TypeAlternative::StripNull(at) => self
                .slot_choices(at)?
                .iter()
                .map(stripped_argument)
                .collect::<Option<Vec<_>>>()
                .map(Cow::Owned),
            TypeAlternative::Fixed(other) => Some(Cow::Borrowed(std::slice::from_ref(other))),
        }
    }

    fn expand_alternatives(&self, alternatives: &[TypeAlternative]) -> Option<Vec<Argument>> {
        let mut choices = Vec::new();
        for alternative in alternatives {
            let values = self.alternative_choices(alternative)?;
            if values.is_empty() {
                return None;
            }
            for value in values.iter() {
                if !choices
                    .iter()
                    .any(|known| equal_members(known, value) == Some(true))
                {
                    choices.push(value.clone());
                }
            }
        }
        Some(choices)
    }

    /// The finite alternatives of each ordinary parameter relevant to a trial.
    pub(in crate::values) fn memberships(&self) -> Vec<(Location, Vec<Argument>)> {
        let mut result = Vec::new();
        for domain in &self.groups {
            if let Some(choices) = &domain.choices {
                for slot in &domain.slots {
                    if let FiniteSlot::Parameter(at) = slot {
                        result.push((*at, choices.clone()));
                    }
                }
            }
        }
        result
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
        let project = |slot: &FiniteSlot| match slot {
            FiniteSlot::Member(pack, key) => FiniteSlot::Member(
                *pack,
                Constant {
                    text: key.text.clone(),
                    value: key.value.substituted(&constant_at),
                },
            ),
            slot => slot.clone(),
        };
        let mut projected = Self {
            pack_members: self.pack_members.clone(),
            ..Self::default()
        };
        for domain in &self.groups {
            let mut slots = domain.slots.iter().map(&project);
            let Some(first) = slots.next() else { continue };
            projected.insert(first.clone());
            for next in slots {
                projected.join(first.clone(), next);
            }
            if let Some(choices) = &domain.choices {
                projected.restrict(first, choices.clone());
            }
        }
        // A membership refers to the same projected keys as its domains.
        let dependent = self
            .dependent
            .iter()
            .map(|(subject, alternatives)| {
                let alternatives = alternatives
                    .iter()
                    .map(|alternative| match alternative {
                        TypeAlternative::Slot(slot) => TypeAlternative::Slot(project(slot)),
                        TypeAlternative::StripNull(slot) => {
                            TypeAlternative::StripNull(project(slot))
                        }
                        TypeAlternative::Fixed(argument) => {
                            TypeAlternative::Fixed(argument.clone())
                        }
                    })
                    .collect();
                (project(subject), alternatives)
            })
            .collect();
        projected.add_dependent_memberships(dependent);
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
        value_types: &[(Location, &Type)],
    ) -> Option<()> {
        for domain in &self.groups {
            if !domain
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
            let mut used_value_type = false;
            for (at, ty) in value_types {
                if domain
                    .slots
                    .iter()
                    .any(|slot| matches!(slot, FiniteSlot::ValueType(other) if other == at))
                {
                    used_value_type = true;
                    FiniteDomain::intersect(&mut choices, vec![Argument::Type((*ty).clone())]);
                }
            }
            let Some(choices) = choices else { continue };
            if choices.is_empty()
                && (used_value_type
                    || domain.slots.iter().any(
                        |slot| matches!(slot, FiniteSlot::Parameter(at) if relevant.contains(at)),
                    ))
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
                    });
                }
            }
        }
        Some(())
    }

    /// Joint bindings of ordinary arguments consistent with the equalities.
    pub(in crate::values) fn ordinary_trials(
        &self,
        choices: &[(Location, Vec<Argument>)],
    ) -> Vec<Vec<(Location, Argument)>> {
        let choices: Vec<_> = choices
            .iter()
            .map(|(at, choices)| (FiniteSlot::Parameter(*at), choices.clone()))
            .collect();
        self.call_trials(&choices)
            .into_iter()
            .map(|trial| {
                trial
                    .into_iter()
                    .filter_map(|(slot, argument)| match slot {
                        FiniteSlot::Parameter(at) => Some((at, argument)),
                        _ => None,
                    })
                    .collect()
            })
            .collect()
    }

    /// GEN-7c: a declaration can narrow a trial through any value slot
    /// whose type is equated to the type of an argument the call forwards.
    pub(super) fn value_sources(&self, forwarded: &[Location]) -> Vec<Location> {
        let mut sources = forwarded.to_vec();
        for domain in &self.groups {
            if domain
                .slots
                .iter()
                .any(|slot| matches!(slot, FiniteSlot::ValueType(at) if forwarded.contains(at)))
            {
                for slot in &domain.slots {
                    if let FiniteSlot::ValueType(at) = slot
                        && !sources.contains(at)
                    {
                        sources.push(*at);
                    }
                }
            }
        }
        sources
    }

    /// GEN-7c: finite bindings for the arguments and forwarded value types
    /// used by this call, with one choice per shared equality class.
    pub(super) fn call_choices(
        &self,
        relevant: &[Location],
        dependencies: &[Location],
        forwarded: &[Location],
    ) -> Vec<(FiniteSlot, Vec<Argument>)> {
        self.groups
            .iter()
            .filter_map(|domain| Some((domain.choices.as_ref()?, &domain.slots)))
            .flat_map(|(choices, slots)| {
                slots
                    .iter()
                    .filter(|slot| match slot {
                        FiniteSlot::Parameter(at) => {
                            relevant.contains(at)
                                || (!choices.is_empty() && dependencies.contains(at))
                        }
                        FiniteSlot::ValueType(at) => forwarded.contains(at),
                        FiniteSlot::Member(..) => false,
                    })
                    .map(move |slot| (slot.clone(), choices.clone()))
            })
            .collect()
    }

    /// GEN-7c: enumerate only jointly admitted assignments across slots.
    pub(super) fn call_trials(
        &self,
        choices: &[(FiniteSlot, Vec<Argument>)],
    ) -> Vec<Vec<(FiniteSlot, Argument)>> {
        if choices.iter().any(|(_, values)| values.is_empty()) {
            return Vec::new();
        }
        let mut trials = self.trials(choices, |slot| self.group(slot), equal_members);
        // The callers diagnose an over-limit product. It is incomplete and
        // cannot supply evidence for eliminating any combination.
        if trials.len() > crate::INSTANCES || self.dependent.is_empty() || trials.is_empty() {
            return trials;
        }
        trials.retain(|trial| self.admits_memberships(trial, &[]));
        let hidden = self.hidden_choices(choices.iter().map(|(slot, _)| slot));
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
    fn hidden_choices<'a>(
        &self,
        visible: impl IntoIterator<Item = &'a FiniteSlot>,
    ) -> Vec<(FiniteSlot, Vec<Argument>)> {
        let mut reached = vec![false; self.groups.len()];
        for at in visible {
            if let Some(group) = self.group(at) {
                reached[group] = true;
            }
        }
        let mut hidden = Vec::new();
        loop {
            let before = hidden.len();
            for (subject, alternatives) in &self.dependent {
                let parameters =
                    std::iter::once(subject).chain(alternatives.iter().filter_map(|alternative| {
                        match alternative {
                            TypeAlternative::Slot(at) | TypeAlternative::StripNull(at) => Some(at),
                            TypeAlternative::Fixed(_) => None,
                        }
                    }));
                let finite_group = |at| {
                    let index = self.group(at)?;
                    let choices = self.groups[index].choices.as_deref()?;
                    (!choices.is_empty()).then_some((at, index, choices))
                };
                let Some(groups) = parameters.map(finite_group).collect::<Option<Vec<_>>>() else {
                    continue;
                };
                if groups.iter().any(|(_, group, _)| reached[*group]) {
                    for (at, group, choices) in groups {
                        if !reached[group] {
                            hidden.push((at.clone(), choices.to_vec()));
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

    fn admits_memberships(
        &self,
        trial: &[(FiniteSlot, Argument)],
        witness: &[(FiniteSlot, Argument)],
    ) -> bool {
        let value = |at: &FiniteSlot| {
            let group = self.group(at);
            trial.iter().chain(witness).find_map(|(other, value)| {
                (at.same(other)
                    || group.is_some_and(|index| {
                        self.groups[index].slots.iter().any(|slot| slot.same(other))
                    }))
                .then_some(value)
            })
        };
        self.dependent.iter().all(|(subject, alternatives)| {
            let Some(subject) = value(subject) else {
                return true;
            };
            alternatives.iter().any(|alternative| {
                let other = match alternative {
                    TypeAlternative::Slot(at) => value(at).map(Cow::Borrowed),
                    TypeAlternative::StripNull(at) => {
                        value(at).and_then(stripped_argument).map(Cow::Owned)
                    }
                    TypeAlternative::Fixed(other) => Some(Cow::Borrowed(other)),
                };
                other.is_none_or(|other| equal_members(subject, &other) != Some(false))
            })
        })
    }

    /// Joint bindings of the reflected members the call reads.
    pub(in crate::values) fn member_trials(&self, choices: &[MemberChoices]) -> Vec<MemberTrial> {
        self.trials(
            choices,
            |(pack, key)| self.group(&FiniteSlot::Member(*pack, key.clone())),
            same_type,
        )
    }

    /// GEN-7c: a reflected choice must extend the current argument trial.
    /// Return the size before filtering so discarded pairs still cost fuel.
    pub(super) fn call_member_trials(
        &self,
        choices: &[MemberChoices],
        outer: &[(FiniteSlot, Argument)],
        remaining: usize,
    ) -> (usize, Vec<MemberTrial>) {
        let mut trials = if choices.is_empty() {
            vec![Vec::new()]
        } else {
            self.member_trials(choices)
        };
        let count = trials.len();
        if self.dependent.is_empty() || count == 0 || count > remaining {
            return (count, trials);
        }
        let members = choices
            .iter()
            .map(|((pack, key), _)| FiniteSlot::Member(*pack, key.clone()));
        let visible: Vec<_> = outer
            .iter()
            .map(|(slot, _)| slot.clone())
            .chain(members)
            .collect();
        let hidden = self.hidden_choices(&visible);
        let witness_count = hidden.iter().fold(count, |count, (_, choices)| {
            count.saturating_mul(choices.len())
        });
        let witnesses = if witness_count <= remaining {
            combinations(&hidden)
        } else {
            Vec::new()
        };
        let considered = if witnesses.is_empty() {
            count
        } else {
            witness_count
        };
        trials.retain(|members| {
            let mut assignment = outer.to_vec();
            assignment.extend(members.iter().map(|((pack, key), ty)| {
                (
                    FiniteSlot::Member(*pack, key.clone()),
                    Argument::Type(ty.clone()),
                )
            }));
            self.admits_memberships(&assignment, &[])
                && (witnesses.is_empty()
                    || witnesses
                        .iter()
                        .any(|witness| self.admits_memberships(&assignment, witness)))
        });
        (considered, trials)
    }

    /// Enumerate once per class, then assign that choice to each used slot.
    /// Independent classes still form a product, subject to the usual limit.
    fn trials<K: Clone, V: Clone>(
        &self,
        choices: &[(K, Vec<V>)],
        group_of: impl Fn(&K) -> Option<usize>,
        same: impl Fn(&V, &V) -> Option<bool>,
    ) -> Vec<Vec<(K, V)>> {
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
        let groups: Vec<_> = groups
            .into_iter()
            .map(|(_, keys, values)| (keys, values))
            .collect();
        combinations(&groups)
            .into_iter()
            .map(|trial| {
                trial
                    .into_iter()
                    .flat_map(|(keys, value)| keys.into_iter().map(move |key| (key, value.clone())))
                    .collect()
            })
            .collect()
    }
}
