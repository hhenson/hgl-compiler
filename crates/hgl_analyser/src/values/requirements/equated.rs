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
use crate::hir::TypePackArgument;
use crate::program::{Binding, Declaration};
use crate::substitution::{argument_weight, placed};
use crate::type_facts::mentions_any;
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, Scalar, Type,
};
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
        let mut terms = Vec::new();
        super::conjoined_terms(
            condition,
            &|term| term.predicate() != Some(Predicate::And),
            &mut terms,
        );
        let mut links = HashMap::<Location, Vec<Location>>::new();
        for term in terms {
            let mut reads = term.generic_reads(self.env.program);
            let Some(first) = reads.next() else {
                continue;
            };
            // Linking each read to the first connects the whole conjunct
            // without constructing a pair for every two reads.
            for at in reads.filter(|at| *at != first) {
                links.entry(first).or_default().push(at);
                links.entry(at).or_default().push(first);
            }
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
                links.entry(generic.at).or_default().extend(types);
            }
        }
        let mut pending: Vec<_> = seeds.into_iter().collect();
        let mut related = HashSet::new();
        while let Some(at) = pending.pop() {
            if related.insert(at)
                && let Some(next) = links.get(&at)
            {
                pending.extend(next);
            }
        }
        related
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
                    Some(Argument::Type(Type::PackMember { .. } | Type::Unknown))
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
                .instance_value_with_keys(other.view(), &expected, (&[], &[]), keys)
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
                    Type::Unknown | Type::StripNull(_) | Type::PackMember { .. } => {}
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
        resolve_nested_shapes(generics, &mut shapes);
        shapes
    }

    /// Gives the parameters of the declaration being read what its
    /// `requires` says of them, before its body is.
    pub(in crate::values) fn bind_required(&mut self) {
        let bound = self.bindings();
        let equated = self.equated(&bound);
        self.bind_generics(bound, equated);
        // Judged with what is bound in place.
        let structs = self.structs_stated();
        self.flow.state_structs(structs);
    }

    /// What the `requires` says each generic value parameter is the same
    /// constant as: what it binds one to ([`Typer::bindings`]), the one
    /// choice a membership leaves, for two it equates, the one for the
    /// other, and for one it equates with an expression of others, that
    /// expression (`n == m + 1`). No chain of them comes back to where it
    /// starts.
    fn equated(&self, bound: &[(Location, Argument)]) -> Vec<(Location, Argument)> {
        // GEN-3, condition 4: an equality is the `==` a program evaluates.
        // It holds of the two zeros of an `f64`, which are two constants.
        fn zero(value: &ConstantValue) -> bool {
            match value {
                ConstantValue::Float(value) => *value == 0.0,
                ConstantValue::List(values) | ConstantValue::Tuple(values) => {
                    values.iter().any(zero)
                }
                _ => false,
            }
        }
        let one = |argument: &Argument| matches!(argument, Argument::Constant(constant) if !zero(&constant.value));
        let mut stated: Vec<(Location, Argument)> = bound
            .iter()
            .filter(|(_, argument)| one(argument))
            .cloned()
            .collect();
        let Some(condition) = self.env.declaration.written_condition(self.env.program) else {
            return stated;
        };
        let own = self.env.generic_locations();
        let mut chosen = Vec::new();
        // A membership binds nothing (GEN-3), and one that leaves a single
        // choice still says what the parameter is: `n in {3}`.
        for (at, choices) in self.finite_domains().memberships() {
            if let [choice] = choices.as_slice()
                && one(choice)
                && stated.iter().all(|(own, _)| *own != at)
            {
                match choice {
                    Argument::Constant(value) if value.value.names_one_of(&own) => {
                        chosen.push((at, value.clone()));
                    }
                    _ => stated.push((at, choice.clone())),
                }
            }
        }
        for (at, value) in chosen {
            let mut generics = self.env.signature.generics.iter();
            if let Some(generic) = generics.find(|generic| generic.at == at) {
                equate(&mut stated, itself(generic), value);
            }
        }
        let mut relations = Vec::new();
        conjoined_relations(&condition, &mut relations);
        // GEN-3c: the order the conjuncts are written in decides nothing.
        // Two parameters are made one before an expression is taken for
        // either, so `n == m + 1 && n == k && k == 3` still gives n its 3.
        let mut computed = Vec::new();
        for relation in relations {
            if relation.predicate() != Some(Predicate::Equal) {
                continue;
            }
            let Some((left, right)) = relation.predicate_pair() else {
                continue;
            };
            match (
                self.own_value_parameter(&left),
                self.own_value_parameter(&right),
            ) {
                (Some(left), Some(right)) => {
                    if left.kind == right.kind && one_constant_equal(&left.kind) {
                        equate(&mut stated, itself(left), itself(right));
                    }
                }
                (Some(generic), None) => computed.push((generic, right)),
                (None, Some(generic)) => computed.push((generic, left)),
                (None, None) => {}
            }
        }
        for (generic, operand) in computed {
            if let Some(value) = self.computed_operand(generic, &operand) {
                equate(&mut stated, itself(generic), value);
            }
        }
        stated
    }

    /// GEN-3, GEN-7: what `operand`, which a `requires` equates with
    /// `generic`, comes to as a constant of the same type, still naming the
    /// parameters it is computed from: the `m + 1` of `n == m + 1`.
    fn computed_operand(
        &self,
        generic: &GenericParameter,
        operand: &SourceUse,
    ) -> Option<Constant> {
        let GenericKind::Value(ty) = &generic.kind else {
            return None;
        };
        if !one_constant_equal(&generic.kind) {
            return None;
        }
        let read = self.typed_value(operand.view(), Some(ty)).ok()?;
        // `==` compares an `i64` with an `f64` too, which is no size.
        if read.ty() != Some(ty) {
            return None;
        }
        let value = crate::constant::fit(read, Some(ty), self.env.program).ok()?;
        valued(&value).then(|| Constant {
            text: operand.text().trim().to_string(),
            value,
        })
    }
}

/// The most an expression that stands for a parameter may weigh. Each of
/// `a == b + b && b == c + c && ...` doubles what `a` comes to.
const EQUATED_WEIGHT: usize = 100;

/// Whether `==` of two values of a parameter of this kind holds of one
/// constant alone (GEN-3c, condition 4).
fn one_constant_equal(kind: &GenericKind) -> bool {
    matches!(
        kind,
        GenericKind::Value(Type::Scalar(
            Scalar::I64 | Scalar::Bool | Scalar::Str | Scalar::Duration
        ))
    )
}

/// Whether a constant has a value once its parameters are given.
fn valued(value: &ConstantValue) -> bool {
    crate::constant::worked_out(value) && !crate::constant::contains_unknown(value)
}

/// A generic value parameter as the constant that names it.
fn itself(generic: &GenericParameter) -> Constant {
    Constant {
        text: generic.name.clone(),
        value: ConstantValue::Parameter {
            name: generic.name.clone(),
            at: generic.at,
        },
    }
}

/// Adds to what is `stated` that `left` and `right` are one constant
/// (GEN-7), where one of them comes to a lone parameter that the other
/// does not name. The new entry is put in place in the entries before it,
/// so none names a parameter that has an entry.
fn equate(stated: &mut Vec<(Location, Argument)>, left: Constant, right: Constant) {
    let map: Vec<_> = stated.iter().map(|(at, value)| (*at, value)).collect();
    let left = placed(&Argument::Constant(left), &map);
    let right = placed(&Argument::Constant(right), &map);
    let (Argument::Constant(one), Argument::Constant(other)) = (&left, &right) else {
        return;
    };
    // What the other entries say can make an evaluation fail.
    if !valued(&one.value) || !valued(&other.value) {
        return;
    }
    let (at, value) = match (&one.value, &other.value) {
        (ConstantValue::Parameter { at, .. }, _) if !other.value.names_one_of(&[*at]) => {
            (*at, right)
        }
        (_, ConstantValue::Parameter { at, .. }) if !one.value.names_one_of(&[*at]) => (*at, left),
        _ => return,
    };
    let names = |argument: &Argument| match argument {
        Argument::Constant(constant) => constant.value.names_one_of(&[at]),
        _ => false,
    };
    // The weights are multiplied before anything is built, as
    // `substitute_within` does.
    let heaviest = stated
        .iter()
        .filter(|(_, entry)| names(entry))
        .map(|(_, entry)| argument_weight(entry))
        .fold(1, usize::max);
    if argument_weight(&value).saturating_mul(heaviest) > EQUATED_WEIGHT {
        return;
    }
    for (_, entry) in stated.iter_mut() {
        if names(entry) {
            *entry = placed(entry, &[(at, &value)]);
        }
    }
    stated.push((at, value));
}

/// GEN-3c: substitute inner shapes before their enclosing patterns.
/// Only a slot with no remaining dependencies enters the queue. A cycle
/// thus keeps its written outer shapes without expanding recursively.
fn resolve_nested_shapes(generics: &[GenericParameter], shapes: &mut [Option<Argument>]) {
    let mut dependents = vec![Vec::new(); shapes.len()];
    let mut needs = vec![Vec::new(); shapes.len()];
    let mut ready = Vec::new();
    for (slot, shape) in shapes.iter().enumerate() {
        let Some(Argument::Type(ty)) = shape else {
            continue;
        };
        if mentions_any(ty) {
            for (inner, generic) in generics.iter().enumerate() {
                if shapes[inner].is_some() && mentions(ty, &[generic.at]) {
                    needs[slot].push(inner);
                    dependents[inner].push(slot);
                }
            }
        }
        if needs[slot].is_empty() {
            ready.push(slot);
        }
    }
    let mut remaining: Vec<_> = needs.iter().map(Vec::len).collect();
    while let Some(inner) = ready.pop() {
        for &slot in &dependents[inner] {
            remaining[slot] -= 1;
            if remaining[slot] == 0
                && let Some(Argument::Type(ty)) = &shapes[slot]
            {
                let map: Vec<_> = needs[slot]
                    .iter()
                    .filter_map(|&i| Some((generics[i].at, shapes[i].as_ref()?)))
                    .collect();
                let resolved = strip_null_where_resolved(substitute_within(ty, &map));
                shapes[slot] = Some(Argument::Type(resolved));
                ready.push(slot);
            }
        }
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
