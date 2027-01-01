//! Value functions (FN-1): the `expect` lines and the statements of each,
//! once for every concrete body, for a target to print.
//!
//! A `const fn`, an HGL candidate of an operator (GEN-4) and each instance
//! of a generic one (GEN-2) has a [`Function`] in [`Functions`]. It uses the
//! value code of a node's hooks ([`super::Block`]), except that a `return`
//! gives the function's value ([`super::StatementKind::Give`]) where a hook's
//! publishes and leaves (FN-7).
//!
//! The body of a function written in place stays typed: its call holds it
//! ([`super::Target::Anonymous`]). [`super::Call::anonymous`] lowers it for a target that
//! reads no typed tree.

use std::collections::HashSet;

use super::{
    Bind, Block, Calls, Constant, Lower, Pending, Propagation, Reads, Returns, Statement,
    StatementKind, Value,
};
use crate::copies::Copies;
use crate::instances::Instances;
use crate::nodes::{Local, Role};
use crate::operations::Operations;
use hgl_analyser::hir::{
    Body, Callee, Expectations, Expr, ExprKind, Node, Stmt, walk_statement_nodes,
};
use hgl_analyser::{
    DeclarationKind, Detail, LocalKind, Program, Role as Declared, Signature, Type,
};
use hgl_diagnostics::Location;

/// One concrete value function (GEN-2).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct FunctionId {
    /// Module and declaration positions in the analysed program.
    pub declaration: (usize, usize),
    /// The instance suffix within that declaration, if specialised.
    pub instance: Option<String>,
}

/// FN-12: one use of a list as a parameter of another call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ListCall {
    /// Identifies arguments of the same invocation within this function.
    pub site: usize,
    /// The selected function and concrete instance.
    pub function: FunctionId,
    /// The argument's slot after binding names and expanding packs.
    pub parameter: usize,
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
    /// FN-12: per parameter, the calls that also receive the list.
    /// None for parameters needing ownership or of another type.
    pub list_calls: Vec<Option<Vec<ListCall>>>,
    /// The statements in execution order.
    pub body: Block,
}

/// The body of a value function written in place (FN-14, FN-17), lowered as that of a
/// [`Function`] is. It has no `expect` lines (FN-20).
#[derive(Debug, Clone)]
pub struct Anonymous {
    /// Where the function is written.
    pub at: Location,
    /// In the body's local numbering: the parameters, what it captures, and then the rest.
    pub locals: Vec<Local>,
    /// How many of `locals` the call gives, what it captures among them.
    pub parameters: usize,
    /// The type of what it gives, absent for a function that gives nothing.
    pub result: Option<Type>,
    /// As [`Function::raises`].
    pub raises: Raises,
    /// As [`Function::propagates`].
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

    /// UNIT-13. The constants of the program whose value is computed, each as a
    /// function of no parameter that gives it. One that is a literal is read where it
    /// is named ([`Constant::literal`]).
    pub(crate) fn constants(
        program: &Program,
        instances: &Instances,
        operations: &Operations,
    ) -> Self {
        let mut constants = Vec::new();
        let pending = Pending::default();
        for (module, unit) in program.modules.iter().enumerate() {
            for (index, constant) in unit.constants.iter().enumerate() {
                let (Some(constant), Some(Detail::Constant(ty))) =
                    (constant, unit.details.get(index))
                else {
                    continue;
                };
                if Constant::simple_initializer(program, module, index) {
                    continue;
                }
                let at = constant.value.at;
                let body = constant.clone().into_body();
                let calls = (instances, operations, &pending);
                // CTRL-10. The statements of a block in it are those of a value function.
                let value = standing_alone(program, calls, &body, Some(ty), |lower| {
                    lower.values().value(&constant.value)
                });
                let given = StatementKind::Give(Some(value));
                constants.push(Function {
                    of: FunctionId {
                        declaration: (module, index),
                        instance: None,
                    },
                    at: unit.declarations[index].at,
                    locals: locals(program, &body),
                    parameters: 0,
                    result: Some(ty.clone()),
                    checks: Vec::new(),
                    checked: Vec::new(),
                    raises: Raises::Fails,
                    propagates: Propagation::default(),
                    list_calls: Vec::new(),
                    body: Block {
                        statements: vec![Statement::new(at, given)],
                    },
                });
            }
        }
        // Made in the order that `get` searches by: the modules, and then their
        // declarations.
        Self(constants)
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
                for concrete in instances.concrete(program, module, index) {
                    let of = FunctionId {
                        declaration: (module, index),
                        instance: concrete.instance.map(str::to_owned),
                    };
                    let copies = Copies::of(program, concrete.body);
                    let calls = Calls::of(instances, operations, &copies, &pending);
                    let plans = crate::optimise::Optimisations::of(concrete.body);
                    let typed = (concrete.signature, concrete.body);
                    let lower = Lower::gives(program, typed, &plans, calls);
                    let checks = concrete.expectations;
                    functions.push(Function::lower(of, written.at, &lower, checks));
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
        let mut list_calls: Vec<_> = lower
            .signature
            .parameters
            .iter()
            .map(|p| (!p.var && matches!(p.ty, Type::List { size: None, .. })).then(Vec::new))
            .collect();
        let mut site = 0;
        list_uses(lower, &mut list_calls, &mut site);
        let mut checks = Vec::new();
        let mut checked = Vec::new();
        if let Some(lines) = expectations.filter(|lines| !lines.lines.is_empty()) {
            within_checks(lower, lines, |guard| {
                // FN-20: guards share the parameters but have their own locals.
                list_uses(guard, &mut list_calls, &mut site);
                for line in &lines.lines {
                    line.condition.walk(&mut |part| propagates.observe(part));
                    checks.push(Check {
                        at: line.at,
                        written: line.written.clone(),
                        code: line.code.clone(),
                        holds: guard.values().value(&line.condition),
                    });
                }
                checked = locals(guard.program, guard.body);
            });
        }
        Self {
            of,
            at,
            locals: locals(lower.program, lower.body),
            parameters: lower.signature.parameters.len(),
            result: lower.signature.result.clone(),
            checks,
            checked,
            raises: Raises::of(lower.signature.result.as_ref()),
            propagates,
            list_calls,
            body: lower.block(&lower.body.statements),
        }
    }
}

impl super::Call {
    /// FN-14, FN-17. The function that this calls, where that is a value function written
    /// in place. Its arguments are those of the call, which binds what it captures too.
    pub fn anonymous(&self, lowered: &crate::Lowered) -> Option<Anonymous> {
        let Ok(super::Target::Anonymous(function)) = &self.target else {
            return None;
        };
        if !function.template.value {
            return None;
        }
        let (program, body) = (lowered.program, &function.body);
        let signature = crate::wire::anonymous_signature(function);
        let copies = Copies::of(program, body);
        let pending = Pending::default();
        let plans = crate::optimise::Optimisations::of(body);
        let (instances, operations) = (&lowered.instances, &lowered.operations);
        let calls = Calls::of(instances, operations, &copies, &pending);
        let lower = Lower::gives(program, (&signature, body), &plans, calls);
        Some(Anonymous {
            at: function.at,
            locals: locals(program, body),
            parameters: signature.parameters.len(),
            result: signature.result.clone(),
            raises: Raises::of(signature.result.as_ref()),
            propagates: Propagation::of(&body.statements),
            body: lower.block(&body.statements),
        })
    }
}

/// Gives `look` the context in which `body` is lowered as value code that is of no function: a
/// constant, or a part of a graph (UNIT-13, FN-3). Its locals are its own and none is a
/// parameter. `result` is the type of what it gives, where it gives something.
pub(crate) fn standing_alone<T>(
    program: &Program,
    (instances, operations, pending): (&Instances, &Operations, &Pending),
    body: &Body,
    result: Option<&Type>,
    look: impl FnOnce(&Lower) -> T,
) -> T {
    let copies = Copies::of(program, body);
    let plans = crate::optimise::Optimisations::of(body);
    let signature = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: result.cloned(),
        reference: false,
    };
    let calls = Calls::of(instances, operations, &copies, pending);
    look(&Lower::gives(program, (&signature, body), &plans, calls))
}

/// FN-20. Gives `look` the context in which the conditions of `lines` are lowered: value
/// code, where each parameter is an ordinary value, in a node too. They have locals of
/// their own, and their bindings follow the copy rule as those of a body do (EXPR-3).
pub(crate) fn within_checks<T>(
    lower: &Lower,
    lines: &Expectations,
    look: impl FnOnce(&Lower) -> T,
) -> T {
    let body = lines.as_body();
    let copies = Copies::of(lower.program, &body);
    let plans = crate::optimise::Optimisations::of(&body);
    look(&Lower {
        optimisations: Some(&plans),
        body: &body,
        copies: &copies,
        returns: Returns::Gives,
        selected_empty: false,
        reads: &[],
        ..*lower
    })
}

/// FN-12, CTRL-12, EXPR-7, EXPR-17: every read must be a supported source,
/// an index, a reference binding, an argument to another reader or a
/// result that can take ownership as it leaves the call.
fn list_uses(lower: &Lower, calls: &mut [Option<Vec<ListCall>>], site: &mut usize) {
    if calls.iter().all(Option::is_none) {
        return;
    }
    let locals = &lower.body.locals;
    let instances = lower.calls.instances;
    let mut roots = vec![None; locals.len()];
    for (slot, uses) in calls.iter().enumerate() {
        if uses.is_some() {
            roots[slot] = Some(slot);
        }
    }
    let mut reads = vec![0; calls.len()];
    let mut supported = vec![0; calls.len()];
    let mut returned = HashSet::new();
    let mut bound_callables = HashSet::new();
    walk_statement_nodes(&lower.body.statements, &mut |node| {
        let root = |expr: &hgl_analyser::hir::Expr| roots[expr.local_read()?];
        match node {
            Node::Statement(Stmt::Return {
                value: Some(value), ..
            }) => {
                returned_lists(value, lower.signature.result.as_ref(), &mut returned);
            }
            Node::Statement(Stmt::Declare {
                local,
                value: Some(value),
            }) => {
                let Some(slot) = root(value) else {
                    return;
                };
                let binding = &locals[*local];
                if binding.kind != LocalKind::Let || binding.ty != value.ty {
                    return;
                }
                let bind = lower.bind(
                    lower.program,
                    &lower.body.locals,
                    lower.copies,
                    *local,
                    &binding.ty,
                    value,
                );
                if bind == Bind::Refer {
                    roots[*local] = Some(slot);
                    supported[slot] += 1;
                }
            }
            Node::Statement(Stmt::For { sequence, .. }) => {
                if let Some(slot) = root(sequence) {
                    supported[slot] += 1;
                }
            }
            Node::Expression(expr) => match &expr.kind {
                ExprKind::Index { base, .. }
                | ExprKind::ListComprehension { sequence: base, .. } => {
                    if let Some(slot) = root(base) {
                        supported[slot] += 1;
                    }
                }
                ExprKind::StaticCallable(callee) => {
                    if !bound_callables.contains(&std::ptr::from_ref(expr)) {
                        reject_captures(callee, &roots, calls);
                    }
                }
                ExprKind::Call {
                    callee, arguments, ..
                } => {
                    *site += 1;
                    if let Callee::Anonymous(function) = callee {
                        if let Some(bound) =
                            crate::wire::anonymous_arguments(locals, function, arguments)
                        {
                            let slots = anonymous_list_calls(lower, function, site);
                            for (index, arg) in bound.iter().enumerate() {
                                let Some(slot) = root(&arg.value) else {
                                    continue;
                                };
                                let forwarded = arg
                                    .parameter
                                    .and_then(|parameter| slots.get(parameter))
                                    .and_then(Option::as_ref);
                                if let Some(forwarded) = forwarded {
                                    if let Some(uses) = &mut calls[slot] {
                                        uses.extend(forwarded.iter().cloned());
                                    }
                                    supported[slot] += usize::from(index < arguments.len());
                                } else {
                                    calls[slot] = None;
                                }
                            }
                        } else {
                            reject_captures(callee, &roots, calls);
                        }
                        return;
                    }
                    let made = instances.find_call(lower.program, callee, arguments);
                    if let Some(instance) = made {
                        for (index, arg) in arguments.iter().enumerate() {
                            if let ExprKind::StaticCallable(callback) = &arg.value.kind
                                && let Callee::Anonymous(function) = callback.as_ref()
                                && function.captures.iter().enumerate().all(|(offset, local)| {
                                    roots[*local].is_none()
                                        || arguments.get(index + 1 + offset).is_some_and(
                                            |capture| {
                                                capture.value.local_read() == Some(*local)
                                                    && instance.parameter(capture).is_some()
                                            },
                                        )
                                })
                            {
                                // FN-14: the analyser places the callback's
                                // captured arguments immediately after it.
                                bound_callables.insert(std::ptr::from_ref(&arg.value));
                            }
                        }
                    }
                    for arg in arguments {
                        let Some(slot) = root(&arg.value) else {
                            continue;
                        };
                        let Some(declaration) = callee.declaration() else {
                            continue;
                        };
                        let parameter = match made {
                            Some(instance) => instance.parameter(arg),
                            None => arg.parameter,
                        };
                        if let (Some(parameter), Some(uses)) = (parameter, &mut calls[slot]) {
                            uses.push(ListCall {
                                site: *site,
                                function: FunctionId {
                                    declaration,
                                    instance: made.map(|instance| instance.suffix.clone()),
                                },
                                parameter,
                            });
                            supported[slot] += 1;
                        }
                    }
                }
                _ => {
                    if let Some(slot) = expr.named_local().and_then(|local| roots[local]) {
                        reads[slot] += 1;
                        supported[slot] +=
                            usize::from(returned.contains(&std::ptr::from_ref(expr)));
                    }
                }
            },
            _ => {}
        }
    });
    for (slot, uses) in calls.iter_mut().enumerate() {
        if reads[slot] != supported[slot] {
            *uses = None;
        }
    }
}

/// FN-7, CTRL-10: a selected list result can take ownership at its return.
fn returned_lists(value: &Expr, expected: Option<&Type>, returned: &mut HashSet<*const Expr>) {
    if expected != Some(&value.ty) || !matches!(value.ty, Type::List { size: None, .. }) {
        return;
    }
    match &value.kind {
        ExprKind::If {
            then, otherwise, ..
        } => {
            returned_lists(then, expected, returned);
            if let Some(otherwise) = otherwise {
                returned_lists(otherwise, expected, returned);
            }
        }
        ExprKind::Block {
            value: Some(last), ..
        } => returned_lists(last, expected, returned),
        ExprKind::Local(_) => {
            returned.insert(std::ptr::from_ref(value));
        }
        _ => {}
    }
}

/// FN-14: a callback runs inside this call. Its named readers contribute
/// to the same plan, with distinct invocation sites for each callback.
fn anonymous_list_calls(
    outer: &Lower,
    function: &hgl_analyser::hir::AnonymousFunction,
    site: &mut usize,
) -> Vec<Option<Vec<ListCall>>> {
    let signature = crate::wire::anonymous_signature(function);
    let copies = Copies::of(outer.program, &function.body);
    let lower = Lower {
        signature: &signature,
        body: &function.body,
        copies: &copies,
        ..*outer
    };
    let mut calls: Vec<_> = signature
        .parameters
        .iter()
        .map(|parameter| matches!(parameter.ty, Type::List { size: None, .. }).then(Vec::new))
        .collect();
    list_uses(&lower, &mut calls, site);
    calls
}

/// FN-14: a closure captures a local without an explicit read.
fn reject_captures(callee: &Callee, roots: &[Option<usize>], calls: &mut [Option<Vec<ListCall>>]) {
    if let Callee::Anonymous(function) = callee {
        for &local in &function.captures {
            if let Some(slot) = roots[local] {
                calls[slot] = None;
            }
        }
    }
}

/// The locals of `body`. One that holds a caller's endpoint, which a
/// function written in place captured, is asked about and read as a held
/// child is (FN-14, ERR-14).
pub(crate) fn locals(program: &Program, body: &Body) -> Vec<Local> {
    body.locals
        .iter()
        .map(|local| {
            let role = if matches!(local.ty, Type::Endpoint(_)) {
                Role::Held
            } else {
                Role::Plain
            };
            Local::of(program, local, role)
        })
        .collect()
}
