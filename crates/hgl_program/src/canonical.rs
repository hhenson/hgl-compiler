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
            out.push_str(" with key {");
            // TYPE-18, TYPE-25.6: the actual type precedes fields in
            // declaration order, including at each step down a path.
            let mut ordered = parts.clone();
            ordered.sort_by_cached_key(|path| key_order(program, inner, path));
            out.push_str(&ordered.join(", "));
            out.push('}');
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

/// TYPE-25.6: a prefix of member indices orders a field path. The
/// discriminator has an empty path and therefore comes first.
fn key_order<'a>(program: &'a Program, mut ty: &'a Type, path: &str) -> Vec<usize> {
    let mut order = Vec::new();
    for name in path.split('.').skip(1) {
        if let Type::Nullable(inner) = ty {
            ty = inner;
        }
        let Type::Named {
            module,
            declaration,
            ..
        } = ty
        else {
            break;
        };
        let Some(crate::Detail::Struct(read)) = program.modules[*module].details.get(*declaration)
        else {
            break;
        };
        let Some(index) = read.members.iter().position(|member| member.name == name) else {
            break;
        };
        order.push(index);
        ty = &read.members[index].ty;
    }
    order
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
