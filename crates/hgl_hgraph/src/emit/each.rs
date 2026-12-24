//! Prints graph composition passes chosen by lowering (CTRL-7, CTRL-15).

use hgl_analyser::hir::{Expr, ExprKind};
use hgl_diagnostics::Location;
use hgl_lower::each::{Each, Over};
use hgl_lower::selection::Step;

use super::Emitter;
use super::names;
use super::nodes::Role;
use super::statements::Scope;
use super::values::INDENT;
use crate::runtime;

impl Emitter<'_> {
    /// Print one block per fixed position, or a C++ loop over ordinary values.
    pub(super) fn composition_loop(
        &mut self,
        scope: &mut Scope,
        each: Each,
        depth: usize,
        text: &mut String,
    ) {
        let Each {
            at,
            over,
            names,
            pass,
            bound,
            ..
        } = each;
        self.with_statement_prelude(scope, depth, text, |emitter, scope, text| {
            let indent = INDENT.repeat(depth);
            let header = match over {
                Over::Children { .. } => unreachable!("a comprehension supplies a temp"),
                Over::Range { lower, upper } => {
                    let name = scope.local(names[0]);
                    let inside = [lower.inside, upper.inside].concat();
                    emitter.with_inside(&inside, |emitter| {
                        emitter.range_header(scope, &lower.value, &upper.value, &name)
                    })
                }
                Over::Values(sequence) => {
                    let Some(header) = emitter.with_inside(&sequence.inside, |emitter| {
                        emitter.collection_header(scope, &names, &sequence.value, at, &indent)
                    }) else {
                        return;
                    };
                    header
                }
                // CTRL-12: a condition binds no name, and its body is no pass
                // composed for a position.
                Over::While(condition) => {
                    let Some(header) = emitter.with_inside(&condition.inside, |emitter| {
                        emitter.while_header(scope, &condition.value, at)
                    }) else {
                        return;
                    };
                    text.push_str(&format!("{indent}{header}\n{indent}{{\n"));
                    emitter.with_bound(bound, |emitter| {
                        emitter.write_steps(scope, &pass, depth + 1, text);
                    });
                    text.push_str(&format!("{indent}}}\n"));
                    return;
                }
                Over::Positions {
                    list,
                    count,
                    bound: before,
                } => {
                    emitter.position_passes(
                        scope,
                        (names[0], &list, count, &before),
                        (&pass, &bound),
                        at,
                        depth,
                        text,
                    );
                    return;
                }
            };
            text.push_str(&format!("{indent}{header}\n"));
            emitter.with_unrolled_bindings(&bound, &names, |emitter| {
                emitter.write_steps(scope, &pass, depth + 1, text);
            });
            text.push_str(&format!("{indent}}}\n"));
        });
    }

    /// A fixed list's child at each position supplies the pass binding
    /// (CTRL-15). Core's fixed reductions wire these steps (RED-1, RED-2).
    /// Their HGL bodies choose the positions and initial accumulator for
    /// the tree and ordered forms (RED-3, RED-5, RED-6).
    fn position_passes(
        &mut self,
        scope: &mut Scope,
        (item, sequence, size, before): (usize, &Expr, u64, &[usize]),
        (pass, bound): (&[Step], &[usize]),
        at: Location,
        depth: usize,
        text: &mut String,
    ) {
        let element = &scope.body.locals[item].ty;
        let Some(schema) = self.temporal_schema(element, at) else {
            return;
        };
        let indent = INDENT.repeat(depth);
        // Hold every connection before the first pass can rebind a local.
        let ports: Box<dyn Iterator<Item = String>> =
            if let ExprKind::Sequence(entries) = &sequence.kind {
                // A fitted pack supplies individual ports in argument order.
                let mut held = Vec::with_capacity(entries.len());
                for entry in entries {
                    let name = names::temporary("each_entry", self.temporary());
                    let port = self.with_bound(before.to_vec(), |emitter| {
                        emitter.connection(scope, entry, element)
                    });
                    scope
                        .before
                        .push(format!("const ::hgraph::Port<{schema}> {name} = {port};"));
                    held.push(name);
                }
                Box::new(held.into_iter())
            } else {
                // CTRL-2, TIME-10, FN-16: selecting children needs the
                // structural port even when a switch also carries a reference.
                let port = self.with_bound(before.to_vec(), |emitter| {
                    emitter.wiring_projection_parent(scope, sequence)
                });
                let held = names::temporary("each_source", self.temporary());
                scope
                    .before
                    .push(format!("[[maybe_unused]] const auto {held} = {port};"));
                Box::new((0..size).map(move |position| {
                    format!("::{}::element_port({held}, {position})", runtime::NAMESPACE)
                }))
            };
        let name = scope.local(item);
        let role = self.role(item);
        if let Some(context) = self.temporal.as_mut() {
            context.roles[item] = Role::Connection;
        }
        for port in ports {
            text.push_str(&format!(
                "{indent}{{\n{indent}{INDENT}[[maybe_unused]] const ::hgraph::Port<{schema}> {name} = {port};\n"
            ));
            self.with_unrolled_bindings(bound, &[item], |emitter| {
                emitter.write_steps(scope, pass, depth + 1, text);
            });
            text.push_str(&format!("{indent}}}\n"));
        }
        if let Some(context) = self.temporal.as_mut() {
            context.roles[item] = role;
        }
    }
}
