//! The temporal form of a set and of a dictionary: the family of the
//! dispatch point (`forms`) that writes a temporal value of `set<K>` and
//! of `dict<K, V>` (TYPE-9: "dictionaries to keyed children, and sets to
//! membership"). Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | A temporal value of `set<K>`, of `dict<K, V>` | hgraph's `TSS<K>`, `TSD<K, V'>`, `V'` the form of `V` |
//! | A set or dictionary used as a constant connection (FN-3) | `::hglrt::constant<T, Schema>` publishes its whole membership or entries once |
//! | A read of one whole in a hook (TIME-1) | `::hglrt::keyed_value(view)`: an `::hglrt::set` or `::hglrt::dict`, which fails with `value.unset_read` where it is not valid |
//! | `return value`, `out = value`, of a whole value or a delta (TIME-7) | `::hglrt::keyed_publish(view, value);`: hgraph's whole write of the one, its write of a delta of the other |
//! | `delta_value(view)` (END-3, TYPE-16, ERR-14) | `::hglrt::fn_delta_value(view)`, or `fn_delta_value_checked`: an `::hglrt::set_delta`, `::hglrt::dict_delta` |
//! | `all_valid(book)` (TIME-9) | `::hglrt::fn_all_valid(book)` |
//! | `book[key]` read in a hook, as a value or into a `result` (TIME-1, EXPR-7, ERR-14) | `::hglrt::keyed_entry_value(book, key)`, `keyed_entry_result`: an entry the dictionary does not hold, or that is not valid, fails with `value.unset_read` or gives an `err` of it |
//! | `valid(book[key])`, `modified`, `last_modified`, `delta_value` of an entry (TIME-9) | `::hglrt::keyed_entry_valid(book, key)` and the like: an entry the dictionary does not hold is not valid |
//! | `invalidate(out)` (END-4) | the endpoints' `::hglrt::fn_invalidate(out_)`, which the library writes for these forms; no write follows it in one evaluation (TIME-7) |
//! | A cell of a trace of one (TST-5) | `::hglrt::testing::Whole<T>{value}` for a value written whole; the delta itself for a delta |
//!
//! A set's element and a dictionary's key are a scalar, an enum, a bundled
//! struct, a tuple or a growing list of such, which hgraph holds as a value of
//! its own (TYPE-1); a dictionary's value is a scalar, an enum, a result, an
//! error, a window, a set,
//! a dictionary or a tuple of such positions, whose form the library
//! converts (TIME-1), a struct or a list, whose entry its own form's
//! publisher publishes part by part (TIME-7), a nullable of a scalar, an enum, a result or an error, whose form is
//! the `nullables` family's (TYPE-14), and an atomic, whose form, the
//! `structs` or the `wholes` family's `TS`, publishes whole: its entry's
//! delta is the whole value (TYPE-16). This family reports unsupported
//! temporal forms, and a trace of a dictionary that holds an atomic
//! (hgl-compiler#1429).
//! Nested entries (`book["a"]["b"]`) use the `endpoints` family's view of
//! the complete path for observations (END-8) and checked payload reads.
//! A key's child as a graph connection (EXPR-7) is the `references`
//! family's, a designation of the entry.

use hgl_analyser::hir::{
    BinaryOperator, EndpointOperation, Expr, ExprKind, Node, Publication, Stmt,
    walk_statement_nodes,
};
use hgl_analyser::{NamedKind, Program, Scalar, Type};
use hgl_diagnostics::Location;
use hgl_lower::nodes::Handler;
use hgl_lower::types::fields_of;

use super::Emitter;
use super::endpoints::{capability_type, is_id, optional_child};
use super::forms::Family;
use super::graphs::WIRING;
use super::natives::is_native_value;
use super::nodes::{Kind, OUT, Role};
use super::statements::Scope;
use super::structs::bundled;
use super::types::cpp_type;
use super::values::INDENT;
use super::wholes::holds_atomic;
use crate::runtime;

/// The family of sets and dictionaries.
pub(super) struct Keyed;

/// The C++ type of `ty` where it is a set's element or a dictionary's key
/// this family writes (TYPE-1, TYPE-14: "A set's element and a dictionary's
/// key are never null"): a scalar, but `timezone`, `zoned_time` and `any`,
/// an enum, a struct hgraph holds as a bundle, a tuple or a growing list of
/// such, and the id of a client or of a request of a service (CSVC-6).
fn key(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    let program = emitter.program;
    keyable(program, ty, &mut |key| bundled(program, key).is_some()).then_some(())?;
    emitter.named_type(ty)
}

/// True where hgraph holds a value of `ty` as a member of a set ([`key`]).
/// `held` says whether a struct has a nominal bundle: a caller that is itself
/// part of that check keeps its bound of the depth (TYPE-6).
pub(super) fn keyable(program: &Program, ty: &Type, held: &mut dyn FnMut(&Type) -> bool) -> bool {
    match ty {
        Type::Scalar(scalar) => {
            !matches!(scalar, Scalar::Timezone | Scalar::ZonedTime | Scalar::Any)
        }
        Type::Named {
            kind: NamedKind::Enum,
            ..
        } => true,
        Type::Tuple(positions) => {
            !positions.is_empty()
                && positions
                    .iter()
                    .all(|position| keyable(program, position, held))
        }
        Type::List {
            element,
            size: None,
        } => keyable(program, element, held),
        _ => id(program, ty) || is_native_value(program, ty) || held(ty),
    }
}

/// The type of the connection that a `subscribe` takes a key of the dictionary
/// `ty` on, which is one endpoint: its key, or an atomic of it ([`whole_key`]).
pub(super) fn key_connection(program: &Program, ty: &Type) -> Option<Type> {
    let Type::Dict { key, .. } = ty else {
        return None;
    };
    Some(whole_key(program, key).unwrap_or_else(|| (**key).clone()))
}

/// The atomic of `key`, a dictionary's key, where its own temporal form has
/// parts: a struct's, a tuple's or a list's (TYPE-9).
pub(super) fn whole_key(program: &Program, key: &Type) -> Option<Type> {
    (matches!(key, Type::Tuple(_) | Type::List { .. }) || bundled(program, key).is_some())
        .then(|| Type::Atomic(Box::new(key.clone())))
}

/// True where a connection of `ty` has a dictionary in it, at any depth, whose
/// keys can change with no tick (SET-1, MAP-10). The library's `KeyTicks` asks
/// it of the form.
pub(super) fn holds_dictionary(program: &Program, ty: &Type) -> bool {
    fn within(program: &Program, ty: &Type, seen: &mut Vec<Type>) -> bool {
        match ty.omission_removed() {
            Type::Dict { .. } => true,
            Type::List { element, .. } => within(program, element, seen),
            Type::Tuple(positions) => positions.iter().any(|part| within(program, part, seen)),
            ty @ Type::Named { .. } if !seen.contains(ty) => {
                seen.push(ty.clone());
                fields_of(program, ty).is_some_and(|fields| {
                    fields.iter().any(|(_, part)| within(program, part, seen))
                })
            }
            _ => false,
        }
    }
    within(program, ty, &mut Vec::new())
}

/// True where `ty` is core's `requestor_id` or `request_id` (CSVC-6,
/// CSVC-23).
pub(super) fn id(program: &Program, ty: &Type) -> bool {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return false;
    };
    is_id(&program.modules[*module].declarations[*declaration].name)
        && capability_type(program, *module, *declaration).is_some()
}

/// True where `ty` is a dictionary's value whose form the library
/// converts (`keyed_form`): a scalar's, a window's, a set's, a
/// dictionary's, and a tuple's of such positions, whose form is the
/// `structs` family's (the dispatch point gives it), a nullable of a scalar or an enum, whose
/// form is the `nullables` family's ([`super::nullables::entry`]), an
/// error or a result, an atomic published whole (ERR-4; the outcomes of
/// CSVC-6 are results), an atomic struct, the `structs` family's `TS<S>` (TYPE-9: "`atomic<V>`
/// stops expansion at a complete ordinary V"), and a struct and a list, each
/// published part by part, whose forms are the `structs` and `lists` families'.
fn entry_form(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Scalar(scalar) if !matches!(scalar, Scalar::Timezone | Scalar::ZonedTime | Scalar::Any)
    ) || matches!(
        ty,
        Type::Set(_)
            | Type::Dict { .. }
            | Type::RollingWindow { .. }
            | Type::Error
            | Type::Result { .. }
            | Type::List { .. }
            | Type::Named {
                kind: NamedKind::Struct | NamedKind::Enum | NamedKind::Native,
                ..
            }
    ) || matches!(ty, Type::Tuple(positions) if !positions.is_empty() && positions.iter().all(entry_form))
        || super::nullables::entry(ty)
        || matches!(ty, Type::Atomic(_))
}

/// hgraph's schema of a temporal value of `ty`, where it is a set or a
/// dictionary this family writes.
fn schema(emitter: &mut Emitter, ty: &Type) -> Option<String> {
    match ty {
        Type::Set(element) => Some(format!("::hgraph::TSS<{}>", key(emitter, element)?)),
        Type::Dict { key: keys, value } if entry_form(value) => {
            let keys = key(emitter, keys)?;
            let value = emitter.temporal_schema_of(value)?;
            Some(format!("::hgraph::TSD<{keys}, {value}>"))
        }
        _ => None,
    }
}

/// How many keyed output actions (writes or `invalidate(out)`) a path can make
/// before it finishes or reaches the next statement. We only need to
/// distinguish zero, one and many.
#[derive(Clone, Copy)]
struct Writes {
    continuing: Option<usize>,
    maximum: usize,
}

impl Writes {
    const NONE: Self = Self {
        continuing: Some(0),
        maximum: 0,
    };

    const ONE: Self = Self {
        continuing: Some(1),
        maximum: 1,
    };

    fn followed_by(self, next: Self) -> Self {
        let Some(prior) = self.continuing else {
            return self;
        };
        Self {
            continuing: next.continuing.map(|count| (prior + count).min(2)),
            maximum: self.maximum.max((prior + next.maximum).min(2)),
        }
    }

    fn alternative(self, other: Self) -> Self {
        Self {
            continuing: self.continuing.max(other.continuing),
            maximum: self.maximum.max(other.maximum),
        }
    }
}

fn loop_writes(iteration: Writes) -> Writes {
    let repeats = iteration.continuing.unwrap_or(0) > 0;
    Writes {
        continuing: Some(usize::from(repeats) * 2),
        maximum: if repeats { 2 } else { iteration.maximum },
    }
}

fn expression_writes(value: &Expr, out: usize) -> Writes {
    match &value.kind {
        ExprKind::Endpoint {
            operation: EndpointOperation::Invalidate,
            inputs: Some(inputs),
        } if inputs.contains(&out) => Writes::ONE,
        ExprKind::Literal(_)
        | ExprKind::Constant { .. }
        | ExprKind::Endpoint { .. }
        | ExprKind::Local(_)
        | ExprKind::Narrowed(_)
        | ExprKind::PackEntry { .. }
        | ExprKind::DeferredPackRead
        | ExprKind::DeferredPackKeyLoop
        | ExprKind::DeferredPackCondition
        | ExprKind::BoundChild(_)
        | ExprKind::DeferredPresent(_)
        | ExprKind::EndpointOf(_)
        | ExprKind::GenericValue { .. }
        | ExprKind::EnumMember { .. }
        | ExprKind::StaticCallable(_)
        | ExprKind::ServiceMember { .. }
        | ExprKind::Unread => Writes::NONE,
        ExprKind::Receive {
            max_burst, call, ..
        } => max_burst
            .as_deref()
            .map_or(Writes::NONE, |limit| expression_writes(limit, out))
            .followed_by(expression_writes(call, out)),
        ExprKind::Block { statements, value } => statement_writes(statements, out).followed_by(
            value
                .as_deref()
                .map_or(Writes::NONE, |v| expression_writes(v, out)),
        ),
        ExprKind::If {
            condition,
            then,
            otherwise,
            ..
        } => expression_writes(condition, out).followed_by(
            expression_writes(then, out).alternative(
                otherwise
                    .as_deref()
                    .map_or(Writes::NONE, |v| expression_writes(v, out)),
            ),
        ),
        ExprKind::Binary {
            operator: BinaryOperator::And | BinaryOperator::Or,
            left,
            right,
            ..
        } => expression_writes(left, out)
            .followed_by(expression_writes(right, out).alternative(Writes::NONE)),
        ExprKind::ListComprehension {
            sequence, entry, ..
        } => {
            expression_writes(sequence, out).followed_by(loop_writes(expression_writes(entry, out)))
        }
        ExprKind::Unary { operand: inner, .. }
        | ExprKind::Widen(inner)
        | ExprKind::ParentList(inner)
        | ExprKind::EnumFrom { value: inner, .. }
        | ExprKind::DeferredEnumFrom(inner)
        | ExprKind::Field { base: inner, .. }
        | ExprKind::DeferredMember { base: inner, .. }
        | ExprKind::Tagged { payload: inner, .. }
        | ExprKind::TagTest { value: inner, .. }
        | ExprKind::StructTest { value: inner, .. }
        | ExprKind::Payload { result: inner, .. }
        | ExprKind::ErrorPart { base: inner, .. }
        | ExprKind::Raised { result: inner, .. }
        | ExprKind::OrNull { result: inner, .. }
        | ExprKind::NullRead { value: inner, .. }
        | ExprKind::ProvedStruct(inner)
        | ExprKind::PresentChild(inner)
        | ExprKind::Capture(inner)
        | ExprKind::Captured { capture: inner, .. }
        | ExprKind::ChildEndpoint { child: inner, .. }
        | ExprKind::ChildEndpointOf(inner)
        | ExprKind::CheckedChild { read: inner, .. }
        | ExprKind::CheckedWindow(inner)
        | ExprKind::CheckedWhole(inner)
        | ExprKind::CheckedDelta(inner)
        | ExprKind::Publications(inner) => expression_writes(inner, out),
        ExprKind::Binary { left, right, .. }
        | ExprKind::Range {
            lower: left,
            upper: right,
        }
        | ExprKind::Index {
            base: left,
            index: right,
        }
        | ExprKind::TraceCompare { left, right, .. } => {
            expression_writes(left, out).followed_by(expression_writes(right, out))
        }
        ExprKind::PackedEndpoint { inputs, .. }
        | ExprKind::Tuple(inputs)
        | ExprKind::Sequence(inputs) => inputs.iter().fold(Writes::NONE, |writes, entry| {
            writes.followed_by(expression_writes(entry, out))
        }),
        ExprKind::Pairs(entries) => entries.iter().fold(Writes::NONE, |writes, (key, value)| {
            writes
                .followed_by(expression_writes(key, out))
                .followed_by(expression_writes(value, out))
        }),
        ExprKind::Construct { arguments, .. } | ExprKind::Delta { arguments } => {
            arguments.iter().fold(Writes::NONE, |writes, argument| {
                writes.followed_by(expression_writes(&argument.value, out))
            })
        }
        ExprKind::Call {
            arguments, text, ..
        } => {
            let called = arguments.iter().fold(Writes::NONE, |writes, argument| {
                writes.followed_by(expression_writes(&argument.value, out))
            });
            text.as_ref().map_or(called, |formatted| {
                formatted
                    .conversions
                    .iter()
                    .flatten()
                    .fold(called, |writes, conversion| {
                        writes.followed_by(expression_writes(conversion, out))
                    })
            })
        }
        ExprKind::Error { message, code } => expression_writes(message, out).followed_by(
            code.as_deref()
                .map_or(Writes::NONE, |value| expression_writes(value, out)),
        ),
        ExprKind::DeferredNegation {
            configuration,
            operand,
            ..
        } => configuration
            .iter()
            .filter_map(|entry| entry.value.as_ref())
            .fold(Writes::NONE, |writes, value| {
                writes.followed_by(expression_writes(value, out))
            })
            .followed_by(expression_writes(operand, out)),
        ExprKind::DeferredBinary {
            left,
            configuration,
            right,
            ..
        } => configuration
            .iter()
            .filter_map(|entry| entry.value.as_ref())
            .fold(expression_writes(left, out), |writes, value| {
                writes.followed_by(expression_writes(value, out))
            })
            .followed_by(expression_writes(right, out)),
        ExprKind::Eval { call, config, .. } => config
            .iter()
            .fold(expression_writes(call, out), |writes, entry| {
                writes.followed_by(expression_writes(&entry.value, out))
            }),
        ExprKind::Trace(cells) => cells.iter().fold(Writes::NONE, |writes, cell| {
            [&cell.time, &cell.value]
                .into_iter()
                .flatten()
                .fold(writes, |writes, part| {
                    writes.followed_by(expression_writes(part, out))
                })
        }),
    }
}

fn statement_writes(statements: &[Stmt], out: usize) -> Writes {
    statements.iter().fold(Writes::NONE, |writes, statement| {
        let next = match statement {
            Stmt::Assign { local, value, .. } if *local == out => {
                expression_writes(value, out).followed_by(Writes::ONE)
            }
            Stmt::Return { value, .. } => {
                let evaluated = value
                    .as_ref()
                    .map_or(Writes::NONE, |v| expression_writes(v, out));
                let publish = if value.is_some() {
                    Writes::ONE
                } else {
                    Writes::NONE
                };
                Writes {
                    continuing: None,
                    maximum: evaluated.followed_by(publish).maximum,
                }
            }
            Stmt::Bind(bind) => bind
                .values()
                .map(|value| expression_writes(value, out))
                .fold(Writes::NONE, Writes::followed_by),
            Stmt::Output { value, .. }
            | Stmt::ChannelStatus { value, .. }
            | Stmt::Expr(value)
            | Stmt::Assign { value, .. }
            | Stmt::Assert {
                condition: value, ..
            } => expression_writes(value, out),
            Stmt::Declare { value, .. } => value
                .as_ref()
                .map_or(Writes::NONE, |v| expression_writes(v, out)),
            Stmt::AssignPlace { place, value, .. } => {
                expression_writes(place, out).followed_by(expression_writes(value, out))
            }
            Stmt::For { sequence, body, .. } => expression_writes(sequence, out)
                .followed_by(loop_writes(statement_writes(body, out))),
            Stmt::While {
                condition, body, ..
            } => {
                let checked = condition
                    .as_ref()
                    .map_or(Writes::NONE, |c| expression_writes(c, out));
                checked.followed_by(loop_writes(
                    statement_writes(body, out).followed_by(checked),
                ))
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => expression_writes(selector, out).followed_by(
                cases.iter().fold(
                    default
                        .as_deref()
                        .map_or(Writes::NONE, |body| statement_writes(body, out)),
                    |paths, case| paths.alternative(statement_writes(&case.body, out)),
                ),
            ),
            Stmt::Yield { time, value, .. } => {
                expression_writes(time, out).followed_by(expression_writes(value, out))
            }
            Stmt::AssertRaises { body, .. } => statement_writes(body, out),
            Stmt::Inject { .. } | Stmt::Hook { .. } | Stmt::Unread { .. } => Writes::NONE,
        };
        writes.followed_by(next)
    })
}

// Keyed deltas can cancel inside a keyed child. A tuple, struct or list child
// publishes each write through its own form, and is not staged.
// A child that is one endpoint, an atomic, an enum, a result, an error or a
// nullable, stages as a scalar's does (TIME-7).
fn staged_shape(ty: &Type) -> bool {
    match ty {
        Type::Dict { value, .. } => staged_shape(value),
        Type::Atomic(_)
        | Type::Set(_)
        | Type::Scalar(_)
        | Type::Error
        | Type::Result { .. }
        | Type::Named {
            kind: NamedKind::Enum | NamedKind::Native,
            ..
        } => true,
        _ => super::nullables::entry(ty),
    }
}

fn stages_writes(selected: &[(&Handler<'_>, Location)], out: usize) -> bool {
    let mut eligible = true;
    let mut writes = Writes::NONE;
    for (handler, _) in selected {
        let mut check = |node| match node {
            Node::Expression(Expr {
                kind:
                    ExprKind::Endpoint {
                        operation,
                        inputs: Some(inputs),
                    },
                ..
            }) if inputs.contains(&out) => {
                eligible &= matches!(
                    operation,
                    // `last_modified(out)` is read before any handler runs
                    // (TIME-9).
                    EndpointOperation::Valid
                        | EndpointOperation::AllValid
                        | EndpointOperation::LastModified
                        | EndpointOperation::Invalidate
                );
            }
            Node::Expression(Expr {
                kind:
                    ExprKind::Local(local) | ExprKind::Narrowed(local) | ExprKind::EndpointOf(local),
                ..
            }) if *local == out => eligible = false,
            _ => {}
        };
        walk_statement_nodes(handler.body, &mut check);
        for condition in &handler.conditions {
            condition.walk_nodes(&mut check);
        }
        let when = statement_writes(handler.body, out);
        writes = writes.followed_by(when.alternative(Writes::NONE));
    }
    eligible && writes.maximum >= 2
}

impl Family for Keyed {
    fn schema(&self, emitter: &mut Emitter<'_>, ty: &Type) -> Option<String> {
        schema(emitter, ty)
    }

    // TST-5: a trace of a dictionary of atomic structs ([`holds_atomic`]).
    fn untraced(&self, emitter: &mut Emitter<'_>, ty: &Type) -> bool {
        holds_atomic(ty) && schema(emitter, ty).is_some()
    }

    // FN-3: the ordinary collection publishes once in its keyed form.
    fn constant(&self, emitter: &mut Emitter<'_>, ty: &Type, value: &str) -> Option<String> {
        let schema = schema(emitter, ty)?;
        let written = cpp_type(emitter.program, ty)?;
        Some(format!(
            "::{}::constant<{written}, {schema}>({WIRING}, {value})",
            runtime::NAMESPACE
        ))
    }

    // TIME-1: "A dictionary and an unsized list hold what they hold: a
    // read of one whole requires its `valid` and no more", as a set's does.
    fn read(&self, emitter: &mut Emitter<'_>, ty: &Type, view: &str) -> Option<String> {
        schema(emitter, ty)?;
        Some(format!("::{}::keyed_value({view})", runtime::NAMESPACE))
    }

    // TIME-7: "a complete value of the result's type T, published whole,
    // or a `delta<T>` (TYPE-16), published as that change": the library
    // tells the two apart by their C++ types.
    fn publish(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        value: &str,
    ) -> Option<String> {
        schema(emitter, ty)?;
        Some(format!(
            "::{}::keyed_publish({view}, {value});",
            runtime::NAMESPACE
        ))
    }

    // END-5 updates one publication through the evaluation; TIME-7
    // leaves a valid keyed result silent if those changes cancel.
    fn evaluation(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        selected: &[(&Handler<'_>, Location)],
        handlers: &str,
    ) -> Option<String> {
        schema(emitter, ty)?;
        let context = emitter.temporal.as_ref()?;
        let out = context.roles.iter().position(|role| *role == Role::Out)?;
        // TIME-7, END-5, SET-1: keep direct replay for top-level scalar
        // dictionaries, whose add/remove deltas cancel quietly (hgraph#2009).
        // Restoring an empty nested entry can tick (#1070). Sets and atomic
        // dictionaries needed staging up to hgraph 0.9.36 (hgraph#2188,
        // hgraph#2198, hgraph#2199) and keep it.
        let direct = matches!(ty, Type::Dict { value, .. } if matches!(**value, Type::Scalar(_)));
        if direct
            || !staged_shape(ty)
            || context
                .signature
                .as_ref()
                .is_some_and(|signature| signature.reference)
            || !stages_writes(selected, out)
        {
            return None;
        }
        let indent = INDENT.repeat(2);
        let inner: String = handlers
            .lines()
            .map(|line| format!("{INDENT}{line}\n"))
            .collect();
        let library = runtime::NAMESPACE;
        Some(format!(
            "{indent}::{library}::KeyedEvaluation<decltype({OUT})> keyed_evaluation_{{{OUT}}};\n\
             {indent}keyed_evaluation_.run([&](auto& {OUT}) {{\n{inner}{indent}}});\n"
        ))
    }

    // END-3, TYPE-16: a set's delta "with the properties `added` and
    // `removed`", a dictionary's with `updated` and `removed`; ERR-14 has
    // the read take its form from its place.
    fn delta(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        view: &str,
        checked: bool,
    ) -> Option<String> {
        schema(emitter, ty)?;
        let native = if checked {
            "fn_delta_value_checked"
        } else {
            "fn_delta_value"
        };
        Some(format!("::{}::{native}({view})", runtime::NAMESPACE))
    }

    // TST-5: a cell is "written as a `return` is": a set or a dictionary
    // whole, or a delta of one.
    fn cell(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> Option<String> {
        schema(emitter, ty)?;
        let written = emitter.expression(scope, value);
        if publication.is_delta() {
            return Some(written);
        }
        let whole = cpp_type(emitter.program, ty)?;
        Some(format!(
            "{}<{whole}>{{{written}}}",
            super::names::testing("Whole")
        ))
    }

    // TIME-9: "`all_valid` is true where every one is, by its own
    // `valid`, one level deep": of a dictionary in a hook. TIME-1: an
    // entry of a dictionary input, `book[key]`, is an endpoint whether or
    // not it is valid, read checked when it runs (EXPR-7).
    fn expression(
        &self,
        emitter: &mut Emitter<'_>,
        scope: &mut Scope<'_>,
        value: &Expr,
    ) -> Option<String> {
        if !matches!(emitter.kind(), Some(Kind::Hook(_))) {
            return None;
        }
        let library = runtime::NAMESPACE;
        match &value.kind {
            ExprKind::Endpoint {
                operation: EndpointOperation::AllValid,
                inputs: Some(inputs),
            } => {
                let [local] = inputs.as_slice() else {
                    return None;
                };
                let ty = match emitter.role(*local) {
                    Role::Out => emitter.temporal.as_ref()?.result.clone()?,
                    Role::Input => scope.body.locals[*local].ty.clone(),
                    _ => return None,
                };
                if !matches!(ty, Type::Dict { .. }) || schema(emitter, &ty).is_none() {
                    return None;
                }
                let view = emitter.view(&scope.body.locals, *local)?;
                Some(format!("::{library}::fn_all_valid({view})"))
            }
            // END-1 to END-3, END-6 of an entry (TIME-9).
            ExprKind::ChildEndpoint { operation, child }
                if !nested_child(emitter, scope, child) =>
            {
                let (view, key) = match entry_of(emitter, scope, child)? {
                    Ok(entry) => entry,
                    Err(reported) => return Some(reported),
                };
                let native = match operation {
                    EndpointOperation::Valid => "keyed_entry_valid",
                    EndpointOperation::AllValid if !matches!(child.ty, Type::Set(_)) => {
                        "keyed_entry_all_valid"
                    }
                    EndpointOperation::Modified => "keyed_entry_modified",
                    EndpointOperation::LastModified => "keyed_entry_last_modified",
                    EndpointOperation::DeltaValue => "keyed_entry_delta",
                    _ => {
                        return Some(emitter.missing(
                            value.at,
                            &format!("`{}` of a dictionary's entry", operation.name()),
                        ));
                    }
                };
                scope.acted = true;
                Some(format!("::{library}::{native}({view}, {key})"))
            }
            // ERR-14: the delta of an entry where its place takes a
            // `result`.
            ExprKind::CheckedDelta(read) => {
                let ExprKind::ChildEndpoint {
                    operation: EndpointOperation::DeltaValue,
                    child,
                } = &read.kind
                else {
                    return None;
                };
                if nested_child(emitter, scope, child) {
                    return None;
                }
                let (view, key) = match entry_of(emitter, scope, child)? {
                    Ok(entry) => entry,
                    Err(reported) => return Some(reported),
                };
                scope.acted = true;
                Some(format!(
                    "::{library}::keyed_entry_delta_checked({view}, {key})"
                ))
            }
            // TIME-1, EXPR-7: the endpoints family reads the selected nested
            // child through its recursive view, without reading its parent.
            ExprKind::CheckedChild { read, .. } if nested_child(emitter, scope, read) => None,
            // TIME-1: "a child that is not valid fails it
            // (`value.unset_read`), or gives an `err` where its place takes
            // a `result`": a read named when compiled is checked too.
            ExprKind::CheckedChild { read, result, .. } => {
                let (view, key) = match entry_of(emitter, scope, read)? {
                    Ok(entry) => entry,
                    Err(reported) => return Some(reported),
                };
                scope.read = true;
                scope.acted = true;
                let native = if *result {
                    "keyed_entry_result"
                } else {
                    "keyed_entry_value"
                };
                Some(format!("::{library}::{native}({view}, {key})"))
            }
            ExprKind::Index { .. } if nested_child(emitter, scope, value) => {
                let view = emitter.read_endpoint_view(scope, value)?;
                let at = emitter.source_location(value.at);
                scope.read = true;
                scope.acted = true;
                // TIME-9: an optional position that is not valid is null.
                let entry = matches!(&value.kind, ExprKind::Index { base, .. } if matches!(base.ty, Type::Dict { .. }));
                let native = if !entry && optional_child(emitter, scope, value) {
                    "admitted_value"
                } else {
                    "checked_whole"
                };
                Some(format!("::{library}::{native}({view}, {at})"))
            }
            ExprKind::Index { .. } => {
                let (view, key) = match entry_of(emitter, scope, value)? {
                    Ok(entry) => entry,
                    Err(reported) => return Some(reported),
                };
                scope.read = true;
                scope.acted = true;
                Some(format!("::{library}::keyed_entry_value({view}, {key})"))
            }
            _ => None,
        }
    }
}

/// A child of a dictionary's entry, `book["a"]["b"]` or `rows["a"][0]`, rooted
/// at an input uses the endpoint family's recursive view, which also represents
/// a missing parent (TIME-1, EXPR-7, END-8). A bound child stays with that
/// family's own read path (ERR-14), and what an atomic holds has no child
/// (TYPE-9). A position of a list or a tuple is this only under an input that
/// is a dictionary: one of another input is the `lists` or `structs` family's.
fn nested_child(emitter: &Emitter, scope: &Scope, child: &Expr) -> bool {
    let (ExprKind::Local(local) | ExprKind::Narrowed(local)) = child.place_root().kind else {
        return false;
    };
    let declared = scope.body.locals[local].ty.omission_removed();
    emitter.role(local) == Role::Input
        && !matches!(declared, Type::Atomic(_))
        && matches!(
            &child.kind,
            ExprKind::Index { base, .. }
                if matches!(base.kind, ExprKind::Index { .. })
                    && (matches!(base.ty, Type::Dict { .. })
                        || matches!(base.ty, Type::List { .. } | Type::Tuple(_))
                            && matches!(declared, Type::Dict { .. }))
        )
}

/// The view of the dictionary input and the C++ of the key, where `read`
/// is the direct entry `book[key]` of a temporal input of a dictionary this
/// family writes; `None` where another family writes the read. Nested entries
/// are answered before this helper.
fn entry_of(
    emitter: &mut Emitter,
    scope: &mut Scope,
    read: &Expr,
) -> Option<Result<(String, String), String>> {
    let ExprKind::Index { base, index } = &read.kind else {
        return None;
    };
    let (local, nested) = root(base)?;
    if emitter.role(local) != Role::Input {
        return None;
    }
    let declared = &scope.body.locals[local].ty;
    if !matches!(declared, Type::Dict { .. }) || schema(emitter, declared).is_none() {
        return None;
    }
    if nested {
        return Some(Err(
            emitter.missing(read.at, "an entry of a dictionary's entry")
        ));
    }
    let view = emitter.view(&scope.body.locals, local)?;
    let key = emitter.expression(scope, index);
    Some(Ok((view, key)))
}

/// The local a chain of indices is rooted at, and whether `base` is
/// itself an index of it.
fn root(base: &Expr) -> Option<(usize, bool)> {
    match &base.kind {
        ExprKind::Local(local) | ExprKind::Narrowed(local) => Some((*local, false)),
        ExprKind::Index { base, .. } => root(base).map(|(local, _)| (local, true)),
        _ => None,
    }
}
