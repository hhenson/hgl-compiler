//! GEN-6 declaration checks for a candidate's parameter modifiers, result
//! and its operator's requirements, and the candidates of a member or an
//! index read that no read selects (GEN-19). The signature pass runs these
//! before bodies are typed.

use super::candidates::{
    Input, InputScope, ParameterTypes, StatedValue, Unpaired, compared_inputs, in_instance,
    missing_type_parameter, operator_types, parameter_types, payload_fits,
};
use super::equal_types::{EqualTypes, Slots, combinations};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location, Severity};

use super::requirements::{RequirementSource, conjoined_terms};
use crate::body::Slot;
use crate::body::terms::Predicate;
use crate::constant::{Constants, Scope};
use crate::declared::{
    MemberTypes, lone_parameter, mentions, result_types_differ, substitute_within,
    symbolic_argument,
};
use crate::hir::TypePackArgument;
use crate::program::{Declaration, OperatorRef, Program, Role};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, FunctionParameter, GenericKind, GenericParameter,
    NamedKind, Scalar, Signature, Type,
};
use crate::{codes, error};

use super::forms::index_collection;
use super::forms::is_row;
use super::places::owner_shape;
use super::requirements::declared_condition;
use super::tables::BareReaders;

mod dispatch;
mod ties;
pub(crate) use ties::{CoreTies, warn_ties};
#[cfg(test)]
pub(crate) use ties::{take_admissions, take_core_searches};

/// Report contradictions that follow from the candidates' declarations.
/// Their ties are [`warn_ties`]'s.
pub(crate) fn check_candidate_contracts(program: &Program, diagnostics: &mut Diagnostics) {
    dispatch::selectors(program, diagnostics);
    let constants = Constants::default();
    // Index written types once per module, including imported operators.
    let tables: Vec<_> = program
        .modules
        .iter()
        .map(|_| std::cell::OnceCell::new())
        .collect();
    let readers =
        |i: usize| tables[i].get_or_init(|| BareReaders::new(program, &program.modules[i]));
    let mut key_structs = dispatch::KeyStructs::default();
    for (index, module) in program.modules.iter().enumerate() {
        for (candidate, detail) in module.declarations.iter().zip(&module.details) {
            let (Some((role, Some(operator))), Detail::Callable(signature)) =
                (candidate.kind.candidate(), detail)
            else {
                continue;
            };
            let declared_in = &program.modules[operator.module];
            let declared = &declared_in.declarations[operator.declaration];
            let Some(Detail::Callable(public)) = declared_in.details.get(operator.declaration)
            else {
                continue;
            };
            if shadowed(module, candidate, diagnostics)
                || declaration_has_error(program, candidate, diagnostics)
                || declaration_has_error(program, declared, diagnostics)
            {
                continue;
            }
            // GEN-39b, GEN-40: a dispatch and a mesh judge their candidates here.
            // The path of a mesh is no option of a candidate (MESH-9).
            let choice = dispatch::Choice::of(declared.kind);
            let written = public.for_candidates();
            let public = &*written;
            if choice.is_some_and(|choice| !choice.is_formed(public)) {
                continue;
            }
            let judged = choice.map_or(Ok(None), |choice| {
                dispatch::candidate(choice, program, candidate, signature, public)
            });
            let parents = match judged {
                Ok(parents) => parents,
                Err(problem) => {
                    diagnostics.emit(problem.with_related(declared.at, "the public declaration"));
                    continue;
                }
            };
            if parents.is_some() {
                key_structs.record(program, operator, candidate.at);
            }
            if let Some(problem) = modifier_problem(public, signature)
                .or_else(|| core_read(program, (index, candidate, signature), operator, declared))
                .or_else(|| unnamed_type(program, (candidate, signature), (declared, public)))
            {
                diagnostics.emit(problem);
                continue;
            }
            let payloads = output_payloads(public, signature);
            let signature = payloads.as_ref().unwrap_or(signature);
            // GEN-13b: a candidate for several types is judged for each reading of
            // its `requires`: the inputs, the result and the operator's `requires`.
            let judge = |signature: &Signature,
                         stated: &[StatedValue],
                         trials: Option<&[Trial]>|
             -> Vec<Diagnostic> {
                let bound = bound_parameters(
                    choice,
                    (candidate, signature, stated),
                    (declared, public),
                    role,
                    parents.as_ref(),
                );
                let (mut parameters, inputs) = match bound {
                    Ok(bound) => bound,
                    Err(problem) => {
                        return problem.map(|problem| *problem).into_iter().collect();
                    }
                };
                settle_absent_result(public, signature, &mut parameters.arguments);
                settle_output(program, public, signature, &mut parameters);
                let bindings = parameters.bindings(public);
                if let Some(choice) = choice
                    && let Some(problem) = dispatch::bound_inputs(
                        choice,
                        program,
                        (index, candidate, signature),
                        operator,
                        public,
                        &bindings,
                        &parameters,
                    )
                {
                    return vec![problem.with_related(declared.at, "the public declaration")];
                }
                let constraints = |parameters: &ParameterTypes<'_>| {
                    result_constraints(
                        program,
                        (readers(index), candidate, signature, stated),
                        (readers(operator.module), declared, public),
                        (&parameters.bindings(public), &parameters.known_packs()),
                    )
                };
                let compared = compared_constraints(
                    (declared, public),
                    signature,
                    &inputs,
                    &mut parameters,
                    &constraints,
                );
                let constraints = match compared {
                    Ok(constraints) => constraints,
                    Err(problem) => return vec![*problem],
                };
                let mut problems = Vec::new();
                let expected = parameters.projected_result(public, signature);
                if let Some(message) = result_error(&expected, &signature.result, &constraints) {
                    problems.push(other_result(program, candidate, declared, message));
                } else if let Some(choice) = choice
                    && let Some(problem) = dispatch::replaces_block(
                        choice,
                        program,
                        (index, candidate, signature),
                        operator,
                        public,
                        &parameters,
                        &constants,
                    )
                {
                    problems.push(problem.with_related(declared.at, "the mesh with its block"));
                }
                if violates_requirement(
                    program,
                    operator,
                    public,
                    (readers(index), candidate, signature),
                    (&parameters, trials),
                    (&inputs, stated),
                    &constants,
                ) {
                    problems.push(unmet_requirement(candidate, declared));
                }
                problems
            };
            let read = stated_readings(
                choice,
                program,
                readers(index),
                (candidate, signature),
                (public, role),
            );
            // GEN-6b.5: with no arguments for the operator's parameters, only
            // the equalities of the candidate's own `requires` are left.
            let trials = |reading: &Reading| {
                let own = result_constraints(
                    program,
                    (
                        readers(index),
                        candidate,
                        &reading.signature,
                        &reading.stated,
                    ),
                    (readers(operator.module), declared, public),
                    (&[], &[]),
                );
                reading_trials(
                    program,
                    readers(index),
                    (candidate, signature),
                    reading,
                    &own.equal.result_bindings,
                )
            };
            let excluded = |reading: &Reading| trials(reading).is_some_and(|left| left.is_empty());
            // GEN-3c: a reading that the rest of the `requires` rules out is none.
            // GEN-6d: another is judged for each choice that is left of the
            // candidate's own parameters.
            let room = std::cell::Cell::new(READINGS);
            let possible = |readings: &[Reading]| {
                let each = readings.iter().flat_map(|reading| {
                    let trials = trials(reading);
                    if trials.as_ref().is_some_and(Vec::is_empty) {
                        return Vec::new();
                    }
                    let trials = trials.unwrap_or_default();
                    match reading.placed_trials(&trials, room.get()) {
                        Some(placed) => {
                            room.set(room.get() - placed.len());
                            placed
                                .iter()
                                .map(|(reading, trial)| {
                                    let trials = std::slice::from_ref(*trial);
                                    judge(&reading.signature, &reading.stated, Some(trials))
                                })
                                .collect()
                        }
                        None => vec![judge(&reading.signature, &reading.stated, Some(&trials))],
                    }
                });
                admitted_problems(each)
            };
            let as_written = |reading: &Reading| judge(&reading.signature, &reading.stated, None);
            let problems = if let Some(read) = read {
                let readings = read.readings(program);
                // Where the rest rules out each choice that can be the
                // operator's, one that cannot is left to report. A `requires`
                // that nothing meets is judged for what its terms say one by one.
                possible(&readings)
                    .or_else(|| {
                        read.other_reading(program, &excluded)
                            .map(|other| as_written(&other))
                    })
                    .or_else(|| admitted_problems(readings.iter().map(as_written)))
                    .unwrap_or_default()
            } else {
                judge(signature, &[], None)
            };
            for problem in problems {
                diagnostics.emit(problem);
            }
        }
    }
    key_structs.warn(program, diagnostics);
}

/// GEN-6b, GEN-6d: the problems of a candidate that has several readings. Its
/// operator admits a reading whose parameters have the operator's types and
/// meet its `requires`. Each of those has to give the operator's result, and
/// the first that does not has the problems. Where the operator admits none,
/// they are those of the reading that comes nearest to it. `None` is for no
/// reading.
fn admitted_problems(readings: impl Iterator<Item = Vec<Diagnostic>>) -> Option<Vec<Diagnostic>> {
    let mut admitted = false;
    let mut nearest: Option<(bool, Vec<Diagnostic>)> = None;
    for problems in readings {
        let has = |code| {
            problems
                .iter()
                .any(|problem| problem.code == Code::Catalogued(code))
        };
        let parameters_agree = !has(codes::IMPL_PARAMETER);
        if problems.is_empty() {
            admitted = true;
        } else if parameters_agree && !has(codes::IMPL_REQUIRES) {
            return Some(problems);
        } else if nearest
            .as_ref()
            .is_none_or(|(agreed, _)| parameters_agree && !agreed)
        {
            nearest = Some((parameters_agree, problems));
        }
    }
    if admitted {
        return Some(Vec::new());
    }
    nearest.map(|(_, problems)| problems)
}

/// GEN-6: the problem of a candidate with another result than its operator's,
/// at the written result where there is one.
fn other_result(
    program: &Program,
    candidate: &Declaration,
    declared: &Declaration,
    message: String,
) -> Diagnostic {
    let at = candidate
        .source_root(program, Slot::Result)
        .filter(|ty| ty.store.origin(ty.site()).is_written())
        .map_or(candidate.at, |ty| ty.at());
    error(Category::Operator, codes::IMPL_RESULT, at, message, "GEN-6")
        .with_related(declared.at, "the operator's declaration")
}

/// GEN-19, GEN-19c to GEN-19e: a candidate of a core operator for a read
/// that is the language's own. Core's own candidates are core's to declare,
/// whatever type they are for.
fn core_read(
    program: &Program,
    (module, candidate, signature): (usize, &Declaration, &Signature),
    operator: OperatorRef,
    declared: &Declaration,
) -> Option<Diagnostic> {
    let core = program.core();
    if core != Some(operator.module) || core == Some(module) {
        return None;
    }
    let first = signature
        .parameters
        .iter()
        .find(|parameter| !parameter.configuration)?;
    let (code, rule, message) = language_read(&declared.name, &first.ty)?;
    let at = candidate
        .source_root(program, Slot::ParamType(0))
        .map_or(first.at, |ty| ty.at());
    Some(
        error(Category::Operator, code, at, message, rule)
            .with_related(declared.at, "the operator's declaration"),
    )
}

/// TYPE-14: R? matching i64? permits both i64 and i64? for R.
fn nullable_parameter(ty: &Type) -> bool {
    matches!(ty, Type::Nullable(inner) if matches!(inner.as_ref(), Type::Parameter { .. }))
}

/// Hide these positions during the first inference pass only.
fn defer_nullable_outputs(ty: &mut Type) {
    use crate::substitution::{TypePart, for_each_part};
    if nullable_parameter(ty) {
        *ty = Type::Unknown;
        return;
    }
    for_each_part(ty, &mut |part| {
        if let TypePart::Type(inner) | TypePart::Key(inner) = part {
            defer_nullable_outputs(inner);
        }
    });
}

/// GEN-1.2, GEN-6d.1: infer each output slot once before projecting
/// the result. Every occurrence and the public condition use that binding.
///
/// GEN-6d.5, GEN-31: a pack that no input names has the types that the
/// result gives where the operator spreads it, if its bounds admit as many.
fn settle_output(
    program: &Program,
    public: &Signature,
    signature: &Signature,
    parameters: &mut ParameterTypes<'_>,
) {
    // GEN-6b: the implementation also supplies output-only parameters.
    // Never use its result to overwrite a binding established by an input.
    if let (Some(pattern), Some(result)) = (&public.result, &signature.result) {
        let mut found = parameters.resolved_packs(public, signature, result);
        let pattern = super::candidates::success_pattern(pattern, result);
        // GEN-6d.1: prefer a bare occurrence even when its agreement
        // with the nullable payload depends on candidate equalities.
        // The full projection is checked under those equalities below.
        if pattern.any_part(&nullable_parameter, &|_| false) {
            let mut bare = pattern.clone();
            defer_nullable_outputs(&mut bare);
            super::unification::infer(&bare, result, &public.generics, &mut found);
        }
        super::unification::infer(pattern, result, &public.generics, &mut found);
        let only_output = |generic: &GenericParameter| {
            !public
                .parameters
                .iter()
                .any(|input| mentions(&input.ty, &[generic.at]))
        };
        let reflected = |generic: &GenericParameter| {
            public.parameters.iter().any(|input| {
                matches!(&input.ty, Type::Function(template)
                    if template.named_pack.as_ref().is_some_and(|pack| pack.at == generic.at))
            })
        };
        let packs = super::unification::tuple_pack_bindings(
            &public.generics,
            &mut found,
            &signature.generics,
        );
        for pack in packs {
            let generic = &public.generics[pack.parameter];
            if only_output(generic)
                && !reflected(generic)
                && !parameters.captures(pack.parameter)
                && super::unification::tuple_pack_fits(&pack, generic, &signature.generics, program)
            {
                parameters.captured.push(pack);
            }
        }
        for ((generic, argument), inferred) in public
            .generics
            .iter()
            .zip(&mut parameters.arguments)
            .zip(found)
        {
            if !matches!(generic.kind, GenericKind::Pack { .. })
                && only_output(generic)
                && matches!(argument, Argument::Type(Type::Unknown | Type::Hole))
                && let Some(inferred) = inferred
            {
                *argument = inferred;
            }
        }
    }
}

/// GEN-6: the candidate's own result can settle an otherwise unbound
/// result-only parameter.
fn settle_absent_result(public: &Signature, candidate: &Signature, arguments: &mut [Argument]) {
    if candidate.result.is_none()
        && let Some(Type::Parameter { at, .. }) = &public.result
        && let Some(argument) =
            public
                .generics
                .iter()
                .zip(arguments)
                .find_map(|(generic, argument)| {
                    (generic.at == *at && generic.result_only).then_some(argument)
                })
        && matches!(argument, Argument::Type(Type::Unknown | Type::Hole))
    {
        *argument = Argument::NoResult;
    }
}

/// TST-1: a local declaration that collides with a visible name has
/// already been rejected. Do not check its candidate against the other name.
fn shadowed(
    module: &crate::program::Module,
    candidate: &Declaration,
    diagnostics: &Diagnostics,
) -> bool {
    candidate.test_owner.is_some()
        && module.declarations.iter().any(|other| {
            other.kind.takes_candidate(candidate.kind)
                && other.test_owner == candidate.test_owner
                && other.name == candidate.name
                && diagnostics.as_slice().iter().any(|diagnostic| {
                    diagnostic.primary == other.at
                        && diagnostic.code.as_str() == codes::NAME_DUPLICATE
                })
        })
}

/// GEN-6: `candidate` cannot satisfy the `requires` of the operator `declared`.
fn unmet_requirement(candidate: &Declaration, declared: &Declaration) -> Diagnostic {
    error(
        Category::Operator,
        codes::IMPL_REQUIRES,
        candidate.at,
        "this candidate cannot satisfy the operator's `requires`".to_string(),
        "GEN-6",
    )
    .with_related(declared.at, "the operator's declaration")
}

/// GEN-6b.5: a candidate must satisfy the public requirement wherever
/// its declared parameters already decide the answer. `trials` are those of the
/// reading that is judged ([`reading_trials`]), where it has been given them,
/// with its `inputs` and the values whose types it has `stated`.
fn violates_requirement(
    program: &Program,
    operator: OperatorRef,
    public: &Signature,
    (module, candidate, signature): (&BareReaders, &Declaration, &Signature),
    (parameters, trials): (&ParameterTypes, Option<&[Trial]>),
    values: (&[Input<'_>], &[StatedValue]),
    constants: &Constants,
) -> bool {
    let arguments = &parameters.arguments;
    let owner = (operator.module, operator.declaration);
    let declared = &program.modules[owner.0].declarations[owner.1];
    let Some(condition) = declared.written_condition(program) else {
        return false;
    };
    let known = parameters.known_packs();
    let keyed = parameters.keyed_packs();
    let terms = member_terms(program, public, &condition, &known);
    let violates = |arguments: &[Argument], map: &[(Location, &Argument)]| {
        let placed = |packs: &[TypePackArgument]| {
            let mut packs = packs.to_vec();
            for pack in &mut packs {
                pack.place_types(|ty| substitute_within(ty, map));
            }
            packs
        };
        let keyed = placed(&keyed);
        let known = placed(&known);
        let violated = |types: &Vec<(usize, Type)>| {
            let given = (arguments, keyed.as_slice());
            in_scope(program, owner, public, given, constants, |scope| {
                declared_condition(scope, owner, given, &condition, types) == Some(false)
                    || excluded_shape(program, &condition, scope.arguments)
            }) || !terms.is_empty() && {
                let given = (arguments, known.as_slice());
                in_scope(program, owner, public, given, constants, |scope| {
                    let fails =
                        |term| declared_condition(scope, owner, given, term, types) == Some(false);
                    terms.iter().any(fails)
                })
            }
        };
        public_value_types(program, public, signature, parameters, values, map)
            .iter()
            .all(violated)
    };
    if violates(arguments, &[]) {
        return true;
    }
    if signature.generics.is_empty() || candidate.written_condition(program).is_none() {
        return false;
    }
    // GEN-3c: a finite candidate domain rules out the candidate only if
    // every assignment contradicts the public requirement.
    let own;
    let trials = if let Some(trials) = trials {
        trials
    } else {
        own = own_trials(module, candidate, signature).unwrap_or_default();
        &own
    };
    !trials.is_empty()
        && trials.iter().all(|trial| {
            let map: Vec<_> = trial.iter().map(|(at, arg)| (*at, arg)).collect();
            let placed: Vec<_> = arguments
                .iter()
                .map(|arg| crate::substitution::placed(arg, &map))
                .collect();
            violates(&placed, &map)
        })
}

/// GEN-6b.5, GEN-13b: what `type(N)` can be in the operator's `requires` for
/// each generic value that both declare, by the operator's slot, in each
/// combination. It is the type that the operator gives the value, or else one
/// of those that the candidate states or writes, with `map` in place. A value
/// whose type is not known in full is left out, and each value stays open.
fn public_value_types(
    program: &Program,
    public: &Signature,
    signature: &Signature,
    parameters: &ParameterTypes,
    (inputs, stated): (&[Input<'_>], &[StatedValue]),
    map: &[(Location, &Argument)],
) -> Vec<Vec<(usize, Type)>> {
    let known = |ty: &Type| {
        super::fit::whole(ty)
            && !crate::declared::names_parameter(ty)
            && !ty.any_part(&|part| *part == Type::Scalar(Scalar::Any), &|_| false)
    };
    let choices: Vec<_> = inputs
        .iter()
        .filter_map(|input| {
            let mut generics = public.generics.iter();
            let slot = generics.position(|generic| generic.at == input.parameter.at)?;
            let place = |ty: &Type| substitute_within(ty, map);
            let types = if *input.parameter.ty != Type::Unknown {
                vec![place(&parameters.operator_input(
                    public,
                    signature,
                    input,
                    &[],
                ))]
            } else if stated.iter().any(|(at, _)| *at == input.given.at) {
                vec![place(input.given.ty)]
            } else {
                // `const M: U` takes what its `U` takes in this trial.
                written_value_types(program, &place(input.given.ty))
            };
            (!types.is_empty() && types.iter().all(known)).then_some((slot, types))
        })
        .collect();
    let combined = combinations(&choices);
    if combined.is_empty() || combined.len() > READINGS {
        return vec![Vec::new()];
    }
    combined
}

/// GEN-13b, EXPR-5: the types of the constants that a generic value written as
/// `ty` takes. The operator reads the type of the constant that a call gives,
/// where it declares none: an `f64` takes the `i64` of `1` too, and an `i64?`
/// that of its payload. None where a part of `ty` makes that hard to tell, or
/// where a struct that inherits from an abstract one in it fits (TYPE-3): any
/// module can declare another.
fn written_value_types(program: &Program, ty: &Type) -> Vec<Type> {
    match ty {
        Type::Scalar(Scalar::F64) => vec![ty.clone(), Type::Scalar(Scalar::I64)],
        Type::Nullable(payload) => {
            let mut types = written_value_types(program, payload);
            if !types.is_empty() {
                types.push(ty.clone());
            }
            types
        }
        _ => {
            let converts = |part: &Type| {
                matches!(
                    part,
                    Type::Scalar(Scalar::F64)
                        | Type::Nullable(_)
                        | Type::List { size: Some(_), .. }
                )
            };
            // A literal's parts are fitted one by one, `[C]` to a `list<Base>`.
            // The type arguments of a struct are its own and do not widen.
            let inherited = ty.any_part_within(
                &|part| super::fit::abstract_struct(program, part) == Some(true),
                &|_| false,
                &|part| !matches!(part, Type::Named { .. }),
            );
            if inherited || ty.any_part(&converts, &|_| false) {
                Vec::new()
            } else {
                vec![ty.clone()]
            }
        }
    }
}

/// What one choice from the finite domains of a candidate makes of its generic
/// parameters. The first entry for a parameter counts.
type Trial = Vec<(Location, Argument)>;

/// GEN-3c: the choices that the `requires` of `candidate` leaves for its generic
/// parameters, each with what it says they equal. One without entries stands
/// for a `requires` that lists none. `None` where there are too many.
fn own_trials(
    module: &BareReaders,
    candidate: &Declaration,
    signature: &Signature,
) -> Option<Vec<Trial>> {
    let mut diagnostics = Diagnostics::default();
    let typer = module.signature_reader(candidate, signature, &mut diagnostics);
    let bounds = typer.bindings();
    let domains = typer.finite_domains();
    let choices = domains.memberships();
    let mut trials = if choices.is_empty() {
        vec![Vec::new()]
    } else {
        typer.admitted_trials(&domains, &choices)
    };
    if trials.len() > crate::INSTANCES {
        return None;
    }
    for trial in &mut trials {
        trial.extend(bounds.iter().cloned());
    }
    Some(trials)
}

/// GEN-3c, GEN-13b: the [`own_trials`] that agree with the types that `reading`
/// gives the generic values of `candidate`, which is written with `signature`.
/// `own` is what its `requires` makes equal to something in this reading. None
/// are left where the rest of the `requires` rules the reading out, as
/// `!(type(N) == str)` does that of `str`.
fn reading_trials(
    program: &Program,
    module: &BareReaders,
    (candidate, signature): (&Declaration, &Signature),
    reading: &Reading,
    own: &[(Location, Argument)],
) -> Option<Vec<Trial>> {
    let mut trials = own_trials(module, candidate, &reading.signature)?;
    if reading.stated.is_empty() {
        return Some(trials);
    }
    let differ = |one: &Type, other: &Type| crate::declared::same_type(one, other) == Some(false);
    let value_type = |argument: &Argument| match argument {
        Argument::Constant(constant) => crate::constant::given_type(program, &constant.value),
        _ => None,
    };
    let mut diagnostics = Diagnostics::default();
    let typer = module.signature_reader(candidate, signature, &mut diagnostics);
    let untyped = typer.bindings();
    let known = |argument: &Argument| match argument {
        Argument::Type(ty) => !ty.any_part(&|part| *part == Type::Unknown, &|_| false),
        _ => true,
    };
    trials.retain_mut(|trial| {
        let map: Vec<_> = trial.iter().map(|(at, arg)| (*at, arg)).collect();
        let equal: Trial = own
            .iter()
            .filter(|(_, argument)| known(argument))
            .map(|(at, argument)| (*at, crate::substitution::placed(argument, &map)))
            .collect();
        let chosen = |at: Location| trial.iter().find(|(own, _)| *own == at);
        let contradicted = equal.iter().any(|(at, argument)| {
            matches!((argument, chosen(*at)), (Argument::Type(one), Some((_, Argument::Type(other))))
                if differ(one, other))
        });
        if contradicted {
            return false;
        }
        trial.extend(equal);
        let map: Vec<_> = trial.iter().map(|(at, arg)| (*at, arg)).collect();
        let mut judged = Trial::new();
        for (at, types) in &reading.stated {
            let types: Vec<_> = types.iter().map(|ty| substitute_within(ty, &map)).collect();
            let Some((first, others)) = types.split_first() else {
                continue;
            };
            if others.iter().any(|other| differ(first, other)) {
                return false;
            }
            let value = trial.iter().find(|(own, _)| own == at);
            if let Some((_, argument)) = value {
                // The value itself says more than its type does.
                if value_type(argument).is_some_and(|ty| ty == *first) {
                    continue;
                }
            } else if let Some((_, argument)) = untyped.iter().find(|(own, _)| own == at)
                && value_type(argument).is_some_and(|ty| differ(&ty, first))
            {
                // `N == 1` can be read for no `str`.
                return false;
            }
            judged.push((*at, Argument::Type(first.clone())));
        }
        judged.extend(trial.iter().cloned());
        typer.admits_trial(&judged)
    });
    Some(trials)
}

/// GEN-6b.5, GEN-17b: the conjuncts of an operator's condition that ask for no
/// key of a pack. What they read of an input that a callback leaves unnamed is
/// its type, under its position. A conjunct that spreads a pack of which only
/// the first types are known is left out.
fn member_terms(
    program: &Program,
    public: &Signature,
    condition: &super::SourceUse,
    packs: &[TypePackArgument],
) -> Vec<super::SourceUse> {
    let mut terms = Vec::new();
    if packs.is_empty() {
        return terms;
    }
    conjoined_terms(
        condition,
        &|term| term.predicate() != Some(Predicate::And),
        &mut terms,
    );
    let open: Vec<_> = packs
        .iter()
        .filter(|pack| pack.forwarded_from.is_some() && !pack.holds_its_source())
        .map(|pack| public.generics[pack.parameter].at)
        .collect();
    let spreads_open = |ty: &Type| {
        ty.any_part(
            &|part| open.iter().any(|at| crate::declared::spreads(part, *at)),
            &|_| false,
        )
    };
    terms.retain(|term| {
        !term.operations().any(|node| {
            program
                .written_of(node.owner, node.used)
                .is_some_and(|written| spreads_open(&written.ty))
                || super::requirements::pack_view(node)
                    .is_some_and(|(view, _)| view.bare_name() == Some("arg_keys"))
        })
    });
    terms
}

/// Read in the scope of the declaration `owner`, `arguments` given to its
/// generic parameters and `captured` to its type packs.
fn in_scope<T>(
    program: &Program,
    owner: (usize, usize),
    signature: &Signature,
    (arguments, captured): (&[Argument], &[TypePackArgument]),
    constants: &Constants,
    read: impl FnOnce(&Scope<'_>) -> T,
) -> T {
    let bindings: Vec<_> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(arguments)
        .collect();
    let parameter = |at| {
        let generic = signature.generics.iter().find(|generic| generic.at == at)?;
        match &generic.kind {
            GenericKind::Value(ty) => Some(substitute_within(ty, &bindings)),
            _ => None,
        }
    };
    let packs: Vec<_> = captured
        .iter()
        .map(|pack| (signature.generics[pack.parameter].at, pack))
        .collect();
    read(&Scope {
        program,
        file: program.modules[owner.0].declarations[owner.1].at.file,
        parameter: &parameter,
        arguments: &bindings,
        type_packs: &packs,
        present: &[],
        constants,
    })
}

/// GEN-6b: even a symbolic input can have a known outer shape or be
/// identical to a second input. Only unconditional relations are evidence.
fn excluded_shape(
    program: &Program,
    condition: &super::SourceUse,
    bindings: &[(Location, &Argument)],
) -> bool {
    let mut terms = Vec::new();
    conjoined_terms(condition, &|term| term.relation(), &mut terms);
    let read = |node: &super::SourceUse| {
        if let Some(crate::program::Binding::Local { at, .. }) =
            program.binding_of(node.owner, node.used)
            && let Some((_, arg)) = bindings.iter().find(|(parameter, _)| parameter == at)
        {
            return match arg {
                Argument::Type(ty) if super::fit::whole(ty) => Some(ty.clone()),
                _ => None,
            };
        }
        let ty = &program.written_of(node.owner, node.used)?.ty;
        let ty = substitute_within(ty, bindings);
        super::fit::whole(&ty).then_some(ty)
    };
    terms.iter().any(|term| {
        let Some((left, right)) = term.predicate_pair() else {
            return false;
        };
        let Some(ty) = read(&left) else {
            return false;
        };
        if !crate::declared::names_parameter(&ty) {
            return false;
        }
        let same = |node: &super::SourceUse| {
            let other = read(node)?;
            match crate::declared::same_type(&ty, &other) {
                // TYPE-9, TYPE-16: normalization may change a symbolic outer form.
                // GEN-31: an open pack can hold any number of a tuple's entries.
                Some(false)
                    if super::requirements::types_may_meet(&ty, &other, &|at| {
                        program.is_type_pack(at)
                    }) =>
                {
                    None
                }
                answer => answer,
            }
        };
        match term.predicate() {
            Some(Predicate::NotEqual) => same(&right) == Some(true),
            Some(Predicate::Equal) => same(&right) == Some(false),
            Some(Predicate::Membership) if right.constraint_set() => {
                right.parts().all(|member| same(&member) == Some(false))
            }
            _ => false,
        }
    })
}

/// GEN-37, GEN-38: why no read selects a candidate of the core operator
/// `name` whose first parameter is a `first`, with the code and the rule
/// that reject it: the type's members or its brackets are the language's
/// own, or those of the T of a `T?` or a `result<T, E>` are, any number of
/// them deep (GEN-19e). An `atomic<T>` is read as its T is (GEN-19,
/// condition 6; GEN-19d, condition 1). `None` for any other type, a type
/// parameter alone among them, and for any other operator.
fn language_read(name: &str, first: &Type) -> Option<(&'static str, &'static str, String)> {
    let read = owner_shape(first);
    match name {
        "getattr_" | "setattr_" if language_members(read) => Some((
            codes::IMPL_MEMBER,
            "GEN-37",
            format!(
                "no read selects a member candidate for `{first}`: the members of \
                 `{read}` are the language's own"
            ),
        )),
        "getitem_" | "setitem_" if index_collection(read) => Some((
            codes::IMPL_INDEX,
            "GEN-38",
            format!(
                "no read selects an index candidate for `{first}`: the brackets of \
                 `{read}` are the language's own"
            ),
        )),
        // GEN-19f, condition 2.
        "slice" if is_row(read) => Some((
            codes::IMPL_INDEX,
            "GEN-38",
            format!(
                "no slice selects a candidate for `{first}`: the slices of `{read}` are \
                 core's own"
            ),
        )),
        _ => None,
    }
}

/// GEN-19 condition 6, GEN-19c condition 5: a struct, an `error`, a native
/// type, a `bytes` (TYPE-24) and the six types with date or clock properties
/// (TYPE-2) have the members the language gives them and no other.
fn language_members(ty: &Type) -> bool {
    match ty {
        Type::Error
        | Type::Named {
            kind: NamedKind::Struct | NamedKind::Native,
            ..
        } => true,
        Type::Scalar(scalar) => !scalar.properties().is_empty(),
        _ => false,
    }
}

/// GEN-6c: a candidate keeps each modifier its operator states, a `const`
/// and a `var` (FN-15), and may state one that its operator does not. An
/// endpoint stands only for a parameter that the operator marks `var`, as a
/// `var` `endpoint<L>` (condition 5). For another, marked or plain, it would
/// bind a generic parameter of the operator to the endpoint. An option of the
/// candidate alone (GEN-6a.4) stands for no parameter of the operator, and
/// takes an endpoint as any parameter of a native value function (TYPE-12).
fn modifier_problem(public: &Signature, candidate: &Signature) -> Option<Diagnostic> {
    public
        .parameters
        .iter()
        .zip(public.candidate_parameters(candidate))
        .find_map(|(parameter, slot)| {
            let given = &candidate.parameters[slot?];
            let problem = if parameter.constant && !given.constant {
                "must keep the operator's `const` modifier"
            } else if parameter.var && !given.var {
                "must keep the operator's `var` modifier"
            } else if !parameter.var && matches!(given.ty, Type::Endpoint(_)) {
                if given.var {
                    "takes an output, and the operator does not mark it `var`"
                } else {
                    "takes an endpoint, and the operator gives it a value"
                }
            } else if matches!(
                (&parameter.ty, &given.ty),
                (Type::Function(expected), Type::Function(given)) if expected.value && !given.value
            ) {
                "must keep the operator's `const fn` parameter mode"
            } else {
                return None;
            };
            // GEN-23: point to the candidate and relate the public parameter.
            Some(
                error(
                    Category::Operator,
                    codes::IMPL_PARAMETER,
                    given.at,
                    format!("parameter `{}` {problem}", given.name),
                    "GEN-6",
                )
                .with_related(parameter.at, "the operator's parameter"),
            )
        })
}

/// GEN-6, GEN-8d (hgl_spec#754): a type parameter that only the operator's
/// own list names goes to a candidate by its name. A candidate without one of
/// that name would lose what a call writes for it.
fn unnamed_type(
    program: &Program,
    (candidate, signature): (&Declaration, &Signature),
    (declared, public): (&Declaration, &Signature),
) -> Option<Diagnostic> {
    let missing = missing_type_parameter(program, declared, public, signature)?;
    let message = format!(
        "this candidate must declare the operator's type parameter `{}` by that name: no \
         parameter and no result says what it is",
        missing.name
    );
    Some(parameter_problem(
        candidate.at,
        message,
        missing.at,
        declared,
    ))
}

/// GEN-6c.5: "A native candidate may take a parameter its operator declares
/// `var` of a type L as a `var` `endpoint<L>` ... L is then the payload's
/// type, and no generic parameter is bound to an endpoint." The signature of
/// such a candidate with each L in place of its endpoint. `None` where it
/// takes none so. That it is native, `endpoint.position` says (TYPE-12).
fn output_payloads(public: &Signature, candidate: &Signature) -> Option<Signature> {
    let outputs: Vec<(usize, Type)> = public
        .parameters
        .iter()
        .zip(public.candidate_parameters(candidate))
        .filter_map(|(parameter, slot)| {
            let given = &candidate.parameters[slot?];
            match &given.ty {
                Type::Endpoint(payload) if parameter.var && given.var => {
                    Some((slot?, payload.as_ref().clone()))
                }
                _ => None,
            }
        })
        .collect();
    if outputs.is_empty() {
        return None;
    }
    let mut payloads = candidate.clone();
    for (slot, payload) in outputs {
        payloads.parameters[slot].ty = payload;
    }
    Some(payloads)
}

/// What the inputs of a candidate bind of its operator's generic parameters.
/// The inputs come with them for an ordinary operator, whose types
/// [`other_input`] compares; a dispatch and a mesh have their own comparison
/// in `bound_inputs`. An error without a diagnostic has been reported.
fn bound_parameters<'a>(
    choice: Option<dispatch::Choice>,
    (candidate, signature, stated): (&Declaration, &'a Signature, &'a [StatedValue]),
    (declared, public): (&Declaration, &'a Signature),
    role: Role,
    parents: Option<&(Location, Vec<Type>)>,
) -> Result<(ParameterTypes<'a>, Vec<Input<'a>>), Option<Box<Diagnostic>>> {
    if let Some(choice) = choice {
        return parameter_types(public, signature, role, parents)
            .map(|parameters| (parameters, Vec::new()))
            .map_err(|at| {
                let message = "inconsistent bindings for the parameters";
                Some(Box::new(choice.parameter_error(at, message)))
            });
    }
    operator_types(public, signature, stated, role).map_err(|unpaired| {
        let (at, message, parameter) = match unpaired {
            // FN-18: `impl.configuration` reports a configuration left out.
            Unpaired::Missing(parameter) if !parameter.configuration => (
                candidate.at,
                format!(
                    "this candidate must take the operator's parameter `{}: {}`",
                    parameter.name, parameter.ty
                ),
                parameter,
            ),
            // GEN-22 reports a fixed parameter in a pack's place.
            Unpaired::Pack { parameter, given } if parameter.pack.is_none() => (
                given.at,
                format!(
                    "parameter `{}` must be no pack, as the operator's `{}` is none",
                    given.name, parameter.name
                ),
                parameter,
            ),
            _ => return None,
        };
        Some(Box::new(parameter_problem(
            at,
            message,
            parameter.at,
            declared,
        )))
    })
}

/// GEN-13b: the generic value of which `term` states the type, with the types
/// that it lists: `str` for the `N` of `type(N) == str`, and both for
/// `type(N) in {i64, str}`. `None` for another term, and for one that lists
/// what is not read as a type, which stays open.
fn queried_term(program: &Program, term: &super::SourceUse) -> Option<StatedValue> {
    let (left, right) = term.predicate_pair()?;
    let listed: Vec<_> = match term.predicate()? {
        Predicate::Equal => vec![right],
        Predicate::Membership if right.constraint_set() => right.parts().collect(),
        _ => return None,
    };
    // `str == type(N)` and `str in {type(N)}` say what `type(N) == str` does.
    let (name, members) = if let Some(name) = left.queried_name() {
        (name, listed)
    } else if let [one] = listed.as_slice() {
        (one.queried_name()?, vec![left])
    } else {
        return None;
    };
    let crate::program::Binding::Local { at, .. } = program.binding_of(name.owner, name.used)?
    else {
        return None;
    };
    let types: Vec<Type> = members
        .iter()
        .map(|member| {
            let member = member.ungrouped();
            let written = program.written_of(member.owner, member.used)?;
            let ty = written.ty.clone();
            Some(crate::substitution::strip_null_where_resolved(ty))
        })
        .collect::<Option<_>>()?;
    (!types.is_empty()).then_some((*at, types))
}

/// The most readings of a `requires` that are compared one by one (GEN-13).
/// It is below the bound of [`combinations`], which so leaves none out.
const READINGS: usize = 1 << 10;

/// GEN-13b: the ways to take one type from each term that speaks of one value,
/// `terms`, without two that are known to differ. Every term has to hold, so
/// each of them keeps its type, also where that still names a parameter.
///
/// `fits` tells a type that can be the operator's. A term that lists none gives
/// one way alone, which the comparison rejects. So do terms that no one type
/// meets, with two types that differ. A term that would give more than
/// [`READINGS`] ways is left out.
fn value_types(terms: &[Vec<Type>], fits: &dyn Fn(&Type) -> bool) -> Vec<Vec<Type>> {
    let mut ways: Vec<Vec<Type>> = vec![Vec::new()];
    'terms: for listed in terms {
        let fitting: Vec<&Type> = listed.iter().filter(|ty| fits(ty)).collect();
        let Some(first) = fitting.first() else {
            return vec![listed.iter().take(1).cloned().collect()];
        };
        let mut next = Vec::new();
        for way in &ways {
            for ty in &fitting {
                let differs = |own: &Type| crate::declared::same_type(own, ty) == Some(false);
                if way.iter().any(differs) {
                    continue;
                }
                if next.len() == READINGS {
                    continue 'terms;
                }
                let mut way = way.clone();
                if !way.contains(ty) {
                    way.push((*ty).clone());
                }
                next.push(way);
            }
        }
        if next.is_empty() {
            ways.truncate(1);
            ways[0].push((*first).clone());
            break;
        }
        ways = next;
    }
    // A type that names no parameter says most of what the value is.
    for way in &mut ways {
        way.sort_by_key(crate::declared::names_parameter);
    }
    ways
}

/// GEN-13b: the generic values that the candidate writes without a type and its
/// operator declares too, each with the types that every term of the
/// `condition` lists for it. Only one that a term speaks of is among them.
fn queried_values(
    program: &Program,
    condition: &super::SourceUse,
    signature: &Signature,
    public: &Signature,
) -> Vec<(Location, Vec<Vec<Type>>)> {
    let mut terms = Vec::new();
    conjoined_terms(condition, &|term| term.relation(), &mut terms);
    let stated: Vec<StatedValue> = terms
        .iter()
        .filter_map(|term| queried_term(program, term))
        .collect();
    let untyped = signature.generics.iter().filter(|generic| {
        let shared = |other: &GenericParameter| {
            other.name == generic.name && matches!(other.kind, GenericKind::Value(_))
        };
        generic.kind == GenericKind::Value(Type::Unknown) && public.generics.iter().any(shared)
    });
    untyped
        .map(|generic| {
            let of_value = stated.iter().filter(|(at, _)| *at == generic.at);
            (
                generic.at,
                of_value.map(|(_, types)| types.clone()).collect(),
            )
        })
        .filter(|(_, terms): &(_, Vec<_>)| !terms.is_empty())
        .collect()
}

/// GEN-6b.1: the type that the operator gives each generic value of the
/// candidate, as far as the other inputs decide it. They decide no `T` where
/// the operator writes a `T?`, an `atomic<T>` or a `delta<T>`, which can be the
/// type of a `T` too, or where an input is an `any` (`operator_bindings`). The
/// type is then the one that the operator writes.
fn expected_values(public: &Signature, signature: &Signature, role: Role) -> Vec<(Location, Type)> {
    let Ok((parameters, inputs)) = operator_types(public, signature, &[], role) else {
        return Vec::new();
    };
    let wraps = |ty: &Type, at: Location| {
        ty.any_part(
            &|part| {
                matches!(
                    part,
                    Type::Nullable(_) | Type::Atomic(_) | Type::Delta(_) | Type::StripNull(_)
                ) && mentions(part, &[at])
            },
            &|_| false,
        )
    };
    let boxed = |ty: &Type| {
        ty.any_part(&|part| matches!(part, Type::Scalar(Scalar::Any)), &|_| {
            false
        })
    };
    // A wrapper leaves open only the parameters that stand in it.
    let generics = public.generics.iter().map(|generic| generic.at);
    let wrapped: Vec<_> = generics
        .filter(|at| inputs.iter().any(|input| wraps(input.parameter.ty, *at)))
        .collect();
    inputs
        .iter()
        .map(|input| {
            let declared = input.parameter.ty;
            let decided =
                crate::declared::names_parameter(declared) && !mentions(declared, &wrapped);
            let bound = decided
                .then(|| parameters.operator_input(public, signature, input, &[]))
                .filter(|ty| !boxed(ty));
            (input.given.at, bound.unwrap_or_else(|| declared.clone()))
        })
        .collect()
}

/// A candidate's signature as one reading of its `requires` has it.
struct Reading {
    signature: Signature,
    /// The values whose types the `requires` states, with this reading's.
    stated: Vec<StatedValue>,
}

impl Reading {
    /// GEN-3c, GEN-6d: this reading with each of `trials` in place, and one
    /// trial of those that say the same of its types. `None` where there are
    /// more than `most`, and where it states no type, so that it is read with
    /// the parameters' names.
    fn placed_trials<'t>(
        &self,
        trials: &'t [Trial],
        most: usize,
    ) -> Option<Vec<(Self, &'t Trial)>> {
        if self.stated.is_empty() || trials.is_empty() {
            return None;
        }
        let values = self.signature.generics.iter();
        let values = values.filter_map(|generic| match &generic.kind {
            GenericKind::Value(ty) => Some(ty),
            _ => None,
        });
        let types: Vec<&Type> = self
            .signature
            .parameters
            .iter()
            .map(|input| &input.ty)
            .chain(&self.signature.result)
            .chain(values)
            .chain(self.stated.iter().flat_map(|(_, types)| types))
            .collect();
        let named: Vec<Location> = self
            .signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .filter(|at| types.iter().any(|ty| mentions(ty, &[*at])))
            .collect();
        let mut seen: Vec<Vec<Option<&Argument>>> = Vec::new();
        let mut placed = Vec::new();
        for trial in trials {
            let chosen = |at: &Location| trial.iter().find(|(own, _)| own == at);
            let choice: Vec<_> = named
                .iter()
                .map(|at| chosen(at).map(|(_, argument)| argument))
                .collect();
            if seen.contains(&choice) {
                continue;
            }
            if placed.len() == most {
                return None;
            }
            placed.push((self.placed(trial), trial));
            seen.push(choice);
        }
        Some(placed)
    }

    /// This reading with what `trial` gives the candidate's parameters.
    fn placed(&self, trial: &[(Location, Argument)]) -> Self {
        let map: Vec<_> = trial.iter().map(|(at, arg)| (*at, arg)).collect();
        let mut stated = self.stated.clone();
        for ty in stated.iter_mut().flat_map(|(_, types)| types) {
            *ty = substitute_within(ty, &map);
        }
        Self {
            signature: in_instance(&self.signature, &map),
            stated,
        }
    }
}

/// What [`stated_readings`] reads of a candidate.
struct StatedReadings {
    /// The signature with the entries of its type packs in place.
    signature: Signature,
    /// See [`queried_values`].
    values: Vec<(Location, Vec<Vec<Type>>)>,
    /// See [`expected_values`].
    expected: Vec<(Location, Type)>,
}

/// The ways to read one value, each with whether it can be the operator's.
type ValueWays = (Location, Vec<(Vec<Type>, bool)>);

impl StatedReadings {
    /// GEN-6b.1: whether the value at `at` can have the type `given` for the
    /// operator.
    fn may_take(&self, program: &Program, at: Location, given: &Type) -> bool {
        let Some((_, expected)) = self.expected.iter().find(|(value, _)| *value == at) else {
            return true;
        };
        let meet = |expected: &Type| {
            super::requirements::types_may_meet(expected, given, &|at| program.is_type_pack(at))
        };
        // GEN-6b.4: a nullable may be taken as required, and any type as `any`.
        matches!(given, Type::Scalar(Scalar::Any))
            || meet(expected)
            || matches!(expected, Type::Nullable(inner) if meet(inner))
    }

    /// The signature with the types that `stated` gives its generic values.
    fn reading(&self, stated: Vec<StatedValue>) -> Reading {
        let mut signature = self.signature.clone();
        for (at, types) in &stated {
            if let Some(first) = types.first()
                && let Some(generic) = signature.generics.iter_mut().find(|own| own.at == *at)
            {
                generic.kind = GenericKind::Value(first.clone());
            }
        }
        Reading { signature, stated }
    }

    /// GEN-6b.1, GEN-13b: each choice of types for the values, one reading for
    /// each. A value with a type that cannot be the operator's loses it first,
    /// so only the types that can be are combined. A value that would make more
    /// than [`READINGS`] is left open.
    fn readings(&self, program: &Program) -> Vec<Reading> {
        let mut count = 1_usize;
        let mut domains = Vec::new();
        for (at, terms) in &self.values {
            let ways = value_types(terms, &|ty| self.may_take(program, *at, ty));
            let more = count.saturating_mul(ways.len());
            if more <= READINGS {
                count = more;
                domains.push((*at, ways));
            }
        }
        if domains.is_empty() {
            return vec![self.reading(Vec::new())];
        }
        combinations(&domains)
            .into_iter()
            .map(|stated| self.reading(stated))
            .collect()
    }

    /// GEN-3c, GEN-6b.1: where all of [`Self::readings`] are `excluded`, a
    /// reading that is not, in which as few values as possible have a type that
    /// cannot be the operator's. Where [`READINGS`] steps find none, the first
    /// value that lists such a type has it, as no other choice is left. `None`
    /// where nothing meets the `requires`.
    fn other_reading(
        &self,
        program: &Program,
        excluded: &dyn Fn(&Reading) -> bool,
    ) -> Option<Reading> {
        let values: Vec<ValueWays> = self
            .values
            .iter()
            .map(|(at, terms)| {
                let fits = |ty: &Type| self.may_take(program, *at, ty);
                let mut ways = value_types(terms, &fits);
                for way in value_types(terms, &|_| true) {
                    if !ways.contains(&way) {
                        ways.push(way);
                    }
                }
                let ways = ways.into_iter().map(|way| {
                    let fits = way.iter().all(fits);
                    (way, fits)
                });
                (*at, ways.collect())
            })
            .collect();
        let mut steps = READINGS;
        for others in 1..=values.len() {
            let mut chosen = Vec::new();
            if self.complete(&values, &mut chosen, others, excluded, &mut steps) {
                return Some(self.reading(chosen));
            }
        }
        if steps > 0 {
            return None;
        }
        let other = |(_, ways): &ValueWays| ways.iter().position(|(_, fits)| !fits);
        let wrong = values.iter().position(|value| other(value).is_some())?;
        let stated = values.iter().enumerate().filter_map(|(index, value)| {
            let way = if index == wrong { other(value)? } else { 0 };
            Some((value.0, value.1.get(way)?.0.clone()))
        });
        Some(self.reading(stated.collect()))
    }

    /// Adds a way for each of `values` to `chosen`, with at most `others` that
    /// cannot be the operator's. A choice that is `excluded` already is not
    /// completed. Whether there is one within `steps`.
    fn complete(
        &self,
        values: &[ValueWays],
        chosen: &mut Vec<StatedValue>,
        others: usize,
        excluded: &dyn Fn(&Reading) -> bool,
        steps: &mut usize,
    ) -> bool {
        let Some(((at, ways), rest)) = values.split_first() else {
            return true;
        };
        for (way, fits) in ways {
            let Some(others) = others.checked_sub(usize::from(!fits)) else {
                continue;
            };
            if *steps == 0 {
                return false;
            }
            *steps -= 1;
            chosen.push((*at, way.clone()));
            if !excluded(&self.reading(chosen.clone()))
                && self.complete(rest, chosen, others, excluded, steps)
            {
                return true;
            }
            chosen.pop();
        }
        false
    }
}

/// GEN-3c, GEN-7a.1: the signature of an operator's candidate with the entries
/// that its own `requires` states for its type packs in place of them, as
/// `tuple<...Qs> == tuple<str>` does, in its inputs, its generic values and its
/// result. A generic value written without a type has the one that the
/// `requires` states, in a reading for each choice of them (GEN-13b,
/// [`StatedReadings::readings`]). A member that counts from the end of a pack of one
/// width counts from its start (GEN-10c, GEN-17a). `None` where there is none
/// of these, and the signature is read as it is written.
fn stated_readings(
    choice: Option<dispatch::Choice>,
    program: &Program,
    module: &BareReaders,
    (candidate, signature): (&Declaration, &Signature),
    (public, role): (&Signature, Role),
) -> Option<StatedReadings> {
    let mut stated: Vec<(Location, Vec<Type>)> = Vec::new();
    let mut queried = Vec::new();
    if choice.is_none()
        && let Some(condition) = candidate.written_condition(program)
    {
        queried = queried_values(program, &condition, signature, public);
        let mut diagnostics = Diagnostics::default();
        let typer = module.signature_reader(candidate, signature, &mut diagnostics);
        let packs = signature
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
        stated.extend(
            packs.filter_map(|generic| Some((generic.at, typer.stated_entries(generic.at)?))),
        );
    }
    let from_end = |ty: &Type| {
        ty.any_part(
            &|part| {
                matches!(part, Type::PackMember { key, .. }
                    if matches!(key.value, ConstantValue::Int(position) if position < 0))
            },
            &|_| false,
        )
    };
    let values = signature
        .generics
        .iter()
        .filter_map(|generic| match &generic.kind {
            GenericKind::Value(ty) => Some(ty),
            _ => None,
        });
    let inputs = signature.parameters.iter().map(|input| &input.ty);
    let mut types = inputs.chain(values).chain(&signature.result);
    if stated.is_empty() && queried.is_empty() && !types.any(from_end) {
        return None;
    }
    let entries = |at: Location| {
        let (_, types) = stated.iter().find(|(pack, _)| *pack == at)?;
        Some(types)
    };
    // GEN-17a: the equality states no names, so a pack that can have them
    // keeps its members open.
    let member = |at: Location, _: &str, key: &Constant| {
        let ConstantValue::Int(position) = key.value else {
            return None;
        };
        let types = entries(at)?;
        if super::pack_lengths::keyed_by_name(program, at) {
            return None;
        }
        types
            .get(crate::hir::resolve_index(position, types.len())?)
            .cloned()
    };
    let weight = stated
        .iter()
        .flat_map(|(_, types)| types)
        .map(crate::substitution::weight)
        .fold(1, usize::saturating_add);
    let place = |ty: &Type| {
        let sequence = |at| entries(at).cloned();
        let mut ty = crate::declared::substitute_with_packs(ty, &[], &member, &sequence, weight);
        if let Type::Function(function) = &mut ty
            && let Some(types) = function.named_pack.as_ref().and_then(|own| entries(own.at))
        {
            let inputs = types.iter().map(|ty| FunctionParameter::Fixed {
                name: None,
                ty: ty.clone(),
            });
            function.parameters.extend(inputs);
            function.named_pack = None;
        }
        super::pack_lengths::normalize_pack_members(program, &mut ty);
        ty
    };
    let mut signature = signature.clone();
    // The arguments of a value pack stay a pack of the call.
    for parameter in signature
        .parameters
        .iter_mut()
        .filter(|input| input.pack.is_none())
    {
        parameter.ty = place(&parameter.ty);
    }
    // GEN-6b.1: a generic value is compared as an input is.
    for generic in &mut signature.generics {
        let GenericKind::Value(ty) = &mut generic.kind else {
            continue;
        };
        *ty = place(ty);
    }
    signature.result = signature.result.as_ref().map(place);
    for ty in queried.iter_mut().flat_map(|(_, terms)| terms).flatten() {
        *ty = place(ty);
    }
    let expected = if queried.is_empty() {
        Vec::new()
    } else {
        expected_values(public, &signature, role)
    };
    Some(StatedReadings {
        signature,
        values: queried,
        expected,
    })
}

/// GEN-6b, GEN-23: the first parameter that a candidate of an operator takes
/// as another type than its operator gives it. Where there is none, the packs
/// that the comparison settles are added to `parameters`, and the constraints
/// are those that `read` gives with them.
fn compared_constraints(
    (declared, public): (&Declaration, &Signature),
    signature: &Signature,
    inputs: &[Input<'_>],
    parameters: &mut ParameterTypes<'_>,
    read: &dyn Fn(&ParameterTypes<'_>) -> Constraints,
) -> Result<Constraints, Box<Diagnostic>> {
    let (
        Input {
            parameter, given, ..
        },
        expected,
    ) = loop {
        let constraints = read(parameters);
        parameters.limited.clone_from(&constraints.open);
        // A pack of the candidate is a sequence of its own, and so is a size of
        // the operator that no input decides, as a list without one leaves it.
        let own_packs = signature.generics.iter().filter(|generic| {
            matches!(generic.kind, GenericKind::Pack { .. })
                && !constraints.open.contains(&generic.at)
        });
        let sizes = public
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Value(_)));
        let fixed: Vec<_> = constraints
            .fixed
            .iter()
            .copied()
            .chain(own_packs.chain(sizes).map(|generic| generic.at))
            .collect();
        let scope = InputScope {
            fixed: &fixed,
            project: &|ty| constraints.equal.project(ty),
        };
        match compared_inputs(public, signature, inputs, parameters, &scope) {
            Ok(settled) if settled.is_empty() => return Ok(constraints),
            // GEN-17b: an input can name a member of a pack that is settled
            // now. Each round settles one more pack, or it is the last.
            Ok(settled) => parameters.captured.extend(settled),
            Err(mismatch) => break *mismatch,
        }
    };
    let message = format!(
        "parameter `{}: {}` must have the type `{expected}` of the operator's `{}`",
        given.name, given.ty, parameter.name
    );
    Err(Box::new(parameter_problem(
        given.at,
        message,
        parameter.at,
        declared,
    )))
}

/// GEN-23: a problem of a candidate's parameter, beside the operator's.
fn parameter_problem(
    at: Location,
    message: String,
    parameter: Location,
    declared: &Declaration,
) -> Diagnostic {
    error(
        Category::Operator,
        codes::IMPL_PARAMETER,
        at,
        message,
        "GEN-6",
    )
    .with_related(parameter, "the operator's parameter")
    .with_related(declared.at, "the operator's declaration")
}

/// GEN-6d: compare both sides in the candidate's scope. A public B in
/// A == B can already be concrete even when A names a candidate slot.
fn projected_equality(
    program: &Program,
    (left, right): (&super::SourceUse, &super::SourceUse),
    declaration: &Signature,
    candidate: &Signature,
    bindings: &[(Location, &Argument)],
) -> Option<(usize, Argument)> {
    let read = |node: &super::SourceUse| {
        // A bare value parameter is also written as a type: read its binding first.
        if let Some(crate::program::Binding::Local { at, .. }) =
            program.binding_of(node.owner, node.used)
            && let Some(generic) = declaration.generics.iter().find(|g| g.at == *at)
        {
            return Some(crate::substitution::placed(
                &symbolic_argument(generic),
                bindings,
            ));
        }
        let written = program.written_of(node.owner, node.used)?;
        Some(Argument::Type(substitute_within(&written.ty, bindings)))
    };
    let (left, right) = (read(left)?, read(right)?);
    let slot = |argument: &Argument| {
        let at = lone_parameter(argument)?;
        candidate.generics.iter().position(|g| g.at == at)
    };
    let (index, other) = if let Some(index) = slot(&left) {
        (index, right)
    } else {
        (slot(&right)?, left)
    };
    // GEN-3c, GEN-6d.1: A == list<B> fixes the outer shape even
    // while B is open. Leave the nested slots to their own constraints.
    if let Argument::Type(ty) = &other
        && super::fit::whole(ty)
        && !mentions(ty, &[candidate.generics[index].at])
        && matches!(
            candidate.generics[index].kind,
            GenericKind::Type | GenericKind::Plain
        )
    {
        return Some((index, other));
    }
    let known = super::requirements::all_known(std::slice::from_ref(&other));
    (known || slot(&other).is_some()).then_some((index, other))
}

/// What the `requires` of a candidate and of its operator say of the
/// candidate's generic parameters.
struct Constraints {
    /// Those that are a type or a value of their own.
    fixed: Vec<Location>,
    /// Those that the candidate's own condition limits in a way not read here.
    open: Vec<Location>,
    /// What those that are equal to something are read as.
    equal: EqualForms,
}

/// GEN-3c, GEN-6d.1: how a type reads under the equalities of the `requires`,
/// so that two types that they make one are written alike.
struct EqualForms {
    /// What each parameter that is equal to something is replaced with.
    result_bindings: Vec<(Location, Argument)>,
    /// See [`settle_result_forms`].
    forms: Vec<Vec<Type>>,
}

impl EqualForms {
    fn of(equal: &EqualTypes) -> Self {
        let bindings = compose_result_constraints(equal.result_bindings());
        let map: Vec<_> = bindings.iter().map(|(at, arg)| (*at, arg)).collect();
        let mut forms = equal.result_forms(&map);
        settle_result_forms(&mut forms);
        Self {
            result_bindings: bindings,
            forms,
        }
    }

    fn project(&self, ty: &Type) -> Type {
        let map: Vec<_> = self
            .result_bindings
            .iter()
            .map(|(at, arg)| (*at, arg))
            .collect();
        let mut projected = substitute_within(ty, &map);
        normalize_result(&mut projected, &self.forms);
        projected
    }
}

/// GEN-3c, GEN-6b, GEN-6d: apply singleton choices and equalities before
/// comparing inputs and results. Two equated parameters retain a common symbolic identity.
/// The types of one value in `stated` are equal too (GEN-13b).
fn result_constraints(
    program: &Program,
    (module, candidate, signature, stated): (
        &BareReaders,
        &Declaration,
        &Signature,
        &[StatedValue],
    ),
    (owner, operator, contract): (&BareReaders, &Declaration, &Signature),
    (bindings, captured): (&[(Location, &Argument)], &[TypePackArgument]),
) -> Constraints {
    let mut links = petgraph::unionfind::UnionFind::<usize>::new(signature.generics.len());
    let mut assigned = Vec::new();
    let mut nonzero = Vec::new();
    let slot = |at| {
        signature
            .generics
            .iter()
            .position(|generic| generic.at == at)
    };
    let mut unresolved =
        |unit: &BareReaders, declaration: &Declaration, sig: &Signature, public: bool| {
            let Some(condition) = declaration.written_condition(program) else {
                return Vec::new();
            };
            let mut terms = Vec::new();
            conjoined_terms(
                &condition,
                &|term| term.relation() || term.quantifier().is_some(),
                &mut terms,
            );
            let mut open = Vec::new();
            let project = |at: Location| {
                if !public {
                    return Some(at);
                }
                lone_parameter(bindings.iter().find(|(key, _)| *key == at)?.1)
            };
            // GEN-3 condition 4, UNIT-13: `K == 0.0` admits both zeros, two
            // constants. It limits K without choosing one of them.
            let known = {
                let mut diagnostics = Diagnostics::default();
                let typer = unit.signature_reader(declaration, sig, &mut diagnostics);
                let mut known = typer.bindings();
                let memberships = typer.finite_domains().memberships();
                nonzero.extend(
                    sig.generics
                        .iter()
                        .filter(|generic| excludes_zero(&typer, &memberships, generic))
                        .filter_map(|generic| project(generic.at).and_then(slot)),
                );
                for (at, choices) in memberships {
                    match choices.as_slice() {
                        [one] => known.push((at, one.clone())),
                        [zero, ..] if choices.iter().all(either_zero) => {
                            known.push((at, zero.clone()));
                        }
                        _ => {}
                    }
                }
                known
            };
            for (at, arg) in &known {
                if let Some(index) = project(*at).and_then(slot) {
                    assigned.push((index, arg.clone()));
                }
            }
            for term in terms {
                // The signature of this reading has the type that the term states.
                if !public
                    && queried_term(program, &term)
                        .is_some_and(|(at, _)| stated.iter().any(|(value, _)| *value == at))
                {
                    continue;
                }
                match term.predicate() {
                    Some(Predicate::Membership)
                        if term.predicate_pair().is_some_and(|(_, set)| {
                            set.constraint_set() && set.parts().count() == 1
                        }) => {}
                    Some(Predicate::Equal) | None => {}
                    _ => continue,
                }
                let reads: Vec<_> = term.generic_reads(program).collect();
                if reads
                    .iter()
                    .all(|at| known.iter().any(|(bound, _)| bound == at) && project(*at).is_some())
                {
                    continue;
                }
                if term.predicate() == Some(Predicate::Equal)
                    && let Some((left, right)) = term.predicate_pair()
                    && let Some((index, other)) = projected_equality(
                        program,
                        (&left, &right),
                        sig,
                        signature,
                        if public { bindings } else { &[] },
                    )
                {
                    if let Some(peer) = lone_parameter(&other).and_then(slot) {
                        links.union(index, peer);
                    } else {
                        assigned.push((index, other));
                    }
                    continue;
                }
                open.extend(reads);
            }
            open
        };
    let own = unresolved(module, candidate, signature, false);
    let public = unresolved(owner, operator, contract, true);
    let in_pack = |at, pack: &TypePackArgument| pack.types.iter().any(|ty| mentions(ty, &[at]));
    let made_public = |at: Location| {
        bindings
            .iter()
            .filter(|(parameter, _)| public.contains(parameter))
            .any(|(_, argument)| match argument {
                Argument::Type(ty) => mentions(ty, &[at]),
                Argument::Constant(constant) => constant.value.names_one_of(&[at]),
                Argument::NoResult => false,
            })
            || captured.iter().any(|pack| {
                public.contains(&contract.generics[pack.parameter].at) && in_pack(at, pack)
            })
    };
    // GEN-3c, GEN-6d.1: use the same equality classes as generic
    // bodies. Only invariant parts of equal shapes are themselves equal.
    let generics = &signature.generics;
    let slots = Slots {
        parameters: generics
            .iter()
            .filter(|g| !matches!(g.kind, GenericKind::Pack { .. }))
            .map(|g| (g.at, symbolic_argument(g)))
            .collect(),
        is_pack: &|at| {
            slot(at).is_some_and(|i| matches!(generics[i].kind, GenericKind::Pack { .. }))
        },
    };
    let mut pairs = Vec::new();
    let mut fixed = Vec::new();
    for (index, generic) in generics.iter().enumerate() {
        let root = links.find(index);
        // UNIT-13: numeric equality alone does not identify the two zeros.
        if index != root
            && (!holds_float(generic) || nonzero.iter().any(|slot| links.find(*slot) == root))
        {
            pairs.push((
                symbolic_argument(generic),
                symbolic_argument(&generics[root]),
            ));
        }
        for (_, value) in assigned
            .iter()
            .filter(|(i, _)| *i == index || (holds_float(generic) && links.find(*i) == root))
        {
            if !either_zero(value) {
                pairs.push((symbolic_argument(generic), value.clone()));
            }
        }
        if !own.contains(&generic.at)
            && !made_public(generic.at)
            && (!matches!(generic.kind, GenericKind::Pack { .. })
                || captured.iter().any(|pack| in_pack(generic.at, pack)))
        {
            fixed.push(generic.at);
        }
    }
    let one_type: Vec<_> = stated
        .iter()
        .filter_map(|(_, types)| types.split_first())
        .flat_map(|(first, others)| others.iter().map(move |other| (first, other)))
        .filter(|(_, other)| crate::declared::names_parameter(other))
        .map(|(first, other)| (Argument::Type(first.clone()), Argument::Type(other.clone())))
        .collect();
    // Types that cannot be one are for the comparison of the value to report,
    // with what the rest of the `requires` says.
    let equal = if one_type.is_empty() {
        None
    } else {
        EqualTypes::of(pairs.iter().cloned().chain(one_type).collect(), &slots)
    };
    let equal = equal.or_else(|| EqualTypes::of(pairs, &slots));
    Constraints {
        fixed,
        open: own,
        equal: EqualForms::of(&equal.unwrap_or_default()),
    }
}

/// TYPE-14, GEN-6d.1: a class member is a lookup key. Normalize its
/// children too, so list<B?>? and list<C?>? use the same key when
/// B? == C?. Leave the member itself available for the lookup.
fn settle_result_forms(forms: &mut Vec<Vec<Type>>) {
    if forms.len() < 2 {
        return;
    }
    // One round propagates at least one level of nesting. A merge
    // can expose another equality. GEN-13d bounds the number of rounds.
    for _ in 0..crate::instance_set::NESTING {
        let previous = forms.clone();
        for form in forms.iter_mut().flatten() {
            normalize_result_parts(form, &previous);
        }
        // Substitution or normalizing a child can join two classes.
        let mut index = 0;
        while index < forms.len() {
            if let Some(peer) = forms[..index]
                .iter()
                .position(|class| forms[index].iter().any(|form| class.contains(form)))
            {
                let joined = forms.remove(index);
                forms[peer].extend(joined);
            } else {
                index += 1;
            }
        }
        if *forms == previous {
            break;
        }
    }
}

fn normalize_result_parts(ty: &mut Type, forms: &[Vec<Type>]) {
    use crate::substitution::{TypePart, for_each_part};
    for_each_part(ty, &mut |part| {
        if let TypePart::Type(inner) | TypePart::Key(inner) = part {
            normalize_result(inner, forms);
        }
    });
}

/// TYPE-14, GEN-6d.1: normalize only complete equivalent wrappers.
/// Choosing the smallest representative never expands the result.
fn normalize_result(ty: &mut Type, forms: &[Vec<Type>]) {
    if forms.is_empty() {
        return;
    }
    normalize_result_parts(ty, forms);
    if matches!(ty, Type::Nullable(_) | Type::Atomic(_) | Type::Delta(_))
        && let Some(class) = forms.iter().find(|class| class.contains(ty))
        && let Some(first) = class
            .iter()
            .min_by_key(|form| crate::substitution::weight(form))
    {
        *ty = first.clone();
    }
}

/// GEN-3c, GEN-6d.1, TYPE-14: mutually nullable parameters can form a
/// satisfiable cycle. Each nullable binding guarantees a wrapper even
/// when its payload is unknown. Dependents keep that shape too.
fn open_result_cycles(pending: &mut [(Location, Argument)]) {
    let mut graph = petgraph::graph::DiGraph::new();
    let nodes: Vec<_> = pending.iter().map(|_| graph.add_node(())).collect();
    for (source, (_, argument)) in nodes.iter().zip(pending.iter()) {
        let Argument::Type(ty) = argument else {
            continue;
        };
        for (target, (at, _)) in nodes.iter().zip(pending.iter()) {
            if mentions(ty, &[*at]) {
                graph.add_edge(*source, *target, ());
            }
        }
    }
    for component in petgraph::algo::kosaraju_scc(&graph) {
        if component.len() > 1 || graph.contains_edge(component[0], component[0]) {
            for member in component {
                match &mut pending[member.index()].1 {
                    Argument::Type(Type::Nullable(payload)) => **payload = Type::Unknown,
                    binding => *binding = Argument::Type(Type::Unknown),
                }
            }
        }
    }
}

/// GEN-6d.1: resolve leaves first so A == list<B> and B == list<C>
/// give the same projection for A and list<B>. Each round removes at
/// least one binding or opens the remaining cycles. GEN-13d bounds
/// each expansion in substitute_within and the total expansion weight.
fn compose_result_constraints(mut pending: Vec<(Location, Argument)>) -> Vec<(Location, Argument)> {
    if pending.len() < 2 {
        return pending;
    }
    let mut resolved = Vec::new();
    let mut remaining = crate::substitution::WEIGHT;
    for _ in 0..crate::instance_set::NESTING {
        let open: Vec<_> = pending.iter().map(|(at, _)| *at).collect();
        let (mut ready, waiting): (Vec<_>, Vec<_>) = pending
            .into_iter()
            .partition(|(_, arg)| !matches!(arg, Argument::Type(ty) if mentions(ty, &open)));
        pending = waiting;
        if ready.is_empty() {
            open_result_cycles(&mut pending);
            continue;
        }
        let map: Vec<_> = resolved.iter().map(|(at, arg)| (*at, arg)).collect();
        for (_, arg) in &mut ready {
            if let Argument::Type(ty) = arg
                && !map.is_empty()
                && crate::type_facts::mentions_any(ty)
            {
                let projected = substitute_within(ty, &map);
                if let Some(left) = remaining.checked_sub(crate::substitution::weight(&projected)) {
                    remaining = left;
                    *ty = projected;
                } else {
                    *ty = Type::Unknown;
                }
            }
        }
        resolved.extend(ready);
        if pending.is_empty() {
            return resolved;
        }
    }
    // Over-deep dependencies cannot prove a mismatch.
    resolved.extend(
        pending
            .into_iter()
            .map(|(at, _)| (at, Argument::Type(Type::Unknown))),
    );
    resolved
}

/// UNIT-13: a constant that `==` finds equal to a different constant.
fn either_zero(argument: &Argument) -> bool {
    matches!(argument, Argument::Constant(constant)
        if super::quantifiers::contains_float_zero(&constant.value))
}

/// GEN-3 condition 4: whether the `requires` being read admits neither zero
/// for `generic`. An aggregate is told only by the choices it is given.
fn excludes_zero(
    typer: &super::Typer<'_>,
    memberships: &[(Location, Vec<Argument>)],
    generic: &GenericParameter,
) -> bool {
    match &generic.kind {
        GenericKind::Value(Type::Scalar(Scalar::F64)) => [0.0, -0.0].into_iter().all(|zero| {
            let zero = Argument::Constant(Constant {
                text: format!("{zero:?}"),
                value: ConstantValue::Float(zero),
            });
            !typer.admits_trial(&[(generic.at, zero)])
        }),
        _ => memberships.iter().any(|(at, choices)| {
            *at == generic.at
                && super::requirements::all_known(choices)
                && !choices.iter().any(either_zero)
        }),
    }
}

/// Whether a value parameter can hold an `f64`, alone or in an aggregate.
fn holds_float(generic: &GenericParameter) -> bool {
    matches!(&generic.kind, GenericKind::Value(ty)
        if ty.any_part(&|part| matches!(part, Type::Scalar(Scalar::F64)), &|_| false))
}

/// GEN-6: a candidate declares the operator's result, when this
/// declaration determines it, and declares one only if the operator does.
fn result_error(
    expected: &Option<Type>,
    actual: &Option<Type>,
    constraints: &Constraints,
) -> Option<String> {
    let differs = |left: &Type, right: &Type| {
        let project = |ty| constraints.equal.project(ty);
        mismatched_result(&project(left), &project(right), &constraints.fixed)
    };
    match (expected, actual) {
        (Some(expected), Some(actual)) => differs(expected, actual).then(|| {
            format!(
                "this candidate declares result `{actual}` where the operator gives these parameters result `{expected}`"
            )
        }),
        (Some(expected), None) => Some(format!(
            "this candidate declares no result where the operator gives these parameters result `{expected}`"
        )),
        (None, Some(actual)) => Some(format!(
            "this candidate declares result `{actual}` where the operator declares no result"
        )),
        _ => None,
    }
}

/// An earlier error in either declaration can invalidate the comparison.
fn declaration_has_error(
    program: &Program,
    declaration: &Declaration,
    diagnostics: &Diagnostics,
) -> bool {
    let span = declaration.extent(program);
    diagnostics.as_slice().iter().any(|diagnostic| {
        diagnostic.severity == Severity::Error
            && diagnostic.primary.file == declaration.at.file
            && (span.start..span.end).contains(&diagnostic.primary.span.start)
    })
}

/// GEN-6: a candidate may guarantee the value of a nullable or fallible
/// operator result. A fixed plain result admits neither possible failure.
fn mismatched_result(expected: &Type, actual: &Type, fixed: &[Location]) -> bool {
    // A repeated candidate variable is a known relationship even before its
    // type is chosen: `X` and a wrapper around that same `X` cannot agree.
    if let Type::Parameter { .. } = expected
        && wrapper_payload(actual) == Some(expected)
    {
        return true;
    }
    let fits = |left: &Type, right: &Type| !result_types_differ(left, right, fixed);
    if payload_fits(expected, actual, fits) {
        return false;
    }
    let result = match expected {
        Type::Nullable(inner) => inner.as_ref(),
        expected => expected,
    };
    !matches!(result, Type::Result { value, error }
        if **error == Type::Error && payload_fits(value, actual, fits))
}

fn wrapper_payload(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Nullable(value) => Some(value),
        Type::Result { value, error } if **error == Type::Error => Some(value),
        _ => None,
    }
}
