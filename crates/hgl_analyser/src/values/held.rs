//! The type of the value a connection holds, read whole or written whole
//! in a hook: an `atomic<V>` inside it is its V, and a window that is
//! read the list of its values (TYPE-9, TYPE-11). Part of the typing pass
//! ([`super`]).

use std::borrow::Cow;
use std::cell::RefCell;

use crate::program::Program;
use crate::types::{Argument, Detail, GenericKind, GenericParameter, NamedKind, StructType, Type};

/// The type of the value a connection of type `ty` holds, read whole.
/// TYPE-9, TYPE-11: an `atomic<V>` inside it is its V, and a window the
/// `list<V>` it holds, at any depth but inside the argument of a `delta`,
/// so a `dict<str, atomic<Order>>` holds a `dict<str, Order>`. TYPE-12:
/// "An ordinary value type is written with no `rolling_window`, `atomic`,
/// or `signal` at any depth".
///
/// A `Box<atomic<Order>>` holds a `Box<Order>`, as each field, so read, is
/// the field of one. A struct with a `delta<T>` field keeps the argument
/// it has for T: `delta<atomic<Order>>` and `delta<Order>` are two types.
pub(super) fn held_type(program: &Program, ty: &Type) -> Type {
    Reading {
        program,
        windows: true,
    }
    .value(ty)
}

/// The type a place of type `ty` holds an ordinary value to: `ty` with
/// each `atomic<V>` inside it its V, as [`held_type`] has it (TYPE-9). A
/// window stays one, as it takes an arrival and not the list it holds
/// (TIME-7, TYPE-11).
pub(super) fn ordinary_place<'t>(program: &Program, ty: &'t Type) -> Cow<'t, Type> {
    if ty.any_part(&|part| matches!(part, Type::Atomic(_)), &|_| false) {
        let places = Reading {
            program,
            windows: false,
        };
        Cow::Owned(places.value(ty))
    } else {
        Cow::Borrowed(ty)
    }
}

/// The type of a window's value, `window` being a `rolling_window<V, ...>`;
/// any other type as it is. TYPE-11: "That value, read in a hook or given
/// to a lifted helper (FN-12), is a `list<V>` of the values held, oldest
/// first".
pub(super) fn window_value(window: &Type) -> Type {
    match window {
        Type::RollingWindow { value, .. } => Type::List {
            element: value.clone(),
            size: None,
        },
        other => other.clone(),
    }
}

/// What the atomics and windows inside a type are taken as.
struct Reading<'a> {
    program: &'a Program,
    /// True where a window is the list of its values.
    windows: bool,
}

impl Reading<'_> {
    /// `ty` as the value held. A key and a set's member are ordinary
    /// already (TYPE-12), and a `delta` is the type it is written as.
    fn value(&self, ty: &Type) -> Type {
        match ty {
            Type::Atomic(payload) => payload.as_ref().clone(),
            Type::RollingWindow { .. } if self.windows => window_value(ty),
            Type::Nullable(inner) => Type::nullable(self.value(inner)),
            Type::Tuple(elements) => {
                Type::Tuple(elements.iter().map(|part| self.value(part)).collect())
            }
            Type::List { element, size } => Type::List {
                element: Box::new(self.value(element)),
                size: size.clone(),
            },
            Type::Dict { key, value } => Type::Dict {
                key: key.clone(),
                value: Box::new(self.value(value)),
            },
            Type::Named { .. } => self.arguments(ty),
            other => other.clone(),
        }
    }

    /// The struct `ty` with each of its type arguments as the value held,
    /// but one its fields have inside a `delta`.
    fn arguments(&self, ty: &Type) -> Type {
        let mut ty = ty.clone();
        let Some((id, read)) = declared(self.program, &ty) else {
            return ty;
        };
        if let Type::Named { arguments, .. } = &mut ty {
            let count = arguments.len();
            for (index, argument) in arguments.iter_mut().enumerate() {
                let Argument::Type(given) = argument else {
                    continue;
                };
                let held = self.value(given);
                if held != *given
                    && let Some(parameter) = parameter_of(&read.generics, count, index)
                    && !in_a_delta(self.program, (id, parameter))
                {
                    *argument = Argument::Type(held);
                }
            }
        }
        ty
    }
}

/// A struct's declaration: its module and its place there.
type Id = (usize, usize);

/// The declaration of the struct `ty` is.
fn declared<'p>(program: &'p Program, ty: &Type) -> Option<(Id, &'p StructType)> {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return None;
    };
    let id = (*module, *declaration);
    Some((id, structure(program, id)?))
}

/// The struct declared at `id`.
fn structure(program: &Program, (module, declaration): Id) -> Option<&StructType> {
    match program.modules.get(module)?.details.get(declaration)? {
        Detail::Struct(read) => Some(read),
        _ => None,
    }
}

/// The position of the generic parameter that takes argument `index` of
/// `count`: place for place, a type pack the ones its neighbours leave
/// (GEN-2, GEN-10).
fn parameter_of(generics: &[GenericParameter], count: usize, index: usize) -> Option<usize> {
    let pack = generics
        .iter()
        .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
    let Some(pack) = pack.filter(|pack| index >= *pack) else {
        return (index < generics.len()).then_some(index);
    };
    let after = generics.len() - pack - 1;
    let from_end = count - index;
    Some(if from_end <= after {
        generics.len() - from_end
    } else {
        pack
    })
}

/// True where a field of a struct has the struct's parameter inside a
/// `delta`: its own, or that of a generic struct the field is given the
/// parameter for. `asked` names the struct and the parameter's position.
///
/// A struct may hold itself (TYPE-6), so each parameter is looked at once.
fn in_a_delta(program: &Program, asked: (Id, usize)) -> bool {
    // The test of a type's parts takes a shared closure, which adds to the
    // list through this cell.
    let seen = RefCell::new(vec![asked]);
    let mut next = 0;
    loop {
        let Some((id, parameter)) = seen.borrow().get(next).copied() else {
            return false;
        };
        next += 1;
        let Some(read) = structure(program, id) else {
            continue;
        };
        let at = read.generics[parameter].at;
        let names = |ty: &Type| {
            ty.any_part(
                &|part| match part {
                    Type::Parameter { at: named, .. } | Type::PackMember { pack: named, .. } => {
                        *named == at
                    }
                    _ => false,
                },
                &|_| false,
            )
        };
        let inside = |part: &Type| {
            if let Type::Delta(of) = part {
                return names(of);
            }
            if let Some((id, read)) = declared(program, part)
                && let Type::Named { arguments, .. } = part
            {
                for (index, argument) in arguments.iter().enumerate() {
                    if let Argument::Type(given) = argument
                        && names(given)
                        && let Some(taken) = parameter_of(&read.generics, arguments.len(), index)
                        && !seen.borrow().contains(&(id, taken))
                    {
                        seen.borrow_mut().push((id, taken));
                    }
                }
            }
            false
        };
        if read
            .members
            .iter()
            .any(|member| member.ty.any_part(&inside, &|_| false))
        {
            return true;
        }
    }
}
