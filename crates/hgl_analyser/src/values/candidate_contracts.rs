//! GEN-6 declaration checks for a candidate's parameter modifiers, result
//! and its operator's requirements, and the candidates of a member or an
//! index read that no read selects (GEN-19). The signature pass runs these
//! before bodies are typed.

use super::candidates::{parameter_types, payload_fits};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location, Severity};

use super::requirements::{RequirementSource, conjoined_terms};
use crate::body::Slot;
use crate::body::terms::Predicate;
use crate::constant::{Constants, Scope};
use crate::declared::{
    lone_parameter, mentions, result_types_differ, substitute_within, symbolic_argument,
};
use crate::program::{Declaration, DeclarationKind, OperatorRef, Program};
use crate::types::{
    Argument, Detail, GenericKind, GenericParameter, NamedKind, Scalar, Signature, Type,
};
use crate::{codes, error};

use super::forms::index_collection;
use super::forms::is_row;
use super::requirements::declared_requirement;
use super::tables::BareReaders;

mod dispatch;
mod ties;

/// Report contradictions and ties that follow from the candidates' declarations.
pub(crate) fn check_candidate_contracts(
    program: &Program,
    diagnostics: &mut Diagnostics,
    tests: bool,
) {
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
            // GEN-40: a mesh candidate does not implement an operator contract.
            if declared.kind == DeclarationKind::Mesh {
                continue;
            }
            let dispatch = declared.kind == DeclarationKind::Dispatch;
            let parents = if dispatch {
                match dispatch::candidate(program, candidate, signature, public) {
                    Ok(parents) => Some(parents),
                    Err(problem) => {
                        diagnostics
                            .emit(problem.with_related(declared.at, "the dispatch declaration"));
                        continue;
                    }
                }
            } else {
                None
            };
            if let Some(problem) = missing_modifier(public, signature) {
                diagnostics.emit(problem);
                continue;
            }
            // GEN-19, GEN-19c to GEN-19e: core's own candidates are core's to
            // declare, whatever type they are for.
            let core = program.core();
            if core == Some(operator.module)
                && core != Some(index)
                && let Some(first) = signature
                    .parameters
                    .iter()
                    .find(|parameter| !parameter.configuration)
                && let Some((code, rule, message)) = language_read(&declared.name, &first.ty)
            {
                let at = candidate
                    .source_root(program, Slot::ParamType(0))
                    .map_or(first.at, |ty| ty.at());
                diagnostics.emit(
                    error(Category::Operator, code, at, message, rule)
                        .with_related(declared.at, "the operator's declaration"),
                );
                continue;
            }
            let mut parameters = match parameter_types(public, signature, role, parents.as_ref()) {
                Ok(parameters) => parameters,
                Err(at) => {
                    if dispatch {
                        diagnostics.emit(dispatch::parameter_error(
                            at,
                            "inconsistent bindings for the dispatch parameters",
                        ));
                    }
                    continue;
                }
            };
            bind_absent_result(public, signature, &mut parameters.arguments);
            let bindings = parameters.bindings(public);
            if dispatch
                && let Some(problem) = dispatch::bound_inputs(
                    program,
                    (index, candidate, signature),
                    operator,
                    public,
                    &bindings,
                    &parameters,
                )
            {
                diagnostics.emit(problem.with_related(declared.at, "the dispatch declaration"));
                continue;
            }
            let expected = parameters.projected_result(public, signature);
            let (fixed, replacements) = result_constraints(
                program,
                (readers(index), candidate, signature),
                (readers(operator.module), declared, public),
                (&bindings, &parameters.captured),
            );
            if let Some(message) = result_error(&expected, &signature.result, &fixed, &replacements)
            {
                let at = candidate
                    .source_root(program, crate::body::Slot::Result)
                    .filter(|ty| ty.store.origin(ty.site()).is_written())
                    .map_or(candidate.at, |ty| ty.at());
                diagnostics.emit(
                    error(Category::Operator, codes::IMPL_RESULT, at, message, "GEN-6")
                        .with_related(declared.at, "the operator's declaration"),
                );
            }
            if declared.written_condition(program).is_some()
                && violates_requirement(
                    program,
                    operator,
                    public,
                    (readers(index), candidate, signature),
                    &parameters,
                    &constants,
                )
            {
                diagnostics.emit(
                    error(
                        Category::Operator,
                        codes::IMPL_REQUIRES,
                        candidate.at,
                        "this candidate cannot satisfy the operator's `requires`".to_string(),
                        "GEN-6",
                    )
                    .with_related(declared.at, "the operator's declaration"),
                );
            }
        }
    }
    ties::check(program, diagnostics, tests);
}

/// GEN-1, GEN-6d: only a complete result parameter may bind to none.
fn bind_absent_result(public: &Signature, signature: &Signature, arguments: &mut [Argument]) {
    // GEN-6: the candidate's own result can settle an otherwise
    // unbound result-only parameter.
    if signature.result.is_none()
        && let Some(Type::Parameter { at, .. }) = &public.result
        && let Some(argument) =
            public
                .generics
                .iter()
                .zip(arguments)
                .find_map(|(generic, argument)| {
                    (generic.at == *at && generic.result_only).then_some(argument)
                })
        && matches!(argument, Argument::Type(Type::Unknown))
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

/// GEN-6b.5: a candidate must satisfy the public requirement wherever
/// its declared parameters already decide the answer.
fn violates_requirement(
    program: &Program,
    operator: OperatorRef,
    public: &Signature,
    (module, candidate, signature): (&BareReaders, &Declaration, &Signature),
    parameters: &super::candidates::ParameterTypes,
    constants: &Constants,
) -> bool {
    let mut arguments = parameters.arguments.clone();
    // GEN-6b: the implementation also supplies output-only parameters.
    // Never use its result to overwrite a binding established by an input.
    if let (Some(pattern), Some(result)) = (&public.result, &signature.result) {
        let mut found = vec![None; public.generics.len()];
        let pattern = super::candidates::success_pattern(pattern, result);
        super::unification::infer(pattern, result, &public.generics, &mut found);
        for ((generic, argument), inferred) in public.generics.iter().zip(&mut arguments).zip(found)
        {
            if !matches!(generic.kind, GenericKind::Pack { .. })
                && !public
                    .parameters
                    .iter()
                    .any(|input| mentions(&input.ty, &[generic.at]))
                && matches!(argument, Argument::Type(Type::Unknown))
                && let Some(inferred) = inferred
            {
                *argument = inferred;
            }
        }
    }
    let violates = |arguments: &[Argument]| {
        let bindings: Vec<_> = public
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(arguments)
            .collect();
        let parameter = |at| {
            let generic = public.generics.iter().find(|generic| generic.at == at)?;
            match &generic.kind {
                GenericKind::Value(ty) => Some(substitute_within(ty, &bindings)),
                _ => None,
            }
        };
        let declared = &program.modules[operator.module].declarations[operator.declaration];
        let packs: Vec<_> = parameters
            .captured
            .iter()
            .map(|pack| (public.generics[pack.parameter].at, pack))
            .collect();
        let scope = Scope {
            program,
            file: declared.at.file,
            parameter: &parameter,
            arguments: &bindings,
            type_packs: &packs,
            constants,
        };
        declared_requirement(
            &scope,
            (operator.module, operator.declaration),
            arguments,
            &parameters.captured,
        ) == Some(false)
            || excluded_shape(program, declared, &bindings)
    };
    if violates(&arguments) {
        return true;
    }
    if signature.generics.is_empty() || candidate.written_condition(program).is_none() {
        return false;
    }
    // GEN-3c: a finite candidate domain rules out the candidate only if
    // every assignment contradicts the public requirement.
    let mut diagnostics = Diagnostics::default();
    let typer = module.signature_reader(candidate, signature, &mut diagnostics);
    let bounds = typer.bindings();
    let domains = typer.finite_domains();
    let choices = domains.memberships();
    if bounds.is_empty() && choices.is_empty() {
        return false;
    }
    let trials = if choices.is_empty() {
        vec![Vec::new()]
    } else {
        typer.admitted_trials(&domains, &choices)
    };
    !trials.is_empty()
        && trials.len() <= crate::INSTANCES
        && trials.iter().all(|trial| {
            let map: Vec<_> = trial
                .iter()
                .chain(&bounds)
                .map(|(at, arg)| (*at, arg))
                .collect();
            let placed: Vec<_> = arguments
                .iter()
                .map(|arg| crate::substitution::placed(arg, &map))
                .collect();
            violates(&placed)
        })
}

/// GEN-6b: even a symbolic input can have a known outer shape or be
/// identical to a second input. Only unconditional relations are evidence.
fn excluded_shape(
    program: &Program,
    operator: &Declaration,
    bindings: &[(Location, &Argument)],
) -> bool {
    let Some(condition) = operator.written_condition(program) else {
        return false;
    };
    let mut terms = Vec::new();
    conjoined_terms(&condition, &|term| term.relation(), &mut terms);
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
                Some(false) if super::requirements::types_may_meet(&ty, &other, &|_| false) => None,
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
/// them deep (GEN-19e). `None` for any other type, a type parameter alone
/// among them, and for any other operator.
fn language_read(name: &str, first: &Type) -> Option<(&'static str, &'static str, String)> {
    let mut read = first;
    while let Type::Nullable(inner) | Type::Result { value: inner, .. } = read {
        read = inner;
    }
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
    matches!(
        ty,
        Type::Error
            | Type::Named {
                kind: NamedKind::Struct | NamedKind::Native,
                ..
            }
            | Type::Scalar(
                Scalar::Bytes
                    | Scalar::Date
                    | Scalar::Time
                    | Scalar::ZonedTime
                    | Scalar::CivilDatetime
                    | Scalar::Datetime
                    | Scalar::ZonedDatetime
            )
    )
}

/// GEN-6 and FN-15: a candidate preserves const. Only the candidate
/// can mark a parameter var, so a public var has its own declaration error.
fn missing_modifier(public: &Signature, candidate: &Signature) -> Option<Diagnostic> {
    public
        .parameters
        .iter()
        .zip(public.candidate_parameters(candidate))
        .find_map(|(parameter, slot)| {
            let given = &candidate.parameters[slot?];
            let mode = if parameter.constant && !given.constant {
                "`const` modifier"
            } else if matches!(
                (&parameter.ty, &given.ty),
                (Type::Function(expected), Type::Function(given)) if expected.value && !given.value
            ) {
                "`const fn` parameter mode"
            } else {
                return None;
            };
            // GEN-23: point to the candidate and relate the public parameter.
            Some(
                error(
                    Category::Operator,
                    codes::IMPL_PARAMETER,
                    given.at,
                    format!("parameter `{}` must keep the operator's {mode}", given.name),
                    "GEN-6",
                )
                .with_related(parameter.at, "the operator's parameter"),
            )
        })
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
    // GEN-3c: a nested extent such as N in list<i64, N> can still be open.
    let known = super::requirements::all_known(std::slice::from_ref(&other));
    (known || slot(&other).is_some()).then_some((index, other))
}

/// GEN-3c, GEN-6d: apply singleton choices and equalities before comparing
/// results. Two equated parameters retain a common symbolic identity.
fn result_constraints(
    program: &Program,
    (module, candidate, signature): (&BareReaders, &Declaration, &Signature),
    (owner, operator, contract): (&BareReaders, &Declaration, &Signature),
    (bindings, captured): (&[(Location, &Argument)], &[crate::hir::TypePackArgument]),
) -> (Vec<Location>, Vec<(Location, Argument)>) {
    let mut links = petgraph::unionfind::UnionFind::<usize>::new(signature.generics.len());
    let mut assigned = Vec::new();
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
                for (at, choices) in typer.finite_domains().memberships() {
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
    let in_pack =
        |at, pack: &crate::hir::TypePackArgument| pack.types.iter().any(|ty| mentions(ty, &[at]));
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
    // Resolve the whole class after both declarations have contributed
    // their equalities. The concrete choice may come from either one.
    let mut replacements = Vec::new();
    let mut fixed = Vec::new();
    for (index, generic) in signature.generics.iter().enumerate() {
        let root = links.find(index);
        let value = assigned
            .iter()
            .find(|(slot, _)| links.find(*slot) == root)
            .map(|(_, value)| value);
        // GEN-3 condition 4, UNIT-13: equal parameters can hold opposite
        // zeros. Only a choice that is no zero makes them one constant.
        if let Some(value) = value.filter(|value| !either_zero(value)) {
            replacements.push((generic.at, value.clone()));
        } else if value.is_none() && index != root && !holds_float(generic) {
            replacements.push((generic.at, symbolic_argument(&signature.generics[root])));
        }
        if !own.contains(&generic.at)
            && !made_public(generic.at)
            && (!matches!(generic.kind, GenericKind::Pack { .. })
                || captured.iter().any(|pack| in_pack(generic.at, pack)))
        {
            fixed.push(generic.at);
        }
    }
    (fixed, replacements)
}

/// UNIT-13: a constant that `==` finds equal to a different constant.
fn either_zero(argument: &Argument) -> bool {
    matches!(argument, Argument::Constant(constant)
        if super::quantifiers::contains_float_zero(&constant.value))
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
    fixed: &[Location],
    replacements: &[(Location, Argument)],
) -> Option<String> {
    let differs = |left: &Type, right: &Type| {
        if replacements.is_empty() {
            return mismatched_result(left, right, fixed);
        }
        let map: Vec<_> = replacements.iter().map(|(at, arg)| (*at, arg)).collect();
        mismatched_result(
            &substitute_within(left, &map),
            &substitute_within(right, &map),
            fixed,
        )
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
