//! What a declaration's `requires` says its generic value parameters are
//! the same constant as (GEN-3, GEN-7), for the body's reading. Part of the
//! `requires` checks ([`super`]).

use hgl_diagnostics::Location;

use super::super::dependent_packs::PackTypes;
use super::super::fit::whole;
use super::super::inference::unsaid;
use super::super::quantifiers;
use super::super::unification::infer;
use super::{
    conjoined_relations, mentions, same_type, strip_null_where_resolved, substitute_within,
    types_may_meet,
};
use crate::body::terms::Predicate;
use crate::hir::TypePackArgument;
use crate::program::{Binding, Declaration};
use crate::type_facts::mentions_any;
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, Scalar, Type,
};
use crate::values::{SourceUse, Typer};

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
        let parameter = |operand: &SourceUse| match self.binding(operand)? {
            Binding::Local { at, .. } => generics.iter().position(|generic| generic.at == *at),
            Binding::Declarations { .. } => None,
        };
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
        // GEN-10f.5: S == tuple<Box<k>, i64> fixes the shape of S
        // before k arrives. A field view must respect such an equality
        // whichever conjunct comes first.
        let fields_of = |slot: usize| {
            conjuncts.iter().find_map(|conjunct| {
                if conjunct.predicate() != Some(Predicate::Equal) {
                    return None;
                }
                let (left, right) = conjunct.predicate_pair()?;
                let other = if parameter(&left) == Some(slot) {
                    right
                } else if parameter(&right) == Some(slot) {
                    left
                } else {
                    return None;
                };
                let written = self.env.program.written_of(other.owner, other.used)?;
                let ty = super::strip_null(types.project(&written.ty, &known).ok()?)?;
                let fields = super::field_types(self.env.program, &ty)?;
                Some(
                    fields
                        .unwrap_or_default()
                        .into_iter()
                        .map(Argument::Type)
                        .collect::<Vec<_>>(),
                )
            })
        };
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
            let mut consider = |view: Option<usize>, bindings: &[(Location, &Argument)]| {
                let start = sources.len();
                let mut record = |follows: &SourceUse, other: &SourceUse, offer: bool| {
                    // GEN-10b.1-2: equality can bind a value parameter,
                    // whereas a membership can only offer type patterns.
                    if let Some(index) = self.value_parameter_slot(generics, follows) {
                        if relation.predicate() == Some(Predicate::Equal) {
                            let mut inputs: Vec<_> = view.into_iter().collect();
                            other.visit(|part| {
                                inputs.extend(parameter(part));
                                true
                            });
                            sources.push((index, inputs));
                        }
                        return true;
                    }
                    let written =
                        |term: &SourceUse| self.env.program.written_of(term.owner, term.used);
                    let (Some(pattern), Some(actual)) = (written(follows), written(other)) else {
                        return true;
                    };
                    pattern_sources(
                        (&pattern.ty, &actual.ty),
                        view,
                        (generics, fixed),
                        (&types, bindings),
                        &blanks,
                        |slot| offer && offered.as_ref().is_none_or(|slots| slots[slot]),
                        &mut sources,
                    )
                };
                if relation.predicate() == Some(Predicate::Equal) {
                    // GEN-1: a contradiction in either direction
                    // rules out every binding from this equality.
                    if !record(&left, &right, true) || !record(&right, &left, true) {
                        sources.truncate(start);
                    }
                } else if membership {
                    // GEN-10b.2: check the subject for contradictions
                    // too, but only alternatives can offer a binding.
                    for alternative in right.parts() {
                        if record(&left, &alternative, false) {
                            record(&alternative, &left, true);
                        }
                    }
                }
            };
            let Some(domain) = conjunct.iteration_domain() else {
                consider(None, &known);
                continue;
            };
            let Some((callee, subject)) =
                super::field_view(domain.clone()).or_else(|| super::pack_view(domain.clone()))
            else {
                continue;
            };
            if self.binding(&callee).is_some() {
                continue;
            }
            // GEN-10b/f: a captured pack may have a known length and
            // still depend on the caller. Use its entries in this trial.
            let pending = parameter(&subject).filter(|&slot| !fixed[slot]);
            let Some(name) = conjunct.quantifier_name() else {
                continue;
            };
            let elements = if let Some(slot) = pending
                && !packs
                    .iter()
                    .any(|pack| pack.parameter == slot && !pack.infer_from_arguments)
                && (!bound[slot]
                    || matches!(
                        found[slot],
                        Some(Argument::Type(
                            Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown
                        ))
                    )) {
                let Some(elements) = (callee.bare_name() == Some(crate::FIELD_TYPES))
                    .then(|| fields_of(slot))
                    .flatten()
                else {
                    consider(pending, &known);
                    continue;
                };
                elements
            } else {
                let Some(elements) = quantifiers::view_elements(
                    self.env.program,
                    domain,
                    &name.text,
                    generics,
                    packs,
                    found,
                ) else {
                    continue;
                };
                elements
            };
            let at = Location::new(declaration.at.file, name.span);
            let mut bindings = known.clone();
            for element in &elements {
                bindings.push((at, element));
                consider(pending, &bindings);
                bindings.pop();
            }
        }
        sources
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
    /// choice a membership leaves, and for two it equates, the one for the
    /// other. No chain of them comes back to
    /// where it starts.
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
        // A membership binds nothing (GEN-3), and one that leaves a single
        // choice still says what the parameter is: `n in {3}`.
        for (at, choices) in self.finite_domains().memberships() {
            if let [choice] = choices.as_slice()
                && one(choice)
                && stated.iter().all(|(own, _)| *own != at)
            {
                stated.push((at, choice.clone()));
            }
        }
        let mut relations = Vec::new();
        conjoined_relations(&condition, &mut relations);
        for relation in relations {
            if relation.predicate() != Some(Predicate::Equal) {
                continue;
            }
            let Some((ref left, ref right)) = relation.predicate_pair() else {
                continue;
            };
            let (Some(left), Some(right)) = (
                self.own_value_parameter(left),
                self.own_value_parameter(right),
            ) else {
                continue;
            };
            // `==` of these types holds of one constant alone.
            if left.kind != right.kind
                || !matches!(
                    left.kind,
                    GenericKind::Value(Type::Scalar(
                        Scalar::I64 | Scalar::Bool | Scalar::Str | Scalar::Duration
                    ))
                )
            {
                continue;
            }
            // What each comes to by the equalities before this one.
            let end = |generic: &GenericParameter| {
                let mut end = Constant {
                    text: generic.name.clone(),
                    value: ConstantValue::Parameter {
                        name: generic.name.clone(),
                        at: generic.at,
                    },
                };
                while let ConstantValue::Parameter { at, .. } = &end.value
                    && let Some((_, Argument::Constant(next))) =
                        stated.iter().find(|(own, _)| own == at)
                {
                    end = next.clone();
                }
                end
            };
            let (left, right) = (end(left), end(right));
            match (&left.value, &right.value) {
                (ConstantValue::Parameter { at, .. }, _) if left != right => {
                    stated.push((*at, Argument::Constant(right)));
                }
                (_, ConstantValue::Parameter { at, .. }) if left != right => {
                    stated.push((*at, Argument::Constant(left)));
                }
                _ => {}
            }
        }
        stated
    }
}

/// GEN-3c: record the slots inference can reach in one direction.
/// Return false if known parts rule out the whole equality.
fn pattern_sources(
    (pattern, actual): (&Type, &Type),
    view: Option<usize>,
    (generics, fixed): (&[GenericParameter], &[bool]),
    (packs, known): (&PackTypes<'_>, &[(Location, &Argument)]),
    blanks: &[(Location, &Argument)],
    offers: impl Fn(usize) -> bool,
    sources: &mut Vec<(usize, Vec<usize>)>,
) -> bool {
    // GEN-8d: record dependencies before substituting a caller's type
    // for a slot. A forwarded tuple may still have open elements, but
    // it can never become a struct. Scan each side once per parameter.
    let slots = |ty: &Type| {
        (0..generics.len())
            .filter(|&i| !fixed[i] && mentions(ty, &[generics[i].at]))
            .collect::<Vec<_>>()
    };
    let needed = slots(pattern);
    if needed.is_empty() {
        return true;
    }
    let inputs = slots(actual);
    // GEN-17b, GEN-3d: project each keyed member with this witness
    // in place before reading strips and comparing the two sides.
    let project = |ty| packs.project(ty, known).map(strip_null_where_resolved);
    let (Ok(pattern), Ok(actual)) = (project(pattern), project(actual)) else {
        return false;
    };
    let mut inferred = vec![None; generics.len()];
    // GEN-7c: inference keeps the first binding. An earlier symbolic
    // occurrence cannot hide two contradictory fixed values.
    if mentions_any(&actual) {
        let evidence = substitute_within(&actual, blanks);
        infer(&pattern, &evidence, generics, &mut inferred);
    } else {
        infer(&pattern, &actual, generics, &mut inferred);
    }
    let trial: Vec<_> = generics
        .iter()
        .zip(&inferred)
        .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
        .collect();
    // GEN-1: a slot has the same binding on both sides.
    let checked = strip_null_where_resolved(substitute_within(&pattern, &trial));
    let actual = strip_null_where_resolved(substitute_within(&actual, &trial));
    // GEN-7c: an open part may still meet its opposite, but cannot
    // repair a mismatch elsewhere. Closed types must agree exactly.
    let compatible =
        if !whole(&checked) || !whole(&actual) || mentions_any(&checked) || mentions_any(&actual) {
            types_may_meet(&checked, &actual, &|at| {
                generics.iter().any(|generic| {
                    generic.at == at && matches!(generic.kind, GenericKind::Pack { .. })
                })
            })
        } else {
            same_type(&checked, &actual) == Some(true)
        };
    if !compatible {
        return false;
    }
    if view.is_some() || !inputs.is_empty() {
        // A pending type may expose further slots. A self-match only
        // identifies reachable slots after the consistency check.
        infer(&pattern, &pattern, generics, &mut inferred);
    }
    for &index in &needed {
        if offers(index) && inferred[index].is_some() {
            let mut from = inputs.clone();
            from.extend(view);
            from.extend(needed.iter().copied().filter(|&i| i != index));
            sources.push((index, from));
        }
    }
    true
}
