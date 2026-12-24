//! A write after an `invalidate` in one evaluation (TIME-7, core's END-4),
//! where the program shows it: the write and the `invalidate` stand in one
//! handler, every path to the write passes the `invalidate`, and what is
//! written gives the result a value whatever the program decides as it
//! runs. Part of the typing pass ([`super`]), which gives it a node's
//! handlers once they are typed. Any other such write fails as the program
//! runs (`value.write_after_invalidate`), which is the target's work.

use std::collections::HashSet;

use hgl_diagnostics::{Category, Diagnostic, Location};

use crate::hir::{
    self, Argument, BinaryOperator, EndpointOperation, Expr, ExprKind, Hook, LocalId, Stmt, Value,
    walk_statements,
};
use crate::program::Program;
use crate::types::{ConstantValue, Detail, NamedKind, Type};
use crate::{codes, error};

/// Where a reading of a handler stands: whether a path reaches it, and the
/// `invalidate(out)` that every path to it has passed, where there is one.
#[derive(Clone, Copy)]
struct Path {
    live: bool,
    invalidated: Option<Location>,
}

impl Path {
    /// Where two paths meet: what both of them have. A path that has
    /// returned does not reach it, and takes nothing away.
    fn meet(self, other: Path) -> Path {
        match (self.live, other.live) {
            (false, _) => other,
            (_, false) => self,
            _ => Path {
                live: true,
                invalidated: self.invalidated.filter(|_| other.invalidated.is_some()),
            },
        }
    }
}

/// A write that follows an `invalidate` on every path to it.
struct Rejected {
    at: Location,
    invalidated: Location,
}

/// The reading of one handler.
struct Handler<'t> {
    program: &'t Program,
    /// The node's `out`.
    out: LocalId,
    /// The node's result.
    result: &'t Type,
    /// Whether the result is a `ref`: each write is then a designation,
    /// which always counts as its value (FN-16).
    reference: bool,
    /// The temporal inputs of the node, and each `let` that is given one or
    /// a child of one: a write of it may pass the input on (TIME-7).
    endpoints: HashSet<LocalId>,
    path: Path,
    rejected: Vec<Rejected>,
}

/// What the pass is told of the node.
pub(super) struct Node<'t> {
    pub(super) program: &'t Program,
    /// The local that is its injected `out`.
    pub(super) out: LocalId,
    /// Its result.
    pub(super) result: &'t Type,
    /// Whether the result is a `ref`.
    pub(super) reference: bool,
    /// Its temporal inputs.
    pub(super) inputs: Vec<LocalId>,
}

/// Reports each write to `out` in the hooks `statements` that an
/// `invalidate(out)` precedes on every path to it in its handler
/// (`out.write_after_invalidate`).
pub(super) fn writes_after_invalidate(node: Node<'_>, statements: &[Stmt]) -> Vec<Diagnostic> {
    // Most nodes invalidate nothing.
    let mut invalidates = false;
    walk_statements(statements, &mut |value| {
        invalidates |= clears(value, node.out);
    });
    if !invalidates {
        return Vec::new();
    }
    let start = Path {
        live: true,
        invalidated: None,
    };
    let mut handler = Handler {
        program: node.program,
        out: node.out,
        result: node.result,
        reference: node.reference,
        endpoints: node.inputs.into_iter().collect(),
        path: start,
        rejected: Vec::new(),
    };
    for statement in statements {
        if let Stmt::Hook {
            hook: Hook::When,
            body,
            ..
        } = statement
        {
            // TIME-3: a later handler of the evaluation may run without the
            // earlier one, so each starts with nothing invalidated.
            handler.path = start;
            handler.statements(body);
        }
    }
    handler
        .rejected
        .into_iter()
        .map(|Rejected { at, invalidated }| {
            error(
                Category::Phase,
                codes::OUT_WRITE_AFTER_INVALIDATE,
                at,
                "this gives `out` a value after `invalidate(out)` in the same evaluation"
                    .to_string(),
                "TIME-7",
            )
            .with_related(invalidated, "invalidated here")
            .with_note(
                "one cycle is one change of the result: write the new value alone, which \
                 replaces what `out` held",
            )
        })
        .collect()
}

/// Whether `value` is `invalidate(out)`.
fn clears(value: &Expr, out: LocalId) -> bool {
    matches!(
        &value.kind,
        ExprKind::Endpoint {
            operation: EndpointOperation::Invalidate,
            inputs: Some(inputs),
        } if inputs.contains(&out)
    )
}

impl Handler<'_> {
    fn statements(&mut self, statements: &[Stmt]) {
        for statement in statements {
            self.statement(statement);
        }
    }

    fn statement(&mut self, statement: &Stmt) {
        match statement {
            Stmt::Declare { local, value } => {
                if let Some(value) = value {
                    self.expression(value);
                    if self.names_endpoint(value) {
                        self.endpoints.insert(*local);
                    }
                }
            }
            Stmt::Assign {
                local,
                operator,
                value,
                at,
            } => {
                self.expression(value);
                if *local == self.out {
                    let result = self.result;
                    self.write(operator.is_some(), value, result, *at);
                }
            }
            // A place in `out` is a part of what `invalidate(out)` cleared,
            // whatever its indices are.
            Stmt::AssignPlace {
                place,
                operator,
                value,
                at,
            } => {
                self.expression(place);
                self.expression(value);
                if place.place_root().local_read() == Some(self.out) {
                    self.write(operator.is_some(), value, &place.ty, *at);
                }
            }
            Stmt::Return { value, at } => {
                if let Some(value) = value {
                    self.expression(value);
                    let result = self.result;
                    self.write(false, value, result, *at);
                }
                self.path.live = false;
            }
            Stmt::Expr(value)
            | Stmt::Output { value, .. }
            | Stmt::ChannelStatus { value, .. }
            | Stmt::Assert {
                condition: value, ..
            } => self.expression(value),
            // The body may not run, and its first pass follows what stands
            // before the loop.
            Stmt::For { sequence, body, .. } => {
                self.expression(sequence);
                self.maybe(|handler| handler.statements(body));
            }
            Stmt::While {
                condition, body, ..
            } => {
                if let Some(condition) = condition {
                    self.expression(condition);
                }
                self.maybe(|handler| handler.statements(body));
            }
            // CTRL-6: a selector that no case names fails the run, so no
            // path goes past the `switch` without one of its bodies.
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => {
                self.expression(selector);
                let before = self.path;
                let bodies = cases.iter().map(|case| &case.body).chain(default);
                let mut after: Option<Path> = None;
                for body in bodies {
                    self.path = before;
                    self.statements(body);
                    after = Some(after.map_or(self.path, |met| met.meet(self.path)));
                }
                self.path = after.unwrap_or(before);
            }
            // None of these stands in a handler.
            Stmt::Bind(_)
            | Stmt::Inject { .. }
            | Stmt::Hook { .. }
            | Stmt::AssertRaises { .. }
            | Stmt::Yield { .. }
            | Stmt::Unread { .. } => {}
        }
    }

    /// Reads what may not run at all.
    fn maybe(&mut self, read: impl FnOnce(&mut Self)) {
        let before = self.path;
        read(self);
        self.path = before.meet(self.path);
    }

    /// Reads `value` in the order it is evaluated in. What selects among
    /// its parts, and what holds statements, is read here, and the walker
    /// goes through the rest.
    fn expression(&mut self, value: &Expr) {
        let _: Result<(), ()> = value.walk_nodes_at(1, &mut |node, _| {
            let hir::Node::Expression(part) = node else {
                return Ok(true);
            };
            match &part.kind {
                ExprKind::Block { statements, value } => {
                    self.statements(statements);
                    if let Some(value) = value {
                        self.expression(value);
                    }
                }
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    ..
                } => {
                    self.expression(condition);
                    let before = self.path;
                    self.expression(then);
                    let after = std::mem::replace(&mut self.path, before);
                    if let Some(otherwise) = otherwise {
                        self.expression(otherwise);
                    }
                    self.path = self.path.meet(after);
                }
                ExprKind::Binary {
                    operator: BinaryOperator::And | BinaryOperator::Or,
                    left,
                    right,
                    ..
                } => {
                    self.expression(left);
                    self.maybe(|handler| handler.expression(right));
                }
                ExprKind::ListComprehension {
                    sequence, entry, ..
                } => {
                    self.expression(sequence);
                    self.maybe(|handler| handler.expression(entry));
                }
                _ => {
                    if clears(part, self.out) {
                        self.path.invalidated = Some(part.at);
                    }
                    return Ok(true);
                }
            }
            Ok(false)
        });
    }

    /// A write of `value` to `out` or to a place in it, of type `place`.
    fn write(&mut self, compound: bool, value: &Expr, place: &Type, at: Location) {
        let Some(invalidated) = self.path.invalidated.filter(|_| self.path.live) else {
            return;
        };
        // What is not read, or has an error of its own, is not judged as
        // well (ERR-9).
        if matches!(value.kind, ExprKind::Unread) || (value.ty == Type::Unknown && !null(value)) {
            return;
        }
        // EXPR-18: a compound assignment writes its place and nothing else.
        if self.reference || compound || self.gives(value, place) {
            self.rejected.push(Rejected { at, invalidated });
        }
    }

    /// Whether `value`, written to a place of type `place`, gives the place
    /// a value whatever the program decides as it runs (TIME-7).
    fn gives(&self, value: &Expr, place: &Type) -> bool {
        if let Some(values) = value.kind.branch_values() {
            // A branch with no value has returned.
            return !values.is_empty() && values.iter().all(|value| self.gives(value, place));
        }
        match (&value.kind, &value.ty) {
            (ExprKind::Delta { arguments }, Type::Delta(of)) => self.delta_gives(arguments, of),
            // A held delta: only the run says what it names.
            (_, Type::Delta(_)) => false,
            // TYPE-16d: `(1.0, null)` for a `tuple<f64, i64>` is that
            // delta's `updated`, written out or held.
            (kind, _) if is_tuple_delta(value, place) => {
                matches!(kind, ExprKind::Tuple(entries)
                    if entries.iter().any(|entry| self.part_gives(entry)))
            }
            _ => !self.passes_on(value, place),
        }
    }

    /// Whether the entry `value` of a delta gives its part a value: null
    /// leaves the part as it was (TYPE-16).
    fn part_gives(&self, value: &Expr) -> bool {
        !null_or_nullable(value) && self.gives(value, &value.ty)
    }

    /// Whether the delta of a `T`, `of`, written with `arguments`, gives a
    /// place that is not valid a value (TYPE-16, TIME-7).
    fn delta_gives(&self, arguments: &[Argument], of: &Type) -> bool {
        // A property by its position, which an argument names (`hir`).
        let given = |property: usize| {
            arguments
                .iter()
                .find(|argument| argument.parameter == Some(property))
                .map(|argument| &argument.value)
        };
        match of {
            // One that names no change makes it valid and empty.
            Type::Set(_) | Type::Dict { .. } => true,
            Type::List { size, .. } => {
                let updated = given(0);
                if updated.is_some_and(|entries| self.an_entry_gives(entries)) {
                    return true;
                }
                if let Some(size) = size {
                    // One that has no position is valid and empty.
                    return matches!(size.value, ConstantValue::Int(0));
                }
                // Left with no position it is valid and empty. Left with
                // positions and no value in them it is not valid.
                match given(2) {
                    None => updated.is_none_or(|entries| match &entries.kind {
                        ExprKind::Pairs(pairs) => pairs.is_empty(),
                        ExprKind::Sequence(entries) => entries.is_empty(),
                        _ => false,
                    }),
                    Some(size) => {
                        matches!(size.kind, ExprKind::Literal(Value::Int(size)) if size <= 0)
                    }
                }
            }
            // A null is a published value, and a held payload may be either.
            Type::Nullable(_) => match given(0) {
                Some(payload) if matches!(payload.ty, Type::Delta(_)) => {
                    self.gives(payload, &payload.ty)
                }
                _ => true,
            },
            Type::Tuple(positions) if positions.is_empty() => true,
            Type::Tuple(_) => given(0).is_some_and(|entries| match &entries.kind {
                ExprKind::Tuple(entries) => entries.iter().any(|entry| self.part_gives(entry)),
                _ => self.an_entry_gives(entries),
            }),
            Type::Named {
                kind: NamedKind::Struct,
                module,
                declaration,
                ..
            } => {
                // One with no field is as an empty collection is.
                let details = &self.program.modules[*module].details;
                matches!(details.get(*declaration), Some(Detail::Struct(read)) if read.members.is_empty())
                    || arguments
                        .iter()
                        .any(|argument| self.part_gives(&argument.value))
            }
            // An atomic and what else publishes whole.
            _ => true,
        }
    }

    /// Whether `entries`, written out by position, hold one that gives its
    /// position a value: whichever position it is, it is in the list.
    fn an_entry_gives(&self, entries: &Expr) -> bool {
        matches!(&entries.kind, ExprKind::Pairs(pairs)
            if pairs.iter().any(|(_, value)| self.gives(value, &value.ty)))
    }

    /// Whether `value` names a temporal input, or a child of one, by its
    /// name or by a `let` given it.
    fn names_endpoint(&self, value: &Expr) -> bool {
        let mut part = value;
        loop {
            part = match &part.kind {
                ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => base,
                ExprKind::CheckedChild { read, .. } => read,
                ExprKind::PresentChild(inner)
                | ExprKind::CheckedWhole(inner)
                | ExprKind::CheckedWindow(inner)
                | ExprKind::ChildEndpointOf(inner) => inner,
                ExprKind::BoundChild(_) => return true,
                _ => {
                    return part
                        .named_local()
                        .is_some_and(|local| self.endpoints.contains(&local));
                }
            };
        }
    }

    /// Whether `value` may be an input passed on, which writes the delta the
    /// input received and nothing where it received none (TIME-7).
    fn passes_on(&self, value: &Expr, place: &Type) -> bool {
        matches!(
            not_null(place),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } | Type::Tuple(_)
                | Type::List { .. }
                | Type::Dict { .. }
                | Type::Set(_)
                | Type::RollingWindow { .. }
                | Type::Parameter { .. }
        ) && self.names_endpoint(value)
    }
}

/// The type `ty` is without a `?` around it.
fn not_null(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(payload) => payload,
        other => other,
    }
}

/// Whether `value` is a tuple that the tuple `place` takes as its delta,
/// a `tuple<f64?, i64?>` for a `tuple<f64, i64>` (TYPE-16d).
fn is_tuple_delta(value: &Expr, place: &Type) -> bool {
    let (Type::Tuple(given), Type::Tuple(positions)) = (&value.ty, not_null(place)) else {
        return false;
    };
    given.iter().zip(positions).any(|(given, position)| {
        matches!(given, Type::Nullable(_)) && !matches!(position, Type::Nullable(_))
    })
}

/// Whether `value` is a `null` written.
fn null(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Literal(Value::Null))
}

/// Whether `value` is a null or may be one.
fn null_or_nullable(value: &Expr) -> bool {
    null(value) || matches!(value.ty, Type::Nullable(_))
}
