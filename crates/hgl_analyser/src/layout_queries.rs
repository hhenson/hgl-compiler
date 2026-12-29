//! TYPE-18 identities that checked declarations and their concrete instances
//! require in struct fields and inherited types, read from the program's table.
//! `layout_applications` fills the table from the instance set of a lowering,
//! before emission; targets only look up the resulting identities.

use crate::declared::MemberTypes;
use crate::substitution::Specialization;
use easy_ext::ext;
use hgl_diagnostics::Location;

use crate::declared::{names_one_of, splits_pack, substitute_within};
use crate::program_tables::QueryKey;
use crate::{Argument, ConstantValue, Detail, GenericKind, NamedKind, Program, StructType, Type};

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

/// A struct's layout for later stages.
#[ext(LayoutChecks)]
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
            widths,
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
                self.specialized_members(read, arguments, widths.as_deref())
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

    /// Apply generic arguments to a layout type using only identities already
    /// checked for this application (GEN-2, TYPE-18).
    pub fn checked_layout_type(&self, ty: &Type, arguments: &[(Location, &Argument)]) -> Type {
        self.resolve_query_types(substitute_within(ty, arguments), &|at, args| {
            self.checked_layout_identity(at, args)
        })
    }

    /// `ty`, written in the struct `read` as a member's type or a parent,
    /// with the struct's generic `arguments` in place, a type pack's among
    /// them (GEN-10), as [`Program::checked_layout_type`] has a type's.
    /// `None` where the arguments cannot be put in place.
    pub fn checked_struct_type(
        &self,
        read: &StructType,
        arguments: &[Argument],
        ty: &Type,
    ) -> Option<Type> {
        self.checked_struct_type_in(read, arguments, None, ty)
    }

    /// TYPE-3, GEN-10d: project through the split of the applied struct.
    pub fn checked_struct_type_in(
        &self,
        read: &StructType,
        arguments: &[Argument],
        widths: Option<&[usize]>,
        ty: &Type,
    ) -> Option<Type> {
        let placed = self.placed_in(read, arguments, widths, ty)?;
        Some(self.resolve_query_types(placed, &|at, args| self.checked_layout_identity(at, args)))
    }

    /// True where a type pack passed on among `arguments` can give an
    /// argument to a parameter of `read` that is no pack, so that which
    /// argument that parameter takes is not known (GEN-10).
    pub fn splits_pack(&self, read: &StructType, arguments: &[Argument]) -> bool {
        splits_pack(read, arguments, &|at| self.is_type_pack(at))
    }

    /// The checked Type or boxed value tag in a struct layout. Open applications
    /// retain the query and its bindings for generic target templates.
    pub fn checked_layout_query(
        &self,
        value: &ConstantValue,
        arguments: &[(Location, &Argument)],
    ) -> ConstantValue {
        self.project_constant(value, arguments, &|descriptor| {
            self.project_query(descriptor, arguments, &|at, args| {
                self.checked_layout_identity(at, args)
            })
        })
    }
}

/// The identity of a layout.
#[ext(LayoutIdentity)]
impl Program {
    fn checked_layout_identity(
        &self,
        at: Location,
        arguments: &[(Location, Argument)],
    ) -> Option<Type> {
        let values = self.layout_queries.0.get()?;
        let key = query_key(at, arguments)?;
        values.read().unwrap().get(&key).cloned()
    }
}
