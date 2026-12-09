//! Expose the continuation of a temporal return to selection lowering
//! (CTRL-5, CTRL-14, CTRL-15). Pass-local names are fresh in each copy,
//! while every pass reads and rebinds the same enclosing locals.

use std::{borrow::Cow, rc::Rc};

use hgl_analyser::hir::{
    Body, Expr, ExprKind, Local, LocalId, Node, NodeMut, Stmt, Value, ValueCategory, remap_locals,
    walk_statement_nodes, walk_statement_nodes_mut,
};
use hgl_analyser::{LocalKind, Program, Scalar, Type};
use hgl_diagnostics::Location;

use super::{Over, classify};
use crate::graphs::{may_return, parts, returning};
use crate::{reasons, selection::Unwritten};

/// CTRL-5: put each enumerable pass in source order before the loop's tail.
/// Selection lowering can then take everything following a return into the
/// arm that continues. A graph without such loops stays borrowed. The target
/// supplies a budget for the passes its nested selection writer can print.
pub fn expand_returning_loops<'a>(
    program: &Program,
    body: &'a Body,
    pass_budget: usize,
) -> Result<Cow<'a, Body>, Unwritten> {
    let mut needed = false;
    walk_statement_nodes(&body.statements, &mut |node| {
        if let Node::Statement(Stmt::For { body, .. }) = node {
            needed |= temporal_return(body);
        }
    });
    if !needed {
        return Ok(Cow::Borrowed(body));
    }
    let mut body = body.clone();
    let mut expansion = Expansion {
        program,
        locals: &mut body.locals,
        known: Vec::new(),
        remaining: pass_budget,
    };
    expansion.run(&mut body.statements)?;
    Ok(Cow::Owned(body))
}

fn temporal_return(body: &[Stmt]) -> bool {
    let mut found = false;
    walk_statement_nodes(body, &mut |node| match node {
        Node::Expression(Expr {
            kind:
                ExprKind::If {
                    condition,
                    then,
                    otherwise,
                    ..
                },
            ..
        }) if condition.is_connection() => {
            found |= [Some(then.as_ref()), otherwise.as_deref()]
                .into_iter()
                .flatten()
                .any(|arm| {
                    let (stmts, tail) = parts(arm);
                    may_return(stmts) || returning(tail)
                });
        }
        Node::Statement(Stmt::Switch {
            selector,
            cases,
            default,
            ..
        }) if selector.is_connection() => {
            found |= cases.iter().any(|case| may_return(&case.body))
                || default.as_deref().is_some_and(may_return);
        }
        _ => {}
    });
    found
}

struct Expansion<'a> {
    program: &'a Program,
    locals: &'a mut Vec<Local>,
    known: Vec<(LocalId, Rc<Expr>)>,
    remaining: usize,
}

impl Expansion<'_> {
    fn run(&mut self, statements: &mut Vec<Stmt>) -> Result<(), Unwritten> {
        self.expand_adjacent(statements)?;
        let mut result = Ok(());
        walk_statement_nodes_mut(statements, &mut |node| {
            if result.is_err() {
                return;
            }
            result = match node {
                NodeMut::Expression(Expr {
                    kind: ExprKind::Block { statements, .. },
                    ..
                })
                | NodeMut::Statement(
                    Stmt::For {
                        body: statements, ..
                    }
                    | Stmt::While {
                        body: statements, ..
                    },
                ) => self.expand_adjacent(statements),
                NodeMut::Statement(Stmt::Switch { cases, default, .. }) => cases
                    .iter_mut()
                    .map(|case| &mut case.body)
                    .chain(default.iter_mut())
                    .try_for_each(|body| self.expand_adjacent(body)),
                _ => Ok(()),
            };
        });
        result
    }

    fn expand_adjacent(&mut self, statements: &mut Vec<Stmt>) -> Result<(), Unwritten> {
        let mut expanded = Vec::new();
        for statement in std::mem::take(statements) {
            if let Stmt::For {
                names,
                sequence,
                body,
                at,
            } = &statement
                && let [item] = names.as_slice()
                && temporal_return(body)
                && let Ok(Some(over)) = classify(names, sequence, *at)
                && self.passes(*item, over, body, &mut expanded)?
            {
                continue;
            }
            if let Stmt::Declare {
                local,
                value: Some(value),
            } = &statement
                && matches!(
                    self.locals[*local].kind,
                    LocalKind::Let | LocalKind::Iteration
                )
                && !value.is_connection()
            {
                self.known.push((*local, Rc::new(value.clone())));
            }
            expanded.push(statement);
        }
        *statements = expanded;
        Ok(())
    }

    fn passes(
        &mut self,
        item: LocalId,
        over: Over,
        body: &[Stmt],
        out: &mut Vec<Stmt>,
    ) -> Result<bool, Unwritten> {
        let at = self.locals[item].at;
        let values: Box<dyn Iterator<Item = Expr>> = match over {
            Over::Values(_) => return Ok(false),
            Over::Range { lower, upper } => {
                let (Some(start), Some(end)) = (
                    self.program.range_bound(&lower, &self.known),
                    self.program.range_bound(&upper, &self.known),
                ) else {
                    return Ok(false);
                };
                Box::new((start..end).map(move |index| integer(index, at)))
            }
            Over::Positions { list, count } => {
                let element = self.locals[item].ty.clone();
                if let ExprKind::Sequence(entries) = list.kind {
                    // FN-19: fitted packs supply separate ports in argument order.
                    let held: Vec<_> = entries
                        .into_iter()
                        .map(|entry| self.hold(entry, out))
                        .collect();
                    Box::new(held.into_iter())
                } else {
                    let source = self.hold(list, out);
                    Box::new((0..count).map(move |index| Expr {
                        kind: ExprKind::Index {
                            base: Box::new(source.clone()),
                            index: Box::new(integer(index as i64, at)),
                        },
                        ty: element.clone(),
                        category: ValueCategory::Connection,
                        at,
                    }))
                }
            }
        };
        // Each copy can put another selection on the continuation's call stack.
        // Charge the complete range before allocating or visiting its first pass.
        self.remaining = self
            .remaining
            .checked_sub(values.size_hint().0)
            .ok_or(Unwritten {
                at,
                reason: &reasons::PASS_EXPANSION_LIMIT,
            })?;
        let mut declared = vec![item];
        walk_statement_nodes(body, &mut |node| match node {
            Node::Statement(Stmt::Declare { local, .. } | Stmt::Inject { local, .. }) => {
                declared.push(*local)
            }
            Node::Statement(Stmt::For { names, .. }) => declared.extend(names),
            Node::Expression(Expr {
                kind: ExprKind::ListComprehension { binding, .. },
                ..
            }) => declared.push(*binding),
            _ => {}
        });
        let mut slots: Vec<_> = (0..self.locals.len()).collect();
        for value in values {
            for &id in &declared {
                slots[id] = self.fresh(self.locals[id].clone());
            }
            let mut pass = body.to_vec();
            remap_locals(&mut pass, &slots);
            pass.insert(
                0,
                Stmt::Declare {
                    local: slots[item],
                    value: Some(value),
                },
            );
            self.expand_adjacent(&mut pass)?;
            out.extend(pass);
        }
        Ok(true)
    }

    /// Evaluate the source before a pass can return or rebind its inputs.
    fn hold(&mut self, value: Expr, out: &mut Vec<Stmt>) -> Expr {
        let local = self.fresh(Local {
            name: String::new(),
            kind: LocalKind::Let,
            ty: value.ty.clone(),
            at: value.at,
            category: ValueCategory::Connection,
        });
        let read = Expr {
            kind: ExprKind::Local(local),
            ty: value.ty.clone(),
            at: value.at,
            category: ValueCategory::Connection,
        };
        out.push(Stmt::Declare {
            local,
            value: Some(value),
        });
        read
    }

    fn fresh(&mut self, mut local: Local) -> LocalId {
        let id = self.locals.len();
        local.name = format!("pass_{id}");
        while self.locals.iter().any(|other| other.name == local.name) {
            local.name.push('_');
        }
        self.locals.push(local);
        id
    }
}

fn integer(value: i64, at: Location) -> Expr {
    Expr {
        kind: ExprKind::Literal(Value::Int(value)),
        ty: Type::Scalar(Scalar::I64),
        category: ValueCategory::Value,
        at,
    }
}
