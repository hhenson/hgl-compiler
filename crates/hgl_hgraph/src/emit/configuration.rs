//! How a `const` parameter's value is held as the configuration of the
//! node it is given to: a node's, a source's, a lifted call's, a child
//! graph's capture. Part of the transpiler, the last stage.
//!
//! FN-1: "a `const` parameter takes what is fixed when the graph is
//! built. In composition that is any ordinary value." hgraph holds a
//! node's configuration as `hgraph::Scalar<"name", T>`, and needs a scalar
//! of its type registry for T, with `std::hash` and `==`, which its
//! interning of identical nodes asks of it. It has one for its own
//! scalars and any struct hgraph holds
//! as a nominal bundle (`hgraph::native_bundle`, `structs::bundled`) that
//! holds no `result`, which has no `std::hash` (`bundle`); the
//! runtime library registers an enum, an unsized list of a value it names,
//! and a nullable of a value it names that `std::hash` also hashes (`hashed`:
//! no tuple or fixed list). These are held as they are (`direct`). A name
//! alone is not enough for a nullable: `tuple<set<i64>, i64>?` has a named
//! payload that is neither native nor hashed, and is `configured<T>`.
//!
//! A non-empty tuple or fixed list whose every part is a supported native
//! part (`native`, `part`, hgraph#2000) is held as it is too (`direct`), as
//! hgraph's native value, not as `configured<T>`; a nullable of one is held
//! as hgraph's `Optional` of that value (FN-1). A supported part is a scalar
//! other than `any`, `timezone` and `zoned_time`, `error`, an enum, a bundled
//! struct, such a tuple or fixed list, or an unsized list or a nullable that
//! is itself held as it is. A part is judged more narrowly than a whole
//! configuration: a `timezone` is held as it is, but `tuple<timezone, i64>` and
//! `list<timezone, 2>` are not. A direct unsized list or nullable may hold
//! sets and dictionaries: it is an opaque scalar and a supported part, as in
//! `tuple<set<i64>?, i64>`.
//!
//! Every other value, a set or a dictionary on its own, a struct hgraph does
//! not hold as a bundle or cannot hash, an empty tuple or fixed list and one with an
//! unsupported part among them, is held as `::hglrt::configured<T>`
//! (`values.h`): the value whole, an atomic of hgraph's under the name of its
//! C++ type, with the hash and the
//! equality of the value. So two nodes whose configurations differ stay two,
//! and two whose configurations are equal are one, as for any other
//! configuration. hgraph compares native Float zero signs when interning
//! nodes, directly and inside nominal bundles, tuples, fixed lists and their
//! nullables. The compiler uses `nodes::unique` when an opaque HGL
//! configuration may hide an `f64` from that comparison (NUM-2).
//!
//! A value that holds an `error` at any depth is held as
//! `::hglrt::identified<T>` (`collections.h`), whatever it is otherwise: its
//! comparison takes in each error's context and place and each zero's sign,
//! so that equal calls share a node and no other does (FN-3, ERR-4). One that
//! can also hold an `any` or an abstract struct is wired with `nodes::unique`.
//!
//! This is the boundary for configuration only. What the run's store holds
//! natively is decided by the runtime library (`store_as_container`,
//! `capabilities.h`): it takes a `timezone` part and, recursively, an
//! eligible fixed-list part, and no unsized list or nullable one.
//!
//! | Held | The `Scalar`'s type | Given where the node is wired | Read in a hook |
//! | --- | --- | --- | --- |
//! | as it is | `T` | `value` | `name.value()` |
//! | wrapped | `::hglrt::configured<T>` | `::hglrt::configured<T>{value}` | `name.value().held` |
//! | with an `error` | `::hglrt::identified<T>` | `::hglrt::identified<T>{value}` | `name.value().held` |

use hgl_analyser::{ConstantValue, DeclarationKind, Program, Scalar, Type};
use hgl_lower::types::fixed_list_size;

use crate::runtime;

/// True where hgraph holds a value of `ty` as configuration as the value
/// itself, a scalar or native value of its own or a scalar the runtime
/// library registers: a scalar, an enum, a struct hgraph holds as a
/// nominal bundle and can hash (`bundle`, hgraph#1834), a native tuple or fixed
/// list (`native`) and a nullable of one, an unsized list of a value the
/// library names (`named`), and a nullable of one that `std::hash` also
/// hashes (`hashed`). The library registers such a list and nullable under
/// the HGL name of its type (`hglrt::type_name`, values.h).
pub(super) fn direct(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Scalar(scalar) => !matches!(scalar, Scalar::Any),
        Type::Named { .. } => is_enum(program, ty) || bundle(program, ty),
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
/// position, each a supported native part (`part`). An atomic of one is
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
    #[cfg(test)]
    tests::visited();
    match ty {
        Type::Scalar(Scalar::Any | Scalar::Timezone | Scalar::ZonedTime) => false,
        Type::Error => true,
        Type::Atomic(payload) => part(program, payload),
        // `direct` asks `native` of a tuple or fixed list itself: asking
        // again would walk a rejected part twice at every level.
        _ => direct(program, ty),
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

/// True where `ty` is a struct that hgraph holds as a nominal bundle
/// (`structs::bundled`) and can hash as a node's configuration. hgraph hashes
/// a bundle through its parts, and has no hash of a result, which the library
/// registers without one (`std::expected`, capture.h).
pub(super) fn bundle(program: &Program, ty: &Type) -> bool {
    super::structs::bundled(program, ty).is_some() && !holds_result(program, ty, &mut Vec::new())
}

/// True where a value of `ty`, a struct hgraph holds as a bundle or a part of
/// one, holds a result at any depth. `seen` has the structs already walked,
/// so each is walked once.
fn holds_result(program: &Program, ty: &Type, seen: &mut Vec<Type>) -> bool {
    match ty {
        Type::Result { .. } => true,
        Type::Tuple(positions) => positions.iter().any(|ty| holds_result(program, ty, seen)),
        Type::List { element: part, .. }
        | Type::RollingWindow { value: part, .. }
        | Type::Set(part)
        | Type::Nullable(part)
        | Type::Atomic(part) => holds_result(program, part, seen),
        Type::Dict { key, value } => {
            holds_result(program, key, seen) || holds_result(program, value, seen)
        }
        Type::Named { .. } if !seen.contains(ty) => {
            seen.push(ty.clone());
            hgl_lower::types::fields_of(program, ty)
                .is_some_and(|fields| fields.iter().any(|(_, ty)| holds_result(program, ty, seen)))
        }
        _ => false,
    }
}

/// True where `ty` names an enum.
fn is_enum(program: &Program, ty: &Type) -> bool {
    matches!(ty, Type::Named { module, declaration, .. }
        if program.modules[*module].declarations[*declaration].kind == DeclarationKind::Enum)
}

/// The library's type that wraps a configuration of `ty`, or `None` where it
/// is held as it is (`direct`).
fn wrapper(program: &Program, ty: &Type) -> Option<&'static str> {
    if super::nodes::identified_configuration(program, ty) {
        Some("identified")
    } else if direct(program, ty) {
        None
    } else {
        Some("configured")
    }
}

/// The type an `hgraph::Scalar` holds a configuration of `ty` as, whose
/// C++ type is `written`.
pub(super) fn held(program: &Program, ty: &Type, written: &str) -> String {
    match wrapper(program, ty) {
        None => written.to_string(),
        Some(wrapper) => format!("::{}::{wrapper}<{written}>", runtime::NAMESPACE),
    }
}

/// `value`, a value of `ty` whose C++ type is `written`, as the node is
/// given it where it is wired.
pub(super) fn given(program: &Program, ty: &Type, written: &str, value: &str) -> String {
    match wrapper(program, ty) {
        None => value.to_string(),
        Some(_) => format!("{}{{{value}}}", held(program, ty, written)),
    }
}

/// The value of the configuration `name`, of `ty`, as a hook reads it
/// from its `hgraph::Scalar`.
pub(super) fn read(program: &Program, ty: &Type, name: &str) -> String {
    match wrapper(program, ty) {
        None => format!("{name}.value()"),
        Some(_) => format!("{name}.value().held"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use hgl_analyser::{Constant, ConstantValue, Program, Scalar, Type};

    use super::direct;

    thread_local! {
        /// The calls of `part` the test on this thread may still make.
        static VISITS_LEFT: Cell<usize> = const { Cell::new(usize::MAX) };
    }

    /// Called by `part`, in a test build only: fails the test at the first
    /// visit past its budget, so a repeated walk ends at once.
    pub(super) fn visited() {
        VISITS_LEFT.with(|left| {
            let remaining = left.get().checked_sub(1);
            left.set(remaining.expect("a part was visited more than once"));
        });
    }

    fn set() -> Type {
        Type::Set(Box::new(Type::Scalar(Scalar::I64)))
    }

    /// `inner` under `depth` one-part layers, each made by `layer`.
    fn nested(inner: Type, depth: usize, layer: impl Fn(Type) -> Type) -> Type {
        (0..depth).fold(inner, |ty, _| layer(ty))
    }

    fn tuple(part: Type) -> Type {
        Type::Tuple(vec![part])
    }

    fn fixed(element: Type) -> Type {
        Type::List {
            element: Box::new(element),
            size: Some(Constant {
                text: "1".to_string(),
                value: ConstantValue::Int(1),
            }),
        }
    }

    /// FN-1: a part that hgraph does not hold leaves every tuple and fixed
    /// list around it opaque, found in one visit of each part. Asking
    /// `native` again at each rejected level would take 2^30 visits here.
    #[test]
    fn a_deep_rejected_part_is_visited_once() {
        const DEPTH: usize = 30;
        let atomic = |ty| tuple(Type::Atomic(Box::new(ty)));
        let layers: [(&dyn Fn(Type) -> Type, usize); 3] =
            [(&tuple, DEPTH), (&fixed, DEPTH), (&atomic, 2 * DEPTH)];
        for (layer, visits) in layers {
            // No type here names a declaration, so the program is not read.
            let program = Program::default();
            VISITS_LEFT.set(visits);
            assert!(!direct(&program, &nested(set(), DEPTH, layer)));
            assert_eq!(VISITS_LEFT.get(), 0);
        }
        VISITS_LEFT.set(usize::MAX);
    }

    /// FN-3, ERR-4: hgraph interns a configuration with an error at any depth
    /// by its identity. One that can also hide it in an `any` keeps its node.
    #[test]
    fn errors_are_interned_by_identity() {
        use super::super::nodes::unique_configuration;
        let program = Program::default();
        let list = |element| Type::List {
            element: Box::new(element),
            size: None,
        };
        for ty in [
            Type::Error,
            Type::Nullable(Box::new(Type::Error)),
            tuple(Type::Error),
            fixed(tuple(Type::Nullable(Box::new(Type::Error)))),
            list(Type::Error),
            Type::Tuple(vec![Type::Error, Type::Scalar(Scalar::F64)]),
        ] {
            assert_eq!(super::held(&program, &ty, "T"), "::hglrt::identified<T>");
            assert!(!unique_configuration(&program, &ty));
        }
        let hidden = Type::Tuple(vec![Type::Error, Type::Scalar(Scalar::Any)]);
        assert_eq!(
            super::held(&program, &hidden, "T"),
            "::hglrt::configured<T>"
        );
        assert!(unique_configuration(&program, &hidden));
        let plain = fixed(tuple(Type::Scalar(Scalar::I64)));
        assert_eq!(super::held(&program, &plain, "T"), "T");
        assert!(!unique_configuration(&program, &plain));
    }

    /// FN-1: a set in an unsized list or a nullable is a scalar the library
    /// names, opaque itself, and a tuple with that part is native.
    #[test]
    fn a_named_opaque_scalar_is_a_part_of_a_native_tuple() {
        let program = Program::default();
        let list = Type::List {
            element: Box::new(set()),
            size: None,
        };
        let nullable = Type::Nullable(Box::new(set()));
        let i64 = Type::Scalar(Scalar::I64);
        assert!(direct(&program, &list));
        assert!(direct(&program, &Type::Tuple(vec![list, i64.clone()])));
        assert!(direct(&program, &Type::Tuple(vec![nullable, i64.clone()])));
        assert!(!direct(&program, &Type::Tuple(vec![set(), i64])));
    }
}
