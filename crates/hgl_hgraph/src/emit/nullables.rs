//! The temporal form of a nullable: the family of the dispatch point
//! (`forms`) that writes a temporal value of `i64?`, `datetime?` and the
//! other nullables of a scalar, an enum, a result or an error, and of a
//! struct, tuple or collection. Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A temporal value of `T?`, T a scalar, an enum, a `result` or an `error` (TYPE-13, TYPE-14) | hgraph's `TS<Optional<T>>`, whose published null is a value that holds nothing: valid and modified (TYPE-15: "A present null is ordinary data, distinct from an invalid temporal input or silence") |
//! | A temporal value of `V?`, V a struct, tuple or collection (TYPE-9, TIME-9) | `::hglrt::null_or<S>`, S the form of V, with a mark beside it that is valid while a null is held: each field or position is a child of its own, a delta publishes the children it names, and a published null invalidates them. Of an abstract struct S has the fields it declares, and a graph keeps the struct given (TIME-9a, `given`) |
//! | A read of its payload in a hook (TIME-1) | `::hglrt::checked_whole(view)`, a `std::optional<T>`, checked when it runs |
//! | A read of it where a test against null has proved it is not null (ERR-12) | `::hglrt::nullable_payload(view)`, the T |
//! | `value == null`, `value != null` of it (ERR-12) | whether that read holds nothing, or something; of a `V?` with parts, `::hglrt::fn_is_null(view)`, which asks the mark alone |
//! | `quote.bid`, `row[1]` of one read in a hook (TIME-9) | the child's own read, `::hglrt::child<0>(::hglrt::non_null_view(quote))`, which a held null fails with `value.null` |
//! | `valid(quote.bid)` and the other endpoint operations on such a child (END-8) | the library's native given `::hglrt::child<0>(::hglrt::held_view(quote))`: a null leaves it invalid |
//! | `quote.bid`, `row[1:]` of one in a graph, and a connection a null test proved (ERR-12) | `::hglrt::held_port(port)`, a selection of V that makes no node, and its children |
//! | A supported nullable connection, including `atomic<T?>`, compared with null in a graph (TYPE-9, TYPE-14, TYPE-15) | `::hglrt::CompareNull` publishes a Boolean on each input publication, and reads an input that loses its value as null (FN-11) |
//! | `==`, `!=` of two connections of one nullable type in a graph (OPS-2, TYPE-14, TYPE-15) | `::hglrt::CompareNullable` compares them whole on each publication of either, the lifted `eq_<T>` and `ne_<T>` (FN-6) |
//! | A connection of a scalar's nullable refined to its payload in a graph (ERR-12) | `::hglrt::ProjectNullablePayload` reads the optional port and publishes its present value |
//! | `return value`, `out = value` (TIME-7) | `::hglrt::publish(view, value);`: "`return null` for an `i64?` result a null, as `return delta<i64?>()` does" |
//! | `out.bid = value` of a `V?` result | the child's publication, and `::hglrt::settle_null(view);`, which takes the null mark off once V has a value |
//! | `delta_value(view)` (END-3, ERR-14) | `::hglrt::fn_delta_value(view)`, the optional that is `delta<T?>`, or `fn_delta_value_checked` where its place takes a `result` |
//! | A cell of a trace of it (TST-5) | a `std::optional<T>`: a nullable publishes whole, a published null among it; a cell written as its delta, the optional the delta holds. Of a `V?` with parts, a `Cell<std::optional<V>>` of the delta or of the whole |
//!
//! A nullable of a struct with an optional struct field or a plain list field
//! (at any depth, including inside an atomic struct field), a nullable of a
//! tuple with a collection or an atomic position, a nullable
//! collection that is a part of another value, a nullable of any other type, and a
//! nullable where a connection is expected (FN-3), are not this family's,
//! and are reported. A `T?` of
//! a type that is no ordinary value marks a parameter that may be left
//! out (TYPE-14), and is the type under it (`Type::omission_removed`).

use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, LocalId, Publication};
use hgl_analyser::{NamedKind, Program, Scalar, Type};
use hgl_lower::endpoints::{bound_local, path};
use hgl_lower::types::{fields_of, has_members, inherited};

use super::Emitter;
use super::activity::enumeration;
use super::composites::changes_whole;
use super::endpoints::{checked_reader, declared_child};
use super::forms::Family;
use super::graphs::WIRING;
use super::keyed::{id, request_key};
use super::names;
use super::natives::is_native_value;
use super::nodes::{Kind, OUT, Role};
use super::reasons;
use super::statements::Scope;
use super::structs::{bundled, endpoint_type, enumeration as structs_enumeration, plain_form};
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

/// The C++ type of the payload of `ty`, where `ty` is a nullable this
/// family writes: of a scalar that has a temporal form (`scalars`), or of an
/// enum ([`entry`]), noted where it is another module's, or of a struct, tuple or
/// collection ([`with_parts`]).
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
        _ if has_members(inner) => {
            with_parts(emitter, ty).then_some(())?;
            emitter.named_type(inner)
        }
        _ => enumeration(emitter, inner),
    }
}

/// True where `ty` is a nullable of a composite whose form this family
/// writes, `null_or` of V's own (TYPE-9): a struct that hgraph holds as a
/// bundle, a plain abstract struct, a tuple with supported positions, or a collection whose C++
/// payload determines its delta (TYPE-11, TYPE-16, TIME-9a).
pub(super) fn with_parts(emitter: &Emitter, ty: &Type) -> bool {
    let Type::Nullable(inner) = ty else {
        return false;
    };
    match &**inner {
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => {
            // TIME-9a.3: that of an abstract struct has the fields it declares.
            plain_form(emitter.program, inner)
                || bundled(emitter.program, inner).is_some()
                    && nullable_struct_fields(emitter.program, inner)
        }
        Type::Tuple(_) => nullable_tuple_positions(emitter.program, inner),
        Type::List { .. } | Type::Dict { .. } | Type::Set(_) => {
            !changes_whole(inner) && !emitter.keeps_given(inner)
        }
        _ => false,
    }
}

/// True where `ty` holds a nullable with children ([`with_parts`]) at any
/// depth, itself among them ([`holds_part`]).
pub(super) fn holds_with_parts(program: &Program, ty: &Type) -> bool {
    holds_part(
        program,
        ty,
        &|part| matches!(part, Type::Nullable(inner) if has_members(inner)),
        &mut Vec::new(),
    )
}

/// True where every field of the bundled struct `ty`, at any depth, is
/// supported inside a nullable struct: scalars, enums,
/// optional scalars or enums, service IDs, request keys, nested structs,
/// atomic structs, and atomic lists. Optional
/// struct fields (which `structs::bundle_field` holds in a struct's bundle,
/// but whose nullable this family does not write yet, TYPE-14) and plain list
/// fields (at any depth, including inside an atomic struct field) are declined.
/// Results are memoized by concrete struct type so shared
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
    // TYPE-9, TYPE-14, TYPE-16: traces of a nullable generic struct applied to
    // an atomic carry its exact delta type (`tests::held_and_delta`).
    let supported = fields_of(program, ty).is_some_and(|fields| {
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
/// struct.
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
        Type::Atomic(inner) => match &**inner {
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => nullable_struct_fields_cached(program, inner, checked, expansions, limit),
            // TYPE-9, TYPE-14: an atomic list is one whole-value endpoint
            // (`TS<L>`), unlike a plain list or a struct holding one.
            Type::List { .. } => super::types::cpp_type(program, inner).is_some(),
            _ => false,
        },
        _ => false,
    }
}

/// True where every position of the tuple `ty`, at any depth, is supported
/// inside a nullable tuple: a scalar other
/// than `timezone`, `zoned_time` and `any`, an enum, an optional of such a
/// scalar or of an enum, a struct with a native bundle (`structs::bundled`, at every depth)
/// whose fields a nullable struct may hold ([`nullable_struct_field`]), or a
/// nested tuple of such positions (including the empty tuple `tuple<>`,
/// TYPE-9, TYPE-14). A position that is a list, a set or a dictionary,
/// or an atomic one (whose wrapper C++ erases, so that a trace would derive a
/// struct's delta where TYPE-16 has the whole value), is declined.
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
        let Type::Nullable(inner) = ty else {
            return None;
        };
        if has_members(inner) {
            with_parts(emitter, ty).then_some(())?;
            let held = emitter.temporal_schema_of(inner)?;
            return Some(format!("::{}::null_or<{held}>", runtime::NAMESPACE));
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
        payload(emitter, ty)?;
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
        let written = payload(emitter, ty)?;
        let schema = self.schema(emitter, ty)?;
        // TIME-9a.1: the connection has the struct of the value, and a null has none.
        if emitter.keeps_given(ty) {
            return emitter
                .composite_constant(ty, &format!("::std::optional<{written}>{{{value}}}"));
        }
        Some(format!(
            "::{}::constant<::std::optional<{written}>, {schema}>({WIRING}, {value})",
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
        let written = payload(emitter, ty)?;
        // A null cell is the null it publishes, whatever the type the
        // trace gives its cells: the analyser records it as whole.
        let delta = publication.is_delta();
        let at = value.at;
        let value = emitter.expression(scope, value);
        // A collection's, struct's or non-empty tuple's delta is no optional of its
        // payload, so its cell is a `Cell<S?>` of the delta, or of the whole
        // value written (TST-5). For `tuple<>?`, `delta<tuple<>>` is `tuple<>`
        // (TYPE-16), so `publishes_whole` holds and `Cell<std::optional<std::tuple<>>>`
        // is the optional itself.
        if matches!(ty, Type::Nullable(inner)
            if has_members(inner) && !matches!(&**inner, Type::Tuple(positions) if positions.is_empty()))
        {
            let testing = names::testing("");
            let testing = testing.trim_end_matches("::");
            let held = format!("::std::optional<{written}>");
            let types = emitter.held_and_delta(ty, held.clone(), at)?;
            return Some(if delta {
                format!("{testing}::Cell<{types}>{{{value}}}")
            } else {
                format!("{testing}::Cell<{types}>{{{testing}::Whole<{held}>{{{held}{{{value}}}}}}}")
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
        if !matches!(emitter.kind(), Some(Kind::Hook(_) | Kind::Lifted)) {
            return None;
        }
        match &value.kind {
            // TIME-9: a child of V, read as its own form reads it.
            ExprKind::Field { .. } | ExprKind::Index { .. } if through_nullable(value) => {
                let declared = declared_child(emitter, scope, value)?;
                let root = value.place_root().local_read()?;
                if emitter.role(root) == Role::Out {
                    return Some(emitter.missing_reason(value.at, &reasons::OUT_PART_READ));
                }
                let view = emitter.read_endpoint_view(scope, value)?;
                scope.read = true;
                scope.acted = true;
                // TIME-9: an optional child that is not valid is null. Any other
                // is read as its form is.
                let native = checked_reader(emitter, scope, value, true, false);
                if native != "checked_whole" {
                    return Some(format!("::{}::{native}({view})", runtime::NAMESPACE));
                }
                Some(emitter.temporal_read(&declared, &view, value.at))
            }
            ExprKind::Endpoint {
                operation: EndpointOperation::AllValid,
                inputs: Some(inputs),
            } => {
                let &[local] = inputs.as_slice() else {
                    return None;
                };
                let ty = endpoint_type(emitter, &scope.body.locals, local)?;
                with_parts(emitter, &ty).then_some(())?;
                let view = emitter.view(&scope.body.locals, local)?;
                Some(format!("::{}::fn_all_valid({view})", runtime::NAMESPACE))
            }
            _ => None,
        }
    }
}

/// True where `value` is a child of an input or of `out`, on the way to which
/// stands a nullable with children (TIME-9). One of a bound endpoint is the
/// endpoints' family's.
fn through_nullable(value: &Expr) -> bool {
    bound_local(value).is_none() && path(value).is_some_and(|path| path.through_nullable())
}

impl Emitter<'_> {
    /// ERR-12, TIME-9: whether `tested` is a held null, where it is an endpoint
    /// whose nullable has children: in a hook an input, `out` or a child of an
    /// input, and in a value helper too a binding of one (ERR-14, FN-14). The
    /// null mark says so, whatever parts of V have a value. `None` for any other
    /// value, whose own read is tested.
    pub(super) fn null_mark(&mut self, scope: &mut Scope, tested: &Expr) -> Option<String> {
        let (child, admitted) = match &tested.kind {
            ExprKind::CheckedChild {
                read,
                result: false,
                admitted,
            } => (&**read, *admitted),
            _ => (tested, true),
        };
        // FN-14: a value helper asks the endpoint its caller bound.
        let bound = bound_local(child).is_some();
        if !bound && !matches!(self.kind(), Some(Kind::Hook(_) | Kind::Lifted)) {
            return None;
        }
        let view = if let Some(view) = self.shown_view(scope, child) {
            // TIME-9a.3: what a loop binds is the child itself.
            if !with_parts(self, child.ty.omission_removed()) {
                return None;
            }
            view
        } else if let Some(local) = child.local_read() {
            if !with_parts(self, scope.body.locals[local].ty.omission_removed()) {
                return None;
            }
            match self.role(local) {
                Role::Input if self.input_reader(local).is_none() => scope.local(local),
                // TIME-7: the parts written so far are in the output itself.
                Role::Out => OUT.to_string(),
                _ => return None,
            }
        } else {
            let declared = declared_child(self, scope, child)?;
            let of_input = |root| self.role(root) == Role::Input;
            if !with_parts(self, &declared)
                || !(bound || child.place_root().local_read().is_some_and(of_input))
            {
                return None;
            }
            self.read_endpoint_view(scope, child)?
        };
        scope.read = true;
        scope.acted = true;
        // TIME-9: an optional child that its parent's `all_valid` admits is null
        // while it is not valid.
        let read_as = if admitted && child.local_read().is_none() {
            "<::hglrt::read_as::admitted_value>"
        } else {
            ""
        };
        let at = self.source_location(tested.at);
        Some(format!(
            "::{}::fn_is_null{read_as}({view}, {at})",
            runtime::NAMESPACE
        ))
    }
}

#[cfg(test)]
mod tests {
    use hgl_analyser::{NamedKind, ParsedFile, Type, analyse};
    use hgl_diagnostics::{Diagnostics, render};
    use hgl_parser::{Entry, Limits, parse_file};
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
        let parsed = parse_file(
            &sources,
            file,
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
