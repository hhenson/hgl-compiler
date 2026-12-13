//! The `field_types(S)` view of a struct's field types (GEN-10). Part of
//! the `requires` checks ([`super`]): what the view of a type is, where
//! it is written, and which requirements its `each` makes known in a
//! loop over the struct's fields.

use crate::values::SourceUse;
use hgl_diagnostics::Location;

use crate::FIELD_TYPES;
use crate::declared::{substitute_with_packs, weight};
use crate::program::Program;
use crate::types::{Argument, Constant, ConstantValue, Detail, GenericKind, NamedKind, Type};
use crate::values::inference::fixed;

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
