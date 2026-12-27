//! Rust for lowered statements and scalar values inside a written node.
//! Each translated expression evaluates its operands where the IR puts them,
//! including reads inside short-circuiting conditions and branch blocks.

use std::fmt::Write as _;

use hgl_analyser::hir::{EndpointOperation, LocalId, Value as Literal};
use hgl_analyser::{Detail, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{
    Block, Call, Change, Constant, Flow, Hold, Pass, Source, StatementKind, Taken, Target, Tested,
    Value, ValueKind,
};
use hgl_lower::nodes::Role;

use crate::natives::{self, Native, Policy};
use crate::program::place;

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
            StatementKind::Leave => true,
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
        K::Call(call) => call
            .arguments
            .iter()
            .any(|argument| value_leaves(&argument.value)),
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
                    } else if value.has_call_text() {
                        self.decline(value.at, "a formatter with `Call.text`");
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
            K::Call(call) => self.call(call, value, depth),
            K::Typed(_) if value.has_call_text() => {
                self.missing(at, "a formatter with `Call.text`")
            }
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

    /// NATIVE-7, ERR-17.3. Choose the same operation body as a lifted call
    /// and attach an escaping failure to this operation's source location.
    fn call(&mut self, call: &Call, value: &Value, depth: usize) -> String {
        let at = value.at;
        let program = self.lowered.program;
        let (module, declaration) = match &call.target {
            Ok(Target::Anonymous(_)) => return self.missing(at, "a `Target::Anonymous` call"),
            Err(open) => return self.missing(at, format_args!("an unresolved call ({open:?})")),
            _ => call.declaration.expect("a resolved named call"),
        };
        let declared = &program.modules[module].declarations[declaration];
        let name = &declared.name;
        let Detail::Callable(signature) = &program.modules[module].details[declaration] else {
            unreachable!("a resolved call has a signature");
        };
        for argument in &call.arguments {
            let form = match argument.pass {
                Pass::Place { .. } => "Pass::Place",
                Pass::CopyBack => "Pass::CopyBack",
                Pass::Endpoint(_) => "Pass::Endpoint",
                Pass::Entries => "Pass::Entries",
                _ => continue,
            };
            return self.missing(at, format_args!("`{form}` in a call of `{name}`"));
        }
        if let Some((_, _, stop)) = &call.stop {
            return self.missing(at, format_args!("the call of `{name}` ({stop:?})"));
        }
        // NUM-11. Check equality options before selecting the exact body.
        for argument in &call.arguments {
            let parameter = &signature.parameters[argument.parameter];
            if name == "eq_"
                && parameter.configuration
                && natives::is_tolerance(&parameter.name)
                && !matches!(
                    argument.value.kind,
                    ValueKind::Literal(Constant::Written(Literal::Float(0.0) | Literal::Int(0)))
                )
            {
                return self.missing(
                    at,
                    format_args!("the operation `eq_` with a nondefault `{}`", parameter.name),
                );
            }
        }
        let native = match call.target {
            Ok(Target::Operation(id)) => {
                let policy = natives::policy(signature, &call.generics);
                let selected = policy.map_or(Policy::None, |(_, _, selected)| selected);
                let Some((_, native)) =
                    natives::candidates(id).find(|(_, native)| native.policy == selected)
                else {
                    if let Some((option, member, _)) = policy {
                        return self.missing(
                            at,
                            format_args!(
                                "the operation `{name}` with `{option}: .{}`",
                                member.unwrap_or("unknown")
                            ),
                        );
                    }
                    return self.missing(at, format_args!("the operation `{name}`"));
                };
                native
            }
            _ if natives::boolean_equality(program, module, declaration, &call.generics) => {
                &natives::BOOL_EQUAL
            }
            _ => {
                if let Some(symbol) = program
                    .source_text(at.file)
                    .and_then(|source| source.get(at.span.range()))
                    && symbol
                        .chars()
                        .all(|character| "+-*/%<>=!&|^~".contains(character))
                    && !symbol.is_empty()
                {
                    return self.missing(
                        at,
                        format_args!("the `Target::Function` call of `{name}` (`{symbol}`)"),
                    );
                }
                return self.missing(at, format_args!("the `Target::Function` call of `{name}`"));
            }
        };
        if scalar_type(&value.ty).is_none() {
            return self.missing(
                at,
                format_args!("the result type `{}` of `{name}`", value.ty),
            );
        }
        self.operation(call, signature, native, at, depth)
    }

    /// EXPR-2, EXPR-13. Lowering chooses when to hold operands. Scalar
    /// operands are Copy, so both ordered forms use the same Rust binding.
    fn operation(
        &mut self,
        call: &Call,
        signature: &hgl_analyser::Signature,
        native: &Native,
        at: Location,
        depth: usize,
    ) -> String {
        let hold = call.hold(false) != Hold::No;
        let mut before = String::new();
        let mut values = vec![String::new(); call.arguments.len()];
        let mut parameters = vec![String::new(); call.arguments.len()];
        for (index, argument) in call.arguments.iter().enumerate() {
            let parameter = &signature.parameters[argument.parameter];
            let value = &argument.value;
            if native.name == "eq_"
                && parameter.configuration
                && natives::is_tolerance(&parameter.name)
            {
                continue;
            }
            let ty = argument.fits.as_ref().unwrap_or(&argument.held);
            let Some(repr @ Repr::Scalar(rust_ty)) = Repr::of(ty) else {
                return self.missing(
                    at,
                    format_args!("the argument type `{ty}` of `{}`", native.name),
                );
            };
            // A default belongs to another scope. Only scalar literals can
            // be emitted here without borrowing that scope's bindings.
            if matches!(argument.source, Source::Default(_))
                && !matches!(value.kind, ValueKind::Literal(Constant::Written(_)))
            {
                return self.missing(at, format_args!("the default for `{}`", parameter.name));
            }
            let mut operand = self.fitted(value, Some(repr), depth);
            if rust_ty == "f64" && scalar_type(&value.ty) == Some("i64") {
                operand = format!("({operand} as f64)");
            }
            if hold {
                let temporary = format!("temp{}", index + 3);
                let _ = write!(before, "let {temporary}: {rust_ty} = {operand}; ");
                operand = temporary;
            }
            parameters[index] = format!("{}: {rust_ty}", parameter.name);
            values[index] = operand;
        }
        let ordered = |parts: &[String]| {
            call.order
                .iter()
                .map(|&index| parts[index].as_str())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        };
        self.piece.rules |= native.uses_rules();
        self.piece.fails |= native.fails;
        let body = native.rust;
        let params = ordered(&parameters);
        let values = ordered(&values);
        // Call arguments evaluate outside the closure, so a return or
        // failure from an operand still exits the surrounding node.
        let mut result = format!("(|{params}| {{ {body} }})({values})");
        if native.fails {
            let at = place(self.lowered, self.node.of.declaration.0, at);
            result = format!("{result}.map_err(|fault| crate::failed(fault, {at}))?");
        }
        format!("{{ {before}{result} }}")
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
