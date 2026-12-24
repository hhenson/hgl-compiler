//! A write after an `invalidate` in one evaluation (TIME-7, core's END-4),
//! where the program shows it: the write and the `invalidate` stand in one
//! handler, every path to the write passes the `invalidate`, and what is
//! written gives the result a value whatever the program decides as it
//! runs. Part of the typing pass ([`super`]), which gives it a node's
//! handlers once they are typed. Any other such write fails as the program
//! runs (`value.write_after_invalidate`), which is the target's work.

use std::collections::HashMap;

use hgl_diagnostics::{Category, Diagnostic, Location};

use crate::hir::{
    self, Argument, BinaryOperator, EndpointOperation, Expr, ExprKind, Hook, Local, LocalId, Stmt,
    UnaryOperator, Value, walk_statements,
};
use crate::program::LocalKind;
use crate::types::{ConstantValue, NamedKind, Type};
use crate::{codes, error};

/// Where a reading of a handler stands: whether a path reaches it, and the
/// `invalidate(out)` that every path to it has passed, where there is one.
#[derive(Clone, Copy)]
struct Path {
    live: bool,
    invalidated: Option<Location>,
    /// Whether a write since then may have left a list of `out` with
    /// positions and no value in them. Until one does, each list that
    /// grows has no position (TYPE-16e).
    resized: bool,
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
                resized: self.resized || other.resized,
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
    node: &'t Node<'t>,
    /// The declared type of each temporal input of the node, and of each
    /// `let` that is given one or a child of one: a write of it may pass
    /// the input on (TIME-7).
    endpoints: HashMap<LocalId, Type>,
    path: Path,
    rejected: Vec<Rejected>,
}

/// What the pass is told of the node.
pub(super) struct Node<'t> {
    pub(super) locals: &'t [Local],
    /// The local that is its injected `out`.
    pub(super) out: LocalId,
    /// Its result.
    pub(super) result: &'t Type,
    /// Whether the result is a `ref`: each write is then a designation,
    /// which always counts as its value (FN-16).
    pub(super) reference: bool,
    /// Its temporal inputs, each with its declared type.
    pub(super) inputs: Vec<(LocalId, Type)>,
    /// The types of a struct's fields, in order; none of any other type.
    pub(super) fields: &'t dyn Fn(&Type) -> Option<Vec<Type>>,
    /// The declared type of the temporal input that a read of an entry of
    /// an argument pack names (FN-19); none where the read names no
    /// temporal input, and unknown where only an instance says which.
    pub(super) entry: &'t dyn Fn(&Expr) -> Option<Type>,
    /// The whole number a position or a size of a delta comes to, by where
    /// it is written, where that is a constant (TYPE-16).
    pub(super) constants: &'t HashMap<Location, Option<i64>>,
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
        resized: false,
    };
    let mut handler = Handler {
        node: &node,
        endpoints: node.inputs.iter().cloned().collect(),
        path: start,
        rejected: Vec::new(),
    };
    for statement in statements {
        if let Stmt::Hook {
            hook: Hook::When,
            condition,
            body,
            ..
        } = statement
        {
            // TIME-3: a later handler of the evaluation may run without the
            // earlier one, so each starts with nothing invalidated.
            handler.path = start;
            // The condition stands in the handler, and the body runs only
            // where it is true (CTRL-9).
            if let Some(condition) = condition {
                handler.path = handler.condition(condition).0;
            }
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
                    // TIME-7: a hook's `var` holds a value.
                    if self.node.locals[*local].kind == LocalKind::Let
                        && let Some(ty) = self.endpoint(value)
                    {
                        self.endpoints.insert(*local, ty);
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
                if *local == self.node.out {
                    let result = self.node.result;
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
                if self.in_out(place) {
                    let ty = self.place(place).unwrap_or_else(|| place.ty.clone());
                    self.write(operator.is_some(), value, &ty, *at);
                    // It may be a position past the end of a list.
                    self.path.resized = true;
                }
            }
            Stmt::Return { value, at } => {
                if let Some(value) = value {
                    self.expression(value);
                    let result = self.node.result;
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
                let mut done = self.path;
                if let Some(condition) = condition {
                    (self.path, done) = self.condition(condition);
                }
                self.statements(body);
                self.path = done.meet(self.path);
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
                    let (met, unmet) = self.condition(condition);
                    self.path = met;
                    self.expression(then);
                    let after = std::mem::replace(&mut self.path, unmet);
                    if let Some(otherwise) = otherwise {
                        self.expression(otherwise);
                    }
                    self.path = self.path.meet(after);
                }
                ExprKind::Binary {
                    operator: BinaryOperator::And | BinaryOperator::Or,
                    ..
                } => {
                    let (met, unmet) = self.condition(part);
                    self.path = met.meet(unmet);
                }
                ExprKind::ListComprehension {
                    sequence, entry, ..
                } => {
                    self.expression(sequence);
                    self.maybe(|handler| handler.expression(entry));
                }
                _ => {
                    if clears(part, self.node.out) {
                        self.path.invalidated = Some(part.at);
                        self.path.resized = false;
                    }
                    // FN-15: a native given a part of `out` may write it.
                    self.path.resized |= match &part.kind {
                        ExprKind::EndpointOf(local) => *local == self.node.out,
                        ExprKind::ChildEndpointOf(child) => self.in_out(child),
                        _ => false,
                    };
                    return Ok(true);
                }
            }
            Ok(false)
        });
    }

    /// Reads `value`, a condition, and gives the path on which it is true
    /// and the one on which it is false: what stands after an `&&` has run
    /// where the whole is true, and after an `||` where it is false
    /// (EXPR-10).
    fn condition(&mut self, value: &Expr) -> (Path, Path) {
        match &value.kind {
            ExprKind::Binary {
                operator: operator @ (BinaryOperator::And | BinaryOperator::Or),
                left,
                right,
                ..
            } => {
                let (met, unmet) = self.condition(left);
                if *operator == BinaryOperator::And {
                    self.path = met;
                    let (both, second) = self.condition(right);
                    (both, unmet.meet(second))
                } else {
                    self.path = unmet;
                    let (second, neither) = self.condition(right);
                    (met.meet(second), neither)
                }
            }
            ExprKind::Unary {
                operator: UnaryOperator::Not,
                operand,
            } => {
                let (met, unmet) = self.condition(operand);
                (unmet, met)
            }
            _ => {
                self.expression(value);
                (self.path, self.path)
            }
        }
    }

    /// Whether `value` is `out` or a place in it.
    fn in_out(&self, value: &Expr) -> bool {
        value.place_root().local_read() == Some(self.node.out)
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
        if self.node.reference || compound || self.gives(value, place) {
            self.rejected.push(Rejected { at, invalidated });
        }
        self.path.resized |= resizes(value);
    }

    /// Whether `value`, written to a place declared as `place`, gives the
    /// place a value whatever the program decides as it runs (TIME-7).
    fn gives(&self, value: &Expr, place: &Type) -> bool {
        self.comes_to_value(value, place, false)
    }

    /// [`Handler::gives`], of `value` or, where `arm`, of what an `if` or a
    /// block comes to, which names no input and so passes none on.
    fn comes_to_value(&self, value: &Expr, place: &Type, arm: bool) -> bool {
        if let Some(arms) = value.kind.branch_values() {
            // CTRL-10: an arm that leaves the handler writes nothing.
            let mut writing = arms.into_iter().filter(|arm| !leaves(arm)).peekable();
            return writing.peek().is_some()
                && writing.all(|value| self.comes_to_value(value, place, true));
        }
        // TYPE-16b: a place that holds a delta takes one whole.
        if matches!(not_null(place), Type::Delta(_)) {
            return true;
        }
        match (&value.kind, not_null(&value.ty)) {
            (ExprKind::Delta { arguments }, Type::Delta(of)) => self.delta_gives(arguments, of),
            // A held delta: only the run says what it names.
            (_, Type::Delta(_)) => false,
            // TYPE-16d: `(1.0, null)` for a `tuple<f64, i64>` is that
            // delta's `updated`, written out or held.
            (kind, Type::Tuple(given)) if is_tuple_delta(given, place) => {
                matches!(kind, ExprKind::Tuple(entries)
                    if self.a_position_gives(entries, not_null(place)))
            }
            _ => arm || !self.passes_on(value, place),
        }
    }

    /// Whether the entry `value` of a delta gives its part, declared as
    /// `part`, a value: null leaves the part as it was (TYPE-16).
    fn part_gives(&self, value: &Expr, part: &Type) -> bool {
        !null_or_nullable(value) && self.gives(value, part)
    }

    /// Whether one of `entries`, the positions of a delta of the tuple
    /// `of`, gives its position a value.
    fn a_position_gives(&self, entries: &[Expr], of: &Type) -> bool {
        let Type::Tuple(positions) = of else {
            return false;
        };
        entries
            .iter()
            .zip(positions)
            .any(|(entry, position)| self.part_gives(entry, position))
    }

    /// Whether the delta of a `T`, `of`, written with `arguments`, gives a
    /// place that is not valid a value (TYPE-16, TIME-7).
    fn delta_gives(&self, arguments: &[Argument], of: &Type) -> bool {
        match of {
            // One that names no change makes it valid and empty.
            Type::Set(_) | Type::Dict { .. } => true,
            Type::List { element, size } => {
                let updated = property(arguments, 0);
                if updated.is_some_and(|entries| self.an_entry_gives(entries, element)) {
                    return true;
                }
                if let Some(size) = size {
                    // One that has no position is valid and empty.
                    return matches!(size.value, ConstantValue::Int(0));
                }
                // Left with no position it is valid and empty. Left with
                // positions and no value in them it is not valid.
                match property(arguments, 2) {
                    None => !self.path.resized && updated.is_none_or(names_no_entry),
                    Some(size) => self.constant(size).is_some_and(|size| {
                        // TYPE-16e: a count below zero drops positions.
                        size == 0 || (size < 0 && !self.path.resized)
                    }),
                }
            }
            // A null is a published value (TYPE-16g).
            Type::Nullable(payload) => {
                property(arguments, 0).is_none_or(|given| self.gives(given, payload))
            }
            Type::Tuple(positions) if positions.is_empty() => true,
            Type::Tuple(_) => property(arguments, 0).is_some_and(|entries| {
                matches!(&entries.kind, ExprKind::Tuple(entries)
                    if self.a_position_gives(entries, of))
            }),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => {
                let fields = (self.node.fields)(of).unwrap_or_default();
                // One with no field is as an empty collection is.
                fields.is_empty()
                    || arguments.iter().any(|argument| {
                        argument
                            .parameter
                            .and_then(|field| fields.get(field))
                            .is_some_and(|field| self.part_gives(&argument.value, field))
                    })
            }
            // An atomic and what else publishes whole.
            _ => true,
        }
    }

    /// Whether `entries`, a list's `updated` written out, give a position
    /// declared as `element` a value: whichever position it is, it is in
    /// the list. EXPR-9: the last entry of a key is the one that counts, so
    /// one does only where each entry after it does as well or is known to
    /// name another position.
    fn an_entry_gives(&self, entries: &Expr, element: &Type) -> bool {
        let ExprKind::Pairs(pairs) = &entries.kind else {
            return false;
        };
        // The positions of the entries read so far, from the last, that
        // give nothing.
        let mut empty: Vec<Option<i64>> = Vec::new();
        pairs.iter().rev().any(|(key, value)| {
            let key = self.constant(key);
            if !self.gives(value, element) {
                empty.push(key);
                return false;
            }
            empty
                .iter()
                .all(|other| key.is_some() && other.is_some() && *other != key)
        })
    }

    /// The whole number that `value`, a position or a size of a delta,
    /// comes to, where it is a constant.
    fn constant(&self, value: &Expr) -> Option<i64> {
        match value.kind {
            ExprKind::Literal(Value::Int(value)) => Some(value),
            _ => self.node.constants.get(&value.at).copied().flatten(),
        }
    }

    /// The declared type of the place `value` in `out`. What a read of it
    /// is typed as is what the place holds (TYPE-9, TYPE-11).
    fn place(&self, value: &Expr) -> Option<Type> {
        self.declared(value, &|root| {
            (root.local_read() == Some(self.node.out)).then(|| self.node.result.clone())
        })
    }

    /// The declared type of the temporal input, or the child of one, that
    /// `value` names by its name or by a `let` given it; none where it names
    /// none.
    fn endpoint(&self, value: &Expr) -> Option<Type> {
        self.declared(value, &|root| match &root.kind {
            ExprKind::PackEntry { .. } | ExprKind::DeferredPackRead => (self.node.entry)(root),
            _ => self.endpoints.get(&root.named_local()?).cloned(),
        })
    }

    /// The declared type of what `value` reads from the root whose declared
    /// type `root` gives. TIME-9: an atomic, a window and a `T?` have no
    /// child; what is read from one is a value.
    fn declared(&self, value: &Expr, root: &dyn Fn(&Expr) -> Option<Type>) -> Option<Type> {
        match &value.kind {
            ExprKind::Field { base, member } => match self.declared(base, root)? {
                ty @ Type::Named {
                    kind: NamedKind::Struct,
                    ..
                } => Some(
                    (self.node.fields)(&ty)
                        .and_then(|fields| fields.get(*member).cloned())
                        .unwrap_or(Type::Unknown),
                ),
                ty => undeclared(&ty),
            },
            ExprKind::Index { base, index } => match self.declared(base, root)? {
                Type::List { element: child, .. } | Type::Dict { value: child, .. } => Some(*child),
                Type::Tuple(positions) => {
                    let position = match index.kind {
                        ExprKind::Literal(Value::Int(position)) => usize::try_from(position).ok(),
                        _ => None,
                    };
                    Some(
                        position
                            .and_then(|position| positions.get(position).cloned())
                            .unwrap_or(Type::Unknown),
                    )
                }
                ty => undeclared(&ty),
            },
            ExprKind::CheckedChild { read, .. } => self.declared(read, root),
            ExprKind::PresentChild(inner)
            | ExprKind::CheckedWhole(inner)
            | ExprKind::CheckedWindow(inner)
            | ExprKind::ChildEndpointOf(inner) => self.declared(inner, root),
            ExprKind::BoundChild(local) => Some(match &self.node.locals[*local].ty {
                Type::Endpoint(payload) => payload.as_ref().clone(),
                _ => Type::Unknown,
            }),
            _ => root(value),
        }
    }

    /// Whether `value` may be an input passed on, which writes the delta the
    /// input received and nothing where it received none (TIME-7): it names
    /// an input whose type has children, membership or arrivals, and the
    /// place has that type or the nullable of it. A type that an instance
    /// gives may be such a one.
    fn passes_on(&self, value: &Expr, place: &Type) -> bool {
        let Some(input) = self.endpoint(value) else {
            return false;
        };
        let open = |ty: &Type| ty.any_part(&unsettled, &|_| false);
        let relayed = matches!(
            not_null(&input),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } | Type::Tuple(_)
                | Type::List { .. }
                | Type::Dict { .. }
                | Type::Set(_)
                | Type::RollingWindow { .. }
        );
        unsettled(not_null(&input))
            || (relayed
                && (input == *place
                    || matches!(place, Type::Nullable(payload) if **payload == input)
                    || open(&input)
                    || open(place)))
    }
}

/// Whether only an instance of the declaration says what `ty` is (GEN-7).
fn unsettled(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Unknown | Type::Parameter { .. } | Type::PackMember { .. }
    )
}

/// What a read from an endpoint of `ty`, which has no child, names: nothing
/// known where the type is not.
fn undeclared(ty: &Type) -> Option<Type> {
    unsettled(ty).then_some(Type::Unknown)
}

/// The property of a delta at `position`, which an argument names (`hir`);
/// none where it is left out or null, which are one (TYPE-16).
fn property(arguments: &[Argument], position: usize) -> Option<&Expr> {
    arguments
        .iter()
        .find(|argument| argument.parameter == Some(position))
        .map(|argument| &argument.value)
        .filter(|value| !null(value))
}

/// Whether `entries`, written out, hold none.
fn names_no_entry(entries: &Expr) -> bool {
    match &entries.kind {
        ExprKind::Pairs(pairs) => pairs.is_empty(),
        ExprKind::Sequence(entries) => entries.is_empty(),
        _ => false,
    }
}

/// Whether `value`, an arm of an `if` or a block, leaves the handler on
/// every path, and so comes to no value (CTRL-10).
fn leaves(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Block { value: None, .. } => true,
        ExprKind::Block {
            value: Some(value), ..
        } => leaves(value),
        ExprKind::If {
            then,
            otherwise: Some(otherwise),
            ..
        } => leaves(then) && leaves(otherwise),
        _ => false,
    }
}

/// Whether a write of `value` may leave a list with positions that hold no
/// value: any may, but a delta written out that moves no list's size.
fn resizes(value: &Expr) -> bool {
    if let Some(arms) = value.kind.branch_values() {
        return arms.into_iter().any(resizes);
    }
    match &value.kind {
        ExprKind::Literal(_) => false,
        ExprKind::Tuple(entries) => entries.iter().any(resizes),
        ExprKind::Delta { arguments } => {
            let list = matches!(&value.ty, Type::Delta(of)
                if matches!(**of, Type::List { size: None, .. }));
            if list {
                property(arguments, 2).is_some()
                    || property(arguments, 0).is_some_and(|entries| !names_no_entry(entries))
            } else {
                arguments.iter().any(|argument| match &argument.value.kind {
                    ExprKind::Pairs(pairs) => pairs.iter().any(|(_, value)| resizes(value)),
                    _ => resizes(&argument.value),
                })
            }
        }
        _ => true,
    }
}

/// The type `ty` is without a `?` around it.
fn not_null(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(payload) => payload,
        other => other,
    }
}

/// Whether a tuple whose positions are `given` is no value of the tuple
/// `place` but its delta's `updated`, as a `tuple<f64?, i64?>` is for a
/// `tuple<f64, i64>` (TYPE-16d).
fn is_tuple_delta(given: &[Type], place: &Type) -> bool {
    let Type::Tuple(positions) = not_null(place) else {
        return false;
    };
    given
        .iter()
        .zip(positions)
        .any(|(given, position)| match (given, position) {
            (Type::Nullable(_), position) if !matches!(position, Type::Nullable(_)) => true,
            (given, position) => match not_null(given) {
                Type::Delta(_) => !matches!(not_null(position), Type::Delta(_)),
                Type::Tuple(given) => is_tuple_delta(given, position),
                _ => false,
            },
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
