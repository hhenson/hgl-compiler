//! What a declaration's `requires` says its generic value parameters are
//! the same constant as (GEN-3, GEN-7), for the body's reading. Part of the
//! `requires` checks ([`super`]).

use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::Location;
use std::collections::{HashMap, HashSet};

use super::super::dependent_packs::PackTypes;
use super::super::fit::whole;
use super::super::inference::unsaid;
use super::super::quantifiers;
use super::super::unification::infer;
use super::{
    conjoined_relations, identity::types_meet_under, mentions, same_type,
    strip_null_where_resolved, substitute_within,
};
use crate::body::terms::Predicate;
use crate::declared::symbolic_argument;
use crate::hir::TypePackArgument;
use crate::program::{Binding, Declaration};
use crate::substitution::{EqualConstants, Equalities};
use crate::type_facts::mentions_any;
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, NamedKind, Scalar, Type,
};
use crate::values::equal_types::{Slots, resolve_nested_shapes};
use crate::values::{SourceUse, Typer};

/// The arguments available to a positive quantifier during one
/// trial of the caller's admitted types (GEN-7c, GEN-10b).
struct WitnessInputs<'a> {
    generics: &'a [GenericParameter],
    slots: &'a HashMap<Location, usize>,
    bound: &'a [bool],
    fixed: &'a [bool],
    found: &'a [Option<Argument>],
    shapes: &'a [Option<Argument>],
    packs: &'a [TypePackArgument],
}

/// GEN-7c, GEN-7d: parameters whose choices must be tried together.
#[derive(Default)]
pub(in crate::values) struct ParameterLinks(HashMap<Location, Vec<Location>>);

impl ParameterLinks {
    /// Link a conjunct or equality class through its first parameter.
    pub(in crate::values) fn connect(&mut self, mut reads: impl Iterator<Item = Location>) {
        let Some(first) = reads.next() else {
            return;
        };
        for at in reads.filter(|at| *at != first) {
            self.0.entry(first).or_default().push(at);
            self.0.entry(at).or_default().push(first);
        }
    }

    /// All parameters reachable from the given ones, including themselves.
    pub(in crate::values) fn related(
        &self,
        seeds: impl IntoIterator<Item = Location>,
    ) -> HashSet<Location> {
        let mut pending: Vec<_> = seeds.into_iter().collect();
        let mut related = HashSet::new();
        while let Some(at) = pending.pop() {
            if related.insert(at)
                && let Some(next) = self.0.get(&at)
            {
                pending.extend(next);
            }
        }
        related
    }
}

impl Typer<'_> {
    /// The generic value parameter of the declaration being read that
    /// `operand`, a lone name, is.
    pub(super) fn own_value_parameter(&self, operand: &SourceUse) -> Option<&GenericParameter> {
        let generics = &self.env.signature.generics;
        self.value_parameter_slot(generics, operand)
            .map(|index| &generics[index])
    }

    /// EXPR-1, GEN-3c: a value parameter can be written as a named
    /// operand or a lexical reference inside transparent parentheses.
    pub(super) fn value_parameter_slot(
        &self,
        generics: &[GenericParameter],
        operand: &SourceUse,
    ) -> Option<usize> {
        let name = operand.ungrouped();
        if !name.named_type() && !name.is_name() {
            return None;
        }
        let Binding::Local { at, .. } = self.binding(&name)? else {
            return None;
        };
        generics
            .iter()
            .position(|generic| generic.at == *at && matches!(generic.kind, GenericKind::Value(_)))
    }

    /// GEN-7c.2: parameters whose choices can affect the given ones.
    /// A conjunct can relate all its inputs, including the two arms
    /// of a disjunction. Independent conjuncts do not multiply trials.
    pub(in crate::values) fn related_parameters(
        &self,
        condition: &SourceUse,
        generics: &[GenericParameter],
        seeds: impl IntoIterator<Item = Location>,
    ) -> HashSet<Location> {
        self.parameter_links(condition, generics).related(seeds)
    }

    /// The dependencies between parameters read by the declaration.
    pub(super) fn parameter_links(
        &self,
        condition: &SourceUse,
        generics: &[GenericParameter],
    ) -> ParameterLinks {
        let mut terms = Vec::new();
        super::conjoined_terms(
            condition,
            &|term| term.predicate() != Some(Predicate::And),
            &mut terms,
        );
        let mut links = ParameterLinks::default();
        for term in terms {
            links.connect(term.generic_reads(self.env.program));
        }
        // GEN-13a, GEN-17a: a key offered for `const n: S` depends
        // on S even when only n appears in the requirement.
        for generic in generics {
            if let GenericKind::Value(ty) = &generic.kind
                && mentions_any(ty)
            {
                let types = generics
                    .iter()
                    .map(|g| g.at)
                    .filter(|at| mentions(ty, &[*at]));
                links.0.entry(generic.at).or_default().extend(types);
            }
        }
        links
    }

    /// GEN-3c, GEN-10b: which parameters a positive equality or an
    /// `any` could bind, and the inputs each binding needs.
    pub(in crate::values) fn binding_sources(
        &self,
        declaration: &Declaration,
        generics: &[GenericParameter],
        (bound, fixed): (&[bool], &[bool]),
        found: &[Option<Argument>],
        packs: &[TypePackArgument],
    ) -> Vec<(usize, Vec<usize>)> {
        let mut conjuncts = Vec::new();
        if let Some(condition) = declaration.written_condition(self.env.program) {
            quantifiers::positive(&condition, &mut conjuncts);
        }
        let slots: HashMap<_, _> = generics
            .iter()
            .enumerate()
            .map(|(index, generic)| (generic.at, index))
            .collect();
        let known: Vec<_> = generics
            .iter()
            .zip(found)
            .zip(bound)
            .filter(|(_, bound)| **bound)
            .filter_map(|((generic, value), _)| Some((generic.at, value.as_ref()?)))
            .collect();
        let types = PackTypes::new(generics, packs);
        // GEN-7c: after substitution the names may be the caller's.
        // Blank just the symbolic parts when inferring from fixed ones.
        let ty = Argument::Type(Type::Unknown);
        let value = Argument::Constant(unsaid());
        let blanks: Vec<_> = generics
            .iter()
            .chain(&self.env.signature.generics)
            .map(|generic| {
                let blank = match generic.kind {
                    GenericKind::Value(_) => &value,
                    _ => &ty,
                };
                (generic.at, blank)
            })
            .collect();
        // Shape evidence constrains a trial. Keep the written operands
        // for tracking the inputs that can actually supply each slot.
        let shapes = self.equated_shapes(&conjuncts, generics, &slots, &types, &known);
        let mut known = known;
        known.extend(
            generics
                .iter()
                .zip(&shapes)
                .filter_map(|(generic, shape)| Some((generic.at, shape.as_ref()?))),
        );
        let inputs = WitnessInputs {
            generics,
            slots: &slots,
            bound,
            fixed,
            found,
            shapes: &shapes,
            packs,
        };
        let caller = self.env.generic_locations();
        let mut sources = Vec::new();
        for conjunct in &conjuncts {
            let body = conjunct.iteration_body();
            let relation = body.as_ref().unwrap_or(conjunct).condition_term();
            let Some((left, right)) = relation.predicate_pair() else {
                continue;
            };
            let membership = relation.predicate() == Some(Predicate::Membership)
                && body.is_some()
                && right.constraint_set();
            let offered = membership.then(|| {
                generics
                    .iter()
                    .map(|generic| {
                        quantifiers::every_alternative_names(self.env.program, &right, generic.at)
                    })
                    .collect::<Vec<_>>()
            });
            let consider = |view: Option<usize>, substitutions: &[(Location, &Argument)]| {
                let equal = relation.predicate() == Some(Predicate::Equal);
                if !equal && !membership {
                    return;
                }
                let left_value = self.value_parameter_slot(generics, &left);
                let right_value = self.value_parameter_slot(generics, &right);
                if left_value.is_some() || right_value.is_some() {
                    if equal {
                        for (index, other) in [(left_value, &right), (right_value, &left)] {
                            if let Some(index) = index
                                && self.key_fits(
                                    other,
                                    &generics[index],
                                    &known,
                                    &caller,
                                    &substitutions[known.len()..],
                                )
                            {
                                let mut inputs: Vec<_> = view.into_iter().collect();
                                inputs.extend(
                                    other
                                        .generic_reads(self.env.program)
                                        .filter_map(|at| slots.get(&at).copied()),
                                );
                                sources.push((index, inputs));
                            }
                        }
                    }
                    return;
                }
                let written = |term: &SourceUse| self.env.program.written_of(term.owner, term.used);
                let mut compare = |pattern: &SourceUse, actual: &SourceUse| {
                    if let (Some(pattern), Some(actual)) = (written(pattern), written(actual)) {
                        pattern_sources(
                            (&pattern.ty, &actual.ty),
                            view,
                            (generics, fixed),
                            (&types, substitutions),
                            (&blanks, &caller),
                            offered.as_deref(),
                            &mut sources,
                        );
                    }
                };
                if equal {
                    compare(&left, &right);
                } else {
                    for alternative in right.parts() {
                        compare(&alternative, &left);
                    }
                }
            };
            self.for_each_witness(declaration, conjunct, &inputs, &known, consider);
        }
        sources
    }

    /// GEN-10b/f: try each element in a known view. An open view
    /// keeps its dependency on the subject until an instance supplies it.
    fn for_each_witness(
        &self,
        declaration: &Declaration,
        conjunct: &SourceUse,
        inputs: &WitnessInputs<'_>,
        known: &[(Location, &Argument)],
        mut consider: impl FnMut(Option<usize>, &[(Location, &Argument)]),
    ) {
        let WitnessInputs {
            generics,
            slots,
            bound,
            fixed,
            found,
            shapes,
            packs,
        } = *inputs;
        let Some(domain) = conjunct.iteration_domain() else {
            consider(None, known);
            return;
        };
        let Some((callee, subject)) =
            super::field_view(domain.clone()).or_else(|| super::pack_view(domain.clone()))
        else {
            return;
        };
        if self.binding(&callee).is_some() {
            return;
        }
        // GEN-10b/f: a captured pack may have a known length and
        // still depend on the caller. Use its entries in this trial.
        let pending = match self.binding(&subject) {
            Some(Binding::Local { at, .. }) => slots.get(at).copied().filter(|&slot| !fixed[slot]),
            _ => None,
        };
        let Some(name) = conjunct.quantifier_name() else {
            return;
        };
        // GEN-17a: graph inference may still need the types of
        // captured entries, but their positions or names are known.
        let captured = |slot| {
            packs.iter().any(|pack| {
                pack.parameter == slot && (!pack.infer_from_arguments || !pack.keys.is_empty())
            })
        };
        let elements = if let Some(slot) = pending
            && !captured(slot)
            && (!bound[slot]
                || matches!(
                    found[slot],
                    Some(Argument::Type(
                        Type::PackMember { .. } | Type::Unknown | Type::Hole
                    ))
                )) {
            if let Some(Argument::Type(ty)) = &shapes[slot]
                && callee.bare_name() == Some(crate::FIELD_TYPES)
                && let Some(fields) = super::field_types(self.env.program, ty)
            {
                fields
                    .unwrap_or_default()
                    .into_iter()
                    .map(Argument::Type)
                    .collect()
            } else {
                consider(pending, known);
                return;
            }
        } else {
            let Some((elements, _)) = quantifiers::view_elements_with_completeness(
                self.env.program,
                domain,
                &name.text,
                generics,
                packs,
                found,
            ) else {
                return;
            };
            elements
        };
        let at = Location::new(declaration.at.file, name.span);
        let mut substitutions = known.to_vec();
        for element in &elements {
            substitutions.push((at, element));
            consider(pending, &substitutions);
            substitutions.pop();
        }
    }

    /// GEN-17a, GEN-10b.1: check an already captured key against the
    /// declared value type even if the corresponding entry still waits.
    fn key_fits(
        &self,
        other: &SourceUse,
        generic: &GenericParameter,
        known: &[(Location, &Argument)],
        caller: &[Location],
        keys: &[(Location, &Argument)],
    ) -> bool {
        if let [(key, Argument::Constant(_))] = keys
            && matches!(self.binding(&other.ungrouped()), Some(Binding::Local { at, .. }) if at == key)
            && let GenericKind::Value(ty) = &generic.kind
        {
            let expected = substitute_within(ty, known);
            // GEN-7c.2: a pending callee type can still settle. A
            // caller type left symbolic after admission gives no
            // guarantee that this key fits every instance.
            if mentions_any(&expected) {
                return !mentions(&expected, caller);
            }
            return self
                .instance_value_with_keys(
                    crate::values::part_equalities::compare_constants,
                    other.view(),
                    &expected,
                    (&[], &[]),
                    keys,
                )
                .is_ok();
        }
        true
    }

    /// GEN-3c, GEN-10f.5: propagate the outer shape across aliases
    /// before checking type patterns or looking up fields. For example
    /// S == R and R == tuple<Box<k>, i64> force S to be a tuple even
    /// while k is pending. Each slot is visited at most once.
    fn equated_shapes(
        &self,
        conjuncts: &[SourceUse],
        generics: &[GenericParameter],
        slots: &HashMap<Location, usize>,
        types: &PackTypes<'_>,
        known: &[(Location, &Argument)],
    ) -> Vec<Option<Argument>> {
        let mut aliases = vec![Vec::new(); generics.len()];
        let mut shapes = vec![None; generics.len()];
        let mut pending = Vec::new();
        for conjunct in conjuncts {
            if conjunct.predicate() != Some(Predicate::Equal) {
                continue;
            }
            let Some((left, right)) = conjunct.predicate_pair() else {
                continue;
            };
            for (name, other) in [(&left, &right), (&right, &left)] {
                let Some(Binding::Local { at, .. }) = self.binding(&name.ungrouped()) else {
                    continue;
                };
                let Some(&slot) = slots.get(at) else {
                    continue;
                };
                if !matches!(generics[slot].kind, GenericKind::Type | GenericKind::Plain)
                    || known.iter().any(|(bound, _)| bound == at)
                {
                    continue;
                }
                let Some(written) = self.env.program.written_of(other.owner, other.used) else {
                    continue;
                };
                let Ok(ty) = types.project(&written.ty, known) else {
                    continue;
                };
                match strip_null_where_resolved(ty) {
                    Type::Parameter { at, .. } => {
                        if let Some(&alias) = slots.get(&at) {
                            aliases[alias].push(slot);
                        }
                    }
                    Type::Unknown | Type::Hole | Type::StripNull(_) | Type::PackMember { .. } => {}
                    ty if shapes[slot].is_none() => {
                        shapes[slot] = Some(Argument::Type(ty));
                        pending.push(slot);
                    }
                    _ => {}
                }
            }
        }
        while let Some(slot) = pending.pop() {
            for &alias in &aliases[slot] {
                if shapes[alias].is_none() {
                    shapes[alias] = shapes[slot].clone();
                    pending.push(alias);
                }
            }
        }
        let locations: Vec<_> = generics.iter().map(|generic| generic.at).collect();
        resolve_nested_shapes(&locations, &mut shapes);
        shapes
    }

    /// Gives the parameters of the declaration being read what its
    /// `requires` says of them, before its body is.
    pub(in crate::values) fn bind_required(&mut self) {
        let bound = self.bindings();
        self.state_bound(bound);
    }

    /// The same for the side of the `requires` that is being tried
    /// ([`super::sides`]), within the loop passes that are being read.
    pub(super) fn bind_side(&mut self) {
        let mut bound = self.bindings();
        for (at, given) in self.flow.bound() {
            if !bound.iter().any(|(known, _)| known == at) {
                bound.push((*at, given.clone()));
            }
        }
        self.state_bound(bound);
    }

    /// States what follows where the parameters are `bound`.
    fn state_bound(&mut self, bound: Vec<(Location, Argument)>) {
        let equated = self.equated(&bound);
        self.bind_generics(bound, equated);
        // Judged with what is bound in place.
        let mut structs = self.structs_stated();
        // GEN-7d: a parent can name an equated constant even when the
        // argument and its destination do not, as in T is Sized<N>.
        for (_, parent) in &mut structs {
            if let Some(placed) = self.flow.equated().placed_in(parent) {
                *parent = placed;
            }
        }
        self.flow.state_structs(structs);
        self.refresh_conversion_bounds();
    }

    /// GEN-7d, GEN-10h: refresh the conversion bounds at body entry and
    /// when a field loop introduces a new type for the current field.
    pub(in crate::values) fn refresh_conversion_bounds(&mut self) {
        let domains = self.conversion_domains();
        let generics = &self.env.signature.generics;
        let is_pack = |at: Location| {
            (generics.iter())
                .any(|slot| slot.at == at && matches!(slot.kind, GenericKind::Pack { .. }))
        };
        let types = generics.iter().filter(|generic| match &generic.kind {
            GenericKind::Type | GenericKind::Plain => true,
            GenericKind::Value(ty) => equal_as_one_constant(ty),
            GenericKind::Pack { .. } => false,
        });
        // GEN-10h: a selected field participates like a type parameter.
        let fields = self.flow.fields().iter().map(|field| {
            let name = field.label.clone();
            (
                field.at,
                Argument::Type(Type::Parameter { name, at: field.at }),
            )
        });
        let slots = Slots {
            parameters: types
                .map(|generic| (generic.at, symbolic_argument(generic)))
                .chain(fields)
                .collect(),
            is_pack: &is_pack,
        };
        let equal = domains.equal_types(self.equal_values(), &slots);
        // GEN-3b.5: equalities that exclude each other leave no combination.
        let trials = (equal.as_ref()).and_then(|equal| self.trials_stated(&domains, equal));
        self.flow.state_trials(trials);
        self.flow.state_equal_types(equal.unwrap_or_default());
    }

    /// The constants that the `requires` says are the same: a generic value
    /// parameter and what it binds that to ([`Typer::bindings`]) or the one
    /// choice a membership leaves it, two parameters, and an expression of
    /// some and what it is equated with (`n == m + 1`).
    fn equated(&self, bound: &[(Location, Argument)]) -> EqualConstants {
        // GEN-3, condition 4: an equality is the `==` a program evaluates.
        // It holds of the two zeros of an `f64`, which are two constants.
        fn zero(value: &ConstantValue) -> bool {
            match value {
                ConstantValue::Boxed(_, value, _) => zero(value),
                ConstantValue::Float(value) => *value == 0.0,
                ConstantValue::List(values)
                | ConstantValue::Tuple(values)
                | ConstantValue::Set(values, _)
                | ConstantValue::Dict(values, _) => values.iter().any(zero),
                _ => false,
            }
        }
        let mut equalities = Equalities::new();
        // `bound` has each parameter once, with a value that is held for the
        // body in any case. The limit is for what is copied beside those.
        let mut state = |at: Location, argument: &Argument| {
            let mut generics = self.env.signature.generics.iter();
            if let Argument::Constant(constant) = argument
                && !zero(&constant.value)
                && let Some(generic) = generics.find(|generic| generic.at == at)
            {
                equalities.add(itself(generic), constant.value.clone(), usize::MAX);
            }
        };
        for (at, argument) in bound {
            state(*at, argument);
        }
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return equalities.follow();
        };
        // A membership binds nothing (GEN-3), and one that leaves a single
        // choice still says what the parameter is: `n in {3}`.
        for (at, choices) in self.finite_domains().parameter_memberships() {
            if let [choice] = choices {
                state(at, choice);
            }
        }
        self.add_equalities(&condition, &mut equalities, false);
        equalities.follow()
    }

    /// GEN-3, GEN-7, GEN-10: charge each pair before reading the next.
    /// A short name may stand for a long constant many times.
    fn add_equalities(
        &self,
        condition: &SourceUse,
        equalities: &mut Equalities,
        only_parameters: bool,
    ) {
        let mut relations = Vec::new();
        conjoined_relations(condition, &mut relations);
        for relation in relations {
            if relation.predicate() == Some(Predicate::Equal)
                && let Some((left, right)) = relation.predicate_pair()
                && (!only_parameters
                    || self.own_value_parameter(&left).is_some()
                    || self.own_value_parameter(&right).is_some())
                && let Some((one, other)) = self.equal_constants(&left, &right)
            {
                equalities.add(one, other, left.text().len() + right.text().len());
            }
        }
    }

    /// GEN-3, GEN-7: the values that the `requires` equates, each pair with a
    /// parameter on one side or both: `N == M`, `N == 2`.
    fn equal_values(&self) -> Vec<(Argument, Argument)> {
        let Some(condition) = self.env.declaration.stated_condition(self.env.program) else {
            return Vec::new();
        };
        let mut equalities = Equalities::new();
        // GEN-3b.5: seed the same direct bindings as equated(). A value
        // already held for the body costs no extra budget, and a second
        // parameter bound to it shares the first one's identity.
        for (at, argument) in self.flow.bound() {
            if let Argument::Constant(constant) = argument
                && let Some(generic) = self.env.signature.generics.iter().find(|g| g.at == *at)
                && matches!(&generic.kind, GenericKind::Value(ty) if equal_as_one_constant(ty))
            {
                equalities.add(itself(generic), constant.value.clone(), usize::MAX);
            }
        }
        self.add_equalities(&condition, &mut equalities, true);
        equalities
            .into_pairs()
            .into_iter()
            .map(|(one, other)| (unwritten(one), unwritten(other)))
            .collect()
    }

    /// GEN-3, GEN-7: the constants that the operands of an equality come to,
    /// still naming the parameters they are computed from, where both are of
    /// one type whose `==` holds of one constant alone (GEN-3c, condition 4).
    pub(super) fn equal_constants(
        &self,
        left: &SourceUse,
        right: &SourceUse,
    ) -> Option<(ConstantValue, ConstantValue)> {
        let own = [left, right].map(|operand| self.own_value_parameter(operand));
        let ty = match own.into_iter().flatten().next() {
            Some(GenericParameter {
                kind: GenericKind::Value(ty),
                ..
            }) => ty.clone(),
            Some(_) => return None,
            None => self.typed_value(left.view(), None).ok()?.ty()?.clone(),
        };
        if !equal_as_one_constant(&ty) {
            return None;
        }
        let read = |operand: &SourceUse, own: Option<&GenericParameter>| {
            if let Some(generic) = own {
                return matches!(&generic.kind, GenericKind::Value(own) if *own == ty)
                    .then(|| itself(generic));
            }
            let read = self.typed_value(operand.view(), Some(&ty)).ok()?;
            // `==` compares an `i64` with an `f64` too, which is no size.
            if read.ty() != Some(&ty) {
                return None;
            }
            let value = crate::constant::fit(read, Some(&ty), self.env.program).ok()?;
            (crate::constant::worked_out(&value) && !crate::constant::contains_unknown(&value))
                .then_some(value)
        };
        Some((read(left, own[0])?, read(right, own[1])?))
    }
}

/// `value` as an argument, for a comparison that does not read its text.
pub(super) fn unwritten(value: ConstantValue) -> Argument {
    Argument::Constant(Constant {
        text: String::new(),
        value,
    })
}

/// GEN-3c, condition 4: whether `==` of two values of `ty` holds of one
/// constant alone. It does not for an `f64`, which has two zeros and a NaN.
/// TYPE-7: two members of one enum are equal where they are the same member.
fn equal_as_one_constant(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Scalar(Scalar::I64 | Scalar::Bool | Scalar::Str | Scalar::Duration)
            | Type::Named {
                kind: NamedKind::Enum,
                ..
            }
    )
}

/// A generic value parameter as the constant that names it.
fn itself(generic: &GenericParameter) -> ConstantValue {
    ConstantValue::Parameter {
        name: generic.name.clone(),
        at: generic.at,
    }
}

/// GEN-3c, GEN-10b: check both sides with one trial before recording
/// any bindings. In a membership only the alternative offers a binding.
fn pattern_sources(
    (pattern, actual): (&Type, &Type),
    view: Option<usize>,
    (generics, fixed): (&[GenericParameter], &[bool]),
    (packs, known): (&PackTypes<'_>, &[(Location, &Argument)]),
    (blanks, caller): (&[(Location, &Argument)], &[Location]),
    offered: Option<&[bool]>,
    sources: &mut Vec<(usize, Vec<usize>)>,
) {
    // GEN-8d: collect dependencies before substituting forwarded types.
    let slots = |ty: &Type| {
        (0..generics.len())
            .filter(|&i| !fixed[i] && mentions(ty, &[generics[i].at]))
            .collect::<Vec<_>>()
    };
    let left = slots(pattern);
    let right = slots(actual);
    if left.is_empty() && right.is_empty() {
        return;
    }
    // GEN-17b, GEN-3d: project keyed members with this witness in place.
    let project = |ty| packs.project(ty, known).map(strip_null_where_resolved);
    let written = (pattern, actual);
    let (Ok(pattern), Ok(actual)) = (project(pattern), project(actual)) else {
        return;
    };
    // GEN-1, GEN-7c: infer from the fixed evidence in both directions.
    // A symbolic occurrence cannot hide a later fixed value. A binding
    // from one side must also hold everywhere it occurs on the other.
    let mut inferred = vec![None; generics.len()];
    let (mut a, mut b) = (pattern.clone(), actual.clone());
    let mut resolved = 0;
    loop {
        for (from, to) in [(&b, &a), (&a, &b)] {
            if mentions_any(from) {
                infer(
                    to,
                    &substitute_within(from, blanks),
                    generics,
                    &mut inferred,
                );
            } else {
                infer(to, from, generics, &mut inferred);
            }
        }
        let trial: Vec<_> = generics
            .iter()
            .zip(&inferred)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        // GEN-3c: k and m can supply the repeated law only after
        // earlier positions fixed them. Inference only fills empty slots.
        if trial.len() == resolved {
            break;
        }
        resolved = trial.len();
        let checked = |ty| strip_null_where_resolved(substitute_within(ty, &trial));
        a = checked(&pattern);
        b = checked(&actual);
    }
    let compatible = if !whole(&a) || !whole(&b) || mentions_any(&a) || mentions_any(&b) {
        types_meet_under(
            &a,
            &b,
            &|at| {
                generics.iter().any(|generic| {
                    generic.at == at && matches!(generic.kind, GenericKind::Pack { .. })
                })
            },
            &|at| caller.contains(&at),
        )
    } else {
        same_type(&a, &b) == Some(true)
    };
    if !compatible {
        return;
    }
    let mut record = |ty: &Type, needed: &[usize], inputs: &[usize]| {
        if needed.is_empty() {
            return;
        }
        // A pending input may expose further slots. A self-match only
        // identifies reachable slots after the joint consistency check.
        if view.is_some() || !inputs.is_empty() {
            infer(ty, ty, generics, &mut inferred);
        }
        for &index in needed {
            if offered.is_none_or(|slots| slots[index]) && inferred[index].is_some() {
                let mut from = inputs.to_vec();
                from.extend(view);
                from.extend(needed.iter().copied().filter(|&i| i != index));
                sources.push((index, from));
            }
        }
    };
    record(written.0, &left, &right);
    if offered.is_none() {
        record(written.1, &right, &left);
    }
}
