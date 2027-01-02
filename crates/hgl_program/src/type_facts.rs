//! Facts of a type or a constant that the model asks of itself: whether
//! two constants are one, a constant's key and spelling, a type's identity
//! and spelling, and whether either names a generic parameter. Layer 3
//! (the model) of `docs/architecture/analyser-layers.md`, beside `types`,
//! so that `types`, `hir` and `canonical` call no pass (hgl-compiler#2016,
//! stage 3 of #1951). `constant` re-exports `instant`, `temporal_type`
//! and `type_has_instance_query`, and `declared` re-exports `mentions`,
//! `names_one_of` and `names_parameter`, for the callers that still name
//! them there (hgl-compiler#2017, stage 4 of #1951). Everything
//! else, `constant_spelling` and the `ConstantValue` and `Type` methods
//! among it, is reached here.

use std::cell::RefCell;

use hgl_diagnostics::Location;

use crate::Program;
use crate::hir::{CalendarDate, ClockTime, Expr, ExprKind, Temporal, Tenor};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, EntryOrigin, EnumOf, NamedKind, Scalar,
    ScalarProperty, StructType, Type, TypeAlias,
};

// ---- Temporal values ----

/// The type of a temporal value, which goes by the parts it has (the
/// table of `hir::Temporal`).
pub fn temporal_type(parts: &Temporal) -> Scalar {
    let zone = parts.zone.is_some();
    match (parts.date, parts.time, parts.offset) {
        (Some(_), None, _) => Scalar::Date,
        // LEX-11: "with a zone, with an offset or without one".
        (Some(_), Some(_), _) if zone => Scalar::ZonedDatetime,
        (Some(_), Some(_), None) => Scalar::CivilDatetime,
        (Some(_), Some(_), Some(_)) => Scalar::Datetime,
        (None, Some(_), _) if zone => Scalar::ZonedTime,
        (None, Some(_), _) => Scalar::Time,
        (None, None, _) => Scalar::Timezone,
    }
}

/// True where `text` is the literal of a `zoned_datetime` with no offset
/// ([`Temporal::leaves_out_offset`]).
pub fn leaves_out_offset(text: &str) -> bool {
    hgl_lexer::literal::decode_temporal(text).is_ok_and(|literal| {
        literal.date.is_some() && literal.offset.is_none() && literal.zone.is_some()
    })
}

// ---- Plain types ----

impl Type {
    /// TYPE-8, TYPE-14: a required or optional box.
    pub fn is_any_box(&self) -> bool {
        matches!(self, Type::Scalar(crate::Scalar::Any))
            || matches!(self, Type::Nullable(inner) if **inner == Type::Scalar(crate::Scalar::Any))
    }
}

/// True for a scalar type but `any`, and for an enum: a type whose name
/// alone says what a generic value parameter is a value of (GEN-7c).
pub fn plain_value_type(ty: &Type) -> bool {
    match ty {
        // A boxed any keeps its payload's type (TYPE-8).
        Type::Scalar(scalar) => *scalar != crate::Scalar::Any,
        Type::Named {
            kind: NamedKind::Enum,
            arguments,
            ..
        } => arguments.is_empty(),
        _ => false,
    }
}

// ---- The value a connection holds ----

/// A struct's declaration: its module and its place there.
pub type StructId = (usize, usize);

/// The declaration of the struct `ty` is.
pub fn declared_struct<'p>(program: &'p Program, ty: &Type) -> Option<(StructId, &'p StructType)> {
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        return None;
    };
    let id = (*module, *declaration);
    Some((id, structure(program, id)?))
}

/// The struct declared at `id`.
pub fn structure(program: &Program, (module, declaration): StructId) -> Option<&StructType> {
    match program.modules.get(module)?.details.get(declaration)? {
        Detail::Struct(read) => Some(read),
        _ => None,
    }
}

/// Whether a part of a type names the generic parameter declared at `at`.
pub fn names_at(at: Location) -> impl Fn(&Type) -> bool {
    move |part| match part {
        Type::Parameter { at: named, .. } | Type::PackMember { pack: named, .. } => *named == at,
        _ => false,
    }
}

/// True where a field of a struct has the struct's parameter inside a
/// `delta`: its own, or that of a generic struct the field is given the
/// parameter for. `asked` names the struct and the parameter's position.
///
/// A struct may hold itself (TYPE-6), so each parameter is looked at once.
fn in_a_delta(program: &Program, asked: (StructId, usize)) -> bool {
    // The test of a type's parts takes a shared closure, which adds to the
    // list through this cell.
    let seen = RefCell::new(vec![asked]);
    let mut next = 0;
    loop {
        let Some((id, parameter)) = seen.borrow().get(next).copied() else {
            return false;
        };
        next += 1;
        let Some(read) = structure(program, id) else {
            continue;
        };
        let named = names_at(read.generics[parameter].at);
        let names = |ty: &Type| ty.any_part(&named, &|_| false);
        let inside = |part: &Type| {
            if let Type::Delta(of) = part {
                return names(of);
            }
            if let Some((id, read)) = declared_struct(program, part)
                && let Type::Named {
                    arguments, widths, ..
                } = part
            {
                for (index, argument) in arguments.iter().enumerate() {
                    if let Argument::Type(given) = argument
                        && names(given)
                        && let Some(taken) = read.slot_in(index, arguments.len(), widths.as_deref())
                        && !seen.borrow().contains(&(id, taken))
                    {
                        seen.borrow_mut().push((id, taken));
                    }
                }
            }
            false
        };
        if read
            .members
            .iter()
            .any(|member| member.ty.any_part(&inside, &|_| false))
        {
            return true;
        }
    }
}

/// How [`held_value_as`] handles a struct's own type arguments (TYPE-3, TYPE-9).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum StructArguments {
    /// Replace each `atomic<V>` inside a struct's type arguments with `V`.
    UnwrapAll,
    /// Unwrap `atomic<V>` except in arguments that a field places inside a `delta`.
    KeepDelta,
    /// Keep a struct's type arguments as written, preserving its nominal identity.
    KeepAll,
}

/// TYPE-9: `ty` as the ordinary value held: each `atomic<V>` in it is its V,
/// in a collection and, as `structs` says, in a struct's type argument too. A
/// key and a set's member are ordinary already (TYPE-12), and a `delta` is the
/// type it is written as. `window` gives what a window is taken as (TYPE-11).
pub fn held_value_as(
    program: &Program,
    ty: &Type,
    structs: StructArguments,
    window: &dyn Fn(&Type) -> Type,
) -> Type {
    let value = |part: &Type| held_value_as(program, part, structs, window);
    match ty {
        Type::Atomic(payload) => payload.as_ref().clone(),
        Type::RollingWindow { .. } => window(ty),
        Type::Nullable(inner) => match value(inner) {
            held @ (Type::Unknown | Type::Hole | Type::Nullable(_)) => held,
            held => Type::Nullable(Box::new(held)),
        },
        Type::Tuple(elements) => Type::Tuple(elements.iter().map(value).collect()),
        Type::List { element, size } => Type::List {
            element: Box::new(value(element)),
            size: size.clone(),
        },
        Type::Dict { key, value: of } => Type::Dict {
            key: key.clone(),
            value: Box::new(value(of)),
        },
        Type::Named { .. } if structs != StructArguments::KeepAll => {
            let mut ty = ty.clone();
            let Some((id, read)) = declared_struct(program, &ty) else {
                return ty;
            };
            let deltas = structs == StructArguments::KeepDelta;
            if let Type::Named {
                arguments, widths, ..
            } = &mut ty
            {
                let count = arguments.len();
                for (index, argument) in arguments.iter_mut().enumerate() {
                    let Argument::Type(given) = argument else {
                        continue;
                    };
                    let held = value(given);
                    if held != *given
                        && let Some(parameter) = read.slot_in(index, count, widths.as_deref())
                        && (!deltas || !in_a_delta(program, (id, parameter)))
                    {
                        *argument = Argument::Type(held);
                    }
                }
            }
            ty
        }
        other => other.clone(),
    }
}

/// [`held_value_as`] with [`StructArguments::KeepDelta`] where `deltas`, and
/// [`StructArguments::UnwrapAll`] otherwise.
pub fn held_value(
    program: &Program,
    ty: &Type,
    deltas: bool,
    window: &dyn Fn(&Type) -> Type,
) -> Type {
    let structs = if deltas {
        StructArguments::KeepDelta
    } else {
        StructArguments::UnwrapAll
    };
    held_value_as(program, ty, structs, window)
}

// ---- Queries ----

/// True where `matches` holds of a leaf of `value`. It descends through a
/// unary or binary expression, a range length, a construction, a box, a list, a
/// tuple, a set and a dictionary, and into each constant embedded in a type
/// value, and asks `matches` only of what none of those is. So a predicate
/// that looks for one of those composite values itself never sees it.
pub fn contains_query(value: &ConstantValue, matches: &dyn Fn(&ConstantValue) -> bool) -> bool {
    contains_leaf(value, matches, true, None)
}

/// [`contains_query`], or true where `types` holds of a type at any depth in
/// `value`. It looks also inside two leaves, which `matches` is asked of too:
/// what a type query binds, and the key whose place in a pack is asked.
pub fn contains_part(
    value: &ConstantValue,
    types: &dyn Fn(&Type) -> bool,
    matches: &dyn Fn(&ConstantValue) -> bool,
) -> bool {
    contains_leaf(value, matches, true, Some(types))
}

/// UNIT-13: a computed byte string is complete. Its source name serves
/// only to compare it with other references to that constant.
pub fn contains_unresolved_leaf(value: &ConstantValue) -> bool {
    contains_leaf(
        value,
        &|leaf| {
            matches!(
                leaf,
                ConstantValue::Named { .. }
                    | ConstantValue::Unknown
                    | ConstantValue::Parameter { .. }
            )
        },
        false,
        None,
    )
}

/// The walk of [`contains_query`], and with `types` that of [`contains_part`].
fn contains_leaf(
    value: &ConstantValue,
    matches: &dyn Fn(&ConstantValue) -> bool,
    follow_octets: bool,
    types: Option<&dyn Fn(&Type) -> bool>,
) -> bool {
    let nested = |value: &ConstantValue| contains_leaf(value, matches, follow_octets, types);
    let inside = |ty: &Type| {
        ty.any_part(&|part| types.is_some_and(|test| test(part)), &|c| {
            nested(&c.value)
        })
    };
    match value {
        ConstantValue::Boxed(ty, value, _) => nested(value) || inside(ty),
        ConstantValue::Struct(ty, fields) => {
            fields.iter().any(|(_, value)| nested(value)) || inside(ty)
        }
        ConstantValue::Type(ty) => inside(ty),
        ConstantValue::InstanceTypeQuery { bindings, .. } if types.is_some() => {
            matches(value)
                || bindings.iter().any(|(_, argument)| match argument {
                    Argument::Type(ty) => inside(ty),
                    Argument::Constant(constant) => nested(&constant.value),
                    Argument::NoResult => false,
                })
        }
        ConstantValue::PackKeyMembership { key, .. } if types.is_some() => {
            matches(value) || nested(key)
        }
        ConstantValue::Octets { .. } if !follow_octets => false,
        ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand, _)
        | ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Octets { read: operand, .. }
        | ConstantValue::Constructed { from: operand, .. } => nested(operand),
        ConstantValue::Binary(_, left, right)
        | ConstantValue::Entry(left, right, _)
        | ConstantValue::RangeLength(left, right) => nested(left) || nested(right),
        ConstantValue::Choice(parts) => parts.iter().any(nested),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().any(nested),
        _ => matches(value),
    }
}

/// Whether a type still carries the operand of an instance-dependent query.
pub fn type_has_instance_query(ty: &Type) -> bool {
    ty.any_part(&|_| false, &|c| {
        contains_query(&c.value, &|value| {
            matches!(value, ConstantValue::InstanceTypeQuery { .. })
        })
    })
}

// ---- Comparing ----

impl ConstantValue {
    /// EXPR-2, ERR-9, GEN-7l: an entry must still be evaluated before
    /// a later write can discard it. A resolved bytes value already has
    /// all its octets, even though it has no textual key (UNIT-13).
    pub fn evaluation_pending(&self) -> bool {
        use ConstantValue as V;
        match self {
            V::List(parts) | V::Tuple(parts) | V::Set(parts, _) | V::Dict(parts, _) => {
                parts.iter().any(Self::evaluation_pending)
            }
            V::Struct(ty, fields) => {
                ty.identity().is_none()
                    || fields.iter().any(|(_, value)| value.evaluation_pending())
            }
            V::Boxed(ty, value, lifted) => {
                *lifted || ty.identity().is_none() || value.evaluation_pending()
            }
            V::Type(ty) => ty.identity().is_none(),
            V::Temporal(parts) => parts.leaves_out_offset(),
            V::Named {
                offset_left_out, ..
            } => *offset_left_out,
            V::Octets { .. } => false,
            V::Unknown
            | V::Unevaluated
            | V::InstanceTypeQuery { .. }
            | V::DeferredTypeQuery(_)
            | V::DeferredDefaultQuery { .. } => true,
            other => other.symbolic_form(),
        }
    }

    /// EXPR-9: a collection with local entries can still lose a member
    /// or replace a value when the remaining expressions settle.
    pub fn pending_local_entries(&self) -> bool {
        match self {
            Self::Set(parts, origins) | Self::Dict(parts, origins) => {
                parts.len() > 1
                    && origins.iter().any(|origin| origin.local)
                    && parts.iter().any(Self::evaluation_pending)
            }
            _ => false,
        }
    }

    /// Whether two constants are the same constant: `Some(true)` where
    /// they are, `Some(false)` where they are not, `None` where that is
    /// not known. This is what type identity and a target's instances
    /// ask (GEN-8, TYPE-3). A comparison the program makes asks
    /// [`ConstantValue::equals`].
    ///
    /// UNIT-13: "Two compile-time constants are one where those values
    /// are the same, however each is written: `1`, `1.0` and `1.00` as an
    /// `f64`; `60s` and `1m`", and `1Y` and `12M` (TYPE-17). Two temporal
    /// values are compared by [`same_temporal`]. "The same value is not
    /// `==` ...: `-0.0` and `0.0` are two constants, though `-0.0 ==
    /// 0.0`, and any two NaNs, `0.0 / 0.0` among them, are one constant,
    /// though `==` holds for no NaN": two `f64` are compared by
    /// [`same_float`].
    ///
    /// What is not valued is neither: [`ConstantValue::Unevaluated`]
    /// gives `None` beside anything. So does a generic value parameter,
    /// which is the same as itself and may be any value beside another,
    /// and an expression of one, which is the same as one written alike.
    /// An `i64` and an `f64` meet only where their place's type was not
    /// known, for a literal where an `f64` is expected is read as one
    /// (EXPR-5): beside each other they give `None` too.
    pub fn same(&self, other: &ConstantValue) -> Option<bool> {
        self.compared(other, &same_float)
    }

    /// Whether two constants are equal as the language's `==` compares
    /// them (OPS-2): what a `requires` asks of an option, and what a
    /// `switch` label's duplicates and a delta's overlap ask, which the
    /// program compares as it runs. UNIT-13: "An equality the program
    /// writes, in a `requires` as elsewhere, is the language's `==`
    /// (GEN-3)", and GEN-3: "with `const k: f64`, `requires k == 0.0`
    /// holds where `k` is `-0.0`". For a label and a delta's keys that is
    /// proposed (CTRL-6, TYPE-16: "Proposed: ... and not by their
    /// sameness as constants"). It is [`ConstantValue::same`] but that
    /// two `f64` are equal as numbers
    /// (NUM-5: "opposite signed zeros are equal", and "NaN is neither
    /// equal nor close to any value, including itself").
    ///
    /// One constant held by its name, or one generic value parameter,
    /// written twice is taken to equal itself, as it is the same
    /// constant: whether it is a NaN is not known.
    pub fn equals(&self, other: &ConstantValue) -> Option<bool> {
        self.compared(other, &|left, right| left == right)
    }

    /// [`ConstantValue::same`] and [`ConstantValue::equals`], which
    /// differ in how they compare two `f64`: `floats`.
    fn compared(&self, other: &ConstantValue, floats: &dyn Fn(f64, f64) -> bool) -> Option<bool> {
        use ConstantValue as V;
        // EXPR-9, UNIT-13, GEN-7a: a pending set can match in any
        // order. A mismatch may disappear when members coincide.
        if self.pending_local_entries() || other.pending_local_entries() {
            if let (V::Set(left, _), V::Set(right, _)) = (self, other) {
                return unordered(left, right, floats).filter(|same| *same);
            }
            // Only dictionary writes can replace earlier values.
            // Matching writes in source order have the same effect.
            let (V::Dict(left, here), V::Dict(right, there)) = (self, other) else {
                return None;
            };
            if left.len() != right.len() {
                return None;
            }
            return source_entries(left, here)?
                .into_iter()
                .zip(source_entries(right, there)?)
                .all(|((_, a), (_, b))| a.compared(b, floats) == Some(true))
                .then_some(true);
        }
        // All of two lists of answers: false where one is, true where
        // each is, and otherwise not known.
        let all = |left: &[ConstantValue], right: &[ConstantValue]| {
            if left.len() != right.len() {
                return Some(false);
            }
            let answers: Vec<Option<bool>> = left
                .iter()
                .zip(right)
                .map(|(left, right)| left.compared(right, floats))
                .collect();
            if answers.contains(&Some(false)) {
                Some(false)
            } else if answers.iter().all(|answer| *answer == Some(true)) {
                Some(true)
            } else {
                None
            }
        };
        // True where two expressions of parameters are written alike:
        // they are then one value whatever the parameters are.
        let alike = |same: Option<bool>| (same == Some(true)).then_some(true);
        match (self, other) {
            // UNIT-13: a `bytes` is compared as what names it.
            (V::Octets { read, .. }, other) => read.compared(other, floats),
            (_, V::Octets { read, .. }) => self.compared(read, floats),
            (
                V::Unevaluated
                | V::Unknown
                | V::DeferredTypeQuery(_)
                | V::DeferredDefaultQuery { .. },
                _,
            )
            | (
                _,
                V::Unevaluated
                | V::Unknown
                | V::DeferredTypeQuery(_)
                | V::DeferredDefaultQuery { .. },
            ) => None,
            (
                V::InstanceTypeQuery { at, bindings },
                V::InstanceTypeQuery {
                    at: other,
                    bindings: args,
                },
            ) => (at == other && bindings == args).then_some(true),
            (V::InstanceTypeQuery { .. }, _) | (_, V::InstanceTypeQuery { .. }) => None,
            (V::Parameter { at, .. }, V::Parameter { at: other, .. }) => {
                (at == other).then_some(true)
            }
            (
                V::PackKeyMembership {
                    pack,
                    key,
                    sequence,
                },
                V::PackKeyMembership {
                    pack: other_pack,
                    key: other_key,
                    sequence: other_sequence,
                },
            ) if sequence == other_sequence && (sequence.is_some() || pack == other_pack) => {
                // With what an application gives it, which pack is asked says
                // nothing more.
                alike(key.compared(other_key, floats))
            }
            (
                V::Named {
                    module,
                    declaration,
                    ..
                },
                V::Named {
                    module: other_module,
                    declaration: other_declaration,
                    ..
                },
            ) => ((module, declaration) == (other_module, other_declaration)).then_some(true),
            (V::BoxRead(a, left), V::BoxRead(b, right)) if a == b => {
                alike(left.compared(right, floats))
            }
            (V::Compared(operand, of), V::Compared(other, of_other)) if of == of_other => {
                alike(operand.compared(other, floats))
            }
            (V::Unary(operator, operand), V::Unary(other_operator, other_operand))
                if operator == other_operator =>
            {
                alike(operand.compared(other_operand, floats))
            }
            // The same guard over the same two values is one value.
            (V::Choice(parts), V::Choice(other)) => alike(all(&parts[..], &other[..])),
            (
                V::Binary(operator, left, right),
                V::Binary(other_operator, other_left, other_right),
            ) if operator == other_operator => alike(all(
                &[(**left).clone(), (**right).clone()],
                &[(**other_left).clone(), (**other_right).clone()],
            )),
            (V::Field(of, name, _), V::Field(other_of, other_name, _)) if name == other_name => {
                alike(of.compared(other_of, floats))
            }
            (V::Entry(of, key, _), V::Entry(other_of, other_key, _)) => alike(all(
                &[(**of).clone(), (**key).clone()],
                &[(**other_of).clone(), (**other_key).clone()],
            )),
            (V::RangeLength(lower, upper), V::RangeLength(other_lower, other_upper)) => {
                alike(lower.compared(other_lower, floats).and_then(|same| {
                    if same {
                        upper.compared(other_upper, floats)
                    } else {
                        Some(false)
                    }
                }))
            }
            (
                V::Constructed {
                    of: left_of,
                    from: left,
                    ..
                },
                V::Constructed {
                    of: right_of,
                    from: right,
                    ..
                },
            ) if left_of.declared == right_of.declared => alike(left.compared(right, floats)),
            (left, right) if left.symbolic_form() || right.symbolic_form() => None,
            // TYPE-14: a pending lift from `T?` is absent where its value
            // comes to null, which only an instance knows (GEN-7).
            (V::Boxed(_, _, true), V::Null) | (V::Null, V::Boxed(_, _, true)) => None,
            // TYPE-8: only like payload types compare their values (UNIT-13).
            (V::Boxed(a, left, left_lifted), V::Boxed(b, right, right_lifted)) => {
                if a != b && a.identity()? != b.identity()? {
                    // TYPE-14: two pending lifts are equal where both are
                    // absent, whatever their payload types.
                    (!(*left_lifted && *right_lifted)).then_some(false)
                } else {
                    left.compared(right, floats)
                }
            }
            (V::Int(_), V::Float(_)) | (V::Float(_), V::Int(_)) => None,
            (V::Int(left), V::Int(right)) => Some(left == right),
            (V::Float(left), V::Float(right)) => Some(floats(*left, *right)),
            (V::Type(left), V::Type(right)) => match (left.identity(), right.identity()) {
                (Some(left), Some(right)) => Some(left == right),
                // TYPE-18: the same symbolic type in a generic body remains
                // the same for every instance, even before it has an identity.
                _ if left == right
                    && !left
                        .any_part(&|part| matches!(part, Type::Unknown | Type::Hole), &|_| {
                            false
                        }) =>
                {
                    Some(true)
                }
                _ => None,
            },
            (V::Bool(left), V::Bool(right)) => Some(left == right),
            (V::Str(left), V::Str(right)) => Some(left == right),
            (V::StringSet(left), V::StringSet(right)) => Some(left == right),
            // An empty set written where its type was not known yet.
            (V::StringSet(names), V::Set(values, _)) | (V::Set(values, _), V::StringSet(names)) => {
                Some(names.is_empty() && values.is_empty())
            }
            (V::Null, V::Null) | (V::Unbounded, V::Unbounded) => Some(true),
            (V::Duration(left), V::Duration(right)) => Some(left == right),
            // TYPE-17: "Two tenors are equal when they are of the same
            // form and their counts are equal, however each was
            // written": the lexer has read `1Y` as twelve months.
            (V::Tenor(left), V::Tenor(right)) => Some(left == right),
            (V::Temporal(left), V::Temporal(right)) => same_temporal(left, right),
            // TYPE-7: "Enum members are distinct typed constants": two
            // are one where they are one enum's one member. One whose
            // enum its place has not given it yet is of its place's.
            (V::Member(left), V::Member(right)) => Some(
                left.name == right.name
                    && match (&left.of, &right.of) {
                        (Some(left), Some(right)) => left.declared == right.declared,
                        _ => true,
                    },
            ),
            // UNIT-13: field constants retain signed zero and symbolic values.
            (V::Struct(a, left), V::Struct(b, right)) => {
                if left.len() != right.len() || (a != b && a.identity()? != b.identity()?) {
                    return Some(false);
                }
                let mut same = Some(true);
                for ((name, x), (other, y)) in left.iter().zip(right) {
                    if name != other {
                        return Some(false);
                    }
                    match x.compared(y, floats) {
                        Some(false) => return Some(false),
                        None => same = None,
                        Some(true) => {}
                    }
                }
                same
            }
            // OPS-2, GEN-7: `constant_values::with_type` encodes a typed
            // comparison operand as `[Type(ty), Tuple(held)]`, where `ty` may
            // hold `Type::Unknown` for an open collection position (`null` or
            // `[]`). Identical open operand types match without a closed
            // `Type::identity()`.
            (V::List(left), V::List(right)) => match (left.as_slice(), right.as_slice()) {
                (
                    [V::Type(left_ty), V::Tuple(left_held)],
                    [V::Type(right_ty), V::Tuple(right_held)],
                ) => match (left_ty.identity(), right_ty.identity()) {
                    (Some(left), Some(right)) if left != right => Some(false),
                    (Some(_), Some(_)) => all(left_held, right_held),
                    _ if left_ty == right_ty => all(left_held, right_held),
                    _ => None,
                },
                _ => all(left, right),
            },
            (V::Tuple(left), V::Tuple(right)) => all(left, right),
            (V::Set(left, _), V::Set(right, _)) | (V::Dict(left, _), V::Dict(right, _)) => {
                unordered(left, right, floats)
            }
            // Values of two types: no one place holds both.
            _ => Some(false),
        }
    }

    /// Whether this is an expression, or a constant held by its name,
    /// and so says nothing of how it compares with another form.
    fn symbolic_form(&self) -> bool {
        use ConstantValue as V;
        matches!(
            self,
            V::Parameter { .. }
                | V::PackKeyMembership { .. }
                | V::Named { .. }
                | V::Constructed { .. }
                | V::BoxRead(..)
                | V::Compared(..)
                | V::Unary(..)
                | V::Binary(..)
                | V::Choice(..)
                | V::Field(..)
                | V::Entry(..)
                | V::Octets { .. }
                | V::RangeLength(..)
        )
    }
}

/// EXPR-9: undo canonical sorting for comparison. Collections without
/// a source position for every entry cannot establish write order.
fn source_entries<'a>(
    parts: &'a [ConstantValue],
    origins: &'a [EntryOrigin],
) -> Option<Vec<(&'a EntryOrigin, &'a ConstantValue)>> {
    if parts.len() != origins.len() {
        return None;
    }
    let mut entries: Vec<_> = origins.iter().zip(parts).collect();
    entries.sort_by_key(|(origin, _)| origin.at.span.start);
    Some(entries)
}

/// Whether two sets, or the entries of two dictionaries, hold the same, in
/// any order (EXPR-9). [`ConstantValue::set`] gives one order to known
/// members, and one that waits for a parameter may stand elsewhere in the
/// other. Members that `floats` makes one count once: `{-0.0, 0.0}` holds one
/// number, and is no `{0.0, 1.0}` (NUM-5).
///
/// No member of `left` is compared with one of `right` twice: each level of
/// nested collections would double the work.
fn unordered(
    left: &[ConstantValue],
    right: &[ConstantValue],
    floats: &dyn Fn(f64, f64) -> bool,
) -> Option<bool> {
    // Most are in one order, so each is first compared with the one at its place.
    let in_place: Vec<Option<bool>> = if left.len() == right.len() {
        (left.iter().zip(right))
            .map(|(value, other)| value.compared(other, floats))
            .collect()
    } else {
        Vec::new()
    };
    if left.len() == right.len() && in_place.iter().all(|answer| *answer == Some(true)) {
        return Some(true);
    }
    let answer = |index: usize, other: usize| match in_place.get(index) {
        Some(answer) if index == other => *answer,
        _ => left[index].compared(&right[other], floats),
    };
    // The positions of the members that are not one with an earlier one.
    let distinct = |values: &[ConstantValue]| {
        let mut kept: Vec<usize> = Vec::new();
        for (index, value) in values.iter().enumerate() {
            if !(kept.iter()).any(|&kept| values[kept].compared(value, floats) == Some(true)) {
                kept.push(index);
            }
        }
        kept
    };
    let (ones, others) = (distinct(left), distinct(right));
    if ones.len() != others.len() {
        return Some(false);
    }
    let mut told = true;
    for &index in &ones {
        let answers: Vec<Option<bool>> = others.iter().map(|&other| answer(index, other)).collect();
        if answers.iter().all(|answer| *answer == Some(false)) {
            return Some(false);
        }
        told &= answers.contains(&Some(true));
    }
    told.then_some(true)
}

/// True when `value` names a generic value parameter, at any depth.
pub fn symbolic(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Struct(ty, fields) => {
            fields.iter().any(|(_, value)| symbolic(value))
                || ty.any_part(&|part| matches!(part, Type::Parameter { .. }), &|c| {
                    symbolic(&c.value)
                })
        }
        ConstantValue::Boxed(_, value, _) => symbolic(value),
        ConstantValue::Parameter { .. } | ConstantValue::PackKeyMembership { .. } => true,
        ConstantValue::BoxRead(_, operand)
        | ConstantValue::Compared(operand, _)
        | ConstantValue::Unary(_, operand)
        | ConstantValue::Field(operand, _, _)
        | ConstantValue::Octets { read: operand, .. }
        | ConstantValue::Constructed { from: operand, .. } => symbolic(operand),
        ConstantValue::Binary(_, left, right) | ConstantValue::Entry(left, right, _) => {
            symbolic(left) || symbolic(right)
        }
        ConstantValue::Choice(parts) => parts.iter().any(symbolic),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().any(symbolic),
        _ => false,
    }
}

/// Whether two `f64` are the same constant: the same value, which is not
/// `==` (UNIT-13: "`-0.0` and `0.0` are two constants, though `-0.0 ==
/// 0.0`, and any two NaNs ... are one constant"): a NaN is not told
/// apart by its bits. This is the one place that says it.
pub(crate) fn same_float(left: f64, right: f64) -> bool {
    left.to_bits() == right.to_bits() || (left.is_nan() && right.is_nan())
}

/// Whether two temporal constants are one value: two values of one
/// type, equal by that type's own equality. UNIT-13: "the `datetime`s
/// `@2026-09-03T09:30Z` and `@2026-09-03T10:30+01:00`, one instant".
///
/// TYPE-2: a `datetime` is a "UTC-instant", so two are one where they
/// are one instant: `@2024-01-01T01:00+01:00` is `@2024-01-01T00:00Z`.
/// "Same-instant zoned values need not be equal; zone aliases are
/// distinct names": a `zoned_datetime` is one instant in one named zone,
/// and two are one where both are the same. A `date`, a `time` and a
/// `civil_datetime` are their parts; a `timezone` is its name; a
/// `zoned_time`, which is of no date and so no instant, is its time of
/// day, its offset where written, and its zone.
///
/// `None` where one leaves out its offset: LEX-12, "it is not seen to be
/// the same as another key or member".
pub fn same_temporal(left: &Temporal, right: &Temporal) -> Option<bool> {
    let types = (temporal_type(left), temporal_type(right));
    if types.0 == types.1 && (left.leaves_out_offset() || right.leaves_out_offset()) {
        return None;
    }
    Some(match types {
        (Scalar::Datetime, Scalar::Datetime) => instant(left) == instant(right),
        (Scalar::ZonedDatetime, Scalar::ZonedDatetime) => {
            instant(left) == instant(right) && left.zone == right.zone
        }
        _ => types.0 == types.1 && left == right,
    })
}

impl Temporal {
    /// The date or clock property `property` of this value (TYPE-2, core's
    /// IDX-8): of a `datetime` in UTC, and of any other as it is written,
    /// which for a `zoned_datetime` is its own zone's clock. `None` for a
    /// property its type has not, and for every one of a `zoned_datetime`
    /// that leaves out its offset, whose value is not known here (LEX-12).
    pub fn property(&self, property: ScalarProperty) -> Option<i64> {
        let ty = temporal_type(self);
        if self.leaves_out_offset() || !ty.properties().contains(&property) {
            return None;
        }
        let utc;
        let parts = if ty == Scalar::Datetime {
            utc = from_instant(instant(self)?);
            &utc
        } else {
            self
        };
        let (date, time) = (parts.date, parts.time);
        match property {
            ScalarProperty::IsContiguous => None,
            ScalarProperty::Year => date.map(|date| date.year.into()),
            ScalarProperty::Month => date.map(|date| date.month.into()),
            ScalarProperty::Day => date.map(|date| date.day.into()),
            ScalarProperty::Hour => time.map(|time| time.hour.into()),
            ScalarProperty::Minute => time.map(|time| time.minute.into()),
            ScalarProperty::Second => time.map(|time| time.second.into()),
            ScalarProperty::Microsecond => time.map(|time| time.microsecond.into()),
        }
    }

    /// A datetime literal's instant in microseconds from 1970-01-01T00:00Z
    /// (TYPE-2, LEX-11). The offset is part of the literal.
    pub fn epoch_micros(&self) -> Option<i64> {
        const EPOCH: i128 = 62_135_596_800_000_000;
        i64::try_from(instant(self)? - EPOCH).ok()
    }
}

/// The microseconds from 0001-01-01T00:00Z to the instant a
/// `datetime` or a `zoned_datetime` is. `i128` holds every one without overflow.
pub fn instant(parts: &Temporal) -> Option<i128> {
    let date = parts.date?;
    let time = parts.time?;
    let offset = parts.offset?;
    let days = days_from_civil(date);
    let seconds =
        i128::from(time.hour) * 3600 + i128::from(time.minute) * 60 + i128::from(time.second)
            - i128::from(offset) * 60;
    Some((days * 86_400 + seconds) * 1_000_000 + i128::from(time.microsecond))
}

/// The days from 0001-01-01 to `date` in the proleptic Gregorian
/// calendar (TYPE-2: "Gregorian `date`").
fn days_from_civil(date: CalendarDate) -> i128 {
    let (year, month, day) = (
        i128::from(date.year),
        i128::from(date.month),
        i128::from(date.day),
    );
    // Days in the whole years before, with their leap days.
    let before = year - 1;
    let mut days = before * 365 + before / 4 - before / 100 + before / 400;
    const CUMULATIVE: [i128; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    days += CUMULATIVE[(month - 1).clamp(0, 11) as usize];
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    if leap && month > 2 {
        days += 1;
    }
    days + day - 1
}

// ---- Keys ----

impl ConstantValue {
    /// The set of `members`, no two of them the same constant, each written
    /// at the place in `written` beside it. A set of known strings is a
    /// [`ConstantValue::StringSet`].
    pub fn set(members: Vec<ConstantValue>, written: Vec<Location>) -> ConstantValue {
        Self::set_with_origins(
            members,
            written.into_iter().map(EntryOrigin::from).collect(),
        )
    }

    /// EXPR-9: retain the origins of set members read in a value call.
    pub fn set_with_origins(
        members: Vec<ConstantValue>,
        written: Vec<EntryOrigin>,
    ) -> ConstantValue {
        let name = |member: &ConstantValue| match member {
            ConstantValue::Str(name) => Some(name.clone()),
            _ => None,
        };
        match members.iter().map(name).collect() {
            Some(names) if !members.is_empty() => ConstantValue::StringSet(names),
            _ => {
                let (members, written) = ordered(members, written);
                ConstantValue::Set(members, written)
            }
        }
    }

    /// The dictionary of `entries`, each a tuple of a key and a value, no
    /// two of the keys the same constant, each key written at the place in
    /// `written` beside its entry.
    pub fn dictionary(entries: Vec<ConstantValue>, written: Vec<Location>) -> ConstantValue {
        Self::dictionary_with_origins(
            entries,
            written.into_iter().map(EntryOrigin::from).collect(),
        )
    }

    /// EXPR-9: retain the origins of dictionary entries read in a value call.
    pub fn dictionary_with_origins(
        entries: Vec<ConstantValue>,
        written: Vec<EntryOrigin>,
    ) -> ConstantValue {
        let (entries, written) = ordered(entries, written);
        ConstantValue::Dict(entries, written)
    }

    /// The members of a set, or the entries of a dictionary, of type `of`,
    /// as an expression holds them (EXPR-9), each made by `part` from its
    /// value and its type. That type is `other` where `of` says none; with
    /// neither there is no expression, nor for any other constant.
    pub fn collection(
        &self,
        of: &Type,
        other: Option<&Type>,
        part: &dyn Fn(&ConstantValue, &Type) -> Option<Expr>,
    ) -> Option<ExprKind> {
        let member = match of {
            Type::Set(element) => Some(element.as_ref()),
            _ => other,
        };
        match self {
            ConstantValue::StringSet(names) => {
                let names = names.iter().cloned().map(ConstantValue::Str);
                let members = names.map(|name| part(&name, member?));
                members.collect::<Option<_>>().map(ExprKind::Sequence)
            }
            ConstantValue::Set(values, _) => {
                let members = values.iter().map(|value| part(value, member?));
                members.collect::<Option<_>>().map(ExprKind::Sequence)
            }
            ConstantValue::Dict(..) => {
                let (key, value) = match of {
                    Type::Dict { key, value } => (key.as_ref(), value.as_ref()),
                    _ => (other?, other?),
                };
                let entry = |(name, held)| Some((part(name, key)?, part(held, value)?));
                let entries = self.entries().map(entry);
                entries.collect::<Option<_>>().map(ExprKind::Pairs)
            }
            _ => None,
        }
    }

    /// The key and the value of each entry of a dictionary.
    pub fn entries(&self) -> impl Iterator<Item = (&ConstantValue, &ConstantValue)> {
        let entries = match self {
            ConstantValue::Dict(entries, _) => entries.as_slice(),
            _ => &[],
        };
        entries.iter().filter_map(|entry| match entry {
            ConstantValue::Tuple(sides) => Some((sides.first()?, sides.get(1)?)),
            _ => None,
        })
    }

    /// The constant as text that no constant other than one the same
    /// ([`ConstantValue::same`]) is written as: what tells one instance
    /// of a generic declaration from another on a target. `None` for
    /// one not valued, or that names a generic parameter.
    pub fn key(&self) -> Option<String> {
        use ConstantValue as V;
        let all = |values: &[ConstantValue]| -> Option<String> {
            Some(
                values
                    .iter()
                    .map(ConstantValue::key)
                    .collect::<Option<Vec<String>>>()?
                    .join(", "),
            )
        };
        Some(match self {
            V::Boxed(ty, value, _) => format!("any<{}>({})", ty.identity()?, value.key()?),
            V::Type(ty) => format!("type({})", ty.identity()?),
            V::Int(value) => value.to_string(),
            // `0.0` and `-0.0` are one value (NUM-4); `{:?}` writes a
            // float so that it reads back as itself.
            // One text for one value (`same_float`): `-0.0` is `-0.0`,
            // and every NaN is `NaN`.
            V::Float(value) if value.is_nan() => "NaN".to_string(),
            V::Float(value) => format!("{value:?}"),
            V::Bool(value) => value.to_string(),
            // Rust's `{:?}` quotes and escapes, so no two strings share a
            // key. A type's text has FMT-5's escapes (`str_spelling`).
            V::Str(value) => format!("{value:?}"),
            V::Null => "null".to_string(),
            V::Duration(microseconds) => format!("{microseconds}us"),
            V::Tenor(Tenor::Moves { months, days }) => match (months, days) {
                (months, 0) => format!("{months}M"),
                (0, days) => format!("{days}D"),
                (months, days) => format!("{months}M{days}D"),
            },
            V::Tenor(Tenor::BusinessDays(days)) => format!("{days}B"),
            V::Temporal(parts) if parts.leaves_out_offset() => return None,
            V::Temporal(parts) => temporal_key(parts),
            // The enum is written, as a named type is (`m::Mode`): a
            // place of `any` may be given members of two.
            V::Member(member) => match &member.of {
                Some(EnumOf { written, .. }) => format!("{written}.{}", member.name),
                None => format!(".{}", member.name),
            },
            V::Struct(ty, fields) => {
                let entries = fields
                    .iter()
                    .map(|(name, value)| Some(format!("{name}: {}", value.key()?)))
                    .collect::<Option<Vec<_>>>()?;
                format!("{}({})", ty.identity()?, entries.join(", "))
            }
            V::List(values) => format!("[{}]", all(values)?),
            V::StringSet(values) if values.is_empty() => "set[]".to_string(),
            V::StringSet(values) => {
                let names: Vec<String> = values.iter().map(|name| format!("{name:?}")).collect();
                format!("set<str>[{}]", names.join(", "))
            }
            V::Tuple(values) => format!("({})", all(values)?),
            V::Set(values, _) => format!("set[{}]", all(values)?),
            V::Dict(values, _) => format!("dict[{}]", all(values)?),
            V::Unbounded => "unbounded".to_string(),
            V::Parameter { .. }
            | V::PackKeyMembership { .. }
            | V::Named { .. }
            | V::Constructed { .. }
            | V::BoxRead(..)
            | V::Compared(..)
            | V::Unary(..)
            | V::Binary(..)
            | V::Choice(..)
            | V::Field(..)
            | V::Entry(..)
            | V::Octets { .. }
            | V::RangeLength(..)
            | V::InstanceTypeQuery { .. }
            | V::DeferredTypeQuery(_)
            | V::DeferredDefaultQuery { .. }
            | V::Unevaluated
            | V::Unknown => return None,
        })
    }
}

/// `parts` in one order, however they were written (UNIT-13, EXPR-9): by
/// what each is written as, and those with no such text first. The places in
/// `written` keep to their parts.
fn ordered(
    parts: Vec<ConstantValue>,
    written: Vec<EntryOrigin>,
) -> (Vec<ConstantValue>, Vec<EntryOrigin>) {
    let places = written.into_iter().map(Some).chain(std::iter::repeat(None));
    let mut parts: Vec<_> = parts.into_iter().zip(places).collect();
    parts.sort_by_cached_key(|(part, _)| match part {
        // An entry stands by its key, whose value may have no text.
        ConstantValue::Tuple(sides) => (sides.first().and_then(ConstantValue::key), part.key()),
        part => (part.key(), None),
    });
    let (parts, written): (_, Vec<Option<EntryOrigin>>) = parts.into_iter().unzip();
    (parts, written.into_iter().flatten().collect())
}

/// A temporal constant's key: a `datetime` as the instant it is, in
/// UTC, a `zoned_datetime` as that instant in its zone
/// ([`same_temporal`]), and any other by its parts.
fn temporal_key(parts: &Temporal) -> String {
    let mut key = "@".to_string();
    let utc;
    let parts = if matches!(
        temporal_type(parts),
        Scalar::Datetime | Scalar::ZonedDatetime
    ) && let Some(instant) = instant(parts)
    {
        utc = Temporal {
            zone: parts.zone.clone(),
            ..from_instant(instant)
        };
        &utc
    } else {
        parts
    };
    if let Some(date) = parts.date {
        key.push_str(&format!(
            "{:04}-{:02}-{:02}",
            date.year, date.month, date.day
        ));
    }
    if let Some(time) = parts.time {
        if parts.date.is_some() {
            key.push('T');
        }
        key.push_str(&format!(
            "{:02}:{:02}:{:02}.{:06}",
            time.hour, time.minute, time.second, time.microsecond
        ));
    }
    if let Some(offset) = parts.offset {
        key.push_str(&format!("{offset:+}m"));
    }
    if let Some(zone) = &parts.zone {
        key.push_str(&format!("[{zone}]"));
    }
    key
}

/// The UTC `datetime` of an instant ([`instant`]).
pub fn from_instant(instant: i128) -> Temporal {
    let micros_per_day = 86_400 * 1_000_000i128;
    let micros_of_day = instant.rem_euclid(micros_per_day);
    let mut days = instant.div_euclid(micros_per_day);
    // The year, then the month, counted off one at a time: a key is
    // made rarely, and this is plain to check.
    let mut year: i128 = 1;
    loop {
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let length = if leap { 366 } else { 365 };
        if days < length {
            break;
        }
        days -= length;
        year += 1;
    }
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let lengths = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    let mut month = 1;
    for length in lengths {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    Temporal {
        offset: Some(0),
        ..from_civil_parts(year, month, days + 1, micros_of_day)
    }
}

/// Assemble an offsetless temporal value from a calendar date and a
/// microsecond count within that day (TYPE-2).
pub fn from_civil_parts(year: i128, month: i128, day: i128, micros_of_day: i128) -> Temporal {
    let of_day = micros_of_day / 1_000_000;
    let microsecond = micros_of_day % 1_000_000;
    // These conversions fit for a date and time that TYPE-2 holds.
    Temporal {
        date: Some(CalendarDate {
            year: u16::try_from(year).unwrap_or(u16::MAX),
            month: u8::try_from(month).unwrap_or(12),
            day: u8::try_from(day).unwrap_or(31),
        }),
        time: Some(ClockTime {
            hour: u8::try_from(of_day / 3600).unwrap_or(0),
            minute: u8::try_from(of_day / 60 % 60).unwrap_or(0),
            second: u8::try_from(of_day % 60).unwrap_or(0),
            microsecond: u32::try_from(microsecond).unwrap_or(0),
        }),
        offset: None,
        zone: None,
    }
}

// ---- Naming generic parameters ----

impl ConstantValue {
    /// True when this constant names a generic value parameter declared
    /// at one of `own`, itself or anywhere inside it: `N`, `N + 1`,
    /// `[N]`, `Side(N)`.
    pub fn names_one_of(&self, own: &[Location]) -> bool {
        self.names_where(&|at| own.contains(&at))
    }

    /// [`ConstantValue::names_one_of`] of the parameters `named` holds of,
    /// each told by where it is declared.
    pub fn names_where(&self, named: &dyn Fn(Location) -> bool) -> bool {
        match self {
            ConstantValue::Parameter { at, .. } => named(*at),
            ConstantValue::Boxed(ty, value, _) => {
                mentions_where(ty, named) || value.names_where(named)
            }
            ConstantValue::PackKeyMembership {
                pack,
                key,
                sequence,
            } => {
                let asked = match sequence {
                    Some(positions) => positions.names_where(named),
                    None => named(*pack),
                };
                asked || key.names_where(named)
            }
            ConstantValue::Type(ty) => mentions_where(ty, named),
            ConstantValue::InstanceTypeQuery { bindings, .. } => {
                bindings.iter().any(|(_, arg)| match arg {
                    Argument::Type(ty) => mentions_where(ty, named),
                    Argument::Constant(c) => c.value.names_where(named),
                    Argument::NoResult => false,
                })
            }
            ConstantValue::BoxRead(_, operand)
            | ConstantValue::Compared(operand, _)
            | ConstantValue::Unary(_, operand)
            | ConstantValue::Field(operand, _, _)
            | ConstantValue::Octets { read: operand, .. }
            | ConstantValue::Constructed { from: operand, .. } => operand.names_where(named),
            ConstantValue::Binary(_, left, right)
            | ConstantValue::Entry(left, right, _)
            | ConstantValue::RangeLength(left, right) => {
                left.names_where(named) || right.names_where(named)
            }
            ConstantValue::Choice(parts) => parts.iter().any(|value| value.names_where(named)),
            ConstantValue::Struct(ty, fields) => {
                mentions_where(ty, named)
                    || fields.iter().any(|(_, value)| value.names_where(named))
            }
            ConstantValue::List(values)
            | ConstantValue::Tuple(values)
            | ConstantValue::Set(values, _)
            | ConstantValue::Dict(values, _) => values.iter().any(|value| value.names_where(named)),
            _ => false,
        }
    }
}

/// True when `ty` names one of the generic parameters declared at
/// `declared`, itself or inside it.
pub fn names_one_of(ty: &Type, declared: &[Location]) -> bool {
    if declared.is_empty() {
        return false;
    }
    ty.any_part(
        &|part| match part {
            Type::Parameter { at, .. } => declared.contains(at),
            Type::PackMember {
                pack,
                key,
                sequence,
                ..
            } => {
                (sequence.is_none() && declared.contains(pack)) || key.value.names_one_of(declared)
            }
            _ => false,
        },
        &|_| false,
    )
}

/// True when `ty` names a generic parameter, itself or inside it.
pub fn names_parameter(ty: &Type) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
        &|_| false,
    )
}

/// TYPE-9: whether an atomic of this payload stays atomic after substitution.
pub fn stays_atomic(payload: &Type) -> bool {
    match payload {
        Type::Nullable(inner) => stays_atomic(inner),
        Type::Tuple(_)
        | Type::List { .. }
        | Type::Set(_)
        | Type::Dict { .. }
        | Type::Named { .. } => true,
        Type::Delta(of) => {
            !mentions_any(of)
                && !of.any_part(&|part| matches!(part, Type::Unknown | Type::Hole), &|_| {
                    false
                })
        }
        _ => false,
    }
}

/// True when a type, a size or a constant argument nested in it names a
/// parameter of the enclosing generic declaration (GEN-2, TYPE-18).
pub fn mentions(ty: &Type, own: &[Location]) -> bool {
    !own.is_empty() && mentions_where(ty, &|at| own.contains(&at))
}

/// [`mentions`] of a parameter of any declaration.
pub fn mentions_any(ty: &Type) -> bool {
    mentions_where(ty, &|_| true)
}

/// [`mentions`] of the parameters `named` holds of, each told by where it
/// is declared.
pub fn mentions_where(ty: &Type, named: &dyn Fn(Location) -> bool) -> bool {
    ty.any_part(
        &|part| match part {
            Type::Parameter { at, .. } => named(*at),
            Type::PackMember {
                pack,
                sequence: None,
                ..
            } => named(*pack),
            _ => false,
        },
        &|constant| constant.value.names_where(named),
    )
}

// ---- Spelling and identity ----

/// EXPR-9, FMT-5: an empty or singleton set needs a comma to distinguish
/// its braces from a block.
fn set_spelling(text: &str, len: usize) -> String {
    let comma = if len < 2 { "," } else { "" };
    format!("{{{text}{comma}}}")
}

// FMT-5: display names are not identity keys. In particular an enum
// member has its declared type's name, just as a named type does; the
// module identity remains in ConstantValue::key for equality.
//
// With `alias` the text is source for a file with those module aliases
// (UNIT-2): an enum's name is qualified as a named type's is, and a type is
// written as an expression of `Type`.
fn value_spelling<'a>(
    value: &'a ConstantValue,
    alias: TypeAlias<'a>,
    program: Option<&Program>,
) -> Option<String> {
    let one = |value: &'a ConstantValue| value_spelling(value, alias, program);
    Some(match value {
        ConstantValue::Boxed(_, value, _) => one(value)?,
        ConstantValue::Struct(ty, fields) => {
            let entries = fields
                .iter()
                .map(|(name, value)| Some(format!("{name}: {}", one(value)?)))
                .collect::<Option<Vec<_>>>()?;
            format!("{}({})", ty.with_aliases(alias), entries.join(", "))
        }
        // TYPE-18: `type(e)` takes an expression and evaluates nothing of it.
        // An unassigned local is one of any type. LEX-5: the line break ends
        // its declaration.
        ConstantValue::Type(ty) if alias.is_some() => format!(
            "type({{ var type_argument: {}\ntype_argument }})",
            ty.with_aliases(alias)
        ),
        ConstantValue::Type(ty) => ty.spelling(program),
        // FMT-5, TEN-9: identity stores months and days. Source keeps its literal.
        ConstantValue::Tenor(tenor) if alias.is_none() => tenor.to_string(),
        ConstantValue::Temporal(parts)
            if matches!(
                temporal_type(parts),
                Scalar::Date | Scalar::Time | Scalar::Datetime
            ) =>
        {
            temporal_spelling(parts, alias.is_some())?
        }
        ConstantValue::Duration(microseconds) => duration_spelling(*microseconds),
        ConstantValue::Str(text) => str_spelling(text),
        ConstantValue::Member(member) => match &member.of {
            Some(EnumOf { written, declared }) => {
                let name = written.rsplit("::").next().unwrap_or(written);
                match alias.and_then(|alias| alias(declared.0, name)) {
                    Some(prefix) => format!("{prefix}::{name}.{}", member.name),
                    None => format!("{name}.{}", member.name),
                }
            }
            None => format!(".{}", member.name),
        },
        ConstantValue::List(values) | ConstantValue::Tuple(values) => {
            let text = values
                .iter()
                .map(one)
                .collect::<Option<Vec<_>>>()?
                .join(", ");
            if matches!(value, ConstantValue::List(_)) {
                format!("[{text}]")
            } else {
                format!("({text})")
            }
        }
        ConstantValue::Set(values, _) => {
            let members = values.iter().map(one);
            let text = members.collect::<Option<Vec<_>>>()?.join(", ");
            set_spelling(&text, values.len())
        }
        ConstantValue::StringSet(values) => {
            let members: Vec<_> = values.iter().map(|name| str_spelling(name)).collect();
            set_spelling(&members.join(", "), values.len())
        }
        ConstantValue::Dict(_, _) => {
            let entry = |(key, of)| Some(format!("{}: {}", one(key)?, one(of)?));
            match value.entries().map(entry).collect::<Option<Vec<_>>>()? {
                entries if entries.is_empty() => "{:}".to_string(),
                entries => format!("{{{}}}", entries.join(", ")),
            }
        }
        _ => value.key()?,
    })
}

impl ConstantValue {
    /// The constant as a type's text writes it (TYPE-18, FMT-5): a
    /// `duration` in its largest units, a `str` as a literal. `None` for
    /// one not valued, as [`ConstantValue::key`].
    pub fn canonical_spelling(&self) -> Option<String> {
        value_spelling(self, None, None)
    }

    /// TYPE-18: resolve field order also in a nested descriptor.
    pub fn reflected_spelling(&self, program: &Program) -> Option<String> {
        value_spelling(self, None, Some(program))
    }
}

/// FMT-5 uses ISO text. Generated HGL needs the LEX-11 literal instead.
fn temporal_spelling(parts: &Temporal, source: bool) -> Option<String> {
    use hgl_value_rules::temporal::{Date, DateTime, Time};
    use hgl_value_rules::text;

    let date = |d: CalendarDate| Date::new(d.year.into(), d.month.into(), d.day.into());
    let time = |t: ClockTime| {
        let seconds = (i64::from(t.hour) * 60 + i64::from(t.minute)) * 60 + i64::from(t.second);
        Time::from_micros(seconds * 1_000_000 + i64::from(t.microsecond))
    };
    let mut out = String::new();
    match (parts.date, parts.time) {
        (Some(d), None) => {
            let write = if source {
                text::date_literal
            } else {
                text::date_text
            };
            write(&mut out, date(d)?);
        }
        (None, Some(t)) => {
            let write = if source {
                text::time_literal
            } else {
                text::time_text
            };
            write(&mut out, time(t)?);
        }
        (Some(d), Some(t)) => {
            let local = date(d)?.at(time(t)?);
            let utc =
                DateTime::from_micros(local.micros() - i64::from(parts.offset?) * 60_000_000)?;
            let write = if source {
                text::datetime_literal
            } else {
                text::datetime_text
            };
            write(&mut out, utc);
        }
        _ => return None,
    }
    Some(out)
}

/// FMT-5 writes a duration in its largest units.
fn duration_spelling(microseconds: i64) -> String {
    let mut out = String::new();
    hgl_value_rules::text::duration_text(
        &mut out,
        hgl_value_rules::temporal::Duration::from_micros(microseconds),
    );
    out
}

/// TYPE-18: a `str` as its literal, with the escapes of FMT-5.
fn str_spelling(value: &str) -> String {
    let mut out = String::new();
    hgl_value_rules::text::quoted(&mut out, value);
    out
}

/// TYPE-18, FMT-5: fall back to the expression where no value is known.
pub(crate) fn constant_spelling(constant: &Constant) -> String {
    constant_spelling_with(constant, None)
}

/// [`constant_spelling`], as source for a file with the module aliases
/// `alias` where it is given (UNIT-2).
pub(crate) fn constant_spelling_with<'a>(constant: &'a Constant, alias: TypeAlias<'a>) -> String {
    value_spelling(&constant.value, alias, None).unwrap_or_else(|| constant.text.clone())
}

impl Type {
    /// The canonical diagnostic spelling of a Type value (TYPE-18,
    /// FMT-5). Resolved constants are written by value rather than by
    /// the expression that supplied them.
    pub fn canonical_spelling(&self) -> String {
        self.spelling(None)
    }

    /// TYPE-18, TYPE-25.6: use the program's specialized field order
    /// when writing a reflected type, including its nested arguments.
    pub fn reflected_spelling(&self, program: &Program) -> String {
        self.spelling(Some(program))
    }

    fn spelling(&self, program: Option<&Program>) -> String {
        let one = |ty: &Type| ty.spelling(program);
        let constant = |c: &Constant| {
            value_spelling(&c.value, None, program).unwrap_or_else(|| c.text.clone())
        };
        // TYPE-25.3: wrappers precede the key suffix.
        let keyed = |base: &Type, parts: &[String], prefix: &str, end: &str| {
            let Some(program) = program else {
                return self.to_string();
            };
            let suffix = crate::canonical::key_suffix(program, base, parts);
            format!("{prefix}{}{end}{suffix}", one(base))
        };
        match self {
            Type::Named {
                name, arguments, ..
            } if !arguments.is_empty() => {
                let arguments = arguments
                    .iter()
                    .map(|argument| match argument {
                        Argument::Type(ty) => one(ty),
                        Argument::Constant(value) => constant(value),
                        Argument::NoResult => "none".to_string(),
                    })
                    .collect::<Vec<_>>();
                format!("{name}<{}>", arguments.join(", "))
            }
            Type::Tuple(values) => format!(
                "tuple<{}>",
                values.iter().map(one).collect::<Vec<_>>().join(", ")
            ),
            Type::List { element, size } => match size {
                Some(size) if !matches!(size.value, ConstantValue::Unbounded) => {
                    format!("list<{}, {}>", one(element), constant(size))
                }
                _ => format!("list<{}>", one(element)),
            },
            Type::Set(element) => format!("set<{}>", one(element)),
            Type::Dict { key, value } => format!("dict<{}, {}>", one(key), one(value)),
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => {
                let maximum_text = constant(maximum);
                match minimum {
                    Some(minimum) if minimum.value.same(&maximum.value) != Some(true) => {
                        format!(
                            "rolling_window<{}, {maximum_text}, {}>",
                            one(value),
                            constant(minimum)
                        )
                    }
                    _ => format!("rolling_window<{}, {maximum_text}>", one(value)),
                }
            }
            Type::Keyed(base, parts) => keyed(base, parts, "", ""),
            Type::Nullable(payload) if let Type::Keyed(base, parts) = payload.as_ref() => {
                keyed(base, parts, "", "?")
            }
            Type::Atomic(payload) if let Type::Keyed(base, parts) = payload.as_ref() => {
                keyed(base, parts, "atomic<", ">")
            }
            Type::Atomic(payload)
                if let Type::Nullable(inner) = payload.as_ref()
                    && let Type::Keyed(base, parts) = inner.as_ref() =>
            {
                keyed(base, parts, "atomic<", "?>")
            }
            // TYPE-9, TYPE-16: each is written as what it is formed as. Forms
            // are not compared with `self`, which is not equal to itself
            // where a part is not known (ERR-9).
            Type::Atomic(payload) if payload.is_own_atomic() => one(payload),
            Type::Atomic(payload) => format!("atomic<{}>", one(payload)),
            Type::Delta(payload) => match payload.formed_delta() {
                Some(formed) => one(&formed),
                None => format!("delta<{}>", one(payload)),
            },
            Type::Nullable(payload) => match **payload {
                Type::Nullable(_) => one(payload),
                _ => format!("{}?", one(payload)),
            },
            Type::Endpoint(payload) => format!("endpoint<{}>", one(payload)),
            Type::Result { value, error } => format!("result<{}, {}>", one(value), one(error)),
            _ => self.to_string(),
        }
    }

    /// A compilation-local identity for a fully resolved type. This is
    /// shared by Type equality and hashing, never by display conversion.
    /// Named types include their declaration, not their written alias.
    pub fn identity(&self) -> Option<String> {
        let one = Type::identity;
        let argument = |argument: &Argument| match argument {
            Argument::Type(ty) => one(ty),
            Argument::Constant(value) => value.value.key(),
            Argument::NoResult => Some("no-result".to_string()),
        };
        Some(match self {
            Type::TypeValue => "Type".to_string(),
            Type::Scalar(scalar) => scalar.as_str().to_string(),
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            } => {
                let arguments = arguments.iter().map(argument).collect::<Option<Vec<_>>>()?;
                let split = widths
                    .as_ref()
                    .map_or_else(String::new, |w| format!("{w:?}"));
                format!(
                    "declaration({module},{declaration}){split}<{}>",
                    arguments.join(",")
                )
            }
            Type::Tuple(values) => {
                let values = values.iter().map(one).collect::<Option<Vec<_>>>()?;
                format!("tuple<{}>", values.join(","))
            }
            Type::List { element, size } => match size {
                None => format!("list<{}>", one(element)?),
                Some(size) if matches!(size.value, ConstantValue::Unbounded) => {
                    format!("list<{}>", one(element)?)
                }
                Some(size) => format!("list<{},{}>", one(element)?, size.value.key()?),
            },
            Type::Keyed(inner, parts) => {
                format!("{} with key {{{}}}", one(inner)?, parts.join(","))
            }
            Type::Set(element) => format!("set<{}>", one(element)?),
            Type::Dict { key, value } => format!("dict<{},{}>", one(key)?, one(value)?),
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            } => {
                let maximum = maximum.value.key()?;
                let minimum = minimum
                    .as_ref()
                    .map_or_else(|| Some(maximum.clone()), |v| v.value.key())?;
                format!("rolling_window<{},{maximum},{minimum}>", one(value)?)
            }
            // TYPE-9, TYPE-16: each has the identity of what it is formed as,
            // as in `Type::spelling`.
            Type::Atomic(payload) if payload.is_own_atomic() => one(payload)?,
            Type::Atomic(payload) => format!("atomic<{}>", one(payload)?),
            Type::Delta(payload) => match payload.formed_delta() {
                Some(formed) => one(&formed)?,
                None => format!("delta<{}>", one(payload)?),
            },
            Type::Nullable(payload) => format!("{}?", one(payload)?),
            Type::Endpoint(payload) => format!("endpoint<{}>", one(payload)?),
            Type::Result { value, error } => format!("result<{},{}>", one(value)?, one(error)?),
            Type::Signal => "signal".to_string(),
            Type::Error => "error".to_string(),
            Type::ErrorContext => "error-context".to_string(),
            Type::Trace { cell, style } => format!("trace<{},{style:?}>", one(cell)?),
            Type::Function(function) => {
                let inputs = function
                    .parameters
                    .iter()
                    .map(|p| one(p.ty()))
                    .collect::<Option<Vec<_>>>()?;
                let result = function
                    .result
                    .as_ref()
                    .map_or_else(|| Some("no-result".to_string()), one)?;
                format!(
                    "fn({:?},{})->{result};ref={}",
                    function.value,
                    inputs.join(","),
                    function.reference
                )
            }
            Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::StripNull(_)
            | Type::Expansion { .. }
            | Type::Unknown
            | Type::Hole => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn int() -> Type {
        Type::Scalar(Scalar::I64)
    }

    /// An atomic as it is written, not formed.
    fn atomic(of: Type) -> Type {
        Type::Atomic(Box::new(of))
    }

    /// A delta as it is written, not formed.
    fn delta(of: Type) -> Type {
        Type::Delta(Box::new(of))
    }

    /// `value`, written as `N`.
    fn constant(value: ConstantValue) -> Constant {
        let text = "N".to_string();
        Constant { text, value }
    }

    /// `list<i64, N>`.
    fn list(size: ConstantValue) -> Type {
        Type::list(int(), Some(constant(size)))
    }

    /// ERR-9, TYPE-9, TYPE-16: an atomic or a delta has the identity of what it
    /// is formed as, and none where a part is not known. Such a part is not
    /// equal to itself, so the two forms are not compared to tell this.
    #[test]
    fn the_identity_of_an_atomic_or_a_delta_ends() {
        let three = || list(ConstantValue::Int(3));
        let window = |maximum| Type::RollingWindow {
            value: Box::new(int()),
            maximum: constant(maximum),
            minimum: None,
        };
        for (ty, identity) in [
            (atomic(int()), Some("i64")),
            (atomic(atomic(int())), Some("i64")),
            (atomic(three()), Some("atomic<list<i64,3>>")),
            (atomic(atomic(three())), Some("atomic<list<i64,3>>")),
            (delta(int()), Some("i64")),
            (delta(three()), Some("delta<list<i64,3>>")),
            (delta(delta(three())), Some("delta<list<i64,3>>")),
            (delta(delta(int())), Some("i64")),
            (delta(delta(delta(int()))), Some("i64")),
            (delta(delta(window(ConstantValue::Int(3)))), Some("i64")),
            (delta(atomic(three())), Some("list<i64,3>")),
            (delta(window(ConstantValue::Int(3))), Some("i64")),
            (atomic(delta(window(ConstantValue::Int(3)))), Some("i64")),
            (delta(window(ConstantValue::Unknown)), Some("i64")),
            (atomic(list(ConstantValue::Unknown)), None),
            (delta(list(ConstantValue::Unknown)), None),
            (delta(atomic(window(ConstantValue::Unknown))), None),
        ] {
            assert_eq!(ty.identity().as_deref(), identity, "{ty:?}");
        }
    }

    /// TYPE-9, TYPE-16, TYPE-18 (#6032): raw `atomic(delta(...))` and
    /// `Type::atomic(Type::delta(...))` share one identity and one spelling,
    /// whether the inner delta reduces to a scalar, a composite or a delta.
    #[test]
    fn raw_and_constructed_window_deltas_agree() {
        let three = || list(ConstantValue::Int(3));
        let window = |value| Type::RollingWindow {
            value: Box::new(value),
            maximum: constant(ConstantValue::Int(3)),
            minimum: None,
        };
        let nullable = |inner| Type::Nullable(Box::new(inner));
        for (inner, expected_id) in [
            (window(int()), "i64"),
            (window(three()), "atomic<list<i64,3>>"),
            (window(nullable(int())), "delta<i64?>"),
            (window(nullable(three())), "delta<atomic<list<i64,3>?>>"),
            (atomic(int()), "i64"),
            (atomic(three()), "atomic<list<i64,3>>"),
        ] {
            let raw = atomic(delta(inner.clone()));
            let formed = Type::atomic(Type::delta(inner));
            assert_eq!(raw.identity(), formed.identity(), "{raw:?} vs {formed:?}");
            assert_eq!(
                raw.canonical_spelling(),
                formed.canonical_spelling(),
                "{raw:?} vs {formed:?}"
            );
            assert_eq!(raw.identity().as_deref(), Some(expected_id), "{raw:?}");
        }
    }

    /// TYPE-18, ERR-9: the text of an atomic or a delta ends where a part is not
    /// known, and is that of what it is formed as.
    #[test]
    fn the_spelling_of_an_atomic_or_a_delta_ends() {
        let list = || list(ConstantValue::Unknown);
        let program = Program::default();
        for (ty, text) in [
            (atomic(list()), "atomic<list<i64, N>>"),
            (atomic(atomic(list())), "atomic<list<i64, N>>"),
            (delta(list()), "delta<list<i64, N>>"),
            (delta(delta(list())), "delta<list<i64, N>>"),
            (delta(atomic(list())), "list<i64, N>"),
            (atomic(delta(list())), "delta<list<i64, N>>"),
            (atomic(int()), "i64"),
            (delta(delta(int())), "i64"),
        ] {
            assert_eq!(ty.canonical_spelling(), text, "{ty:?}");
            assert_eq!(ty.reflected_spelling(&program), text, "{ty:?}");
        }
    }

    /// EXPR-9, UNIT-13: two nested collections are compared in a time that
    /// does not double with each level.
    #[test]
    fn nested_collections_are_compared_once() {
        let nested = |inner: ConstantValue, braces: fn(ConstantValue) -> ConstantValue| {
            (0..64).fold(inner, |value, _| braces(value))
        };
        let braces: [fn(ConstantValue) -> ConstantValue; 2] = [
            |value| ConstantValue::Set(vec![value], Vec::new()),
            |value| {
                let entry = ConstantValue::Tuple(vec![ConstantValue::Int(1), value]);
                ConstantValue::Dict(vec![entry], Vec::new())
            },
        ];
        for braces in braces {
            let three = nested(ConstantValue::Int(3), braces);
            let four = nested(ConstantValue::Int(4), braces);
            let open = nested(ConstantValue::Unknown, braces);
            assert_eq!(three.same(&three), Some(true));
            assert_eq!(three.same(&four), Some(false));
            assert_eq!(three.same(&open), None);
            assert_eq!(open.same(&open), None);
        }
    }

    /// TYPE-2, LEX-11: a literal's instant counts from 1970-01-01T00:00Z,
    /// less its offset, from the first date to the last ("years 1 to 9999").
    #[test]
    fn instants_are_counted_from_the_epoch() {
        const DAY: i64 = 86_400_000_000;
        let micros = |(year, month, day), hour, offset| {
            Temporal {
                date: Some(CalendarDate { year, month, day }),
                time: Some(ClockTime {
                    hour,
                    minute: 0,
                    second: 0,
                    microsecond: 0,
                }),
                offset: Some(offset),
                zone: None,
            }
            .epoch_micros()
        };
        for (date, days) in [
            ((1970, 1, 1), 0),
            ((2000, 3, 1), 11_017),
            ((1969, 12, 31), -1),
            ((2026, 9, 3), 20_699),
            ((9999, 12, 31), 2_932_896),
        ] {
            assert_eq!(micros(date, 0, 0), Some(days * DAY), "{date:?}");
        }
        assert_eq!(micros((1, 1, 1), 0, 0), Some(-62_135_596_800_000_000));
        assert_eq!(micros((1970, 1, 1), 1, 60), Some(0));
    }

    /// TYPE-18, FMT-5 and EXPR-9: type text uses set literals for constant
    /// arguments, including the comma in singleton and empty sets.
    #[test]
    fn constant_set_arguments_use_braces_in_type_text() {
        let strings = |names: &[&str]| {
            ConstantValue::set(
                names
                    .iter()
                    .map(|name| ConstantValue::Str((*name).to_string()))
                    .collect(),
                Vec::new(),
            )
        };
        for (value, expected) in [
            (strings(&["a", "b"]), r#"Tab<{"a", "b"}>"#),
            (strings(&["a"]), r#"Tab<{"a",}>"#),
            (strings(&[]), "Tab<{,}>"),
        ] {
            let ty = Type::Named {
                widths: None,
                name: "Tab".to_string(),
                module: 0,
                declaration: 0,
                arguments: vec![Argument::Constant(Constant {
                    text: "Names".to_string(),
                    value,
                })],
                kind: NamedKind::Struct,
            };
            assert_eq!(ty.canonical_spelling(), expected);
            assert_eq!(ty.to_string(), expected);
        }
    }

    /// TYPE-18, FMT-5: a `str` argument has the escapes of its literal, alone
    /// and inside a list, a tuple, a set and a dictionary.
    #[test]
    fn str_arguments_have_the_escapes_of_a_literal_in_type_text() {
        for (value, literal) in [
            ("a, b", r#""a, b""#),
            ("a\t\n\r\"\\日", r#""a\t\n\r\"\\日""#),
            ("\0", r#""\u{0}""#),
            ("\u{1}\u{7f}", r#""\u{1}\u{7f}""#),
            // Rust's `{:?}` escapes each of these; FMT-5 does not.
            ("\u{85}", "\"\u{85}\""),
            ("\u{ad}", "\"\u{ad}\""),
            ("\u{200b}", "\"\u{200b}\""),
            ("\u{301}", "\"\u{301}\""),
            ("\u{feff}", "\"\u{feff}\""),
            ("\u{e000}", "\"\u{e000}\""),
            ("\u{378}", "\"\u{378}\""),
        ] {
            let text = || ConstantValue::Str(value.to_string());
            let entry = ConstantValue::Tuple(vec![text(), text()]);
            for (value, expected) in [
                (text(), literal.to_string()),
                (
                    ConstantValue::List(vec![text(), ConstantValue::Null]),
                    format!("[{literal}, null]"),
                ),
                (
                    ConstantValue::Tuple(vec![text(), ConstantValue::Int(1)]),
                    format!("({literal}, 1)"),
                ),
                (
                    ConstantValue::set(vec![text()], Vec::new()),
                    format!("{{{literal},}}"),
                ),
                (
                    ConstantValue::Dict(vec![entry], Vec::new()),
                    format!("{{{literal}: {literal}}}"),
                ),
            ] {
                assert_eq!(value.canonical_spelling(), Some(expected));
            }
        }
    }

    /// GEN-10d, GEN-17c: a pack has the same positions in whichever order an
    /// application passes packs on, and others where one is passed on again.
    #[test]
    fn positions_are_the_same_in_either_order_of_the_packs() {
        let mut sources = hgl_source::SourceMap::new();
        let file = sources.add("m.hgl", "module m").expect("a short file");
        let place = |start: u32| {
            let span = hgl_source::Span::new(start, start + 1);
            Location::new(file, span)
        };
        let spread = |start: u32| Type::Expansion {
            pack: place(start),
            pattern: Box::new(Type::Unknown),
        };
        let test = |packs: &[u32]| {
            let types: Vec<Type> = packs.iter().copied().map(spread).collect();
            let positions = crate::types::PackPositions::of(&types);
            ConstantValue::in_positions(place(0), ConstantValue::Int(0), positions)
        };
        assert_eq!(test(&[1, 2]).same(&test(&[2, 1])), Some(true));
        assert_eq!(test(&[1, 2, 1]).same(&test(&[1, 1, 2])), Some(true));
        assert_eq!(test(&[1, 2]).same(&test(&[1, 1, 2])), None);
        assert_eq!(test(&[1, 1, 2]).same(&test(&[1, 2, 2])), None);

        // GEN-10: twice 2^62 types, less the one that another parameter takes,
        // are 2^63 - 1: more than an `i64` holds on the way.
        let types: Vec<Type> = [1, 1].map(spread).into();
        let width = |_| Some(crate::types::PackPositions::known(1 << 62));
        let left = crate::types::PackPositions::of(&types)
            .less(1)
            .placed(&width);
        let has = |key: i64| left.has(&ConstantValue::Int(key));
        assert_eq!(has(i64::MAX - 1), Some(true));
        assert_eq!(has(i64::MAX), Some(false));
    }

    /// NUM-5, UNIT-13: the two zeros are one number and two constants, so a
    /// set of both equals neither a longer set nor, as a constant, a set of
    /// one of them. The answer is the same from either side.
    #[test]
    fn sets_with_both_zeros_are_compared_by_what_they_hold() {
        let set = |members: &[f64]| {
            let members = members.iter().copied().map(ConstantValue::Float);
            ConstantValue::set(members.collect(), Vec::new())
        };
        let zeros = set(&[-0.0, 0.0]);
        for (other, equal, same) in [
            (set(&[0.0, 1.0]), false, false),
            (set(&[0.0]), true, false),
            (set(&[-0.0]), true, false),
            (set(&[0.0, -0.0]), true, true),
            (set(&[-0.0, 1.0, 0.0]), false, false),
        ] {
            for (left, right) in [(&zeros, &other), (&other, &zeros)] {
                assert_eq!(left.equals(right), Some(equal), "{left:?} == {right:?}");
                assert_eq!(left.same(right), Some(same), "{left:?} is {right:?}");
            }
        }
    }

    /// TYPE-8, TYPE-14, UNIT-13: a lift that waits for its parameter may be
    /// absent, so it is not told apart from `null`, nor from another such
    /// lift of any type. A present box is no `null`, and is apart from every
    /// box of another type, a pending lift among them.
    #[test]
    fn a_pending_lift_may_be_absent() {
        let file = hgl_source::SourceMap::new().add("m.hgl", "").unwrap();
        let parameter = |name: &str, start| ConstantValue::Parameter {
            name: name.to_string(),
            at: Location::new(file, hgl_source::Span::new(start, start + 1)),
        };
        let boxed = |scalar, value, lifted| {
            ConstantValue::Boxed(Box::new(Type::Scalar(scalar)), Box::new(value), lifted)
        };
        let null = ConstantValue::Null;
        let open = boxed(Scalar::I64, parameter("N", 0), true);
        let other = boxed(Scalar::I64, parameter("M", 1), true);
        let text = boxed(Scalar::Str, parameter("S", 2), true);
        let present = boxed(Scalar::I64, parameter("P", 3), false);
        let seven = boxed(Scalar::I64, ConstantValue::Int(7), false);
        let word = boxed(Scalar::Str, ConstantValue::Str("a".to_string()), false);
        for (one, two, expected) in [
            (&open, &null, None),
            (&open, &open, Some(true)),
            (&open, &other, None),
            (&open, &text, None),
            (&open, &seven, None),
            (&open, &word, Some(false)),
            (&present, &null, Some(false)),
            (&present, &text, Some(false)),
            (&seven, &null, Some(false)),
            (&seven, &word, Some(false)),
        ] {
            for (left, right) in [(one, two), (two, one)] {
                assert_eq!(left.equals(right), expected, "{left:?} == {right:?}");
                assert_eq!(left.same(right), expected, "{left:?} is {right:?}");
            }
        }
    }
}
