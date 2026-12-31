//! The atomics of collections, of tuples and of nullable composites (TYPE-9): `atomic<list<i64>>`,
//! `atomic<set<str>>` and `atomic<dict<str, i64>>`, which hold and publish
//! one whole collection, as an atomic struct ([`super::structs`]) does its
//! struct. `burst` gives one, an `atomic<list<delta<R>>>` (SVC-16).
//! A distinct delta type is itself atomic (TYPE-16b) and uses the same
//! whole-value endpoint, with the delta itself as the held C++ type.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `atomic<list<i64>>`, temporal | `TS<::hglrt::list<Int>>`: one endpoint, with no child |
//! | A read of it in a hook (TIME-1) | `hglrt::checked_whole(x)` |
//! | `return [1, 2]` for it (TIME-7) | `::hglrt::publish(out, ...)` |
//! | `delta_value(x)` (TYPE-16) | `hglrt::fn_delta_value(x)`: the whole collection |
//! | `pair[0]`, `items[1]` of one in a graph (EXPR-7) | `hglrt::atomic_field<0, S>(wiring_, port)`, `hglrt::atomic_element<S>(wiring_, port, 1)`: a node that publishes the part at each whole publication |
//! | `book[key]`, `legs[key].qty` of one in a graph (EXPR-7, GEN-21b) | `hglrt::atomic_entry<S, std::index_sequence<0>>(wiring_, port, key)`: a node that reads the entry, or the part of it at those positions, as the whole or the key ticks |
//! | A trace of it (TST-5) | cells of `hglrt::atomic_trace<::hglrt::list<Int>>` |
//!
//! An atomic of a nullable composite, `atomic<Quote?>` or
//! `atomic<list<i64>?>`, is `TS<std::optional<V>>`, one endpoint of the V or
//! the null, whose delta holds the same (TYPE-16: "an optional, with the
//! property `value`, a `W?`"). It is no `TS<Optional<V>>`, the form of
//! `Quote?`, whose delta is by parts.
//!
//! Each is a part of a list or a dictionary too, published whole there, and
//! a trace of either names that delta beside the value it holds
//! (`tests::held_and_delta`).

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, Publication};
use hgl_analyser::{NamedKind, Type};
use hgl_diagnostics::Location;

use super::Emitter;
use super::forms::Family;
use super::graphs::WIRING;
use super::names;
use super::nodes::{Kind, Role};
use super::statements::Scope;
use super::structs::{abstract_atomic, bundled, carried, endpoint_type, recursive_whole};
use crate::runtime;

/// The family of whole collections and distinct delta values.
pub(super) struct Wholes;

/// The C++ type of the value that `ty` holds whole, where it is one of this
/// family's: a collection or a tuple, or a `std::optional` of one or of a
/// struct hgraph holds as a bundle.
fn held(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    // TYPE-14, EXPR-34.9: a complete nullable abstract value holds the
    // same descendant as its non-null payload.
    if matches!(ty, Type::Delta(_))
        || matches!(ty, Type::Nullable(inner) if abstract_atomic(emitter.program, inner))
    {
        return emitter.named_type(ty);
    }
    let Type::Atomic(payload) = ty else {
        return None;
    };
    match &**payload {
        Type::List { .. } | Type::Set(_) | Type::Dict { .. } | Type::Tuple(_) => {
            emitter.named_type(payload)
        }
        Type::Nullable(inner) => match &**inner {
            Type::List { .. } | Type::Set(_) | Type::Dict { .. } | Type::Tuple(_) => {
                emitter.named_type(payload)
            }
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => {
                // TYPE-6: that of a struct that holds itself is one opaque value.
                if !recursive_whole(emitter.program, inner)
                    && bundled(emitter.program, inner).is_none()
                    && !abstract_atomic(emitter.program, inner)
                    && !carried(emitter.program, inner)
                {
                    return None;
                }
                emitter.named_type(payload)
            }
            _ => None,
        },
        _ => None,
    }
}

/// True where `ty` is an atomic of a nullable composite.
fn optional(ty: &Type) -> bool {
    matches!(ty, Type::Nullable(_))
        || matches!(ty, Type::Atomic(payload) if matches!(**payload, Type::Nullable(_)))
}

impl Emitter<'_> {
    /// EXPR-7, TYPE-9: the schema of an element of the list that `parent`, an
    /// `atomic<list<V>>` or `atomic<list<V, N>>`, holds whole: the form of V.
    /// `None` for any other type.
    pub(super) fn held_element(&mut self, parent: &Type, at: Location) -> Option<String> {
        held(self, parent)?;
        let Type::Atomic(payload) = parent else {
            return None;
        };
        let Type::List { element, .. } = &**payload else {
            return None;
        };
        self.temporal_schema(element, at)
    }

    /// True where `ty` is an atomic tuple, whose positions a graph reads of
    /// its whole value (TYPE-9).
    pub(super) fn held_tuple(&mut self, ty: &Type) -> bool {
        matches!(ty, Type::Atomic(payload) if matches!(**payload, Type::Tuple(_)))
            && held(self, ty).is_some()
    }
}

impl Family for Wholes {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        let written = held(emitter, ty)?;
        Some(format!("::hgraph::TS<{written}>"))
    }

    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        held(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        let written = held(emitter, ty)?;
        Some(format!(
            "::{}::constant<{written}, ::hgraph::TS<{written}>>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TST-5, TYPE-16: a cell is the whole collection, and so is its delta,
    // which the collection's own C++ type, whose delta is part by part, does
    // not say.
    fn payload(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        let written = held(emitter, ty)?;
        if matches!(ty, Type::Delta(_)) {
            return Some(written);
        }
        Some(format!("::{}::atomic_trace<{written}>", runtime::NAMESPACE))
    }

    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> Option<String> {
        let written = held(emitter, ty)?;
        let testing = names::testing("");
        let testing = testing.trim_end_matches("::");
        let mut made = emitter.expression(scope, value);
        if matches!(ty, Type::Delta(_)) {
            return Some(made);
        }
        // TYPE-16: the delta that a V or a null written whole publishes.
        if optional(ty) && !publication.is_delta() {
            made = format!(
                "::{}::delta_t<::{0}::atomic_trace<{written}>>::of({written}{{{made}}})",
                runtime::NAMESPACE
            );
        }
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
        // TIME-9, TIME-9a: each publication of an abstract struct's nullable is
        // a complete value or a null, so it is all valid where it is valid.
        if let ExprKind::Endpoint {
            operation: EndpointOperation::AllValid,
            inputs: Some(inputs),
        } = &value.kind
        {
            let &[local] = inputs.as_slice() else {
                return None;
            };
            let ty = endpoint_type(emitter, &scope.body.locals, local)?;
            if !matches!(ty, Type::Nullable(_)) {
                return None;
            }
            held(emitter, &ty)?;
            let view = emitter.view(&scope.body.locals, local)?;
            return Some(format!("::{}::fn_valid({view})", runtime::NAMESPACE));
        }
        let local = value.local_read()?;
        if !matches!(emitter.kind(), Some(Kind::Hook(_) | Kind::Lifted))
            || emitter.role(local) != Role::Input
        {
            return None;
        }
        let declared = scope.body.locals[local].ty.omission_removed().clone();
        held(emitter, &declared)?;
        let payload = match &declared {
            Type::Atomic(inner) => &**inner,
            Type::Nullable(_) => &declared,
            _ => return None,
        };
        // ERR-12: "a binding a test has proved is not null is read as its
        // payload's type there".
        let proved = matches!(payload, Type::Nullable(inner) if **inner == value.ty);
        if *payload != value.ty && !proved {
            return None;
        }
        let view = scope.local(local);
        scope.read = true;
        scope.acted = true;
        Some(if proved {
            format!("::{}::nullable_payload({view})", runtime::NAMESPACE)
        } else {
            emitter.temporal_read(&declared, &view, value.at)
        })
    }
}
