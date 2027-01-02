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
//! str?, a part        Leaf<Option<Str>>               Wire<Option<Str>>, Option<Str>
//! a window, a part    Rolled<CountWindow<i64, 3, 1>>  Wire<CountWindow<..>>, Vec<i64>
//! atomic<Quote>       Both<f64, Both<f64, ()>>        Wire<..> of the plain value
//! ```
//!
//! A struct that is a position of a tuple or of a list is its wires there, and a
//! `StructWire` again where it is read: its type is no parent of another, so the wires
//! say all there is (TIME-9a).
//!
//! None of these types is generated, so a crate can name one of a struct that
//! another module declares, whichever of the two is built first.

use hgl_analyser::{ConstantValue, NamedKind, PartEqualities, Program, Type};
use hgl_lower::types::{fields_of, fixed_list_size};
use hgl_lower::wire::shape::abstract_type;

use crate::collections::{Entries, Keyed};
use crate::graphs::{CMP, scalar_type, single_type};
use crate::nodes::ordinary_type;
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
    /// A scalar or a member of an enum, by its Rust type.
    Leaf(&'static str),
    /// The nullable of one, by the Rust type of its payload (TYPE-14). It is an optional
    /// child (TIME-9).
    Nullable(&'static str),
    /// The fields of a struct or the positions of a tuple, in their order.
    Members(Vec<Shape>),
    /// A list, by its element and its length. One that grows has no shape (TYPE-10).
    List(Box<Shape>, usize),
    /// A window (TYPE-11), and the shape of what arrives in it, a scalar or a nullable one.
    /// It is one connection.
    Rolling(Box<Window>, Box<Shape>),
}

impl Shape {
    /// The shape of the struct, the tuple or the fixed list `ty`. `None` for any
    /// other type, and for one that is not written: one with no part, an abstract struct,
    /// one that holds itself (TYPE-6) or another kind of type, and one that is too large.
    pub(crate) fn of(program: &Program, ty: &Type) -> Option<Self> {
        let mut leaves = LEAVES;
        let shape = Self::composite(program, ty, &mut leaves, DEPTH)?;
        // A change of each part is all that is written of one with a window.
        let written = shape.is_kept() || !shape.holds_window();
        (shape.depth() <= DEPTH && written).then_some(shape)
    }

    /// The shape of `ty` where that is a value, written and read whole, and no window is in
    /// it. A window takes arrivals, so what holds one has no whole to publish (TIME-7).
    pub(crate) fn whole(program: &Program, ty: &Type) -> Option<Self> {
        Self::of(program, ty).filter(|shape| !shape.holds_window())
    }

    /// The shape of an entry of a dictionary: a composite, or a window by itself.
    pub(crate) fn entry(program: &Program, ty: &Type) -> Option<Self> {
        Self::rolling(program, ty).or_else(|| Self::of(program, ty))
    }

    /// That of a window, where it can be a part.
    pub(crate) fn rolling(program: &Program, ty: &Type) -> Option<Self> {
        let Type::RollingWindow { value, .. } = ty else {
            return None;
        };
        let window = Window::part(program, ty)?;
        let arrives = Self::part(program, value, &mut 1, DEPTH)?;
        Some(Self::Rolling(Box::new(window), Box::new(arrives)))
    }

    /// TYPE-11. Whether a window is in it, at any depth.
    pub(crate) fn holds_window(&self) -> bool {
        self.any_window(&|_| true)
    }

    /// END-9. Whether one of a duration is, which changes with time.
    pub(crate) fn timed(&self) -> bool {
        self.any_window(&Window::timed)
    }

    fn any_window(&self, test: &dyn Fn(&Window) -> bool) -> bool {
        match self {
            Self::Leaf(_) | Self::Nullable(_) => false,
            Self::Rolling(window, _) => test(window),
            Self::Members(members) => members.iter().any(|part| part.any_window(test)),
            Self::List(element, _) => element.any_window(test),
        }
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
            Self::Leaf(_) | Self::Nullable(_) | Self::Rolling(..) => 1,
            Self::Members(members) => members.iter().map(Self::size).sum(),
            Self::List(element, length) => element.size() * length,
        }
    }

    /// `depth` is how many more may lie in one another. One that holds itself has no end.
    fn composite(program: &Program, ty: &Type, leaves: &mut usize, depth: usize) -> Option<Self> {
        let depth = depth.checked_sub(1)?;
        match ty {
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } if !abstract_type(program, ty) => {
                let fields = fields_of(program, ty)?.into_iter();
                let fields = fields.map(|(_, ty)| Self::part(program, &ty, leaves, depth));
                Self::members(fields.collect::<Option<_>>()?)
            }
            Type::Tuple(positions) => {
                let positions = positions.iter();
                let positions = positions.map(|ty| Self::part(program, ty, leaves, depth));
                Self::members(positions.collect::<Option<_>>()?)
            }
            Type::List { element, size } => {
                let ConstantValue::Int(length) = fixed_list_size(size.as_ref())?.value else {
                    return None;
                };
                let length = usize::try_from(length).ok().filter(|length| *length > 0)?;
                let before = *leaves;
                // Value code has such a list in another form, and that of a window is a list too.
                let element = Self::part(program, element, leaves, depth)?;
                if element.holds_window() {
                    return None;
                }
                // One element is counted. The others are as large.
                *leaves = (before - *leaves)
                    .checked_mul(length)
                    .and_then(|all| before.checked_sub(all))?;
                Some(Self::List(Box::new(element), length))
            }
            _ => None,
        }
    }

    /// A field of a struct, a position of a tuple or an element of a list.
    fn part(program: &Program, ty: &Type, leaves: &mut usize, depth: usize) -> Option<Self> {
        match ty {
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
            | Type::Tuple(_)
            | Type::List { .. } => Self::composite(program, ty, leaves, depth),
            ty => {
                *leaves = leaves.checked_sub(1)?;
                match ty {
                    Type::Nullable(inner) => {
                        let payload = single_type(program, inner).filter(|&name| name != CMP);
                        payload.map(Self::Nullable)
                    }
                    Type::RollingWindow { .. } => Self::rolling(program, ty),
                    ty => single_type(program, ty).map(Self::Leaf),
                }
            }
        }
    }

    fn members(members: Vec<Self>) -> Option<Self> {
        (!members.is_empty()).then_some(Self::Members(members))
    }

    /// Whether it is one wire: a scalar, an enum or the nullable of one.
    pub(crate) fn is_leaf(&self) -> bool {
        matches!(self, Self::Leaf(_) | Self::Nullable(_))
    }

    /// Whether it is a list of such, which value code has as a `Vec` of the same.
    pub(crate) fn is_leaf_list(&self) -> bool {
        matches!(self, Self::List(element, _) if element.is_leaf())
    }

    /// Whether each of its parts is a scalar or an enum. The change of a nullable tells a
    /// null from no update, which a property of an ordinary change does not (TYPE-16g).
    pub(crate) fn is_flat(&self) -> bool {
        let leaf = |part: &Self| matches!(part, Self::Leaf(_));
        match self {
            Self::Leaf(_) | Self::Nullable(_) | Self::Rolling(..) => false,
            Self::Members(members) => members.iter().all(leaf),
            Self::List(element, _) => leaf(element),
        }
    }

    /// How deep its Rust type is.
    pub(crate) fn depth(&self) -> usize {
        match self {
            Self::Leaf(_) => 1,
            Self::Nullable(_) => 2,
            // The part, the window and what that holds.
            Self::Rolling(..) => 4,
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
            Self::Nullable(_) | Self::Rolling(..) => true,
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
        self.text(
            &|leaf| leaf.to_owned(),
            &|window| format!("::std::vec::Vec<{}>", window.element),
            &|element, length| format!("{PATH}::Row<{element}, {length}>"),
        )
    }

    /// The Rust type of its parts in place, each with a stamp.
    pub(crate) fn places(&self) -> String {
        self.text(
            &|leaf| format!("{PATH}::Leaf<{leaf}>"),
            &|window| format!("{PATH}::Rolled<{}>", window.text()),
            &|element, length| format!("{PATH}::Row<{element}, {length}>"),
        )
    }

    /// The Rust type of the connections of its parts. That of a struct is a
    /// `StructWire` instead.
    pub(crate) fn wires(&self) -> String {
        self.text(
            &|leaf| format!("Wire<{leaf}>"),
            &|window| format!("Wire<{}>", window.text()),
            &|element, length| format!("[{element}; {length}]"),
        )
    }

    fn text(
        &self,
        leaf: &dyn Fn(&str) -> String,
        rolling: &dyn Fn(&Window) -> String,
        list: &dyn Fn(String, usize) -> String,
    ) -> String {
        match self {
            Self::Leaf(ty) => leaf(ty),
            Self::Nullable(ty) => leaf(&optional(ty)),
            Self::Rolling(window, _) => rolling(window),
            Self::Members(members) => {
                let members = members.iter().rev();
                members.fold("()".to_owned(), |rest, member| {
                    format!("{PATH}::Both<{}, {rest}>", member.text(leaf, rolling, list))
                })
            }
            Self::List(element, length) => list(element.text(leaf, rolling, list), *length),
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
            Self::Leaf(_) | Self::Nullable(_) | Self::Rolling(..) => vec![String::new()],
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

/// The Rust type of the nullable of what has the Rust type `payload`.
fn optional(payload: &str) -> String {
    format!("::std::option::Option<{payload}>")
}

/// The Rust type of a part of the type `ty` that is one wire: see [`Shape::is_leaf`].
pub(crate) fn leaf_type(program: &Program, ty: &Type) -> Option<String> {
    let single = single_type(program, ty).map(str::to_owned);
    single.or_else(|| nullable_scalar(program, ty))
}

/// The same of a part that can be a window too, which is one wire.
pub(crate) fn wire_type(program: &Program, ty: &Type) -> Option<String> {
    leaf_type(program, ty).or_else(|| Window::part(program, ty).map(|window| window.text()))
}

/// TYPE-10. Whether an endpoint of `ty` has a list in a `Row` that value code has in a
/// `Vec`, so that a value read whole is given another form, and one that is published too.
///
/// A list of scalars has a step of its own for that. A tuple or a list of no more than
/// tuples, lists and scalars keeps the engine's form in the locals of a node.
pub(crate) fn converts(program: &Program, ty: &Type) -> bool {
    fn plain(program: &Program, ty: &Type) -> bool {
        let part = |ty: &Type| scalar_type(program, ty).is_some() || plain(program, ty);
        match ty {
            Type::Tuple(positions) => positions.iter().all(part),
            Type::List { element, .. } => part(element),
            _ => false,
        }
    }
    let Some(shape) = Shape::of(program, ty) else {
        return false;
    };
    let other = || ordinary_type(program, ty).is_some_and(|text| text != shape.value());
    !shape.is_leaf_list() && !plain(program, ty) && other()
}

/// How the one value of an `atomic` composite lies (TYPE-9).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Held {
    /// In the engine's form, that of its [`Shape`]: a list is a `Row`.
    Engine,
    /// As value code has it, where there is no shape: a list is a `Vec`.
    Ordinary,
}

/// TYPE-9. The Rust type of the value that an `atomic` of `whole` publishes, a struct, a
/// tuple or a list, and how that lies. `None` where neither form has it.
pub(crate) fn atomic_type(program: &Program, whole: &Type) -> Option<(String, Held)> {
    if let Some(shape) = Shape::whole(program, whole) {
        return Some((shape.value(), Held::Engine));
    }
    let parts = match whole {
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => !fields_of(program, whole)?.is_empty(),
        Type::Tuple(positions) => !positions.is_empty(),
        Type::List { .. } => true,
        _ => false,
    };
    // `ordinary_type` is asked first: it ends for a struct that holds itself.
    let text = parts.then(|| ordinary_type(program, whole)).flatten()?;
    published(program, whole).then_some((text, Held::Ordinary))
}

/// Whether the engine can publish an ordinary value of `ty`: each part of it is kept,
/// copied and compared as Rust does that.
fn published(program: &Program, ty: &Type) -> bool {
    let of = |ty: &Type| published(program, ty);
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) | Type::Set(inner) => of(inner),
        Type::List { element, .. } => of(element),
        Type::Dict { key, value } => of(key) && of(value),
        Type::Tuple(positions) => positions.iter().all(of),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => fields_of(program, ty).is_some_and(|fields| {
            let mut fields = fields.iter();
            fields.all(|(_, field)| of(&program.equality_field_type(field)))
        }),
        ty => single_type(program, ty).is_some_and(|name| name != CMP),
    }
}

/// TYPE-14. A nullable scalar or enum is a single wire with a nullable payload: its
/// `None` is a null that was published, and a wire with no value has no payload at all.
pub(crate) fn nullable_scalar(program: &Program, ty: &Type) -> Option<String> {
    let Type::Nullable(inner) = ty else {
        return None;
    };
    let scalar = single_type(program, inner).filter(|&name| name != CMP)?;
    Some(optional(scalar))
}

/// TYPE-9. The set, the dictionary or the growing list of scalars that `ty` is the nullable
/// of. Its connection is that of its V: the engine's output says whether it holds a null.
pub(crate) fn nullable_keyed(program: &Program, ty: &Type) -> Option<Keyed> {
    match ty {
        Type::Nullable(held) => Keyed::of(program, held),
        _ => None,
    }
}

/// TYPE-9. The shape of the struct that `ty` is the nullable of. Its connection has a wire
/// for a null beside those of the fields ([`or_null`]), which counts as any other leaf.
/// None of one with a window: a null would be no arrival (TYPE-14).
pub(crate) fn nullable_shape(program: &Program, ty: &Type) -> Option<Shape> {
    match ty {
        Type::Nullable(held) if matches!(**held, Type::Named { .. }) => {
            let shape = Shape::whole(program, held).filter(Shape::is_kept)?;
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

/// The Rust type of what a connection of a `signal` carries (TYPE-12).
pub(crate) const SIGNAL: &str = "::hgl_engine::Signal";

/// Whether `ty` is a `signal`, or one that a call can leave out (TYPE-14).
pub(crate) fn is_signal(ty: &Type) -> bool {
    *ty.omission_removed() == Type::Signal
}

/// The Rust type of an `error`.
pub(crate) const ERROR: &str = "::hgl_engine::CapturedError";

/// The Rust type of a `result<T, error>`, before that of its `T`.
pub(crate) const OUTCOME: &str = "::hgl_engine::Outcome";

/// ERR-2, ERR-4, TYPE-13. The Rust type of an `error` or of a `result<T, error>` with a
/// scalar or an enum `T`, as what one connection carries.
pub(crate) fn failure_type(program: &Program, ty: &Type) -> Option<String> {
    match ty {
        Type::Error => Some(ERROR.to_owned()),
        Type::Result { value, error } if **error == Type::Error => {
            single_type(program, value).map(|value| format!("{OUTCOME}<{value}>"))
        }
        _ => None,
    }
}

/// The Rust type of what one connection of `ty` carries: a scalar, an enum, a nullable of
/// one, a `signal`, an `error` or a `result`, a window, a set, a dictionary or a growing list
/// of some or a nullable of these, a dictionary of
/// composites, or the plain value of an `atomic`
/// composite (TYPE-9). `None` for a type that is not written, and for a composite,
/// which is a connection for each part.
pub(crate) fn port_type(program: &Program, ty: &Type) -> Option<String> {
    if let Some(single) = single_type(program, ty) {
        return Some(single.to_string());
    }
    if let Some(nullable) = nullable_scalar(program, ty) {
        return Some(nullable);
    }
    if is_signal(ty) {
        return Some(SIGNAL.to_owned());
    }
    if let Some(failure) = failure_type(program, ty) {
        return Some(failure);
    }
    if let Type::Atomic(whole) = ty {
        return atomic_type(program, whole).map(|(text, _)| text);
    }
    if let Some(keyed) = Keyed::of(program, ty).or_else(|| nullable_keyed(program, ty)) {
        return Some(keyed.endpoint());
    }
    if let Some(entries) = Entries::of(program, ty) {
        return Some(entries.endpoint());
    }
    Window::of(program, ty).map(|window| window.text())
}
