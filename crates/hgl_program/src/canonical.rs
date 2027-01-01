//! Canonical text of a type and of a generic argument: what tells one
//! generic instance from another. Part of the analyser's output: the
//! instance table keys each instance by it ([`crate::instance_set`]),
//! and a transpiler names what it writes for a type's application with
//! it. It stands in for TYPE-3's structural type equality until the
//! analyser has one (hgl-compiler#1041).

use std::borrow::Cow;

use crate::types::{FunctionParameter, FunctionType};
use crate::{Argument as GenericArgument, ConstantValue, Program, Type};

/// A type as text that no other type is written as: part of the key of
/// a generic instance (GEN-2) and of a generic struct's application,
/// whose values TYPE-3 tells apart by "complete canonical arguments". A named
/// type includes its module's path and, for a test-local type, its
/// test's name (TST-1). `None` for a type that is not whole as the module is
/// written: one that names a generic parameter, or is not known. A function
/// type (FN-17) stands in a type pack beside the entry it is the type of.
pub fn canonical(program: &Program, ty: &Type) -> Option<String> {
    let mut out = String::new();
    write_canonical(program, ty, &mut out)?;
    Some(out)
}

/// Writes [`canonical`] text for `ty` into `out`, peeling single-child
/// wrappers iteratively so deeply nested types (such as `list<list<...>>`)
/// use O(1) stack frames and O(depth) string work (GEN-13, #2406).
fn write_canonical(program: &Program, mut ty: &Type, out: &mut String) -> Option<()> {
    let mut suffixes: Vec<Cow<'static, str>> = Vec::new();
    loop {
        match ty {
            Type::List { element, size } => {
                out.push_str("list<");
                match size {
                    Some(size) => {
                        suffixes.push(Cow::Owned(format!(", {}>", size.value.key()?)));
                    }
                    None => suffixes.push(Cow::Borrowed(">")),
                }
                ty = element;
            }
            Type::Set(element) => {
                out.push_str("set<");
                suffixes.push(Cow::Borrowed(">"));
                ty = element;
            }
            Type::Endpoint(target) => {
                out.push_str("endpoint<");
                suffixes.push(Cow::Borrowed(">"));
                ty = target;
            }
            Type::Atomic(payload) | Type::Nullable(payload)
                if matches!(**payload, Type::Keyed(..)) =>
            {
                let Type::Keyed(base, parts) = payload.as_ref() else {
                    unreachable!()
                };
                suffixes.push(Cow::Owned(key_suffix(program, base, parts)));
                if matches!(ty, Type::Atomic(_)) {
                    out.push_str("atomic<");
                    suffixes.push(Cow::Borrowed(">"));
                } else {
                    suffixes.push(Cow::Borrowed("?"));
                }
                ty = base;
            }
            Type::Atomic(payload) => {
                out.push_str("atomic<");
                suffixes.push(Cow::Borrowed(">"));
                ty = payload;
            }
            Type::Delta(shape) => {
                out.push_str("delta<");
                suffixes.push(Cow::Borrowed(">"));
                ty = shape;
            }
            Type::Nullable(inner) => {
                suffixes.push(Cow::Borrowed("?"));
                ty = inner;
            }
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => {
                out.push_str("rolling_window<");
                match minimum {
                    Some(minimum) => suffixes.push(Cow::Owned(format!(
                        ", {}, {}>",
                        maximum.value.key()?,
                        minimum.value.key()?
                    ))),
                    None => suffixes.push(Cow::Owned(format!(", {}>", maximum.value.key()?))),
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
                write_separated(arguments, out, |argument, out| {
                    write_canonical_argument(program, argument, out)
                })?;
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
            write_separated(elements, out, |ty, out| write_canonical(program, ty, out))?;
            out.push('>');
        }
        Type::Dict { key, value } => {
            out.push_str("dict<");
            write_separated([key, value], out, |ty, out| write_canonical(program, ty, out))?;
            out.push('>');
        }
        Type::Signal => out.push_str("signal"),
        Type::Result { value, error } => {
            out.push_str("result<");
            write_separated([value, error], out, |ty, out| write_canonical(program, ty, out))?;
            out.push('>');
        }
        Type::Keyed(inner, parts) => {
            write_canonical(program, inner, out)?;
            out.push_str(&key_suffix(program, inner, parts));
        }
        Type::Function(function) => write_function(program, function, out)?,
        Type::Error => out.push_str("error"),
        Type::ErrorContext => out.push_str("error context"),
        Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Trace { .. }
        // GEN-3: resolved before it can reach a transpiler; a surviving
        // wrapper is not whole as the module is written.
        | Type::StripNull(_)
        | Type::Expansion { .. }
        | Type::Unknown
        | Type::Hole => {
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
        out.push_str(&suffix);
    }
    Some(())
}

/// Writes a function type (FN-17) with what reflection reads of it (GEN-17):
/// each input's name, modes, pack bounds and type, and what it gives.
fn write_function(program: &Program, function: &FunctionType, out: &mut String) -> Option<()> {
    use std::fmt::Write;
    // The inputs that a pack reflects are not told by its name.
    if function.named_pack.is_some() {
        return None;
    }
    out.push_str(if function.value { "const fn(" } else { "fn(" });
    write_separated(&function.parameters, out, |input, out| {
        if let FunctionParameter::Declared(parameter) = input {
            for (marked, word) in [
                (parameter.configuration, "option "),
                (parameter.constant, "const "),
                (parameter.var, "var "),
                (parameter.reference, "ref "),
                (parameter.has_default, "default "),
            ] {
                if marked {
                    out.push_str(word);
                }
            }
            if let Some(pack) = parameter.pack {
                write!(out, "{pack:?} {:?} ", parameter.pack_bounds).ok()?;
            }
        }
        if let Some(name) = input.name() {
            write!(out, "{name}: ").ok()?;
        }
        write_canonical(program, input.ty(), out)
    })?;
    out.push(')');
    if let Some(result) = &function.result {
        out.push_str(if function.reference {
            " -> ref "
        } else {
            " -> "
        });
        write_canonical(program, result, out)?;
    }
    Some(())
}

/// Writes each of `items` with `write`, a comma between two.
fn write_separated<T>(
    items: impl IntoIterator<Item = T>,
    out: &mut String,
    mut write: impl FnMut(T, &mut String) -> Option<()>,
) -> Option<()> {
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        write(item, out)?;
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
    // UNIT-13: a declaration identifies the same value at every depth,
    // including in a box inside a list or tuple.
    crate::instance_set::declared_text(program, value)
}

/// What prevents a selector from reaching a field.
pub enum KeyPathError {
    /// A selector traversed a non-struct.
    Form,
    /// The struct of this module and declaration has no field of this name.
    Missing(String, (usize, usize)),
}

/// TYPE-25.6,10. Use the same nullable traversal and member indices for
/// validation and text. The caller supplies the field specialization.
pub fn key_path(
    program: &Program,
    base: &Type,
    path: &str,
    order: &mut Vec<usize>,
    mut member: impl FnMut(
        &crate::StructType,
        &[GenericArgument],
        Option<&[usize]>,
        usize,
    ) -> Option<Type>,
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
            ref widths,
            ..
        } = current
        else {
            return match current {
                Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown | Type::Hole => {
                    Ok(None)
                }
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
            .ok_or_else(|| KeyPathError::Missing(name.to_string(), (module, declaration)))?;
        order.push(index);
        let Some(field) = member(read, arguments, widths.as_deref(), index) else {
            return Ok(None);
        };
        if names.peek().is_none() {
            return Ok(Some(field));
        }
        current = field;
    }
}

/// A type discriminator has no member indices, so it sorts first.
/// The analyser supplies the indices after specializing every member.
/// A type printed before validation can still use its declared fields.
pub(crate) fn key_suffix(program: &Program, base: &Type, parts: &[String]) -> String {
    let mut ordered = parts.to_vec();
    let identity = base.identity();
    ordered.sort_by_cached_key(|path| {
        if let Some(identity) = &identity
            && let Some(order) = program.key_order(identity, path)
        {
            return order;
        }
        let mut order = Vec::new();
        let _ = key_path(program, base, path, &mut order, |read, _, _, index| {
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

    // UNIT-2, TYPE-25: source text names the module of a key's struct too.
    #[test]
    fn a_key_with_parts_is_written_with_its_module_alias() {
        let bond = Type::Named {
            widths: None,
            name: "Bond".into(),
            module: 1,
            declaration: 0,
            arguments: Vec::new(),
            kind: crate::NamedKind::Struct,
        };
        let keyed = |ty| Type::Keyed(Box::new(ty), vec!["type".into(), ".id".into()]);
        let nullable = |ty| Type::Nullable(Box::new(ty));
        for (ty, written) in [
            (
                Type::Set(Box::new(keyed(bond.clone()))),
                "set<lib::Bond with key {type, .id}>",
            ),
            (
                Type::Set(Box::new(nullable(keyed(bond.clone())))),
                "set<lib::Bond? with key {type, .id}>",
            ),
            (
                Type::Atomic(Box::new(keyed(bond.clone()))),
                "atomic<lib::Bond> with key {type, .id}",
            ),
            (
                Type::Atomic(Box::new(nullable(keyed(bond)))),
                "atomic<lib::Bond?> with key {type, .id}",
            ),
        ] {
            assert_eq!(ty.to_string(), written.replace("lib::", ""));
            let alias = |module, _: &str| (module == 1).then_some("lib");
            let argument = GenericArgument::Type(ty);
            assert_eq!(argument.display_with_aliases(&alias).to_string(), written);
        }
    }

    // ERR-9 is of what was reported, which a hole was not.
    #[test]
    fn a_hole_is_not_an_unknown_and_is_written_as_one() {
        let program = Program::default();
        for hole in [Type::Hole, Type::Set(Box::new(Type::Hole))] {
            assert_eq!(hole.clone(), hole);
            assert_eq!(canonical(&program, &hole), None);
        }
        assert_ne!(Type::Hole, Type::Unknown);
        assert_eq!(Type::Hole.to_string(), Type::Unknown.to_string());
    }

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
