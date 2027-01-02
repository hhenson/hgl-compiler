//! Checks the signatures of callables against rules that need their
//! types read: what `read` made of each generic parameter, and what
//! `declared` made of each enum.
//!
//! * a generic value parameter's default is of the parameter's type
//!   (GEN-13, GEN-2);
//! * an option's name is one kind across the candidates of an operator
//!   (GEN-6);
//! * a native implementation matches a declaration of its name and
//!   role once the parameter and result types are read (NATIVE-2);
//! * a `var` parameter is one of a value function or a value candidate
//!   (FN-15), and a `ref` mark one of a node (FN-16);
//! * a named operator requirement is supplied types, not a value or a
//!   set (GEN-16).
//!
//! It also reads each `requires` clause into a typed tree, in `requires`
//! (GEN-3).

use std::collections::HashMap;

use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_source::FileId;

use crate::TestCandidateScope;
use crate::body::terms::{Head, Hook, NameKey, Predicate, Primitive};
use crate::body::walk::{extras, own, references, written};
use crate::body::{
    BodyStore, OriginId, OwnerBody, OwnerId, Slot, Term, TokenSite, Use, WrittenForm,
};
use crate::constant::{Constants, Fault, Refused, Scope};
use crate::declared::names_parameter;
use crate::program::{Binding, DeclarationKind, LocalKind, Phase, Program, Role};
use crate::types::{Detail, GenericKind, NamedKind, Pack, Type};
use crate::{codes, error};

mod native;
pub(crate) use native::Relation;
mod requires;
pub(crate) use requires::read_requires;

/// RUN-3: the `run.position` report itself, at the word of a `run`
/// (`run` true) or an `eval`, shared by signature checks and body typing.
pub(crate) fn report_run_position(word: Location, run: bool, diagnostics: &mut Diagnostics) {
    let mode = if run { "run" } else { "eval" };
    diagnostics.emit(error(
        Category::Phase,
        codes::RUN_POSITION,
        word,
        format!("`{mode}` belongs among a test's or an application's own statements"),
        "RUN-3",
    ));
}

/// Checks constants and generic defaults before checking requirements (GEN-13).
pub(crate) fn check_defaults(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    constant_failures(program, store, diagnostics);
    generic_defaults(program, store, diagnostics);
}

/// Checks operator options (GEN-6), packs (FN-8) and configuration shapes.
pub(crate) fn check_shapes(program: &Program, diagnostics: &mut Diagnostics) {
    option_kinds(program, diagnostics);
    pack_declarations(program, diagnostics);
    configuration_shapes(program, diagnostics);
    comparison_order_statements(program, diagnostics);
}

/// Checks parameter modes (FN-15, FN-16) and native signatures (NATIVE-2).
pub(crate) fn check_parameters(
    program: &Program,
    store: &BodyStore,
    read_relation: native::ReadRelation,
    diagnostics: &mut Diagnostics,
) {
    var_parameters(program, store, diagnostics);
    ref_marks(program, store, diagnostics);
    native::check(program, store, read_relation, diagnostics);
}

/// GEN-45 and GEN-46: check the declaration metadata before typing calls.
fn comparison_order_statements(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (declaration, detail) in module.declarations.iter().zip(&module.details) {
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = program.body_tree.owner(owner);
            let Some(first) = body.declaration.order_statements.first() else {
                continue;
            };
            let report = |word: &TokenSite, message: &str| {
                error(
                    Category::FunctionKind,
                    codes::PARAMETER_CONFIGURATION,
                    Location::new(declaration.at.file, word.span),
                    message.to_owned(),
                    "GEN-45, GEN-46",
                )
            };
            if declaration.name != "compare_"
                || !matches!(
                    declaration.kind,
                    DeclarationKind::Implementation(..)
                        | DeclarationKind::NativeCandidate(..)
                        | DeclarationKind::NativeCandidateImplementation(..)
                )
            {
                diagnostics.emit(report(
                    first,
                    "`ordered` belongs to a candidate of `compare_`",
                ));
                continue;
            }
            for repeated in body.declaration.order_statements.iter().skip(1) {
                diagnostics.emit(report(
                    repeated,
                    "this candidate already has an `ordered` entry",
                ));
            }
            let Detail::Callable(signature) = detail else {
                continue;
            };
            // A native implementation matches the declaration's settings.
            // NATIVE-2 does not require repeating defaults.
            if matches!(
                declaration.kind,
                DeclarationKind::NativeCandidateImplementation(_)
            ) {
                continue;
            }
            let conditions = [Slot::Requires, Slot::OrderCondition]
                .into_iter()
                .filter_map(|slot| body.root(slot));
            let reads: Vec<_> = written(body, conditions)
                .iter()
                .filter_map(|node| {
                    match program.binding_of(
                        owner,
                        Use {
                            term: node.term,
                            at: node.site,
                        },
                    ) {
                        Some(Binding::Local { at, .. }) => Some(*at),
                        _ => None,
                    }
                })
                .collect();
            let public_operands = declaration
                .kind
                .candidate()
                .and_then(|(_, operator)| operator)
                .and_then(|operator| {
                    let Detail::Callable(public) =
                        &program.modules[operator.module].details[operator.declaration]
                    else {
                        return None;
                    };
                    Some(
                        public
                            .candidate_parameters(signature)
                            .zip(&public.parameters)
                            .filter_map(|(slot, parameter)| {
                                (!parameter.configuration).then_some(slot).flatten()
                            })
                            .collect::<Vec<_>>(),
                    )
                });
            let invalid_parameter =
                signature
                    .parameters
                    .iter()
                    .enumerate()
                    .any(|(slot, parameter)| {
                        let option = parameter.configuration
                            || public_operands
                                .as_ref()
                                .is_some_and(|operands| !operands.contains(&slot));
                        option && (!parameter.has_default || reads.contains(&parameter.at))
                    });
            let invalid_generic = signature.generics.iter().any(|generic| {
                matches!(generic.kind, GenericKind::Value(_))
                    && !public_operands.iter().flatten().any(|&slot| {
                        crate::declared::mentions(&signature.parameters[slot].ty, &[generic.at])
                    })
                    && (reads.contains(&generic.at)
                        || !body.declaration.generics.iter().any(|binder| {
                            binder.default.is_some()
                                && binder
                                    .parameter_name()
                                    .is_some_and(|name| name.span == generic.at.span)
                        }))
            });
            if invalid_parameter || invalid_generic {
                diagnostics.emit(report(first, "a comparison with `ordered` needs defaults for every option, and its conditions cannot read them"));
            }
        }
    }
}

/// The parameters a callable writes, as `read` reads them: its
/// configuration parameters and then its own, in written order (FN-18).
fn written_parameters(body: &OwnerBody) -> impl Iterator<Item = &crate::body::terms::Binder> {
    body.declaration
        .configuration
        .iter()
        .chain(&body.declaration.parameters)
}

/// Each parameter of `signature` with the binder that writes it in
/// `file`, matched by where the name stands: a binder the parser
/// recovered without a name is in the source and in no signature
/// (ERR-9), so the two lists are not in step.
fn parameters_as_written<'a>(
    signature: &'a crate::Signature,
    body: &'a OwnerBody,
    file: FileId,
) -> impl Iterator<Item = (&'a crate::Parameter, &'a crate::body::terms::Binder)> {
    let mut written = written_parameters(body);
    signature.parameters.iter().filter_map(move |parameter| {
        let binder = written.find(|binder| {
            binder
                .parameter_name()
                .is_some_and(|name| Location::new(file, name.span) == parameter.at)
        })?;
        Some((parameter, binder))
    })
}

/// The first `ref` written directly in the node of origin `at` (FN-16).
fn ref_mark(body: &OwnerBody, at: OriginId) -> Option<&TokenSite> {
    body.origin(at)
        .tokens
        .iter()
        .map(|(_, token)| token)
        .find(|token| token.is_ref())
}

/// FN-8 permits one pack of each kind. GEN-6 requires an operator's
/// pack slot to stay a pack in each candidate, even for one argument.
fn pack_declarations(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (declaration, detail) in module.declarations.iter().zip(&module.details) {
            let Detail::Callable(signature) = detail else {
                continue;
            };
            let (mut positional, mut named) = (None, None);
            for parameter in &signature.parameters {
                let dependent = module.dependent_packs.contains_key(&parameter.at);
                let (first, kind) = match parameter.pack {
                    Some(Pack::Positional) => (positional, "positional"),
                    Some(Pack::Named) if dependent && positional.is_some() => {
                        (positional, "positional")
                    }
                    Some(Pack::Named) => (named, "named"),
                    None => continue,
                };
                if let Some(at) = first {
                    diagnostics.emit(
                        error(
                            Category::Type,
                            codes::PACK_DUPLICATE,
                            parameter.at,
                            format!("`{}` is a second {kind} pack", parameter.name),
                            "FN-8",
                        )
                        .with_related(at, "the first pack of this kind"),
                    );
                } else if let Some(index) = parameter.type_pack(&signature.generics)
                    && !signature.parameters.iter().any(|parameter| {
                        matches!(&parameter.ty, Type::Function(template)
                        if template.named_pack.as_ref().is_some_and(|pack| {
                            pack.at == signature.generics[index].at
                        }))
                    })
                    && let Some(earlier) = signature.parameters.iter().find(|earlier| {
                        Some(earlier.at) == positional.or(named)
                            && earlier.type_pack(&signature.generics) == Some(index)
                    })
                {
                    // GEN-1, FN-8: a reflected callback relates both captures
                    // to one sequence. Without it the two captures would
                    // independently bind the same generic.
                    diagnostics.emit(
                        crate::local_error(
                            Category::Type,
                            codes::local::PACK_SHARED_CAPTURE,
                            parameter.at,
                            format!(
                                "type pack `{}` captures both positional and named arguments",
                                signature.generics[index].name
                            ),
                            "GEN-1",
                        )
                        .with_related(earlier.at, "the first capturing parameter"),
                    );
                }
                if parameter.pack == Some(Pack::Positional) || dependent {
                    positional.get_or_insert(parameter.at);
                }
                if parameter.pack == Some(Pack::Named) {
                    named.get_or_insert(parameter.at);
                }
            }

            let Some((_, Some(operator))) = declaration.kind.candidate() else {
                continue;
            };
            let owner = &program.modules[operator.module];
            let Some(Detail::Callable(public)) = owner.details.get(operator.declaration) else {
                continue;
            };
            for (parameter, index) in public
                .parameters
                .iter()
                .zip(public.candidate_parameters(signature))
            {
                let Some(index) = index.filter(|_| parameter.pack.is_some()) else {
                    continue;
                };
                let candidate = &signature.parameters[index];
                if candidate.pack.is_none() {
                    // GEN-22: fixed parameter where the operator declares a pack.
                    diagnostics.emit(
                        error(
                            Category::Operator,
                            codes::IMPL_PACK,
                            candidate.at,
                            format!(
                                "`{}` is a fixed parameter where the operator declares a pack",
                                candidate.name
                            ),
                            "GEN-6",
                        )
                        .with_related(parameter.at, "the operator's pack"),
                    );
                }
            }
        }
    }
}

/// FN-16: "A node (FN-2, NATIVE-3) may mark a temporal parameter `ref`,
/// `ref low: f64`, and its result, `-> ref f64` ... A value function, a
/// graph, and an operator mark none, and a mark there rejects: an
/// operator gives the parameters every candidate takes, and a candidate
/// that is a node marks its own ... Proposed: ... a mark on what is no
/// node with `ref.position`." Each mark is reported at its `ref`.
///
/// A native temporal declaration, which has no body, is a node or a
/// graph by the implementation that completes it (NATIVE-3: "`{}`
/// denotes a graph; `{ when; }` denotes a node"), and takes the mark.
fn ref_marks(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (index, declaration) in module.declarations.iter().enumerate() {
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = store.owner(owner);
            let marks = ref_tokens(body, declaration.kind == DeclarationKind::Dispatch);
            if marks.is_empty() {
                continue;
            }
            let phase = module.phases.get(index).copied().flatten();
            let what = match declaration.kind {
                DeclarationKind::Operator => Some("an operator"),
                DeclarationKind::Function(Role::Value)
                | DeclarationKind::NativeFunction(Role::Value)
                | DeclarationKind::NativeImplementation(Role::Value)
                | DeclarationKind::NativeCandidateImplementation(Role::Value) => {
                    Some("a value function")
                }
                kind if matches!(kind.candidate(), Some((Role::Value, _))) => {
                    Some("a value candidate of an operator")
                }
                DeclarationKind::Function(Role::Temporal)
                | DeclarationKind::Mesh
                | DeclarationKind::Dispatch
                | DeclarationKind::Implementation(Role::Temporal, _) => {
                    (phase == Some(Phase::Graph)).then_some("a graph")
                }
                DeclarationKind::NativeImplementation(Role::Temporal)
                | DeclarationKind::NativeCandidateImplementation(Role::Temporal) => {
                    (!native_node(body)).then_some("a graph")
                }
                _ => None,
            };
            let file = module.files[declaration.file].file;
            let Some(what) = what else {
                signal_marks(module, index, body, file, diagnostics);
                continue;
            };
            for mark in marks {
                diagnostics.emit(
                    error(
                        Category::FunctionKind,
                        codes::REF_POSITION,
                        Location::new(file, mark.span),
                        format!(
                            "`{}` is {what}, and only a node marks a parameter or its result `ref`",
                            declaration.name
                        ),
                        "FN-16",
                    )
                    .with_note(
                        "a node holds `state`, `cache`, `inject`, `start`, `when` or `stop`; \
                         a graph gives a connection to a `ref` parameter as it is",
                    ),
                );
            }
        }
    }
}

/// FN-16: "A `signal` parameter is not marked either, and a mark on one
/// rejects: a signal has no payload to designate (TYPE-12) ...
/// Proposed: ... a mark on what is no node, or on a `signal` parameter,
/// with `ref.position`." TYPE-12: a `signal` input "is not marked `ref`
/// (FN-16)". Each such mark of the declaration at `index` of `module`,
/// one that may take a mark, is reported at its `ref`; a `signal?` that
/// may be left out is a `signal` parameter too.
///
/// "Nor does `ref` stand on a window: a `ref` parameter or a `ref` result
/// whose type is a `rolling_window` rejects ... A mark on a window
/// rejects with `ref.position` too."
fn signal_marks(
    module: &crate::program::Module,
    index: usize,
    body: &OwnerBody,
    file: FileId,
    diagnostics: &mut Diagnostics,
) {
    let Some(Detail::Callable(signature)) = module.details.get(index) else {
        return;
    };
    let window = |ty: &Type| matches!(ty.omission_removed(), Type::RollingWindow { .. });
    let mut marks = Vec::new();
    for (parameter, written) in parameters_as_written(signature, body, file) {
        if !parameter.reference || parameter.configuration {
            continue;
        }
        let message = if *parameter.ty.omission_removed() == Type::Signal {
            (
                format!(
                    "`{}` is a `signal`, which has no payload to designate, and is not marked \
                     `ref`",
                    parameter.name
                ),
                "a `signal` parameter is given a connection as it is, and ticks",
            )
        } else if window(&parameter.ty) {
            (
                format!(
                    "`{}` is a window, which is not marked `ref`",
                    parameter.name
                ),
                "a window parameter is given the window's connection as it is",
            )
        } else {
            continue;
        };
        if let Some(mark) = ref_mark(body, written.at) {
            marks.push((mark, message));
        }
    }
    if signature.reference
        && signature.result.as_ref().is_some_and(window)
        && let Some(mark) = body
            .declaration
            .result_at
            .and_then(|result| ref_mark(body, result))
    {
        marks.push((
            mark,
            (
                "the result is a window, which is not marked `ref`".to_string(),
                "a window result publishes the values that arrive",
            ),
        ));
    }
    for (mark, (message, note)) in marks {
        diagnostics.emit(
            error(
                Category::FunctionKind,
                codes::REF_POSITION,
                Location::new(file, mark.span),
                message,
                "FN-16",
            )
            .with_note(note),
        );
    }
}

/// Each `ref` written before a parameter of a declaration or before its
/// result type, in the order written (FN-16). A configuration
/// parameter's is no parameter's.
fn ref_tokens(body: &OwnerBody, dispatch: bool) -> Vec<&TokenSite> {
    body.declaration
        .parameters
        .iter()
        // GEN-39a reports the selector at its name.
        .skip(usize::from(dispatch))
        .map(|parameter| parameter.at)
        .chain(body.declaration.result_at)
        .filter_map(|at| ref_mark(body, at))
        .collect()
}

/// NATIVE-3: true where a native temporal implementation part is a node,
/// "`{ when; }` denotes a node", and not a graph, "`{}` denotes a
/// graph".
fn native_node(body: &OwnerBody) -> bool {
    crate::forms::native_hooks(body)
        .iter()
        .any(|(kind, _)| *kind == Hook::When)
}

/// FN-15: "A value function, a `const fn` or a native one, may mark a
/// parameter `var` ... So may a value candidate of an operator (GEN-6).
/// Its type is an ordinary value type or `endpoint<T>`, and no
/// capability's (TIME-8), which no place holds (`parameter.var`) ... A
/// temporal `fn` and a temporal candidate declare none (`parameter.var`)
/// ... An operator may mark a parameter `var` ... every candidate then
/// marks it (GEN-6)", which the candidates' contracts check. Each is
/// reported at the `var`. Where an endpoint may stand, `endpoint.position`
/// says (TYPE-12).
fn var_parameters(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (index, declaration) in module.declarations.iter().enumerate() {
            let Some(Detail::Callable(signature)) = module.details.get(index) else {
                continue;
            };
            if !signature.parameters.iter().any(|parameter| parameter.var) {
                continue;
            }
            let file = module.files[declaration.file].file;
            // What the declaration is, where it may declare none.
            let declares_none = match declaration.kind {
                DeclarationKind::Function(Role::Value)
                | DeclarationKind::NativeFunction(Role::Value)
                | DeclarationKind::NativeImplementation(Role::Value)
                | DeclarationKind::NativeCandidateImplementation(Role::Value) => None,
                DeclarationKind::Operator => None,
                kind if matches!(kind.candidate(), Some((Role::Value, _))) => None,
                kind if kind.candidate().is_some() => Some("a temporal candidate of an operator"),
                DeclarationKind::NativeCandidateImplementation(_) => {
                    Some("a temporal candidate of an operator")
                }
                _ => Some("a temporal function"),
            };
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = store.owner(owner);
            for (parameter, written) in parameters_as_written(signature, body, file) {
                if !parameter.var
                    || parameter.configuration
                    || (declaration.kind == DeclarationKind::Dispatch
                        && body.declaration.parameters.first() == Some(written))
                {
                    continue;
                }
                let Some(var) = body
                    .origin(written.at)
                    .tokens
                    .iter()
                    .map(|(_, token)| token)
                    .find(|token| token.is_var())
                else {
                    continue;
                };
                let at = Location::new(file, var.span);
                let mut inner = &parameter.ty;
                while let Type::Nullable(of) = inner {
                    inner = of;
                }
                let no_place = match inner {
                    Type::Named {
                        kind: NamedKind::Native,
                        module: of,
                        ..
                    } if Some(*of) == program.core() => Some("a capability"),
                    _ => None,
                };
                let message = match (declares_none, no_place) {
                    (Some(what), _) => format!(
                        "`{}` is a `var` parameter of {what}: only a `const fn`, a native value function, an operator or a value candidate declares one",
                        parameter.name
                    ),
                    (None, Some(what)) => format!(
                        "`{}` is a `var` parameter of the type of {what}, which no place holds",
                        parameter.name
                    ),
                    (None, None) => continue,
                };
                diagnostics.emit(error(
                    Category::FunctionKind,
                    codes::PARAMETER_VAR,
                    at,
                    message,
                    "FN-15",
                ));
            }
        }
    }
}

/// GEN-13: "An explicit `const N: V` declares a value parameter of
/// ordinary type V", and the default a callable gives it (GEN-2) is a
/// V. A default is read as a value of V (`crate::constant`); one whose
/// type names another generic parameter, `<T, const fallback: T = 2>`,
/// is checked where a call resolves `T`.
///
/// GEN-6: a candidate "states in `requires` the values of a generic
/// value parameter it is for, by comparing it with constants". Each
/// constant a `requires` compares a generic value parameter with is a
/// value of that parameter's type too (EXPR-5): `requires mode == 1` of
/// an enum's `mode` rejects.
/// Reports each module constant whose evaluation fails where the
/// compiler works it out: `const BIG: i64 = 9223372036854775807 + 1`
/// (NUM-2), `const DIV: i64 = 1 // 0` (NUM-12). UNIT-13: "a failure in
/// evaluating it is a required-constant failure (ERR-9)", and ERR-9:
/// "Required constant failures reject where specified". Where it is
/// read, it says nothing more.
fn constant_failures(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    let constants = Constants::default();
    for (index, module) in program.modules.iter().enumerate() {
        for (position, declaration) in module.declarations.iter().enumerate() {
            if declaration.kind != DeclarationKind::Constant {
                continue;
            }
            let file = module.files[declaration.file].file;
            constants.see(TestCandidateScope::of(
                program,
                module,
                declaration.test_only,
            ));
            let scope = Scope {
                program,
                file,
                parameter: &|_| None,
                arguments: &[],
                type_packs: &[],
                present: &[],
                constants: &constants,
            };
            if !crate::constant::fails_to_evaluate(&scope, (index, position)) {
                continue;
            }
            // The expression: the value written after the type.
            let Some(body) = declaration.owner.map(|owner| store.owner(owner)) else {
                continue;
            };
            let Some(expression) = body
                .root(Slot::Value)
                .map(|value| body.origin(own(body, value).at))
                .filter(|value| value.is_written())
            else {
                continue;
            };
            diagnostics.emit(crate::error(
                Category::Type,
                codes::CONSTANT_FAILURE,
                Location::new(file, expression.span),
                format!(
                    "evaluating `{}` fails: an operation in it is out of its type's range, \
                     divides by zero, reads a null or a missing entry, or repeats a member \
                     of a set or a key of a dictionary",
                    declaration.name
                ),
                "UNIT-13",
            ));
        }
    }
}

/// GEN-2d.8: why the default `used`, of a generic value parameter of the type
/// `ty`, is no compile-time constant whatever a call gives. `None` for one that
/// reads a parameter, which is judged at the call (GEN-2d, item 7).
fn no_constant(used: (OwnerId, Use), ty: &Type, scope: &Scope) -> Option<Refused> {
    let program = scope.program;
    if crate::constant_terms::names_generic_parameter(program, used) {
        return None;
    }
    // EXPR-6: a side that a call stands in is followed, so that one that
    // `true ||` skips leaves the default its value.
    let read = crate::constant::computed(used, Some(ty), scope)
        .map(|read| crate::constant::fit(read, Some(ty), program));
    let (unknown, unselected) = match &read {
        Ok(Ok(value)) => (
            !crate::constant::worked_out(value),
            crate::constant::unselected(value),
        ),
        Ok(Err(_)) => (false, false),
        Err(fault) => (*fault == Fault::NotConstant, false),
    };
    // LEX-12: one computed from a zoned datetime with no offset is none. Nor,
    // OPS-12, is a comparison whose candidate this compiler does not evaluate.
    let left_out = unknown && scope.constants.reads_left_out(program, used);
    (left_out || unselected).then(|| Refused::unvalued(program, used, false, scope.constants))
}

/// GEN-3c, TYPE-8, OPS-2: whether `==` takes a constant of the type `other`
/// beside a parameter of the type `ty` without assigning it to that type. It
/// can box the parameter, or compare mixed numbers.
fn equal_without_fit(ty: &Type, other: Option<&Type>) -> bool {
    let number = |ty: &Type| {
        matches!(
            crate::constant::non_null(ty),
            Type::Scalar(crate::types::Scalar::I64 | crate::types::Scalar::F64)
        )
    };
    other.is_some_and(|other| other.is_any_box() || (number(ty) && number(other)))
}

fn generic_defaults(program: &Program, store: &BodyStore, diagnostics: &mut Diagnostics) {
    let constants = Constants::default();
    for module in &program.modules {
        for (index, declaration) in module.declarations.iter().enumerate() {
            // A function's, a candidate's and an operator's, and a
            // struct's (GEN-2).
            let generics = match module.details.get(index) {
                Some(Detail::Callable(signature)) => &signature.generics,
                Some(Detail::Struct(read)) => &read.generics,
                _ => continue,
            };
            let Some(owner) = declaration.owner else {
                continue;
            };
            let body = store.owner(owner);
            let file = module.files[declaration.file].file;
            constants.see(TestCandidateScope::of(
                program,
                module,
                declaration.test_only,
            ));
            let scope = Scope {
                program,
                file,
                parameter: &|_| None,
                arguments: &[],
                type_packs: &[],
                present: &[],
                constants: &constants,
            };
            // GEN-13, GEN-2d: a default that names another parameter is of
            // that one's type, and one whose type a call decides is judged
            // there. A `T?` is read as a T where it is no null, which the
            // call tells (ERR-12).
            let sibling = |at: Location| {
                let generic = generics.iter().find(|generic| generic.at == at)?;
                match &generic.kind {
                    GenericKind::Value(ty) if !names_parameter(ty) && !ty.is_untold() => {
                        Some(match ty {
                            Type::Nullable(payload) => (**payload).clone(),
                            ty => ty.clone(),
                        })
                    }
                    _ => None,
                }
            };
            let siblings = Scope {
                parameter: &sibling,
                ..scope
            };
            let span = |used: Use| body.origin(used.at).span;
            // What is wrong with the constant `used`, read in `scope`, as a
            // value of `ty`, `place` named for the message.
            let check = |(used, scope): (Use, &Scope<'_>),
                         ty: &Type,
                         place: &str,
                         comparison: bool,
                         diagnostics: &mut Diagnostics| {
                let at = Location::new(file, span(used));
                for warning in crate::constant::bracket_warnings((owner, used), Some(ty), scope) {
                    diagnostics.defer_warning(warning);
                }
                let read = match crate::constant::typed((owner, used), Some(ty), scope) {
                    Ok(read) => read,
                    Err(fault) => {
                        if let Some(report) = fault.report(at, place, ty) {
                            diagnostics.emit(report);
                        }
                        return;
                    }
                };
                if comparison && equal_without_fit(ty, read.ty()) {
                    return;
                }
                match crate::constant::fit(read.clone(), Some(ty), program) {
                    Err(Fault::Mismatch(_)) => {
                        diagnostics.emit(error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            at,
                            format!(
                                "this is {}, and {place} is `{ty}`",
                                crate::constant::described(&read)
                            ),
                            "GEN-13",
                        ));
                    }
                    Err(fault) => {
                        if let Some(report) = fault.report(at, place, ty) {
                            diagnostics.emit(report);
                        }
                    }
                    Ok(value) => {
                        let mut repeats = Vec::new();
                        crate::constant::struct_argument_with_repeats(
                            &value,
                            ty,
                            program,
                            &constants,
                            Some(&mut repeats),
                        );
                        for repeated in repeats {
                            if !repeated.reported_in(diagnostics.as_slice(), repeated.again()) {
                                diagnostics.emit(repeated.report_direct());
                            }
                        }
                    }
                }
            };
            for generic in generics {
                let GenericKind::Value(ty) = &generic.kind else {
                    continue;
                };
                let Some(default) = generic_default(body, generic) else {
                    continue;
                };
                // RUN-3: a generic value default is a declaration
                // expression too. Report every eval or run it holds, at
                // its word, and leave the misplaced expression out of
                // constant checking.
                let mut misplaced = false;
                for construct in written(body, [default]) {
                    let origin = body.origin(construct.site);
                    let Term::Apply {
                        head: Head::Primitive(kind @ (Primitive::Run | Primitive::Eval)),
                        ..
                    } = body.term(construct.term)
                    else {
                        continue;
                    };
                    let word = origin
                        .tokens
                        .first()
                        .map_or(origin.span, |(_, token)| token.span);
                    report_run_position(
                        Location::new(file, word),
                        *kind == Primitive::Run,
                        diagnostics,
                    );
                    misplaced = true;
                }
                if misplaced {
                    continue;
                }
                // UNIT-8, ERR-9: a default is a required constant. One that
                // fails whatever a call gives, `10 // 0`, is reported here,
                // and one that fails for what a call gives, at the call. A
                // call decides the type of a `const b: T`, and with it what
                // the arithmetic of its default comes to (EXPR-5).
                if !names_parameter(ty)
                    && crate::constant::typed((owner, default), Some(ty), &scope)
                        .is_ok_and(|read| read.evaluation_failed())
                {
                    diagnostics.emit(error(
                        Category::Type,
                        codes::CONSTANT_FAILURE,
                        Location::new(file, span(default)),
                        format!("evaluating the default of `{}` fails", generic.name),
                        "UNIT-8",
                    ));
                    continue;
                }
                if names_parameter(ty) {
                    // EXPR-9: a call says what `set<K>` holds, and the
                    // declaration that it is a set.
                    let used = (owner, default);
                    for warning in crate::constant::bracket_warnings(used, Some(ty), &scope) {
                        diagnostics.defer_warning(warning);
                    }
                    continue;
                }
                let place = format!("the generic value parameter `{}`", generic.name);
                if let Some(Detail::Callable(signature)) = module.details.get(index)
                    && crate::laws::predicate(body, default).is_some()
                {
                    if crate::laws::default_parameter(signature, body, default).is_none() {
                        diagnostics.emit(error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            Location::new(file, span(default)),
                            "a law default must query a formal parameter that takes a function"
                                .to_string(),
                            "GEN-18",
                        ));
                        continue;
                    }
                    // GEN-18, UNIT-8: this is a compile-time bool query
                    // of a function supplied at the call, not a cold constant.
                    if *ty != Type::Scalar(crate::types::Scalar::Bool) {
                        diagnostics.emit(error(
                            Category::Type,
                            codes::TYPE_MISMATCH,
                            Location::new(file, span(default)),
                            format!("a law predicate gives `bool`, and {place} is `{ty}`"),
                            "GEN-18",
                        ));
                    }
                    continue;
                }
                check((default, &siblings), ty, &place, false, diagnostics);
                if let Some(why) = no_constant((owner, default), ty, &scope) {
                    let at = Location::new(file, span(default));
                    // ERR-9: a struct named bare may have it reported already.
                    let reported = (diagnostics.as_slice().iter()).any(|earlier| {
                        earlier.primary == at
                            && earlier.code.as_str() == codes::GENERIC_ARGUMENT_CONSTANT
                    });
                    if !reported {
                        diagnostics.emit(why.report(at, &format!("`{}`", generic.name)));
                    }
                }
            }
            // The requirement: the clause's condition, without what the
            // parser could not place after it.
            let condition = body
                .root(Slot::Requires)
                .map(|requires| own(body, requires));
            let terms = condition.map_or_else(Vec::new, |condition| written(body, [condition]));
            for term in &terms {
                // GEN-3: only a bare Boolean requirement is judged here.
                if body.origin(term.site).form != WrittenForm::ConstraintValue {
                    continue;
                }
                let Term::Ref(NameKey::Lexical(path)) = body.term(term.term) else {
                    continue;
                };
                // The name a use of the path is recorded at: of
                // `alias::name` the one after the `::`.
                let qualified = path.iter().any(TokenSite::is_qualifier);
                let Some(name) = path
                    .iter()
                    .filter(|token| token.is_identifier())
                    .nth(usize::from(qualified))
                else {
                    continue;
                };
                let name = &*name.text;
                let generic = generics.iter().find(|generic| generic.name == name);
                let ordinary_parameter = matches!(module.details.get(index), Some(Detail::Callable(signature))
                    if signature.parameters.iter().any(|parameter| parameter.name == name));
                let used = Use {
                    term: term.term,
                    at: term.site,
                };
                // A module's constant is left to the call, which does not
                // take it as known (UNIT-13).
                let declared = program.binding_of(owner, used).is_some_and(|binding| {
                    matches!(binding, Binding::Declarations { module, declarations }
                    if declarations.iter().all(|&named| {
                        program.modules[*module].declarations[named].kind
                            != DeclarationKind::Constant
                    }))
                });
                if ordinary_parameter
                    || declared
                    || generic.is_some_and(|generic| {
                        !matches!(
                            &generic.kind,
                            GenericKind::Value(Type::Scalar(crate::types::Scalar::Bool))
                        )
                    })
                {
                    diagnostics.emit(error(
                        Category::Type,
                        codes::TYPE_MISMATCH,
                        Location::new(file, body.origin(term.site).span),
                        "a bare requirement term must name a bool generic value parameter"
                            .to_string(),
                        "GEN-3",
                    ));
                }
            }
            let extras = extras(body);
            for term in &terms {
                // GEN-3: a written relation excludes pack-key membership.
                if body.origin(term.site).form != WrittenForm::ConstraintRelation {
                    continue;
                }
                let Term::Apply {
                    head: Head::Primitive(Primitive::Predicate(predicate)),
                    inputs,
                } = body.term(term.term)
                else {
                    continue;
                };
                // A relation of two operands, each written, and nothing
                // the parser could not place.
                let operands: Vec<Use> = inputs.iter().map(|input| input.value).collect();
                let [left, right] = operands.as_slice() else {
                    continue;
                };
                if !body.origin(left.at).is_written()
                    || !body.origin(right.at).is_written()
                    || extras.get(&term.site).is_some_and(|rest| !rest.is_empty())
                {
                    continue;
                }
                // GEN-3: a `requires` "reads no value a program computes
                // as it runs". A parameter named where a type may stand,
                // alone or in a set, is reported where types are read;
                // `type(x)` asks for the type alone (GEN-13).
                for name in [left, right]
                    .into_iter()
                    .flat_map(|operand| references(body, *operand))
                {
                    let queried = body
                        .parents
                        .ancestors(name.term)
                        .take_while(|outer| outer.term != term.term)
                        .any(|outer| {
                            matches!(
                                body.term(outer.term),
                                Term::Apply {
                                    head: Head::Primitive(Primitive::TypeQuery),
                                    ..
                                }
                            )
                        });
                    let Some(Binding::Local {
                        at,
                        kind: LocalKind::Parameter,
                    }) = program.binding_of(owner, name)
                    else {
                        continue;
                    };
                    if queried || crate::read::type_position(body, name) {
                        continue;
                    }
                    let span = body.origin(name.at).span;
                    diagnostics.emit(
                        error(
                            Category::Type,
                            codes::TYPE_NOT_A_TYPE,
                            Location::new(file, span),
                            "a `requires` compares types and constants, and this is a parameter"
                                .to_string(),
                            "GEN-3",
                        )
                        .with_related(*at, "declared here")
                        .with_note(crate::read::parameter_note(body, *at)),
                    );
                }
                // The generic value parameter a lone name is.
                let option = |operand: &Use| {
                    if !crate::read::type_position(body, *operand) {
                        return None;
                    }
                    let Term::Ref(NameKey::Lexical(path)) = body.term(operand.term) else {
                        return None;
                    };
                    let [name] = path.as_slice() else {
                        return None;
                    };
                    generics.iter().find(|generic| {
                        generic.name == *name.text && matches!(generic.kind, GenericKind::Value(_))
                    })
                };
                let (generic, compared) = match (option(left), option(right)) {
                    (Some(generic), None) => (generic, right),
                    (None, Some(generic)) => (generic, left),
                    _ => continue,
                };
                let GenericKind::Value(ty) = &generic.kind else {
                    continue;
                };
                if names_parameter(ty) {
                    continue;
                }
                let place = format!("`{}`", generic.name);
                // GEN-3 checks each member of a written constraint set.
                if body.origin(compared.at).form == WrittenForm::ConstraintSet {
                    if let Term::Apply { inputs, .. } = body.term(compared.term) {
                        for member in inputs {
                            check((member.value, &scope), ty, &place, false, diagnostics);
                        }
                    }
                } else if matches!(predicate, Predicate::Equal | Predicate::NotEqual) {
                    check((*compared, &scope), ty, &place, true, diagnostics);
                }
            }
        }
    }
}

/// The default `generic` is written with, `3` of `const N: i64 = 3`: the
/// value after its `=`, when one is written (GEN-2).
pub(crate) fn generic_default(
    body: &OwnerBody,
    generic: &crate::types::GenericParameter,
) -> Option<Use> {
    let written = body.declaration.generics.iter().find(|written| {
        written
            .parameter_name()
            .is_some_and(|name| name.span.start == generic.at.span.start)
    })?;
    written
        .default
        .filter(|default| body.origin(own(body, *default).at).is_written())
}

/// GEN-6: "Across the candidates of one operator an option's name is
/// one kind: a generic value parameter in every candidate that declares
/// it, or a parameter in every one, so that what `{zero: .error}` names
/// is known before a candidate is selected."
///
/// A candidate that declares as a parameter an option another candidate
/// of its operator declares as a generic value parameter is reported,
/// at the parameter. The generic value parameter is the stricter
/// declaration, and no order among candidates says which came first.
///
/// A generic parameter is a value by what `read` settled (GEN-13):
/// written `const N: i64`, or plain and used as one, the `N` of
/// `value: list<i64, N>`.
///
/// The candidates that tests declare are judged in a production build too:
/// it checks the named tests, and selects none of their candidates (TST-1,
/// TST-24).
fn option_kinds(program: &Program, diagnostics: &mut Diagnostics) {
    // The candidates of the program, each with its operator, by the
    // operator's module and declaration.
    let candidates = || {
        program
            .modules
            .iter()
            .enumerate()
            .flat_map(|(index, module)| {
                module
                    .declarations
                    .iter()
                    .enumerate()
                    .filter_map(move |(position, declaration)| {
                        let (_, operator) = declaration.kind.candidate()?;
                        let operator = operator?;
                        // TST-1: a test's candidate is its module's tests'.
                        let scope = declaration.test_owner.is_some().then_some(index);
                        match module.details.get(position) {
                            Some(Detail::Callable(signature)) => {
                                Some(((operator.module, operator.declaration), scope, signature))
                            }
                            _ => None,
                        }
                    })
            })
    };
    struct OptionDeclaration {
        /// The module whose tests see this candidate, when private to
        /// testing.
        scope: Option<usize>,
        at: Location,
    }
    // For each operator: the options declared as generic value parameters
    // and the scopes where their candidates are visible (GEN-6, TST-1).
    let mut selecting: HashMap<(usize, usize), HashMap<&str, Vec<OptionDeclaration>>> =
        HashMap::new();
    for (operator, scope, signature) in candidates() {
        for generic in &signature.generics {
            if matches!(generic.kind, GenericKind::Value(_)) {
                selecting
                    .entry(operator)
                    .or_default()
                    .entry(generic.name.as_str())
                    .or_default()
                    .push(OptionDeclaration {
                        scope,
                        at: generic.at,
                    });
            }
        }
    }
    if selecting.is_empty() {
        return;
    }
    // A second pass, in the order the candidates are declared, so that
    // what is reported comes in one order on every run.
    for (operator, scope, signature) in candidates() {
        let Some(names) = selecting.get(&operator) else {
            continue;
        };
        let public = &program.modules[operator.0].declarations[operator.1];
        let Some(Detail::Callable(signature_of_operator)) =
            program.modules[operator.0].details.get(operator.1)
        else {
            continue;
        };
        let own: std::collections::HashSet<_> = signature_of_operator
            .candidate_parameters(signature)
            .flatten()
            .collect();
        for (index, parameter) in signature.parameters.iter().enumerate() {
            if own.contains(&index) {
                continue;
            }
            let Some(other) = names.get(parameter.name.as_str()).and_then(|declared| {
                declared
                    .iter()
                    .find(|other| scope.is_none() || other.scope.is_none() || scope == other.scope)
            }) else {
                continue;
            };
            diagnostics.emit(
                error(
                    Category::Operator,
                    codes::IMPL_OPTION_KIND,
                    parameter.at,
                    format!(
                        "`{}` is a parameter here and a generic value parameter in another \
                         candidate of `{}`: an option is one kind in every candidate",
                        parameter.name, public.name
                    ),
                    "GEN-6",
                )
                .with_related(other.at, "a generic value parameter here"),
            );
        }
    }
}

/// GEN-6 and FN-18: a candidate must declare its operator's
/// configuration parameters in braces. A temporal candidate cannot
/// make a declared const configuration into a temporal input.
fn configuration_shapes(program: &Program, diagnostics: &mut Diagnostics) {
    for module in &program.modules {
        for (index, candidate) in module.declarations.iter().enumerate() {
            let (Some((role, Some(operator))), Some(Detail::Callable(signature))) =
                (candidate.kind.candidate(), module.details.get(index))
            else {
                continue;
            };
            let Some(Detail::Callable(public)) = program.modules[operator.module]
                .details
                .get(operator.declaration)
            else {
                continue;
            };
            for (parameter, place) in public
                .parameters
                .iter()
                .zip(public.candidate_parameters(signature))
            {
                // MESH-9: the implicit path identifies the instance. Only
                // written configuration parameters belong to the candidate.
                if !parameter.configuration || parameter.unwritten() {
                    continue;
                }
                let (code, at, message) = match place {
                    None => (
                        codes::IMPL_CONFIGURATION,
                        candidate.at,
                        format!(
                            "this candidate must declare `{}` in its configuration",
                            parameter.name
                        ),
                    ),
                    Some(index)
                        if role == Role::Temporal
                            && parameter.constant
                            && !signature.parameters[index].constant =>
                    {
                        (
                            codes::IMPL_PARAMETER,
                            signature.parameters[index].at,
                            format!(
                                "this candidate must declare configuration parameter `{}` as `const`",
                                parameter.name
                            ),
                        )
                    }
                    Some(_) => continue,
                };
                diagnostics.emit(
                    crate::error(Category::Operator, code, at, message, "GEN-6")
                        .with_related(parameter.at, "the operator's configuration parameter"),
                );
            }
        }
    }
}
