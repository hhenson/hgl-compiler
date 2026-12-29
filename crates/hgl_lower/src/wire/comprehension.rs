//! EXPR-17: lower a composed list in the enclosing graph. Its source
//! runs once, while its entry has a fresh run for each pass.

use std::borrow::Cow;

use super::{Builder, Operand, Unwritten};
use crate::each::{Each, Entry, Over};
use crate::reasons;
use crate::selection::{self, Output, Site, Step};
use crate::statement::{self, Statement};
use crate::types::fixed_list_size;
use crate::work::{Work, note_all};
use hgl_analyser::hir::{Expr, ExprKind, LocalId, Node, Stmt, ValueCategory};
use hgl_analyser::{ConstantValue, Type};

/// TYPE-10: distinguish an ordinary growing list from an unresolved size.
fn extent(ty: &Type) -> Option<(&Type, Option<i64>)> {
    let Type::List { element, size } = ty else {
        return None;
    };
    let count = match fixed_list_size(size.as_ref()).map(|size| &size.value) {
        None => None,
        Some(ConstantValue::Int(count)) if *count >= 0 => Some(*count),
        _ => return None,
    };
    Some((element, count))
}

/// CTRL-5, EXPR-17: look for a return in the parts a comprehension
/// evaluates. At any nesting depth a zero-pass loop still reads its source.
fn returns(value: &Expr) -> bool {
    // An error stops the walk at the first return. False skips children
    // after we have visited the empty comprehension's source ourselves.
    fn visit(node: Node<'_>, depth: usize) -> Result<bool, ()> {
        match node {
            Node::Statement(Stmt::Return { .. }) => Err(()),
            Node::Expression(Expr {
                kind: ExprKind::ListComprehension { sequence, .. },
                ty,
                ..
            }) if matches!(extent(ty), Some((_, Some(0)))) => {
                sequence.walk_nodes_at(depth + 1, &mut visit)?;
                Ok(false)
            }
            _ => Ok(true),
        }
    }
    value.walk_nodes_at(1, &mut visit).is_err()
}

impl Builder<'_, '_> {
    pub(super) fn comprehension(
        &mut self,
        value: &Expr,
        names: &[LocalId],
        sequence: &Expr,
        entry: &Expr,
    ) -> Operand {
        let Some((element, count)) = extent(&value.ty) else {
            let refusal = Unwritten::new(value.at, &reasons::COMPOSED_LIST_SIZE);
            return self.refused(value, refusal);
        };
        // CTRL-5, EXPR-17: the source always runs. At zero extent the
        // entry never runs, so even its leading statements are absent.
        let mut tail = (count != Some(0)).then_some(entry);
        if returns(sequence) || tail.is_some_and(returns) {
            return self.refused(
                value,
                Unwritten::new(value.at, &reasons::COMPREHENSION_RETURN),
            );
        }
        let over = if sequence.category == ValueCategory::Value {
            crate::each::ordinary(&self.here(), names, sequence)
        } else if let (ValueCategory::Connection, [_], Some((_, Some(count)))) =
            (sequence.category, names, extent(&sequence.ty))
        {
            Over::Children {
                list: self.port(sequence),
                count,
            }
        } else {
            return self.refused(
                value,
                Unwritten::new(sequence.at, &reasons::COMPOSED_SOURCE_SIZE),
            );
        };

        // The leading statements of the entry and its tail are one pass.
        let rebound = crate::graphs::assigned_outside(&[], tail);
        let mut leading: Cow<'_, [Stmt]> = Cow::Borrowed(&[]);
        while let Some(ExprKind::Block {
            statements,
            value: Some(next),
        }) = tail.map(|expr| &expr.kind)
        {
            // A copy of one block would copy every comprehension in it too.
            if leading.is_empty() {
                leading = Cow::Borrowed(statements);
            } else {
                note_all(Work::CopiedLeading, leading.len() + statements.len());
                leading.to_mut().extend_from_slice(statements);
            }
            tail = Some(next);
        }
        // CTRL-7, CTRL-10: the pass shares outer locals. A temporal
        // alternative in the tail can also capture a binding of this pass.
        selection::bind_expression(&mut self.bound, sequence);
        let bound = [&self.bound, names].concat();
        let site = Site {
            bound: &bound,
            unrolled: true,
            ..*self.site
        };
        let (mut pass, bound) = statement::run_with_tail(&site, &leading, tail, true);
        let site = Site {
            bound: &bound,
            ..site
        };
        let mut last = Builder::new(&site);
        // Each requires a result slot even when no pass will take it.
        let at = tail.unwrap_or(entry).at;
        let from = match tail {
            Some(expr) if !statement::result_after_case_refusal(&mut pass) => {
                last.taken(expr, element)
            }
            _ => last.silent(at, element),
        };
        pass.push(Statement {
            at,
            steps: last.steps,
            ends: false,
            discarded_call: false,
        });
        let name = self.next();
        self.steps.push(Step::Each(Each {
            at: value.at,
            over,
            names: names.to_vec(),
            pass,
            rebound,
            entry: Some(Entry {
                from,
                gives: Output::Value {
                    name,
                    ty: value.ty.clone(),
                },
                count,
            }),
        }));
        Operand::Temp { name }
    }
}
