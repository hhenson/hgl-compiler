//! GEN-6 declaration checks for a candidate's parameter modifiers, result
//! and its operator's requirements, and the candidates of a member or an
//! index read that no read selects (GEN-19). The signature pass runs these
//! before bodies are typed.

use super::candidates::{parameter_types, payload_fits};
use super::equal_types::{EqualTypes, Slots};
use crate::values::operands::DeclarationOperands;
use crate::values::operands::SourceOperands;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location, Severity};

use super::requirements::{RequirementSource, conjoined_terms};
use crate::body::Slot;
use crate::body::terms::Predicate;
use crate::constant::{Constants, Scope};
use crate::declared::{
    MemberTypes, lone_parameter, mentions, result_types_differ, substitute_within,
    symbolic_argument,
};
use crate::program::{Declaration, OperatorRef, Program};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, NamedKind, Scalar,
    Signature, Type,
};
use crate::{codes, error};

use super::forms::index_collection;
use super::forms::is_row;
use super::places::owner_shape;
use super::requirements::declared_condition;
use super::tables::BareReaders;

mod dispatch;
mod ties;
#[cfg(test)]
pub(crate) use ties::take_core_searches;
pub(crate) use ties::{CoreTies, warn_ties};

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
            if let Some(problem) = missing_modifier(public, signature) {
                diagnostics.emit(problem);
                continue;
            }
            if let Some(problem) =
                core_read(program, (index, candidate, signature), operator, declared)
            {
                diagnostics.emit(problem);
                continue;
            }
            let mut parameters = match parameter_types(public, signature, role, parents.as_ref()) {
                Ok(parameters) => parameters,
                Err(at) => {
                    if let Some(choice) = choice {
                        diagnostics.emit(
                            choice.parameter_error(at, "inconsistent bindings for the parameters"),
                        );
                    }
                    continue;
                }
            };
            settle_absent_result(public, signature, &mut parameters.arguments);
            settle_output(public, signature, &mut parameters.arguments);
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
                diagnostics.emit(problem.with_related(declared.at, "the public declaration"));
                continue;
            }
            let expected = parameters.projected_result(public, signature);
            let (fixed, equal) = result_constraints(
                program,
                (readers(index), candidate, signature),
                (readers(operator.module), declared, public),
                (&bindings, &parameters.captured),
            );
            if let Some(message) = result_error(&expected, &signature.result, &fixed, &equal) {
                let at = candidate
                    .source_root(program, crate::body::Slot::Result)
                    .filter(|ty| ty.store.origin(ty.site()).is_written())
                    .map_or(candidate.at, |ty| ty.at());
                diagnostics.emit(
                    error(Category::Operator, codes::IMPL_RESULT, at, message, "GEN-6")
                        .with_related(declared.at, "the operator's declaration"),
                );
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
                diagnostics.emit(problem.with_related(declared.at, "the mesh with its block"));
            }
            if violates_requirement(
                program,
                operator,
                public,
                (readers(index), candidate, signature),
                &parameters,
                &constants,
            ) {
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
    key_structs.warn(program, diagnostics);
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
fn settle_output(public: &Signature, signature: &Signature, arguments: &mut [Argument]) {
    // GEN-6b: the implementation also supplies output-only parameters.
    // Never use its result to overwrite a binding established by an input.
    if let (Some(pattern), Some(result)) = (&public.result, &signature.result) {
        let mut found = vec![None; public.generics.len()];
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
        for ((generic, argument), inferred) in public.generics.iter().zip(arguments).zip(found) {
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
    let arguments = &parameters.arguments;
    let owner = (operator.module, operator.declaration);
    let declared = &program.modules[owner.0].declarations[owner.1];
    let Some(condition) = declared.written_condition(program) else {
        return false;
    };
    let violates = |arguments: &[Argument]| {
        let packs = &parameters.captured;
        in_scope(
            program,
            owner,
            public,
            (arguments, packs),
            constants,
            |scope| {
                declared_condition(scope, owner, (arguments, packs), &condition) == Some(false)
                    || excluded_shape(program, &condition, scope.arguments)
            },
        )
    };
    if violates(arguments) {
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

/// Read in the scope of the declaration `owner`, `arguments` given to its
/// generic parameters and `captured` to its type packs.
fn in_scope<T>(
    program: &Program,
    owner: (usize, usize),
    signature: &Signature,
    (arguments, captured): (&[Argument], &[crate::hir::TypePackArgument]),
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

/// GEN-3c, GEN-6d: apply singleton choices and equalities before comparing
/// results. Two equated parameters retain a common symbolic identity.
fn result_constraints(
    program: &Program,
    (module, candidate, signature): (&BareReaders, &Declaration, &Signature),
    (owner, operator, contract): (&BareReaders, &Declaration, &Signature),
    (bindings, captured): (&[(Location, &Argument)], &[crate::hir::TypePackArgument]),
) -> (Vec<Location>, EqualTypes) {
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
    (fixed, EqualTypes::of(pairs, &slots).unwrap_or_default())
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
    fixed: &[Location],
    equal: &EqualTypes,
) -> Option<String> {
    let differs = |left: &Type, right: &Type| {
        let replacements = compose_result_constraints(equal.result_bindings());
        let map: Vec<_> = replacements.iter().map(|(at, arg)| (*at, arg)).collect();
        let mut forms = equal.result_forms(&map);
        settle_result_forms(&mut forms);
        if map.is_empty() && forms.is_empty() {
            return mismatched_result(left, right, fixed);
        }
        let project = |ty| {
            let mut projected = substitute_within(ty, &map);
            normalize_result(&mut projected, &forms);
            projected
        };
        mismatched_result(&project(left), &project(right), fixed)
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
