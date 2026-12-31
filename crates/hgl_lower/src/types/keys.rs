//! What a key of a set, a dictionary or a stream goes by (TYPE-25): the parts
//! of `Option with key {type, .id}` as positions of fields, resolved once for
//! every target.

use hgl_analyser::canonical::key_path;
use hgl_analyser::{Argument, LayoutChecks, Program, Signature, Type};
use hgl_diagnostics::Location;

/// How two values of a key's type are compared (TYPE-25.2, .9). It has the
/// shape of the type: a target walks both together.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyBy {
    /// The value whole (TYPE-1). A set and a dictionary in it still go by
    /// their own keys.
    Whole,
    /// A struct, by the parts that are named and nothing else.
    Parts {
        /// The bare `type`: the struct that the value is counts.
        actual: bool,
        /// Each field named, as the positions of the fields that lead to it
        /// and then its own. A parent's fields come first. Where a field on the
        /// way is null, so is the part (TYPE-25.10).
        paths: Vec<Vec<usize>>,
    },
    /// Each position of a tuple.
    Positions(Vec<KeyBy>),
    /// The elements of a list, or what a nullable holds. Two nulls are one.
    Inside(Box<KeyBy>),
    /// A dictionary: its keys by their own type, and each value by this.
    Entries(Box<KeyBy>),
    /// The success and the failure of a `result`.
    Outcome(Box<KeyBy>, Box<KeyBy>),
}

/// True where `ty`, in a key, has a struct written with its parts. Those of a
/// set's element or a dictionary's key inside it belong to that collection.
pub fn has_key_parts(ty: &Type) -> bool {
    match ty {
        Type::Keyed(..) => true,
        Type::Tuple(positions) => positions.iter().any(has_key_parts),
        Type::List { element: inner, .. }
        | Type::Nullable(inner)
        | Type::Dict { value: inner, .. } => has_key_parts(inner),
        Type::Result { value, error } => has_key_parts(value) || has_key_parts(error),
        _ => false,
    }
}

/// The generic `arguments` of a call of `signature`, a function that is written
/// once for every instance, each type without the parts of a key where its
/// parameter stands in no key there (TYPE-25.7): the T of `append<T>(var values:
/// list<T>, item: T)` is an `Option`, whatever key the caller's T came with.
pub fn plain_arguments(signature: &Signature, arguments: &[Argument]) -> Vec<Argument> {
    let mut plain = arguments.to_vec();
    // GEN-10: the types of a pack are not told apart by their places.
    if arguments.len() != signature.generics.len() {
        return plain;
    }
    for (generic, argument) in signature.generics.iter().zip(&mut plain) {
        let types = signature.parameters.iter().map(|parameter| &parameter.ty);
        if let Argument::Type(ty) = argument
            && has_key_parts(ty)
            && !types
                .chain(&signature.result)
                .any(|ty| stands_in_key(ty, generic.at, false))
        {
            *ty = ty.without_key_parts();
        }
    }
    plain
}

/// True where `ty`, itself in a key where `in_key`, has the generic parameter
/// declared at `at` in a key (TYPE-25.9).
fn stands_in_key(ty: &Type, at: Location, in_key: bool) -> bool {
    let inside = |ty: &Type| stands_in_key(ty, at, in_key);
    match ty {
        Type::Parameter { at: own, .. } => in_key && *own == at,
        Type::Set(key) => stands_in_key(key, at, true),
        Type::Dict { key, value } => stands_in_key(key, at, true) || inside(value),
        Type::Tuple(positions) => positions.iter().any(inside),
        Type::Result { value, error } => inside(value) || inside(error),
        Type::List { element: inner, .. }
        | Type::Nullable(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Endpoint(inner)
        | Type::RollingWindow { value: inner, .. } => inside(inner),
        _ => false,
    }
}

/// What a key of type `ty` goes by. `None` where a part cannot be resolved:
/// one of a generic parameter, before an instance gives it.
pub fn key_by(program: &Program, ty: &Type) -> Option<KeyBy> {
    if !has_key_parts(ty) {
        return Some(KeyBy::Whole);
    }
    let inner = |ty: &Type| key_by(program, ty).map(Box::new);
    Some(match ty {
        Type::Keyed(base, parts) => {
            let mut actual = false;
            let mut paths = Vec::new();
            for part in parts {
                // TYPE-25.1: a field called `type` is `.type`.
                if part == "type" {
                    actual = true;
                    continue;
                }
                let mut path = Vec::new();
                key_path(
                    program,
                    base,
                    part,
                    &mut path,
                    |read, arguments, widths, index| {
                        program.checked_struct_type_in(
                            read,
                            arguments,
                            widths,
                            &read.members[index].ty,
                        )
                    },
                )
                .ok()??;
                paths.push(path);
            }
            // TYPE-25.1: the order in which the parts are written does not count.
            paths.sort();
            KeyBy::Parts { actual, paths }
        }
        Type::Tuple(positions) => KeyBy::Positions(
            positions
                .iter()
                .map(|position| key_by(program, position))
                .collect::<Option<_>>()?,
        ),
        Type::List { element, .. } => KeyBy::Inside(inner(element)?),
        Type::Nullable(payload) => KeyBy::Inside(inner(payload)?),
        Type::Dict { value, .. } => KeyBy::Entries(inner(value)?),
        Type::Result { value, error } => KeyBy::Outcome(inner(value)?, inner(error)?),
        _ => return None,
    })
}
