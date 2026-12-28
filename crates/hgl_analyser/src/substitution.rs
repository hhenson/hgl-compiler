//! Putting arguments in the place of parameters: a type or a constant with
//! what a generic application gives its parameters and packs (GEN-2, GEN-10,
//! GEN-17, GEN-30), and how much the result weighs, which is bounded before it
//! is made (GEN-10, GEN-13d).
//!
//! A `type(e)` captured in what is specialized is read again with the
//! instance's arguments (TYPE-18): `Program::instance_query_type`, a door of
//! the layers, answers it.

use crate::constant::ConstantSubstitution;
use crate::values::InstanceQueries;
use easy_ext::ext;
use hgl_diagnostics::Location;

use crate::program::Program;
use crate::type_facts::{mentions, names_parameter};
use crate::types::{Argument, Constant, ConstantValue, Type};

/// Resolve a bound query by checking it, or by reading its lowered identity.
pub(crate) type QueryResolver<'a> = dyn Fn(Location, &[(Location, Argument)]) -> Option<Type> + 'a;

type PackMember<'a> = dyn Fn(Location, &str, &Constant) -> Option<Type> + 'a;
type PackMemberPositioned<'a> = dyn Fn(Location, &str, &Constant, bool) -> Option<Type> + 'a;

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
            _ => unreachable!("only a descriptor calls this projection"),
        };
        Constant {
            text: constant.text.clone(),
            value: constant.value.substituted_with_types(
                &|at| given(at).map(|given| given.value.clone()),
                &descriptor,
            ),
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
        Type::Keyed(inner, parts) => match part(inner).without_key_parts() {
            Type::Nullable(base) => Type::Nullable(Box::new(Type::Keyed(base, parts.clone()))),
            base => Type::Keyed(Box::new(base), parts.clone()),
        },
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
            name,
            module,
            declaration,
            arguments,
            kind,
        } => Type::Named {
            name: name.clone(),
            module: *module,
            declaration: *declaration,
            kind: *kind,
            arguments: arguments
                .iter()
                .flat_map(|argument| {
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
                })
                .collect(),
        },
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
                    parameter == at && !matches!(argument, Argument::Type(Type::Unknown))
                }),
                Some(Type::Unknown) => true,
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
        | Type::Unknown => ty.clone(),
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

/// GEN-17: a key can settle from the fixed end it counts from.
pub(crate) fn fixed_pack_position(key: &ConstantValue, sequence: &[Type]) -> Option<usize> {
    let ConstantValue::Int(index) = *key else {
        return None;
    };
    let position = crate::hir::resolve_index(index, sequence.len())?;
    let crossed = if index < 0 {
        &sequence[position..]
    } else {
        &sequence[..=position]
    };
    (!crossed
        .iter()
        .any(|ty| matches!(ty, Type::Expansion { .. })))
    .then_some(position)
}

/// GEN-17a: an integer key is missing once the sequence has a fixed
/// length and the key lies outside it.
pub(crate) fn missing_pack_position(key: &ConstantValue, sequence: &[Type]) -> bool {
    matches!(key, ConstantValue::Int(index)
        if crate::hir::resolve_index(*index, sequence.len()).is_none())
        && !sequence
            .iter()
            .any(|ty| matches!(ty, Type::Expansion { .. }))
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
    expanded(
        pattern,
        (at, false),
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
    (substituted_weight(pattern, &[], &pack, Some((at, 1))) <= WEIGHT)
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

/// The most a type may weigh once arguments stand for its parameters.
/// A type weighs one for itself and for each type inside it.
pub(crate) const WEIGHT: usize = 10_000;

/// How much a type weighs: one for itself and for each type inside it.
/// A query's captured types are copies, and each is charged.
pub(crate) fn weight(ty: &Type) -> usize {
    let sum = |types: &mut dyn Iterator<Item = usize>| types.fold(1, usize::saturating_add);
    match ty {
        Type::Named { arguments, .. } => sum(&mut arguments.iter().map(argument_weight)),
        Type::Tuple(elements)
        | Type::PackMember {
            sequence: Some(elements),
            ..
        } => sum(&mut elements.iter().map(weight)),
        Type::List { element, .. } => sum(&mut std::iter::once(weight(element))),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. }
        | Type::RollingWindow { value: inner, .. } => sum(&mut std::iter::once(weight(inner))),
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
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => 1,
    }
}

/// How much a generic argument weighs: a type as [`weight`] has it, and
/// a constant as [`constant_weight`] has it.
pub(crate) fn argument_weight(argument: &Argument) -> usize {
    match argument {
        Argument::Type(ty) => weight(ty),
        Argument::Constant(constant) => constant_weight(&constant.value),
        Argument::NoResult => 1,
    }
}

/// TYPE-18: a constant weighs one, and also each type it holds: a type
/// value, the types a deferred query captured, and those of its parts.
fn constant_weight(value: &ConstantValue) -> usize {
    let sum = |parts: &mut dyn Iterator<Item = usize>| parts.fold(1, usize::saturating_add);
    match value {
        ConstantValue::Type(ty) => sum(&mut std::iter::once(weight(ty))),
        ConstantValue::InstanceTypeQuery { bindings, .. } => sum(&mut bindings
            .iter()
            .map(|(_, argument)| argument_weight(argument))),
        ConstantValue::List(parts) | ConstantValue::Tuple(parts) => {
            sum(&mut parts.iter().map(constant_weight))
        }
        ConstantValue::Constructed { from: part, .. }
        | ConstantValue::Field(part, _)
        | ConstantValue::Octets { read: part, .. }
        | ConstantValue::Unary(_, part) => sum(&mut std::iter::once(constant_weight(part))),
        ConstantValue::Binary(_, first, second)
        | ConstantValue::Entry(first, second)
        | ConstantValue::RangeLength(first, second) => {
            sum(&mut [constant_weight(first), constant_weight(second)].into_iter())
        }
        _ => 1,
    }
}

/// A generic argument with what `map` gives in place: a type with its
/// parameters replaced, a constant that is a generic value parameter
/// replaced by the constant given for it, and one that holds such a
/// parameter, `N + 1` or `[N]`, worked out with it.
pub(crate) fn placed(argument: &Argument, map: &[(Location, &Argument)]) -> Argument {
    placed_with(argument, map, &|ty| substitute_within(ty, map))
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
            ConstantValue::Type(ty) => Argument::Constant(Constant {
                text: constant.text.clone(),
                value: ConstantValue::Type(Box::new(project(ty))),
            }),
            ConstantValue::Parameter { at, .. } => given(*at)
                .map(|given| Argument::Constant(given.clone()))
                .unwrap_or_else(|| argument.clone()),
            value => Argument::Constant(Constant {
                text: constant.text.clone(),
                value: value.substituted(&|at| given(at).map(|given| given.value.clone())),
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
    match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            ..
        } => {
            program.normalize_key_arguments(*module, *declaration, arguments);
            for argument in arguments {
                if let Argument::Type(ty) = argument {
                    normalize_named_keys(program, ty);
                }
            }
        }
        Type::Tuple(items) => items
            .iter_mut()
            .for_each(|ty| normalize_named_keys(program, ty)),
        Type::Dict { key, value }
        | Type::Result {
            value: key,
            error: value,
        } => {
            normalize_named_keys(program, key);
            normalize_named_keys(program, value);
        }
        Type::List { element, .. }
        | Type::Set(element)
        | Type::Nullable(element)
        | Type::Atomic(element)
        | Type::Delta(element)
        | Type::Keyed(element, _)
        | Type::Expansion {
            pattern: element, ..
        } => normalize_named_keys(program, element),
        _ => {}
    }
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
        if ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false) {
            normalize_named_keys(self, &mut ty);
        }
        ty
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
        value: &ConstantValue,
        map: &[(Location, &Argument)],
    ) -> ConstantValue {
        let placed = value.substituted_with_types(
            &|at| {
                map.iter().find_map(|(own, given)| match given {
                    Argument::Constant(given) if *own == at => Some(given.value.clone()),
                    _ => None,
                })
            },
            &|descriptor| self.specialize_query(descriptor, map),
        );
        crate::constant::fold_instance_operation(placed, self)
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
        || substituted_weight(ty, map, pack, None) > WEIGHT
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
        && substituted_weight(ty, map, pack, None) <= WEIGHT;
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
fn note_size_failure() {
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
/// past the bound costs no more to weigh than one at it.
fn substituted_weight(
    ty: &Type,
    map: &[(Location, &Argument)],
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    single: Option<(Location, usize)>,
) -> usize {
    let own = |ty: &Type| substituted_weight(ty, map, pack, single);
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
                substituted_weight(pattern, map, pack, Some((*at, weight(each))))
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
                .map_or(1, |(_, argument)| argument_weight(argument)),
        },
        Type::Named { arguments, .. } => {
            sum(&mut arguments.iter().map(|argument| match argument {
                Argument::Type(ty) => spread(ty),
                other => argument_weight(other),
            }))
        }
        Type::Tuple(elements)
        | Type::PackMember {
            sequence: Some(elements),
            ..
        } => sum(&mut elements.iter().map(spread)),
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
        | Type::Unknown => 1,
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
}
