//! Print the lowered statements of a hook or a value function, using the
//! same preludes, line directives and branch writer as typed value code
//! (EXPR-2, CTRL-10, FN-7).

use super::{Alternatives, Emitter, INDENT, Scope};
use crate::emit::given::local_leaf;
use crate::emit::nodes::OUT;
use crate::emit::{losses, nullables, windows};
use crate::runtime;
use hgl_analyser::hir::ExprKind;
use hgl_lower::code::{Block, Change, Choice, Statement, StatementKind, Value, ValueKind};

impl Emitter<'_> {
    /// The statements of a hook, a value function or one of their branches.
    /// TIME-5, FN-7. Stamp the publication and leave of one return together.
    pub(in crate::emit) fn code_block(
        &mut self,
        scope: &mut Scope,
        block: &Block,
        depth: usize,
        text: &mut String,
    ) {
        let indent = INDENT.repeat(depth);
        let groups = block.statements.chunk_by(|left, right| {
            left.at == right.at
                && matches!(left.kind, StatementKind::Publish { .. })
                && matches!(right.kind, StatementKind::Leave)
        });
        for group in groups {
            let mut whole = String::new();
            self.with_statement_prelude(scope, depth, &mut whole, |emitter, scope, written| {
                for statement in group {
                    if !emitter.code_action(scope, statement, depth, &indent, written) {
                        break;
                    }
                }
            });
            self.push_stamped(scope, group[0].at, &whole, text);
        }
    }

    /// One action inside the original statement's prelude and line stamps.
    /// A refused publication also suppresses its leave.
    pub(in crate::emit) fn code_action(
        &mut self,
        scope: &mut Scope,
        statement: &Statement,
        depth: usize,
        indent: &str,
        text: &mut String,
    ) -> bool {
        match &statement.kind {
            StatementKind::Let { local, bind, value } => {
                self.declare(scope, *local, Some(*bind), value, indent, text)
            }
            StatementKind::If(choice) => self.if_text(scope, choice.as_ref(), depth, text),
            StatementKind::Publish {
                to,
                change: Change::Whole(value),
            } => {
                debug_assert!(to.path.is_empty());
                let Some(result) = self
                    .temporal
                    .as_ref()
                    .filter(|_| self.publishing(scope))
                    .and_then(|c| c.result.clone())
                else {
                    self.unsupported(
                        statement.at,
                        if to.root.is_some() {
                            "this assignment to `out`"
                        } else {
                            "a `return` with a value here"
                        },
                    );
                    return false;
                };
                if nullables::refuses_tuple_delta(self, &result, &value.ty, value.at)
                    || value.any_result(&mut |leaf| match &leaf.kind {
                        ValueKind::Typed(expr) => losses::refuses_lost_field(self, &result, expr),
                        _ => false,
                    })
                    || windows::refuses_value(self, value)
                {
                    return false;
                }
                if let Some(view) = self.passed_on(scope, value) {
                    let at = self.source_location(statement.at);
                    text.push_str(&format!(
                        "{indent}::{}::pass_on({OUT}, {view}, {at});\n",
                        runtime::NAMESPACE
                    ));
                    return true;
                }
                let written = self.code_value(scope, value);
                text.push_str(&self.publish_result(&result, &written, statement.at, indent));
            }
            StatementKind::Give(value) => self.give(scope, value.as_ref(), indent, text),
            StatementKind::Leave => text.push_str(&format!("{indent}return;\n")),
            StatementKind::Typed(stmt) => self.statement_text(scope, stmt, depth, text),
        }
        true
    }
}

impl Emitter<'_> {
    /// TIME-9a.3, TIME-7: the endpoint that `value` names, where its type has
    /// a plain abstract struct in it. It has no whole value to publish, so
    /// what it published in the cycle is passed on.
    fn passed_on(&mut self, scope: &mut Scope, value: &Value) -> Option<String> {
        if !self.keeps_given(&value.ty) {
            return None;
        }
        let named;
        let endpoint = match &value.kind {
            ValueKind::Read(local) => {
                named = local_leaf(value, *local);
                &named
            }
            ValueKind::Typed(expr) => &**expr,
            _ => return None,
        };
        // TIME-7: a child with no delta passes nothing on, "and nothing fails".
        let endpoint = match &endpoint.kind {
            ExprKind::CheckedChild {
                read,
                result: false,
                ..
            } => read,
            _ => endpoint,
        };
        self.structure_view(scope, endpoint)
    }
}

impl<'i> Alternatives<'i> for &'i Choice {
    type Arm = (&'i Block, bool);

    fn condition(self, emitter: &mut Emitter, scope: &mut Scope) -> Option<String> {
        emitter.code_condition(scope, &self.cond)
    }

    fn then(self) -> Self::Arm {
        (&self.then, false)
    }

    fn otherwise(self) -> Option<Self::Arm> {
        self.otherwise.as_ref().map(|arm| (arm, self.chained))
    }

    fn else_if((arm, chained): Self::Arm) -> Option<Self> {
        if chained && let StatementKind::If(next) = &arm.statements[0].kind {
            return Some(next);
        }
        None
    }

    fn write(
        (arm, _): Self::Arm,
        emitter: &mut Emitter,
        scope: &mut Scope,
        depth: usize,
        text: &mut String,
    ) {
        emitter.code_block(scope, arm, depth, text);
    }
}
