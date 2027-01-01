//! The Rust types of ordinary values (TYPE-1, TYPE-5, TYPE-14): what a local, a
//! parameter, a result of a value function and a constant hold. Part of the writer of
//! value code. A connection has another set of types (`composites`, `collections`).
//!
//! ```text
//! i64?                      Option<i64>
//! list<T>, list<T, 3>       Vec<T>
//! set<T>                    Vec<T>, each member once
//! dict<K, V>                Vec<(K, V)>, each key once
//! struct { a: A, b: B }     Both<A, Both<B, ()>>
//! tuple<A, B>               the same
//! error, and its context    CapturedError
//! result<T, error>          Outcome<T>
//! ```
//!
//! No type is generated for a struct, so any crate can name one. Each of these holds
//! any other. Dictionary keys are scalar, and sets also hold lists of supported keys.

use hgl_analyser::{NamedKind, PartEqualities, Program, Scalar, Type};
use hgl_lower::types::fields_of;
use hgl_lower::wire::shape::abstract_type;

use crate::collections::Keyed;
use crate::composites::{ERROR, OUTCOME, PATH};
use crate::graphs::{STR, scalar_type};

/// The Rust type of a `bytes`.
pub(super) const BYTES: &str = "::std::vec::Vec<u8>";
/// That of a member of an enum of the program, by its place.
pub(super) const MEMBER: &str = "usize";

/// The most types that one is made of. A struct can hold another twice at each of many
/// depths, and one that holds itself has no end (TYPE-6).
const PARTS: usize = 1024;
/// How deep one may be. Rust has a limit of its own.
const DEPTH: usize = 64;

/// The form of an ordinary value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Repr {
    /// A scalar, by its Rust type.
    Scalar(&'static str),
    /// ERR-2. A success with a scalar, or a failure as data. A checked read is one
    /// too (ERR-14).
    Checked(&'static str),
    /// ERR-4. An `error`, or the context of one.
    Error,
    /// A nullable.
    Optional(Box<Repr>),
    /// A list, of a fixed length too, or a set.
    Elements(Box<Repr>),
    /// The entries of a dictionary.
    Entries(Box<Repr>, Box<Repr>),
    /// The fields of a struct or the positions of a tuple.
    Parts(Vec<Repr>),
    /// The change of a set or a dictionary (TYPE-16).
    Delta(Keyed),
    /// The engine's form of a composite, for the result of a node and what it is
    /// made of (`composites`). It is only expected: no local has it.
    Composite,
}

impl Repr {
    /// The form of `ty`. `None` for a type that is not written: an abstract or a
    /// recursive struct, an unsupported result or atomic payload, and what holds one of them.
    pub(super) fn of(program: &Program, ty: &Type) -> Option<Self> {
        let mut left = PARTS;
        let repr = Self::read(program, ty, &mut left)?;
        (repr.depth() <= DEPTH).then_some(repr)
    }

    fn read(program: &Program, ty: &Type, left: &mut usize) -> Option<Self> {
        *left = left.checked_sub(1)?;
        Some(match ty {
            Type::Result { value, error } if **error == Type::Error => {
                Self::Checked(scalar_type(value)?)
            }
            Type::Error | Type::ErrorContext => Self::Error,
            Type::Nullable(inner) => Self::Optional(Box::new(Self::read(program, inner, left)?)),
            Type::List { element, .. } => {
                Self::Elements(Box::new(Self::read(program, element, left)?))
            }
            Type::Set(member) => Self::Elements(set_key(member, left)?),
            Type::Dict { key: of, value } => {
                Self::Entries(key(of)?, Box::new(Self::read(program, value, left)?))
            }
            Type::Delta(of) => Self::Delta(Keyed::of(of)?),
            Type::Tuple(positions) => Self::Parts(
                positions
                    .iter()
                    .map(|ty| Self::read(program, ty, left))
                    .collect::<Option<_>>()?,
            ),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } if !abstract_type(program, ty) => {
                let mut parts = Vec::new();
                for (_, field) in fields_of(program, ty)? {
                    // TYPE-9. The field of an ordinary value holds the payload.
                    let field = program.equality_field_type(&field);
                    parts.push(Self::read(program, &field, left)?);
                }
                Self::Parts(parts)
            }
            ty => Self::Scalar(scalar(ty)?),
        })
    }

    fn depth(&self) -> usize {
        match self {
            Self::Scalar(_) | Self::Checked(_) | Self::Error | Self::Delta(_) | Self::Composite => {
                1
            }
            Self::Optional(of) | Self::Elements(of) => 1 + of.depth(),
            Self::Entries(key, value) => 1 + key.depth().max(value.depth()),
            // A part is one deeper than the part before it.
            Self::Parts(parts) => {
                let depths = parts.iter().enumerate();
                let depths = depths.map(|(before, part)| before + 1 + part.depth());
                depths.max().unwrap_or(1)
            }
        }
    }

    /// The Rust type.
    pub(super) fn text(&self) -> String {
        match self {
            Self::Scalar(ty) => (*ty).into(),
            Self::Checked(ty) => format!("{OUTCOME}<{ty}>"),
            Self::Error => ERROR.into(),
            Self::Optional(of) => format!("::std::option::Option<{}>", of.text()),
            Self::Elements(of) => format!("::std::vec::Vec<{}>", of.text()),
            Self::Entries(key, value) => {
                format!("::std::vec::Vec<({}, {})>", key.text(), value.text())
            }
            Self::Parts(parts) => parts.iter().rev().fold("()".to_owned(), |rest, part| {
                format!("{PATH}::Both<{}, {rest}>", part.text())
            }),
            Self::Delta(of) => of.value("Delta"),
            Self::Composite => unreachable!("no type of its own has this form"),
        }
    }

    /// Whether Rust copies a local of it where that is read.
    pub(super) fn copied(&self) -> bool {
        match self {
            Self::Scalar(ty) => !matches!(*ty, STR | BYTES),
            Self::Optional(of) => of.copied(),
            _ => false,
        }
    }
}

/// The form of a member of a set or a key of a dictionary.
fn key(ty: &Type) -> Option<Box<Repr>> {
    scalar(ty).map(|ty| Box::new(Repr::Scalar(ty)))
}

/// COLL-11. An ordinary list key compares its entries and needs a Rust hash
/// for set literals. The scalar set path retains its existing restrictions.
fn set_key(ty: &Type, left: &mut usize) -> Option<Box<Repr>> {
    match ty {
        Type::List { element, .. } => {
            *left = left.checked_sub(1)?;
            if **element == Type::Scalar(Scalar::F64) {
                return None;
            }
            Some(Box::new(Repr::Elements(set_key(element, left)?)))
        }
        _ => key(ty),
    }
}

/// The Rust type of a scalar, a `bytes` or a member of an enum.
fn scalar(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Named {
            kind: NamedKind::Enum,
            ..
        } => Some(scalar_type(ty).unwrap_or(MEMBER)),
        Type::Scalar(Scalar::Bytes) => Some(BYTES),
        _ => scalar_type(ty),
    }
}
