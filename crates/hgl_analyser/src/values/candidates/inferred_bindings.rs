//! What a candidate's generic parameters become in one trial: inferred from
//! the requested result, the arguments and the written options, and put in
//! place in its signature (GEN-2, GEN-5, GEN-12). Part of [`super`], which
//! asks it for each candidate it takes.

use super::*;

/// A candidate as a call takes it: itself where it has no generic
/// parameter, and otherwise with each resolved (GEN-2) and put in
/// place. `None` when the call does not say what one of them is, or
/// does not fit the candidate's parameters at all.
///
/// GEN-5: "Match candidates against the requested output before
/// inputs". GEN-12: "A prior binding constrains every later occurrence
/// in declared parameter order." An argument whose type is not known
/// all the way down, `null`, `.member` or `[]`, says nothing.
///
/// The arguments keep the places the call wrote. The caller gives them their
/// entries once it knows the packs that callbacks reflect (FN-8b).
///
/// `defaults` gives the constant a generic value parameter's default
/// comes to, with what is found for the others, and whether it fails for
/// the call (GEN-2). The typer reads the constants the call supplies
/// or takes from an operator default (GEN-8).
/// `converting` supplies the typer in the pass that tries the forms a
/// parameter can take of an argument (ERR-12, ERR-15).
#[allow(clippy::type_complexity)]
pub(super) fn instance<'s>(
    typer: &Typer<'_>,
    signature: &'s Signature,
    (module, declaration): (usize, &Declaration),
    (given, bound): (&[Given], &[Place]),
    (wanted, listed): (&Wanted, Option<&Type>),
    (widens, defaults, converting): (
        &dyn Fn(&Type, &Type) -> bool,
        &defaults::CandidateDefault<'_>,
        Option<(
            &Typer<'_>,
            ArgumentForms,
            (&[bool], &[bool]),
            &dyn Fn(&GenericParameter, &Type) -> bool,
        )>,
    ),
    choose: &mut dyn FnMut([Option<ResultBinding>; 3]) -> ResultBinding,
) -> Option<TakenCandidate<'s>> {
    let generics = &signature.generics;
    let mut trial = TakenCandidate {
        decided_by: Vec::new(),
        signature: Cow::Borrowed(signature),
        generics: Vec::new(),
        type_packs: Vec::new(),
        bound: bound.to_vec(),
        defaulted: Vec::new(),
        failed_option: false,
        nullable_result_fallback: false,
        whole_generics: None,
        callbacks: Vec::new(),
        inferred_inputs: None,
        ambiguous_literal: None,
    };
    if generics.is_empty() {
        return Some(trial);
    }
    let (mut found, mut type_packs, nullable_result_fallback, decided_by) = candidate_bindings(
        typer,
        signature,
        (module, declaration),
        (given, bound),
        (wanted, listed),
        (widens, converting),
        choose,
    )?;
    let own: Vec<Location> = generics.iter().map(|generic| generic.at).collect();
    trial.decided_by = decided_by;
    trial.failed_option = fit_option_values(
        typer,
        signature,
        (given, bound),
        wanted.callback.as_ref(),
        &own,
        &mut found,
    )?;
    let defaulted = typer.settle_candidate_omitted(
        declaration,
        generics,
        (&type_packs, &[]),
        &own,
        defaults,
        &mut found,
    );
    // GEN-2d, GEN-31: with a default's size, an equality can capture a pack.
    let call = (declaration, signature, given, bound, wanted);
    packs::capture_solved(typer, call, &mut found, &mut type_packs)?;
    typer.give_struct_fields(generics, &mut found, None);
    let resolved: Vec<Argument> = found.into_iter().collect::<Option<_>>()?;
    let map: Vec<(Location, &Argument)> = own.iter().copied().zip(&resolved).collect();
    let pack_types = PackTypes::new(generics, &type_packs);
    let program = typer.env.program;
    let mut taken = signature.clone();
    for parameter in &mut taken.parameters {
        if type_pack(parameter, generics).is_none() {
            let ty = pack_types.project(&parameter.ty, &map).ok()?;
            parameter.ty = placed(program.normalize_keys(ty), &own);
        }
    }
    // A generic value parameter's type may name another generic
    // parameter: the `T` of `<T, const fallback: T>`.
    for (generic, argument) in taken.generics.iter_mut().zip(&resolved) {
        if let GenericKind::Value(ty) = &mut generic.kind {
            *ty = placed(substitute_within(ty, &map), &own);
        } else if generic.kind == GenericKind::Plain
            && let Argument::Constant(value) = argument
            && let Some(ty) = crate::constant::given_type(program, &value.value)
        {
            // GEN-13a.4, GEN-6f: the supplied value determines the
            // parameter's type in this candidate instance alone.
            generic.kind = GenericKind::Value(ty);
        }
    }
    // GEN-2b, GEN-5: a candidate is admitted only where what the call's
    // types say a value parameter is has the type it declares. A value the
    // call writes, or a default, is held to that type where it is read.
    for (index, generic) in taken.generics.iter().enumerate() {
        let written = bound.contains(&Place::Generic(index))
            || defaulted.contains(&index)
            || wanted.callback.as_ref().is_some_and(|callback| {
                callback
                    .values
                    .iter()
                    .any(|value| value.name == generic.name)
            });
        if !written
            && let GenericKind::Value(expected) = &generic.kind
            && let Argument::Constant(value) = &resolved[index]
        {
            // GEN-5: candidate_bindings tries the requested result first.
            let slot_type = |pattern: &Type, actual: &Type| {
                typer.inferred_slot_type(generic.at, pattern, actual, &pack_types)
            };
            let result_slot = signature.result.as_ref().and_then(|result| {
                if let Some(listed) = listed {
                    return slot_type(result, listed);
                }
                let (pattern, actual, _) =
                    result_match(result, wanted.place?, wanted.explicit_result);
                slot_type(pattern, actual)
            });
            let slot = result_slot.or_else(|| {
                given.iter().zip(bound).find_map(|(given, place)| {
                    let Place::Parameter(slot) = place else {
                        return None;
                    };
                    slot_type(&signature.parameters[*slot].ty, &given.value.ty)
                })
            });
            if typer.unfit_inferred(&value.value, slot, expected).is_some() {
                return None;
            }
        }
    }
    taken.result = taken
        .result
        .as_ref()
        .map(|result| {
            let projected = pack_types.project(result, &map);
            projected.map(|ty| placed(program.normalize_keys(ty), &own))
        })
        .transpose()
        .ok()?;
    trial.signature = Cow::Owned(taken);
    trial.generics = resolved;
    trial.type_packs = type_packs;
    trial.defaulted = defaulted;
    trial.nullable_result_fallback = nullable_result_fallback;
    Some(trial)
}

/// GEN-2d, GEN-6f, GEN-16h: fit written options before resolving defaults.
/// Return whether a written option failed (ERR-9).
fn fit_option_values(
    typer: &Typer<'_>,
    signature: &Signature,
    (given, bound): (&[Given], &[Place]),
    callback: Option<&CallbackRequest<'_>>,
    own: &[Location],
    found: &mut [Option<Argument>],
) -> Option<bool> {
    let mut failed_option = false;
    for (index, generic) in signature.generics.iter().enumerate() {
        if found[index].is_none() {
            continue;
        }
        // GEN-13a: a plain parameter has the type of its place.
        let Some(ty) = callable_value_pattern(typer.env.program, signature, index) else {
            continue;
        };
        let ty = &ty;
        let expected = || super::super::inference::generic_value_place(ty, own, found);
        let value = if let Some(option) = callback.and_then(|request| {
            request
                .values
                .iter()
                .find(|option| option.name == generic.name)
        }) {
            option.fit(typer, &expected()).ok()?
        } else if let Some(position) = bound
            .iter()
            .position(|place| *place == Place::Generic(index))
            && given[position].node.is_some()
            && (crate::type_facts::mentions_any(ty)
                || given[position]
                    .constant
                    .as_ref()
                    .is_some_and(|read| read.failed.contains(ty)))
        {
            let argument = &given[position];
            // EXPR-5: both written calls and requirement witnesses take
            // the type found by the candidate's output and operands.
            match typer.option_constant(argument, Some(&expected()))? {
                Ok(value) => value,
                // UNIT-13: written calls keep their own diagnostics, including
                // a failure at the declaration of a named constant. Only a
                // requirement witness can expose a new ERR-9 here.
                // One of a plain parameter keeps the type it was read in.
                Err(_)
                    if argument.constant.is_none()
                        || generic.kind == GenericKind::Value(Type::Unknown) =>
                {
                    continue;
                }
                Err(Fault::Failed) => {
                    failed_option = true;
                    continue;
                }
                Err(_) => return None,
            }
        } else {
            continue;
        };
        let Some(Argument::Constant(option)) = &mut found[index] else {
            return None;
        };
        option.value = value;
    }
    Some(failed_option)
}

/// GEN-2b, GEN-12: after the result and operands, each generic
/// option can bind types and sizes in its own pattern. Follow declaration
/// order even where the call names the options in another order.
fn infer_option_bindings(
    generics: &[GenericParameter],
    (given, bound): (&[Given], &[Place]),
    callback: Option<&CallbackRequest<'_>>,
    found: &mut [Option<Argument>],
) {
    for (index, generic) in generics.iter().enumerate() {
        let GenericKind::Value(ty) = &generic.kind else {
            continue;
        };
        if let Some(position) = bound
            .iter()
            .position(|&place| place == Place::Generic(index))
        {
            let option = &given[position];
            let actual = if option.constant.is_some()
                && let Some(node) = &option.node
            {
                let mut actual = option.ty().clone();
                super::super::inference::counted_option(ty, node.view(), &mut actual);
                actual
            } else {
                super::super::inference::counted(ty, &option.value, option.ty().clone())
            };
            infer(ty, &actual, generics, found);
        } else if let Some(option) = callback.and_then(|request| {
            request
                .values
                .iter()
                .find(|option| option.name == generic.name)
        }) {
            infer(ty, &option.ty, generics, found);
        }
    }
}

/// GEN-2, TYPE-10: a fixed-list candidate can infer its extent
/// from the number of entries in the written sequence.
fn counted_input(pattern: &Type, given: &Given, actual: &Type) -> Option<Type> {
    if given.by_place {
        // EXPR-9, GEN-2: a candidate supplies the collection
        // reading before its element parameters are known.
        let collection = super::super::fit::collected(pattern, &given.value, actual.clone());
        Some(super::super::inference::counted(
            pattern,
            &given.value,
            collection,
        ))
    } else if given.retried
        && given.explicit.is_some()
        && super::super::fit::unsized_at_sized_pattern(pattern, actual)
    {
        Some(super::super::inference::counted(
            pattern,
            &given.value,
            actual.clone(),
        ))
    } else {
        None
    }
}

impl Typer<'_> {
    /// GEN-5d, FN-12: schema probes and candidate inference see the same
    /// held value for a lifted argument. Temporal candidates keep the wire.
    pub(in crate::values) fn held_candidate_input(
        &self,
        arg: &Given,
        value_candidate: bool,
    ) -> Option<Type> {
        if !value_candidate || arg.by_place || arg.explicit.is_some() {
            return None;
        }
        let ty = arg.ty();
        let special = |part: &Type| matches!(part, Type::Atomic(_) | Type::RollingWindow { .. });
        // TYPE-14: a struct field can make the outer mark one of omission.
        let present = self.omission_removed(ty);
        if (present == ty && !ty.any_part(&special, &|_| false))
            || !(self.composes(&arg.value) || super::super::fit::is_callback_operand(&arg.value))
        {
            return None;
        }
        Some(super::super::held::held_type(self.env.program, present))
    }
}

/// Infer a candidate's generic parameters from the requested result and
/// the arguments known so far. Unresolved parameters can still provide
/// the known parts of a function template (FN-17, GEN-2, GEN-6).
#[allow(clippy::type_complexity)]
pub(super) fn candidate_bindings(
    typer: &Typer<'_>,
    signature: &Signature,
    (module, declaration): (usize, &Declaration),
    (given, bound): (&[Given], &[Place]),
    (wanted, listed): (&Wanted, Option<&Type>),
    (widens, converting): (
        &dyn Fn(&Type, &Type) -> bool,
        Option<(
            &Typer<'_>,
            ArgumentForms,
            (&[bool], &[bool]),
            &dyn Fn(&GenericParameter, &Type) -> bool,
        )>,
    ),
    choose: &mut dyn FnMut([Option<ResultBinding>; 3]) -> ResultBinding,
) -> Option<(
    Vec<Option<Argument>>,
    Vec<hir::TypePackArgument>,
    bool,
    Vec<Option<usize>>,
)> {
    let generics = &signature.generics;
    let value_candidate = declaration.kind.role() == Some(Role::Value);
    let mut found = binding::written_values(typer, signature, (given, bound), wanted);
    if Some(module) == typer.env.program.core() && declaration.name == "convert" {
        listed::bind_enum_destination(signature, wanted, &mut found);
    }
    // GEN-5: "Match candidates against the requested output before
    // inputs". The `V` of core's `get<V>(store: GlobalState, const key:
    // str) -> V` is the `i64?` that `get<i64?>(global_state, key)`
    // writes (core's CAP-6).
    let open_result = listed::bind_listed(listed, signature, &mut found);
    let result = signature.result.as_ref();
    let result = result.zip(wanted.place.filter(|_| listed.is_none()));
    // GEN-2b, TYPE-9: an argument, in the form tried here, that makes the `T`
    // of an `atomic<T>` result a nullable goes before an `i64?` place.
    let open_atomic = result
        .filter(|_| !wanted.explicit_result)
        .and_then(|(_, place)| Some((atomic_result_input(signature, place, &found)?, place)));
    let result_fallback = result
        .filter(|_| open_atomic.is_none())
        .and_then(|(result, place)| {
            infer_from_place(result, place, wanted.explicit_result, generics, &mut found)
        });
    let program = typer.env.program;
    let candidate = (signature, declaration);
    let fixed = listed::fix_key_parts(program, candidate, wanted.said, &mut found);
    if let Some(said) = wanted.said
        && let Some((_, Some(operator))) = declaration.kind.candidate()
        && let Some(Detail::Callable(public)) = program.modules[operator.module]
            .details
            .get(operator.declaration)
    {
        let declared = &program.modules[operator.module].declarations[operator.declaration];
        listed::bind_written_types(program, signature, (declared, public), said, &mut found);
    }
    // The generic parameters an argument decided: what the call writes,
    // or its place expects, is not widened (GEN-2).
    let mut by_argument = vec![false; generics.len()];
    let mut decided_by = vec![None; generics.len()];
    // OPS-2 compares lists "whatever the size of each": core's `eq_<T>` and
    // `ne_<T>` take such a pair until core has `compare_` of lists (OPS-14).
    let sizes_compare = Some(module) == typer.env.program.core()
        && matches!(declaration.name.as_str(), "eq_" | "ne_");
    let mut contextual = Vec::new();
    let mut type_packs = Vec::new();
    let mut tuple_inputs = Vec::new();
    // Every input that can say what a type pack is, in declared order.
    let mut pack_inputs: Vec<(Type, Type)> = Vec::new();
    let packs: Vec<Location> = (generics.iter())
        .filter(|generic| is_pack(generic))
        .map(|generic| generic.at)
        .collect();
    // GEN-5, GEN-17: the result can give a tuple literal its place.
    // Only inputs can supply the reflected pack itself.
    let mut reflected_slots = Vec::new();
    for parameter in &signature.parameters {
        if let Type::Function(template) = &parameter.ty
            && let Some(reflects) = &template.named_pack
            && let Some(slot) = generics
                .iter()
                .position(|generic| generic.at == reflects.at)
        {
            if reflected_slots.contains(&slot) {
                continue;
            }
            if found[slot].is_some() {
                let slots: Vec<_> = bound.iter().map(|place| place.parameter()).collect();
                // GEN-5, EXPR-5: a sibling pack may be supplied by a
                // later input. Keep the requested places provisionally
                // until all inputs have been inferred and fitted.
                if super::super::shared_packs::operator_tuple(signature, &slots, slot)
                    .is_none_or(|(_, argument)| !given[argument].by_place)
                {
                    found[slot] = None;
                }
            }
            reflected_slots.push(slot);
        }
    }
    // GEN-5d: keep these alive through the tuple equations. A temporal
    // candidate always sees the original connection.
    let held: Vec<_> = given
        .iter()
        .map(|arg| typer.held_candidate_input(arg, value_candidate))
        .collect();
    for (index, parameter) in signature.parameters.iter().enumerate() {
        let arguments = given.iter().zip(&held).zip(bound).enumerate().filter_map(
            |(position, (arg, place))| {
                (place.parameter() == Some(index)).then_some((position, arg))
            },
        );
        if let Some(generic) = type_pack(parameter, generics) {
            let mut entries = Vec::new();
            for (position, (argument, (given, read))) in arguments.enumerate() {
                if given.by_place && given.explicit.is_none() {
                    contextual.push((generic, argument));
                }
                if !whole(given.ty()) && !given.by_place {
                    return None;
                }
                let key = given
                    .key
                    .name()
                    .map_or(hir::PackKey::Position(position), |name| {
                        hir::PackKey::Name(name.to_string())
                    });
                entries.push((key, read.as_ref().unwrap_or(given.ty()).clone()));
            }
            // GEN-32. Leave a named pack open for the tuple equations.
            if parameter.pack != Some(Pack::Named) {
                found[generic] = Some(Argument::Type(Type::Unknown));
            }
            type_packs.push(hir::TypePackArgument::keyed(generic, entries));
            continue;
        }
        for (position, (given, read)) in arguments {
            let actual = read
                .as_ref()
                .filter(|_| given.type_evidence)
                .unwrap_or_else(|| given.inference_type());
            // ERR-12: even a written nullable can supply its payload for inference.
            let actual = match converting {
                Some((typer, forms, (payload_parameters, kept_whole), rejects_form))
                    if matches!(actual, Type::Nullable(_))
                        || given.explicit.is_none() && !given.by_place =>
                {
                    // GEN-2: the first argument decides a bare parameter.
                    // A payload may meet that place when the whole form fails.
                    if whole(actual)
                        && let Some(index) = bare_parameter(&parameter.ty, generics)
                        && found[index].is_none()
                        && payload_parameters.get(index) == Some(&true)
                    {
                        infer_payload(
                            actual,
                            (forms, kept_whole.get(index) == Some(&true)),
                            |ty| rejects_form(&generics[index], ty),
                            choose,
                        )
                    } else {
                        typer.inference_input(
                            &parameter.ty,
                            actual,
                            generics,
                            &found,
                            result_fallback,
                        )
                    }
                }
                _ => actual,
            };
            widen_inputs(
                &[(&parameter.ty, actual)],
                generics,
                &by_argument,
                &mut found,
                widens,
            );
            // GEN-2b, conditions 3 and 5: an argument of another size than the
            // one that decided the parameter is not admitted.
            if !given.by_place
                && !sizes_compare
                && resized_list(&parameter.ty, actual, generics, &by_argument, &found)
            {
                return None;
            }
            if super::super::inference::has_tuple_equation(&parameter.ty, generics) {
                tuple_inputs.push((&parameter.ty, actual));
            }
            let before: Vec<bool> = found.iter().map(Option::is_some).collect();
            // FN-3, TYPE-9: an ordinary value wired into a temporal
            // candidate's `atomic<V>` place says what V is.
            let payload = (!value_candidate && typer.wires_constant(&parameter.ty, &given.value))
                .then(|| field_value_type(&parameter.ty));
            let pattern = payload.as_ref().unwrap_or(&parameter.ty);
            // GEN-5g, TYPE-10: count a wired list at its payload type.
            // Brackets alone cannot turn into a set or dictionary (EXPR-9).
            let counted = if payload.is_some() && given.by_place {
                Some(super::super::inference::counted(
                    pattern,
                    &given.value,
                    actual.clone(),
                ))
            } else {
                counted_input(&parameter.ty, given, actual)
            };
            let input = counted.as_ref().unwrap_or(actual);
            let pattern = typer.success_pattern(pattern, &given.value, input);
            infer_key_parts(program, pattern, input, generics, &fixed, &mut found);
            infer(pattern, input, generics, &mut found);
            if packs.iter().any(|&at| mentions(pattern, &[at])) {
                pack_inputs.push((pattern.clone(), input.clone()));
            }
            for (generic, was) in before.into_iter().enumerate() {
                if !was && found[generic].is_some() {
                    by_argument[generic] = true;
                    decided_by[generic] = Some(position);
                }
            }
            if let Some((index, place)) = open_atomic
                && found[index].is_some()
            {
                settle_atomic_result(signature, place, index, &mut found);
                by_argument[index] = false;
            }
        }
    }
    if let Some((index, place)) = open_atomic {
        settle_argument_tuples(&tuple_inputs, generics, &mut found, &mut by_argument);
        settle_atomic_result(signature, place, index, &mut found);
        by_argument[index] = false;
    }
    settle_argument_tuples(&tuple_inputs, generics, &mut found, &mut by_argument);
    widen_inputs(&tuple_inputs, generics, &by_argument, &mut found, widens);
    // GEN-2b (item 4), GEN-5: a tuple known in part, `(1, null)`, decides no
    // pack. A later input that is whole does, and where there is none the
    // pack is unresolved, so the candidate is not admitted. A callback that
    // reflects the pack supplies its types below (GEN-17).
    let decides = |slot: usize| !reflected_slots.contains(&slot);
    let inputs = || pack_inputs.iter().map(|(of, given)| (of, given)).collect();
    reopen_where(generics, &mut found, decides, inputs, infer_whole_packs);
    for pack in super::super::inference::tuple_pack_bindings(
        generics,
        &mut found,
        &typer.env.signature.generics,
    ) {
        let reflected = reflected_slots.contains(&pack.parameter);
        let pack = packs::bind_tuple_pack(
            typer,
            signature,
            (given, bound),
            wanted.named_spread,
            reflected,
            pack,
        )?;
        type_packs.retain(|other| other.parameter != pack.parameter);
        type_packs.push(pack);
    }
    for pack in &type_packs {
        found[pack.parameter] = Some(Argument::Type(Type::Unknown));
    }
    for slot in reflected_slots {
        found[slot] = Some(Argument::Type(Type::Unknown));
    }
    type_packs.sort_by_key(|pack| pack.parameter);
    infer_option_bindings(
        generics,
        (given, bound),
        wanted.callback.as_ref(),
        &mut found,
    );
    // GEN-6: "An option that selects among candidates is a generic
    // value parameter". One that neither the call nor an argument's
    // type says anything of takes its default (GEN-2). GEN-6: "a
    // candidate whose option has none is admitted only when the call
    // gives it."
    // Keep the payload binding for admission and ranking. A nullable
    // place alone leaves the bare result unresolved (GEN-2).
    let provisional_result = result_fallback.and_then(|(result, place)| {
        let provisional = match place {
            Type::Nullable(_) => {
                bare_parameter(result, generics).filter(|&index| found[index].is_none())
            }
            _ => None,
        };
        infer(
            result,
            not_null(Some(place)).unwrap_or(place),
            generics,
            &mut found,
        );
        provisional
    });
    // GEN-10: reflected packs are known before a positive existential
    // equality chooses its first binding. Unresolved non-pack arguments
    // remain placeholders during this projection.
    let owner = &typer.env.program.modules[module];
    // A preliminary static-argument trial has only the inputs that do
    // not depend on the bare callback. Reflect its keys on the complete
    // pass after the candidate has resolved it (FN-17, GEN-17).
    let pending_callback = given.iter().any(|argument| {
        argument.dependent_callback.is_some()
            && !matches!(argument.value.kind, ExprKind::StaticCallable(_))
    });
    if reflects(owner, signature) && !pending_callback {
        let provisional = typer.arguments_for_reflection(owner, declaration, signature, &found);
        let slots: Vec<_> = bound
            .iter()
            .zip(given)
            .map(|(place, argument)| {
                let slot = place.parameter()?;
                // Read a candidate-only anonymous callback before
                // checking its reflected suffix (FN-17, GEN-17).
                let unread_reflection = argument.by_function
                    && matches!(argument.value.kind, ExprKind::Unread)
                    && matches!(&signature.parameters[slot].ty,
                        Type::Function(template) if template.named_pack.is_some())
                    && argument
                        .node
                        .as_ref()
                        .is_some_and(|node| node.ungrouped().lambda());
                (!unread_reflection).then_some(slot)
            })
            .collect();
        let reflected = operator_packs(
            typer.env.program,
            (module, signature),
            &provisional,
            given,
            &slots,
        )
        .ok()?;
        typer
            .hold_reflected_packs(
                signature,
                given,
                &slots,
                (reflected.packs, reflected.reflectors),
                &mut type_packs,
                declaration.kind.role(),
            )
            .ok()?;
        type_packs.sort_by_key(|pack| pack.parameter);
    }
    // FN-8b: a callback's names can have put the entries in another order.
    let places = packs::keyed_places(signature, &type_packs, given, bound);
    let bound = &places[..];
    let contextual: Vec<(usize, usize)> = (contextual.into_iter())
        .filter_map(|(generic, argument)| match places[argument] {
            Place::Pack(_, entry) => Some((generic, entry)),
            _ => None,
        })
        .collect();
    let own = |found: &mut [Option<Argument>]| {
        if !contextual.is_empty() && reflects(owner, signature) {
            typer.bind_before_literal_fit(declaration, generics, &type_packs, &contextual, found);
        } else {
            typer.bind_by_requirement(declaration, generics, &type_packs, found);
        }
    };
    let call = (declaration, signature, given, bound, wanted);
    let bind = |found: &mut [Option<Argument>]| typer.bind_in_turn(call, &type_packs, found, &own);
    // GEN-3: a positive equality can solve the result without the
    // nullable place's guess. Keep the original admission bindings
    // when that trial does not resolve the result.
    let solved_result = provisional_result.is_some_and(|index| {
        let mut evidence = found.clone();
        evidence[index] = None;
        bind(&mut evidence);
        if evidence[index].is_none() {
            return false;
        }
        found = evidence;
        true
    });
    if !solved_result {
        bind(&mut found);
    }
    if let Some((index, listed)) = open_result
        && found[index].is_none()
    {
        found[index] = Some(Argument::Type(listed.clone()));
        bind(&mut found);
    }
    packs::capture_solved(typer, call, &mut found, &mut type_packs)?;
    Some((
        found,
        type_packs,
        provisional_result.is_some() && !solved_result,
        decided_by,
    ))
}

/// ERR-12 and ERR-15: a result of a nullable value can supply the
/// success or its required value. A candidate's condition can rule
/// out one form for this binding independently of its other bindings.
fn infer_payload<'t>(
    actual: &'t Type,
    (forms, kept_whole): (ArgumentForms, bool),
    rejects: impl Fn(&Type) -> bool,
    choose: &mut dyn FnMut([Option<ResultBinding>; 3]) -> ResultBinding,
) -> &'t Type {
    let keep = !rejects(actual);
    if forms == ArgumentForms::ConstrainedPayload && keep {
        return actual;
    }
    match actual {
        Type::Result { value, .. } => {
            let required = match value.as_ref() {
                Type::Nullable(required) => Some(required.as_ref()),
                _ => None,
            };
            let success = (!rejects(value)).then_some(value.as_ref());
            let required = required.filter(|ty| !rejects(ty));
            if forms == ArgumentForms::ConstrainedPayload {
                return success.or(required).unwrap_or(actual);
            }
            let options = [
                keep.then_some(ResultBinding::Whole),
                success.map(|_| ResultBinding::Success),
                required.map(|_| ResultBinding::RequiredSuccess),
            ];
            match options.into_iter().flatten().count() {
                0 => actual,
                1 => success.or(required).unwrap_or(actual),
                _ => match choose(options) {
                    ResultBinding::Whole => actual,
                    ResultBinding::Success => value,
                    ResultBinding::RequiredSuccess => {
                        required.expect("required form was available")
                    }
                },
            }
        }
        Type::Nullable(value) if !rejects(value) => {
            // GEN-5: where a tie refused this read, the reading without
            // it is tried after the one with it.
            if kept_whole
                && keep
                && choose([
                    Some(ResultBinding::Success),
                    Some(ResultBinding::Whole),
                    None,
                ]) == ResultBinding::Whole
            {
                return actual;
            }
            value
        }
        _ => actual,
    }
}
