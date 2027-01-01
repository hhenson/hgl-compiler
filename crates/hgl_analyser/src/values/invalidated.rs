//! A write after an `invalidate` in one evaluation (TIME-7, core's END-4),
//! where the program shows it: the write and the `invalidate` stand in one
//! handler, every path to the write passes the `invalidate`, and what is
//! written gives the result a value whatever the program decides as it
//! runs. Part of the typing pass ([`super`]), which gives it a node's
//! handlers once they are typed. Any other such write fails as the program
//! runs (`value.write_after_invalidate`), which is the target's work.

use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Category, Diagnostic, Location};

use crate::hir::{
    self, Argument, BinaryOperator, EndpointOperation, Expr, ExprKind, Hook, Local, LocalId, Stmt,
    UnaryOperator, Value, walk_statements,
};
use crate::program::LocalKind;
use crate::types::{Argument as GenericArgument, Constant, ConstantValue, NamedKind, Type};
use crate::values::children;
use crate::values::list_extent::{Extent, Key, ListConstant, Step};
use crate::{codes, error};

/// A place that an `invalidate` took the value of: the steps to it from
/// `out`, each known, and none for `out` itself.
#[derive(Clone)]
struct Mark {
    place: Vec<Step>,
    /// Where the `invalidate` is written.
    at: Location,
}

impl Mark {
    /// The steps from the place `steps` lead to down to this one; none where
    /// this is no part of it, or the program does not show that it is.
    fn below(&self, steps: &[Step]) -> Option<&[Step]> {
        leads(steps, &self.place).then(|| &self.place[steps.len()..])
    }

    /// Whether the place that `steps` lead to is this one or a part of it.
    /// Any place is a part of `out`, known or not.
    fn holds(&self, steps: Option<&[Step]>) -> bool {
        self.place.is_empty() || steps.is_some_and(|steps| leads(&self.place, steps))
    }
}

/// Whether the steps `first` are the first ones of `steps`, all known.
fn leads(first: &[Step], steps: &[Step]) -> bool {
    first.len() <= steps.len()
        && first
            .iter()
            .zip(steps)
            .all(|(one, other)| match (one, other) {
                (Step::Position { part: Some(a), .. }, Step::Position { part: Some(b), .. }) => {
                    a == b
                }
                (Step::Dictionary(Some(a)), Step::Dictionary(Some(b))) => {
                    a.value.equals(&b.value) == Some(true)
                }
                _ => false,
            })
}

/// Where a reading of a handler stands: whether a path reaches it, and the
/// places in `out` that every path to it has invalidated.
#[derive(Clone)]
struct Path {
    live: bool,
    invalidated: Vec<Mark>,
    /// The positions that the writes since then have left in each list of
    /// an invalidated place (TYPE-16e): a list with positions and no value in
    /// them is not valid, and one with no position is.
    lists: Extent,
}

impl Path {
    /// Where two paths meet: what both of them have. A path that has
    /// returned does not reach it, and takes nothing away.
    fn meet(self, other: Path) -> Path {
        match (self.live, other.live) {
            (false, _) => other,
            (_, false) => self,
            _ => {
                let mut met = Path {
                    live: true,
                    invalidated: Vec::new(),
                    lists: self.lists.join(&other.lists),
                };
                // A place that one path took is taken on both where the other
                // took it too, or a place that holds it.
                for (marks, others) in [
                    (&self.invalidated, &other.invalidated),
                    (&other.invalidated, &self.invalidated),
                ] {
                    for mark in marks {
                        if others.iter().any(|other| other.holds(Some(&mark.place))) {
                            met.mark(mark.clone());
                        }
                    }
                }
                met
            }
        }
    }

    /// Records `mark`, but where the place is taken already.
    fn mark(&mut self, mark: Mark) {
        if !self
            .invalidated
            .iter()
            .any(|taken| taken.holds(Some(&mark.place)))
        {
            self.invalidated.push(mark);
        }
    }
}

/// A write that follows an `invalidate` on every path to it.
struct Rejected {
    at: Location,
    invalidated: Location,
    /// Whether that was `invalidate(out)`, and not of a place in it.
    whole: bool,
}

/// The reading of one handler.
struct Handler<'t> {
    node: &'t Node<'t>,
    /// The declared type of each temporal input of the node, and of each
    /// `let` that is given one or a child of one: a write of it may pass
    /// the input on (TIME-7).
    endpoints: HashMap<LocalId, Type>,
    path: Path,
    /// What each loop read so far, by where it is written, finds in the
    /// lists at its head: a loop inside another is read again with it.
    heads: HashMap<Location, Extent>,
    /// The passes of loops over packs that the reading stands in.
    passes: Vec<PassKey>,
    rejected: Vec<Rejected>,
}

/// The name of a loop over the keys of a pack, by where it is declared, and
/// the constant it is in one pass (CTRL-16).
type PassKey = (Location, GenericArgument);

/// What the pass is told of the node.
pub(super) struct Node<'t> {
    pub(super) locals: &'t [Local],
    /// The bindings that write a type and so read a value (ERR-14).
    pub(super) typed_lets: &'t HashSet<Location>,
    /// The local that is its injected `out`.
    pub(super) out: LocalId,
    /// Its result.
    pub(super) result: &'t Type,
    /// Whether the result is a `ref`: each write is then a designation,
    /// which always counts as its value (FN-16).
    pub(super) reference: bool,
    /// Temporal inputs with a common declared type, including homogeneous packs.
    pub(super) inputs: &'t HashMap<LocalId, Type>,
    /// Whether the destination may have the input's type or its nullable
    /// form after applying the instance's type arguments (TIME-7).
    pub(super) relay_matches: &'t dyn Fn(Type, &Type) -> bool,
    /// The types of a struct's fields, in order; none of any other type.
    pub(super) fields: &'t dyn Fn(&Type) -> Option<Vec<Type>>,
    /// The declared type of the temporal input that a read of an entry of
    /// an argument pack names (FN-19); none where the read names no
    /// temporal input, and unknown where only an instance says which.
    pub(super) entry: &'t dyn Fn(&Expr) -> Option<Type>,
    /// What a position or a property of a list's delta comes to, by where
    /// it is written, where that is a constant (TYPE-16).
    pub(super) constants: &'t HashMap<Location, Option<ListConstant>>,
    /// END-11: read an index or update key with collection equality, in the
    /// passes of the loops over packs that it stands in.
    pub(super) key: &'t dyn Fn(&Type, &Expr, &[PassKey]) -> Option<Key>,
    /// The key of each pass of a loop over a pack, by where the loop is
    /// (CTRL-16). Its block holds a block for each, in the same order.
    pub(super) pack_loops: &'t HashMap<Location, Vec<PassKey>>,
    /// The position that an index into a value of a type names, where it is
    /// a constant (EXPR-7).
    pub(super) position: &'t dyn Fn(&Type, &Expr) -> Option<i64>,
    /// The exact element count of a tuple whose packs all have fixed length;
    /// `None` when a variable-length pack leaves the tail's slot unresolved
    /// until the concrete instance (GEN-10, TIME-7).
    pub(super) tuple_length: &'t dyn Fn(&[Type]) -> Option<i64>,
}

/// Reports each write in the hooks `statements` that gives `out`, or a place
/// in it, a value where an `invalidate` of that place precedes it on every path
/// to it in its handler (`out.write_after_invalidate`).
pub(super) fn writes_after_invalidate(node: Node<'_>, statements: &[Stmt]) -> Vec<Diagnostic> {
    // Most nodes invalidate nothing.
    let mut invalidates = false;
    walk_statements(statements, &mut |value| {
        invalidates |= clears(value, node.out).is_some();
    });
    if !invalidates {
        return Vec::new();
    }
    let start = Path {
        live: true,
        invalidated: Vec::new(),
        lists: Extent::unknown(),
    };
    let mut handler = Handler {
        node: &node,
        endpoints: node.inputs.clone(),
        path: start.clone(),
        heads: HashMap::new(),
        passes: Vec::new(),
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
            handler.path = start.clone();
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
        .map(
            |Rejected {
                 at,
                 invalidated,
                 whole,
             }| {
                let (message, note) = if whole {
                    (
                        "this gives `out` a value after `invalidate(out)` in the same evaluation",
                        "one cycle is one change of the result: write the new value alone, which \
                         replaces what `out` held",
                    )
                } else {
                    (
                        "this gives a part of `out` a value after `invalidate` took it in the \
                         same evaluation",
                        "one cycle is one change of each part: write the new value alone, which \
                         replaces what the part held",
                    )
                };
                error(
                    Category::Phase,
                    codes::OUT_WRITE_AFTER_INVALIDATE,
                    at,
                    message.to_string(),
                    "TIME-7",
                )
                .with_related(invalidated, "invalidated here")
                .with_note(note)
            },
        )
        .collect()
}

/// What an `invalidate` takes the value of.
enum Cleared<'e> {
    Out,
    /// A place in `out` (END-11).
    Part(&'e Expr),
}

/// What `value` invalidates, where it is an `invalidate` of `out` or of a
/// place in it.
fn clears(value: &Expr, out: LocalId) -> Option<Cleared<'_>> {
    match &value.kind {
        ExprKind::Endpoint {
            operation: EndpointOperation::Invalidate,
            inputs: Some(inputs),
        } if inputs.contains(&out) => Some(Cleared::Out),
        ExprKind::ChildEndpoint {
            operation: EndpointOperation::Invalidate,
            child,
        } if child.place_root().local_read() == Some(out) => Some(Cleared::Part(child)),
        _ => None,
    }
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
                    // TIME-7, ERR-14: only an inferred `let` holds the endpoint.
                    let binding = &self.node.locals[*local];
                    if binding.kind == LocalKind::Let
                        && !self.node.typed_lets.contains(&binding.at)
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
                    self.write(operator.is_some(), value, result, Some(&[]), *at);
                }
            }
            // A place in `out` is a part of what an `invalidate` of `out`, or
            // of a place that holds it, cleared.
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
                    let steps = self.steps(place);
                    self.write(operator.is_some(), value, &ty, steps.as_deref(), *at);
                }
            }
            Stmt::Return { value, at } => {
                if let Some(value) = value {
                    self.expression(value);
                    let result = self.node.result;
                    self.write(false, value, result, Some(&[]), *at);
                }
                self.path.live = false;
            }
            Stmt::Expr(value)
            | Stmt::Output { value, .. }
            | Stmt::ChannelStatus { value, .. }
            | Stmt::Assert {
                condition: value, ..
            } => self.expression(value),
            Stmt::For {
                sequence, body, at, ..
            } => {
                self.expression(sequence);
                self.repeated(*at, &|handler| {
                    let done = handler.path.clone();
                    handler.statements(body);
                    done
                });
            }
            Stmt::While {
                condition,
                body,
                at,
            } => self.repeated(*at, &|handler| {
                let mut done = handler.path.clone();
                if let Some(condition) = condition {
                    (handler.path, done) = handler.condition(condition);
                }
                handler.statements(body);
                done
            }),
            // CTRL-6: a selector that no case names fails the run, so no
            // path goes past the `switch` without one of its bodies.
            Stmt::Switch {
                selector,
                cases,
                default,
                covered,
                ..
            } => {
                self.expression(selector);
                let before = self.path.clone();
                let bodies = cases.iter().map(|case| &case.body).chain(default);
                let mut after: Option<Path> = None;
                for (index, body) in bodies.enumerate() {
                    self.path = before.clone();
                    self.statements(body);
                    // TIME-7, CTRL-6: diagnose the default itself even
                    // when only a named case can reach the next write.
                    if *covered && index == cases.len() {
                        continue;
                    }
                    let ended = self.path.clone();
                    after = Some(match after {
                        Some(met) => met.meet(ended),
                        None => ended,
                    });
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

    /// Reads the loop at `at`, which runs any number of times, or not at
    /// all. `pass` reads it once, from the path that reaches its head, and
    /// gives the path that leaves the loop there.
    ///
    /// The first pass follows what stands before the loop, so an
    /// `invalidate` in the body is before no write of its own next pass. A
    /// later pass finds the lists as the one before it left them, so the
    /// body is read until what the head holds is what every pass finds.
    ///
    /// That ends: each reading but the last forgets, for good, a list's
    /// exact size, its upper bound or what is known of its parts. The body names a
    /// finite number of lists. A loop inside another is read again in each
    /// reading of the outer one, which finds no more known than the one
    /// before it did. So the inner one starts from the head it came to, and
    /// what it forgets it forgets once, however deep the loops stand.
    fn repeated(&mut self, at: Location, pass: &dyn Fn(&mut Self) -> Path) {
        let mut head = self.path.clone();
        if let Some(lists) = self.heads.get(&at).filter(|_| head.live) {
            head.lists = head.lists.join(lists);
        }
        let found = self.rejected.len();
        loop {
            self.path = head.clone();
            let done = pass(self);
            let ended = std::mem::replace(&mut self.path, done);
            if !head.live {
                return;
            }
            let lists = if ended.live {
                head.lists.widen(&ended.lists)
            } else {
                head.lists.clone()
            };
            if lists == head.lists {
                self.heads.insert(at, lists);
                return;
            }
            // What this reading rejected may not hold in a later pass.
            self.rejected.truncate(found);
            head.lists = lists;
        }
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
                ExprKind::Block {
                    statements, value, ..
                } => {
                    match self.node.pack_loops.get(&part.at) {
                        // A pass is at the place of its loop, and is read here
                        // again with the loop's name in place.
                        Some(keys) if !self.in_pass(keys) => {
                            for (pass, key) in statements.iter().zip(keys) {
                                self.passes.push(key.clone());
                                self.statement(pass);
                                self.passes.pop();
                            }
                        }
                        _ => self.statements(statements),
                    }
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
                    self.path = self.path.clone().meet(after);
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
                    self.repeated(part.at, &|handler| {
                        let done = handler.path.clone();
                        handler.expression(entry);
                        done
                    });
                }
                _ => {
                    if let Some(cleared) = clears(part, self.node.out) {
                        let place = match cleared {
                            Cleared::Out => Some(Vec::new()),
                            Cleared::Part(child) => self.steps(child),
                        };
                        match &place {
                            Some(place) => self.path.lists.clear(place),
                            None => self.path.lists = Extent::unknown(),
                        }
                        // One that only the run tells is left to the run.
                        if let Some(place) = place.filter(|place| {
                            place.iter().all(|step| {
                                matches!(
                                    step,
                                    Step::Position {
                                        part: Some(0..),
                                        ..
                                    } | Step::Dictionary(Some(_))
                                )
                            })
                        }) {
                            self.path.mark(Mark { place, at: part.at });
                        }
                    }
                    // FN-15: a native given a part of `out` may write it.
                    match &part.kind {
                        ExprKind::EndpointOf(local) if *local == self.node.out => {
                            self.path.lists = Extent::unknown();
                        }
                        ExprKind::ChildEndpointOf(child) if self.in_out(child) => {
                            let steps = self.steps(child);
                            self.leave(steps.as_deref(), Extent::unknown());
                        }
                        _ => {}
                    }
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
                (self.path.clone(), self.path.clone())
            }
        }
    }

    /// Whether `value` is `out` or a place in it.
    fn in_out(&self, value: &Expr) -> bool {
        value.place_root().local_read() == Some(self.node.out)
    }

    /// The steps from `out` to the place `value` in it; none where they are
    /// not read here.
    fn steps(&self, value: &Expr) -> Option<Vec<Step>> {
        let (base, step) = match &value.kind {
            ExprKind::Field { base, member } => (
                base,
                Step::Position {
                    part: i64::try_from(*member).ok(),
                    grows: false,
                },
            ),
            ExprKind::Index { base, index } => {
                let of = self.parent(base, &|root| self.result(root))?;
                let step = match &of {
                    Type::List { .. } | Type::Tuple(_) => Step::Position {
                        part: self.position(&of, index),
                        grows: matches!(of, Type::List { size: None, .. }),
                    },
                    Type::Dict { key, .. } => Step::Dictionary(self.key(key, index)),
                    _ => return None,
                };
                (base, step)
            }
            // TYPE-9: the places of a nullable are those of its V.
            ExprKind::CheckedChild { read, .. } | ExprKind::NullRead { value: read, .. } => {
                return self.steps(read);
            }
            ExprKind::PresentChild(inner)
            | ExprKind::ProvedStruct(inner)
            | ExprKind::CheckedWhole(inner)
            | ExprKind::CheckedWindow(inner)
            | ExprKind::ChildEndpointOf(inner) => return self.steps(inner),
            _ => return (value.local_read() == Some(self.node.out)).then(Vec::new),
        };
        let mut steps = self.steps(base)?;
        steps.push(step);
        Some(steps)
    }

    /// Whether the reading stands in a pass of the loop with these `keys`.
    fn in_pass(&self, keys: &[PassKey]) -> bool {
        keys.first()
            .is_some_and(|(name, _)| self.passes.iter().any(|(at, _)| at == name))
    }

    /// The constant that `index` is as a key of the type `of`, in this pass.
    fn key(&self, of: &Type, index: &Expr) -> Option<Key> {
        (self.node.key)(of, index, &self.passes)
    }

    /// The position that `index`, a constant, names in a value of the type
    /// `of`: one below zero counts from a list's end (EXPR-7), and stays below
    /// zero where the type does not say how many positions there are.
    fn position(&self, of: &Type, index: &Expr) -> Option<i64> {
        let at = match &index.kind {
            ExprKind::Literal(Value::Int(position)) => *position,
            _ => (self.node.position)(of, index)?,
        };
        let count = match of {
            Type::List {
                size: Some(size), ..
            } => match size.value {
                ConstantValue::Int(size) if size >= 0 => Some(size),
                _ => None,
            },
            Type::Tuple(elements) => (self.node.tuple_length)(elements),
            _ => None,
        };
        Some(match count {
            Some(count) if at < 0 => at.checked_add(count).filter(|&pos| pos >= 0).unwrap_or(at),
            _ => at,
        })
    }

    /// The place at `steps` in `out` is left with `lists`; any place is
    /// where they are not known.
    fn leave(&mut self, steps: Option<&[Step]>, lists: Extent) {
        match steps {
            Some(steps) => self.path.lists.set(steps, lists),
            None => self.path.lists = Extent::unknown(),
        }
    }

    /// A write of `value` to the place in `out` that `steps` lead to, of
    /// type `place`.
    fn write(
        &mut self,
        compound: bool,
        value: &Expr,
        place: &Type,
        steps: Option<&[Step]>,
        at: Location,
    ) {
        if !self.path.live || self.path.invalidated.is_empty() {
            return;
        }
        // What is not read, or has an error of its own, is not judged as
        // well (ERR-9).
        if matches!(value.kind, ExprKind::Unread) || (value.ty == Type::Unknown && !null(value)) {
            return;
        }
        let held = match steps {
            Some(steps) => self.path.lists.at(steps),
            None => Extent::unknown(),
        };
        let broken = self.path.invalidated.iter().find(|mark| {
            if mark.holds(steps) {
                // EXPR-18: a compound assignment writes its place and nothing
                // else.
                self.node.reference || compound || self.gives(value, place, &held)
            } else {
                // END-4: "a write to an enclosing whole where it supplies
                // that value".
                !compound
                    && steps
                        .and_then(|steps| mark.below(steps))
                        .is_some_and(|below| self.supplies(value, place, &held, below, false))
            }
        });
        if let Some(mark) = broken {
            self.rejected.push(Rejected {
                at,
                invalidated: mark.at,
                whole: mark.place.is_empty(),
            });
        }
        let left = self.left(value, place, held);
        self.leave(steps, left);
    }

    /// Whether `value`, written to a place declared as `place`, gives the
    /// place a value whatever the program decides as it runs (TIME-7).
    /// `held` is what the place's lists hold.
    fn gives(&self, value: &Expr, place: &Type, held: &Extent) -> bool {
        self.supplies(value, place, held, &[], false)
    }

    /// Whether `value`, written to a place declared as `place`, gives the
    /// place that `below` leads to from there a value whatever the program
    /// decides as it runs. An empty path leads to the written place itself.
    /// `held` is what the written place's lists hold. With `arm`, `value` is
    /// what an `if` or a block comes to, which names no input and so passes
    /// none on.
    fn supplies(
        &self,
        value: &Expr,
        place: &Type,
        held: &Extent,
        below: &[Step],
        arm: bool,
    ) -> bool {
        if let Some(arms) = value.kind.branch_values() {
            // CTRL-10: an arm that leaves the handler writes nothing.
            let mut writing = arms.into_iter().filter(|arm| !leaves(arm)).peekable();
            return writing.peek().is_some()
                && writing.all(|value| self.supplies(value, place, held, below, true));
        }
        let Some((step, rest)) = below.split_first() else {
            // TYPE-16b: a place that holds a delta takes one whole.
            if matches!(not_null(place), Type::Delta(_)) {
                return true;
            }
            return match (&value.kind, not_null(&value.ty)) {
                (ExprKind::Delta { arguments }, Type::Delta(of)) => {
                    self.delta_gives(arguments, of, held)
                }
                // A held delta: only the run says what it names.
                (_, Type::Delta(_)) => false,
                _ => arm || !self.passes_on(value, place),
            };
        };
        // TYPE-16g: the delta of a nullable gives what its `value` gives the V,
        // and one with none is a null.
        if let (ExprKind::Delta { arguments }, Type::Delta(of)) = (&value.kind, not_null(&value.ty))
            && let Type::Nullable(payload) = of.as_ref()
        {
            return property(arguments, 0)
                .is_some_and(|given| self.supplies(given, payload, held, below, false));
        }
        match (&value.kind, not_null(&value.ty)) {
            (ExprKind::Delta { arguments }, Type::Delta(of)) => match step {
                Step::Dictionary(Some(wanted)) => {
                    let part = held.part(wanted.slot);
                    self.dictionary_supplies(arguments, of, wanted, &part, rest)
                }
                Step::Position { part: Some(at), .. } => self
                    .entry_at(arguments, of, held, *at)
                    .is_some_and(|(entry, part)| {
                        !null_or_nullable(entry)
                            && self.supplies(entry, &part, &held.part(Some(*at)), rest, false)
                    }),
                _ => false,
            },
            // A held delta: only the run says what it names.
            (_, Type::Delta(_)) => false,
            // A complete value gives one to each part that its type always
            // has. Growing lists and dictionaries may omit any given entry,
            // so whole writes of them are left to the run. A null gives no
            // part of a V a value (TIME-9).
            _ => {
                !null_or_nullable(value)
                    && self.always_has(place, below)
                    && (arm || !self.passes_on(value, place))
            }
        }
    }

    /// Whether every V of `ty`, a V or a `V?`, has the part that `below` leads
    /// to (TIME-7): no growing list, dictionary or nullable part on the way to
    /// it may leave it out.
    fn always_has(&self, ty: &Type, below: &[Step]) -> bool {
        let Some((step, rest)) = below.split_first() else {
            return true;
        };
        let Step::Position { part, grows: false } = step else {
            return false;
        };
        if rest.is_empty() {
            return true;
        }
        let at = part.and_then(|at| usize::try_from(at).ok());
        let part = match not_null(ty) {
            Type::List { element, .. } => Some(element.as_ref().clone()),
            Type::Tuple(positions) => at.and_then(|at| positions.get(at).cloned()),
            of @ Type::Named {
                kind: NamedKind::Struct,
                ..
            } => at.and_then(|at| (self.node.fields)(of)?.get(at).cloned()),
            _ => None,
        }
        .unwrap_or(Type::Unknown);
        !matches!(part, Type::Nullable(_)) && self.always_has(&part, rest)
    }

    /// END-11, EXPR-9: the last update for this key wins. Each
    /// possible replacement must supply the place, and one update
    /// must name the key for certain.
    fn dictionary_supplies(
        &self,
        arguments: &[Argument],
        of: &Type,
        wanted: &Key,
        held: &Extent,
        rest: &[Step],
    ) -> bool {
        let Type::Dict { key, value } = of else {
            return false;
        };
        let Some(entries) = property(arguments, 0).and_then(pairs) else {
            return false;
        };
        for (index, entry) in entries.iter().rev() {
            let same = self
                .key(key, index)
                .and_then(|k| k.value.equals(&wanted.value));
            if same == Some(false) {
                continue;
            }
            if !self.supplies(entry, value, held, rest, false) {
                return false;
            }
            if same == Some(true) {
                return true;
            }
        }
        false
    }

    /// What the delta of a `T`, `of`, written with `arguments`, gives the part
    /// at `at`, with the part's declared type; none where it names no entry for
    /// it, or the program does not show which.
    fn entry_at<'e>(
        &self,
        arguments: &'e [Argument],
        of: &Type,
        held: &Extent,
        at: i64,
    ) -> Option<(&'e Expr, Type)> {
        match of {
            Type::Tuple(positions) => {
                let ExprKind::Tuple(entries) = &property(arguments, 0)?.kind else {
                    return None;
                };
                let at = usize::try_from(at).ok()?;
                Some((entries.get(at)?, positions.get(at)?.clone()))
            }
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => {
                let field = usize::try_from(at).ok()?;
                let value = arguments
                    .iter()
                    .find(|argument| argument.parameter == Some(field))
                    .map(|argument| &argument.value)?;
                Some((value, (self.node.fields)(of)?.get(field)?.clone()))
            }
            Type::List { element, size } => {
                let entries = self.property(arguments, 0)?;
                let left = self.list_size_after_delta(arguments, size.as_ref(), held);
                if !self.entries_fit(arguments, entries, left) {
                    return None;
                }
                // EXPR-9: the last entry of a key is the one that counts, and
                // one whose key only the run says may be that.
                for (key, value) in pairs(entries)?.iter().rev() {
                    if self.constant(key)? == at {
                        return Some((value, element.as_ref().clone()));
                    }
                }
                None
            }
            _ => None,
        }
    }

    /// Whether the entry `value` of a delta gives its part, declared as
    /// `part`, a value: null leaves the part as it was (TYPE-16).
    fn part_gives(&self, value: &Expr, part: &Type, held: &Extent) -> bool {
        !null_or_nullable(value) && self.gives(value, part, held)
    }

    /// Whether one of `entries`, the positions of a delta of the tuple
    /// `of`, gives its position a value.
    fn a_position_gives(&self, entries: &[Expr], of: &Type, held: &Extent) -> bool {
        let Type::Tuple(positions) = of else {
            return false;
        };
        (0..)
            .zip(entries.iter().zip(positions))
            .any(|(at, (entry, position))| self.part_gives(entry, position, &held.part(Some(at))))
    }

    /// Whether the delta of a `T`, `of`, written with `arguments`, gives a
    /// place that is not valid a value (TYPE-16, TIME-7).
    fn delta_gives(&self, arguments: &[Argument], of: &Type, held: &Extent) -> bool {
        match of {
            // One that names no change makes it valid and empty.
            Type::Set(_) | Type::Dict { .. } => true,
            Type::List { element, size } => {
                let left = self.list_size_after_delta(arguments, size.as_ref(), held);
                match self.property(arguments, 0) {
                    Some(entries) if !pairs(entries).is_some_and(<[_]>::is_empty) => {
                        self.entries_fit(arguments, entries, left)
                            && self.an_entry_gives(entries, element, held)
                    }
                    // Left with no position it is valid and empty. Left with
                    // positions and no value in them it is not.
                    _ => left == Some(0),
                }
            }
            // A null is a published value (TYPE-16g).
            Type::Nullable(payload) => {
                property(arguments, 0).is_none_or(|given| self.gives(given, payload, held))
            }
            Type::Tuple(positions) if positions.is_empty() => true,
            Type::Tuple(_) => property(arguments, 0).is_some_and(|entries| {
                matches!(&entries.kind, ExprKind::Tuple(entries)
                    if self.a_position_gives(entries, of, held))
            }),
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => {
                let fields = (self.node.fields)(of).unwrap_or_default();
                // One with no field is as an empty collection is.
                fields.is_empty()
                    || field_entries(arguments, &fields).any(|(at, value, field)| {
                        self.part_gives(value, field, &held.part(Some(at)))
                    })
            }
            // An atomic and what else publishes whole.
            _ => true,
        }
    }

    /// The known size after a list delta. Only a growing list can resize.
    fn list_size_after_delta(
        &self,
        arguments: &[Argument],
        size: Option<&Constant>,
        held: &Extent,
    ) -> Option<i64> {
        match size {
            Some(size) => match size.value {
                ConstantValue::Int(size) => Some(size),
                _ => None,
            },
            None => self.resized(arguments, held.clone()).size(),
        }
    }

    /// Whether the positions that `entries`, the `updated` of a list's
    /// delta written with `arguments`, names are in the list, which the
    /// delta leaves with `left` positions, where that is known. A delta that
    /// updates one outside the size it gives publishes nothing: its
    /// publication fails (`value.index_out_of_range`, TYPE-16f), so it is
    /// left to the run where the program does not show that they fit.
    fn entries_fit(&self, arguments: &[Argument], entries: &Expr, left: Option<i64>) -> bool {
        let Some(left) = left else {
            // With no size given, the list grows to hold them (TYPE-16e).
            return self.property(arguments, 2).is_none();
        };
        // A position that only the run says is taken to be in a list that
        // has any.
        left > 0
            && pairs(entries).is_none_or(|pairs| {
                pairs
                    .iter()
                    .all(|(key, _)| self.constant(key).is_none_or(|at| (0..left).contains(&at)))
            })
    }

    /// Whether `entries`, a list's `updated` written out, give a position
    /// declared as `element` a value: whichever position it is, it is in
    /// the list ([`Handler::entries_fit`]). EXPR-9: the last entry of a key is the one that counts, so
    /// one does only where each entry after it does as well or is known to
    /// name another position.
    fn an_entry_gives(&self, entries: &Expr, element: &Type, held: &Extent) -> bool {
        let ExprKind::Pairs(pairs) = &entries.kind else {
            return false;
        };
        // The positions of the entries read so far, from the last, that
        // give nothing.
        let mut empty: Vec<Option<i64>> = Vec::new();
        pairs.iter().rev().any(|(key, value)| {
            let key = self.constant(key);
            if !self.gives(value, element, &held.part(key)) {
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
        match (&value.kind, self.node.constants.get(&value.at)) {
            (ExprKind::Literal(Value::Int(value)), _)
            | (_, Some(Some(ListConstant::Int(value)))) => Some(*value),
            _ => None,
        }
    }

    /// The property of a list's delta at `position`, which an argument
    /// names. One whose constant is null is as one left out (TYPE-16d).
    fn property<'e>(&self, arguments: &'e [Argument], position: usize) -> Option<&'e Expr> {
        property(arguments, position)
            .filter(|value| self.node.constants.get(&value.at) != Some(&Some(ListConstant::Null)))
    }

    /// What a write of `value` to a place declared as `place` leaves its
    /// lists with, which were as `held` says.
    fn left(&self, value: &Expr, place: &Type, held: Extent) -> Extent {
        if let Some(arms) = value.kind.branch_values() {
            // An `if` with no `else` may write nothing.
            let start = matches!(
                value.kind,
                ExprKind::If {
                    otherwise: None,
                    ..
                }
            )
            .then(|| held.clone());
            return arms
                .into_iter()
                .filter(|arm| !leaves(arm))
                .map(|arm| self.left(arm, place, held.clone()))
                .chain(start)
                .reduce(|met, arm| met.join(&arm))
                .unwrap_or(held);
        }
        match (&value.kind, not_null(&value.ty)) {
            // TYPE-16b: a place that holds a delta takes one whole.
            _ if matches!(not_null(place), Type::Delta(_)) => Extent::unknown(),
            // Null leaves the place as it was, but where it is its value.
            (ExprKind::Literal(Value::Null), _) if !matches!(place, Type::Nullable(_)) => held,
            (ExprKind::Delta { arguments }, Type::Delta(of)) => {
                let left = self.delta_leaves(arguments, of, held);
                match of.as_ref() {
                    Type::List { size: None, .. } => {
                        let size = left.size();
                        left.after_list_delta(size)
                    }
                    Type::List {
                        size: Some(size), ..
                    } => {
                        let size = self.list_size_after_delta(arguments, Some(size), &left);
                        left.after_list_delta(size)
                    }
                    _ => left.after_other_delta(),
                }
            }
            _ => Extent::unknown(),
        }
    }

    /// Records in `held` what the entry `value` of a delta leaves its part
    /// at `at` with, which is declared as `part`.
    fn part_left(&self, held: &mut Extent, at: i64, value: &Expr, part: &Type) {
        let before = held.part(Some(at));
        let mut after = self.left(value, part, before.clone());
        if null_or_nullable(value) {
            after = after.join(&before);
        }
        held.put(at, after);
    }

    /// [`Handler::left`], of `entries`, the positions of a delta of the
    /// tuple `of`.
    fn positions_leave(&self, entries: &[Expr], of: &Type, mut held: Extent) -> Extent {
        if let Type::Tuple(positions) = of {
            for (at, (entry, position)) in (0..).zip(entries.iter().zip(positions)) {
                self.part_left(&mut held, at, entry, position);
            }
        }
        held
    }

    /// [`Handler::left`], of the delta of a `T`, `of`, written with
    /// `arguments`.
    fn delta_leaves(&self, arguments: &[Argument], of: &Type, held: Extent) -> Extent {
        match of {
            Type::Dict { key, value } => {
                let mut held = held;
                // TYPE-16h: a removal may drop an entry, but cannot
                // change a list that was already empty.
                if property(arguments, 1).is_some() {
                    held.may_drop();
                }
                let Some(entries) = property(arguments, 0) else {
                    return held;
                };
                let Some(entries) = pairs(entries) else {
                    return Extent::unknown();
                };
                let before = held.clone();
                for (index, entry) in entries {
                    let Some(at) = self.key(key, index).and_then(|k| k.slot) else {
                        held.forget_parts();
                        continue;
                    };
                    // EXPR-9: a later definite update replaces any
                    // earlier one and applies to the original entry.
                    let after = self.left(entry, value, before.part(Some(at)));
                    held.put(at, after);
                }
                held
            }
            Type::List { element, size } => {
                let mut held = match size {
                    Some(_) => held,
                    None => self.resized(arguments, held),
                };
                // TYPE-16h: empty removals and removals of unset positions
                // do nothing. A removal can affect only the position it names.
                match self.property(arguments, 1).map(|removed| &removed.kind) {
                    Some(ExprKind::Sequence(entries)) => {
                        for entry in entries {
                            let Some(at) = self.constant(entry) else {
                                held.may_remove_any();
                                break;
                            };
                            held.may_remove(at);
                        }
                    }
                    Some(_) => held.may_remove_any(),
                    None => {}
                }
                let Some(entries) = self.property(arguments, 0) else {
                    return held;
                };
                let Some(pairs) = pairs(entries) else {
                    held.forget_parts();
                    return held;
                };
                let before = held.clone();
                for (key, value) in pairs {
                    let Some(at) = self.constant(key) else {
                        held.forget_parts();
                        return held;
                    };
                    // EXPR-9: the last entry of a key is the one that counts.
                    held.put(at, before.part(Some(at)));
                    self.part_left(&mut held, at, value, element);
                }
                held
            }
            Type::Nullable(payload) => match property(arguments, 0) {
                Some(given) => self.left(given, payload, held),
                None => Extent::unknown(),
            },
            Type::Tuple(_) => match property(arguments, 0).map(|entries| &entries.kind) {
                None => held,
                Some(ExprKind::Tuple(entries)) => self.positions_leave(entries, of, held),
                Some(_) => Extent::unknown(),
            },
            Type::Named {
                kind: NamedKind::Struct,
                ..
            } => {
                let fields = (self.node.fields)(of).unwrap_or_default();
                let mut held = held;
                for (at, value, field) in field_entries(arguments, &fields) {
                    self.part_left(&mut held, at, value, field);
                }
                held
            }
            _ => Extent::unknown(),
        }
    }

    /// `held` with the positions that the delta of a list that grows,
    /// written with `arguments`, leaves it (TYPE-16e).
    fn resized(&self, arguments: &[Argument], mut held: Extent) -> Extent {
        if let Some(size) = self.property(arguments, 2) {
            match self.constant(size) {
                Some(count) if count < 0 => held.reduce(count),
                size => held.resize(size),
            }
        } else if let Some(entries) = self.property(arguments, 0) {
            match pairs(entries) {
                Some(pairs) => {
                    for (key, _) in pairs {
                        held.grow(self.constant(key));
                    }
                }
                None => held.grow(None),
            }
        }
        held
    }

    /// The declared type of the place `value` in `out`. What a read of it
    /// is typed as is what the place holds (TYPE-9, TYPE-11).
    fn place(&self, value: &Expr) -> Option<Type> {
        self.declared(value, &|root| self.result(root))
    }

    /// The declared type of `out`, where `root` reads it.
    fn result(&self, root: &Expr) -> Option<Type> {
        (root.local_read() == Some(self.node.out)).then(|| self.node.result.clone())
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
    /// type `root` gives. TIME-9: an atomic, a window and the `T?` of a scalar
    /// have no child; what is read from one is a value.
    fn declared(&self, value: &Expr, root: &dyn Fn(&Expr) -> Option<Type>) -> Option<Type> {
        match &value.kind {
            ExprKind::Field { base, member } => match self.parent(base, root)? {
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
            ExprKind::Index { base, index } => match self.parent(base, root)? {
                Type::List { element: child, .. } | Type::Dict { value: child, .. } => Some(*child),
                ref of @ Type::Tuple(ref positions) => {
                    let position = self.position(of, index);
                    Some(
                        position
                            .and_then(|position| positions.get(usize::try_from(position).ok()?))
                            .cloned()
                            .unwrap_or(Type::Unknown),
                    )
                }
                ty => undeclared(&ty),
            },
            ExprKind::OrNull {
                result: inner,
                reader: false,
            }
            | ExprKind::CheckedChild { read: inner, .. }
            | ExprKind::PresentChild(inner)
            | ExprKind::ProvedStruct(inner)
            | ExprKind::CheckedWhole(inner)
            | ExprKind::CheckedWindow(inner)
            | ExprKind::ChildEndpointOf(inner) => self.declared(inner, root),
            // An inferred alias can retain a symbolic child type even
            // when the instance has projected its local payload (GEN-7q).
            ExprKind::BoundChild(local) => {
                Some(self.endpoints.get(local).cloned().unwrap_or_else(|| {
                    match &self.node.locals[*local].ty {
                        Type::Endpoint(payload) => payload.as_ref().clone(),
                        _ => Type::Unknown,
                    }
                }))
            }
            _ => root(value),
        }
    }

    /// The declared type whose parts are read through `base`: the V of a `V?`
    /// that has V's children (TYPE-9), checked against null or proved.
    fn parent(&self, base: &Expr, root: &dyn Fn(&Expr) -> Option<Type>) -> Option<Type> {
        let mut base = base;
        while let ExprKind::NullRead { value, .. } = &base.kind {
            base = value;
        }
        let ty = self.declared(base, root)?;
        Some(children::of_nullable(&ty).clone())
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
        // GEN-7q.5: decide eligibility before substituting T. An input
        // declared as T may pass on even when this instance gives it i64.
        (input.passes_delta() || unsettled(not_null(&input)))
            && (self.node.relay_matches)(input, place)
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

/// The entries of `entries`, the `updated` of a list's delta, each a
/// position and its value; none where they are not written out.
fn pairs(entries: &Expr) -> Option<&[(Expr, Expr)]> {
    match &entries.kind {
        ExprKind::Pairs(pairs) => Some(pairs),
        ExprKind::Sequence(entries) if entries.is_empty() => Some(&[]),
        _ => None,
    }
}

/// Each field that `arguments`, those of a struct's delta, name: its place
/// among `fields`, what is written for it and its declared type.
fn field_entries<'e>(
    arguments: &'e [Argument],
    fields: &'e [Type],
) -> impl Iterator<Item = (i64, &'e Expr, &'e Type)> {
    arguments.iter().filter_map(|argument| {
        let field = argument.parameter?;
        let at = i64::try_from(field).ok()?;
        Some((at, &argument.value, fields.get(field)?))
    })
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

/// The type `ty` is without a `?` around it.
fn not_null(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(payload) => payload,
        other => other,
    }
}

/// Whether `value` is a `null` written.
fn null(value: &Expr) -> bool {
    matches!(value.kind, ExprKind::Literal(Value::Null))
}

/// TYPE-16, CTRL-10: the slot can give an entire conditional a nullable
/// type. Only a path that reaches the write with null can omit the entry.
fn null_or_nullable(value: &Expr) -> bool {
    if let Some(arms) = value.kind.branch_values() {
        return matches!(
            value.kind,
            ExprKind::If {
                otherwise: None,
                ..
            }
        ) || arms.into_iter().any(null_or_nullable);
    }
    null(value) || matches!(value.ty, Type::Nullable(_))
}
