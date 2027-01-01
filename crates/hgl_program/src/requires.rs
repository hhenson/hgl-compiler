//! The condition of a `requires` clause as a typed tree (GEN-3, GEN-15).
//!
//! A clause is written as terms of the body tree. [`Requires`] says what those
//! terms mean: which types and constants it compares, and how the comparisons
//! are joined. The analyser's `signatures` pass reads each clause once, where
//! the signatures are read, into [`Module::requires`](crate::Module::requires):
//!
//! ```text
//! requires T in {i64, f64} && N != 3
//!     --read-->  All([OneOf(T, [i64, f64]), Not(SameValue(N, 3))])
//! ```
//!
//! A form that the tree does not hold yet is [`Requires::Unread`]. Nothing here
//! says whether a condition holds: that takes the arguments of a call.

use crate::body::Site;
use crate::types::{ConstantValue, Type};

/// What a `requires` clause, or a part of one, asks.
///
/// The types and constants are those the declaration writes, with its own
/// generic parameters in them.
#[derive(Debug, Clone)]
pub enum Requires {
    /// `a && b && c`: each holds. The parts are in written order, which is the
    /// order they are judged in (GEN-15).
    All(Vec<Requires>),
    /// `a || b || c`: one holds, the parts in written order.
    Any(Vec<Requires>),
    /// `!a`, and `a != b` as the negation of `a == b`.
    Not(Box<Requires>),
    /// `T == list<i64>`: the two are one type.
    SameType(Type, Type),
    /// `N == 3`: the two constants are equal by the language's `==`. Each is as
    /// that `==` reads it beside the other: `.slow` is a member of the enum of
    /// the other side (TYPE-7). Of a `Type` parameter, `K == i64`, the type
    /// beside it is a [`ConstantValue::Type`] (TYPE-18).
    SameValue(ConstantValue, ConstantValue),
    /// `T in {i64, f64}`, `M in {.fast, .slow}`: the first is one of those
    /// listed. All are types, or all are values.
    OneOf(Operand, Vec<Operand>),
    /// `T is Shape`: the first is the second or inherits from it (GEN-3).
    Is(Type, Type),
    /// A form that is not read into the tree, or one that is in error, by where
    /// it is written. Its terms in the body tree still say what it asks.
    Unread(Site),
}

/// One side of a membership.
#[derive(Debug, Clone)]
pub enum Operand {
    /// A type.
    Type(Type),
    /// A compile-time constant.
    Value(ConstantValue),
}
