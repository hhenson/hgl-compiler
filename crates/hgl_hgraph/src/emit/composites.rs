//! Writes HGL's composite values beside the list and the tuple as C++:
//! structs and abstract structs (TYPE-3 to TYPE-6), sets and dictionaries
//! (TYPE-14, EXPR-3, ERR-6, CTRL-12), deltas as values (TYPE-16), an
//! enum's member made from a value (TYPE-7), and an equality of a `T?`
//! with a `T` (OPS-2, TYPE-14). Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `struct Point { x: f64 }` | An aggregate `struct Point { ::hgraph::Float x; }` with `==` of each field (OPS-2), in the module's types header; `hglrt::fields<Point>` naming its members, `std::hash<Point>`, and its delta, `d_::Point` |
//! | `struct Row<...Ts> { cells: tuple<str, Ts> }` | `template <class... Ts_> struct Row { ::std::tuple<::hgraph::Str, Ts_...> cells; }` (GEN-10); `Row<str, i64>` is `Row<::hgraph::Str, ::hgraph::Int>` |
//! | `struct Changes<...Ts> { first: Ts[FIRST] }` | `::hglrt::member_t<0, Ts_...> first;` (GEN-17), where `FIRST` is 0 |
//! | `struct Box<T> { value: T }` | A class template, `template <class T_> struct Box`; `Box<i64>` is `Box<::hgraph::Int>` |
//! | `abstract struct Shape { id: i64 }` | A class holding any struct that inherits from it, with a function of each field's name, `id()`; `hglrt::parents<Round>` lists what `Round` inherits from |
//! | `Point(y: 2.0, x: 1.0)` | `Point{1.0, 2.0}`, its fields in their order; each held first, in the order written, where that order shows (TYPE-5, EXPR-2) |
//! | `point.x`, `shape.id`, `change.added` | `(point).x`, `(shape).id()`, `(change).added` |
//! | `shape.id = 2` of a `var shape` | `shape.id_place_() = 2`: the field of a copy of its own where another value shares what `shape` holds (`hglrt::owned`) |
//! | `set<K>`, `dict<K, V>` | `::hglrt::set<K>`, `::hglrt::dict<K, V>`: hash containers, in no order (CTRL-12) |
//! | `{1, 2}`, `{"a": 1}` | `::hglrt::set<K>{1, 2}`, `::hglrt::dict_of<K, V>({{"a", 1}})` |
//! | `book[key]`, `book[key] = value`, `book[key] += value` | `::hglrt::entry_at(book, key)`, which fails with `value.missing_key` (ERR-6); `::hglrt::entry(book, key) = value`, which adds the key (EXPR-3); `::hglrt::entry_at(book, key) = ...`; `bump(book[key])` gives `::hglrt::entry_at(book, key)`, which fails where the key is not there (FN-15) |
//! | `set<Option with key {.id}>` (TYPE-25) | `::hglrt::set<::hglrt::keyed<Option, By>>`, whose loop goes over `::hglrt::plain_keys(members)` |
//! | `for x in members`, `for k, v in book` | `for (const K& x : members)`, `for (const auto& [k, v] : book)` |
//! | `delta<set<i64>>(added: {1,})`, of a dictionary, a list, a tuple, a nullable, a struct | `::hglrt::set_delta<::hgraph::Int>{...}`, `::hglrt::dict_delta`, `::hglrt::list_delta_of<L>(...)`, `::hglrt::tuple_delta_of<D>(...)`, `::hglrt::nullable_delta<T, D>{...}`, `d_::Point{...}` |
//! | `Side(1)`, `Side("buy")` | `::hglrt::enum_member<Side, ::hgraph::Int>(1, {{0, Side::buy}, ...})` |
//! | `change == count` of a `delta<i64?>?` and an `i64?` | `(change == ::std::optional<::hglrt::nullable_delta<...>>(count))`: the narrower is made the wider, null where it is null (TYPE-16g) |
//! | `maybe == 1` of an `i64?` | `(maybe == 1)`: an optional and a value are equal where the optional holds that value |
//!
//! A recursive struct can have a value without a delta (TYPE-6, TYPE-16).
//! A struct's second pack, or one used other than in a tuple's positions, as a
//! whole argument list or by a constant index, is not written yet.

use hgl_analyser::hir::Expr;
use hgl_analyser::{Argument, Detail, NamedKind, Program, ScalarProperty, Type};
use hgl_lower::types::inherits;

use super::Emitter;
use super::equality::Written;
use super::expressions::integer_literal;
use super::names;
use super::reasons;
use super::statements::Scope;
use super::types::{Declaring, cpp_type_in_with, enum_member, enum_name, template_argument};
use crate::runtime;

use self::layouts::struct_delta_type;
pub(super) use self::layouts::{
    Keeps, has_delta, indirect_payload, integer_expression, names_pack, nominal_layout,
    struct_type, takes_windows,
};
pub(crate) use self::layouts::{Layout, specialized_leaf};
pub(super) use hgl_lower::types::parent_structs as abstract_structs;

mod collections;
mod construction;
mod layouts;

/// The C++ type of a set, a dictionary, a delta or an atomic value (the
/// arms of `types::cpp_type_in` this module writes). `None` for one not
/// written yet.
pub(super) fn composite_type(
    program: &Program,
    ty: &Type,
    within: Option<Declaring>,
    keeps: &mut Keeps,
) -> Option<String> {
    Some(match ty {
        // TYPE-14: "A set's element and a dictionary's key are never
        // null".
        Type::Set(element) => format!(
            "::{}::set<{}>",
            runtime::NAMESPACE,
            cpp_type_in_with(program, element, within, keeps)?
        ),
        Type::Dict { key, value } => format!(
            "::{}::dict<{}, {}>",
            runtime::NAMESPACE,
            cpp_type_in_with(program, key, within, keeps)?,
            cpp_type_in_with(program, value, within, keeps)?
        ),
        Type::Delta(of) => delta_type(program, of, within, keeps)?,
        // TYPE-9: "`atomic<V>` stops expansion at a complete ordinary V":
        // as a value, a struct's field of it holds the V.
        Type::Atomic(payload) => cpp_type_in_with(program, payload, within, keeps)?,
        _ => return None,
    })
}

/// The C++ type of `delta<of>` where it is a type of its own (TYPE-16):
/// a set's, a dictionary's, a list's, a tuple's and a nullable's of the library, a
/// struct's the struct's delta.
/// "In a generic declaration it stays as written until T is known": in a
/// generic struct, `hglrt::delta_t` of the parameter.
fn delta_type(
    program: &Program,
    of: &Type,
    within: Option<Declaring>,
    keeps: &mut Keeps,
) -> Option<String> {
    Some(match of {
        Type::Set(element) => format!(
            "::{}::set_delta<{}>",
            runtime::NAMESPACE,
            cpp_type_in_with(program, element, within, keeps)?
        ),
        Type::Dict { key, value } => format!(
            "::{}::dict_delta<{}, {}{}>",
            runtime::NAMESPACE,
            cpp_type_in_with(program, key, within, keeps)?,
            cpp_type_in_with(program, value, within, keeps)?,
            member_delta(program, value, within, keeps)?
        ),
        Type::List { element, .. } => format!(
            "::{}::list_delta<{}{}>",
            runtime::NAMESPACE,
            cpp_type_in_with(program, of, within, keeps)?,
            member_delta(program, element, within, keeps)?
        ),
        // The tuple, and each position's delta. One that names a struct's
        // type pack may be of `tuple<>` (GEN-10).
        Type::Tuple(positions) if !positions.is_empty() => {
            let mut parts = vec![cpp_type_in_with(program, of, within, keeps)?];
            let mut packed = false;
            for position in positions {
                let delta =
                    cpp_type_in_with(program, &Type::delta(position.clone()), within, keeps)?;
                let pack = within.is_some() && names_pack(program, position);
                packed |= pack;
                parts.push(if pack { format!("{delta}...") } else { delta });
            }
            format!(
                "::{}::{}<{}>",
                runtime::NAMESPACE,
                if packed {
                    "tuple_delta_t"
                } else {
                    "tuple_delta"
                },
                parts.join(", ")
            )
        }
        // "A nullable's delta is an optional: it holds what was
        // published, a null among them", and a type of its own, which is
        // no nullable: the library's, of the payload and its delta.
        Type::Nullable(payload) => format!(
            "::{}::nullable_delta<{}, {}>",
            runtime::NAMESPACE,
            cpp_type_in_with(program, payload, within, keeps)?,
            cpp_type_in_with(program, &Type::delta((**payload).clone()), within, keeps)?
        ),
        // TYPE-16: "`atomic<W?>`, W an ordinary value type: a type of its
        // own, an optional, with the property `value`, a `W?`".
        Type::Atomic(inner) if matches!(&**inner, Type::Nullable(_)) => {
            let Type::Nullable(payload) = &**inner else {
                unreachable!()
            };
            let written = cpp_type_in_with(program, payload, within, keeps)?;
            format!(
                "::{}::nullable_delta<{written}, {written}>",
                runtime::NAMESPACE
            )
        }
        // In a generic struct's delta layout, `atomic<T>`'s template only
        // instantiates for a T whose value is no nullable
        // (`template_keeps`), whose delta is that value whole.
        Type::Atomic(inner) if within.is_some() && template_argument(program, inner).is_some() => {
            cpp_type_in_with(program, inner, within, keeps)?
        }
        Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } => struct_delta_type(program, (*module, *declaration), arguments, within, keeps)?,
        Type::Parameter { .. } | Type::PackMember { .. } if within.is_some() => format!(
            "::{}::delta_t<{}>",
            runtime::NAMESPACE,
            template_argument(program, of)?
        ),
        // TYPE-16a: once T is known, delta<T> is most often T itself or a
        // delta that publishes itself, and its own delta is no other type. A
        // window's is the arrival (TYPE-11), and a set that arrives has a
        // delta of its own. `delta_t` of a delta is that delta.
        Type::Delta(inner) if within.is_some() && template_argument(program, inner).is_some() => {
            format!(
                "::{}::delta_t<{}>",
                runtime::NAMESPACE,
                cpp_type_in_with(program, of, within, keeps)?
            )
        }
        // A delta that is no type of its own is the type it is.
        other if Type::delta(other.clone()) != Type::Delta(Box::new(other.clone())) => {
            cpp_type_in_with(program, &Type::delta(other.clone()), within, keeps)?
        }
        _ => return None,
    })
}

/// The collection an empty `[]` is where `ty` is expected: `ty`, or the
/// collection a nullable or an atomic of it holds.
fn collection_of(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) => collection_of(inner),
        other => other,
    }
}

/// The member delta argument of the library's delta of a list or a
/// dictionary whose element or value is `member`: empty, the library's
/// default `hglrt::delta_t` of the member's C++ type, or `, D` where
/// `member` is an atomic, a window, or holds one, or is a generic struct's
/// parameter, which may be given one ([`changes_whole`]). TYPE-16: an
/// `atomic<V>`'s delta is V whole, and an `atomic<W?>`'s "a type of its
/// own, an optional, with the property `value`, a `W?`", where the C++
/// member, the value the atomic holds, has a delta of its own. A window's
/// delta is its arrival, even though its C++ value holds a list (TYPE-11).
///
/// In a generic struct's declaration, a member whose delta has no C++ type,
/// that of a `Tree<T>` that holds itself (TYPE-6) among them, takes the
/// default too: an application that gives it an atomic is declined
/// (`template_keeps`).
fn member_delta(
    program: &Program,
    member: &Type,
    within: Option<Declaring>,
    keeps: &mut Keeps,
) -> Option<String> {
    if !changes_whole(member) {
        return Some(String::new());
    }
    match cpp_type_in_with(program, &Type::delta(member.clone()), within, keeps) {
        Some(delta) => Some(format!(", {delta}")),
        None => within.is_some().then(String::new),
    }
}

/// True where `ty`, a dictionary's value or a list's element, is an
/// atomic or window or holds one as a dictionary's value or a list's element, a
/// tuple's position or a nullable's payload, at any depth. An atomic's
/// delta is the whole value, or its own optional (TYPE-16); the
/// library's delta of a dictionary or a list takes `hglrt::delta_t` of
/// its value's C++ type by default, which for the value an atomic holds
/// is that value's delta, so the target writes the member's delta for
/// these ([`member_delta`]). A struct's delta is the target's own, which
/// keeps the atomic of a field; that of a generic struct given an atomic,
/// `Box<atomic<Quote>>`, is another than the delta of its value's C++ type,
/// `Box<Quote>`. A generic struct's own parameter may be given either.
pub(super) fn changes_whole(ty: &Type) -> bool {
    match ty {
        Type::Atomic(_)
        | Type::RollingWindow { .. }
        | Type::Parameter { .. }
        | Type::PackMember { .. } => true,
        Type::Named {
            arguments,
            kind: NamedKind::Struct,
            ..
        } => arguments
            .iter()
            .any(|argument| matches!(argument, Argument::Type(inner) if changes_whole(inner))),
        Type::List { element, .. } => changes_whole(element),
        Type::Dict { value, .. } => changes_whole(value),
        Type::Tuple(positions) => positions.iter().any(changes_whole),
        Type::Nullable(inner) => changes_whole(inner),
        _ => false,
    }
}

impl Emitter<'_> {
    /// `Kind(value)` (TYPE-7): "`Side(1)` is the member whose number is 1,
    /// and `Side("buy")` the member of that exact name ... a value that is
    /// none fails where it is evaluated". The catalogue has no code for
    /// that failure.
    pub(super) fn enum_from(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        (module, declaration): (usize, usize),
        from: &Expr,
    ) -> String {
        let Some(Detail::Enum(read)) = self.program.modules[module].details.get(declaration) else {
            return self.missing_reason(value.at, &reasons::ENUM_FROM_VALUE);
        };
        self.note_enum(module, declaration);
        let kind = enum_name(self.program, module, declaration);
        let by_name = from.ty == Type::Scalar(hgl_analyser::Scalar::Str);
        let mut table = Vec::new();
        for member in &read.members {
            let member_name = enum_member(self.program, module, declaration, &member.name);
            if by_name {
                table.push(format!(
                    "{{{}, {member_name}}}",
                    names::string(&member.name)
                ));
            } else {
                let Some(number) = member.value else {
                    return self.missing_reason(value.at, &reasons::ENUM_FROM_VALUE);
                };
                table.push(format!("{{{}, {member_name}}}", integer_literal(number)));
            }
        }
        let given = if by_name {
            "::hgraph::Str"
        } else {
            "::hgraph::Int"
        };
        let written = self.expression(scope, from);
        scope.acted = true;
        format!(
            "::{}::enum_member<{kind}, {given}>({written}, {{{}}})",
            runtime::NAMESPACE,
            table.join(", ")
        )
    }

    /// `left == right` or `left != right` where one is a `T?` and the
    /// other a `T` or a `T?` (TYPE-14: "A T is a value where a `T?` is
    /// expected"; OPS-2: "`==` and `!=` compare two values of one type"):
    /// two nullables are equal where both are null or both hold equal
    /// values. C++'s comparison of optionals is that. The two are
    /// evaluated in the order written (EXPR-2), each held as a value of its
    /// own where either may assign or both may fail. `None` for
    /// operands of any other types.
    pub(super) fn nullable_equality(
        &mut self,
        scope: &mut Scope,
        (equal, test_candidates): (bool, Option<hgl_analyser::TestCandidateScope>),
        left: &Expr,
        right: &Expr,
    ) -> Option<String> {
        let nullable_of = |nullable: &Type, other: &Type| matches!(nullable, Type::Nullable(payload) if **payload == *other || *nullable == *other);
        // TYPE-3, TYPE-16g, OPS-2: beside a nullable whose payload takes the
        // other's, an ancestor's or a nullable's delta, the other, nullable
        // or not, is compared as that type. A null one is the wider's null,
        // which is no delta that publishes a null.
        let (mut left_ty, mut right_ty) = (left.ty.clone(), right.ty.clone());
        let widens = |nullable: &Type, other: &Type| match (nullable, other) {
            (Type::Nullable(to), Type::Nullable(from)) => {
                to != from && takes(self.program, to, from)
            }
            (Type::Nullable(to), from) => **to != *from && takes(self.program, to, from),
            _ => false,
        };
        let (left_widens, right_widens) =
            (widens(&right_ty, &left_ty), widens(&left_ty, &right_ty));
        if left_widens {
            left_ty = right_ty.clone();
        } else if right_widens {
            right_ty = left_ty.clone();
        } else if !nullable_of(&left_ty, &right_ty) && !nullable_of(&right_ty, &left_ty) {
            return None;
        }
        let symbol = if equal { "==" } else { "!=" };
        // OPS-2: the payloads are compared by what `==` selects for their
        // type, where that is, or reaches, one the program declares.
        let payload = match (&left_ty, &right_ty) {
            (Type::Nullable(payload), _) | (_, Type::Nullable(payload)) => (**payload).clone(),
            _ => return None,
        };
        let by_parts = if Self::compares_argument_boxes(left, right) {
            if !self.check_argument_boxes(left, right) {
                return Some("0".to_string());
            }
            None
        } else {
            match self.nullable_structural_equality(
                (&left_ty, &right_ty),
                &payload,
                (test_candidates, left.at),
            ) {
                Written::Same => None,
                Written::Lambda(lambda) => Some(lambda),
                Written::Refused => return Some("0".to_string()),
            }
        };
        let negation = if equal { "" } else { "!" };
        // Either operand may change what the other reads,
        // a field of an abstract struct read by reference among it: both
        // are then held as values, in the order written.
        let ordered = self.changes(scope, left)
            || self.changes(scope, right)
            || (self.may_fail_here(left) && self.may_fail_here(right));
        let mut left_text = self.expression(scope, left);
        let mut right_text = self.expression(scope, right);
        if !ordered {
            if left_widens {
                left_text = format!("{}({left_text})", self.written_type(&left_ty, left.at)?);
            } else if right_widens {
                right_text = format!("{}({right_text})", self.written_type(&right_ty, right.at)?);
            }
            return Some(match &by_parts {
                Some(lambda) => format!("({negation}{lambda}({left_text}, {right_text}))"),
                None => format!("({left_text} {symbol} {right_text})"),
            });
        }
        let left_type = self.written_type(&left_ty, left.at)?;
        let right_type = self.written_type(&right_ty, right.at)?;
        // Made as the wider type here too: C++ may convert to it only where
        // it is named.
        if left_widens {
            left_text = format!("{left_type}({left_text})");
        } else if right_widens {
            right_text = format!("{right_type}({right_text})");
        }
        let first = names::temporary("left", self.temporary());
        let second = names::temporary("right", self.temporary());
        scope.acted = true;
        let compared = match &by_parts {
            Some(lambda) => format!("{negation}{lambda}({first}, {second})"),
            None => format!("{first} {symbol} {second}"),
        };
        Some(format!(
            "[&] {{ const {left_type} {first} = {left_text}; const {right_type} {second} = {right_text}; return {compared}; }}()"
        ))
    }
}

/// True where a value of `ty` is one where `expected`, no nullable, is
/// expected: the same type, a struct that inherits from it (TYPE-3), or
/// where it is a nullable's delta, the payload's (TYPE-16: "A `delta<V>`
/// is a value where a `delta<V?>` is expected"; the atomic's twin is W), or
/// where it is a tuple's delta, a tuple of its `updated`'s type (TYPE-16d).
fn takes(program: &Program, expected: &Type, ty: &Type) -> bool {
    if expected == ty || inherits(program, ty, expected) {
        return true;
    }
    let Type::Delta(of) = expected else {
        return false;
    };
    match &**of {
        Type::Nullable(payload) => takes(program, &Type::delta((**payload).clone()), ty),
        Type::Atomic(inner) => {
            matches!(&**inner, Type::Nullable(payload) if takes(program, payload, ty))
        }
        Type::Tuple(positions) => *ty == Type::updated_positions(positions),
        _ => false,
    }
}

/// The property of the scalar `ty` at `member`, read of `value`: `trade.year`
/// (TYPE-2, core's IDX-8), or `is_contiguous` of a `bytes` (TYPE-24). `None`
/// where `ty` is no scalar with such a property.
pub(super) fn scalar_property(ty: &Type, member: usize, value: &str) -> Option<String> {
    let property = ty.scalar_properties().get(member)?;
    Some(match property {
        ScalarProperty::IsContiguous => format!("({value}).is_contiguous()"),
        // `temporal.h` names the function by the property.
        part => format!("::{}::{}_of({value})", runtime::NAMESPACE, part.name()),
    })
}
