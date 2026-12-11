//! The `field_types(S)` view of a struct's field types (GEN-10). Part of
//! the `requires` checks ([`super`]): what the view of a type is, where
//! it is written, and which requirements its `each` makes known in a
//! loop over the struct's fields.

use hgl_parser::{SyntaxKind, SyntaxNode, SyntaxToken};

use hgl_diagnostics::Location;

use crate::FIELD_TYPES;
use crate::declared::{substitute_with_packs, weight};
use crate::program::Program;
use crate::syntax::{child, name_token, ungrouped};
use crate::types::{Argument, Constant, ConstantValue, Detail, GenericKind, NamedKind, Type};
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
    if subject.kind() != SyntaxKind::NameExpr {
        return None;
    }
    // `alias::Row` (UNIT-2): the name after the alias is the one bound.
    let name = match child(&subject, SyntaxKind::QualifiedName) {
        Some(qualified) => qualified
            .children_with_tokens()
            .filter_map(|element| element.into_token())
            .filter(|token| token.kind() == SyntaxKind::Ident)
            .last()?,
        None => name_token(&subject)?,
    };
    Some((view, name))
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
            // A type pack takes the arguments its neighbours leave, in
            // order (GEN-10): `Packed<i64, bool>` gives `Ts` both.
            let generics = &read.generics;
            let Some(pack) = generics
                .iter()
                .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            else {
                let map: Vec<(Location, &Argument)> = fixed(generics).zip(arguments).collect();
                return Some(Some(
                    read.members
                        .iter()
                        .map(|member| program.specialize_type(&member.ty, &map))
                        .collect(),
                ));
            };
            let after = generics.len() - pack - 1;
            let taken = arguments.len().checked_sub(pack + after)?;
            let types: Vec<Type> = arguments[pack..pack + taken]
                .iter()
                .map(|argument| match argument {
                    Argument::Type(ty) => Some(ty.clone()),
                    Argument::Constant(_) | Argument::NoResult => None,
                })
                .collect::<Option<_>>()?;
            let map: Vec<(Location, &Argument)> = generics[..pack]
                .iter()
                .map(|generic| generic.at)
                .zip(&arguments[..pack])
                .chain(
                    generics[pack + 1..]
                        .iter()
                        .map(|generic| generic.at)
                        .zip(&arguments[pack + taken..]),
                )
                .collect();
            let at = generics[pack].at;
            let heaviest = types.iter().map(weight).max().unwrap_or(1);
            // `Ts[key]` (GEN-17): the member at the key the struct's
            // arguments give, as a read of the field finds it.
            let indexed = |parameter: Location, _: &str, key: &Constant| match key.value {
                ConstantValue::Int(position) if parameter == at => usize::try_from(position)
                    .ok()
                    .and_then(|position| types.get(position).cloned()),
                _ => None,
            };
            Some(Some(
                read.members
                    .iter()
                    .map(|member| {
                        program.resolve_instance_type(substitute_with_packs(
                            &member.ty,
                            &map,
                            &indexed,
                            &|parameter| (parameter == at).then(|| types.clone()),
                            heaviest,
                        ))
                    })
                    .collect(),
            ))
        }
        _ => Some(None),
    }
}
