//! Independent requirements of a struct's delta and its ordinary fields.

use std::collections::{HashMap, HashSet};

use hgl_analyser::{Argument, Detail, NamedKind, Program, Type};

use super::{ApplicationEntry, Decl, changes_whole, indirect_payload, structs_in};

type Application = (Decl, Vec<Argument>);

/// TYPE-16. A cycle anywhere among required delta properties leaves the
/// owner without a delta, even when its own value layout is acyclic.
/// A generic declaration starts with its parameters unbound. A use of its
/// delta must also account for the fields of that particular application.
pub(super) fn recursive_delta(program: &Program, owner: Decl, arguments: &[Argument]) -> bool {
    enum Step {
        Enter(Application),
        Finish(Decl, usize),
    }
    enum Visit {
        Active,
        Finished,
    }
    // Group applications by declaration as in template_keeps. A second
    // edge to the same application can reuse its finished walk, but an
    // edge to an application still on the path closes a by-value cycle.
    let mut visits: HashMap<Decl, Vec<ApplicationEntry<Visit>>> = HashMap::new();
    let mut pending = vec![Step::Enter((owner, arguments.to_vec()))];
    let mut required = Vec::new();
    while let Some(step) = pending.pop() {
        match step {
            Step::Enter((at, arguments)) => {
                let entries = visits.entry(at).or_default();
                if let Some((_, visit)) = entries.iter().find(|(given, _)| *given == arguments) {
                    match visit {
                        Visit::Active => return true,
                        Visit::Finished => continue,
                    }
                }
                let Some(Detail::Struct(read)) = program.modules[at.0].details.get(at.1) else {
                    continue;
                };
                for member in &read.members {
                    // Even a plain argument can be needed by delta_t<T>
                    // in a member. A phantom parameter adds no such edge.
                    if !arguments.is_empty()
                        && let Some(field) =
                            program.checked_struct_type(read, &arguments, &member.ty)
                    {
                        delta_structs_in(&field, &mut required);
                    } else {
                        delta_structs_in(&member.ty, &mut required);
                    }
                }
                pending.push(Step::Finish(at, entries.len()));
                entries.push((arguments, Visit::Active));
                pending.extend(required.drain(..).map(Step::Enter));
            }
            Step::Finish(at, index) => {
                visits.get_mut(&at).expect("entered application")[index].1 = Visit::Finished;
            }
        }
    }
    false
}

/// Mirror delta_type and delta_argument. A result or atomic publishes
/// whole. Sets and dictionary keys need only values. Lists and dictionary
/// values can always use the library default in a declaration, even when
/// member_delta first tries an explicit delta for a generic member.
fn delta_structs_in(ty: &Type, required: &mut Vec<Application>) {
    match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } => {
            required.push(((*module, *declaration), arguments.clone()));
            for argument in arguments {
                if let Argument::Type(inner) = argument
                    && changes_whole(inner)
                {
                    delta_structs_in(inner, required);
                }
            }
        }
        // A delta that is a type of its own publishes itself. Its layout
        // still needs the underlying delta, including in an ordinary field.
        Type::Nullable(inner) | Type::Delta(inner) => delta_structs_in(inner, required),
        Type::Tuple(parts) => {
            for part in parts {
                delta_structs_in(part, required);
            }
        }
        _ => {}
    }
}

/// An abstract class holds a shared pointer. Its descendants and field
/// accessors don't contribute inline storage. Index parents once instead
/// of searching the program at each step through a field's layout.
pub(in crate::emit) fn abstract_structs(program: &Program) -> HashSet<Decl> {
    let mut parents = HashSet::new();
    for module in &program.modules {
        for detail in &module.details {
            if let Detail::Struct(read) = detail {
                for parent in &read.parents {
                    if let Type::Named {
                        module,
                        declaration,
                        ..
                    } = parent
                    {
                        parents.insert((*module, *declaration));
                    }
                }
            }
        }
    }
    parents
}

/// TYPE-6. An ordinary optional needs its payload complete. Follow stored
/// members with their actual arguments, never a template argument just
/// because it is named. All paths seek the same owner, so even a back edge
/// leaves the application visited for the remainder of this search.
pub(super) fn incomplete(
    program: &Program,
    parents: &HashSet<Decl>,
    owner: Decl,
    members: &[hgl_analyser::Member],
) -> bool {
    let mut seen: HashMap<Decl, Vec<Vec<Argument>>> = HashMap::new();
    let mut pending = Vec::new();
    for member in members {
        if matches!(member.ty, Type::Nullable(_)) {
            pending.push(member.ty.clone());
        } else if structs_in(&member.ty).contains(&owner) {
            // Other direct forms, including atomic<Node?>, remain unsupported.
            return true;
        }
    }
    while let Some(ty) = pending.pop() {
        match ty {
            Type::Nullable(inner) => {
                if !indirect_payload(program, &inner) {
                    pending.push(*inner);
                }
            }
            Type::Atomic(inner)
            | Type::List { element: inner, .. }
            | Type::Set(inner)
            | Type::Delta(inner) => pending.push(*inner),
            Type::Dict { key, value } | Type::Result { value, error: key } => {
                pending.push(*key);
                pending.push(*value);
            }
            Type::Tuple(parts) => pending.extend(parts),
            Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } => {
                let at = (module, declaration);
                if at == owner {
                    return true;
                }
                if parents.contains(&at) {
                    continue;
                }
                let visited = seen.entry(at).or_default();
                if visited.contains(&arguments) {
                    continue;
                }
                let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration)
                else {
                    continue;
                };
                for member in &read.members {
                    if arguments.is_empty() {
                        pending.push(member.ty.clone());
                    } else if let Some(field) =
                        program.checked_struct_type(read, &arguments, &member.ty)
                    {
                        pending.push(field);
                    }
                }
                visited.push(arguments);
            }
            _ => {}
        }
    }
    false
}
