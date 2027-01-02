//! Putting arguments in the place of parameters: a type or a constant with
//! what a generic application gives its parameters and packs (GEN-2, GEN-10,
//! GEN-17, GEN-30), and how much the result weighs, which is bounded before it
//! is made (GEN-10, GEN-13d).
//!
//! [`same_type`] compares types before and after opening their generic parameters
//! for the constant reader and the declaration pass (GEN-3, GEN-13).
//!
//! [`infer`] goes the other way: it finds what the parameters stand for from
//! a type that a pattern has to be (GEN-2).
//!
//! [`EqualConstants`] puts one constant in the place of another that a
//! `requires` says is the same (GEN-7).
//!
//! A `type(e)` captured in what is specialized is read again with the
//! instance's arguments (TYPE-18): `Program::instance_query_type`, a door of
//! the layers, answers it.

use crate::constant_values::{
    ConstantParts, ConstantSubstitution, Keyed, combined, contains_unknown, distinct,
    negated_or_not, skipping, worked_out,
};
use crate::hir::BinaryOperator;
use crate::values::InstanceQueries;
use easy_ext::ext;
use hgl_diagnostics::Location;
use std::borrow::Cow;
use std::collections::HashMap;

use crate::program::Program;
use crate::type_facts::{mentions, names_parameter};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, EnumOf, GenericKind, GenericParameter, NamedKind,
    PackPositions, StructType, Type,
};

/// Resolve a bound query by checking it, or by reading its lowered identity.
pub(crate) type QueryResolver<'a> = dyn Fn(Location, &[(Location, Argument)]) -> Option<Type> + 'a;

type PackMember<'a> = dyn Fn(Location, &str, &Constant) -> Option<Type> + 'a;
type PackMemberPositioned<'a> = dyn Fn(Location, &str, &Constant, bool) -> Option<Type> + 'a;

/// GEN-3: `ty` with each `strip_null(T)` of a resolved T read, and each
/// other left as it is written. A requirement as stated and a query of
/// it are both read so before they are compared (GEN-7).
pub(crate) fn strip_null_where_resolved(ty: Type) -> Type {
    without_strip_null(ty.clone(), true).unwrap_or(ty)
}

/// GEN-3: apply `strip_null`, retaining unresolved forms only with `keep`. A
/// `?` within a part of T is untouched: `strip_null(list<i64?>)` is
/// `list<i64?>`.
pub(crate) fn without_strip_null(ty: Type, keep: bool) -> Option<Type> {
    // The common case, a type that names no `strip_null`, is returned
    // whole. The rebuild below then runs only on a type written in a
    // `requires`, whose nesting the parser bounds; it calls itself for
    // parts, so a type grown deep by instances is not walked here.
    if !ty.any_part(&|part| matches!(part, Type::StripNull(_)), &|_| false) {
        return Some(ty);
    }
    let part = |ty: Type| without_strip_null(ty, keep).map(Box::new);
    match ty {
        Type::StripNull(inner) => {
            let inner = without_strip_null(*inner, keep)?;
            let resolved = !inner.any_part(
                &|part| {
                    matches!(
                        part,
                        Type::Parameter { .. }
                            | Type::PackMember { .. }
                            | Type::Unknown
                            | Type::Hole
                    )
                },
                &|_| false,
            );
            if resolved {
                Some(match inner {
                    Type::Nullable(payload) => *payload,
                    other => other,
                })
            } else {
                keep.then(|| Type::StripNull(Box::new(inner)))
            }
        }
        Type::Named {
            widths,
            name,
            module,
            declaration,
            kind,
            arguments,
        } => Some(Type::Named {
            widths,
            name,
            module,
            declaration,
            kind,
            arguments: arguments
                .into_iter()
                .map(|argument| match argument {
                    Argument::Type(ty) => without_strip_null(ty, keep).map(Argument::Type),
                    argument => Some(argument),
                })
                .collect::<Option<Vec<_>>>()?,
        }),
        Type::Tuple(elements) => Some(Type::Tuple(
            elements
                .into_iter()
                .map(|ty| without_strip_null(ty, keep))
                .collect::<Option<Vec<_>>>()?,
        )),
        Type::List { element, size } => Some(Type::List {
            element: part(*element)?,
            size,
        }),
        Type::Keyed(inner, parts) => Some(Type::Keyed(part(*inner)?, parts)),
        Type::Set(inner) => Some(Type::Set(part(*inner)?)),
        Type::Expansion { pack, pattern } => Some(Type::Expansion {
            pack,
            pattern: part(*pattern)?,
        }),
        Type::Endpoint(inner) => Some(Type::Endpoint(part(*inner)?)),
        // TYPE-9: formed again with what its payload now is, so that
        // `atomic<strip_null(bool?)>` is a `bool`, as `atomic<bool>` is.
        Type::Atomic(inner) => Some(Type::atomic(*part(*inner)?)),
        // TYPE-16a: a resolved scalar is its own delta.
        Type::Delta(inner) => Some(Type::delta(*part(*inner)?)),
        // TYPE-14: an atomic inside can now be a nullable itself, and a
        // second `?` adds nothing to one.
        Type::Nullable(inner) => Some(Type::nullable(*part(*inner)?)),
        Type::Dict { key, value } => Some(Type::Dict {
            key: part(*key)?,
            value: part(*value)?,
        }),
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => Some(Type::RollingWindow {
            value: part(*value)?,
            maximum,
            minimum,
        }),
        Type::Result { value, error } => Some(Type::Result {
            value: part(*value)?,
            error: part(*error)?,
        }),
        Type::Function(function) => Some(Type::Function(Box::new(crate::types::FunctionType {
            value: function.value,
            parameters: function
                .parameters
                .into_iter()
                .map(|parameter| {
                    let ty = match parameter {
                        crate::types::FunctionParameter::Fixed { name, ty } => {
                            crate::types::FunctionParameter::Fixed {
                                name,
                                ty: without_strip_null(ty, keep)?,
                            }
                        }
                        other => other,
                    };
                    Some(ty)
                })
                .collect::<Option<Vec<_>>>()?,
            named_pack: function.named_pack,
            // GEN-3: an unresolved T in the result supplies no type
            // for the whole form, as it does in a parameter's type.
            result: match function.result {
                Some(result) => Some(without_strip_null(result, keep)?),
                None => None,
            },
            result_admits_none: function.result_admits_none,
            reference: function.reference,
        }))),
        other => Some(other),
    }
}

/// Replace generic parameters with their bound arguments throughout a type.
///
/// `pack` gives the types of a type pack, which `...Ts` among a tuple's
/// elements or a struct's arguments spreads. `single` is the pack whose
/// pattern is being written for one of its types (GEN-30): its lone name
/// is that one type, which `map` gives, and only an expansion written
/// inside the pattern, `...Ts`, spreads it.
pub(crate) fn substitute(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMemberPositioned<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    single: Option<Location>,
    resolve: Option<&QueryResolver<'_>>,
) -> Type {
    substitute_in(ty, map, member, pack, single, resolve, false)
}

/// TYPE-25.7: follow key positions through tuple, list, dictionary and
/// result, preserving the parts of a bound parameter only in those places.
fn substitute_in(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMemberPositioned<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    single: Option<Location>,
    resolve: Option<&QueryResolver<'_>>,
    in_key: bool,
) -> Type {
    let inside = |inner: &Type| substitute_in(inner, map, member, pack, single, resolve, in_key);
    let key_part = |inner: &Type| {
        Box::new(substitute_in(
            inner, map, member, pack, single, resolve, true,
        ))
    };
    // `Box::new` puts the substituted part where a `Box<Type>` points.
    let part = |inner: &Type| Box::new(substitute(inner, map, member, pack, single, resolve));
    // The constant given for the generic value parameter declared at
    // `at`, where `map` gives one.
    let given = |at: Location| {
        map.iter().find_map(|(declared, argument)| match argument {
            Argument::Constant(given) if *declared == at => Some(given),
            _ => None,
        })
    };
    let constant = |constant: &Constant| {
        if let ConstantValue::Parameter { at, .. } = &constant.value {
            return given(*at).cloned().unwrap_or_else(|| constant.clone());
        }
        let descriptor = |value: &ConstantValue| match value {
            ConstantValue::Type(ty) => ConstantValue::Type(part(ty)),
            ConstantValue::InstanceTypeQuery { at, bindings } => {
                specialize_query_bindings(*at, bindings, map, &|inner| *part(inner), resolve)
            }
            value @ ConstantValue::PackKeyMembership { .. } => value.clone(),
            _ => unreachable!("only a type descriptor or pack predicate calls this projection"),
        };
        let value = constant.value.substituted_with_types(
            &|at| given(at).map(|given| given.value.clone()),
            &descriptor,
        );
        // GEN-2: `N + 1` with `N` open is as open as `N`, whose `_` it takes.
        let open = contains_unknown(&value) && !contains_unknown(&constant.value);
        Constant {
            text: if open {
                "_".into()
            } else {
                constant.text.clone()
            },
            value,
        }
    };
    let sequence_of = |elements: &[Type]| -> Vec<Type> {
        elements
            .iter()
            .flat_map(|element| {
                if let Type::Parameter { at, .. } = element
                    && single != Some(*at)
                    && let Some(types) = pack(*at)
                {
                    return spread(types, in_key);
                }
                // GEN-30: a pattern is written once for each type.
                if let Type::Expansion { pack: at, pattern } = element
                    && let Some(types) = pack(*at)
                {
                    return types
                        .iter()
                        .map(|ty| {
                            expanded_each(pattern, (*at, in_key), ty, map, member, pack, resolve)
                        })
                        .collect();
                }
                vec![inside(element)]
            })
            .collect()
    };
    match ty {
        Type::Parameter { at, .. } => map
            .iter()
            .find_map(|(declared, argument)| match argument {
                Argument::Type(given) if declared == at => Some(if in_key {
                    given.clone()
                } else {
                    given.without_key_parts()
                }),
                Argument::NoResult if declared == at => Some(Type::Unknown),
                _ => None,
            })
            .unwrap_or_else(|| ty.clone()),
        // GEN-3: the strip applies where the condition is read, so the
        // walk keeps the wrapper and substitutes inside it.
        Type::StripNull(inner) => Type::StripNull(part(inner)),
        // TYPE-25.8: the explicit parts replace any that T brought.
        Type::Keyed(inner, parts) => with_key(&part(inner), parts.clone()),
        // GEN-30: an expansion outside a list it can be spread into keeps
        // its pack; what else its pattern names takes its argument.
        Type::Expansion { pack: at, pattern } => Type::Expansion {
            pack: *at,
            pattern: Box::new(expanded(
                pattern,
                (*at, in_key),
                None,
                map,
                member,
                pack,
                resolve,
            )),
        },
        // GEN-17: a key can be supplied before the pack is known.
        Type::PackMember {
            pack,
            name,
            key,
            by_position,
            sequence,
        } => {
            let key = constant(key);
            if let Some(sequence) = sequence {
                let projected = project_pack_member(*pack, name, &key, &sequence_of(sequence));
                return if in_key {
                    projected
                } else {
                    projected.without_key_parts()
                };
            }
            member(*pack, name, &key, *by_position)
                .map(|ty| if in_key { ty } else { ty.without_key_parts() })
                .unwrap_or_else(|| Type::PackMember {
                    pack: *pack,
                    name: name.clone(),
                    key,
                    by_position: *by_position,
                    sequence: None,
                })
        }
        Type::Named {
            widths,
            name,
            module,
            declaration,
            arguments,
            kind,
        } => {
            let expand = |argument: &Argument| {
                let expanded = match argument {
                    Argument::Type(Type::Parameter { at, .. }) if single != Some(*at) => {
                        pack(*at).map(|types| spread(types, true))
                    }
                    // GEN-30: a pattern is written once for each type.
                    Argument::Type(Type::Expansion { pack: at, pattern }) => {
                        pack(*at).map(|types| {
                            types
                                .iter()
                                .map(|ty| {
                                    expanded_each(
                                        pattern,
                                        (*at, true),
                                        ty,
                                        map,
                                        member,
                                        pack,
                                        resolve,
                                    )
                                })
                                .collect()
                        })
                    }
                    _ => None,
                };
                let single = expanded.is_none().then(|| match argument {
                    Argument::Type(argument) => Argument::Type(*key_part(argument)),
                    Argument::Constant(argument) => Argument::Constant(constant(argument)),
                    Argument::NoResult => Argument::NoResult,
                });
                // The ordinary single item needs no per-argument vector;
                // only a supplied pack contributes an expanded sequence.
                single
                    .into_iter()
                    .chain(expanded.into_iter().flatten().map(Argument::Type))
            };
            // GEN-10d: a forwarded expansion can change the width of
            // its own pack without moving any types into a sibling.
            let (arguments, widths) = if let Some(widths) = widths {
                let mut placed = Vec::new();
                let lengths = arguments
                    .iter()
                    .map(|argument| {
                        let start = placed.len();
                        placed.extend(expand(argument));
                        placed.len() - start
                    })
                    .collect::<Vec<_>>();
                let widths = widths.expanded(lengths.into_iter(), &placed);
                (placed, widths)
            } else {
                (arguments.iter().flat_map(expand).collect(), None)
            };
            Type::Named {
                widths,
                name: name.clone(),
                module: *module,
                declaration: *declaration,
                kind: *kind,
                arguments,
            }
        }
        Type::Tuple(elements) => Type::Tuple(sequence_of(elements)),
        Type::List { element, size } => Type::list(inside(element), size.as_ref().map(constant)),
        Type::Set(inner) => Type::Set(key_part(inner)),
        Type::Dict { key, value } => Type::Dict {
            key: key_part(key),
            value: Box::new(inside(value)),
        },
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => {
            let maximum = constant(maximum);
            // TYPE-11: "Omitted minimum equals maximum." A minimum that
            // an argument makes equal to the maximum is held as none,
            // as one written equal is.
            let minimum = minimum
                .as_ref()
                .map(constant)
                .filter(|minimum| *minimum != maximum);
            Type::RollingWindow {
                value: part(value),
                maximum,
                minimum,
            }
        }
        Type::Endpoint(inner) => Type::Endpoint(part(inner)),
        // TYPE-9: formed again with what its payload now is, so that
        // `atomic<T>` with `T` an `i64` is an `i64`.
        Type::Atomic(inner) => Type::atomic(*part(inner)),
        Type::Result { value, error } => Type::Result {
            value: Box::new(inside(value)),
            error: Box::new(inside(error)),
        },
        Type::Function(function) => {
            let mut function = function.as_ref().clone();
            for parameter in &mut function.parameters {
                let ty = parameter.ty_mut();
                *ty = substitute(ty, map, member, pack, single, resolve);
            }
            // GEN-1: only an unresolved result-only parameter can learn
            // the absence of a result. Another type parameter is a binding.
            function.result_admits_none &= match &function.result {
                Some(Type::Parameter { at, .. }) => !map.iter().any(|(parameter, argument)| {
                    parameter == at
                        && !matches!(argument, Argument::Type(Type::Unknown | Type::Hole))
                }),
                Some(Type::Unknown | Type::Hole) => true,
                _ => false,
            };
            function.result = bind_result(function.result.as_ref(), map)
                .map(|ty| substitute(ty, map, member, pack, single, resolve));
            Type::Function(Box::new(function))
        }
        // TYPE-16: "In a generic declaration it stays as written until
        // T is known", and is then what the table gives for that T.
        Type::Delta(inner) => Type::delta(substitute(inner, map, member, pack, single, resolve)),
        // TST-5: a generic target's parameter that is a tuple naming a
        // parameter, `tuple<T, T>`, has its own type as its cell while its
        // arguments are found, and the tuple's delta once they are; so
        // has an atomic one, whose cell is then the value it holds,
        // which publishes whole (TYPE-9), and a window, whose cell is
        // its delta, a type of its own (TYPE-16). A cell that names none
        // is one already: an `atomic<tuple<A, B>>`'s is the tuple itself.
        Type::Trace { cell, style } => {
            let cell = match &**cell {
                own if names_parameter(own) => {
                    match substitute(own, map, member, pack, single, resolve) {
                        of @ (Type::Tuple(_) | Type::Atomic(_) | Type::RollingWindow { .. }) => {
                            Type::trace_cell(of)
                        }
                        other => other,
                    }
                }
                other => substitute(other, map, member, pack, single, resolve),
            };
            Type::Trace {
                cell: Box::new(cell),
                style: *style,
            }
        }
        Type::Nullable(inner) => Type::nullable(inside(inner)),
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown
        | Type::Hole => ty.clone(),
    }
}

/// TYPE-25.3, 8: `base` as a key of `parts` alone. A `?` stays outside them.
fn with_key(base: &Type, parts: Vec<String>) -> Type {
    match base.without_key_parts() {
        Type::Nullable(base) => Type::Nullable(Box::new(Type::Keyed(base, parts))),
        base => Type::Keyed(Box::new(base), parts),
    }
}

/// GEN-17: select from the fixed prefix or suffix, keeping an indexed
/// projection when an expansion or a key still needs specialization.
pub(crate) fn project_pack_member(
    pack: Location,
    name: &str,
    key: &Constant,
    sequence: &[Type],
) -> Type {
    if let Some(position) = fixed_pack_position(&key.value, sequence) {
        return sequence[position].clone();
    }
    Type::PackMember {
        pack,
        name: name.to_string(),
        key: key.clone(),
        by_position: false,
        sequence: Some(sequence.to_vec()),
    }
}

/// Where a position of a sequence of types is among its entries.
pub(crate) enum PackPlace {
    /// In the entry at `at`, at the position `key` of the types that it stands
    /// for. That counts from their end, below zero, where the position counts
    /// from the end of the sequence and the entry has no exact width.
    Entry { at: usize, key: i64 },
    /// The sequence has no such position.
    Missing,
    /// It can be past the end of an entry with no exact width.
    Open,
}

/// GEN-10c, GEN-17, EXPR-7: the place of `index` in `sequence`, counted from the
/// end where it is below zero. `width` gives the fewest and the most types that
/// an entry stands for.
pub(crate) fn pack_place(
    index: i64,
    sequence: &[Type],
    width: &dyn Fn(&Type) -> (u64, Option<u64>),
) -> PackPlace {
    let back = index < 0;
    // Taking one off the magnitude avoids overflowing `i64::MIN`.
    let mut left = index.unsigned_abs() - u64::from(back);
    for passed in 0..sequence.len() {
        let at = if back {
            sequence.len() - 1 - passed
        } else {
            passed
        };
        let (fewest, most) = width(&sequence[at]);
        let exact = most == Some(fewest);
        if left < fewest {
            let key = if back && exact {
                i64::try_from(fewest - 1 - left)
            } else {
                i64::try_from(left).map(|left| if back { -1 - left } else { left })
            };
            return key.map_or(PackPlace::Open, |key| PackPlace::Entry { at, key });
        }
        if !exact {
            return PackPlace::Open;
        }
        left -= fewest;
    }
    PackPlace::Missing
}

/// An expansion stands for any number of types, and any other entry for one.
fn plain_width(entry: &Type) -> (u64, Option<u64>) {
    if matches!(entry, Type::Expansion { .. }) {
        (0, None)
    } else {
        (1, Some(1))
    }
}

/// GEN-17: a key can settle from the fixed end it counts from.
pub(crate) fn fixed_pack_position(key: &ConstantValue, sequence: &[Type]) -> Option<usize> {
    let ConstantValue::Int(index) = *key else {
        return None;
    };
    match pack_place(index, sequence, &plain_width) {
        PackPlace::Entry { at, .. } => Some(at),
        PackPlace::Missing | PackPlace::Open => None,
    }
}

/// GEN-17a: an integer key is missing once the sequence has a fixed
/// length and the key lies outside it.
pub(crate) fn missing_pack_position(key: &ConstantValue, sequence: &[Type]) -> bool {
    matches!(key, ConstantValue::Int(index)
        if matches!(pack_place(*index, sequence, &plain_width), PackPlace::Missing))
}

/// GEN-30: an expansion's `pattern` with its pack's parameter, declared
/// at `at`, taken as `each`, one type the pack holds, and the rest of
/// `map` in place. With no `each` the pack's parameter stays as it is:
/// what `map` gives the pack is its sequence, and is no one type.
fn expanded(
    pattern: &Type,
    (at, in_key): (Location, bool),
    each: Option<&Type>,
    map: &[(Location, &Argument)],
    member: &PackMemberPositioned<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    resolve: Option<&QueryResolver<'_>>,
) -> Type {
    let each = each.map(|ty| Argument::Type(ty.clone()));
    let map: Vec<(Location, &Argument)> = each
        .iter()
        .map(|each| (at, each))
        .chain(map.iter().copied().filter(|(declared, _)| *declared != at))
        .collect();
    // The pack's lone name is one type inside the pattern; an expansion
    // written inside it, `...Ts`, is every type (GEN-30, condition 2).
    substitute_in(pattern, &map, member, pack, Some(at), resolve, in_key)
}

/// GEN-30: `pattern`, the pattern of an expansion of the pack at `at`,
/// written for `each`, one of its types: `list<Ts>` for `Ts[1]` is
/// `list<Ts[1]>`. An expansion written inside the pattern stays one.
pub(crate) fn expand_pattern(pattern: &Type, at: Location, each: &Type) -> Type {
    expand_pattern_in(pattern, (at, false), each)
}

/// [`expand_pattern`] for a generic argument, which can stand in a key and so
/// keeps the parts that `each` brings (TYPE-25.7).
pub(crate) fn expand_argument_pattern(pattern: &Type, at: Location, each: &Type) -> Type {
    expand_pattern_in(pattern, (at, true), each)
}

fn expand_pattern_in(pattern: &Type, at: (Location, bool), each: &Type) -> Type {
    expanded(
        pattern,
        at,
        Some(each),
        &[],
        &|_, _, _, _| None,
        &|_| None,
        None,
    )
}

/// GEN-30, condition 2: `pattern`, the pattern of an expansion of the pack
/// at `at`, with each expansion of that pack written inside it, `...Ts`,
/// as `types`, every type of the pack. The lone `Ts` stays one type.
/// `None` where that is past the type-size bound, [`WEIGHT`]: it is
/// weighed before it is made (GEN-10).
pub(crate) fn with_inner_expansions(pattern: &Type, at: Location, types: &[Type]) -> Option<Type> {
    let pack = |pack: Location| (pack == at).then(|| types.to_vec());
    (substituted_weight(pattern, &[], &pack, Some((at, 1)), false) <= WEIGHT)
        .then(|| substitute(pattern, &[], &|_, _, _, _| None, &pack, Some(at), None))
}

/// GEN-10, GEN-10d and GEN-30: whether `part` spreads the pack declared
/// at `pack` among a tuple's elements or a struct's arguments, as `...Ts`
/// or as a pattern, `...list<Ts>`. Such a part is charged the weight of
/// the pack's whole sequence.
pub(crate) fn spreads(part: &Type, pack: Location) -> bool {
    let spread = |ty: &Type| matches!(ty, Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } if *at == pack);
    match part {
        Type::Tuple(elements) => elements.iter().any(spread),
        Type::Named { arguments, .. } => arguments
            .iter()
            .any(|argument| matches!(argument, Argument::Type(ty) if spread(ty))),
        _ => false,
    }
}

/// GEN-30 (proposed): `pattern`, the pattern of an expansion of the pack
/// at `at`, written for `each`, one of the types the pack holds. Where
/// that is itself an expansion of another pack, a pack the caller passes
/// on, the pattern is written for it and stays an expansion of that pack:
/// `...list<Ts>` for `Ts` given `...Us` is `...list<Us>`.
fn expanded_each(
    pattern: &Type,
    at: (Location, bool),
    each: &Type,
    map: &[(Location, &Argument)],
    member: &PackMemberPositioned<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    resolve: Option<&QueryResolver<'_>>,
) -> Type {
    match each {
        Type::Expansion {
            pack: passed,
            pattern: one,
        } => Type::Expansion {
            pack: *passed,
            pattern: Box::new(expanded(pattern, at, Some(one), map, member, pack, resolve)),
        },
        _ => expanded(pattern, at, Some(each), map, member, pack, resolve),
    }
}

/// GEN-10: the types a pack holds as they stand among a tuple's elements
/// or a struct's arguments. The expansion of a passed-on pack's lone name
/// is held as that pack's parameter (see [`Type::Expansion`]).
fn spread(types: Vec<Type>, in_key: bool) -> Vec<Type> {
    types
        .into_iter()
        .map(|ty| match ty {
            Type::Expansion { pack, pattern }
                if matches!(*pattern, Type::Parameter { at, .. } if at == pack) =>
            {
                *pattern
            }
            other => other,
        })
        .map(|ty| if in_key {ty} else {ty.without_key_parts()})
        .collect()
}

pub(crate) use hgl_program::WEIGHT;

/// How much a type weighs: one for itself and for each type inside it.
/// A query's captured types are copies, and each is charged.
pub(crate) fn weight(ty: &Type) -> usize {
    weight_with(ty, false, &[])
}

/// The bytes of a text that take as much space as one constant.
const TEXT_UNIT: usize = 64;

/// What the bytes of `text` weigh, beside the one of what holds it.
fn text_weight(text: &str) -> usize {
    text.len() / TEXT_UNIT
}

/// What the names that `ty` itself owns weigh, without those of its parts.
fn type_text(ty: &Type) -> usize {
    match ty {
        Type::Named { name, .. } | Type::Parameter { name, .. } | Type::PackMember { name, .. } => {
            text_weight(name)
        }
        Type::Function(function) => {
            let inputs = function.parameters.iter().filter_map(|input| input.name());
            let pack = function.named_pack.iter().map(|pack| pack.name.as_str());
            inputs.chain(pack).map(text_weight).sum()
        }
        _ => 0,
    }
}

/// What the name of an enum weighs.
fn enum_text(EnumOf { written, .. }: &EnumOf) -> usize {
    text_weight(written)
}

/// What the texts that `value` itself owns weigh, without those of its parts.
/// A set and an enum's members are texts with no part of their own, so each
/// of them also weighs one.
fn constant_text(value: &ConstantValue) -> usize {
    match value {
        ConstantValue::Str(text)
        | ConstantValue::Parameter { name: text, .. }
        | ConstantValue::Field(_, text, _) => text_weight(text),
        ConstantValue::Temporal(temporal) => temporal.zone.as_deref().map_or(0, text_weight),
        ConstantValue::Member(member) => {
            let of = member.of.as_ref().map_or(0, enum_text);
            of + text_weight(&member.name)
        }
        ConstantValue::StringSet(texts) => texts.iter().map(|text| 1 + text_weight(text)).sum(),
        // TYPE-7: it owns the names of all the members it may come to.
        ConstantValue::Constructed { of, members, .. } => {
            let names = members.iter().map(|(name, _)| 1 + text_weight(name));
            enum_text(of) + names.sum::<usize>()
        }
        // The octets of a `bytes` are shared by its copies, and the rest
        // owns no text.
        _ => 0,
    }
}

/// [`weight`], and where `sizes` also what it leaves out: a list's size, a
/// window's bounds, a pack member's key and the length of each text and name.
/// That is how much of a type has to be stored.
fn weight_with(ty: &Type, sizes: bool, replacements: &[Replacement]) -> usize {
    if let Some(given) = replacement_of(ty, replacements) {
        return given.weight;
    }
    if let Type::Keyed(inner, _) = ty
        && let Some(given) = replacement_of(inner, replacements)
        && let Some(weight) = given.in_key
    {
        return weight;
    }
    let own = if sizes { 1 + type_text(ty) } else { 1 };
    let sum = |types: &mut dyn Iterator<Item = usize>| types.fold(own, usize::saturating_add);
    let weight = |ty: &Type| weight_with(ty, sizes, replacements);
    let size = |constant: &Constant| {
        if sizes {
            projected_constant_weight(&constant.value, sizes, replacements)
                + text_weight(&constant.text)
        } else {
            0
        }
    };
    match ty {
        Type::Named { arguments, .. } => sum(&mut arguments
            .iter()
            .map(|argument| argument_weight_with(argument, sizes, replacements))),
        Type::Tuple(elements) => sum(&mut elements.iter().map(weight)),
        Type::PackMember { key, sequence, .. } => {
            let elements = sequence.iter().flatten().map(weight);
            sum(&mut elements.chain([size(key)]))
        }
        Type::List {
            element,
            size: length,
        } => sum(&mut [weight(element), length.as_ref().map_or(0, size)].into_iter()),
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => {
            let least = minimum.as_ref().map_or(0, size);
            sum(&mut [weight(value), size(maximum), least].into_iter())
        }
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. } => sum(&mut std::iter::once(weight(inner))),
        Type::Dict {
            key: first,
            value: second,
        }
        | Type::Result {
            value: first,
            error: second,
        } => sum(&mut [weight(first), weight(second)].into_iter()),
        Type::Function(function) => sum(&mut function
            .parameters
            .iter()
            .map(|parameter| weight(parameter.ty()))
            .chain(function.result.as_ref().map(weight))),
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown
        | Type::Hole => own,
    }
}

/// How much a generic argument weighs: a type as [`weight`] has it, and
/// a constant as [`constant_weight`] has it.
pub(crate) fn argument_weight(argument: &Argument) -> usize {
    argument_weight_with(argument, false, &[])
}

/// What a parameter stands for in a count, by its weight alone.
pub(crate) struct Replacement {
    /// Where the parameter is declared.
    pub(crate) at: Location,
    /// What it weighs.
    pub(crate) weight: usize,
    /// TYPE-25.7: what it weighs together with a key's parts around it, where
    /// those stand for all the key parts that it loses outside a key.
    pub(crate) in_key: Option<usize>,
}

/// The one of `replacements` that `ty` is replaced by.
fn replacement_of<'r>(ty: &Type, replacements: &'r [Replacement]) -> Option<&'r Replacement> {
    match ty {
        Type::Parameter { at, .. } => replacements.iter().find(|given| given.at == *at),
        _ => None,
    }
}

/// GEN-10: count each parameter occurrence before copying. A replacement
/// is already resolved, so do not apply the same map inside it again.
fn replacement_weights(map: &[(Location, &Argument)]) -> Vec<Replacement> {
    map.iter()
        .map(|(at, value)| Replacement {
            at: *at,
            weight: argument_weight_with(value, true, &[]),
            in_key: None,
        })
        .collect()
}

/// Storage for one equality reading, including texts, sizes and keys.
pub(crate) fn stored_weight(argument: &Argument, map: &[(Location, &Argument)]) -> usize {
    argument_weight_with(argument, true, &replacement_weights(map))
}

/// Storage for a finite choice before placing its arguments (GEN-7d).
pub(crate) fn stored_type_weight(ty: &Type, map: &[(Location, &Argument)]) -> usize {
    weight_with(ty, true, &replacement_weights(map))
}

/// [`argument_weight`], with `sizes` as [`weight_with`] has it.
fn argument_weight_with(argument: &Argument, sizes: bool, replacements: &[Replacement]) -> usize {
    match argument {
        Argument::Type(ty) => weight_with(ty, sizes, replacements),
        Argument::Constant(constant) => {
            let own = projected_constant_weight(&constant.value, sizes, replacements);
            if sizes {
                own + text_weight(&constant.text)
            } else {
                own
            }
        }
        Argument::NoResult => 1,
    }
}

/// TYPE-18: a constant weighs one, and also each type it holds: a type
/// value, the types a deferred query captured, and those of its parts.
pub(crate) fn constant_weight(value: &ConstantValue) -> usize {
    constant_weight_with(value, false)
}

/// [`constant_weight`], with `sizes` as [`weight_with`] has it.
fn constant_weight_with(value: &ConstantValue, sizes: bool) -> usize {
    projected_constant_weight(value, sizes, &[])
}

/// [`constant_weight_with`], where a parameter in `replacements` weighs what it
/// says.
pub(crate) fn projected_constant_weight(
    value: &ConstantValue,
    sizes: bool,
    replacements: &[Replacement],
) -> usize {
    constant_weight_by(
        value,
        sizes,
        &|ty| weight_with(ty, sizes, replacements),
        &|at| {
            let given = replacements.iter().find(|given| given.at == at);
            given.map(|given| given.weight)
        },
    )
}

/// GEN-10, GEN-13d: how much `value` weighs with `map` and `pack` in place,
/// without making it. Each part counts where it stands, before an operation on
/// it is worked out, and each type that it holds as [`least_weight`] has it.
/// The type that a pack's member stands for counts only as
/// [`substituted_weight`] has it, so the constant made is to be weighed too.
pub(crate) fn substituted_constant_weight(
    value: &ConstantValue,
    map: &[(Location, &Argument)],
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
) -> usize {
    constant_weight_in_place(value, map, pack, None)
}

/// TYPE-9, TYPE-14, TYPE-16, TYPE-25.7: the least that `ty` can weigh where it
/// is put into another type. An outer `?`, `atomic`, `delta` or key can come to
/// nothing there, as in `T?` with `i64?` for T, and so can one in `ty`. A count
/// before a type is made uses this, so that it refuses no type that fits.
fn least_weight(ty: &Type) -> usize {
    substituted_weight(ty, &[], &|_| None, None, true)
}

/// [`substituted_constant_weight`], with `single` as [`substituted_weight`]
/// has it.
fn constant_weight_in_place(
    value: &ConstantValue,
    map: &[(Location, &Argument)],
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    single: Option<(Location, usize)>,
) -> usize {
    let of_type = |ty: &Type| substituted_weight(ty, map, pack, single, true);
    constant_weight_by(value, false, &of_type, &|at| {
        let given = map.iter().find(|(declared, _)| *declared == at);
        given.map(|(_, argument)| argument_weight(argument))
    })
}

/// A constant's weight, with `sizes` as [`weight_with`] has it. `of_type`
/// weighs each type that it holds, and `given` a parameter that is replaced.
fn constant_weight_by(
    value: &ConstantValue,
    sizes: bool,
    of_type: &dyn Fn(&Type) -> usize,
    given: &dyn Fn(Location) -> Option<usize>,
) -> usize {
    if let ConstantValue::Parameter { at, .. } = value
        && let Some(cost) = given(*at)
    {
        return cost;
    }
    let own = if sizes { 1 + constant_text(value) } else { 1 };
    let constant_weight = |value: &ConstantValue| constant_weight_by(value, sizes, of_type, given);
    let sum = |parts: &mut dyn Iterator<Item = usize>| parts.fold(own, usize::saturating_add);
    match value {
        ConstantValue::Boxed(ty, value, _) => {
            sum(&mut [of_type(ty), constant_weight(value)].into_iter())
        }
        ConstantValue::Struct(ty, fields) => sum(&mut std::iter::once(of_type(ty))
            .chain(fields.iter().map(|(_, value)| constant_weight(value)))),
        ConstantValue::Type(ty) => sum(&mut std::iter::once(of_type(ty))),
        ConstantValue::InstanceTypeQuery { bindings, .. } => {
            sum(&mut bindings.iter().map(|(_, argument)| match argument {
                Argument::Type(ty) => of_type(ty),
                Argument::Constant(constant) if sizes => {
                    constant_weight(&constant.value) + text_weight(&constant.text)
                }
                Argument::Constant(constant) => constant_weight(&constant.value),
                Argument::NoResult => 1,
            }))
        }
        ConstantValue::List(parts)
        | ConstantValue::Tuple(parts)
        | ConstantValue::Set(parts, _)
        | ConstantValue::Dict(parts, _) => sum(&mut parts.iter().map(constant_weight)),
        ConstantValue::Constructed { from: part, .. }
        | ConstantValue::PackKeyMembership { key: part, .. }
        | ConstantValue::Field(part, _, _)
        | ConstantValue::Octets { read: part, .. }
        | ConstantValue::BoxRead(_, part)
        | ConstantValue::Compared(part, _)
        | ConstantValue::Unary(_, part) => sum(&mut std::iter::once(constant_weight(part))),
        ConstantValue::Binary(_, first, second)
        | ConstantValue::Entry(first, second, _)
        | ConstantValue::RangeLength(first, second) => {
            sum(&mut [constant_weight(first), constant_weight(second)].into_iter())
        }
        ConstantValue::Choice(parts) => sum(&mut parts.iter().map(constant_weight)),
        _ => own,
    }
}

/// A generic argument with what `map` gives in place: a type with its
/// parameters replaced, a constant that is a generic value parameter
/// replaced by the constant given for it, and one that holds such a
/// parameter, `N + 1` or `[N]`, worked out with it.
pub(crate) fn placed(argument: &Argument, map: &[(Location, &Argument)]) -> Argument {
    placed_with(argument, map, &|ty| substitute_within(ty, map))
}

/// GEN-7, OPS-2: `value` with the types that `map` gives in place in each
/// comparison it holds with the types of its operands: `[A] == [B]` of two `T`
/// is one of two `list<str>` where `map` has `T = str`. The values stay as they
/// are, for a reader that gives them itself and asks why one fails (ERR-9).
pub(crate) fn operand_types_placed(
    value: ConstantValue,
    map: &[(Location, &Argument)],
) -> ConstantValue {
    if !crate::constant::awaits_instance(&value) {
        return value;
    }
    let types = |descriptor: &ConstantValue| match descriptor {
        ConstantValue::Type(ty) => ConstantValue::Type(Box::new(substitute_within(ty, map))),
        other => other.clone(),
    };
    value.placed(&|_| None, &types, true)
}

/// GEN-8, GEN-10: use the caller's type projection for both type
/// arguments and type descriptors passed as constants.
pub(crate) fn placed_with(
    argument: &Argument,
    map: &[(Location, &Argument)],
    project: &dyn Fn(&Type) -> Type,
) -> Argument {
    let given = |at: Location| {
        map.iter().find_map(|(declared, given)| match given {
            Argument::Constant(given) if *declared == at => Some(given),
            _ => None,
        })
    };
    match argument {
        Argument::Type(ty) => Argument::Type(project(ty)),
        Argument::NoResult => Argument::NoResult,
        Argument::Constant(constant) => match &constant.value {
            ConstantValue::Parameter { at, .. } => given(*at)
                .map(|given| Argument::Constant(given.clone()))
                .unwrap_or_else(|| argument.clone()),
            value => Argument::Constant(Constant {
                text: constant.text.clone(),
                value: value.substituted_with_types(
                    &|at| given(at).map(|given| given.value.clone()),
                    &|descriptor| match descriptor {
                        ConstantValue::Type(ty) => ConstantValue::Type(Box::new(project(ty))),
                        _ => descriptor.clone(),
                    },
                ),
            }),
        },
    }
}

/// Replace generic parameters in `ty` with the arguments in `map`,
/// indexed by their declaration locations (GEN-2). An application that
/// could exceed the type-size bound gives `Type::Unknown`.
///
/// Each argument may stand in a type many times, and a chain of generic
/// parents that each give the next `tuple<T, T>` doubles a field's type
/// at every link. The weight is bounded before anything is built: no
/// more than the type's own, times the heaviest argument's.
pub fn substitute_within(ty: &Type, map: &[(Location, &Argument)]) -> Type {
    substitute_with_members(ty, map, &|_, _, _| None, 1)
}

/// Compose the lexical arguments of a delayed type query with this use's
/// arguments. An application can pass an expression of an outer generic.
fn specialize_query_bindings(
    at: Location,
    bindings: &[(Location, Argument)],
    map: &[(Location, &Argument)],
    project: &dyn Fn(&Type) -> Type,
    resolver: Option<&QueryResolver<'_>>,
) -> ConstantValue {
    let bindings: Vec<_> = bindings
        .iter()
        .map(|(declared, argument)| {
            let argument = match argument {
                Argument::Type(ty) => Argument::Type(project(ty)),
                argument => placed(argument, map),
            };
            (*declared, argument)
        })
        .collect();
    resolver
        .and_then(|resolve| resolve(at, &bindings))
        .map(|ty| ConstantValue::Type(Box::new(ty)))
        .unwrap_or(ConstantValue::InstanceTypeQuery { at, bindings })
}

/// A context-free substitution forwards each named argument intact.
/// Once its declaration is available, retain only the parts it uses.
fn normalize_named_keys(program: &Program, ty: &mut Type) {
    if let Type::Named {
        module,
        declaration,
        arguments,
        widths,
        ..
    } = ty
    {
        program.normalize_key_arguments(*module, *declaration, arguments, widths.as_deref());
    }
    for_each_part(ty, &mut |part| match part {
        TypePart::Type(ty) | TypePart::Key(ty) => normalize_named_keys(program, ty),
        TypePart::Constant(_) => {}
    });
}

/// True for a struct's type that is not nullable.
pub(crate) fn plain_struct(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Named {
            kind: NamedKind::Struct,
            ..
        }
    )
}

/// The constants held by their names, or that hold one, which an application
/// of `read` gives its value parameters: the place of each among `arguments`,
/// and the type of its parameter there. GEN-13: that type can name another parameter of `read`,
/// the `T` of `<T, const s: T>`, which the application gives.
pub(crate) fn named_arguments(
    read: &StructType,
    arguments: &[Argument],
    widths: Option<&[usize]>,
) -> Vec<(usize, Type)> {
    let named = |argument: &Argument| {
        matches!(argument, Argument::Constant(constant)
            if crate::constant::holds_name(&constant.value))
    };
    if !arguments.iter().any(named) {
        return Vec::new();
    }
    let given = read.single_arguments_in(arguments, widths);
    (read.generics.iter().enumerate())
        .filter_map(|(slot, generic)| {
            let GenericKind::Value(declared) = &generic.kind else {
                return None;
            };
            let place = match widths {
                Some(widths) => widths.get(..slot)?.iter().sum::<usize>(),
                None => read.taken(slot, arguments.len()).next()?,
            };
            (arguments.get(place).is_some_and(named))
                .then(|| (place, substitute_within(declared, &given)))
        })
        .collect()
}

/// UNIT-13, GEN-13, EXPR-9: folds each struct constant in one struct
/// application's `arguments` whose slot takes a struct. When `repeats` is
/// `Some`, any EXPR-9 repeats revealed by folding are recorded there and the
/// offending constant becomes [`ConstantValue::Unknown`]. When `repeats` is
/// `None`, a constant with repeats is left untouched so its entry origins
/// survive until a reporting check inspects the specialized type.
fn fold_application_fields(
    program: &Program,
    known: &HashMap<(usize, usize), (ConstantValue, usize)>,
    read: &StructType,
    arguments: &mut [Argument],
    widths: Option<&[usize]>,
    repeats: &mut Option<&mut Vec<crate::constant::Repeated>>,
) {
    for (place, slot) in named_arguments(read, arguments, widths) {
        if let Argument::Constant(constant) = &mut arguments[place]
            && crate::constant::holds_name(&constant.value)
        {
            let folded =
                crate::constant::known_struct_argument(&constant.value, &slot, program, known);
            if !folded.repeats.is_empty() {
                if let Some(out) = repeats.as_mut() {
                    out.extend(folded.repeats);
                    constant.value = ConstantValue::Unknown;
                }
            } else if let Some(fields) = folded.value {
                constant.value = fields;
            }
        }
    }
}

/// UNIT-13, GEN-13, EXPR-9: puts the fields of each struct constant in the
/// place of its name where an application in `ty` gives it to a parameter that
/// takes a struct, at any depth of the value. `known` is
/// [`Program::struct_constants`]. One that only an instance selects, by
/// `XS[N]`, is not in it and is read here.
fn give_struct_fields(
    program: &Program,
    known: &HashMap<(usize, usize), (ConstantValue, usize)>,
    ty: &mut Type,
    repeats: &mut Option<&mut Vec<crate::constant::Repeated>>,
) {
    if let Type::Named {
        module,
        declaration,
        arguments,
        widths,
        kind: NamedKind::Struct,
        ..
    } = ty
        && let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration)
    {
        fold_application_fields(program, known, read, arguments, widths.as_deref(), repeats);
    }
    for_each_part(ty, &mut |part| match part {
        TypePart::Type(ty) | TypePart::Key(ty) => give_struct_fields(program, known, ty, repeats),
        TypePart::Constant(constant) => {
            if let ConstantValue::Type(ty) = &mut constant.value {
                give_struct_fields(program, known, ty, repeats);
            }
        }
    });
}

/// Shared implementation of [`Specialization::normalize_keys`] and
/// [`Specialization::normalize_keys_with_repeats`].
fn normalize_keys_in(
    program: &Program,
    mut ty: Type,
    mut repeats: Option<&mut Vec<crate::constant::Repeated>>,
) -> Type {
    if ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false) {
        normalize_named_keys(program, &mut ty);
    }
    if let Some(known) = &program.struct_constants {
        give_struct_fields(program, known, &mut ty, &mut repeats);
    }
    ty
}

/// Puts what `rewrite` gives in the place of each constant in `ty`, at any
/// depth. `None` leaves a constant as it is.
fn rewrite_constants(ty: &mut Type, rewrite: &dyn Fn(&ConstantValue) -> Option<ConstantValue>) {
    for_each_part(ty, &mut |part| match part {
        TypePart::Type(ty) | TypePart::Key(ty) => rewrite_constants(ty, rewrite),
        TypePart::Constant(constant) => {
            if let Some(value) = rewrite(&constant.value) {
                constant.value = value;
            }
        }
    });
}

/// A type or constant with arguments in the place of parameters.
#[ext(Specialization)]
impl Program {
    /// Specialize a declared type, including cold queries whose overload is
    /// chosen by a concrete generic application (TYPE-18).
    pub(crate) fn specialize_type(&self, ty: &Type, map: &[(Location, &Argument)]) -> Type {
        self.resolve_instance_type(substitute_within(ty, map))
    }

    pub(crate) fn resolve_instance_type(&self, ty: Type) -> Type {
        let mut ty = self.resolve_query_types(ty, &|at, args| self.instance_query_type(at, args));
        if ty.any_part(&|_| false, &|constant| {
            crate::type_facts::contains_query(&constant.value, &|part| {
                matches!(part, ConstantValue::Bool(_))
            })
        }) {
            self.fold_entries(&mut ty);
        }
        if ty.any_part(&|_| false, &|constant| {
            crate::constant::awaits_instance(&constant.value)
        }) {
            self.settle_comparisons(&mut ty);
        }
        self.normalize_keys(ty)
    }

    /// TYPE-25.8: a struct whose parameter stands in no key is one with the
    /// key's parts and without them. Each application in `ty` keeps only the
    /// parts that its declaration uses.
    ///
    /// UNIT-13: so is one that takes a struct constant by its name and by its
    /// fields, once the slot is known to be a struct's.
    pub(crate) fn normalize_keys(&self, ty: Type) -> Type {
        normalize_keys_in(self, ty, None)
    }

    /// [`Self::normalize_keys`], also collecting in `repeats` any EXPR-9
    /// duplicate members or keys revealed when specialization resolves a
    /// dependent struct slot.
    pub(crate) fn normalize_keys_with_repeats(
        &self,
        ty: Type,
        repeats: &mut Vec<crate::constant::Repeated>,
    ) -> Type {
        normalize_keys_in(self, ty, Some(repeats))
    }

    /// EXPR-9: collects any duplicate set members or dictionary keys revealed
    /// by folding struct constants in one struct application's `arguments`.
    pub(crate) fn application_struct_repeats(
        &self,
        struct_: (usize, usize),
        arguments: &[Argument],
        widths: Option<&[usize]>,
        repeats: &mut Vec<crate::constant::Repeated>,
    ) {
        let Some(known) = &self.struct_constants else {
            return;
        };
        if !arguments.iter().any(|argument| {
            matches!(argument, Argument::Constant(constant)
                if crate::constant::holds_name(&constant.value))
        }) {
            return;
        }
        let Some(Detail::Struct(read)) = self.modules[struct_.0].details.get(struct_.1) else {
            return;
        };
        let mut scratch = arguments.to_vec();
        fold_application_fields(self, known, read, &mut scratch, widths, &mut Some(repeats));
    }

    /// GEN-17, UNIT-13: read each constant's entry in `ty` whose boolean
    /// key a pack has supplied.
    pub(crate) fn fold_entries(&self, ty: &mut Type) {
        rewrite_constants(ty, &|value| {
            crate::constant::fold_projected_entries(value, self)
        });
    }

    /// GEN-5, OPS-12: compare the scalars and collections in each constant of
    /// `ty` whose parameters an instance has supplied, by the candidate selected.
    pub(crate) fn settle_comparisons(&self, ty: &mut Type) {
        rewrite_constants(ty, &|value| crate::constant::settled_in_type(value, self));
    }

    pub(crate) fn resolve_query_types(&self, ty: Type, resolve: &QueryResolver<'_>) -> Type {
        // TYPE-18: the first dependent query can occur in a body, after
        // the declaration pass has finished looking for layout queries.
        if crate::constant::type_has_instance_query(&ty) {
            substitute(&ty, &[], &|_, _, _, _| None, &|_| None, None, Some(resolve))
        } else {
            ty
        }
    }

    /// Place the call's arguments in an entire generic constant. Both value
    /// parameters and type descriptors can occur inside aggregate elements.
    pub(crate) fn specialize_constant(
        &self,
        select: Option<crate::constant::CompareConstants>,
        constants: &crate::constant::Constants,
        value: &ConstantValue,
        map: &[(Location, &Argument)],
    ) -> ConstantValue {
        let placed = self.project_constant(value, map, &|descriptor| {
            self.specialize_query(descriptor, map)
        });
        crate::constant::fold_instance_operation(placed, self, constants, select)
    }

    /// GEN-5k, TYPE-18: put the arguments in both the value and its
    /// payload types, using the caller's resolver for type queries.
    pub(crate) fn project_constant(
        &self,
        value: &ConstantValue,
        map: &[(Location, &Argument)],
        descriptor: &dyn Fn(&ConstantValue) -> ConstantValue,
    ) -> ConstantValue {
        value.substituted_with_types(
            &|at| {
                map.iter().find_map(|(own, given)| match given {
                    Argument::Constant(given) if *own == at => Some(given.value.clone()),
                    _ => None,
                })
            },
            descriptor,
        )
    }

    /// Specialize a type-valued generic argument in its lexical environment.
    pub(crate) fn specialize_query(
        &self,
        value: &ConstantValue,
        map: &[(Location, &Argument)],
    ) -> ConstantValue {
        self.project_query(value, map, &|at, args| self.instance_query_type(at, args))
    }

    pub(crate) fn project_query(
        &self,
        value: &ConstantValue,
        map: &[(Location, &Argument)],
        resolve: &QueryResolver<'_>,
    ) -> ConstantValue {
        let project = |ty: &Type| self.resolve_query_types(substitute_within(ty, map), resolve);
        match value {
            ConstantValue::Type(ty) => ConstantValue::Type(Box::new(project(ty))),
            ConstantValue::InstanceTypeQuery { at, bindings } => {
                specialize_query_bindings(*at, bindings, map, &project, Some(resolve))
            }
            _ => value.clone(),
        }
    }
}

/// Apply a result-only generic binding (GEN-1). A remaining result type
/// is still specialized by the caller, including any pack members.
pub(crate) fn bind_result<'a>(
    result: Option<&'a Type>,
    map: &[(Location, &Argument)],
) -> Option<&'a Type> {
    result.filter(|ty| match ty {
        Type::Parameter { at, .. } => !map
            .iter()
            .any(|(parameter, argument)| parameter == at && matches!(argument, Argument::NoResult)),
        _ => true,
    })
}

/// Specialize a type that can also name the member of a known pack (GEN-17).
/// `pack_weight` bounds the weight of any type supplied by the member lookup.
pub(crate) fn substitute_with_members(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack_weight: usize,
) -> Type {
    substitute_with_packs(ty, map, member, &|_| None, pack_weight)
}

/// GEN-13: the weight of the heaviest argument `ty` can take. An argument
/// for a parameter it does not name stands nowhere in it, so is not charged.
/// No result weighs the least any argument does, so is not looked for
/// (TYPE-18: a query's replay markers are such bindings, #1895).
fn heaviest_substituted(ty: &Type, map: &[(Location, &Argument)]) -> usize {
    map.iter()
        .filter(|(_, argument)| {
            // Every binding visited is counted, looked for or not, so a
            // test sees a map that carries more than the generics.
            #[cfg(test)]
            MENTION_SCANS.set(MENTION_SCANS.get() + 1);
            !matches!(argument, Argument::NoResult)
        })
        .filter(|(at, _)| mentions(ty, &[*at]))
        .map(|(_, argument)| argument_weight(argument))
        .max()
        .unwrap_or(1)
}

#[cfg(test)]
thread_local! {
    /// Bindings [`heaviest_substituted`] visits for a type.
    pub(crate) static MENTION_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// GEN-10 and GEN-17: specialize member types and expand type packs in
/// a tuple's element sequence. A scalar type parameter remains one element.
pub(crate) fn substitute_with_packs(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    pack_weight: usize,
) -> Type {
    let heaviest = heaviest_substituted(ty, map);
    if weight(ty).saturating_mul(heaviest.max(pack_weight)) > WEIGHT
        || substituted_weight(ty, map, pack, None, false) > WEIGHT
    {
        note_size_failure();
        return Type::Unknown;
    }
    // GEN-10d: a struct's arguments take a pack as a tuple's elements do.
    substitute(
        ty,
        map,
        &|at, name, key, _| member(at, name, key),
        pack,
        None,
        None,
    )
}

/// TYPE-18: project stored field types, including forwarded generic type
/// arguments. Ordinary projection callers retain their existing mode.
/// None means the existing type-size bound would be exceeded.
pub(crate) fn substitute_storage(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    pack_weight: usize,
) -> Option<Type> {
    substitute_storage_members(
        ty,
        map,
        &|at, name, key, _| member(at, name, key),
        pack,
        pack_weight,
    )
}

/// [`substitute_storage`] with `by_position` forwarded to `member`, so tuple
/// positions stay positional even when the pack also has named arguments.
pub(crate) fn substitute_storage_members(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMemberPositioned<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    pack_weight: usize,
) -> Option<Type> {
    let heaviest = heaviest_substituted(ty, map);
    let within = weight(ty).saturating_mul(heaviest.max(pack_weight)) <= WEIGHT
        && substituted_weight(ty, map, pack, None, false) <= WEIGHT;
    if !within {
        note_size_failure();
    }
    within.then(|| substitute(ty, map, member, pack, None, None))
}

thread_local! {
    /// How many substitutions have been refused for weight on this thread
    /// ([`size_failures`]).
    static SIZE_FAILURES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Counts a substitution refused for weight: it gives an unknown type,
/// and what is told with it is not told (GEN-13d).
pub(crate) fn note_size_failure() {
    SIZE_FAILURES.with(|count| count.set(count.get().wrapping_add(1)));
}

/// How many substitutions have been refused for weight on this thread,
/// so far: a count taken before and after a piece of work says whether
/// it met the bound, and so did not tell what it was asked (GEN-13d).
pub(crate) fn size_failures() -> u64 {
    SIZE_FAILURES.with(std::cell::Cell::get)
}

/// GEN-10, GEN-30: how much `ty` weighs with `map` and `pack` in place, as
/// [`weight`] counts the type [`substitute`] would make, without making
/// it. An expansion is counted once for each type of its pack, so that
/// `tuple<...tuple<As, ...Bs>>` counts every `Bs` once for each `As`.
/// `single` is a pack written for one of its types, with that type's
/// weight. The count stops a little past [`WEIGHT`], so that a type far
/// past the bound costs no more to weigh than one at it. With `least` it
/// is no more than what is made weighs: a wrapper that can come to nothing when
/// the type is formed again counts nothing ([`least_weight`]). The arguments
/// then count in the constants of `ty` too, which a caller without it bounds by
/// the heaviest argument.
fn substituted_weight(
    ty: &Type,
    map: &[(Location, &Argument)],
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    single: Option<(Location, usize)>,
    least: bool,
) -> usize {
    let own = |ty: &Type| substituted_weight(ty, map, pack, single, least);
    let weight = |ty: &Type| if least { least_weight(ty) } else { weight(ty) };
    // Each sum stops once it is past the bound.
    let sum = |parts: &mut dyn Iterator<Item = usize>| {
        let mut total = 1usize;
        for part in parts {
            total = total.saturating_add(part);
            if total > WEIGHT {
                break;
            }
        }
        total
    };
    // What an element of a tuple or an argument of a struct weighs: the
    // types a pack spreads there, or the one type.
    let spread = |element: &Type| -> usize {
        let spread_of = |at: Location, each: &dyn Fn(&Type) -> usize| {
            pack(at).map(|types| sum(&mut types.iter().map(each)).saturating_sub(1))
        };
        let spread = match element {
            Type::Parameter { at, .. } if single.is_none_or(|(one, _)| one != *at) => {
                spread_of(*at, &weight)
            }
            Type::Expansion { pack: at, pattern } => spread_of(*at, &|each: &Type| {
                substituted_weight(pattern, map, pack, Some((*at, weight(each))), least)
            }),
            _ => None,
        };
        spread.unwrap_or_else(|| own(element))
    };
    match ty {
        Type::Parameter { at, .. } => match single {
            Some((one, each)) if one == *at => each,
            _ => map
                .iter()
                .find(|(declared, _)| declared == at)
                .map_or(1, |(_, argument)| match argument {
                    Argument::Type(ty) => weight(ty),
                    // GEN-1: a function type then has no result.
                    Argument::NoResult if least => 0,
                    other => argument_weight(other),
                }),
        },
        Type::Named { arguments, .. } => {
            sum(&mut arguments.iter().map(|argument| match argument {
                Argument::Type(ty) => spread(ty),
                Argument::Constant(constant) if least => {
                    constant_weight_in_place(&constant.value, map, pack, single)
                }
                other => argument_weight(other),
            }))
        }
        Type::Tuple(elements)
        | Type::PackMember {
            sequence: Some(elements),
            ..
        } => sum(&mut elements.iter().map(spread)),
        // TYPE-9, TYPE-14, TYPE-16, TYPE-25.7: each of these can come to what
        // it holds, or to less of it.
        Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
        | Type::RollingWindow { value: inner, .. }
            if least =>
        {
            own(inner)
        }
        Type::List { element, .. } => sum(&mut std::iter::once(own(element))),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. }
        | Type::RollingWindow { value: inner, .. } => sum(&mut std::iter::once(own(inner))),
        Type::Dict {
            key: first,
            value: second,
        }
        | Type::Result {
            value: first,
            error: second,
        } => sum(&mut [own(first), own(second)].into_iter()),
        Type::Function(function) => sum(&mut function
            .parameters
            .iter()
            .map(|parameter| own(parameter.ty()))
            .chain(function.result.as_ref().map(own))),
        // GEN-17: `Ts[key]` written in an expansion's pattern weighs as
        // the member it projects, at each type of the expansion. A key not
        // yet known is charged the heaviest member. Elsewhere the member is
        // charged by the caller's bound.
        Type::PackMember { pack: at, key, .. } if single.is_some() => {
            pack(*at).map_or(1, |types| {
                let position = match &key.value {
                    ConstantValue::Parameter { at, .. } => map
                        .iter()
                        .find(|(declared, _)| declared == at)
                        .and_then(|(_, argument)| match argument {
                            Argument::Constant(constant) => Some(&constant.value),
                            _ => None,
                        }),
                    value => Some(value),
                }
                .and_then(|value| match value {
                    ConstantValue::Int(position) => usize::try_from(*position).ok(),
                    _ => None,
                });
                match position {
                    Some(position) => types.get(position).map_or(1, weight),
                    // It stays as written, or the caller finds its key.
                    None if least => 1,
                    None => types.iter().map(weight).max().unwrap_or(1),
                }
            })
        }
        Type::TypeValue
        | Type::Scalar(_)
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown
        | Type::Hole => 1,
    }
}

/// The most bytes a `str` worked out from equalities may hold. Each of
/// `a == "x" && b == a + a && c == b + b && ...` doubles the next, so a
/// longer one stays the expression it is.
const WORKED_OUT_TEXT: usize = 1024;

/// GEN-7: whether a computed text should stay an expression in a reading.
pub(crate) fn long_text(value: &ConstantValue) -> bool {
    matches!(value, ConstantValue::Str(text) if text.len() > WORKED_OUT_TEXT)
}

/// The equalities of a `requires` while they are read, for
/// [`EqualConstants`]. Each name of a module constant reads a copy of its
/// value, so a short condition could ask for any number of long copies.
/// A long value is held once here, and what the values weigh beyond the
/// source that writes them has one limit, that of a type (GEN-10).
pub(crate) struct Equalities {
    /// Each equality, with the heavier side second.
    pairs: Vec<(ConstantValue, ConstantValue)>,
    /// Which of `pairs` have a long second side.
    long: Vec<usize>,
    /// The weight that may still be held beyond the source.
    room: usize,
}

impl Equalities {
    /// The most a side weighs that is not looked up among the earlier ones:
    /// a text of about a thousand bytes.
    const SHORT: usize = WORKED_OUT_TEXT / TEXT_UNIT;

    /// No equality yet.
    pub(crate) fn new() -> Self {
        Self {
            pairs: Vec::new(),
            long: Vec::new(),
            room: WEIGHT,
        }
    }

    /// Adds that `one` and `other` are one constant, which `written` bytes of
    /// source say. A long side that an earlier equality holds is not kept
    /// again: after `s == big`, `t == big` is kept as `t == s`, and another
    /// `s == big` not at all. An equality past the limit is left out, and so
    /// says nothing.
    pub(crate) fn add(&mut self, one: ConstantValue, other: ConstantValue, written: usize) {
        let stored = |side: &ConstantValue| constant_weight_with(side, true);
        let (one, other) = (self.shared(one), self.shared(other));
        if known_same(&one, &other) {
            return;
        }
        let (first, second) = (stored(&one), stored(&other));
        let grown = first.saturating_add(second).saturating_sub(written);
        if charge(&mut self.room, grown).is_err() {
            return;
        }
        if first.max(second) > Self::SHORT {
            self.long.push(self.pairs.len());
        }
        if first <= second {
            self.pairs.push((one, other));
        } else {
            self.pairs.push((other, one));
        }
    }

    /// `side`, or where it is long and an earlier equality has it as its
    /// heavier side, the other side of that one.
    fn shared(&self, side: ConstantValue) -> ConstantValue {
        if constant_weight_with(&side, true) <= Self::SHORT {
            return side;
        }
        let mut long = self.long.iter().map(|index| &self.pairs[*index]);
        match long.find(|(_, heavier)| known_same(heavier, &side)) {
            Some((lighter, _)) => lighter.clone(),
            None => side,
        }
    }

    /// GEN-7d: the bounded pairs before simplification, so that type
    /// equality classes can also join parameters with their written values.
    pub(crate) fn into_pairs(self) -> Vec<(ConstantValue, ConstantValue)> {
        self.pairs
    }

    /// What follows from all that were added.
    pub(crate) fn follow(self) -> EqualConstants {
        EqualConstants::new(self.pairs)
    }
}

/// The constants that the `requires` of a declaration says are the same, for
/// the reading of its body (GEN-7, D1): `n` and `m + 1` under
/// `requires n == m + 1`.
///
/// Each rule puts the simpler of two equal constants in the place of the
/// other, `n` for `m + 1` and `3` for `n`, wherever it stands in a larger one.
/// No rule applies to another's sides, so two constants that follow from the
/// equalities to be one come to the same, in whatever order those are
/// written, and none comes to a larger one. Only a rule that would grow past
/// what all of them may (GEN-10) keeps a side as it is written: `xs[i] == 1`
/// beside a long `xs`. It still applies to an `xs[i]` written so.
#[derive(Clone, Debug, Default)]
pub(crate) struct EqualConstants {
    /// Each constant with the simpler one that takes its place.
    rules: Vec<(ConstantValue, ConstantValue)>,
}

/// Whether two constants are known to be one.
fn known_same(one: &ConstantValue, other: &ConstantValue) -> bool {
    one.same(other) == Some(true)
}

impl PartialEq for EqualConstants {
    fn eq(&self, other: &Self) -> bool {
        self.rules.len() == other.rules.len()
            && self
                .rules
                .iter()
                .zip(&other.rules)
                .all(|(one, other)| known_same(&one.0, &other.0) && known_same(&one.1, &other.1))
    }
}

impl EqualConstants {
    /// What follows from `equalities`, each of two constants that are one.
    /// An equality of two known constants that differ says nothing: no call
    /// meets such a `requires`.
    fn new(equalities: Vec<(ConstantValue, ConstantValue)>) -> Self {
        let mut rules: Vec<(ConstantValue, ConstantValue)> = Vec::new();
        let mut pending = equalities;
        // One room for all: each `xs[i + 1] == 1`, `xs[i + 2] == 1`, ...
        // holds the whole of `xs` once that is known.
        let mut room = WEIGHT;
        while let Some((one, other)) = pending.pop() {
            let (one, _) = simplest_side(one, Rules::written(&rules), &mut room);
            let (other, _) = simplest_side(other, Rules::written(&rules), &mut room);
            if known_same(&one, &other) {
                continue;
            }
            let (from, to) = if simplicity(&one) > simplicity(&other) {
                (one, other)
            } else {
                (other, one)
            };
            if from.key().is_some() || !known_same(&from, &from) {
                continue;
            }
            // An earlier rule that this one applies to is read again. Each
            // reading makes a side simpler, so this ends.
            let rule = [(from, to)];
            for (from, to) in std::mem::take(&mut rules) {
                let (from, one) = simplest_side(from, Rules::written(&rule), &mut room);
                let (to, other) = simplest_side(to, Rules::written(&rule), &mut room);
                if one || other {
                    pending.push((from, to));
                } else {
                    rules.push((from, to));
                }
            }
            rules.extend(rule);
        }
        Self { rules }
    }

    /// `ty` with the simplest equal constant in the place of each in it, or
    /// `None` where each is that already, or where the result would weigh
    /// more than a type may (GEN-10). `ty` then stays as it is written, and
    /// is never an unknown type, which would fit any other (GEN-13d).
    pub(crate) fn placed_in(&self, ty: &Type) -> Option<Type> {
        if self.rules.is_empty() {
            return None;
        }
        let mut room = WEIGHT;
        placed_type(ty, Rules::written(&self.rules), &mut room)
            .ok()
            .flatten()
    }

    /// `ty` once no rule applies to it any more: what a rule places can be
    /// one side of another. It is an error where the result would weigh more
    /// than a type may (GEN-10), which [`EqualConstants::placed_in`] does not
    /// tell from no rule. UNIT-13: unlike there, the fields of a struct
    /// constant are read too.
    pub(crate) fn settled(&self, ty: Type) -> Result<Type, TooHeavy> {
        self.settled_by(ty, placed_type)
    }

    /// [`EqualConstants::settled`] of a constant by itself, all of which
    /// counts for its weight (GEN-13d).
    pub(crate) fn settled_constant(&self, value: ConstantValue) -> Result<ConstantValue, TooHeavy> {
        self.settled_by(value, simplest_within)
    }

    /// `whole` after as many readings by `place` as change it.
    fn settled_by<T>(
        &self,
        mut whole: T,
        place: impl Fn(&T, Rules<'_>, &mut usize) -> Result<Option<T>, TooHeavy>,
    ) -> Result<T, TooHeavy> {
        /// The readings that are given beside one for each rule.
        const READINGS: usize = 16;
        if self.rules.is_empty() {
            return Ok(whole);
        }
        let rules = Rules {
            pairs: &self.rules,
            in_structs: true,
        };
        // Each placing makes a constant simpler, but for one in a struct: no
        // rule is read there when they are made, so one can bring its own
        // other side again, and would grow the whole without end.
        for _ in 0..READINGS + self.rules.len() {
            let mut room = WEIGHT;
            match place(&whole, rules, &mut room)? {
                Some(placed) => whole = placed,
                None => return Ok(whole),
            }
        }
        Err(TooHeavy)
    }
}

/// The rules of [`EqualConstants`] as one reading applies them.
#[derive(Clone, Copy)]
struct Rules<'r> {
    /// Each constant with the simpler one that takes its place.
    pairs: &'r [(ConstantValue, ConstantValue)],
    /// Whether the fields of a struct constant are read too (UNIT-13). The
    /// callers of [`EqualConstants::placed_in`] have them as they are written.
    in_structs: bool,
}

impl<'r> Rules<'r> {
    /// `pairs`, with a struct constant left as it is written.
    fn written(pairs: &'r [(ConstantValue, ConstantValue)]) -> Self {
        Self {
            pairs,
            in_structs: false,
        }
    }
}

/// Orders constants by which stands for an equal one: a known one, then a
/// lone parameter, then the shorter expression. The text settles the rest, so
/// two that differ are never equal in this order. A constant is simpler with
/// a simpler one in the place of a part of it, so placing always ends.
fn simplicity(value: &ConstantValue) -> (usize, String) {
    fn length(value: &ConstantValue) -> usize {
        if value.key().is_some() {
            return 1;
        }
        match value {
            ConstantValue::BoxRead(_, part)
            | ConstantValue::Compared(part, _)
            | ConstantValue::Unary(_, part)
            | ConstantValue::Field(part, _, _)
            | ConstantValue::PackKeyMembership { key: part, .. }
            | ConstantValue::Constructed { from: part, .. } => 2 + length(part),
            ConstantValue::Choice(parts) => 2 + parts.iter().map(length).sum::<usize>(),
            ConstantValue::Binary(_, first, second)
            | ConstantValue::Entry(first, second, _)
            | ConstantValue::RangeLength(first, second) => 2 + length(first) + length(second),
            ConstantValue::List(parts)
            | ConstantValue::Tuple(parts)
            | ConstantValue::Set(parts, _)
            | ConstantValue::Dict(parts, _) => 1 + parts.iter().map(length).sum::<usize>(),
            ConstantValue::Boxed(ty, value, _) => 2 + length_within(ty) + length(value),
            ConstantValue::Type(ty) => 2 + length_within(ty),
            ConstantValue::InstanceTypeQuery { bindings, .. } => {
                let of = |(_, argument): &(Location, Argument)| match argument {
                    Argument::Type(ty) => length_within(ty),
                    Argument::Constant(constant) => length(&constant.value),
                    Argument::NoResult => 0,
                };
                2 + bindings.iter().map(of).sum::<usize>()
            }
            _ => 2,
        }
    }
    /// The lengths of the constants in `ty`.
    fn length_within(ty: &Type) -> usize {
        let sum = std::cell::Cell::new(0);
        // `any_part` asks of every constant while the answer is `false`.
        ty.any_part(&|_| false, &|constant| {
            sum.set(sum.get() + length(&constant.value));
            false
        });
        sum.get()
    }
    (length(value), format!("{value:?}"))
}

/// The simpler constant that one of `rules` puts in the place of `value`.
fn equal_to<'r>(value: &ConstantValue, rules: Rules<'r>) -> Option<&'r ConstantValue> {
    let rule = rules.pairs.iter().find(|(from, _)| known_same(from, value));
    rule.map(|(_, to)| to)
}

/// What equal constants would make weighs more than a type may (GEN-10).
#[derive(Debug)]
pub(crate) struct TooHeavy;

/// Takes `weight` from `room`, the weight that may still be made.
fn charge(room: &mut usize, weight: usize) -> Result<(), TooHeavy> {
    *room = room.checked_sub(weight).ok_or(TooHeavy)?;
    Ok(())
}

/// What the sizes, keys and texts in `ty` weigh, which [`weight`] leaves out.
fn size_weight(ty: &Type) -> usize {
    weight_with(ty, true, &[]).saturating_sub(weight(ty))
}

/// A side of an equality as its [`simplest`], and whether that is another
/// constant than `side`. It stays as it is where it would grow by more than
/// is left in `room`, which all the equalities share.
fn simplest_side(side: ConstantValue, rules: Rules<'_>, room: &mut usize) -> (ConstantValue, bool) {
    let stored = |value: &ConstantValue| constant_weight_with(value, true);
    let Some(placed) = simplest(&side, rules) else {
        return (side, false);
    };
    let grown = stored(&placed).saturating_sub(stored(&side));
    if charge(room, grown).is_err() {
        return (side, false);
    }
    (placed, true)
}

/// What `placed` costs in the place of `written`: its weight, and what its
/// texts and the sizes and keys of the types it holds grew by.
fn placed_cost(placed: &ConstantValue, written: &ConstantValue) -> usize {
    let sizes = |value: &ConstantValue| {
        constant_weight_with(value, true).saturating_sub(constant_weight(value))
    };
    let grown = sizes(placed).saturating_sub(sizes(written));
    constant_weight(placed).saturating_add(grown)
}

/// `value` with each constant in it, the innermost first, replaced as `rules`
/// say, and what an operation then comes to worked out. `None` where no rule
/// applies, or where the result would weigh too much: `value` then stays as
/// it is written.
fn simplest(value: &ConstantValue, rules: Rules<'_>) -> Option<ConstantValue> {
    let mut room = WEIGHT;
    simplest_within(value, rules, &mut room).ok().flatten()
}

/// [`simplest`] as a part of something larger. What it comes to is charged to
/// `room`, also where no rule applies, and a rule's constant before it is
/// copied: `[xs, xs, ...]` holds the value of `xs` as often as it names it.
/// What is made on the way has a room of its own, so that `xs[0]` costs its
/// entry alone, whatever stands beside it.
fn simplest_within(
    value: &ConstantValue,
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<Option<ConstantValue>, TooHeavy> {
    let mut placed = None;
    let mut equal = equal_to(value, rules);
    if equal.is_none() {
        let mut own_room = WEIGHT;
        placed = with_simplest_parts(value, rules, &mut own_room)?;
        equal = placed.as_ref().and_then(|placed| equal_to(placed, rules));
    }
    if let Some(to) = equal {
        charge(room, placed_cost(to, value))?;
        return Ok(Some(to.clone()));
    }
    charge(room, placed_cost(placed.as_ref().unwrap_or(value), value))?;
    Ok(placed)
}

/// The [`simplest`] operand in the place of `value`, and whether a rule
/// applied. A rule's constant is not copied: an operation may need one entry
/// of a long list.
fn simplest_operand<'v>(
    value: &'v ConstantValue,
    rules: Rules<'v>,
    room: &mut usize,
) -> Result<(Cow<'v, ConstantValue>, bool), TooHeavy> {
    if let Some(to) = equal_to(value, rules) {
        return Ok((Cow::Borrowed(to), true));
    }
    Ok(match simplest_within(value, rules, room)? {
        Some(placed) => (Cow::Owned(placed), true),
        None => (Cow::Borrowed(value), false),
    })
}

/// The two operands of an operation, each the [`simplest_operand`]. `None`
/// where no rule applies to either.
fn simplest_pair<'v>(
    first: &'v ConstantValue,
    second: &'v ConstantValue,
    rules: Rules<'v>,
    room: &mut usize,
) -> Result<Option<[Cow<'v, ConstantValue>; 2]>, TooHeavy> {
    let (first, one) = simplest_operand(first, rules, room)?;
    let (second, other) = simplest_operand(second, rules, room)?;
    Ok((one || other).then_some([first, second]))
}

/// `values`, each the [`simplest`]. `None` where no rule applies to any.
fn simplest_each(
    values: &[ConstantValue],
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<Option<Vec<ConstantValue>>, TooHeavy> {
    let mut placed: Option<Vec<ConstantValue>> = None;
    for (index, value) in values.iter().enumerate() {
        let part = simplest_within(value, rules, room)?;
        if part.is_some() && placed.is_none() {
            placed = Some(values[..index].to_vec());
        }
        if let Some(placed) = &mut placed {
            placed.push(part.unwrap_or_else(|| value.clone()));
        }
    }
    Ok(placed)
}

/// [`with_simplest_parts`] of an operation with two operands. `None` for any
/// other value too.
fn simplest_binary(
    value: &ConstantValue,
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<Option<ConstantValue>, TooHeavy> {
    let ConstantValue::Binary(operator, left, right) = value else {
        return Ok(None);
    };
    // TYPE-8, OPS-2: work with the operands without their marks, and mark a
    // comparison that is still deferred again.
    let required = value.required_boxes();
    let (left, right) = required.unwrap_or((&**left, &**right));
    let Some([left, right]) = simplest_pair(left, right, rules, room)? else {
        return Ok(None);
    };
    let folded = match folded_within_bound(*operator, &left, &right) {
        ConstantValue::Unevaluated | ConstantValue::Unknown => ConstantValue::Binary(
            *operator,
            Box::new(left.into_owned()),
            Box::new(right.into_owned()),
        ),
        folded => folded,
    };
    Ok(Some(match required {
        Some(_) => folded.with_required_boxes(),
        None => folded,
    }))
}

/// GEN-3, CTRL-10: an equality can decide the guard. Only the
/// chosen arm then contributes to the constant.
fn simplest_choice(
    parts: &[ConstantValue; 3],
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<Option<ConstantValue>, TooHeavy> {
    let [guard, yes, no] = parts;
    let (guard, changed) = simplest_operand(guard, rules, room)?;
    Ok(if let ConstantValue::Bool(taken) = *guard {
        let arm = if taken { yes } else { no };
        Some(simplest_operand(arm, rules, room)?.0.into_owned())
    } else {
        let (yes, y) = simplest_operand(yes, rules, room)?;
        let (no, n) = simplest_operand(no, rules, room)?;
        (changed || y || n).then(|| {
            ConstantValue::Choice(Box::new([
                guard.into_owned(),
                yes.into_owned(),
                no.into_owned(),
            ]))
        })
    })
}

/// `value` with each of its parts the [`simplest`], and worked out where it
/// can be. An operation whose evaluation fails stays as it is written. `None`
/// where no rule applies to a part. The parts are charged to `room`.
fn with_simplest_parts(
    value: &ConstantValue,
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<Option<ConstantValue>, TooHeavy> {
    fn failed(folded: &ConstantValue) -> bool {
        matches!(folded, ConstantValue::Unevaluated | ConstantValue::Unknown)
    }
    let boxed = |operand: Cow<'_, ConstantValue>| Box::new(operand.into_owned());
    Ok(match value {
        ConstantValue::BoxRead(required, value) => simplest_within(value, rules, room)?
            .map(|value| crate::constant_values::box_read(*required, value)),
        ConstantValue::Compared(operand, tests) => {
            simplest_within(operand, rules, room)?.map(|operand| operand.compared_operand(*tests))
        }
        ConstantValue::Unary(operator, operand) => {
            let (operand, true) = simplest_operand(operand, rules, room)? else {
                return Ok(None);
            };
            let folded = negated_or_not(*operator, &operand);
            Some(if failed(&folded) {
                ConstantValue::Unary(*operator, boxed(operand))
            } else {
                folded
            })
        }
        ConstantValue::Binary(..) => simplest_binary(value, rules, room)?,
        ConstantValue::Choice(parts) => simplest_choice(parts, rules, room)?,
        ConstantValue::Entry(of, key, projection) => {
            let Some([of, key]) = simplest_pair(of, key, rules, room)? else {
                return Ok(None);
            };
            let folded = ConstantValue::entry_of(&of, &key, projection.clone());
            Some(if failed(&folded) {
                ConstantValue::Entry(boxed(of), boxed(key), projection.clone())
            } else {
                folded
            })
        }
        ConstantValue::RangeLength(lower, upper) => {
            let Some([lower, upper]) = simplest_pair(lower, upper, rules, room)? else {
                return Ok(None);
            };
            let folded = ConstantValue::range_length((*lower).clone(), (*upper).clone());
            Some(if failed(&folded) {
                ConstantValue::RangeLength(boxed(lower), boxed(upper))
            } else {
                folded
            })
        }
        ConstantValue::PackKeyMembership {
            pack,
            key,
            sequence,
        } => simplest_within(key, rules, room)?.map(|key| match sequence {
            Some(positions) => ConstantValue::in_positions(*pack, key, (**positions).clone()),
            None => ConstantValue::PackKeyMembership {
                pack: *pack,
                key: Box::new(key),
                sequence: None,
            },
        }),
        ConstantValue::Field(of, name, projection) => {
            let of = simplest_within(of, rules, room)?;
            of.map(|of| ConstantValue::Field(Box::new(of), name.clone(), projection.clone()))
        }
        ConstantValue::Constructed { of, members, from } => {
            let Some(from) = simplest_within(from, rules, room)? else {
                return Ok(None);
            };
            let known = from.key().is_some();
            let written = ConstantValue::Constructed {
                of: of.clone(),
                members: members.clone(),
                from: Box::new(from),
            };
            if !known {
                return Ok(Some(written));
            }
            // TYPE-7: the member that a known number or name says.
            let folded = written.substituted(&|_| None);
            Some(if failed(&folded) { written } else { folded })
        }
        ConstantValue::List(values) => {
            let values = simplest_each(values, rules, room)?;
            values.map(ConstantValue::List)
        }
        ConstantValue::Tuple(values) => {
            let values = simplest_each(values, rules, room)?;
            values.map(ConstantValue::Tuple)
        }
        ConstantValue::Boxed(ty, value, lifted) => {
            let new_ty = placed_type(ty, rules, room)?;
            let new_value = simplest_within(value, rules, room)?;
            (new_ty.is_some() || new_value.is_some()).then(|| {
                crate::constant_values::box_value(
                    new_ty.map(Box::new).unwrap_or_else(|| ty.clone()),
                    new_value.unwrap_or_else(|| (**value).clone()),
                    *lifted,
                )
            })
        }
        ConstantValue::Struct(ty, fields) if rules.in_structs => {
            let placed = placed_type(ty, rules, room)?;
            let mut changed = placed.is_some();
            let mut fields = fields.clone();
            for (_, field) in &mut fields {
                if let Some(placed) = simplest_within(field, rules, room)? {
                    *field = placed;
                    changed = true;
                }
            }
            let ty = placed.map_or_else(|| ty.clone(), Box::new);
            changed.then_some(ConstantValue::Struct(ty, fields))
        }
        // EXPR-9: one that would repeat a member or a key stays as written.
        ConstantValue::Set(values, written) => simplest_each(values, rules, room)?
            .map(|values| distinct(Keyed::Member, values, written))
            .filter(|folded| !failed(folded)),
        ConstantValue::Dict(values, written) => simplest_each(values, rules, room)?
            .map(|values| distinct(Keyed::Key, values, written))
            .filter(|folded| !failed(folded)),
        // TYPE-18: a type held as a value names constants too.
        ConstantValue::Type(ty) => {
            placed_type(ty, rules, room)?.map(|ty| ConstantValue::Type(Box::new(ty)))
        }
        ConstantValue::InstanceTypeQuery { at, bindings } => {
            simplest_bindings(bindings, rules, room)?
                .map(|bindings| ConstantValue::InstanceTypeQuery { at: *at, bindings })
        }
        _ => None,
    })
}

/// TYPE-18: the `bindings` of a type query, each with its constants the
/// [`simplest`]. `None` where no rule applies to any.
fn simplest_bindings(
    bindings: &[(Location, Argument)],
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<Option<Vec<(Location, Argument)>>, TooHeavy> {
    let mut bindings = bindings.to_owned();
    let mut changed = false;
    for (_, argument) in &mut bindings {
        match argument {
            Argument::Type(ty) => {
                if let Some(placed) = placed_type(ty, rules, room)? {
                    *ty = placed;
                    changed = true;
                }
            }
            Argument::Constant(constant) => {
                if let Some(placed) = simplest_within(&constant.value, rules, room)? {
                    constant.value = placed;
                    changed = true;
                }
            }
            Argument::NoResult => charge(room, 1)?,
        }
    }
    Ok(changed.then_some(bindings))
}

/// `left operator right` worked out, or [`ConstantValue::Unevaluated`] where
/// that fails or makes a `str` longer than [`WORKED_OUT_TEXT`].
fn folded_within_bound(
    operator: BinaryOperator,
    left: &ConstantValue,
    right: &ConstantValue,
) -> ConstantValue {
    // EXPR-6: `false && x` is `false`, whatever `x` comes to.
    if let (Some(skips), ConstantValue::Bool(value)) = (skipping(operator), left)
        && *value == skips
        && worked_out(right)
    {
        return left.clone();
    }
    if let (BinaryOperator::Add, ConstantValue::Str(first), ConstantValue::Str(second)) =
        (operator, left, right)
        && first.len() + second.len() > WORKED_OUT_TEXT
    {
        return ConstantValue::Unevaluated;
    }
    combined(operator, left, right)
}

/// `ty` with each constant in it the [`simplest`]. `None` where no rule
/// applies. The whole result is charged to `room`, as [`weight`] counts it.
fn placed_type(ty: &Type, rules: Rules<'_>, room: &mut usize) -> Result<Option<Type>, TooHeavy> {
    // A type that holds no constant has none to replace.
    if !ty.any_part(&|_| false, &|_| true) {
        charge(room, weight(ty))?;
        return Ok(None);
    }
    let mut placed = ty.clone();
    let changed = place_within(&mut placed, false, rules, room)?;
    Ok(changed.then_some(placed))
}

/// [`placed_type`] in place: whether a rule applied. `in_key` says that `ty`
/// is a key or stands in one, as in [`substitute_in`] (TYPE-25.7).
fn place_within(
    ty: &mut Type,
    in_key: bool,
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<bool, TooHeavy> {
    // GEN-17: a pack member costs the type that its key selects, so the types
    // it selects from have a room of their own. A key that stays unknown, and
    // the sizes in the type selected, are charged for what they grew by.
    if matches!(
        ty,
        Type::PackMember {
            sequence: Some(_),
            ..
        }
    ) {
        let mut own_room = WEIGHT;
        let written = size_weight(ty);
        let changed = place_parts(ty, in_key, rules, &mut own_room)?;
        let grown = size_weight(ty).saturating_sub(written);
        charge(room, weight(ty).saturating_add(grown))?;
        return Ok(changed);
    }
    place_parts(ty, in_key, rules, room)
}

/// [`place_within`] with `ty` and each part of it charged to `room`.
fn place_parts(
    ty: &mut Type,
    in_key: bool,
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<bool, TooHeavy> {
    // `weight` counts the constants among a declared type's arguments, and
    // no size or key.
    let (own, counted) = match ty {
        Type::Named { arguments, .. } => {
            let none = |argument: &&Argument| matches!(argument, Argument::NoResult);
            (1 + arguments.iter().filter(none).count(), true)
        }
        _ => (1, false),
    };
    charge(room, own)?;
    let open_cell = matches!(ty, Type::Trace { cell, .. } if names_parameter(cell));
    let inside = in_key
        && matches!(
            ty,
            Type::Tuple(_)
                | Type::List { .. }
                | Type::Dict { .. }
                | Type::Result { .. }
                | Type::Nullable(_)
                | Type::Expansion { .. }
                | Type::PackMember { .. }
        );
    let mut changed = Ok(false);
    for_each_part(ty, &mut |part| {
        if let Ok(before) = changed {
            let placed = match part {
                TypePart::Type(inner) => place_within(inner, inside, rules, room),
                TypePart::Key(inner) => place_within(inner, true, rules, room),
                TypePart::Constant(constant) => place_constant(constant, counted, rules, room),
            };
            changed = placed.map(|placed| before || placed);
        }
    });
    if !changed? {
        return Ok(false);
    }
    form_again(ty, in_key, open_cell);
    Ok(true)
}

/// The [`simplest`] constant in the place of `constant`: whether a rule
/// applied. One that is not `counted` in a type's weight, a size or a key, is
/// charged only what it grows by.
fn place_constant(
    constant: &mut Constant,
    counted: bool,
    rules: Rules<'_>,
    room: &mut usize,
) -> Result<bool, TooHeavy> {
    let before = *room;
    if !counted {
        *room = room.saturating_add(constant_weight(&constant.value));
    }
    let placed = simplest_within(&constant.value, rules, room)?;
    *room = before.min(*room);
    let changed = placed.is_some();
    if let Some(value) = placed {
        constant.value = value;
    }
    Ok(changed)
}

/// Forms `ty` again after a part of it changed, as [`substitute`] does, so
/// that it is written as the type it now is. `open_cell` says that it is a
/// trace whose cell named a parameter before.
fn form_again(ty: &mut Type, in_key: bool, open_cell: bool) {
    let taken = |inner: &mut Type| std::mem::replace(inner, Type::Unknown);
    match ty {
        // GEN-17: a key that is known now selects its type.
        Type::PackMember {
            pack,
            name,
            key,
            sequence: Some(sequence),
            ..
        } => {
            let member = project_pack_member(*pack, name, key, sequence);
            // TYPE-25.7: only a key keeps the parts of the type selected.
            *ty = if in_key {
                member
            } else {
                member.without_key_parts()
            };
        }
        Type::Keyed(inner, parts) => *ty = with_key(inner, std::mem::take(parts)),
        // TYPE-11: "Omitted minimum equals maximum."
        Type::RollingWindow {
            maximum, minimum, ..
        } if minimum.as_ref() == Some(&*maximum) => *minimum = None,
        // TYPE-10: `list<T, unbounded>` is `list<T>`.
        Type::List { size, .. }
            if size
                .as_ref()
                .is_some_and(|size| matches!(size.value, ConstantValue::Unbounded)) =>
        {
            *size = None;
        }
        // TYPE-9: `atomic<i64>` is `i64`.
        Type::Atomic(inner) => {
            let payload = taken(inner);
            *ty = Type::atomic(payload);
        }
        // TYPE-16: `delta<i64>` is `i64`.
        Type::Delta(inner) => {
            let payload = taken(inner);
            *ty = Type::delta(payload);
        }
        // TYPE-14: a nullable type with `?` is that type.
        Type::Nullable(inner) => {
            let payload = taken(inner);
            *ty = Type::nullable(payload);
        }
        // TST-5: the cell is what one cycle publishes once that is known.
        Type::Trace { cell, .. }
            if open_cell
                && !names_parameter(cell)
                && matches!(
                    **cell,
                    Type::Tuple(_) | Type::Atomic(_) | Type::RollingWindow { .. }
                ) =>
        {
            let of = taken(cell);
            **cell = Type::trace_cell(of);
        }
        _ => {}
    }
}

/// A type or a constant that stands directly in a type.
pub(crate) enum TypePart<'t> {
    /// An element, a value, a cell.
    Type(&'t mut Type),
    /// A set's element, a dictionary's key, a generic argument: what keeps the
    /// parts of a key (TYPE-25.7).
    Key(&'t mut Type),
    /// A list's size, a window's bound, a generic argument, a pack
    /// member's key.
    Constant(&'t mut Constant),
}

/// True where a constant in `ty` asks whether a pack has a key (GEN-17c).
pub(crate) fn tests_a_pack_key(ty: &Type) -> bool {
    ty.any_part(&|_| false, &|constant| holds_pack_key_test(&constant.value))
}

fn holds_pack_key_test(value: &ConstantValue) -> bool {
    crate::type_facts::contains_query(value, &|value| {
        matches!(value, ConstantValue::PackKeyMembership { .. })
    })
}

/// GEN-17c: put what `known` says of a pack, by where it is declared, and a
/// key in the place of each `key in arg_keys(Ps)` in `ty`. One it says
/// nothing of stays as it is. `taken` says what a pack that a struct
/// application passes on stands for (GEN-10d).
pub(crate) fn place_pack_keys(
    ty: &mut Type,
    known: &dyn Fn(Location, &ConstantValue) -> Option<ConstantValue>,
    taken: &dyn Fn(Location) -> Option<PackPositions>,
) {
    for_each_part(ty, &mut |part| match part {
        TypePart::Type(inner) | TypePart::Key(inner) => place_pack_keys(inner, known, taken),
        TypePart::Constant(constant) if holds_pack_key_test(&constant.value) => {
            // ERR-9: what fails with these keys is kept as written, for
            // the check of the type to report.
            constant.value = constant.value.placed(
                &|_| None,
                &|value| match value {
                    ConstantValue::PackKeyMembership {
                        pack,
                        key,
                        sequence,
                    } => match sequence {
                        Some(positions) => ConstantValue::in_positions(
                            *pack,
                            (**key).clone(),
                            positions.placed(taken),
                        ),
                        None => known(*pack, key).unwrap_or_else(|| value.clone()),
                    },
                    ConstantValue::Type(ty) => {
                        let mut ty = ty.clone();
                        place_pack_keys(&mut ty, known, taken);
                        ConstantValue::Type(ty)
                    }
                    _ => value.clone(),
                },
                true,
            );
        }
        TypePart::Constant(_) => {}
    });
}

/// Calls `visit` with each part that stands directly in `ty`. One that is to
/// reach the parts of those calls this again.
pub(crate) fn for_each_part(ty: &mut Type, visit: &mut dyn FnMut(TypePart<'_>)) {
    match ty {
        Type::Named { arguments, .. } => {
            for argument in arguments {
                match argument {
                    Argument::Type(ty) => visit(TypePart::Key(ty)),
                    Argument::Constant(constant) => visit(TypePart::Constant(constant)),
                    Argument::NoResult => {}
                }
            }
        }
        Type::PackMember { key, sequence, .. } => {
            visit(TypePart::Constant(key));
            for element in sequence.iter_mut().flatten() {
                visit(TypePart::Type(element));
            }
        }
        Type::Tuple(elements) => {
            for element in elements {
                visit(TypePart::Type(element));
            }
        }
        Type::List { element, size } => {
            visit(TypePart::Type(element));
            if let Some(size) = size {
                visit(TypePart::Constant(size));
            }
        }
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => {
            visit(TypePart::Type(value));
            visit(TypePart::Constant(maximum));
            if let Some(minimum) = minimum {
                visit(TypePart::Constant(minimum));
            }
        }
        Type::Set(inner) => visit(TypePart::Key(inner)),
        Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. }
        | Type::Trace { cell: inner, .. } => visit(TypePart::Type(inner)),
        Type::Dict { key, value } => {
            visit(TypePart::Key(key));
            visit(TypePart::Type(value));
        }
        Type::Result { value, error } => {
            visit(TypePart::Type(value));
            visit(TypePart::Type(error));
        }
        Type::Function(function) => {
            for parameter in &mut function.parameters {
                visit(TypePart::Type(parameter.ty_mut()));
            }
            if let Some(result) = &mut function.result {
                visit(TypePart::Type(result));
            }
        }
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown
        | Type::Hole => {}
    }
}

/// Calls `change` with `ty` and then with each type at any depth in it, also
/// those that its constants hold. A type is changed before its parts are met.
pub(crate) fn change_types(ty: &mut Type, change: &mut dyn FnMut(&mut Type)) {
    change(ty);
    for_each_part(ty, &mut |part| match part {
        TypePart::Type(part) | TypePart::Key(part) => change_types(part, change),
        TypePart::Constant(constant) => change_held_types(&mut constant.value, change),
    });
}

/// [`change_types`] of each type that `value` holds. Nothing is evaluated:
/// `value` keeps its form.
pub(crate) fn change_held_types(value: &mut ConstantValue, change: &mut dyn FnMut(&mut Type)) {
    use ConstantValue as V;
    match value {
        V::Type(ty) => change_types(ty, change),
        V::Boxed(ty, value, _) => {
            change_types(ty, change);
            change_held_types(value, change);
        }
        V::Struct(ty, fields) => {
            change_types(ty, change);
            for (_, value) in fields {
                change_held_types(value, change);
            }
        }
        V::InstanceTypeQuery { bindings, .. } => {
            for (_, argument) in bindings {
                match argument {
                    Argument::Type(ty) => change_types(ty, change),
                    Argument::Constant(constant) => change_held_types(&mut constant.value, change),
                    Argument::NoResult => {}
                }
            }
        }
        V::BoxRead(_, operand)
        | V::Compared(operand, _)
        | V::Unary(_, operand)
        | V::Field(operand, _, _)
        | V::PackKeyMembership { key: operand, .. }
        | V::Octets { read: operand, .. }
        | V::Constructed { from: operand, .. } => change_held_types(operand, change),
        V::Binary(_, left, right) | V::Entry(left, right, _) | V::RangeLength(left, right) => {
            change_held_types(left, change);
            change_held_types(right, change);
        }
        V::Choice(parts) => {
            for value in parts.iter_mut() {
                change_held_types(value, change);
            }
        }
        V::List(values) | V::Tuple(values) | V::Set(values, _) | V::Dict(values, _) => {
            for value in values {
                change_held_types(value, change);
            }
        }
        // These hold no type.
        V::Int(_)
        | V::Float(_)
        | V::Bool(_)
        | V::Str(_)
        | V::Null
        | V::Duration(_)
        | V::Tenor(_)
        | V::Temporal(_)
        | V::Member(_)
        | V::StringSet(_)
        | V::Unbounded
        | V::Parameter { .. }
        | V::Named { .. }
        | V::DeferredTypeQuery(_)
        | V::DeferredDefaultQuery { .. }
        | V::Unevaluated
        | V::Unknown => {}
    }
}

/// What a match may bind of the generic parameters it meets (GEN-2b). The
/// default lets it bind each.
#[derive(Clone, Copy, Default)]
pub(crate) struct MayBind<'a> {
    /// The parameters that this match may not bind: an earlier argument has
    /// the first word on each, once its type settles (GEN-2, GEN-12).
    pub(crate) withheld: &'a [Location],
    /// The parameters whose names say nothing. A constant that names one is
    /// an echo of the place it was read in, and binds nothing (GEN-2, GEN-7).
    pub(crate) unsaid: &'a [Location],
}

/// The bindings of one match, while it is made.
pub(crate) struct Finding<'f> {
    /// What is known of each generic parameter.
    entries: &'f mut [Option<Argument>],
    /// What this match may add to it.
    may: MayBind<'f>,
    /// The width of each pack that was captured and may not be bound, by its
    /// position. It still says where the other types of a tuple stand (GEN-10).
    widths: Vec<(usize, usize)>,
}

impl<'f> Finding<'f> {
    /// Starts from `entries`. Of those, the match changes only the open ones.
    pub(crate) fn new(entries: &'f mut [Option<Argument>], may: MayBind<'f>) -> Self {
        Finding {
            entries,
            may,
            widths: Vec::new(),
        }
    }

    /// How many types the pack at `index` has, where that is known.
    fn width(&self, index: usize) -> Option<usize> {
        if let Some(Argument::Type(Type::Tuple(types))) = &self.entries[index] {
            return Some(types.len());
        }
        let mut captured = self.widths.iter();
        captured
            .find(|(pack, _)| *pack == index)
            .map(|(_, width)| *width)
    }

    /// Binds the parameter at `index`, where it is open and this match may.
    fn bind(&mut self, index: usize, argument: Argument, generics: &[GenericParameter]) {
        if self.entries[index].is_some() {
            return;
        }
        if self.may.withheld.contains(&generics[index].at) {
            if let Argument::Type(Type::Tuple(types)) = &argument
                && matches!(generics[index].kind, GenericKind::Pack { .. })
                && self.width(index).is_none()
            {
                self.widths.push((index, types.len()));
            }
            return;
        }
        let echo = matches!(&argument, Argument::Constant(constant)
            if constant.value.names_one_of(self.may.unsaid));
        if !echo {
            self.entries[index] = Some(argument);
        }
    }
}

/// Visit matching positions without letting an ordinary occurrence
/// bind the parameter before its collection key (GEN-2b.8).
pub(crate) fn collect_key_bindings(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut Finding<'_>,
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
            let mut ignored = |_: Location, _: &Type| {};
            let notes = &mut InferenceNotes::Partial(&mut ignored);
            infer_noting(pattern, actual, generics, found, notes);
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
pub(crate) fn infer(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
) {
    infer_allowed(pattern, actual, generics, MayBind::default(), found);
}

/// [`infer`], where the match binds only what `may` lets it. What it may
/// not bind stays open in `found`.
pub(crate) fn infer_allowed(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    may: MayBind<'_>,
    found: &mut [Option<Argument>],
) {
    infer_keys_first(pattern, actual, generics, &mut Finding::new(found, may));
}

/// Matches the keys of collections, whose parts a plain occurrence lacks,
/// before the whole type (GEN-2b.8).
fn infer_keys_first(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut Finding<'_>,
) {
    if actual.any_part(&|ty| matches!(ty, Type::Keyed(..)), &|_| false) {
        collect_key_bindings(pattern, actual, generics, found, false);
    }
    let mut ignored = |_: Location, _: &Type| {};
    let notes = &mut InferenceNotes::Partial(&mut ignored);
    infer_noting(pattern, actual, generics, found, notes);
}

/// GEN-2, FN-17d: a partial type never decides an argument. A callback
/// template can still compare its fixed parts with those at other uses
/// of the same parameter. Report partial types and all tuple pack
/// captures separately from the bindings.
pub(crate) fn infer_with_parts(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    partial: &mut dyn FnMut(Location, &Type),
) {
    infer_noting(
        pattern,
        actual,
        generics,
        &mut Finding::new(found, MayBind::default()),
        &mut InferenceNotes::Partial(partial),
    );
}

/// GEN-2b.6: report every complete type at a matching parameter,
/// including later occurrences which cannot change the first binding.
/// The caller supplies scratch bindings for tuple splits (GEN-10).
pub(crate) fn infer_type_occurrences(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut [Option<Argument>],
    visit: &mut dyn FnMut(Location, &Type),
) {
    infer_noting(
        pattern,
        actual,
        generics,
        &mut Finding::new(found, MayBind::default()),
        &mut InferenceNotes::Complete(visit),
    );
}

/// Callback inference observes partial shapes and pack captures.
/// Widening observes complete types in the same structural walk.
enum InferenceNotes<'a> {
    Partial(&'a mut dyn FnMut(Location, &Type)),
    Complete(&'a mut dyn FnMut(Location, &Type)),
}

fn infer_noting(
    pattern: &Type,
    actual: &Type,
    generics: &[GenericParameter],
    found: &mut Finding<'_>,
    notes: &mut InferenceNotes<'_>,
) {
    match (pattern, actual) {
        (_, Type::Unknown | Type::Hole) => {}
        (Type::Parameter { at, .. }, actual) => {
            // GEN-2: a pack is a sequence. Its tuple capture is bound by
            // infer_tuple; one ordinary type is never its whole binding.
            if !generics.iter().any(|generic| {
                generic.at == *at && matches!(generic.kind, GenericKind::Pack { .. })
            }) {
                // An open size leaves a type partial, as an open type does.
                if !incomplete(actual) {
                    if let InferenceNotes::Complete(note) = notes {
                        note(*at, actual);
                    }
                    find(*at, Argument::Type(actual.clone()), generics, found);
                } else if let InferenceNotes::Partial(note) = notes {
                    note(*at, actual);
                }
            }
        }
        (Type::Function(pattern), Type::Function(actual)) => {
            for (pattern, actual) in pattern
                .ordinary_parameters()
                .zip(actual.ordinary_parameters())
            {
                infer_noting(pattern.ty(), actual.ty(), generics, found, notes);
            }
            match (&pattern.result, &actual.result) {
                (Some(pattern), Some(actual)) => {
                    infer_noting(pattern, actual, generics, found, notes)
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
            infer_noting(pattern, actual, generics, found, notes)
        }
        // A `T` given where a `T?` is expected (TYPE-14).
        (Type::Nullable(pattern), actual) => infer_noting(pattern, actual, generics, found, notes),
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
                    infer_noting(pattern, actual, generics, found, notes);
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
                infer_tuple(&patterns, &actuals, generics, found, notes);
            }
        }
        (Type::Tuple(patterns), Type::Tuple(actuals)) => {
            infer_tuple(patterns, actuals, generics, found, notes);
        }
        (
            Type::List { element, size },
            Type::List {
                element: actual,
                size: actual_size,
            },
        ) => {
            infer_noting(element, actual, generics, found, notes);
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
                    infer_noting(pattern_of, actual_of, generics, found, notes);
                }
                actual
                    if !matches!(actual, Type::Nullable(_))
                        && Type::delta(Type::atomic(actual.clone())) == *actual =>
                {
                    infer_noting(inner, actual, generics, found, notes);
                }
                _ => {}
            }
        }
        // TYPE-25.8: explicit parts constrain the key but do not bind T.
        (Type::Keyed(pattern, wanted), Type::Keyed(actual, parts)) if wanted == parts => {
            infer_noting(pattern, actual, generics, found, notes)
        }
        (Type::Atomic(pattern), Type::Atomic(actual)) => infer_noting(
            &pattern.without_key_parts(),
            &actual.without_key_parts(),
            generics,
            found,
            notes,
        ),
        (Type::Set(pattern), Type::Set(actual))
        | (Type::Endpoint(pattern), Type::Endpoint(actual))
        | (Type::Delta(pattern), Type::Delta(actual)) => {
            infer_noting(pattern, actual, generics, found, notes)
        }
        // A generic target's trace has its parameter's own type as its
        // cell, and a tuple's trace the tuple it is of (TST-5,
        // `Type::trace_cell`): `tuple<T, T>` is found from it.
        (Type::Trace { cell: pattern, .. }, Type::Trace { cell: actual, .. }) => match &**actual {
            Type::Delta(of)
                if matches!(**of, Type::Tuple(_)) && !matches!(**pattern, Type::Delta(_)) =>
            {
                infer_noting(pattern, of, generics, found, notes)
            }
            _ => infer_noting(pattern, actual, generics, found, notes),
        },
        // TYPE-9: "For non-composite S, `atomic<S>` normalizes to S
        // before matching". An `atomic<T>` given a value of a type that
        // is its own atomic says that `T` is that type.
        (Type::Atomic(pattern), actual)
            if !matches!(Type::atomic(actual.clone()), Type::Atomic(_)) =>
        {
            infer_noting(&pattern.without_key_parts(), actual, generics, found, notes)
        }
        (
            Type::Dict { key, value },
            Type::Dict {
                key: actual_key,
                value: actual_value,
            },
        ) => {
            infer_noting(key, actual_key, generics, found, notes);
            infer_noting(value, actual_value, generics, found, notes);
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
            infer_noting(value, actual, generics, found, notes);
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
            infer_noting(value, actual_value, generics, found, notes);
            infer_noting(error, actual_error, generics, found, notes);
        }
        _ => {}
    }
}

/// GEN-31: the width equation for a tuple with expanded type packs.
pub(crate) enum TupleSplit {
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
pub(crate) fn tuple_split<T>(
    patterns: &[T],
    count: usize,
    pack: impl Fn(&T) -> Option<usize>,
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
    found: &mut Finding<'_>,
    notes: &mut InferenceNotes<'_>,
) {
    let pack = |ty: &Type| expanded_pack(ty, generics);
    let width = |index| found.width(index);
    let count = match tuple_split(patterns, actuals.len(), pack, width) {
        TupleSplit::Known => 0,
        TupleSplit::Inferred { width, .. } => width,
        TupleSplit::Impossible | TupleSplit::Ambiguous => return,
    };
    let mut position = 0;
    for pattern in patterns {
        if let Some(index) = pack(pattern) {
            let length = found.width(index).unwrap_or(count);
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
                        } => infer_each(pattern, one, (index, length), generics, found, notes).map(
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
                        _ => infer_each(pattern, actual, (index, length), generics, found, notes),
                    })
                    .collect::<Option<Vec<_>>>(),
                _ => Some(types.to_vec()),
            };
            if let Some(captured) = captured {
                // GEN-10d, FN-17b: every occurrence constrains the same
                // sequence, even if the first supplied only its width.
                let tuple = Type::Tuple(captured);
                if let InferenceNotes::Partial(note) = notes {
                    note(generics[index].at, &tuple);
                }
                found.bind(index, Argument::Type(tuple), generics);
            }
            position += length;
        } else {
            let Some(actual) = actuals.get(position) else {
                return;
            };
            infer_noting(pattern, actual, generics, found, notes);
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
    found: &mut Finding<'_>,
    notes: &mut InferenceNotes<'_>,
) -> Option<Type> {
    // GEN-30, condition 2: an expansion of the pack written inside its
    // pattern, `...Ts` in `tuple<Ts, ...Ts>`, is every type of the pack.
    // It takes `length` places and binds nothing here: the call's check
    // of the argument holds it to the types found. A pattern past the
    // type-size bound for `length` types finds nothing (GEN-10).
    let pattern = with_inner_expansions(pattern, generics[pack].at, &vec![Type::Unknown; length])?;
    let mut each = generics.to_vec();
    each[pack].kind = GenericKind::Type;
    let mut entries = found.entries.to_vec();
    entries[pack] = None;
    // In the pattern the pack is one type, which this match is made to find.
    let withheld: Vec<Location> = (found.may.withheld.iter().copied())
        .filter(|at| *at != generics[pack].at)
        .collect();
    let mut local = Finding {
        entries: &mut entries,
        may: MayBind {
            withheld: &withheld,
            ..found.may
        },
        widths: found.widths.clone(),
    };
    // GEN-31: the expansion's local bindings stay local, but each
    // occurrence of another type parameter can still supply a parent.
    match notes {
        InferenceNotes::Complete(_) => infer_noting(&pattern, actual, &each, &mut local, notes),
        InferenceNotes::Partial(_) => infer_keys_first(&pattern, actual, &each, &mut local),
    }
    found.widths = local.widths;
    let element = match entries[pack].take() {
        Some(Argument::Type(ty)) => Some(ty),
        _ => None,
    };
    for (slot, value) in found.entries.iter_mut().zip(entries) {
        if slot.is_none() {
            *slot = value;
        }
    }
    element
}

/// GEN-2, ERR-12: a required read preserves a present argument.
/// Bind the entire argument, including any check it already carries.
/// Substituting the binding reapplies the pattern's read.
pub(crate) fn binding_pattern(value: &ConstantValue) -> &ConstantValue {
    match value {
        ConstantValue::BoxRead(true, inner) => inner,
        _ => value,
    }
}

/// [`infer_constant`], for the value `pattern` is, at any depth inside a
/// list or a tuple: `[N, 1]` given `[2, 1]` says `N` is 2.
fn infer_value(
    pattern: &ConstantValue,
    actual: &Constant,
    generics: &[GenericParameter],
    found: &mut Finding<'_>,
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
    found: &mut Finding<'_>,
) {
    infer_value(&pattern.value, actual, generics, found);
}

/// Record the first complete binding at this parameter (GEN-2).
fn find(at: Location, argument: Argument, generics: &[GenericParameter], found: &mut Finding<'_>) {
    let position = generics.iter().position(|generic| generic.at == at);
    if let Some(position) = position
        && (!matches!(argument, Argument::NoResult) || generics[position].result_only)
    {
        found.bind(position, argument, generics);
    }
}

/// The position among `generics` of the type parameter a type is, when
/// it is one and nothing more: the `T` of `value: T`, and not of
/// `values: list<T>`.
pub(crate) fn bare_parameter(ty: &Type, generics: &[GenericParameter]) -> Option<usize> {
    match ty {
        Type::Parameter { at, .. } => generics.iter().position(|generic| generic.at == *at),
        _ => None,
    }
}

/// The position among `generics` of the type pack an element of a tuple
/// or of a struct's arguments expands: `...Ts`, held as the pack's
/// parameter, or a pattern's, `...list<Ts>` (GEN-10, GEN-30).
pub(crate) fn expanded_pack(ty: &Type, generics: &[GenericParameter]) -> Option<usize> {
    let index = match ty {
        Type::Expansion { pack, .. } => generics.iter().position(|generic| generic.at == *pack),
        _ => bare_parameter(ty, generics),
    }?;
    matches!(generics[index].kind, GenericKind::Pack { .. }).then_some(index)
}

/// True for the value of `_`, and for an expression or a list that substitution
/// left without such a value. No constant a source writes is `_`.
pub(crate) fn is_unsaid(constant: &Constant) -> bool {
    constant.text == "_" && contains_unknown(&constant.value)
}

/// GEN-2: a type with an open type or value anywhere in it. It cannot
/// decide a parameter on its own.
pub(crate) fn incomplete(ty: &Type) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Unknown | Type::Hole),
        &is_unsaid,
    )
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

/// Whether two types are one: `Some(true)` where they are known to be,
/// `Some(false)` where they are known to differ, and `None` where a
/// constant in either is not known, `FBox<X>` beside `FBox<2.0>` with `X`
/// still to be given. GEN-3: "under negation/disjunction it only tests
/// already-resolved data", so a type equality has the three answers a
/// constant's has ([`ConstantValue::same`]). A generic type parameter
/// not yet given is such data too: `U` may be any type, so `U` beside
/// `i64` is not known to be it or to differ from it, while `list<U>`
/// beside `set<i64>` is known to differ whatever `U` is.
pub(crate) fn same_type(left: &Type, right: &Type) -> Option<bool> {
    if agree_as(left, right, Agreement::Known) {
        Some(true)
    } else if !agree_as(&opened(left, &[]), &opened(right, &[]), Agreement::Possible) {
        Some(false)
    } else {
        None
    }
}

/// GEN-6d, NATIVE-2: whether one constant is a fixed parameter and the other
/// is another of them or a known value, two that no call makes one.
pub(crate) fn known_apart(
    left: &ConstantValue,
    right: &ConstantValue,
    fixed: impl Fn(&Location) -> bool,
) -> bool {
    let own =
        |value: &ConstantValue| matches!(value, ConstantValue::Parameter { at, .. } if fixed(at));
    let known = |value: &ConstantValue| own(value) || value.key().is_some();
    (own(left) && known(right)) || (known(left) && own(right))
}

/// `ty` with each generic type parameter it names, but one in `fixed`,
/// replaced by a type that is not known, which agrees with any
/// ([`agree_as`]).
pub(crate) fn opened(ty: &Type, fixed: &[Location]) -> Type {
    // `any_part` takes a closure that cannot change what it captures,
    // so the parameters found are kept in a `RefCell`, whose contents
    // may change behind a shared reference.
    let found = std::cell::RefCell::new(Vec::new());
    ty.any_part(
        &|part| {
            if let Type::Parameter { at, .. } = part
                && !fixed.contains(at)
            {
                found.borrow_mut().push(*at);
            }
            false
        },
        &|_| false,
    );
    let unknown = Argument::Type(Type::Unknown);
    let map: Vec<(Location, &Argument)> = found
        .into_inner()
        .into_iter()
        .map(|at| (at, &unknown))
        .collect();
    if map.is_empty() {
        return ty.clone();
    }
    substitute(ty, &map, &|_, _, _, _| None, &|_| None, None, None)
}

/// How to compare unresolved parts of two types during analysis.
#[derive(Clone, Copy)]
pub(crate) enum Agreement<'a> {
    /// Require equal known values.
    Known,
    /// TYPE-10 permits a fixed list at an unsized input.
    InputPattern,
    /// TYPE-5 permits a public brace schema to leave a part open.
    BraceInput,
    /// An instance may resolve unknown arguments to the same value.
    Possible,
    /// NATIVE-2, GEN-8: positional renaming fixes every parameter.
    FixedParameters,
    /// GEN-6d fixes some parameters. The declaration pass supplies the
    /// check for result forms that can change under substitution.
    CandidateResult(&'a [Location], fn(&Type, &Type) -> bool),
    /// Ignore values the reader could not determine.
    AsRead,
}

/// True for a constant that is not valued: it is not even known to be
/// the same as itself.
fn unread(constant: &Constant) -> bool {
    constant.value.same(&constant.value) != Some(true)
}

/// Compare constants under the same rules as their enclosing types.
/// Unknown constants agree with any for error recovery (ERR-9).
pub(crate) fn constants_agree_as(
    left: &Constant,
    right: &Constant,
    agreement: Agreement<'_>,
) -> bool {
    matches!(left.value, ConstantValue::Unknown)
        || matches!(right.value, ConstantValue::Unknown)
        || left
            .value
            .same(&right.value)
            .unwrap_or_else(|| match agreement {
                Agreement::Possible => true,
                Agreement::FixedParameters => !known_apart(&left.value, &right.value, |_| true),
                Agreement::CandidateResult(fixed, _) => {
                    !known_apart(&left.value, &right.value, |at| fixed.contains(at))
                }
                Agreement::AsRead => unread(left) || unread(right),
                _ => false,
            })
}

/// TYPE-9, TYPE-16: an atomic or delta can normalize to another form
/// once its unknown payload is resolved.
fn unread_form(ty: &Type) -> bool {
    matches!(ty, Type::Atomic(_) | Type::Delta(_))
        && ty.any_part(&|part| part.is_untold(), &|_| false)
}

/// Compare the known parts, deciding whether an unresolved constant
/// can agree according to the kind of comparison.
pub(crate) fn agree_as(left: &Type, right: &Type, agreement: Agreement<'_>) -> bool {
    let agree = |left: &Type, right: &Type| agree_as(left, right, agreement);
    let constants_agree =
        |left: &Constant, right: &Constant| constants_agree_as(left, right, agreement);
    // Two lists of types agree when they are as long as each other and
    // agree place by place.
    let all = |left: &[Type], right: &[Type]| {
        left.len() == right.len()
            && left
                .iter()
                .zip(right)
                .all(|(left, right)| agree(left, right))
    };
    match (left, right) {
        (Type::Unknown | Type::Hole, _) | (_, Type::Unknown | Type::Hole) => true,
        (Type::PackMember { sequence: Some(_), .. }, _)
        | (_, Type::PackMember { sequence: Some(_), .. })
            if matches!(agreement, Agreement::Possible | Agreement::FixedParameters) => true,
        (_, Type::Scalar(crate::types::Scalar::Any)) if matches!(agreement, Agreement::BraceInput) => true,
        (
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                widths: other_widths,
                ..
            },
        ) => {
            module == other_module
                && declaration == other_declaration
                && widths == other_widths
                && arguments.len() == other_arguments.len()
                && arguments
                    .iter()
                    .zip(other_arguments)
                    .all(|pair| match pair {
                        (Argument::Type(left), Argument::Type(right)) => {
                            // A known nominal schema has invariant generic arguments.
                            if matches!(agreement, Agreement::BraceInput) {
                                agree_as(left, right, Agreement::InputPattern)
                            } else {
                                agree(left, right)
                            }
                        }
                        (Argument::Constant(left), Argument::Constant(right)) => {
                            constants_agree(left, right)
                        }
                        (left, right) => left == right,
                    })
        }
        (Type::Tuple(left), Type::Tuple(right)) => all(left, right),
        (
            Type::List { element, size },
            Type::List {
                element: other_element,
                size: other_size,
            },
        ) => {
            let sizes = match (size, other_size) {
                (Some(size), Some(other_size)) => {
                    constants_agree(size, other_size)
                        || size.value.same_extent(&other_size.value)
                        || other_size.value.same_extent(&size.value)
                }
                (Some(size), None) if matches!(agreement, Agreement::CandidateResult(..)) => {
                    size.value.key().is_none() && !matches!((&size.value, agreement),
                        (ConstantValue::Parameter { at, .. }, Agreement::CandidateResult(fixed, _)) if fixed.contains(at))
                }
                (Some(size), None) if matches!(agreement, Agreement::InputPattern | Agreement::BraceInput) => {
                    !matches!(size.value, ConstantValue::Unbounded)
                }
                (size, other_size) => size == other_size,
            };
            sizes && agree(element, other_element)
        }
        (Type::Keyed(left, a), Type::Keyed(right, b)) => a == b && agree(left, right),
        (Type::Set(left), Type::Set(right))
        | (Type::Endpoint(left), Type::Endpoint(right))
        | (Type::Atomic(left), Type::Atomic(right))
        | (Type::Delta(left), Type::Delta(right))
        | (Type::Nullable(left), Type::Nullable(right))
        // A trace's style is judged where two traces meet (TST-7), and
        // is no part of what the trace is of.
        | (Type::Trace { cell: left, .. }, Type::Trace { cell: right, .. }) => agree(left, right),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => agree(key, other_key) && agree(value, other_value),
        (
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            },
            Type::RollingWindow {
                value: other_value,
                maximum: other_maximum,
                minimum: other_minimum,
            },
        ) => {
            // TYPE-11: "Omitted minimum equals maximum." A window with
            // none written has its maximum for one.
            let minimum = minimum.as_ref().unwrap_or(maximum);
            let other_minimum = other_minimum.as_ref().unwrap_or(other_maximum);
            constants_agree(maximum, other_maximum)
                && constants_agree(minimum, other_minimum)
                && agree(value, other_value)
        }
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => agree(value, other_value) && agree(error, other_error),
        (left, right) => {
            left == right
                || matches!(agreement, Agreement::CandidateResult(_, open)
                    if open(left, right) || open(right, left))
                || (matches!(agreement, Agreement::AsRead)
                    && (unread_form(left) || unread_form(right)))
        }
    }
}

#[cfg(test)]
mod tests {
    use hgl_source::{SourceMap, Span};

    use super::*;
    use crate::types::{MemberOf, NamedKind, Scalar, StructWidths};

    /// GEN-10d: expanding the last slot can introduce a split or restore
    /// the flat application's canonical identity.
    #[test]
    fn substitution_recounts_and_normalizes_a_forwarded_pack() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "Us").unwrap();
        let at = Location::new(file, Span::new(0, 2));
        let forwarded = Type::Parameter {
            name: "Us".into(),
            at,
        };
        let boolean = Type::Scalar(Scalar::Bool);
        let integer = Type::Scalar(Scalar::I64);
        let named = |widths, types: Vec<Type>| Type::Named {
            name: "S".into(),
            module: 0,
            declaration: 0,
            kind: NamedKind::Struct,
            arguments: types.into_iter().map(Argument::Type).collect(),
            widths,
        };
        let split = |last| Some(StructWidths::inferred(0, Box::new([1, last])));
        let project = |ty: &Type, types: Vec<Type>| {
            substitute_with_packs(
                ty,
                &[],
                &|_, _, _| None,
                &|source| (source == at).then(|| types.clone()),
                1,
            )
        };
        let single = named(split(1), vec![boolean.clone(), forwarded.clone()]);
        assert_eq!(
            project(&single, vec![]),
            named(split(0), vec![boolean.clone()])
        );
        let pair = vec![integer.clone(), boolean.clone()];
        assert_eq!(
            project(&single, pair),
            named(
                split(2),
                vec![boolean.clone(), integer.clone(), boolean.clone()]
            )
        );
        let prefixed = named(split(2), vec![boolean.clone(), integer.clone(), forwarded]);
        let flat = named(None, vec![boolean, integer]);
        let result = project(&prefixed, vec![]);
        assert_eq!(result, flat);
        assert_eq!(result.identity(), flat.identity());
    }

    /// A parameter declared at the byte `start` of one short file.
    fn parameter(name: &str, start: u32) -> ConstantValue {
        let file = SourceMap::new()
            .add("m.hgl", "n m")
            .expect("a short source is taken");
        ConstantValue::Parameter {
            name: name.to_string(),
            at: Location::new(file, Span::new(start, start + 1)),
        }
    }

    fn sum(left: ConstantValue, right: ConstantValue) -> ConstantValue {
        ConstantValue::Binary(BinaryOperator::Add, Box::new(left), Box::new(right))
    }

    fn constant(value: ConstantValue) -> Constant {
        let text = String::new();
        Constant { text, value }
    }

    fn sized(size: ConstantValue) -> Type {
        Type::List {
            element: Box::new(Type::Scalar(Scalar::I64)),
            size: Some(constant(size)),
        }
    }

    /// The generic parameter that `value` names, declared as `kind`.
    fn declared(value: &ConstantValue, kind: GenericKind) -> GenericParameter {
        let ConstantValue::Parameter { at, name } = value else {
            panic!("{value:?} names no parameter");
        };
        GenericParameter {
            name: name.clone(),
            at: *at,
            kind,
            inferred_list_size: false,
            stated_types: None,
            result_only: false,
            keyed_by_name: false,
        }
    }

    /// The type that names `generic`.
    fn named(generic: &GenericParameter) -> Type {
        Type::Parameter {
            at: generic.at,
            name: generic.name.clone(),
        }
    }

    /// GEN-2, GEN-12: a match leaves open what an earlier argument is still to
    /// decide, and binds what stands beside it.
    #[test]
    fn a_match_binds_only_the_parameters_it_may() {
        let generics = [
            declared(&parameter("t", 0), GenericKind::Type),
            declared(&parameter("u", 2), GenericKind::Type),
        ];
        let pattern = Type::Tuple(generics.iter().map(named).collect());
        let (whole, flag) = (Type::Scalar(Scalar::I64), Type::Scalar(Scalar::Bool));
        let actual = Type::Tuple(vec![whole.clone(), flag.clone()]);
        let withheld = [generics[0].at];
        let may = MayBind {
            withheld: &withheld,
            unsaid: &[],
        };
        let mut found = vec![None; 2];
        infer_allowed(&pattern, &actual, &generics, may, &mut found);
        assert_eq!(found, [None, Some(Argument::Type(flag.clone()))]);

        // What is bound already stays as it is.
        let mut found = vec![Some(Argument::Type(flag.clone())), None];
        infer_allowed(&pattern, &actual, &generics, may, &mut found);
        let flag = Some(Argument::Type(flag));
        assert_eq!(found, [flag.clone(), flag]);
    }

    /// GEN-2, GEN-10: the width of a pack that a match may not bind still says
    /// where the types of another pack start.
    #[test]
    fn a_withheld_pack_still_divides_a_tuple() {
        let pack = || GenericKind::Pack {
            minimum: 0,
            maximum: None,
        };
        let generics = [
            declared(&parameter("ts", 0), pack()),
            declared(&parameter("us", 2), pack()),
        ];
        let [first, second] = generics.each_ref().map(named);
        let pattern = Type::Tuple(vec![
            Type::Tuple(vec![first.clone()]),
            Type::Tuple(vec![first, second]),
        ]);
        let (whole, flag) = (Type::Scalar(Scalar::I64), Type::Scalar(Scalar::Bool));
        let actual = Type::Tuple(vec![
            Type::Tuple(vec![whole.clone()]),
            Type::Tuple(vec![whole, flag.clone()]),
        ]);
        let withheld = [generics[0].at];
        let may = MayBind {
            withheld: &withheld,
            unsaid: &[],
        };
        let mut found = vec![None; 2];
        infer_allowed(&pattern, &actual, &generics, may, &mut found);
        let rest = Argument::Type(Type::Tuple(vec![flag]));
        assert_eq!(found, [None, Some(rest)]);
    }

    /// GEN-2, GEN-7: a size that names the callee's own parameter is an echo
    /// of a provisional place. One of the caller's is evidence.
    #[test]
    fn a_size_that_echoes_the_callee_binds_nothing() {
        let (n, m) = (parameter("n", 0), parameter("m", 2));
        let generics = [declared(&n, GenericKind::Value(Type::Scalar(Scalar::I64)))];
        let unsaid = [generics[0].at];
        let may = MayBind {
            withheld: &[],
            unsaid: &unsaid,
        };
        let pattern = sized(n.clone());
        let mut found = vec![None];
        infer_allowed(&pattern, &sized(n.clone()), &generics, may, &mut found);
        assert_eq!(found, [None]);

        // The echo does not use up the match: what follows it still binds.
        let pattern = Type::Tuple(vec![pattern.clone(), pattern]);
        let actual = Type::Tuple(vec![sized(n), sized(m.clone())]);
        infer_allowed(&pattern, &actual, &generics, may, &mut found);
        assert_eq!(found, [Some(Argument::Constant(constant(m)))]);
    }

    /// GEN-7, D1 and TYPE-18: a rule reaches the constants of a type held as
    /// a value, and leaves one that it says nothing of.
    #[test]
    fn an_equal_constant_is_placed_in_a_held_type() {
        let (n, m) = (parameter("n", 0), parameter("m", 2));
        let next = |by| sum(m.clone(), ConstantValue::Int(by));
        let equated = EqualConstants::new(vec![(n.clone(), next(1))]);
        // A window's bound stands for any place that holds a constant.
        let holding = |size| Type::RollingWindow {
            value: Box::new(Type::Scalar(Scalar::I64)),
            maximum: constant(ConstantValue::Type(Box::new(sized(size)))),
            minimum: None,
        };
        assert_eq!(equated.placed_in(&holding(next(1))), Some(holding(n)));
        assert_eq!(equated.placed_in(&holding(next(2))), None);
    }

    /// GEN-3, GEN-7, GEN-10: a long value that many equalities name is held
    /// once, and distinct ones share a limit. What the source writes in full
    /// is not limited.
    #[test]
    fn a_long_value_that_equalities_repeat_is_held_once() {
        let (s, t) = (parameter("s", 0), parameter("t", 2));
        let text = |end: &str| ConstantValue::Str("x".repeat(500_000) + end);
        let mut read = Equalities::new();
        for _ in 0..50 {
            read.add(s.clone(), text(""), 4);
            read.add(text(""), t.clone(), 4);
        }
        assert_eq!(read.long, [0]);
        let equated = read.follow();
        for name in [&s, &t] {
            // `Typer::admits` places again until no rule applies.
            let mut named = tag(name.clone());
            while let Some(placed) = equated.placed_in(&named) {
                named = placed;
            }
            // A failure is not to print the long text.
            assert!(named == tag(text("")));
        }

        // `s + "0" == big + "0"`, `s + "1" == big + "1"`, ...
        for (written, held) in [(8, 1), (500_000, 20)] {
            let mut read = Equalities::new();
            for end in 0..20 {
                let end = end.to_string();
                let computed = sum(s.clone(), ConstantValue::Str(end.clone()));
                read.add(computed, text(&end), written);
            }
            assert_eq!(read.pairs.len(), held);
        }
    }

    /// TYPE-7, GEN-10: `Side(i)` owns the name of each member of `Side`, so
    /// equalities that name it many times hold it once, and distinct ones
    /// share the limit.
    #[test]
    fn the_members_of_a_constructed_enum_count() {
        let of = EnumOf {
            declared: (0, 0),
            written: "Side".to_string(),
        };
        // `Side(i + by) == Side.buy`
        let compared = |by| {
            let from = sum(parameter("i", 0), ConstantValue::Int(by));
            let chosen = ConstantValue::Constructed {
                of: of.clone(),
                members: vec![("m".repeat(512), None); 1_000],
                from: Box::new(from),
            };
            let buy = ConstantValue::Member(MemberOf {
                of: Some(of.clone()),
                name: "buy".to_string(),
            });
            ConstantValue::Binary(BinaryOperator::Equal, Box::new(chosen), Box::new(buy))
        };
        let mut read = Equalities::new();
        for _ in 0..20 {
            read.add(parameter("k", 1), compared(0), 30);
        }
        assert_eq!((read.pairs.len(), read.long.len()), (1, 1));
        for by in 1..20 {
            read.add(parameter("k", 1), compared(by), 30);
        }
        assert_eq!((read.pairs.len(), read.long.len()), (1, 1));
    }

    /// `Tag<value>`, of a struct that takes one constant.
    fn tag(value: ConstantValue) -> Type {
        Type::Named {
            widths: None,
            name: "Tag".to_string(),
            module: 0,
            declaration: 0,
            arguments: vec![Argument::Constant(constant(value))],
            kind: NamedKind::Struct,
        }
    }

    /// The set of `members`, and the dictionary that holds 1 for each.
    fn braces(members: &[ConstantValue]) -> [ConstantValue; 2] {
        let ConstantValue::Parameter { at, .. } = parameter("n", 0) else {
            unreachable!("`parameter` makes a parameter");
        };
        let written = vec![at; members.len()];
        let entry =
            |key: &ConstantValue| ConstantValue::Tuple(vec![key.clone(), ConstantValue::Int(1)]);
        [
            ConstantValue::set(members.to_vec(), written.clone()),
            ConstantValue::dictionary(members.iter().map(entry).collect(), written),
        ]
    }

    /// EXPR-9, GEN-7, D1: a rule reaches the members of a set and the keys of
    /// a dictionary, and leaves one that it would make repeat another.
    #[test]
    fn an_equal_constant_is_placed_in_a_set_and_a_dictionary() {
        let (n, m) = (parameter("n", 0), parameter("m", 2));
        let next = sum(m.clone(), ConstantValue::Int(1));
        let equated = EqualConstants::new(vec![(n.clone(), next.clone())]);
        let two = ConstantValue::Int(2);
        let written = braces(&[next.clone(), two.clone()]);
        for (written, placed) in written.into_iter().zip(braces(&[n.clone(), two])) {
            assert_eq!(equated.placed_in(&tag(written)), Some(tag(placed)));
        }
        for repeating in braces(&[next, n]) {
            assert_eq!(equated.placed_in(&tag(repeating)), None);
        }
    }

    /// GEN-10: a set and a dictionary weigh what their parts do, and long
    /// texts and a query's arguments in them count where sizes do.
    #[test]
    fn a_set_and_a_dictionary_weigh_their_parts() {
        let long = ConstantValue::Str("x".repeat(100 * TEXT_UNIT));
        let ConstantValue::Parameter { at, .. } = parameter("n", 0) else {
            unreachable!("`parameter` makes a parameter");
        };
        let query = ConstantValue::InstanceTypeQuery {
            at,
            bindings: vec![(at, Argument::Constant(constant(long.clone())))],
        };
        let [set, dictionary] = braces(&[query, ConstantValue::Int(1)]);
        // The query and its text, and the 1; an entry adds itself and its 1.
        assert_eq!(constant_weight(&set), 4);
        assert_eq!(constant_weight(&dictionary), 8);
        assert_eq!(constant_weight_with(&set, true), 104);
        assert_eq!(constant_weight_with(&dictionary, true), 108);
    }

    /// GEN-10, GEN-13d: the whole type is weighed, and one that would weigh
    /// more than a type may is not placed. It is not an unknown type either,
    /// which would fit any other.
    #[test]
    fn an_equal_constant_past_the_weight_is_not_placed() {
        let xs = parameter("xs", 0);
        let known = ConstantValue::List(vec![ConstantValue::Int(1); 100]);
        let equated = EqualConstants::new(vec![(xs.clone(), known.clone())]);
        let holding = |count, value: &ConstantValue| Type::Tuple(vec![tag(value.clone()); count]);
        // Each `Tag` weighs 102: one for itself, and 101 for its list.
        assert!(weight(&holding(98, &known)) <= WEIGHT);
        assert_eq!(
            equated.placed_in(&holding(98, &xs)),
            Some(holding(98, &known))
        );
        assert!(weight(&holding(99, &known)) > WEIGHT);
        assert_eq!(equated.placed_in(&holding(99, &xs)), None);
    }

    /// GEN-10: a list that names a long one many times is given up before
    /// the copies are made.
    #[test]
    fn a_list_of_equal_lists_past_the_weight_is_not_placed() {
        let xs = parameter("xs", 0);
        let known = ConstantValue::List(vec![ConstantValue::Int(1); 5_000]);
        let equated = EqualConstants::new(vec![(xs.clone(), known.clone())]);
        let holding =
            |count, value: &ConstantValue| tag(ConstantValue::List(vec![value.clone(); count]));
        assert_eq!(
            equated.placed_in(&holding(1, &xs)),
            Some(holding(1, &known))
        );
        assert_eq!(equated.placed_in(&holding(5_000, &xs)), None);
    }

    /// GEN-10: many equalities that each name one long value do not each hold
    /// a copy of it, in either order, and each still says what it did.
    #[test]
    fn many_equalities_of_one_long_value_share_a_bound() {
        let (xs, i) = (parameter("xs", 0), parameter("i", 1));
        let stored = |value: &ConstantValue| constant_weight_with(value, true);
        let one = ConstantValue::Int(1);
        let names = 200;
        for known in [
            ConstantValue::List(vec![one.clone(); 5_000]),
            ConstantValue::Str("x".repeat(5_000 * TEXT_UNIT)),
        ] {
            // `xs[i + 0] == 1`, `xs[i + 1] == 1`, ...
            let read = |by| {
                let key = sum(i.clone(), ConstantValue::Int(by));
                ConstantValue::Entry(Box::new(xs.clone()), Box::new(key), Default::default())
            };
            let mut equal: Vec<_> = (0..names).map(|by| (read(by), one.clone())).collect();
            // Other names of it: `y0 == xs`, `y1 == xs`, ...
            let other = |by: i64| parameter("y", 10 + u32::try_from(by).unwrap());
            equal.extend((0..names).map(|by| (other(by), xs.clone())));
            equal.push((xs.clone(), known.clone()));
            for _ in 0..2 {
                let sides = |pairs: &[(ConstantValue, ConstantValue)]| -> usize {
                    pairs.iter().map(|(a, b)| stored(a) + stored(b)).sum()
                };
                let equated = EqualConstants::new(equal.clone());
                assert!(sides(&equated.rules) <= sides(&equal) + WEIGHT);
                for by in 0..names {
                    let placed = equated.placed_in(&tag(read(by)));
                    assert_eq!(placed, Some(tag(one.clone())), "{by}");
                    // `Typer::admits` places again until no rule applies.
                    let mut named = tag(other(by));
                    while let Some(placed) = equated.placed_in(&named) {
                        named = placed;
                    }
                    assert_eq!(named, tag(known.clone()), "{by}");
                }
                equal.reverse();
            }
        }
    }

    /// `Ps[key]` of a pack that holds `sequence`.
    fn member(key: &ConstantValue, sequence: Vec<Type>) -> Type {
        let ConstantValue::Parameter { at: pack, .. } = parameter("Ps", 2) else {
            unreachable!("`parameter` makes a parameter");
        };
        Type::PackMember {
            pack,
            name: "Ps".to_string(),
            key: constant(key.clone()),
            by_position: false,
            sequence: Some(sequence),
        }
    }

    /// GEN-7, D1 and GEN-10: an entry of a long list, and a member of a pack
    /// of heavy types, cost what they come to, on either side of another
    /// heavy type.
    #[test]
    fn a_selected_part_costs_what_it_comes_to_in_either_order() {
        let (xs, k) = (parameter("xs", 0), parameter("k", 2));
        let zero = ConstantValue::Int(0);
        let entry = ConstantValue::Entry(
            Box::new(xs.clone()),
            Box::new(zero.clone()),
            Default::default(),
        );
        let listed = |count| ConstantValue::List(vec![ConstantValue::Int(1); count]);
        let heavy = tag(xs.clone());
        let selected = member(&k, vec![heavy.clone(), heavy.clone()]);
        // 5,000 and as much again, or 3,000 four times, are past the limit.
        for (count, written, placed) in [
            (5_000, tag(entry), tag(ConstantValue::Int(1))),
            (3_000, selected, tag(listed(3_000))),
        ] {
            let equal = vec![(xs.clone(), listed(count)), (k.clone(), zero.clone())];
            let equated = EqualConstants::new(equal);
            let known = tag(listed(count));
            let copies = if count == 3_000 { 2 } else { 1 };
            let beside = |heavy: &Type, other: &Type, first: bool| {
                let mut parts = vec![heavy.clone(); copies];
                parts.insert(if first { 0 } else { copies }, other.clone());
                Type::Tuple(parts)
            };
            for first in [true, false] {
                assert_eq!(
                    equated.placed_in(&beside(&heavy, &written, first)),
                    Some(beside(&known, &placed, first)),
                    "{count} {first}"
                );
            }
        }
    }

    /// GEN-10: `xs[i]` with `i` unknown holds all of a long `xs`. Each copy
    /// that stays in a type counts, as a key, as the size of the type a key
    /// selects and in a type held as a value.
    #[test]
    fn a_long_value_that_stays_in_a_size_or_a_key_counts() {
        let (xs, k) = (parameter("xs", 0), parameter("k", 2));
        let unknown = parameter("i", 1);
        let known = ConstantValue::List(vec![ConstantValue::Int(1); 4_000]);
        let entry = |of: &ConstantValue| {
            ConstantValue::Entry(
                Box::new(of.clone()),
                Box::new(unknown.clone()),
                Default::default(),
            )
        };
        let zero = ConstantValue::Int(0);
        let equal = vec![(xs.clone(), known.clone()), (k.clone(), zero.clone())];
        let equated = EqualConstants::new(equal);
        let whole = Type::Scalar(Scalar::I64);
        let held = |size| tag(ConstantValue::Type(Box::new(sized(size))));
        for (written, placed) in [
            (
                member(&entry(&xs), vec![whole.clone()]),
                member(&entry(&known), vec![whole.clone()]),
            ),
            (member(&k, vec![sized(entry(&xs))]), sized(entry(&known))),
            (held(entry(&xs)), held(entry(&known))),
        ] {
            let copies = |of: &Type, count| Type::Tuple(vec![of.clone(); count]);
            assert_eq!(
                equated.placed_in(&copies(&written, 2)),
                Some(copies(&placed, 2))
            );
            assert_eq!(equated.placed_in(&copies(&written, 3)), None);
        }
        // A known key keeps nothing of the list, however often it stands.
        let first = ConstantValue::Entry(Box::new(xs), Box::new(zero), Default::default());
        let selected = member(&first, vec![Type::Error, whole.clone()]);
        let written = Type::Tuple(vec![selected; 4_000]);
        let placed = Type::Tuple(vec![whole; 4_000]);
        assert_eq!(equated.placed_in(&written), Some(placed));
    }

    /// GEN-17: a pack member whose key comes to be known is its type, and
    /// what wraps it is formed again (TYPE-9, TYPE-14, TYPE-16).
    #[test]
    fn a_wrapped_pack_member_is_formed_again() {
        let key = parameter("k", 0);
        let equated = EqualConstants::new(vec![(key.clone(), ConstantValue::Int(0))]);
        let member = |of: &Type| Box::new(member(&key, vec![of.clone()]));
        let whole = Type::Scalar(Scalar::I64);
        let nullable = Type::nullable(whole.clone());
        for (written, formed) in [
            (Type::Atomic(member(&whole)), &whole),
            (Type::Delta(member(&whole)), &whole),
            (Type::Nullable(member(&nullable)), &nullable),
        ] {
            assert_eq!(equated.placed_in(&written).as_ref(), Some(formed));
        }
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;
    use hgl_source::{SourceMap, Span};

    #[test]
    fn a_pack_keeps_parts_only_in_key_positions() {
        let file = SourceMap::new().add("pack.hgl", "Ts").unwrap();
        let at = Location::new(file, Span::new(0, 2));
        let plain = Type::Named {
            widths: None,
            name: "Bond".into(),
            module: 0,
            declaration: 0,
            kind: crate::NamedKind::Struct,
            arguments: Vec::new(),
        };
        let keyed = Type::Keyed(Box::new(plain.clone()), vec![".id".into()]);
        let pack = Type::Parameter {
            name: "Ts".into(),
            at,
        };
        let indexed = |sequence| Type::PackMember {
            pack: at,
            name: "Ts".into(),
            by_position: true,
            sequence,
            key: Constant {
                text: "0".into(),
                value: ConstantValue::Int(0),
            },
        };
        let pattern = Type::Tuple(vec![
            pack.clone(),
            Type::Expansion {
                pack: at,
                pattern: Box::new(Type::list(pack, None)),
            },
            indexed(None),
            indexed(Some(vec![keyed.clone()])),
        ]);
        let project = |ty: &Type| {
            substitute(
                ty,
                &[],
                &|_, _, _, _| Some(keyed.clone()),
                &|_| Some(vec![keyed.clone()]),
                None,
                None,
            )
        };
        let tuple = |ty: &Type| {
            Type::Tuple(vec![
                ty.clone(),
                Type::list(ty.clone(), None),
                ty.clone(),
                ty.clone(),
            ])
        };
        assert_eq!(project(&pattern), tuple(&plain));
        assert_eq!(
            project(&Type::Set(Box::new(pattern))),
            Type::Set(Box::new(tuple(&keyed)))
        );
    }

    /// GEN-7, TYPE-25.7–8: `requires n == 0` selects the member that the
    /// argument 0 for `n` does, with its parts in a key alone.
    #[test]
    fn an_equal_index_selects_a_member_as_its_argument_does() {
        let file = SourceMap::new().add("equal.hgl", "Ts n").unwrap();
        let (pack, n) = (
            Location::new(file, Span::new(0, 2)),
            Location::new(file, Span::new(3, 4)),
        );
        let bond = Type::Named {
            widths: None,
            name: "Bond".into(),
            module: 0,
            declaration: 0,
            kind: crate::NamedKind::Struct,
            arguments: Vec::new(),
        };
        let keyed = |ty: Type, part: &str| Type::Keyed(Box::new(ty), vec![part.into()]);
        let index = ConstantValue::Parameter {
            at: n,
            name: "n".into(),
        };
        let zero = Constant {
            text: "0".into(),
            value: ConstantValue::Int(0),
        };
        let member = Type::PackMember {
            pack,
            name: "Ts".into(),
            by_position: false,
            sequence: Some(vec![Type::Nullable(Box::new(keyed(bond.clone(), ".id")))]),
            key: Constant {
                text: "n".into(),
                value: index.clone(),
            },
        };
        let set = |ty: Type| Type::Set(Box::new(ty));
        let types = [
            member.clone(),
            set(member.clone()),
            keyed(member.clone(), "type"),
            set(Type::Tuple(vec![
                keyed(member.clone(), "type"),
                member.clone(),
            ])),
            Type::list(member.clone(), None),
            Type::Atomic(Box::new(member.clone())),
            set(Type::Atomic(Box::new(member.clone()))),
            Type::Dict {
                key: Box::new(member.clone()),
                value: Box::new(member.clone()),
            },
        ];
        let given = Argument::Constant(zero.clone());
        let equated = EqualConstants::new(vec![(index, zero.value)]);
        for ty in &types {
            let wanted = substitute(
                ty,
                &[(n, &given)],
                &|_, _, _, _| None,
                &|_| None,
                None,
                None,
            );
            assert_eq!(equated.placed_in(ty), Some(wanted), "{ty}");
        }
        assert_eq!(
            equated.placed_in(&member),
            Some(Type::Nullable(Box::new(bond)))
        );
    }
}
