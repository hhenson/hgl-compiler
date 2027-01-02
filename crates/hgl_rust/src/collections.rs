//! The Rust types of sets, of dictionaries of scalars, of lists of scalars that grow and of
//! dictionaries whose entries are structs, tuples or fixed lists. Part of the hgl-rust transpiler: `composites` names
//! the type of a connection by it, `nodes` what a node reads and writes, and `graphs`
//! the traces and the records of a test.
//!
//! ```text
//! type              a connection          a plain value       a change
//! set<str>          Wire<Set<Str>>        Members<Str>        SetDelta<Str>
//! dict<str, f64>    Wire<Dict<Str, f64>>  Entries<Str, f64>   DictDelta<Str, f64>
//! list<f64>         Wire<Dict<i64, f64>>  Vec<f64>            ListDelta<f64>
//! ```
//!
//! The engine has a list that grows as the dictionary of its positions (MAP-6), which keeps
//! its size and a stamp for each.
//!
//! A dictionary is one output, whose entries are read and written by key. One whose
//! entries have parts ([`Entries`]) has each in place in the engine's table, so that a
//! part is read, written and stamped alone:
//!
//! ```text
//! dict<str, Quote>  Wire<Dict<Str, InPlace<P>>>, where P is the `places` of the shape
//! a plain value     Entries<Str, Both<f64, Both<f64, ()>>>
//! a change          DictDelta<Str, Both<Moved<f64>, Both<Moved<f64>, ()>>>
//! ```
//!
//! An entry that is a window ([`Window`](crate::windows::Window)) has one part, itself, and
//! its change is what arrived.
//!
//! A dictionary of sets or of dictionaries of scalars ([`nested`]) is a connection of a
//! graph that a `map` gives and another one splits. A node and a trace have no form for
//! one yet, nor is there one for a set or a growing list of anything but scalars.

use hgl_analyser::{Program, Scalar, Type};

use crate::composites::{self, Shape};
use crate::graphs::{CMP, scalar_type};

/// Where the engine has the ordinary values.
pub(crate) const PATH: &str = "::hgl_engine::collections";

/// A set, a dictionary or a growing list of scalars, by the Rust types of those.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keyed {
    /// A set, by its members.
    Set(&'static str),
    /// A dictionary, by its keys and its values.
    Dict(&'static str, &'static str),
    /// TYPE-10. A list that grows, by its elements.
    List(&'static str),
}

/// The Rust of the parts of a change (TYPE-16c).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Changed<'t> {
    /// The members or the entries that came.
    pub(crate) given: &'t str,
    /// Those that left.
    pub(crate) removed: &'t str,
    /// The new size, of a list alone.
    pub(crate) size: &'t str,
}

impl Keyed {
    /// The one that `ty` is. `None` for any other type, and for one of a type that
    /// the engine does not keep in one.
    pub(crate) fn of(program: &Program, ty: &Type) -> Option<Self> {
        let held = |ty: &Type| scalar_type(program, ty).filter(|&held| held != CMP);
        match ty {
            Type::Set(member) => held(member).map(Self::Set),
            Type::Dict { key, value } => Some(Self::Dict(held(key)?, held(value)?)),
            Type::List {
                element,
                size: None,
            } => held(element).map(Self::List),
            _ => None,
        }
    }

    /// The Rust type of what a connection carries.
    pub(crate) fn endpoint(self) -> String {
        match self {
            Self::List(element) => format!("::hgl_engine::Dict<i64, {element}>"),
            _ => self.named("::hgl_engine::", ""),
        }
    }

    /// The Rust type of a change, or of another ordinary value that the engine names
    /// after what it is of: `Delta`, `Edit` or `Record`.
    pub(crate) fn value(self, what: &str) -> String {
        self.named(&format!("{PATH}::"), what)
    }

    fn named(self, path: &str, what: &str) -> String {
        match self {
            Self::Set(member) => format!("{path}Set{what}<{member}>"),
            Self::Dict(key, value) => format!("{path}Dict{what}<{key}, {value}>"),
            Self::List(element) => format!("{path}List{what}<{element}>"),
        }
    }

    /// The Rust that names what makes such a value, `Edit::Whole` say. What it is of
    /// follows from its place.
    pub(crate) fn made(self, what: &str) -> String {
        let name = match self {
            Self::Set(_) => "Set",
            Self::Dict(..) => "Dict",
            Self::List(_) => "List",
        };
        format!("{PATH}::{name}{what}")
    }

    /// The Rust of a change.
    pub(crate) fn delta(self, of: Changed<'_>) -> String {
        let Changed {
            given,
            removed,
            size,
        } = of;
        let (property, size) = match self {
            Self::Set(_) => ("added", String::new()),
            Self::Dict(..) => ("updated", String::new()),
            Self::List(_) => ("updated", format!(", size_modified: {size}")),
        };
        let made = self.made("Delta");
        format!("{made} {{ {property}: {given}, removed: {removed}{size} }}")
    }

    /// The engine's methods by which an output takes a whole value, and a change.
    pub(crate) fn publishes(self) -> [&'static str; 2] {
        match self {
            Self::List(_) => ["replace_positions", "apply_positions"],
            _ => ["replace", "apply"],
        }
    }

    /// The one by which an input gives the change that it received (END-3).
    pub(crate) fn received(self) -> &'static str {
        match self {
            Self::List(_) => "position_delta",
            _ => "delta",
        }
    }

    /// TIME-1. The Rust that makes an ordinary value of `held`, a reference to the engine's
    /// own, as an `Option`. A list has nothing where a position without a value has none as
    /// an element either.
    pub(crate) fn whole(self, held: &str) -> String {
        let (each, plain) = match self {
            Self::Set(_) => ("members", "Members<_>"),
            Self::Dict(..) => ("entries", "Entries<_, _>"),
            Self::List(element) => return format!("{held}.listed({})", gap(element)),
        };
        format!("Some({held}.{each}().collect::<{PATH}::{plain}>())")
    }

    /// TIME-7. What is called on an ordinary value of it where the engine takes the
    /// sequence of its members, entries or elements. A list is one already.
    pub(crate) fn sequence(self) -> &'static str {
        match self {
            Self::List(_) => "",
            _ => ".into_vec()",
        }
    }
}

/// TIME-1. What a position of a list of `element`s that has no value reads as in the whole
/// list, as an `Option`.
fn gap(element: &str) -> &'static str {
    if element == "f64" {
        "Some(f64::NAN)"
    } else {
        "None"
    }
}

/// COLL-1, TIME-1. The Rust of the length of the whole list that `held` is, a reference to
/// the engine's own, as an `Option`.
pub(crate) fn listed_length(held: &str, element: &str) -> String {
    format!("{held}.listed_length({})", element == "f64")
}

/// COLL-7. Whether the engine can find two equal members or keys of a set or a dictionary of
/// the type `ty` that is written out. It has no hash of an `f64`.
pub(crate) fn hashed(ty: &Type) -> bool {
    match ty {
        Type::Set(key) | Type::Dict { key, .. } => **key != Type::Scalar(Scalar::F64),
        _ => false,
    }
}

/// TYPE-10. The Rust type of an element of `ty`, where that is a list of scalars that
/// grows.
pub(crate) fn listed(program: &Program, ty: &Type) -> Option<&'static str> {
    match Keyed::of(program, ty) {
        Some(Keyed::List(element)) => Some(element),
        _ => None,
    }
}

/// MAP-10. The Rust type of what a connection of `ty` carries, where only a graph has one:
/// a dictionary of sets or of dictionaries of scalars. `None` for any other type, a
/// dictionary of growing lists among them.
pub(crate) fn nested(program: &Program, ty: &Type) -> Option<String> {
    let Type::Dict { key, value } = ty else {
        return None;
    };
    let key = scalar_type(program, key).filter(|&key| key != CMP)?;
    let value = entry(program, value)?.endpoint();
    Some(format!("::hgl_engine::Dict<{key}, {value}>"))
}

/// The set or the dictionary that `ty` is, where a dictionary can have it as an entry.
pub(crate) fn entry(program: &Program, ty: &Type) -> Option<Keyed> {
    Keyed::of(program, ty).filter(|keyed| !matches!(keyed, Keyed::List(_)))
}

/// A dictionary whose entries have parts (TYPE-9): structs, tuples, fixed lists, or windows,
/// each of which is a part by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entries {
    /// The Rust type of its keys.
    pub(crate) key: &'static str,
    /// What an entry is made of.
    pub(crate) shape: Shape,
}

impl Entries {
    /// The one that `ty` is. `None` for any other type, and where the engine does not
    /// keep the keys or an entry.
    pub(crate) fn of(program: &Program, ty: &Type) -> Option<Self> {
        let Type::Dict { key, value } = ty else {
            return None;
        };
        let key = scalar_type(program, key).filter(|&key| key != CMP)?;
        let shape = Shape::entry(program, value).filter(Shape::is_kept)?;
        Some(Self { key, shape })
    }

    /// The HGL type of an entry of `ty`, where that is such a dictionary.
    pub(crate) fn held<'t>(program: &Program, ty: &'t Type) -> Option<&'t Type> {
        Self::of(program, ty)?;
        match ty {
            Type::Dict { value, .. } => Some(value),
            _ => None,
        }
    }

    /// The Rust type of what a connection carries.
    pub(crate) fn endpoint(&self) -> String {
        format!("::hgl_engine::Dict<{}, {}>", self.key, self.entry())
    }

    /// The Rust type of a plain value of it.
    pub(crate) fn value(&self) -> String {
        format!("{PATH}::Entries<{}, {}>", self.key, self.shape.value())
    }

    /// The sequence read from or published to the endpoint, without a position index.
    pub(crate) fn wholes(&self) -> String {
        format!("::std::vec::Vec<({}, {})>", self.key, self.shape.value())
    }

    /// TYPE-10. That sequence in an endpoint and in value code, where an entry is the
    /// `ordinary` Rust type. The engine's `Form` converts between these two, and not
    /// between the indexed values: the index is dropped before, and built after.
    pub(crate) fn sequences(&self, ordinary: &str) -> [String; 2] {
        let plain = format!("::std::vec::Vec<({}, {ordinary})>", self.key);
        [self.wholes(), plain]
    }

    /// The Rust type of a change of it.
    pub(crate) fn delta(&self) -> String {
        let (key, parts) = (self.key, self.shape.entry_parts());
        format!("{PATH}::DictDelta<{key}, {parts}::Change>")
    }

    /// The Rust type of an entry in the engine's table.
    fn entry(&self) -> String {
        format!("{}::InPlace<{}>", composites::PATH, self.shape.places())
    }
}
