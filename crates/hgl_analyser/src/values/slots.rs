//! Which argument of a call takes which parameter or field (EXPR-2, TYPE-5), and what is checked of it.

use crate::body::TokenSite;
use crate::hir;
use crate::hir::Expr;
use crate::type_facts::names_parameter;
use crate::types::{Pack, Parameter, Type};
use crate::values::SourceUse;

/// What takes the arguments of a call.
///
/// `#[derive(Clone, Copy, PartialEq)]` asks the compiler to write the
/// code that copies one of these and compares two of them.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Takes {
    /// The parameters of a function: positional arguments, then named
    /// ones (EXPR-2).
    Parameters,
    /// The fields of a struct: named arguments only (TYPE-5).
    Fields,
}

impl Takes {
    /// The word a message uses for one of them.
    pub(super) fn noun(self) -> &'static str {
        match self {
            Takes::Parameters => "parameter",
            Takes::Fields => "field",
        }
    }
}

/// An argument tied to a place before its value is read.
pub(super) struct Assigned {
    /// The index of its parameter or field.
    pub(super) slot: Option<usize>,
    /// The position and key within the capture when the slot is a pack.
    pub(super) pack: Option<(usize, hir::PackKey)>,
    /// Its source name, where it has one.
    pub(super) name: Option<TokenSite>,
    /// The value written by the call.
    pub(super) value: SourceUse,
    /// The source key and typed read for an entry supplied by a spread.
    pub(super) forwarded: Option<(hir::PackKey, Expr)>,
}

impl Assigned {
    /// The supplied name, whether written in this call or forwarded.
    pub(super) fn name_text(&self) -> Option<&str> {
        self.name
            .as_ref()
            .map(|token| token.text.as_ref())
            .or_else(|| match &self.forwarded {
                Some((hir::PackKey::Name(name), _)) => Some(name),
                _ => None,
            })
    }
}

/// Whether a call that gives this parameter nothing is rejected.
///
/// UNIT-8: "A parameter whose type is written `T?` needs no default to be
/// omitted." "A `var` parameter is the exception: it is always given,
/// whatever its type" (FN-15).
pub(super) fn must_be_given(parameter: &Parameter) -> bool {
    parameter.var || !parameter.has_default && !matches!(parameter.ty, Type::Nullable(_))
}

/// What an argument may be given to: a parameter of a function, or a
/// field of a struct.
pub(super) struct Slot<'a> {
    /// Its name.
    pub(super) name: &'a str,
    /// True for a parameter that only a call's braces can name (FN-18).
    pub(super) configuration: bool,
    /// True for a parameter declared `const` (FN-1).
    pub(super) constant: bool,
    /// Its type; not known when it names a generic parameter that
    /// nothing has given an argument.
    pub(super) ty: Type,
    /// True when a call that gives it nothing is rejected.
    pub(super) required: bool,
    /// The pack it is, when it is one (FN-8).
    pub(super) pack: Option<Pack>,
    /// How many arguments the pack takes (GEN-10).
    pub(super) pack_bounds: (u64, Option<u64>),
    /// Where the types a call writes for the pack expand a pack of the
    /// caller's, the least and the greatest that pack may hold: the
    /// arguments written out are as many for each (GEN-29a).
    pub(super) written_out: Option<(u64, Option<u64>)>,
    /// The generic parameter of a heterogeneous pack, when it has one.
    pub(super) type_pack: Option<usize>,
    /// True for a parameter of a `const fn`: a trace given to it is the
    /// list of its publications there (TST-16).
    pub(super) listed: bool,
    /// True where a written `null` is the argument left out
    /// ([`null_is_omission`]).
    pub(super) omits_null: bool,
    /// True for a parameter declared an unsized `list<V>` or `list<V>?`,
    /// or decided as one before the call's arguments are read: it takes a
    /// list of any size, and one an argument decided does not (TYPE-10,
    /// GEN-2b).
    pub(super) any_size: bool,
}

/// UNIT-8: "For an optional signal input, writing `null` is equivalent to
/// omission (TYPE-14), and so it is for any temporal parameter whose type is
/// a `V?` of a V that is no ordinary value type". Such an argument takes its
/// place, so that one after it keeps its own, and then gives no value. For
/// an ordinary `T?` a written `null` is a value.
pub(super) fn null_is_omission(parameter: &Parameter) -> bool {
    !parameter.constant
        && parameter.pack.is_none()
        && (marks_omission(&parameter.ty) || parameter.ty == Type::Signal && parameter.has_default)
}

/// True for a `V?` whose `?` marks only that the input may be left out
/// (TYPE-14). TYPE-9: a generic atomic can normalize to an ordinary
/// type after substitution, so its null has to wait.
pub(super) fn marks_omission(ty: &Type) -> bool {
    ty.omission_removed() != ty && !names_parameter(ty)
}

/// True for an unsized `list<V>` or a `list<V>?` of one (TYPE-10).
pub(super) fn takes_any_size(ty: &Type) -> bool {
    matches!(present(ty), Type::List { size: None, .. })
}

/// The type of a value that is there: the `T` of a `T?`, or `ty` itself.
pub(super) fn present(ty: &Type) -> &Type {
    match ty.omission_removed() {
        Type::Nullable(payload) => payload,
        present => present,
    }
}

impl Slot<'_> {
    /// True for a slot counted when arguments are given by position: no pack
    /// and no configuration (EXPR-2, FN-18). Whether a call takes any by
    /// position is for [`Takes`].
    pub(super) fn takes_position(&self) -> bool {
        !self.configuration && self.pack.is_none()
    }
}
