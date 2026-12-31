//! Matches a type against a pattern that names generic parameters, and binds them (GEN-2, GEN-10).

use super::Typer;
use super::fit::{not_null, whole};
use crate::declared::mentions;
use crate::hir::TypePackArgument;
use crate::types::{
    Argument, Constant, ConstantValue, GenericKind, GenericParameter, Parameter, Signature, Type,
};
use crate::{Program, hir};
use hgl_diagnostics::Location;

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
            let place = (index, arguments.len());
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
        | Type::Unknown => false,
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
    collect_key_bindings(pattern, actual, generics, &mut keys, false);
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

/// Visit matching positions without letting an ordinary occurrence
/// bind the parameter before its collection key (GEN-2b.8).
fn collect_key_bindings(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    in_key: bool,
) {
    match (pattern, actual) {
        (Type::Set(key), Type::Set(given)) => {
            collect_key_bindings(key, given, generics, found, true)
        }
        (
            Type::Dict { key, value },
            Type::Dict {
                key: given,
                value: other,
            },
        ) => {
            collect_key_bindings(key, given, generics, found, true);
            collect_key_bindings(value, other, generics, found, in_key);
        }
        (Type::Tuple(items), Type::Tuple(values)) if items.len() == values.len() => {
            for (item, value) in items.iter().zip(values) {
                collect_key_bindings(item, value, generics, found, in_key);
            }
        }
        (
            Type::Result { value, error },
            Type::Result {
                value: other,
                error: fault,
            },
        ) => {
            collect_key_bindings(value, other, generics, found, in_key);
            collect_key_bindings(error, fault, generics, found, in_key);
        }
        (Type::List { element: item, .. }, Type::List { element: value, .. })
        | (Type::Nullable(item), Type::Nullable(value))
        | (Type::Atomic(item), Type::Atomic(value))
        | (Type::Delta(item), Type::Delta(value)) => {
            collect_key_bindings(item, value, generics, found, in_key)
        }
        // A `Bucket<T>` given where a `Bucket<T>?` is expected (TYPE-14).
        (Type::Nullable(item), value) => collect_key_bindings(item, value, generics, found, in_key),
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: actual_module,
                declaration: actual_declaration,
                arguments: values,
                ..
            },
        ) if (module, declaration) == (actual_module, actual_declaration) => {
            let split = split_arguments(arguments, values, generics);
            for (argument, value) in split.into_iter().flat_map(|split| split.pairs) {
                if let (Argument::Type(item), Argument::Type(value)) = (argument, value) {
                    // TYPE-25.8: an application keeps the parts only of an
                    // argument that its struct uses in a key.
                    let keyed = *value != value.without_key_parts();
                    collect_key_bindings(item, value, generics, found, keyed);
                }
            }
        }
        // The written parts are the struct's own. A key inside one of its
        // arguments still gives that argument's parameter its parts.
        (Type::Keyed(item, wanted), Type::Keyed(value, parts)) if wanted == parts => {
            collect_key_bindings(item, value, generics, found, false)
        }
        (Type::Parameter { .. }, _) if in_key => {
            infer_with_parts(pattern, actual, generics, found, &mut |_, _| {})
        }
        _ => {}
    }
}

/// The arguments of two applications of one struct, by the place each has.
struct SplitArguments<'t> {
    /// Those that stand in one place, one for one.
    pairs: Vec<(&'t Argument, &'t Argument)>,
    /// From the first expansion of a pack to the last, and what those take.
    middle: Option<(&'t [Argument], &'t [Argument])>,
}

/// GEN-31 (proposed): a struct's arguments that expand a pack are matched as
/// a tuple's elements are. Those before the first expansion and after the
/// last, a value among them, are matched one for one from the front and from
/// the back. `None` where `actuals` are too few for those.
fn split_arguments<'t>(
    patterns: &'t [Argument],
    actuals: &'t [Argument],
    generics: &[GenericParameter],
) -> Option<SplitArguments<'t>> {
    let expands = |argument: &Argument| matches!(argument, Argument::Type(ty) if expanded_pack(ty, generics).is_some());
    let (Some(first), Some(last)) = (
        patterns.iter().position(expands),
        patterns.iter().rposition(expands),
    ) else {
        return Some(SplitArguments {
            pairs: patterns.iter().zip(actuals).collect(),
            middle: None,
        });
    };
    let after = &patterns[last + 1..];
    let end = actuals.len().checked_sub(after.len());
    let end = end.filter(|end| *end >= first)?;
    let front = patterns[..first].iter().zip(actuals);
    Some(SplitArguments {
        pairs: front.chain(after.iter().zip(&actuals[end..])).collect(),
        middle: Some((&patterns[first..=last], &actuals[first..end])),
    })
}

/// Finds what generic parameters stand for from a field's type,
/// `pattern`, and the type of the value the field is given, `actual`:
/// `T` is `i64` when `list<T>` is given a `list<i64>`, and `N` is 2
/// when `list<i64, N>` is given a `list<i64, 2>`. `found` has an entry
/// for each of `generics`; one already found is left as it is, and a
/// type that is not known finds nothing.
pub(super) fn infer(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    if actual.any_part(&|ty| matches!(ty, Type::Keyed(..)), &|_| false) {
        collect_key_bindings(pattern, actual, generics, found, false);
    }
    infer_with_parts(pattern, actual, generics, found, &mut |_, _| {});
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
    } else {
        not_null(Some(requested)).unwrap_or(requested)
    };
    (result, place, fallible)
}

/// GEN-2, FN-17d: a partial type never decides an argument. A callback
/// template can still compare its fixed parts with those at other uses
/// of the same parameter. Report partial types and all tuple pack
/// captures separately from the bindings.
pub(super) fn infer_with_parts(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    partial: &mut dyn FnMut(Location, &Type),
) {
    match (pattern, actual) {
        (_, Type::Unknown) => {}
        (Type::Parameter { at, .. }, actual) => {
            // GEN-2: a pack is a sequence. Its tuple capture is bound by
            // infer_tuple; one ordinary type is never its whole binding.
            if !generics.iter().any(|generic| {
                generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. })
            }) {
                // An open size leaves a type partial, as an open type does.
                if !incomplete(actual) {
                    find(*at, Argument::Type(actual.clone()), generics, found);
                } else {
                    partial(*at, actual);
                }
            }
        }
        (Type::Function(pattern), Type::Function(actual)) => {
            for (pattern, actual) in pattern
                .ordinary_parameters()
                .zip(actual.ordinary_parameters())
            {
                infer_with_parts(pattern.ty(), actual.ty(), generics, found, partial);
            }
            match (&pattern.result, &actual.result) {
                (Some(pattern), Some(actual)) => {
                    infer_with_parts(pattern, actual, generics, found, partial)
                }
                (Some(Type::Parameter { at, .. }), None) if pattern.result_admits_none => {
                    // FN-17: a result-only parameter takes the absence
                    // of a result from an actual callback.
                    find(*at, Argument::NoResult, generics, found);
                }
                _ => {}
            }
        }
        (Type::Nullable(pattern), Type::Nullable(actual)) => {
            infer_with_parts(pattern, actual, generics, found, partial)
        }
        // A `T` given where a `T?` is expected (TYPE-14).
        (Type::Nullable(pattern), actual) => {
            infer_with_parts(pattern, actual, generics, found, partial)
        }
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: actual_module,
                declaration: actual_declaration,
                arguments: actual_arguments,
                ..
            },
        ) if (module, declaration) == (actual_module, actual_declaration) => {
            let mut each = |pattern: &Argument, actual: &Argument| match (pattern, actual) {
                (Argument::Type(pattern), Argument::Type(actual)) => {
                    infer_with_parts(pattern, actual, generics, found, partial);
                }
                (Argument::Constant(pattern), Argument::Constant(actual)) => {
                    infer_constant(pattern, actual, generics, found);
                }
                _ => {}
            };
            let Some(split) = split_arguments(arguments, actual_arguments, generics) else {
                return;
            };
            for (pattern, actual) in split.pairs {
                each(pattern, actual);
            }
            if let Some((patterns, actuals)) = split.middle
                && let (Some(patterns), Some(actuals)) = (types_of(patterns), types_of(actuals))
            {
                infer_tuple(&patterns, &actuals, generics, found, partial);
            }
        }
        (Type::Tuple(patterns), Type::Tuple(actuals)) => {
            infer_tuple(patterns, actuals, generics, found, partial);
        }
        (
            Type::List { element, size },
            Type::List {
                element: actual,
                size: actual_size,
            },
        ) => {
            infer_with_parts(element, actual, generics, found, partial);
            if let (Some(size), Some(actual_size)) = (size, actual_size) {
                infer_constant(size, actual_size, generics, found);
            }
        }
        // TYPE-9, TYPE-16, GEN-2: `delta<atomic<T>>` (and `delta<rolling_window<T, M>>`,
        // which forms the same symbolic delta) stays `Type::Delta(Type::Atomic(T))`
        // until T is known. Solve T against both concrete optional deltas
        // (`delta<atomic<W?>>`, `delta<S?>` for non-composite S) and concrete
        // non-nullable values whose atomic delta is themselves.
        (Type::Delta(pattern_of), actual) if matches!(pattern_of.as_ref(), Type::Atomic(_)) => {
            let Type::Atomic(inner) = pattern_of.as_ref() else {
                unreachable!()
            };
            match actual {
                Type::Delta(actual_of)
                    if matches!(actual_of.as_ref(), Type::Atomic(_))
                        || !matches!(Type::atomic((**actual_of).clone()), Type::Atomic(_)) =>
                {
                    infer_with_parts(pattern_of, actual_of, generics, found, partial);
                }
                actual
                    if !matches!(actual, Type::Nullable(_))
                        && Type::delta(Type::atomic(actual.clone())) == *actual =>
                {
                    infer_with_parts(inner, actual, generics, found, partial);
                }
                _ => {}
            }
        }
        // TYPE-25.8: explicit parts constrain the key but do not bind T.
        (Type::Keyed(pattern, wanted), Type::Keyed(actual, parts)) if wanted == parts => {
            infer_with_parts(pattern, actual, generics, found, partial)
        }
        (Type::Atomic(pattern), Type::Atomic(actual)) => infer_with_parts(
            &pattern.without_key_parts(),
            &actual.without_key_parts(),
            generics,
            found,
            partial,
        ),
        (Type::Set(pattern), Type::Set(actual))
        | (Type::Endpoint(pattern), Type::Endpoint(actual))
        | (Type::Delta(pattern), Type::Delta(actual)) => {
            infer_with_parts(pattern, actual, generics, found, partial)
        }
        // A generic target's trace has its parameter's own type as its
        // cell, and a tuple's trace the tuple it is of (TST-5,
        // `Type::trace_cell`): `tuple<T, T>` is found from it.
        (Type::Trace { cell: pattern, .. }, Type::Trace { cell: actual, .. }) => match &**actual {
            Type::Delta(of)
                if matches!(**of, Type::Tuple(_)) && !matches!(**pattern, Type::Delta(_)) =>
            {
                infer_with_parts(pattern, of, generics, found, partial)
            }
            _ => infer_with_parts(pattern, actual, generics, found, partial),
        },
        // TYPE-9: "For non-composite S, `atomic<S>` normalizes to S
        // before matching". An `atomic<T>` given a value of a type that
        // is its own atomic says that `T` is that type.
        (Type::Atomic(pattern), actual)
            if !matches!(Type::atomic(actual.clone()), Type::Atomic(_)) =>
        {
            infer_with_parts(
                &pattern.without_key_parts(),
                actual,
                generics,
                found,
                partial,
            )
        }
        (
            Type::Dict { key, value },
            Type::Dict {
                key: actual_key,
                value: actual_value,
            },
        ) => {
            infer_with_parts(key, actual_key, generics, found, partial);
            infer_with_parts(value, actual_value, generics, found, partial);
        }
        (
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            },
            Type::RollingWindow {
                value: actual,
                maximum: actual_maximum,
                minimum: actual_minimum,
            },
        ) => {
            infer_with_parts(value, actual, generics, found, partial);
            infer_constant(maximum, actual_maximum, generics, found);
            // TYPE-11: "Omitted minimum equals maximum."
            if let Some(minimum) = minimum {
                let actual_minimum = actual_minimum.as_ref().unwrap_or(actual_maximum);
                infer_constant(minimum, actual_minimum, generics, found);
            }
        }
        (
            Type::Result { value, error },
            Type::Result {
                value: actual_value,
                error: actual_error,
            },
        ) => {
            infer_with_parts(value, actual_value, generics, found, partial);
            infer_with_parts(error, actual_error, generics, found, partial);
        }
        _ => {}
    }
}

/// GEN-31: the width equation for a tuple with expanded type packs.
pub(super) enum TupleSplit {
    /// All widths are known and fit.
    Known,
    /// The width of the only unknown pack is determined.
    Inferred { index: usize, width: usize },
    /// No distribution of the remaining entries fits.
    Impossible,
    /// Several unknown packs can share the remaining entries.
    Ambiguous,
}

/// Solve the tuple's width equation without binding any types (GEN-31).
pub(super) fn tuple_split(
    patterns: &[Type],
    count: usize,
    pack: impl Fn(&Type) -> Option<usize>,
    width: impl Fn(usize) -> Option<usize>,
) -> TupleSplit {
    let mut unknown = Vec::new();
    let mut fixed = 0usize;
    for pattern in patterns {
        if let Some(index) = pack(pattern) {
            if let Some(width) = width(index) {
                fixed = fixed.saturating_add(width);
            } else {
                unknown.push(index);
            }
        } else {
            fixed = fixed.saturating_add(1);
        }
    }
    let Some(remaining) = count.checked_sub(fixed) else {
        return TupleSplit::Impossible;
    };
    match unknown.as_slice() {
        [] if remaining == 0 => TupleSplit::Known,
        [] => TupleSplit::Impossible,
        [first, ..] if unknown.iter().all(|index| index == first) => {
            if remaining.is_multiple_of(unknown.len()) {
                TupleSplit::Inferred {
                    index: *first,
                    width: remaining / unknown.len(),
                }
            } else {
                TupleSplit::Impossible
            }
        }
        _ => TupleSplit::Ambiguous,
    }
}

/// GEN-10: a pack in a tuple captures a sequence, while an ordinary
/// type parameter captures one element. A repeated pack keeps one length
/// and one binding; unresolved distinct packs do not guess a partition.
/// GEN-31 (proposed): an expansion of a pattern captures as a pack does,
/// each type it captures matched with the pattern.
fn infer_tuple(
    patterns: &[Type],
    actuals: &[Type],
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    partial: &mut dyn FnMut(Location, &Type),
) {
    let pack = |ty: &Type| expanded_pack(ty, generics);
    let width = |index| match &found[index] {
        Some(Argument::Type(Type::Tuple(types))) => Some(types.len()),
        _ => None,
    };
    let count = match tuple_split(patterns, actuals.len(), pack, width) {
        TupleSplit::Known => 0,
        TupleSplit::Inferred { width, .. } => width,
        TupleSplit::Impossible | TupleSplit::Ambiguous => return,
    };
    let mut position = 0;
    for pattern in patterns {
        if let Some(index) = pack(pattern) {
            let length = match &found[index] {
                Some(Argument::Type(Type::Tuple(types))) => types.len(),
                _ => count,
            };
            let Some(types) = actuals.get(position..position + length) else {
                return;
            };
            // GEN-31 (proposed), condition 2: a pattern is matched with
            // each type though its pack is already bound, for the other
            // generics it names: the `U` of `...Pair<Ts, U>`.
            // An actual that is itself an expansion of another pack,
            // `...list<Us>`, is matched by its pattern, and gives the
            // pack that expansion's types: `...Us` (GEN-31).
            let captured = match pattern {
                Type::Expansion { pattern, .. } => types
                    .iter()
                    .map(|actual| match actual {
                        Type::Expansion {
                            pack: passed,
                            pattern: one,
                        } => infer_each(pattern, one, (index, length), generics, found).map(
                            |element| {
                                if matches!(&element, Type::Parameter { at, .. } if at == passed) {
                                    element
                                } else {
                                    Type::Expansion {
                                        pack: *passed,
                                        pattern: Box::new(element),
                                    }
                                }
                            },
                        ),
                        _ => infer_each(pattern, actual, (index, length), generics, found),
                    })
                    .collect::<Option<Vec<_>>>(),
                _ => Some(types.to_vec()),
            };
            if let Some(captured) = captured {
                // GEN-10d, FN-17b: every occurrence constrains the same
                // sequence, even if the first supplied only its width.
                let tuple = Type::Tuple(captured);
                partial(generics[index].at, &tuple);
                if found[index].is_none() {
                    found[index] = Some(Argument::Type(tuple));
                }
            }
            position += length;
        } else {
            let Some(actual) = actuals.get(position) else {
                return;
            };
            infer_with_parts(pattern, actual, generics, found, partial);
            position += 1;
        }
    }
}

/// GEN-31 (proposed): the type of the pack at `pack` that one element,
/// `actual`, gives when it is matched with an expansion's `pattern`, in
/// which the pack is one type. What the match says of other generics is
/// kept in `found`. `None` where the element does not say it. `length`
/// is how many types the pack has.
fn infer_each(
    pattern: &Type,
    actual: &Type,
    (pack, length): (usize, usize),
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) -> Option<Type> {
    // GEN-30, condition 2: an expansion of the pack written inside its
    // pattern, `...Ts` in `tuple<Ts, ...Ts>`, is every type of the pack.
    // It takes `length` places and binds nothing here: the call's check
    // of the argument holds it to the types found. A pattern past the
    // type-size bound for `length` types finds nothing (GEN-10).
    let pattern = crate::declared::with_inner_expansions(
        pattern,
        generics[pack].at,
        &vec![Type::Unknown; length],
    )?;
    let mut each = generics.to_vec();
    each[pack].kind = GenericKind::Type;
    let mut local = found.to_vec();
    local[pack] = None;
    infer(&pattern, actual, &each, &mut local);
    let element = match local[pack].take() {
        Some(Argument::Type(ty)) => Some(ty),
        _ => None,
    };
    for (slot, value) in found.iter_mut().zip(local) {
        if slot.is_none() {
            *slot = value;
        }
    }
    element
}

/// GEN-2, ERR-12: a required read preserves a present argument.
/// Bind the entire argument, including any check it already carries.
/// Substituting the binding reapplies the pattern's read.
pub(super) fn binding_pattern(value: &ConstantValue) -> &ConstantValue {
    match value {
        ConstantValue::BoxRead(true, inner) => inner,
        _ => value,
    }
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

/// GEN-3c: a position where [`infer_value`] can bind a value.
/// Neither a pack lookup nor `strip_null` supplies its input.
pub(super) fn value_position(ty: &Type, at: Location) -> bool {
    ty.any_part_within(
        &|_| false,
        &|constant| binds_value(&constant.value, at),
        &|part| !matches!(part, Type::PackMember { .. } | Type::StripNull(_)),
    )
}

/// [`infer_constant`], for the value `pattern` is, at any depth inside a
/// list or a tuple: `[N, 1]` given `[2, 1]` says `N` is 2.
fn infer_value(
    pattern: &ConstantValue,
    actual: &Constant,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    if matches!(pattern, ConstantValue::BoxRead(true, _))
        && matches!(actual.value, ConstantValue::Null)
    {
        return;
    }
    match (binding_pattern(pattern), &actual.value) {
        // A value nothing has said anything of says nothing here either:
        // an argument, or a default, may yet say what the parameter is.
        (ConstantValue::Parameter { .. }, _) if is_unsaid(actual) => {}
        (ConstantValue::Parameter { at, .. }, _) => {
            find(*at, Argument::Constant(actual.clone()), generics, found);
        }
        (ConstantValue::Boxed(a, pattern, _), ConstantValue::Boxed(b, value, _)) if a == b => {
            let payload = Constant {
                text: value.key().unwrap_or_else(|| actual.text.clone()),
                value: (**value).clone(),
            };
            infer_value(pattern, &payload, generics, found);
        }
        (ConstantValue::List(patterns), ConstantValue::List(values))
        | (ConstantValue::Tuple(patterns), ConstantValue::Tuple(values))
            if patterns.len() == values.len() =>
        {
            for (pattern, value) in patterns.iter().zip(values) {
                // An element has no text of its own: it is written as
                // the value it is.
                let element = Constant {
                    text: value.key().unwrap_or_else(|| actual.text.clone()),
                    value: value.clone(),
                };
                infer_value(pattern, &element, generics, found);
            }
        }
        _ => {}
    }
}

/// [`infer`], for a size or a constant argument: a generic value
/// parameter written there is the constant given in its place.
fn infer_constant(
    pattern: &Constant,
    actual: &Constant,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    infer_value(&pattern.value, actual, generics, found);
}

/// Record the first complete binding at this parameter (GEN-2).
fn find(
    at: Location,
    argument: Argument,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    let position = generics.iter().position(|generic| generic.at == at);
    if let Some(position) = position
        && found[position].is_none()
        && (!matches!(argument, Argument::NoResult) || generics[position].result_only)
    {
        found[position] = Some(argument);
    }
}

/// The position among `generics` of the type parameter a type is, when
/// it is one and nothing more: the `T` of `value: T`, and not of
/// `values: list<T>`.
pub(super) fn bare_parameter(ty: &Type, generics: &[GenericParameter]) -> Option<usize> {
    match ty {
        Type::Parameter { at, .. } => generics.iter().position(|generic| generic.at == *at),
        _ => None,
    }
}

/// The position of the type parameter that a type is, or is an atomic of
/// (TYPE-9): the one that takes a nullable whole.
pub(super) fn whole_parameter(ty: &Type, generics: &[GenericParameter]) -> Option<usize> {
    bare_parameter(atomic_parameter(ty).unwrap_or(ty), generics)
}

/// The position among `generics` of the type pack an element of a tuple
/// or of a struct's arguments expands: `...Ts`, held as the pack's
/// parameter, or a pattern's, `...list<Ts>` (GEN-10, GEN-30).
pub(super) fn expanded_pack(ty: &Type, generics: &[GenericParameter]) -> Option<usize> {
    let index = match ty {
        Type::Expansion { pack, .. } => generics.iter().position(|generic| generic.at == *pack),
        _ => bare_parameter(ty, generics),
    }?;
    matches!(generics[index].kind, GenericKind::Pack { .. }).then_some(index)
}

/// True for [`unsaid`], and for an expression or a list that substitution
/// left without such a value. No constant a source writes is `_`.
pub(super) fn is_unsaid(constant: &Constant) -> bool {
    constant.text == "_" && crate::constant::contains_unknown(&constant.value)
}

/// GEN-2: a type with an open type or value anywhere in it. It cannot
/// decide a parameter on its own.
pub(super) fn incomplete(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::Unknown), &is_unsaid)
}

/// The types of a struct's generic arguments, where each is a type.
fn types_of(arguments: &[Argument]) -> Option<Vec<Type>> {
    arguments
        .iter()
        .map(|argument| match argument {
            Argument::Type(ty) => Some(ty.clone()),
            _ => None,
        })
        .collect()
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
