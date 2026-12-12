//! The categories a `requires` membership names (GEN-3): `struct`, the
//! concrete structs, `abstract struct`, the abstract ones, and `enum`.
//! The typing pass tests a type's category at a call with these, and
//! states what a declaration's requirement says of a generic parameter.

use crate::body::{Term, terms::Literal};
use crate::values::SourceUse;

use crate::program::{DeclarationKind, Program};
use crate::types::{NamedKind, Type};

/// A set of categories. GEN-3: "The two struct categories are disjoint",
/// so a type is in at most one of them, and a requirement for a struct of
/// either kind is the set of both.
///
/// The set is a bit mask: each category is one bit of the `u8`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Categories(u8);

impl Categories {
    /// `struct`: a struct that is not abstract (GEN-3).
    pub(crate) const STRUCT: Self = Self(1);
    /// `abstract struct`: an abstract struct (GEN-3).
    pub(crate) const ABSTRACT_STRUCT: Self = Self(2);
    /// `enum` (GEN-3).
    pub(crate) const ENUM: Self = Self(4);
    /// A struct of either kind: what `field_types(S)` has a view of and a
    /// field loop reads (GEN-10, CTRL-15).
    pub(crate) const ANY_STRUCT: Self = Self(1 | 2);

    /// The category a `ConstraintCategory` node writes.
    pub(crate) fn written(node: &SourceUse) -> Self {
        match node.term() {
            Term::Atom(Literal::Category(category)) if category.as_ref() == "enum" => Self::ENUM,
            Term::Atom(Literal::Category(category)) if category.as_ref() == "abstract struct" => {
                Self::ABSTRACT_STRUCT
            }
            _ => Self::STRUCT,
        }
    }

    /// The category of a resolved type: `Some(None)` for a type in none,
    /// a scalar or a native type, and `None` while the type is not known.
    pub(crate) fn of(program: &Program, ty: &Type) -> Option<Option<Self>> {
        match ty {
            Type::Unknown | Type::Parameter { .. } | Type::PackMember { .. } => None,
            Type::Named {
                kind: NamedKind::Enum,
                ..
            } => Some(Some(Self::ENUM)),
            Type::Named {
                kind: NamedKind::Struct,
                module,
                declaration,
                ..
            } => {
                let declared = &program.modules[*module].declarations[*declaration];
                Some(Some(
                    if declared.kind == DeclarationKind::Struct
                        && program
                            .typing_tree()
                            .store
                            .owner(declared.typing_owner())
                            .declaration
                            .abstract_struct
                    {
                        Self::ABSTRACT_STRUCT
                    } else {
                        Self::STRUCT
                    },
                ))
            }
            _ => Some(None),
        }
    }

    /// Every category in either set.
    pub(crate) fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// The categories in both sets.
    pub(crate) fn intersection(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    /// True when the set holds no category.
    pub(crate) fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// True when every category of `self` is in `other`.
    pub(crate) fn within(self, other: Self) -> bool {
        self.0 & !other.0 == 0
    }
}
