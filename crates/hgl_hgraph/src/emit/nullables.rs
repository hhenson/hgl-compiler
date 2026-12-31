//! The temporal form of a nullable scalar: the family of the dispatch
//! point (`forms`) that writes a temporal value of `i64?`, `datetime?`
//! and the other nullables of a scalar, an enum, a result or an error,
//! of a struct or a tuple held whole, and of a set, a dictionary or a growing
//! list. Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A temporal value of `T?`, T a scalar, an enum, a `result` or an `error` (TYPE-13, TYPE-14) | hgraph's `TS<Optional<T>>`, whose published null is a value that holds nothing: valid and modified (TYPE-15: "A present null is ordinary data, distinct from an invalid temporal input or silence") |
//! | A read of its payload in a hook (TIME-1) | `::hglrt::checked_whole(view)`, a `std::optional<T>`, checked when it runs |
//! | A read of it where a test against null has proved it is not null (ERR-12) | `::hglrt::nullable_payload(view)`, the T |
//! | `value == null`, `value != null` of it (ERR-12) | whether that read holds nothing, or something |
//! | A temporal value of `S?`, S a bundled struct whose fields (at any depth) are scalars, enums, optional scalars or enums, service IDs, request keys, nested structs or atomic structs (TYPE-14, TYPE-15, CSVC-6) | hgraph's `TS<Optional<S>>`, one endpoint whose published null holds nothing; its delta is the whole struct told as the struct's delta with every field, and a delta published to it is applied to what it held; a cell of its trace is a `Cell<std::optional<S>>`, the optional written whole |
//! | A temporal value of `tuple<...>?`, each position (at any depth) a scalar with a temporal form, an enum, an optional of either, a struct such a nullable struct may hold, or a tuple of these (TYPE-14, TYPE-15) | hgraph's `TS<Optional<std::tuple<...>>>`, held and traced as a nullable struct is, published whole or null: a delta that reaches one, alone or inside another value, is reported (`tuple_delta`), but where core's `replay` yields a test's cells |
//! | A temporal value of `set<K>?`, `dict<K, V>?` or `list<V>?`, the list a growing one and the collection one with a temporal form (TYPE-9, TYPE-14, TIME-9) | `::hglrt::NullOr<S>`, S the collection's own form: a mark that a null is held beside the collection, whose parts stay endpoints; read, published and compared whole as the other nullables are; a cell of its trace is a `Cell<std::optional<C>>` |
//! | `row == null` of such an input in a hook (ERR-12) | `::hglrt::fn_holds_null(view)`, which asks the mark alone |
//! | A connection of the collection where its nullable is expected, and one refined to the collection (TYPE-14, ERR-12) | `::hglrt::as_nullable<S>(port)` and `::hglrt::field_port<1>(port)`, neither of them a node |
//! | A supported nullable connection, including `atomic<T?>`, compared with null in a graph (TYPE-9, TYPE-14, TYPE-15) | `::hglrt::CompareNull` publishes a Boolean on each input publication, and reads an input that loses its value as null (FN-11) |
//! | `==`, `!=` of two connections of one nullable type in a graph (OPS-2, TYPE-14, TYPE-15) | `::hglrt::CompareNullable` compares them whole on each publication of either, the lifted `eq_<T>` and `ne_<T>` (FN-6) |
//! | A connection refined to its payload in a graph (ERR-12) | `::hglrt::ProjectNullablePayload` reads the optional port and publishes its present value as the payload's form takes it, a tuple's position by position |
//! | `return value`, `out = value` (TIME-7) | `::hglrt::publish(view, value);`: "`return null` for an `i64?` result a null, as `return delta<i64?>()` does" |
//! | `delta_value(view)` (END-3, ERR-14) | `::hglrt::fn_delta_value(view)`, the optional that is `delta<T?>`, or `fn_delta_value_checked` where its place takes a `result` |
//! | A cell of a trace of it (TST-5) | a `std::optional<T>`: a nullable publishes whole, a published null among it; a cell written as its delta, the optional the delta holds |
//!
//! A nullable of a struct with an optional struct field or a list field (at
//! any depth, including behind an atomic field), a nullable of a tuple with
//! a collection or an atomic position, a nullable of a fixed list, a nullable
//! collection that is a part of another value, a nullable of any other type, and a
//! nullable where a connection is expected (FN-3), are not this family's,
//! and are reported. A `T?` of
//! a type that is no ordinary value marks a parameter that may be left
//! out (TYPE-14), and is the type under it (`Type::omission_removed`).

use hgl_analyser::hir::{Expr, LocalId, Publication};
use hgl_analyser::{NamedKind, Program, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::types::{fields_of, inherited};

use super::Emitter;
use super::activity::enumeration;
use super::composites::changes_whole;
use super::forms::Family;
use super::graphs::WIRING;
use super::keyed::{id, request_key};
use super::lists::fixed_list;
use super::names;
use super::natives::is_native_value;
use super::nodes::Role;
use super::reasons;
use super::statements::Scope;
use super::structs::{bundled, enumeration as structs_enumeration};
use crate::runtime;

/// The nullables' family.
pub(super) struct Nullables;

/// True where `ty` is a nullable this family writes: of a scalar that
/// has a temporal form (`scalars`), or of an enum, noted where it is
/// another module's. TYPE-14: "`T?` denotes an ordinary value that is
/// either a T or null".
pub(super) fn entry(ty: &Type) -> bool {
    let Type::Nullable(inner) = ty else {
        return false;
    };
    matches!(
        inner.as_ref(),
        Type::Scalar(scalar)
            if !matches!(scalar, Scalar::Timezone | Scalar::ZonedTime | Scalar::Any)
    ) || matches!(
        inner.as_ref(),
        Type::Named {
            kind: NamedKind::Enum | NamedKind::Native,
            ..
        } | Type::Delta(_)
            | Type::Error
            | Type::Result { .. }
    )
}

/// The collection's own schema, where `ty` is a nullable of a set, of a
/// dictionary or of a growing list that has a temporal form (TYPE-9, TYPE-14).
/// `None` for one that holds a window or an atomic, whose delta the
/// collection's C++ type does not give (TYPE-11, TYPE-16), or a plain abstract
/// struct (TIME-9a), and for a nullable of a fixed list.
pub(super) fn held_collection(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    let Type::Nullable(inner) = ty else {
        return None;
    };
    let collection = matches!(
        **inner,
        Type::Set(_) | Type::Dict { .. } | Type::List { .. }
    );
    if !collection || fixed_list(inner) || changes_whole(inner) || emitter.keeps_given(inner) {
        return None;
    }
    emitter.temporal_schema_of(inner)
}

/// The schema of the nullable of the collection whose schema is `held`.
fn null_or(held: &str) -> String {
    format!("::{}::NullOr<{held}>", runtime::NAMESPACE)
}

/// The C++ type of the payload of `ty`, where `ty` is a nullable this
/// family writes ([`entry`]): of a scalar that has a temporal form
/// (`scalars`), or of an enum, noted where it is another module's.
fn payload(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    let Type::Nullable(inner) = ty else {
        return None;
    };
    match &**inner {
        Type::Scalar(Scalar::Timezone | Scalar::ZonedTime | Scalar::Any) => None,
        // TYPE-13: a result and an error are ordinary atomic values.
        Type::Scalar(_) | Type::Delta(_) | Type::Error | Type::Result { .. } => {
            emitter.named_type(inner)
        }
        // TYPE-14, TYPE-15: a struct TYPE-9 holds as a bundle is an
        // ordinary value, held whole as one endpoint's optional.
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => {
            bundled(emitter.program, inner)?;
            nullable_struct_fields(emitter.program, inner).then_some(())?;
            emitter.named_type(inner)
        }
        // TYPE-14, TYPE-15: a tuple is held whole as one endpoint's
        // optional, as a struct is, its delta applied position by position.
        Type::Tuple(_) => {
            nullable_tuple_positions(emitter.program, inner).then_some(())?;
            emitter.named_type(inner)
        }
        _ => enumeration(emitter, inner),
    }
}

/// True where every field of the bundled struct `ty`, at any depth, is
/// supported inside a nullable struct (`TS<Optional<S>>`): scalars, enums,
/// optional scalars or enums, service IDs, request keys, nested structs,
/// and atomic structs. Optional
/// struct fields (which `structs::bundle_field` holds in a struct's bundle,
/// but whose nullable this family does not write yet, TYPE-14) and list fields
/// (at any depth, including behind an atomic field, because
/// `hglrt::detail::apply_part` does not apply `list_delta` to a held struct
/// value) are declined. Results are memoized by concrete struct type so shared
/// nested types are visited once per distinct type rather than once per field.
fn nullable_struct_fields(program: &Program, ty: &Type) -> bool {
    let mut expansions = 0;
    nullable_struct_fields_cached(program, ty, &mut Vec::new(), &mut expansions, None)
}

/// Counts each `fields_of` expansion in `expansions` and stops early once
/// `limit` is exceeded so unit tests can assert exact memoization without
/// running an exponential walk on regression.
fn nullable_struct_fields_cached(
    program: &Program,
    ty: &Type,
    checked: &mut Vec<(Type, bool)>,
    expansions: &mut usize,
    limit: Option<usize>,
) -> bool {
    if let Type::Named {
        module,
        declaration,
        ..
    } = ty
        && inherited(program, *module, *declaration)
    {
        return false;
    }
    if let Some((_, supported)) = checked.iter().find(|(known, _)| known == ty) {
        return *supported;
    }
    *expansions += 1;
    if limit.is_some_and(|max| *expansions > max) {
        return false;
    }
    // TYPE-16: the library applies a delta to a held struct as the delta of
    // its C++ type, which a struct given an atomic does not have.
    let supported = !changes_whole(ty)
        && fields_of(program, ty).is_some_and(|fields| {
            fields.iter().all(|(_, field)| {
                // CSVC-6, TYPE-9, TYPE-14: required service IDs and the
                // ordered key are fields of the held struct. The library
                // applies the key's delta position by position.
                id(program, field)
                    || request_key(program, field)
                    || nullable_struct_field(program, field, checked, expansions, limit)
            })
        });
    checked.push((ty.clone(), supported));
    supported
}

/// True where one field of a bundled struct is supported inside a nullable
/// struct (`TS<Optional<S>>`).
fn nullable_struct_field(
    program: &Program,
    ty: &Type,
    checked: &mut Vec<(Type, bool)>,
    expansions: &mut usize,
    limit: Option<usize>,
) -> bool {
    match ty {
        Type::Scalar(scalar) => !matches!(scalar, Scalar::Any),
        Type::Delta(_) => super::types::cpp_type(program, ty).is_some(),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => nullable_struct_fields_cached(program, ty, checked, expansions, limit),
        Type::Named { .. } => structs_enumeration(program, ty) || is_native_value(program, ty),
        Type::Nullable(inner) => {
            matches!(**inner, Type::Scalar(scalar) if !matches!(scalar, Scalar::Any))
                || matches!(**inner, Type::Delta(_))
                    && super::types::cpp_type(program, inner).is_some()
                || structs_enumeration(program, inner)
                || is_native_value(program, inner)
        }
        Type::Atomic(inner) => {
            matches!(
                **inner,
                Type::Named {
                    kind: NamedKind::Struct,
                    ..
                }
            ) && nullable_struct_fields_cached(program, inner, checked, expansions, limit)
        }
        _ => false,
    }
}

/// True where every position of the tuple `ty`, at any depth, is supported
/// inside a nullable tuple (`TS<Optional<std::tuple<...>>>`): a scalar other
/// than `timezone`, `zoned_time` and `any`, an enum, an optional of such a
/// scalar or of an enum, a struct with a native bundle (`structs::bundled`, at every depth)
/// whose fields a nullable struct may hold ([`nullable_struct_field`]), or a
/// nested tuple of such positions (including the empty tuple `tuple<>`,
/// TYPE-9, TYPE-14). A position that is a list, a set or a dictionary
/// (`hglrt::detail::apply_part` applies no collection delta to a held value),
/// or an atomic one (whose wrapper C++ erases, so that the library would
/// derive a struct's delta where TYPE-16 has the whole value), is declined.
fn nullable_tuple_positions(program: &Program, ty: &Type) -> bool {
    nullable_tuple_positions_cached(program, ty, &mut Vec::new(), &mut 0)
}

/// [`nullable_tuple_positions`], sharing the struct walk's memo and count
/// across every position.
fn nullable_tuple_positions_cached(
    program: &Program,
    ty: &Type,
    checked: &mut Vec<(Type, bool)>,
    expansions: &mut usize,
) -> bool {
    let Type::Tuple(positions) = ty else {
        return false;
    };
    positions.iter().all(|position| match position {
        Type::Tuple(_) => nullable_tuple_positions_cached(program, position, checked, expansions),
        Type::Scalar(Scalar::Timezone | Scalar::ZonedTime | Scalar::Any) | Type::Atomic(_) => false,
        // TYPE-14: the optional of such a scalar has no temporal form
        // either, in a tuple as alone.
        Type::Nullable(inner)
            if matches!(
                **inner,
                Type::Scalar(Scalar::Timezone | Scalar::ZonedTime | Scalar::Any)
            ) =>
        {
            false
        }
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => {
            bundled(program, position).is_some()
                && nullable_struct_field(program, position, checked, expansions, None)
        }
        _ => nullable_struct_field(program, position, checked, expansions, None),
    })
}

/// True where `given`, the type of a value published to an output of
/// `result` or written as a cell of a trace of it, is a delta of `result`
/// and `result` holds a nullable tuple, itself or at any depth: a tuple
/// position, a list element, a dictionary value or a struct field
/// ([`holds_nullable_tuple`]). The delta is the result's own (`delta<T>`),
/// or, for a nullable result, its payload's. A nullable tuple is held whole at
/// one endpoint, which keeps neither a position's validity nor the
/// positions a cycle changed (TYPE-9, TYPE-16, END-3), so only a whole
/// value or a null is published to it; a delta that reaches one inside
/// another value is reported with the rest, whether or not it changes it.
pub(super) fn tuple_delta(program: &Program, result: &Type, given: &Type) -> bool {
    if given == result {
        return false;
    }
    let payload = match result {
        Type::Nullable(inner) => Some(inner.as_ref()),
        _ => None,
    };
    if payload == Some(given) {
        return false;
    }
    let delta = matches!(given, Type::Delta(_))
        || *given == Type::delta(result.clone())
        || payload.is_some_and(|inner| *given == Type::delta(inner.clone()));
    delta && holds_nullable_tuple(program, result)
}

/// True where `ty` is a nullable non-empty tuple or holds one at any depth
/// ([`holds_part`]). `tuple<>?` is exempt because `delta<tuple<>>` is
/// `tuple<>` (TYPE-16), so `delta<tuple<>?>` publishes whole.
fn holds_nullable_tuple(program: &Program, ty: &Type) -> bool {
    holds_part(program, ty, &nullable_tuple, &mut Vec::new())
}

/// True where `wanted` holds of `ty` or of a part of it at any depth: a
/// tuple's positions, a list's elements, a dictionary's values, a
/// nullable's payload and a struct's fields. An atomic, which publishes
/// whole (TYPE-16), and a set, whose elements are whole, are not looked
/// into. `seen` holds each struct looked into, so each is looked into once.
pub(super) fn holds_part(
    program: &Program,
    ty: &Type,
    wanted: &dyn Fn(&Type) -> bool,
    seen: &mut Vec<Type>,
) -> bool {
    if wanted(ty) {
        return true;
    }
    let mut holds = |part: &Type| holds_part(program, part, wanted, seen);
    match ty {
        Type::Nullable(inner) => holds(inner),
        Type::Tuple(positions) => positions.iter().any(holds),
        Type::List { element, .. } => holds(element),
        Type::Dict { value, .. } => holds(value),
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => {
            if seen.contains(ty) {
                return false;
            }
            seen.push(ty.clone());
            fields_of(program, ty).is_some_and(|fields| {
                fields
                    .iter()
                    .any(|(_, field)| holds_part(program, field, wanted, seen))
            })
        }
        _ => false,
    }
}

/// TYPE-9, TYPE-16: reports, at `at`, a delta published to a value that
/// holds a nullable tuple ([`tuple_delta`]) by a declaration that writes its type, or by an
/// instance of a generic one, and gives whether it did. The library fails
/// on a delta that gives some positions alone
/// (`publisher<TS<Optional<T>>>::change`). Only an instance of core's
/// `replay` is not reported: it yields the cells a test gives, each a whole
/// value or a null, `cell` reporting any other.
pub(super) fn refuses_tuple_delta(
    emitter: &mut Emitter,
    result: &Type,
    given: &Type,
    at: Location,
) -> bool {
    let replay = emitter
        .temporal
        .as_ref()
        .is_some_and(|context| context.replay);
    let refused = !replay && tuple_delta(emitter.program, result, given);
    if refused {
        emitter.refuse(at, reasons::with(&reasons::NULLABLE_TUPLE_DELTA, &[result]));
    }
    refused
}

/// True where `result` holds a nullable tuple and a value of it is
/// published as a delta (`publication`, [`tuple_delta`] without the type
/// comparison): the analyser has decided which it is.
pub(super) fn published_tuple_delta(
    program: &Program,
    result: &Type,
    publication: Publication,
) -> bool {
    publication.is_delta() && holds_nullable_tuple(program, result)
}

/// [`refuses_tuple_delta`], where the value's `publication` says whether it
/// is a delta.
pub(super) fn refuses_published_delta(
    emitter: &mut Emitter,
    result: &Type,
    publication: Publication,
    at: Location,
) -> bool {
    let replay = emitter
        .temporal
        .as_ref()
        .is_some_and(|context| context.replay);
    let refused = !replay && published_tuple_delta(emitter.program, result, publication);
    if refused {
        emitter.refuse(at, reasons::with(&reasons::NULLABLE_TUPLE_DELTA, &[result]));
    }
    refused
}

/// True where `ty` is a nullable of a struct.
fn nullable_struct(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Nullable(inner) if matches!(inner.as_ref(), Type::Named { kind: NamedKind::Struct, .. })
    )
}

/// True where `ty` is a nullable of a non-empty tuple, whose delta is a
/// `tuple_delta` rather than the tuple itself (TYPE-16).
fn nullable_tuple(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Nullable(inner)
            if matches!(inner.as_ref(), Type::Tuple(positions) if !positions.is_empty())
    )
}

/// The parameter position where `value` names a nullable temporal input.
fn nullable_input(emitter: &Emitter, scope: &Scope, value: &Expr) -> Option<LocalId> {
    let local = value.local_read()?;
    if emitter.role(local) != Role::Input {
        return None;
    }
    let declared = &scope.body.locals[local];
    matches!(declared.ty, Type::Nullable(_)).then_some(local)
}

impl Family for Nullables {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        if let Some(held) = held_collection(emitter, ty) {
            return Some(null_or(&held));
        }
        payload(emitter, ty).map(|written| format!("::hgraph::TS<::hgraph::Optional<{written}>>"))
    }

    // END-3: "For a nullable scalar it is the optional that type gives
    // it, which holds the value published or the null"; ERR-14 has the
    // read take its form from its place. The library reads it
    // (`endpoint_read<TS<Optional<T>>>`).
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        if held_collection(emitter, ty).is_none() {
            payload(emitter, ty)?;
        }
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    // FN-3: a value or a null wired as a constant, one publication when the
    // graph starts. A null is a value, and so valid (TYPE-15).
    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        if let Some(held) = held_collection(emitter, ty) {
            let written = emitter.named_type(ty)?;
            return Some(format!(
                "::{}::constant<{written}, {}>({WIRING}, {value})",
                runtime::NAMESPACE,
                null_or(&held)
            ));
        }
        let written = payload(emitter, ty)?;
        Some(format!(
            "::{}::constant<::std::optional<{written}>, ::hgraph::TS<::hgraph::Optional<{written}>>>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TST-5: a cell is "written as a `return` is": a nullable publishes
    // whole, so its cell is the optional, a null that holds nothing. One
    // written as the delta it publishes, `delta<i64?>()`, is the optional
    // that delta holds (`nullable_delta`), a published null among them.
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> Option<String> {
        // TST-5, TYPE-16: a collection's delta is no collection, so a cell says
        // which of the two it is.
        if held_collection(emitter, ty).is_some() {
            let held = emitter.named_type(ty)?;
            let value = emitter.expression(scope, value);
            let testing = names::testing("");
            let testing = testing.trim_end_matches("::");
            return Some(if publication.is_delta() {
                format!("{testing}::Cell<{held}>{{::std::in_place_index<0>, {value}}}")
            } else {
                format!("{testing}::Cell<{held}>{{{testing}::Whole<{held}>{{{held}{{{value}}}}}}}")
            });
        }
        let written = payload(emitter, ty)?;
        // A null cell is the null it publishes, whatever the type the
        // trace gives its cells: the analyser records it as whole.
        let delta = publication.is_delta();
        let value = emitter.expression(scope, value);
        // A struct's or a non-empty tuple's delta is no optional of its
        // payload, so its cell is a `Cell<S?>` of the delta, or of the whole
        // value written (TST-5). For `tuple<>?`, `delta<tuple<>>` is `tuple<>`
        // (TYPE-16), so `publishes_whole` holds and `Cell<std::optional<std::tuple<>>>`
        // is the optional itself.
        if nullable_struct(ty) || nullable_tuple(ty) {
            let testing = names::testing("");
            let testing = testing.trim_end_matches("::");
            let held = format!("::std::optional<{written}>");
            return Some(if delta {
                format!("{testing}::Cell<{held}>{{{value}}}")
            } else {
                format!("{testing}::Cell<{held}>{{{testing}::Whole<{held}>{{{held}{{{value}}}}}}}")
            });
        }
        Some(if delta {
            format!("::std::optional<{written}>{{({value}).value}}")
        } else {
            format!("::std::optional<{written}>{{{value}}}")
        })
    }

    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        // ERR-12: "a binding a test has proved is not null is read as
        // its payload's type there": a nullable input so read is its
        // payload, which the test has proved is there.
        if value.local_read().is_some() {
            let local = nullable_input(emitter, scope, value)?;
            if !value.is_narrowed() {
                return None;
            }
            let view = scope.local(local);
            scope.read = true;
            scope.acted = true;
            return Some(format!(
                "::{}::nullable_payload({view})",
                runtime::NAMESPACE
            ));
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use hgl_analyser::{NamedKind, ParsedFile, Type, analyse};
    use hgl_diagnostics::{Diagnostics, render};
    use hgl_lexer::lex;
    use hgl_parser::{Entry, Limits, parse};
    use hgl_source::SourceMap;

    use super::nullable_struct_fields_cached;

    /// TYPE-14: one top-level nullable field check over a shared nested struct
    /// DAG expands each distinct struct at most once (9 expansions for
    /// `Level0`..`Level8`); a 10th expansion fails immediately (#1234).
    #[test]
    fn shared_nested_structs_expand_once_per_distinct_type() {
        let mut source = String::from("module m\nstruct Level0 {\n    v: i64\n    tag: i64?\n}\n");
        for level in 1..=8 {
            let prev = level - 1;
            source.push_str(&format!(
                "struct Level{level} {{\n    a: Level{prev}\n    b: Level{prev}\n    c: Level{prev}\n    d: Level{prev}\n    e: Level{prev}\n    f: Level{prev}\n}}\n"
            ));
        }

        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", &source).expect("add m.hgl");
        let mut diagnostics = Diagnostics::new();
        let tokens = lex(&sources, file, &mut diagnostics);
        let parsed = parse(
            &sources,
            file,
            &tokens,
            Entry::SourceFile,
            Limits::default(),
            &mut diagnostics,
        );
        let program = analyse(
            &[ParsedFile::new(file, &parsed).with_source(sources.file(file).clone())],
            &mut diagnostics,
        );
        assert!(
            !diagnostics.has_errors(),
            "{}",
            render::to_string(&sources, &diagnostics)
        );

        let (module_id, module) = program
            .modules
            .iter()
            .enumerate()
            .find(|(_, module)| module.path == "m")
            .expect("module m");
        let level8_id = module
            .declarations
            .iter()
            .position(|decl| decl.name == "Level8")
            .expect("struct Level8");
        let level8 = Type::Named {
            widths: None,
            module: module_id,
            declaration: level8_id,
            name: "Level8".to_string(),
            arguments: Vec::new(),
            kind: NamedKind::Struct,
        };

        let mut expansions = 0;
        let supported = nullable_struct_fields_cached(
            &program,
            &level8,
            &mut Vec::new(),
            &mut expansions,
            Some(9),
        );
        assert!(
            supported,
            "expected Level8 to be supported within 9 expansions (got {expansions})"
        );
        assert_eq!(expansions, 9);
    }
}
