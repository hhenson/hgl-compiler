//! TYPE-18 identities that checked declarations and their concrete instances
//! require in struct fields and inherited types, read from the program's table.
//! `layout_applications` fills the table from the instance set of a lowering,
//! before emission; targets only look up the resulting identities.

use hgl_diagnostics::Location;

use crate::declared::{names_one_of, substitute_within};
use crate::program_tables::QueryKey;
use crate::{Argument, ConstantValue, Detail, GenericKind, NamedKind, Program, Type};

/// The key of the query at `at` under `arguments`; `None` where an argument has
/// no identity yet.
pub(crate) fn query_key(at: Location, arguments: &[(Location, Argument)]) -> Option<QueryKey> {
    let keys = arguments
        .iter()
        .map(|(parameter, argument)| {
            let key = match argument {
                Argument::Type(ty) => format!("T:{}", ty.identity()?),
                Argument::Constant(c) => format!("V:{}", c.value.key()?),
                Argument::NoResult => "no-result".to_owned(),
            };
            Some((*parameter, key))
        })
        .collect::<Option<Vec<_>>>()?;
    Some((at, keys))
}

impl Program {
    /// The type of each field the struct `ty` has, in the struct's
    /// order, with the generic arguments `ty` gives in place of the
    /// struct's parameters. TYPE-4: "So has a struct's own field, with
    /// the arguments the struct is given: the `value: T` of a
    /// `Box<i64?>` is optional." `None` where `ty` is no struct. A field
    /// whose type still names a parameter of the struct, one that is
    /// given no argument, is not known, [`Type::Unknown`].
    pub fn field_types(&self, ty: &Type) -> Option<Vec<Type>> {
        let Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } = ty
        else {
            return None;
        };
        let Some(Detail::Struct(read)) = self.modules.get(*module)?.details.get(*declaration)
        else {
            return None;
        };
        let map: Vec<(Location, &Argument)> = read.single_arguments(arguments);
        if read
            .generics
            .iter()
            .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        {
            return Some(
                self.specialized_members(read, arguments)
                    .unwrap_or_else(|| vec![Type::Unknown; read.members.len()]),
            );
        }
        let own: Vec<Location> = read.generics.iter().map(|generic| generic.at).collect();
        Some(
            read.members
                .iter()
                .map(|member| {
                    let ty = self.checked_layout_type(&member.ty, &map);
                    if names_one_of(&ty, &own) {
                        Type::Unknown
                    } else {
                        ty
                    }
                })
                .collect(),
        )
    }

    fn checked_layout_identity(
        &self,
        at: Location,
        arguments: &[(Location, Argument)],
    ) -> Option<Type> {
        let values = self.layout_queries.0.get()?;
        let key = query_key(at, arguments)?;
        values.read().unwrap().get(&key).cloned()
    }

    /// Apply generic arguments to a layout type using only identities already
    /// checked for this application (GEN-2, TYPE-18).
    pub fn checked_layout_type(&self, ty: &Type, arguments: &[(Location, &Argument)]) -> Type {
        self.resolve_query_types(substitute_within(ty, arguments), &|at, args| {
            self.checked_layout_identity(at, args)
        })
    }

    /// The already-checked Type tag in a struct layout. Open applications
    /// retain the query and its bindings for generic target templates.
    pub fn checked_layout_query(
        &self,
        value: &ConstantValue,
        arguments: &[(Location, &Argument)],
    ) -> ConstantValue {
        self.project_query(value, arguments, &|at, args| {
            self.checked_layout_identity(at, args)
        })
    }
}
