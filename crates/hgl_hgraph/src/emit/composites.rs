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
//! | `struct Box<T> { value: T }` | A class template, `template <class T_> struct Box`; `Box<i64>` is `Box<::hgraph::Int>` |
//! | `abstract struct Shape { id: i64 }` | A class holding any struct that inherits from it, with a function of each field's name, `id()`; `hglrt::parents<Round>` lists what `Round` inherits from |
//! | `Point(y: 2.0, x: 1.0)` | `Point{1.0, 2.0}`, its fields in their order; each held first, in the order written, where that order shows (TYPE-5, EXPR-2) |
//! | `point.x`, `shape.id`, `change.added` | `(point).x`, `(shape).id()`, `(change).added` |
//! | `shape.id = 2` of a `var shape` | `shape.id_place_() = 2`: the field of a copy of its own where another value shares what `shape` holds (`hglrt::owned`) |
//! | `set<K>`, `dict<K, V>` | `::hglrt::set<K>`, `::hglrt::dict<K, V>`: hash containers, in no order (CTRL-12) |
//! | `[1, 2]` as a set, `["a": 1]` | `::hglrt::set<K>{1, 2}`, `::hglrt::dict_of<K, V>({{"a", 1}})` |
//! | `book[key]`, `book[key] = value`, `book[key] += value` | `::hglrt::entry_at(book, key)`, which fails with `value.missing_key` (ERR-6); `::hglrt::entry(book, key) = value`, which adds the key (EXPR-3); `::hglrt::entry_at(book, key) = ...`; `bump(book[key])` gives `::hglrt::entry_at(book, key)`, which fails where the key is not there (FN-15) |
//! | `for x in members`, `for k, v in book` | `for (const K& x : members)`, `for (const auto& [k, v] : book)` |
//! | `delta<set<i64>>(added: [1])`, of a dictionary, a list, a nullable, a struct | `::hglrt::set_delta<::hgraph::Int>{...}`, `::hglrt::dict_delta`, `::hglrt::list_delta_of<L>(...)`, `::hglrt::nullable_delta<T, D>{...}`, `d_::Point{...}` |
//! | `Side(1)`, `Side("buy")` | `::hglrt::enum_member<Side, ::hgraph::Int>(1, {{0, Side::buy}, ...})` |
//! | `maybe == 1` of an `i64?` | `(maybe == 1)`: an optional and a value are equal where the optional holds that value |
//!
//! A struct that holds itself (TYPE-6) and a pack not last among a struct's
//! parameters, or used other than as a tuple's position, are not written yet.

use hgl_analyser::hir::Expr;
use hgl_analyser::{Argument, Constant, ConstantValue, Detail, NamedKind, Program, Type};

use super::Emitter;
use super::calls::changes;
use super::equality::Written;
use super::expressions::integer_literal;
use super::names;
use super::reasons;
use super::statements::Scope;
use super::types::{cpp_type_in, enum_member, enum_name};
use crate::runtime;

pub(crate) use self::layouts::Layout;
use self::layouts::struct_delta_type;
pub(super) use self::layouts::{indirect_payload, names_pack, struct_type};

mod collections;
mod construction;
mod layouts;

/// The C++ type of a set, a dictionary, a delta or an atomic value (the
/// arms of `types::cpp_type_in` this module writes). `None` for one not
/// written yet.
pub(super) fn composite_type(
    program: &Program,
    ty: &Type,
    queries: Option<&[ConstantValue]>,
) -> Option<String> {
    Some(match ty {
        // TYPE-14: "A set's element and a dictionary's key are never
        // null".
        Type::Set(element) => format!(
            "::{}::set<{}>",
            runtime::NAMESPACE,
            cpp_type_in(program, element, queries)?
        ),
        Type::Dict { key, value } => format!(
            "::{}::dict<{}, {}>",
            runtime::NAMESPACE,
            cpp_type_in(program, key, queries)?,
            cpp_type_in(program, value, queries)?
        ),
        Type::Delta(of) => delta_type(program, of, queries)?,
        // TYPE-9: "`atomic<V>` stops expansion at a complete ordinary V":
        // as a value, a struct's field of it holds the V.
        Type::Atomic(payload) => cpp_type_in(program, payload, queries)?,
        _ => return None,
    })
}

/// The C++ type of `delta<of>` where it is a type of its own (TYPE-16):
/// a set's, a dictionary's, a list's and a nullable's of the library, a
/// struct's the struct's delta.
/// "In a generic declaration it stays as written until T is known": in a
/// generic struct, `hglrt::delta_t` of the parameter.
fn delta_type(program: &Program, of: &Type, queries: Option<&[ConstantValue]>) -> Option<String> {
    Some(match of {
        Type::Set(element) => format!(
            "::{}::set_delta<{}>",
            runtime::NAMESPACE,
            cpp_type_in(program, element, queries)?
        ),
        Type::Dict { key, value } => format!(
            "::{}::dict_delta<{}, {}{}>",
            runtime::NAMESPACE,
            cpp_type_in(program, key, queries)?,
            cpp_type_in(program, value, queries)?,
            member_delta(program, value, queries)?
        ),
        Type::List { element, .. } => format!(
            "::{}::list_delta<{}{}>",
            runtime::NAMESPACE,
            cpp_type_in(program, of, queries)?,
            member_delta(program, element, queries)?
        ),
        // "A nullable's delta is an optional: it holds what was
        // published, a null among them", and a type of its own, which is
        // no nullable: the library's, of the payload and its delta.
        Type::Nullable(payload) => format!(
            "::{}::nullable_delta<{}, {}>",
            runtime::NAMESPACE,
            cpp_type_in(program, payload, queries)?,
            cpp_type_in(program, &Type::delta((**payload).clone()), queries)?
        ),
        // TYPE-16: "`atomic<W?>`, W an ordinary value type: a type of its
        // own, an optional, with the property `value`, a `W?`".
        Type::Atomic(inner) if matches!(&**inner, Type::Nullable(_)) => {
            let Type::Nullable(payload) = &**inner else {
                unreachable!()
            };
            let written = cpp_type_in(program, payload, queries)?;
            format!(
                "::{}::nullable_delta<{written}, {written}>",
                runtime::NAMESPACE
            )
        }
        // In a generic struct's delta layout, `atomic<T>`'s template only
        // instantiates for non-nullable, non-atomic T (`template_keeps`),
        // whose delta is T whole.
        Type::Atomic(inner) if queries.is_some() && matches!(&**inner, Type::Parameter { .. }) => {
            let Type::Parameter { name, .. } = &**inner else {
                unreachable!()
            };
            names::template_parameter(name)
        }
        Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } => struct_delta_type(program, (*module, *declaration), arguments, queries)?,
        Type::Parameter { name, .. } if queries.is_some() => format!(
            "::{}::delta_t<{}>",
            runtime::NAMESPACE,
            names::template_parameter(name)
        ),
        // A delta that is no type of its own is the type it is.
        other if Type::delta(other.clone()) != Type::Delta(Box::new(other.clone())) => {
            cpp_type_in(program, &Type::delta(other.clone()), queries)?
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
/// `member` is an atomic, a window, or holds one ([`changes_whole`]). TYPE-16: an
/// `atomic<V>`'s delta is V whole, and an `atomic<W?>`'s "a type of its
/// own, an optional, with the property `value`, a `W?`", where the C++
/// member, the value the atomic holds, has a delta of its own. A window's
/// delta is its arrival, even though its C++ value holds a list (TYPE-11).
fn member_delta(
    program: &Program,
    member: &Type,
    queries: Option<&[ConstantValue]>,
) -> Option<String> {
    if !changes_whole(member) {
        return Some(String::new());
    }
    Some(format!(
        ", {}",
        cpp_type_in(program, &Type::delta(member.clone()), queries)?
    ))
}

/// True where `ty`, a dictionary's value or a list's element, is an
/// atomic or window or holds one as a dictionary's value or a list's element, a
/// tuple's position or a nullable's payload, at any depth. An atomic's
/// delta is the whole value, or its own optional (TYPE-16); the
/// library's delta of a dictionary or a list takes `hglrt::delta_t` of
/// its value's C++ type by default, which for the value an atomic holds
/// is that value's delta, so the target writes the member's delta for
/// these ([`member_delta`]). A struct's delta is the target's own, which
/// keeps it.
fn changes_whole(ty: &Type) -> bool {
    match ty {
        Type::Atomic(_) | Type::RollingWindow { .. } => true,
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

    /// True where `ty` holds, at any depth, through tuples, collections and
    /// the fields of structs, a type for which a program declares a
    /// candidate of `eq_`, `ne_` or `compare_` that applies to two values
    /// of it (OPS-2, OPS-12, GEN-5): its two parameters take the type with
    /// their generic parameters bound, and its `requires` holds for what
    /// they are bound to. C++'s equality of what holds it does not call
    /// the candidate (#1748).
    pub(super) fn declares_equality(&self, ty: &Type) -> bool {
        let program = self.program;
        // Every type `ty` reaches, itself and each part of it, each once.
        // A struct holds what its fields hold, with the arguments it is
        // given: a generic argument no field uses is not held (TYPE-4).
        let mut reached: Vec<Type> = Vec::new();
        let mut pending = vec![ty.clone()];
        while let Some(next) = pending.pop() {
            if reached.contains(&next) {
                continue;
            }
            pending.extend(held_parts(program, &next));
            reached.push(next);
        }
        let has_named = |candidate: &Type| {
            candidate.any_part(&|part| matches!(part, Type::Named { .. }), &|_| false)
        };
        program.modules.iter().enumerate().any(|(index, module)| {
            module
                .declarations
                .iter()
                .enumerate()
                .any(|(at, declaration)| {
                    // Two values of one type, at least one of the two named:
                    // core's `eq_<T>(T, T)` is for any.
                    let Some(Detail::Callable(signature)) = module.details.get(at) else {
                        return false;
                    };
                    matches!(declaration.name.as_str(), "eq_" | "ne_" | "compare_")
                        && signature.parameters.len() >= 2
                        && (has_named(&signature.parameters[0].ty)
                            || has_named(&signature.parameters[1].ty))
                        && reached.iter().any(|held| {
                            let mut bound = Vec::new();
                            applies(&signature.parameters[0].ty, held, &mut bound, false)
                                && applies(&signature.parameters[1].ty, held, &mut bound, false)
                                && {
                                    let generics: Vec<Argument> = signature
                                        .generics
                                        .iter()
                                        .map(|generic| {
                                            bound
                                                .iter()
                                                .find(|(place, _)| *place == generic.at)
                                                .map_or(Argument::NoResult, |(_, argument)| {
                                                    argument.clone()
                                                })
                                        })
                                        .collect();
                                    // Where it cannot be told, it applies.
                                    program.requirement_holds(index, at, &generics) != Some(false)
                                }
                        })
                })
        })
    }

    /// `left == right` or `left != right` where one is a `T?` and the
    /// other a `T` or a `T?` (TYPE-14: "A T is a value where a `T?` is
    /// expected"; OPS-2: "`==` and `!=` compare two values of one type"):
    /// two nullables are equal where both are null or both hold equal
    /// values. C++'s comparison of optionals is that. The two are
    /// evaluated in the order written (EXPR-2), each held as a value of its
    /// own where either runs statements or both may fail. `None` for
    /// operands of any other types.
    pub(super) fn nullable_equality(
        &mut self,
        scope: &mut Scope,
        (equal, test_candidates): (bool, Option<hgl_analyser::TestCandidateScope>),
        left: &Expr,
        right: &Expr,
    ) -> Option<String> {
        let nullable_of = |nullable: &Type, other: &Type| matches!(nullable, Type::Nullable(payload) if **payload == *other || *nullable == *other);
        if !nullable_of(&left.ty, &right.ty) && !nullable_of(&right.ty, &left.ty) {
            return None;
        }
        let symbol = if equal { "==" } else { "!=" };
        // OPS-2: the payloads are compared by what `==` selects for their
        // type, where that is, or reaches, one the program declares.
        let payload = match (&left.ty, &right.ty) {
            (Type::Nullable(payload), _) | (_, Type::Nullable(payload)) => (**payload).clone(),
            _ => return None,
        };
        let by_parts = match self.nullable_structural_equality(
            (&left.ty, &right.ty),
            &payload,
            (test_candidates, left.at),
        ) {
            Written::Same => None,
            Written::Lambda(lambda) => Some(lambda),
            Written::Refused => return Some("0".to_string()),
        };
        let negation = if equal { "" } else { "!" };
        // Either side running statements may change what the other reads,
        // a field of an abstract struct read by reference among it: both
        // are then held as values, in the order written.
        let ordered = changes(left)
            || changes(right)
            || (self.may_fail_here(left) && self.may_fail_here(right));
        let left_text = self.expression(scope, left);
        let right_text = self.expression(scope, right);
        if !ordered {
            return Some(match &by_parts {
                Some(lambda) => format!("({negation}{lambda}({left_text}, {right_text}))"),
                None => format!("({left_text} {symbol} {right_text})"),
            });
        }
        let left_type = self.written_type(&left.ty, left.at)?;
        let right_type = self.written_type(&right.ty, right.at)?;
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

/// The types a value of `ty` holds directly: a tuple's positions, a
/// collection's elements, a nullable's payload, a struct's fields with
/// the arguments it is given, and a native type's arguments. A generic
/// argument of a struct is held only where a field uses it.
fn held_parts(program: &Program, ty: &Type) -> Vec<Type> {
    match ty {
        Type::Tuple(parts) => parts.clone(),
        Type::List { element, .. } => vec![(**element).clone()],
        Type::Set(inner)
        | Type::Nullable(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Endpoint(inner) => vec![(**inner).clone()],
        Type::Dict { key, value } => vec![(**key).clone(), (**value).clone()],
        Type::Result { value, error } => vec![(**value).clone(), (**error).clone()],
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => program.field_types(ty).into_iter().flatten().collect(),
        Type::Named {
            kind: NamedKind::Native,
            arguments,
            ..
        } => arguments
            .iter()
            .filter_map(|argument| match argument {
                Argument::Type(inner) => Some(inner.clone()),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The generic parameters of a candidate bound so far, each to a type or a
/// constant, by where it is declared.
type Bound = Vec<(hgl_diagnostics::Location, Argument)>;

/// True where a candidate's parameter type `declared` takes a value of
/// type `held`, with each generic parameter bound once, to a type or a
/// constant, as the two parameters of one candidate share them (GEN-5):
/// the `T` of `compare_<T>(lhs: T, rhs: Grade)` is `Grade` for two
/// `Grade`s, a `Grade<str>` is not a `Grade<i64>`, and an unsized
/// `list<T>` takes a fixed list, whose extent a `list<T, N>` binds
/// (TYPE-10).
fn applies(declared: &Type, held: &Type, bound: &mut Bound, exact: bool) -> bool {
    match (declared, held) {
        (Type::Parameter { at, .. }, _) => bind(*at, Argument::Type(held.clone()), bound),
        (
            Type::Named {
                module: a,
                declaration: b,
                arguments: given,
                ..
            },
            Type::Named {
                module: c,
                declaration: d,
                arguments: have,
                ..
            },
        ) => {
            (a, b) == (c, d)
                && given.len() == have.len()
                && given
                    .iter()
                    .zip(have)
                    .all(|(given, have)| applies_argument(given, have, bound))
        }
        (Type::Tuple(given), Type::Tuple(have)) => {
            given.len() == have.len()
                && given
                    .iter()
                    .zip(have)
                    .all(|(given, have)| applies(given, have, bound, exact))
        }
        (
            Type::List {
                element: given,
                size: given_size,
            },
            Type::List {
                element: have,
                size: have_size,
            },
        ) => {
            applies(given, have, bound, exact)
                && match (given_size, have_size) {
                    (None, None) => true,
                    // TYPE-10: a fixed list is taken by an unsized
                    // parameter, but a struct's type argument is held
                    // exactly (TYPE-3).
                    (None, Some(_)) => !exact,
                    (Some(given), Some(have)) => applies_constant(given, have, bound),
                    (Some(_), None) => false,
                }
        }
        (Type::Set(given), Type::Set(have))
        | (Type::Nullable(given), Type::Nullable(have))
        | (Type::Atomic(given), Type::Atomic(have))
        | (Type::Delta(given), Type::Delta(have)) => applies(given, have, bound, exact),
        (
            Type::Dict {
                key: given_key,
                value: given_value,
            },
            Type::Dict {
                key: have_key,
                value: have_value,
            },
        ) => {
            applies(given_key, have_key, bound, exact)
                && applies(given_value, have_value, bound, exact)
        }
        (
            Type::Result {
                value: given_value,
                error: given_error,
            },
            Type::Result {
                value: have_value,
                error: have_error,
            },
        ) => {
            applies(given_value, have_value, bound, exact)
                && applies(given_error, have_error, bound, exact)
        }
        (declared, held) => declared == held,
    }
}

/// `applies` for one generic argument of a named type.
fn applies_argument(declared: &Argument, held: &Argument, bound: &mut Bound) -> bool {
    match (declared, held) {
        (Argument::Type(declared), Argument::Type(held)) => applies(declared, held, bound, true),
        (Argument::Constant(declared), Argument::Constant(held)) => {
            applies_constant(declared, held, bound)
        }
        (declared, held) => declared == held,
    }
}

/// `applies` for a constant: a generic value parameter binds to what it is
/// given, and any other constant must be that one.
fn applies_constant(declared: &Constant, held: &Constant, bound: &mut Bound) -> bool {
    match &declared.value {
        ConstantValue::Parameter { at, .. } => bind(*at, Argument::Constant(held.clone()), bound),
        _ => declared == held,
    }
}

/// Bind the generic parameter at `at` to `argument`, or check that it is
/// already bound to it.
fn bind(at: hgl_diagnostics::Location, argument: Argument, bound: &mut Bound) -> bool {
    match bound.iter().find(|(place, _)| *place == at) {
        Some((_, earlier)) => *earlier == argument,
        None => {
            bound.push((at, argument));
            true
        }
    }
}

/// True where `ty` is a struct, or the delta of a set, a dictionary, a
/// nullable or a struct, whose field or property a read names in place,
/// so that a `let` of the read may refer to it where its base is one a
/// `let` may refer to (`statements::refers`). A list's delta's
/// `updated` and `removed` are made where they are read.
pub(super) fn field_refers(base: &Type, member: usize) -> bool {
    match base {
        Type::Named {
            kind: NamedKind::Struct,
            ..
        } => true,
        Type::Delta(of) => match &**of {
            Type::List { .. } => member == 2,
            Type::Set(_) | Type::Dict { .. } | Type::Nullable(_) => true,
            Type::Atomic(inner) if matches!(&**inner, Type::Nullable(_)) => true,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => true,
            _ => false,
        },
        _ => false,
    }
}
