//! Writes the activity of a node's inputs, and the temporal form of an
//! enum: the family of the dispatch point (`forms`) for `is_active`,
//! `activate` and `passivate` (TIME-9, END-5), and for a temporal value
//! of an enum, which publishes whole as a scalar does (TYPE-16). Part of
//! the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `is_active(data)` (END-5: "the current activity of the receiving node's direct input") | `::hglrt::fn_is_active(data)`, of the input's hgraph view |
//! | `is_active(data)` in `stop` (TIME-5: "Every input is passive in `stop`") | `::hglrt::fn_is_active_in_stop(data)`, which is `false` |
//! | `activate(data)`, `passivate(data)` in a `when` (TIME-3, END-5) | `::hglrt::fn_activate(data);`, `::hglrt::fn_passivate(data);`: hgraph's own subscription of that input binding, which the input's declared activity (`nodes`) starts from |
//! | A temporal value of an enum `E` (TYPE-7) | hgraph's `TS<E>`: the library registers an enum with hgraph as an atomic (`values.h`) |
//! | A read of its payload, a publication, its `delta_value`, a constant connection, a trace cell | as a scalar's (`scalars`): an enum's delta is the enum itself (TYPE-16) |
//!
//! What a handler subscribes to and requires is `hgl_lower::nodes`'s:
//! `is_active` sets neither (TIME-9: "It reads the binding's current
//! activity without setting a subscription or validity requirement"),
//! and is a condition of its handler like any other. `activate` and
//! `passivate` change the binding while the node runs; the handlers'
//! guards read `modified` of the view as it is, so a passive input that
//! published in the cycle is modified (TIME-3). In `stop` every input is
//! passive (TIME-5), but hgraph passivates a node's inputs only after its
//! stop callback returns: the binding's flag there is still the last
//! evaluation's, so `is_active` in `stop` is the library's `false`, not a
//! read of the binding. `activate` and `passivate` in `stop` are rejected
//! by the analyser (`input.lifecycle`); were one to reach here, it is not
//! written, and is reported.

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, Hook, Publication, Stmt};
use hgl_analyser::{NamedKind, Type};

use super::Emitter;
use super::forms::Family;
use super::graphs::WIRING;
use super::nodes::{Kind, Role};
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

/// The family of input activity, and of the temporal form of an enum and of a
/// native type.
pub(super) struct Activity;

/// The library's native of `operation`, where it is one of an input's
/// activity: `is_active`, `activate` or `passivate` (TIME-9).
fn activity_native(operation: EndpointOperation) -> Option<&'static str> {
    Some(match operation {
        EndpointOperation::IsActive => "fn_is_active",
        EndpointOperation::Activate => "fn_activate",
        EndpointOperation::Passivate => "fn_passivate",
        _ => return None,
    })
}

/// The C++ type of an enum, noting it where it is another module's
/// (`types`). An empty enum still has a port type (TYPE-7). So it is for a
/// native type, a value as an enum's is (NATIVE-6).
pub(super) fn enumeration(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    match ty {
        Type::Named {
            kind: NamedKind::Enum,
            ..
        } => emitter.named_type(ty),
        _ if super::natives::is_native_value(emitter.program, ty) => emitter.named_type(ty),
        _ => None,
    }
}

impl Family for Activity {
    // TYPE-7: an enum is a value type of its members, which hgraph holds
    // as an atomic.
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        enumeration(emitter, ty).map(|written| format!("::hgraph::TS<{written}>"))
    }

    // TIME-1: "A payload read requires admission/readability", checked
    // again when it runs, as a scalar's is.
    fn read(&self, emitter: &mut Emitter<'_>, ty: &Type, view: &str) -> Option<String> {
        enumeration(emitter, ty)?;
        Some(format!("::{}::checked_value({view})", runtime::NAMESPACE))
    }

    // TIME-7: "Where T publishes whole, as a scalar does, `delta<T>` is T
    // and the two are one"; TYPE-16 has an enum's delta the enum itself.
    fn publish(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        value: &str,
    ) -> Option<String> {
        enumeration(emitter, ty)?;
        Some(format!("{view}.set({value});"))
    }

    // END-3, ERR-14: the delta read in the form its place takes, which
    // the library's scalar form gives (`endpoint_read<TS<T>>`).
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        enumeration(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    // FN-3: a value where a connection is expected is wired as a
    // constant, one publication when the graph starts.
    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        let written = enumeration(emitter, ty)?;
        Some(format!(
            "::{}::constant<{written}>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TST-5: a cell is "written as a `return` is": an enum's is its value.
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        _publication: Publication,
    ) -> Option<String> {
        enumeration(emitter, ty)?;
        Some(emitter.expression(scope, value))
    }

    // TIME-9: `is_active`, `activate` and `passivate` take a direct
    // temporal input of the node, given as its hgraph view.
    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        let ExprKind::Endpoint { operation, inputs } = &value.kind else {
            return None;
        };
        let mut native = activity_native(*operation)?;
        let changes = *operation != EndpointOperation::IsActive;
        // TIME-5: "`start` ... gives none to an endpoint operation", and
        // "`activate` and `passivate` there [in `stop`] reject", which the
        // analyser reports (`input.lifecycle`).
        let admitted = match emitter.kind() {
            Some(Kind::Hook(Hook::When)) => true,
            Some(Kind::Hook(Hook::Stop)) => !changes,
            _ => false,
        };
        // TIME-5: "Every input is passive in `stop`". hgraph's binding
        // keeps its flag until the stop callback returns, so the query
        // there is the library's answer, not the binding's.
        if emitter.kind() == Some(Kind::Hook(Hook::Stop)) && !changes {
            native = "fn_is_active_in_stop";
        }
        if !admitted {
            return Some(emitter.missing(value.at, &format!("`{}` here", operation.name())));
        }
        let (input, view) = match inputs.as_deref() {
            Some([input]) if emitter.role(*input) == Role::Input => {
                (*input, emitter.view(&scope.body.locals, *input))
            }
            _ => {
                return Some(emitter.missing(value.at, &format!("`{}` of this", operation.name())));
            }
        };
        let Some(view) = view else {
            return Some(emitter.missing(value.at, &format!("`{}` of this", operation.name())));
        };
        let library = runtime::NAMESPACE;
        let written = format!("::{library}::{native}({view})");
        // A change of activity does something: a `?` after it in its
        // statement is not run before it (EXPR-13).
        if changes {
            scope.acted = true;
            // TIME-10, END-5: the observed list's designation has a separate
            // subscription, which follows the activity of its ordinary input.
            if emitter
                .temporal
                .as_ref()
                .is_some_and(|context| context.observed.contains(&input))
            {
                let observer = super::names::input_observer(input);
                return Some(format!("({written}, ::{library}::{native}({observer}))"));
            }
        }
        Some(written)
    }

    // END-5: `activate(data)` and `passivate(data)` stand as statements
    // of their own, and give nothing.
    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        let Stmt::Expr(
            value @ Expr {
                kind:
                    ExprKind::Endpoint {
                        operation: EndpointOperation::Activate | EndpointOperation::Passivate,
                        ..
                    },
                ..
            },
        ) = statement
        else {
            return false;
        };
        let written = emitter.expression(scope, value);
        text.push_str(&format!("{}{written};\n", INDENT.repeat(depth)));
        true
    }
}
