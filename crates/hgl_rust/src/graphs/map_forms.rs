//! What a `map` splits, shares and gives, by the types of the connections (MAP-2, MAP-5,
//! MAP-10). Part of the hgl-rust transpiler: `maps` writes the text by it.
//!
//! ```text
//! KeyedMap --[Form::of]--> the join, the keys, and a Passed for each connection
//! ```
//!
//! A value of a dictionary, a connection that all members share and a result have the same
//! three forms:
//!
//! ```text
//! a scalar            Wire<T>              as it is
//! a set, a dict       Wire<Dict<K, V>>     as it is
//! a struct, a tuple,  a wire for each      an entry is taken apart for the member, and a
//! a fixed list        part                 result put together (`hgl_engine`'s `members`)
//! ```
//!
//! What has no form is named, and the `map` is refused where it stands.

use hgl_analyser::{Program, Type};
use hgl_lower::wire::{Join, KeyedMap, MapSource, Membership};

use super::structs::struct_of;
use super::{CMP, scalar_type};
use crate::collections::{Keyed, entry, listed, nested};
use crate::composites::{PATH, Shape, port_type};
use crate::nodes::ordinary_type;
use crate::roles::MOST_SPLITS;

/// What is said of a `map` whose join is no literal (MAP-5). It is evaluated once as the graph
/// is built, even where it changes nothing (EXPR-2), and that is not written.
pub(super) const UNKNOWN_JOIN: &str = "a `map` whose join is not known in the source";

/// How a connection passes between a `map` and its members.
pub(super) enum Passed {
    /// As one connection, of this Rust type.
    Whole(String),
    /// As one for each part.
    Parts(Shape),
}

impl Passed {
    /// That of an entry or a result of `ty`. `None` where the engine keeps none in a
    /// dictionary that it splits or gives.
    fn entry(program: &Program, ty: &Type) -> Option<Self> {
        if let Some(scalar) = kept(program, ty) {
            return Some(Self::Whole(scalar.to_owned()));
        }
        if let Some(keyed) = entry(program, ty) {
            return Some(Self::Whole(keyed.endpoint()));
        }
        // A member starts with what its entry holds, and a window has no arrival then.
        let shape = Shape::whole(program, ty).filter(Shape::is_kept)?;
        Some(Self::Parts(shape))
    }

    /// The Rust type of the one output that holds it in the member.
    pub(super) fn output(&self) -> String {
        match self {
            Self::Whole(ty) => ty.clone(),
            Self::Parts(shape) => format!("{PATH}::InPlace<{}>", shape.places()),
        }
    }
}

/// A scalar that a dictionary can hold, by its Rust type.
fn kept(program: &Program, ty: &Type) -> Option<&'static str> {
    scalar_type(program, ty).filter(|&ty| ty != CMP)
}

/// How a `map` is written.
pub(super) struct Form<'m> {
    /// The name of the engine's `Join`.
    pub(super) join: &'static str,
    /// The method of the wiring: lists that grow have one of their own.
    pub(super) method: &'static str,
    /// The Rust type of the keys.
    pub(super) key: &'static str,
    /// For each input that is split, the type of its entry and how that passes.
    pub(super) splits: Vec<Option<(&'m Type, Passed)>>,
    /// The type of a member's result and how that passes. `None` where it gives nothing.
    pub(super) gives: Option<(&'m Type, Passed)>,
}

impl<'m> Form<'m> {
    /// The form of `map`. Where it is not written, what that is.
    pub(super) fn of(program: &Program, map: &'m KeyedMap) -> Result<Self, String> {
        // MAP-6: the keys of a `map` over lists that grow are the positions.
        let mut key = map.positional.then_some("i64");
        if let Some(keys) = &map.keys {
            let ty = &keys.binding.ty;
            let Some(Keyed::Set(of)) = Keyed::of(program, ty) else {
                return Err(format!("a `map` with `keys` of the type `{ty}`"));
            };
            key = Some(of);
        }
        let mut splits = Vec::with_capacity(map.inputs.len());
        for (slot, input) in map.inputs.iter().enumerate() {
            let MapSource::Split(from) = &input.source else {
                if !matches!(input.source, MapSource::Key) {
                    let ordinary = map.child.captures.configured.contains(&slot);
                    shared(program, &input.ty, ordinary)?;
                }
                splits.push(None);
                continue;
            };
            let ty = &from.binding.ty;
            if let (Type::List { element, .. }, Some(scalar)) = (ty, listed(program, ty))
                && scalar_type(program, &input.ty) == Some(scalar)
            {
                splits.push(Some((&**element, Passed::Whole(scalar.to_owned()))));
                continue;
            }
            let (of, value) = match ty {
                // MAP-2: the dictionary that has each member as the entry of its key.
                Type::Set(member) => (member, member),
                Type::Dict { key, value } => (key, value),
                _ => return Err(format!("a `map` over a connection of `{ty}`")),
            };
            let (Some(of), Some(passed)) = (kept(program, of), Passed::entry(program, value))
            else {
                return Err(format!("a `map` over a connection of `{ty}`"));
            };
            if !takes(program, &input.ty, value) {
                return Err(format!(
                    "a `map` that gives an entry of the type `{value}` to a parameter of \
                     the type `{}`",
                    input.ty
                ));
            }
            key.get_or_insert(of);
            splits.push(Some((&**value, passed)));
        }
        let gives = match &map.gives {
            Some(gives) if !map.child.gives.is_empty() => {
                let ty = gives.ty(&[]);
                let value = match ty {
                    Type::List { element, .. } => listed(program, ty)
                        .map(|scalar| (element, Passed::Whole(scalar.to_owned()))),
                    Type::Dict { value, .. } => {
                        Passed::entry(program, value).map(|passed| (value, passed))
                    }
                    _ => None,
                };
                let Some((value, passed)) = value else {
                    return Err(format!("a `map` that gives a connection of `{ty}`"));
                };
                Some((&**value, passed))
            }
            _ => None,
        };
        let split = splits.iter().flatten().count() + usize::from(map.keys.is_some());
        if split > MOST_SPLITS {
            return Err(format!(
                "a `map` over more than {MOST_SPLITS} collections, its `keys` among them"
            ));
        }
        Ok(Self {
            join: join(map)?,
            method: if map.positional {
                "map_positions"
            } else {
                "map"
            },
            key: key.ok_or("a `map` with no dictionary and no `keys`")?,
            splits,
            gives,
        })
    }
}

/// The engine's name for what lowering says of the children (MAP-5).
fn join(map: &KeyedMap) -> Result<&'static str, String> {
    let Some(members) = map.membership() else {
        return Err(UNKNOWN_JOIN.into());
    };
    Ok(match members {
        // The keys are the first of the dictionaries that the engine is given.
        Membership::Given | Membership::Joined(Join::Left) => "Left",
        Membership::Only | Membership::Joined(Join::Inner) => "Inner",
        Membership::Joined(Join::Outer) => "Outer",
    })
}

/// Whether a member can have an entry of the type `value` as an input of the type `input`.
/// A parameter of a nullable takes it through a step of its own (TYPE-14).
fn takes(program: &Program, input: &Type, value: &Type) -> bool {
    match (kept(program, value), struct_of(value)) {
        (Some(value), _) => scalar_type(program, input) == Some(value),
        (_, Some(_)) => struct_of(input).is_some(),
        _ => input == value,
    }
}

/// MAP-2, END-9. What all members share: any connection that a graph has, or an ordinary
/// value of any type that has a Rust form. A new member samples what is held. `Err` names
/// any other.
fn shared(program: &Program, ty: &Type, ordinary: bool) -> Result<(), String> {
    let written = if ordinary {
        ordinary_type(program, ty).is_some()
    } else {
        carried(program, ty)
    };
    if written {
        Ok(())
    } else {
        Err(format!("a `map` whose members share a `{ty}`"))
    }
}

/// Whether a graph has a connection of `ty`.
fn carried(program: &Program, ty: &Type) -> bool {
    struct_of(ty).is_some()
        || Shape::of(program, ty).is_some()
        || port_type(program, ty).is_some()
        || nested(program, ty).is_some()
}
