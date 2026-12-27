//! Rust for lowered statements and scalar values inside a written node.
//! Each translated expression evaluates its operands where the IR puts them,
//! including reads inside short-circuiting conditions and branch blocks.

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_analyser::hir::{EndpointOperation, LocalId, Value as Literal};
use hgl_diagnostics::Location;
use hgl_lower::code::{
    Block, Change, Constant, Flow, StatementKind, Taken, Tested, Value, ValueKind,
};
use hgl_lower::nodes::Role;

use super::{Writer, indent, scalar_type};

/// The representations of ordinary hook values. Temporal inputs and the
/// result have only the scalar representation in this slice.
#[derive(Clone, Copy)]
enum Repr {
    Scalar(&'static str),
    Optional(&'static str),
}

impl Repr {
    fn of(ty: &Type) -> Option<Self> {
        match ty {
            Type::Nullable(inner) => scalar_type(inner).map(Self::Optional),
            _ => scalar_type(ty).map(Self::Scalar),
        }
    }

    fn text(self) -> String {
        match self {
            Self::Scalar(ty) => ty.into(),
            Self::Optional(ty) => format!("::std::option::Option<{ty}>"),
        }
    }
}

/// CTRL-5. A tail following a leave on every path is a discarded expression.
fn block_leaves(block: &Block) -> bool {
    block
        .statements
        .iter()
        .any(|statement| match &statement.kind {
            StatementKind::Leave | StatementKind::Give(_) => true,
            StatementKind::Let { value, .. }
            | StatementKind::Publish {
                change: Change::Whole(value),
                ..
            } => value_leaves(value),
            StatementKind::If(choice) => {
                value_leaves(&choice.cond)
                    || (block_leaves(&choice.then)
                        && choice.otherwise.as_ref().is_some_and(block_leaves))
            }
            StatementKind::Typed(_) => false,
        })
}

/// CTRL-5, CTRL-10. Returning flow marks a possible exit. Check that every
/// path leaves, following only the left operand of a short circuit (EXPR-6).
fn value_leaves(value: &Value) -> bool {
    use ValueKind as K;
    match &value.kind {
        K::Convert(of)
        | K::Take(Taken::Nullable, of)
        | K::TestNull(of, _, Tested::Optional | Tested::Null | Tested::Present)
        | K::Not(of)
        | K::And(of, _)
        | K::Or(of, _) => value_leaves(of),
        K::If(arms, Flow::Returning(_)) => {
            value_leaves(&arms.cond)
                || (value_leaves(&arms.then) && arms.otherwise.as_ref().is_some_and(value_leaves))
        }
        K::Do(block, tail, Flow::Returning(_)) => {
            block_leaves(block) || tail.as_deref().is_some_and(value_leaves)
        }
        _ => false,
    }
}

impl Writer<'_> {
    /// CTRL-5. Preserve statement order, including Publish followed by Leave.
    pub(super) fn block(&mut self, block: &Block, depth: usize) -> String {
        let mut text = String::new();
        let tab = indent(depth);
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Let { local, value, .. } => {
                    // EXPR-3, FN-13. Supported ordinary values are Copy.
                    let ty = &self.node.locals[*local].ty;
                    if let Some(repr) = Repr::of(ty) {
                        let from = self.fitted(value, Some(repr), depth);
                        let name = &self.locals[*local];
                        let ty = repr.text();
                        let _ = writeln!(text, "{tab}let {name}: {ty} = {from};");
                    } else {
                        self.decline(statement.at, format_args!("the local type `{ty}`"));
                    }
                }
                StatementKind::If(choice) => {
                    // CTRL-10. Branches keep their own scopes.
                    let cond = self.value(&choice.cond, depth);
                    let then = self.block(&choice.then, depth + 1);
                    let _ = write!(text, "{tab}if {cond} {{\n{then}{tab}}}");
                    if let Some(otherwise) = &choice.otherwise {
                        let other = self.block(otherwise, depth + 1);
                        let _ = write!(text, " else {{\n{other}{tab}}}");
                    }
                    text.push('\n');
                }
                StatementKind::Publish {
                    to: _,
                    change: Change::Whole(value),
                } => {
                    // TIME-7. The whole scalar is evaluated before it is written.
                    let value = self.value(value, depth);
                    // Finish the expression before borrowing the output for
                    // the write. A branch can publish and leave from inside it.
                    let _ = writeln!(text, "{tab}let temp2 = {value};\n{tab}temp0.write(temp2);");
                }
                StatementKind::Leave => {
                    // FN-7. A bare return and a publishing return both leave.
                    let _ = writeln!(text, "{tab}return Ok(());");
                }
                // FN-7. Only a value function gives a value.
                StatementKind::Give(_) => {
                    self.decline(statement.at, "a value function's `return` in a node");
                }
                StatementKind::Typed(_) => self.decline(statement.at, "a `Typed` statement"),
            }
        }
        text
    }

    /// A value using Rust's evaluation order and short-circuiting forms.
    pub(super) fn value(&mut self, value: &Value, depth: usize) -> String {
        self.fitted(value, None, depth)
    }

    /// TYPE-14, ERR-15. Propagate the expected representation into an
    /// untyped null or branch, and wrap a present scalar where required.
    fn fitted(&mut self, value: &Value, expected: Option<Repr>, depth: usize) -> String {
        use ValueKind as K;
        let at = value.at;
        let intrinsic = Repr::of(&value.ty);
        let repr = intrinsic.or(expected);
        let rust = match &value.kind {
            K::Literal(Constant::Written(literal)) => self.literal(literal, repr, at),
            K::Literal(_) => self.missing(at, "a named constant or enum member"),
            K::Read(local) => self.read(*local, at),
            K::Proved(local) => {
                // ERR-12. Lowering records which read uses the refined binding.
                let read = self.read(*local, at);
                self.take(read, "value.null", at)
            }
            K::Ask(operation, inputs) => self.ask(*operation, inputs.as_deref(), at),
            K::Convert(of) => {
                // EXPR-5, NUM-1. The lowered conversion widens to f64.
                format!("({} as f64)", self.value(of, depth))
            }
            K::Take(Taken::Nullable, of) => {
                // ERR-12. The operand carries the optional type, even if it folded to null.
                let read = self.value(of, depth);
                self.take(read, "value.null", at)
            }
            K::TestNull(of, equal, tested) => self.test_null(of, *equal, *tested, depth),
            K::Not(of) => format!("!({})", self.value(of, depth)),
            K::And(a, b) => {
                // EXPR-6. Keep the right operand under Rust's short circuit.
                format!("({} && {})", self.value(a, depth), self.value(b, depth))
            }
            K::Or(a, b) => {
                // EXPR-6. Parentheses keep a disjunction together inside a guard.
                format!("({} || {})", self.value(a, depth), self.value(b, depth))
            }
            K::If(arms, _) => {
                // CTRL-10. Only the selected arm is evaluated.
                let cond = self.value(&arms.cond, depth);
                let then = self.fitted(&arms.then, repr, depth);
                let other = match &arms.otherwise {
                    Some(arm) => self.fitted(arm, repr, depth),
                    None => self.literal(&Literal::Null, repr, at),
                };
                format!("(if {cond} {{ {then} }} else {{ {other} }})")
            }
            K::Do(block, tail, flow) => {
                let statements = self.block(block, depth + 1);
                let tab = indent(depth + 1);
                let tail = tail
                    .as_ref()
                    .map(|tail| {
                        if matches!(flow, Flow::Returning(_)) && block_leaves(block) {
                            let tail = self.value(tail, depth + 1);
                            format!("{tab}let _ = {tail};\n")
                        } else {
                            let tail = self.fitted(tail, repr, depth + 1);
                            format!("{tab}{tail}\n")
                        }
                    })
                    .unwrap_or_default();
                format!("{{\n{statements}{tail}{}}}", indent(depth))
            }
            K::Call(_) => self.missing(at, "a call in a node handler"),
            K::Typed(_) => self.missing(at, "a `Typed` expression"),
            K::Take(..) | K::OrNull(_) => self.missing(at, "a result or child payload"),
        };
        if matches!(expected, Some(Repr::Optional(_))) && matches!(intrinsic, Some(Repr::Scalar(_)))
        {
            format!("Some({rust})")
        } else {
            rust
        }
    }

    /// LEX-7, TYPE-1, TYPE-14. Write decoded literals with their Rust types.
    fn literal(&mut self, literal: &Literal, repr: Option<Repr>, at: Location) -> String {
        match literal {
            Literal::Int(value) => format!("{value}_i64"),
            // Debug prints a round-trippable float with a decimal or an exponent.
            Literal::Float(value) => format!("{value:?}_f64"),
            Literal::Bool(value) => value.to_string(),
            Literal::Null => {
                let ty = match repr {
                    Some(Repr::Optional(ty)) => ty,
                    _ => "()",
                };
                format!("None::<{ty}>")
            }
            _ => self.missing(at, "a literal outside the scalar node types"),
        }
    }

    /// TIME-1, TIME-7. Read the endpoint at the point the value is needed.
    fn read(&mut self, local: LocalId, at: Location) -> String {
        match self.node.locals[local].role {
            Role::Input | Role::Out => {
                let view = self.view(local);
                self.take(format!("{view}.value().copied()"), "value.unset_read", at)
            }
            Role::Setting | Role::Plain => self.locals[local].clone(),
            _ => self.missing(at, "a read of a cell or capability"),
        }
    }

    /// TIME-3, TIME-9. These are queries in the body, independent of
    /// subscription. For modified([]) the IR already supplies true in the
    /// body of the handler that selects it.
    fn ask(
        &mut self,
        operation: EndpointOperation,
        locals: Option<&[LocalId]>,
        at: Location,
    ) -> String {
        let all: Vec<_> = self.node.inputs.iter().map(|input| input.local).collect();
        let selected = locals.unwrap_or(&all);
        match operation {
            EndpointOperation::Valid => format!("({})", self.valid(selected)),
            EndpointOperation::Modified if locals == Some(&[]) => {
                format!("!({})", self.modified(&all))
            }
            EndpointOperation::Modified => self.modified(selected),
            EndpointOperation::IsActive if let [local] = selected => self
                .node
                .inputs
                .iter()
                .any(|input| input.local == *local && input.active)
                .to_string(),
            _ => self.missing(
                at,
                format_args!("the `{}` endpoint question", operation.name()),
            ),
        }
    }

    /// ERR-12. A test reads the declared nullable even after narrowing
    /// and still evaluates an operand whose presence is already known.
    fn test_null(&mut self, value: &Value, equal: bool, tested: Tested, depth: usize) -> String {
        let test = if equal { "is_none" } else { "is_some" };
        match tested {
            Tested::Binding(local) => format!("({}).{test}()", self.read(local, value.at)),
            Tested::Optional => format!("({}).{test}()", self.value(value, depth)),
            Tested::Null | Tested::Present => {
                let operand = self.value(value, depth);
                let result = (tested == Tested::Null) == equal;
                format!("{{ let _ = {operand}; {result} }}")
            }
        }
    }

    fn missing(&mut self, at: Location, what: impl std::fmt::Display) -> String {
        self.decline(at, what);
        String::new()
    }
}
