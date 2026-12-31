//! Lower the properties of a delta for both member reads and construction
//! (TYPE-16c,d). Slots follow the analyser's member and parameter indices.

use hgl_analyser::hir::{Expr, ExprKind, Value};
use hgl_analyser::{Program, Scalar, Type};

use super::{fields_of, property_type};

/// Which HGL property a delta slot names (TYPE-16c,i).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaProperty<'p> {
    /// A set's additions.
    Added,
    /// Changes by key or position.
    Updated,
    /// Removed keys, elements or positions.
    Removed,
    /// A list's new size or reduction.
    SizeModified,
    /// A nullable or atomic-nullable publication.
    Value,
    /// An update to a struct field, even one named `removed`.
    Field(&'p str),
    /// The names of lost fields, available only without a field named `removed`.
    RemovedFields,
}

/// What a property left out of a constructor holds (TYPE-16d).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaOmission {
    /// An empty collection.
    Empty,
    /// Null, including a published null for `value` (TYPE-16g).
    Null,
    /// A tuple with null in every position.
    NullPositions,
}

/// A property read or supplied at its index in [`delta_properties`].
#[derive(Debug, PartialEq, Eq)]
pub struct DeltaSlot<'p> {
    /// The property's meaning.
    pub property: DeltaProperty<'p>,
    /// Its type after substitution.
    pub ty: Type,
    /// Its value when no argument names this slot.
    pub omitted: DeltaOmission,
}

/// The properties of `delta<of>` in analyser order, for an analysed
/// operand whose delta is a type of its own (TYPE-16c,d,i).
pub fn delta_properties<'p>(program: &'p Program, of: &Type) -> Option<Vec<DeltaSlot<'p>>> {
    use DeltaOmission::{Empty, Null, NullPositions};
    use DeltaProperty::{Added, Field, Removed, RemovedFields, SizeModified, Updated, Value};

    let slot = |property, ty, omitted| DeltaSlot {
        property,
        ty,
        omitted,
    };
    let position = || Box::new(Type::Scalar(Scalar::I64));
    let updates = |key, element: &Type| {
        let ty = Type::Dict {
            key,
            value: Box::new(Type::delta(element.clone())),
        };
        slot(Updated, ty, Empty)
    };
    Some(match of {
        Type::Set(_) => vec![
            slot(Added, of.clone(), Empty),
            slot(Removed, of.clone(), Empty),
        ],
        Type::Dict { key, value } => vec![
            updates(key.clone(), value),
            slot(Removed, Type::Set(key.clone()), Empty),
        ],
        Type::List { element, .. } => vec![
            updates(position(), element),
            slot(Removed, Type::Set(position()), Empty),
            slot(SizeModified, Type::Nullable(position()), Null),
        ],
        Type::Tuple(positions) if !positions.is_empty() => vec![
            slot(Updated, Type::updated_positions(positions), NullPositions),
            slot(Removed, Type::Set(position()), Empty),
        ],
        Type::Nullable(inner) => vec![slot(Value, property_type(program, inner), Null)],
        Type::Atomic(inner) if matches!(**inner, Type::Nullable(_)) => {
            vec![slot(Value, (**inner).clone(), Null)]
        }
        _ => {
            let mut slots: Vec<_> = fields_of(program, of)?
                .into_iter()
                .map(|(field, ty)| slot(Field(&field.name), property_type(program, &ty), Null))
                .collect();
            // TYPE-16i: a field of this name keeps it in reads and constructors.
            if !slots.iter().any(|s| s.property == Field("removed")) {
                let names = Type::Set(Box::new(Type::Scalar(Scalar::Str)));
                slots.push(slot(RemovedFields, names, Empty));
            }
            slots
        }
    })
}

/// How a nullable delta's `value` is supplied (TYPE-16d,g). An explicit
/// null is a written argument even though omission also publishes null.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeltaValue {
    /// No argument.
    Omitted,
    /// A literal null.
    Null,
    /// An expression which may publish null.
    Nullable,
    /// A non-null value.
    Present,
}

impl DeltaValue {
    /// Classify the written expression without evaluating it (EXPR-2).
    pub fn of(value: Option<&Expr>) -> Self {
        match value {
            None => Self::Omitted,
            Some(expr) if matches!(expr.kind, ExprKind::Literal(Value::Null)) => Self::Null,
            Some(expr) if super::is_nullable(&expr.ty) => Self::Nullable,
            Some(_) => Self::Present,
        }
    }
}

#[cfg(test)]
mod tests {
    use hgl_analyser::hir::Stmt;

    use super::DeltaOmission::{Empty, Null, NullPositions};
    use super::DeltaProperty::{
        Added, Field, Removed, RemovedFields, SizeModified, Updated, Value,
    };
    use super::{
        DeltaOmission, DeltaProperty, DeltaValue, Expr, ExprKind, Program, Type, delta_properties,
    };
    use crate::tests::{body, program};

    fn returned<'p>(program: &'p Program, name: &str) -> &'p Expr {
        let Some(Stmt::Return {
            value: Some(expr), ..
        }) = body(program, "m", name).statements.last()
        else {
            panic!("expected a return from {name}");
        };
        expr
    }

    // Compare each slot to an actual analysed read, including its HIR
    // index and substituted type. The fixture's result type checks the latter.
    fn check(program: &Program, reads: &[(&str, DeltaProperty<'_>, DeltaOmission)]) {
        for (index, &(name, property, omitted)) in reads.iter().enumerate() {
            let expr = returned(program, name);
            let ExprKind::Field { base, member } = &expr.kind else {
                panic!("expected a property read in {name}");
            };
            let Type::Delta(of) = &base.ty else {
                panic!("expected a delta in {name}");
            };
            let slots = delta_properties(program, of).unwrap();
            assert_eq!(slots.len(), reads.len(), "{name}");
            assert_eq!(*member, index, "{name}");
            let slot = &slots[index];
            assert_eq!(slot.property, property, "{name}");
            assert_eq!(slot.ty, expr.ty, "{name}");
            assert_eq!(slot.omitted, omitted, "{name}");
        }
    }

    /// TYPE-16c,d,e: collection keys, position deltas and a nullable size.
    #[test]
    fn collections_and_tuple() {
        let p = program(&[(
            "m.hgl",
            r#"module m
const fn added(d: delta<set<str>>) -> set<str> => d.added
const fn lost(d: delta<set<str>>) -> set<str> => d.removed
const fn changed(d: delta<dict<str, list<i64>>>) -> dict<str, delta<list<i64>>> => d.updated
const fn lost_keys(d: delta<dict<str, list<i64>>>) -> set<str> => d.removed
const fn items(d: delta<list<atomic<list<i64>>, 3>>) -> dict<i64, list<i64>> => d.updated
const fn positions(d: delta<list<atomic<list<i64>>, 3>>) -> set<i64> => d.removed
const fn size(d: delta<list<atomic<list<i64>>, 3>>) -> i64? => d.size_modified
const fn pair(d: delta<tuple<i64, str?>>) -> tuple<i64?, delta<str?>?> => d.updated
const fn gone(d: delta<tuple<i64, str?>>) -> set<i64> => d.removed
"#,
        )]);
        check(&p, &[("added", Added, Empty), ("lost", Removed, Empty)]);
        check(
            &p,
            &[("changed", Updated, Empty), ("lost_keys", Removed, Empty)],
        );
        check(
            &p,
            &[
                ("items", Updated, Empty),
                ("positions", Removed, Empty),
                ("size", SizeModified, Null),
            ],
        );
        check(
            &p,
            &[("pair", Updated, NullPositions), ("gone", Removed, Empty)],
        );
        // TYPE-16a: the empty tuple is its own delta.
        assert!(delta_properties(&p, &Type::Tuple(Vec::new())).is_none());
    }

    /// TYPE-4, TYPE-9, TYPE-16c,d,i: substitute before taking a field's
    /// delta. A field called removed owns that name and has no extra slot.
    #[test]
    fn struct_fields_and_removals() {
        let p = program(&[(
            "m.hgl",
            r#"module m
struct Row<T> {
    whole: atomic<T>
    maybe: T?
}
struct Named {
    removed: i64
    other: str
}
const fn whole(d: delta<Row<list<i64>>>) -> list<i64>? => d.whole
const fn maybe(d: delta<Row<list<i64>>>) -> delta<list<i64>?>? => d.maybe
const fn names(d: delta<Row<list<i64>>>) -> set<str> => d.removed
const fn field(d: delta<Named>) -> i64? => d.removed
const fn other(d: delta<Named>) -> str? => d.other
const fn make() -> delta<Named> => delta<Named>(other: "a", removed: 7)
"#,
        )]);
        check(
            &p,
            &[
                ("whole", Field("whole"), Null),
                ("maybe", Field("maybe"), Null),
                ("names", RemovedFields, Empty),
            ],
        );
        check(
            &p,
            &[
                ("field", Field("removed"), Null),
                ("other", Field("other"), Null),
            ],
        );
        // EXPR-2: written order differs from slot order.
        let ExprKind::Delta { arguments } = &returned(&p, "make").kind else {
            panic!("expected a constructor");
        };
        assert_eq!(
            arguments.iter().map(|a| a.parameter).collect::<Vec<_>>(),
            [Some(1), Some(0)]
        );
    }

    /// TYPE-14, TYPE-16a,c: the `?` of an optional field that is no ordinary
    /// value, by the fields of a struct in it, is no part of its delta.
    #[test]
    fn optional_connection_fields() {
        let p = program(&[(
            "m.hgl",
            r#"module m
struct Live { w: rolling_window<i64, 2> }
struct Held {
    xs: list<Live>?
    plain: list<i64>?
}
const fn xs(d: delta<Held>) -> delta<list<Live>>? => d.xs
const fn plain(d: delta<Held>) -> delta<list<i64>?>? => d.plain
const fn names(d: delta<Held>) -> set<str> => d.removed
"#,
        )]);
        check(
            &p,
            &[
                ("xs", Field("xs"), Null),
                ("plain", Field("plain"), Null),
                ("names", RemovedFields, Empty),
            ],
        );
    }

    /// TYPE-16c,d,g: a nullable publishes a delta, an atomic nullable
    /// publishes whole. Only a written value has an expression to evaluate.
    #[test]
    fn nullable_values_and_omission() {
        let p = program(&[(
            "m.hgl",
            r#"module m
const fn changes(d: delta<list<i64>?>) -> delta<list<i64>>? => d.value
const fn whole(d: delta<atomic<list<i64>?>>) -> list<i64>? => d.value
const fn omitted() -> delta<i64?> => delta<i64?>()
const fn explicit() -> delta<i64?> => delta<i64?>(value: null)
const fn optional(x: i64?) -> delta<i64?> => delta<i64?>(value: x)
const fn present() -> delta<i64?> => delta<i64?>(value: 7)
"#,
        )]);
        check(&p, &[("changes", Value, Null)]);
        check(&p, &[("whole", Value, Null)]);
        for (name, expected) in [
            ("omitted", DeltaValue::Omitted),
            ("explicit", DeltaValue::Null),
            ("optional", DeltaValue::Nullable),
            ("present", DeltaValue::Present),
        ] {
            let ExprKind::Delta { arguments } = &returned(&p, name).kind else {
                panic!("expected a constructor in {name}");
            };
            assert_eq!(
                DeltaValue::of(arguments.first().map(|a| &a.value)),
                expected,
                "{name}"
            );
        }
    }
}
