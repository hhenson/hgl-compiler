//! The temporal form of a scalar: the family of the dispatch point
//! (`forms`) that writes a temporal value of `i64`, `f64`, `bool`, `str`
//! and the other scalars, and of the id of a client or of a request of a
//! service (CSVC-23). Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A temporal value of a scalar `T` | hgraph's `TS<T>` |
//! | A read of its payload in a hook (TIME-1) | `::hglrt::checked_whole(view)` |
//! | `return value`, `out = value` (TIME-7) | `::hglrt::publish(view, value);`: a scalar publishes whole, and its delta is itself (TYPE-16) |
//! | `delta_value(view)` (END-3, ERR-14) | `::hglrt::fn_delta_value(view)`, or `fn_delta_value_checked` where its place takes a `result` |
//! | An ordinary value where a connection is expected (FN-3) | `::hglrt::constant<T>(wiring_, value)` |
//! | A cell of a trace of it (TST-5) | the value |
//!
//! Enums, nullables and atomic structs share the scalar evaluation wrapper.
//! Their own families provide the schemas and payloads.

use hgl_analyser::hir::{Expr, Publication};
use hgl_analyser::{NamedKind, Scalar, Type};
use hgl_lower::nodes::When;
use hgl_lower::types::has_members;

use super::Emitter;
use super::forms::Family;
use super::graphs::WIRING;
use super::keyed::id;
use super::statements::Scope;
use super::types::cpp_type;
use crate::runtime;

/// The scalars' family.
pub(super) struct Scalars;

/// The C++ type of `ty` where it is a scalar this family writes: every
/// one but `any`, which has no C++ type yet (TYPE-2, TYPE-8: `timezone`
/// and `zoned_time` are hgraph's `ZoneId` and `ZonedTime`), or an id of
/// core's, the library's own scalar (service_ids.h).
fn scalar(emitter: &Emitter, ty: &Type) -> Option<String> {
    match ty {
        Type::Scalar(Scalar::Any) => None,
        Type::Scalar(_) => cpp_type(emitter.program, ty),
        // CSVC-23: an id has no parts, so it is one endpoint, published whole.
        _ if id(emitter.program, ty) => cpp_type(emitter.program, ty),
        _ => None,
    }
}

impl Family for Scalars {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        scalar(emitter, ty).map(|written| format!("::hgraph::TS<{written}>"))
    }

    // TIME-7, END-5: these forms all publish one whole value (TYPE-9).
    fn evaluation(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        _selected: &[When<'_>],
        handlers: &str,
    ) -> Option<String> {
        match ty {
            // TYPE-9: a `V?` with parts publishes each of them, as V does.
            Type::Nullable(inner) if has_members(inner) => return None,
            Type::Scalar(_)
            | Type::Nullable(_)
            | Type::Error
            | Type::Result { .. }
            | Type::Named {
                kind: NamedKind::Enum | NamedKind::Native,
                ..
            } => {}
            Type::Atomic(inner) if matches!(**inner, Type::Named { .. } | Type::Nullable(_)) => {}
            _ if id(emitter.program, ty) => {}
            _ => return None,
        }
        emitter
            .temporal
            .as_ref()?
            .staged_handlers("Whole", "whole", handlers)
    }

    // END-3: "For a scalar it is the value published"; ERR-14 has the read
    // take its form from its place.
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        scalar(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    // FN-3: "An ordinary value of type T is accepted where composition
    // expects a connection of T, and is wired as a constant, one
    // publication when the graph starts". The type is given, so that a
    // literal is the scalar it is in HGL.
    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        let written = scalar(emitter, ty)?;
        Some(format!(
            "::{}::constant<{written}>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TST-5: a cell is "written as a `return` is": a scalar's is its value.
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        _publication: Publication,
    ) -> Option<String> {
        scalar(emitter, ty)?;
        Some(emitter.expression(scope, value))
    }
}
