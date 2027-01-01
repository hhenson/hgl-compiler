//! Lowering queries about the structs named by a field and the parents
//! of a struct, with their generic arguments (TYPE-6, TYPE-3).

use hgl_analyser::LayoutChecks;
use std::collections::HashSet;

use hgl_analyser::{Argument, Detail, NamedKind, Program, Type};

use super::walk_types;

type Decl = (usize, usize);

/// Visit each struct named by `ty`, including those in generic arguments,
/// with its (module, declaration) and the arguments as written (TYPE-6).
/// The walk stops at windows and never expands an abstract struct to its
/// descendants.
pub fn visit_structs(ty: &Type, visit: &mut dyn FnMut(Decl, &[Argument])) {
    walk_types(ty, &mut |part| {
        if let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            arguments,
            ..
        } = part
        {
            visit((*module, *declaration), arguments);
        }
    });
}

/// TYPE-4: visit a generic struct application and those reached through
/// its substituted fields. Report the declaration, type identity and
/// applied type, including repeats. Non-generic declarations name their
/// fields directly, so the walk stops there.
pub fn visit_applied_structs(
    program: &Program,
    ty: &Type,
    visit: &mut dyn FnMut(Decl, &str, &Type),
) {
    fn walk(
        program: &Program,
        ty: &Type,
        seen: &mut HashSet<String>,
        path: &mut Vec<Decl>,
        visit: &mut dyn FnMut(Decl, &str, &Type),
    ) {
        let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = ty
        else {
            return;
        };
        let owner = (*module, *declaration);
        let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
            return;
        };
        // A non-generic declaration already names its concrete fields.
        if read.generics.is_empty() {
            return;
        }
        let Some(key) = ty.identity() else { return };
        visit(owner, &key, ty);
        // TYPE-6: stop a recursive declaration even when its arguments
        // grow. Share completed applications between sibling fields.
        if path.contains(&owner) || !seen.insert(key) {
            return;
        }
        path.push(owner);
        if let Some(fields) = program.field_types(ty) {
            for field in fields {
                walk_types(&field, &mut |part| walk(program, part, seen, path, visit));
            }
        }
        path.pop();
    }

    walk(program, ty, &mut HashSet::new(), &mut Vec::new(), visit);
}

/// The declarations found by [`visit_structs`] in order, including repeats
/// (TYPE-6).
pub fn structs_in(ty: &Type) -> Vec<Decl> {
    let mut found = Vec::new();
    visit_structs(ty, &mut |decl, _| found.push(decl));
    found
}

/// True if following struct declarations named by fields leads back to `of`.
/// This covers part of TYPE-6. The walk stops at windows and follows an
/// abstract struct's own fields without adding its descendants. For example,
/// if `Wrap` inherits from an empty `Base` and has only `inner: Base?`,
/// this returns false even though TYPE-6 includes `Wrap` through `Base`.
pub fn holds_itself(program: &Program, of: (usize, usize)) -> bool {
    let mut seen = HashSet::new();
    let mut next: Vec<(usize, usize)> = vec![of];
    while let Some(at) = next.pop() {
        let Some(Detail::Struct(read)) = program.modules[at.0].details.get(at.1) else {
            continue;
        };
        for member in &read.members {
            for named in structs_in(&member.ty) {
                if named == of {
                    return true;
                }
                if seen.insert(named) {
                    next.push(named);
                }
            }
        }
    }
    false
}

/// True if `payload` names a struct for which [`holds_itself`] returns true,
/// itself or in an atomic, whose value is that struct (TYPE-9).
/// The same TYPE-6 limits on windows and abstract descendants apply.
pub fn recursive_struct(program: &Program, payload: &Type) -> bool {
    if let Type::Atomic(held) = payload {
        return recursive_struct(program, held);
    }
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = payload
    else {
        return false;
    };
    holds_itself(program, (*module, *declaration))
}

/// TYPE-3, GEN-39f: index all declared abstract structs, including those
/// whose only descendants may arrive from outside the program.
pub fn parent_structs(program: &Program) -> HashSet<Decl> {
    let mut parents = HashSet::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, detail) in unit.details.iter().enumerate() {
            if matches!(detail, Detail::Struct(_)) && inherited(program, module, declaration) {
                parents.insert((module, declaration));
            }
        }
    }
    parents
}

/// TYPE-3: whether this declaration is an abstract struct, regardless of
/// whether the current program declares a child.
pub fn inherited(program: &Program, module: usize, declaration: usize) -> bool {
    program.modules[module].declarations[declaration]
        .owner
        .is_some_and(|owner| program.body_tree.owner(owner).declaration.abstract_struct)
}

/// The abstract structs the struct `(module, declaration)` inherits
/// from, at any depth, each with the arguments the struct gives it, in
/// its own generic parameters (TYPE-3: "through any number of parents,
/// each with the arguments the struct below gives it"), each once.
pub fn ancestors(program: &Program, (module, declaration): (usize, usize)) -> Vec<Type> {
    let mut found: Vec<Type> = Vec::new();
    let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
        return found;
    };
    let mut next: Vec<Type> = read.parents.clone();
    while let Some(parent) = next.pop() {
        let Type::Named {
            widths,
            module: parent_module,
            declaration: parent_declaration,
            arguments,
            ..
        } = &parent
        else {
            found.push(parent);
            continue;
        };
        if found.contains(&parent) {
            continue;
        }
        if let Some(Detail::Struct(above)) = program.modules[*parent_module]
            .details
            .get(*parent_declaration)
        {
            // Keep an unresolved parent visible to the caller.
            next.extend(above.parents.iter().map(|grand| {
                program
                    .checked_struct_type_in(above, arguments, widths.as_deref(), grand)
                    .unwrap_or(Type::Unknown)
            }));
        }
        found.push(parent);
    }
    found
}

/// The abstract structs that the struct type `ty` inherits from, at any depth,
/// with the arguments `ty` gives them (TYPE-3). None for any other type.
pub fn applied_ancestors(program: &Program, ty: &Type) -> impl Iterator<Item = Type> {
    let applied = if let Type::Named {
        widths,
        module,
        declaration,
        arguments,
        kind: NamedKind::Struct,
        ..
    } = ty
        && let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration)
    {
        Some((read, arguments, widths, (*module, *declaration)))
    } else {
        None
    };
    applied
        .into_iter()
        .flat_map(move |(read, arguments, widths, owner)| {
            ancestors(program, owner)
                .into_iter()
                .filter_map(move |parent| {
                    program.checked_struct_type_in(read, arguments, widths.as_deref(), &parent)
                })
        })
}

/// True where the struct type `ty` inherits from `ancestor`, with the
/// arguments `ty` gives it (TYPE-3).
pub fn inherits(program: &Program, ty: &Type, ancestor: &Type) -> bool {
    applied_ancestors(program, ty).any(|parent| parent == *ancestor)
}
