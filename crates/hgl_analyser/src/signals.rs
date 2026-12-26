//! Signals and inputs that may be left out in composition: what `values`
//! reads a graph's arguments and result with where a connection meets a
//! `signal`, or an input whose `?` marks omission (TYPE-12, TYPE-14).
//!
//! TYPE-12: "`signal` is a complete temporal input constraint with no
//! readable payload", so in a graph any connection is given to a
//! `signal`. An ordinary value is not: it is read where it is given.
//!
//! A `ref` parameter and a `ref` result need nothing here. FN-16: "The
//! mark is a mode ... and no part of the type (TYPE-12): a caller and the
//! type checker see the T after it. A connection of T is given to a `ref`
//! parameter, and a `ref` result is a connection of T to whoever reads
//! it", so either is held to its type as any connection is.

use crate::hir::TypePackArgument;
use crate::type_facts::stays_atomic;
use crate::types::{Argument, Type};

/// True when a connection of `given` is taken by a temporal place of
/// `expected` because it is a `signal`, or because a `?` that marks an
/// input that may be left out is no part of either
/// (`Type::omission_removed`). `admits` says whether a value of the
/// second type is one of the first, as `values` judges any place.
pub(crate) fn crosses(
    expected: &Type,
    given: &Type,
    admits: &dyn Fn(&Type, &Type) -> bool,
) -> bool {
    let (expected, given) = (expected.omission_removed(), given.omission_removed());
    match (expected, given) {
        // TYPE-12: a `signal` constrains an input to tick, and reads no
        // payload: any connection is one.
        (Type::Signal, _) => !matches!(given, Type::Unknown),
        // A connection that may have been left out, given where one that
        // may not is expected.
        (expected, given) => admits(expected, given),
    }
}

impl Type {
    /// The type under a `?` that marks a temporal input or a field
    /// that may be left out; any other type as it is. TYPE-14: on a
    /// type that is no ordinary value, such as `atomic<Quote>` or
    /// `dict<str, atomic<Quote>>`, the `?` marks omission and is no part
    /// of what is given or published. The analyser and a target both call
    /// this so that binding and schema selection agree.
    pub fn omission_removed(&self) -> &Type {
        self.omission_removed_with(&stays_atomic)
    }

    /// TYPE-14: the same shape check with the caller's proof that an
    /// atomic payload will remain atomic.
    pub(crate) fn omission_removed_with(&self, atomic: &impl Fn(&Type) -> bool) -> &Type {
        match self {
            Type::Nullable(inner) if non_ordinary_shape(inner, atomic) => inner,
            other => other,
        }
    }
}

/// TYPE-12: a list, dictionary or tuple with a non-ordinary child is
/// non-ordinary. Dictionary keys are ordinary, and a delta is ordinary
/// regardless of its operand. Named types require their declarations.
fn non_ordinary_shape(ty: &Type, atomic: &impl Fn(&Type) -> bool) -> bool {
    match ty {
        Type::Signal | Type::RollingWindow { .. } => true,
        // TYPE-9: an unresolved atomic payload can normalize to a scalar,
        // so it cannot decide that the enclosing `?` only marks omission.
        Type::Atomic(payload) => atomic(payload),
        Type::List { element, .. } | Type::Dict { value: element, .. } => {
            non_ordinary_shape(element, atomic)
        }
        Type::Tuple(elements) => elements
            .iter()
            .any(|element| non_ordinary_shape(element, atomic)),
        _ => false,
    }
}

/// True for `signal`, and for `signal?`, whose `?` marks only that the
/// input may be left out (TYPE-14). TYPE-12: a signal is part of no other
/// type, so a connection of either is no entry of a tuple or a list, and
/// decides no field's type parameter (TYPE-5, EXPR-8, EXPR-9).
pub(crate) fn is_signal(ty: &Type) -> bool {
    matches!(ty.omission_removed(), Type::Signal)
}

/// True when an instance with these generic arguments and type packs binds
/// a type parameter, or an entry of a pack, to `signal` or `signal?`
/// (GEN-7 I11, GEN-10).
pub(crate) fn binds_signal(generics: &[Argument], type_packs: &[TypePackArgument]) -> bool {
    generics
        .iter()
        .any(|argument| matches!(argument, Argument::Type(ty) if is_signal(ty)))
        || type_packs
            .iter()
            .any(|pack| pack.types.iter().any(is_signal))
}
