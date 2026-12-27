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

/// True if `payload` names a struct for which [`holds_itself`] returns true.
/// The same TYPE-6 limits on windows and abstract descendants apply.
pub fn recursive_struct(program: &Program, payload: &Type) -> bool {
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

/// TYPE-3: the direct parent declarations of all structs in the program.
fn parents(program: &Program) -> impl Iterator<Item = Decl> + '_ {
    program
        .modules
        .iter()
        .flat_map(|module| &module.details)
        .filter_map(|detail| match detail {
            Detail::Struct(read) => Some(&read.parents),
            _ => None,
        })
        .flatten()
        .filter_map(|parent| match parent {
            Type::Named {
                module,
                declaration,
                ..
            } => Some((*module, *declaration)),
            _ => None,
        })
}

/// TYPE-3: index the declarations that have descendants for repeated lookups.
pub fn parent_structs(program: &Program) -> HashSet<Decl> {
    parents(program).collect()
}

/// TYPE-3: true where another struct inherits from this declaration.
pub fn inherited(program: &Program, module: usize, declaration: usize) -> bool {
    parents(program).any(|parent| parent == (module, declaration))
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
                    .checked_struct_type(above, arguments, grand)
                    .unwrap_or(Type::Unknown)
            }));
        }
        found.push(parent);
    }
    found
}

/// True where the struct type `ty` inherits from `ancestor`, with the
/// arguments `ty` gives it (TYPE-3).
pub fn inherits(program: &Program, ty: &Type, ancestor: &Type) -> bool {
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
    let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
        return false;
    };
    ancestors(program, (*module, *declaration))
        .iter()
        .any(|parent| {
            program
                .checked_struct_type(read, arguments, parent)
                .is_some_and(|parent| parent == *ancestor)
        })
}
