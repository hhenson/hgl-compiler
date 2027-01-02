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
//! fails rejects the request. One that only types the place of a written value
//! can take its type from `requires` or that value, as in a call (GEN-3c,
//! GEN-13a). Open `_` slots, and other omitted parameters without a default,
//! retain their generic parameters and only materialize candidates
//! whose own generic parameters are completely fixed.

use crate::constant::{Fault, NoDefault};
use crate::values::operands::SourceOperands;

use std::cell::RefCell;

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location, Severity};

use crate::body::{Site, Use};
use crate::declared::{names_parameter, substitute_within};
use crate::hir;
use crate::program::{Declaration, DeclarationKind, OperatorRef, Program};
use crate::services::callable_value_patterns;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, InstantiationRequest,
    NamedKind, Scalar, Signature, Type,
};
use crate::written_use::{OperandUses, Written};
use crate::{codes, error};

use super::Env;
use super::calls::DependentValues;
use super::candidates::{Implementation, Read, TakenDefault, bind_written_types};
use super::dependent_packs::PackTypes;
use super::fit::{known_same, placed, whole};
use super::inference::{
    Misfit, defaulted_argument, generic_value_place, known_arguments, mentions, unsaid,
};
use super::operands::{DeclarationOperands, generic_default};
use super::requests::Unfit;
use super::requirement_solver::Testing;
use super::shared_packs::{named_packs, with_written_packs};
use super::unification::{expanded_pack, infer, mentions_any, mentions_open_type};
use super::{SourceUse, Typer, tables};

/// Populates [`crate::Module::instantiation_requests`] for every module in `program`
/// from its valid `instantiate` declarations (GEN-8), and reports a request
/// that leaves a parameter to a default it cannot take (GEN-2d). A module
/// keeps each instance once, for lowering. What is returned keeps it at each
/// request that asks for it, for the checks (GEN-7).
pub(crate) fn materialize(
    program: &mut Program,
    diagnostics: &mut Diagnostics,
) -> Vec<InstantiationRequest> {
    let mut sites = Vec::new();
    let mut collected: Vec<Vec<InstantiationRequest>> = Vec::with_capacity(program.modules.len());
    let mut faults = Vec::new();
    for module_index in 0..program.modules.len() {
        let requests = materialize_module(program, module_index, diagnostics, &mut faults);
        collected.push(requests);
    }
    for fault in faults {
        if fault.severity == Severity::Warning {
            diagnostics.defer_warning(fault);
        } else {
            diagnostics.emit(fault);
        }
    }
    for (module, requests) in program.modules.iter_mut().zip(collected) {
        for request in &requests {
            push_unique(&mut module.instantiation_requests, request.clone());
        }
        sites.extend(requests);
    }
    sites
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
    let readers = tables::BareReaders::new(program, module);
    let mut requests = Vec::new();

    // FN-4, GEN-8: the reader records the accepting roles of a
    // paired callable consecutively at the same written request.
    for checks in module.instantiation_checks.chunk_by(|a, b| a.at == b.at) {
        let check = &checks[0];
        if diagnostics.rejected_within(check.at) {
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
        let mut reported = Diagnostics::new();
        let mut typer = readers.reader(&stand_in, &mut reported);
        // GEN-8, GEN-10b: one request includes every role, candidate
        // and retry. Do not publish a partial result on exhaustion.
        let selected = typer.with_witness_limit(check.at, |typer| {
            let mut selected = Vec::new();
            let mut rejected = Vec::new();
            let mut accepted = false;
            for check in checks {
                let mark = typer.mark();
                let before = typer.results.diagnostics.len();
                let trial = typer
                    .with_requirement_root(check.at, |typer| trial_request(typer, check, before));
                let reports = &typer.results.diagnostics.as_slice()[before..];
                if reports
                    .iter()
                    .any(|report| report.severity == Severity::Error)
                {
                    if rejected.is_empty() {
                        rejected.extend_from_slice(reports);
                    }
                    typer.take_back(mark, false);
                } else {
                    accepted = true;
                    selected.extend(trial);
                }
            }
            if !accepted {
                for report in rejected {
                    typer.results.diagnostics.emit(report);
                }
            }
            selected
        });
        let failed = reported.has_errors();
        faults.extend(reported.as_slice().iter().cloned());
        // EXPR-9: this reading of a value is the last one.
        let brackets = codes::local::SEQUENCE_BRACES_EXPECTED;
        faults.extend(
            (reported.take_warnings().into_iter())
                .filter(|warning| warning.code.as_str().ends_with(brackets)),
        );
        let Some(selected) = selected else {
            continue;
        };
        if failed {
            continue;
        }
        // Two roles or candidates of one request can ask for one instance.
        let mut asked = Vec::new();
        for request in selected {
            push_unique(&mut asked, request);
        }
        requests.extend(asked);
    }
    requests
}

/// GEN-8: resolve one role of a request and check the keys of its instance
/// only after the role's requirements have been judged.
fn trial_request(
    typer: &mut Typer<'_>,
    check: &crate::types::InstantiationCheck,
    before: usize,
) -> Vec<InstantiationRequest> {
    let program = typer.env.program;
    let body = program.body_tree.owner(check.owner);
    let callee_module = &program.modules[check.callee.0];
    let callee_decl = &callee_module.declarations[check.callee.1];
    let Some(Detail::Callable(signature)) = callee_module.details.get(check.callee.1) else {
        return Vec::new();
    };
    let entries = crate::read::generic_entries(body, check.request);
    let written = |index| crate::read::entry_location(body, &entries, index, check.at);
    let failed = |typer: &Typer<'_>| {
        typer.results.diagnostics.as_slice()[before..]
            .iter()
            .any(|report| report.severity == Severity::Error)
    };
    let mut arguments = resolve_arguments(typer, check.at, signature, &check.arguments, &written);
    if failed(typer) {
        return Vec::new();
    }
    let (waiting, mut pack_ranges) = place_values(
        typer,
        check,
        (callee_decl, signature),
        &entries,
        &mut arguments,
    );
    if failed(typer) {
        return Vec::new();
    }
    // GEN-8, TYPE-3: check inheritance and applied structs
    // inside this role's trial, before materialization.
    let given = signature.written_generics().into_iter().zip(&arguments);
    if typer.misforwarded(
        &callee_decl.name,
        &signature.generics,
        given
            .enumerate()
            .map(|(index, (slot, argument))| (slot, argument, move || written(index))),
    ) {
        return Vec::new();
    }
    let judged = match callee_decl.kind {
        // GEN-8a.3: a native function's request is judged as any other,
        // though it has no body to materialize.
        DeclarationKind::Function(_)
        | DeclarationKind::NativeFunction(_)
        | DeclarationKind::Mesh
        | DeclarationKind::Dispatch => {
            let values = DependentValues {
                callee: callee_decl.name.as_str().into(),
                supplied: waiting,
            };
            materialize_function(
                typer,
                check.at,
                check.callee,
                signature,
                (&arguments, values, &mut pack_ranges),
            )
        }
        DeclarationKind::Operator => {
            fit_operator_values(
                typer,
                (callee_decl, signature),
                &mut arguments,
                waiting,
                &mut pack_ranges,
            );
            if failed(typer) {
                return Vec::new();
            }
            materialize_operator(
                typer,
                check.at,
                OperatorRef {
                    module: check.callee.0,
                    declaration: check.callee.1,
                },
                signature,
                &arguments,
            )
        }
        _ => Judged::default(),
    };
    // GEN-8a.3, ERR-9: only admitted, closed arguments can expose a
    // body key fault, even when the declaration has no requires clause.
    for given in judged.closed {
        if typer.results.diagnostics.as_slice()[before..]
            .iter()
            .any(|report| report.severity == Severity::Error)
        {
            break;
        }
        let mut keys = Diagnostics::new();
        crate::key_types::check_instantiation(
            program,
            check,
            signature,
            (&given.map(), &given.type_packs),
            check_branch_keys,
            &mut keys,
        );
        for report in keys.as_slice() {
            typer.results.diagnostics.emit(report.clone());
        }
    }
    judged.requests
}

/// What one role of a request comes to.
#[derive(Default)]
struct Judged {
    /// The arguments it is judged with: one set, or for an operator one for
    /// each candidate that binds others. Empty where an argument stays open,
    /// or `requires` does not admit it (GEN-8a.3).
    closed: Vec<Closed>,
    /// The instances lowering makes for it.
    requests: Vec<InstantiationRequest>,
}

/// What a request gives the parameters of its callee: what it writes, and
/// what it takes for the ones it leaves out (GEN-2d, GEN-3c).
#[derive(PartialEq)]
struct Closed {
    /// Each parameter that is no pack, by where it is declared.
    fixed: Vec<(Location, Argument)>,
    type_packs: Vec<hir::TypePackArgument>,
}

impl Closed {
    /// What the request writes, whether or not that leaves some open.
    fn written(signature: &Signature, arguments: &[Argument]) -> Self {
        let slots = signature.written_generics();
        let (fixed, type_packs) =
            crate::key_types::split_generic_arguments(&signature.generics, &slots, arguments);
        Self {
            fixed: (fixed.into_iter())
                .map(|(at, argument)| (at, argument.clone()))
                .collect(),
            type_packs,
        }
    }

    fn map(&self) -> Vec<(Location, &Argument)> {
        self.fixed.iter().map(|(at, given)| (*at, given)).collect()
    }
}

/// Resolves written `instantiate` arguments in the request owner's scope.
/// A deferred span names the entire value argument, which is evaluated after
/// its cold operands are checked (TYPE-18, GEN-8). A struct that a written
/// type applies is held to its parameters' types and its `requires`, at the
/// place `written` gives for the argument (GEN-3, GEN-8).
fn resolve_arguments(
    typer: &mut Typer<'_>,
    at: Location,
    signature: &Signature,
    arguments: &[Argument],
    written: &dyn Fn(usize) -> Location,
) -> Vec<Argument> {
    let slots = signature.written_generics();
    arguments
        .iter()
        .enumerate()
        .map(|(index, argument)| match argument {
            Argument::Type(ty) => {
                // Resolving a deferred query checks the type it gives. An
                // open `_` inside the type leaves nothing to judge yet.
                if whole(ty) && !crate::constant::type_has_deferred_query(ty) {
                    typer.check_struct_applications(written(index), ty);
                }
                Argument::Type(typer.resolve_deferred_in_type(at, ty))
            }
            Argument::Constant(Constant { text, value }) => {
                let expected = match slots.get(index).map(|&slot| &signature.generics[slot].kind) {
                    Some(GenericKind::Value(pattern)) => {
                        // The argument is read in the owner's scope, with the
                        // type its callee's slot expects (GEN-8, EXPR-5).
                        let map: Vec<_> = slots
                            .iter()
                            .map(|&slot| signature.generics[slot].at)
                            .zip(arguments)
                            .collect();
                        Some(substitute_within(pattern, &map))
                    }
                    _ => None,
                };
                let value = match value {
                    ConstantValue::DeferredTypeQuery(expr_at) => {
                        typer.resolve_deferred_constant(*expr_at, None, expected.as_ref(), None)
                    }
                    value => value.clone(),
                };
                // UNIT-13, EXPR-9: a struct constant is its fields, as at a
                // call, so that its two spellings ask for one instance, and
                // folding reports any duplicate member or key it reveals.
                let folded = expected.as_ref().map(|expected| {
                    let program = typer.env.program;
                    crate::constant::fold_struct_argument(
                        &value,
                        expected,
                        program,
                        &typer.constants,
                    )
                });
                let value = match folded {
                    Some(folded) if !folded.repeats.is_empty() => {
                        typer.emit_struct_repeats(&folded.repeats);
                        ConstantValue::Unknown
                    }
                    Some(folded) => folded.value.unwrap_or(value),
                    None => value,
                };
                Argument::Constant(Constant {
                    text: text.clone(),
                    value,
                })
            }
            Argument::NoResult => argument.clone(),
        })
        .collect()
}

/// Allowed `(minimum, maximum)` width range of a generic type pack (GEN-10).
type PackRange = (u64, Option<u64>);

/// GEN-13a, EXPR-5: reads each value given to a plain parameter of `callee`
/// in the type of its places in the signature, as a call does, and holds it
/// to every one of them. One whose places wait for an open `_` has its own
/// type. Returns each value whose place names a parameter that the request
/// leaves out, with its slot: it is read when that one is known
/// ([`with_defaults`], [`fit_operator_values`]), together with the pack width
/// ranges narrowed so far (GEN-10).
fn place_values(
    typer: &mut Typer<'_>,
    check: &crate::types::InstantiationCheck,
    (callee, signature): (&Declaration, &Signature),
    entries: &[Use],
    arguments: &mut [Argument],
) -> (Vec<(usize, SourceUse)>, Vec<PackRange>) {
    let program = typer.env.program;
    let body = program.body_tree.owner(check.owner);
    let slots = signature.written_generics();
    let given = arguments.to_vec();
    let written = Closed::written(signature, &given);
    // GEN-8b, GEN-10: exclude pack parameters from scalar substitution so a
    // retained open pack (such as a lone `_`) keeps its pack parameter for
    // spreading instead of collapsing to one `Type::Unknown` entry.
    let map: Vec<_> = (slots.iter())
        .zip(&given)
        .filter(|&(&slot, _)| !matches!(signature.generics[slot].kind, GenericKind::Pack { .. }))
        .map(|(&slot, argument)| (signature.generics[slot].at, argument))
        .collect();
    let omitted: Vec<_> = (signature.generics.iter())
        .filter(|generic| !matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|generic| generic.at)
        .filter(|at| map.iter().all(|(given, _)| given != at))
        .collect();
    // GEN-10: share pack width constraints across all value slots of one request.
    let mut ranges = initial_pack_ranges(program, signature);
    let mut waiting = Vec::new();
    for (index, (&slot, argument)) in slots.iter().zip(arguments).enumerate() {
        let generic = &signature.generics[slot];
        let (GenericKind::Value(marked), Argument::Constant(constant), Some(&entry)) =
            (&generic.kind, argument, entries.get(index))
        else {
            continue;
        };
        let node = program.operand_use(check.owner, entry);
        // GEN-3c, GEN-2d: `requires` or a default can still give the type.
        if !matches!(constant.value, ConstantValue::Unknown)
            && callable_value_patterns(program, signature, slot)
                .iter()
                .any(|ty| mentions(ty, &omitted))
        {
            waiting.push((slot, node.retain()));
            continue;
        }
        if *marked != Type::Unknown {
            continue;
        }
        let at = crate::read::entry_location(body, entries, index, check.at);
        let place = format!("`{}` of `{}`", generic.name, callee.name);
        hold_to_spread_places(
            typer,
            (at, node),
            (&place, signature, slot),
            (&written.type_packs, &mut ranges),
            |ty| substitute_within(ty, &map),
            constant,
        );
    }
    (waiting, ranges)
}

/// GEN-10: declared (and `requires`-narrowed) width range of each generic
/// parameter of `signature`; non-packs have width 1.
fn initial_pack_ranges(program: &Program, signature: &Signature) -> Vec<PackRange> {
    signature
        .generics
        .iter()
        .map(|generic| match generic.kind {
            GenericKind::Pack { minimum, maximum } => {
                super::pack_lengths::pack_lengths(program, generic.at).unwrap_or((minimum, maximum))
            }
            _ => (1, Some(1)),
        })
        .collect()
}

/// GEN-8, GEN-10, GEN-13a, EXPR-5: spreads any open packs in the places of
/// `slot` against `node`, then holds `constant` to all of them.
fn hold_to_spread_places(
    typer: &mut Typer<'_>,
    (at, node): (Location, Written<'_>),
    (place, signature, slot): (&str, &Signature, usize),
    packs: (&[hir::TypePackArgument], &mut [PackRange]),
    substitute: impl Fn(&Type) -> Type,
    constant: &mut Constant,
) {
    match spread_places(typer, node, (signature, slot), packs, substitute) {
        Ok(types) => {
            let types = known_places(signature, slot, types);
            hold_to_places(typer, (at, node), place, &types, constant);
        }
        Err(mismatch) => {
            let (actual, expected) = *mismatch;
            if let Some(report) = Fault::Mismatch(actual.map(Box::new)).report(at, place, &expected)
            {
                typer.results.diagnostics.emit(report);
            }
            constant.value = ConstantValue::Unknown;
        }
    }
}

/// GEN-10, GEN-13a: the types that its places give the value parameter at
/// `slot`, with the types that a request writes for a pack, `packs`, in place
/// and `substitute` applied to each. GEN-8: a pack that it leaves out takes
/// shared bounded widths from `node` (and any pack-free sibling places) across
/// every place, nested position, and value slot of the request, keeping fixed
/// entries and nominal structs intact. Returns `Err((actual, place))` when no
/// valid pack widths fit `node`.
fn spread_places(
    typer: &Typer<'_>,
    node: Written<'_>,
    (signature, slot): (&Signature, usize),
    (packs, ranges): (&[hir::TypePackArgument], &mut [PackRange]),
    substitute: impl Fn(&Type) -> Type,
) -> Result<Vec<Type>, Box<(Option<Type>, Type)>> {
    let generics = &signature.generics;
    let types = callable_value_patterns(typer.env.program, signature, slot);
    let written: Vec<_> = (packs.iter())
        .filter(|pack| !matches!(pack.types.as_slice(), [] | [Type::Unknown | Type::Hole]))
        .map(|pack| (generics[pack.parameter].at, pack.types.clone()))
        .collect();
    let substituted: Vec<_> = types
        .iter()
        .map(|ty| {
            let ty = if written.is_empty() {
                ty.clone()
            } else {
                with_written_packs(ty, &[], &written)
            };
            substitute(&ty)
        })
        .collect();
    if !substituted
        .iter()
        .any(|ty| named_packs(ty, generics, &[]).next().is_some())
    {
        return Ok(substituted);
    }
    let actual = typer.own_constant_type(node);
    // GEN-10, GEN-13a: when `node` has no type of its own (such as bare `null`)
    // or leaves nested parts unknown (such as `[]` giving `list<Unknown>`),
    // overlay pack-free sibling places at those unknown positions.
    let reference = substituted
        .iter()
        .filter(|ty| named_packs(ty, generics, &[]).next().is_none())
        .fold(actual.clone(), |acc, sibling| match acc {
            Some(current) => Some(merge_reference(&current, sibling)),
            None => Some(sibling.clone()),
        });
    let mut trial = ranges.to_vec();
    // GEN-10: revisit all places until shared pack widths stop narrowing.
    loop {
        let before = trial.clone();
        for ty in &substituted {
            if !constrain_pack_widths(typer, ty, generics, reference.as_ref(), &mut trial) {
                return Err(Box::new((actual, ty.clone())));
            }
        }
        if trial == before {
            break;
        }
    }
    ranges.copy_from_slice(&trial);
    Ok(substituted
        .iter()
        .map(|ty| spread_open(typer, ty, generics, reference.as_ref(), ranges))
        .collect())
}

/// GEN-10, GEN-13a: fills unknown nested positions of `actual` (such as the
/// element of `[]` read as `list<Unknown>`) from a pack-free `sibling` place
/// without overwriting any concrete part that `actual` already knows.
fn merge_reference(actual: &Type, sibling: &Type) -> Type {
    let part = |left: &Type, right: &Type| Box::new(merge_reference(left, right));
    match (actual, sibling) {
        _ if crate::constant::unknown(actual) => sibling.clone(),
        (Type::Nullable(left), Type::Nullable(right)) => Type::Nullable(part(left, right)),
        (_, Type::Nullable(right)) => merge_reference(actual, right),
        (Type::List { element, size }, Type::List { element: other, .. }) => Type::List {
            element: part(element, other),
            size: size.clone(),
        },
        // EXPR-9: `[]` reads as `list<Unknown>` before a `set<...>` place.
        (Type::List { element, size }, Type::Set(other)) => Type::List {
            element: part(element, other),
            size: size.clone(),
        },
        (Type::Set(left), Type::Set(right)) => Type::Set(part(left, right)),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => Type::Dict {
            key: part(key, other_key),
            value: part(value, other_value),
        },
        (Type::Tuple(left), Type::Tuple(right)) if left.len() == right.len() => Type::Tuple(
            left.iter()
                .zip(right)
                .map(|(a, b)| merge_reference(a, b))
                .collect(),
        ),
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => Type::Result {
            value: part(value, other_value),
            error: part(error, other_error),
        },
        (
            Type::Named {
                widths,
                name,
                module,
                declaration,
                arguments,
                kind,
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                ..
            },
        ) if (module, declaration) == (other_module, other_declaration)
            && arguments.len() == other_arguments.len() =>
        {
            Type::Named {
                widths: widths.clone(),
                name: name.clone(),
                module: *module,
                declaration: *declaration,
                arguments: arguments
                    .iter()
                    .zip(other_arguments)
                    .map(|pair| match pair {
                        (Argument::Type(left), Argument::Type(right)) => {
                            Argument::Type(merge_reference(left, right))
                        }
                        (left, _) => left.clone(),
                    })
                    .collect(),
                kind: *kind,
            }
        }
        _ => actual.clone(),
    }
}

/// GEN-10: tightens `ranges` for every pack of `generics` that `ty` expands
/// against `actual`. Returns `false` when no assignment within the declared
/// bounds can match `actual`.
fn constrain_pack_widths(
    typer: &Typer<'_>,
    ty: &Type,
    generics: &[GenericParameter],
    actual: Option<&Type>,
    ranges: &mut [PackRange],
) -> bool {
    let actual = actual
        .map(crate::constant::non_null)
        .filter(|ty| !crate::constant::unknown(ty));
    match ty {
        Type::Nullable(inner) => constrain_pack_widths(typer, inner, generics, actual, ranges),
        Type::List { element, .. } => match actual {
            Some(Type::List { element: own, .. }) => {
                constrain_pack_widths(typer, element, generics, Some(own), ranges)
            }
            _ => true,
        },
        Type::Set(element) => match actual {
            Some(Type::Set(own) | Type::List { element: own, .. }) => {
                constrain_pack_widths(typer, element, generics, Some(own), ranges)
            }
            _ => true,
        },
        Type::Dict { key, value } => match actual {
            Some(Type::Dict {
                key: own_key,
                value: own_value,
            }) => {
                constrain_pack_widths(typer, key, generics, Some(own_key), ranges)
                    && constrain_pack_widths(typer, value, generics, Some(own_value), ranges)
            }
            _ => true,
        },
        Type::Result { value, error } => match actual {
            Some(Type::Result {
                value: own_value,
                error: own_error,
            }) => {
                constrain_pack_widths(typer, value, generics, Some(own_value), ranges)
                    && constrain_pack_widths(typer, error, generics, Some(own_error), ranges)
            }
            _ => true,
        },
        Type::Atomic(inner) => match actual {
            Some(Type::Atomic(own)) => {
                constrain_pack_widths(typer, inner, generics, Some(own), ranges)
            }
            _ => true,
        },
        Type::Endpoint(inner) => match actual {
            Some(Type::Endpoint(own)) => {
                constrain_pack_widths(typer, inner, generics, Some(own), ranges)
            }
            _ => true,
        },
        Type::Delta(inner) => match actual {
            Some(Type::Delta(own)) => {
                constrain_pack_widths(typer, inner, generics, Some(own), ranges)
            }
            _ => true,
        },
        Type::Keyed(inner, _) => {
            let own = match actual {
                Some(Type::Keyed(own, _)) => Some(own.as_ref()),
                other => other,
            };
            constrain_pack_widths(typer, inner, generics, own, ranges)
        }
        Type::RollingWindow { value, .. } => match actual {
            Some(Type::RollingWindow { value: own, .. }) => {
                constrain_pack_widths(typer, value, generics, Some(own), ranges)
            }
            _ => true,
        },
        Type::Tuple(types) => {
            let Some(Type::Tuple(own)) = actual else {
                return true;
            };
            let items: Vec<_> = types.iter().map(|ty| expanded_pack(ty, generics)).collect();
            if !constrain_sequence(&items, own.len() as u64, ranges) {
                return false;
            }
            aligned_positions(&items, own.len(), ranges)
                .into_iter()
                .all(|(pat, act)| {
                    constrain_pack_widths(typer, &types[pat], generics, Some(&own[act]), ranges)
                })
        }
        Type::Named {
            module,
            declaration,
            arguments,
            kind,
            ..
        } => {
            let Some(actual) = actual else {
                return true;
            };
            let own_named =
                matched_named(typer.env.program, actual, (*module, *declaration), *kind);
            let Some(Type::Named {
                arguments: own_args,
                ..
            }) = own_named
            else {
                return true;
            };
            let items: Vec<_> = arguments
                .iter()
                .map(|arg| match arg {
                    Argument::Type(inner) => expanded_pack(inner, generics),
                    _ => None,
                })
                .collect();
            if !constrain_sequence(&items, own_args.len() as u64, ranges) {
                return false;
            }
            aligned_positions(&items, own_args.len(), ranges)
                .into_iter()
                .all(|(pat, act)| match (&arguments[pat], &own_args[act]) {
                    (Argument::Type(pattern), Argument::Type(given)) => {
                        constrain_pack_widths(typer, pattern, generics, Some(given), ranges)
                    }
                    _ => true,
                })
        }
        _ => true,
    }
}

/// GEN-10: checks that a sequence of fixed items (`None`) and pack expansions
/// (`Some(pack)`) can have total length `count`, and narrows each pack's width
/// range in `ranges`.
fn constrain_sequence(items: &[Option<usize>], count: u64, ranges: &mut [PackRange]) -> bool {
    let mut fixed = 0u64;
    let mut counts = vec![0u64; ranges.len()];
    let mut has_pack = false;
    for &item in items {
        match item {
            Some(pack) => {
                counts[pack] += 1;
                has_pack = true;
            }
            None => fixed += 1,
        }
    }
    if !has_pack {
        return fixed == count;
    }
    let Some(need) = count.checked_sub(fixed) else {
        return false;
    };
    let need = u128::from(need);
    let active: Vec<(usize, u128)> = counts
        .into_iter()
        .enumerate()
        .filter(|(_, count)| *count > 0)
        .map(|(pack, count)| (pack, u128::from(count)))
        .collect();
    let min_sum: u128 = active
        .iter()
        .map(|&(pack, count)| count * u128::from(ranges[pack].0))
        .sum();
    if need < min_sum {
        return false;
    }
    let max_sum = active.iter().try_fold(0u128, |sum, &(pack, count)| {
        Some(sum.saturating_add(count * u128::from(ranges[pack].1?)))
    });
    if max_sum.is_some_and(|max| need > max) {
        return false;
    }
    for &(pack, count) in &active {
        let other_min: u128 = active
            .iter()
            .filter(|&&(other, _)| other != pack)
            .map(|&(other, other_count)| other_count * u128::from(ranges[other].0))
            .sum();
        if need < other_min {
            return false;
        }
        let new_high = ((need - other_min) / count).min(u128::from(u64::MAX)) as u64;
        ranges[pack].1 = Some(ranges[pack].1.map_or(new_high, |high| high.min(new_high)));
        let other_max = active.iter().filter(|&&(other, _)| other != pack).try_fold(
            0u128,
            |sum, &(other, other_count)| {
                Some(sum.saturating_add(other_count * u128::from(ranges[other].1?)))
            },
        );
        if let Some(other_max) = other_max {
            if need > other_max {
                let new_low = (need - other_max).div_ceil(count);
                if new_low > u128::from(u64::MAX) {
                    return false;
                }
                ranges[pack].0 = ranges[pack].0.max(new_low as u64);
            }
            if other_min == other_max {
                // Every other pack in this sequence has one fixed width, so
                // `pack` must divide the remainder evenly.
                let remainder = need - other_min;
                if !remainder.is_multiple_of(count) {
                    return false;
                }
                let exact = (remainder / count) as u64;
                ranges[pack].0 = ranges[pack].0.max(exact);
                ranges[pack].1 = Some(ranges[pack].1.map_or(exact, |high| high.min(exact)));
            }
        }
        if ranges[pack].1.is_some_and(|high| high < ranges[pack].0) {
            return false;
        }
    }
    true
}

/// Positions `(pattern_index, actual_index)` in `items` whose index in a
/// sequence of length `count` is settled by `ranges` from either end.
fn aligned_positions(
    items: &[Option<usize>],
    count: usize,
    ranges: &[PackRange],
) -> Vec<(usize, usize)> {
    let fixed_width = |pack: usize| {
        let (low, high) = ranges[pack];
        if high == Some(low) {
            usize::try_from(low).ok()
        } else {
            None
        }
    };
    let mut pairs = Vec::new();
    let mut pos = 0usize;
    for (index, &item) in items.iter().enumerate() {
        match item {
            None if pos < count => {
                pairs.push((index, pos));
                pos += 1;
            }
            None => break,
            Some(pack) => match fixed_width(pack).and_then(|width| pos.checked_add(width)) {
                Some(next) if next <= count => pos = next,
                _ => break,
            },
        }
    }
    let mut pos = count;
    for (index, &item) in items.iter().enumerate().rev() {
        match item {
            None => {
                let Some(next) = pos.checked_sub(1) else {
                    break;
                };
                pos = next;
                if pairs.iter().any(|&(seen, _)| seen == index) {
                    break;
                }
                pairs.push((index, pos));
            }
            Some(pack) => match fixed_width(pack).and_then(|width| pos.checked_sub(width)) {
                Some(next) => pos = next,
                None => break,
            },
        }
    }
    pairs
}

/// TYPE-3: `actual` or the application of `target` it inherits from.
fn matched_named(
    program: &Program,
    actual: &Type,
    target: (usize, usize),
    kind: NamedKind,
) -> Option<Type> {
    let matches_target = |ty: &Type| {
        matches!(
            ty,
            Type::Named {
                module,
                declaration,
                ..
            } if (*module, *declaration) == target
        )
    };
    if matches_target(actual) {
        return Some(actual.clone());
    }
    if kind != NamedKind::Struct {
        return None;
    }
    let mut found = None;
    crate::declared::parents_above(program, actual, &mut |parent| {
        found = parent.filter(|parent| matches_target(parent)).cloned();
        found.is_none()
    });
    found
}

/// GEN-10: open `Hole` sequences only for packs in `used`, bounded by
/// `target_len` (or 64 for a non-matching fallback) and `WEIGHT` so an
/// unrelated or oversized pack bound never overflows vector capacity.
fn pack_holes(
    generics: &[GenericParameter],
    used: &[usize],
    ranges: &[PackRange],
    target_len: Option<usize>,
) -> Vec<(Location, Vec<Type>)> {
    let limit = target_len.unwrap_or(64).min(crate::declared::WEIGHT) as u64;
    let mut seen = Vec::new();
    used.iter()
        .filter_map(|&index| {
            if seen.contains(&index) {
                return None;
            }
            seen.push(index);
            let generic = generics.get(index)?;
            let GenericKind::Pack { .. } = generic.kind else {
                return None;
            };
            let (low, high) = ranges[index];
            let width = if high == Some(low) && low <= limit {
                low as usize
            } else if target_len.is_none() {
                low.min(1) as usize
            } else {
                return None;
            };
            Some((generic.at, vec![Type::Hole; width]))
        })
        .collect()
}

/// GEN-8, GEN-10, TYPE-3, TYPE-14: `ty` with open entries for each pack of
/// `generics` that it still names, using the shared widths in `ranges`.
/// Tuples and nominal structs keep their kind and fixed positions even when
/// `actual` is absent (such as `null`) or of another type.
fn spread_open(
    typer: &Typer<'_>,
    ty: &Type,
    generics: &[GenericParameter],
    actual: Option<&Type>,
    ranges: &[PackRange],
) -> Type {
    let inside = |ty: &Type, actual: Option<&Type>| {
        Box::new(spread_open(typer, ty, generics, actual, ranges))
    };
    let actual = actual
        .map(crate::constant::non_null)
        .filter(|ty| !crate::constant::unknown(ty));
    match ty {
        Type::Nullable(inner) => Type::Nullable(inside(inner, actual)),
        Type::List { element, size } => {
            let own = match actual {
                Some(Type::List { element, .. }) => Some(&**element),
                _ => None,
            };
            Type::List {
                element: inside(element, own),
                size: size.clone(),
            }
        }
        Type::Set(element) => Type::Set(match actual {
            // EXPR-9: brackets read with no type expected are a list.
            Some(Type::Set(own) | Type::List { element: own, .. }) => {
                inside(element, Some(own.as_ref()))
            }
            _ => inside(element, None),
        }),
        Type::Dict { key, value } => {
            let (own_key, own_value) = match actual {
                Some(Type::Dict { key, value }) => (Some(&**key), Some(&**value)),
                _ => (None, None),
            };
            Type::Dict {
                key: inside(key, own_key),
                value: inside(value, own_value),
            }
        }
        Type::Result { value, error } => {
            let (own_value, own_error) = match actual {
                Some(Type::Result { value, error }) => (Some(&**value), Some(&**error)),
                _ => (None, None),
            };
            Type::Result {
                value: inside(value, own_value),
                error: inside(error, own_error),
            }
        }
        Type::Atomic(inner) => {
            let own = match actual {
                Some(Type::Atomic(own)) => Some(&**own),
                _ => None,
            };
            Type::Atomic(inside(inner, own))
        }
        Type::Endpoint(inner) => {
            let own = match actual {
                Some(Type::Endpoint(own)) => Some(&**own),
                _ => None,
            };
            Type::Endpoint(inside(inner, own))
        }
        Type::Delta(inner) => {
            let own = match actual {
                Some(Type::Delta(own)) => Some(&**own),
                _ => None,
            };
            Type::Delta(inside(inner, own))
        }
        Type::Keyed(inner, keys) => {
            let own = match actual {
                Some(Type::Keyed(own, _)) => Some(own.as_ref()),
                other => other,
            };
            Type::Keyed(inside(inner, own), keys.clone())
        }
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => {
            let own = match actual {
                Some(Type::RollingWindow { value, .. }) => Some(&**value),
                _ => None,
            };
            Type::RollingWindow {
                value: inside(value, own),
                maximum: maximum.clone(),
                minimum: minimum.clone(),
            }
        }
        Type::Tuple(types) => {
            let own = match actual {
                Some(Type::Tuple(own)) => Some(own.as_slice()),
                _ => None,
            };
            let entries = spread_tuple_entries(types, generics, own.map(<[Type]>::len), ranges);
            let own = own.unwrap_or(&[]);
            let entry = |(index, ty): (usize, &Type)| {
                spread_open(typer, ty, generics, own.get(index), ranges)
            };
            Type::Tuple(entries.iter().enumerate().map(entry).collect())
        }
        Type::Named { .. } => spread_named(typer, ty, generics, actual, ranges),
        _ if named_packs(ty, generics, &[]).next().is_some() => Type::Hole,
        _ => ty.clone(),
    }
}

/// The entries `types` of a tuple for [`spread_open`], using fixed widths from
/// `ranges` first and filling any remaining unfixed middle with open holes.
fn spread_tuple_entries(
    types: &[Type],
    generics: &[GenericParameter],
    target_len: Option<usize>,
    ranges: &[PackRange],
) -> Vec<Type> {
    let used: Vec<_> = types
        .iter()
        .filter_map(|ty| expanded_pack(ty, generics))
        .collect();
    if used.is_empty() {
        return types.to_vec();
    }
    let holes = pack_holes(generics, &used, ranges, target_len);
    let expanded = match with_written_packs(&Type::Tuple(types.to_vec()), &[], &holes) {
        Type::Tuple(entries) => entries,
        _ => types.to_vec(),
    };
    let Some(count) = target_len else {
        return expanded;
    };
    let Some(first) = expanded
        .iter()
        .position(|ty| expanded_pack(ty, generics).is_some())
    else {
        return expanded;
    };
    let last = expanded
        .iter()
        .rposition(|ty| expanded_pack(ty, generics).is_some())
        .unwrap_or(first);
    let (before, after) = (&expanded[..first], &expanded[last + 1..]);
    let between = count
        .saturating_sub(before.len() + after.len())
        .min(crate::declared::WEIGHT);
    (before.iter().cloned())
        .chain(std::iter::repeat_n(Type::Hole, between))
        .chain(after.iter().cloned())
        .collect()
}

/// TYPE-3, GEN-8, GEN-10: [`spread_open`] for a nominal type, keeping its
/// declaration and fixed arguments even when a pack argument is still open.
fn spread_named(
    typer: &Typer<'_>,
    ty: &Type,
    generics: &[GenericParameter],
    actual: Option<&Type>,
    ranges: &[PackRange],
) -> Type {
    let Type::Named {
        widths,
        name,
        module,
        declaration,
        arguments,
        kind,
    } = ty
    else {
        return ty.clone();
    };
    let own_named = actual.and_then(|actual| {
        matched_named(typer.env.program, actual, (*module, *declaration), *kind)
    });
    let (own_args, own_widths) = match &own_named {
        Some(Type::Named {
            arguments, widths, ..
        }) => (Some(arguments.as_slice()), widths.clone()),
        _ => (None, None),
    };
    let pack_of = |arg: &Argument| match arg {
        Argument::Type(t) => expanded_pack(t, generics),
        _ => None,
    };
    let used: Vec<_> = arguments.iter().filter_map(pack_of).collect();
    let (expanded_args, mut expanded_widths) = if !used.is_empty() {
        let holes = pack_holes(generics, &used, ranges, own_args.map(<[Argument]>::len));
        match with_written_packs(ty, &[], &holes) {
            Type::Named {
                arguments, widths, ..
            } => (arguments, widths),
            _ => (arguments.clone(), widths.clone()),
        }
    } else {
        (arguments.clone(), widths.clone())
    };
    let is_pack = |arg: &Argument| pack_of(arg).is_some();
    let placed =
        if let (Some(own_args), Some(first)) = (own_args, expanded_args.iter().position(is_pack)) {
            let last = expanded_args.iter().rposition(is_pack).unwrap_or(first);
            let (before, after) = (&expanded_args[..first], &expanded_args[last + 1..]);
            let between = own_args
                .len()
                .saturating_sub(before.len() + after.len())
                .min(crate::declared::WEIGHT);
            expanded_widths = own_widths;
            (before.iter().cloned())
                .chain(std::iter::repeat_n(Argument::Type(Type::Hole), between))
                .chain(after.iter().cloned())
                .collect()
        } else {
            expanded_args
        };
    let arguments = placed
        .into_iter()
        .enumerate()
        .map(|(index, arg)| match arg {
            Argument::Type(inner) => {
                let own = match own_args.and_then(|args| args.get(index)) {
                    Some(Argument::Type(ty)) => Some(ty),
                    _ => None,
                };
                Argument::Type(spread_open(typer, &inner, generics, own, ranges))
            }
            other => other,
        })
        .collect();
    Type::Named {
        widths: expanded_widths,
        name: name.clone(),
        module: *module,
        declaration: *declaration,
        arguments,
        kind: *kind,
    }
}

/// GEN-13a, TYPE-10: what is known of the types that its places give the plain
/// parameter at `slot`: `types`, one for each struct that takes it, and `i64`
/// where it is the size of a list.
fn known_places(signature: &Signature, slot: usize, types: Vec<Type>) -> Vec<Type> {
    let size = signature.generics[slot]
        .inferred_list_size
        .then_some(Type::Scalar(Scalar::I64));
    let mut known = Vec::new();
    for ty in size.into_iter().chain(types) {
        if !crate::constant::unknown(&ty) && !known.contains(&ty) {
            known.push(ty);
        }
    }
    known
}

/// Whether no part of `ty` is open or a generic parameter.
fn closed(ty: &Type) -> bool {
    whole(ty) && !names_parameter(ty)
}

/// GEN-13a, EXPR-5: reads the value that a request writes at `node` in the one
/// type that `types`, its places ([`known_places`]), all admit, and puts it in
/// `constant`. One argument has one type: no `1` is both an `i64` and an `f64`.
/// What does not fit is reported once. A value with no known place has its own
/// type.
fn hold_to_places(
    typer: &mut Typer<'_>,
    (at, node): (Location, Written<'_>),
    place: &str,
    types: &[Type],
    constant: &mut Constant,
) {
    let mut joined: Option<Type> = None;
    for ty in types {
        let common = match &joined {
            Some(known) => common_place(typer, node, known, ty),
            None => Some(ty.clone()),
        };
        if common.is_none() {
            // A place that the value does not fit says more than two places
            // that have no type in common.
            let misfit = types.iter().find_map(|ty| {
                let fault = typer.read_in_open_type(node, ty).err()?;
                fault.report(at, place, ty)
            });
            let known = joined.as_ref().map(crate::constant::non_null);
            let apart = || Fault::Mismatch(known.cloned().map(Box::new)).report(at, place, ty);
            if let Some(report) = misfit.or_else(apart) {
                typer.results.diagnostics.emit(report);
            }
            constant.value = ConstantValue::Unknown;
            return;
        }
        joined = common;
    }
    let joined = joined.as_ref();
    let settled = joined.filter(|ty| closed(ty));
    let mut told = crate::constant::worked_out(&constant.value);
    if joined.is_none() && told {
        return;
    }
    if settled.is_none()
        && let Some(ty) = joined
    {
        match typer.read_in_open_type(node, ty) {
            Ok(value) if typer.settled_constant(node, &value) => {
                constant.value = value;
                told = true;
            }
            Ok(_) => {}
            Err(fault) => {
                if let Some(report) = fault.report(at, place, ty) {
                    typer.results.diagnostics.emit(report);
                    constant.value = ConstantValue::Unknown;
                    return;
                }
            }
        }
    }
    if settled.is_some() || !told {
        constant.value = typer.resolve_deferred_constant(at, Some(node), settled, Some(place));
    }
    if !matches!(constant.value, ConstantValue::Unknown) {
        // EXPR-9: the signature alone can make the brackets a set or a dictionary.
        typer.warn_constant_brackets(node, joined);
    }
}

/// TYPE-3, TYPE-8, TYPE-10, TYPE-14: the widest type whose values the places
/// `left` and `right` both admit, as far as they are known: `list<i64, 2>` for
/// a `list<i64, 2>?` and a `list<i64>`. `None` where there is none. Of two
/// structs it is the one that inherits from the other, or the type of the value
/// at `node` where that inherits from both, so a `null` is of no two others.
fn common_place(typer: &Typer<'_>, node: Written<'_>, left: &Type, right: &Type) -> Option<Type> {
    use crate::constant::{non_null, struct_place, unknown};
    let (one, other) = (non_null(left), non_null(right));
    let common = if *one == Type::Scalar(Scalar::Any) && !unknown(other) {
        other.clone()
    } else if *other == Type::Scalar(Scalar::Any) && !unknown(one) {
        one.clone()
    } else {
        common_part(one, other).or_else(|| {
            if !struct_place(one) || !struct_place(other) {
                return None;
            }
            if typer.inherits(one, other) {
                return Some(one.clone());
            }
            if typer.inherits(other, one) {
                return Some(other.clone());
            }
            let own = typer.own_constant_type(node)?;
            let own = non_null(&own);
            (typer.inherits(own, one) && typer.inherits(own, other)).then(|| own.clone())
        })?
    };
    // GEN-5k, TYPE-8, TYPE-14: a typed nullable (such as `const NONE: i64? =
    // null`) widens whole to `any`, whereas a bare `null` needs a nullable place
    // and an incompatible typed nullable (such as `str?` for `i64?`) does not fit.
    let nullable = match (left, right) {
        (Type::Nullable(_), Type::Nullable(_)) => true,
        (Type::Scalar(Scalar::Any), Type::Nullable(_))
        | (Type::Nullable(_), Type::Scalar(Scalar::Any))
            if common != Type::Scalar(Scalar::Any) =>
        {
            match typer.own_constant_type(node) {
                Some(Type::Nullable(own)) => {
                    let own = non_null(&own);
                    common_part(own, &common).is_some()
                        || (struct_place(own)
                            && struct_place(&common)
                            && typer.inherits(own, &common))
                }
                _ => false,
            }
        }
        _ => false,
    };
    Some(match nullable {
        true => Type::Nullable(Box::new(common)),
        false => common,
    })
}

/// [`common_place`] of a part, which has one type in both but for the length of
/// a list (TYPE-10) and for what is open in either.
fn common_part(left: &Type, right: &Type) -> Option<Type> {
    let part = |left: &Type, right: &Type| common_part(left, right).map(Box::new);
    match (left, right) {
        _ if crate::constant::unknown(left) => Some(right.clone()),
        _ if crate::constant::unknown(right) => Some(left.clone()),
        (Type::Nullable(left), Type::Nullable(right)) => Some(Type::Nullable(part(left, right)?)),
        (
            Type::List { element, size },
            Type::List {
                element: other,
                size: other_size,
            },
        ) => {
            let size = match (size, other_size) {
                (Some(one), Some(two)) => match one.value.same(&two.value) {
                    Some(false) => return None,
                    _ if one.value.key().is_none() => Some(two),
                    _ => Some(one),
                },
                (one, two) => one.as_ref().or(two.as_ref()),
            };
            Some(Type::List {
                element: part(element, other)?,
                size: size.cloned(),
            })
        }
        (Type::Tuple(left), Type::Tuple(right)) if left.len() == right.len() => {
            let entries = left.iter().zip(right);
            let entries: Option<_> = entries.map(|(a, b)| common_part(a, b)).collect();
            entries.map(Type::Tuple)
        }
        _ => (crate::declared::same_type(left, right) != Some(false)).then(|| filled(left, right)),
    }
}

/// `left` with what is open in it as `right` has it, a type that agrees with it.
/// TYPE-3: nothing widens in a set, a dictionary or a struct's arguments.
fn filled(left: &Type, right: &Type) -> Type {
    let part = |left: &Type, right: &Type| Box::new(filled(left, right));
    match (left, right) {
        _ if crate::constant::unknown(left) => right.clone(),
        (Type::Nullable(left), Type::Nullable(right)) => Type::Nullable(part(left, right)),
        (Type::Set(left), Type::Set(right)) => Type::Set(part(left, right)),
        (
            Type::List { element, size },
            Type::List {
                element: other,
                size: other_size,
            },
        ) => {
            // TYPE-10, GEN-13a: fill an unresolved extent from the fixed side
            // without widening an unsized list to a sized one in invariant containers.
            let size = match (size, other_size) {
                (Some(one), Some(two)) if one.value.key().is_none() => Some(two.clone()),
                _ => size.clone(),
            };
            Type::List {
                element: part(element, other),
                size,
            }
        }
        (Type::Tuple(left), Type::Tuple(right)) if left.len() == right.len() => {
            let entries = left.iter().zip(right);
            Type::Tuple(entries.map(|(a, b)| filled(a, b)).collect())
        }
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => Type::Dict {
            key: part(key, other_key),
            value: part(value, other_value),
        },
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => Type::Result {
            value: part(value, other_value),
            error: part(error, other_error),
        },
        (Type::Atomic(left), Type::Atomic(right)) => Type::Atomic(part(left, right)),
        (Type::Endpoint(left), Type::Endpoint(right)) => Type::Endpoint(part(left, right)),
        (Type::Delta(left), Type::Delta(right)) => Type::Delta(part(left, right)),
        (Type::Keyed(left, keys), Type::Keyed(right, _)) => {
            Type::Keyed(part(left, right), keys.clone())
        }
        (
            Type::Named {
                widths,
                name,
                module,
                declaration,
                arguments,
                kind,
            },
            Type::Named {
                arguments: others, ..
            },
        ) if arguments.len() == others.len() => {
            let argument = |(one, other): (&Argument, &Argument)| match (one, other) {
                (Argument::Type(one), Argument::Type(other)) => Argument::Type(filled(one, other)),
                (Argument::Constant(constant), _) if constant.value.key().is_none() => {
                    other.clone()
                }
                _ => one.clone(),
            };
            Type::Named {
                widths: widths.clone(),
                name: name.clone(),
                module: *module,
                declaration: *declaration,
                arguments: arguments.iter().zip(others).map(argument).collect(),
                kind: *kind,
            }
        }
        _ if closed(left) => left.clone(),
        _ => right.clone(),
    }
}

/// GEN-3c, GEN-13a, EXPR-5: reads each of `waiting`, values that a request of
/// the operator `callee` writes, in the type that its `requires` gives its
/// place, and puts it in `arguments`. One that nothing there types has its own.
fn fit_operator_values(
    typer: &mut Typer<'_>,
    (callee, signature): (&Declaration, &Signature),
    arguments: &mut [Argument],
    waiting: Vec<(usize, SourceUse)>,
    ranges: &mut [PackRange],
) {
    if waiting.is_empty() {
        return;
    }
    let Closed {
        fixed,
        mut type_packs,
    } = Closed::written(signature, arguments);
    let written = type_packs.clone();
    type_packs.retain(|pack| !pack.types.is_empty() && !pack.types.iter().any(Type::is_untold));
    let mut held = Vec::new();
    let mut found: Vec<_> = (signature.generics.iter().enumerate())
        .map(|(index, generic)| {
            let (_, given) = fixed.iter().find(|(at, _)| *at == generic.at)?;
            if is_resolved_argument(given) || waiting.iter().any(|(slot, _)| *slot == index) {
                return Some(given.clone());
            }
            held.push(generic.at);
            None
        })
        .collect();
    let mut values = DependentValues {
        callee: callee.name.as_str().into(),
        supplied: waiting.clone(),
    };
    let packs = (type_packs.as_slice(), held.as_slice());
    if !typer.fit_by_requirement(callee, signature, packs, &mut found, &mut values) {
        return;
    }
    let callee = (callee.name.as_str(), signature);
    read_unfitted(typer, callee, (&written, ranges), &waiting, &mut found);
    for (slot, argument) in signature.written_generics().into_iter().zip(arguments) {
        if waiting.iter().any(|(given, _)| *given == slot)
            && let Some(value) = &found[slot]
        {
            argument.clone_from(value);
        }
    }
}

/// ERR-9, GEN-8: reads each of `written` that has no value in `found` yet, in
/// the type of its place as far as that is known and in its own otherwise, and
/// holds one with a value to a place that is known in part (GEN-13a, EXPR-5).
/// One that is no constant, or whose evaluation fails, is reported.
fn read_unfitted(
    typer: &mut Typer<'_>,
    (callee, signature): (&str, &Signature),
    (packs, ranges): (&[hir::TypePackArgument], &mut [PackRange]),
    written: &[(usize, SourceUse)],
    found: &mut [Option<Argument>],
) {
    let own: Vec<_> = signature
        .generics
        .iter()
        .map(|generic| generic.at)
        .collect();
    // GEN-8b, GEN-10: keep pack parameters intact for `spread_places` while
    // substituting settled scalar parameters.
    let scalar_generics: Vec<_> = signature
        .generics
        .iter()
        .enumerate()
        .filter(|(_, generic)| !matches!(generic.kind, GenericKind::Pack { .. }))
        .collect();
    let scalar_locs: Vec<_> = scalar_generics
        .iter()
        .map(|(_, generic)| generic.at)
        .collect();
    let hole = Argument::Type(Type::Hole);
    for (slot, source) in written {
        let Some(Argument::Constant(constant)) = &found[*slot] else {
            continue;
        };
        let (patterns, node) = (
            callable_value_patterns(typer.env.program, signature, *slot),
            source.view(),
        );
        let place_type = |ty: &Type| generic_value_place(ty, &own, found);
        // One whose structs' places are all known has been fitted to them. The
        // size of a list is no such place (TYPE-10).
        if crate::constant::worked_out(&constant.value)
            && !signature.generics[*slot].inferred_list_size
            && patterns.iter().all(|ty| {
                whole(&place_type(ty)) && named_packs(ty, &signature.generics, &[]).next().is_none()
            })
        {
            continue;
        }
        let scalar_map: Vec<_> = scalar_generics
            .iter()
            .map(|(index, generic)| (generic.at, found[*index].as_ref().unwrap_or(&hole)))
            .collect();
        let substitute_scalar =
            |ty: &Type| placed(substitute_within(ty, &scalar_map), &scalar_locs);
        let place = format!("`{}` of `{callee}`", signature.generics[*slot].name);
        let mut constant = constant.clone();
        hold_to_spread_places(
            typer,
            (source.at(), node),
            (&place, signature, *slot),
            (packs, ranges),
            substitute_scalar,
            &mut constant,
        );
        found[*slot] = Some(Argument::Constant(constant));
    }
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

/// GEN-8a.3: a written `any` fills its slot for judging a requirement.
/// A retained parameter or an unevaluated constant leaves it open.
fn is_resolved_argument(argument: &Argument) -> bool {
    match argument {
        Argument::Type(ty) => whole(ty),
        Argument::Constant(constant) => {
            crate::constant::worked_out(&constant.value)
                && !matches!(
                    constant.value,
                    ConstantValue::Unknown
                        | ConstantValue::Unevaluated
                        | ConstantValue::DeferredTypeQuery(_)
                        | ConstantValue::DeferredDefaultQuery { .. }
                        | ConstantValue::InstanceTypeQuery { .. }
                )
        }
        Argument::NoResult => true,
    }
}

/// Lowering needs a concrete instance identity, which excludes `any` (TYPE-8).
fn is_concrete_argument(argument: &Argument) -> bool {
    match argument {
        Argument::Type(ty) => is_concrete_type(ty),
        _ => is_resolved_argument(argument),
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

/// Whether lowering can write the instance of an operator's generic
/// candidate `target` without a call: it has a body, and no pack.
fn candidate_stands_alone(
    program: &Program,
    target: (usize, usize),
    signature: &Signature,
) -> bool {
    supports_standalone_instance(signature)
        && !signature.generics.is_empty()
        && !(signature.generics.iter())
            .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        && (program.modules[target.0].bodies.get(target.1)).is_some_and(Option::is_some)
}

/// Judges a direct generic function request when all of its generic
/// parameters are bound, and materializes it when its `requires` hold and
/// lowering can write it without a call (GEN-8).
fn materialize_function(
    typer: &mut Typer<'_>,
    at: Location,
    callee: (usize, usize),
    signature: &Signature,
    written: (&[Argument], DependentValues, &mut [PackRange]),
) -> Judged {
    let Some((closed, generics)) = admitted_arguments(typer, at, callee, signature, written) else {
        return Judged::default();
    };
    // GEN-8a.3: only after admission do we ask whether lowering can
    // materialize this request without a call. It takes one pack, the last.
    let bodies = &typer.env.program.modules[callee.0].bodies;
    let packs = (signature.generics.iter())
        .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        .count();
    let written = (closed.fixed.iter()).all(|(_, argument)| is_concrete_argument(argument))
        && (closed.type_packs.iter()).all(|pack| pack.types.iter().all(is_concrete_type))
        && packs == closed.type_packs.len()
        && (closed.type_packs.iter()).all(|pack| pack.parameter + 1 == generics.len())
        && bodies.get(callee.1).is_some_and(Option::is_some)
        && supports_standalone_instance(signature);
    let requests = if written {
        let requirements = typer.answers(callee.0, callee.1, &generics);
        vec![InstantiationRequest {
            at,
            target: callee,
            generics,
            type_packs: closed.type_packs.clone(),
            requirements,
            test_candidates: typer.env.test_candidates,
        }]
    } else {
        Vec::new()
    };
    Judged {
        closed: vec![closed],
        requests,
    }
}

/// The arguments of a request of a function that writes `arguments`, where
/// they leave none open and its `requires` holds with them, and the same as
/// its instance has them, one for each generic parameter. A `requires` that
/// does not hold, or has an index outside its tuple (EXPR-7), is reported only for a closed request (GEN-8a.3).
fn admitted_arguments(
    typer: &mut Typer<'_>,
    at: Location,
    callee: (usize, usize),
    signature: &Signature,
    (arguments, values, ranges): (&[Argument], DependentValues, &mut [PackRange]),
) -> Option<(Closed, Vec<Argument>)> {
    let program = typer.env.program;
    if signature.generics.is_empty() {
        return None;
    }
    let Closed { fixed, type_packs } = Closed::written(signature, arguments);
    if type_packs.is_empty() && arguments.len() > fixed.len() {
        return None;
    }
    let (generics, took_default) = with_defaults(
        typer,
        at,
        callee,
        signature,
        (&fixed, &type_packs, ranges),
        values,
    )?;
    for pack in &type_packs {
        let GenericKind::Pack { minimum, maximum } = signature.generics[pack.parameter].kind else {
            return None;
        };
        let count = pack.types.len() as u64;
        // GEN-8: an omitted pack slot stays open rather than
        // binding to the empty pack, even when its minimum arity is 0.
        if count == 0
            || count < minimum
            || maximum.is_some_and(|max| count > max)
            || !pack.types.iter().all(whole)
        {
            return None;
        }
    }
    let fixed: Vec<_> = (signature.generics.iter().zip(&generics))
        .filter(|(generic, _)| !matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|(generic, given)| (generic.at, given.clone()))
        .collect();
    if !fixed.iter().all(|(_, given)| is_resolved_argument(given)) {
        return None;
    }

    if let Some((condition, held, _)) =
        typer.requires_told_with_packs(callee, &generics, &type_packs, None)
    {
        // EXPR-7: an index outside its tuple rejects whatever the condition
        // comes to, as in a call. A request that takes a default is not
        // judged (GEN-8a.3), but makes no instance a call would refuse.
        let given = (generics.as_slice(), type_packs.as_slice());
        let outside = if took_default {
            typer.outside_applied_tuple(at, callee, given).is_some()
        } else {
            typer.skipped_index_rejects(at, callee, given)
        };
        if outside {
            return None;
        }
        // GEN-18: a request supplies no callback. An unknown law stays
        // pending until a call supplies one, even with all generics given.
        // GEN-8a.3, GEN-2d: a binding from requires can close the request.
        // An omitted default can supply an instance but leaves admission open.
        if !took_default && held == Some(false) && !typer.results.diagnostics.rejected_within(at) {
            typer
                .results
                .diagnostics
                .emit(super::requirements::unmet_at(
                    program, callee, at, &condition, "request", "GEN-8",
                ));
        }
        if held != Some(true) {
            return None;
        }
    }
    Some((Closed { fixed, type_packs }, generics))
}

/// GEN-2d: what a request of a function that writes `fixed` and `type_packs`
/// gives each generic parameter, with what a call that writes the same ones
/// takes for those left out, one after a pack included (GEN-8b): what
/// `requires` binds, and then the defaults. `None` where one stays open, or
/// its default fails or is not of its type here, which is reported. Each of
/// `values` is held to its places once their types are known (GEN-13a).
/// The flag records whether any parameter took a default.
fn with_defaults(
    typer: &mut Typer<'_>,
    at: Location,
    callee: (usize, usize),
    signature: &Signature,
    (fixed, type_packs, ranges): (
        &[(Location, Argument)],
        &[hir::TypePackArgument],
        &mut [PackRange],
    ),
    values: DependentValues,
) -> Option<(Vec<Argument>, bool)> {
    let slots = signature.written_generics();
    let mut left_out = false;
    let mut found: Vec<_> = (signature.generics.iter().enumerate())
        .map(|(index, generic)| {
            if matches!(generic.kind, GenericKind::Pack { .. }) {
                // The operands of a call give a named pack, which no request
                // can write (GEN-8b).
                let given =
                    !slots.contains(&index) || type_packs.iter().any(|p| p.parameter == index);
                return given.then_some(Argument::Type(Type::Unknown));
            }
            let given = fixed.iter().find(|(own, _)| *own == generic.at);
            left_out |= given.is_none();
            given.map(|(_, argument)| argument.clone())
        })
        .collect();
    let mut took_default = false;
    if left_out {
        let reported = typer.results.diagnostics.len();
        let given = (&[][..], type_packs);
        let (name, written) = (values.callee.clone(), values.supplied.clone());
        took_default = !typer
            .complete_function_bindings(at, callee, signature, given, &mut found, Some(values))
            .is_empty();
        if typer.results.diagnostics.len() == reported {
            read_unfitted(
                typer,
                (&name, signature),
                (type_packs, ranges),
                &written,
                &mut found,
            );
        }
        if typer.results.diagnostics.len() > reported {
            return None;
        }
    }
    Some((found.into_iter().collect::<Option<Vec<_>>>()?, took_default))
}

/// CTRL-16, GEN-7j: check branch keys with the request's completed
/// arguments (GEN-2d) and return the branches to skip in the body check.
fn check_branch_keys(
    program: &Program,
    callee: (usize, usize),
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
    diagnostics: &mut Diagnostics,
) -> Vec<Site> {
    let completed = completed(program, callee, map);
    let map: Vec<_> = completed.iter().map(|(at, given)| (*at, given)).collect();
    super::requirements::check_branch_keys(program, callee, &map, packs, diagnostics)
}

/// GEN-2d: `map` with what a call that writes the same arguments takes for the
/// parameters left out: what `requires` binds, and then the defaults.
fn completed(
    program: &Program,
    callee: (usize, usize),
    map: &[(Location, &Argument)],
) -> Vec<(Location, Argument)> {
    let unit = &program.modules[callee.0];
    let declared = &unit.declarations[callee.1];
    let Some(Detail::Callable(signature)) = unit.details.get(callee.1) else {
        return Vec::new();
    };
    let given = |at| map.iter().find(|(own, _)| *own == at);
    let mut found: Vec<Option<Argument>> = (signature.generics.iter())
        .map(|generic| given(generic.at).map(|(_, argument)| (*argument).clone()))
        .collect();
    if found.contains(&None) {
        let (written, calls) = tables::tables(unit);
        let selecting = RefCell::new(Vec::new());
        let found_tables = tables::Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        };
        let env = Env::new(program, unit, declared, signature, found_tables);
        // The request reports what is wrong with a default.
        let mut silent = Diagnostics::new();
        let mut typer = Typer::from_env(env, &selecting, &mut silent);
        let none = (&[][..], &[][..]);
        typer.complete_function_bindings(declared.at, callee, signature, none, &mut found, None);
    }
    (signature.generics.iter().zip(found))
        .filter_map(|(generic, argument)| Some((generic.at, argument?)))
        .collect()
}

/// GEN-15: only a definite refusal rules out an open instantiation.
fn refuses_instance(
    typer: &mut Typer<'_>,
    target: (usize, usize),
    generics: &[Argument],
    packs: &[hir::TypePackArgument],
) -> bool {
    matches!(
        typer.requires_told_with_packs(target, generics, packs, None),
        Some((_, Some(false), _))
    )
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
) -> Judged {
    let program = typer.env.program;
    let operator_declaration = &program.modules[operator.module].declarations[operator.declaration];
    let target = (operator.module, operator.declaration);
    let Some(OperatorArguments {
        fixed,
        supplied,
        complete,
    }) = operator_arguments(public, arguments)
    else {
        return Judged::default();
    };
    let mut request = match Requested::new(typer, (operator_declaration, public), &fixed, at) {
        Ok(request) => request,
        Err(fails) => {
            typer.results.diagnostics.emit(*fails);
            return Judged::default();
        }
    };
    // A false public condition excludes all candidates, including those
    // whose signatures cannot be projected without further bindings.
    let public_arguments = super::requirements::trial_arguments(&public.generics, &request.found);
    let projected = supplied.is_empty()
        || project_requested(&mut request, public, &supplied, &public_arguments);
    if (complete || request.found.iter().all(Option::is_some))
        && rejects_public_request(
            typer,
            at,
            (target, operator_declaration),
            (&public_arguments, &supplied),
            complete,
        )
    {
        return Judged::default();
    }
    let mut requests = Vec::new();
    let mut closed = Vec::new();
    let mut may_admit = false;
    for (cand_module_index, cand_module) in program.modules.iter().enumerate() {
        for (cand_decl_index, candidate) in cand_module.declarations.iter().enumerate() {
            // TST-1: module-level `instantiate` never pulls in test candidates.
            // An application has none: one that it declares is left out of the
            // program (UNIT-14, UNIT-16).
            if candidate.test_only {
                continue;
            }
            if !matches!(candidate.kind.candidate(), Some((_, Some(of))) if of == operator) {
                continue;
            }
            let Some(Detail::Callable(cand_sig)) = cand_module.details.get(cand_decl_index) else {
                continue;
            };
            // GEN-6g: even a non-generic implementation can take a public
            // default. Only candidate_stands_alone decides materialization.
            if !projected {
                may_admit = true;
                continue;
            }
            let implementation = ((candidate, cand_sig), (operator_declaration, public));
            let Some(bound) = bind_candidate_generics(typer, implementation, &request, &supplied)
            else {
                continue;
            };
            let bound = match bound {
                CandidateBinding::Open(generics, packs) => {
                    may_admit |= !refuses_instance(
                        typer,
                        (cand_module_index, cand_decl_index),
                        &generics,
                        &packs,
                    );
                    continue;
                }
                CandidateBinding::Concrete(bound) => bound,
            };
            let cand_generics = bound.generics;
            let candidate_target = (cand_module_index, cand_decl_index);
            // GEN-15: the operator's own `requires` is judged with every
            // argument the call would give it, a default included. GEN-5,
            // GEN-2d: a candidate a `requires` drops takes no default.
            // EXPR-7, GEN-8a.3: a request that leaves an argument open is not
            // judged, but makes no instance a call would refuse.
            let given = (bound.public.as_slice(), supplied.as_slice());
            if typer.outside_applied_tuple(at, target, given).is_some()
                || refuses_instance(typer, target, &bound.public, &supplied)
            {
                continue;
            }
            let condition = typer.requires_told_with_packs(
                candidate_target,
                &cand_generics,
                &bound.type_packs,
                None,
            );
            if matches!(condition, Some((_, Some(false), _))) {
                continue;
            }
            if let Some(failed) = bound.failed {
                typer.results.diagnostics.emit(failed);
                return Judged::default();
            }
            may_admit = true;
            if matches!(condition, Some((_, None, _))) {
                continue;
            }
            let bound_by = request.bound_with(typer, implementation, (&bound.asked, &bound.public));
            if let Some(given) = request.closed(public, &supplied, &bound_by)
                && !closed.contains(&given)
            {
                closed.push(given);
            }
            if !supplied.is_empty() || !candidate_stands_alone(program, candidate_target, cand_sig)
            {
                continue;
            }
            let temporal = super::requirements::asks_as_graph(program, candidate_target);
            let test = candidate_test(
                operator,
                public,
                &bound.public,
                at,
                candidate_target,
                temporal,
            );
            let requirements = typer.answers_for(Some(&test), candidate_target, &cand_generics);
            requests.push(InstantiationRequest {
                at,
                target: candidate_target,
                generics: cand_generics,
                type_packs: Vec::new(),
                requirements,
                test_candidates: typer.env.test_candidates,
            });
        }
    }
    if !may_admit {
        report_no_candidate(typer, at, operator_declaration, complete);
    }
    if closed.is_empty() {
        closed.extend(request.closed(public, &supplied, &[]));
    }
    Judged { closed, requests }
}

/// EXPR-7, GEN-8a.3: checks whether a complete or fully bound operator
/// `instantiate` request is already rejected before inspecting candidates.
fn rejects_public_request(
    typer: &mut Typer<'_>,
    at: Location,
    (target, operator_declaration): ((usize, usize), &Declaration),
    (public_arguments, supplied): (&[Argument], &[hir::TypePackArgument]),
    complete: bool,
) -> bool {
    let outside = if complete {
        typer.skipped_index_rejects(at, target, (public_arguments, supplied))
    } else {
        typer
            .outside_applied_tuple(at, target, (public_arguments, supplied))
            .is_some()
    };
    if outside {
        return true;
    }
    if refuses_instance(typer, target, public_arguments, supplied) {
        report_no_candidate(typer, at, operator_declaration, complete);
        return true;
    }
    false
}

/// GEN-16d: materializing a candidate needs the same evidence
/// as calling it with the public types completed by that candidate.
/// GEN-8: the original request may still have open slots.
fn candidate_test(
    operator: OperatorRef,
    public: &Signature,
    arguments: &[Argument],
    at: Location,
    candidate_target: (usize, usize),
    temporal: bool,
) -> Testing {
    let map: Vec<_> = public
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(arguments)
        .collect();
    // GEN-3d, GEN-16d: compare the same resolved types as answers_at.
    let resolved =
        |ty: &Type| crate::substitution::strip_null_where_resolved(substitute_within(ty, &map));
    Testing {
        operator,
        operands: public
            .parameters
            .iter()
            .filter(|parameter| !parameter.configuration)
            .map(|parameter| resolved(&parameter.ty))
            .collect(),
        result: public.result.as_ref().map(resolved),
        // GEN-16: Asking records only written options. An instantiate
        // declaration supplies no configuration arguments.
        asking: super::requirement_solver::Asking {
            temporal,
            ..Default::default()
        },
        site: at,
        through_fields: false,
        negated: false,
        candidate: Some(candidate_target),
        held: None,
    }
}

/// GEN-8: reject a fully written operator request with no admissible candidate.
fn report_no_candidate(
    typer: &mut Typer<'_>,
    at: Location,
    operator: &Declaration,
    complete: bool,
) {
    if complete && !typer.results.diagnostics.has_errors() {
        typer.results.diagnostics.emit(error(
            Category::Operator,
            codes::OPERATOR_NO_CANDIDATE,
            at,
            format!("no candidate of `{}` admits this request", operator.name),
            "GEN-8",
        ));
    }
}

/// The fixed and packed arguments of an operator request (GEN-8b).
struct OperatorArguments<'a> {
    fixed: Vec<(Location, &'a Argument)>,
    supplied: Vec<hir::TypePackArgument>,
    complete: bool,
}

/// Separate the fixed arguments from a written positional pack (GEN-8b).
fn operator_arguments<'a>(
    public: &Signature,
    arguments: &'a [Argument],
) -> Option<OperatorArguments<'a>> {
    let slots = public.written_generics();
    let (fixed, mut supplied) =
        crate::key_types::split_generic_arguments(&public.generics, &slots, arguments);
    if supplied.is_empty() && arguments.len() > fixed.len() {
        return None;
    }
    // GEN-8a, GEN-8b: an open suffix leaves the fixed prefix available
    // for candidates that need no types from the pack.
    supplied.retain(|pack| !matches!(pack.types.as_slice(), [] | [Type::Unknown | Type::Hole]));
    if supplied
        .iter()
        .any(|pack| pack.types.iter().any(|ty| !ty.is_untold() && !whole(ty)))
    {
        return None;
    }
    // The reader gives the entire written suffix to the first pack.
    // Any later writable slot, like an omitted slot, is still open.
    let complete = !slots.is_empty()
        && fixed.len() + supplied.len() == slots.len()
        && supplied
            .iter()
            .all(|pack| !pack.types.iter().any(Type::is_untold))
        && fixed
            .iter()
            .all(|(_, argument)| is_resolved_argument(argument));
    Some(OperatorArguments {
        fixed,
        supplied,
        complete,
    })
}

/// What a request of an operator asks every candidate for.
struct Requested<'r> {
    /// The site of a failure when a matching candidate takes a default.
    at: Location,
    /// The operator's arguments: those written, and what its `requires`
    /// binds from them (GEN-2d). `None` for one that is open.
    found: Vec<Option<Argument>>,
    /// `found` with the operator's defaults, and what its `requires` binds
    /// from those (GEN-2d, GEN-3c). A default that fails is unknown.
    completed: Vec<Option<Argument>>,
    /// The parameters `_` retains, which take no default (GEN-8a).
    retained: Vec<&'r GenericParameter>,
    /// Where each open parameter is declared.
    open: Vec<Location>,
    /// The operator's parameter types with `found` in place.
    parameters: Vec<Type>,
    /// The output requested (GEN-8d).
    result: Option<Type>,
}

/// A matching candidate can still need operands to bind its generics.
enum CandidateBinding {
    /// GEN-8: an input such as a public `any` can leave a candidate open.
    Open(Vec<Argument>, Vec<hir::TypePackArgument>),
    /// The candidate has enough bindings for a standalone trial.
    Concrete(Box<Bound>),
}

/// A candidate as a request takes it.
struct Bound {
    type_packs: Vec<hir::TypePackArgument>,
    /// Its generic arguments.
    generics: Vec<Argument>,
    /// Those of `generics` that the request or a default gives by itself.
    asked: Vec<Option<Argument>>,
    /// The operator's generic arguments with it, its defaults included.
    public: Vec<Argument>,
    /// A default it takes that fails, whose parameter has no known value.
    failed: Option<Diagnostic>,
}

/// GEN-13, EXPR-6: check the selected public default in the operator's scope.
fn public_default_error(
    typer: &Typer<'_>,
    at: Location,
    (operator, public): (&Declaration, &Signature),
    index: usize,
    found: &[Option<Argument>],
) -> Option<Diagnostic> {
    let generic = &public.generics[index];
    let GenericKind::Value(declared) = &generic.kind else {
        return None;
    };
    let default = generic_default(typer.env.program, operator, generic)?;
    let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
    let resolved = generic_value_place(declared, &own, found);
    let given = known_arguments(&public.generics, found, None);
    if let Some(Err(Misfit::Type(described))) =
        typer.unfit_default(&default, &resolved, declared, (&public.generics, &given))
    {
        let unfit = Unfit::Mismatch {
            generic: index,
            described,
            resolved: Box::new(resolved),
        };
        return Some(unfit.diagnostic(public, at));
    }
    typer.default_operator_report(at, operator, &public.generics, index, found)
}

/// GEN-2d, GEN-6g: settle the public defaults needed to request the
/// output, or those left to the operator by a particular candidate.
/// Record only the slots filled by defaults, excluding equality bindings.
fn take_public_defaults(
    typer: &Typer<'_>,
    (operator, public): (&Declaration, &Signature),
    candidate: Option<&Signature>,
    retained: &[Location],
    found: &mut [Option<Argument>],
    bound: &mut dyn FnMut(usize, SourceUse),
) -> Vec<usize> {
    let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
    let mut taken = Vec::new();
    super::requirements::take_defaults(
        found,
        |index, found| {
            let generic = &public.generics[index];
            let GenericKind::Value(declared) = &generic.kind else {
                return None;
            };
            if retained.contains(&generic.at)
                || candidate.is_some_and(|signature| {
                    signature
                        .generics
                        .iter()
                        .any(|own| own.name == generic.name)
                })
            {
                return None;
            }
            let default = generic_default(typer.env.program, operator, generic)?;
            let read = typer.read_default(&default, declared, (&own, found));
            let value = if read.fails(&own, found, (typer.env.program, &typer.constants)) {
                // Reserve the failure until we know which defaults are required.
                Argument::Constant(unsaid())
            } else {
                defaulted_argument(typer, (read.constant, read.writer), index, &own, found)?
            };
            taken.push(index);
            Some(value)
        },
        |found| {
            typer.offered_requirement_bindings(
                operator,
                &public.generics,
                (&[], retained),
                &[],
                found,
                bound,
            );
        },
    );
    taken
}

/// GEN-8d, EXPR-6: follow the public defaults read by the requested output
/// before a candidate can override them. A written value stops the walk.
fn output_default_error(
    typer: &Typer<'_>,
    at: Location,
    (operator, public): (&Declaration, &Signature),
    found: &[Option<Argument>],
    mut taken: Vec<usize>,
    mut equalities: Vec<(usize, SourceUse)>,
) -> Option<Diagnostic> {
    let result = public.result.as_ref()?;
    if taken.is_empty() {
        return None;
    }
    let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
    let given = known_arguments(&public.generics, found, None);
    // GEN-3c: only equalities settled after taking defaults can depend on them.
    taken.extend(equalities.iter().map(|(slot, _)| *slot));
    let mut pending: Vec<_> = taken
        .iter()
        .copied()
        .filter(|&index| mentions(result, &[own[index]]))
        .collect();
    while let Some(index) = pending.pop() {
        // Remove each visited slot so shared dependencies are checked once.
        let Some(position) = taken.iter().position(|&slot| slot == index) else {
            continue;
        };
        taken.swap_remove(position);
        let source = if let Some(pos) = equalities.iter().position(|(slot, _)| *slot == index) {
            equalities.swap_remove(pos).1
        } else {
            if let Some(report) = public_default_error(typer, at, (operator, public), index, found)
            {
                return Some(report);
            }
            let generic = &public.generics[index];
            let GenericKind::Value(declared) = &generic.kind else {
                continue;
            };
            let default = generic_default(typer.env.program, operator, generic)?;
            let read = typer.read_default(&default, declared, (&own, found));
            if let Some(why) = read.fault(&own, found, (typer.env.program, &typer.constants)) {
                return Some(why.report((&generic.name, &read.constant.text), "call", at));
            }
            default
        };
        for (source, usage) in typer.read_by_value(&source, &given) {
            if usage == Read::Yes
                && let Some(&slot) = taken.iter().find(|&&slot| own[slot] == source)
            {
                pending.push(slot);
            }
        }
    }
    None
}

impl<'r> Requested<'r> {
    /// The request of `operator` that writes `arguments`, or its rejection
    /// at `at`: a call that writes the same ones rejects for a default the
    /// output needs that fails (GEN-2d), and for one that is not of its
    /// parameter's type (GEN-13).
    fn new(
        typer: &Typer<'_>,
        (operator, public): (&Declaration, &'r Signature),
        arguments: &[(Location, &Argument)],
        at: Location,
    ) -> Result<Self, Box<Diagnostic>> {
        let mut found = vec![None; public.generics.len()];
        let mut retained = Vec::new();
        for &(at, argument) in arguments {
            if let Some((index, generic)) = public
                .generics
                .iter()
                .enumerate()
                .find(|(_, generic)| generic.at == at)
            {
                if is_resolved_argument(argument) {
                    found[index] = Some(argument.clone());
                } else {
                    retained.push(generic);
                }
            }
        }
        let retained_at: Vec<_> = retained.iter().map(|open| open.at).collect();
        typer.bind_unheld(operator, &public.generics, (&[], &retained_at), &mut found);
        let own: Vec<_> = public.generics.iter().map(|generic| generic.at).collect();
        let open = (own.iter().zip(&found))
            .filter_map(|(at, found)| found.is_none().then_some(*at))
            .collect();
        let map: Vec<_> = (own.iter().copied().zip(&found))
            .filter_map(|(at, found)| Some((at, found.as_ref()?)))
            .collect();
        let parameters = (public.parameters.iter())
            .map(|parameter| substitute_within(&parameter.ty, &map))
            .collect();
        // GEN-8d, GEN-2d: the operator's defaults take part in the output,
        // settled together in any order, and `requires` may then bind another.
        let mut asked = found.clone();
        let mut equalities = Vec::new();
        let taken = take_public_defaults(
            typer,
            (operator, public),
            None,
            &retained_at,
            &mut asked,
            &mut |slot, source| equalities.push((slot, source)),
        );
        if let Some(report) =
            output_default_error(typer, at, (operator, public), &asked, taken, equalities)
        {
            return Err(Box::new(report));
        }
        let map: Vec<_> = (own.iter().copied().zip(&asked))
            .filter_map(|(at, taken)| Some((at, taken.as_ref()?)))
            .filter(|(_, taken)| is_resolved_argument(taken))
            .collect();
        let result = (public.result.as_ref()).map(|result| substitute_within(result, &map));
        Ok(Self {
            at,
            found,
            completed: asked,
            retained,
            open,
            parameters,
            result,
        })
    }

    /// What the request gives the operator's parameters, where it leaves none
    /// open (GEN-8a.3). `completed` includes the written fixed arguments.
    /// `supplied` holds the positional pack, which takes all remaining
    /// arguments (GEN-8b). A named pack is never written. `bound_with` is
    /// what an admitted candidate binds ([`Self::bound_with`]), empty without one.
    fn closed(
        &self,
        public: &Signature,
        supplied: &[hir::TypePackArgument],
        bound_with: &[Option<&Argument>],
    ) -> Option<Closed> {
        let slots = public.written_generics();
        let mut fixed = Vec::new();
        for (index, generic) in public.generics.iter().enumerate() {
            if matches!(generic.kind, GenericKind::Pack { .. }) {
                if slots.contains(&index)
                    && !supplied.iter().any(|pack| {
                        pack.parameter == index && !pack.types.iter().any(Type::is_untold)
                    })
                {
                    return None;
                }
                continue;
            }
            let given = bound_with
                .get(index)
                .copied()
                .flatten()
                .or(self.completed[index].as_ref())?;
            fixed.push((generic.at, given.clone()));
        }
        Some(Closed {
            fixed,
            type_packs: supplied.to_vec(),
        })
    }

    /// Those of `arguments`, the operator's with an admitted candidate, that
    /// the equalities and defaults of the two decide (GEN-2d, GEN-3c), from
    /// what the request gives the operator and, in `asked`, the candidate. A
    /// parameter that `_` retains is open, and so is one that only a type the
    /// candidate fixes would give: the request does not write it (GEN-8a.3).
    fn bound_with<'b>(
        &self,
        typer: &Typer<'_>,
        ((candidate, signature), (operator, public)): Implementation<'_>,
        (asked, arguments): (&[Option<Argument>], &'b [Argument]),
    ) -> Vec<Option<&'b Argument>> {
        // What the candidate's signature gives, in its own parameters.
        let mut shown = self.found.clone();
        let supplied: Vec<_> = public
            .candidate_parameters(signature)
            .map(|slot| Some(&signature.parameters[slot?].ty))
            .collect();
        typer.infer_operator_inputs(public, &mut shown, &supplied);
        if let (Some(pattern), Some(result)) = (&public.result, &signature.result) {
            infer(pattern, result, &public.generics, &mut shown);
        }
        let own: Vec<_> = signature.generics.iter().map(|g| g.at).collect();
        // The candidate's parameter that shares a value with the operator's.
        let shared: Vec<_> = (public.generics.iter())
            .map(|generic| {
                let value = |g: &GenericParameter| matches!(g.kind, GenericKind::Value(_));
                (signature.generics.iter())
                    .position(|own| own.name == generic.name && value(own) && value(generic))
            })
            .collect();
        let held: Vec<_> = self.retained.iter().map(|open| open.at).collect();
        let own_held: Vec<_> = (signature.generics.iter())
            .filter(|generic| self.retains(&generic.name))
            .map(|generic| generic.at)
            .collect();
        let mut theirs = asked.to_vec();
        let mut settled = self.completed.clone();
        let count = |found: &[Option<Argument>]| found.iter().flatten().count();
        // Each round fills a slot of one of the two or is the last. A value
        // that only a fixed type gives never enters, nor what follows from it.
        loop {
            let before = count(&theirs) + count(&settled);
            typer.bind_unheld(operator, &public.generics, (&[], &held), &mut settled);
            typer.bind_unheld(
                candidate,
                &signature.generics,
                (&[], &own_held),
                &mut theirs,
            );
            let open: Vec<_> = (own.iter().zip(&theirs))
                .filter_map(|(at, given)| given.is_none().then_some(*at))
                .collect();
            for (index, generic) in public.generics.iter().enumerate() {
                if self.retains(&generic.name) {
                    continue;
                }
                if let Some(slot) = shared[index] {
                    if theirs[slot].is_none() {
                        theirs[slot].clone_from(&settled[index]);
                    } else if settled[index].is_none() {
                        settled[index].clone_from(&theirs[slot]);
                    }
                }
                let follows =
                    |given: &Argument| mentions_any(given, &own) && !mentions_any(given, &open);
                if settled[index].is_none() && shown[index].as_ref().is_some_and(follows) {
                    settled[index] = Some(arguments[index].clone());
                }
            }
            if count(&theirs) + count(&settled) == before {
                break;
            }
        }
        (settled.iter().zip(arguments))
            .map(|(settled, argument)| {
                (settled.is_some() && is_resolved_argument(argument)).then_some(argument)
            })
            .collect()
    }

    /// Whether `_` retains the parameter `name`.
    fn retains(&self, name: &str) -> bool {
        self.retained.iter().any(|open| open.name == name)
    }

    /// The operator's arguments with a candidate that has `found` for its
    /// own parameters: what the request gives, what the candidate's types
    /// and its parameters of the same names are, and then the operator's
    /// defaults (GEN-2d). One that nothing decides, or whose default fails,
    /// is unknown. Record the public defaults taken on this pass only.
    fn public_arguments(
        &self,
        typer: &Typer<'_>,
        ((_, signature), (operator, public)): Implementation<'_>,
        found: &[Option<Argument>],
        defaulted: &mut Vec<usize>,
    ) -> Vec<Argument> {
        let mut all = self.found.clone();
        let map: Vec<_> = (signature.generics.iter().zip(found))
            .filter_map(|(generic, found)| Some((generic.at, found.as_ref()?)))
            .collect();
        let own: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .collect();
        let taken = |ty: &Type| placed(substitute_within(ty, &map), &own);
        let supplied: Vec<_> = public
            .candidate_parameters(signature)
            .map(|slot| Some(taken(&signature.parameters[slot?].ty)))
            .collect();
        let supplied: Vec<_> = supplied.iter().map(Option::as_ref).collect();
        typer.infer_operator_inputs(public, &mut all, &supplied);
        if let (Some(pattern), Some(result)) = (&public.result, &signature.result) {
            infer(pattern, &taken(result), &public.generics, &mut all);
        }
        let retained_at: Vec<_> = self.retained.iter().map(|open| open.at).collect();
        for (index, generic) in public.generics.iter().enumerate() {
            if all[index].is_none()
                && matches!(generic.kind, GenericKind::Value(_))
                && let Some(own) =
                    (signature.generics.iter()).position(|own| own.name == generic.name)
            {
                all[index].clone_from(&found[own]);
            }
        }
        typer.bind_unheld(operator, &public.generics, (&[], &retained_at), &mut all);
        *defaulted = take_public_defaults(
            typer,
            (operator, public),
            Some(signature),
            &retained_at,
            &mut all,
            &mut |_, _| {},
        );
        (all.into_iter().zip(&public.generics))
            .map(|(found, generic)| {
                found.unwrap_or_else(|| match generic.kind {
                    GenericKind::Value(_) => Argument::Constant(unsaid()),
                    _ => Argument::Type(Type::Unknown),
                })
            })
            .collect()
    }
}

/// Infers candidate generic parameters from `requested`, a type the request
/// asks for in the place the candidate declares `pattern`.
fn infer_requested(
    pattern: &Type,
    requested: &Type,
    generics: &[GenericParameter],
    open: &[Location],
    found: &mut [Option<Argument>],
) {
    // TYPE-8, GEN-6: a public `any` is a wildcard contract, not a type to
    // bind a candidate's generic parameter to.
    let requested = wild_any_as_unknown(requested);
    if is_open_public_param(&requested, open) {
        return;
    }
    infer(pattern, &requested, generics, found);
    // GEN-6: a candidate may take a required T for a nullable T?, and give
    // one for a declared `T?` or `result<T, error>`.
    let inner = match (&requested, pattern) {
        (_, Type::Nullable(_)) | (Type::Result { .. }, Type::Result { .. }) => return,
        (Type::Nullable(inner), _) | (Type::Result { value: inner, .. }, _) => inner,
        _ => return,
    };
    if !is_open_public_param(inner, open) {
        infer(pattern, inner, generics, found);
    }
}

/// GEN-39c.1: match the fully supplied public signature with one
/// application of the selector's struct, or with the key as it is declared
/// where its type chooses nothing (GEN-40). The ordinary GEN-6 binder also
/// checks result-only arguments and options shared by name.
pub(super) fn dispatch_arguments(
    typer: &mut Typer<'_>,
    implementation: Implementation<'_>,
    target: (usize, usize),
    call: &crate::DispatchTarget,
    selector: Option<(usize, &Type)>,
) -> Option<crate::DispatchTarget> {
    let ((candidate, signature), (dispatch, public)) = implementation;
    let arguments: Vec<_> = public
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(&call.generics)
        .collect();
    let mut request = Requested::new(typer, (dispatch, public), &arguments, dispatch.at).ok()?;
    if !call.type_packs.is_empty()
        && !project_requested(&mut request, public, &call.type_packs, &call.generics)
    {
        return None;
    }
    if let Some((slot, applied)) = selector {
        request.parameters[slot] = Type::Atomic(Box::new(applied.clone()));
    }
    let CandidateBinding::Concrete(bound) =
        bind_candidate_generics(typer, implementation, &request, &call.type_packs)?
    else {
        return None;
    };
    if bound.failed.is_some() {
        return None;
    }
    if selector.is_none() && !takes_key(public, signature, &request, &bound) {
        return None;
    }
    // GEN-39b.7: each law the candidate asks for is already guaranteed
    // by the declaration. It cannot depend on the particular callback.
    if let Some(condition) = candidate.requirement(typer.env.program) {
        let laws = super::law_calls::wanted(&condition)
            .into_iter()
            .filter_map(|(call, wanted)| {
                typer
                    .law_answer(target, signature, &call, &|_, _, _| Some(wanted))
                    .map(|answer| (call.site(), answer))
            })
            .collect::<Vec<_>>();
        if !matches!(
            typer.requires_told_with_options(
                target,
                (&bound.generics, &bound.type_packs),
                (&laws, &[]),
                &[],
                None,
                None,
            ),
            Some((_, Some(true), _))
        ) {
            return None;
        }
    }
    Some(crate::DispatchTarget {
        declaration: target,
        generics: bound.generics,
        type_packs: bound.type_packs,
        requirements: Vec::new(),
    })
}

/// GEN-40: whether the candidate's key is the very type that the mesh has
/// for it here. A parent of its struct is another key, which GEN-6 admits.
fn takes_key(
    public: &Signature,
    candidate: &Signature,
    request: &Requested<'_>,
    bound: &Bound,
) -> bool {
    let own = || {
        let (slot, _) = public.positional_parameters().next()?;
        let given = public.candidate_parameters(candidate).nth(slot)??;
        let map: Vec<_> = candidate
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(&bound.generics)
            .collect();
        let key = PackTypes::new(&candidate.generics, &bound.type_packs)
            .project(&candidate.parameters[given].ty, &map)
            .ok()?;
        Some(known_same(&key, &request.parameters[slot]) != Some(false))
    };
    own().unwrap_or(false)
}

/// Apply the public pack bindings before comparing candidate signatures.
fn project_requested(
    request: &mut Requested<'_>,
    public: &Signature,
    supplied: &[hir::TypePackArgument],
    generics: &[Argument],
) -> bool {
    let packs = PackTypes::new(&public.generics, supplied);
    let map: Vec<_> = public
        .generics
        .iter()
        .map(|generic| generic.at)
        .zip(generics)
        .collect();
    let mut project = || -> Option<()> {
        for (ty, parameter) in request.parameters.iter_mut().zip(&public.parameters) {
            *ty = if let Some(slot) = parameter.type_pack(&public.generics) {
                let pack = supplied.iter().find(|p| p.parameter == slot)?;
                Type::Tuple(pack.types.clone())
            } else {
                packs.project(&parameter.ty, &map).ok()?
            };
        }
        if let Some(result) = &public.result {
            request.result = Some(packs.project(result, &map).ok()?);
        }
        Some(())
    };
    project().is_some()
}

// GEN-10, GEN-17: retain the keys of a direct or reflected pack when
// its candidate gives it another name or generic position. A tuple
// pattern instead captures the entries between its fixed elements.
fn candidate_packs(
    program: &Program,
    public: &Signature,
    candidate: &Signature,
    supplied: &[hir::TypePackArgument],
    found: &mut [Option<Argument>],
) -> Option<Vec<hir::TypePackArgument>> {
    let mut packs = super::unification::tuple_pack_bindings(&candidate.generics, found, &[]);
    let slot = |signature: &Signature, index: usize| {
        let parameter = &signature.parameters[index];
        if let Type::Function(function) = &parameter.ty {
            let at = function.named_pack.as_ref()?.at;
            signature.generics.iter().position(|p| p.at == at)
        } else {
            parameter.type_pack(&signature.generics)
        }
    };
    for (i, j) in public.candidate_parameters(candidate).enumerate() {
        let (Some(from), Some(to)) = (slot(public, i), slot(candidate, j?)) else {
            continue;
        };
        let mut given = supplied.iter().find(|pack| pack.parameter == from)?.clone();
        given.parameter = to;
        if let Some(previous) = packs.iter_mut().find(|pack| pack.parameter == to) {
            if previous.types != given.types {
                return None;
            }
            *previous = given;
        } else {
            packs.push(given);
        }
        found[to] = Some(Argument::Type(Type::Unknown));
    }
    // GEN-10c: selector captures need the same cardinality check as a
    // tuple at a direct call. An incompatible width drops this candidate.
    for pack in &packs {
        if !super::unification::tuple_pack_fits(
            pack,
            &candidate.generics[pack.parameter],
            &[],
            program,
        ) {
            return None;
        }
    }
    packs.sort_by_key(|p| p.parameter);
    Some(packs)
}

/// GEN-6a/b: pair each requested input with its candidate slot. A
/// homogeneous pack repeats one pattern for every supplied entry, both
/// when inferring a variable and when verifying the resulting binding.
fn candidate_pairs<'a>(
    kind: DeclarationKind,
    public: &Signature,
    candidate: &Signature,
    request: &'a Requested<'_>,
) -> Option<Vec<(&'a Type, usize)>> {
    let mut pairs = Vec::new();
    let mut dispatch_slots = public.candidate_parameters(candidate);
    for (index, parameter) in public.parameters.iter().enumerate() {
        let requested = &request.parameters[index];
        let slot = if kind.chooses_per_program() {
            dispatch_slots.next()??
        } else {
            candidate
                .parameters
                .iter()
                .position(|given| given.name == parameter.name)
                .or_else(|| (index < candidate.parameters.len()).then_some(index))?
        };
        let given = &candidate.parameters[slot];
        // GEN-8b: named pack entries come from operands, so a request
        // cannot compare their types before the keys are known.
        if !kind.chooses_per_program()
            && parameter.pack == Some(crate::types::Pack::Named)
            && given.pack == parameter.pack
            && parameter
                .type_pack(&public.generics)
                .is_some_and(|index| request.open.contains(&public.generics[index].at))
        {
            continue;
        }
        if parameter.pack == Some(crate::types::Pack::Positional)
            && parameter.type_pack(&public.generics).is_some()
            && given.type_pack(&candidate.generics).is_none()
        {
            let Type::Tuple(entries) = requested else {
                if kind.chooses_per_program() {
                    return None;
                }
                pairs.push((requested, slot));
                continue;
            };
            if kind.chooses_per_program() {
                let repeated = super::candidates::homogeneous_candidate_pack(
                    public, candidate, parameter, given,
                )?;
                if entries.len() != repeated.count {
                    return None;
                }
            } else {
                let (minimum, maximum) = given.pack_bounds;
                let count = entries.len() as u64;
                if given.pack != Some(crate::types::Pack::Positional)
                    || count < minimum
                    || maximum.is_some_and(|max| count > max)
                {
                    return None;
                }
            }
            // GEN-8b: a retained entry counts toward the bounds but cannot
            // bind or contradict the element type of a homogeneous pack.
            pairs.extend(
                entries
                    .iter()
                    .filter(|entry| !entry.is_untold())
                    .map(|entry| (entry, slot)),
            );
            continue;
        }
        pairs.push((requested, slot));
    }
    Some(pairs)
}

/// GEN-6, GEN-8: start with the generic arguments shared with the operator.
fn shared_arguments(
    program: &Program,
    cand_sig: &Signature,
    (operator, public): (&Declaration, &Signature),
    request: &Requested<'_>,
) -> Vec<Option<Argument>> {
    let mut found: Vec<Option<Argument>> = vec![None; cand_sig.generics.len()];

    for (slot, generic) in found.iter_mut().zip(&cand_sig.generics) {
        if matches!(generic.kind, GenericKind::Value(_)) {
            // GEN-40: the key and result bind their own sizes, even
            // when the implementation swaps two public names. Only
            // independent options are shared by name (GEN-39b).
            if operator.kind == DeclarationKind::Mesh
                && cand_sig
                    .parameters
                    .iter()
                    .map(|parameter| &parameter.ty)
                    .chain(&cand_sig.result)
                    .any(|ty| super::unification::value_position(ty, generic.at))
            {
                continue;
            }
            let theirs = (public.generics.iter().zip(&request.found)).find(|(theirs, _)| {
                theirs.name == generic.name && matches!(theirs.kind, GenericKind::Value(_))
            });
            *slot = theirs.and_then(|(_, given)| given.clone());
        }
    }
    bind_written_types(
        program,
        cand_sig,
        (operator, public),
        &request.found,
        &mut found,
    );
    found
}

/// GEN-2d, GEN-6g: retain the first default failure with the trial
/// arguments until the candidate's requirements have been checked.
fn judge_candidate_defaults(
    typer: &Typer<'_>,
    implementation: Implementation<'_>,
    request: &Requested<'_>,
    found: &[Option<Argument>],
    defaulted: &[usize],
    completed: &[Argument],
    mut public_defaults: Vec<usize>,
) -> (Vec<Argument>, Option<Diagnostic>) {
    let ((candidate, cand_sig), (operator, public)) = implementation;
    // GEN-6g: a shared option inherits the operator's default only if
    // the candidate has none. A rejected operator can leave its slot empty.
    let mut failed = None;
    for (index, generic) in cand_sig.generics.iter().enumerate() {
        if request.retains(&generic.name)
            || (found[index].is_some() && !defaulted.contains(&index))
            || !matches!(generic.kind, GenericKind::Value(_))
        {
            continue;
        }
        let Some((inherited, _)) = typer.candidate_default_source(implementation, generic) else {
            continue;
        };
        if let Some(slot) = inherited {
            public_defaults.push(slot);
        } else if let Some(report) =
            typer.default_operator_report(request.at, candidate, &cand_sig.generics, index, found)
        {
            failed = Some(report);
            break;
        }
    }
    if failed.is_none() && !public_defaults.is_empty() {
        let given: Vec<_> = completed.iter().cloned().map(Some).collect();
        failed = public_defaults.into_iter().find_map(|slot| {
            public_default_error(typer, request.at, (operator, public), slot, &given)
        });
    }
    let generics = super::requirements::trial_arguments(&cand_sig.generics, found);
    // GEN-2d, GEN-8b: even with an open pack a fixed argument can decide
    // a required default. Keep its failure until both requirements have
    // had a chance to exclude this candidate.
    let named = (operator.name.as_str(), candidate.at);
    let required = |name: &str| {
        if request.retains(name) {
            Read::No
        } else {
            Read::Yes
        }
    };
    let failed = failed.or_else(|| {
        let judged = typer.judged_defaults(implementation, (&generics, defaulted), &|| {
            completed.to_vec()
        });
        TakenDefault::new(judged, named, &required)
            .required_failure()
            .map(|failure| failure.report(request.at))
    });
    (generics, failed)
}

/// Bind candidate generics from requested types and named values (GEN-6, GEN-8).
/// A signature mismatch rejects the candidate. An open binding can still
/// match the signature, and a failed default leaves its value unknown.
fn bind_candidate_generics(
    typer: &Typer<'_>,
    implementation: Implementation<'_>,
    request: &Requested<'_>,
    supplied: &[hir::TypePackArgument],
) -> Option<CandidateBinding> {
    let ((_, cand_sig), (operator, public)) = implementation;
    let open = request.open.as_slice();
    let mut found = shared_arguments(typer.env.program, cand_sig, (operator, public), request);

    // 2. GEN-5: match the requested output before the inputs. What it
    // leaves open is the inputs' to say, and so is whether a candidate that
    // gives a `U` for a declared `T?` has the `T` or the `T?` for it (GEN-2).
    // GEN-6: match a nullable success against the payload. Otherwise
    // unification strips the candidate's nullable and binds its inner
    // parameter to the entire fallible result.
    // GEN-5 A4, GEN-6d.2: only an open result parameter can still
    // stand for no result when the operator declares an output.
    if cand_sig.result.is_none()
        && let Some(requested) = &request.result
        && !is_open_public_param(requested, open)
    {
        return None;
    }
    let result =
        cand_sig
            .result
            .as_ref()
            .zip(request.result.as_ref())
            .map(|(pattern, requested)| match (pattern, requested) {
                (Type::Nullable(_), Type::Result { value, .. }) => (pattern, value.as_ref()),
                _ => (pattern, requested),
            });
    if let Some((cand_res, req_res)) = result
        // Only a bare parameter could bind the wrapper itself. A structured
        // pattern already selects the payload (GEN-6).
        && !(matches!(cand_res, Type::Parameter { .. })
            && matches!(req_res, Type::Nullable(_) | Type::Result { .. }))
    {
        infer_requested(cand_res, req_res, &cand_sig.generics, open, &mut found);
        for slot in &mut found {
            slot.take_if(|argument| mentions_any(argument, open));
        }
    }

    // 3. Infer candidate generic parameters from matching public parameters.
    let pairs = candidate_pairs(operator.kind, public, cand_sig, request)?;
    for &(requested, cand_index) in &pairs {
        let pattern = &cand_sig.parameters[cand_index].ty;
        infer_requested(pattern, requested, &cand_sig.generics, open, &mut found);
    }
    if let Some((cand_res, req_res)) = result {
        infer_requested(cand_res, req_res, &cand_sig.generics, open, &mut found);
    }

    // 4. GEN-2d: last of all the defaults: the candidate's, or the operator's where it writes none (GEN-6g), each
    // worked out from what the parameters before it take. A value inferred
    // as the operator's open parameter is not resolved.
    for (slot, generic) in found.iter_mut().zip(&cand_sig.generics) {
        if matches!(generic.kind, GenericKind::Value(_)) && !request.retains(&generic.name) {
            slot.take_if(|argument| mentions_any(argument, open));
        }
    }
    let type_packs = if operator.kind.chooses_per_program() || !supplied.is_empty() {
        candidate_packs(typer.env.program, public, cand_sig, supplied, &mut found)?
    } else {
        Vec::new()
    };
    let mut public_defaults = Vec::new();
    let (completed, defaulted, asked) = complete_candidate(
        typer,
        implementation,
        request,
        &mut found,
        &mut public_defaults,
    );
    // Verify that the bound candidate signature matches the requested types,
    // checking parameters and results in their respective directions.
    let own = cand_sig.generics.iter().map(|generic| generic.at);
    let cand_map: Vec<(Location, &Argument)> = own
        .zip(&found)
        .filter_map(|(at, value)| Some((at, value.as_ref()?)))
        .collect();
    let packs = PackTypes::new(&cand_sig.generics, &type_packs);
    let project = |ty: &Type| {
        if type_packs.is_empty() {
            Some(substitute_within(ty, &cand_map))
        } else {
            packs.project(ty, &cand_map).ok()
        }
    };
    for &(requested, cand_index) in &pairs {
        let parameter = &cand_sig.parameters[cand_index];
        let mut cand_ty = project(&parameter.ty)?;
        if let Some(index) = parameter.type_pack(&cand_sig.generics)
            && let Some(pack) = type_packs.iter().find(|p| p.parameter == index)
        {
            cand_ty = Type::Tuple(pack.types.clone());
        }
        if let (Type::Function(given), Type::Function(expected)) = (&mut cand_ty, requested)
            && given.named_pack.is_some()
            && !type_packs.is_empty()
        {
            // GEN-39b already checked the reflected width.
            given.named_pack.clone_from(&expected.named_pack);
        }
        if !matches_requested_parameter(typer, &cand_ty, requested, open) {
            return None;
        }
    }
    if let Some((cand_res, req_res)) = result {
        let cand_res_ty = project(cand_res)?;
        if !matches_requested_result(&cand_res_ty, req_res, open) {
            return None;
        }
    }

    let (generics, failed) = judge_candidate_defaults(
        typer,
        implementation,
        request,
        &found,
        &defaulted,
        &completed,
        public_defaults,
    );
    if failed.is_none()
        && !generics.iter().enumerate().all(|(index, argument)| {
            type_packs.iter().any(|p| p.parameter == index)
                || is_concrete_argument(argument) && !mentions_any(argument, open)
        })
    {
        return Some(CandidateBinding::Open(generics, type_packs));
    }

    Some(CandidateBinding::Concrete(Box::new(Bound {
        type_packs,
        generics,
        asked,
        public: completed,
        failed,
    })))
}

/// GEN-2d, GEN-3c: finish the public and candidate bindings together,
/// retaining the candidate defaults that admission still needs to judge, and
/// what the request and those defaults give the candidate without the rest.
fn complete_candidate(
    typer: &Typer<'_>,
    implementation: Implementation<'_>,
    request: &Requested<'_>,
    found: &mut [Option<Argument>],
    public_defaults: &mut Vec<usize>,
) -> (Vec<Argument>, Vec<usize>, Vec<Option<Argument>>) {
    let ((_, cand_sig), (_, public)) = implementation;
    let mut asked = found.to_vec();
    // GEN-2d, GEN-3c: a candidate binding can unlock a public equality
    // and conversely. Each exchange fills at least one empty candidate slot.
    let mut defaulted = Vec::new();
    let completed = loop {
        defaulted.extend(fill_defaults(typer, implementation, request, found));
        let completed = request.public_arguments(typer, implementation, found, public_defaults);
        let mut copied_public = false;
        for (slot, generic) in found.iter_mut().zip(&cand_sig.generics) {
            if slot.is_none()
                && matches!(generic.kind, GenericKind::Value(_))
                && !request.retains(&generic.name)
            {
                // GEN-2d: the operator's `requires` may bind it from a default.
                if let Some(given) = (public.generics.iter().zip(&completed))
                    .find(|(theirs, given)| {
                        theirs.name == generic.name && is_concrete_argument(given)
                    })
                    .map(|(_, given)| given.clone())
                {
                    *slot = Some(given);
                    copied_public = true;
                }
            }
        }
        if !copied_public {
            break completed;
        }
    };
    defaulted.sort_unstable();
    for &index in &defaulted {
        asked[index].clone_from(&found[index]);
    }
    (completed, defaulted, asked)
}

/// Gives each generic value parameter of the candidate that nothing has
/// resolved the default it takes, and tells which those are. One that fails
/// is of no known value, and one that is not of the type the parameter has
/// here is not taken (GEN-13).
fn fill_defaults(
    typer: &Typer<'_>,
    implementation: Implementation<'_>,
    request: &Requested<'_>,
    found: &mut [Option<Argument>],
) -> Vec<usize> {
    let ((candidate, cand_sig), _) = implementation;
    let retained_cand: Vec<Location> = cand_sig
        .generics
        .iter()
        .filter(|generic| request.retains(&generic.name))
        .map(|generic| generic.at)
        .collect();
    typer.bind_unheld(candidate, &cand_sig.generics, (&[], &retained_cand), found);
    let own: Vec<Location> = cand_sig.generics.iter().map(|generic| generic.at).collect();
    let read_candidate_default = |generic: &GenericParameter, found: &[Option<Argument>]| {
        let GenericKind::Value(declared) = &generic.kind else {
            return None;
        };
        if request.retains(&generic.name) {
            return None;
        }
        let default = typer.candidate_default(implementation, generic)?;
        if crate::laws::predicate(default.body(), default.used).is_some() {
            return None;
        }
        let asked = || request.public_arguments(typer, implementation, found, &mut Vec::new());
        // LEX-12: one that gives no constant is of no type to judge.
        if let Some(read) = typer.candidate_default_constant(implementation, generic, found, &asked)
            && read.fault(&own, found, (typer.env.program, &typer.constants))
                == Some(NoDefault::LeftOut)
        {
            return Some((read.constant, true, read.writer));
        }
        let expected = generic_value_place(declared, &own, found);
        let given = known_arguments(&cand_sig.generics, found, None);
        let scope = (cand_sig.generics.as_slice(), given.as_slice());
        if !matches!(
            typer.unfit_default(&default, &expected, declared, scope),
            Some(Ok(_) | Err(Misfit::Repeats(_)))
        ) {
            return None;
        }
        let read = typer.candidate_default_constant(implementation, generic, found, &asked)?;
        let known = (typer.env.program, &typer.constants);
        let fails = read.fails(&own, found, known);
        Some((read.constant, fails, read.writer))
    };
    typer.settle_candidate_omitted(
        candidate,
        &cand_sig.generics,
        (&[], &retained_cand),
        &own,
        &read_candidate_default,
        found,
    )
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
            widths,
            name,
            module,
            declaration,
            arguments,
            kind,
        } => Type::Named {
            widths: widths.clone(),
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
    if matches_request_wildcard(cand_ty, req_ty, open_public) {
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
    if let Some((c_elem, r_elem)) = fixed_list_elements_for_unsized(cand_ty, req_ty) {
        return types_match_exact(c_elem, r_elem, open_public);
    }
    // TYPE-3, GEN-5: a concrete struct operand, or an atomic of one, fits an
    // inherited abstract parent parameter, matching `Typer::admits` /
    // `Typer::inherits`.
    let (child, parent) = match (req_ty, cand_ty) {
        (Type::Atomic(child), Type::Atomic(parent)) => (&**child, &**parent),
        _ => (req_ty, cand_ty),
    };
    if matches!(parent, Type::Named { .. })
        && matches!(child, Type::Named { .. })
        && !mentions_open_type(child, open_public)
        && typer.inherits(child, parent)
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
    if matches_request_wildcard(cand_ty, req_ty, open_public) {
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
    if let Some((r_elem, c_elem)) = fixed_list_elements_for_unsized(req_ty, cand_ty) {
        return types_match_exact(c_elem, r_elem, open_public);
    }
    types_match_exact(cand_ty, req_ty, open_public)
}

// At the request level, either side can be `any`. Only the requested side
// can act as a wildcard in structural matching.
fn matches_request_wildcard(cand_ty: &Type, req_ty: &Type, open_public: &[Location]) -> bool {
    is_open_public_param(req_ty, open_public)
        || *req_ty == Type::Scalar(Scalar::Any)
        || *cand_ty == Type::Scalar(Scalar::Any)
}

// TYPE-10: return the destination and source elements for the caller to compare.
fn fixed_list_elements_for_unsized<'a>(
    destination: &'a Type,
    source: &'a Type,
) -> Option<(&'a Type, &'a Type)> {
    match (destination, source) {
        (
            Type::List {
                element: destination_element,
                size: None,
            },
            Type::List {
                element: source_element,
                size: Some(source_size),
            },
        ) if !matches!(source_size.value, ConstantValue::Unbounded) => {
            Some((destination_element, source_element))
        }
        _ => None,
    }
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
                widths: c_widths,
                ..
            },
            Type::Named {
                module: r_mod,
                declaration: r_decl,
                arguments: r_args,
                widths: r_widths,
                ..
            },
        ) => {
            c_mod == r_mod
                && c_decl == r_decl
                && c_widths == r_widths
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

/// GEN-3d, GEN-16b, GEN-16d: a graph's repeat compares the resolved
/// operand and result. A value-only lookup is a different requirement.
#[test]
fn instantiated_repeat_uses_resolved_types_and_phase() {
    use hgl_source::{SourceMap, Span};

    let mut sources = SourceMap::new();
    let at = Location::new(sources.add("m.hgl", "T").unwrap(), Span::new(0, 1));
    let operator = OperatorRef {
        module: 0,
        declaration: 0,
    };
    let projected = Type::StripNull(Box::new(Type::Parameter {
        at,
        name: "T".into(),
    }));
    let public = Signature {
        generics: vec![GenericParameter {
            name: "T".into(),
            at,
            kind: GenericKind::Type,
            inferred_list_size: false,
            stated_types: None,
            result_only: false,
            keyed_by_name: false,
        }],
        parameters: vec![crate::types::Parameter {
            name: "x".into(),
            at,
            configuration: false,
            constant: false,
            var: false,
            reference: false,
            ty: projected.clone(),
            pack: None,
            pack_bounds: (0, None),
            has_default: false,
        }],
        result: Some(projected),
        reference: false,
    };
    let ty = Type::Scalar(Scalar::I64);
    let args = [Argument::Type(Type::Nullable(Box::new(ty.clone())))];
    let graph = candidate_test(operator, &public, &args, at, (0, 1), true);
    let mut repeat = graph.clone();
    repeat.operands = vec![ty.clone()];
    repeat.result = Some(ty);
    repeat.asking.temporal = true;
    assert!(graph.same_requirement(&repeat));
    let value = candidate_test(operator, &public, &args, at, (0, 1), false);
    assert!(!value.same_requirement(&repeat));
}
