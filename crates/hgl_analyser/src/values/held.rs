//! The type of the value a connection holds, read whole or written whole
//! in a hook: an `atomic<V>` inside it is its V, and a window that is
//! read the list of its values (TYPE-9, TYPE-11); and what a trace holds
//! (TST-3). Part of the typing pass ([`super`]).

use crate::declared::names_parameter;
use crate::hir;
use crate::hir::{ExprKind, ValueCategory};
use crate::types::{
    Argument, Detail, GenericKind, GenericParameter, NamedKind, Scalar, StructType, Type,
};
use std::borrow::Cow;
use std::cell::RefCell;

use super::fit::{nullable, window_value};
use crate::instance_set::bounded_instance_key;
use crate::program::Program;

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

/// The first struct inside `ty` with a window in a field, at any depth but
/// inside the argument of a `delta`. TYPE-12: a struct is an ordinary value
/// type by its fields, "those it has from its parents and those of the
/// structs its fields name included".
///
/// `ty` is taken as the value held first, so a window given as a struct's
/// argument is its list: `Box<rolling_window<i64, 2>>` is a
/// `Box<list<i64>>`, and is one.
pub(super) fn struct_with_a_window(program: &Program, ty: &Type) -> Option<Type> {
    let held = held_type(program, ty);
    // The test of a type's parts takes a shared closure, which adds to the
    // list through this cell.
    let structs = RefCell::new(Vec::new());
    let window_in = |ty: &Type| {
        ty.any_part_within(
            &|part| {
                if matches!(
                    part,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) && !structs.borrow().contains(part)
                {
                    structs.borrow_mut().push(part.clone());
                }
                matches!(part, Type::RollingWindow { .. })
            },
            &|_| false,
            // A struct's arguments are looked at where its fields have them.
            &|part| !matches!(part, Type::Delta(_) | Type::Named { .. }),
        )
    };
    window_in(&held);
    // A struct may hold itself (TYPE-6), so each is looked at once. One that
    // grows through its own arguments stops at the bounds of an instance's
    // key (GEN-13).
    let mut next = 0;
    loop {
        let structure = structs.borrow().get(next).cloned()?;
        next += 1;
        let Type::Named {
            module,
            declaration,
            arguments,
            ..
        } = &structure
        else {
            continue;
        };
        if bounded_instance_key((*module, *declaration), arguments, &[], &[]).is_none() {
            continue;
        }
        let fields = program.field_types(&structure).unwrap_or_default();
        if fields.iter().any(&window_in) {
            return Some(structure);
        }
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
            Type::Nullable(inner) => nullable(self.value(inner)),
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

/// True when `ty` is a trace or holds one at any depth: the
/// `list<trace of i64>` of `[seen]`.
pub(super) fn holds_trace(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::Trace { .. }), &|_| false)
}

/// TST-16: "A trace given to a `const fn` is an ordinary value there:
/// for a result type T a `list<tuple<datetime, delta<T>>>`, one tuple
/// for each publication, in time order."
///
/// A value that is a trace becomes that list. A trace's cell is the
/// `delta<T>` of what it is of (TST-5), a tuple's named by its T
/// (`Type::trace_cell`), whose delta is formed here. Any other value, one
/// that holds a trace among them, is as it was.
pub(super) fn publications(value: hir::Expr) -> hir::Expr {
    let Type::Trace { cell, .. } = &value.ty else {
        return value;
    };
    let ty = Type::List {
        element: Box::new(Type::Tuple(vec![
            Type::Scalar(Scalar::Datetime),
            Type::cell_delta(cell),
        ])),
        size: None,
    };
    let at = value.at;
    hir::Expr {
        kind: ExprKind::Publications(Box::new(value)),
        ty,
        at,
        category: ValueCategory::Unsettled,
        widened: false,
    }
}

/// TST-5: an eval gives the publications of its input. A type that
/// still names a generic parameter stands for its cells during inference.
pub(super) fn trace_input_type(ty: Type) -> Type {
    let cell = if names_parameter(&ty) || matches!(ty, Type::Unknown) {
        ty
    } else {
        Type::trace_cell(ty)
    };
    Type::Trace {
        cell: Box::new(cell),
        style: None,
    }
}

/// FN-8 and TST-5: a captured trace supplies a type for the pack element,
/// while its cells supply the publications of that type (TYPE-16).
pub(super) fn trace_pack_type(trace: &Type) -> Option<&Type> {
    let Type::Trace { cell, .. } = trace else {
        return None;
    };
    Some(match &**cell {
        Type::Delta(payload) => payload,
        publication => publication,
    })
}
