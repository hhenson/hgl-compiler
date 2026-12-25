//! Which types are ordinary value types (TYPE-12): "written with no
//! `rolling_window`, `atomic`, or `signal` at any depth", the argument of
//! a `delta` aside, and a struct by its fields.
//!
//! ```text
//! checked types --[is_ordinary]--> channels: a `T?` that is a value, or one
//!                                  that marks what may be left out (TYPE-14)
//! ```
//!
//! It asks the program for the fields of a struct, so it stands after the
//! structs have been read against one another.

use std::collections::HashSet;

use crate::instance_set::bounded_instance_key;
use crate::program::Program;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, NamedKind, Scalar, StructType, Type,
};

/// How much stack is left when the search asks for more.
const RED_ZONE: usize = 128 * 1024;
/// How much it asks for.
const STACK_GROWTH: usize = 4 * 1024 * 1024;

/// A struct's declaration: its module and its place there.
type Id = (usize, usize);

/// True where `ty` is an ordinary value type (TYPE-12), where only a
/// generic argument says, and where the structs of its fields never end or
/// are too many to look at (GEN-13).
pub(crate) fn is_ordinary(program: &Program, ty: &Type) -> bool {
    let mut search = Search {
        program,
        found: HashSet::new(),
        clear: Vec::new(),
        looked: 0,
    };
    !search.finds(ty, true)
}

/// A search of a type for what makes it no ordinary value type.
///
/// "An `atomic` that a struct's own declaration writes [...] leaves the
/// struct one", and one in its argument does not, "where the parameter it
/// is given for stands outside the argument of a `delta`". So an argument
/// is judged first, and a stand-in takes its place in the fields: a window
/// for one that is no ordinary value type, and an `i64` for one that is.
/// An `atomic` in a field is then the declaration's own. With arguments so
/// few, a struct that holds itself with other arguments ends too.
struct Search<'a> {
    program: &'a Program,
    /// The structs, with their stand-ins, that are none.
    found: HashSet<String>,
    /// Those in which nothing has been found, in the order looked at: one
    /// may hold itself (TYPE-6), and is not looked at inside itself.
    clear: Vec<String>,
    /// How many structs have been looked at, each counted once for each of
    /// its arguments: a pack may grow at every step.
    looked: usize,
}

impl Search<'_> {
    /// True where `ty` has a window or a `signal` outside the argument of a
    /// `delta`, or an `atomic` where `atomics` says that one counts.
    fn finds(&mut self, ty: &Type, atomics: bool) -> bool {
        match ty {
            Type::RollingWindow { .. } | Type::Signal => true,
            Type::Atomic(payload) => atomics || self.finds(payload, atomics),
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => self.finds_in_struct((*module, *declaration), arguments, atomics),
            Type::Tuple(elements) => elements.iter().any(|part| self.finds(part, atomics)),
            Type::List { element: part, .. }
            | Type::Set(part)
            | Type::Nullable(part)
            | Type::Expansion { pattern: part, .. } => self.finds(part, atomics),
            Type::Dict { key, value } => self.finds(key, atomics) || self.finds(value, atomics),
            Type::Result { value, error } => {
                self.finds(value, atomics) || self.finds(error, atomics)
            }
            // A `delta` is ordinary whatever its argument is, and the rest
            // hold no type or are the type of no value.
            _ => false,
        }
    }

    /// [`Self::finds`], of the struct `id` with `arguments`.
    fn finds_in_struct(&mut self, id: Id, arguments: &[Argument], atomics: bool) -> bool {
        let Some(read) = structure(self.program, id) else {
            return false;
        };
        // The stand-in of each argument, and whether it is a pack of the
        // declaration that writes the type, passed on: `Pair<...Ts>`.
        let given: Vec<(Argument, bool)> = arguments
            .iter()
            .map(|argument| match argument {
                Argument::Type(ty) => {
                    let passed_on = match ty {
                        Type::Expansion { .. } => true,
                        Type::Parameter { at, .. } => self.program.is_type_pack(*at),
                        _ => false,
                    };
                    let found = self.judged(|search| search.finds(ty, atomics));
                    (Argument::Type(stand_in(found)), passed_on)
                }
                other => (other.clone(), false),
            })
            .collect();
        if !given.iter().any(|(_, passed_on)| *passed_on) {
            let given: Vec<Argument> = given.into_iter().map(|(argument, _)| argument).collect();
            return self.finds_in_fields(id, read, &given);
        }
        // How many types such a pack holds is not known here. The struct is
        // no ordinary value type "whatever its generic arguments" where it
        // is none for each count: past these, no count puts one of the
        // arguments written after the pack where a smaller did not.
        let packed = read
            .generics
            .iter()
            .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
        let mut counts = 0;
        for count in 0..=read.generics.len() + given.len() {
            let given: Vec<Argument> = given
                .iter()
                .flat_map(|(argument, passed_on)| {
                    let times = if *passed_on { count } else { 1 };
                    std::iter::repeat_n(argument.clone(), times)
                })
                .collect();
            let fits = if packed {
                given.len() + 1 >= read.generics.len()
            } else {
                given.len() == read.generics.len()
            };
            if fits {
                counts += 1;
                if !self.judged(|search| search.finds_in_fields(id, read, &given)) {
                    return false;
                }
            }
        }
        counts > 0
    }

    /// True where a field of the struct `read`, declared at `id`, is no
    /// ordinary value type with the stand-ins `given` for its arguments:
    /// one of its own or one "it has from its parents".
    fn finds_in_fields(&mut self, id: Id, read: &StructType, given: &[Argument]) -> bool {
        let Some(key) = bounded_instance_key(id, given, &[], &[]) else {
            return false;
        };
        if self.found.contains(&key) {
            return true;
        }
        if self.clear.contains(&key) || self.looked >= crate::INSTANCES {
            return false;
        }
        self.looked += given.len().max(1);
        self.clear.push(key.clone());
        // A field inherited through a pack has no type among the members,
        // so each parent is looked at as the struct it is.
        let members = self.program.specialized_members(read, given);
        let parents = self.program.specialized_parents(read, given);
        let found = members
            .into_iter()
            .chain(parents)
            .flatten()
            // A struct in a struct is looked at by this function calling
            // itself; `stacker` gives the thread more stack where it runs low.
            .any(|ty| stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || self.finds(&ty, false)));
        if found {
            self.found.insert(key);
        }
        found
    }

    /// What `search` answers, where the search goes on after a true one.
    /// What was clear only while that answer was not known is forgotten.
    fn judged(&mut self, search: impl FnOnce(&mut Self) -> bool) -> bool {
        let before = self.clear.len();
        let found = search(self);
        if found {
            self.clear.truncate(before);
        }
        found
    }
}

/// What stands for a generic argument in a struct's fields: a window where
/// the argument is no ordinary value type. The `delta` of either is an
/// ordinary value type (TYPE-16), as that of the argument is.
fn stand_in(found: bool) -> Type {
    let plain = Type::Scalar(Scalar::I64);
    if !found {
        return plain;
    }
    Type::RollingWindow {
        value: Box::new(plain),
        maximum: Constant {
            text: "1".to_string(),
            value: ConstantValue::Int(1),
        },
        minimum: None,
    }
}

/// The struct declared at `id`.
fn structure(program: &Program, (module, declaration): Id) -> Option<&StructType> {
    match program.modules.get(module)?.details.get(declaration)? {
        Detail::Struct(read) => Some(read),
        _ => None,
    }
}
