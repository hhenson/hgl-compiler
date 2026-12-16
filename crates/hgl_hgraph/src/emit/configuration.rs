//! How a `const` parameter's value is held as the configuration of the
//! node it is given to: a node's, a source's, a lifted call's, a child
//! graph's capture. Part of the transpiler, the last stage.
//!
//! FN-1: "a `const` parameter takes what is fixed when the graph is
//! built. In composition that is any ordinary value." hgraph holds a
//! node's configuration as `hgraph::Scalar<"name", T>`, and needs a scalar
//! of its type registry for T, with `std::hash` and `==`, which its
//! interning of identical nodes asks of it. It has one for its own
//! scalars, `error` (`hgraph::CanonicalError`), any struct hgraph holds
//! as a nominal bundle (`hgraph::native_bundle`, `structs::bundled`), and a
//! tuple or a fixed list of parts it holds (`native`, hgraph#2000); the
//! runtime library registers an enum, an unsized list and a nullable of a
//! value it names, and maps a nullable of a native tuple or fixed list to
//! hgraph's `Optional` (`direct`). Every other value, a set, a dictionary, a
//! struct hgraph does not hold as a bundle, and a tuple, a fixed list, a list
//! or a nullable with a part of such a type, is held as
//! `::hglrt::configured<T>` (`values.h`): the value whole, an atomic
//! of hgraph's under the name of its C++ type, with the hash and the
//! equality of the value. So two nodes whose configurations differ stay two,
//! and two whose configurations are equal are one, as for any other
//! configuration. hgraph compares native Float zero signs when interning
//! nodes, directly and inside nominal bundles, tuples, fixed lists and their
//! nullables. The compiler uses `nodes::unique` when an opaque HGL
//! configuration may hide an `f64` from that comparison (NUM-2).
//!
//! | Held | The `Scalar`'s type | Given where the node is wired | Read in a hook |
//! | --- | --- | --- | --- |
//! | as it is | `T` | `value` | `name.value()` |
//! | wrapped | `::hglrt::configured<T>` | `::hglrt::configured<T>{value}` | `name.value().held` |

use hgl_analyser::{ConstantValue, DeclarationKind, Program, Scalar, Type};
use hgl_lower::types::fixed_list_size;

use crate::runtime;

/// True where hgraph holds a value of `ty` as configuration as the value
/// itself, a scalar or native value of its own or a scalar the runtime
/// library registers: a scalar, `error`, an enum, a struct hgraph holds as a
/// nominal bundle (`structs::bundled`, hgraph#1834), a native tuple or fixed
/// list (`native`) and a nullable of one, an unsized list of a value the
/// library names (`named`), and a nullable of one that `std::hash` also
/// hashes (`hashed`). The library registers such a list and nullable under
/// the HGL name of its type (`hglrt::type_name`, values.h).
pub(super) fn direct(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Scalar(_) | Type::Error => true,
        Type::Named { .. } => {
            is_enum(program, ty) || super::structs::bundled(program, ty).is_some()
        }
        Type::List { element, size } if fixed_list_size(size.as_ref()).is_none() => {
            named(program, element)
        }
        Type::Nullable(payload) => {
            native(program, payload) || (hashed(payload) && named(program, payload))
        }
        _ => native(program, ty),
    }
}

/// True where `ty` is a tuple or a fixed list that hgraph holds as its
/// native value (`FixedTuple`, or a fixed `List`, hgraph#2000): one with a
/// position, each part of which hgraph holds (`part`). An atomic of one is
/// the same C++ value.
pub(super) fn native(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Atomic(payload) => native(program, payload),
        Type::Tuple(positions) => {
            !positions.is_empty() && positions.iter().all(|position| part(program, position))
        }
        Type::List { element, size } => {
            fixed_list_size(size.as_ref())
                .is_some_and(|size| matches!(size.value, ConstantValue::Int(count) if count > 0))
                && part(program, element)
        }
        _ => false,
    }
}

/// True where hgraph holds a value of `ty` as a part of a native tuple or
/// fixed list: a scalar but `any`, `timezone` and `zoned_time`, `error`, an
/// enum, a bundled struct, a native tuple or fixed list, and an unsized list
/// or a nullable that is itself a direct configuration (`direct`).
fn part(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Scalar(Scalar::Any | Scalar::Timezone | Scalar::ZonedTime) => false,
        Type::Atomic(payload) => part(program, payload),
        _ => direct(program, ty) || native(program, ty),
    }
}

/// True where the runtime library names a value of `ty` with the HGL name
/// of its type (`hglrt::type_name`): a scalar but `any`, `timezone` and
/// `zoned_time`, `error`, an enum, a struct hgraph holds as a nominal
/// bundle (the compiler names it, `structs::bundled`), and a list, a
/// tuple, a set, a dictionary or a nullable of those.
fn named(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Scalar(Scalar::Any | Scalar::Timezone | Scalar::ZonedTime) => false,
        Type::Scalar(_) | Type::Error => true,
        Type::Named { .. } => {
            is_enum(program, ty) || super::structs::bundled(program, ty).is_some()
        }
        Type::List { element, .. } | Type::Set(element) | Type::Nullable(element) => {
            named(program, element)
        }
        Type::Tuple(elements) => elements.iter().all(|element| named(program, element)),
        Type::Dict { key, value } => named(program, key) && named(program, value),
        _ => false,
    }
}

/// True where `std::hash` hashes a value of `ty`, as hgraph's interning
/// asks of a nullable's payload through `std::hash<std::optional<T>>`: a
/// scalar, `error`, an enum, an unsized list, a set, a dictionary and a
/// struct, to each of which hgraph, the runtime library or the compiler
/// gives one. A tuple and a fixed list have none: a nullable of one is
/// direct only as hgraph's native `Optional` (`native`).
fn hashed(ty: &Type) -> bool {
    match ty {
        Type::List { size, .. } => fixed_list_size(size.as_ref()).is_none(),
        Type::Scalar(_) | Type::Error | Type::Set(_) | Type::Dict { .. } | Type::Named { .. } => {
            true
        }
        _ => false,
    }
}

/// True where `ty` names an enum.
fn is_enum(program: &Program, ty: &Type) -> bool {
    matches!(ty, Type::Named { module, declaration, .. }
        if program.modules[*module].declarations[*declaration].kind == DeclarationKind::Enum)
}

/// The type an `hgraph::Scalar` holds a configuration of `ty` as, whose
/// C++ type is `written`.
pub(super) fn held(program: &Program, ty: &Type, written: &str) -> String {
    if direct(program, ty) {
        written.to_string()
    } else {
        format!("::{}::configured<{written}>", runtime::NAMESPACE)
    }
}

/// `value`, a value of `ty` whose C++ type is `written`, as the node is
/// given it where it is wired.
pub(super) fn given(program: &Program, ty: &Type, written: &str, value: &str) -> String {
    if direct(program, ty) {
        value.to_string()
    } else {
        format!("::{}::configured<{written}>{{{value}}}", runtime::NAMESPACE)
    }
}

/// The value of the configuration `name`, of `ty`, as a hook reads it
/// from its `hgraph::Scalar`.
pub(super) fn read(program: &Program, ty: &Type, name: &str) -> String {
    if direct(program, ty) {
        format!("{name}.value()")
    } else {
        format!("{name}.value().held")
    }
}
