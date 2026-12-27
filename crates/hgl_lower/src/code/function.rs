//! Value functions (FN-1): the `expect` lines and the statements of each,
//! once for every concrete body, for a target to print.
//!
//! A `const fn`, an HGL candidate of an operator (GEN-4) and each instance
//! of a generic one (GEN-2) has a [`Function`] in [`Functions`]. It uses the
//! value code of a node's hooks ([`super::Block`]), except that a `return`
//! gives the function's value ([`StatementKind::Give`]) where a hook's
//! publishes and leaves (FN-7).
//!
//! The body of a function written in place stays typed: its call holds it
//! ([`super::Target::Anonymous`]).

use super::{
    Block, Calls, Change, Lower, Pending, Propagation, Returns, StatementKind, Value, ValueKind,
};
use crate::copies::Copies;
use crate::instances::Instances;
use crate::nodes::{Local, Role};
use crate::operations::Operations;
use hgl_analyser::hir::{Body, Expectations};
use hgl_analyser::{DeclarationKind, Detail, Program, Role as Declared, Signature, Type};
use hgl_diagnostics::Location;

/// One concrete value function (GEN-2).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FunctionId {
    /// Module and declaration positions in the analysed program.
    pub declaration: (usize, usize),
    /// The instance suffix within that declaration, if specialised.
    pub instance: Option<String>,
}

/// What a call of a value function runs: its checks in the order written,
/// and then its body (FN-20).
#[derive(Debug, Clone)]
pub struct Function {
    /// Which declaration and instance.
    pub of: FunctionId,
    /// The declaration's name.
    pub at: Location,
    /// In the body's local numbering. The parameters come first.
    pub locals: Vec<Local>,
    /// How many of `locals` are parameters, in signature order.
    pub parameters: usize,
    /// The type of what it gives, absent for a function that gives nothing.
    pub result: Option<Type>,
    /// The `expect` lines in written order.
    pub checks: Vec<Check>,
    /// What the checks read by index: the parameters, then the bindings of
    /// their own blocks. The body's `locals` are numbered apart.
    pub checked: Vec<Local>,
    /// What a false check does.
    pub raises: Raises,
    /// Which contextual reads in the checks and the body end the function
    /// with its own error (ERR-5).
    pub propagates: Propagation,
    /// The statements in execution order.
    pub body: Block,
}

/// One `expect` line (FN-20).
#[derive(Debug, Clone)]
pub struct Check {
    /// Where the line is written.
    pub at: Location,
    /// The condition as written, which the failure's message has.
    pub written: String,
    /// The code of the failure.
    pub code: String,
    /// The condition.
    pub holds: Value,
}

/// How a function's false check fails (ERR-5, FN-20).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Raises {
    /// An execution failure of the call (ERR-1).
    Fails,
    /// The `err(...)` that a function giving `result<U, error>` returns.
    GivesErr,
}

impl Raises {
    /// How a value function that gives `result` raises.
    pub fn of(result: Option<&Type>) -> Self {
        match result {
            Some(Type::Result { error, .. }) if **error == Type::Error => Raises::GivesErr,
            _ => Raises::Fails,
        }
    }
}

/// What still has its typed form, in each function (#3782).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Remaining {
    /// Statements, each counted once with everything in it.
    pub statements: usize,
    /// Values in lowered statements and checks, counted in the same way.
    pub values: usize,
}

/// All value functions with a body, in identity order.
#[derive(Default)]
pub struct Functions(Vec<Function>);

impl Functions {
    /// The function of `declaration`, or its instance of suffix `instance`.
    pub fn get(&self, declaration: (usize, usize), instance: Option<&str>) -> Option<&Function> {
        self.0
            .binary_search_by(|function| {
                (function.of.declaration, function.of.instance.as_deref())
                    .cmp(&(declaration, instance))
            })
            .ok()
            .map(|index| &self.0[index])
    }

    /// All functions, ordered by declaration and instance suffix.
    pub fn iter(&self) -> impl Iterator<Item = &Function> {
        self.0.iter()
    }

    pub(crate) fn of(program: &Program, instances: &Instances, operations: &Operations) -> Self {
        let mut functions = Vec::new();
        let pending = Pending::default();
        for (module, unit) in program.modules.iter().enumerate() {
            for (index, written) in unit.declarations.iter().enumerate() {
                if !matches!(
                    written.kind,
                    DeclarationKind::Function(Declared::Value)
                        | DeclarationKind::Implementation(Declared::Value, _)
                ) {
                    continue;
                }
                let mut add = |instance: Option<&str>,
                               signature: &Signature,
                               body: &Body,
                               checks: Option<&Expectations>| {
                    let of = FunctionId {
                        declaration: (module, index),
                        instance: instance.map(str::to_owned),
                    };
                    let copies = Copies::of(program, body);
                    let lower = Lower {
                        program,
                        signature,
                        body,
                        copies: &copies,
                        returns: Returns::Gives,
                        reads: &[],
                        selected_empty: false,
                        calls: Calls {
                            instances,
                            operations,
                            copies: &copies,
                            pending: &pending,
                            recorder: false,
                            graph: false,
                            written: None,
                        },
                    };
                    functions.push(Function::lower(of, written.at, &lower, checks));
                };
                if !instances.instanced(program, module, index)
                    && let Some(Detail::Callable(signature)) = unit.details.get(index)
                    && let Some(Some(body)) = unit.bodies.get(index)
                {
                    add(None, signature, body, unit.expectations.get(index));
                }
                for instance in instances.declared(module, index) {
                    add(
                        Some(&instance.suffix),
                        &instance.signature,
                        &instance.body,
                        instance.expectations.as_ref(),
                    );
                }
            }
        }
        // `get` searches by the same order.
        functions.sort_by(|left, right| left.of.cmp(&right.of));
        crate::check::debug_functions(&functions);
        Self(functions)
    }
}

impl Function {
    fn lower(
        of: FunctionId,
        at: Location,
        lower: &Lower,
        expectations: Option<&Expectations>,
    ) -> Self {
        let mut propagates = Propagation::of(&lower.body.statements);
        let mut checks = Vec::new();
        let mut checked = Vec::new();
        if let Some(lines) = expectations.filter(|lines| !lines.lines.is_empty()) {
            // EXPR-3. The conditions' own bindings follow the copy rule, as
            // the statements of a body do.
            let body = lines.as_body();
            let copies = Copies::of(lower.program, &body);
            let guard = Lower {
                body: &body,
                copies: &copies,
                ..*lower
            };
            for line in &lines.lines {
                line.condition.walk(&mut |part| propagates.observe(part));
                checks.push(Check {
                    at: line.at,
                    written: line.written.clone(),
                    code: line.code.clone(),
                    holds: guard.values().value(&line.condition),
                });
            }
            checked = locals(&body);
        }
        Self {
            of,
            at,
            locals: locals(lower.body),
            parameters: lower.signature.parameters.len(),
            result: lower.signature.result.clone(),
            checks,
            checked,
            raises: Raises::of(lower.signature.result.as_ref()),
            propagates,
            body: lower.block(&lower.body.statements),
        }
    }

    /// What lowering has not moved of the checks and the body.
    pub fn remaining(&self) -> Remaining {
        let mut remaining = Remaining::default();
        for check in &self.checks {
            remaining.value(&check.holds);
        }
        remaining.block(&self.body);
        remaining
    }
}

/// The locals of `body`. One that holds a caller's endpoint, which a
/// function written in place captured, is asked about and read as a held
/// child is (FN-14, ERR-14).
fn locals(body: &Body) -> Vec<Local> {
    body.locals
        .iter()
        .map(|local| Local {
            name: local.name.clone(),
            ty: local.ty.clone(),
            role: if matches!(local.ty, Type::Endpoint(_)) {
                Role::Held
            } else {
                Role::Plain
            },
        })
        .collect()
}

impl Remaining {
    fn block(&mut self, block: &Block) {
        for statement in &block.statements {
            match &statement.kind {
                StatementKind::Typed(_) => self.statements += 1,
                StatementKind::Let { value, .. }
                | StatementKind::Give(Some(value))
                | StatementKind::Publish {
                    change: Change::Whole(value),
                    ..
                } => self.value(value),
                StatementKind::If(choice) => {
                    self.value(&choice.cond);
                    self.block(&choice.then);
                    if let Some(arm) = &choice.otherwise {
                        self.block(arm);
                    }
                }
                StatementKind::Give(None) | StatementKind::Leave => {}
            }
        }
    }

    fn value(&mut self, value: &Value) {
        use ValueKind as K;
        match &value.kind {
            K::Typed(_) => self.values += 1,
            K::Literal(_) | K::Read(_) | K::Proved(_) | K::Ask(..) => {}
            K::Convert(of) | K::OrNull(of) | K::Take(_, of) | K::TestNull(of, ..) | K::Not(of) => {
                self.value(of);
            }
            K::And(left, right) | K::Or(left, right) => {
                self.value(left);
                self.value(right);
            }
            K::If(arms, _) => {
                self.value(&arms.cond);
                self.value(&arms.then);
                if let Some(arm) = &arms.otherwise {
                    self.value(arm);
                }
            }
            K::Do(block, tail, _) => {
                self.block(block);
                if let Some(tail) = tail {
                    self.value(tail);
                }
            }
            K::Call(call) => {
                for argument in &call.arguments {
                    self.value(&argument.value);
                }
            }
        }
    }
}
