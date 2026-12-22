//! Materializes concrete callable and operator-candidate requests from
//! `instantiate` declarations (GEN-8).
//!
//! An `instantiate` request validates its target, arity, pack cardinality,
//! argument kinds, and dependent value types in `read`, and unstable keys in
//! `key_types`. Once all bodies, signatures, and `requires` clauses are ready,
//! this pass resolves each valid request to the concrete generic functions or
//! matching generic operator candidates that lowering should instantiate
//! without generating a call or an export. A value parameter the request does
//! not write takes its default, as in a call (GEN-2d), and one whose default
//! fails rejects the request. Open `_` slots, and omitted parameters without a
//! default, retain their generic parameters and only materialize candidates
//! whose own generic parameters are completely fixed.

use std::cell::RefCell;

use hgl_diagnostics::{Diagnostic, Diagnostics, Location, Severity};

use crate::declared::substitute_within;
use crate::hir;
use crate::program::{Declaration, DeclarationKind, OperatorRef, Program};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, InstantiationRequest,
    Scalar, Signature, Type,
};

use super::candidates::FailedDefault;
use super::fit::whole;
use super::inference::{
    default_fails, defaulted_argument, failing_default, generic_value_place, infer, mentions,
};
use super::operands::generic_default;
use super::{Typer, tables};

/// Populates [`crate::Module::instantiation_requests`] for every module in `program`
/// from its valid `instantiate` declarations (GEN-8), and reports a request
/// that leaves a parameter to a default it cannot take (GEN-2d).
pub(crate) fn materialize(program: &mut Program, diagnostics: &mut Diagnostics) {
    let mut collected: Vec<Vec<InstantiationRequest>> = Vec::with_capacity(program.modules.len());
    let mut faults = Vec::new();
    for module_index in 0..program.modules.len() {
        let requests = materialize_module(program, module_index, diagnostics, &mut faults);
        collected.push(requests);
    }
    for fault in faults {
        diagnostics.emit(fault);
    }
    for (module, requests) in program.modules.iter_mut().zip(collected) {
        module.instantiation_requests = requests;
    }
}

fn materialize_module(
    program: &Program,
    module_index: usize,
    diagnostics: &Diagnostics,
    faults: &mut Vec<Diagnostic>,
) -> Vec<InstantiationRequest> {
    let module = &program.modules[module_index];
    if module.instantiation_checks.is_empty() {
        return Vec::new();
    }
    let (written, calls) = tables(module);
    let selecting = RefCell::new(Vec::new());
    let found = super::Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    let mut requests = Vec::new();

    for check in &module.instantiation_checks {
        if has_error_in(diagnostics, check.at) {
            continue;
        }
        // GEN-8: a paired request keeps its original item through both trials.
        let tree = &program.body_tree;
        let body = tree.owner(check.owner);
        let file_index = super::required(
            module
                .files
                .iter()
                .position(|file| file.header == body.key.file as usize),
        );
        let stand_in = super::stand_in(
            tree,
            "instantiate",
            Location::new(
                module.files[file_index].file,
                body.origin(check.request.at).span,
            ),
            file_index,
            check.owner,
            false,
        );
        let mut silent = Diagnostics::new();
        let mut typer = Typer::bare(program, module, &stand_in, &empty, found, &mut silent);
        let callee_module = &program.modules[check.callee.0];
        let callee_decl = &callee_module.declarations[check.callee.1];
        let Some(Detail::Callable(signature)) = callee_module.details.get(check.callee.1) else {
            continue;
        };
        let arguments = resolve_arguments(&mut typer, check.at, signature, &check.arguments);

        match callee_decl.kind {
            DeclarationKind::Function(_) => {
                if let Some(request) = materialize_function(
                    &mut typer,
                    check.at,
                    check.callee,
                    signature,
                    &arguments,
                    faults,
                ) {
                    push_unique(&mut requests, request);
                }
            }
            DeclarationKind::Operator => {
                for request in materialize_operator(
                    &mut typer,
                    check.at,
                    OperatorRef {
                        module: check.callee.0,
                        declaration: check.callee.1,
                    },
                    signature,
                    &arguments,
                    faults,
                ) {
                    push_unique(&mut requests, request);
                }
            }
            _ => {}
        }
    }
    requests
}

/// True when `diagnostics` already carries an error inside `at` (ERR-9).
fn has_error_in(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|report| {
        report.severity == Severity::Error
            && report.primary.file == at.file
            && at.span.start <= report.primary.span.start
            && report.primary.span.end <= at.span.end
    })
}

/// Resolves written `instantiate` arguments in the request owner's scope.
/// A deferred span names the entire value argument, which is evaluated after
/// its cold operands are checked (TYPE-18, GEN-8).
fn resolve_arguments(
    typer: &mut Typer<'_>,
    at: Location,
    signature: &Signature,
    arguments: &[Argument],
) -> Vec<Argument> {
    arguments
        .iter()
        .enumerate()
        .map(|(slot, argument)| match argument {
            Argument::Type(ty) => Argument::Type(typer.resolve_deferred_in_type(at, ty)),
            Argument::Constant(Constant {
                text,
                value: ConstantValue::DeferredTypeQuery(expr_at),
            }) => {
                let expected = match signature.generics.get(slot).map(|generic| &generic.kind) {
                    Some(GenericKind::Value(pattern)) => {
                        // The argument is read in the owner's scope, with the
                        // type its callee's slot expects (GEN-8, EXPR-5).
                        let map: Vec<_> = signature
                            .generics
                            .iter()
                            .map(|generic| generic.at)
                            .zip(arguments)
                            .collect();
                        Some(substitute_within(pattern, &map))
                    }
                    _ => None,
                };
                Argument::Constant(Constant {
                    text: text.clone(),
                    value: typer.resolve_deferred_constant(*expr_at, None, expected.as_ref(), None),
                })
            }
            Argument::Constant(_) | Argument::NoResult => argument.clone(),
        })
        .collect()
}

/// True when `ty` is fully concrete and can identify a lowered instance:
/// no `Unknown`, no generic parameter or pack member, and no `any`
/// (TYPE-8, GEN-8).
fn is_concrete_type(ty: &Type) -> bool {
    whole(ty)
        && !ty.any_part(&|part| matches!(part, Type::Scalar(Scalar::Any)), &|_| {
            false
        })
}

/// True when `argument` is fully concrete and ready to identify an instance
/// in lowering (no `_` hole, no unresolved generic parameter, no `any`, and no
/// unevaluated constant).
fn is_concrete_argument(argument: &Argument) -> bool {
    match argument {
        Argument::Type(ty) => is_concrete_type(ty),
        Argument::Constant(constant) => {
            crate::constant::worked_out(&constant.value)
                && !matches!(
                    constant.value,
                    ConstantValue::Unknown
                        | ConstantValue::Unevaluated
                        | ConstantValue::DeferredTypeQuery(_)
                        | ConstantValue::DeferredDefaultQuery(_)
                        | ConstantValue::InstanceTypeQuery { .. }
                )
        }
        Argument::NoResult => true,
    }
}

/// True when `signature` can be instantiated without runtime call arguments
/// (no runtime parameter pack and no static function parameter).
fn supports_standalone_instance(signature: &Signature) -> bool {
    !signature
        .parameters
        .iter()
        .any(|parameter| parameter.pack.is_some() || matches!(parameter.ty, Type::Function(_)))
}

/// Materializes a direct generic function request when all of its generic
/// parameters are concretely bound and its `requires` hold (GEN-8).
fn materialize_function(
    typer: &mut Typer<'_>,
    at: Location,
    callee: (usize, usize),
    signature: &Signature,
    arguments: &[Argument],
    faults: &mut Vec<Diagnostic>,
) -> Option<InstantiationRequest> {
    let program = typer.env.program;
    if signature.generics.is_empty()
        || program.modules[callee.0].bodies.get(callee.1)?.is_none()
        || !supports_standalone_instance(signature)
    {
        return None;
    }

    let first_pack = signature
        .generics
        .iter()
        .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
    let fixed_count = first_pack.unwrap_or(signature.generics.len());
    let completed;
    let arguments = if arguments.len() < fixed_count {
        completed = with_defaults(typer, at, callee, signature, arguments, faults)?;
        &completed[..]
    } else {
        arguments
    };
    if !arguments[..fixed_count].iter().all(is_concrete_argument) {
        return None;
    }

    let mut generics = arguments[..fixed_count].to_vec();
    let mut type_packs = Vec::new();
    if let Some(pack_index) = first_pack {
        // Only a single positional pack (for example `tuple<Ts>`) can be
        // materialized from written generic arguments alone (GEN-8, GEN-10).
        if pack_index + 1 != signature.generics.len() {
            return None;
        }
        let GenericKind::Pack { minimum, maximum } = signature.generics[pack_index].kind else {
            return None;
        };
        let pack_args = &arguments[fixed_count..];
        if pack_args.is_empty() {
            // GEN-8: an omitted trailing pack slot stays open rather than
            // binding to the empty pack, even when its minimum arity is 0.
            return None;
        }
        let pack_count = pack_args.len() as u64;
        if pack_count < minimum || maximum.is_some_and(|max| pack_count > max) {
            return None;
        }
        let mut pack_types = Vec::with_capacity(pack_args.len());
        for argument in pack_args {
            let Argument::Type(ty) = argument else {
                return None;
            };
            if !is_concrete_type(ty) {
                return None;
            }
            pack_types.push(ty.clone());
        }
        generics.push(Argument::Type(Type::Unknown));
        type_packs.push(hir::TypePackArgument::positional(pack_index, pack_types));
    } else if arguments.len() > fixed_count {
        return None;
    }

    if !requires_satisfied(typer, callee, &generics, &type_packs) {
        return None;
    }
    let requirements = typer.answers(callee.0, callee.1, &generics);
    Some(InstantiationRequest {
        at,
        target: callee,
        generics,
        type_packs,
        requirements,
    })
}

/// GEN-2d: the arguments of a request of a function, with what a call that
/// writes the same ones takes for the parameters left out: what `requires`
/// binds, and then the defaults. `None` where one stays open, or its default
/// fails or is not of its type here, which is reported.
fn with_defaults(
    typer: &mut Typer<'_>,
    at: Location,
    callee: (usize, usize),
    signature: &Signature,
    arguments: &[Argument],
    faults: &mut Vec<Diagnostic>,
) -> Option<Vec<Argument>> {
    let mut found: Vec<_> = arguments.iter().cloned().map(Some).collect();
    found.resize(signature.generics.len(), None);
    let reported = typer.results.diagnostics.len();
    typer.complete_function_bindings(at, callee, signature, (&[], &[]), &mut found, None);
    let new = &typer.results.diagnostics.as_slice()[reported..];
    if !new.is_empty() {
        faults.extend(new.iter().cloned());
        return None;
    }
    let first_pack = (signature.generics.iter())
        .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
    found.truncate(first_pack.unwrap_or(signature.generics.len()));
    found.into_iter().collect()
}

/// Materializes every non-test generic candidate of `operator` whose own
/// generic parameters are completely fixed by `arguments` and whose `requires`
/// hold (GEN-6, GEN-8).
fn materialize_operator(
    typer: &mut Typer<'_>,
    at: Location,
    operator: OperatorRef,
    public: &Signature,
    arguments: &[Argument],
    faults: &mut Vec<Diagnostic>,
) -> Vec<InstantiationRequest> {
    let program = typer.env.program;
    if public
        .generics
        .iter()
        .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
    {
        return Vec::new();
    }

    let mut pub_map: Vec<(Location, &Argument)> = Vec::new();
    let mut open_public: Vec<Location> = Vec::new();
    let mut op_values: Vec<(&str, &Argument)> = Vec::new();
    // GEN-8a: `_` retains a parameter, which then takes no default.
    let mut retained: Vec<&GenericParameter> = Vec::new();
    for (index, generic) in public.generics.iter().enumerate() {
        match arguments.get(index) {
            Some(argument) if is_concrete_argument(argument) => {
                pub_map.push((generic.at, argument));
                if matches!(generic.kind, GenericKind::Value(_)) {
                    op_values.push((generic.name.as_str(), argument));
                }
            }
            written => {
                open_public.push(generic.at);
                if written.is_some() {
                    retained.push(generic);
                }
            }
        }
    }

    // If every public generic parameter is fixed and the operator's own
    // `requires` is known to fail, no candidate can satisfy the request.
    if open_public.is_empty()
        && arguments.len() == public.generics.len()
        && let Some((_, Some(false), _)) = typer.requires_told_with_packs(
            (operator.module, operator.declaration),
            arguments,
            &[],
            None,
        )
    {
        return Vec::new();
    }

    let requested_params: Vec<Type> = public
        .parameters
        .iter()
        .map(|parameter| substitute_within(&parameter.ty, &pub_map))
        .collect();
    let operator_declaration = &program.modules[operator.module].declarations[operator.declaration];
    let declared = (operator_declaration, public);
    let requested_result = match requested_output(typer, declared, arguments, &pub_map, at) {
        Ok(requested) => requested,
        Err(fails) => {
            faults.push(*fails);
            return Vec::new();
        }
    };
    let mut requests = Vec::new();
    for (cand_module_index, cand_module) in program.modules.iter().enumerate() {
        for (cand_decl_index, candidate) in cand_module.declarations.iter().enumerate() {
            // TST-1: module-level `instantiate` never pulls in test candidates.
            if candidate.test_owner.is_some() || candidate.test_only {
                continue;
            }
            if !matches!(candidate.kind.candidate(), Some((_, Some(of))) if of == operator) {
                continue;
            }
            if cand_module
                .bodies
                .get(cand_decl_index)
                .is_none_or(Option::is_none)
            {
                continue;
            }
            let Some(Detail::Callable(cand_sig)) = cand_module.details.get(cand_decl_index) else {
                continue;
            };
            if cand_sig.generics.is_empty()
                || !supports_standalone_instance(cand_sig)
                || cand_sig
                    .generics
                    .iter()
                    .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            {
                continue;
            }

            let implementation = ((candidate, cand_sig), (operator_declaration, public));
            let Some((cand_generics, failed)) = bind_candidate_generics(
                typer,
                implementation,
                &requested_params,
                requested_result.as_ref(),
                &op_values,
                (&open_public, &retained),
            ) else {
                continue;
            };

            let target = (cand_module_index, cand_decl_index);
            if let Some(failed) = failed {
                // GEN-5, GEN-2d: a candidate its `requires` drops takes no
                // default.
                if !matches!(
                    typer.requires_told_with_packs(target, &cand_generics, &[], None),
                    Some((_, Some(false), _))
                ) {
                    faults.push(failed.report(at));
                    return Vec::new();
                }
                continue;
            }
            if !requires_satisfied(typer, target, &cand_generics, &[])
                || !operator_admits_defaults(
                    typer,
                    (operator, public),
                    arguments,
                    (cand_sig, &cand_generics),
                )
            {
                continue;
            }
            let requirements = typer.answers(cand_module_index, cand_decl_index, &cand_generics);
            requests.push(InstantiationRequest {
                at,
                target,
                generics: cand_generics,
                type_packs: Vec::new(),
                requirements,
            });
        }
    }
    requests
}

/// GEN-8d: the output a call that writes `arguments` and has no place asks
/// for. The operator's defaults for the parameters left out take part in
/// it, so what its result names is not left to the candidate's own. The
/// rejection of the request at `at` where one of those fails (GEN-2d).
fn requested_output(
    typer: &Typer<'_>,
    (operator, public): (&Declaration, &Signature),
    arguments: &[Argument],
    given: &[(Location, &Argument)],
    at: Location,
) -> Result<Option<Type>, Box<Diagnostic>> {
    let Some(result) = &public.result else {
        return Ok(None);
    };
    let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
    let mut found: Vec<_> = arguments.iter().cloned().map(Some).collect();
    found.resize(own.len(), None);
    for (index, generic) in public.generics.iter().enumerate().skip(arguments.len()) {
        let Some(default) = typer.default_constant(operator, generic) else {
            continue;
        };
        if !default_fails(&default, &own, &found) {
            found[index] = defaulted_argument(typer.env.program, default, index, &own, &found);
        } else if mentions(result, &[generic.at]) {
            return Err(Box::new(failing_default(&generic.name, &default.text, at)));
        }
    }
    let defaults = (own.iter().copied().zip(&found).skip(arguments.len()))
        .filter_map(|(at, taken)| Some((at, taken.as_ref()?)))
        .filter(|(_, taken)| is_concrete_argument(taken));
    let map: Vec<_> = given.iter().copied().chain(defaults).collect();
    Ok(Some(substitute_within(result, &map)))
}

/// GEN-15: whether the operator's own `requires` may hold of a request that
/// leaves parameters to the defaults the candidate takes for them. One that
/// writes them all was judged before its candidates.
fn operator_admits_defaults(
    typer: &mut Typer<'_>,
    (operator, public): (OperatorRef, &Signature),
    arguments: &[Argument],
    (cand_sig, cand_generics): (&Signature, &[Argument]),
) -> bool {
    if arguments.len() == public.generics.len() {
        return true;
    }
    let mut all = arguments.to_vec();
    for generic in &public.generics[arguments.len()..] {
        let taken = (cand_sig.generics.iter()).position(|own| own.name == generic.name);
        let Some(taken) = taken else {
            return true;
        };
        all.push(cand_generics[taken].clone());
    }
    let target = (operator.module, operator.declaration);
    !all.iter().all(is_concrete_argument)
        || !matches!(
            typer.requires_told_with_packs(target, &all, &[], None),
            Some((_, Some(false), _))
        )
}

/// Binds every generic parameter of the candidate from the operator's requested
/// parameter/result types and named value generics, returning `None` if any
/// candidate parameter stays open or if the candidate's signature does not
/// match the request (GEN-6, GEN-8). A default it takes that fails for the
/// request is given with them, and its parameter is then of no known value.
fn bind_candidate_generics(
    typer: &Typer<'_>,
    implementation: ((&Declaration, &Signature), (&Declaration, &Signature)),
    requested_params: &[Type],
    requested_result: Option<&Type>,
    op_values: &[(&str, &Argument)],
    (open_public, retained): (&[Location], &[&GenericParameter]),
) -> Option<(Vec<Argument>, Option<FailedDefault>)> {
    let ((_, cand_sig), (_, public)) = implementation;
    let mut found: Vec<Option<Argument>> = vec![None; cand_sig.generics.len()];

    // 1. Bind matching generic value parameters shared with the operator.
    for (index, generic) in cand_sig.generics.iter().enumerate() {
        if matches!(generic.kind, GenericKind::Value(_))
            && let Some((_, value)) = op_values.iter().find(|(name, _)| *name == generic.name)
        {
            found[index] = Some((*value).clone());
        }
    }

    // 2. Infer candidate generic parameters from matching public parameters.
    let pairs: Vec<(usize, usize)> = public
        .parameters
        .iter()
        .enumerate()
        .filter_map(|(pub_index, pub_param)| {
            let cand_index = cand_sig
                .parameters
                .iter()
                .position(|cand_param| cand_param.name == pub_param.name)
                .or_else(|| (pub_index < cand_sig.parameters.len()).then_some(pub_index))?;
            Some((pub_index, cand_index))
        })
        .collect();
    if pairs.len() != public.parameters.len() {
        return None;
    }

    for &(pub_index, cand_index) in &pairs {
        let req_ty = &requested_params[pub_index];
        let cand_param_ty = &cand_sig.parameters[cand_index].ty;
        // TYPE-8, GEN-6: a public `any` parameter is a wildcard contract, not
        // an operand type to bind a candidate's generic parameter to.
        let infer_ty = wild_any_as_unknown(req_ty);
        if !is_open_public_param(&infer_ty, open_public) {
            infer(cand_param_ty, &infer_ty, &cand_sig.generics, &mut found);
            // GEN-6: a candidate may take a required T for a nullable T?.
            if let Type::Nullable(inner) = &infer_ty
                && !matches!(cand_param_ty, Type::Nullable(_))
                && !is_open_public_param(inner, open_public)
            {
                infer(cand_param_ty, inner, &cand_sig.generics, &mut found);
            }
        }
    }

    // 3. Infer candidate generic parameters from the result type.
    if let (Some(cand_res), Some(req_res)) = (&cand_sig.result, requested_result) {
        let infer_res = wild_any_as_unknown(req_res);
        if !is_open_public_param(&infer_res, open_public) {
            infer(cand_res, &infer_res, &cand_sig.generics, &mut found);
            // GEN-6: a candidate giving `T` may implement a declared `T?` or
            // `result<T, error>`.
            if let Type::Nullable(inner) = &infer_res
                && !matches!(cand_res, Type::Nullable(_))
                && !is_open_public_param(inner, open_public)
            {
                infer(cand_res, inner, &cand_sig.generics, &mut found);
            } else if let Type::Result { value, .. } = &infer_res
                && !matches!(cand_res, Type::Result { .. })
                && !is_open_public_param(value, open_public)
            {
                infer(cand_res, value, &cand_sig.generics, &mut found);
            }
        }
    }

    // 4. Fill any remaining generic value parameters from the candidate's
    // defaults, or the operator's where it writes none (GEN-2d, GEN-6g),
    // each worked out from what the parameters before it take.
    let own: Vec<Location> = cand_sig.generics.iter().map(|generic| generic.at).collect();
    let defaulted = fill_defaults(typer, implementation, &mut found, (open_public, retained));

    // Every generic parameter of the candidate must now be concretely bound
    // and free of open operator parameters.
    let cand_generics: Vec<Argument> = found.into_iter().collect::<Option<Vec<_>>>()?;
    // A request asks for every candidate it matches, so each one's default
    // is required.
    let failed = typer
        .taken_default(
            implementation,
            (&cand_generics, &defaulted),
            || {
                let mut asked: Vec<_> = vec![Argument::Type(Type::Unknown); public.generics.len()];
                for (slot, generic) in asked.iter_mut().zip(&public.generics) {
                    if let Some((_, value)) =
                        op_values.iter().find(|(name, _)| *name == generic.name)
                    {
                        *slot = (*value).clone();
                    }
                }
                asked
            },
            &|name| retained.iter().all(|open| open.name != name),
        )
        .required_failure();
    if failed.is_none()
        && !cand_generics
            .iter()
            .all(|argument| is_concrete_argument(argument) && !mentions_any(argument, open_public))
    {
        return None;
    }

    // Verify that the bound candidate signature matches the requested types,
    // checking parameters and results in their respective directions.
    let cand_map: Vec<(Location, &Argument)> = own.iter().copied().zip(&cand_generics).collect();
    for &(pub_index, cand_index) in &pairs {
        let cand_ty = substitute_within(&cand_sig.parameters[cand_index].ty, &cand_map);
        if !matches_requested_parameter(typer, &cand_ty, &requested_params[pub_index], open_public)
        {
            return None;
        }
    }
    if let (Some(cand_res), Some(req_res)) = (&cand_sig.result, requested_result) {
        let cand_res_ty = substitute_within(cand_res, &cand_map);
        if !matches_requested_result(&cand_res_ty, req_res, open_public) {
            return None;
        }
    }

    Some((cand_generics, failed))
}

/// Gives each generic value parameter of the candidate that nothing has
/// resolved the default it takes, and tells which those are. One that fails
/// is of no known value.
fn fill_defaults(
    typer: &Typer<'_>,
    implementation: ((&Declaration, &Signature), (&Declaration, &Signature)),
    found: &mut [Option<Argument>],
    (open_public, retained): (&[Location], &[&GenericParameter]),
) -> Vec<usize> {
    let (candidate, cand_sig) = implementation.0;
    let mut defaulted = Vec::new();
    let own: Vec<Location> = cand_sig.generics.iter().map(|generic| generic.at).collect();
    for (index, generic) in cand_sig.generics.iter().enumerate() {
        // One inferred as the operator's open parameter is not resolved.
        if (found[index].as_ref()).is_some_and(|argument| !mentions_any(argument, open_public)) {
            continue;
        }
        let GenericKind::Value(declared) = &generic.kind else {
            continue;
        };
        if retained.iter().any(|open| open.name == generic.name) {
            continue;
        }
        let constant = if let Some(default) = generic_default(typer.env.program, candidate, generic)
        {
            if crate::laws::predicate(default.body(), default.used).is_some() {
                continue;
            }
            let expected = generic_value_place(declared, &own, found);
            let Some(Ok(value)) = typer.unfit_default(&default, &expected, declared) else {
                continue;
            };
            Constant {
                text: default.text().trim().to_string(),
                value,
            }
        } else if let Some(theirs) = typer.candidate_default_constant(implementation, generic) {
            theirs
        } else {
            continue;
        };
        defaulted.push(index);
        found[index] = if default_fails(&constant, &own, found) {
            Some(Argument::Constant(Constant {
                value: ConstantValue::Unknown,
                ..constant
            }))
        } else {
            defaulted_argument(typer.env.program, constant, index, &own, found)
        };
    }
    defaulted
}

/// Replaces `any` with `Type::Unknown` before candidate inference so a public
/// `any` contract never binds a candidate's generic parameter to `any`
/// (TYPE-8, GEN-6).
fn wild_any_as_unknown(ty: &Type) -> Type {
    match ty {
        Type::Scalar(Scalar::Any) => Type::Unknown,
        Type::Nullable(inner) => Type::Nullable(Box::new(wild_any_as_unknown(inner))),
        Type::List { element, size } => Type::List {
            element: Box::new(wild_any_as_unknown(element)),
            size: size.clone(),
        },
        Type::Tuple(elements) => Type::Tuple(elements.iter().map(wild_any_as_unknown).collect()),
        Type::Set(inner) => Type::Set(Box::new(wild_any_as_unknown(inner))),
        Type::Dict { key, value } => Type::Dict {
            key: Box::new(wild_any_as_unknown(key)),
            value: Box::new(wild_any_as_unknown(value)),
        },
        Type::Result { value, error } => Type::Result {
            value: Box::new(wild_any_as_unknown(value)),
            error: Box::new(wild_any_as_unknown(error)),
        },
        Type::Endpoint(inner) => Type::Endpoint(Box::new(wild_any_as_unknown(inner))),
        Type::Atomic(inner) => Type::Atomic(Box::new(wild_any_as_unknown(inner))),
        Type::Delta(inner) => Type::Delta(Box::new(wild_any_as_unknown(inner))),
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
            arguments: arguments
                .iter()
                .map(|argument| match argument {
                    Argument::Type(inner) => Argument::Type(wild_any_as_unknown(inner)),
                    other => other.clone(),
                })
                .collect(),
            kind: *kind,
        },
        other => other.clone(),
    }
}

fn is_open_public_param(ty: &Type, open_public: &[Location]) -> bool {
    matches!(ty, Type::Parameter { at, .. } if open_public.contains(at))
}

fn mentions_open_type(ty: &Type, open: &[Location]) -> bool {
    !open.is_empty()
        && ty.any_part(
            &|part| matches!(part, Type::Parameter { at, .. } if open.contains(at)),
            &|constant| constant.value.names_one_of(open),
        )
}

fn mentions_any(argument: &Argument, open: &[Location]) -> bool {
    if open.is_empty() {
        return false;
    }
    match argument {
        Argument::Type(ty) => mentions_open_type(ty, open),
        Argument::Constant(constant) => constant.value.names_one_of(open),
        Argument::NoResult => false,
    }
}

/// True when a concrete candidate parameter type `cand_ty` admits an operand
/// of the operator's requested parameter type `req_ty` (TYPE-3, TYPE-10,
/// TYPE-14, GEN-5, GEN-6): admits top-level fixed-size lists for unsized
/// `list<T>`, inherited-parent struct widening (`Child` at `Base`), nullable
/// parameter widening (`T` at `T?`), GEN-6 required-for-nullable candidates
/// (`T` for public `T?`), and `any` parameters.
fn matches_requested_parameter(
    typer: &Typer<'_>,
    cand_ty: &Type,
    req_ty: &Type,
    open_public: &[Location],
) -> bool {
    if is_open_public_param(req_ty, open_public) || *req_ty == Type::Scalar(Scalar::Any) {
        return true;
    }
    if *cand_ty == Type::Scalar(Scalar::Any) {
        return true;
    }
    // TYPE-14: a nullable candidate parameter `T?` accepts a required `T`
    // operand (or a nullable `T?` operand).
    if let Type::Nullable(cand_inner) = cand_ty {
        return match req_ty {
            Type::Nullable(req_inner) => {
                matches_requested_parameter(typer, cand_inner, req_inner, open_public)
            }
            other => matches_requested_parameter(typer, cand_inner, other, open_public),
        };
    }
    // GEN-6: a required candidate parameter `T` may implement a nullable
    // public operator parameter `T?`.
    if let Type::Nullable(req_inner) = req_ty {
        return matches_requested_parameter(typer, cand_ty, req_inner, open_public);
    }
    // TYPE-10 (`fixed_list_for_unsized`): an unsized candidate parameter
    // `list<T>` admits a fixed-size `list<T, N>` when element types match
    // (top-level only, not inside nested element types).
    if let (
        Type::List {
            element: c_elem,
            size: None,
        },
        Type::List {
            element: r_elem,
            size: Some(r_size),
        },
    ) = (cand_ty, req_ty)
        && !matches!(r_size.value, ConstantValue::Unbounded)
    {
        return types_match_exact(c_elem, r_elem, open_public);
    }
    // TYPE-3, GEN-5: a concrete struct operand fits an inherited abstract
    // parent parameter, matching `Typer::admits` / `Typer::inherits`.
    if matches!(cand_ty, Type::Named { .. })
        && matches!(req_ty, Type::Named { .. })
        && !mentions_open_type(req_ty, open_public)
        && typer.inherits(req_ty, cand_ty)
    {
        return true;
    }
    types_match_exact(cand_ty, req_ty, open_public)
}

/// True when a concrete candidate result type `cand_ty` fits the operator's
/// requested result type `req_ty` (GEN-6, TYPE-8, TYPE-10, TYPE-14): admits a
/// candidate returning `any`, `T` for requested `T?` or `result<T, E>`, and a
/// fixed-size `list<T, N>` for requested unsized `list<T>`, without admitting
/// the reverse directions.
fn matches_requested_result(cand_ty: &Type, req_ty: &Type, open_public: &[Location]) -> bool {
    if is_open_public_param(req_ty, open_public) || *req_ty == Type::Scalar(Scalar::Any) {
        return true;
    }
    if *cand_ty == Type::Scalar(Scalar::Any) {
        return true;
    }
    // GEN-6, TYPE-14: a candidate returning `T` (or `T?`) fits requested `T?`,
    // whereas `T?` does not fit requested `T`.
    if let Type::Nullable(req_inner) = req_ty {
        return match cand_ty {
            Type::Nullable(cand_inner) => {
                matches_requested_result(cand_inner, req_inner, open_public)
            }
            other => matches_requested_result(other, req_inner, open_public),
        };
    }
    // GEN-6: a candidate returning `T` may implement requested `result<T, E>`.
    if let Type::Result {
        value: req_val,
        error: req_err,
    } = req_ty
    {
        return match cand_ty {
            Type::Result {
                value: c_val,
                error: c_err,
            } => {
                matches_requested_result(c_val, req_val, open_public)
                    && types_match_exact(c_err, req_err, open_public)
            }
            other => matches_requested_result(other, req_val, open_public),
        };
    }
    // TYPE-10: a fixed-size list result fits a requested unsized list, but an
    // unsized list result does not fit a requested fixed-size list.
    if let (
        Type::List {
            element: c_elem,
            size: Some(c_size),
        },
        Type::List {
            element: r_elem,
            size: None,
        },
    ) = (cand_ty, req_ty)
        && !matches!(c_size.value, ConstantValue::Unbounded)
    {
        return types_match_exact(c_elem, r_elem, open_public);
    }
    types_match_exact(cand_ty, req_ty, open_public)
}

/// Structural type agreement treating any `open_public` parameter or public
/// `any` as a wildcard.
fn types_match_exact(cand_ty: &Type, req_ty: &Type, open_public: &[Location]) -> bool {
    if is_open_public_param(req_ty, open_public) || *req_ty == Type::Scalar(Scalar::Any) {
        return true;
    }
    match (cand_ty, req_ty) {
        (Type::Nullable(c_inner), Type::Nullable(r_inner)) => {
            types_match_exact(c_inner, r_inner, open_public)
        }
        (
            Type::List {
                element: c_elem,
                size: c_size,
            },
            Type::List {
                element: r_elem,
                size: r_size,
            },
        ) => {
            let sizes_match = match (c_size, r_size) {
                (_, Some(r)) if r.value.names_one_of(open_public) => true,
                (Some(c), Some(r)) => c.value.same(&r.value) == Some(true),
                (None, None) => true,
                _ => false,
            };
            sizes_match && types_match_exact(c_elem, r_elem, open_public)
        }
        (Type::Tuple(c_elems), Type::Tuple(r_elems)) => {
            c_elems.len() == r_elems.len()
                && c_elems
                    .iter()
                    .zip(r_elems)
                    .all(|(c, r)| types_match_exact(c, r, open_public))
        }
        (Type::Set(c_inner), Type::Set(r_inner))
        | (Type::Endpoint(c_inner), Type::Endpoint(r_inner))
        | (Type::Atomic(c_inner), Type::Atomic(r_inner))
        | (Type::Delta(c_inner), Type::Delta(r_inner)) => {
            types_match_exact(c_inner, r_inner, open_public)
        }
        (
            Type::Dict {
                key: c_key,
                value: c_val,
            },
            Type::Dict {
                key: r_key,
                value: r_val,
            },
        ) => {
            types_match_exact(c_key, r_key, open_public)
                && types_match_exact(c_val, r_val, open_public)
        }
        (
            Type::Result {
                value: c_val,
                error: c_err,
            },
            Type::Result {
                value: r_val,
                error: r_err,
            },
        ) => {
            types_match_exact(c_val, r_val, open_public)
                && types_match_exact(c_err, r_err, open_public)
        }
        (
            Type::Named {
                module: c_mod,
                declaration: c_decl,
                arguments: c_args,
                ..
            },
            Type::Named {
                module: r_mod,
                declaration: r_decl,
                arguments: r_args,
                ..
            },
        ) => {
            c_mod == r_mod
                && c_decl == r_decl
                && c_args.len() == r_args.len()
                && c_args.iter().zip(r_args).all(|(c, r)| match (c, r) {
                    (Argument::Type(ct), Argument::Type(rt)) => {
                        types_match_exact(ct, rt, open_public)
                    }
                    (Argument::Constant(cc), Argument::Constant(rc)) => {
                        rc.value.names_one_of(open_public) || cc.value.same(&rc.value) == Some(true)
                    }
                    (Argument::NoResult, Argument::NoResult) => true,
                    _ => false,
                })
        }
        _ => cand_ty == req_ty,
    }
}

/// True when `target` either has no `requires` clause or its `requires` clause
/// evaluates to `true` for `(generics, type_packs)` (GEN-3).
fn requires_satisfied(
    typer: &mut Typer<'_>,
    target: (usize, usize),
    generics: &[Argument],
    type_packs: &[hir::TypePackArgument],
) -> bool {
    match typer.requires_told_with_packs(target, generics, type_packs, None) {
        None => true,
        Some((_, Some(true), _)) => true,
        Some(_) => false,
    }
}

fn push_unique(requests: &mut Vec<InstantiationRequest>, request: InstantiationRequest) {
    if !requests.iter().any(|existing| {
        existing.target == request.target
            && existing.generics == request.generics
            && existing.type_packs == request.type_packs
            && existing.requirements == request.requirements
    }) {
        requests.push(request);
    }
}
