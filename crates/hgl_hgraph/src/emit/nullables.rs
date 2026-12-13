//! The temporal form of a nullable scalar: the family of the dispatch
//! point (`forms`) that writes a temporal value of `i64?`, `datetime?`
//! and the other nullables of a scalar or an enum. Part of the
//! transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A temporal value of `T?`, T a scalar or an enum (TYPE-14) | hgraph's `TS<Optional<T>>`, whose published null is a value that holds nothing: valid and modified (TYPE-15: "A present null is ordinary data, distinct from an invalid temporal input or silence") |
//! | A read of its payload in a hook (TIME-1) | `::hglrt::nullable_value(view)`, a `std::optional<T>`, checked when it runs |
//! | A read of it where a test against null has proved it is not null (ERR-12) | `::hglrt::nullable_payload(view)`, the T |
//! | `value == null`, `value != null` of it (ERR-12) | whether that read holds nothing, or something |
//! | A temporal value of `S?`, S a bundled struct whose fields (at any depth) are scalars, enums, optional scalars or enums, nested structs or atomic structs (TYPE-14, TYPE-15) | hgraph's `TS<Optional<S>>`, one endpoint whose published null holds nothing; its delta is the whole struct told as the struct's delta with every field, and a delta published to it is applied to what it held; a cell of its trace is a `Cell<std::optional<S>>`, the optional written whole |
//! | A scalar connection compared with null in a graph (TYPE-14, TYPE-15) | `::hglrt::CompareNull` publishes a Boolean on each input publication |
//! | `==`, `!=` of two connections of one nullable type in a graph (OPS-2, TYPE-14, TYPE-15) | `::hglrt::CompareNullable` compares them whole on each publication of either, the lifted `eq_<T>` and `ne_<T>` (FN-6) |
//! | A connection refined to its payload in a graph (ERR-12) | `::hglrt::ProjectNullablePayload` reads the optional port and publishes its present value |
//! | `return value`, `out = value` (TIME-7) | `::hglrt::publish_nullable(view, value);`: "`return null` for an `i64?` result a null, as `return delta<i64?>()` does" |
//! | `delta_value(view)` (END-3, ERR-14) | `::hglrt::fn_delta_value(view)`, the optional that is `delta<T?>`, or `fn_delta_value_checked` where its place takes a `result` |
//! | A cell of a trace of it (TST-5) | a `std::optional<T>`: a nullable publishes whole, a published null among it; a cell written as its delta, the optional the delta holds |
//!
//! A nullable of a struct with an optional struct field or a list field (at
//! any depth, including behind an atomic field), a
//! refined read of one in a graph, a nullable of any other type, and a
//! nullable where a connection is expected (FN-3), are not this family's,
//! and are reported. A `T?` of
//! a type that is no ordinary value marks a parameter that may be left
//! out (TYPE-14), and is the type under it (`Type::omission_removed`).

use hgl_analyser::hir::{BinaryOperator, Expr, ExprKind, LocalId, Value};
use hgl_analyser::{NamedKind, Program, Scalar, Type};
use hgl_lower::types::fields_of;

use super::Emitter;
use super::activity::enumeration;
use super::forms::Family;
use super::graphs::WIRING;
use super::names;
use super::nodes::Role;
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
            kind: NamedKind::Enum,
            ..
        }
    )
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
        Type::Scalar(_) => emitter.named_type(inner),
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
        _ => enumeration(emitter, inner),
    }
}

/// True where every field of the bundled struct `ty`, at any depth, is
/// supported inside a nullable struct (`TS<Optional<S>>`): scalars, enums,
/// optional scalars or enums, nested structs, and atomic structs. Optional
/// struct fields (not yet admitted by `structs::bundle_field`) and list fields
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
    if let Some((_, supported)) = checked.iter().find(|(known, _)| known == ty) {
        return *supported;
    }
    *expansions += 1;
    if limit.is_some_and(|max| *expansions > max) {
        return false;
    }
    let supported = fields_of(program, ty).is_some_and(|fields| {
        fields
            .iter()
            .all(|(_, field)| nullable_struct_field(program, field, checked, expansions, limit))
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
        Type::Scalar(_) => true,
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => nullable_struct_fields_cached(program, ty, checked, expansions, limit),
        Type::Named { .. } => structs_enumeration(program, ty),
        Type::Nullable(inner) => {
            matches!(**inner, Type::Scalar(_)) || structs_enumeration(program, inner)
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

/// True where `ty` is a nullable of a struct.
fn nullable_struct(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Nullable(inner) if matches!(inner.as_ref(), Type::Named { kind: NamedKind::Struct, .. })
    )
}

/// The parameter position where `value` names a nullable temporal input.
fn nullable_input(emitter: &Emitter, scope: &Scope, value: &Expr) -> Option<LocalId> {
    let ExprKind::Local(local) = value.kind else {
        return None;
    };
    if emitter.role(local) != Role::Input {
        return None;
    }
    let declared = &scope.body.locals[local];
    matches!(declared.ty, Type::Nullable(_)).then_some(local)
}

/// The operand compared with null and whether the test is for equality.
fn null_test(value: &Expr) -> Option<(&Expr, bool)> {
    let ExprKind::Binary {
        operator: operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
        left,
        right,
    } = &value.kind
    else {
        return None;
    };
    let null = |side: &Expr| matches!(side.kind, ExprKind::Literal(Value::Null));
    let tested = match (null(left), null(right)) {
        (true, false) => right,
        (false, true) => left,
        _ => return None,
    };
    Some((tested, *operator == BinaryOperator::Equal))
}

impl Family for Nullables {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        payload(emitter, ty).map(|written| format!("::hgraph::TS<::hgraph::Optional<{written}>>"))
    }

    fn wiring(&self, emitter: &mut Emitter<'_>, scope: &mut Scope, value: &Expr) -> Option<String> {
        if let ExprKind::Local(local) = value.kind
            && emitter.role(local) == Role::Connection
        {
            let declared = &scope.body.locals[local];
            // ERR-12: a captured connection keeps its declared schema
            // on the port even where the analyser refines a read.
            // A refined struct is a bundle, which the projection does
            // not publish whole: it is not written.
            if let Type::Nullable(payload) = &declared.ty
                && **payload == value.ty
                && !nullable_struct(&declared.ty)
            {
                let input = self.schema(emitter, &declared.ty)?;
                let output = emitter.temporal_schema(&value.ty, value.at)?;
                let port = names::local(&scope.body.locals, local);
                scope.acted = true;
                return Some(format!(
                    "::hgraph::wire<::{}::ProjectNullablePayload<{input}, {output}>>({WIRING}, {port})",
                    runtime::NAMESPACE,
                ));
            }
        }
        if let Some((tested, equal)) = null_test(value) {
            let Type::Nullable(inner) = &tested.ty else {
                return None;
            };
            if !tested.is_connection() || !matches!(inner.as_ref(), Type::Scalar(_)) {
                return None;
            }
            let schema = self.schema(emitter, &tested.ty)?;
            let input = emitter.wiring_form(scope, tested);
            scope.acted = true;
            return Some(format!(
                "::hgraph::wire<::{}::CompareNull<{schema}, {equal}>>({WIRING}, {input})",
                runtime::NAMESPACE,
            ));
        }
        // OPS-2, TYPE-14 and TYPE-15: `==` and `!=` of two connections
        // of one nullable type compares them whole, the lifted `eq_<T>`
        // and `ne_<T>` (FN-6): equal where both hold nothing or both
        // hold equal values.
        let ExprKind::Binary {
            operator: operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
            left,
            right,
        } = &value.kind
        else {
            return None;
        };
        let Type::Nullable(inner) = &left.ty else {
            return None;
        };
        if left.ty != right.ty
            || !left.is_connection()
            || !right.is_connection()
            || !matches!(inner.as_ref(), Type::Scalar(_))
        {
            return None;
        }
        let schema = self.schema(emitter, &left.ty)?;
        let equal = *operator == BinaryOperator::Equal;
        let left = emitter.wiring_form(scope, left);
        let right = emitter.wiring_form(scope, right);
        scope.acted = true;
        Some(format!(
            "::hgraph::wire<::{}::CompareNullable<{schema}, {equal}>>({WIRING}, {left}, {right})",
            runtime::NAMESPACE,
        ))
    }

    // TIME-1: "A payload read requires admission/readability", checked
    // again when it runs; the payload of a nullable is the optional,
    // which holds nothing for a published null.
    fn read(&self, emitter: &mut Emitter<'_>, ty: &Type, view: &str) -> Option<String> {
        payload(emitter, ty)?;
        Some(format!("::{}::nullable_value({view})", runtime::NAMESPACE))
    }

    // TIME-7: "a value that is a T is published whole ... `return null`
    // for an `i64?` result a null, as `return delta<i64?>()` does": a
    // nullable's delta is the optional of what was published.
    fn publish(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        value: &str,
    ) -> Option<String> {
        payload(emitter, ty)?;
        Some(format!(
            "::{}::publish_nullable({view}, {value});",
            runtime::NAMESPACE
        ))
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
    ) -> Option<String> {
        let written = payload(emitter, ty)?;
        // A null cell is the null it publishes, whatever the type the
        // trace gives its cells.
        let delta = matches!(value.ty, Type::Delta(_))
            && !matches!(value.kind, ExprKind::Literal(Value::Null));
        let value = emitter.expression(scope, value);
        // A struct's delta is no optional of the struct, so its cell is a
        // `Cell<S?>` of the delta, or of the whole value written (TST-5).
        if nullable_struct(ty) {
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
        match &value.kind {
            // ERR-12: "a binding a test has proved is not null is read as
            // its payload's type there": a nullable input so read is its
            // payload, which the test has proved is there.
            ExprKind::Local(_) => {
                let local = nullable_input(emitter, scope, value)?;
                if matches!(value.ty, Type::Nullable(_)) {
                    return None;
                }
                let view = names::local(&scope.body.locals, local);
                scope.read = true;
                scope.acted = true;
                Some(format!(
                    "::{}::nullable_payload({view})",
                    runtime::NAMESPACE
                ))
            }
            // ERR-12: a test of a nullable input against `null` reads its
            // payload, and asks whether it holds a value.
            ExprKind::Binary { .. } => {
                let (tested, equal) = null_test(value)?;
                let local = nullable_input(emitter, scope, tested)?;
                let declared = &scope.body.locals[local];
                scope.read = true;
                scope.acted = true;
                let read = emitter
                    .reader_value(scope, local, &declared.ty, tested.at)
                    .unwrap_or_else(|| {
                        let view = names::local(&scope.body.locals, local);
                        format!("::{}::nullable_value({view})", runtime::NAMESPACE)
                    });
                Some(if equal {
                    format!("(!{read}.has_value())")
                } else {
                    format!("{read}.has_value()")
                })
            }
            _ => None,
        }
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
            &[ParsedFile::new(file, parsed.syntax()).with_source(sources.file(file).clone())],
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
