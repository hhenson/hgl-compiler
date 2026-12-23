//! The atomics of collections (TYPE-9): `atomic<list<i64>>`,
//! `atomic<set<str>>` and `atomic<dict<str, i64>>`, which hold and publish
//! one whole collection, as an atomic struct ([`super::structs`]) does its
//! struct. `burst` gives one, an `atomic<list<delta<R>>>` (SVC-16).
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `atomic<list<i64>>`, temporal | `TS<::hglrt::list<Int>>`: one endpoint, with no child |
//! | A read of it in a hook (TIME-1) | `hglrt::checked_value(x)` |
//! | `return [1, 2]` for it (TIME-7) | `out.set(...)` |
//! | `delta_value(x)` (TYPE-16) | `hglrt::fn_delta_value(x)`: the whole collection |
//! | A trace of it (TST-5) | cells of `hglrt::atomic_trace<::hglrt::list<Int>>` |
//!
//! One inside another temporal type, `list<atomic<list<i64>>>`, is not
//! written yet (hgl-compiler#1396): the families of the outer types say
//! which parts they take, and none of them takes this one. Nor is one of a
//! nullable collection, `atomic<list<i64>?>` (hgl-compiler#2562).

use hgl_analyser::Type;
use hgl_analyser::hir::{Expr, Publication};

use super::Emitter;
use super::forms::Family;
use super::graphs::WIRING;
use super::names;
use super::nodes::{Kind, Role};
use super::statements::Scope;
use super::types::cpp_type;
use crate::runtime;

/// The family of the atomics of collections.
pub(super) struct Wholes;

/// The C++ type of the collection that `ty` holds, where it is one of this
/// family's.
fn collection(emitter: &Emitter, ty: &Type) -> Option<String> {
    let Type::Atomic(payload) = ty else {
        return None;
    };
    match &**payload {
        Type::List { .. } | Type::Set(_) | Type::Dict { .. } => cpp_type(emitter.program, payload),
        _ => None,
    }
}

impl Family for Wholes {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        let written = collection(emitter, ty)?;
        Some(format!("::hgraph::TS<{written}>"))
    }

    fn read(&self, emitter: &mut Emitter<'_>, ty: &Type, view: &str) -> Option<String> {
        collection(emitter, ty)?;
        Some(format!("::{}::checked_value({view})", runtime::NAMESPACE))
    }

    fn publish(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        value: &str,
    ) -> Option<String> {
        collection(emitter, ty)?;
        Some(format!("{view}.set({value});"))
    }

    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        collection(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        let written = collection(emitter, ty)?;
        Some(format!(
            "::{}::constant<{written}, ::hgraph::TS<{written}>>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TST-5, TYPE-16: a cell is the whole collection, and so is its delta,
    // which the collection's own C++ type, whose delta is part by part, does
    // not say.
    fn payload(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        let written = collection(emitter, ty)?;
        Some(format!("::{}::atomic_trace<{written}>", runtime::NAMESPACE))
    }

    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        _publication: Publication,
    ) -> Option<String> {
        let written = collection(emitter, ty)?;
        let testing = names::testing("");
        let testing = testing.trim_end_matches("::");
        let made = emitter.expression(scope, value);
        Some(format!(
            "{testing}::Cell<::{}::atomic_trace<{written}>>{{{made}}}",
            runtime::NAMESPACE
        ))
    }

    // TYPE-9: the input holds the whole collection, which the analyser
    // types its read as.
    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        let local = value.local_read()?;
        if !matches!(emitter.kind(), Some(Kind::Hook(_) | Kind::Lifted))
            || emitter.role(local) != Role::Input
        {
            return None;
        }
        let declared = scope.body.locals[local].ty.clone();
        collection(emitter, &declared)?;
        if !matches!(&declared, Type::Atomic(payload) if **payload == value.ty) {
            return None;
        }
        let view = scope.local(local);
        scope.read = true;
        scope.acted = true;
        Some(emitter.temporal_read(&declared, &view, value.at))
    }
}
