//! What a candidate's parameters and result make of its operator's (GEN-6,
//! GEN-10, GEN-17), and whether the result promises a success. Part of
//! [`super`].

use super::*;
use crate::declared::{names_one_of, result_types_differ, same_type, substitute_with_packs};
use crate::substitution::{PackPlace, expanded_pack, infer_type_occurrences, pack_place};
use crate::types::Parameter;
use crate::values::dependent_packs::{
    covers_widths, reflect, reflected_argument, reflected_bounds,
};
use crate::values::fit::uninferred;
use crate::values::pack_lengths::{indexed_member, names_inputs_of};
use crate::values::shared_packs::reflected_widths;
use crate::values::unification::same_argument;

/// GEN-6 and GEN-17: a reflected result uses the corresponding pack
/// in the candidate's callback parameter, including a shared option key.
/// Without the pack or key, only that member's type is still open.
/// GEN-10: an exact homogeneous pack supplies its tuple elements.
fn result_in_candidate(
    result: &Type,
    public: &Signature,
    candidate: &Signature,
    bindings: &[(Location, &Argument)],
    parameters: &ParameterTypes<'_>,
) -> Type {
    let member = |at, _: &str, key: &Constant| {
        let symbolic = parameters
            .packs
            .get(&at)
            .and_then(|pack| reflected_member(public, candidate, pack, key));
        parameters.member((public, candidate), at, key, symbolic)
    };
    let sequence = |at| parameters.sequence(public, at);
    // Bound the expansion before allocating it. A pack the result does
    // not refer to cannot affect the weight of the result.
    let pack_weight = parameters
        .tuple_pack
        .as_ref()
        .filter(|pack| names_one_of(result, &[pack.at]))
        .map_or(1, |pack| pack.count.saturating_mul(weight(pack.element)))
        .max(captured_weight(&parameters.captured))
        .max(captured_weight(&parameters.reflected));
    substitute_with_packs(result, bindings, &member, &sequence, pack_weight)
}

/// GEN-10d: a tuple or struct binds a sequence, including any forwarded packs.
fn captured_types(
    public: &Signature,
    captured: &[hir::TypePackArgument],
    at: Location,
) -> Option<Vec<Type>> {
    captured
        .iter()
        .find(|pack| public.generics[pack.parameter].at == at)
        .map(hir::TypePackArgument::expanded_types)
}

/// Bound the cost of substituting the largest captured sequence.
fn captured_weight(captured: &[hir::TypePackArgument]) -> usize {
    captured
        .iter()
        .map(|pack| pack.types.iter().map(weight).fold(1, usize::saturating_add))
        .max()
        .unwrap_or(1)
}

/// A reflected member written in the candidate's pack and option scope.
fn reflected_member(
    public: &Signature,
    candidate: &Signature,
    pack: &ReflectedPack,
    key: &Constant,
) -> Option<Type> {
    let mut key = key.clone();
    if let ConstantValue::Parameter { at, name } = &key.value
        && let Some(option) = public.generics.iter().find(|option| option.at == *at)
    {
        let given = candidate.generics.iter().find(|given| {
            given.name == *name
                && matches!((&option.kind, &given.kind),
                    (GenericKind::Value(ty), GenericKind::Value(given_ty))
                    if same_type(ty, given_ty) == Some(true))
        })?;
        key.value = ConstantValue::Parameter {
            name: given.name.clone(),
            at: given.at,
        };
    }
    if matches!(
        key.value,
        ConstantValue::Unknown | ConstantValue::Unevaluated
    ) {
        return None;
    }
    Some(Type::PackMember {
        pack: pack.at,
        name: pack.name.clone(),
        key,
        by_position: false,
        sequence: None,
    })
}

/// What a comparison reads of a parameter or of a generic value.
#[derive(Clone, Copy)]
pub(in crate::values) struct Typed<'a> {
    pub(in crate::values) name: &'a str,
    pub(in crate::values) at: Location,
    pub(in crate::values) ty: &'a Type,
    /// GEN-13b: the other types that the `requires` states for a generic value,
    /// as `type(N) == str && type(N) == U` does. Each is its type as `ty` is.
    pub(in crate::values) also: &'a [Type],
}

impl<'a> Typed<'a> {
    fn parameter(parameter: &'a Parameter) -> Self {
        Self {
            name: &parameter.name,
            at: parameter.at,
            ty: &parameter.ty,
            also: &[],
        }
    }

    /// `None` for a generic parameter that is no value.
    fn generic_value(generic: &'a GenericParameter) -> Option<Self> {
        let GenericKind::Value(ty) = &generic.kind else {
            return None;
        };
        Some(Self {
            name: &generic.name,
            at: generic.at,
            ty,
            also: &[],
        })
    }
}

/// GEN-13b: a candidate's generic value that is written without a type, and the
/// types that one reading of its `requires` gives it, one for each term that
/// speaks of them. The first is the type that the reading's signature writes.
pub(in crate::values) type StatedValue = (Location, Vec<Type>);

/// An operator's parameter, or its generic value, beside the one a candidate
/// has in its place.
#[derive(Clone, Copy)]
pub(in crate::values) struct Input<'a> {
    pub(in crate::values) parameter: Typed<'a>,
    pub(in crate::values) given: Typed<'a>,
    /// Whether the operator's is a value pack of a type pack, `xs: ...Ts`.
    pub(in crate::values) type_pack: bool,
}

/// Why a candidate's parameters do not stand beside its operator's.
pub(in crate::values) enum Unpaired<'a> {
    /// The candidate has no parameter in this one's place.
    Missing(&'a Parameter),
    /// One of the two is a pack that the other is not (GEN-6a).
    Pack {
        parameter: &'a Parameter,
        given: &'a Parameter,
    },
    /// GEN-17: the candidate reflects one pack of its operator as two.
    Reflected(&'a Parameter),
}

impl Unpaired<'_> {
    /// Where the parameter is that prevents a consistent binding.
    fn at(&self) -> Location {
        match self {
            Self::Missing(parameter) | Self::Reflected(parameter) => parameter.at,
            Self::Pack { given, .. } => given.at,
        }
    }
}

/// The inputs of a candidate and its operator, and the packs they share.
struct PairedInputs<'a> {
    inputs: Vec<Input<'a>>,
    packs: HashMap<Location, &'a ReflectedPack>,
    tuple_pack: Option<HomogeneousPack<'a>>,
}

/// GEN-6a: each parameter of `public` beside the one `candidate` has for it.
fn paired_inputs<'a>(
    public: &'a Signature,
    candidate: &'a Signature,
    role: Role,
) -> Result<PairedInputs<'a>, Unpaired<'a>> {
    let mut inputs = Vec::new();
    let mut packs = HashMap::new();
    let mut tuple_pack = None;
    for (parameter, slot) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(candidate))
    {
        let given = &candidate.parameters[slot.ok_or(Unpaired::Missing(parameter))?];
        if parameter.pack != given.pack {
            return Err(Unpaired::Pack { parameter, given });
        }
        if parameter.pack == Some(Pack::Positional) {
            tuple_pack = homogeneous_candidate_pack(public, candidate, parameter, given);
        }
        // The type reader has reported this non-ordinary input (TYPE-12).
        if matches!(given.ty, Type::Signal) && (role == Role::Value || given.configuration) {
            continue;
        }
        // Both templates reflect the same suffix of this callback.
        if let (Type::Function(expected), Type::Function(callback)) = (&parameter.ty, &given.ty)
            && expected.parameters.len() == callback.parameters.len()
            && let (Some(expected), Some(actual)) = (&expected.named_pack, &callback.named_pack)
            && packs
                .insert(expected.at, actual)
                .is_some_and(|previous: &ReflectedPack| previous.at != actual.at)
        {
            return Err(Unpaired::Reflected(given));
        }
        inputs.push(Input {
            parameter: Typed::parameter(parameter),
            given: Typed::parameter(given),
            type_pack: type_pack(parameter, &public.generics).is_some(),
        });
    }
    Ok(PairedInputs {
        inputs,
        packs,
        tuple_pack,
    })
}

/// GEN-2b, GEN-6b.1: each generic value of `public` beside the candidate's of
/// that name. With `operator only<const v: T, T>(x: T)`, the `v` of a candidate
/// says what `T` is as its `x` does, and a `const v: i64` is taken as an `i64`.
/// One that the candidate does not declare has nothing to compare.
fn paired_values<'a>(
    public: &'a Signature,
    candidate: &'a Signature,
    stated: &'a [StatedValue],
) -> impl Iterator<Item = Input<'a>> {
    let declared = public.generics.iter().filter_map(Typed::generic_value);
    declared.filter_map(|parameter| {
        let mut own = candidate.generics.iter().filter_map(Typed::generic_value);
        let mut given = own.find(|given| given.name == parameter.name)?;
        if let Some((_, types)) = stated.iter().find(|(at, _)| *at == given.at) {
            given.also = types.get(1..).unwrap_or_default();
        }
        Some(Input {
            parameter,
            given,
            type_pack: false,
        })
    })
}

/// GEN-6b: what the inputs of a candidate of an ordinary operator bind, all of
/// them together, with the inputs themselves. Its generic values come after
/// its parameters, and are compared as they are. The declaration check compares
/// each input with these bindings (`compared_inputs`), and the result and the
/// requirements are read with the same ones. A dispatch or a mesh has another
/// comparison: see [`parameter_types`]. `stated` are the values whose types the
/// `requires` of this reading of the candidate states.
pub(in crate::values) fn operator_types<'a>(
    public: &'a Signature,
    candidate: &'a Signature,
    stated: &'a [StatedValue],
    role: Role,
) -> Result<(ParameterTypes<'a>, Vec<Input<'a>>), Unpaired<'a>> {
    let PairedInputs {
        mut inputs,
        packs,
        tuple_pack,
    } = paired_inputs(public, candidate, role)?;
    inputs.extend(paired_values(public, candidate, stated));
    let mut arguments = operator_bindings(public, &inputs);
    normalized_binding(public, candidate, &mut arguments);
    let mut captured = crate::values::unification::tuple_pack_bindings(
        &public.generics,
        &mut arguments,
        &candidate.generics,
    );
    let reflected = reflected_packs(&written_packs(public, &inputs), &mut captured);
    let mut parameters =
        ParameterTypes::new(&public.generics, arguments, packs, tuple_pack, captured);
    parameters.reflected = reflected;
    Ok((parameters, inputs))
}

/// What the inputs give each of the operator's generic parameters, the first
/// input that reads it first. Two exceptions make the order of the inputs
/// immaterial. An `any` can stand for whatever type the others bind
/// (GEN-6b.4), so it is read last. And a `T?`, an `atomic<T>` or a `delta<T>`
/// can be the type that a `T` is too (TYPE-9, TYPE-14, TYPE-16): with a `T?`
/// taken as `i64` and a `T` as `i64?`, both are `i64?`.
fn operator_bindings(public: &Signature, inputs: &[Input<'_>]) -> Vec<Option<Argument>> {
    let mut arguments = vec![None; public.generics.len()];
    let (boxed, typed): (Vec<&Input<'_>>, Vec<&Input<'_>>) = inputs.iter().partition(|input| {
        matches!(
            not_null(Some(input.given.ty)),
            Some(Type::Scalar(Scalar::Any))
        )
    });
    // Each type that stands where a type parameter does, with its pattern.
    let mut readings: Vec<(Location, &Type, Type)> = Vec::new();
    for input in &typed {
        let pattern = input.parameter.ty;
        let mut scratch = vec![None; public.generics.len()];
        infer_type_occurrences(
            pattern,
            input.given.ty,
            &public.generics,
            &mut scratch,
            &mut |at, ty| readings.push((at, pattern, ty.clone())),
        );
    }
    for input in typed.into_iter().chain(boxed) {
        let mut reading = vec![None; public.generics.len()];
        infer(
            input.parameter.ty,
            input.given.ty,
            &public.generics,
            &mut reading,
        );
        for (known, next) in arguments.iter_mut().zip(reading) {
            if known.is_none() {
                *known = next;
            }
        }
    }
    for (generic, argument) in public.generics.iter().zip(&mut arguments) {
        if matches!(generic.kind, GenericKind::Pack { .. }) {
            continue;
        }
        for (_, _, wrapped) in readings.iter().filter(|(at, ..)| *at == generic.at) {
            let Some(Argument::Type(known)) = argument else {
                break;
            };
            let absorbs = |(at, pattern, ty): &(Location, &Type, Type)| {
                *at == generic.at && *ty == *known && has_wrapped(pattern, *at, wrapped)
            };
            if wraps(wrapped, known) && readings.iter().any(absorbs) {
                *known = wrapped.clone();
            }
        }
    }
    arguments
}

/// Whether `ty` is `inner` in one of the wrappers that a type has only once.
fn wraps(ty: &Type, inner: &Type) -> bool {
    matches!(ty, Type::Nullable(of) | Type::Atomic(of) | Type::Delta(of) if **of == *inner)
}

/// Whether `pattern` holds the parameter `at` in the wrapper that `wrapped` has.
fn has_wrapped(pattern: &Type, at: Location, wrapped: &Type) -> bool {
    pattern.any_part(
        &|part| match (part, wrapped) {
            (Type::Nullable(of), Type::Nullable(_))
            | (Type::Atomic(of), Type::Atomic(_))
            | (Type::Delta(of), Type::Delta(_)) => {
                matches!(&**of, Type::Parameter { at: named, .. } if *named == at)
            }
            _ => false,
        },
        &|_| false,
    )
}

/// Bind the generics of a dispatch or a mesh, or of an operator at a call, from
/// the corresponding candidate parameters, which have to agree exactly. For GEN-39b the selector
/// contributes its applied parent. On a conflict return the location of the
/// input that prevented a consistent binding.
pub(in crate::values) fn parameter_types<'a>(
    public: &'a Signature,
    candidate: &'a Signature,
    role: Role,
    selector_parents: Option<&(Location, Vec<Type>)>,
) -> Result<ParameterTypes<'a>, Location> {
    let mut arguments = vec![None; public.generics.len()];
    let mut from_parameter = arguments.clone();
    let mut inputs = Vec::new();
    let mut parents = Vec::new();
    let paired = paired_inputs(public, candidate, role).map_err(|unpaired| unpaired.at())?;
    for Input {
        parameter, given, ..
    } in paired.inputs
    {
        let alternatives = selector_parents
            .filter(|(at, _)| *at == given.at)
            .map_or_else(
                || std::slice::from_ref(given.ty),
                |(_, parents)| parents.as_slice(),
            );
        if let [actual] = alternatives {
            infer(parameter.ty, actual, &public.generics, &mut from_parameter);
            inputs.push((parameter.ty, actual, given.at));
        } else {
            // GEN-39b.2: only common bindings constrain the other inputs.
            // Keep each parent's own reading for the GEN-6b check below.
            for (index, actual) in alternatives.iter().enumerate() {
                let mut reading = vec![None; public.generics.len()];
                infer(parameter.ty, actual, &public.generics, &mut reading);
                if index == 0 {
                    from_parameter.clone_from(&reading);
                } else {
                    for (shared, next) in from_parameter.iter_mut().zip(&reading) {
                        if !matches!((&*shared, next), (Some(a), Some(b)) if same_argument(a, b) == Some(true))
                        {
                            *shared = None;
                        }
                    }
                }
                parents.push(((parameter.ty, actual, given.at), reading));
            }
        }
        for (known, next) in arguments.iter_mut().zip(&mut from_parameter) {
            if let Some(next) = next.take() {
                match known {
                    Some(previous) if same_argument(previous, &next) != Some(true) => {
                        return Err(given.at);
                    }
                    Some(_) => {}
                    None => *known = Some(next),
                }
            }
        }
    }
    if selector_parents.is_none() {
        normalized_binding(public, candidate, &mut arguments);
    }
    let captured = crate::values::unification::tuple_pack_bindings(
        &public.generics,
        &mut arguments,
        &candidate.generics,
    );
    // GEN-6b: a sibling can supply N in a parent's N + 1. Fill only
    // missing slots so repeats still use this particular parent's types.
    for (input, reading) in &parents {
        let complete = reading
            .iter()
            .zip(&arguments)
            .map(|(local, shared)| local.as_ref().or(shared.as_ref()));
        check_bindings(
            public,
            candidate,
            (&paired.packs, &captured),
            complete,
            true,
            std::slice::from_ref(input),
        )?;
    }
    check_bindings(
        public,
        candidate,
        (&paired.packs, &captured),
        arguments.iter().map(Option::as_ref),
        selector_parents.is_some(),
        &inputs,
    )?;
    Ok(ParameterTypes::new(
        &public.generics,
        arguments,
        paired.packs,
        paired.tuple_pack,
        captured,
    ))
}

/// GEN-6d: infer from the promised payload when an implementation
/// guarantees success or a non-null value.
pub(in crate::values) fn success_pattern<'a>(pattern: &'a Type, result: &Type) -> &'a Type {
    let pattern = match (pattern, result) {
        (Type::Nullable(_), Type::Nullable(_)) => pattern,
        (Type::Nullable(inner), _) => inner.as_ref(),
        _ => pattern,
    };
    match (pattern, result) {
        (Type::Result { value, error }, actual)
            if **error == Type::Error && !matches!(actual, Type::Result { .. }) =>
        {
            value.as_ref()
        }
        _ => pattern,
    }
}

/// GEN-6d, TYPE-9, TYPE-16: matching the payload of an idempotent
/// wrapper can strip one layer from the binding. Accept the candidate's
/// reading only if it reproduces every input mentioning that parameter.
fn normalized_binding(
    public: &Signature,
    candidate: &Signature,
    arguments: &mut [Option<Argument>],
) {
    let (Some(pattern), Some(result)) = (&public.result, &candidate.result) else {
        return;
    };
    if !result.any_part(
        &|part| matches!(part, Type::Atomic(_) | Type::Delta(_)),
        &|_| false,
    ) {
        return;
    }
    let mut proposed = vec![None; public.generics.len()];
    infer(
        success_pattern(pattern, result),
        result,
        &public.generics,
        &mut proposed,
    );
    for (index, alternative) in proposed.into_iter().enumerate() {
        let Some(proposed @ Argument::Type(Type::Atomic(_) | Type::Delta(_))) = alternative else {
            continue;
        };
        if !matches!(&arguments[index], Some(current) if current != &proposed) {
            continue;
        }
        let at = public.generics[index].at;
        let bindings: Vec<_> = public
            .generics
            .iter()
            .zip(arguments.iter())
            .filter_map(|(generic, arg)| {
                Some((
                    generic.at,
                    if generic.at == at {
                        &proposed
                    } else {
                        arg.as_ref()?
                    },
                ))
            })
            .collect();
        let mut normalizes = false;
        let reproduced = public.parameters.iter().zip(public.candidate_parameters(candidate))
            .filter(|(input, _)| mentions(&input.ty, &[at]))
            .all(|(input, slot)| {
                normalizes |= input.ty.any_part(
                    &|ty| matches!(ty, Type::Atomic(inner) | Type::Delta(inner) if mentions(inner, &[at])),
                    &|_| false,
                );
                slot.is_some_and(|slot| same_type(
                    &substitute_within(&input.ty, &bindings),
                    &candidate.parameters[slot].ty,
                ) == Some(true))
            });
        if reproduced && normalizes {
            arguments[index] = Some(proposed);
        }
    }
}

/// GEN-6b: use the bindings of this reading for both repeated parameters
/// and expressions that depend on another argument.
fn check_bindings<'a>(
    public: &Signature,
    candidate: &Signature,
    pack_inputs: (&HashMap<Location, &ReflectedPack>, &[hir::TypePackArgument]),
    arguments: impl Iterator<Item = Option<&'a Argument>>,
    dispatch: bool,
    inputs: &[(&Type, &Type, Location)],
) -> Result<(), Location> {
    let bindings: Vec<_> = public
        .generics
        .iter()
        .zip(arguments)
        .filter_map(|(generic, argument)| Some((generic.at, argument?)))
        .collect();
    let values: Vec<_> = bindings
        .iter()
        .filter_map(|&(at, argument)| matches!(argument, Argument::Constant(_)).then_some(at))
        .collect();
    // Inference retains the first binding within an input and does not
    // solve equations. Once all inputs have contributed, check repeats
    // and expressions before trusting the bindings for diagnostics.
    for &(pattern, given, at) in inputs {
        if !needs_binding_check(pattern, &bindings, &values) {
            continue;
        }
        let bound = bound_input(
            public,
            candidate,
            &bindings,
            pack_inputs,
            (&|_, _, symbolic| symbolic, 1),
            pattern,
            dispatch.then_some(given),
        )
        .ok_or(at)?;
        if same_type(&bound, given) != Some(true) {
            return Err(at);
        }
    }
    Ok(())
}

/// The type of the member of a pack at a key, from its symbolic form.
type MemberOf<'a> = dyn Fn(Location, &Constant, Option<Type>) -> Option<Type> + 'a;

/// GEN-17: express the callback and references to its members in the
/// candidate's scope. Operator trials retain their own pack bounds. `member`
/// gives a member's type from the one that the candidate's own pack makes of
/// it, if one does, and comes with the weight of the heaviest type it gives.
fn bound_input(
    public: &Signature,
    candidate: &Signature,
    bindings: &[(Location, &Argument)],
    pack_inputs: (&HashMap<Location, &ReflectedPack>, &[hir::TypePackArgument]),
    (member, member_weight): (&MemberOf<'_>, usize),
    pattern: &Type,
    dispatch_input: Option<&Type>,
) -> Option<Type> {
    let (packs, captured) = pack_inputs;
    let member = |at, _: &str, key: &Constant| {
        let symbolic = packs
            .get(&at)
            .and_then(|pack| reflected_member(public, candidate, pack, key));
        member(at, key, symbolic)
    };
    let mut bound = substitute_with_packs(
        pattern,
        bindings,
        &member,
        &|at| captured_types(public, captured, at),
        captured_weight(captured).max(member_weight),
    );
    if let Type::Function(callback) = &mut bound
        && let Some(pack) = &mut callback.named_pack
        && let Some(actual) = packs.get(&pack.at)
    {
        // GEN-10c, GEN-39b.7: bounds may be on the generic, the
        // reflection or both. Compare them before changing pack scope.
        if let Some(Type::Function(given)) = dispatch_input
            && let Some(reflected) = &given.named_pack
        {
            let effective = |pack: &ReflectedPack, signature: &Signature| {
                let bounds = signature
                    .generics
                    .iter()
                    .find(|g| g.at == pack.at)
                    .map_or(pack.bounds, |g| reflected_bounds(pack, g));
                reflected_widths(signature, pack.at, bounds)
            };
            if !covers_widths(effective(reflected, candidate), effective(pack, public)) {
                return None;
            }
            pack.bounds = reflected.bounds;
        }
        pack.at = actual.at;
        pack.name.clone_from(&actual.name);
    }
    Some(bound)
}

/// What a candidate's parameters bind of the operator's generic parameters.
pub(in crate::values) struct ParameterTypes<'a> {
    pub(in crate::values) arguments: Vec<Argument>,
    packs: HashMap<Location, &'a ReflectedPack>,
    pub(in crate::values) captured: Vec<hir::TypePackArgument>,
    /// See [`reflected_packs`]. Empty for a dispatch and a mesh.
    reflected: Vec<hir::TypePackArgument>,
    /// The candidate's own packs that its `requires` says something more of, so
    /// that a member of one can be another type too.
    pub(in crate::values) limited: Vec<Location>,
    tuple_pack: Option<HomogeneousPack<'a>>,
}

/// GEN-17: what each callback of the candidate writes itself of a pack that
/// its operator reflects there: `Ps` is an `i64` where the candidate takes an
/// `fn(...{Ps})` as an `fn(i64)`. One that reflects a pack of its own after
/// its written inputs is `forwarded_from` that pack.
fn written_packs(public: &Signature, inputs: &[Input<'_>]) -> Vec<hir::TypePackArgument> {
    inputs
        .iter()
        .filter_map(|input| {
            let (Type::Function(template), Type::Function(given)) =
                (input.parameter.ty, input.given.ty)
            else {
                return None;
            };
            let at = template.named_pack.as_ref()?.at;
            let index = public
                .generics
                .iter()
                .position(|generic| generic.at == at)?;
            let entries = reflect(template, input.given.ty);
            let mut pack = reflected_argument(index, template, input.given.ty, entries);
            pack.forwarded_from = given.named_pack.as_ref().map(|pack| pack.at);
            Some(pack)
        })
        .collect()
}

/// GEN-2, GEN-17: one binding for each pack that callbacks reflect. A tuple or
/// a callback that is written whole decides its types, in place of one that
/// holds a pack of the candidate. Such a binding is among `captured` too, as
/// every pack whose sequence is known. Otherwise it is what the tuple or the
/// first callback writes, with the candidate's pack after it.
///
/// The first callback names the entries (GEN-17a). A `Position` key is of an
/// entry that it leaves unnamed: the function given is free to name it
/// (FN-17b.2). An entry after a pack of the candidate has no key.
fn reflected_packs(
    written: &[hir::TypePackArgument],
    captured: &mut Vec<hir::TypePackArgument>,
) -> Vec<hir::TypePackArgument> {
    let mut reflected: Vec<hir::TypePackArgument> = Vec::new();
    for first in written {
        let index = first.parameter;
        if reflected.iter().any(|pack| pack.parameter == index) {
            continue;
        }
        let tuple = captured.iter().position(|pack| pack.parameter == index);
        let callbacks = written.iter().filter(|pack| pack.parameter == index);
        let mut pack = tuple
            .map(|at| &captured[at])
            .into_iter()
            .chain(callbacks)
            .find(|pack| pack.forwarded_from.is_none())
            .or(tuple.map(|at| &captured[at]))
            .unwrap_or(first)
            .clone();
        // `tuple<i64, ...Us>` has the inputs of `fn(i64, ...{Us})`.
        if let [source] = pack.tuple_sources[..]
            && let Some((last, before)) = pack.types.split_last()
            && matches!(last, Type::Parameter { at, .. } if *at == source)
            && before.iter().all(|ty| pack.element_source(ty).0.is_none())
        {
            pack.types.pop();
            pack.tuple_sources.clear();
        }
        let keyed = pack
            .types
            .iter()
            .position(|ty| pack.element_source(ty).0.is_some())
            .unwrap_or(pack.types.len());
        pack.keys = (0..keyed)
            .map(|at| match first.keys.get(at) {
                Some(name @ hir::PackKey::Name(_)) => name.clone(),
                _ => hir::PackKey::Position(at),
            })
            .collect();
        if pack.forwarded_from.is_none() {
            match tuple {
                Some(at) => captured[at] = pack.clone(),
                None => captured.push(pack.clone()),
            }
        }
        reflected.push(pack);
    }
    reflected
}

/// GEN-10c: the widths that `signature` admits for its type pack at `at`,
/// wherever it writes the bounds.
pub(in crate::values) fn pack_widths(signature: &Signature, at: Location) -> (u64, Option<u64>) {
    let declared = signature.generics.iter().find_map(|generic| {
        let GenericKind::Pack { minimum, maximum } = generic.kind else {
            return None;
        };
        (generic.at == at).then_some((minimum, maximum))
    });
    reflected_widths(signature, at, declared.unwrap_or((0, None)))
}

/// Whether an entry of a pack that callbacks reflect has no name yet.
fn has_free_name(pack: &hir::TypePackArgument) -> bool {
    pack.keys
        .iter()
        .any(|key| matches!(key, hir::PackKey::Position(_)))
}

impl<'a> ParameterTypes<'a> {
    /// A generic parameter that no input decides stays open.
    fn new(
        generics: &[GenericParameter],
        arguments: Vec<Option<Argument>>,
        packs: HashMap<Location, &'a ReflectedPack>,
        tuple_pack: Option<HomogeneousPack<'a>>,
        captured: Vec<hir::TypePackArgument>,
    ) -> Self {
        Self {
            arguments: arguments
                .into_iter()
                .zip(generics)
                .map(|(argument, generic)| argument.unwrap_or_else(|| uninferred(generic)))
                .collect(),
            packs,
            captured,
            reflected: Vec::new(),
            limited: Vec::new(),
            tuple_pack,
        }
    }
}

impl ParameterTypes<'_> {
    /// GEN-6b: public parameters paired with the candidate's arguments.
    pub(in crate::values) fn bindings(&self, public: &Signature) -> Vec<(Location, &Argument)> {
        public
            .generics
            .iter()
            .map(|g| g.at)
            .zip(&self.arguments)
            .collect()
    }

    /// The types that the inputs give the operator's pack `at`, where its
    /// result expands it (GEN-10, GEN-10d, GEN-17).
    fn sequence(&self, public: &Signature, at: Location) -> Option<Vec<Type>> {
        if let Some(pack) = self.tuple_pack.as_ref().filter(|pack| pack.at == at) {
            return Some(vec![pack.element.clone(); pack.count]);
        }
        captured_types(public, &self.captured, at).or_else(|| self.reflected_sequence(public, at))
    }

    /// GEN-6d, GEN-31.2: what a match of the candidate's `result` starts from.
    /// Each pack that the inputs resolve counts as the types it holds, so a
    /// pack beside it takes the rest. Every other parameter is open.
    pub(in crate::values) fn resolved_packs(
        &self,
        public: &Signature,
        candidate: &Signature,
        result: &Type,
    ) -> Vec<Option<Argument>> {
        // A pack with more types than the whole result has no place in it,
        // and its width can be too large to write out.
        let most = weight(result);
        let too_wide =
            |at| (self.tuple_pack.as_ref()).is_some_and(|pack| pack.at == at && pack.count > most);
        // A value pack of the candidate, `...Zs`, is one expansion there.
        let forwarded = |argument: &Argument| match argument {
            Argument::Type(ty) if expanded_pack(ty, &candidate.generics).is_some() => {
                Some(vec![ty.clone()])
            }
            _ => None,
        };
        (public.generics.iter().zip(&self.arguments))
            .map(|(generic, argument)| {
                if !matches!(generic.kind, GenericKind::Pack { .. }) || too_wide(generic.at) {
                    return None;
                }
                self.sequence(public, generic.at)
                    .or_else(|| forwarded(argument))
                    .map(|types| Argument::Type(Type::Tuple(types)))
            })
            .collect()
    }

    /// GEN-6d: project the promised result, including absence and pack expansion.
    pub(in crate::values) fn projected_result(
        &self,
        public: &Signature,
        candidate: &Signature,
    ) -> Option<Type> {
        let bindings = self.bindings(public);
        let result = bind_result(public.result.as_ref(), &bindings)?;
        Some(result_in_candidate(
            result, public, candidate, &bindings, self,
        ))
    }

    /// GEN-6b.1: the type that an ordinary operator gives the parameter
    /// of `input`, in the candidate's scope. A generic parameter that no input
    /// decides keeps its name, and a member that nothing says is open.
    pub(in crate::values) fn operator_input(
        &self,
        public: &Signature,
        candidate: &Signature,
        input: &Input<'_>,
        fixed: &[Location],
    ) -> Type {
        let decided: Vec<_> = public
            .generics
            .iter()
            .zip(&self.arguments)
            .enumerate()
            .filter(|(index, (_, argument))| {
                !matches!(argument, Argument::Type(Type::Unknown | Type::Hole))
                    || self.captures(*index)
            })
            .map(|(_, (generic, argument))| (generic.at, argument))
            .collect();
        let mut bound = bound_input(
            public,
            candidate,
            &decided,
            (&self.packs, &self.captured),
            (
                &|at, key, symbolic| self.member((public, candidate), at, key, symbolic),
                captured_weight(&self.reflected),
            ),
            input.parameter.ty,
            None,
        )
        .unwrap_or(Type::Unknown);
        if let (Type::Function(bound), Type::Function(template), Type::Function(given)) =
            (&mut bound, input.parameter.ty, input.given.ty)
            && let Some(pack) = &template.named_pack
        {
            self.share_reflected((public, candidate), pack.at, bound, given, fixed);
        }
        bound
    }

    /// GEN-17: the type of the member at `key` of the operator's pack `at`,
    /// whose form in the candidate's own pack is `symbolic`. A member that a
    /// callback writes is known, and one that nothing says yet is open. `None`
    /// is for a key that the pack has not (GEN-17b.5).
    fn member(
        &self,
        (public, candidate): (&Signature, &Signature),
        at: Location,
        key: &Constant,
        symbolic: Option<Type>,
    ) -> Option<Type> {
        let open = || Some(symbolic.unwrap_or(Type::Hole));
        let Some(pack) = self.reflected_pack(public, at) else {
            return self
                .tuple_member((public, candidate), at, key)
                .unwrap_or_else(open);
        };
        // GEN-17a: a named input has its name for a key and no position, and
        // no entry of a reflected pack is counted from the end.
        if let Some(wanted) = hir::PackKey::from_constant(&key.value)
            && let Some(entry) = pack.keys.iter().position(|key| *key == wanted)
        {
            return pack.types.get(entry).cloned();
        }
        let whole = pack.forwarded_from.is_none();
        let missing = match &key.value {
            ConstantValue::Int(position) => {
                whole || usize::try_from(*position).map_or(true, |at| at < pack.keys.len())
            }
            // An entry without a name can have this one.
            ConstantValue::Str(_) => whole && !has_free_name(pack),
            _ => false,
        };
        if missing { None } else { open() }
    }

    /// GEN-6b.1, GEN-17b: the type at the position `key` of the operator's pack
    /// `at` that a tuple gives, or `Some(None)` where it has none. `None` where
    /// that is open: it can be past the end of a pack of the candidate, or the
    /// operator's pack takes named arguments too, whose keys are names.
    fn tuple_member(
        &self,
        (public, candidate): (&Signature, &Signature),
        at: Location,
        key: &Constant,
    ) -> Option<Option<Type>> {
        let ConstantValue::Int(position) = key.value else {
            return None;
        };
        let captured = |pack: &&hir::TypePackArgument| public.generics[pack.parameter].at == at;
        let pack = self.captured.iter().find(captured)?;
        if names_inputs_of(public, at) {
            return None;
        }
        let types = pack.expanded_types();
        let width = |entry: &Type| match entry {
            Type::Expansion { pack, .. } => pack_widths(candidate, *pack),
            _ => (1, Some(1)),
        };
        match pack_place(position, &types, &width) {
            PackPlace::Open => None,
            PackPlace::Missing => Some(None),
            PackPlace::Entry { at, key } => match &types[at] {
                // The member of a pack of the candidate: open where its
                // `requires` says more of the pack, or its keys can be names.
                Type::Expansion { pack, pattern } => {
                    let own = candidate.generics.iter().find(|own| own.at == *pack)?;
                    if self.limited.contains(pack) || names_inputs_of(candidate, *pack) {
                        return None;
                    }
                    let source = (*pack, own.name.clone());
                    Some(Some(indexed_member(
                        source,
                        key,
                        false,
                        Some(pattern.as_ref()),
                    )))
                }
                entry => Some(Some(entry.clone())),
            },
        }
    }

    /// What the callbacks make of the operator's pack `at`.
    fn reflected_pack(&self, public: &Signature, at: Location) -> Option<&hir::TypePackArgument> {
        self.reflected
            .iter()
            .find(|pack| public.generics[pack.parameter].at == at)
    }

    /// Whether a callback writes something of the operator's pack `at`.
    pub(in crate::values) fn reflects(&self, public: &Signature, at: Location) -> bool {
        self.reflected_pack(public, at).is_some()
    }

    /// GEN-6b.5: each pack of the operator that the inputs say something of,
    /// also one that is open after what a callback writes.
    pub(in crate::values) fn known_packs(&self) -> Vec<hir::TypePackArgument> {
        let open = self
            .reflected
            .iter()
            .filter(|pack| pack.forwarded_from.is_some() && !self.captures(pack.parameter));
        self.captured.iter().chain(open).cloned().collect()
    }

    /// GEN-10, GEN-17: what the callbacks make of the pack `at`, as it stands
    /// where the operator expands it: their inputs, and then the candidate's
    /// own pack where they reflect one.
    fn reflected_sequence(&self, public: &Signature, at: Location) -> Option<Vec<Type>> {
        let pack = self.reflected_pack(public, at)?;
        let source = pack.forwarded_from?;
        let name = pack.reflected.as_ref()?.forwarded.clone()?;
        let mut types = pack.types.clone();
        types.push(Type::Expansion {
            pack: source,
            pattern: Box::new(Type::Parameter { name, at: source }),
        });
        Some(types)
    }

    /// GEN-17a, FN-17b.2: the packs whose sequence is known, for a requirement
    /// that reads their keys. The name of an entry that the first callback
    /// leaves unnamed is still to come, and so are the keys of a pack that goes
    /// on with the candidate's own.
    pub(in crate::values) fn keyed_packs(&self) -> Vec<hir::TypePackArgument> {
        let reflects = |pack: &hir::TypePackArgument| {
            self.reflected
                .iter()
                .any(|own| own.parameter == pack.parameter)
        };
        let mut packs = self.captured.clone();
        packs.retain(|pack| pack.forwarded_from.is_none() || !reflects(pack));
        for pack in packs.iter_mut().filter(|pack| reflects(pack)) {
            let unnamed = |key: &hir::PackKey| matches!(key, hir::PackKey::Position(_));
            if let Some(start) = pack.keys.iter().position(unnamed) {
                let named = pack.keys[start..].iter().filter(|key| !unnamed(key));
                pack.pending_keys = Some(Box::new(hir::PendingPackKeys {
                    start,
                    present: named.cloned().collect(),
                    absent: Vec::new(),
                }));
            }
        }
        packs
    }

    /// GEN-6b.1, GEN-17: each callback that reflects a pack of the operator
    /// takes the inputs that the pack has. `bound` is the operator's type for
    /// the callback that the candidate writes as `given`. Names are not
    /// compared: the first callback gives the pack its keys (GEN-17a).
    ///
    /// A pack of the candidate is a sequence of its own, as each in `fixed` is.
    /// Of any other a condition of the candidate says more, so it can have the
    /// rest of the inputs where its bounds admit their number (GEN-10c).
    fn share_reflected(
        &self,
        (public, candidate): (&Signature, &Signature),
        at: Location,
        bound: &mut FunctionType,
        given: &FunctionType,
        fixed: &[Location],
    ) {
        let Some(pack) = self.reflected_pack(public, at) else {
            return;
        };
        let written = given
            .ordinary_parameters()
            .count()
            .saturating_sub(bound.ordinary_parameters().count());
        let limited = |at: &Location| !fixed.contains(at);
        let open = match (&given.named_pack, &pack.forwarded_from) {
            (Some(own), None) => {
                limited(&own.at)
                    && (pack.types.len().checked_sub(written)).is_some_and(|rest| {
                        let (low, high) = pack_widths(candidate, own.at);
                        let rest = rest as u64;
                        low <= rest && high.is_none_or(|high| rest <= high)
                    })
            }
            (own, Some(source)) => {
                limited(source) || own.as_ref().is_some_and(|own| limited(&own.at))
            }
            (None, None) => false,
        };
        let count = if open {
            written.min(pack.types.len())
        } else {
            pack.types.len()
        };
        bound.parameters.extend(
            pack.types[..count]
                .iter()
                .map(|ty| FunctionParameter::Fixed {
                    name: None,
                    ty: ty.clone(),
                }),
        );
        if open {
            return;
        }
        // A tuple that goes on after the candidate's pack is no callback's.
        match pack
            .forwarded_from
            .filter(|_| pack.tuple_sources.is_empty())
        {
            Some(source) => {
                let own = candidate.generics.iter().find(|own| own.at == source);
                if let (Some(named), Some(own)) = (&mut bound.named_pack, own) {
                    named.at = source;
                    named.name.clone_from(&own.name);
                }
            }
            None => bound.named_pack = None,
        }
    }

    /// Whether an input gives a whole sequence to the pack at `index`.
    pub(in crate::values) fn captures(&self, index: usize) -> bool {
        self.captured.iter().any(|pack| pack.parameter == index)
    }

    /// GEN-39b: compare dispatch inputs with the same GEN-17 pack
    /// correspondence used to infer the result.
    pub(in crate::values) fn dispatch_input(
        &self,
        public: &Signature,
        candidate: &Signature,
        bindings: &[(Location, &Argument)],
        pattern: &Type,
        given: &Type,
    ) -> Option<Type> {
        bound_input(
            public,
            candidate,
            bindings,
            (&self.packs, &self.captured),
            (&|_, _, symbolic| symbolic, 1),
            pattern,
            Some(given),
        )
    }
}

/// A candidate's positional pack of one element type, given to a type pack of
/// the operator (GEN-10).
pub(in crate::values) struct HomogeneousPack<'a> {
    at: Location,
    pub(in crate::values) count: usize,
    element: &'a Type,
}

/// A nonempty positional candidate pack of known cardinality can give
/// one concrete sequence of element types to a public type pack (GEN-10).
pub(in crate::values) fn homogeneous_candidate_pack<'a>(
    public: &Signature,
    candidate: &Signature,
    parameter: &Parameter,
    given: &'a Parameter,
) -> Option<HomogeneousPack<'a>> {
    let at = public.generics[type_pack(parameter, &public.generics)?].at;
    let (count, maximum) = given.pack_bounds;
    let (public_minimum, public_maximum) = pack_bounds(parameter, &public.generics, None);
    if count == 0
        || maximum != Some(count)
        || count < public_minimum
        || public_maximum.is_some_and(|maximum| count > maximum)
        || type_pack(given, &candidate.generics).is_some()
    {
        return None;
    }
    Some(HomogeneousPack {
        at,
        count: usize::try_from(count).ok()?,
        element: &given.ty,
    })
}

/// True where an input repeats an inferred binding or computes a constant
/// from a bound value parameter (GEN-2, GEN-6).
fn needs_binding_check(ty: &Type, inferred: &[(Location, &Argument)], values: &[Location]) -> bool {
    let seen = RefCell::new(HashSet::new());
    let repeated =
        |at| inferred.iter().any(|&(known, _)| known == at) && !seen.borrow_mut().insert(at);
    ty.any_part(
        &|part| matches!(part, Type::Parameter { at, .. } if repeated(*at)),
        &|constant| constant_needs_binding_check(&constant.value, &repeated, values),
    )
}

/// A literal composite can contain direct bindings as well as expressions
/// that use a binding inferred elsewhere.
fn constant_needs_binding_check(
    value: &ConstantValue,
    repeated: &dyn Fn(Location) -> bool,
    values: &[Location],
) -> bool {
    match value {
        ConstantValue::Parameter { at, .. } => repeated(*at),
        ConstantValue::List(elements) | ConstantValue::Tuple(elements) => elements
            .iter()
            .any(|element| constant_needs_binding_check(element, repeated, values)),
        _ => value.names_one_of(values),
    }
}

/// The public result fixed by these inputs can promise a result while the
/// implementation promises its successful payload (GEN-6). An independent
/// output generic supplies no such promise.
pub(in crate::values) fn guarantees_success(
    public: &Signature,
    candidate: &Signature,
    role: Role,
    requested: &Type,
) -> bool {
    let Some(implementation) = &candidate.result else {
        return false;
    };
    let Ok(parameters) = parameter_types(public, candidate, role, None) else {
        return false;
    };
    let Some(mut expected) = parameters.projected_result(public, candidate) else {
        return false;
    };
    if let Type::Nullable(inner) = expected {
        expected = *inner;
    }
    let Type::Result { value, error } = &expected else {
        return false;
    };
    **error == Type::Error
        && !result_types_differ(&expected, requested, &[])
        && same_type(&expected, implementation) != Some(true)
        && payload_fits(value, implementation, |left, right| {
            same_type(left, right) == Some(true)
        })
}

/// TYPE-14: a nullable payload also admits the value it contains.
pub(in crate::values) fn payload_fits(
    expected: &Type,
    actual: &Type,
    fits: impl Fn(&Type, &Type) -> bool,
) -> bool {
    fits(expected, actual) || matches!(expected, Type::Nullable(inner) if fits(inner, actual))
}

/// GEN-5c, GEN-6d, FN-17: a callback can expose the complete declared
/// result when its implementation guarantees the payload. A free output
/// parameter does not promise either wrapper.
pub(in crate::values) fn callback_result(
    public: &Signature,
    taken: &Signature,
    role: Role,
    requested: &Type,
) -> Option<Type> {
    let actual = taken.result.as_ref()?;
    if !matches!(requested, Type::Nullable(_) | Type::Result { .. }) || actual == requested {
        return None;
    }
    let parameters = parameter_types(public, taken, role, None).ok()?;
    let expected = parameters.projected_result(public, taken)?;
    if same_type(&expected, requested) != Some(true) {
        return None;
    }
    let fits = |left: &Type, right: &Type| same_type(left, right) == Some(true);
    let plain = payload_fits(requested, actual, fits);
    let success = matches!(not_null(Some(requested)),Some(Type::Result {value,error})
        if **error == Type::Error && payload_fits(value,actual,fits));
    (plain || success).then_some(expected)
}
