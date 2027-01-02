//! The Rust types of ordinary values (TYPE-1, TYPE-5, TYPE-14): what a local, a
//! parameter, a result of a value function and a constant hold. Part of the writer of
//! value code. A connection has another set of types (`composites`, `collections`).
//!
//! ```text
//! enum Side                 Member
//! i64?                      Option<i64>
//! delta<i64?>               Option<i64>, `None` where a null was published
//! list<T>, list<T, 3>       Vec<T>
//! set<T>                    Members<T>
//! dict<K, V>                Entries<K, V>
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

use crate::collections::{Entries, Keyed};
use crate::composites::{ERROR, OUTCOME, PATH, Shape, nullable_scalar};
use crate::graphs::{STR, single_type};

/// The Rust type of a `bytes`.
pub(super) const BYTES: &str = "::std::vec::Vec<u8>";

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
    /// ERR-2. A success with such a value, or a failure as data. A checked read is one
    /// too, also of the change of an input (ERR-14).
    Checked(Box<Repr>),
    /// ERR-4. An `error`, or the context of one.
    Error,
    /// A nullable.
    Optional(Box<Repr>),
    /// TYPE-16g. The change of a nullable, by its payload. Rust has it as the nullable, but
    /// its `None` is a null that was published, and that of a nullable is none at all.
    Published(Box<Repr>),
    /// A list, of a fixed length too.
    Elements(Box<Repr>),
    /// The members of a set.
    Members(Box<Repr>),
    /// The entries of a dictionary.
    Entries(Box<Repr>, Box<Repr>),
    /// The fields of a struct or the positions of a tuple.
    Parts(Vec<Repr>),
    /// The change of a set, a dictionary or a list that grows (TYPE-16).
    Delta(Keyed),
    /// That of a dictionary whose entries have parts, each a scalar.
    Moves(Entries),
    /// That of a struct, a tuple or a fixed list of scalars, as such an entry has it.
    Moved(Shape),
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

    /// That of the whole value of a set, a dictionary or a list.
    pub(super) fn whole(keyed: Keyed) -> Self {
        let held = |ty| Box::new(Self::Scalar(ty));
        match keyed {
            Keyed::Set(member) => Self::Members(held(member)),
            Keyed::List(element) => Self::Elements(held(element)),
            Keyed::Dict(key, value) => Self::Entries(held(key), held(value)),
        }
    }

    fn read(program: &Program, ty: &Type, left: &mut usize) -> Option<Self> {
        *left = left.checked_sub(1)?;
        Some(match ty {
            Type::Result { value, error } if **error == Type::Error => {
                Self::Checked(Box::new(Self::read(program, value, left)?))
            }
            Type::Error | Type::ErrorContext => Self::Error,
            Type::Nullable(inner) => Self::Optional(Box::new(Self::read(program, inner, left)?)),
            Type::List { element, .. } => {
                Self::Elements(Box::new(Self::read(program, element, left)?))
            }
            Type::Set(member) => Self::Members(Box::new(key_part(program, member, left)?)),
            Type::Dict { key: of, value } => Self::Entries(
                Box::new(key_part(program, of, left)?),
                Box::new(Self::read(program, value, left)?),
            ),
            Type::Delta(of) => match Keyed::of(program, of) {
                Some(keyed) => Self::Delta(keyed),
                // TYPE-16g. What was published, a null among them. A place that can be
                // without a change has a nullable around it.
                None if nullable_scalar(program, of).is_some() => {
                    match Self::read(program, of, left)? {
                        Self::Optional(payload) => Self::Published(payload),
                        _ => return None,
                    }
                }
                None => Self::moved(program, of, left)?,
            },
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
            ty => Self::Scalar(scalar(program, ty)?),
        })
    }

    /// What is expected of a value that is written to a part of the shape `shape`.
    pub(super) fn part(shape: &Shape) -> Self {
        match shape {
            Shape::Leaf(ty) => Self::Scalar(ty),
            Shape::Nullable(ty) => Self::Optional(Box::new(Self::Scalar(ty))),
            // As value code has it. What is written to it is a value that arrives.
            Shape::Rolling(_, arrives) => Self::Elements(Box::new(Self::part(arrives))),
            Shape::Members(_) | Shape::List(..) => Self::Composite,
        }
    }

    /// Whether it is a list of scalars, of enums or of the nullables of those.
    pub(super) fn is_leaf_list(&self) -> bool {
        let Self::Elements(of) = self else {
            return false;
        };
        match &**of {
            Self::Optional(of) | Self::Published(of) => matches!(**of, Self::Scalar(_)),
            of => matches!(of, Self::Scalar(_)),
        }
    }

    /// The change of `of`, which has parts or is a dictionary of what has. Of a part that
    /// has parts itself the engine's change does not say whether it is null, so one
    /// with such a part has no form here.
    fn moved(program: &Program, of: &Type, left: &mut usize) -> Option<Self> {
        let entries = Entries::of(program, of);
        let shape = match &entries {
            Some(entries) => entries.shape.clone(),
            None => Shape::of(program, of).filter(Shape::is_kept)?,
        };
        *left = left.checked_sub(shape.leaves().len())?;
        let change = entries.map_or_else(|| Self::Moved(shape.clone()), Self::Moves);
        shape.is_flat().then_some(change)
    }

    fn depth(&self) -> usize {
        match self {
            Self::Moves(Entries { shape, .. }) | Self::Moved(shape) => 1 + shape.depth(),
            Self::Scalar(_) | Self::Error | Self::Delta(_) | Self::Composite => 1,
            Self::Optional(of)
            | Self::Published(of)
            | Self::Elements(of)
            | Self::Members(of)
            | Self::Checked(of) => 1 + of.depth(),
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
            Self::Checked(of) => format!("{OUTCOME}<{}>", of.text()),
            Self::Error => ERROR.into(),
            Self::Optional(of) | Self::Published(of) => {
                format!("::std::option::Option<{}>", of.text())
            }
            Self::Elements(of) => format!("::std::vec::Vec<{}>", of.text()),
            Self::Members(of) => format!("{}::Members<{}>", crate::collections::PATH, of.text()),
            Self::Entries(key, value) => format!(
                "{}::Entries<{}, {}>",
                crate::collections::PATH,
                key.text(),
                value.text()
            ),
            Self::Parts(parts) => parts.iter().rev().fold("()".to_owned(), |rest, part| {
                format!("{PATH}::Both<{}, {rest}>", part.text())
            }),
            Self::Delta(of) => of.value("Delta"),
            Self::Moves(of) => of.delta(),
            Self::Moved(shape) => format!("{}::Change", shape.entry_parts()),
            Self::Composite => unreachable!("no type of its own has this form"),
        }
    }

    /// Whether Rust copies a local of it where that is read.
    pub(super) fn copied(&self) -> bool {
        match self {
            Self::Scalar(ty) => !matches!(*ty, STR | BYTES),
            Self::Optional(of) | Self::Published(of) => of.copied(),
            _ => false,
        }
    }

    /// The Rust of `written`, a literal that is no null, in this form: in a `Some` for each
    /// option around it.
    pub(super) fn present(&self, written: String) -> String {
        match self {
            Self::Optional(of) | Self::Published(of) => format!("Some({})", of.present(written)),
            _ => written,
        }
    }

    /// The Rust of `rust`, a value of the form `given`, where one of this form is expected.
    /// `None` where it is no such value.
    pub(super) fn takes(&self, given: &Self, rust: String) -> Option<String> {
        if self == given {
            return Some(rust);
        }
        Some(match (self, given) {
            // EXPR-5, NUM-1. The numeric conversion widens to f64.
            (Self::Scalar("f64"), Self::Scalar("i64")) => format!("({rust} as f64)"),
            // TYPE-14, TYPE-16g. A null stays a null: of a `T?` given where a change can be
            // absent, it is no change.
            (Self::Optional(wanted), Self::Optional(held)) => {
                let held = wanted.takes(held, "temp3".to_owned())?;
                format!("({rust}).map(|temp3| {held})")
            }
            // TIME-7. The change of a nullable, written where that is published.
            (Self::Optional(wanted), Self::Published(held)) if wanted == held => rust,
            // A `T?` is no change of one.
            (Self::Published(_), Self::Optional(_)) => return None,
            // TYPE-14. A T is a value where a `T?` is expected, and a `delta<V>` where a
            // `delta<V?>` is (TYPE-16g).
            (Self::Optional(wanted) | Self::Published(wanted), given) => {
                format!("Some({})", wanted.takes(given, rust)?)
            }
            _ => return None,
        })
    }
}

/// COLL-11, TYPE-1. Two keys are one where they have one type and the same parts at every
/// depth, whatever `==` the program declares. That is Rust's own `==` and hash of these
/// forms. A type that names the parts of its key has none here (TYPE-25).
fn key_part(program: &Program, ty: &Type, left: &mut usize) -> Option<Repr> {
    *left = left.checked_sub(1)?;
    Some(match ty {
        Type::Scalar(Scalar::F64) => return None,
        Type::Atomic(whole) => key_part(program, whole, left)?,
        Type::Nullable(inner) => Repr::Optional(Box::new(key_part(program, inner, left)?)),
        Type::List { element, .. } => Repr::Elements(Box::new(key_part(program, element, left)?)),
        Type::Tuple(positions) => Repr::Parts(
            positions
                .iter()
                .map(|ty| key_part(program, ty, left))
                .collect::<Option<_>>()?,
        ),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } if !abstract_type(program, ty) => {
            let fields = fields_of(program, ty)?.into_iter();
            let parts = fields
                .map(|(_, field)| key_part(program, &program.equality_field_type(&field), left));
            Repr::Parts(parts.collect::<Option<_>>()?)
        }
        ty => Repr::Scalar(scalar(program, ty)?),
    })
}

/// The Rust type of a scalar, a `bytes`, a `tenor` or a member of an enum. No connection
/// carries a `bytes` or a `tenor`: `graphs::scalar_type` has neither.
fn scalar(program: &Program, ty: &Type) -> Option<&'static str> {
    match ty {
        Type::Scalar(Scalar::Bytes) => Some(BYTES),
        Type::Scalar(Scalar::Tenor) => Some("::hgl_value_rules::tenors::Tenor"),
        _ => single_type(program, ty),
    }
}
