//! The Rust types of structs, tuples and lists of a fixed length (TYPE-5). Part
//! of the hgl-rust transpiler: `graphs` names the type of a connection by it, and
//! `nodes` the result and the inputs of a written node.
//!
//! The engine has one form for all of them, a list of the parts
//! (`hgl_engine::composite`):
//!
//! ```text
//! type                a node's output or input        a connection, a plain value
//! struct Quote        InPlace<..>, Group<..>          StructWire, Both<f64, Both<f64, ()>>
//! tuple<f64, bool>    of Both<Leaf<f64>, ..>          Both<Wire<f64>, ..>, Both<f64, ..>
//! list<f64, 3>        of Row<Leaf<f64>, 3>            [Wire<f64>; 3], Row<f64, 3>
//! atomic<Quote>       Both<f64, Both<f64, ()>>        Wire<..> of the plain value
//! ```
//!
//! None of these types is generated, so a crate can name one of a struct that
//! another module declares, whichever of the two is built first.

use hgl_analyser::{ConstantValue, NamedKind, Program, Type};
use hgl_lower::types::{fields_of, fixed_list_size};
use hgl_lower::wire::shape::abstract_type;

use crate::collections::{Entries, Keyed};
use crate::graphs::{CMP, scalar_type, single_type};
use crate::windows::Window;

/// Where the engine has the types.
pub(crate) const PATH: &str = "::hgl_engine::composite";

/// The most values that a composite holds, over all its depths. A struct can
/// hold another twice at each of many depths, and the text has a place for each.
const LEAVES: usize = 1024;

/// How deep the Rust type of one may be. A part is one deeper than the part
/// before it, and Rust has a limit of its own.
const DEPTH: usize = 64;

/// What a composite is made of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shape {
    /// A scalar, by its Rust type.
    Leaf(&'static str),
    /// The fields of a struct or the positions of a tuple, in their order.
    Members(Vec<Shape>),
    /// A list, by its element and its length. One that grows has no shape (TYPE-10).
    List(Box<Shape>, usize),
}

impl Shape {
    /// The shape of the struct, the tuple or the fixed list `ty`. `None` for any
    /// other type, and for one that is not written: one with no part, a generic or
    /// an abstract struct, a struct in a tuple or a list, one that holds another
    /// kind of type, and one that is too large.
    pub(crate) fn of(program: &Program, ty: &Type) -> Option<Self> {
        let mut leaves = LEAVES;
        let shape = Self::composite(program, ty, &mut leaves)?;
        (shape.depth() <= DEPTH).then_some(shape)
    }

    /// Whether the engine can have all of `parts`, the results of one selection or the null and
    /// the V of a nullable, as the members of one composite: it is held to the size of any other.
    pub(crate) fn fits(parts: impl Iterator<Item = Self>) -> bool {
        let whole = Self::Members(parts.collect());
        whole.depth() <= DEPTH && whole.size() <= LEAVES
    }

    /// How many leaves it has. Each shape that it is made of was counted before, so
    /// neither this nor a sum of them overflows.
    fn size(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Members(members) => members.iter().map(Self::size).sum(),
            Self::List(element, length) => element.size() * length,
        }
    }

    fn composite(program: &Program, ty: &Type, leaves: &mut usize) -> Option<Self> {
        match ty {
            Type::Named {
                kind: NamedKind::Struct,
                arguments,
                ..
            } if arguments.is_empty() && !abstract_type(program, ty) => {
                let fields = fields_of(program, ty)?.into_iter();
                let fields = fields.map(|(_, ty)| match ty {
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    } => Self::composite(program, &ty, leaves),
                    ty => Self::leaf(&ty, leaves),
                });
                Self::members(fields.collect::<Option<_>>()?)
            }
            Type::Tuple(positions) => {
                let positions = positions.iter();
                let positions = positions.map(|ty| Self::position(program, ty, leaves));
                Self::members(positions.collect::<Option<_>>()?)
            }
            Type::List { element, size } => {
                let ConstantValue::Int(length) = fixed_list_size(size.as_ref())?.value else {
                    return None;
                };
                let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
                let before = *leaves;
                let element = Self::position(program, element, leaves)?;
                // One element is counted. The others are as large.
                *leaves = (before - *leaves)
                    .checked_mul(length)
                    .and_then(|all| before.checked_sub(all))?;
                Some(Self::List(Box::new(element), length))
            }
            _ => None,
        }
    }

    /// A part of a tuple or a list, which holds no struct.
    fn position(program: &Program, ty: &Type, leaves: &mut usize) -> Option<Self> {
        match ty {
            Type::Tuple(_) | Type::List { .. } => Self::composite(program, ty, leaves),
            ty => Self::leaf(ty, leaves),
        }
    }

    fn leaf(ty: &Type, leaves: &mut usize) -> Option<Self> {
        *leaves = leaves.checked_sub(1)?;
        scalar_type(ty).map(Self::Leaf)
    }

    fn members(members: Vec<Self>) -> Option<Self> {
        (!members.is_empty()).then_some(Self::Members(members))
    }

    /// Whether each of its parts is a scalar.
    pub(crate) fn is_flat(&self) -> bool {
        let leaf = |part: &Self| matches!(part, Self::Leaf(_));
        match self {
            Self::Leaf(_) => false,
            Self::Members(members) => members.iter().all(leaf),
            Self::List(element, _) => leaf(element),
        }
    }

    /// How deep its Rust type is.
    pub(crate) fn depth(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Members(members) => {
                let depths = members.iter().enumerate();
                let depths = depths.map(|(before, member)| before + 1 + member.depth());
                depths.max().unwrap_or(0)
            }
            Self::List(element, _) => 1 + element.depth(),
        }
    }

    /// Whether a dictionary's entry can be one: the engine keeps and compares each
    /// scalar in it.
    pub(crate) fn is_kept(&self) -> bool {
        match self {
            Self::Leaf(ty) => *ty != CMP,
            Self::Members(members) => members.iter().all(Self::is_kept),
            Self::List(element, _) => element.is_kept(),
        }
    }

    /// The Rust that names what the engine does with such parts of an entry:
    /// `<P as EntryParts>`.
    pub(crate) fn entry_parts(&self) -> String {
        format!("<{} as {PATH}::EntryParts>", self.places())
    }

    /// The Rust type of its plain value.
    pub(crate) fn value(&self) -> String {
        self.text(&|leaf| leaf.to_owned(), &|element, length| {
            format!("{PATH}::Row<{element}, {length}>")
        })
    }

    /// The Rust type of its parts in place, each with a stamp.
    pub(crate) fn places(&self) -> String {
        self.text(
            &|leaf| format!("{PATH}::Leaf<{leaf}>"),
            &|element, length| format!("{PATH}::Row<{element}, {length}>"),
        )
    }

    /// The Rust type of the connections of its parts. That of a struct is a
    /// `StructWire` instead.
    pub(crate) fn wires(&self) -> String {
        self.text(&|leaf| format!("Wire<{leaf}>"), &|element, length| {
            format!("[{element}; {length}]")
        })
    }

    fn text(
        &self,
        leaf: &dyn Fn(&str) -> String,
        list: &dyn Fn(String, usize) -> String,
    ) -> String {
        match self {
            Self::Leaf(ty) => leaf(ty),
            Self::Members(members) => {
                let members = members.iter().rev();
                members.fold("()".to_owned(), |rest, member| {
                    format!("{PATH}::Both<{}, {rest}>", member.text(leaf, list))
                })
            }
            Self::List(element, length) => list(element.text(leaf, list), *length),
        }
    }

    /// The Rust that leads from the connections of the whole to that of each leaf,
    /// in order.
    pub(crate) fn leaves(&self) -> Vec<String> {
        let below = |prefix: String, part: &Self| {
            let leaves = part.leaves().into_iter();
            leaves.map(move |leaf| format!("{prefix}{leaf}"))
        };
        match self {
            Self::Leaf(_) => vec![String::new()],
            Self::Members(members) => {
                let members = members.iter().enumerate();
                members
                    .flat_map(|(place, part)| below(member(place), part))
                    .collect()
            }
            Self::List(element, length) => (0..*length)
                .flat_map(|place| below(format!("[{place}]"), element))
                .collect(),
        }
    }
}

/// The Rust that leads to the member at `place`: `.rest.rest.first`.
pub(crate) fn member(place: usize) -> String {
    format!("{}.first", ".rest".repeat(place))
}

/// The members `parts`, each a Rust expression, as one value. Rust evaluates
/// them in this order.
pub(crate) fn together(parts: impl DoubleEndedIterator<Item = String>) -> String {
    parts.rev().fold("()".to_owned(), |rest, part| {
        format!("{PATH}::Both {{ first: {part}, rest: {rest} }}")
    })
}

/// TYPE-14. A nullable scalar or enum is a single wire with a nullable payload: its
/// `None` is a null that was published, and a wire with no value has no payload at all.
pub(crate) fn nullable_scalar(ty: &Type) -> Option<String> {
    let Type::Nullable(inner) = ty else {
        return None;
    };
    let scalar = single_type(inner).filter(|&name| name != CMP)?;
    Some(format!("::std::option::Option<{scalar}>"))
}

/// TYPE-9. The set, the dictionary or the growing list of scalars that `ty` is the nullable
/// of. Its connection is that of its V: the engine's output says whether it holds a null.
pub(crate) fn nullable_keyed(ty: &Type) -> Option<Keyed> {
    match ty {
        Type::Nullable(held) => Keyed::of(held),
        _ => None,
    }
}

/// TYPE-9. The shape of the struct that `ty` is the nullable of. Its connection has a wire
/// for a null beside those of the fields ([`or_null`]), which counts as any other leaf.
pub(crate) fn nullable_shape(program: &Program, ty: &Type) -> Option<Shape> {
    match ty {
        Type::Nullable(held) if matches!(**held, Type::Named { .. }) => {
            let shape = Shape::of(program, held).filter(Shape::is_kept)?;
            let whole = [Shape::Leaf("bool"), shape.clone()];
            Shape::fits(whole.into_iter()).then_some(shape)
        }
        _ => None,
    }
}

/// The Rust type of the parts of a nullable struct whose V has the parts `places`.
pub(crate) fn or_null(places: &str) -> String {
    format!("{PATH}::OrNull<{places}>")
}

/// The Rust type of an `error`.
pub(crate) const ERROR: &str = "::hgl_engine::CapturedError";

/// The Rust type of a `result<T, error>`, before that of its `T`.
pub(crate) const OUTCOME: &str = "::hgl_engine::Outcome";

/// ERR-2, ERR-4, TYPE-13. The Rust type of an `error` or of a `result<T, error>` with a
/// scalar `T`, as an ordinary value and as what one connection carries.
pub(crate) fn failure_type(ty: &Type) -> Option<String> {
    match ty {
        Type::Error => Some(ERROR.to_owned()),
        Type::Result { value, error } if **error == Type::Error => {
            scalar_type(value).map(|value| format!("{OUTCOME}<{value}>"))
        }
        _ => None,
    }
}

/// The Rust type of what one connection of `ty` carries: a scalar, an enum, a nullable of
/// one, an `error` or a `result`, a window, a set, a dictionary or a growing list of some or
/// a nullable of these, a dictionary of
/// composites, or the plain value of an `atomic`
/// composite (TYPE-9). `None` for a type that is not written, and for a composite,
/// which is a connection for each part.
pub(crate) fn port_type(program: &Program, ty: &Type) -> Option<String> {
    if let Some(single) = single_type(ty) {
        return Some(single.to_string());
    }
    if let Some(nullable) = nullable_scalar(ty) {
        return Some(nullable);
    }
    if let Some(failure) = failure_type(ty) {
        return Some(failure);
    }
    if let Type::Atomic(whole) = ty {
        return Shape::of(program, whole).map(|shape| shape.value());
    }
    if let Some(keyed) = Keyed::of(ty).or_else(|| nullable_keyed(ty)) {
        return Some(keyed.endpoint());
    }
    if let Some(entries) = Entries::of(program, ty) {
        return Some(entries.endpoint());
    }
    Window::of(program, ty).map(|window| window.text())
}
