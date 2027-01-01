//! The Rust types of sets, of dictionaries of scalars and of those whose entries are
//! structs, tuples or fixed lists. Part of the hgl-rust transpiler: `composites` names
//! the type of a connection by it, `nodes` what a node reads and writes, and `graphs`
//! the traces and the records of a test.
//!
//! ```text
//! type              a connection          a plain value       a change
//! set<str>          Wire<Set<Str>>        Members<Str>        SetDelta<Str>
//! dict<str, f64>    Wire<Dict<Str, f64>>  Entries<Str, f64>   DictDelta<Str, f64>
//! ```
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
//! one yet, nor is there one for a set of anything but scalars. A list of scalars that
//! grows ([`listed`]) is a connection of a graph too, with a trace, and no node has one.

use hgl_analyser::{Program, Scalar, Type};

use crate::composites::{self, Shape};
use crate::graphs::{CMP, scalar_type};

/// Where the engine has the ordinary values.
pub(crate) const PATH: &str = "::hgl_engine::collections";

/// A set or a dictionary of scalars, by the Rust types of those.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Keyed {
    /// A set, by its members.
    Set(&'static str),
    /// A dictionary, by its keys and its values.
    Dict(&'static str, &'static str),
}

impl Keyed {
    /// The one that `ty` is. `None` for any other type, and for one of a type that
    /// the engine does not keep in one.
    pub(crate) fn of(ty: &Type) -> Option<Self> {
        let held = |ty: &Type| scalar_type(ty).filter(|&held| held != CMP);
        match ty {
            Type::Set(member) => held(member).map(Self::Set),
            Type::Dict { key, value } => Some(Self::Dict(held(key)?, held(value)?)),
            _ => None,
        }
    }

    /// The Rust type of what a connection carries.
    pub(crate) fn endpoint(self) -> String {
        self.named("::hgl_engine::", "")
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
        }
    }

    /// The Rust that names what makes such a value, `Edit::Whole` say. What it is of
    /// follows from its place.
    pub(crate) fn made(self, what: &str) -> String {
        let name = match self {
            Self::Set(_) => "Set",
            Self::Dict(..) => "Dict",
        };
        format!("{PATH}::{name}{what}")
    }

    /// The Rust of a change, whose two parts are `given` and `removed`.
    pub(crate) fn delta(self, given: &str, removed: &str) -> String {
        let property = match self {
            Self::Set(_) => "added",
            Self::Dict(..) => "updated",
        };
        let made = self.made("Delta");
        format!("{made} {{ {property}: {given}, removed: {removed} }}")
    }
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
/// grows. The engine has the list as the dictionary of its positions (MAP-6).
pub(crate) fn listed(ty: &Type) -> Option<&'static str> {
    match ty {
        Type::List {
            element,
            size: None,
        } => scalar_type(element).filter(|&element| element != CMP),
        _ => None,
    }
}

/// MAP-10. The Rust type of what a connection of `ty` carries, where only a graph has one:
/// a dictionary of sets or of dictionaries of scalars, or a list that grows. `None` for
/// any other type.
pub(crate) fn nested(ty: &Type) -> Option<String> {
    if let Some(element) = listed(ty) {
        return Some(format!("::hgl_engine::Dict<i64, {element}>"));
    }
    let Type::Dict { key, value } = ty else {
        return None;
    };
    let key = scalar_type(key).filter(|&key| key != CMP)?;
    let value = Keyed::of(value)?.endpoint();
    Some(format!("::hgl_engine::Dict<{key}, {value}>"))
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
        let key = scalar_type(key).filter(|&key| key != CMP)?;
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
