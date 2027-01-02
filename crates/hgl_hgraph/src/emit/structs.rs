//! The temporal form of a struct, a tuple and an atomic struct: the
//! family of the dispatch point (`forms`) that writes them, and what a
//! struct the value code writes (`composites`) tells hgraph so that it is
//! one. Part of the transpiler, the last stage.
//!
//! TYPE-9: "Temporalization recursively maps tuples/structs to child
//! fields ... `atomic<V>` stops expansion at a complete ordinary V".
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `struct Quote { bid: i64, ask: i64 }` | beside the aggregate `composites` writes, `hgraph::native_bundle<Quote>`, its nominal schema and its members, and `hglrt::type_named` of it and of its delta, its HGL name |
//! | A temporal value of `Quote` | hgraph's `NativeTSB<Quote>`, a nominal bundle whose whole value is the aggregate, with a child endpoint for each field; where a field is optional (TYPE-4), hgraph's `NominalTSB` of `Quote` with each field's own form, an optional one `TS<Optional<T>>` |
//! | A temporal value of `tuple<i64, str>` | hgraph's `UnNamedTSB` of a field for each position, named by it: `"0"`, `"1"` |
//! | A tuple with members wired as a constant (FN-3) | `::hglrt::constant<T, Schema>` publishes all its positions in the first cycle |
//! | A temporal value of `atomic<Quote>` | `TS<Quote>`: one endpoint whose value is the whole struct |
//! | A read of one whole in a hook (TIME-1) | `::hglrt::checked_whole(view)`, checked when it runs: "requires `all_valid` of it", an optional child that is not valid read as null |
//! | `quote.bid`, `pair[0]` read in a hook | the read of that child's own view, `::hglrt::child<0>(quote)`, as its form reads it |
//! | `valid(quote.bid)`, `modified`, `all_valid`, `delta_value`, `last_modified` of a child (TIME-9, END-8) | the library's natives given the child's view |
//! | `all_valid(quote)` (TIME-9) | `::hglrt::fn_all_valid(quote)`: every field valid by its own `valid`, an optional one aside |
//! | `return value`, `out = value` (TIME-7) | `::hglrt::publish(out_, value);`: a whole value publishes each field, a delta each field it holds |
//! | `out.bid = value` in a `when` (TIME-7: "admitted piecewise mutation") | the publication of the field's child, as its form publishes |
//! | `out.tags = value`, `tags: atomic<list<i64>>?` (TYPE-14) | `::hglrt::give_or_withdraw(value, ...)`: the publication of what `value` holds, or `::hglrt::withdraw_part(out_, {1}, where)` for a null, which leaves the field out |
//! | `delta_value(quote)` (END-3, TYPE-16) | `::hglrt::fn_delta_value(quote)`: each field that published in the cycle, with its delta |
//! | `update(quote).bid` in a graph (EXPR-7) | `::hglrt::field_port<0>(port)`, the child's own connection |
//! | `quote.bid = price` in a graph, `quote` a `var` connection (EXPR-15) | `quote = ::hglrt::replaced_field<0>(quote, price);`, a new structural port (`graphs` writes the statement) |
//! | `whole(quote).bid` of an atomic struct in a graph | `::hglrt::atomic_field<0, S>(wiring_, port)`, a node that publishes the field at each whole publication |
//! | A cell of a trace of one (TST-5) | a `hglrt::testing::Cell<T>`: its delta, or its whole value (`Whole<T>`); a trace of an atomic struct one of `hglrt::atomic_trace<S>`, whose cell, the whole struct, is its delta |
//! | A tuple field, `cells: tuple<str, i64>`, of a concrete struct or a pack's (TYPE-9, GEN-10) | the tuple's own form, this family's `UnNamedTSB`; the struct's nominal bundle holds the field as that form's value, hgraph's structural bundle of its positions, `::hglrt::tuple_value<::hgraph::Str, ::hgraph::Int>`, and a pack struct's bundle takes each of the pack's types as an argument, `::hglrt::bundle_value<Ts_p_>...` |
//! | An ordinary struct wired into an `atomic` of it (FN-3) | `::hglrt::constant<S, ::hgraph::TS<S>>`, one publication of the whole struct |
//! | A nullable tuple field, `cells: tuple<i64, str>?` (TYPE-9, TYPE-14) | the `nullables` family's `::hglrt::null_or` of the tuple's form, in a bundle of the struct's own (`::hglrt::parted`); its nominal bundle holds hgraph's `Optional` of the tuple's value |
//! | A window field of a nullable, a collection or a tuple, `prices: rolling_window<f64?, 3>` (TYPE-11) | the window's own form; the struct's nominal bundle holds its samples whole, `::hglrt::window_value<::std::optional<::hgraph::Float>>` |
//! | A field `of: atomic<Order?>` of a struct with no parent, child or parameter (TYPE-9) | the `wholes` family's `TS<::std::optional<Order>>`; the bundle holds the same value, `::hglrt::whole_value<::std::optional<Order>>` |
//! | A field `levels: atomic<list<i64>?>?` or `prices: rolling_window<f64, 5>?` including generic and inherited fields (TYPE-5, TYPE-14) | the form of what is under the `?`; the bundle holds it as `::hglrt::omitted_value<...>`, and a null leaves the child with no value |
//! | A list field, `counts: list<i64>`, a list position (TYPE-9) | the list's own form, the `lists` family's `TSL`, asked of the dispatch point; the struct's nominal bundle holds the field as the value hgraph holds that `TSL` as, `::hglrt::list_value<::hgraph::Int>`; read and published through the list's own form (endpoints.h, `whole` and `publisher`) |
//!
//! An atomic struct that holds an optional field, at any depth, is one
//! endpoint of the whole struct as any other is: hgraph maps the C++
//! optional of the field to its `Optional`, a null to a published null.
//!
//! A set and a dictionary field are children of the `keyed` family's own
//! forms, `TSS` and `TSD`, and the struct's nominal bundle holds them as
//! hgraph's Set and Map of a key and of an entry's value (TYPE-9).
//!
//! A struct with no field and `tuple<>` are bundles with no child: valid once
//! their one value is published, which ticks once (TIME-7, TIME-9).
//!
//! A plain abstract struct has the form of the fields it declares, and no whole
//! value (TIME-9a.3): what a graph knows of the struct given is `given`'s.
//!
//! Not this family's, and reported: a plain abstract struct with no field, a
//! struct with an unsupported generic value argument kind (such as `str` or
//! non-finite `f64`), a tuple field with an
//! atomic position, a tuple as a list's element in a struct's bundle, or as that of
//! a window that is not itself the field, a struct or a tuple with a part whose form is not a scalar's, an enum's, a
//! nullable's, a list's, a window's, a set's, a dictionary's or another of
//! this family's.

use std::cell::RefCell;

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, Hook, Publication, Stmt, Value};
use hgl_analyser::{
    Argument, Constant, ConstantValue, DeclarationKind, Detail, GenericKind, GenericParameter,
    LayoutChecks, NamedKind, Program, Scalar, Type, TypeValues, omission_removed,
};
use hgl_lower::types::{fields_of, fixed_list_size, holds_window, inherited};

use super::Emitter;
use super::composites::{indirect_payload, takes_windows};
use super::endpoints::{checked_reader, declared_child};
use super::forms::Family;
use super::graphs::{Printer, WIRING};
use super::keyed::{id, keyable, keyed_by_set};
use super::names;
use super::natives::is_native_value;
use super::nodes::{Kind, OUT, Role};
use super::reasons;
use super::statements::Scope;
use super::types::{Declaring, cpp_type, cpp_type_in};
use super::values::INDENT;
use super::windows::{held_apart, sample, whole_element};
use crate::runtime;
use hgl_diagnostics::Location;
use hgl_lower::wire::{Operand, Unwritten};

mod cycles;

use cycles::closes_cycle;

/// The structs' family: structs, tuples and atomic structs.
pub(super) struct Structs;

/// The struct `(module, declaration)` that `ty` names, where it is one
/// hgraph holds as a nominal bundle: concrete, with a supported schema
/// for each field and generic type argument ([`bundle_field`]).
pub(super) fn bundled(program: &Program, ty: &Type) -> Option<(usize, usize)> {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return None;
    };
    bundles(program, ty, 0, &mut Vec::new()).then_some((*module, *declaration))
}

/// True where hgraph holds a value of the concrete struct `ty` whole, as the
/// leaf of an abstract parent, though it is not [`bundled`]: a field of it is an
/// atomic that no bundle has a schema for, an optional or a collection among
/// them, `on: atomic<Instrument?>`, or it is a collection that leads back to the
/// struct, `parts: dict<str, atomic<Shape>>` ([`closes_cycle`]). `bundle_traits`
/// writes the bundle of a struct with a parent all the same, that field as one
/// opaque value (`hglrt::configured`), so an `atomic<S>` of it is one endpoint
/// too (TYPE-3, TYPE-9). It has no form as a plain connection, whose fields are
/// children.
pub(super) fn carried(program: &Program, ty: &Type) -> bool {
    carried_in(program, ty, 0, &mut Vec::new())
}

/// [`carried`], sharing the recursion `depth` and `checked` set with
/// [`member_field`] when an optional of the leaf is a struct's field.
fn carried_in(
    program: &Program,
    ty: &Type,
    depth: usize,
    checked: &mut Vec<(Type, usize)>,
) -> bool {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return false;
    };
    let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
        return false;
    };
    let whole = |name: &str, field: &Type| {
        (matches!(field, Type::Atomic(_))
            || closes_cycle(program, (*module, *declaration), name, field))
            && cpp_type(program, field).is_some()
    };
    depth <= 32
        && !read.parents.is_empty()
        && read.generics.is_empty()
        && !inherited(program, *module, *declaration)
        && cpp_type(program, ty).is_some()
        && super::composites::has_delta(program, ty)
        && nominal_parents(program, &read.parents).is_some()
        && fields_of(program, ty).is_some_and(|fields| {
            fields.iter().all(|(member, field)| {
                whole(&member.name, field)
                    || member_field(program, false, field, depth, checked).is_some()
            })
        })
}

/// True where hgraph has no value of the concrete struct `ty`, not even as the
/// leaf of an abstract parent: it is generic, and an argument or a field of it is
/// an `any`, which has no scalar in hgraph (TYPE-8), or an argument holds a
/// window, which has no schema as an argument ([`windowed`]). Its bundle is
/// written in the struct's template (`bundle_traits`), which cannot tell that
/// argument from another, and does not compile for it. Such a struct is used in
/// ordinary code alone, and no connection holds one.
pub(super) fn unheld_leaf(program: &Program, ty: &Type) -> bool {
    fn part(program: &Program, ty: &Type, seen: &mut Vec<Type>) -> bool {
        match ty {
            Type::Scalar(Scalar::Any) => true,
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                // A field of a struct that is not generic is held opaque instead. One
                // with a pack is generic with no argument too (GEN-10).
                let details = program.modules[*module].details.get(*declaration);
                let generic =
                    matches!(details, Some(Detail::Struct(read)) if !read.generics.is_empty());
                if !generic || seen.contains(ty) {
                    return false;
                }
                seen.push(ty.clone());
                windowed(arguments) || arguments.iter().any(
                    |argument| matches!(argument, Argument::Type(ty) if part(program, ty, seen)),
                ) || fields_of(program, ty).is_some_and(|fields| {
                    fields.iter().any(|(_, field)| part(program, field, seen))
                })
            }
            // TYPE-18: a composite with a `Type` in it is one opaque value.
            Type::Tuple(_) | Type::List { .. } | Type::Set(_) | Type::Dict { .. }
                if program.holds_type_value(ty) == Ok(true) =>
            {
                false
            }
            Type::Tuple(positions) => positions.iter().any(|ty| part(program, ty, seen)),
            Type::List { element, .. } | Type::Set(element) => part(program, element, seen),
            Type::Nullable(payload) | Type::Atomic(payload) => part(program, payload, seen),
            Type::Dict { key, value } => part(program, key, seen) || part(program, value, seen),
            _ => false,
        }
    }
    part(program, ty, &mut Vec::new())
}

/// True where `ty` is an abstract struct that hgraph can hold whole as an
/// atomic value (`TS<S>`, TYPE-3, TYPE-6, TYPE-9, TYPE-16, TYPE-18): its C++
/// class, `type_named`, and `delta_of<S>` layout are written, with every
/// generic argument supported.
pub(super) fn abstract_atomic(program: &Program, ty: &Type) -> bool {
    abstract_atomic_in(program, ty, 0, &mut Vec::new())
}

/// [`abstract_atomic`], sharing the recursion `depth` and `checked` set with
/// [`bundle_field`] when an abstract struct appears as a field or generic
/// argument of a bundled struct.
fn abstract_atomic_in(
    program: &Program,
    ty: &Type,
    depth: usize,
    checked: &mut Vec<(Type, usize)>,
) -> bool {
    let Type::Named {
        module,
        declaration,
        arguments,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return false;
    };
    // TYPE-3, TYPE-6, TYPE-9, TYPE-16, TYPE-18: trace cells and
    // `as_struct_recording<S>` need an emitted `hglrt::delta_of<S>`
    // specialization, so delta-less abstract structs (self-holding or
    // `Type`-holding) are declined just as concrete ones are in `bundles`.
    if windowed(arguments)
        || !inherited(program, *module, *declaration)
        || cpp_type(program, ty).is_none()
        || !super::composites::has_delta(program, ty)
    {
        return false;
    }
    arguments.iter().all(|argument| match argument {
        Argument::Type(ty) => bundle_field(program, ty, depth + 1, checked).is_some(),
        Argument::Constant(constant) => {
            bundle_value_argument(&constant.value)
                || matches!(
                    constant.value,
                    ConstantValue::Str(_) | ConstantValue::Duration(_)
                )
        }
        Argument::NoResult => false,
    })
}

/// True where one of a struct's `arguments` holds a window. Its samples and its
/// arrival have a C++ type each (`hglrt::windowed`), but hgraph has no schema
/// to name the window by, so a struct given one is an ordinary value alone
/// (TYPE-11, TYPE-16).
fn windowed(arguments: &[Argument]) -> bool {
    arguments
        .iter()
        .any(|argument| matches!(argument, Argument::Type(ty) if holds_window(ty)))
}

/// True where a concrete generic value argument can be encoded in a C++
/// nominal bundle schema (`hglrt::nominal_struct_name`, TYPE-3, TYPE-9).
fn bundle_value_argument(constant: &ConstantValue) -> bool {
    match constant {
        ConstantValue::Int(_) | ConstantValue::Bool(_) => true,
        ConstantValue::Float(number) => number.is_finite(),
        ConstantValue::Member(member) => member.of.is_some(),
        ConstantValue::Type(ty) => ty.identity().is_some(),
        _ => false,
    }
}

/// Check the fields of this particular application, giving each field
/// the struct's generic arguments before looking up its schema (TYPE-3,
/// TYPE-4). `depth` bounds the structs it holds (TYPE-6).
fn bundles(program: &Program, ty: &Type, depth: usize, checked: &mut Vec<(Type, usize)>) -> bool {
    let Type::Named {
        module,
        declaration,
        arguments,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return false;
    };
    // An application can occur both as an argument and as a field. Reuse
    // a successful check with the same or a smaller remaining depth bound.
    if checked
        .iter()
        .any(|(known, at)| depth <= *at && known == ty)
    {
        return true;
    }
    if depth > 32
        || windowed(arguments)
        || inherited(program, *module, *declaration)
        || cpp_type(program, ty).is_none()
    {
        return false;
    }
    // TYPE-11: a generic struct's bundle traits are written in its
    // template, so a window extent the template cannot write declines
    // each application, as `bundle_traits` declines the template.
    if let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration)
        && !read.generics.is_empty()
        && !read
            .members
            .iter()
            .all(|member| generic_maximums(&member.ty))
    {
        return false;
    }
    let alone = stands_alone(program, *module, *declaration);
    let supported = arguments.iter().all(|argument| match argument {
        Argument::Type(ty) => named_argument(program, ty, depth + 1, checked),
        Argument::Constant(constant) => bundle_value_argument(&constant.value),
        Argument::NoResult => false,
    }) && fields_of(program, ty).is_some_and(|fields| {
        fields.iter().all(|(member, field)| {
            // TYPE-9: a generic struct applied to an atomic collection holds
            // that field as one whole endpoint in its `parted` temporal form,
            // while its ordinary nominal bundle holds the collection value.
            let whole_atomic = alone
                || declared_whole(program, &member.ty)
                || super::composites::changes_whole(ty)
                    && matches!(field, Type::Atomic(payload)
                        if whole_collection(payload)
                            && !matches!(**payload, Type::Nullable(_))
                            && bundle_field(program, payload, depth, checked).is_some());
            !closes_cycle(program, (*module, *declaration), &member.name, field)
                && member_field(program, whole_atomic, field, depth, checked).is_some()
        })
    });
    if supported {
        checked.push((ty.clone(), depth));
    }
    supported
}

/// True where the type argument `ty` of a generic struct can be named in the
/// struct's nominal schema (`BundleArguments`): each a field may be
/// ([`bundle_field`]), an atomic collection whose payload can be named, and a
/// list, a dictionary or a tuple with a list of tuples in it. Such a list is
/// no field of a bundle, but a window of it holds each sample whole (TYPE-9,
/// TYPE-11). `bundles` asks how each field holds it.
fn named_argument(
    program: &Program,
    ty: &Type,
    depth: usize,
    checked: &mut Vec<(Type, usize)>,
) -> bool {
    if bundle_field(program, ty, depth, checked).is_some() {
        return true;
    }
    match ty {
        // TYPE-9: an atomic collection argument has the payload's C++ value
        // type and collection schema in `BundleArguments`.
        Type::Atomic(payload) if whole_collection(payload) => {
            named_argument(program, payload, depth, checked)
        }
        Type::List { element, size } => {
            fixed_list_size(size.as_ref())
                .is_none_or(|size| matches!(size.value, ConstantValue::Int(count) if count >= 0))
                && named_argument(program, element, depth, checked)
        }
        Type::Dict { key, value } => {
            bundle_key(program, key, depth, checked).is_some()
                && named_argument(program, value, depth, checked)
        }
        Type::Tuple(positions) => positions.iter().all(|position| {
            !matches!(position, Type::Atomic(_))
                && named_argument(program, position, depth, checked)
        }),
        _ => false,
    }
}

/// TYPE-3: the nearest types that `kept` takes on each path up from `from`,
/// with the arguments given to them, in the order declared. `kept` is given a
/// type, its module and declaration, and its generic parameters. The parents of
/// a type that it takes are not visited, and a type that several paths reach is
/// visited once, where the first of them meets it.
fn nearest_parents(
    program: &Program,
    from: &[Type],
    mut kept: impl FnMut(&Type, (usize, usize), &[GenericParameter]) -> bool,
) -> Option<Vec<Type>> {
    let mut result = Vec::new();
    let mut visited = Vec::new();
    let mut pending = from.iter().rev().cloned().collect::<Vec<_>>();
    while let Some(ty) = pending.pop() {
        if visited.contains(&ty) {
            continue;
        }
        visited.push(ty.clone());
        let Type::Named {
            widths,
            module,
            declaration,
            arguments,
            ..
        } = &ty
        else {
            return None;
        };
        let Detail::Struct(read) = program.modules[*module].details.get(*declaration)? else {
            return None;
        };
        if kept(&ty, (*module, *declaration), &read.generics) {
            result.push(ty);
        } else {
            for above in read.parents.iter().rev() {
                pending.push(program.checked_struct_type_in(
                    read,
                    arguments,
                    widths.as_deref(),
                    above,
                )?);
            }
        }
    }
    Some(result)
}

/// TYPE-3: an ordinary C++ parent can lack a nominal schema (for example one
/// holding `Type` with no temporal ancestor). Keep the nearest representable
/// parents on each path, with the arguments given to them. Held and ordinary
/// forms must name the same origins in the same order.
fn nominal_parents(program: &Program, parents: &[Type]) -> Option<Vec<Type>> {
    nearest_parents(program, parents, |_, declared, _| {
        super::composites::nominal_layout(program, declared)
    })
}

/// TYPE-9: HGraph checks each held parent against its ordinary origin.
/// Project even an empty parent, with the same field forms as the child.
fn held_parents(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    let Type::Named {
        widths,
        module,
        declaration,
        arguments,
        ..
    } = ty
    else {
        return None;
    };
    let program = emitter.program;
    let Detail::Struct(read) = program.modules[*module].details.get(*declaration)? else {
        return None;
    };
    let mut parents = Vec::new();
    for parent in nominal_parents(program, &read.parents)? {
        let parent = program.checked_struct_type_in(read, arguments, widths.as_deref(), &parent)?;
        let schema = emitter.cached_schema(&parent, true, |emitter| {
            let origin = emitter.named_type(&parent)?;
            let above = held_parents(emitter, &parent)?;
            let mut fields = String::new();
            for (member, field) in fields_of(program, &parent)? {
                let schema = part_schema(emitter, &field)?;
                fields.push_str(&format!(
                    ", ::hgraph::Field<{}, {schema}>",
                    names::string(&member.name)
                ));
            }
            Some(format!(
                "::hgraph::NominalTSB<::hgraph::HeldNominalBundle<{origin}, {above}{fields}>{fields}>"
            ))
        })?;
        parents.push(schema);
    }
    Some(format!("::hgraph::BundleParents<{}>", parents.join(", ")))
}

/// TYPE-3, TIME-9a: the nearest parents of `ty` on each path that have a form
/// as a plain connection, each in that form. A connection of `ty` is given
/// where one of them is declared, so these are not the held forms of
/// [`held_parents`], which no connection of a parent has.
fn connected_parents(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    let program = emitter.program;
    // `from_ref` lends the one type as a slice. The walk starts at `ty` itself,
    // which is no parent of its own.
    let parents = nearest_parents(program, std::slice::from_ref(ty), |parent, _, _| {
        parent != ty && emitter.temporal_schema_of(parent).is_some()
    })?;
    let forms = parents
        .iter()
        .map(|parent| emitter.temporal_schema_of(parent))
        .collect::<Option<Vec<_>>>()?;
    Some(format!("::hgraph::BundleParents<{}>", forms.join(", ")))
}

/// True where the struct has no parent, no child and no generic parameter, so
/// that no other declaration writes the schema of a field of it.
fn stands_alone(program: &Program, module: usize, declaration: usize) -> bool {
    !inherited(program, module, declaration)
        && matches!(
            program.modules[module].details.get(declaration),
            Some(Detail::Struct(read)) if read.parents.is_empty() && read.generics.is_empty()
        )
}

/// TYPE-6, TYPE-9: a direct `next: atomic<Chain>?` edge cannot name
/// Chain's own nominal schema inside its definition. Use the same opaque
/// scalar for the field and every atomic connection wired to it.
fn self_atomic(program: &Program, ty: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return false;
    };
    let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
        return false;
    };
    read.members.iter().any(|member| {
        let Type::Nullable(inner) = &member.ty else {
            return false;
        };
        let Type::Atomic(payload) = &**inner else {
            return false;
        };
        matches!(&**payload, Type::Named { module: m, declaration: d, .. }
            if (m, d) == (module, declaration))
    }) && stands_alone(program, *module, *declaration)
}

/// TYPE-5, TYPE-14: only a declared atomic or window can use this
/// mapping across templates. A nested collection needs its own schema.
fn omitted_child(ty: &Type) -> bool {
    matches!(
        ty.omission_removed(),
        Type::Atomic(_) | Type::RollingWindow { .. }
    ) && matches!(ty, Type::Nullable(_))
}

/// TYPE-6, TYPE-9, TYPE-14: a declared atomic list or nullable recursive
/// link has one schema across templates. Check the declaration because a
/// bare parameter cannot reveal the payload in a template.
fn declared_whole(program: &Program, ty: &Type) -> bool {
    let Type::Atomic(payload) = ty else {
        return false;
    };
    match &**payload {
        Type::List { .. } => true,
        Type::Nullable(inner) => {
            matches!(**inner, Type::List { .. }) || recursive_whole(program, inner)
        }
        _ => false,
    }
}

/// The schema of a struct's own field of type `ty`: [`bundle_field`]'s, but for
/// two forms that hold the library's C++ value whole, which only a struct's
/// own field is packed as (structs.h, `field_access`). `whole_atomic` allows
/// packing an atomic whole for standalone structs, fields recognized by
/// [`declared_whole`] and fields under an omission mark.
fn member_field(
    program: &Program,
    whole_atomic: bool,
    ty: &Type,
    depth: usize,
    checked: &mut Vec<(Type, usize)>,
) -> Option<String> {
    let ns = runtime::NAMESPACE;
    match ty {
        // TYPE-11: a window of a nullable, a collection or a tuple holds each
        // V whole, and so does the list of its samples.
        Type::RollingWindow { value, maximum, .. } if whole_element(value) => {
            let known = match maximum.value {
                ConstantValue::Int(count) => count > 0,
                ConstantValue::Duration(_) => true,
                _ => false,
            };
            if !known {
                return None;
            }
            // As the window alone takes it, within this check's bound.
            let checked = RefCell::new(checked);
            let sample = sample(program, value, &|part| {
                bundles(program, part, depth + 1, &mut checked.borrow_mut())
            })?;
            Some(format!("::{ns}::window_value<{sample}>"))
        }
        // TYPE-5, TYPE-14: the `?` of an atomic or a window says only that the
        // field may be left out, and its child has the form of what is under it.
        Type::Nullable(inner)
            if omitted_child(ty) || (whole_atomic && ty.omission_removed() != ty) =>
        {
            let held = member_field(program, true, inner, depth, checked)?;
            Some(format!("::{ns}::omitted_value<{held}>"))
        }
        // TYPE-9, TYPE-16: `atomic<S?>` is one endpoint of the optional, whose
        // null is a value.
        Type::Atomic(payload) if whole_atomic => match &**payload {
            // A collection or a tuple is one opaque value, as it is alone (`wholes`).
            inner if whole_collection(inner) => {
                let held = cpp_type(program, payload)?;
                Some(format!("::{ns}::whole_value<{held}>"))
            }
            Type::Nullable(inner)
                if matches!(
                    **inner,
                    Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
                ) =>
            {
                // As the optional alone takes it (`wholes`), a leaf that
                // only its abstract parent holds among them. TYPE-6: one of a
                // struct that holds itself is opaque, which ends the schema.
                if !recursive_whole(program, inner)
                    && bundle_field(program, inner, depth, checked).is_none()
                    && !carried_in(program, inner, depth + 1, checked)
                {
                    return None;
                }
                let held = cpp_type(program, payload)?;
                Some(format!("::{ns}::whole_value<{held}>"))
            }
            _ => bundle_field(program, ty, depth, checked),
        },
        _ => bundle_field(program, ty, depth, checked),
    }
}

/// The `atomic<W?>` of an `atomic<W?>?`, whose value is a `W?` as well: the outer
/// `?` says only that it may be left out (TYPE-14).
pub(super) fn doubly_nullable(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Nullable(inner) if matches!(&**inner, Type::Atomic(held) if matches!(**held, Type::Nullable(_))) => {
            Some(inner)
        }
        _ => None,
    }
}

/// True where `payload`, of an `atomic<S?>`, is a concrete struct that holds
/// itself, whose optional is one opaque value (TYPE-6). An abstract one is
/// refused, as an atomic of it is.
pub(super) fn recursive_whole(program: &Program, payload: &Type) -> bool {
    matches!(payload, Type::Named { module, declaration, .. }
        if !inherited(program, *module, *declaration))
        && indirect_payload(program, payload)
}

/// True where `payload`, of an atomic, is a collection, a tuple or a nullable
/// of one, which hgraph holds as one value of its C++ type (`wholes`).
fn whole_collection(payload: &Type) -> bool {
    let held = match payload {
        Type::Nullable(inner) => inner,
        other => other,
    };
    matches!(
        held,
        Type::List { .. } | Type::Set(_) | Type::Dict { .. } | Type::Tuple(_)
    )
}

/// The type of a field of type `ty` in a struct's nominal schema, as
/// hgraph holds it (`hgraph::NominalBundle`): a scalar or an enum as its
/// C++ type, a nullable of one as hgraph's `Optional`, a struct, or an
/// atomic one, as that struct's own schema, and a nullable struct as
/// hgraph's `Optional` of that schema. Collections use hgraph's
/// corresponding value schemas. `None` for any unsupported form.
fn bundle_field(
    program: &Program,
    ty: &Type,
    depth: usize,
    checked: &mut Vec<(Type, usize)>,
) -> Option<String> {
    match ty {
        Type::Scalar(Scalar::Any | Scalar::Timezone | Scalar::ZonedTime) => None,
        Type::Scalar(_) => cpp_type(program, ty),
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } => {
            // TYPE-3, TYPE-9: an abstract struct field is held as hgraph's
            // polymorphic nominal bundle, so `atomic<Box>` works
            // while a plain `Box` still declines a plain abstract field in
            // `Structs::schema`.
            if inherited(program, *module, *declaration) {
                return abstract_atomic_in(program, ty, depth + 1, checked)
                    .then(|| cpp_type(program, ty))
                    .flatten();
            }
            if !bundles(program, ty, depth + 1, checked) {
                return None;
            }
            Some(format!(
                "::hgraph::native_bundle<{}>::schema",
                cpp_type(program, ty)?
            ))
        }
        Type::Named { .. } if enumeration(program, ty) => cpp_type(program, ty),
        // CSVC-6, CSVC-23: the id of a client or of a request is a scalar of
        // the library's (service_ids.h), so a request's key is a tuple of two.
        // NATIVE-6: a native type of the program is a scalar of its provider's.
        Type::Named { .. } if id(program, ty) || is_native_value(program, ty) => {
            cpp_type(program, ty)
        }
        // ERR-2, ERR-4: an error and a result are atomics of hgraph's, as
        // they are alone (`lifting`). Core's `response` holds one (CSVC-7).
        Type::Delta(_) | Type::Error | Type::Result { .. } => cpp_type(program, ty),
        // TYPE-14: an optional struct field holds the struct's own schema,
        // or nothing, as hgraph's `Optional` of it (`std::optional<S>`), and
        // an optional error or result (ERR-15) the atomic it is. Core IDs
        // use their scalar schema as the payload (CSVC-6, TYPE-9).
        Type::Nullable(inner)
            if matches!(
                **inner,
                Type::Scalar(_)
                    | Type::Delta(_)
                    | Type::Error
                    | Type::Result { .. }
                    | Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
            ) || enumeration(program, inner)
                || id(program, inner)
                || is_native_value(program, inner) =>
        {
            let payload = bundle_field(program, inner, depth, checked)?;
            Some(format!("::hgraph::Optional<{payload}>"))
        }
        // TYPE-9, TYPE-14: a nullable tuple holds the tuple's own schema, or
        // nothing, as `hglrt::bundle_value` maps the member of a generic struct.
        // Its child is the mark beside the tuple's form (`nullables`). One whose
        // `?` marks omission, and one with a part that has a held form of its own
        // ([`held_form`]), are not written.
        Type::Nullable(inner)
            if matches!(**inner, Type::Tuple(_))
                && ty.omission_removed() == ty
                && !held_form(program, inner) =>
        {
            let payload = bundle_field(program, inner, depth, checked)?;
            Some(format!("::hgraph::Optional<{payload}>"))
        }
        // TYPE-6: stop before looking up the same bundle again.
        Type::Atomic(payload) if self_atomic(program, payload) => {
            let held = cpp_type(program, payload)?;
            Some(format!("::{}::configured<{held}>", runtime::NAMESPACE))
        }
        Type::Atomic(payload) if matches!(**payload, Type::Named { .. }) => {
            bundle_field(program, payload, depth, checked)
        }
        // TYPE-9: a tuple field is held as the value of its temporal form,
        // hgraph's structural bundle of its positions (`hglrt::tuple_value`).
        // A tuple embedded in a struct bundle cannot hold an atomic position.
        Type::Tuple(positions)
            if !positions
                .iter()
                .any(|position| matches!(position, Type::Atomic(_))) =>
        {
            let parts = positions
                .iter()
                .map(|position| bundle_field(program, position, depth, checked))
                .collect::<Option<Vec<_>>>()?;
            // hgraph projects a held form of a tuple from its `Tuple` alone.
            let of = if held_form(program, ty) {
                "::hgraph::FixedTuple".to_string()
            } else {
                format!("::{}::tuple_value", runtime::NAMESPACE)
            };
            Some(format!("{of}<{}>", parts.join(", ")))
        }
        // TYPE-9: a set is held as its members, and a dictionary as its
        // entries, each as the value of its own form. A key is hgraph's value
        // of its C++ type, as in a `TSS` or a `TSD` (`keyed`).
        Type::Set(element) => {
            let element = bundle_key(program, element, depth, checked)?;
            Some(format!("::hgraph::Set<{element}>"))
        }
        Type::Dict { key, value } => {
            let key = bundle_key(program, key, depth, checked)?;
            let value = bundle_field(program, value, depth, checked)?;
            Some(format!("::hgraph::Map<{key}, {value}>"))
        }
        // A list's element that is a tuple is not held in a bundle yet, nor is
        // that of a window inside another part: only a field's own tuple, its
        // positions and the samples of a field's own window (`member_field`) are.
        Type::RollingWindow { value: element, .. } | Type::List { element, .. }
            if matches!(**element, Type::Tuple(_)) =>
        {
            None
        }
        // TYPE-11: hgraph holds a window as the growing list of its live
        // samples, for a tick count as for a duration (hgraph#2163).
        Type::RollingWindow { value, maximum, .. } => {
            let element = bundle_field(program, value, depth, checked)?;
            match maximum.value {
                ConstantValue::Int(count) if count <= 0 => None,
                ConstantValue::Int(_) | ConstantValue::Duration(_) => {
                    Some(format!("::{}::list_value<{element}>", runtime::NAMESPACE))
                }
                _ => None,
            }
        }
        // TYPE-10: only a growing field omits the extent. Zero is fixed.
        Type::List { element, size } => {
            let element = bundle_field(program, element, depth, checked)?;
            match fixed_list_size(size.as_ref()) {
                None => Some(format!("::{}::list_value<{element}>", runtime::NAMESPACE)),
                Some(size) => match size.value {
                    hgl_analyser::ConstantValue::Int(count) if count >= 0 => Some(format!(
                        "::{}::list_value<{element}, {count}>",
                        runtime::NAMESPACE
                    )),
                    _ => None,
                },
            }
        }
        _ => None,
    }
}

/// TYPE-9, GEN-10: map the complete C++ member, including any pack
/// expansion. A tuple with an ordinary-only position must use the same
/// fallback as a tuple supplied through a type parameter.
fn generic_field(program: &Program, ty: &Type, within: Declaring) -> Option<String> {
    let ns = runtime::NAMESPACE;
    match ty {
        // TYPE-6, TYPE-9: name the payload without expanding its bundle.
        Type::Atomic(payload) if declared_whole(program, ty) => {
            let written = cpp_type_in(program, payload, Some(within))?;
            Some(format!("::{ns}::whole_value<{written}>"))
        }
        // TYPE-5, TYPE-9: preserve the outer mark before the C++ member
        // erases it. An atomic collection or nullable stays one value.
        Type::Nullable(inner) if omitted_child(ty) => {
            let held = match &**inner {
                Type::Atomic(payload)
                    if whole_collection(payload) || matches!(**payload, Type::Nullable(_)) =>
                {
                    let written = cpp_type_in(program, payload, Some(within))?;
                    format!("::{ns}::whole_value<{written}>")
                }
                _ => generic_field(program, inner, within)?,
            };
            Some(format!("::{ns}::omitted_value<{held}>"))
        }
        Type::Atomic(payload) if self_atomic(program, payload) => {
            let written = cpp_type_in(program, payload, Some(within))?;
            Some(format!("::{ns}::configured<{written}>"))
        }
        Type::RollingWindow { value, maximum, .. } => {
            generic_window_field(program, value, maximum, within)
        }
        _ if generic_maximums(ty) => cpp_type_in(program, ty, Some(within))
            .map(|written| format!("::{ns}::bundle_value<{written}>")),
        _ => None,
    }
}

/// TYPE-11, TYPE-9: the held schema of a window field of a generic
/// struct, written in the struct's template where its value type or its
/// maximum may be the struct's own parameter (hgl-compiler#1504): the
/// growing list of the element's value schema, whatever the maximum
/// (hgraph#2163), or of each element whole (`hglrt::window_value`). Each
/// concrete instance holds the schema [`member_field`] writes for the same
/// window.
fn generic_window_field(
    program: &Program,
    value: &Type,
    maximum: &Constant,
    within: Declaring,
) -> Option<String> {
    let ns = runtime::NAMESPACE;
    let element = cpp_type_in(program, value, Some(within))?;
    generic_maximum(&maximum.value).then(|| format!("::{ns}::window_value<{element}>"))
}

/// TYPE-11: true where a generic struct's bundle takes a window of
/// `maximum`: a count, a duration or a value parameter. False for a
/// maximum computed from a parameter (`N + 1`, `N * 1us`), which has no
/// C++ spelling here yet.
fn generic_maximum(maximum: &ConstantValue) -> bool {
    match maximum {
        ConstantValue::Int(count) => *count > 0,
        ConstantValue::Duration(_) | ConstantValue::Parameter { .. } => true,
        _ => false,
    }
}

/// True where each window of a generic struct's field of type `ty`, its
/// own or a tuple position's, has a maximum its template takes
/// ([`generic_maximum`]). An application of a struct with any other is
/// not bundled (`bundles`), so no containing schema names the bundle
/// trait its template lacks.
fn generic_maximums(ty: &Type) -> bool {
    match ty.omission_removed() {
        Type::RollingWindow { maximum, .. } => generic_maximum(&maximum.value),
        Type::Tuple(positions) => positions.iter().all(generic_maximums),
        _ => true,
    }
}

/// The C++ type of a set's element or a dictionary's key in a struct's
/// bundle: one the `keyed` family writes (TYPE-1).
fn bundle_key(
    program: &Program,
    ty: &Type,
    depth: usize,
    checked: &mut Vec<(Type, usize)>,
) -> Option<String> {
    keyable(program, ty, &mut |key| {
        bundles(program, key, depth + 1, checked)
    })
    .then(|| cpp_type(program, ty))
    .flatten()
}

/// True where `ty` is an enum with a member.
pub(super) fn enumeration(program: &Program, ty: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return false;
    };
    let declared = &program.modules[*module];
    declared.declarations[*declaration].kind == DeclarationKind::Enum
        && matches!(declared.details.get(*declaration), Some(Detail::Enum(read)) if !read.members.is_empty())
}

/// The form of a part of a struct or a tuple, a field or a position, of
/// type `ty`: hgraph's schema of it, where it is one whose value the
/// library reads and publishes whole or part by part (structs.h): a
/// scalar's or an enum's `TS<T>`, a nullable's `TS<Optional<T>>`, or `null_or`
/// of V's form where V has parts, a
/// struct's, a tuple's or an atomic struct's of this family, and a list's,
/// a window's, a set's or a dictionary's, read and published through its own form
/// (TYPE-9, TYPE-11; endpoints.h, `whole` and `publisher`). Asked of the dispatch
/// point, and checked against what the library takes.
fn part_schema(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    // TYPE-14: a field that may be left out has the form of what is under its `?`.
    let ty = ty.omission_removed();
    if keyed_by_set(ty) {
        return None;
    }
    let schema = emitter.temporal_schema_of(ty)?;
    let program = emitter.program;
    let mine = matches!(
        ty,
        Type::Tuple(_)
            | Type::RollingWindow { .. }
            | Type::Set(_)
            | Type::Dict { .. }
            | Type::Named {
                kind: NamedKind::Struct,
                ..
            }
    ) || matches!(ty, Type::Atomic(payload) if matches!(**payload, Type::Named { .. }));
    let whole = cpp_type(program, ty).map(|written| format!("::hgraph::TS<{written}>"));
    let nullable = match ty {
        Type::Nullable(_) if super::nullables::with_parts(emitter, ty) => Some(schema.clone()),
        Type::Nullable(inner) => cpp_type(program, inner)
            .map(|written| format!("::hgraph::TS<::hgraph::Optional<{written}>>")),
        _ => None,
    };
    let list = schema.starts_with("::hgraph::TSL<");
    (mine || list || Some(&schema) == whole.as_ref() || Some(&schema) == nullable.as_ref())
        .then_some(schema)
}

/// True where `ty` (or a struct nested inside it) is a generic struct applied
/// to an atomic collection whose field was not declared whole (`declared_whole`).
/// Its temporal field is `TS<V>` where its ordinary nominal bundle holds the
/// collection schema, so hgraph's `HeldNominalBundle` cannot project it and
/// `hglrt::parted` is used instead (TYPE-9).
fn holds_whole_atomic_arg(program: &Program, ty: &Type) -> bool {
    super::nullables::holds_part(
        program,
        ty,
        &|part| {
            let Type::Named {
                module,
                declaration,
                kind: NamedKind::Struct,
                ..
            } = part
            else {
                return false;
            };
            super::composites::changes_whole(part)
                && !stands_alone(program, *module, *declaration)
                && fields_of(program, part).is_some_and(|fields| {
                    fields.iter().any(|(member, field)| {
                        !declared_whole(program, &member.ty)
                            && matches!(
                                field.omission_removed(),
                                Type::Atomic(payload) if whole_collection(payload)
                            )
                    })
                })
        },
        &mut Vec::new(),
    )
}

/// True where the temporal form of the struct `ty` is not of the ordinary
/// bundle's own name in hgraph, which holds one form of each: `ty` is a
/// generic struct applied to an atomic, whose field is one endpoint where
/// the same struct applied to the plain value has a child of each field
/// (TYPE-3, TYPE-9), or a field of it, or of a list or a tuple in it, is of
/// such a struct. Of a tuple or a list, true where a part of it is one.
fn held_form(program: &Program, ty: &Type) -> bool {
    fn part(program: &Program, ty: &Type, seen: &mut Vec<Type>) -> bool {
        match ty {
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => {
                if super::composites::changes_whole(ty) {
                    return true;
                }
                // TYPE-6: each struct is looked into once.
                if seen.contains(ty) {
                    return false;
                }
                seen.push(ty.clone());
                fields_of(program, ty).is_some_and(|fields| {
                    fields.iter().any(|(_, field)| part(program, field, seen))
                })
            }
            Type::List { element, .. } => part(program, element, seen),
            Type::Dict { value, .. } => part(program, value, seen),
            Type::Tuple(positions) => positions
                .iter()
                .any(|position| part(program, position, seen)),
            _ => false,
        }
    }
    part(program, ty, &mut Vec::new())
}

/// True where a tuple that a part of [`held_form`] stands in is the field
/// `field` of the struct `ty`, or in a list or a dictionary that is, and the
/// template of `ty` or of a parent writes the field's schema. The struct's own
/// held form then has the tuple's held bundle, which hgraph's `projected_bundle`
/// takes for a `Tuple` alone ([`bundle_field`]), and the template, which cannot
/// tell an argument that is an atomic, writes `hglrt::tuple_value`.
fn held_in_template(program: &Program, ty: &Type, field: &Type) -> bool {
    fn in_tuple(program: &Program, field: &Type) -> bool {
        match field {
            Type::Tuple(_) => held_form(program, field),
            Type::List { element, .. } => in_tuple(program, element),
            Type::Dict { value, .. } => in_tuple(program, value),
            _ => false,
        }
    }
    fn generic(program: &Program, ty: &Type) -> bool {
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            return false;
        };
        matches!(
            program.modules[*module].details.get(*declaration),
            Some(Detail::Struct(read)) if !read.generics.is_empty()
                || read.parents.iter().any(|parent| generic(program, parent))
        )
    }
    in_tuple(program, field) && generic(program, ty)
}

/// The C++ type of a temporal form of this family, and which it is.
enum Form {
    /// A struct, `NativeTSB<S>` or `NominalTSB<S, ...>`.
    Struct(String),
    /// A tuple, `UnNamedTSB<...>`.
    Tuple(String),
    /// An atomic struct, `TS<S>`.
    Atomic(String),
}

/// True where the abstract struct `ty` has a form as a plain connection
/// (TIME-9a): the fields it declares, each a child. hgraph's held form of a
/// generic struct applied to an atomic is not made for an abstract one. One with
/// no field would never tick, as no child of the struct given is a child of it.
/// TYPE-6: a field its value schema holds opaque (`closes_cycle`) has no child
/// either.
pub(super) fn plain_form(program: &Program, ty: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return false;
    };
    abstract_atomic(program, ty)
        && !held_form(program, ty)
        && fields_of(program, ty).is_some_and(|fields| {
            !fields.is_empty()
                && !fields.iter().any(|(member, field)| {
                    closes_cycle(program, (*module, *declaration), &member.name, field)
                })
        })
}

/// The form of `ty` where this family writes it: the C++ type of its
/// value and which form it is; its types noted where they are another
/// module's.
fn form(emitter: &mut Emitter, ty: &Type) -> Option<Form> {
    let program = emitter.program;
    match ty {
        Type::Named { .. } => {
            if bundled(program, ty).is_none() && !plain_form(program, ty) {
                return None;
            }
            Some(Form::Struct(emitter.named_type(ty)?))
        }
        // EXPR-8: `tuple<>` takes the same form: `std::tuple<>`, hgraph's
        // `UnNamedTSB` of no fields.
        Type::Tuple(_) => Some(Form::Tuple(emitter.named_type(ty)?)),
        Type::Atomic(payload) => {
            if bundled(program, payload).is_none()
                && !abstract_atomic(program, payload)
                && !carried(program, payload)
            {
                return None;
            }
            Some(Form::Atomic(emitter.named_type(payload)?))
        }
        _ => None,
    }
}

/// True where a temporal value of `ty` is a struct or a tuple with an endpoint for
/// each field or position (TYPE-9).
pub(super) fn has_parts(emitter: &mut Emitter, ty: &Type) -> bool {
    matches!(form(emitter, ty), Some(Form::Struct(_) | Form::Tuple(_)))
}

impl Family for Structs {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        match form(emitter, ty)? {
            Form::Struct(written) => {
                let program = emitter.program;
                let fields = fields_of(program, ty)?;
                if fields.iter().any(|(member, field)| {
                    held_in_template(program, ty, field)
                        || held_apart(member.ty.omission_removed(), field)
                }) {
                    return None;
                }
                let mut parts = Vec::new();
                // Whether every field's form is the one hgraph's own mapping
                // of the aggregate gives it (`NativeTSB`): a `TS` of the
                // field's C++ type, or a struct's `NativeTSB`.
                // An abstract struct has no members of its own to map.
                let mut native = bundled(program, ty).is_some();
                for (member, field) in &fields {
                    let schema = part_schema(emitter, field)?;
                    let whole = cpp_type(program, field)
                        .is_some_and(|written| schema == format!("::hgraph::TS<{written}>"));
                    native &= !matches!(field, Type::Atomic(_))
                        && field.omission_removed() == field
                        && (whole || schema.starts_with("::hgraph::NativeTSB<"));
                    parts.push(format!(
                        "::hgraph::Field<{}, {schema}>",
                        names::string(&member.name)
                    ));
                }
                // TYPE-9: each field a child of its own form: hgraph's
                // `NativeTSB` where each is as its mapping has it, and
                // otherwise, an optional field or an atomic one, at any
                // depth, `NominalTSB` of each field's own form.
                let parted = super::nullables::holds_with_parts(program, ty)
                    || holds_whole_atomic_arg(program, ty);
                if parted || held_form(program, ty) {
                    let ns = runtime::NAMESPACE;
                    let origin = if super::composites::changes_whole(ty) {
                        let delta = cpp_type(program, &Type::delta(ty.clone()))?;
                        format!("::{ns}::applied_t<{written}, {delta}>")
                    } else {
                        written
                    };
                    // A struct with no field has no part to separate.
                    let parts: String = parts.iter().map(|part| format!(", {part}")).collect();
                    // TYPE-9: hgraph's held form projects the ordinary bundle,
                    // whose `Optional` of a struct is no mark and struct.
                    if parted {
                        let parents = connected_parents(emitter, ty)?;
                        return Some(format!(
                            "::hgraph::NominalTSB<::{ns}::parted<{origin}, {parents}{parts}>{parts}>"
                        ));
                    }
                    // hgraph's held form of the struct (RFC 0046): its
                    // name, with these fields' forms.
                    let parents = held_parents(emitter, ty)?;
                    Some(format!(
                        "::hgraph::NominalTSB<::hgraph::HeldNominalBundle<{origin}, {parents}{parts}>{parts}>"
                    ))
                } else if !native {
                    let parts: String = parts.iter().map(|part| format!(", {part}")).collect();
                    Some(format!("::hgraph::NominalTSB<{written}{parts}>"))
                } else {
                    Some(format!("::hgraph::NativeTSB<{written}>"))
                }
            }
            Form::Tuple(_) => {
                let Type::Tuple(positions) = ty else {
                    return None;
                };
                // TYPE-9, TYPE-16: endpoint_read<UnNamedTSB> takes each
                // delta from its child schema. A TS<Order> position thus
                // publishes the whole Order even beside a structural one.
                let mut parts = Vec::new();
                for (position, part) in positions.iter().enumerate() {
                    let schema = part_schema(emitter, part)?;
                    parts.push(format!("::hgraph::Field<\"{position}\", {schema}>"));
                }
                Some(format!("::hgraph::UnNamedTSB<{}>", parts.join(", ")))
            }
            // TYPE-9: "`atomic<V>` stops expansion at a complete ordinary
            // V": one endpoint of the whole struct.
            Form::Atomic(written) if matches!(ty, Type::Atomic(payload) if self_atomic(emitter.program, payload)) => {
                Some(format!(
                    "::hgraph::TS<::{}::configured<{written}>>",
                    runtime::NAMESPACE
                ))
            }
            Form::Atomic(written) => Some(format!("::hgraph::TS<{written}>")),
        }
    }

    // FN-3: a tuple wired as a constant publishes its whole value once at
    // graph start. The bundle publisher sends each position through its own
    // temporal form (TIME-7). An `atomic<S>` publishes its S on its one
    // endpoint (TYPE-9).
    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        // TIME-9a.1: the connection has the struct of the value, which the
        // type of a place that holds an abstract one does not say.
        if emitter.plain_abstract(ty) {
            let schema = emitter.temporal_schema_of(ty)?;
            emitter.note_constant_parent(ty);
            return Some(format!(
                "::{}::given_constant<{schema}>({WIRING}, {value})",
                runtime::NAMESPACE
            ));
        }
        if emitter.keeps_given(ty) {
            return None;
        }
        let (written, schema) = match ty {
            Type::Tuple(_) => {
                let schema = self.schema(emitter, ty)?;
                (emitter.named_type(ty)?, schema)
            }
            // A struct publishes each field through that field's form, one
            // left null among them (TYPE-5).
            Type::Named { .. } => {
                let Form::Struct(written) = form(emitter, ty)? else {
                    return None;
                };
                (written, emitter.temporal_schema_of(ty)?)
            }
            Type::Atomic(_) => {
                let Form::Atomic(written) = form(emitter, ty)? else {
                    return None;
                };
                let schema = self.schema(emitter, ty)?;
                (written, schema)
            }
            _ => return None,
        };
        Some(format!(
            "::{}::constant<{written}, {schema}>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TST-5, TST-16: a trace of an atomic struct holds whole structs, each
    // its publication's delta (TYPE-16: "`atomic<V>`: V"), which the
    // struct's own C++ type, whose delta is field by field, does not say:
    // the trace is one of `hglrt::atomic_trace<S>`.
    fn payload(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        match form(emitter, ty)? {
            Form::Atomic(written) => {
                Some(format!("::{}::atomic_trace<{written}>", runtime::NAMESPACE))
            }
            Form::Struct(_) | Form::Tuple(_) => None,
        }
    }

    // END-3, TYPE-16: a struct's delta names each field that changed, a
    // tuple's each position, and an atomic's is the whole value; ERR-14
    // has the read take its form from its place.
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        form(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    // TST-5: a cell is "written as a `return` is (TIME-7) ... a T,
    // published whole, or a `delta<T>`": for a struct and a tuple, whose
    // delta is no T, a `Cell<T>` of either.
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> Option<String> {
        let testing = names::testing("");
        let testing = testing.trim_end_matches("::");
        let written = match form(emitter, ty) {
            Some(Form::Struct(written) | Form::Tuple(written)) => written,
            // An atomic struct's cell is the whole struct, its delta.
            Some(Form::Atomic(written)) => {
                let made = emitter.expression(scope, value);
                return Some(format!(
                    "{testing}::Cell<::{}::atomic_trace<{written}>>{{{made}}}",
                    runtime::NAMESPACE
                ));
            }
            // TYPE-3, TST-5: a trace literal compared with `eval` of an
            // `atomic<Shape>` has payload type `Shape`; its cells carry whole
            // values in `Whole<Shape>`.
            None if abstract_atomic(emitter.program, ty) => emitter.named_type(ty)?,
            None => return None,
        };
        // TST-5, TYPE-11: a tuple's cell has the trace's delta
        // (`trace_types`), a window's position its arrival.
        let types = emitter.held_and_delta(ty, written.clone(), value.at)?;
        let made = emitter.expression(scope, value);
        // TYPE-16: the delta of `tuple<>` is `tuple<>`: a cell of it is one
        // value, whole and delta alike.
        if matches!(ty, Type::Tuple(positions) if positions.is_empty()) {
            return Some(made);
        }
        if !publication.is_delta() {
            Some(format!(
                "{testing}::Cell<{types}>{{{testing}::Whole<{written}>{{{made}}}}}"
            ))
        } else {
            Some(format!("{testing}::Cell<{types}>{{{made}}}"))
        }
    }

    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        let hook = matches!(emitter.kind(), Some(Kind::Hook(_) | Kind::Lifted));
        // TYPE-9: an atomic struct's input holds the whole struct, which
        // the analyser types its read as.
        if let Some(local) = value.local_read()
            && hook
            && emitter.role(local) == Role::Input
        {
            let declared = &scope.body.locals[local];
            let Type::Atomic(payload) = &declared.ty else {
                return None;
            };
            if **payload != value.ty {
                return None;
            }
            let declared = declared.ty.clone();
            let view = scope.local(local);
            scope.read = true;
            scope.acted = true;
            return Some(emitter.temporal_read(&declared, &view, value.at));
        }
        match &value.kind {
            // TIME-1: "In a hook, a read of a child's value ... requires
            // that child's admission", which the analyser has proved; it
            // is read as the child's own form reads it.
            ExprKind::Field { .. } | ExprKind::Index { .. } if hook => {
                let Some((view, _)) = child_view(emitter, scope, value) else {
                    if !below_a_list(emitter, scope, value) {
                        return None;
                    }
                    let view = emitter.read_endpoint_view(scope, value)?;
                    scope.read = true;
                    scope.acted = true;
                    let native = checked_reader(emitter, scope, value, true, false);
                    return Some(format!("::{}::{native}({view})", runtime::NAMESPACE));
                };
                // TIME-7. A child of out sees the writes so far through
                // the same view used to write it, even if a sibling is absent.
                scope.read = true;
                scope.acted = true;
                // TIME-9: an optional child that is not valid is null. Any other
                // is read as its form is, which is reported where it has none.
                let native = checked_reader(emitter, scope, value, true, false);
                if native != "checked_whole" {
                    return Some(format!("::{}::{native}({view})", runtime::NAMESPACE));
                }
                let ty = child_type(emitter, scope, value);
                Some(emitter.temporal_read(&ty, &view, value.at))
            }
            // TIME-9: an operation on a child is given the child's view.
            ExprKind::ChildEndpoint { operation, child } if hook => {
                let (view, _) = child_view(emitter, scope, child)?;
                scope.acted = true;
                let ty = child_type(emitter, scope, child);
                Some(child_operation(
                    emitter, *operation, &view, &ty, child.at, false,
                ))
            }
            ExprKind::ChildEndpointOf(child) if hook => {
                let (view, _) = child_view(emitter, scope, child)?;
                Some(view)
            }
            // ERR-14: a child's `delta_value` where its place takes a
            // `result`.
            ExprKind::CheckedDelta(read) if hook => {
                let ExprKind::ChildEndpoint {
                    operation: EndpointOperation::DeltaValue,
                    child,
                } = &read.kind
                else {
                    return None;
                };
                let (view, _) = child_view(emitter, scope, child)?;
                scope.acted = true;
                let ty = child_type(emitter, scope, child);
                Some(child_operation(
                    emitter,
                    EndpointOperation::DeltaValue,
                    &view,
                    &ty,
                    child.at,
                    true,
                ))
            }
            // TIME-9: "`all_valid` is true where every one is, by its own
            // `valid`, one level deep, an optional child aside".
            ExprKind::Endpoint {
                operation: EndpointOperation::AllValid,
                inputs: Some(inputs),
            } if hook && !inputs.is_empty() => {
                let locals = &scope.body.locals;
                let mut tested = Vec::new();
                for &local in inputs {
                    let ty = endpoint_type(emitter, locals, local)?;
                    if matches!(form(emitter, &ty)?, Form::Atomic(_)) {
                        return None;
                    }
                    let view = emitter.view(locals, local)?;
                    tested.push(format!("::{}::fn_all_valid({view})", runtime::NAMESPACE));
                }
                Some(if tested.len() == 1 {
                    tested.remove(0)
                } else {
                    format!("({})", tested.join(" && "))
                })
            }
            _ => None,
        }
    }

    // TIME-7: `out = value`'s "admitted piecewise mutation": a field of
    // the result assigned in a `when` publishes that child.
    fn statement(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        let Stmt::AssignPlace {
            place,
            operator,
            value,
            at,
        } = statement
        else {
            return false;
        };
        let Some((view, true)) = child_view(emitter, scope, place) else {
            return false;
        };
        if operator.is_some() || emitter.kind() != Some(Kind::Hook(Hook::When)) {
            emitter.refuse(*at, &reasons::OUT_CHILD_ASSIGNMENT);
            return true;
        }
        let ty = child_type(emitter, scope, place);
        let passed = emitter.passed_on(scope, value, &ty);
        if passed.is_none() && super::windows::refuses_whole(emitter, value) {
            return true;
        }
        let indent = INDENT.repeat(depth);
        // TYPE-14: a null leaves such a field out, and is no value of its child.
        if passed.is_none()
            && may_be_left_out(emitter, scope, place)
            && let Some(path) = super::endpoints::constant_path(place)
        {
            let written = emitter.expression(scope, value);
            let held = names::temporary("held", emitter.temporary());
            let admitted = emitter.admitted_part(&view, &path, &held);
            let ty = omission_removed(emitter.program, &ty).clone();
            let published = emitter.temporal_publish(&ty, &view, &admitted, *at);
            let steps: Vec<String> = path.iter().map(ToString::to_string).collect();
            let withdrawn = withdrawn(emitter, OUT, &steps, *at);
            let lib = runtime::NAMESPACE;
            // END-4, TYPE-16: a field with no value has none to lose, and a growing
            // list that lost every value keeps its size.
            text.push_str(&format!(
                "{indent}::{lib}::give_or_withdraw({written}, \
                 [&](const auto& {held}) {{ {published} }}, \
                 [&] {{ if (::{lib}::fn_valid({view})) {{ {withdrawn} }} }});\n"
            ));
            return true;
        }
        let written = match &passed {
            Some(passed) => {
                let given = names::temporary("given", emitter.temporary());
                text.push_str(&format!("{indent}{}\n{INDENT}", passed.opened(&given)));
                given
            }
            None => emitter.expression(scope, value),
        };
        let written = match super::endpoints::constant_path(place) {
            Some(path) => emitter.admitted_part(&view, &path, &written),
            None => emitter.admitted(&view, &written),
        };
        let published = emitter.temporal_publish(&ty, &view, &written, *at);
        text.push_str(&format!("{indent}{published}\n"));
        if passed.is_some() {
            text.push_str(&format!("{indent}}});\n"));
        }
        true
    }
}

/// The type of the endpoint `local` of `locals`: a temporal input's own,
/// or the node's result for `out`.
pub(super) fn endpoint_type(
    emitter: &Emitter,
    locals: &[hgl_analyser::hir::Local],
    local: usize,
) -> Option<Type> {
    match emitter.role(local) {
        // TYPE-14: a window field can decide the enclosing list's omission mark.
        Role::Input => Some(omission_removed(emitter.program, &locals[local].ty).clone()),
        Role::Out => emitter
            .temporal
            .as_ref()
            .and_then(|context| context.result.clone()),
        _ => None,
    }
}

/// True where `value` is a child of an input, below a list on its path:
/// `quotes[0].bid`, `book.levels[1]` (TIME-1 admits that child alone). A
/// direct element of the input, `parts[1]`, is the lists' family's, and a
/// child below a dictionary's entry the `keyed` family's.
fn below_a_list(emitter: &Emitter, scope: &Scope, value: &Expr) -> bool {
    let mut crosses = false;
    let mut part = value;
    while let ExprKind::Field { base, .. } | ExprKind::Index { base, .. } = &part.kind {
        if matches!(base.ty, Type::Dict { .. }) {
            return false;
        }
        crosses |= matches!(part.kind, ExprKind::Index { .. })
            && matches!(base.ty, Type::List { .. })
            && !(std::ptr::eq(part, value) && base.local_read().is_some());
        part = base;
    }
    crosses
        && part
            .local_read()
            .is_some_and(|local| emitter.role(local) == Role::Input)
        && declared_child(emitter, scope, value).is_some()
}

/// The view of `value`, a temporal input, `out`, or a field of a struct
/// or a position of a tuple of either, at any depth (TIME-1: "A child of
/// a collection ... is an endpoint whether or not it is valid"), and
/// whether it is `out` or a part of it. `None` for anything else: a
/// child of another collection is its own family's.
fn child_view(emitter: &mut Emitter, scope: &Scope, value: &Expr) -> Option<(String, bool)> {
    if let Some(local) = value.local_read() {
        let view = emitter.view(&scope.body.locals, local)?;
        return Some((view, emitter.role(local) == Role::Out));
    }
    match &value.kind {
        ExprKind::Field { base, member } => {
            let base_type = parent_type(emitter, scope, base)?;
            if !matches!(form(emitter, &base_type)?, Form::Struct(_)) {
                return None;
            }
            let (view, out) = child_view(emitter, scope, base)?;
            Some((
                format!("::{}::child<{member}>({view})", runtime::NAMESPACE),
                out,
            ))
        }
        ExprKind::Index { base, index } => {
            let base_type = parent_type(emitter, scope, base)?;
            if !matches!(form(emitter, &base_type)?, Form::Tuple(_)) {
                return None;
            }
            let ExprKind::Literal(Value::Int(position)) = index.kind else {
                return None;
            };
            let (view, out) = child_view(emitter, scope, base)?;
            Some((
                format!("::{}::child<{position}>({view})", runtime::NAMESPACE),
                out,
            ))
        }
        _ => None,
    }
}

/// The type of the endpoint `value`, the parent of a child: an input's
/// declared type, the node's result for `out`, and a child's own.
fn parent_type(emitter: &Emitter, scope: &Scope, value: &Expr) -> Option<Type> {
    match value.local_read() {
        Some(local) => endpoint_type(emitter, &scope.body.locals, local),
        None => Some(child_type(emitter, scope, value)),
    }
}

/// The type whose form the child `value` has: `atomic<S>` where it is
/// declared so, one endpoint of the whole struct though it reads as an S
/// and takes one (TYPE-9, TIME-7), what is under a `?` that says a field may be
/// left out (TYPE-14), and any other's as it is read.
pub(super) fn child_type(emitter: &Emitter, scope: &Scope, value: &Expr) -> Type {
    match declared_child(emitter, scope, value) {
        Some(declared @ Type::Atomic(_)) => declared,
        Some(declared) if declared.omission_removed() != &declared => {
            declared.omission_removed().clone()
        }
        _ => value.ty.clone(),
    }
}

/// True where `place`, a part of `out`, is a struct's field whose `?` says only
/// that it may be left out (TYPE-14), so that a null given to it withdraws it. A
/// window takes an arrival, and a null is one where its V is nullable (TYPE-11).
pub(super) fn may_be_left_out(emitter: &Emitter, scope: &Scope, place: &Expr) -> bool {
    declared_child(emitter, scope, place).is_some_and(|declared| {
        let held = omission_removed(emitter.program, &declared);
        held != &declared && !matches!(held, Type::RollingWindow { .. })
    })
}

/// The C++ that takes the value of the part that `steps`, each a C++ expression,
/// lead to from the view `root`, for a null written at `at`. It is no
/// `invalidate`: a later write of the evaluation may give the part a value.
pub(super) fn withdrawn(
    emitter: &mut Emitter,
    root: &str,
    steps: &[String],
    at: Location,
) -> String {
    format!(
        "::{}::withdraw_part({root}, {{{}}}, {});",
        runtime::NAMESPACE,
        steps.join(", "),
        emitter.source_location(at)
    )
}

/// The operation `operation` on the child of view `view`, of type `ty`, read
/// at `at` (TIME-9, END-8); its `delta_value` in the form where
/// its place takes a `result` where `checked` (ERR-14).
fn child_operation(
    emitter: &mut Emitter,
    operation: EndpointOperation,
    view: &str,
    ty: &Type,
    at: Location,
    checked: bool,
) -> String {
    let native = |name: &str| format!("::{}::{name}({view})", runtime::NAMESPACE);
    match operation {
        EndpointOperation::Valid => native("fn_valid"),
        EndpointOperation::Modified => native("fn_modified"),
        EndpointOperation::LastModified => native("fn_last_modified"),
        EndpointOperation::AllValid => native("fn_all_valid"),
        EndpointOperation::DeltaValue => emitter.temporal_delta(ty, view, checked, at),
        _ => emitter.missing_reason(
            at,
            reasons::with(&reasons::FIELD_OPERATION, &[&operation.name()]),
        ),
    }
}

impl Emitter<'_> {
    /// TYPE-9: an atomic parent publishes a whole payload. Other parents
    /// expose the selected member as a port of its own.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn member_port(
        &mut self,
        scope: &mut Scope,
        printer: &mut Printer,
        parent: &Type,
        of: &Result<Operand, Unwritten>,
        index: usize,
        ty: &Type,
        at: Location,
        save_parent: bool,
    ) -> Option<String> {
        let ns = runtime::NAMESPACE;
        // TYPE-9: an atomic tuple is one endpoint of the whole tuple.
        if self.held_tuple(parent) {
            let port = printer.projection_parent(self, scope, of);
            let schema = self.temporal_schema(ty, at)?;
            return Some(format!(
                "::{ns}::atomic_field<{index}, {schema}>({WIRING}, {port})"
            ));
        }
        let form = form(self, parent)?;
        let port = printer.projection_parent(self, scope, of);
        Some(match form {
            Form::Atomic(_) => {
                let schema = self.temporal_schema(ty, at)?;
                format!("::{ns}::atomic_field<{index}, {schema}>({WIRING}, {port})")
            }
            Form::Struct(_) | Form::Tuple(_) => {
                // GEN-21e.3: a compound RHS may rebind the original local.
                let port = if save_parent && !printer.holds(of) {
                    Printer::hold(self, scope, "parent", "auto", port)
                } else {
                    port
                };
                let child = format!("::{ns}::field_port<{index}>({port})");
                if save_parent {
                    printer.saved.save(port, super::graphs::Slot::Field(index));
                }
                child
            }
        })
    }

    /// EXPR-15: only structural parents support replacement of a single member.
    pub(super) fn structural_parent(&mut self, ty: &Type) -> bool {
        matches!(form(self, ty), Some(Form::Struct(_) | Form::Tuple(_)))
    }

    /// What the struct `index` of the module tells hgraph and the library
    /// beside its definition (`composites`), where hgraph holds it as a
    /// nominal bundle: `hgraph::native_bundle` of it, its nominal schema
    /// (its module's path and its name) with each field's type, and its
    /// members. Nothing where a field has no form in a bundle; its name
    /// ([`Self::type_named_traits`]) does not wait for one.
    pub(super) fn bundle_traits(
        &self,
        index: usize,
        qualified: &str,
        specialized: &str,
        parameters: &[String],
        queries: &[ConstantValue],
    ) -> String {
        let program = self.program;
        let declared = &program.modules[self.module];
        let Some(Detail::Struct(read)) = declared.details.get(index) else {
            return String::new();
        };
        let is_abstract = self.abstract_structs.contains(&(self.module, index));
        let generic = !parameters.is_empty();
        let has_value_generics = read
            .generics
            .iter()
            .any(|parameter| matches!(parameter.kind, GenericKind::Value(_)));
        let ns = runtime::NAMESPACE;
        // GEN-10: a type pack's parameter is named `Ts_...` (`template_head`),
        // and its types' schemas are expanded from it.
        let schema_of = |ty: &str| match ty.strip_suffix("...") {
            Some(pack) => format!("::{ns}::bundle_value<{pack}>..."),
            None => format!("::{ns}::bundle_value<{ty}>"),
        };
        let mut fields = Vec::new();
        let mut checked = Vec::new();
        let alone = stands_alone(program, self.module, index);
        let within = Declaring {
            queries,
            held: takes_windows(program, (self.module, index)),
        };
        for member in &read.members {
            let field = match &member.ty {
                // TYPE-18: a concrete leaf can carry ordinary-only fields
                // through an atomic parent, without a delta of its own.
                ty if !read.parents.is_empty() && program.holds_type_value(ty) == Ok(true) => None,
                // TYPE-6: hgraph cannot hold a collection that leads back to
                // this struct.
                ty if closes_cycle(program, (self.module, index), &member.name, ty) => None,
                // TYPE-3: apply the same member mapping to a parent's
                // optional collection or tuple and its specialization.
                Type::Nullable(inner)
                    if (is_abstract || !read.parents.is_empty())
                        && matches!(
                            **inner,
                            Type::List { .. } | Type::Set(_) | Type::Dict { .. } | Type::Tuple(_)
                        ) =>
                {
                    generic_field(program, &member.ty, within)
                }
                ty if generic => generic_field(program, ty, within),
                ty => member_field(
                    program,
                    alone || declared_whole(program, ty),
                    ty,
                    0,
                    &mut checked,
                ),
            };
            let field = field.or_else(|| {
                if read.parents.is_empty() && !is_abstract {
                    return None;
                }
                cpp_type_in(program, &member.ty, Some(within))
                    .map(|ty| format!("::{ns}::configured<{ty}>"))
            });
            let Some(field) = field else {
                return String::new();
            };
            fields.push(format!(
                ", ::hgraph::Field<{}, {field}>",
                names::string(&member.name)
            ));
        }
        let declaration = &declared.declarations[index];
        let name = &declaration.name;
        let hgl_name = declared.qualified_declaration_name(name, declaration.test_owner);
        let namespace = hgl_name
            .rsplit_once("::")
            .map_or(&*declared.path, |(scope, _)| scope);
        let (local_name, arguments) = if has_value_generics {
            let mut schema_args = Vec::new();
            let mut type_args = Vec::new();
            for (generic_param, param_name) in read.generics.iter().zip(parameters) {
                match generic_param.kind {
                    GenericKind::Value(_) => {
                        schema_args.push(format!("::{ns}::value_arg<{param_name}>"));
                    }
                    GenericKind::Plain | GenericKind::Type => {
                        schema_args.push(format!("::{ns}::type_arg_slot"));
                        type_args.push(schema_of(param_name));
                    }
                    GenericKind::Pack { .. } => {
                        let pack = param_name.trim_end_matches("...");
                        schema_args.push(format!("::{ns}::pack_arg_slot<{pack}>..."));
                        type_args.push(schema_of(param_name));
                    }
                }
            }
            (
                format!(
                    "::{ns}::nominal_struct_name<{}, {}>",
                    names::string(name),
                    schema_args.join(", ")
                ),
                type_args.join(", "),
            )
        } else {
            let arguments = parameters
                .iter()
                .map(|parameter| schema_of(parameter))
                .collect::<Vec<_>>()
                .join(", ");
            (names::string(name), arguments)
        };
        // TYPE-3: HGraph derives transitive ancestry from the immediate
        // parents. Giving it every ancestor would shorten nominal distances.
        let Some(parents) = nominal_parents(program, &read.parents) else {
            return String::new();
        };
        let Some(parents) = parents
            .iter()
            .map(|parent| cpp_type_in(program, parent, Some(within)))
            .collect::<Option<Vec<_>>>()
        else {
            return String::new();
        };
        let schema = format!(
            "::hgraph::NominalBundle<{}, {local_name}, {is_abstract}, ::hgraph::BundleParents<{}>, ::hgraph::BundleArguments<{arguments}>{}>",
            names::string(namespace),
            parents.join(", "),
            fields.concat()
        );
        if is_abstract {
            // TYPE-9: a native_bundle is a concrete aggregate. A parent
            // describes a value schema only, including when used as a field.
            // GEN-39d–f: hgraph needs a concrete storage alternative even
            // for a selector that never ticks. Only an empty dispatch
            // registers this schema. It has no HGL constructor or arm.
            let storage = format!(
                "::hgraph::NominalBundle<{}, {local_name}, false, ::hgraph::BundleParents<{qualified}>, ::hgraph::BundleArguments<{arguments}>{}>",
                names::string(&format!("{namespace}.$silent")),
                fields.concat()
            );
            return format!(
                "{specialized}struct hgraph::value_schema_descriptor<{qualified}>\n    : ::hgraph::value_schema_descriptor<{schema}> {{\n    using silent_storage = {storage};\n}};\n"
            );
        }
        format!(
            "// TYPE-9: `{name}` as hgraph's nominal bundle, its fields as `fields` names them.\n\
             {specialized}struct hgraph::native_bundle<{qualified}>\n{{\n\
             {INDENT}using schema = {schema};\n\
             {INDENT}static constexpr auto members = ::{ns}::fields<{qualified}>::members;\n}};\n"
        )
    }

    /// `hglrt::type_named` of the struct `index`, and of its delta where
    /// `delta` names it (values.h): its name, its fields' names and
    /// whether it is a delta, by which the library writes a value of it
    /// (`text_of`) and names a type that holds it: `atomic<list<S>>` is
    /// registered with hgraph by that name (TYPE-9), whether or not `S` has
    /// a bundle of its own ([`Self::bundle_traits`]). A struct that holds
    /// itself (TYPE-6) has no delta, so no delta entry.
    pub(super) fn type_named_traits(
        &self,
        index: usize,
        qualified: &str,
        delta: Option<&str>,
        specialized: &str,
        parameters: &[String],
    ) -> String {
        let program = self.program;
        let declared = &program.modules[self.module];
        let Some(Detail::Struct(read)) = declared.details.get(index) else {
            return String::new();
        };
        let declaration = &declared.declarations[index];
        let hgl_name =
            declared.qualified_declaration_name(&declaration.name, declaration.test_owner);
        let generic = !parameters.is_empty();
        let has_value_generics = read
            .generics
            .iter()
            .any(|parameter| matches!(parameter.kind, GenericKind::Value(_)));
        let ns = runtime::NAMESPACE;
        let field_names: Vec<String> = read
            .members
            .iter()
            .map(|member| names::string(&member.name))
            .collect();
        let display_args: Vec<String> = if has_value_generics {
            read.generics
                .iter()
                .zip(parameters)
                .map(|(generic_param, param_name)| match generic_param.kind {
                    GenericKind::Value(_) => format!("::{ns}::value_arg<{param_name}>"),
                    GenericKind::Plain | GenericKind::Type => {
                        format!("::{ns}::type_arg<{param_name}>")
                    }
                    // GEN-10: `Ts_...`, each of the pack's types in turn.
                    GenericKind::Pack { .. } => {
                        let pack = param_name.trim_end_matches("...");
                        format!("::{ns}::type_arg<{pack}>...")
                    }
                })
                .collect()
        } else {
            parameters.to_vec()
        };
        // TYPE-3, TYPE-8: applied_struct_name needs each type argument's
        // name, even if no field has that type. Value arguments name themselves.
        let type_args = read
            .generics
            .iter()
            .zip(parameters)
            .filter(|(param, _)| !matches!(param.kind, GenericKind::Value(_)))
            .map(|(_, name)| name.as_str())
            .collect::<Vec<_>>();
        let arguments = if type_args.is_empty() {
            String::new()
        } else {
            format!(
                "{INDENT}using type_arguments = ::std::tuple<{}>;\n",
                type_args.join(", ")
            )
        };
        let entries: Vec<(&str, bool)> = [(qualified, false)]
            .into_iter()
            .chain(delta.map(|delta| (delta, true)))
            .collect();
        let mut text = String::new();
        for (of, is_delta) in entries {
            let name = if generic {
                let applied = format!(
                    "::{ns}::applied_struct_name<{}>({})",
                    display_args.join(", "),
                    names::string(&hgl_name),
                );
                let name = if is_delta {
                    format!("\"delta<\" + {applied} + \">\"")
                } else {
                    applied
                };
                format!("static ::std::string name() {{ return {name}; }}")
            } else {
                let name = if is_delta {
                    format!("delta<{hgl_name}>")
                } else {
                    hgl_name.clone()
                };
                format!(
                    "static constexpr ::std::string_view name = {};",
                    names::string(&name)
                )
            };
            text.push_str(&format!(
                "{specialized}struct {ns}::type_named<{of}>\n{{\n\
                 {arguments}{INDENT}{name}\n\
                 {INDENT}static constexpr ::std::array<::std::string_view, {}> fields{{{}}};\n\
                 {INDENT}static constexpr bool delta = {is_delta};\n}};\n",
                field_names.len(),
                field_names.join(", ")
            ));
        }
        text
    }
}
