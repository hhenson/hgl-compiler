//! The type of the value a connection holds, passed by lifting or read
//! or written whole in a hook: an `atomic<V>` inside it is its V, and a window that is
//! read the list of its values (TYPE-9, TYPE-11); and what a trace holds
//! (TST-3). Part of the typing pass ([`super`]).

use crate::declared::{MemberTypes, names_parameter};
use crate::hir;
use crate::hir::ExprKind;
use crate::key_types::UnstableFloats;
use crate::layout_queries::LayoutChecks;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, NamedKind, Parameter, Scalar, Signature,
    StructWidths, Type,
};
use hgl_diagnostics::Location;
use std::borrow::Cow;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use super::fit::window_value;
use crate::instance_set::bounded_instance_key;
use crate::limits::Limits;
use crate::program::Program;
use crate::signals::is_signal;
// EXPR-34.8: only a bare struct connection carries a build-time shape.
pub(super) use crate::substitution::plain_struct;
use crate::substitution::{Specialization, TypePart, WEIGHT, for_each_part, weight};
use crate::type_facts::{
    StructId as Id, declared_struct as declared, held_value, names_at, stays_atomic, structure,
};
use crate::type_values::TypeStorageLimit;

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
pub fn held_type(program: &Program, ty: &Type) -> Type {
    Reading {
        program,
        purpose: Purpose::Value,
    }
    .value(ty)
}

/// The type a place of type `ty` holds an ordinary value to: `ty` with
/// each `atomic<V>` inside it its V, as [`held_type`] has it (TYPE-9). A
/// window stays one, as it takes an arrival and not the list it holds
/// (TIME-7, TYPE-11). Borrowed where that is `ty` itself, as it is for a
/// `delta<atomic<V>>`.
pub(super) fn ordinary_place<'t>(program: &Program, ty: &'t Type) -> Cow<'t, Type> {
    if ty.any_part(&|part| matches!(part, Type::Atomic(_)), &|_| false) {
        let places = Reading {
            program,
            purpose: Purpose::Place,
        };
        let place = places.value(ty);
        if place != *ty {
            return Cow::Owned(place);
        }
    }
    Cow::Borrowed(ty)
}

/// GEN-16b, GEN-1a: a requirement supplies types without a hook read
/// to turn a connection into its held value. Does any ordinary position
/// of the substituted value candidate still hold a connection?
pub(super) fn candidate_holds_connection<'a>(
    program: &Program,
    signature: &'a Signature,
    pack_entries: impl Iterator<Item = &'a Type>,
) -> Result<bool, TypeStorageLimit> {
    let types = signature
        .result
        .iter()
        .chain(signature.parameters.iter().map(|parameter| &parameter.ty))
        // GEN-10: a heterogeneous pack keeps its entries separately.
        .chain(pack_entries)
        .filter(|ty| !matches!(ty, Type::Endpoint(_)));
    for ty in types {
        // TYPE-12: nor is a `signal`, which is part of no other type.
        if is_signal(ty) || non_ordinary(program, ty)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// GEN-1a, TYPE-12: true where a window or an `atomic` stands outside a
/// `delta`, which asks what TYPE-16 asks. A struct's argument stands where
/// its fields have the parameter. An `atomic<U>` that may yet normalize
/// to U is left to the caller that knows U (TYPE-9).
pub(crate) fn connection_in_ordinary(program: &Program, ty: &Type) -> bool {
    outside_a_delta(
        program,
        ty,
        &|part| match part {
            Type::RollingWindow { .. } => true,
            Type::Atomic(payload) => stays_atomic(payload),
            _ => false,
        },
        &|application, id| {
            // GEN-10d, GEN-17: where each key and length that a shown field
            // needs is known, the fields themselves say what they show.
            if let Some(shown) = shows_a_connection(program, application) {
                return Some(shown);
            }
            // GEN-1a, GEN-17, TYPE-14, TYPE-16: a key selects what a field
            // shows, at any depth, and a pack can stand both inside and
            // outside a delta. So ask the ordinary-type walk about the whole
            // application, as a channel does (SVC-41). It reads one pack.
            if let Some(read) = structure(program, id)
                && crate::declared::packs_of(&read.generics).len() <= 1
            {
                return Some(crate::ordinary::never(
                    program,
                    &[(application, crate::ordinary::Ask::Ordinary)],
                    &[],
                ));
            }
            None
        },
        &|asked| has_outside_a_delta(program, asked),
    )
}

/// GEN-10d, GEN-17, TYPE-12: whether a field of the struct `application`, at
/// any depth, shows a window or an `atomic` outside every `delta`, where that
/// is an argument or a window that a declaration writes. An `atomic` that a
/// declaration writes itself leaves the struct ordinary.
///
/// A window is put in place of each connection among the arguments, and the
/// fields are then read for one. Substitution splits the arguments among the
/// packs and selects by each key, so every pack of every struct on the way is
/// followed. `None` where no connection is found and a field that is shown
/// waits for a key or the length of a pack, and where there is too much to
/// look at (GEN-13). A constant that selects nothing does not matter.
fn shows_a_connection(program: &Program, application: &Type) -> Option<bool> {
    let mut marked = application.clone();
    mark_connections(&mut marked);
    let open = Cell::new(false);
    let window = window_in_fields(program, &marked, Some(&open)).ok()?;
    (window.is_some() || !open.get()).then_some(window.is_some())
}

/// GEN-10d, GEN-17: whether what `part` shows waits for a key or for the
/// length of a pack. An application that is given a pack does not say which
/// parameter takes each argument. A spread of the pack alone, `...Ts`, shows
/// only what a parameter does.
fn waits_for_a_selection(program: &Program, part: &Type) -> bool {
    match part {
        Type::PackMember { .. } | Type::Unknown | Type::Hole => true,
        Type::Expansion { pattern, .. } => !matches!(**pattern, Type::Parameter { .. }),
        Type::Named { arguments, .. } => arguments.iter().any(|argument| match argument {
            Argument::Type(Type::Expansion { .. }) => true,
            Argument::Type(Type::Parameter { at, .. }) => program.is_type_pack(*at),
            _ => false,
        }),
        _ => false,
    }
}

/// Puts one window in place of each connection in `ty` outside a `delta`.
/// TYPE-9: an `atomic` that may yet normalize to its payload is none.
fn mark_connections(ty: &mut Type) {
    match ty {
        Type::Delta(_) => {}
        Type::RollingWindow { .. } => *ty = any_window(),
        Type::Atomic(payload) if stays_atomic(payload) => *ty = any_window(),
        _ => for_each_part(ty, &mut |part| match part {
            TypePart::Type(part) | TypePart::Key(part) => mark_connections(part),
            TypePart::Constant(_) => {}
        }),
    }
}

/// A window that stands for any connection.
fn any_window() -> Type {
    Type::RollingWindow {
        value: Box::new(Type::Scalar(Scalar::I64)),
        maximum: Constant {
            text: "1".to_string(),
            value: ConstantValue::Int(1),
        },
        minimum: None,
    }
}

/// UNIT-8, TYPE-12: whether `ty` is an ordinary value type, so that a null
/// written for an input of it is a value. True where there is too much to
/// look at (GEN-13).
pub(crate) fn is_ordinary(program: &Program, ty: &Type) -> bool {
    !is_signal(ty) && !non_ordinary(program, ty).unwrap_or(false)
}

/// The type under a `?` that marks what may be left out, as
/// [`Type::omission_removed`] has it, where the fields of a struct may be
/// what says so. TYPE-12: "A struct is an ordinary value type by its
/// fields", so the `?` of a `list<Recent>?`, with a window in a field of
/// `Recent`, is no part of what is published (TYPE-14). A type is left as it
/// is while a generic parameter still decides.
pub fn omission_removed<'t>(program: &Program, ty: &'t Type) -> &'t Type {
    checked_omission_removed(program, ty).unwrap_or(ty)
}

/// TYPE-14: determine whether the outer question mark denotes omission.
/// An incomplete field walk cannot decide between omission and a null.
fn checked_omission_removed<'t>(
    program: &Program,
    ty: &'t Type,
) -> Result<&'t Type, TypeStorageLimit> {
    let present = ty.omission_removed();
    if let Type::Nullable(payload) = present
        && payload.any_part(&|part| declared(program, part).is_some(), &|_| false)
        && (connection_in_ordinary(program, payload)
            || struct_with_a_window(program, payload)?.is_some())
    {
        return Ok(payload);
    }
    Ok(present)
}

/// UNIT-8, GEN-13: check the omission boundary of each declared temporal
/// input before body typing can use its nullable type to bind a null.
pub(crate) fn check_omission_limits(
    program: &Program,
    diagnostics: &mut hgl_diagnostics::Diagnostics,
) {
    use crate::program::{DeclarationKind, Role};

    for module in &program.modules {
        for (declaration, detail) in module.declarations.iter().zip(&module.details) {
            if declaration.kind.role() != Some(Role::Temporal)
                && declaration.kind != DeclarationKind::Operator
            {
                continue;
            }
            let Detail::Callable(signature) = detail else {
                continue;
            };
            for parameter in &signature.parameters {
                if !parameter.constant
                    && parameter.pack.is_none()
                    && checked_omission_removed(program, &parameter.ty).is_err()
                {
                    diagnostics.emit(crate::key_types::storage_limit(parameter.at));
                }
            }
        }
    }
}

/// UNIT-8: "For an optional signal input, writing `null` is equivalent to
/// omission (TYPE-14), and so it is for any temporal parameter whose type is
/// a `V?` of a V that is no ordinary value type". Such an argument takes its
/// place, so that one after it keeps its own, and then gives no value. For
/// an ordinary `T?` a written `null` is a value.
pub(super) fn null_is_omission(program: &Program, parameter: &Parameter) -> bool {
    !parameter.constant
        && parameter.pack.is_none()
        && (marks_omission(program, &parameter.ty)
            || parameter.ty == Type::Signal && parameter.has_default)
}

/// True for a `V?` whose `?` marks only that the input may be left out
/// (TYPE-14). TYPE-9: a generic atomic can normalize to an ordinary
/// type after substitution, so its null has to wait.
pub(super) fn marks_omission(program: &Program, ty: &Type) -> bool {
    omission_removed(program, ty) != ty && !names_parameter(ty)
}

/// TYPE-12: a connection can also be hidden in a declared field.
fn non_ordinary(program: &Program, ty: &Type) -> Result<bool, TypeStorageLimit> {
    if connection_in_ordinary(program, ty) {
        return Ok(true);
    }
    Ok(struct_with_a_window(program, ty)?.is_some())
}

/// GEN-1a, TYPE-12: the rule that a window in a field of a generic
/// argument breaks in an ordinary position of `signature`. `placed` gives a
/// position with that argument in it. A connection given to a value function
/// has been checked where it is given, so what is left is the type a call
/// writes, as in `is_present<Recent>(null)`. A callback's own phase governs
/// its types (FN-17). A `T?` inside a temporal signature is left to the
/// callee: core's reductions pass a member on through one.
pub(super) fn hidden_window_rejection(
    program: &Program,
    signature: &Signature,
    value: bool,
    placed: &impl Fn(&Type) -> Option<Type>,
) -> Result<Option<&'static str>, TypeStorageLimit> {
    let limited = Cell::new(false);
    let hidden = |position: &Type| {
        !matches!(position, Type::Function(_))
            && placed(position).is_some_and(|ty| {
                written_struct_with_a_window(program, &ty).map_or_else(
                    |_| {
                        limited.set(true);
                        true
                    },
                    |window| window.is_some(),
                )
            })
    };
    let rule = if value {
        signature
            .parameters
            .iter()
            .map(|parameter| &parameter.ty)
            .chain(&signature.result)
            .any(hidden)
            .then_some("FN-1")
    } else {
        temporal_ordinary_position_rejection(signature, false, &hidden)
    };
    if limited.get() {
        return Err(TypeStorageLimit);
    }
    Ok(rule)
}

/// GEN-1a: a temporal signature still requires ordinary types in const
/// inputs and in positions constrained by nested type constructors. What is
/// under a `?` inside such a type is tested only where `nullables`.
pub(super) fn temporal_ordinary_position_rejection(
    signature: &Signature,
    nullables: bool,
    unfit: &impl Fn(&Type) -> bool,
) -> Option<&'static str> {
    signature
        .parameters
        .iter()
        .find_map(|parameter| {
            if parameter.constant && unfit(&parameter.ty) {
                Some("GEN-1a, FN-1")
            } else {
                nested_ordinary_position_rejection(
                    &parameter.ty,
                    !parameter.constant && parameter.pack.is_none(),
                    nullables,
                    unfit,
                )
            }
        })
        .or_else(|| {
            signature.result.iter().find_map(|result| {
                nested_ordinary_position_rejection(result, false, nullables, unfit)
            })
        })
}

/// GEN-1a: test the parts of a temporal signature type that require an
/// ordinary value type. The `?` of a nullable temporal input can mark
/// omission (TYPE-14), that of an input of a temporal callback among them
/// (FN-17), and a `delta<V?>` of such a V is a `delta<V>` (TYPE-16a).
fn nested_ordinary_position_rejection(
    position: &Type,
    omissible: bool,
    nullables: bool,
    unfit: &impl Fn(&Type) -> bool,
) -> Option<&'static str> {
    let rule = Cell::new(None);
    // The parts whose own `?` may mark omission, by address: a part is tested
    // before those inside it, which it adds here.
    let omitted = RefCell::new(Vec::new());
    if omissible {
        omitted.borrow_mut().push(std::ptr::from_ref(position));
    }
    position.any_part(
        &|part| {
            match part {
                Type::Function(function) if !function.value => {
                    let inputs = (function.parameters.iter()).filter(|input| {
                        (input.declared())
                            .is_none_or(|input| !input.constant && input.pack.is_none())
                    });
                    (omitted.borrow_mut())
                        .extend(inputs.map(|input| std::ptr::from_ref(input.ty())));
                }
                Type::Delta(of) => omitted.borrow_mut().push(std::ptr::from_ref(&**of)),
                _ => {}
            }
            let rejected = match part {
                Type::Function(function) if function.value && function.types().any(unfit) => {
                    Some("FN-1")
                }
                Type::Atomic(payload) | Type::Set(payload) if unfit(payload) => {
                    Some("GEN-1a, TYPE-9")
                }
                Type::RollingWindow { value, .. } if unfit(value) => Some("GEN-1a, TYPE-11"),
                Type::Result { value, error } if unfit(value) || unfit(error) => {
                    Some("GEN-1a, TYPE-13")
                }
                Type::Dict { key, .. } if unfit(key) => Some("GEN-1a, TYPE-9"),
                Type::Nullable(payload)
                    if nullables
                        && !omitted.borrow().contains(&std::ptr::from_ref(part))
                        && unfit(payload) =>
                {
                    Some("GEN-1a, TYPE-14")
                }
                _ => None,
            };
            rule.set(rejected);
            rejected.is_some()
        },
        &|_| false,
    );
    rule.get()
}

/// GEN-1a.3: pass over an alternative that becomes no result type. The
/// whole result may be temporal. Only positions that require ordinary
/// values exclude connections (TYPE-9, TYPE-11 to TYPE-14).
pub(super) fn listed_output(
    program: &Program,
    written: &Type,
    project: &impl Fn(&Type) -> Type,
) -> Result<Option<Type>, TypeStorageLimit> {
    let ty = program.normalize_keys(project(written));
    let limited = Cell::new(false);
    let non_ordinary_here = |ty: &Type| {
        non_ordinary(program, ty).unwrap_or_else(|_| {
            limited.set(true);
            true
        })
    };
    let invalid = |part: &Type| match part {
        Type::Result { value, error } => non_ordinary_here(value) || non_ordinary_here(error),
        Type::Nullable(inner) | Type::Atomic(inner) | Type::RollingWindow { value: inner, .. } => {
            non_ordinary_here(inner)
        }
        // TYPE-1, TYPE-14: a dictionary's value may be temporal, its key
        // must be an ordinary, non-nullable, stable value. TYPE-25.3: a
        // struct has each part that its key names.
        Type::Set(key) | Type::Dict { key, .. } => {
            non_ordinary_here(key)
                || matches!(key.as_ref(), Type::Nullable(_))
                || crate::key_types::has_invalid_parts(program, key)
                || program.holds_unstable_float(key).unwrap_or_else(|_| {
                    limited.set(true);
                    true
                })
        }
        _ => false,
    };
    // GEN-7 I11: signal can constrain a temporal callback's input, but
    // cannot be a result or an entry in one.
    let signal = ty.any_part_within(&is_signal, &|_| false, &|part| {
        !matches!(part, Type::Function(_))
    });
    if signal || nested_atomic(written, project) {
        return Ok(None);
    }
    let invalid = invalid_listed_part(program, &ty, &invalid)?;
    if limited.get() {
        return Err(TypeStorageLimit);
    }
    Ok((!invalid).then_some(ty))
}

/// TYPE-9: substitution collapses nested atomics. Project the written
/// payload on its own before the outer wrapper can disappear.
fn nested_atomic(written: &Type, project: &impl Fn(&Type) -> Type) -> bool {
    let nested = |part: &Type| {
        matches!(part, Type::Atomic(inner)
            if matches!(project(inner), Type::Atomic(payload) if stays_atomic(&payload)))
    };
    written.any_part(&nested, &|_| false)
}

/// GEN-10d: the inferred split determines which parameter owns each
/// argument, both for projection and for recognizing a repeated visit.
struct StructKey<'a> {
    id: Id,
    key: String,
    arguments: &'a [Argument],
    widths: &'a Option<StructWidths>,
}

/// GEN-13: the two field walks share the bound on a struct's identity. One that
/// reports it takes the program's `limits`. One that passes the struct over
/// takes the default, so that no limit of a program hides what a field holds.
fn struct_key<'a>(limits: &Limits, ty: &'a Type) -> Option<StructKey<'a>> {
    let Type::Named {
        module,
        declaration,
        arguments,
        widths,
        ..
    } = ty
    else {
        return None;
    };
    let id = (*module, *declaration);
    let key = bounded_instance_key(limits, id, arguments, &[], &[])?;
    Some(StructKey {
        id,
        key,
        arguments,
        widths,
    })
}

type AppliedKey = (String, Option<StructWidths>);

#[derive(Default)]
struct ListedInstances(HashMap<Id, HashSet<AppliedKey>>);

impl ListedInstances {
    /// GEN-13d: only distinct applications of one declaration count together,
    /// and `most` of them are followed.
    fn enter(&mut self, id: Id, key: AppliedKey, most: usize) -> Result<bool, TypeStorageLimit> {
        let instances = self.0.entry(id).or_default();
        let fresh = instances.insert(key);
        if instances.len() > most {
            return Err(TypeStorageLimit);
        }
        Ok(fresh)
    }
}

/// GEN-1a, TYPE-12: apply the ordinary-position checks inside substituted
/// fields, including inherited ones. A temporal field itself is legal.
fn invalid_listed_part(
    program: &Program,
    ty: &Type,
    invalid: &dyn Fn(&Type) -> bool,
) -> Result<bool, TypeStorageLimit> {
    let pending = RefCell::new(Vec::new());
    let visit = |part: &Type| {
        if plain_struct(part) {
            pending.borrow_mut().push(part.clone());
        }
        invalid(part)
    };
    if ty.any_part(&visit, &|_| false) {
        return Ok(true);
    }
    // TYPE-6, GEN-13: recursive fields can return to a previous instance
    // or grow through their type arguments. Bound both the keys and walk.
    let mut seen = ListedInstances::default();
    loop {
        let Some(application) = pending.borrow_mut().pop() else {
            return Ok(false);
        };
        let StructKey {
            id,
            key,
            arguments,
            widths,
        } = struct_key(&program.limits, &application).ok_or(TypeStorageLimit)?;
        if !seen.enter(id, (key, widths.clone()), program.most_instances())? {
            continue;
        }
        if let Some(read) = structure(program, id) {
            let project = |inner: &Type| {
                program
                    .checked_struct_type_in(read, arguments, widths.as_deref(), inner)
                    .unwrap_or(Type::Unknown)
            };
            if read.members.iter().any(|m| nested_atomic(&m.ty, &project)) {
                return Ok(true);
            }
        }
        for field in program.field_types(&application).unwrap_or_default() {
            // TYPE-14: only the outer question mark can mark omission.
            let value = match &field {
                Type::Nullable(inner) => inner.as_ref(),
                other => other,
            };
            if is_signal(value) || value.any_part(&visit, &|_| false) {
                return Ok(true);
            }
        }
    }
}

/// True where a part of `ty` that `test` finds stands outside every
/// `delta`. A struct's argument stands where the struct's fields have the
/// parameter it is given for. `whole` is asked first, once for an application
/// with such an argument, whether its fields show one. Where it does not tell,
/// `has` says whether a field has the parameter of that argument outside a
/// `delta`.
fn outside_a_delta(
    program: &Program,
    ty: &Type,
    test: &dyn Fn(&Type) -> bool,
    whole: &dyn Fn(&Type, Id) -> Option<bool>,
    has: &dyn Fn((Id, usize)) -> bool,
) -> bool {
    let found = |part: &Type| {
        if test(part) {
            return true;
        }
        let (
            Some((id, read)),
            Type::Named {
                arguments, widths, ..
            },
        ) = (declared(program, part), part)
        else {
            return false;
        };
        // The parameter that takes each such argument, looked for as asked.
        let mut slots = arguments
            .iter()
            .enumerate()
            .filter(|(_, argument)| {
                matches!(argument, Argument::Type(given)
                    if outside_a_delta(program, given, test, whole, has))
            })
            .map(|(index, _)| read.slot_in(index, arguments.len(), widths.as_deref()))
            .peekable();
        match slots.peek() {
            None => false,
            Some(None) => true,
            Some(Some(_)) => whole(part, id)
                .unwrap_or_else(|| slots.any(|slot| slot.is_none_or(|slot| has((id, slot))))),
        }
    };
    ty.any_part_within(&found, &|_| false, &|part| {
        !matches!(part, Type::Delta(_)) && declared(program, part).is_none()
    })
}

/// TIME-9a.3: these core calls can use the structure of a list or
/// dictionary without taking an ordinary value from its children.
pub(super) fn structure_only(
    ty: &Type,
    program: &Program,
    (module, declaration): (usize, usize),
) -> bool {
    if program.core() != Some(module) {
        return false;
    }
    let name = &program.modules[module].declarations[declaration].name;
    // TYPE-14: the omission mark is no part of the structure.
    match omission_removed(program, ty) {
        Type::Dict { .. } => matches!(name.as_str(), "len" | "keys" | "has"),
        Type::List { .. } => name == "len",
        _ => false,
    }
}

/// TIME-9a.3: follow only endpoint children. A set member, a dictionary
/// key, an atomic payload and a window entry are already whole values.
pub(super) fn has_abstract_child(program: &Program, ty: &Type) -> bool {
    let mut pending = vec![ty.clone()];
    let mut visited = Vec::new();
    while let Some(ty) = pending.pop() {
        match ty {
            Type::Nullable(inner)
            | Type::List { element: inner, .. }
            | Type::Dict { value: inner, .. } => pending.push(*inner),
            Type::Tuple(parts) => pending.extend(parts),
            Type::Named {
                module,
                declaration,
                ref arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let owner = program.modules[module].declarations[declaration].typing_owner();
                if program.body_tree.owner(owner).declaration.abstract_struct {
                    return true;
                }
                // GEN-13: this only ends the walk, and no instance is made. A
                // limit of the program would hide the child.
                if !visited.contains(&ty)
                    && bounded_instance_key(
                        &Limits::DEFAULT,
                        (module, declaration),
                        arguments,
                        &[],
                        &[],
                    )
                    .is_some()
                {
                    pending.extend(program.field_types(&ty).unwrap_or_default());
                    visited.push(ty);
                }
            }
            _ => {}
        }
    }
    false
}

/// TIME-7, CTRL-10: a branch can have the type of its place even when
/// one of its result paths would have to publish a child as its parent.
fn changes_publication_type(value: &hir::Expr, place: &Type) -> bool {
    if place != &value.ty && !matches!(place, Type::Nullable(inner) if **inner == value.ty) {
        return true;
    }
    match &value.kind {
        ExprKind::Widen(inner) => changes_publication_type(inner, place),
        _ => value.kind.branch_values().is_some_and(|arms| {
            arms.into_iter()
                .any(|arm| changes_publication_type(arm, place))
        }),
    }
}

impl super::Typer<'_> {
    /// TYPE-12, CTRL-10: a join or box can hide the actual child behind
    /// its abstract parent or `any`. Follow only the paths giving the
    /// value, and report once at the operand the consumer takes.
    pub(super) fn reject_window_value(&mut self, value: &hir::Expr) -> bool {
        self.reject_window_path(value, value.at)
    }

    fn reject_window_path(&mut self, value: &hir::Expr, at: Location) -> bool {
        if value.ty.is_untold() {
            return false;
        }
        if self.reject_window_read(&value.ty, at) {
            return true;
        }
        // A graph can wire an entry as its abstract parent. Only when
        // the enclosing literal is itself read whole do its entries need
        // values. Do not inspect a projection's receiver or a call's inputs.
        let mut reads = |entry: &hir::Expr| self.reject_window_path(entry, at);
        match &value.kind {
            ExprKind::Widen(inner)
            | ExprKind::NullableValue(inner)
            | ExprKind::NullRead { value: inner, .. } => reads(inner),
            ExprKind::Construct { arguments, .. } => arguments.iter().any(|arg| reads(&arg.value)),
            ExprKind::Tuple(parts) | ExprKind::Sequence(parts) => parts.iter().any(reads),
            ExprKind::Pairs(parts) => parts.iter().any(|(key, value)| reads(key) || reads(value)),
            ExprKind::ListComprehension { entry, .. } => reads(entry),
            _ => value
                .kind
                .branch_values()
                .is_some_and(|arms| arms.into_iter().any(reads)),
        }
    }

    /// TYPE-12, TIME-7: a collection entry either supplies a value
    /// or is written to a particular child of the result.
    pub(super) fn reject_window_entry(&mut self, value: &hir::Expr, place: Option<&Type>) -> bool {
        match place {
            Some(place) => self.reject_window_publication(value, place),
            None => self.reject_window_value(value),
        }
    }

    /// TIME-7, TYPE-12: publishing a whole payload or boxing it as
    /// `any` reads the value. A structural result can forward its children.
    pub(super) fn reject_window_publication(&mut self, value: &hir::Expr, result: &Type) -> bool {
        // TYPE-8, TYPE-14: both `any` and `any?` box an ordinary value.
        let whole = matches!(
            super::fit::not_null(Some(result)),
            Some(Type::Atomic(_) | Type::Scalar(Scalar::Any))
        );
        // TIME-7, TYPE-9: compare the hook read with the place as the
        // hook sees it. Atomic siblings have already become their payloads.
        let changes_type = !self.modes.graph() && {
            let place = ordinary_place(self.env.program, result);
            changes_publication_type(value, &place)
        };
        (whole || changes_type) && self.reject_window_value(value)
    }

    /// TYPE-12: check the actual type at a place that takes a whole value.
    /// An abstract parameter can hide a window in its child's fields.
    pub(super) fn reject_window_read(&mut self, ty: &Type, at: Location) -> bool {
        use hgl_diagnostics::Category;

        if self.modes.type_query() {
            return false;
        }
        // GEN-7: only an instance with a non-ordinary type argument
        // can introduce a window field. This is the same condition that
        // makes a nullable parameter mark omission (TYPE-12, TYPE-14).
        // Every place that takes a value waits so, a `state`, a `cache`,
        // `start` and a source among them.
        if !self.env.signature.generics.is_empty() && names_parameter(ty) {
            let owner = self.env.declaration.typing_owner();
            self.env.program.defer_omission_to_instances(
                owner,
                (owner, None),
                crate::obligations::Entry::ValueCheck,
                at,
            );
        }
        // Most reads have no struct to instantiate.
        if !ty.any_part(&plain_struct, &|_| false) {
            return false;
        }
        let structure = match struct_with_a_window(self.env.program, ty) {
            Ok(Some(structure)) => structure,
            Ok(None) => return false,
            Err(_) => {
                self.results
                    .diagnostics
                    .emit(crate::key_types::storage_limit(at));
                return true;
            }
        };
        let what = if structure == *ty {
            format!("`{ty}` has")
        } else {
            format!("`{ty}` holds `{structure}`, which has")
        };
        self.results.diagnostics.emit(
            crate::error(
                Category::Type,
                crate::codes::TYPE_NOT_ORDINARY,
                at,
                format!(
                    "{what} a window in a field, so this connection has no ordinary value to read"
                ),
                "TYPE-12",
            )
            .with_note(
                "read a field by its own type, or pass the input on with `return` or `out =`",
            ),
        );
        true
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
pub(crate) fn struct_with_a_window(
    program: &Program,
    ty: &Type,
) -> Result<Option<Type>, TypeStorageLimit> {
    // TYPE-12: this walk skips delta fields. Even if delta<T> needs the
    // original argument, a sibling field of type T holds the list.
    let held = Reading {
        program,
        purpose: Purpose::OrdinaryFields,
    }
    .value(ty);
    written_struct_with_a_window(program, &held)
}

/// TYPE-12: finds a window in a struct's instantiated fields before
/// converting a connection to its held value. Fields already rejected for
/// recursion are excluded from projection.
pub(crate) fn written_struct_with_a_window(
    program: &Program,
    ty: &Type,
) -> Result<Option<Type>, TypeStorageLimit> {
    window_in_fields(program, ty, None)
}

/// [`written_struct_with_a_window`]. With `open`, a part that
/// [`waits_for_a_selection`], or that is too much to look at (GEN-13), is not
/// looked into, and sets it.
fn window_in_fields(
    program: &Program,
    ty: &Type,
    open: Option<&Cell<bool>>,
) -> Result<Option<Type>, TypeStorageLimit> {
    let waits = |part: &Type| open.is_some() && waits_for_a_selection(program, part);
    let skipped = || {
        if let Some(open) = open {
            open.set(true);
        }
    };
    let recursive_fields = &program.rejected_recursive_fields;
    // The test of a type's parts takes a shared closure, which adds to the
    // list through this cell.
    let structs = RefCell::new(Vec::new());
    let window_in = |ty: &Type| {
        ty.any_part_within(
            &|part| {
                if waits(part) {
                    skipped();
                    return false;
                }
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
            &|part| !matches!(part, Type::Delta(_) | Type::Named { .. }) && !waits(part),
        )
    };
    window_in(ty);
    // TYPE-6, GEN-13: visit each distinct instance, bounding its type
    // weight, key and number of applications per declaration.
    let mut seen = ListedInstances::default();
    let mut next = 0;
    loop {
        let Some(application) = structs.borrow().get(next).cloned() else {
            return Ok(None);
        };
        next += 1;
        if weight(&application) > WEIGHT {
            skipped();
            continue;
        }
        let Some(StructKey {
            id: owner,
            arguments,
            widths,
            key,
        }) = struct_key(&Limits::DEFAULT, &application)
        else {
            skipped();
            continue;
        };
        if !seen.enter(owner, (key, widths.clone()), crate::INSTANCES)? {
            continue;
        }
        let Some(read) = structure(program, owner) else {
            continue;
        };
        let has_window = if read
            .members
            .iter()
            .any(|member| recursive_fields.contains(&(owner, member.at)))
        {
            // Avoid projecting a rejected recursive field even once. Its
            // computed arguments may grow before the next instance check.
            read.members
                .iter()
                .enumerate()
                .filter(|(_, member)| !recursive_fields.contains(&(owner, member.at)))
                .filter_map(|(index, _)| {
                    program.specialized_member(read, arguments, widths.as_deref(), index)
                })
                .any(|field| window_in(&field))
        } else {
            program
                .field_types(&application)
                .iter()
                .flatten()
                .any(&window_in)
        };
        if has_window {
            return Ok(Some(application));
        }
    }
}

/// Which parts of a type the reader needs (TYPE-9, TYPE-11, TYPE-12).
enum Purpose {
    /// The value held, including the exact types of its deltas.
    Value,
    /// An assignment target, where a window takes arrivals.
    Place,
    /// Only the fields outside deltas, for the ordinary value check.
    OrdinaryFields,
}

/// What the atomics and windows inside a type are taken as.
struct Reading<'a> {
    program: &'a Program,
    purpose: Purpose,
}

impl Reading<'_> {
    /// `ty` as the value held ([`held_value`]).
    fn value(&self, ty: &Type) -> Type {
        let deltas = !matches!(self.purpose, Purpose::OrdinaryFields);
        held_value(self.program, ty, deltas, &|window| match self.purpose {
            Purpose::Place => window.clone(),
            _ => window_value(window),
        })
    }
}

/// True where a field of a struct with several packs has the struct's
/// parameter outside every `delta`, as [`in_a_delta`] says where one has it
/// inside. It reads no key. A field
/// `Box<delta<T>>` has it only inside, and so has a `Box<Only<T>>` where
/// `Only` has its own only inside.
///
/// A struct may hold itself (TYPE-6), so the parameters that stand outside
/// are gathered until a pass over those met adds none.
fn has_outside_a_delta(program: &Program, asked: (Id, usize)) -> bool {
    // The test of a type's parts takes a shared closure, which adds to the
    // list through this cell.
    let met = RefCell::new(vec![asked]);
    let mut outside: Vec<(Id, usize)> = Vec::new();
    loop {
        let before = (met.borrow().len(), outside.len());
        let mut next = 0;
        loop {
            // The list is let go of here, as the fields looked at add to it.
            let Some((id, parameter)) = met.borrow().get(next).copied() else {
                break;
            };
            next += 1;
            if outside.contains(&(id, parameter)) {
                continue;
            }
            let Some(read) = structure(program, id) else {
                continue;
            };
            let named = names_at(read.generics[parameter].at);
            let has = |inner: (Id, usize)| {
                if !met.borrow().contains(&inner) {
                    met.borrow_mut().push(inner);
                }
                outside.contains(&inner)
            };
            if read
                .members
                .iter()
                .any(|member| outside_a_delta(program, &member.ty, &named, &|_, _| None, &has))
            {
                outside.push((id, parameter));
            }
        }
        if outside.contains(&asked) {
            return true;
        }
        if before == (met.borrow().len(), outside.len()) {
            return false;
        }
    }
}

/// TST-3, CTRL-10: an `any` join can hide the trace returned by a
/// branch. Only result paths matter, never guards or earlier statements.
pub(super) fn boxed_trace(value: &hir::Expr) -> bool {
    if !matches!(
        super::fit::not_null(Some(&value.ty)),
        Some(Type::Scalar(Scalar::Any))
    ) {
        return false;
    }
    match &value.kind {
        // ERR-12, TYPE-8: a block can read an any? or box a whole
        // nullable before its enclosing place sees the block's tail.
        ExprKind::NullRead { value: inner, .. } | ExprKind::Widen(inner) => trace_result(inner),
        _ => value
            .kind
            .branch_values()
            .is_some_and(|arms| arms.into_iter().any(trace_result)),
    }
}

/// CTRL-10: an inferred conditional with no else can hold a nullable trace.
pub(super) fn trace_type(ty: &Type) -> bool {
    matches!(super::fit::not_null(Some(ty)), Some(Type::Trace { .. }))
}

/// TST-3: a trace used directly, optionally or selected into an ordinary box.
pub(super) fn trace_result(value: &hir::Expr) -> bool {
    trace_type(&value.ty) || boxed_trace(value)
}

/// True when the value is a trace or holds one at any depth.
pub(super) fn holds_trace(value: &hir::Expr) -> bool {
    boxed_trace(value)
        || value
            .ty
            .any_part(&|part| matches!(part, Type::Trace { .. }), &|_| false)
}

/// TST-16: "A trace given to a `const fn` is an ordinary value there:
/// for a result type T a `list<tuple<datetime, delta<T>>>`, one tuple
/// for each publication, in time order."
///
/// Convert before a branch is boxed (CTRL-10, TYPE-8). A collection
/// containing a trace is still an escape, so never descend into entries.
pub(super) fn publications(mut value: hir::Expr) -> hir::Expr {
    if boxed_trace(&value) {
        list_branch_traces(&mut value);
        return value;
    }
    // TST-3, ERR-12: a recording exists only in a test. Read an
    // inferred optional recording before asking for its publications.
    if let Type::Nullable(payload) = &value.ty
        && matches!(**payload, Type::Trace { .. })
    {
        let ty = (**payload).clone();
        let at = value.at;
        value = hir::Expr::unsettled(
            ExprKind::NullRead {
                value: Box::new(value),
                raise: hir::Raise::Test,
                code: hir::NULL_READ_CODE,
            },
            ty,
            at,
        );
    }
    let Type::Trace { cell, .. } = &value.ty else {
        return value;
    };
    let ty = Type::List {
        element: Box::new(Type::Tuple(vec![
            Type::Scalar(Scalar::Datetime),
            (**cell).clone(),
        ])),
        size: None,
    };
    let at = value.at;
    hir::Expr::unsettled(ExprKind::Publications(Box::new(value)), ty, at)
}

/// TST-16: keep each block and its statements in the selected arm.
fn list_branch_traces(value: &mut hir::Expr) {
    match &mut value.kind {
        ExprKind::Block {
            value: Some(tail), ..
        } => {
            list_branch_traces(tail);
            if trace_type(&value.ty) {
                value.ty = tail.ty.clone();
            }
        }
        // ERR-12: keep the checked read and its failure site around the
        // optional box. Only the selected arm supplies publications.
        ExprKind::NullRead { value: inner, .. } if !trace_type(&value.ty) => {
            list_branch_traces(inner);
        }
        // TYPE-8: the whole nullable recording cannot itself be boxed.
        ExprKind::Widen(inner) if trace_type(&inner.ty) => {
            let empty = hir::Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at);
            *value = publications(std::mem::replace(inner.as_mut(), empty));
        }
        ExprKind::If {
            then, otherwise, ..
        } if !trace_type(&value.ty) => {
            list_branch_traces(then);
            if let Some(other) = otherwise {
                list_branch_traces(other);
            }
        }
        _ if trace_type(&value.ty) => {
            let empty = hir::Expr::unsettled(ExprKind::Unread, Type::Unknown, value.at);
            *value = publications(std::mem::replace(value, empty));
        }
        _ => {}
    }
}

/// TST-5: an eval gives the publications of its input. A type that
/// still names a generic parameter stands for its cells during inference.
/// TYPE-14, TYPE-16a: a `?` that marks omission is no part of a cell.
pub(super) fn trace_input_type(program: &Program, ty: Type) -> Type {
    let cell = if names_parameter(&ty) || matches!(ty, Type::Unknown | Type::Hole) {
        ty
    } else {
        Type::trace_cell(omission_removed(program, &ty).clone())
    };
    Type::Trace {
        cell: Box::new(cell),
        style: None,
    }
}

/// UNIT-8: [`marks_omission`] of an input's type, or of what the trace of
/// one is of (TST-5).
pub(super) fn input_marks_omission(program: &Program, ty: &Type) -> bool {
    marks_omission(program, ty)
        || (ty.trace_payload().as_ref()).is_some_and(|ty| marks_omission(program, ty))
}

/// TST-5, TYPE-16a: an input's type once the call's arguments are known, as
/// its trace where `form_trace` asks for one. A cell of a generic input was a
/// stand-in for its type, whose `?` the arguments may make a mark of omission.
pub(super) fn settled_input_type(program: &Program, ty: Type, form_trace: bool) -> Type {
    match ty.trace_payload() {
        _ if form_trace => trace_input_type(program, ty),
        Some(of) if marks_omission(program, &of) => trace_input_type(program, of),
        _ => ty,
    }
}

/// TST-5: true for the trace of a parameter that is a `signal`, or that a
/// generic argument makes one (GEN-2). It has "no value (TYPE-12) and no
/// delta (TYPE-16) for a cell to be", so it takes "a trace of ticks".
pub(super) fn takes_ticks(trace: &Type) -> bool {
    matches!(trace, Type::Trace { cell, .. } if signal_cell(cell))
}

/// True for the cell of such a trace.
pub(super) fn signal_cell(cell: &Type) -> bool {
    is_signal(match cell {
        Type::Delta(of) => of,
        other => other,
    })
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

/// GEN-13: long chains of distinct declarations and repeated applications
/// do not exhaust the budget of a later declaration.
#[test]
fn listed_fields_count_instances_per_declaration() {
    let most = 3;
    let mut seen = ListedInstances::default();
    let mut enter = |id, key: &str| seen.enter(id, (key.to_owned(), None), most);
    for index in 0..=most {
        assert_eq!(enter((0, index), ""), Ok(true));
    }
    let id = (1, 0);
    for index in 0..most {
        assert_eq!(enter(id, &index.to_string()), Ok(true));
    }
    assert_eq!(enter(id, "0"), Ok(false));
    assert_eq!(enter(id, "extra"), Err(TypeStorageLimit));
}
