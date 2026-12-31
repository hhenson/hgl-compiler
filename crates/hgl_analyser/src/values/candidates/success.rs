//! What a candidate's parameters and result make of its operator's (GEN-6,
//! GEN-10, GEN-17), and whether the result promises a success. Part of
//! [`super`].

use super::*;
use crate::declared::{names_one_of, result_types_differ, same_type, substitute_with_packs};
use crate::types::Parameter;
use crate::values::dependent_packs::{covers_widths, reflected_bounds};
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
        Some(
            parameters
                .packs
                .get(&at)
                .and_then(|pack| reflected_member(public, candidate, pack, key))
                .unwrap_or(Type::Unknown),
        )
    };
    let sequence = |at| {
        if let Some(pack) = parameters.tuple_pack.as_ref().filter(|pack| pack.at == at) {
            return Some(vec![pack.element.clone(); pack.count]);
        }
        captured_types(public, &parameters.captured, at)
    };
    // Bound the expansion before allocating it. A pack the result does
    // not refer to cannot affect the weight of the result.
    let pack_weight = parameters
        .tuple_pack
        .as_ref()
        .filter(|pack| names_one_of(result, &[pack.at]))
        .map_or(1, |pack| pack.count.saturating_mul(weight(pack.element)))
        .max(captured_weight(&parameters.captured));
    substitute_with_packs(result, bindings, &member, &sequence, pack_weight)
}

/// GEN-10d: a tuple or struct binds a sequence, including any forwarded packs.
pub(super) fn captured_types(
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
pub(super) fn captured_weight(captured: &[hir::TypePackArgument]) -> usize {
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

/// Bind the operator's generics from the corresponding candidate parameters.
/// For GEN-39b the selector contributes its applied parent. On a conflict
/// return the location of the input that prevented a consistent binding.
pub(in crate::values) fn parameter_types<'a>(
    public: &Signature,
    candidate: &'a Signature,
    role: Role,
    selector_parents: Option<&(Location, Vec<Type>)>,
) -> Result<ParameterTypes<'a>, Location> {
    let mut arguments = vec![None; public.generics.len()];
    let mut from_parameter = arguments.clone();
    let mut inputs = Vec::new();
    let mut parents = Vec::new();
    let mut packs = HashMap::new();
    let mut tuple_pack = None;
    for (parameter, slot) in public
        .parameters
        .iter()
        .zip(public.candidate_parameters(candidate))
    {
        let given = &candidate.parameters[slot.ok_or(parameter.at)?];
        if parameter.pack != given.pack {
            return Err(given.at);
        }
        if parameter.pack == Some(Pack::Positional) {
            tuple_pack = homogeneous_candidate_pack(public, candidate, parameter, given);
        }
        // The type reader has reported this non-ordinary input (TYPE-12).
        if matches!(given.ty, Type::Signal) && (role == Role::Value || given.configuration) {
            continue;
        }
        // Both templates reflect the same suffix of this callback.
        if let (Type::Function(parameter), Type::Function(callback)) = (&parameter.ty, &given.ty)
            && parameter.parameters.len() == callback.parameters.len()
            && let (Some(expected), Some(actual)) = (&parameter.named_pack, &callback.named_pack)
            && packs
                .insert(expected.at, actual)
                .is_some_and(|previous: &ReflectedPack| previous.at != actual.at)
        {
            return Err(given.at);
        }
        let alternatives = selector_parents
            .filter(|(at, _)| *at == given.at)
            .map_or_else(
                || std::slice::from_ref(&given.ty),
                |(_, parents)| parents.as_slice(),
            );
        if let [actual] = alternatives {
            infer(&parameter.ty, actual, &public.generics, &mut from_parameter);
            inputs.push((&parameter.ty, actual, given.at));
        } else {
            // GEN-39b.2: only common bindings constrain the other inputs.
            // Keep each parent's own reading for the GEN-6b check below.
            for (index, actual) in alternatives.iter().enumerate() {
                let mut reading = vec![None; public.generics.len()];
                infer(&parameter.ty, actual, &public.generics, &mut reading);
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
                parents.push(((&parameter.ty, actual, given.at), reading));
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
            (&packs, &captured),
            complete,
            true,
            std::slice::from_ref(input),
        )?;
    }
    check_bindings(
        public,
        candidate,
        (&packs, &captured),
        arguments.iter().map(Option::as_ref),
        selector_parents.is_some(),
        &inputs,
    )?;
    Ok(ParameterTypes {
        arguments: arguments
            .into_iter()
            .map(|argument| argument.unwrap_or(Argument::Type(Type::Unknown)))
            .collect(),
        packs,
        tuple_pack,
        captured,
    })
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

/// GEN-17: express the callback and references to its members in the
/// candidate's scope. Operator trials retain their own pack bounds.
fn bound_input(
    public: &Signature,
    candidate: &Signature,
    bindings: &[(Location, &Argument)],
    pack_inputs: (&HashMap<Location, &ReflectedPack>, &[hir::TypePackArgument]),
    pattern: &Type,
    dispatch_input: Option<&Type>,
) -> Option<Type> {
    let (packs, captured) = pack_inputs;
    let member = |at, _: &str, key: &Constant| {
        packs
            .get(&at)
            .and_then(|pack| reflected_member(public, candidate, pack, key))
    };
    let mut bound = substitute_with_packs(
        pattern,
        bindings,
        &member,
        &|at| captured_types(public, captured, at),
        captured_weight(captured),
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
    tuple_pack: Option<HomogeneousPack<'a>>,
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
