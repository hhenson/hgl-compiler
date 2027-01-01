//! Print the lowered statements of a hook or a value function, using the
//! same preludes, line directives and branch writer as typed value code
//! (EXPR-2, CTRL-10, FN-7).

use super::{Alternatives, Emitter, INDENT, Scope, Type};
use crate::emit::given::local_leaf;
use crate::emit::lists::fixed_list;
use crate::emit::nodes::Role;
use crate::emit::windows;
use hgl_lower::code::{Append, Bind, Effect, Otherwise, Over};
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
            StatementKind::Var { local, value } => match value {
                Some(value) => self.declare(scope, *local, None, value, indent, text),
                None => self.reserve_local(scope, *local, indent, text),
            },
            StatementKind::Set { local, value }
            | StatementKind::Do {
                effect: Effect::Store(local),
                value,
            } => {
                if self.accepts(&scope.body.locals[*local].ty, value) {
                    let name = scope.local(*local);
                    let value = self.code_value(scope, value);
                    text.push_str(&format!("{indent}{name} = {value};\n"));
                }
            }
            StatementKind::Do { value, effect } => {
                let written = self.code_value(scope, value);
                if matches!(effect, Effect::Void) {
                    text.push_str(&format!("{indent}{written};\n"));
                } else {
                    text.push_str(&format!("{indent}static_cast<void>({written});\n"));
                }
            }
            StatementKind::Append { local, kind, parts } => {
                let name = scope.local(*local);
                for part in parts {
                    let more = self.code_value(scope, part);
                    let written = match kind {
                        Append::Text => format!("{name}.append({more})"),
                        Append::Bytes(at) => self.append_bytes(scope, &name, more, *at),
                    };
                    text.push_str(&format!("{indent}{written};\n"));
                }
            }
            StatementKind::While {
                cond,
                returning,
                body,
            } => {
                let Some(header) = self
                    .code_condition(scope, cond)
                    .and_then(|cond| self.while_loop(scope, cond, statement.at, || *returning))
                else {
                    return false;
                };
                text.push_str(&format!("{indent}{header}\n{indent}{{\n"));
                self.code_block(scope, body, depth + 1, text);
                text.push_str(&format!("{indent}}}\n"));
            }
            StatementKind::For { binds, over, body } => {
                let names: Vec<_> = binds.iter().map(|&(id, _)| scope.local(id)).collect();
                let header = match over {
                    Over::Range { from, to } => {
                        let int = hgl_analyser::Type::Scalar(hgl_analyser::Scalar::I64);
                        if !self.accepts(&int, from) || !self.accepts(&int, to) {
                            "for (;;) { break;".to_string()
                        } else {
                            self.range_loop(scope, from, to, &names[0], |e, s, v| {
                                e.code_value(s, v)
                            })
                        }
                    }
                    Over::Values { value, temporary } => {
                        let copied = binds.iter().any(|&(_, bind)| bind == Bind::Copy);
                        let Some(header) = self.collection_loop(
                            scope,
                            &names,
                            &value.ty,
                            copied,
                            *temporary,
                            statement.at,
                            indent,
                            |e, s| e.code_value(s, value),
                        ) else {
                            return false;
                        };
                        header
                    }
                };
                text.push_str(&format!("{indent}{header}\n"));
                self.code_block(scope, body, depth + 1, text);
                text.push_str(&format!("{indent}}}\n"));
            }
            StatementKind::Switch {
                reserve,
                on,
                cases,
                otherwise,
            } => {
                self.code_block(scope, reserve, depth, text);
                let otherwise = match otherwise {
                    Otherwise::Default(body) => super::Otherwise::Default(body),
                    Otherwise::Covered => super::Otherwise::Covered,
                    Otherwise::Unmatched => super::Otherwise::Unmatched,
                };
                self.switch_text(
                    scope,
                    (&on.ty, statement.at, Vec::new()),
                    |e, s| e.code_value(s, on),
                    cases.iter().map(|(label, body)| (label, body)),
                    |e, s, label| e.code_value(s, label),
                    otherwise,
                    |e, s, body, depth, text| e.code_block(s, body, depth, text),
                    depth,
                    text,
                );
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
                if let Some((view, observed)) = self.passed_on(scope, value, &result) {
                    let at = self.source_location(statement.at);
                    text.push_str(&format!(
                        "{indent}{}\n",
                        self.pass_on(&view, &at, observed.as_deref())
                    ));
                    return true;
                }
                if windows::refuses_value(self, value) {
                    return false;
                }
                let written = self.code_value(scope, value);
                text.push_str(&self.publish_result(&result, &written, statement.at, indent));
            }
            StatementKind::Give(value) => self.give(scope, value.as_ref(), indent, text),
            StatementKind::Leave => text.push_str(&format!("{indent}return;\n")),
            StatementKind::Typed(stmt) => self.statement_text(scope, stmt, depth, text),
            // EXPR-3. This target writes the typed statement that has the plan.
            StatementKind::SetPart { .. } => unreachable!("a plan stands beside its statement"),
        }
        true
    }
}

impl Emitter<'_> {
    /// TIME-7, TIME-9a.3. A matching fixed-list input or an input that holds
    /// a window or abstract struct passes on its delta. Use the declared
    /// endpoint type before a window read turns into a list of samples (TYPE-11).
    fn passed_on(
        &mut self,
        scope: &mut Scope,
        value: &Value,
        result: &Type,
    ) -> Option<(String, Option<String>)> {
        if let ValueKind::Read(local) = value.kind
            && self.role(local) == Role::Input
            && self.input_reader(local).is_none()
            && scope.body.locals[local].ty == *result
            && !matches!(result, Type::RollingWindow { .. })
            && (fixed_list(result)
                || self.keeps_given(result)
                || windows::holds_window(self.program, result))
        {
            scope.read = true;
            scope.acted = true;
            let view = self.view(&scope.body.locals, local)?;
            return Some((view, self.observation(local)));
        }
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
        self.structure_delta_view(scope, endpoint)
            .map(|view| (view, None))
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
