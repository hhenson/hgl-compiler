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

use hgl_diagnostics::Location;

use crate::program::Program;
use crate::types::{Argument, Detail, NamedKind, StructType, Type};

/// A struct's declaration: its module and its place there.
type Id = (usize, usize);

/// True where `ty` is an ordinary value type (TYPE-12), and where only a
/// generic argument says.
pub(crate) fn is_ordinary(program: &Program, ty: &Type) -> bool {
    let mut search = Search {
        program,
        looked: HashSet::new(),
    };
    !search.finds(ty, true)
}

/// A search of a type for what makes it no ordinary value type. The first
/// thing found ends it.
struct Search<'a> {
    program: &'a Program,
    /// The structs whose fields have been looked at, each once: a struct
    /// may hold itself (TYPE-6).
    looked: HashSet<Id>,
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

    /// [`Self::finds`], of the struct `id` with `arguments`. "An `atomic`
    /// that a struct's own declaration writes [...] leaves the struct one",
    /// and a window there does not. An argument counts "where the parameter
    /// it is given for stands outside the argument of a `delta`".
    fn finds_in_struct(&mut self, id: Id, arguments: &[Argument], atomics: bool) -> bool {
        let Some(read) = structure(self.program, id) else {
            return false;
        };
        if self.looked.insert(id)
            && read
                .members
                .iter()
                .any(|field| self.finds(&field.ty, false))
        {
            return true;
        }
        arguments.iter().enumerate().any(|(index, argument)| {
            // Where it stands is asked first: whatever `finds` finds then
            // ends the search, so a struct in `looked` had nothing.
            matches!(argument, Argument::Type(given)
                if read.taker(index, arguments.len()).is_some_and(|taker| {
                    stands_outside_delta(self.program, (id, taker.at))
                }) && self.finds(given, atomics))
        })
    }
}

/// A struct and where one of its generic parameters is declared.
type Asked = (Id, Location);

/// True where a field of a struct has the struct's parameter outside the
/// argument of a `delta`. "A parameter given to another struct [...] stands
/// where that struct's own parameter stands", so the parameters of the
/// structs its fields name are asked too. Structs may name each other: the
/// rounds go on until one learns nothing.
fn stands_outside_delta(program: &Program, asked: Asked) -> bool {
    let mut standing = Standing {
        program,
        asked: vec![asked],
        known: HashSet::new(),
    };
    loop {
        let before = (standing.asked.len(), standing.known.len());
        let mut next = 0;
        while let Some(&(id, parameter)) = standing.asked.get(next) {
            next += 1;
            if !standing.known.contains(&(id, parameter))
                && let Some(read) = structure(program, id)
                && read
                    .members
                    .iter()
                    .any(|field| standing.in_type(&field.ty, parameter))
            {
                standing.known.insert((id, parameter));
            }
        }
        if standing.known.contains(&asked) {
            return true;
        }
        if before == (standing.asked.len(), standing.known.len()) {
            return false;
        }
    }
}

/// What is known of where parameters stand.
struct Standing<'a> {
    program: &'a Program,
    /// Each parameter that the answer may need, once.
    asked: Vec<Asked>,
    /// Those found to stand outside the argument of a `delta`.
    known: HashSet<Asked>,
}

impl Standing<'_> {
    /// True where the parameter declared at `parameter` is known to stand
    /// in `ty` outside the argument of a `delta`.
    fn in_type(&mut self, ty: &Type, parameter: Location) -> bool {
        match ty {
            Type::Parameter { at, .. } | Type::PackMember { pack: at, .. } => *at == parameter,
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let id = (*module, *declaration);
                let Some(read) = structure(self.program, id) else {
                    return false;
                };
                arguments.iter().enumerate().any(|(index, argument)| {
                    let Argument::Type(given) = argument else {
                        return false;
                    };
                    let Some(taker) = read.taker(index, arguments.len()) else {
                        return false;
                    };
                    if !self.in_type(given, parameter) {
                        return false;
                    }
                    let asked = (id, taker.at);
                    if !self.asked.contains(&asked) {
                        self.asked.push(asked);
                    }
                    self.known.contains(&asked)
                })
            }
            Type::Tuple(elements) => elements.iter().any(|part| self.in_type(part, parameter)),
            Type::List { element: part, .. }
            | Type::Set(part)
            | Type::Nullable(part)
            | Type::Atomic(part)
            | Type::RollingWindow { value: part, .. }
            | Type::Expansion { pattern: part, .. } => self.in_type(part, parameter),
            Type::Dict { key, value } => {
                self.in_type(key, parameter) || self.in_type(value, parameter)
            }
            Type::Result { value, error } => {
                self.in_type(value, parameter) || self.in_type(error, parameter)
            }
            _ => false,
        }
    }
}

/// The struct declared at `id`.
fn structure(program: &Program, (module, declaration): Id) -> Option<&StructType> {
    match program.modules.get(module)?.details.get(declaration)? {
        Detail::Struct(read) => Some(read),
        _ => None,
    }
}
