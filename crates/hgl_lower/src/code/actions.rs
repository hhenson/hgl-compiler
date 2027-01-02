//! Statements of value functions, including concrete instances.

use super::{Bind, Block, Lower, Reads, Returns, Statement, StatementKind as K, Value};
use crate::endpoints::{Root, read_path};
use crate::nodes::is_out;
use crate::references::follow::{self, Designation, Path};
use hgl_analyser::hir::{Callee, Expr, ExprKind, LocalId, Stmt};
use hgl_analyser::{LocalKind, Program, Type};
use hgl_diagnostics::Location;

/// What follows a call in statement position.
#[derive(Debug, Clone, Copy)]
pub enum Effect {
    /// No result.
    Void,
    /// Discard the result.
    Drop,
    /// EXPR-18. Store the result in the first operand.
    Store(LocalId),
}

impl Effect {
    /// FN-7. What follows a call of `callee` that stands as a statement.
    pub(super) fn of(program: &Program, callee: &Callee) -> Self {
        if callee.has_result(program) == Some(false) {
            Self::Void
        } else {
            Self::Drop
        }
    }
}

/// TYPE-1. A compound call that can append in place.
#[derive(Debug, Clone, Copy)]
pub enum Append {
    /// Independent pieces of text.
    Text,
    /// Bytes, with the site of a nullable receiver check if needed.
    Bytes(Option<Location>),
}

/// What a loop evaluates before its first pass (CTRL-17).
#[derive(Debug, Clone)]
pub enum Over {
    /// EXPR-16. Bounds in evaluation order.
    Range {
        /// Inclusive start.
        from: Box<Value>,
        /// Exclusive limit.
        to: Box<Value>,
    },
    /// A list, set or dictionary.
    Values {
        /// The collection.
        value: Box<Value>,
        /// A temporary needs its own lifetime even without a snapshot.
        temporary: bool,
    },
}

/// CTRL-6. What follows the last unsuccessful comparison.
#[derive(Debug, Clone)]
pub enum Otherwise {
    /// The written default.
    Default(Block),
    /// No other value is possible.
    Covered,
    /// Fail at the switch.
    Unmatched,
}

impl Lower<'_> {
    /// The first value of a `state` or a `cache` (TIME-5, TIME-6). As in
    /// [`hook_action`](Self::hook_action), no call in it is the one that the
    /// target itself lowers.
    pub(crate) fn initial(&self, value: &Expr) -> Value {
        let pending = self.calls.pending;
        let (selected, updating) = (pending.selected.take(), pending.updating.take());
        let value = self.values().value(value);
        pending.selected.set(selected);
        pending.updating.set(updating);
        value
    }

    /// The plan of a statement of a hook that stays typed: a `var` of the hook,
    /// what assigns it, a cell or a part of either, a loop and a `switch` (EXPR-3, CTRL-6,
    /// CTRL-12, TIME-6), an expression that stands as a statement (FN-7, CTRL-5),
    /// a write or an `invalidate` of a part of `out` (TIME-7, END-11), what gives a `ref`
    /// result its designation (FN-16), and a `let` of a window that is a part of an input
    /// (ERR-14). `None` for another assignment of `out` and for a binding of another endpoint.
    pub(super) fn hook_action(&self, statement: &Stmt, hoisted: &[LocalId]) -> Option<K> {
        if self.returns != super::Returns::Publishes {
            return None;
        }
        // Those are for the first call that the target itself lowers, and no
        // call inside this plan is that.
        let pending = self.calls.pending;
        let (selected, updating) = (pending.selected.take(), pending.updating.take());
        let var = |local: LocalId| {
            matches!(
                self.body.locals[local].kind,
                LocalKind::Var | LocalKind::State | LocalKind::Cache
            ) || hoisted.contains(&local)
        };
        let action = match statement {
            Stmt::Return {
                value: Some(value), ..
            } => self.designate(value, true),
            Stmt::Assign {
                local,
                operator: None,
                value,
                ..
            } if is_out(&self.body.locals, *local) => self.designate(value, false),
            Stmt::Assign {
                local,
                operator: Some(_),
                value,
                ..
            } if var(*local) => {
                // EXPR-18. Only this call's first operand is read last.
                pending.updating.set(true);
                let value = self.values().value(value);
                pending.updating.set(false);
                Some(K::Do {
                    value,
                    effect: Effect::Store(*local),
                })
            }
            // ERR-14, TYPE-11. The name of a window that is a part of an input holds its
            // endpoint. The value has the part.
            Stmt::Declare {
                local,
                value: Some(value),
            } if matches!(&self.body.locals[*local].ty, Type::Endpoint(of)
                if matches!(**of, Type::RollingWindow { .. })) =>
            {
                Some(K::Let {
                    local: *local,
                    bind: Bind::Refer,
                    value: self.values().value(value),
                })
            }
            Stmt::Declare { local, .. } | Stmt::Assign { local, .. } if var(*local) => {
                self.function_action(statement, hoisted)
            }
            Stmt::While { .. } | Stmt::For { .. } | Stmt::Switch { .. } => {
                self.function_action(statement, hoisted)
            }
            // EXPR-3, TIME-6. A place in an ordinary value of the hook is no output.
            Stmt::AssignPlace { place, .. }
                if matches!(
                    read_path(place).map(|path| path.root),
                    Some(Root::Local(local)) if var(local)
                ) =>
            {
                self.part_action(statement)
            }
            Stmt::AssignPlace {
                place,
                operator: None,
                value,
                ..
            } => self.values().part_write(place, value),
            Stmt::Expr(value) => self.values().effect_plan(value),
            _ => self.pass_binding(statement),
        };
        pending.selected.set(selected);
        pending.updating.set(updating);
        action
    }

    /// FN-16. What gives the `ref` result the designation `value`, and then leaves the hook
    /// where that is a `return`. `None` for any other result, and for a child that no path
    /// names.
    fn designate(&self, value: &Expr, leaves: bool) -> Option<K> {
        let Designation { local, path, .. } = follow::write(self.signature, self.body, value)?;
        let selector = |index: &Expr| Box::new(self.values().value(index));
        Some(K::Designate {
            local,
            path: match path {
                Path::Sample => Path::Sample,
                Path::Whole => Path::Whole,
                Path::Position { extent, index } => Path::Position {
                    extent,
                    index: selector(index),
                },
                Path::Element(index) => Path::Element(selector(index)),
                Path::Key(key) => Path::Key(selector(key)),
                Path::Field(members) => Path::Field(members),
            },
            leaves,
        })
    }

    /// The plan of an expression that stands as a statement of a hook or a value
    /// function and stays typed, the tail of a block or a branch among them (FN-7,
    /// CTRL-5): it is evaluated, with its effects and failures, and its value is
    /// dropped. A test has none: what stays typed there is a run (TST-8).
    pub(super) fn expression_plan(&self, expr: &Expr) -> Option<K> {
        if self.returns == Returns::Tests {
            return None;
        }
        // As in `hook_action`, no call in it is the one the target itself lowers.
        let pending = self.calls.pending;
        let (selected, updating) = (pending.selected.take(), pending.updating.take());
        let action = match &expr.kind {
            ExprKind::Call { callee, .. } => K::Do {
                value: self.values().value(expr),
                effect: Effect::of(self.program, callee),
            },
            ExprKind::Block { .. } => K::Do {
                value: self.values().discarded_block(expr),
                effect: Effect::Void,
            },
            _ => K::Do {
                value: self.values().value(expr),
                effect: Effect::Drop,
            },
        };
        pending.selected.set(selected);
        pending.updating.set(updating);
        Some(action)
    }

    /// The plan of a statement of a value function or a test that stays typed: an
    /// assignment to a part of a local (EXPR-3, GEN-20a), and in a function a block or
    /// another expression whose value is dropped (CTRL-10). Each pass of an unrolled
    /// loop is such a block (CTRL-16), and in it each name of the loop is bound.
    /// `None` for any other statement.
    pub(super) fn ordinary_action(&self, statement: &Stmt) -> Option<K> {
        match statement {
            Stmt::Expr(value) => self.expression_plan(value),
            Stmt::Declare { .. } if self.returns == Returns::Gives => self.pass_binding(statement),
            _ => self.part_action(statement),
        }
    }

    /// CTRL-12, CTRL-16. The plan of the binding of a name of an unrolled loop in one of
    /// its passes: a field's name, or its value, read from the struct that the loop
    /// holds. `None` for any other statement, and for one that holds an endpoint.
    fn pass_binding(&self, statement: &Stmt) -> Option<K> {
        let Stmt::Declare {
            local,
            value: Some(value),
        } = statement
        else {
            return None;
        };
        let binding = &self.body.locals[*local];
        if binding.kind != LocalKind::Iteration || matches!(binding.ty, Type::Endpoint(_)) {
            return None;
        }
        Some(self.binding(*local, value))
    }

    /// The plan of an assignment to a part of a local (EXPR-3, GEN-20a). `None`
    /// for any other statement.
    pub(super) fn part_action(&self, statement: &Stmt) -> Option<K> {
        let Stmt::AssignPlace {
            place,
            operator,
            value,
            ..
        } = statement
        else {
            return None;
        };
        let values = self.values();
        let (local, path) = values.place(place)?;
        let value = if operator.is_some() {
            // EXPR-18. Only this call's first operand is read last.
            let pending = self.calls.pending;
            let (selected, updating) = (pending.selected.take(), pending.updating.replace(true));
            let value = values.value(value);
            pending.selected.set(selected);
            pending.updating.set(updating);
            value
        } else {
            values.apart(value)
        };
        Some(K::SetPart {
            local,
            path,
            value,
            updates: operator.is_some().then_some(place.at),
        })
    }

    /// CTRL-17, EXPR-16. What a loop over `sequence` evaluates before its first pass.
    pub(crate) fn over(&self, sequence: &Expr) -> Over {
        let values = self.values();
        match &sequence.kind {
            ExprKind::Range { lower, upper } => Over::Range {
                from: Box::new(values.value(lower)),
                to: Box::new(values.value(upper)),
            },
            _ => Over::Values {
                value: Box::new(values.value(sequence)),
                temporary: !self.refers(self.program, &self.body.locals, sequence),
            },
        }
    }

    pub(super) fn function_action(&self, statement: &Stmt, hoisted: &[LocalId]) -> Option<K> {
        let values = self.values();
        Some(match statement {
            Stmt::Declare { local, value } if self.body.locals[*local].kind == LocalKind::Var => {
                K::Var {
                    local: *local,
                    value: value.as_ref().map(|v| values.value(v)),
                }
            }
            Stmt::Assign {
                local,
                operator: None,
                value,
                ..
            } => K::Set {
                local: *local,
                value: values.value(value),
            },
            Stmt::Assign { local, value, .. } => {
                if let Some(parts) = self.optimisations?.text_append(self.program, statement) {
                    K::Append {
                        local: *local,
                        kind: Append::Text,
                        parts: parts.into_iter().map(|part| values.value(part)).collect(),
                    }
                } else if let Some(bytes) = crate::optimise::bytes_append(self.program, statement) {
                    K::Append {
                        local: *local,
                        kind: Append::Bytes(bytes.nullable),
                        parts: vec![values.value(bytes.more)],
                    }
                } else {
                    // EXPR-18. Only this call's first operand is read last.
                    let pending = &values.calls.pending.updating;
                    let previous = pending.replace(true);
                    let value = values.value(value);
                    pending.set(previous);
                    K::Do {
                        value,
                        effect: Effect::Store(*local),
                    }
                }
            }
            Stmt::While {
                condition: Some(cond),
                body,
                ..
            } => K::While {
                cond: values.value(cond),
                returning: crate::graphs::returning(Some(cond)),
                body: self.block(body),
            },
            Stmt::For {
                names,
                sequence,
                body,
                ..
            } => {
                let over = self.over(sequence);
                let bind = match over {
                    Over::Range { .. } => Bind::Own,
                    Over::Values { .. } if names.iter().any(|&id| self.copies.copied(id)) => {
                        Bind::Copy
                    }
                    Over::Values { .. } => Bind::Refer,
                };
                K::For {
                    binds: names.iter().map(|&id| (id, bind)).collect(),
                    over,
                    body: self.block(body),
                }
            }
            Stmt::Switch {
                selector,
                cases,
                covered,
                default,
                ..
            } => {
                // UNIT-12. A nested case can bind in the outer switch's scope.
                let mut shared = hoisted.to_vec();
                let mut reserve = Block::default();
                for local in crate::choice::outliving_with(
                    statement,
                    hoisted,
                    &self.optimisations?.mentions,
                    &self.body.statements,
                ) {
                    shared.push(local);
                    let at = self.body.locals[local].at;
                    let kind = K::Var { local, value: None };
                    reserve.statements.push(Statement::new(at, kind));
                }
                let arm = |body: &[Stmt]| self.actions(body, &shared);
                K::Switch {
                    reserve,
                    on: values.value(selector),
                    cases: cases
                        .iter()
                        .map(|case| (values.value(&case.label), arm(&case.body)))
                        .collect(),
                    otherwise: match default {
                        _ if *covered => Otherwise::Covered,
                        Some(body) => Otherwise::Default(arm(body)),
                        None => Otherwise::Unmatched,
                    },
                }
            }
            _ => return None,
        })
    }
}
