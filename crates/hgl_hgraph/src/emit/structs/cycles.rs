//! Which fields of a struct close a cycle that hgraph cannot realize in the
//! struct's nominal bundle. Part of the `structs` family of the transpiler.
//!
//! TYPE-6: a struct may hold its own kind as the entries of a dictionary,
//! `struct Group: Shape { parts: dict<str, atomic<Shape>> = {:} }`. To hold a
//! `Shape`, hgraph realizes each struct that inherits from it, and in `Group`
//! meets `Shape` again. There it puts an owner, `Owned<Shape>`. It takes that
//! owner for the `Shape` of a field, of an optional or of a growing list, whose
//! schemas stay as declared. The schema of a map, though, it makes again from
//! the parts it was given: `Map<str, Owned<Shape>>` is not the declared
//! `Map<str, Shape>`, and the graph fails as it is built
//! (`ValuePlanFactory::realized_composite_type_for`, hgraph 0.9.41). A set does
//! the same, and a fixed list takes no owner.
//!
//! Such a field is held as one opaque value (`hglrt::configured`), as an
//! `atomic<Shape?>` field is, so hgraph does not look into it.

use std::collections::{HashMap, HashSet};

use hgl_analyser::{Argument, Detail, NamedKind, Program, StructType, Type};
use hgl_lower::types::{ancestors, fields_of, fixed_list_size, inherited};

/// A struct's module and its position among that module's declarations.
type Decl = (usize, usize);

/// The structs that inherit from each struct directly (TYPE-3).
type Children = HashMap<Decl, Vec<Decl>>;

/// True where the field `name` of `owner`, of type `ty`, leads back to
/// `owner` through the key, the value or the element of a collection whose
/// schema hgraph makes from its parts. False for a struct with no parent and
/// no descendant: any such cycle also passes through a field of a struct that
/// inherits from an abstract one, and is opened there.
///
/// A field that a parent declares has one answer for the parent and for each
/// struct below it, because hgraph holds an inherited field in one form.
pub(super) fn closes_cycle(program: &Program, owner: Decl, name: &str, ty: &Type) -> bool {
    let Some(read) = declared(program, owner) else {
        return false;
    };
    if read.parents.is_empty() && !inherited(program, owner.0, owner.1) {
        return false;
    }
    let children = children(program);
    let mut held = Vec::new();
    collect_held(program, &children, ty, false, &mut Vec::new(), &mut held);
    if held.is_empty() {
        return false;
    }
    let mut declaring = vec![owner];
    for parent in ancestors(program, owner).iter().filter_map(named) {
        if declared(program, parent)
            .is_some_and(|read| read.members.iter().any(|member| *member.name == *name))
        {
            declaring.push(parent);
        }
    }
    let descendants = |at: Decl, next: &mut Vec<Decl>| {
        if let Some(below) = children.get(&at) {
            next.extend(below);
        }
    };
    let family = reached(declaring, descendants);
    let found = reached(held, |at, next| {
        descendants(at, next);
        if let Some(read) = declared(program, at) {
            for member in &read.members {
                collect_named(&member.ty, next);
            }
        }
    });
    !family.is_disjoint(&found)
}

/// What the program says of the struct `at`.
fn declared(program: &Program, at: Decl) -> Option<&StructType> {
    match program.modules[at.0].details.get(at.1) {
        Some(Detail::Struct(read)) => Some(read),
        _ => None,
    }
}

/// The declaration of the struct type `ty`.
fn named(ty: &Type) -> Option<Decl> {
    match ty {
        Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } => Some((*module, *declaration)),
        _ => None,
    }
}

/// The program's structs by the parent they name.
fn children(program: &Program) -> Children {
    let mut found = Children::new();
    for (module, declared) in program.modules.iter().enumerate() {
        for (declaration, detail) in declared.details.iter().enumerate() {
            if let Detail::Struct(read) = detail {
                for parent in read.parents.iter().filter_map(named) {
                    found.entry(parent).or_default().push((module, declaration));
                }
            }
        }
    }
    found
}

/// Every struct that `step` leads to from `next`, those included, each once.
fn reached(mut next: Vec<Decl>, step: impl Fn(Decl, &mut Vec<Decl>)) -> HashSet<Decl> {
    let mut found = HashSet::new();
    while let Some(at) = next.pop() {
        if found.insert(at) {
            step(at, &mut next);
        }
    }
    found
}

/// The structs that stand in `ty` directly as a collection's key, value or
/// element, where hgraph makes the collection's schema from it. `held` where
/// `ty` itself stands so. The fields of a concrete struct are followed, as
/// they are realized within `ty`, each struct once (`seen`). An abstract
/// one's descendants are not: a collection of theirs is a field of theirs,
/// and is asked of there.
fn collect_held(
    program: &Program,
    children: &Children,
    ty: &Type,
    held: bool,
    seen: &mut Vec<Type>,
    found: &mut Vec<Decl>,
) {
    match ty {
        Type::Named { .. } => {
            let Some(at) = named(ty) else { return };
            if held {
                found.push(at);
            }
            if children.contains_key(&at) || seen.contains(ty) {
                return;
            }
            seen.push(ty.clone());
            for (_, field) in fields_of(program, ty).unwrap_or_default() {
                collect_held(program, children, &field, false, seen, found);
            }
        }
        // TYPE-9: only an atomic struct has a schema of its parts. Any other
        // atomic is opaque to hgraph already.
        Type::Atomic(payload) if named(payload).is_some() => {
            collect_held(program, children, payload, held, seen, found);
        }
        // hgraph keeps the declared schema of these: an optional, a window
        // (a growing list, TYPE-11), a growing list and a tuple.
        Type::Nullable(inner) | Type::RollingWindow { value: inner, .. } => {
            collect_held(program, children, inner, false, seen, found);
        }
        Type::List { element, size } => {
            let fixed = fixed_list_size(size.as_ref()).is_some();
            collect_held(program, children, element, fixed, seen, found);
        }
        Type::Tuple(positions) => {
            for position in positions {
                collect_held(program, children, position, false, seen, found);
            }
        }
        Type::Set(element) => collect_held(program, children, element, true, seen, found),
        Type::Dict { key, value } => {
            collect_held(program, children, key, true, seen, found);
            collect_held(program, children, value, true, seen, found);
        }
        _ => {}
    }
}

/// The structs hgraph realizes for a field of type `ty`, a generic
/// argument's among them. Those inside an opaque atomic are left out.
fn collect_named(ty: &Type, found: &mut Vec<Decl>) {
    match ty {
        Type::Named { arguments, .. } => {
            found.extend(named(ty));
            for argument in arguments {
                if let Argument::Type(ty) = argument {
                    collect_named(ty, found);
                }
            }
        }
        Type::Atomic(payload) if named(payload).is_some() => collect_named(payload, found),
        Type::Nullable(inner)
        | Type::RollingWindow { value: inner, .. }
        | Type::List { element: inner, .. }
        | Type::Set(inner) => collect_named(inner, found),
        Type::Tuple(positions) => {
            for position in positions {
                collect_named(position, found);
            }
        }
        Type::Dict { key, value } => {
            collect_named(key, found);
            collect_named(value, found);
        }
        _ => {}
    }
}
