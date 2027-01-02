//! The results that an operator's `requires` lists by types the call writes,
//! as `O in {T, result<T, error>}` does, and which of them a candidate is
//! asked for (GEN-5c, GEN-1a). Part of [`super`].

use super::*;
use crate::body::terms::Predicate;
use crate::values::quantifiers::admitting_alternatives;
use crate::values::requests::{ordinary_arguments, written_packs};
use crate::values::requirements::{conjoined_terms, trial_arguments};
use crate::values::shared_packs::with_written_packs;
use crate::values::unification::{incomplete, key_mentions};

impl<'a> Typer<'a> {
    /// The requested outputs to try a candidate with, in order. GEN-5c,
    /// condition 5: where the operator's result is a parameter that the call
    /// does not write, those its `requires` lists by types the call writes.
    /// The place is then no more than checked against the result.
    ///
    /// `None` is the output with no listed one, whose place is asked before
    /// the arguments. It is all there is for a callback and a required call,
    /// which ask for a whole signature (FN-17, GEN-16). It is also the last
    /// one where the candidate's result is a type parameter alone, `bare`,
    /// and is tried only where the arguments refuse a listed type: the place
    /// then says what they are taken as, an integer literal as an `f64`
    /// (GEN-2b, condition 2).
    pub(super) fn requested_outputs<'r>(
        &self,
        reading: &AdmissionReading<'r, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        bare: bool,
    ) -> Vec<Option<&'r Type>> {
        let wanted = reading.wanted;
        let signature = tried.signature;
        let own: Vec<_> = signature.generics.iter().map(|one| one.at).collect();
        let asks = !wanted.explicit_result
            && wanted.callback.is_none()
            && !reading.options.requirement_probe
            && (signature.result.as_ref()).is_some_and(|result| mentions(result, &own))
            && self.lists_a_written_type(reading.operator, reading.public, wanted.said);
        let Some(among) = wanted.among.as_deref().filter(|_| asks) else {
            return vec![None];
        };
        if !bare {
            // The first type that the result can be is the one asked for.
            let mut outputs = Vec::new();
            for listed in among {
                let can_be = can_be(signature, listed);
                if can_be != Some(false) {
                    outputs.push(Some(listed));
                }
                if can_be == Some(true) {
                    break;
                }
            }
            return outputs;
        }
        let mut outputs: Vec<_> = among.iter().map(Some).collect();
        if wanted.place.is_some() {
            outputs.push(None);
        }
        outputs
    }

    /// Whether a membership of the operator's result names a type parameter
    /// that the call writes, `said`: the `T` of `O in {T, result<T, error>}`.
    fn lists_a_written_type(
        &self,
        operator: OperatorRef,
        public: &Signature,
        said: Option<&[Option<Argument>]>,
    ) -> bool {
        let written: Vec<Location> = (public.generics.iter())
            .zip(said.unwrap_or_default())
            .filter(|(_, said)| matches!(said, Some(Argument::Type(_))))
            .map(|(generic, _)| generic.at)
            .collect();
        !written.is_empty()
            && (self.result_memberships(operator, public).iter().flatten())
                .flat_map(SourceUse::parts)
                .filter_map(|member| self.env.program.written_of(member.owner, member.used))
                .any(|member| mentions(&member.ty, &written))
    }

    /// Whether the `requires` of the candidate `tried` is known to hold at this
    /// call, whose options it may name (GEN-6), with these generic arguments
    /// and the `signature` they give it. One that states none holds.
    fn requires_known(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        bindings: (&[Argument], &[hir::TypePackArgument]),
        signature: &Signature,
    ) -> bool {
        let Some(condition) = tried.candidate.requirement(self.env.program) else {
            return true;
        };
        let at = (tried.module, tried.declaration);
        let facts = self.guard_facts(
            (tried.candidate, signature, at),
            (reading.operator_declaration, reading.public),
            bindings,
            (&tried.given, &tried.bound),
            &condition,
        );
        let (laws, stated) = (&facts.laws[..], &facts.stated[..]);
        self.requires_told_with_options(at, bindings, (laws, stated), &facts.options, None, None)
            .is_none_or(|(_, held, _)| held == Some(true))
    }

    /// Notes in `answer` what a listed result that did not admit the
    /// candidate leaves to try.
    pub(super) fn settle_output(
        &mut self,
        reading: &AdmissionReading<'_, 'a>,
        tried: &BoundCandidate<'_, 'a>,
        bare: bool,
        answer: &mut Answer,
    ) {
        let made_another = std::mem::take(&mut answer.made_another);
        answer.settled |= made_another;
        answer.ruled_out |= made_another;
        let Some((generics, type_packs, signature)) = answer.asked.take() else {
            return;
        };
        if !bare {
            answer.settled = true;
            return;
        }
        answer.settled |= self.requires_known(reading, tried, (&generics, &type_packs), &signature);
        // The same candidate, asked for no result: do its arguments fit?
        let wanted = Wanted {
            named_spread: reading.wanted.named_spread,
            place: None,
            among: None,
            explicit_result: false,
            lifted: None,
            said: reading.wanted.said,
            callback: None,
        };
        let places = packs::keyed_places(tried.signature, &type_packs, &tried.given, &tried.bound);
        answer.ruled_out |= self.fits_call(
            (tried.module, tried.candidate, tried.signature, &signature),
            (reading.operator, reading.public),
            &type_packs,
            (&tried.given, &places, &wanted),
            (reading.widening, reading.converting(), false),
            reading.options.lacking,
        ) == Ok(false);
    }
}

/// What the listed results tried so far say of those still to try.
pub(super) struct Answer {
    /// The candidate as last taken with the listed type for its result.
    asked: Option<(Vec<Argument>, Vec<hir::TypePackArgument>, Signature)>,
    /// Its arguments made its result another type than the listed one.
    made_another: bool,
    /// No later listed type is asked for.
    settled: bool,
    /// The arguments, and not the place alone, refuse a listed type. Only
    /// then is the place asked what they are taken as (GEN-2b).
    ruled_out: bool,
}

impl Answer {
    /// Before the first of `outputs`. Where none is a listed type, nothing
    /// stands before the reading that asks the place.
    pub(super) fn before(outputs: &[Option<&Type>]) -> Self {
        Answer {
            asked: None,
            made_another: false,
            settled: false,
            ruled_out: matches!(outputs, [None]),
        }
    }

    /// Whether this output is not tried.
    pub(super) fn passes_over(&self, listed: Option<&Type>) -> bool {
        if listed.is_some() {
            self.settled
        } else {
            !self.ruled_out
        }
    }

    /// Notes the result of a candidate as `taken`. False where a result with
    /// a structure of its own is not the listed type, which it cannot be.
    pub(super) fn takes(
        &mut self,
        listed: Option<&Type>,
        bare: bool,
        taken: &TakenCandidate<'_>,
    ) -> bool {
        if listed.is_none() {
            return true;
        }
        if taken.signature.result.as_ref() == listed {
            self.asked = Some((
                taken.generics.clone(),
                taken.type_packs.clone(),
                taken.signature.clone().into_owned(),
            ));
            return true;
        }
        self.made_another |= bare;
        bare
    }
}

/// GEN-5c, condition 5: whether a candidate's result can be `listed`, that
/// type itself. `None` where the type alone does not say one of the
/// parameters the result names, as a pack's types: the arguments tell.
fn can_be(signature: &Signature, listed: &Type) -> Option<bool> {
    let result = signature.result.as_ref()?;
    let generics = &signature.generics;
    let mut found = vec![None; generics.len()];
    infer(result, listed, generics, &mut found);
    let mut map = Vec::new();
    for (generic, found) in generics.iter().zip(&found) {
        if mentions(result, &[generic.at]) {
            if matches!(generic.kind, GenericKind::Pack { .. }) {
                return None;
            }
            map.push((generic.at, found.as_ref()?));
        }
    }
    let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
    Some(placed(substitute_within(result, &map), &own) == *listed)
}

/// The one destination that core's two permitted enum results share.
fn enum_conversion_destination<'a>(one: &'a Type, two: &'a Type) -> Option<&'a Type> {
    match (one, two) {
        (destination, Type::Result { value, error })
        | (Type::Result { value, error }, destination)
            if **error == Type::Error
                && destination == value.as_ref()
                && matches!(
                    destination,
                    Type::Named {
                        kind: NamedKind::Enum,
                        ..
                    } | Type::Parameter { .. }
                        | Type::PackMember { .. }
                ) =>
        {
            Some(destination)
        }
        _ => None,
    }
}

/// OPS-4, OPS-7: `convert<E>` states the enum even when the result has no
/// place that says it. The policy still selects `E` or `result<E, error>`.
pub(super) fn bind_enum_destination(
    signature: &Signature,
    wanted: &Wanted,
    found: &mut [Option<Argument>],
) {
    if let Some(result) = signature.result.as_ref()
        && let Some([one, two]) = wanted.among.as_deref()
        && let Some(destination) = enum_conversion_destination(one, two)
    {
        let success = match result {
            Type::Result { value, error } if **error == Type::Error => value.as_ref(),
            other => other,
        };
        if bare_parameter(success, &signature.generics).is_some() {
            infer(success, destination, &signature.generics, found);
        }
    }
}

/// The position of the type parameter that a candidate's result is, where
/// it is one and nothing more.
pub(super) fn bare_result(signature: &Signature) -> Option<usize> {
    bare_parameter(signature.result.as_ref()?, &signature.generics)
}

/// GEN-5c, condition 5: a listed result is that type itself, and binds a
/// result with a structure of its own before the place does. A parameter
/// alone takes it last, where nothing else says what it is: that one is
/// given back, by its position, with the type.
pub(super) fn bind_listed<'t>(
    listed: Option<&'t Type>,
    signature: &Signature,
    found: &mut [Option<Argument>],
) -> Option<(usize, &'t Type)> {
    let (listed, result) = listed.zip(signature.result.as_ref())?;
    let open = bare_result(signature);
    if open.is_none() {
        infer(result, listed, &signature.generics, found);
    }
    Some((open?, listed))
}

/// GEN-2b.1, GEN-8: what the generic arguments that the call writes make of a
/// candidate's own, told by the types that the operator and the candidate
/// give one place. Each is read as a key, so that it keeps the parts written.
pub(in crate::values) fn written_bindings(
    program: &Program,
    signature: &Signature,
    declaration: &Declaration,
    said: &[Option<Argument>],
) -> Vec<Option<Argument>> {
    let mut found = vec![None; signature.generics.len()];
    let public = declaration
        .kind
        .candidate()
        .and_then(|(_, operator)| operator)
        .and_then(|of| program.modules[of.module].details.get(of.declaration));
    let Some(Detail::Callable(public)) = public else {
        return found;
    };
    let arguments = trial_arguments(&public.generics, said);
    let map = ordinary_arguments(&public.generics, &arguments);
    let packs = written_packs(&public.generics, said);
    let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
    let mut learn = |pattern: &Type, written: &Type| {
        let key = |ty: &Type| Type::Set(Box::new(ty.clone()));
        let written = placed(with_written_packs(&key(written), &map, &packs), &own);
        infer(&key(pattern), &written, &signature.generics, &mut found);
    };
    if let (Some(pattern), Some(written)) = (&signature.result, &public.result) {
        learn(pattern, written);
    }
    for (written, slot) in (public.parameters.iter()).zip(public.candidate_parameters(signature)) {
        if let Some(slot) = slot {
            learn(&signature.parameters[slot].ty, &written.ty);
        }
    }
    found
}

/// Whether a parameter, the result or the type of a value parameter of
/// `signature` names its generic parameter `generic`.
fn stands_in_signature(signature: &Signature, generic: &GenericParameter) -> bool {
    let values = signature.generics.iter().filter_map(|one| match &one.kind {
        GenericKind::Value(ty) => Some(ty),
        _ => None,
    });
    (signature.parameters.iter().map(|one| &one.ty))
        .chain(&signature.result)
        .chain(values)
        .any(|ty| mentions(ty, &[generic.at]))
}

/// Whether `generic` may be a type that no parameter, result or value
/// parameter of `signature` names, so that only a call that writes it, or a
/// `requires`, says what it is.
pub(in crate::values) fn named_alone(signature: &Signature, generic: &GenericParameter) -> bool {
    matches!(generic.kind, GenericKind::Type | GenericKind::Plain)
        && !stands_in_signature(signature, generic)
}

/// GEN-6, GEN-8d (hgl_spec#754): the type parameters of the operator
/// `declared` that a candidate takes by their name, each with its position:
/// those that are [`named_alone`]. The match with a candidate says nothing of
/// them, so only the name does.
///
/// One that the operator's `requires` ties to a parameter or to the result is
/// none of them: `O in {T, result<T, error>}` holds the written `T` to what
/// the candidate gives (GEN-5c), as core's `convert<T, V, O>` does, whose
/// candidates declare no `T`. At a call the alternative that admits the type
/// can tie fewer: see [`taken_by_name_with`].
pub(in crate::values) fn taken_by_name<'s>(
    program: &Program,
    declared: &Declaration,
    public: &'s Signature,
) -> Vec<(usize, &'s GenericParameter)> {
    untied(program, declared, public, None)
}

/// GEN-8d: [`taken_by_name`] at a call that gives the operator the arguments
/// in `found`. A membership then ties only what the alternative that admits
/// the type names: with `T in {i64, list<U>}`, a `T` that is `i64` says nothing
/// of `U`, and a `list<bool>` says that `U` is `bool`. While more than one
/// alternative may admit it, only a name that each of them has is tied.
pub(in crate::values) fn taken_by_name_with<'s>(
    program: &Program,
    declared: &Declaration,
    public: &'s Signature,
    found: &[Option<Argument>],
) -> Vec<(usize, &'s GenericParameter)> {
    untied(program, declared, public, Some(found))
}

/// The type parameters of [`taken_by_name`], or of [`taken_by_name_with`]
/// where the arguments in `found` are known.
fn untied<'s>(
    program: &Program,
    declared: &Declaration,
    public: &'s Signature,
    found: Option<&[Option<Argument>]>,
) -> Vec<(usize, &'s GenericParameter)> {
    let mut alone: Vec<_> = (public.generics.iter().enumerate())
        .filter(|(_, generic)| named_alone(public, generic))
        .collect();
    let condition = if alone.is_empty() {
        None
    } else {
        declared.written_condition(program)
    };
    let Some(condition) = condition else {
        return alone;
    };
    let mut terms = Vec::new();
    let ties = |term: &SourceUse| {
        matches!(
            term.predicate(),
            Some(Predicate::Equal | Predicate::Membership)
        )
    };
    conjoined_terms(&condition, &ties, &mut terms);
    // What each term reads, once for each alternative that can admit its
    // subject. A term with no such choice has all of its names in one list.
    let reads: Vec<Vec<Vec<Location>>> = (terms.iter())
        .map(|term| {
            let admitting = found
                .and_then(|found| admitting_alternatives(program, term, &public.generics, found))
                .filter(|admitting| !admitting.is_empty());
            let Some((admitting, (subject, _))) = admitting.zip(term.predicate_pair()) else {
                return vec![term.generic_reads(program).collect()];
            };
            (admitting.iter())
                .map(|part| {
                    (subject.generic_reads(program))
                        .chain(part.generic_reads(program))
                        .collect()
                })
                .collect()
        })
        .collect();
    let mut matched: Vec<_> = (public.generics.iter())
        .filter(|generic| stands_in_signature(public, generic))
        .map(|generic| generic.at)
        .collect();
    // A term can tie one parameter to another that a later round ties.
    loop {
        let before = matched.len();
        for choices in &reads {
            let reached = (choices.iter()).all(|read| read.iter().any(|at| matched.contains(at)));
            if reached && let Some((first, others)) = choices.split_first() {
                let tied: Vec<_> = (first.iter().copied())
                    .filter(|at| !matched.contains(at))
                    .filter(|at| others.iter().all(|read| read.contains(at)))
                    .collect();
                matched.extend(tied);
            }
        }
        if matched.len() == before {
            break;
        }
    }
    alone.retain(|(_, generic)| !matched.contains(&generic.at));
    alone
}

/// The position of the type parameter of `signature` with the `name`.
pub(super) fn type_parameter(signature: &Signature, name: &str) -> Option<usize> {
    signature.generics.iter().position(|own| {
        own.name == name && matches!(own.kind, GenericKind::Type | GenericKind::Plain)
    })
}

/// GEN-6 (hgl_spec#754): the first type parameter of the operator `declared`
/// that a candidate takes by its name and that `signature` does not declare.
///
/// GEN-13a: where the operator does not settle the kind of its plain `N`, a
/// call can give a value, and a candidate that uses `N` as one, as in
/// `type(N) in {i64}`, has it. An operator's `U in enum` is a type, and a
/// value of that name does not take it.
pub(in crate::values) fn missing_type_parameter<'s>(
    program: &Program,
    declared: &Declaration,
    public: &'s Signature,
    signature: &Signature,
) -> Option<&'s GenericParameter> {
    (taken_by_name(program, declared, public).into_iter())
        .map(|(_, generic)| generic)
        .find(|generic| {
            let plain_value = |own: &GenericParameter| {
                generic.kind == GenericKind::Plain
                    && own.name == generic.name
                    && own.kind == GenericKind::Value(Type::Unknown)
            };
            type_parameter(signature, &generic.name).is_none()
                && !signature.generics.iter().any(plain_value)
        })
}

/// GEN-8d: whether a call can hand the candidate `signature` a type by name
/// that the declaration of the operator alone does not: see [`handed_by_name`].
/// `always` has those of [`taken_by_name`].
pub(super) fn may_be_untied(
    always: &[(usize, &GenericParameter)],
    public: &Signature,
    signature: &Signature,
) -> bool {
    (public.generics.iter().enumerate()).any(|(index, generic)| {
        named_alone(public, generic)
            && !always.iter().any(|(taken, _)| *taken == index)
            && type_parameter(signature, &generic.name)
                .is_some_and(|own| named_alone(signature, &signature.generics[own]))
    })
}

/// GEN-8d: the type parameters of the operator `declared` that the candidate
/// `signature` takes by name at a call with the arguments in `found`, each as
/// its position in the operator's list and in the candidate's.
///
/// One that only this call leaves untied goes to a parameter that is
/// [`named_alone`] in the candidate too. The candidate's own signature binds
/// any other, whose name is free.
pub(super) fn handed_by_name(
    program: &Program,
    (declared, public): (&Declaration, &Signature),
    signature: &Signature,
    found: &[Option<Argument>],
) -> Vec<(usize, usize)> {
    let always = taken_by_name(program, declared, public);
    let at_call = if may_be_untied(&always, public, signature) {
        taken_by_name_with(program, declared, public, found)
    } else {
        always.clone()
    };
    (at_call.into_iter())
        .filter_map(|(index, generic)| {
            let own = type_parameter(signature, &generic.name)?;
            let by_declaration = always.iter().any(|(taken, _)| *taken == index);
            (by_declaration || named_alone(signature, &signature.generics[own]))
                .then_some((index, own))
        })
        .collect()
}

/// GEN-8.1, GEN-8d (hgl_spec#754): a type that a call writes for a parameter
/// of the operator `declared` that is [`handed_by_name`] is that of the
/// candidate's type parameter of the same name. What the call writes stands
/// before what the candidate's own signature and `requires` bind (GEN-3c),
/// which the type then has to meet.
pub(in crate::values) fn bind_written_types(
    program: &Program,
    signature: &Signature,
    (declared, public): (&Declaration, &Signature),
    said: &[Option<Argument>],
    found: &mut [Option<Argument>],
) {
    for (index, own) in handed_by_name(program, (declared, public), signature, said) {
        if let Some(Some(Argument::Type(ty))) = said.get(index)
            && !incomplete(ty)
        {
            found[own] = Some(Argument::Type(ty.clone()));
        }
    }
}

/// GEN-2b.8: the parameters whose key takes no parts from an argument, before
/// one is read: those that the call writes, and those in `found` that the
/// result has in a key. A type written with parts keeps them in `found`,
/// where the requested result has none (TYPE-25.8).
pub(super) fn fix_key_parts(
    program: &Program,
    (signature, declaration): (&Signature, &Declaration),
    said: Option<&[Option<Argument>]>,
    found: &mut [Option<Argument>],
) -> Vec<Location> {
    let writes_type = |said: &&[Option<Argument>]| {
        (said.iter().flatten()).any(|said| matches!(said, Argument::Type(_)))
    };
    let written = said.filter(writes_type).map_or_else(
        || vec![None; signature.generics.len()],
        |said| written_bindings(program, signature, declaration, said),
    );
    let mut fixed = Vec::new();
    for ((generic, known), written) in signature.generics.iter().zip(found).zip(written) {
        let in_result = |result: &Type| key_mentions(program, result, generic.at);
        if written.is_some() || known.is_some() && signature.result.as_ref().is_some_and(in_result)
        {
            fixed.push(generic.at);
        }
        if let Some(Argument::Type(written)) = written {
            let plain = written.without_key_parts();
            let leaves_open = match &*known {
                None => true,
                Some(Argument::Type(known)) => *known == plain,
                Some(_) => false,
            };
            if written != plain && leaves_open {
                *known = Some(Argument::Type(written));
            }
        }
    }
    fixed
}
