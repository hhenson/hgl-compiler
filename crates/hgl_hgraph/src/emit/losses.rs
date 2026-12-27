//! What a delta written out takes from a nullable struct that the target
//! cannot write (TYPE-16i). Part of the transpiler, the last stage.
//!
//! It reads the value code of a publication: a return, an assignment to
//! `out`, a yield and a trace's cell. The forms of a nullable connection are
//! the `nullables` family's.

use hgl_analyser::ConstInputs;
use hgl_analyser::hir::{Expr, ExprKind};
use hgl_analyser::{NamedKind, Program, Type};
use hgl_diagnostics::Location;
use hgl_lower::types::fields_of;

use super::{Emitter, reasons};

/// Where `value`, a delta written out and published to a place of the type `ty`,
/// removes a field of a nullable struct, or of a struct inside one (TYPE-16i): the nullable is held whole at one endpoint, which keeps no part's
/// validity (TYPE-9). `whole` is true inside such a nullable. A delta or a name that
/// only the run gives is not looked into: the library fails on it
/// (`apply_whole_delta`).
fn lost_field(program: &Program, ty: &Type, value: &Expr, whole: bool) -> Option<Location> {
    if let Some(arms) = value.kind.branch_values() {
        return arms
            .into_iter()
            .find_map(|arm| lost_field(program, ty, arm, whole));
    }
    if let (ExprKind::Delta { arguments }, Type::Nullable(payload)) = (&value.kind, ty) {
        // TYPE-16g.3: a `delta<V>` stands where a `delta<V?>` is expected.
        return match &value.ty {
            Type::Delta(of) if matches!(**of, Type::Nullable(_)) => arguments
                .iter()
                .find_map(|given| lost_field(program, payload, &given.value, true)),
            _ => lost_field(program, payload, value, true),
        };
    }
    let property = |position: usize| match &value.kind {
        ExprKind::Delta { arguments } => arguments
            .iter()
            .find(|argument| argument.parameter == Some(position))
            .map(|argument| &argument.value),
        _ => None,
    };
    match ty {
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => {
            let fields = fields_of(program, ty)?;
            let inside = fields
                .iter()
                .enumerate()
                .find_map(|(at, (_, field))| lost_field(program, field, property(at)?, whole));
            if inside.is_some() || !whole {
                return inside;
            }
            // `removed` stands after the fields (TYPE-16i.7: a field of that
            // name has its place).
            constant_entry(program, property(fields.len())?)
        }
        Type::Tuple(positions) => {
            // TYPE-16d: a tuple written out may stand for the delta's `updated`.
            let updated = match &value.kind {
                ExprKind::Tuple(entries) => entries,
                _ => property(0).map_or(&[][..], entries),
            };
            updated
                .iter()
                .zip(positions)
                .find_map(|(entry, position)| lost_field(program, position, entry, whole))
        }
        Type::List { element: part, .. } | Type::Dict { value: part, .. } => {
            match &property(0)?.kind {
                ExprKind::Pairs(pairs) => pairs
                    .iter()
                    .find_map(|(_, entry)| lost_field(program, part, entry, whole)),
                _ => None,
            }
        }
        _ => None,
    }
}

/// Where `removed`, the property of a delta, names a field by a constant (UNIT-13): a
/// literal, a constant's name, an expression of them, or a generic value parameter,
/// which each instance gives. The analyser has judged that there is such a field.
fn constant_entry(program: &Program, removed: &Expr) -> Option<Location> {
    let constant = |value: &Expr| {
        matches!(value.kind, ExprKind::GenericValue { .. })
            || program.known_value(value, &[]).is_some()
    };
    // The set may be a constant itself, and is reported where it is read.
    let mut set = removed;
    while let ExprKind::Constant {
        module,
        declaration,
    } = set.kind
    {
        let constants = &program.modules[module].constants;
        set = &constants.get(declaration)?.as_ref()?.value;
    }
    let name = entries(set).iter().find(|name| constant(name))?;
    Some(if std::ptr::eq(set, removed) {
        name.at
    } else {
        removed.at
    })
}

/// The entries of `value`, a collection or a tuple written out.
fn entries(value: &Expr) -> &[Expr] {
    match &value.kind {
        ExprKind::Sequence(entries) | ExprKind::Tuple(entries) => entries,
        _ => &[],
    }
}

/// Reports a published `value` that takes a field from a nullable of
/// `result` ([`lost_field`]), and gives whether it did.
pub(super) fn refuses_lost_field(emitter: &mut Emitter, result: &Type, value: &Expr) -> bool {
    let Some(at) = lost_field(emitter.program, result, value, false) else {
        return false;
    };
    emitter.refuse(at, reasons::with(&reasons::NULLABLE_FIELD_LOSS, &[result]));
    true
}
