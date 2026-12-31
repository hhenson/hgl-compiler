//! The temporal form of a set and of a dictionary: the family of the
//! dispatch point (`forms`) that writes a temporal value of `set<K>` and
//! of `dict<K, V>` (TYPE-9: "dictionaries to keyed children, and sets to
//! membership"). Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A temporal value of `set<K>`, of `dict<K, V>` | hgraph's `TSS<K>`, `TSD<K, V'>`, `V'` the form of `V` |
//! | A set or dictionary used as a constant connection (FN-3) | `::hglrt::constant<T, Schema>` publishes its whole membership or entries once |
//! | A read of one whole in a hook (TIME-1) | `::hglrt::checked_whole(view)`: an `::hglrt::set` or `::hglrt::dict`, which fails with `value.unset_read` where it is not valid |
//! | `return value`, `out = value`, of a whole value or a delta (TIME-7) | `::hglrt::publish(view, value);`: hgraph's whole write of the one, its write of a delta of the other |
//! | `delta_value(view)` (END-3, TYPE-16, ERR-14) | `::hglrt::fn_delta_value(view)`, or `fn_delta_value_checked`: an `::hglrt::set_delta`, `::hglrt::dict_delta` |
//! | `all_valid(book)` (TIME-9) | `::hglrt::fn_all_valid(book)` |
//! | `book[key]` read in a hook, as a value or into a `result` (TIME-1, EXPR-7, ERR-14) | `::hglrt::checked_whole(::hglrt::keyed_child(book, key))`, with `read_as::result` for a result: an entry the dictionary does not hold, or that is not valid, fails with `value.unset_read` or gives an `err` of it |
//! | `valid(book[key])`, `modified`, `last_modified`, `delta_value` of an entry (TIME-9) | `::hglrt::keyed_entry_valid(book, key)` and the like: an entry the dictionary does not hold is not valid |
//! | Handlers that can write `out` more than once in one evaluation (TIME-7, END-5) | `::hglrt::KeyedEvaluation`, which stands for `out_` in them: it holds the writes, gives a read of `out` what they have made, and publishes their net change once |
//! | `invalidate(out)` (END-4) | the endpoints' `::hglrt::fn_invalidate(out_)`, which the library writes for these forms; no write follows it in one evaluation (TIME-7) |
//! | A cell of a trace of one (TST-5) | `::hglrt::testing::Whole<T>{value}` for a value written whole; the delta itself for a delta |
//!
//! A set's element and a dictionary's key are a scalar, an enum, a bundled
//! struct, a tuple or a growing list of such, or a set of one, which hgraph
//! holds as a value of its own (TYPE-1); a dictionary's value is a scalar, an enum, a result, an
//! error, a window, a set,
//! a dictionary or a tuple of such positions, whose form the library
//! converts (TIME-1), a struct or a list, whose entry its own form's
//! publisher publishes part by part (TIME-7), a nullable of a scalar, an enum, a result or an error, whose form is
//! the `nullables` family's (TYPE-14), and an atomic, whose form, the
//! `structs` or the `wholes` family's `TS`, publishes whole: its entry's
//! delta is the whole value (TYPE-16). This family reports unsupported
//! temporal forms.
//! Nested entries (`book["a"]["b"]`) use the `endpoints` family's view of
//! the complete path for observations (END-8) and checked payload reads.
//! So does any other child below an entry at a key known when compiled
//! (`book["a"].bid`, `desk.quotes["a"]`): it is read alone, whatever its
//! siblings hold (TIME-1).
//! A key's child as a graph connection (EXPR-7) is the `references`
//! family's, a designation of the entry.

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, Publication};
use hgl_analyser::{Detail, NamedKind, Program, Scalar, StructType, Type};
use hgl_lower::endpoints::{Root, path};
use hgl_lower::nodes::When;
use hgl_lower::types::{ancestors, fields_of, has_key_parts, key_by};
use hgl_lower::writes::stages_writes;

use super::Emitter;
use super::configuration::holds_result;
use super::endpoints::{capability_type, checked_reader, declared_child, is_id, part_of_payload};
use super::forms::Family;
use super::graphs::WIRING;
use super::natives::is_native_value;
use super::nodes::{Kind, OUT, Role};
use super::statements::Scope;
use super::structs::{abstract_atomic, bundled};
use super::types::cpp_type;
use super::values::INDENT;
use crate::runtime;

/// The family of sets and dictionaries.
pub(super) struct Keyed;

/// The C++ type of `ty` where it is a set's element or a dictionary's key
/// this family writes (TYPE-1, TYPE-14: "A set's element and a dictionary's
/// key are never null"): a scalar, but `timezone`, `zoned_time` and `any`,
/// an enum, a struct hgraph holds as a bundle, a tuple or a growing list of
/// such, the id of a client or of a request of a service (CSVC-6), and a set
/// of any of these, which is one value as an `atomic<set<K>>` is.
/// A key with parts is held as one opaque value, whatever is in it (TYPE-25).
fn key(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    let program = emitter.program;
    let mut member = ty;
    while let Type::Set(element) = member {
        member = element;
    }
    keyable(program, member, &mut |key| bundled(program, key).is_some()).then_some(())?;
    emitter.named_type(ty)
}

/// True where `ty` is a set of sets, a dictionary with a set as its key, or a
/// dictionary of one. No list, tuple or struct takes one as a part yet.
pub(super) fn keyed_by_set(ty: &Type) -> bool {
    match ty {
        Type::Set(element) => matches!(**element, Type::Set(_)),
        Type::Dict { key, value } => matches!(**key, Type::Set(_)) || keyed_by_set(value),
        _ => false,
    }
}

/// True where hgraph holds a value of `ty` as a member of a set ([`key`]).
/// `held` says whether a struct has a nominal bundle: a caller that is itself
/// part of that check keeps its bound of the depth (TYPE-6). hgraph hashes a
/// struct that is a key through its parts, and has no hash of a result: one
/// that holds a result at any depth is no key here (TYPE-1).
pub(super) fn keyable(program: &Program, ty: &Type, held: &mut dyn FnMut(&Type) -> bool) -> bool {
    match ty {
        ty if has_key_parts(ty) => key_by(program, ty).is_some(),
        Type::Scalar(scalar) => {
            !matches!(scalar, Scalar::Timezone | Scalar::ZonedTime | Scalar::Any)
        }
        Type::Named {
            kind: NamedKind::Enum,
            ..
        } => true,
        Type::Tuple(positions) => {
            !positions.is_empty()
                && positions
                    .iter()
                    .all(|position| keyable(program, position, held))
        }
        Type::List {
            element,
            size: None,
        } => keyable(program, element, held),
        _ => {
            id(program, ty)
                || is_native_value(program, ty)
                || (held(ty) && !holds_result(program, ty, &mut Vec::new()))
        }
    }
}

/// The type of the connection that a `subscribe` takes a key of the dictionary
/// `ty` on, which is one endpoint: its key, or an atomic of it ([`whole_key`]).
pub(super) fn key_connection(program: &Program, ty: &Type) -> Option<Type> {
    let Type::Dict { key, .. } = ty else {
        return None;
    };
    Some(whole_key(program, key).unwrap_or_else(|| (**key).clone()))
}

/// The atomic of `key`, a dictionary's key, where its own temporal form has
/// parts or members: a struct's, a tuple's, a list's or a set's (TYPE-9).
pub(super) fn whole_key(program: &Program, key: &Type) -> Option<Type> {
    (!has_key_parts(key)
        && (matches!(key, Type::Tuple(_) | Type::List { .. } | Type::Set(_))
            || bundled(program, key).is_some()))
    .then(|| Type::Atomic(Box::new(key.clone())))
}

/// True where `ty` is or has in it, at any depth, a type that is `wanted`. The
/// parts are those of a connection, a struct's fields, a tuple's positions and a
/// list's elements, and with them those that `more` gives.
fn has_part(
    program: &Program,
    ty: &Type,
    wanted: fn(&Type) -> bool,
    more: fn(&Type) -> Vec<&Type>,
    seen: &mut Vec<Type>,
) -> bool {
    let ty = ty.omission_removed();
    let mut within = |part: &Type| has_part(program, part, wanted, more, seen);
    match ty {
        ty if wanted(ty) => true,
        Type::List { element, .. } => within(element),
        Type::Tuple(positions) => positions.iter().any(within),
        ty @ Type::Named { .. } => {
            if seen.contains(ty) {
                return false;
            }
            seen.push(ty.clone());
            fields_of(program, ty).is_some_and(|fields| {
                (fields.iter()).any(|(_, part)| has_part(program, part, wanted, more, seen))
            })
        }
        ty => more(ty).into_iter().any(within),
    }
}

/// True where a connection of `ty` has a dictionary in it, at any depth, whose
/// keys can change with no tick (SET-1, MAP-10). The library's `KeyTicks` asks
/// it of the form.
pub(super) fn holds_dictionary(program: &Program, ty: &Type) -> bool {
    let wanted = |ty: &Type| matches!(ty, Type::Dict { .. });
    has_part(program, ty, wanted, |_| Vec::new(), &mut Vec::new())
}

/// True where `ty` has a key in it, at any depth, that goes by its parts
/// (TYPE-25.9), also inside another key, a `result` or a nullable, or in a struct
/// that an abstract one can be (TYPE-3). An `any` and a field of a generic
/// descendant's own parameter count: either can hold such a struct. Which of these
/// a connection holds apart, and so has to take after a switch, the library's
/// `HeldKeys` asks of the form.
pub(super) fn holds_selected_keys(program: &Program, ty: &Type) -> bool {
    fn wanted(ty: &Type) -> bool {
        has_key_parts(ty)
            || matches!(
                ty,
                Type::Scalar(Scalar::Any) | Type::Parameter { .. } | Type::PackMember { .. }
            )
    }
    fn more(ty: &Type) -> Vec<&Type> {
        match ty {
            Type::Dict { key, value } => vec![&**key, &**value],
            Type::Result { value, error } => vec![&**value, &**error],
            Type::Set(part)
            | Type::Nullable(part)
            | Type::Atomic(part)
            | Type::RollingWindow { value: part, .. } => vec![&**part],
            _ => Vec::new(),
        }
    }
    let mut seen = Vec::new();
    if has_part(program, ty, wanted, more, &mut seen) {
        return true;
    }
    // `seen` has each struct in `ty`. One that inherits from it is asked too, as
    // it is declared, and so are the structs that this one has in it.
    let mut at = 0;
    while at < seen.len() {
        let Type::Named {
            module,
            declaration,
            ..
        } = seen[at]
        else {
            unreachable!("only structs are noted");
        };
        at += 1;
        for detail in descendants(program, (module, declaration)) {
            for member in &detail.members {
                if has_part(program, &member.ty, wanted, more, &mut seen) {
                    return true;
                }
            }
        }
    }
    false
}

/// The structs of the program that inherit from `parent`, at any depth (TYPE-3).
fn descendants(program: &Program, parent: (usize, usize)) -> Vec<&StructType> {
    let is_parent = |above: &Type| match above {
        Type::Named {
            module,
            declaration,
            ..
        } => (*module, *declaration) == parent,
        _ => false,
    };
    let mut found = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, detail) in unit.details.iter().enumerate() {
            if let Detail::Struct(read) = detail
                && ancestors(program, (module, declaration))
                    .iter()
                    .any(is_parent)
            {
                found.push(read);
            }
        }
    }
    found
}

/// True where `ty` is core's `requestor_id` or `request_id` (CSVC-6,
/// CSVC-23).
pub(super) fn id(program: &Program, ty: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return false;
    };
    is_id(&program.modules[*module].declarations[*declaration].name)
        && capability_type(program, *module, *declaration).is_some()
}

/// CSVC-6: a request key is the client's id followed by the request's id.
pub(super) fn request_key(program: &Program, ty: &Type) -> bool {
    let Type::Tuple(parts) = ty else {
        return false;
    };
    let [client, request] = parts.as_slice() else {
        return false;
    };
    id(program, client)
        && id(program, request)
        && matches!(client, Type::Named { name, .. } if name == "requestor_id")
        && matches!(request, Type::Named { name, .. } if name == "request_id")
}

/// True where `ty` is a dictionary's value whose form the library
/// converts (`keyed_form`): a scalar's, a window's, a set's, a
/// dictionary's, and a tuple's of such positions, whose form is the
/// `structs` family's (the dispatch point gives it), a nullable of a scalar or an enum, whose
/// form is the `nullables` family's ([`super::nullables::entry`]), an
/// error or a result, an atomic published whole (ERR-4; the outcomes of
/// CSVC-6 are results), an atomic struct, the `structs` family's `TS<S>` (TYPE-9: "`atomic<V>`
/// stops expansion at a complete ordinary V"), and a struct and a list, each
/// published part by part, whose forms are the `structs` and `lists` families'.
fn entry_form(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Scalar(scalar) if !matches!(scalar, Scalar::Timezone | Scalar::ZonedTime | Scalar::Any)
    ) || matches!(
        ty,
        Type::Set(_)
            | Type::Dict { .. }
            | Type::RollingWindow { .. }
            | Type::Error
            | Type::Result { .. }
            | Type::List { .. }
            | Type::Named {
                kind: NamedKind::Struct | NamedKind::Enum | NamedKind::Native,
                ..
            }
    ) || matches!(ty, Type::Tuple(positions) if positions.iter().all(entry_form))
        || super::nullables::entry(ty)
        || matches!(ty, Type::Atomic(_))
}

/// hgraph's schema of a temporal value of `ty`, where it is a set or a
/// dictionary this family writes.
fn schema(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    match ty {
        // TIME-9a.3: "A set holds whole values", and so the struct that each
        // member of an abstract struct is.
        Type::Set(element) if abstract_atomic(emitter.program, element) => {
            Some(format!("::hgraph::TSS<{}>", emitter.named_type(element)?))
        }
        Type::Set(element) => Some(format!("::hgraph::TSS<{}>", key(emitter, element)?)),
        // TIME-9a.1: what each entry of such a dictionary was given is found by
        // the plain value of its key, which a key with parts is not.
        Type::Dict { key, value } if has_key_parts(key) && emitter.keeps_given(value) => None,
        Type::Dict { key: keys, value } if entry_form(value) => {
            let keys = key(emitter, keys)?;
            let value = emitter.temporal_schema_of(value)?;
            Some(format!("::hgraph::TSD<{keys}, {value}>"))
        }
        _ => None,
    }
}

// The results whose writes one evaluation holds (TIME-7). A dictionary of
// tuples, structs, lists or windows, at any depth, still publishes each write
// through its entry's own form (#2026).
fn staged_shape(ty: &Type) -> bool {
    match ty {
        Type::Dict { value, .. } => staged_shape(value),
        Type::Atomic(_)
        | Type::Set(_)
        | Type::Scalar(_)
        | Type::Error
        | Type::Result { .. }
        | Type::Named {
            kind: NamedKind::Enum | NamedKind::Native,
            ..
        } => true,
        _ => super::nullables::entry(ty),
    }
}

/// Whether `value` is an entry, at any depth, of a dictionary `out` whose
/// writes an evaluation can hold: `out["a"]`, `out["a"]["b"]` (TIME-1, TIME-7).
pub(super) fn out_entry(emitter: &Emitter, value: &Expr) -> bool {
    path(value).is_some_and(|path| {
        path.steps
            .iter()
            .all(|step| matches!(step.base.ty, Type::Dict { .. }))
    }) && emitter
        .temporal
        .as_ref()
        .and_then(|context| context.result.as_ref())
        .is_some_and(staged_shape)
}

impl Family for Keyed {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        schema(emitter, ty)
    }

    // FN-3: the ordinary collection publishes once in its keyed form.
    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        let schema = schema(emitter, ty)?;
        let written = cpp_type(emitter.program, ty)?;
        Some(format!(
            "::{}::constant<{written}, {schema}>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // END-5 updates one publication through the evaluation; TIME-7
    // leaves a valid keyed result silent if those changes cancel.
    fn evaluation(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        selected: &[When<'_>],
        handlers: &str,
    ) -> Option<String> {
        schema(emitter, ty)?;
        let context = emitter.temporal.as_ref()?;
        let out = context.roles.iter().position(|role| *role == Role::Out)?;
        // An evaluation that can write once publishes at the write.
        if !staged_shape(ty)
            || context
                .signature
                .as_ref()
                .is_some_and(|signature| signature.reference)
            || !stages_writes(
                selected
                    .iter()
                    .map(|handler| (handler.body, handler.conditions.iter().copied())),
                out,
            )
        {
            return None;
        }
        let indent = INDENT.repeat(2);
        let inner: String = handlers
            .lines()
            .map(|line| format!("{INDENT}{line}\n"))
            .collect();
        let library = runtime::NAMESPACE;
        Some(format!(
            "{indent}::{library}::KeyedEvaluation<decltype({OUT})> keyed_evaluation_{{{OUT}}};\n\
             {indent}keyed_evaluation_.run([&](auto& {OUT}) {{\n{inner}{indent}}});\n"
        ))
    }

    // END-3, TYPE-16: a set's delta "with the properties `added` and
    // `removed`", a dictionary's with `updated` and `removed`; ERR-14 has
    // the read take its form from its place.
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        schema(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    // TST-5: a cell is "written as a `return` is": a set or a dictionary
    // whole, or a delta of one.
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> Option<String> {
        schema(emitter, ty)?;
        let written = emitter.expression(scope, value);
        if publication.is_delta() {
            return Some(written);
        }
        let whole = cpp_type(emitter.program, ty)?;
        Some(format!(
            "{}<{whole}>{{{written}}}",
            super::names::testing("Whole")
        ))
    }

    // TIME-9: "`all_valid` is true where every one is, by its own
    // `valid`, one level deep": of a dictionary in a hook. TIME-1: an
    // entry of a dictionary input, `book[key]`, is an endpoint whether or
    // not it is valid, read checked when it runs (EXPR-7).
    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        if !matches!(emitter.kind(), Some(Kind::Hook(_))) {
            return None;
        }
        let library = runtime::NAMESPACE;
        match &value.kind {
            ExprKind::Endpoint {
                operation: EndpointOperation::AllValid,
                inputs: Some(inputs),
            } => {
                let [local] = inputs.as_slice() else {
                    return None;
                };
                let ty = match emitter.role(*local) {
                    Role::Out => emitter.temporal.as_ref()?.result.clone()?,
                    Role::Input => scope.body.locals[*local].ty.clone(),
                    _ => return None,
                };
                if !matches!(ty, Type::Dict { .. }) || schema(emitter, &ty).is_none() {
                    return None;
                }
                let view = emitter.view(&scope.body.locals, *local)?;
                Some(format!("::{library}::fn_all_valid({view})"))
            }
            // END-1 to END-3, END-6 of an entry (TIME-9).
            ExprKind::ChildEndpoint { operation, child }
                if !nested_child(emitter, scope, child) =>
            {
                let (view, key) = match entry_of(emitter, scope, child)? {
                    Ok(entry) => entry,
                    Err(reported) => return Some(reported),
                };
                let native = match operation {
                    EndpointOperation::Valid => "keyed_entry_valid",
                    EndpointOperation::AllValid if !matches!(child.ty, Type::Set(_)) => {
                        "keyed_entry_all_valid"
                    }
                    EndpointOperation::Modified => "keyed_entry_modified",
                    EndpointOperation::LastModified => "keyed_entry_last_modified",
                    EndpointOperation::DeltaValue => "keyed_entry_delta",
                    _ => {
                        return Some(emitter.missing(
                            value.at,
                            &format!("`{}` of a dictionary's entry", operation.name()),
                        ));
                    }
                };
                scope.acted = true;
                Some(format!("::{library}::{native}({view}, {key})"))
            }
            // ERR-14: the delta of an entry where its place takes a
            // `result`.
            ExprKind::CheckedDelta(read) => {
                let ExprKind::ChildEndpoint {
                    operation: EndpointOperation::DeltaValue,
                    child,
                } = &read.kind
                else {
                    return None;
                };
                if nested_child(emitter, scope, child) {
                    return None;
                }
                let (view, key) = match entry_of(emitter, scope, child)? {
                    Ok(entry) => entry,
                    Err(reported) => return Some(reported),
                };
                scope.acted = true;
                Some(format!(
                    "::{library}::keyed_entry_delta_checked({view}, {key})"
                ))
            }
            // TIME-1, EXPR-7: the endpoints family reads the selected nested
            // child through its recursive view, without reading its parent.
            ExprKind::CheckedChild { read, .. } if nested_child(emitter, scope, read) => None,
            // TIME-1: "a child that is not valid fails it
            // (`value.unset_read`), or gives an `err` where its place takes
            // a `result`": a read named when compiled is checked too.
            ExprKind::CheckedChild { read, result, .. } => {
                let (view, key) = match entry_of(emitter, scope, read)? {
                    Ok(entry) => entry,
                    Err(reported) => return Some(reported),
                };
                scope.read = true;
                scope.acted = true;
                let native = if *result {
                    "checked_whole<::hglrt::read_as::result>"
                } else {
                    "checked_whole"
                };
                Some(format!(
                    "::{library}::{native}(::{library}::keyed_child({view}, {key}))"
                ))
            }
            // TIME-1: a child that its guard admits is read alone. Its entry
            // and its dictionary can still have parts with no value.
            ExprKind::Field { .. } | ExprKind::Index { .. }
                if nested_child(emitter, scope, value)
                    || below_a_dictionary(emitter, scope, value) =>
            {
                let view = emitter.read_endpoint_view(scope, value)?;
                let at = emitter.source_location(value.at);
                scope.read = true;
                scope.acted = true;
                // TIME-9: an optional field or position that is not valid is null.
                // The library keeps the check of an entry (`Child::entry`).
                let native = checked_reader(emitter, scope, value, true, false);
                Some(format!("::{library}::{native}({view}, {at})"))
            }
            ExprKind::Index { .. } => {
                let (view, key) = match entry_of(emitter, scope, value)? {
                    Ok(entry) => entry,
                    Err(reported) => return Some(reported),
                };
                scope.read = true;
                scope.acted = true;
                Some(format!(
                    "::{library}::checked_whole(::{library}::keyed_child({view}, {key}))"
                ))
            }
            _ => None,
        }
    }
}

/// A child of a dictionary's entry, `book["a"]["b"]` or `rows["a"][0]`, rooted
/// at an input uses the endpoint family's recursive view, which also represents
/// a missing parent (TIME-1, EXPR-7, END-8). A bound child stays with that
/// family's own read path (ERR-14), and what an atomic or a window holds has
/// no child (TYPE-9, TYPE-11). A position of a list or a tuple is this only
/// under an input that is a dictionary: a value read of one below another
/// input's dictionary is [`below_a_dictionary`]'s.
fn nested_child(emitter: &Emitter, scope: &Scope, child: &Expr) -> bool {
    let (ExprKind::Local(local) | ExprKind::Narrowed(local)) = child.place_root().kind else {
        return false;
    };
    let declared = scope.body.locals[local].ty.omission_removed();
    emitter.role(local) == Role::Input
        && !matches!(declared, Type::Atomic(_))
        && matches!(
            &child.kind,
            ExprKind::Index { base, .. }
                if matches!(base.kind, ExprKind::Index { .. })
                    && (matches!(base.ty, Type::Dict { .. })
                        || matches!(base.ty, Type::List { .. } | Type::Tuple(_))
                            && matches!(declared, Type::Dict { .. }))
        )
        && !part_of_payload(emitter, scope, child)
}

/// True where `value` is an endpoint of an input that a dictionary's entry is
/// on the way to: `book["a"].bid`, `desk.quotes["a"]`, `books[0]["a"].bid`
/// (TIME-1, TYPE-9). The input's own entry, `book["a"]`, is [`entry_of`]'s.
fn below_a_dictionary(emitter: &Emitter, scope: &Scope, value: &Expr) -> bool {
    let Some(path) = path(value) else {
        return false;
    };
    let Root::Local(local) = path.root else {
        return false;
    };
    emitter.role(local) == Role::Input
        && path.steps.len() > 1
        && path
            .steps
            .iter()
            .any(|step| matches!(step.base.ty, Type::Dict { .. }))
        && declared_child(emitter, scope, value).is_some()
}

/// The view of the dictionary input and the C++ of the key, where `read`
/// is the direct entry `book[key]` of a temporal input of a dictionary this
/// family writes; `None` where another family writes the read, or where it is
/// a part of the value an entry holds. Nested entries are answered before this
/// helper.
fn entry_of(
    emitter: &mut Emitter,
    scope: &mut Scope,
    read: &Expr,
) -> Option<Result<(String, String), String>> {
    let ExprKind::Index { base, index } = &read.kind else {
        return None;
    };
    let (local, nested) = root(base)?;
    if emitter.role(local) != Role::Input {
        return None;
    }
    let declared = &scope.body.locals[local].ty;
    if !matches!(declared, Type::Dict { .. }) || schema(emitter, declared).is_none() {
        return None;
    }
    if nested {
        // TYPE-9, TYPE-11: an element of an atomic or a window is read of the
        // value its entry holds.
        if part_of_payload(emitter, scope, read) {
            return None;
        }
        return Some(Err(
            emitter.missing(read.at, "an entry of a dictionary's entry")
        ));
    }
    let view = emitter.view(&scope.body.locals, local)?;
    let key = emitter.expression(scope, index);
    Some(Ok((view, key)))
}

/// The local a chain of indices is rooted at, and whether `base` is
/// itself an index of it.
fn root(base: &Expr) -> Option<(usize, bool)> {
    match &base.kind {
        ExprKind::Local(local) | ExprKind::Narrowed(local) => Some((*local, false)),
        ExprKind::Index { base, .. } => root(base).map(|(local, _)| (local, true)),
        _ => None,
    }
}
