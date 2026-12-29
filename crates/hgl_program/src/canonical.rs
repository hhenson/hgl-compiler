//! Canonical text of a type and of a generic argument: what tells one
//! generic instance from another. Part of the analyser's output: the
//! instance table keys each instance by it ([`crate::instance_set`]),
//! and a transpiler names what it writes for a type's application with
//! it. It stands in for TYPE-3's structural type equality until the
//! analyser has one (hgl-compiler#1041).

use crate::{Argument as GenericArgument, ConstantValue, Program, Type};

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
                        suffixes.push(Suffix::Owned(format!(", {}>", size.value.key()?)));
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
                        maximum.value.key()?,
                        minimum.value.key()?
                    ))),
                    None => suffixes.push(Suffix::Owned(format!(", {}>", maximum.value.key()?))),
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
            widths,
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
            // GEN-10d: equal flat lists can describe different field types.
            if let Some(widths) = widths {
                use std::fmt::Write;
                write!(out, "{widths:?}").ok()?;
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
            out.push_str(&canonical_value(program, &constant.value)?);
            Some(())
        }
        GenericArgument::NoResult => {
            out.push_str("<no result>");
            Some(())
        }
    }
}

/// TYPE-8, UNIT-13, TST-1: a constant in a target's instance name.
/// Qualify boxed types by module and test so file order cannot change
/// the name. An unresolved value has no canonical text.
pub fn canonical_value(program: &Program, value: &ConstantValue) -> Option<String> {
    match value {
        // UNIT-13: a call held by name identifies its boxed argument
        // exactly as it does in the instance set.
        ConstantValue::Boxed(..) => crate::instance_set::declared_text(program, value),
        _ => value.key_with(&|ty| canonical(program, ty)),
    }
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
