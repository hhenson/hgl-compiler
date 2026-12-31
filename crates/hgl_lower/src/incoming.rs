//! Which `var`s a branch of a selection takes from the graph around it for what they
//! held there, and which it only replaces (CTRL-14). Part of lowering, for
//! `selection`: a selection depends on what a branch reads (TIME-2), so what every
//! branch replaces first keeps no producer in the graph (FN-3).
//!
//! It follows each path of a branch once. A read, or a branch of an inner selection
//! that passes on what it was given, counts while the `var` has no new value on
//! every way there.

use hgl_analyser::hir::{BinaryOperator, Expr, ExprKind, LocalId, Node, Stmt, walk_block_nodes_if};

use crate::graphs::{always_evaluates_right, anonymous_captures, may_return, parts, returning};

/// An arm: its statements and its value.
type Arm<'a> = (&'a [Stmt], Option<&'a Expr>);

/// The `var`s that the branches of one selection assign, and what is known of each
/// where the pass stands. All lists have the order of `tracked`.
pub(crate) struct Incoming<'t> {
    /// In rising order.
    tracked: &'t [LocalId],
    /// Which have a new value on every way here. `None` where nothing gets here.
    replaced: Option<Vec<bool>>,
    /// Which are assigned at all in the arms at hand.
    assigned: Vec<bool>,
    /// Which are taken for what they held.
    needed: Vec<bool>,
}

impl<'t> Incoming<'t> {
    pub(crate) fn new(tracked: &'t [LocalId]) -> Self {
        Self {
            tracked,
            replaced: None,
            assigned: vec![false; tracked.len()],
            needed: vec![false; tracked.len()],
        }
    }

    /// Follows one branch. `gives` says whether the selection gives a `var` as the
    /// branch leaves it.
    pub(crate) fn branch(&mut self, (statements, value): Arm<'_>, gives: impl Fn(LocalId) -> bool) {
        if self.tracked.is_empty() {
            return;
        }
        self.replaced = Some(vec![false; self.tracked.len()]);
        self.block(statements, value);
        if let Some(replaced) = &self.replaced {
            for (at, &var) in self.tracked.iter().enumerate() {
                self.needed[at] |= !replaced[at] && gives(var);
            }
        }
    }

    /// Those that no branch followed so far takes for what they held.
    pub(crate) fn overwritten(self) -> Vec<LocalId> {
        let tracked = self.tracked.iter().zip(self.needed);
        tracked
            .filter_map(|(&var, needed)| (!needed).then_some(var))
            .collect()
    }

    fn block(&mut self, statements: &[Stmt], value: Option<&Expr>) {
        walk_block_nodes_if(statements, value, &mut |node| self.node(node));
    }

    fn value(&mut self, value: &Expr) {
        self.block(&[], Some(value));
    }

    fn read(&mut self, var: LocalId) {
        if let Ok(at) = self.tracked.binary_search(&var)
            && let Some(replaced) = &self.replaced
        {
            self.needed[at] |= !replaced[at];
        }
    }

    fn assign(&mut self, var: LocalId) {
        if let Ok(at) = self.tracked.binary_search(&var) {
            self.assigned[at] = true;
            if let Some(replaced) = &mut self.replaced {
                replaced[at] = true;
            }
        }
    }

    /// What may run no time at all: a loop's pass, a right operand (EXPR-6).
    fn perhaps(&mut self, statements: &[Stmt], value: Option<&Expr>) {
        let before = self.replaced.clone();
        self.block(statements, value);
        self.replaced = before;
    }

    /// The arms of an `if` or a `switch`. One over a connection gives each `var`
    /// that an arm assigns, so an arm that leaves it alone passes it on (CTRL-14).
    /// Where an arm returns, what follows is in the arms instead (CTRL-5).
    fn arms(&mut self, over_connection: bool, arms: &[Arm<'_>]) {
        let before = self.replaced.take();
        let around = std::mem::replace(&mut self.assigned, vec![false; self.tracked.len()]);
        let mut ends: Vec<Vec<bool>> = Vec::new();
        for (statements, value) in arms {
            self.replaced.clone_from(&before);
            self.block(statements, *value);
            ends.extend(self.replaced.take());
        }
        let returns = |(statements, value): &Arm<'_>| may_return(statements) || returning(*value);
        let gives = over_connection && !arms.iter().any(returns);
        for (at, around) in around.into_iter().enumerate() {
            let left = ends.iter().any(|end| !end[at]);
            self.needed[at] |= gives && self.assigned[at] && left;
            self.assigned[at] |= around;
        }
        self.replaced = ends.into_iter().reduce(|mut all, end| {
            for (all, end) in all.iter_mut().zip(end) {
                *all &= end;
            }
            all
        });
    }

    /// Whether the walk goes on to what `node` holds.
    fn node(&mut self, node: Node<'_>) -> bool {
        match node {
            Node::Statement(Stmt::Assign { local, value, .. }) => {
                self.value(value);
                self.assign(*local);
            }
            // EXPR-3: a write of a part keeps the others.
            Node::Statement(Stmt::AssignPlace { place, .. }) => {
                if let Some(var) = place.place_root().local_read() {
                    self.read(var);
                }
                return true;
            }
            Node::Statement(Stmt::Return { value, .. }) => {
                if let Some(value) = value {
                    self.value(value);
                }
                self.replaced = None;
            }
            Node::Statement(Stmt::Switch {
                selector,
                cases,
                default,
                ..
            }) => {
                self.value(selector);
                let bodies = cases.iter().map(|case| &case.body).chain(default);
                let mut arms: Vec<Arm<'_>> = bodies.map(|body| (body.as_slice(), None)).collect();
                // CTRL-6: where no arm matches the selection fails, and nothing
                // goes on. One with no arm at all replaces nothing.
                if arms.is_empty() {
                    arms.push((&[], None));
                }
                self.arms(selector.is_connection(), &arms);
            }
            Node::Statement(Stmt::For { sequence, body, .. }) => {
                self.value(sequence);
                self.perhaps(body, None);
            }
            Node::Statement(Stmt::While {
                condition, body, ..
            }) => {
                if let Some(condition) = condition {
                    self.value(condition);
                }
                self.perhaps(body, None);
            }
            Node::Expression(expr) => return self.expression(expr),
            Node::Statement(_) => return true,
        }
        false
    }

    fn expression(&mut self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => self.read(*local),
            ExprKind::Block { statements, value } => self.block(statements, value.as_deref()),
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                self.value(condition);
                let otherwise = otherwise.as_deref().map_or((&[][..], None), parts);
                self.arms(condition.is_connection(), &[parts(then), otherwise]);
            }
            ExprKind::Binary {
                operator: operator @ (BinaryOperator::And | BinaryOperator::Or),
                left,
                right,
                ..
            } if !always_evaluates_right(*operator, left) => {
                self.value(left);
                self.perhaps(&[], Some(right));
            }
            ExprKind::ListComprehension {
                sequence, entry, ..
            } => {
                self.value(sequence);
                self.perhaps(&[], Some(entry));
            }
            _ => {
                for &var in anonymous_captures(expr) {
                    self.read(var);
                }
                return true;
            }
        }
        false
    }
}
