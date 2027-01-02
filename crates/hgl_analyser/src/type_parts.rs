//! Inspect the parts of types and constant keys for declaration checks
//! and for the size checks that run during typing (layer 6).

use std::collections::HashSet;

use hgl_diagnostics::Location;

use crate::types::{ConstantValue, Type};

/// How many parts, types and constants and the values inside them, a
/// struct application followed may have, a string counting a part for
/// each byte. A struct may apply itself with an argument that doubles at
/// each depth, `Grow<[N, N]>` in `Grow<N>` or `Grow<S + S>` in `Grow<const
/// S: str>`, and an application past this is not followed.
const PARTS: usize = 4096;

/// True when `ty` has more than [`PARTS`] parts: types, constants, the
/// values inside a constant that is a list, a tuple or an expression,
/// and the bytes of a string. Counting stops once past it.
pub(crate) fn too_large(ty: &Type) -> bool {
    // `Cell` lets the two counting closures, which `any_part` takes as
    // shared references, add to one count.
    let count = std::cell::Cell::new(0usize);
    ty.any_part(
        &|_| {
            count.set(count.get() + 1);
            count.get() > PARTS
        },
        &|constant| {
            count.set(count.get().saturating_add(value_parts(&constant.value)));
            count.get() > PARTS
        },
    )
}

/// How many values `value` is made of, itself included, a string
/// counting one for each of its bytes too: the parts that may grow where
/// a struct applies itself.
fn value_parts(value: &ConstantValue) -> usize {
    1 + match value {
        ConstantValue::Str(text) => text.len(),
        ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand, _)
        | ConstantValue::Boxed(_, operand, _)
        | ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Octets { read: operand, .. }
        | ConstantValue::Constructed { from: operand, .. } => value_parts(operand),
        ConstantValue::Binary(_, left, right) | ConstantValue::Entry(left, right, _) => {
            value_parts(left).saturating_add(value_parts(right))
        }
        ConstantValue::Choice(parts) => {
            parts.iter().map(value_parts).fold(0, usize::saturating_add)
        }
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values
            .iter()
            .map(value_parts)
            .fold(0, usize::saturating_add),
        _ => 0,
    }
}

/// Collect generic value parameters referenced by `value`, matching the
/// sub-values walked by constant substitution.
fn collect_parameters(value: &ConstantValue, found: &mut HashSet<Location>) {
    match value {
        ConstantValue::Parameter { at, .. } => {
            found.insert(*at);
        }
        ConstantValue::Boxed(_, inner, _)
        | ConstantValue::BoxRead(_, inner)
        | ConstantValue::Compared(inner, _)
        | ConstantValue::PackKeyMembership { key: inner, .. }
        | ConstantValue::Unary(_, inner)
        | ConstantValue::Field(inner, _, _)
        | ConstantValue::Constructed { from: inner, .. } => collect_parameters(inner, found),
        ConstantValue::Binary(_, left, right)
        | ConstantValue::RangeLength(left, right)
        | ConstantValue::Entry(left, right, _) => {
            collect_parameters(left, found);
            collect_parameters(right, found);
        }
        ConstantValue::Choice(parts) => {
            let [guard, then, otherwise] = &**parts;
            match guard {
                ConstantValue::Bool(true) => collect_parameters(then, found),
                ConstantValue::Bool(false) => collect_parameters(otherwise, found),
                _ => {
                    collect_parameters(guard, found);
                    collect_parameters(then, found);
                    collect_parameters(otherwise, found);
                }
            }
        }
        ConstantValue::Struct(_, fields) => {
            for (_, field) in fields {
                collect_parameters(field, found);
            }
        }
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => {
            for item in values {
                collect_parameters(item, found);
            }
        }
        _ => {}
    }
}

/// Parameters in a deferred integer key.
pub(crate) fn key_parameters(key: &ConstantValue) -> HashSet<Location> {
    let mut found = HashSet::new();
    collect_parameters(key, &mut found);
    found
}
