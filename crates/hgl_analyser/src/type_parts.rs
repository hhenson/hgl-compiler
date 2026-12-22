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
        ConstantValue::Unary(_, operand) | ConstantValue::Constructed { from: operand, .. } => {
            value_parts(operand)
        }
        ConstantValue::Binary(_, left, right) => {
            value_parts(left).saturating_add(value_parts(right))
        }
        ConstantValue::List(values) | ConstantValue::Tuple(values) => values
            .iter()
            .map(value_parts)
            .fold(0, usize::saturating_add),
        _ => 0,
    }
}

/// True when `value` names a generic value parameter, at any depth.
pub(crate) fn symbolic(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Parameter { .. } => true,
        ConstantValue::Unary(_, operand) | ConstantValue::Constructed { from: operand, .. } => {
            symbolic(operand)
        }
        ConstantValue::Binary(_, left, right) => symbolic(left) || symbolic(right),
        ConstantValue::List(values) | ConstantValue::Tuple(values) => values.iter().any(symbolic),
        _ => false,
    }
}

/// Parameters in a deferred integer key, using the ordinary constant walker.
pub(crate) fn key_parameters(key: &ConstantValue) -> HashSet<Location> {
    let found = std::cell::RefCell::new(HashSet::new());
    key.substituted(&|at| {
        found.borrow_mut().insert(at);
        None
    });
    found.into_inner()
}
