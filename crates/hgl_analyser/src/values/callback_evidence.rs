//! Type evidence positive argument requirements give a bare callback (GEN-3, FN-17).
//! A function given to a call is read through here, with what the call knows
//! of it. Part of the analyser's typing pass for static function arguments.

use super::SourceUse;
use super::call_terms::{CallbackLawInput, ResultRequirement};
use super::fit::{function_type, open, whole};
use super::modes::Modes;
use crate::body::Term;
use crate::body::TokenSite;
use crate::body::Use;
use crate::body::terms::{Aggregate, CollectionMode, Operand, Predicate};
use crate::hir::{self, Callee, Expr, ExprKind, PackKey, TypePackArgument, ValueCategory};
use crate::program::{Binding, DeclarationKind, Role};
use crate::types::{
    Argument, ConstantValue, Detail, FunctionParameter, FunctionType, GenericKind,
    GenericParameter, Signature, Type,
};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;
use crate::values::requirements::RequirementSource;
use crate::{Program, ReflectedPack, codes, error};
use hgl_diagnostics::{Category, Location};

use super::Candidate;
use super::Typer;
use super::dependent_packs::{
    PackTypes, bind, dependent_slot, pack_exclusions, reads_names, reflected_argument,
};
use super::inference::{
    mentions, partial_bindings, reference_equations, spreads, unknown_argument,
};
use super::operands::generic_default;
use super::requirements::{conjoined_terms, pack_view, trial_arguments};
use super::selection::{Specific, alternative_specificity};
use super::shared_packs::open_callback_places;
use super::unification::{infer, infer_equations, same_argument, tuple_pack_bindings, type_pack};
use crate::declared::{
    MemberTypes, names_parameter, same_type, substitute_with_members, substitute_with_packs,
    substitute_within, types_may_meet, weight,
};
use std::borrow::Cow;

/// Selection evidence only. The enclosing call still receives the original argument.
#[derive(Default)]
pub(super) struct CallbackEvidence {
    arguments: Vec<ArgumentPatterns>,
    witnesses: Vec<Witness>,
    receivers: Vec<Receiver>,
    results: Vec<Type>,
    enclosing_bindings: Vec<EnclosingBindings>,
}

/// A declaration whose `requires` a callback's inputs have to satisfy, with
/// what is known of its generics before the callback is read.
struct Receiver {
    declaration: (usize, usize),
    generics: Vec<GenericParameter>,
    found: Vec<Option<Argument>>,
    defaulted: Vec<usize>,
    /// The generic pack of the arguments, `As`, and the callback's, `Ps`.
    source: usize,
    target: usize,
    /// The result of the callback as the declaration writes it.
    result: Option<Type>,
}

impl Receiver {
    /// The generics with what `resolved` and the readings of a trial bind.
    fn known<'r>(
        &self,
        resolved: &[Supplied],
        readings: impl IntoIterator<Item = &'r MemberReading<'r>>,
    ) -> Vec<Option<Argument>> {
        let mut known = self.found.clone();
        let mut bind = |at: Location, value: &Argument| {
            let slot = self.generics.iter().position(|generic| generic.at == at);
            if let Some(slot) = slot {
                known[slot].get_or_insert_with(|| value.clone());
            }
        };
        for (at, value) in resolved {
            if let Some(value) = value {
                bind(*at, value);
            }
        }
        for (at, value) in readings
            .into_iter()
            .flat_map(|reading| reading.shared_bindings())
        {
            bind(at, value);
        }
        known
    }

    /// What `found` has beyond what was known before the callback.
    fn learned(&self, found: Vec<Option<Argument>>) -> impl Iterator<Item = Supplied> {
        self.generics
            .iter()
            .zip(found)
            .zip(&self.found)
            .filter(|((_, now), before)| before.is_none() && now.is_some())
            .map(|((generic, now), _)| (generic.at, now))
    }
}

/// The patterns of an argument under a positive `any` (GEN-10b).
struct Witness {
    rule: ArgumentPatterns,
    /// The generics that each alternative of the `any` names.
    named: Vec<Location>,
}

impl Witness {
    /// GEN-10b.2-3: the generic that the `any` binds where its argument is
    /// `actual`. Each alternative has to name it, and no other generic of the
    /// receiver may be open in the one that fits. The entry type `Ps[arg]` is
    /// not counted: the same argument gives it, as the illustration of
    /// GEN-34 and GEN-35 takes `dict<K, Ps[arg]>`.
    fn supplies<'w>(
        &'w self,
        known: Option<&'w Type>,
        actual: &'w Type,
        supplied: &'w [Supplied],
    ) -> impl Iterator<Item = Location> + 'w {
        let rule = &self.rule;
        rule.patterns.iter().filter_map(move |pattern| {
            let mut open = rule.open_generics(pattern, supplied);
            let only = open.next()?;
            if open.next().is_some() || !self.named.contains(&only) {
                return None;
            }
            let inferred = rule.fit(pattern, actual)?;
            known
                .zip(selected_type(&inferred, rule.target))
                .is_none_or(|(known, ty)| same_type(known, ty) != Some(false))
                .then_some(only)
        })
    }

    /// The value of the generic `at` where every argument that can satisfy
    /// the `any` gives it the same one. An argument that gives another
    /// generic a value other than its `resolved` one cannot satisfy it.
    fn value(
        &self,
        at: Location,
        inputs: &[Option<ReachedInput<'_>>],
        resolved: [&[Supplied]; 2],
    ) -> Option<Argument> {
        let rule = &self.rule;
        let slot = rule.generics.iter().position(|generic| generic.at == at)?;
        let refuted = |inferred: &[Option<Argument>]| {
            rule.generics.iter().zip(inferred).any(|(generic, given)| {
                resolved.into_iter().flatten().any(|(other, value)| {
                    *other == generic.at
                        && given
                            .as_ref()
                            .zip(value.as_ref())
                            .is_some_and(|(one, two)| same_argument(one, two) == Some(false))
                })
            })
        };
        let mut fits = Vec::new();
        for &(key, known, actual) in inputs.iter().flatten() {
            if !rule.applies(key) {
                continue;
            }
            for pattern in &rule.patterns {
                let Some(inferred) = rule.fit(pattern, actual) else {
                    continue;
                };
                let agrees = known
                    .zip(selected_type(&inferred, rule.target))
                    .is_none_or(|(known, ty)| same_type(known, ty) != Some(false));
                if agrees && !refuted(&inferred) {
                    fits.push(inferred);
                }
            }
        }
        one_value(fits.iter().map(|inferred| inferred[slot].as_ref()))
    }
}

/// Whether nothing of `value` is still to be found.
fn settled(value: &Argument) -> bool {
    match value {
        Argument::Type(ty) => whole(ty),
        Argument::Constant(constant) => !matches!(constant.value, ConstantValue::Unknown),
        Argument::NoResult => true,
    }
}

/// The value that all of `values` are. `None` where there is none, or where
/// two of them may differ.
fn one_value<'v>(mut values: impl Iterator<Item = Option<&'v Argument>>) -> Option<Argument> {
    let first = values.next()??;
    (settled(first)
        && values.all(|other| other.is_some_and(|other| same_argument(first, other) == Some(true))))
    .then(|| first.clone())
}

/// A generic of a receiver that something other than an alternative under
/// test supplies, with its value where that is already one (GEN-34.5).
pub(super) type Supplied = (Location, Option<Argument>);

/// Notes that the generic `at` is resolved, and its `value` where that is
/// known. False where `supplied` has as much already.
fn learn(supplied: &mut Vec<Supplied>, at: Location, value: Option<Argument>) -> bool {
    let Some((_, known)) = supplied.iter_mut().find(|(other, _)| *other == at) else {
        supplied.push((at, value));
        return true;
    };
    let new = known.is_none() && value.is_some();
    if new {
        *known = value;
    }
    new
}

/// How an argument is keyed in a reflected pack: by the callback's parameter
/// name, or by its position in a positional pack (FN-8, GEN-17).
#[derive(Clone, Copy)]
pub(super) struct InputKey<'i> {
    pub(super) name: Option<&'i str>,
    pub(super) position: Option<usize>,
}

impl<'i> InputKey<'i> {
    /// A named parameter of a callback.
    fn named(name: &'i str) -> Self {
        Self {
            name: Some(name),
            position: None,
        }
    }

    /// The pack key for this input, where it names or indexes one.
    fn pack_key(self) -> Option<PackKey> {
        self.name
            .map(|name| PackKey::Name(name.to_string()))
            .or_else(|| self.position.map(PackKey::Position))
    }
}

/// An input of a callback that an argument reaches: its key, the type it has
/// already, and the argument's.
pub(super) type ReachedInput<'i> = (InputKey<'i>, Option<&'i Type>, &'i Type);

impl CallbackEvidence {
    /// Does any positive argument requirement give a type to this callback?
    pub(super) fn is_empty(&self) -> bool {
        self.arguments.is_empty()
    }

    /// A known result that fits the open template and every declaration.
    pub(super) fn expected_result(&self, current: &Type) -> Option<&Type> {
        let result = self.results.iter().find(|result| whole(result))?;
        (!self.is_empty()
            && !whole(current)
            && same_type(current, result) != Some(false)
            && self
                .results
                .iter()
                .all(|other| same_type(result, other) != Some(false)))
        .then_some(result)
    }

    /// Result types and partial shapes stated by the receiver or candidate.
    pub(super) fn result_shapes(&self) -> &[Type] {
        &self.results
    }

    /// Result restrictions from the receiver and the bindings learned in a trial (GEN-3).
    pub(super) fn trial_result<'a>(
        &self,
        program: &Program,
        readings: impl IntoIterator<Item = &'a MemberReading<'a>>,
        include_requirements: bool,
    ) -> Result<ReflectedResultEvidence, ()> {
        let mut result = ReflectedResultEvidence::default();
        if self.enclosing_bindings.is_empty() {
            return Ok(result);
        }
        let bindings: Vec<_> = readings
            .into_iter()
            .flat_map(|reading| reading.shared_bindings())
            .collect();
        for scope in &self.enclosing_bindings {
            scope.add_result_evidence(program, &bindings, &mut result, include_requirements)?;
        }
        Ok(result)
    }

    /// Read the receiver's evidence and, in an operator trial, its candidate's.
    pub(super) fn from_callables<'a, 'b>(
        program: &Program,
        callables: impl IntoIterator<
            Item = (Candidate<'a>, &'b [(Location, &'b Argument)], &'b [usize]),
        >,
    ) -> Self {
        let mut evidence = Self::default();
        for ((module, declaration, signature), bindings, defaulted) in callables {
            let fixed: Vec<_> = bindings
                .iter()
                .copied()
                .filter(|(_, value)| settled(value))
                .collect();
            let unit = &program.modules[module];
            let Some(slot) = dependent_slot(unit, signature) else {
                continue;
            };
            let supplied = &signature.parameters[slot];
            let Some(source_index) = type_pack(supplied, &signature.generics) else {
                continue;
            };
            let source = &signature.generics[source_index];
            let callback = unit.dependent_packs[&supplied.at].function;
            let Some(template) = signature.parameters.iter().find_map(|parameter| {
                if parameter.at == callback
                    && let Type::Function(template) = &parameter.ty
                {
                    Some(template)
                } else {
                    None
                }
            }) else {
                continue;
            };
            let declared = &unit.declarations[declaration];
            let mut found: Vec<_> = signature
                .generics
                .iter()
                .map(|generic| {
                    fixed
                        .iter()
                        .find_map(|(at, value)| (*at == generic.at).then(|| (*value).clone()))
                })
                .collect();
            super::quantifiers::bind(program, declared, &signature.generics, &[], &mut found);
            let solved: Vec<_> = signature
                .generics
                .iter()
                .zip(&found)
                .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
                .collect();
            let partial = partial_bindings(&signature.generics, &found);
            let written_at = |node: &SourceUse| {
                program
                    .written_of(node.owner, node.used)
                    .filter(|ty| ty.at == node.at())
                    .map(|ty| &ty.ty)
            };
            let own: Vec<_> = signature
                .generics
                .iter()
                .map(|generic| generic.at)
                .collect();
            let mut record = |result: Type| {
                if !open(&result) && !evidence.results.contains(&result) {
                    evidence.results.push(result);
                }
            };
            if let Some(written) = &template.result {
                let before = substitute_within(written, &fixed);
                let result = substitute_within(written, &solved);
                if result != before || !mentions(written, &own) {
                    record(substitute_within(written, &partial));
                }
            }
            let Some(target) = &template.named_pack else {
                continue;
            };
            let Some(condition) = declared.written_condition(program) else {
                continue;
            };
            // GEN-3: a `strip_null(T)` reads the resolved T; where T is
            // not yet resolved it supplies no type, so the alternatives
            // that remain resolve the callback (FN-17).
            let type_at = |node: &SourceUse| {
                written_at(node)
                    .map(|ty| substitute_within(ty, &solved))
                    .and_then(super::requirements::strip_null)
            };
            let mut terms = Vec::new();
            conjoined_terms(
                &condition,
                &|kind| {
                    kind.relation()
                        || matches!(
                            kind.quantifier(),
                            Some(CollectionMode::All | CollectionMode::Any)
                        )
                },
                &mut terms,
            );
            let mut relations = Vec::new();
            let mut offered = Vec::new();
            let mut equalities = Vec::new();
            for term in terms {
                if term.relation() {
                    if term.predicate() == Some(Predicate::Equal)
                        && let Some((left, right)) = term.predicate_pair()
                        && let (Some(left), Some(right)) = (written_at(&left), written_at(&right))
                    {
                        if template.result.as_ref() == Some(left) {
                            record(substitute_within(right, &partial));
                        }
                        if template.result.as_ref() == Some(right) {
                            record(substitute_within(left, &partial));
                        }
                        let left = substitute_within(left, &solved);
                        let right = substitute_within(right, &solved);
                        if (mentions(&left, &own) || mentions(&right, &own))
                            && [&left, &right].iter().all(|ty| {
                                !ty.any_part(
                                    &|part| matches!(part, Type::PackMember { .. }),
                                    &|_| false,
                                )
                            })
                        {
                            equalities.push((left, right));
                        }
                    }
                    relations.push((term, None));
                    continue;
                }
                let (Some((view, name)), Some(body)) = (
                    term.iteration_domain().and_then(pack_view),
                    term.iteration_body(),
                ) else {
                    continue;
                };
                if view.bare_name() != Some("arg_keys")
                    || !matches!(
                        program.binding_of(name.owner, name.used),
                        Some(Binding::Local { at, .. }) if *at == source.at
                    )
                {
                    continue;
                }
                let Some(key) = term.quantifier_name() else {
                    continue;
                };
                let key = Location::new(declared.at.file, key.span);
                if term.quantifier() == Some(CollectionMode::Any) {
                    // GEN-10b.1-2: only one relation offers a binding.
                    let body = body.condition_term();
                    if body.relation() {
                        offered.push((body, Some(key)));
                    }
                    continue;
                }
                let mut members = Vec::new();
                conjoined_terms(&body, &|kind| kind.relation(), &mut members);
                relations.extend(members.into_iter().map(|relation| (relation, Some(key))));
            }
            let Some(mut variable) = signature
                .generics
                .iter()
                .find(|parameter| parameter.at == target.at)
                .cloned()
            else {
                continue;
            };
            // One pack member is the type variable we solve for in this pattern.
            // Give it a separate identity from the declaration of the whole pack.
            variable.at = Location::new(declared.at.file, condition.span());
            variable.kind = GenericKind::Type;
            let mut generics = signature.generics.clone();
            generics.push(variable);
            let read = |(relation, bound): &(SourceUse, Option<Location>)| {
                ArgumentPatterns::read(relation, *bound, source, target, &generics, &type_at)
            };
            let rules: Vec<_> = relations.iter().filter_map(read).collect();
            let target_index = signature
                .generics
                .iter()
                .position(|generic| generic.at == target.at);
            if let Some(target_index) = target_index {
                if !rules.is_empty() {
                    evidence
                        .witnesses
                        .extend(offered.iter().filter_map(|offer| {
                            let set = (offer.0.predicate() == Some(Predicate::Membership))
                                .then(|| offer.0.predicate_pair())
                                .flatten()
                                .map(|(_, set)| set);
                            let named = own
                                .iter()
                                .copied()
                                .filter(|&at| {
                                    set.as_ref().is_none_or(|set| {
                                        super::quantifiers::every_alternative_names(
                                            program, set, at,
                                        )
                                    })
                                })
                                .collect();
                            Some(Witness {
                                rule: read(offer)?,
                                named,
                            })
                        }));
                }
                // GEN-34.3: an operator and its candidate each state a
                // `requires`, and a choice has to satisfy both.
                evidence.receivers.push(Receiver {
                    declaration: (module, declaration),
                    generics: signature.generics.clone(),
                    found: found.clone(),
                    defaulted: defaulted.to_vec(),
                    source: source_index,
                    target: target_index,
                    result: template.result.clone(),
                });
            }
            evidence.arguments.extend(rules);
            let laws = condition.operations().any(|node| {
                node.constraint_call()
                    && crate::laws::query(unit, (node.owner, node.body()), node.used).is_some()
            }) || defaulted.iter().any(|&index| {
                generic_default(program, declared, &signature.generics[index]).is_some_and(|node| {
                    crate::laws::default_parameter(signature, node.body(), node.used).is_some()
                })
            });
            if laws
                || !equalities.is_empty()
                || template
                    .result
                    .as_ref()
                    .is_some_and(|result| mentions(result, &own))
            {
                evidence.enclosing_bindings.push(EnclosingBindings {
                    module,
                    declaration,
                    generics: signature.generics.clone(),
                    found,
                    equalities,
                    result: template.result.clone(),
                    defaulted: defaulted.to_vec(),
                    laws,
                });
            }
        }
        evidence
    }

    /// Alternatives that satisfy the ready positive requirements for one
    /// argument of a bare function or reference (GEN-34.5). A positive
    /// equality (GEN-3c.1) does not wait; a membership alternative that still
    /// names more than one unresolved type waits. Where every rule for this
    /// argument waits, returns one reading that supplies no type or pattern.
    /// Returns [`ReadingFailure::Limit`] where joining them spends the
    /// construct's allowance (EXPR-5).
    pub(super) fn bare_readings(
        &self,
        key: InputKey<'_>,
        known: Option<&Type>,
        actual: &Type,
        resolved: &[Supplied],
        may_step: &mut impl FnMut() -> bool,
    ) -> Result<Vec<MemberReading<'_>>, ReadingFailure> {
        let ready = |rule: &&ArgumentPatterns| !rule.waits(known.is_some(), true, actual, resolved);
        if self.rules(key).next().is_some() && !self.rules(key).any(|rule| ready(&rule)) {
            return Ok(vec![MemberReading::none()]);
        }
        let mut readings = Self::joined_readings(self.rules(key).filter(ready), actual, may_step)?;
        readings.retain(|reading| reading.agrees_with_resolved(resolved));
        Ok(readings)
    }

    /// Alternatives for `actual` that satisfy every one of the `rules`,
    /// spending the construct's allowance once more than one reading is in
    /// flight (EXPR-5).
    fn joined_readings<'e>(
        rules: impl Iterator<Item = &'e ArgumentPatterns>,
        actual: &Type,
        may_step: &mut impl FnMut() -> bool,
    ) -> Result<Vec<MemberReading<'e>>, ReadingFailure> {
        let mut groups = rules.peekable();
        if groups.peek().is_none() {
            return Ok(vec![MemberReading::unchanged(actual)]);
        }
        let mut readings = vec![MemberReading {
            ty: None,
            patterns: Vec::new(),
        }];
        let mut branched = false;
        for rule in groups {
            let alternatives: Vec<_> = rule
                .patterns
                .iter()
                .filter_map(|pattern| {
                    Some(FittedAlternative {
                        pattern,
                        rule,
                        inferred: rule.fit(pattern, actual)?,
                    })
                })
                .collect();
            let mut joined: Vec<MemberReading<'e>> = Vec::new();
            for reading in readings {
                for alternative in &alternatives {
                    // EXPR-5: once more than one reading is in flight, each
                    // combination and pairwise check spends the allowance so
                    // one argument cannot multiply readings without bound.
                    if branched && !may_step() {
                        return Err(ReadingFailure::Limit);
                    }
                    let ty = selected_type(&alternative.inferred, rule.target);
                    if reading
                        .ty
                        .as_ref()
                        .zip(ty)
                        .is_some_and(|(one, two)| same_type(one, two) == Some(false))
                    {
                        continue;
                    }
                    let mut joined_reading = reading.clone();
                    joined_reading.ty = joined_reading.ty.or_else(|| ty.cloned());
                    joined_reading.patterns.push(alternative.clone());
                    let mut subsumed = false;
                    for previous in &joined {
                        if branched && !may_step() {
                            return Err(ReadingFailure::Limit);
                        }
                        if previous.same_binding(&joined_reading)
                            && matches!(
                                previous.specificity(&joined_reading),
                                Specific::More | Specific::Same
                            )
                        {
                            subsumed = true;
                            break;
                        }
                    }
                    if subsumed {
                        continue;
                    }
                    joined.retain(|previous| {
                        !previous.same_binding(&joined_reading)
                            || joined_reading.specificity(previous) != Specific::More
                    });
                    joined.push(joined_reading);
                    if joined.len() > 1 {
                        branched = true;
                    }
                }
            }
            readings = joined;
        }
        // This only sets the search order. The final comparison also
        // considers combinations that rank equally or are incomparable.
        let mut precedence = Vec::with_capacity(readings.len());
        for reading in &readings {
            let mut count = 0;
            for other in &readings {
                if branched && readings.len() > 2 && !may_step() {
                    return Err(ReadingFailure::Limit);
                }
                if other.specificity(reading) == Specific::More {
                    count += 1;
                }
            }
            precedence.push(count);
        }
        let mut ordered: Vec<_> = precedence.into_iter().zip(readings).collect();
        ordered.sort_by_key(|(preceding, _)| *preceding);
        Ok(ordered.into_iter().map(|(_, reading)| reading).collect())
    }

    /// GEN-34.5: the generics that the call resolves without the types the
    /// callback leaves out. `written` is the result it declares or writes,
    /// `inputs` has the key of each input, the type it has already, and its
    /// argument (`None` where no input takes that argument), and
    /// `allow_equality` lets a positive equality (GEN-3c.1) supply its shared
    /// generics for a bare function.
    pub(super) fn supplied_generics(
        &self,
        program: &Program,
        written: Option<&Type>,
        inputs: &[Option<ReachedInput<'_>>],
        allow_equality: bool,
        may_step: &mut impl FnMut() -> bool,
    ) -> Result<Vec<Supplied>, ReadingFailure> {
        let mut supplied: Vec<Supplied> = Vec::new();
        // GEN-34.3: a written or declared result is known before the body is read.
        for receiver in &self.receivers {
            if let (Some(expected), Some(written)) = (&receiver.result, written) {
                let mut found = receiver.found.clone();
                infer(expected, written, &receiver.generics, &mut found);
                supplied.extend(receiver.learned(found));
            }
        }
        let entries: Option<Vec<_>> = inputs
            .iter()
            .map(|input| {
                let (key, _, actual) = (*input)?;
                Some((key.pack_key()?, actual.clone()))
            })
            .collect();
        let mut values = Vec::new();
        // GEN-3c.3: what one requirement resolves can let another resolve
        // more, so both kinds take turns until neither does. Each further
        // turn has one more generic or value.
        loop {
            self.learn_from_inputs(inputs, allow_equality, &mut supplied, &mut values, may_step)?;
            let waits = inputs.iter().flatten().any(|&(key, known, actual)| {
                self.rules(key)
                    .any(|rule| rule.waits(known.is_some(), allow_equality, actual, &supplied))
            });
            let Some(entries) = entries.as_ref().filter(|_| waits) else {
                break;
            };
            // GEN-3c: the other conjuncts can read the arguments alone, as
            // `any T in types(As) { T == set<K> }` does.
            let known: Vec<_> = supplied.iter().chain(&values).cloned().collect();
            let mut progress = false;
            for receiver in &self.receivers {
                let (module, declaration) = receiver.declaration;
                let mut found = receiver.known(&known, []);
                super::quantifiers::bind(
                    program,
                    &program.modules[module].declarations[declaration],
                    &receiver.generics,
                    &[TypePackArgument::keyed(receiver.source, entries.clone())],
                    &mut found,
                );
                for (at, value) in receiver.learned(found) {
                    progress |= !values.iter().any(|(other, _)| *other == at)
                        && learn(&mut supplied, at, value);
                }
            }
            if !progress {
                break;
            }
        }
        Ok(supplied)
    }

    /// Adds to `supplied` the generics that an `any`, an input with a known
    /// type, or (when `allow_equality` is set) a positive equality resolves
    /// (GEN-34.5, GEN-3c.1). `values` takes the value that an input gives:
    /// only other requirements need it, as the reading of that input has it
    /// in each trial.
    fn learn_from_inputs(
        &self,
        inputs: &[Option<ReachedInput<'_>>],
        allow_equality: bool,
        supplied: &mut Vec<Supplied>,
        values: &mut Vec<Supplied>,
        may_step: &mut impl FnMut() -> bool,
    ) -> Result<(), ReadingFailure> {
        // One generic that is resolved can leave an alternative only one more.
        loop {
            let mut progress = false;
            for &(key, known, actual) in inputs.iter().flatten() {
                for witness in &self.witnesses {
                    if !witness.rule.applies(key) {
                        continue;
                    }
                    let found: Vec<_> = witness.supplies(known, actual, supplied).collect();
                    for at in found {
                        progress |= learn(supplied, at, None);
                    }
                }
                // An input with its type written or declared leaves an
                // alternative only the receiver's own generics to resolve.
                let mut rules = self
                    .rules(key)
                    .filter(|rule| {
                        if known.is_some() {
                            !rule.waits(true, allow_equality, actual, supplied)
                        } else {
                            allow_equality && rule.equality
                        }
                    })
                    .peekable();
                if rules.peek().is_none() {
                    continue;
                }
                let mut readings = Self::joined_readings(rules, actual, may_step)?;
                if let Some(known) = known {
                    readings.retain(|reading| reading.agrees_with(known));
                }
                let Some(first) = readings.first() else {
                    continue;
                };
                for (at, _) in first.shared_bindings() {
                    let given = |reading: &MemberReading<'_>| {
                        reading.shared_bindings().any(|(other, _)| other == at)
                    };
                    if !readings.iter().all(given) {
                        continue;
                    }
                    progress |= learn(supplied, at, None);
                    let every = readings
                        .iter()
                        .flat_map(|reading| reading.shared_bindings())
                        .filter(|(other, _)| *other == at)
                        .map(|(_, value)| Some(value));
                    if let Some(value) = one_value(every) {
                        progress |= learn(values, at, Some(value));
                    }
                }
            }
            // GEN-3c.3: the order of the conjuncts decides nothing, so each
            // `any` can give the value of a generic that another one, or an
            // input, has resolved without it.
            for witness in &self.witnesses {
                for &at in &witness.named {
                    let unknown = supplied
                        .iter()
                        .any(|(other, value)| *other == at && value.is_none());
                    if unknown
                        && let Some(value) = witness.value(at, inputs, [&supplied[..], &values[..]])
                    {
                        progress |= learn(supplied, at, Some(value));
                    }
                }
            }
            if !progress {
                break;
            }
        }
        Ok(())
    }

    fn rules<'e>(&'e self, key: InputKey<'_>) -> impl Iterator<Item = &'e ArgumentPatterns> {
        self.arguments.iter().filter(move |rule| rule.applies(key))
    }

    /// GEN-34.8: whether an alternative that does not fit `actual` as it is
    /// written may fit a type its generic parameters stand for.
    fn may_fit_later(
        &self,
        key: InputKey<'_>,
        actual: &Type,
        possible: impl Fn(&Type) -> bool,
    ) -> bool {
        self.rules(key).any(|rule| {
            rule.patterns
                .iter()
                .any(|pattern| rule.fit(pattern, actual).is_none() && possible(pattern))
        })
    }
}

/// The parameter of an anonymous function that each argument of its pack
/// reaches, as a call of the function gives it (FN-8). `inputs` are the
/// function's parameters in order, and `names` the arguments' names.
fn anonymous_places<'n>(
    inputs: &[&str],
    excluded: &[&str],
    names: impl IntoIterator<Item = Option<&'n str>>,
) -> Vec<Option<usize>> {
    let mut positional = inputs
        .iter()
        .enumerate()
        .filter(|(_, input)| !excluded.contains(input))
        .map(|(index, _)| index);
    names
        .into_iter()
        .map(|name| match name {
            Some(name) => inputs.iter().position(|input| *input == name),
            None => positional.next(),
        })
        .collect()
}

/// FN-17, GEN-34: whether the anonymous `function` leaves an input beyond
/// the template's `fixed` ones without a type, and an argument of its pack
/// reaches each such input. Nothing else gives one of them a type.
pub(super) fn arguments_reach_unwritten<'n>(
    function: &SourceUse,
    fixed: usize,
    excluded: &[&str],
    names: impl IntoIterator<Item = Option<&'n str>>,
) -> bool {
    let Term::Lambda { params, .. } = function.term() else {
        return false;
    };
    let Some(inputs) = params
        .iter()
        .map(|parameter| parameter.name.as_ref().map(|name| &*name.text))
        .collect::<Option<Vec<_>>>()
    else {
        return false;
    };
    let places = anonymous_places(&inputs, excluded, names);
    let mut unwritten = params
        .iter()
        .enumerate()
        .skip(fixed)
        .filter(|(_, parameter)| parameter.annotation.is_none())
        .peekable();
    unwritten.peek().is_some() && unwritten.all(|(index, _)| places.contains(&Some(index)))
}

struct EnclosingBindings {
    module: usize,
    declaration: usize,
    generics: Vec<GenericParameter>,
    found: Vec<Option<Argument>>,
    equalities: Vec<(Type, Type)>,
    result: Option<Type>,
    defaulted: Vec<usize>,
    laws: bool,
}

/// Result shapes and finite restrictions that hold for a reflected reading.
#[derive(Default)]
pub(super) struct ReflectedResultEvidence {
    /// Known result shapes inferred from the argument bindings in this reading.
    pub(super) shapes: Vec<Type>,
    /// Receiver requirements that can be checked against a candidate result (GEN-3).
    pub(super) requirements: Vec<ResultRequirement>,
}

impl ResultRequirement {
    /// Whether the receiver's requirement holds for this callback trial (GEN-3).
    pub(super) fn admits(
        &self,
        typer: &mut Typer<'_>,
        callback: &Expr,
        supplied: &[(Option<&str>, &Expr)],
        law_inputs: &[CallbackLawInput],
    ) -> Option<bool> {
        let program = typer.env.program;
        let (module, declaration) = self.declaration;
        let unit = &program.modules[module];
        let Detail::Callable(signature) = &unit.details[declaration] else {
            return Some(true);
        };
        let Some(input) = dependent_slot(unit, signature).map(|slot| &signature.parameters[slot])
        else {
            return Some(true);
        };
        let dependent = &unit.dependent_packs[&input.at];
        let Some((callback_slot, template)) =
            signature
                .parameters
                .iter()
                .enumerate()
                .find_map(|(slot, parameter)| {
                    if parameter.at == dependent.function
                        && let Type::Function(template) = &parameter.ty
                    {
                        Some((slot, template))
                    } else {
                        None
                    }
                })
        else {
            return Some(true);
        };
        let Type::Function(actual) = &callback.ty else {
            return Some(true);
        };
        let generics = &signature.generics;
        let mut found = self.known.clone();
        if let (Some(expected), Some(actual)) = (&template.result, &actual.result) {
            infer(expected, actual, generics, &mut found);
        }
        let map: Vec<_> = generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        let mut packs = Vec::new();
        if let Ok(bound) = bind(
            program,
            template,
            callback,
            supplied,
            &pack_exclusions(dependent, &map),
        ) {
            if let Some(index) = type_pack(input, generics) {
                packs.push(TypePackArgument::keyed(index, bound.captured));
            }
            if let Some(pack) = &template.named_pack
                && let Some(index) = generics.iter().position(|generic| generic.at == pack.at)
            {
                packs.push(reflected_argument(
                    index,
                    template,
                    &callback.ty,
                    bound.reflected,
                ));
            }
        }
        let Ok(siblings) = typer.read_law_siblings(
            (self.declaration, signature),
            &mut found,
            &packs,
            law_inputs,
        ) else {
            return Some(false);
        };
        let argument = |typer: &Typer<'_>, slot, law| {
            if slot == callback_slot {
                typer.law_value(law, callback)
            } else if let Some((_, value)) = siblings.iter().find(|(index, _)| *index == slot) {
                typer.law_value(law, value)
            } else {
                law_inputs
                    .iter()
                    .find_map(|known| known.answer(typer, self.declaration, slot, law))
                    .flatten()
            }
        };
        typer.callback_requirement_holds(
            (self.declaration, signature),
            (&mut found, &self.defaulted),
            &packs,
            &argument,
        )
    }
}

impl EnclosingBindings {
    fn add_result_evidence(
        &self,
        program: &Program,
        bindings: &[(Location, &Argument)],
        evidence: &mut ReflectedResultEvidence,
        include_requirements: bool,
    ) -> Result<(), ()> {
        let mut found = self.found.clone();
        let mut learned = false;
        for (generic, slot) in self.generics.iter().zip(&mut found) {
            for (_, value) in bindings.iter().filter(|(at, _)| *at == generic.at) {
                if let Some(before) = slot {
                    if same_argument(before, value) == Some(false) {
                        return Err(());
                    }
                } else {
                    *slot = Some((*value).clone());
                    learned = true;
                }
            }
        }
        let unit = &program.modules[self.module];
        let declaration = &unit.declarations[self.declaration];
        if learned {
            super::quantifiers::bind(program, declaration, &self.generics, &[], &mut found);
        }
        if include_requirements && (self.result.is_some() || self.laws) {
            evidence.requirements.push(ResultRequirement {
                declaration: (self.module, self.declaration),
                known: found.clone(),
                defaulted: self.defaulted.clone(),
            });
        }
        if !learned {
            return Ok(());
        }
        let map: Vec<_> = self
            .generics
            .iter()
            .zip(&found)
            .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
            .collect();
        if self.equalities.iter().any(|(left, right)| {
            let left = substitute_within(left, &map);
            let right = substitute_within(right, &map);
            !names_parameter(&left)
                && !names_parameter(&right)
                && same_type(&left, &right) == Some(false)
        }) {
            return Err(());
        }
        let partial = partial_bindings(&self.generics, &found);
        if let Some(shape) = self
            .result
            .as_ref()
            .map(|ty| substitute_within(ty, &partial))
            .filter(|ty| !open(ty))
        {
            evidence.shapes.push(shape);
        }
        Ok(())
    }
}

#[derive(Clone)]
struct FittedAlternative<'a> {
    pattern: &'a Type,
    rule: &'a ArgumentPatterns,
    inferred: Vec<Option<Argument>>,
}

/// One argument reading supplies a type or leaves the callback's type open.
#[derive(Clone)]
pub(super) struct MemberReading<'a> {
    /// The type from this reading, if it supplies one.
    pub(super) ty: Option<Type>,
    patterns: Vec<FittedAlternative<'a>>,
}

impl MemberReading<'_> {
    /// Keep the ordinary supplied type where no rule describes it.
    pub(super) fn unchanged(actual: &Type) -> Self {
        Self {
            ty: Some(actual.clone()),
            patterns: Vec::new(),
        }
    }

    /// Supply no type or pattern where every rule for this argument waits
    /// (GEN-34.5).
    fn none() -> Self {
        Self {
            ty: None,
            patterns: Vec::new(),
        }
    }

    /// Whether every rule for this argument waited on unresolved generics
    /// (GEN-34.5), leaving no type and no matched pattern.
    pub(super) fn waited(&self) -> bool {
        self.ty.is_none() && self.patterns.is_empty()
    }

    /// Only a matching rule can constrain other choices in the trial.
    pub(super) fn evidence_type(&self) -> Option<&Type> {
        if self.patterns.is_empty() {
            return None;
        }
        self.ty.as_ref()
    }

    /// Whether an input whose type is `known` can have this reading (GEN-34.3).
    fn agrees_with(&self, known: &Type) -> bool {
        self.evidence_type()
            .is_none_or(|ty| same_type(known, ty) != Some(false))
    }

    /// Whether every shared generic this reading binds agrees with `resolved`.
    fn agrees_with_resolved(&self, resolved: &[Supplied]) -> bool {
        self.shared_bindings().all(|(at, value)| {
            !resolved.iter().any(|(other, settled)| {
                at == *other
                    && settled
                        .as_ref()
                        .is_some_and(|one| same_argument(value, one) == Some(false))
            })
        })
    }

    fn same_binding(&self, other: &Self) -> bool {
        let same_input = match (&self.ty, &other.ty) {
            (None, None) => true,
            (Some(one), Some(two)) => same_type(one, two) == Some(true),
            _ => false,
        };
        let supplies = |left: &Self, right: &Self| {
            left.shared_bindings().all(|(at, value)| {
                right
                    .shared_bindings()
                    .any(|(other, bound)| at == other && same_argument(value, bound) == Some(true))
            })
        };
        same_input && supplies(self, other) && supplies(other, self)
    }

    fn shared_bindings(&self) -> impl Iterator<Item = (Location, &Argument)> {
        self.patterns.iter().flat_map(|alternative| {
            alternative
                .rule
                .generics
                .iter()
                .zip(&alternative.inferred)
                // The synthetic last variable belongs to this argument's
                // callback parameter. Only the enclosing generics are shared.
                .take(alternative.rule.target)
                .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
        })
    }

    fn specificity(&self, other: &Self) -> Specific {
        self.patterns
            .iter()
            .zip(&other.patterns)
            .fold(Specific::Same, |order, (one, two)| {
                order.and(alternative_specificity(
                    (one.pattern, &one.rule.generics, &one.inferred),
                    (two.pattern, &two.rule.generics, &two.inferred),
                ))
            })
    }
}

/// GEN-3: e.g. every split argument of one keyed map gives the same K.
fn shared_bindings_agree(readings: &[Option<&MemberReading<'_>>]) -> bool {
    let mut bindings = Vec::new();
    for (at, value) in readings
        .iter()
        .flatten()
        .flat_map(|reading| reading.shared_bindings())
    {
        if bindings
            .iter()
            .any(|&(other, bound)| at == other && same_argument(value, bound) == Some(false))
        {
            return false;
        }
        bindings.push((at, value));
    }
    true
}

/// One step of a search through the readings of a call's arguments.
#[derive(Clone, Copy)]
pub(super) struct SearchStep {
    /// Whether each argument has its reading now.
    pub(super) whole_call: bool,
    /// Whether an earlier branch failed or an earlier trial was complete.
    /// The steps up to there are at most one for each argument. The number
    /// of those after it can double with each argument, so they spend the
    /// construct's allowance (EXPR-5).
    pub(super) again: bool,
}

/// Choose a unique best compatible reading of the complete call (GEN-3).
/// A trial never commits generic bindings to a later trial.
pub(super) fn select_readings<'a>(
    choices: &'a [Vec<MemberReading<'a>>],
    mut compatible: impl FnMut(&[Option<&MemberReading<'a>>], SearchStep) -> bool,
) -> Result<Vec<&'a MemberReading<'a>>, ReadingFailure> {
    let variable: Vec<_> = choices
        .iter()
        .enumerate()
        .filter(|(_, options)| options.len() > 1)
        .map(|(position, options)| (position, options.as_slice()))
        .collect();
    let mut readings: Vec<_> = choices
        .iter()
        .map(|options| match options.as_slice() {
            [only] => Some(only),
            _ => None,
        })
        .collect();
    let first_step = SearchStep {
        whole_call: false,
        again: false,
    };
    if !shared_bindings_agree(&readings) || !compatible(&readings, first_step) {
        return Err(ReadingFailure::NoMatch);
    }
    let mut best: Vec<Vec<usize>> = Vec::new();
    let mut trial = Vec::new();
    if search_readings(
        &variable,
        &mut compatible,
        &mut false,
        &mut readings,
        &mut trial,
        &mut best,
    ) {
        return Err(ReadingFailure::Ambiguous);
    }
    let first = best.first().ok_or(ReadingFailure::NoMatch)?;
    if best
        .iter()
        .skip(1)
        .any(|other| distinct_bindings(&variable, first, other))
    {
        return Err(ReadingFailure::Ambiguous);
    }
    let mut selected = choices
        .iter()
        .map(|options| options.first())
        .collect::<Option<Vec<_>>>()
        .ok_or(ReadingFailure::NoMatch)?;
    for ((position, options), &index) in variable.into_iter().zip(first) {
        selected[position] = &options[index];
    }
    Ok(selected)
}

/// Which readings a trial can still use, by argument and then by reading.
struct PossibleReadings {
    /// False where a conjunct is false with the reading, whatever the others are.
    readings: Vec<Vec<bool>>,
    /// For each conjunct that one argument satisfies, the readings that may.
    witnesses: Vec<Vec<Vec<bool>>>,
}

impl PossibleReadings {
    /// Whether some completion of `trial` may satisfy every conjunct.
    fn allows(
        &self,
        choices: &[Vec<MemberReading<'_>>],
        trial: &[Option<&MemberReading<'_>>],
    ) -> bool {
        let left = |index: usize, option: usize| {
            self.readings[index][option]
                && trial[index].is_none_or(|chosen| std::ptr::eq(chosen, &choices[index][option]))
        };
        let options = |index: usize| (0..choices[index].len()).filter(move |&o| left(index, o));
        (0..choices.len()).all(|index| options(index).next().is_some())
            && self.witnesses.iter().all(|holds| {
                (0..choices.len()).any(|index| options(index).any(|option| holds[index][option]))
            })
    }
}

/// How one conjunct of a `requires` can be tested with a single reading.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PartTest {
    /// It is true where it is true of every argument by itself.
    EachArgument,
    /// It is true where it is true of some argument by itself.
    SomeArgument,
    /// It is read whole, with the types of the other inputs unknown.
    Whole,
}

impl PartTest {
    /// `None` for a conjunct that asks a law or an operator, that nests a view
    /// or a quantifier in another, or that visits the fields of a struct.
    /// `source` is the pack of the arguments and `target` the callback's.
    fn of(
        program: &Program,
        part: &SourceUse,
        (source, target): (Location, Location),
    ) -> Option<Self> {
        let plain = |node: &SourceUse, views: bool| {
            !node.operations().any(|inner| {
                let view = pack_view(inner.clone()).is_some();
                inner.quantifier().is_some() || view && !views || inner.constraint_call() && !view
            })
        };
        let negated = part.predicate() == Some(Predicate::Not);
        let term = if negated {
            part.operand(Operand::Sole)?.condition_term()
        } else {
            part.clone()
        };
        let Some(mode) = term.quantifier() else {
            return plain(part, true).then_some(Self::Whole);
        };
        let (view, pack) = pack_view(term.iteration_domain()?)?;
        let over_arguments = view.bare_name() == Some("arg_keys")
            && matches!(
                program.binding_of(pack.owner, pack.used),
                Some(Binding::Local { at, .. }) if *at == source
            );
        let body = term.iteration_body()?;
        if !plain(&body, false) {
            return None;
        }
        if !over_arguments || expands_a_pack(program, &body, [source, target]) {
            return Some(Self::Whole);
        }
        Some(if (mode == CollectionMode::Any) == negated {
            Self::EachArgument
        } else {
            Self::SomeArgument
        })
    }
}

/// Whether a type in `body` reads the whole of one of `packs`, as
/// `tuple<...Ps>` does (GEN-10), and not only an entry of it.
fn expands_a_pack(program: &Program, body: &SourceUse, packs: [Location; 2]) -> bool {
    body.operations().any(|node| {
        program
            .written_of(node.owner, node.used)
            .is_some_and(|written| {
                packs
                    .iter()
                    .any(|&pack| spreads(&written.ty, pack) || reads_names(&written.ty, pack))
            })
    })
}

/// Why the known types cannot choose a reading (GEN-3).
pub(super) enum ReadingFailure {
    /// No complete reading agreed with the known types.
    NoMatch,
    /// The best compatible readings give different bindings.
    Ambiguous,
    /// The allowance ended the search, so the types can still choose one.
    /// `reading.limit` is the report (EXPR-5).
    Limit,
}

fn distinct_bindings(
    choices: &[(usize, &[MemberReading<'_>])],
    one: &[usize],
    two: &[usize],
) -> bool {
    choices
        .iter()
        .zip(one.iter().zip(two))
        .any(|((_, options), (&one, &two))| !options[one].same_binding(&options[two]))
}

/// Tries each reading of the arguments from `trial` on. `again` becomes true
/// with the first branch that fails and the first complete trial
/// ([`SearchStep::again`]). True where the call is known to be ambiguous.
fn search_readings<'a>(
    choices: &[(usize, &'a [MemberReading<'a>])],
    compatible: &mut impl FnMut(&[Option<&MemberReading<'a>>], SearchStep) -> bool,
    again: &mut bool,
    readings: &mut [Option<&'a MemberReading<'a>>],
    trial: &mut Vec<usize>,
    best: &mut Vec<Vec<usize>>,
) -> bool {
    let compare = |one: &[usize], two: &[usize]| {
        choices.iter().zip(one.iter().zip(two)).fold(
            Specific::Same,
            |order, ((_, options), (&one, &two))| {
                order.and(options[one].specificity(&options[two]))
            },
        )
    };
    if trial.len() == choices.len() {
        let step = SearchStep {
            whole_call: true,
            again: std::mem::replace(again, true),
        };
        if best
            .iter()
            .any(|other| compare(other, trial) == Specific::More)
            || !compatible(readings, step)
        {
            return false;
        }
        best.retain(|other| compare(trial, other) != Specific::More);
        best.push(trial.clone());
        // Two different readings that are already maximal for every
        // argument remain ambiguous however the search finishes.
        let maximal = best.iter().filter(|reading| {
            choices.iter().zip(*reading).all(|((_, options), &chosen)| {
                options
                    .iter()
                    .all(|option| option.specificity(&options[chosen]) != Specific::More)
            })
        });
        let mut maximal = maximal;
        return maximal
            .next()
            .is_some_and(|first| maximal.any(|other| distinct_bindings(choices, first, other)));
    }
    let (position, options) = choices[trial.len()];
    for (index, option) in options.iter().enumerate() {
        trial.push(index);
        let dominated = best.iter().any(|other| {
            compare(other, trial) == Specific::More
                && choices
                    .iter()
                    .zip(other)
                    .skip(trial.len())
                    .all(|((_, options), &chosen)| {
                        options.iter().all(|option| {
                            matches!(
                                options[chosen].specificity(option),
                                Specific::Same | Specific::More
                            )
                        })
                    })
        });
        readings[position] = Some(option);
        let step = SearchStep {
            whole_call: false,
            again: *again,
        };
        let open = !dominated && shared_bindings_agree(readings) && compatible(readings, step);
        *again |= !open;
        if open && search_readings(choices, compatible, again, readings, trial, best) {
            return true;
        }
        trial.pop();
    }
    readings[position] = None;
    false
}

fn selected_type(inferred: &[Option<Argument>], target: usize) -> Option<&Type> {
    match &inferred[target] {
        Some(Argument::Type(ty)) => Some(ty),
        _ => None,
    }
}

struct ArgumentPatterns {
    key: Option<ConstantValue>,
    equality: bool,
    target: usize,
    generics: Vec<GenericParameter>,
    patterns: Vec<Type>,
}

impl ArgumentPatterns {
    fn read(
        relation: &SourceUse,
        bound: Option<Location>,
        source: &GenericParameter,
        target: &ReflectedPack,
        generics: &[GenericParameter],
        type_at: &impl Fn(&SourceUse) -> Option<Type>,
    ) -> Option<Self> {
        let (left, right) = relation.predicate_pair()?;
        let target_index = generics.len().checked_sub(1)?;
        let variable = generics[target_index].at;
        let argument_key = |operand: &SourceUse| {
            let Type::PackMember { pack, key, .. } = type_at(operand)? else {
                return None;
            };
            (pack == source.at
                && bound.is_none_or(
                    |bound| matches!(key.value, ConstantValue::Parameter { at, .. } if at == bound),
                ))
            .then_some(key)
        };
        let equality = relation.predicate() == Some(Predicate::Equal);
        let (key, alternatives) = if equality {
            // A positive equality supplies a single interpretation, in either order.
            if let Some(key) = argument_key(&left) {
                (key, vec![right])
            } else {
                (argument_key(&right)?, vec![left])
            }
        } else if right.constraint_set() && relation.predicate() == Some(Predicate::Membership) {
            (argument_key(&left)?, right.parts().collect())
        } else {
            return None;
        };
        let mut patterns = Vec::new();
        for alternative in alternatives {
            let Some(ty) = type_at(&alternative) else {
                // GEN-3: an alternative that names `strip_null(T)` where
                // T is not resolved supplies no type; the alternatives
                // that remain are the set.
                continue;
            };
            let pattern = substitute_with_members(
                &ty,
                &[],
                &|pack, _, member| {
                    (pack == target.at && member == &key).then(|| Type::Parameter {
                        at: variable,
                        name: target.name.clone(),
                    })
                },
                1,
            );
            if whole(&pattern) {
                patterns.push(pattern);
            }
        }
        patterns
            .iter()
            .any(|pattern| {
                pattern.any_part(
                    &|ty| matches!(ty, Type::Parameter { at, .. } if *at == variable),
                    &|_| false,
                )
            })
            .then(|| Self {
                key: bound.is_none().then(|| key.value.clone()),
                equality,
                target: target_index,
                generics: generics.to_vec(),
                patterns,
            })
    }

    fn applies(&self, key: InputKey<'_>) -> bool {
        match &self.key {
            None => true,
            Some(ConstantValue::Str(name)) => key.name == Some(name),
            Some(ConstantValue::Int(position)) => {
                usize::try_from(*position).is_ok_and(|position| key.position == Some(position))
            }
            Some(_) => false,
        }
    }

    /// The receiver's generics that `pattern` names and nothing has resolved,
    /// without the callback's own member.
    fn open_generics<'p>(
        &'p self,
        pattern: &'p Type,
        supplied: &'p [Supplied],
    ) -> impl Iterator<Item = Location> + 'p {
        self.generics[..self.target]
            .iter()
            .map(|generic| generic.at)
            .filter(move |at| {
                !supplied.iter().any(|(other, _)| other == at) && mentions(pattern, &[*at])
            })
    }

    /// GEN-34.5: whether an alternative that could be `actual` names more
    /// than one type that is not resolved. A size is not counted, nor is the
    /// callback's own member where it is `known`. When `allow_equality` is
    /// set, a positive equality (GEN-3c.1) has no alternatives and does not
    /// wait.
    fn waits(
        &self,
        known: bool,
        allow_equality: bool,
        actual: &Type,
        supplied: &[Supplied],
    ) -> bool {
        if allow_equality && self.equality {
            return false;
        }
        let member = self.generics[self.target].at;
        self.patterns.iter().any(|pattern| {
            let open = self.open_generics(pattern, supplied).filter(|at| {
                !self.generics.iter().any(|generic| {
                    generic.at == *at && matches!(generic.kind, GenericKind::Value(_))
                })
            });
            open.count() + usize::from(!known && mentions(pattern, &[member])) > 1
                && self.fit(pattern, actual).is_some()
        })
    }

    fn fit(&self, pattern: &Type, actual: &Type) -> Option<Vec<Option<Argument>>> {
        let mut found = vec![None; self.generics.len()];
        infer(pattern, actual, &self.generics, &mut found);
        let mut bindings = Vec::new();
        let mut packs = Vec::new();
        for (generic, value) in self.generics.iter().zip(&found) {
            let Some(value) = value else { continue };
            if let GenericKind::Pack { minimum, maximum } = generic.kind {
                let Argument::Type(Type::Tuple(types)) = value else {
                    return None;
                };
                let count = types.len() as u64;
                if count < minimum || maximum.is_some_and(|maximum| count > maximum) {
                    return None;
                }
                packs.push((generic.at, types));
            } else {
                bindings.push((generic.at, value));
            }
        }
        let pack_weight = packs
            .iter()
            .map(|(_, types)| {
                types
                    .iter()
                    .fold(1usize, |sum, ty| sum.saturating_add(weight(ty)))
            })
            .max()
            .unwrap_or(1);
        let sequence = |at| {
            packs
                .iter()
                .find_map(|(declared, types)| (*declared == at).then(|| (*types).clone()))
        };
        // Inference keeps its first binding. Verify the entire pattern so
        // repeated parameters and all fixed parts also agree.
        let fitted =
            substitute_with_packs(pattern, &bindings, &|_, _, _| None, &sequence, pack_weight);
        (same_type(&fitted, actual) == Some(true)).then_some(found)
    }
}

/// The arguments an enclosing call gives a reflected callback pack.
type SuppliedArguments<'a> = &'a [(Option<&'a str>, &'a Expr)];

/// The arguments the enclosing call gives the callback's own parameters.
#[derive(Default)]
pub(super) struct CallbackInputs<'a> {
    /// A dependent pack's entries in written order, including an empty pack.
    pub(super) supplied: Option<&'a [(Option<&'a str>, &'a Expr)]>,
    /// Written lambdas that need the matched callback parameter's type (FN-17e).
    pub(super) anonymous_entries: &'a [&'a SourceUse],
    /// Parameters the enclosing declaration will give the callback (FN-8).
    pub(super) excluded: &'a [&'a str],
    /// Positive memberships or equalities that constrain supplied argument types.
    pub(super) evidence: Option<&'a CallbackEvidence>,
    /// GEN-5m: an enclosing candidate trial keeps the selected input
    /// types before callback selection can widen them.
    pub(super) inferred: Option<&'a std::cell::Cell<Vec<Option<Type>>>>,
    /// Known parts of the callback result required by other static arguments.
    pub(super) result_shapes: &'a [Type],
    /// Other static arguments already known to the receiver (GEN-18).
    pub(super) law_inputs: &'a [CallbackLawInput],
}

impl CallbackInputs<'_> {
    /// The enclosing requirement or candidate fixes a bare callback result.
    fn expected_result(&self, node: &SourceUse, template: &FunctionType) -> Option<&Type> {
        if !node.bare_function() {
            return None;
        }
        self.evidence?.expected_result(template.result.as_ref()?)
    }

    /// An enclosing callback trial can contribute several partial result shapes.
    pub(super) fn known_result_shapes<'s>(
        &'s self,
        template: &'s FunctionType,
        use_enclosing_evidence: bool,
    ) -> impl Iterator<Item = &'s Type> {
        self.result_shapes
            .iter()
            .chain(template.result.iter().filter(|ty| !open(ty) && !whole(ty)))
            .chain(
                self.evidence
                    .map_or(&[][..], CallbackEvidence::result_shapes),
            )
            .filter(move |_| use_enclosing_evidence)
    }

    /// A known result can specialize the callback before its candidates are ranked.
    pub(super) fn requested_result<'s>(
        &'s self,
        node: &SourceUse,
        template: &'s FunctionType,
        shapes: &[&'s Type],
    ) -> Option<&'s Type> {
        let result = template.result.as_ref()?;
        self.expected_result(node, template)
            .or_else(|| {
                shapes
                    .iter()
                    .copied()
                    .find(|ty| !whole(result) && whole(ty))
            })
            .or(Some(result))
    }
}

impl<'a> Typer<'a> {
    /// FN-17, GEN-34: the template an anonymous `function` takes its
    /// parameter types from. A reflected pack writes none. Where the
    /// `requires` relates the pack's arguments to its members, as in
    /// `As[arg] in {Ps[arg], list<Ps[arg], N>}`, the arguments resolve
    /// those members, and they follow the template's own parameters here.
    /// It ends before the first input that stays unresolved, which the
    /// reading of the function then reports. An error where the arguments have
    /// no one best interpretation together (GEN-34.6, GEN-34.7), or where the
    /// allowance ended the search ([`ReadingFailure::Limit`]). The flag is
    /// true where a `requires` is false of every interpretation: the best of
    /// them then only says what the callee rejects.
    pub(super) fn reflected_template<'t>(
        &mut self,
        function: &SourceUse,
        template: &'t FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Result<(Cow<'t, FunctionType>, bool), ReadingFailure> {
        let fixed = template.parameters.len();
        let (Some(evidence), Some(supplied)) = (
            inputs.evidence.filter(|evidence| !evidence.is_empty()),
            inputs.supplied,
        ) else {
            return Ok((Cow::Borrowed(template), false));
        };
        let unwritten = matches!(function.term(), Term::Lambda { params, .. }
            if params.iter().skip(fixed).any(|parameter| parameter.annotation.is_none()));
        if template.named_pack.is_none() || !unwritten {
            return Ok((Cow::Borrowed(template), false));
        }
        // The reading of the function reports what its written types do.
        let mark = self.mark();
        let parameters = self.anonymous_parameters(function);
        let result = match function.term() {
            Term::Lambda {
                result: Some(result),
                ..
            } => self.anonymous_type(function, *result),
            _ => None,
        };
        self.take_back(mark, false);
        let names: Vec<_> = parameters.iter().map(|(name, _)| &*name.text).collect();
        let places = anonymous_places(
            &names,
            inputs.excluded,
            supplied.iter().map(|(name, _)| *name),
        );
        let types: Vec<Option<Type>> = parameters
            .iter()
            .enumerate()
            .map(|(index, (_, written))| {
                written
                    .clone()
                    .or_else(|| Some(template.parameters.get(index)?.ty().clone()))
            })
            .collect();
        let taken: Vec<_> = supplied
            .iter()
            .zip(&places)
            .map(|((_, value), place)| {
                let index = (*place)?;
                Some((
                    InputKey::named(names[index]),
                    types[index].as_ref(),
                    &value.ty,
                ))
            })
            .collect();
        let program = self.env.program;
        let resolved =
            evidence.supplied_generics(program, result.as_ref(), &taken, false, &mut || {
                self.may_reread()
            })?;
        let mut choices = Vec::with_capacity(taken.len());
        for input in &taken {
            let readings = match input {
                Some((key, known, actual)) => {
                    self.anonymous_readings((evidence, &resolved), (*key, *known), actual)?
                }
                None => Vec::new(),
            };
            choices.push(if readings.is_empty() {
                vec![MemberReading::none()]
            } else {
                readings
            });
        }
        let complete = |readings: &[Option<&MemberReading<'_>>]| {
            let mut types = types.clone();
            for (reading, place) in readings.iter().zip(&places) {
                if let (Some(reading), Some(index)) = (reading, *place)
                    && types[index].is_none()
                {
                    types[index] = reading.evidence_type().cloned();
                }
            }
            let mut completed = template.clone();
            completed
                .parameters
                .extend(names.iter().zip(types).skip(fixed).map_while(|(name, ty)| {
                    Some(FunctionParameter::Fixed {
                        name: Some((*name).to_string()),
                        ty: ty?,
                    })
                }));
            completed
        };
        let open: Vec<_> = (names.iter().zip(&types).skip(fixed))
            .map(|(name, ty)| {
                let ty = ty.clone().unwrap_or(Type::Unknown);
                (PackKey::Name((*name).to_string()), ty)
            })
            .collect();
        let (readings, refused) = self.choose_reflected_readings(
            (evidence, &resolved),
            &choices,
            (&taken, &open),
            (function.at(), supplied, inputs.law_inputs),
            &complete,
        )?;
        if let Some(inferred) = inputs.inferred {
            inferred.set(readings.iter().map(|reading| reading.ty.clone()).collect());
        }
        let readings: Vec<_> = readings.into_iter().map(Some).collect();
        Ok((Cow::Owned(complete(&readings)), refused))
    }

    /// GEN-34.3, GEN-34.6, EXPR-5: chooses the single best reading of
    /// `choices` that the receiver's `requires` does not refuse. The flag is
    /// true where every reading is refused and the best of them is returned
    /// only to report it.
    fn choose_reflected_readings<'e>(
        &mut self,
        (evidence, resolved): (&CallbackEvidence, &[Supplied]),
        choices: &'e [Vec<MemberReading<'e>>],
        (taken, open): (&[Option<ReachedInput<'_>>], &[(PackKey, Type)]),
        (at, supplied, law_inputs): (Location, SuppliedArguments<'_>, &[CallbackLawInput]),
        complete: &dyn Fn(&[Option<&MemberReading<'_>>]) -> FunctionType,
    ) -> Result<(Vec<&'e MemberReading<'e>>, bool), ReadingFailure> {
        // GEN-34.3, GEN-34.6: one best interpretation of the whole call. The
        // split arguments of one map share its size or its key type, and a
        // written `key` has that type. So each trial that could be the best
        // is held to the `requires` before it is compared.
        let variable = choices.iter().any(|options| options.len() > 1);
        let mut possible: Option<PossibleReadings> = None;
        let (mut tried, mut stopped) = (false, false);
        let selected = select_readings(choices, |trial, step| {
            // EXPR-5: the way to the first complete trial is part of reading
            // the candidate. Each step after that trial, or after a branch
            // that failed before it, spends the allowance, and the search
            // ends with that.
            stopped = stopped || step.again && !self.may_reread();
            if stopped
                || possible
                    .as_ref()
                    .is_some_and(|possible| !possible.allows(choices, trial))
            {
                return false;
            }
            if !step.whole_call {
                return true;
            }
            tried = true;
            let refused = self.refuses_inputs(
                (evidence, resolved),
                trial,
                (&complete(trial), at),
                (supplied, law_inputs),
            );
            // Most calls take their first trial. Where it is refused, what no
            // trial can satisfy is found once, for all the others.
            if refused && variable && possible.is_none() {
                possible =
                    Some(self.possible_readings((evidence, resolved), choices, (taken, open)));
            }
            !refused
        });
        if stopped {
            return Err(ReadingFailure::Limit);
        }
        match selected {
            Ok(readings) => Ok((readings, false)),
            Err(ReadingFailure::NoMatch) if tried => {
                let best = select_readings(choices, |_, step| {
                    stopped = stopped || step.again && !self.may_reread();
                    !stopped
                });
                if stopped {
                    return Err(ReadingFailure::Limit);
                }
                Ok((best?, true))
            }
            // Only shared bindings refused a reading, as they would again,
            // or the best readings differ.
            Err(failure) => Err(failure),
        }
    }

    /// GEN-3, GEN-34.3: whether a receiver's `requires` is false whatever
    /// its callback gives, where an anonymous function has the inputs of
    /// `completed` by the readings of `trial`. `law_inputs` are the other
    /// functions of the call whose laws it asks (GEN-18). What is not known
    /// yet refuses nothing.
    fn refuses_inputs(
        &mut self,
        (evidence, resolved): (&CallbackEvidence, &[Supplied]),
        trial: &[Option<&MemberReading<'_>>],
        (completed, at): (&FunctionType, Location),
        (supplied, law_inputs): (&[(Option<&str>, &Expr)], &[CallbackLawInput]),
    ) -> bool {
        let function = FunctionType {
            named_pack: None,
            result: None,
            ..completed.clone()
        };
        // FN-8: only a callable binds the packs that the `requires` reads.
        // Its body has no part in them, and it declares no law (GEN-18).
        let callee = Callee::Anonymous(Box::new(hir::AnonymousFunction {
            at,
            template: function.clone(),
            body: hir::Body {
                locals: Vec::new(),
                statements: Vec::new(),
            },
            captures: Vec::new(),
            pack_captures: Vec::new(),
            specialization: hir::AnonymousSpecialization::default(),
            given: false,
        }));
        let callback = Expr {
            kind: ExprKind::StaticCallable(std::sync::Arc::new(callee)),
            ty: Type::Function(Box::new(function)),
            at,
            category: ValueCategory::Value,
            widened: false,
        };
        evidence.receivers.iter().any(|receiver| {
            let requirement = ResultRequirement {
                declaration: receiver.declaration,
                known: receiver.known(resolved, trial.iter().flatten().copied()),
                defaulted: receiver.defaulted.clone(),
            };
            requirement.admits(self, &callback, supplied, law_inputs) == Some(false)
        })
    }

    /// What each reading alone says of the `requires`, for a search whose
    /// first trial was refused (GEN-34.3). `each arg in arg_keys(As) { .. }`
    /// tests one argument at a time, so an argument that fails it fails in
    /// every trial, and an `any` holds only with an argument it holds of.
    /// Another conjunct is read with both packs whole.
    /// `inputs` has the arguments and the callback's own inputs, `Unknown`
    /// where their types are still to be found.
    fn possible_readings(
        &mut self,
        (evidence, resolved): (&CallbackEvidence, &[Supplied]),
        choices: &[Vec<MemberReading<'_>>],
        (arguments, inputs): (&[Option<ReachedInput<'_>>], &[(PackKey, Type)]),
    ) -> PossibleReadings {
        let program = self.env.program;
        let mut possible = PossibleReadings {
            readings: choices
                .iter()
                .map(|options| vec![true; options.len()])
                .collect(),
            witnesses: Vec::new(),
        };
        let Some(arguments) = arguments.iter().copied().collect::<Option<Vec<_>>>() else {
            return possible;
        };
        let Some(all) = arguments
            .iter()
            .map(|(key, _, actual)| Some((key.pack_key()?, (*actual).clone())))
            .collect::<Option<Vec<_>>>()
        else {
            return possible;
        };
        let mark = self.mark();
        for receiver in &evidence.receivers {
            let (module, declaration) = receiver.declaration;
            let declared = &program.modules[module].declarations[declaration];
            let Some(condition) = declared.written_condition(program) else {
                continue;
            };
            let mut parts = Vec::new();
            conjoined_terms(
                &condition,
                &|part| part.predicate() != Some(Predicate::And),
                &mut parts,
            );
            let packs = (
                receiver.generics[receiver.source].at,
                receiver.generics[receiver.target].at,
            );
            for part in parts {
                let Some(test) = PartTest::of(program, &part, packs) else {
                    continue;
                };
                let mut holds = possible.readings.clone();
                for (index, options) in choices.iter().enumerate() {
                    let (_, known, actual) = arguments[index];
                    let name = &all[index].0;
                    for (option, reading) in options.iter().enumerate() {
                        let ty = reading.evidence_type().or(known).unwrap_or(&Type::Unknown);
                        let mut given = inputs.to_vec();
                        if test != PartTest::Whole {
                            given.retain(|(input, _)| input == name);
                        }
                        for (input, slot) in &mut given {
                            if input == name {
                                slot.clone_from(ty);
                            }
                        }
                        let supplied = if test == PartTest::Whole {
                            all.clone()
                        } else {
                            vec![(name.clone(), actual.clone())]
                        };
                        let generics = trial_arguments(
                            &receiver.generics,
                            &receiver.known(resolved, [reading]),
                        );
                        let packs = [
                            TypePackArgument::keyed(receiver.source, supplied),
                            TypePackArgument::keyed(receiver.target, given),
                        ];
                        holds[index][option] = self.condition_part_holds(
                            receiver.declaration,
                            (&generics, &packs),
                            (&[], &[]),
                            &part,
                        ) != Some(false);
                    }
                }
                if test == PartTest::SomeArgument {
                    possible.witnesses.push(holds);
                } else {
                    for (kept, holds) in
                        (possible.readings.iter_mut().flatten()).zip(holds.into_iter().flatten())
                    {
                        *kept &= holds;
                    }
                }
            }
        }
        self.take_back(mark, false);
        possible
    }

    /// The types that the `requires` offers the input `key` of an
    /// anonymous function for its argument of type `actual`, most specific
    /// first. `known` is the type the input has already (GEN-34.3), and
    /// `resolved` what else the call resolves (GEN-34.5).
    fn anonymous_readings<'e>(
        &mut self,
        (evidence, resolved): (&'e CallbackEvidence, &[Supplied]),
        (key, known): (InputKey<'_>, Option<&Type>),
        actual: &Type,
    ) -> Result<Vec<MemberReading<'e>>, ReadingFailure> {
        if !whole(actual) || open(actual) {
            return Ok(Vec::new());
        }
        // GEN-34.8: a `V` of the enclosing declaration may stand for the
        // list that another alternative splits.
        let disjoint = |left: &Type, right: &Type| {
            !types_may_meet(left, right, &|at| self.env.program.is_type_pack(at))
        };
        if known.is_none()
            && names_parameter(actual)
            && evidence.may_fit_later(key, actual, |pattern| {
                !self.holds_as_listed([actual, pattern], disjoint)
            })
        {
            return Ok(Vec::new());
        }
        // GEN-34.5: a membership that waits supplies nothing. Another of the
        // same argument still can.
        let ready = |rule: &&ArgumentPatterns| {
            known.is_some() || !rule.waits(false, false, actual, resolved)
        };
        if evidence.rules(key).next().is_some() && !evidence.rules(key).any(|rule| ready(&rule)) {
            return Ok(Vec::new());
        }
        let mut readings = CallbackEvidence::joined_readings(
            evidence.rules(key).filter(ready),
            actual,
            &mut || self.may_reread(),
        )?;
        readings.retain(|reading| {
            known.is_none_or(|known| reading.agrees_with(known))
                && reading.agrees_with_resolved(resolved)
        });
        Ok(readings)
    }

    /// Read an argument the callee expects to be a function known at compile time.
    pub(super) fn function_argument(&mut self, node: &SourceUse, template: &FunctionType) -> Expr {
        self.function_argument_with_inputs(node, template, &CallbackInputs::default())
    }

    /// FN-17: an operator named at a reflected template selects by the
    /// resolved argument types, including those in the dependent pack.
    pub(super) fn function_argument_with_inputs(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Expr {
        let at = node.at();
        let argument = node.ungrouped();
        let resolved = self.function_target(&argument, template, inputs);
        let (kind, ty) = resolved.map_or((ExprKind::Unread, Type::Unknown), |(callee, actual)| {
            if !self.fits_template(template, &actual) {
                self.template_mismatch(at, template, &actual);
                return (ExprKind::Unread, Type::Unknown);
            }
            (
                ExprKind::StaticCallable(std::sync::Arc::new(callee)),
                Type::Function(Box::new(actual)),
            )
        });
        Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Value,
            widened: false,
        }
    }

    /// FN-17: an operator call must determine its static argument's type.
    pub(super) fn operator_function_argument(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Expr {
        let reported = self.results.diagnostics.len();
        let value = self.function_argument_with_inputs(node, template, inputs);
        if self.results.diagnostics.len() == reported && !whole(&value.ty) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::GENERIC_UNRESOLVED,
                node.at(),
                "the call does not determine every type in this function argument".to_string(),
                "FN-17",
            ));
        }
        value
    }

    /// GEN-5: a candidate's callback `node` read under its `template`
    /// on trial, to rank the candidates. A structural `==` it reaches is
    /// checked part by part when the selected candidate's callback is
    /// read, where it is reported (OPS-2): it does not drop a candidate.
    pub(super) fn ranking_callback(
        &mut self,
        node: &SourceUse,
        template: &FunctionType,
        inputs: &CallbackInputs<'_>,
    ) -> Expr {
        self.with_position(Modes::DEFER_PARTS, true, |typer| {
            typer.operator_function_argument(node, template, inputs)
        })
    }

    /// Fixed sibling callbacks can constrain the shared result while
    /// leaving its element types open (GEN-2, GEN-12, FN-17).
    pub(super) fn sibling_result_shapes<'b>(
        &self,
        signature: &Signature,
        result: Option<&Type>,
        bindings: &[(Location, &Argument)],
        siblings: impl IntoIterator<Item = (&'b Type, &'b SourceUse)>,
    ) -> Vec<Type> {
        let Some(result) = result else {
            return Vec::new();
        };
        let known: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| {
                bindings.iter().find_map(|(at, value)| {
                    if *at != generic.at {
                        return None;
                    }
                    match value {
                        Argument::Type(ty) if !whole(ty) => None,
                        Argument::Constant(value)
                            if matches!(value.value, ConstantValue::Unknown) =>
                        {
                            None
                        }
                        value => Some((*value).clone()),
                    }
                })
            })
            .collect();
        let mut shapes = Vec::new();
        for (expected, node) in siblings {
            let Type::Function(expected) = expected else {
                continue;
            };
            if expected.named_pack.is_some() {
                continue;
            }
            let node = node.ungrouped();
            if !node.bare_function() || self.source_local(&node).is_some() {
                continue;
            }
            let Some((module, declarations)) = self.named_declarations(&node) else {
                continue;
            };
            let unit = &self.env.program.modules[module];
            let preferred = if expected.value {
                Role::Value
            } else {
                Role::Temporal
            };
            let kind = |index: usize| unit.declarations[index].kind;
            let declared = declarations
                .iter()
                .copied()
                .find(|&index| kind(index) == crate::program::DeclarationKind::Operator)
                .or_else(|| {
                    declarations
                        .iter()
                        .copied()
                        .find(|&index| kind(index).role() == Some(preferred))
                })
                .or_else(|| {
                    declarations
                        .iter()
                        .copied()
                        .find(|&index| kind(index).role().is_some())
                });
            let Some(Detail::Callable(actual)) = declared.map(|index| &unit.details[index]) else {
                continue;
            };
            let placeholders: Vec<_> = actual
                .generics
                .iter()
                .map(|generic| (generic.at, unknown_argument(&generic.kind)))
                .collect();
            let packs: Vec<_> = actual
                .generics
                .iter()
                .filter_map(|generic| {
                    matches!(generic.kind, GenericKind::Pack { .. }).then_some(generic.at)
                })
                .collect();
            let inputs = expected
                .ordinary_parameters()
                .zip(
                    actual
                        .parameters
                        .iter()
                        .filter(|input| !input.configuration),
                )
                .map(|(expected, actual)| (expected.ty(), &actual.ty));
            for (expected, actual) in inputs.chain(expected.result.iter().zip(&actual.result)) {
                if mentions(actual, &packs) {
                    continue;
                }
                let mut found = known.clone();
                infer(expected, actual, &signature.generics, &mut found);
                let map: Vec<_> = signature
                    .generics
                    .iter()
                    .zip(&found)
                    .filter_map(|(generic, value)| Some((generic.at, value.as_ref()?)))
                    .collect();
                let shape = substitute_within(&substitute_within(result, &map), &placeholders);
                if !open(&shape) && shape != *result && !shapes.contains(&shape) {
                    shapes.push(shape);
                }
            }
        }
        shapes
    }

    /// An operand whose place is not known, as in a call this pass does
    /// not read or for a parameter whose type was rejected. A function
    /// named there may be what a parameter takes (FN-17), so it is left
    /// unread rather than reported as a value. A function reference is
    /// left so too, and an anonymous function reports only what its body
    /// does.
    pub(super) fn unknown_operand(&mut self, node: &SourceUse) -> Expr {
        if self.deferred_function(node) {
            return Expr {
                kind: ExprKind::Unread,
                ty: Type::Unknown,
                at: node.at(),
                category: ValueCategory::Unsettled,
                widened: false,
            };
        }
        self.with_position(
            Modes::HOLDING_FUNCTION,
            Some(node.ungrouped().at()),
            |typer| typer.read_source(node, Some(&Type::Unknown)),
        )
    }

    /// EXPR-1, FN-8, FN-17: grouping does not change whether an
    /// argument needs a callable slot before it can be read.
    pub(super) fn deferred_function(&self, node: &SourceUse) -> bool {
        let inner = node.ungrouped();
        inner.reference() || self.function_name(&inner).is_some()
    }

    /// The module and first declaration of a name that names only
    /// functions or operators (FN-17), and so is no ordinary value.
    pub(super) fn function_name(&self, node: &SourceUse) -> Option<(usize, usize)> {
        if !node.is_name() || self.source_local(node).is_some() {
            return None;
        }
        let (module, declarations) = self.named_declarations(node)?;
        let first = *declarations.first()?;
        declarations
            .iter()
            .all(|&declaration| {
                matches!(
                    self.env.program.modules[module].declarations[declaration].kind,
                    DeclarationKind::Function(_) | DeclarationKind::Mesh | DeclarationKind::Dispatch
                        | DeclarationKind::NativeFunction(_)
                        | DeclarationKind::Operator
                        // SVC-3a: a service is what a function is.
                        | DeclarationKind::Interface(_)
                )
            })
            .then_some((module, first))
    }
}

impl Typer<'_> {
    /// The parameters of the anonymous function, each with its written
    /// type if it has one (FN-7).
    pub(super) fn anonymous_parameters(
        &mut self,
        function: &SourceUse,
    ) -> Vec<(TokenSite, Option<Type>)> {
        let Term::Lambda { params, .. } = function.term() else {
            return Vec::new();
        };
        params
            .iter()
            .filter_map(|parameter| {
                let name = parameter.name.clone()?;
                let ty = parameter
                    .annotation
                    .and_then(|annotation| self.anonymous_type(function, annotation));
                Some((name, ty))
            })
            .collect()
    }

    /// The type written on an anonymous parameter or result (FN-7).
    pub(super) fn anonymous_type(&mut self, function: &SourceUse, annotation: Use) -> Option<Type> {
        let written = function.to(annotation);
        if !written.source_type() {
            return None;
        }
        let resolved = self.written_type_at(written.owner, written.used);
        let ty = resolved.as_deref().unwrap_or(&Type::Unknown);
        let ty = self.project_pack_pass_type(ty, written.at());
        if self.env.instance().is_empty() {
            return Some(ty);
        }
        // GEN-7: a callback tested in a concrete instance reads its
        // written annotations with the enclosing instance's types.
        let map: Vec<_> = self
            .env
            .instance()
            .iter()
            .map(|(at, argument)| (*at, argument))
            .collect();
        Some(substitute_within(&ty, &map))
    }

    /// GEN-2, GEN-10, FN-17d: `found`, with the width that the function given
    /// writes for each pack of `pattern` nothing has decided, its types
    /// unknown. The fixed types beside such a pack then keep their places, as
    /// the `list<i64>` of `tuple<list<i64>, ...Ps>`, and can give a generic
    /// function its own arguments. A pack whose width it does not write, nor
    /// takes from what is settled, is left as it is.
    pub(super) fn callback_widths(
        &mut self,
        node: &SourceUse,
        pattern: &Type,
        generics: &[GenericParameter],
        found: &[Option<Argument>],
    ) -> Vec<Option<Argument>> {
        let mut known = found.to_vec();
        let Type::Function(template) = pattern else {
            return known;
        };
        let is_pack = |generic: &GenericParameter| matches!(generic.kind, GenericKind::Pack { .. });
        let open: Vec<usize> = (0..generics.len())
            .filter(|&index| {
                is_pack(&generics[index])
                    && found[index].is_none()
                    && mentions(pattern, &[generics[index].at])
            })
            .collect();
        if open.is_empty() {
            return known;
        }
        let node = node.ungrouped();
        let program = self.env.program;
        // The type as it is written, the same with what is known of the
        // function's own generics, and the packs that have no width in it.
        let (declared, written, unsized_packs) = if node.lambda() {
            let written = self.written_callback(&node, template.value);
            let enclosing: Vec<_> = (self.env.signature.generics.iter())
                .filter(|generic| is_pack(generic))
                .map(|generic| generic.at)
                .collect();
            (written.clone(), written, enclosing)
        } else if (node.is_name() || node.reference())
            && self.source_local(&node).is_none()
            && let Some((module, declaration)) = self.named_callback(&node, template.value)
            && let Detail::Callable(signature) = &program.modules[module].details[declaration]
            && let Type::Function(mut place) = self.callback_template(pattern, generics, found)
        {
            // GEN-10: what is settled of the template can decide a pack of
            // the function's own, and so the width of its other types.
            open_callback_places(pattern, generics, found, &mut place);
            // GEN-5d, FN-17d: use the same held inputs and explicit
            // arguments as reference inference. This probe owns no reports.
            let kind = program.modules[module].declarations[declaration].kind;
            let read =
                super::fit::lifted_template(program, &place, kind.role() == Some(Role::Value));
            let mut own = vec![None; signature.generics.len()];
            if node.reference()
                && let Some(name) = node.name()
            {
                let mark = self.mark();
                let bindings = self.reference_bindings(&node, &name, signature);
                self.take_back(mark, false);
                let Some(bindings) = bindings else {
                    return known;
                };
                own = bindings.explicit.fixed;
                if let Some(pack) = bindings.explicit.pack {
                    own[pack.parameter] = Some(Argument::Type(Type::Tuple(pack.types)));
                }
            }
            let equations = reference_equations(signature, &read);
            infer_equations(&equations, &signature.generics, &mut own);
            let undecided: Vec<_> = (signature.generics.iter().zip(&own))
                .filter(|(generic, value)| is_pack(generic) && value.is_none())
                .map(|(generic, _)| generic.at)
                .collect();
            let declared = function_type(signature, template.value);
            let written = Type::Function(Box::new(declared.clone()));
            let Type::Function(written) =
                self.callback_template(&written, &signature.generics, &own)
            else {
                return known;
            };
            (declared, *written, undecided)
        } else {
            return known;
        };
        let inputs = (template.ordinary_parameters())
            .zip(declared.ordinary_parameters())
            .zip(written.ordinary_parameters())
            .map(|((place, declared), written)| ((place.ty(), declared.ty()), written.ty()));
        let results = (template.result.iter())
            .zip(&declared.result)
            .zip(&written.result);
        // Only a type that names a pack with no width says none itself.
        let equations: Vec<_> = inputs
            .chain(results)
            .filter(|((_, declared), _)| !mentions(declared, &unsized_packs))
            .map(|((place, _), written)| (place, written))
            .collect();
        let mut trial = known.clone();
        infer_equations(&equations, generics, &mut trial);
        for index in open {
            if let Some(Argument::Type(Type::Tuple(types))) = &trial[index] {
                let types = vec![Type::Unknown; types.len()];
                known[index] = Some(Argument::Type(Type::Tuple(types)));
            }
        }
        known
    }

    /// FN-7, FN-17: the type of the anonymous function `node` as far as it is
    /// written: its annotations, and the tuples its value is written as.
    fn written_callback(&mut self, node: &SourceUse, value: bool) -> FunctionType {
        let mark = self.mark();
        let parameters = self.anonymous_parameters(node);
        let mut result = None;
        if let Term::Lambda {
            result: annotation,
            body,
            ..
        } = node.term()
        {
            result = annotation
                .and_then(|annotation| self.anonymous_type(node, annotation))
                .or_else(|| Some(written_shape(&node.to(*body))));
        }
        self.take_back(mark, false);
        FunctionType {
            value,
            parameters: parameters
                .into_iter()
                .map(|(_, ty)| FunctionParameter::Fixed {
                    name: None,
                    ty: ty.unwrap_or(Type::Unknown),
                })
                .collect(),
            named_pack: None,
            result,
            result_admits_none: false,
            reference: false,
        }
    }

    /// GEN-2, GEN-10, FN-17: the callback type `pattern` with what earlier
    /// arguments found in place. A pack they settled is its sequence of
    /// types, so the callback can still decide another pack beside it.
    pub(super) fn callback_template(
        &self,
        pattern: &Type,
        generics: &[GenericParameter],
        found: &[Option<Argument>],
    ) -> Type {
        let mut found = found.to_vec();
        // Each settled pack moves to `packs`, and leaves its slot unknown.
        let packs = tuple_pack_bindings(generics, &mut found, &self.env.signature.generics);
        let unknown = Argument::Type(Type::Unknown);
        let map: Vec<_> = generics
            .iter()
            .zip(&found)
            .map(|(generic, value)| (generic.at, value.as_ref().unwrap_or(&unknown)))
            .collect();
        let types = PackTypes::new(generics, &packs);
        types.project_known(pattern, &map, &[]).0
    }
}

/// GEN-10, FN-17c: keep each shared tuple width independently. A name
/// in one arm can have the tuple type the other arm writes explicitly.
fn shared_shape(left: Type, right: Type) -> Type {
    match (left, right) {
        (Type::Tuple(a), Type::Tuple(b)) if a.len() == b.len() => Type::Tuple(
            a.into_iter()
                .zip(b)
                .map(|(x, y)| shared_shape(x, y))
                .collect(),
        ),
        _ => Type::Unknown,
    }
}

/// EXPR-8, CTRL-10: the tuples that `node` is written as, each entry that is
/// no tuple unknown. CTRL-6, CTRL-10: only a shape shared by the arms
/// supplies a width before their values are read.
fn written_shape(node: &SourceUse) -> Type {
    let node = node.ungrouped();
    if let Some(tail) = node.tail() {
        return written_shape(&tail);
    }
    match node.term() {
        Term::Region { steps, .. } => {
            // CTRL-5: a body can end with a return or a returning switch.
            if let Some(last) = steps.last() {
                return written_shape(&node.to(*last));
            }
        }
        Term::Leave {
            value: Some(value), ..
        } => return written_shape(&node.to(*value)),
        Term::Select { arms, .. } => {
            return arms
                .iter()
                .map(|arm| written_shape(&node.to(arm.body)))
                .reduce(shared_shape)
                .unwrap_or(Type::Unknown);
        }
        _ => {}
    }
    if node.view().aggregate() == Some(Aggregate::Product) && node.spreads().next().is_none() {
        let entries = node.view().entries();
        return Type::Tuple(
            entries
                .map(|entry| written_shape(&entry.retain()))
                .collect(),
        );
    }
    Type::Unknown
}
