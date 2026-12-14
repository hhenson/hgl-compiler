//! The `field_types(S)` view of a struct's field types (GEN-10). Part of
//! the `requires` checks ([`super`]): what the view of a type is, where
//! it is written, and which requirements its `each` makes known in a
//! loop over the struct's fields.

use crate::values::SourceUse;

use crate::FIELD_TYPES;
use crate::program::Program;
use crate::types::{Detail, NamedKind, Type};

/// The view name and the type's name in a `field_types(S)` form, the
/// iterable of an `each` or an `any`.
pub(in crate::values) fn field_view(source: SourceUse) -> Option<(SourceUse, SourceUse)> {
    let (view, subject) = super::view_operands(source)?;
    (view.bare_name() == Some(FIELD_TYPES)).then_some((view, subject))
}

/// Whether a quantifier ranges over field types (GEN-10).
pub(in crate::values) fn over_fields(node: &SourceUse) -> bool {
    node.quantifier().is_some() && node.iteration_domain().and_then(field_view).is_some()
}

/// GEN-10: the view of `ty`. `Some(Some(types))` for a struct: the
/// declared type of each field, a parent's first, in the order a loop
/// over the struct takes them (CTRL-15), each with the struct's generic
/// arguments in place (TYPE-4). `Some(None)` for a type that is no
/// struct, over which neither quantifier holds. `None` where the type
/// is not known.
pub(in crate::values) fn field_types(program: &Program, ty: &Type) -> Option<Option<Vec<Type>>> {
    match ty {
        Type::Unknown | Type::Parameter { .. } | Type::PackMember { .. } => None,
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            arguments,
            ..
        } => {
            let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration)
            else {
                return None;
            };
            // A type pack takes the arguments its neighbours leave
            // (GEN-10): `Packed<i64, bool>` gives `Ts` both.
            Some(Some(program.specialized_members(read, arguments)?))
        }
        _ => Some(None),
    }
}
