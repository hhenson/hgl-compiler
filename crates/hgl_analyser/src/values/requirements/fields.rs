//! The `field_types(S)` view of a struct's field types (GEN-10). Part of
//! the `requires` checks ([`super`]): what the view of a type is, where
//! it is written, and which requirements its `each` makes known in a
//! loop over the struct's fields.

use hgl_parser::{SyntaxKind, SyntaxNode, SyntaxToken};

use crate::program::Program;
use crate::syntax::{FIELD_TYPES, child, name_token, ungrouped};
use crate::types::{Argument, Detail, NamedKind, Type};
use crate::values::inference::fixed;

/// The view name and the type's name in a `field_types(S)` form, the
/// iterable of an `each` or an `any`.
pub(in crate::values) fn field_view(source: SyntaxNode) -> Option<(SyntaxToken, SyntaxToken)> {
    let source = ungrouped(source);
    if source.kind() != SyntaxKind::CallExpr {
        return None;
    }
    let callee = child(&source, SyntaxKind::NameExpr)?;
    let view = name_token(&callee)?;
    if view.text() != FIELD_TYPES || child(&callee, SyntaxKind::QualifiedName).is_some() {
        return None;
    }
    let mut arguments = child(&source, SyntaxKind::ArgList)?.children();
    let argument = arguments.next()?;
    if argument.kind() != SyntaxKind::Arg || arguments.next().is_some() {
        return None;
    }
    let subject = ungrouped(argument.children().next()?);
    if subject.kind() != SyntaxKind::NameExpr
        || child(&subject, SyntaxKind::QualifiedName).is_some()
    {
        return None;
    }
    Some((view, name_token(&subject)?))
}

/// Whether `node` is an `each` or `any` over `field_types(S)`.
pub(in crate::values) fn over_fields(node: &SyntaxNode) -> bool {
    matches!(
        node.kind(),
        SyntaxKind::ConstraintEach | SyntaxKind::ConstraintAny
    ) && node.children().next().and_then(field_view).is_some()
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
            let map: Vec<(hgl_diagnostics::Location, &Argument)> =
                fixed(&read.generics).zip(arguments).collect();
            Some(Some(
                read.members
                    .iter()
                    .map(|member| program.specialize_type(&member.ty, &map))
                    .collect(),
            ))
        }
        _ => Some(None),
    }
}
