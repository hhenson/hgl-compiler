//! Prints graph composition passes chosen by lowering (CTRL-7, CTRL-15).

use hgl_analyser::Type;
use hgl_analyser::hir::{Expr, ExprKind, ValueCategory};
use hgl_diagnostics::Location;
use hgl_lower::each::{Each, Over};
use hgl_lower::selection::Step;

use super::Emitter;
use super::names::{self, identifier};
use super::nodes::Role;
use super::statements::Scope;
use super::values::INDENT;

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
        } = each;
        self.with_statement_prelude(scope, depth, text, |emitter, scope, text| {
            let indent = INDENT.repeat(depth);
            let header = match over {
                Over::Range { lower, upper } => {
                    let name = identifier(&scope.body.locals[names[0]].name);
                    emitter.range_header(scope, &lower, &upper, &name)
                }
                Over::Values(sequence) => {
                    let Some(header) =
                        emitter.collection_header(scope, &names, &sequence, at, &indent)
                    else {
                        return;
                    };
                    header
                }
                Over::Positions { list, count } => {
                    emitter.position_passes(
                        scope,
                        (names[0], &list, count),
                        &pass,
                        at,
                        depth,
                        text,
                    );
                    return;
                }
            };
            text.push_str(&format!("{indent}{header}\n"));
            emitter.with_unrolled_bindings(&names, |emitter| {
                emitter.write_steps(scope, pass, depth + 1, text);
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
        (item, sequence, size): (usize, &Expr, u64),
        pass: &[Step],
        at: Location,
        depth: usize,
        text: &mut String,
    ) {
        let element = &scope.body.locals[item].ty;
        let entries = match &sequence.kind {
            ExprKind::Sequence(entries) => Some(entries.as_slice()),
            _ => None,
        };
        let Some(schema) = self.temporal_schema(element, at) else {
            return;
        };
        let indent = INDENT.repeat(depth);
        // Hold every connection before the first pass can rebind a local.
        let entries: Option<Vec<_>> = entries.map(|entries| {
            entries
                .iter()
                .map(|entry| {
                    let name = names::temporary("each_entry", self.temporary());
                    let port = self.connection(scope, entry, element);
                    text.push_str(&format!(
                        "{indent}const ::hgraph::Port<{schema}> {name} = {port};\n"
                    ));
                    name
                })
                .collect()
        });
        let name = identifier(&scope.body.locals[item].name);
        let role = self.role(item);
        if let Some(context) = self.temporal.as_mut() {
            context.roles[item] = Role::Connection;
        }
        for position in 0..size {
            let entry = usize::try_from(position)
                .ok()
                .and_then(|position| entries.as_deref()?.get(position));
            let port = if let Some(entry) = entry {
                entry.clone()
            } else {
                let child = Expr {
                    kind: ExprKind::Index {
                        base: Box::new(sequence.clone()),
                        index: Box::new(Expr {
                            kind: ExprKind::Literal(hgl_analyser::hir::Value::Int(
                                i64::try_from(position).unwrap_or(i64::MAX),
                            )),
                            ty: Type::Scalar(hgl_analyser::Scalar::I64),
                            at,
                            category: ValueCategory::Value,
                        }),
                    },
                    ty: element.clone(),
                    at,
                    category: ValueCategory::Connection,
                };
                self.wiring_form(scope, &child)
            };
            text.push_str(&format!(
                "{indent}{{\n{indent}{INDENT}[[maybe_unused]] const ::hgraph::Port<{schema}> {name} = {port};\n"
            ));
            self.with_unrolled_bindings(&[item], |emitter| {
                emitter.write_steps(scope, pass.iter().cloned(), depth + 1, text);
            });
            text.push_str(&format!("{indent}}}\n"));
        }
        if let Some(context) = self.temporal.as_mut() {
            context.roles[item] = role;
        }
    }
}
