//! Matches a type against a pattern that names generic parameters, and binds them (GEN-2, GEN-10).

use super::Typer;
use super::fit::{named_place, not_null, whole};
use crate::declared::mentions;
use crate::hir::TypePackArgument;
use crate::substitution::{Finding, collect_key_bindings};
pub(super) use crate::substitution::{
    MayBind, TupleSplit, bare_parameter, binding_pattern, expanded_pack, incomplete, infer,
    infer_allowed, infer_with_parts, tuple_split,
};
use crate::types::{
    Argument, ConstantValue, GenericKind, GenericParameter, Parameter, Signature, Type,
};
use crate::{Program, hir};
use hgl_diagnostics::Location;

/// GEN-6: a candidate can give the plain value of a fallible or nullable
/// result. Read what it binds of the public result through those.
pub(super) fn infer_candidate_result(
    pattern: &Type,
    own: &Type,
    public: &Signature,
    given: &mut [Option<Argument>],
) {
    match (pattern, own) {
        (Type::Result { .. }, Type::Result { .. }) | (Type::Nullable(_), Type::Nullable(_)) => {
            infer(pattern, own, &public.generics, given);
        }
        (Type::Result { value: inner, .. } | Type::Nullable(inner), _) => {
            infer_candidate_result(inner, own, public, given);
        }
        _ => infer(pattern, own, &public.generics, given),
    }
}

/// GEN-6: an open public type or size cannot complete a candidate.
pub(super) fn mentions_open_type(ty: &Type, open: &[Location]) -> bool {
    !open.is_empty()
        && ty.any_part(
            &|part| matches!(part, Type::Parameter { at, .. } if open.contains(at)),
            &|constant| constant.value.names_one_of(open),
        )
}

/// Whether an inferred argument still depends on an open public slot.
pub(super) fn mentions_any(argument: &Argument, open: &[Location]) -> bool {
    if open.is_empty() {
        return false;
    }
    match argument {
        Argument::Type(ty) => mentions_open_type(ty, open),
        Argument::Constant(constant) => constant.value.names_one_of(open),
        Argument::NoResult => false,
    }
}

/// GEN-3, GEN-6: two readings fix the same argument only when equality
/// is known, including the value of a constant argument.
pub(super) fn same_argument(one: &Argument, two: &Argument) -> Option<bool> {
    match (one, two) {
        (Argument::Type(one), Argument::Type(two)) => crate::declared::same_type(one, two),
        (Argument::Constant(one), Argument::Constant(two)) => one.value.same(&two.value),
        _ => Some(one == two),
    }
}

/// GEN-2b.8: a position in a collection key decides even the absence
/// of parts. A suffix on T supplies its own parts and leaves T plain. An
/// argument of a struct stands in a key where the struct's own parameter
/// does (TYPE-25.8): the T of a `Bucket<T>` with a field `items: set<T>`.
pub(super) fn key_mentions(program: &Program, pattern: &Type, at: Location) -> bool {
    in_key_position(program, pattern, at, false)
}

/// [`key_mentions`] of a part of a type, which stands in a key if `in_key`.
fn in_key_position(program: &Program, pattern: &Type, at: Location, in_key: bool) -> bool {
    let inside = |ty: &Type| in_key_position(program, ty, at, in_key);
    match pattern {
        Type::Parameter { at: parameter, .. } => in_key && *parameter == at,
        Type::Set(key) => in_key_position(program, key, at, true),
        Type::Dict { key, value } => in_key_position(program, key, at, true) || inside(value),
        // The parts written replace those that the struct before them
        // brings, and not those inside one of its own arguments.
        Type::Keyed(base, _) => in_key_position(program, base, at, false),
        Type::Named {
            module,
            declaration,
            arguments,
            widths,
            ..
        } => arguments.iter().enumerate().any(|(index, argument)| {
            let Argument::Type(ty) = argument else {
                return false;
            };
            if !mentions(ty, &[at]) {
                return false;
            }
            let place = (index, arguments.as_slice());
            let keyed = program.argument_in_key((*module, *declaration), place, widths.as_deref());
            in_key_position(program, ty, at, keyed)
        }),
        Type::Tuple(items) => items.iter().any(inside),
        Type::PackMember { sequence, .. } => sequence.iter().flatten().any(inside),
        Type::Function(function) => function.types().any(inside),
        Type::Result { value, error } => inside(value) || inside(error),
        Type::List { element: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Endpoint(inner)
        | Type::Trace { cell: inner, .. }
        | Type::RollingWindow { value: inner, .. }
        | Type::Expansion { pattern: inner, .. } => inside(inner),
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown
        | Type::Hole => false,
    }
}

/// GEN-2b.8: a result such as list<Bond> fixes the value type, but
/// set<T> can still supply the parts of Bond's key. Infer separately
/// so a key never changes the underlying type or a fixed argument.
pub(super) fn infer_key_parts(
    program: &Program,
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    fixed: &[Location],
    found: &mut [Option<Argument>],
) {
    if !actual.any_part(&|ty| matches!(ty, Type::Keyed(..)), &|_| false) {
        return;
    }
    let mut keys = vec![None; generics.len()];
    let known = &mut Finding::new(&mut keys, MayBind::default());
    collect_key_bindings(pattern, actual, generics, known, false);
    for (index, key) in keys.into_iter().enumerate() {
        if let (Some(Argument::Type(previous)), Some(Argument::Type(key))) = (&found[index], key)
            && !fixed.contains(&generics[index].at)
            && key_mentions(program, pattern, generics[index].at)
            && key != *previous
            && key.without_key_parts() == *previous
        {
            found[index] = Some(Argument::Type(key));
        }
    }
}

/// The parameters that `found` has an argument for: before any argument of
/// the call is read, those that the call or its place decides (GEN-2b.8).
pub(super) fn already_found(
    generics: &[GenericParameter],
    found: &[Option<Argument>],
) -> Vec<Location> {
    let known = generics.iter().zip(found);
    known
        .filter(|(_, argument)| argument.is_some())
        .map(|(generic, _)| generic.at)
        .collect()
}

/// [`infer`], for the type of a callback. GEN-2b, item 4: a type known in
/// part decides no pack, so each pack still undecided takes the first of its
/// occurrences that is whole, an input's or the result's.
pub(super) fn infer_whole_packs(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    infer_keeping_whole_packs(generics, found, &whole, |found, note| {
        infer_with_parts(pattern, actual, generics, found, note);
    });
}

/// GEN-2b, item 4: runs `infer`, which reports each tuple capture, then
/// gives each pack still undecided the first of its captures that `whole`
/// accepts, in place of a partial one. A pack with none stays undecided.
pub(super) fn infer_keeping_whole_packs(
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    whole: &dyn Fn(&Type) -> bool,
    infer: impl FnOnce(&mut [Option<Argument>], &mut dyn FnMut(Location, &Type)),
) {
    let undecided: Vec<_> = found.iter().map(Option::is_none).collect();
    let mut captures = Vec::new();
    infer(found, &mut |at, ty| captures.push((at, ty.clone())));
    for (index, generic) in generics.iter().enumerate() {
        if undecided[index]
            && matches!(generic.kind, GenericKind::Pack { .. })
            && matches!(&found[index], Some(Argument::Type(ty)) if !whole(ty))
        {
            found[index] = captures
                .iter()
                .find(|(at, ty)| *at == generic.at && whole(ty))
                .map(|(_, ty)| Argument::Type(ty.clone()));
        }
    }
}

/// What a requested output decides about the result's type (GEN-2).
/// A nullable place alone leaves a bare type parameter open. An
/// explicit type argument decides it whole. The `T` of an `atomic<T>` at
/// an `i64?` is the payload, unless the caller finds an argument that
/// decides otherwise first ([`atomic_result_input`]). A requested payload of a
/// fallible result can also be read from a nullable success (ERR-12,
/// ERR-15). In that case a bare success parameter can be decided by
/// the inputs first, such as a dictionary's value type in `get`.
/// The returned pair preserves that argument context during inference.
pub(super) fn infer_from_place<'r, 'p>(
    result: &'r Type,
    requested: &'p Type,
    written: bool,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) -> Option<(&'r Type, &'p Type)> {
    infer_place_with_parts(result, requested, written, generics, found, &mut |_, _| {})
}

/// [`infer_from_place`], reporting what [`infer_with_parts`] does.
pub(super) fn infer_place_with_parts<'r, 'p>(
    result: &'r Type,
    requested: &'p Type,
    written: bool,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    partial: &mut dyn FnMut(Location, &Type),
) -> Option<(&'r Type, &'p Type)> {
    let (result, place, fallible) = result_match(result, requested, written);
    if !written && matches!(result, Type::Parameter { .. }) {
        if fallible {
            return Some((result, requested));
        }
        if matches!(requested, Type::Nullable(_)) {
            return None;
        }
    }
    infer_with_parts(result, place, generics, found, partial);
    None
}

/// The type parameter that `ty` is an atomic of, and nothing more: the `T`
/// of an `atomic<T>`, and not of an `atomic<T?>`.
fn atomic_parameter(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Atomic(inner) if matches!(**inner, Type::Parameter { .. }) => Some(inner),
        _ => None,
    }
}

/// TYPE-9: the type parameter of an `atomic<T>` result that `found` has not
/// decided, at a place that is its own atomic, an `i64?` and not a `Quote?`.
/// Both an `i64` and an `i64?` fit there, so a nullable argument that decides
/// T goes before the place, and any other after it (GEN-2b).
fn open_atomic_result(
    result: &Type,
    requested: &Type,
    generics: &[GenericParameter],
    found: &[Option<Argument>],
) -> Option<usize> {
    let (result, _, _) = result_match(result, requested, false);
    let index = bare_parameter(atomic_parameter(result)?, generics)?;
    let own_atomic = matches!(requested, Type::Nullable(_))
        && !matches!(Type::atomic(requested.clone()), Type::Atomic(_));
    (own_atomic && found[index].is_none()).then_some(index)
}

/// [`open_atomic_result`], where an input of `signature` names the parameter
/// and so can decide it.
pub(super) fn atomic_result_input(
    signature: &Signature,
    requested: &Type,
    found: &[Option<Argument>],
) -> Option<usize> {
    let generics = &signature.generics;
    (signature.result.as_ref())
        .and_then(|result| open_atomic_result(result, requested, generics, found))
        .filter(|&index| {
            let own = [generics[index].at];
            (signature.parameters.iter()).any(|input| mentions(&input.ty, &own))
        })
}

/// Holds the parameter at `index` ([`atomic_result_input`]) to what `place`
/// says, unless an argument decided it as a nullable (GEN-2b, TYPE-9).
pub(super) fn settle_atomic_result(
    signature: &Signature,
    place: &Type,
    index: usize,
    found: &mut [Option<Argument>],
) {
    if matches!(&found[index], Some(Argument::Type(Type::Nullable(_)))) {
        return;
    }
    found[index] = None;
    if let Some(result) = &signature.result {
        let _ = infer_from_place(result, place, false, &signature.generics, found);
    }
}

/// GEN-5, ERR-12: match the same payloads when inferring from a result
/// and when locating the slot that supplied an inferred constant.
pub(super) fn result_match<'r, 'p>(
    result: &'r Type,
    requested: &'p Type,
    written: bool,
) -> (&'r Type, &'p Type, bool) {
    let (result, fallible) = if let Type::Result { value, error } = result
        && !matches!(not_null(Some(requested)), Some(Type::Result { .. }))
    {
        (value.as_ref(), **error == Type::Error)
    } else {
        (result, false)
    };
    let place = if written || matches!(result, Type::Nullable(_)) {
        requested
    } else if matches!(result, Type::Named { .. }) {
        // GEN-2b, TYPE-16: a result declared as the delta itself still
        // matches the whole delta, as does a bare result parameter.
        named_place(requested)
    } else {
        not_null(Some(requested)).unwrap_or(requested)
    };
    (result, place, fallible)
}

pub(super) fn binds_value(value: &ConstantValue, at: Location) -> bool {
    match binding_pattern(value) {
        ConstantValue::Boxed(_, value, _) => binds_value(value, at),
        ConstantValue::Parameter { at: slot, .. } => *slot == at,
        ConstantValue::List(items) | ConstantValue::Tuple(items) => {
            items.iter().any(|item| binds_value(item, at))
        }
        _ => false,
    }
}

/// GEN-3c: a position where [`infer`] can bind a value.
/// Neither a pack lookup nor `strip_null` supplies its input.
pub(super) fn value_position(ty: &Type, at: Location) -> bool {
    ty.any_part_within(
        &|_| false,
        &|constant| binds_value(&constant.value, at),
        &|part| !matches!(part, Type::PackMember { .. } | Type::StripNull(_)),
    )
}

/// The position of the type parameter that a type is, or is an atomic of
/// (TYPE-9): the one that takes a nullable whole.
pub(super) fn whole_parameter(ty: &Type, generics: &[GenericParameter]) -> Option<usize> {
    bare_parameter(atomic_parameter(ty).unwrap_or(ty), generics)
}

/// The generic parameter of a heterogeneous value pack (FN-8).
pub(super) fn type_pack(parameter: &Parameter, generics: &[GenericParameter]) -> Option<usize> {
    parameter.type_pack(generics)
}

/// A value pack observes its own bounds, those of its type pack, and
/// the length of any type sequence the call writes (GEN-10, #336).
pub(super) fn pack_bounds(
    parameter: &Parameter,
    generics: &[GenericParameter],
    written: Option<&hir::TypePackArgument>,
) -> (u64, Option<u64>) {
    let (mut minimum, mut maximum) = parameter.pack_bounds;
    if let Some(index) = type_pack(parameter, generics) {
        if let GenericKind::Pack {
            minimum: lower,
            maximum: upper,
        } = generics[index].kind
        {
            minimum = minimum.max(lower);
            maximum = maximum.into_iter().chain(upper).min();
        }
        if let Some(written) = written.filter(|pack| pack.parameter == index) {
            let count = written.types.len() as u64;
            minimum = minimum.max(count);
            maximum = Some(maximum.map_or(count, |maximum| maximum.min(count)));
        }
    }
    (minimum, maximum)
}

/// The length range of a tuple capture, including repeated forwarded packs.
pub(super) fn tuple_pack_cardinality(
    pack: &hir::TypePackArgument,
    enclosing: &[GenericParameter],
    program: &Program,
) -> (u64, Option<u64>) {
    pack.types
        .iter()
        .fold((0u64, Some(0u64)), |(low, high), ty| {
            // GEN-30: `...list<Us>` stands for as many types as `...Us`.
            let bounds = match ty {
                Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } => enclosing
                    .iter()
                    .find(|generic| generic.at == *at)
                    .and_then(|generic| match generic.kind {
                        GenericKind::Pack { minimum, maximum } => {
                            super::pack_lengths::pack_lengths(program, generic.at)
                                .or(Some((minimum, maximum)))
                        }
                        _ => None,
                    }),
                _ => None,
            }
            .unwrap_or((1, Some(1)));
            (
                low.saturating_add(bounds.0),
                high.zip(bounds.1)
                    .map(|(left, right)| left.saturating_add(right)),
            )
        })
}

impl Typer<'_> {
    /// Whether `ty` stands for several types: a pack, not an ordinary parameter.
    pub(super) fn is_pack_marker(&self, ty: &Type) -> bool {
        matches!(ty, Type::Parameter { at, .. }
            if self.env.signature.generics.iter().any(|generic| generic.at == *at
                && matches!(generic.kind, GenericKind::Pack { .. })))
    }

    /// Whether `ty` is a forwarded pack whose bounds allow no type, a
    /// splice of length zero (GEN-10).
    pub(super) fn is_empty_splice(&self, ty: &Type) -> bool {
        self.is_pack_marker(ty)
            && tuple_pack_cardinality(
                &TypePackArgument::positional(0, vec![ty.clone()]),
                &self.env.signature.generics,
                self.env.program,
            ) == (0, Some(0))
    }

    /// Whether a tuple in `ty` has an empty splice that
    /// [`Self::without_empty_splices_in`] leaves out (GEN-10). A type that
    /// holds a deferred query is not equal to itself, so its rewrite is
    /// told by this and not by comparing it with what it was (#1885).
    pub(super) fn has_empty_splices_in(&self, ty: &Type) -> bool {
        match ty {
            Type::Tuple(elements) => elements
                .iter()
                .any(|element| self.is_empty_splice(element) || self.has_empty_splices_in(element)),
            _ => false,
        }
    }

    /// `ty` with the empty splices of its tuples left out: `tuple<...Vs, f64>`
    /// is `tuple<f64>` where `Vs` is bounded to none (GEN-10).
    pub(super) fn without_empty_splices_in(&self, ty: &Type) -> Type {
        match ty {
            Type::Tuple(elements) => Type::Tuple(
                elements
                    .iter()
                    .filter(|element| !self.is_empty_splice(element))
                    .map(|element| self.without_empty_splices_in(element))
                    .collect(),
            ),
            other => other.clone(),
        }
    }
}

/// FN-17b/d: compare the known parts of every occurrence of the
/// same parameter, without committing a partial type as its binding.
pub(super) fn infer_callback_parts(
    equations: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) -> bool {
    // Resolve the widths first so that even a tuple split by a later
    // equation contributes every capture on the comparison pass.
    infer_equations(equations, generics, found);
    let mut parts: Vec<(Location, Type)> = Vec::new();
    let mut conflict = false;
    let mut compare = |at, ty: &Type| {
        conflict |= parts.iter().any(|(other, known)| {
            *other == at && crate::declared::same_type(known, ty) == Some(false)
        });
        parts.push((at, ty.clone()));
    };
    for (pattern, expected) in equations {
        infer_with_parts(pattern, expected, generics, found, &mut compare);
    }
    // GEN-10d: a later tuple may fill a hole in the first capture.
    // Its type then constrains member lookups and value pack inputs.
    for (at, part) in parts {
        if let Type::Tuple(types) = part
            && let Some(index) = generics
                .iter()
                .position(|g| g.at == at && matches!(g.kind, GenericKind::Pack { .. }))
            && let Some(Argument::Type(Type::Tuple(slots))) = &mut found[index]
        {
            for (slot, ty) in slots.iter_mut().zip(types) {
                if !whole(slot) && whole(&ty) {
                    *slot = ty;
                }
            }
        }
    }
    !conflict
}

/// Learn from every equation in order, then again from those that still
/// name an unknown until none adds a binding (GEN-2, GEN-3).
pub(super) fn infer_equations(
    equations: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    for (pattern, actual) in equations {
        infer(pattern, actual, generics, found);
    }
    settle_tuple_inputs(equations, generics, found);
}

/// GEN-3 and GEN-10: retain tuple-pack equations in these input
/// containers, including a named type's generic arguments, such as the
/// `tuple<...Us, ...Vs>` of `Boxed<tuple<...Us, ...Vs>>`. This discovers
/// evidence; infer still performs every binding.
pub(super) fn has_tuple_equation(ty: &Type, generics: &[GenericParameter]) -> bool {
    match ty {
        // GEN-31 (proposed): a struct's arguments that expand a pack are
        // an equation as a tuple's elements are.
        Type::Named { arguments, .. } => arguments.iter().any(|argument| {
            matches!(argument, Argument::Type(ty)
                if expanded_pack(ty, generics).is_some() || has_tuple_equation(ty, generics))
        }),
        Type::Tuple(elements) => elements.iter().any(|element| {
            expanded_pack(element, generics).is_some() || has_tuple_equation(element, generics)
        }),
        Type::List { element, .. } | Type::Nullable(element) | Type::Set(element) => {
            has_tuple_equation(element, generics)
        }
        Type::Dict { key, value } | Type::Result { value, error: key } => {
            has_tuple_equation(key, generics) || has_tuple_equation(value, generics)
        }
        _ => false,
    }
}

/// GEN-3, GEN-10: revisit tuple equations until no new generic is bound.
/// Once the widths are known the split can still decide a scalar.
/// Each pass adds a binding or terminates; it never guesses a partition.
pub(super) fn settle_tuple_inputs(
    inputs: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    revisit_tuple_inputs(inputs, generics, found, infer);
}

/// GEN-2b, GEN-10: replay can require complete bindings where
/// the initial reading also records provisional pack widths.
pub(super) fn revisit_tuple_inputs(
    inputs: &[(&Type, &Type)],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    learn: impl Fn(&Type, &Type, &[GenericParameter], &mut [Option<Argument>]),
) {
    loop {
        let before = found.iter().filter(|argument| argument.is_some()).count();
        for (pattern, actual) in inputs {
            if generics
                .iter()
                .zip(found.iter())
                .any(|(generic, value)| value.is_none() && mentions(pattern, &[generic.at]))
            {
                learn(pattern, actual, generics, found);
            }
        }
        if before == found.iter().filter(|argument| argument.is_some()).count() {
            break;
        }
    }
}

/// GEN-7 and GEN-10: a tuple capture satisfies the callee's cardinality
/// for all lengths admitted by the declaration that forwards it.
pub(super) fn tuple_pack_fits(
    pack: &hir::TypePackArgument,
    generic: &GenericParameter,
    enclosing: &[GenericParameter],
    program: &Program,
) -> bool {
    let GenericKind::Pack { minimum, maximum } = generic.kind else {
        return true;
    };
    widths_fit(
        tuple_pack_cardinality(pack, enclosing, program),
        (minimum, maximum),
    )
}

/// GEN-10. Every width of the source pack must fit the receiver.
pub(super) fn widths_fit(
    (lower, upper): (u64, Option<u64>),
    (minimum, maximum): (u64, Option<u64>),
) -> bool {
    lower >= minimum && maximum.is_none_or(|maximum| upper.is_some_and(|upper| upper <= maximum))
}

/// Move tuple-captured sequences into the same pack table used by value
/// packs and reflection. Generic argument slots retain the existing unknown
/// marker: a pack is never substituted as a single tuple-valued type.
pub(super) fn tuple_pack_bindings(
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    enclosing: &[GenericParameter],
) -> Vec<hir::TypePackArgument> {
    let mut packs = Vec::new();
    for (index, generic) in generics.iter().enumerate() {
        if matches!(generic.kind, GenericKind::Pack { .. })
            && let Some(Argument::Type(Type::Tuple(types))) = &mut found[index]
        {
            let mut sources = Vec::new();
            for ty in types.iter() {
                if let Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } = ty
                    && enclosing.iter().any(|generic| {
                        generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. })
                    })
                    && !sources.contains(at)
                {
                    sources.push(*at);
                }
            }
            let types = std::mem::take(types);
            let mut captured = hir::TypePackArgument::positional(index, types);
            captured.forwarded_from = sources.first().copied();
            captured.tuple_sources = sources;
            packs.push(captured);
            found[index] = Some(Argument::Type(Type::Unknown));
        }
    }
    packs
}
