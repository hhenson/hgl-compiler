//! The results that an operator's `requires` lists by types the call writes,
//! as `O in {T, result<T, error>}` does, and which of them a candidate is
//! asked for (GEN-5c, GEN-1a). Part of [`super`].

use super::*;
use crate::body::terms::Predicate;
use crate::declared::{atomic_may_unwrap, delta_may_normalize_with, same_type};
use crate::types::FunctionParameter;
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
/// One that the operator's `requires` settles is none of them ([`settled`]):
/// `O in {T, result<T, error>}` holds the written `T` to what the candidate
/// gives (GEN-5c), as core's `convert<T, V, O>` does, whose candidates declare
/// no `T`. At a call the alternative that admits the type can settle fewer:
/// see [`taken_by_name_with`].
fn taken_by_name<'s>(
    program: &Program,
    declared: &Declaration,
    public: &'s Signature,
) -> Vec<(usize, &'s GenericParameter)> {
    untied(program, declared, public, None)
}

/// GEN-8d: [`taken_by_name`] at a call that gives the operator the arguments
/// in `found`. A membership then settles only what every alternative that
/// admits the type uniquely recovers: with `T in {i64, list<U>}`, a `T` that
/// is `i64` says nothing of `U`, and a `list<bool>` says that `U` is `bool`.
/// While more than one alternative may admit it, only a parameter uniquely
/// recovered by each of them with disjoint alternatives or agreeing recovered
/// types is settled.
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
    if !alone.is_empty() {
        let settled = settled(program, declared, public, found);
        alone.retain(|(_, generic)| !settled.contains(&generic.at));
    }
    alone
}

/// One side of an equality, or one type of a membership, in a `requires`.
#[derive(Clone)]
struct Side {
    /// The generic parameters it reads.
    reads: Vec<Location>,
    /// The type it writes, where it writes one.
    ty: Option<Type>,
}

impl Side {
    fn of(program: &Program, node: &SourceUse) -> Self {
        let node = node.ungrouped();
        Self {
            reads: node.generic_reads(program).collect(),
            ty: (program.written_of(node.owner, node.used)).map(|written| written.ty.clone()),
        }
    }

    /// Whether the normalized form of its type uniquely recovers the type
    /// parameter declared at `at`.
    fn recovers(&self, at: Location, is_pack: &dyn Fn(Location) -> bool) -> bool {
        self.ty.as_ref().is_some_and(|ty| recovers(ty, at, is_pack))
    }

    /// Whether it reads some generic parameters, and all are among `known`.
    fn told(&self, known: &[Location]) -> bool {
        !self.reads.is_empty() && self.reads.iter().all(|at| known.contains(at))
    }
}

/// Whether an instantiation of `ty` can normalize to a nullable type (TYPE-14).
fn may_be_nullable(ty: &Type, is_pack: &dyn Fn(Location) -> bool) -> bool {
    match ty {
        Type::Nullable(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Unknown
        | Type::Hole => true,
        Type::Atomic(inner) | Type::Keyed(inner, _) => may_be_nullable(inner, is_pack),
        Type::Delta(inner) => {
            may_be_nullable(inner, is_pack) || delta_may_normalize_with(inner, is_pack)
        }
        _ => false,
    }
}

/// True where `ty` is a pack parameter or a pack expansion.
fn is_pack_type(ty: &Type, is_pack: &dyn Fn(Location) -> bool) -> bool {
    match ty {
        Type::Parameter { at, .. } => is_pack(*at),
        Type::Expansion { .. } => true,
        _ => false,
    }
}

/// True where an item strictly before the first pack or strictly after the
/// last pack satisfies `check`: those positions do not move with a pack split.
fn in_fixed_ends<T>(items: &[T], is_pack: impl Fn(&T) -> bool, check: impl Fn(&T) -> bool) -> bool {
    let Some(first_pack) = items.iter().position(&is_pack) else {
        return items.iter().any(&check);
    };
    items[..first_pack].iter().any(&check)
        || items[first_pack + 1..]
            .iter()
            .rev()
            .take_while(|item| !is_pack(item))
            .any(&check)
}

/// Whether the normalized form of `ty` uniquely determines the type parameter
/// declared at `at`: two distinct types for `at` cannot normalize `ty` to the
/// same type (TYPE-9, TYPE-14, TYPE-16, GEN-3d).
fn recovers(ty: &Type, at: Location, is_pack: &dyn Fn(Location) -> bool) -> bool {
    match ty {
        Type::Parameter { at: own, .. } => *own == at && !is_pack(*own),
        Type::List { element, .. }
        | Type::Set(element)
        | Type::Endpoint(element)
        | Type::RollingWindow { value: element, .. }
        | Type::Keyed(element, _) => recovers(element, at, is_pack),
        Type::Dict { key, value } => recovers(key, at, is_pack) || recovers(value, at, is_pack),
        Type::Result { value, error } => {
            recovers(value, at, is_pack) || recovers(error, at, is_pack)
        }
        Type::Tuple(items) => in_fixed_ends(
            items,
            |item| is_pack_type(item, is_pack),
            |item| recovers(item, at, is_pack),
        ),
        Type::Named { arguments, .. } => in_fixed_ends(
            arguments,
            |arg| matches!(arg, Argument::Type(ty) if is_pack_type(ty, is_pack)),
            |arg| matches!(arg, Argument::Type(ty) if recovers(ty, at, is_pack)),
        ),
        Type::Function(function) => {
            if function
                .result
                .as_ref()
                .is_some_and(|result| recovers(result, at, is_pack))
            {
                return true;
            }
            let params: Vec<_> = function.ordinary_parameters().collect();
            let is_pack_param = |parameter: &&FunctionParameter| {
                parameter
                    .declared()
                    .is_some_and(|declared| declared.pack.is_some())
                    || is_pack_type(parameter.ty(), is_pack)
            };
            let recovers_param =
                |parameter: &&FunctionParameter| recovers(parameter.ty(), at, is_pack);
            if function.named_pack.is_some() {
                params
                    .iter()
                    .take_while(|parameter| !is_pack_param(parameter))
                    .any(recovers_param)
            } else {
                in_fixed_ends(&params, is_pack_param, recovers_param)
            }
        }
        // TYPE-14, GEN-3d: `T?` and `strip_null(T)` collapse `i64` and `i64?`
        // unless `inner` can never be nullable (such as `list<T>?`).
        Type::Nullable(inner) | Type::StripNull(inner) => {
            !may_be_nullable(inner, is_pack) && recovers(inner, at, is_pack)
        }
        // TYPE-9: `atomic<T>` collapses `T` and `atomic<T>` when `inner` may be
        // its own atomic.
        Type::Atomic(inner) => !atomic_may_unwrap(inner) && recovers(inner, at, is_pack),
        // TYPE-16: `delta<T>` collapses `T` and `delta<T>` when `inner` may
        // normalize under `delta`.
        Type::Delta(inner) => {
            !delta_may_normalize_with(inner, is_pack) && recovers(inner, at, is_pack)
        }
        _ => false,
    }
}

/// Whether every admitting alternative in `active` recovers the same concrete
/// type for the generic parameter at `at` from `element` under `known_only`.
fn recovered_agree(
    element: &Side,
    active: &[Side],
    at: Location,
    generics: &[GenericParameter],
    known_only: &[Option<Argument>],
) -> bool {
    let Some(slot) = generics.iter().position(|generic| generic.at == at) else {
        return false;
    };
    let Some(element_ty) = &element.ty else {
        return false;
    };
    let own: Vec<_> = generics.iter().map(|generic| generic.at).collect();
    let map: Vec<_> = generics
        .iter()
        .zip(known_only)
        .filter_map(|(generic, argument)| Some((generic.at, argument.as_ref()?)))
        .collect();
    let subject = substitute_within(element_ty, &map);
    if incomplete(&subject) || mentions(&subject, &own) {
        return false;
    }
    let mut agreed: Option<Type> = None;
    for side in active {
        let Some(pattern) = &side.ty else {
            return false;
        };
        let pattern = substitute_within(pattern, &map);
        let mut inferred = known_only.to_vec();
        infer(&pattern, &subject, generics, &mut inferred);
        let Some(Argument::Type(recovered)) = &inferred[slot] else {
            return false;
        };
        if incomplete(recovered) || mentions(recovered, &own) {
            return false;
        }
        if let Some(first) = &agreed {
            if same_type(first, recovered) != Some(true) {
                return false;
            }
        } else {
            agreed = Some(recovered.clone());
        }
    }
    agreed.is_some()
}

/// Where each generic parameter of the operator `declared` is declared that a
/// match with a candidate settles: one that stands in the signature, and one
/// that the `requires` ties to it so that a type can be uniquely recovered.
///
/// - `L == list<T>` and `L in {list<T>, set<T>}` give `T` where `L` is known,
///   and `U == list<T>` gives `U` where `T` is. `U in {T, list<T>}` leaves `U`
///   a choice, and collapsing forms such as `L == T?` or `T? == L` leave `T`
///   open between `i64` and `i64?`.
/// - `O in {T, result<T, error>}`, with `O` in the result, holds the written
///   `T` to what the candidate gives (GEN-5c), as core's `convert<T, V, O>`
///   does, because every alternative uniquely recovers `T`.
/// - With `found` (`taken_by_name_with`), a membership keeps only the
///   alternatives that admit the call's known arguments, and settles a
///   parameter only when every admitting alternative uniquely recovers it and
///   either the admitting alternatives are pairwise disjoint or they recover
///   the same concrete type for it.
///   Without `found` (`taken_by_name`), a membership whose subject is known
///   settles a parameter if some alternative uniquely recovers it, so
///   candidates for that alternative (`x: list<K>` under `T in {i64, list<U>}`)
///   keep their own parameter names (#5940).
fn settled(
    program: &Program,
    declared: &Declaration,
    public: &Signature,
    found: Option<&[Option<Argument>]>,
) -> Vec<Location> {
    let all = || public.generics.iter().map(|generic| generic.at);
    let is_pack = |at: Location| program.is_type_pack(at);
    let mut known: Vec<_> = (public.generics.iter())
        .filter(|generic| stands_in_signature(public, generic))
        .map(|generic| generic.at)
        .collect();
    let Some(condition) = declared.written_condition(program) else {
        return known;
    };
    let mut terms = Vec::new();
    let ties = |term: &SourceUse| {
        matches!(
            term.predicate(),
            Some(Predicate::Equal | Predicate::Membership)
        )
    };
    conjoined_terms(&condition, &ties, &mut terms);
    let relations: Vec<(SourceUse, Side, Vec<Side>, bool)> = (terms.iter())
        .filter_map(|term| {
            let (left, right) = term.predicate_pair()?;
            let (listed, is_equality) = match term.predicate()? {
                Predicate::Equal => (vec![Side::of(program, &right)], true),
                _ if right.constraint_set() => (
                    (right.parts().map(|part| Side::of(program, &part))).collect(),
                    false,
                ),
                _ => return None,
            };
            Some((term.clone(), Side::of(program, &left), listed, is_equality))
        })
        .collect();
    // Where no two of the types can be one, a known type is of one alone.
    let apart = |listed: &[Side]| {
        listed.iter().enumerate().all(|(index, one)| {
            listed[index + 1..].iter().all(|two| {
                one.ty
                    .as_ref()
                    .zip(two.ty.as_ref())
                    .is_some_and(|(a, b)| !crate::values::types_may_meet(a, b, &is_pack))
            })
        })
    };
    // A term can settle a parameter that another term then reads.
    loop {
        let before = known.len();
        for (term, element, listed, is_equality) in &relations {
            let mut told: Vec<Location> = Vec::new();
            if element.told(&known) {
                let known_only: Option<Vec<Option<Argument>>> = found.map(|found| {
                    // Mask still-open parameters so a written argument does
                    // not hide an ambiguity such as `T in {i64, U}` at `i64`.
                    (public.generics.iter().zip(found))
                        .map(|(generic, argument)| {
                            if known.contains(&generic.at) {
                                argument.clone()
                            } else {
                                None
                            }
                        })
                        .collect()
                });
                let active: Vec<Side> = match known_only.as_deref().filter(|_| !*is_equality) {
                    Some(known_only) => {
                        match admitting_alternatives(program, term, &public.generics, known_only) {
                            Some(admitting) => {
                                (admitting.iter().map(|part| Side::of(program, part))).collect()
                            }
                            None => listed.clone(),
                        }
                    }
                    None => listed.clone(),
                };
                if !active.is_empty() {
                    if found.is_none() && !*is_equality {
                        told.extend(
                            all().filter(|at| {
                                active.iter().any(|side| side.recovers(*at, &is_pack))
                            }),
                        );
                    } else {
                        let disjoint = apart(&active);
                        told.extend(all().filter(|at| {
                            active.iter().all(|side| side.recovers(*at, &is_pack))
                                && (disjoint
                                    || known_only.as_deref().is_some_and(|known_only| {
                                        recovered_agree(
                                            element,
                                            &active,
                                            *at,
                                            &public.generics,
                                            known_only,
                                        )
                                    }))
                        }));
                    }
                }
            }
            if let [one] = listed.as_slice()
                && one.told(&known)
            {
                told.extend(all().filter(|at| element.recovers(*at, &is_pack)));
            }
            for at in told {
                if !known.contains(&at) {
                    known.push(at);
                }
            }
        }
        if known.len() == before {
            return known;
        }
    }
}

/// GEN-6, GEN-8d (hgl_spec#754): the type parameters that the candidate
/// `signature` takes by their name from the operator `declared`, each by its
/// position in the operator's list and in the candidate's own.
///
/// They are those of [`taken_by_name`], and those that the operator's
/// `requires` settles (or settles in some alternative) but that are
/// [`named_alone`] in the candidate too: its match says nothing of these, so
/// its own `requires` would bind one to another type than the operator's
/// (GEN-3c).
pub(super) fn slots_by_name(
    program: &Program,
    (declared, public): (&Declaration, &Signature),
    signature: &Signature,
) -> Vec<(usize, usize)> {
    let settled = settled(program, declared, public, None);
    (public.generics.iter().enumerate())
        .filter(|(_, generic)| named_alone(public, generic))
        .filter_map(|(index, generic)| {
            let slot = type_parameter(signature, &generic.name)?;
            let takes =
                named_alone(signature, &signature.generics[slot]) || !settled.contains(&generic.at);
            takes.then_some((index, slot))
        })
        .collect()
}

/// The position of the type parameter of `signature` with the `name`.
fn type_parameter(signature: &Signature, name: &str) -> Option<usize> {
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

/// GEN-8.1, GEN-8d (hgl_spec#754): a type that a call writes for a parameter
/// of the operator `declared` that the candidate takes by its name
/// ([`slots_by_name`]) is that of the candidate's own. What the call writes
/// stands before what the candidate's own signature and `requires` bind
/// (GEN-3c), which the type then has to meet.
pub(in crate::values) fn bind_written_types(
    program: &Program,
    signature: &Signature,
    (declared, public): (&Declaration, &Signature),
    said: &[Option<Argument>],
    found: &mut [Option<Argument>],
) {
    for (index, own) in slots_by_name(program, (declared, public), signature) {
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
