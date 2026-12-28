//! Canonical text of a type and of a generic argument: what tells one
//! generic instance from another. Part of the analyser's output: the
//! instance table keys each instance by it ([`crate::instance_set`]),
//! and a transpiler names what it writes for a type's application with
//! it. It stands in for TYPE-3's structural type equality until the
//! analyser has one (hgl-compiler#1041).

use crate::{Argument as GenericArgument, Constant, Program, Type};

/// A type as text that no other type is written as: part of the key of
/// a generic instance (GEN-2) and of a generic struct's application,
/// whose values TYPE-3 tells apart by "complete canonical arguments". A named
/// type includes its module's path and, for a test-local type, its
/// test's name (TST-1). `None` for a type that is not whole as the module is
/// written: one that names a generic parameter, or is not known.
pub fn canonical(program: &Program, ty: &Type) -> Option<String> {
    let mut out = String::new();
    write_canonical(program, ty, &mut out)?;
    Some(out)
}

/// Writes [`canonical`] text for `ty` into `out`, peeling single-child
/// wrappers iteratively so deeply nested types (such as `list<list<...>>`)
/// use O(1) stack frames and O(depth) string work (GEN-13, #2406).
fn write_canonical(program: &Program, mut ty: &Type, out: &mut String) -> Option<()> {
    enum Suffix {
        Static(&'static str),
        Owned(String),
    }

    let mut suffixes = Vec::new();
    loop {
        match ty {
            Type::List { element, size } => {
                out.push_str("list<");
                match size {
                    Some(size) => {
                        suffixes.push(Suffix::Owned(format!(", {}>", canonical_constant(size)?)));
                    }
                    None => suffixes.push(Suffix::Static(">")),
                }
                ty = element;
            }
            Type::Set(element) => {
                out.push_str("set<");
                suffixes.push(Suffix::Static(">"));
                ty = element;
            }
            Type::Endpoint(target) => {
                out.push_str("endpoint<");
                suffixes.push(Suffix::Static(">"));
                ty = target;
            }
            Type::Atomic(payload) | Type::Nullable(payload)
                if matches!(**payload, Type::Keyed(..)) =>
            {
                let Type::Keyed(base, parts) = payload.as_ref() else {
                    unreachable!()
                };
                suffixes.push(Suffix::Owned(key_suffix(program, base, parts)));
                if matches!(ty, Type::Atomic(_)) {
                    out.push_str("atomic<");
                    suffixes.push(Suffix::Static(">"));
                } else {
                    suffixes.push(Suffix::Static("?"));
                }
                ty = base;
            }
            Type::Atomic(payload) => {
                out.push_str("atomic<");
                suffixes.push(Suffix::Static(">"));
                ty = payload;
            }
            Type::Delta(shape) => {
                out.push_str("delta<");
                suffixes.push(Suffix::Static(">"));
                ty = shape;
            }
            Type::Nullable(inner) => {
                suffixes.push(Suffix::Static("?"));
                ty = inner;
            }
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => {
                out.push_str("rolling_window<");
                match minimum {
                    Some(minimum) => suffixes.push(Suffix::Owned(format!(
                        ", {}, {}>",
                        canonical_constant(maximum)?,
                        canonical_constant(minimum)?
                    ))),
                    None => suffixes.push(Suffix::Owned(format!(
                        ", {}>",
                        canonical_constant(maximum)?
                    ))),
                }
                ty = value;
            }
            _ => break,
        }
    }
    match ty {
        Type::TypeValue => out.push_str("Type"),
        Type::Scalar(scalar) => out.push_str(scalar.as_str()),
        Type::Named {
            name,
            module,
            declaration,
            arguments,
            ..
        } => {
            let unit = &program.modules[*module];
            let owner = unit
                .declarations
                .get(*declaration)
                .and_then(|declared| declared.test_owner);
            out.push_str(&unit.qualified_declaration_name(name, owner));
            if !arguments.is_empty() {
                out.push('<');
                for (index, argument) in arguments.iter().enumerate() {
                    if index > 0 {
                        out.push_str(", ");
                    }
                    write_canonical_argument(program, argument, out)?;
                }
                out.push('>');
            }
        }
        Type::Tuple(elements) => {
            out.push_str("tuple<");
            for (index, element) in elements.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                write_canonical(program, element, out)?;
            }
            out.push('>');
        }
        Type::Dict { key, value } => {
            out.push_str("dict<");
            write_canonical(program, key, out)?;
            out.push_str(", ");
            write_canonical(program, value, out)?;
            out.push('>');
        }
        Type::Signal => out.push_str("signal"),
        Type::Result { value, error } => {
            out.push_str("result<");
            write_canonical(program, value, out)?;
            out.push_str(", ");
            write_canonical(program, error, out)?;
            out.push('>');
        }
        Type::Keyed(inner, parts) => {
            write_canonical(program, inner, out)?;
            out.push_str(&key_suffix(program, inner, parts));
        }
        Type::Error => out.push_str("error"),
        Type::ErrorContext => out.push_str("error context"),
        Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Trace { .. }
        | Type::Function(_)
        // GEN-3: resolved before it can reach a transpiler; a surviving
        // wrapper is not whole as the module is written.
        | Type::StripNull(_)
        | Type::Expansion { .. }
        | Type::Unknown => {
            return None;
        }
        Type::List { .. }
        | Type::Set(_)
        | Type::RollingWindow { .. }
        | Type::Endpoint(_)
        | Type::Atomic(_)
        | Type::Delta(_)
        | Type::Nullable(_) => unreachable!("peeled in the wrapper loop above"),
    }
    for suffix in suffixes.into_iter().rev() {
        match suffix {
            Suffix::Static(text) => out.push_str(text),
            Suffix::Owned(text) => out.push_str(&text),
        }
    }
    Some(())
}

/// A generic argument as [`canonical`] text.
pub fn canonical_argument(program: &Program, argument: &GenericArgument) -> Option<String> {
    let mut out = String::new();
    write_canonical_argument(program, argument, &mut out)?;
    Some(out)
}

fn write_canonical_argument(
    program: &Program,
    argument: &GenericArgument,
    out: &mut String,
) -> Option<()> {
    match argument {
        GenericArgument::Type(ty) => write_canonical(program, ty, out),
        GenericArgument::Constant(constant) => {
            out.push_str(&canonical_constant(constant)?);
            Some(())
        }
        GenericArgument::NoResult => {
            out.push_str("<no result>");
            Some(())
        }
    }
}

/// A constant inside a type as [`canonical`] text: what it comes to,
/// however it was written, as the analyser keys it
/// (`ConstantValue::key`): two constants it holds the same have one
/// text. `None` for one whose value is not known as the module is
/// written.
fn canonical_constant(constant: &Constant) -> Option<String> {
    constant.value.key()
}

pub(crate) type KeyOrders = std::collections::HashMap<(String, String), Vec<usize>>;

/// What prevents a selector from reaching a field.
pub enum KeyPathError {
    /// A selector traversed a non-struct.
    Form,
    /// The struct has no field of this name.
    Missing(String),
}

/// TYPE-25.6,10. Use the same nullable traversal and member indices for
/// validation and text. The caller supplies the field specialization.
pub fn key_path(
    program: &Program,
    base: &Type,
    path: &str,
    order: &mut Vec<usize>,
    mut member: impl FnMut(&crate::StructType, &[GenericArgument], usize) -> Option<Type>,
) -> Result<Option<Type>, KeyPathError> {
    let mut current = base.clone();
    let mut names = path.split('.').skip(1).peekable();
    loop {
        if let Type::Nullable(inner) = current {
            current = *inner;
        }
        let Type::Named {
            module,
            declaration,
            kind: crate::NamedKind::Struct,
            ref arguments,
            ..
        } = current
        else {
            return match current {
                Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown => Ok(None),
                _ => Err(KeyPathError::Form),
            };
        };
        let Some(name) = names.next() else {
            return Ok(None);
        };
        let Some(crate::Detail::Struct(read)) = program.modules[module].details.get(declaration)
        else {
            return Ok(None);
        };
        let index = read
            .members
            .iter()
            .position(|field| field.name == name)
            .ok_or_else(|| KeyPathError::Missing(name.to_string()))?;
        order.push(index);
        let Some(field) = member(read, arguments, index) else {
            return Ok(None);
        };
        if names.peek().is_none() {
            if let Some(identity) = base.identity() {
                program
                    .key_orders
                    .borrow_mut()
                    .insert((identity, path.to_owned()), order.clone());
            }
            return Ok(Some(field));
        }
        current = field;
    }
}

/// A type discriminator has no member indices, so it sorts first.
/// The analyser supplies the indices after specializing every member.
/// A type printed before validation can still use its declared fields.
fn key_suffix(program: &Program, base: &Type, parts: &[String]) -> String {
    let mut ordered = parts.to_vec();
    let identity = base.identity();
    ordered.sort_by_cached_key(|path| {
        if let Some(identity) = &identity
            && let Some(order) = program
                .key_orders
                .borrow()
                .get(&(identity.clone(), path.clone()))
        {
            return order.clone();
        }
        let mut order = Vec::new();
        let _ = key_path(program, base, path, &mut order, |read, _, index| {
            Some(read.members[index].ty.clone())
        });
        order
    });
    format!(" with key {{{}}}", ordered.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Scalar;

    // GEN-13: iterative wrapper peeling keeps canonical formatting O(1) stack
    // for deeply nested collection types (#2406).
    #[test]
    fn canonical_handles_deeply_nested_lists_iteratively() {
        let program = Program::default();
        let depth = 200;
        let mut ty = Type::Scalar(Scalar::I64);
        for _ in 0..depth {
            ty = Type::List {
                element: Box::new(ty),
                size: None,
            };
        }
        let expected = format!("{}i64{}", "list<".repeat(depth), ">".repeat(depth));
        assert_eq!(canonical(&program, &ty), Some(expected));
    }
}
