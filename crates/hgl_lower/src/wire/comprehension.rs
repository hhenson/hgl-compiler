//! EXPR-17: lower a composed list in the enclosing graph. Its source
//! runs once, while its entry has a fresh run for each pass.

use super::{Builder, Operand, Unwritten, Wired};
use crate::each::{Each, Entry, Over};
use crate::reasons;
use crate::selection::{self, Output, Site, Step};
use crate::statement::{self, Statement};
use crate::types::fixed_list_size;
use hgl_analyser::hir::{Expr, ExprKind, LocalId, ValueCategory};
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

impl Builder<'_, '_> {
    pub(super) fn comprehension(
        &mut self,
        value: &Expr,
        names: &[LocalId],
        sequence: &Expr,
        mut entry: &Expr,
    ) -> Operand {
        let Some((element, count)) = extent(&value.ty) else {
            let refusal = Unwritten::new(value.at, &reasons::COMPOSED_LIST_SIZE);
            return self.refused(value, refusal);
        };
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
        let rebound = crate::graphs::assigned_outside(&[], Some(entry));
        let mut leading = Vec::new();
        while let ExprKind::Block {
            statements,
            value: Some(tail),
        } = &entry.kind
        {
            leading.extend_from_slice(statements);
            entry = tail;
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
        let reads_entry = |local| selection::case_binding_used(&[], Some(entry), local);
        let (mut pass, bound) =
            statement::run_with_case_reads(&site, &leading, Some(&reads_entry), true);
        let site = Site {
            bound: &bound,
            ..site
        };
        let mut last = Builder::new(&site);
        let from = if let Some(switched) = pass.last_mut()
            && switched.steps.iter().any(selection::refuses_case_binding)
        {
            // UNIT-12: keep the switch's refusal and its labels. The pass
            // still needs an entry slot, filled without reading the missing local.
            switched.ends = false;
            last.push(
                entry.at,
                Wired::Silent {
                    ty: element.clone(),
                },
                element,
                false,
            )
        } else {
            last.taken(entry, element)
        };
        pass.push(Statement {
            at: entry.at,
            steps: last.steps,
            ends: false,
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
