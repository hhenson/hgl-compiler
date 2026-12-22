//! What a graph's `if`, `switch` and `for` over connections need of
//! their statements, as the language says it: what each child graph
//! takes of the graph it is in, the `var`s a branch assigns, and which
//! paths return. Part of lowering: a transpiler writes each branch or
//! loop body as a child graph with these (CTRL-2, CTRL-7, CTRL-11,
//! CTRL-14, CTRL-15).

use crate::calls::{LeftOut, applied_field_default, field_default, left_out, may_fail};
use crate::instances::Instances;
use hgl_analyser::hir::{
    Body, Callee, Case, Expr, ExprKind, LabelValue, Local, Node, Stmt, ValueCategory,
    walk_block_nodes_if, walk_statement_nodes,
};
use hgl_analyser::{Detail, Injectable, LocalKind, Phase, Program, Role, Scalar, Type};
use hgl_diagnostics::Location;

/// EXPR-6: a scalar binary expression evaluates its right operand on every
/// path unless its left operand can short-circuit it.
pub fn always_evaluates_right(operator: hgl_analyser::hir::BinaryOperator, left: &Expr) -> bool {
    use hgl_analyser::hir::{BinaryOperator, Value};
    match operator {
        BinaryOperator::And => matches!(left.kind, ExprKind::Literal(Value::Bool(true))),
        BinaryOperator::Or => matches!(left.kind, ExprKind::Literal(Value::Bool(false))),
        _ => true,
    }
}

/// What a child graph takes of the graph it is written in, from what
/// its statements name, `read`, and declare, `declared` ([`named_in`]):
/// every connection named, read or assigned, at any depth, that has a
/// value where the child is written, `bound`, less the names the child
/// declares itself (CTRL-7: "Captured temporal connections are bound
/// whole and add no membership"). `locals` are the graph's locals. One the
/// child does not need is harmless; one with no value yet is never
/// given. A local the target gives the child as a connection, though
/// the language has it as an ordinary value, is one too: `ported`, the
/// key of a loop that makes one child for each member.
pub fn taken(
    locals: &[Local],
    bound: &[usize],
    ported: &[usize],
    mut read: Vec<usize>,
    declared: &[usize],
) -> Vec<usize> {
    read.retain(|local| {
        !declared.contains(local)
            && bound.contains(local)
            && (locals[*local].category == ValueCategory::Connection || ported.contains(local))
    });
    read.sort_unstable();
    read.dedup();
    read
}

/// Where `body`, the body of a loop over a connection that makes one
/// child for each member, reads `key`, the loop's key or member, other
/// than as the whole argument of a temporal parameter of a temporal
/// function: `None` where it reads it only so. Given so, the key is a
/// connection of the child, or an ordinary value wired as a constant of
/// one where the child starts (FN-3); read anywhere else it is a value
/// the child must know as it is built (CTRL-7).
pub fn key_read_as_value(program: &Program, key: usize, body: &[Stmt]) -> Option<Location> {
    use hgl_analyser::hir::{Node, walk_statement_nodes};
    let mut reads = Vec::new();
    let mut given = Vec::new();
    walk_statement_nodes(body, &mut |node| match node {
        Node::Expression(Expr {
            kind: ExprKind::Local(local) | ExprKind::Narrowed(local),
            at,
            ..
        }) if *local == key => reads.push(*at),
        Node::Expression(Expr {
            kind:
                ExprKind::Call {
                    callee:
                        Callee::Function {
                            module,
                            declaration,
                            ..
                        },
                    arguments,
                    ..
                },
            ..
        }) => {
            let declared = &program.modules[*module];
            let temporal = declared.declarations[*declaration].kind.role() == Some(Role::Temporal);
            let Some(Detail::Callable(signature)) = declared.details.get(*declaration) else {
                return;
            };
            for argument in arguments {
                let taken = argument
                    .parameter
                    .and_then(|index| signature.parameters.get(index))
                    .is_some_and(|parameter| {
                        !parameter.constant && !parameter.var && parameter.pack.is_none()
                    });
                if temporal
                    && taken
                    && matches!(argument.value.kind, ExprKind::Local(local) | ExprKind::Narrowed(local) if local == key)
                {
                    given.push(argument.value.at);
                }
            }
        }
        _ => {}
    });
    reads.into_iter().find(|at| !given.contains(at))
}

/// The statements of a branch of an `if` that stands as a statement:
/// none with no `else`, a block's, with the block's last expression (a
/// nested `if`, say) as a statement of its own, and for an `else if`
/// the nested `if` as its one statement.
pub fn alternative_statements(otherwise: Option<&Expr>) -> Vec<Stmt> {
    match otherwise {
        None => Vec::new(),
        Some(Expr {
            kind: ExprKind::Block { statements, value },
            ..
        }) => {
            let mut all = statements.clone();
            all.extend(value.iter().map(|value| Stmt::Expr((**value).clone())));
            all
        }
        Some(alternative) => vec![Stmt::Expr(alternative.clone())],
    }
}

/// True where some path through `statements` has a `return`, at any
/// depth.
pub fn may_return(statements: &[Stmt]) -> bool {
    let mut found = false;
    hgl_analyser::hir::walk_statement_nodes(statements, &mut |node| {
        found |= matches!(
            node,
            hgl_analyser::hir::Node::Statement(Stmt::Return { .. })
        );
    });
    found
}

/// CTRL-14: the selection needs a graph continuation if either arm can return.
pub(crate) fn returning_temporal_if(expr: &Expr) -> bool {
    let ExprKind::If {
        condition,
        then,
        otherwise,
        ..
    } = &expr.kind
    else {
        return false;
    };
    condition.is_connection()
        && [Some(then.as_ref()), otherwise.as_deref()]
            .into_iter()
            .flatten()
            .any(|arm| {
                let (statements, tail) = parts(arm);
                may_return(statements) || returning(tail)
            })
}

/// CTRL-5, CTRL-14: a statement that gives a call an argument that is an
/// `if` over a connection with a `return` in a branch, as that `if` standing
/// as a statement. An operator's operand is such an argument too.
pub(crate) struct ArgumentReturn<'s> {
    /// Where the `if` is.
    pub(crate) at: Location,
    /// Its condition.
    pub(crate) condition: &'s Expr,
    /// The statements of each branch, `true`'s first. A branch that returns
    /// on every path is its statements. Another is its statements and then
    /// the statement with the branch's value in the `if`'s place.
    pub(crate) arms: [Vec<Stmt>; 2],
}

/// The one test of whether [`crate::selection::statement`] writes `statement`
/// as an [`ArgumentReturn`], and how. The returning `if` is reached through
/// call arguments in written order. `None` where:
///
/// - an argument written before it does more than read a local or a literal
///   that cannot fail (EXPR-2, LEX-12, UNIT-13: a constant can fail where it
///   is first read);
/// - the condition or a continuing branch's statements name such a local, so
///   they could change it before the call reads it (EXPR-2, FN-15);
/// - building a continuing branch as rewritten, its statements and the
///   statement with its value in the `if`'s place, through the graphs it
///   calls, can check a literal that can fail (LEX-12): its child graph is
///   built, and such a literal checked, even while the returning branch is
///   selected (CTRL-5);
/// - a continuing branch can also return, or gives no value or an ordinary
///   one (CTRL-13, FN-6);
/// - the `if` has no `else`, or is the statement's whole value, which the
///   statement forms lower as they stand.
///
/// Such an `if` keeps the value refusal where it is lowered as a value.
pub(crate) fn argument_arms<'s>(
    program: &Program,
    statement: &'s Stmt,
) -> Option<ArgumentReturn<'s>> {
    let mut path = Vec::new();
    let mut earlier = Vec::new();
    let found = returning_argument(statement_value(statement)?, &mut path, &mut earlier)?;
    let ExprKind::If {
        condition,
        then,
        otherwise: Some(otherwise),
        ..
    } = &found.kind
    else {
        return None;
    };
    let mut named = Vec::new();
    let mut declared = Vec::new();
    condition.walk_nodes(&mut |node| named_in(node, &mut named, &mut declared));
    let mut arm = |branch: &Expr| {
        let (statements, value) = parts(branch);
        if always_returns(program, statements) {
            return Some((statements.to_vec(), false));
        }
        if may_return(statements) || returning(value) {
            return None;
        }
        // CTRL-13, FN-6: an ordinary value in the `if`'s place could leave a
        // lifted call with no connection to run on.
        let value = value.filter(|value| value.is_connection())?;
        walk_statement_nodes(statements, &mut |node| {
            named_in(node, &mut named, &mut declared);
        });
        // As a `let` given a returning `if` has it: the branch's statements,
        // then what it gives.
        let mut arm = statements.to_vec();
        arm.push(with_argument(statement, &path, value.clone()));
        Some((arm, true))
    };
    let arms = [arm(then)?, arm(otherwise)?];
    if earlier.iter().any(|local| named.contains(local)) {
        return None;
    }
    // LEX-12: one pass over each continuing arm covers the arguments after
    // the `if`, every call around it and the branch itself.
    let mut seen = Vec::new();
    if arms.iter().any(|(arm, continuing)| {
        *continuing && builds_fallible_literal(program, arm, None, &mut seen)
    }) {
        return None;
    }
    let [(then, _), (otherwise, _)] = arms;
    Some(ArgumentReturn {
        at: found.at,
        condition,
        arms: [then, otherwise],
    })
}

/// The value a statement evaluates, where [`argument_arms`] looks.
fn statement_value(statement: &Stmt) -> Option<&Expr> {
    match statement {
        Stmt::Return {
            value: Some(value), ..
        }
        | Stmt::Declare {
            value: Some(value), ..
        }
        | Stmt::Assign { value, .. }
        | Stmt::Expr(value) => Some(value),
        _ => None,
    }
}

/// The returning `if` among `value`'s arguments, at any depth of calls.
/// Pushes the argument positions down to it to `path`, and the locals the
/// arguments before it read to `earlier`.
fn returning_argument<'e>(
    value: &'e Expr,
    path: &mut Vec<usize>,
    earlier: &mut Vec<usize>,
) -> Option<&'e Expr> {
    let ExprKind::Call { arguments, .. } = &value.kind else {
        return None;
    };
    for (index, argument) in arguments.iter().enumerate() {
        let value = &argument.value;
        path.push(index);
        if returning_temporal_if(value) {
            return Some(value);
        }
        if let Some(found) = returning_argument(value, path, earlier) {
            return Some(found);
        }
        path.pop();
        // EXPR-2: an argument that acts or can fail stays before the
        // condition.
        match value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) if !may_fail(value) => {
                earlier.push(local)
            }
            ExprKind::Literal(_) if !may_fail(value) => {}
            _ => return None,
        }
    }
    None
}

/// LEX-12, FN-9: whether building `statements` and `value` can check a
/// literal that can fail where it is evaluated. A graph called is composed
/// while it is built, so its body is followed, once each (`seen`). A callee
/// whose body is not known here, a callable parameter or an operator not
/// yet selected (also one in a generic body not yet instantiated), may hold
/// one.
fn builds_fallible_literal<'a>(
    program: &Program,
    statements: &'a [Stmt],
    value: Option<&'a Expr>,
    seen: &mut Vec<(usize, usize)>,
) -> bool {
    let mut found = false;
    let mut called = Vec::new();
    let mut bodies = Vec::new();
    let mut visit = |node: Node<'a>| {
        let Node::Expression(inner) = node else {
            return;
        };
        match &inner.kind {
            ExprKind::Literal(_) => found |= may_fail(inner),
            ExprKind::Call { callee, .. } => match callee {
                Callee::Anonymous(function) => bodies.push(&function.body),
                _ => match callee.declaration() {
                    Some(declared) => called.push(declared),
                    None => found = true,
                },
            },
            ExprKind::DeferredBinary { .. } | ExprKind::DeferredNegation { .. } => found = true,
            _ => {}
        }
    };
    walk_statement_nodes(statements, &mut visit);
    if let Some(value) = value {
        value.walk_nodes(&mut visit);
    }
    if found {
        return true;
    }
    if bodies
        .into_iter()
        .any(|body| builds_fallible_literal(program, &body.statements, None, seen))
    {
        return true;
    }
    for (module, declaration) in called {
        if seen.contains(&(module, declaration)) {
            continue;
        }
        seen.push((module, declaration));
        let unit = &program.modules[module];
        if unit.phases.get(declaration).copied().flatten() != Some(Phase::Graph) {
            continue;
        }
        let Some(Some(body)) = unit.bodies.get(declaration) else {
            continue;
        };
        if builds_fallible_literal(program, &body.statements, None, seen) {
            return true;
        }
    }
    false
}

/// `statement` with the argument at `path` (from [`returning_argument`])
/// replaced by `by`.
fn with_argument(statement: &Stmt, path: &[usize], by: Expr) -> Stmt {
    let mut statement = statement.clone();
    let mut at = match &mut statement {
        Stmt::Return {
            value: Some(value), ..
        }
        | Stmt::Declare {
            value: Some(value), ..
        }
        | Stmt::Assign { value, .. }
        | Stmt::Expr(value) => value,
        _ => unreachable!("argument_arms found the argument"),
    };
    for &index in path {
        let ExprKind::Call { arguments, .. } = &mut at.kind else {
            unreachable!("returning_argument followed calls");
        };
        at = &mut arguments[index].value;
    }
    *at = by;
    statement
}

/// CTRL-5, CTRL-14: a selection over a connection can return from inside this body.
pub(crate) fn temporal_return(body: &[Stmt]) -> bool {
    let mut found = false;
    walk_statement_nodes(body, &mut |node| match node {
        Node::Expression(expr) => found |= returning_temporal_if(expr),
        Node::Statement(Stmt::Switch {
            selector,
            cases,
            default,
            ..
        }) if selector.is_connection() => {
            found |= cases.iter().any(|case| may_return(&case.body))
                || default.as_deref().is_some_and(may_return);
        }
        _ => {}
    });
    found
}

/// True where an `if` or a `switch` among `statements` has a `return`
/// in it: it needs what follows it to lower its other paths.
pub fn nested_return(program: &Program, statements: &[Stmt]) -> bool {
    statements.iter().any(|statement| match statement {
        // CTRL-14: a directly bound temporal selection can return just as
        // one standing as a statement can.
        Stmt::Declare {
            value: Some(value), ..
        } if returning_temporal_if(value) => true,
        // CTRL-5: an argument that returns is lowered as an `if` standing
        // as a statement.
        _ if argument_arms(program, statement).is_some() => true,
        Stmt::Expr(Expr {
            kind: ExprKind::Block { .. },
            ..
        }) => temporal_return(std::slice::from_ref(statement)),
        Stmt::Switch { .. }
        | Stmt::Expr(Expr {
            kind: ExprKind::If { .. },
            ..
        }) => may_return(std::slice::from_ref(statement)),
        _ => false,
    })
}

/// `statements`, and after them `rest` where they can reach their end.
pub fn continued(program: &Program, statements: &[Stmt], rest: &[Stmt]) -> Vec<Stmt> {
    let mut all = statements.to_vec();
    if !always_returns(program, statements) {
        all.extend_from_slice(rest);
    }
    all
}

/// The locals `statements` and their final `value` assign, by name or by a place inside them,
/// that they do not declare themselves: the `var`s of what encloses
/// them that they change.
pub fn assigned_outside(statements: &[Stmt], value: Option<&Expr>) -> Vec<usize> {
    use hgl_analyser::hir::{Node, walk_statement_nodes};
    let mut assigned = Vec::new();
    let mut declared = Vec::new();
    let mut visit = |node: Node| match node {
        Node::Statement(Stmt::Declare { local, .. }) => declared.push(*local),
        Node::Statement(Stmt::For { names, .. }) => declared.extend(names),
        Node::Statement(Stmt::Assign { local, .. }) => assigned.push(*local),
        Node::Statement(Stmt::AssignPlace { place, .. }) => {
            if let ExprKind::Local(local) | ExprKind::Narrowed(local) = place.place_root().kind {
                assigned.push(local);
            }
        }
        _ => {}
    };
    walk_statement_nodes(statements, &mut visit);
    if let Some(value) = value {
        value.walk_nodes(&mut visit);
    }
    assigned.retain(|local| !declared.contains(local));
    assigned.sort_unstable();
    assigned.dedup();
    assigned
}

/// Adds what `node`, a part of a child graph's statements, names to
/// `read`, and what it declares to `declared`: a local read or
/// assigned, and a `let`, a `var` or a loop's names.
pub fn named_in(node: hgl_analyser::hir::Node, read: &mut Vec<usize>, declared: &mut Vec<usize>) {
    use hgl_analyser::hir::Node;
    match node {
        Node::Statement(Stmt::Declare { local, .. }) => declared.push(*local),
        Node::Statement(Stmt::For { names, .. }) => declared.extend(names),
        Node::Expression(Expr {
            kind: ExprKind::ListComprehension { names, .. },
            ..
        }) => declared.extend(names),
        Node::Statement(Stmt::Assign { local, .. }) => read.push(*local),
        Node::Expression(Expr {
            kind: ExprKind::Local(local) | ExprKind::Narrowed(local),
            ..
        }) => read.push(*local),
        Node::Expression(Expr {
            kind:
                ExprKind::Call {
                    callee: Callee::Anonymous(function),
                    ..
                },
            ..
        }) => read.extend(&function.captures),
        _ => {}
    }
}

/// CTRL-5: a graph path is complete when its final statement returns or
/// each path through its final block or selection returns. CTRL-6: a
/// `switch` with no `default` qualifies where its resolved labels cover
/// the selector's type ([`switch_cases_cover`]) and every case returns,
/// since no other value can reach its end.
pub fn always_returns(program: &Program, statements: &[Stmt]) -> bool {
    match statements.last() {
        Some(Stmt::Return { .. }) => true,
        Some(Stmt::Expr(expr)) => expression_always_returns(program, expr),
        Some(Stmt::Switch {
            selector,
            cases,
            default,
            ..
        }) => {
            cases.iter().all(|case| always_returns(program, &case.body))
                && match default {
                    Some(default) => always_returns(program, default),
                    None => switch_cases_cover(program, &selector.ty, cases),
                }
        }
        _ => false,
    }
}

/// The last expression of a statement block can itself be a block or an `if`.
fn expression_always_returns(program: &Program, expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Block { statements, value } => match value {
            Some(tail) => expression_always_returns(program, tail),
            None => always_returns(program, statements),
        },
        ExprKind::If {
            then,
            otherwise: Some(otherwise),
            ..
        } => {
            expression_always_returns(program, then)
                && expression_always_returns(program, otherwise)
        }
        _ => false,
    }
}

/// The statements and the value of a branch of an `if` whose value is
/// used: a block's, or an `else if`, which is the value of its `else`.
pub fn parts(branch: &Expr) -> (&[Stmt], Option<&Expr>) {
    match &branch.kind {
        ExprKind::Block { statements, value } => (statements, value.as_deref()),
        _ => (&[], Some(branch)),
    }
}

/// True where `value`, a branch's value, returns from the graph inside.
pub fn returning(value: Option<&Expr>) -> bool {
    value.is_some_and(|value| may_return(&[Stmt::Expr(value.clone())]))
}

/// The ordinary values of a graph that a child graph reads, `read` less
/// what it declares, `declared`, each with a value where the child is
/// written, `bound`: its configuration, in the order of the locals.
/// `is_connection` says, for each local, whether it holds a connection
/// there (CTRL-14), which is no configuration.
pub fn configured(
    locals: &[Local],
    is_connection: impl Fn(usize) -> bool,
    read: &[usize],
    declared: &[usize],
    bound: &[usize],
) -> Vec<usize> {
    let mut configured: Vec<usize> = read
        .iter()
        .copied()
        .filter(|local| {
            !declared.contains(local)
                && bound.contains(local)
                && locals[*local].category == ValueCategory::Value
                && !is_connection(*local)
        })
        .collect();
    configured.sort_unstable();
    configured.dedup();
    configured
}

/// FN-9, CRUN-7: whether building this graph or a graph it calls injects
/// the live store. Node hooks execute after composition.
pub fn composes_store(
    program: &Program,
    instances: &Instances,
    locals: &[Local],
    statements: &[Stmt],
    tails: &[&Expr],
) -> bool {
    composes_store_in(
        program,
        instances,
        locals,
        statements,
        tails,
        &mut Vec::new(),
    )
}

/// FN-9, ERR-5: where building this graph can fail before its nodes start.
pub fn computed_while_built(
    program: &Program,
    instances: &Instances,
    statements: &[Stmt],
    tails: &[&Expr],
) -> Option<Location> {
    computed_in(program, instances, statements, tails, &mut Vec::new())
}

/// CTRL-6: whether the resolved case labels cover both booleans or every
/// member of the selector's enum, so a missing default cannot fail.
pub fn switch_cases_cover(program: &Program, ty: &Type, cases: &[Case]) -> bool {
    if cases.is_empty() {
        return false;
    }
    let has_label = |value| cases.iter().any(|case| case.value.as_ref() == Some(&value));
    match ty {
        Type::Scalar(Scalar::Bool) => {
            has_label(LabelValue::Bool(true)) && has_label(LabelValue::Bool(false))
        }
        Type::Named {
            module,
            declaration,
            ..
        } => match program.modules[*module].details.get(*declaration) {
            Some(Detail::Enum(read)) => {
                (0..read.members.len()).all(|member| has_label(LabelValue::Member(member)))
            }
            _ => false,
        },
        _ => false,
    }
}

/// A named graph specialization visited while following composition.
type GraphIdentity = (usize, usize, Option<String>);
/// A graph body together with its optional named specialization.
type ComposedGraph<'a> = (Option<GraphIdentity>, &'a Body);

/// A lowered graph body and its specialization identity, if it is named.
/// Anonymous graph bodies have no identity and cannot recursively name themselves.
fn composed_graph<'a>(
    program: &'a Program,
    instances: &'a Instances,
    value: &'a Expr,
) -> Option<ComposedGraph<'a>> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return None;
    };
    if let Callee::Anonymous(function) = callee {
        return (!function.template.value).then_some((None, &function.body));
    }
    let (module, declaration) = callee.declaration()?;
    let unit = &program.modules[module];
    if unit.phases.get(declaration).copied().flatten() != Some(Phase::Graph) {
        return None;
    }
    let instance = if instances.instanced_call(program, callee) {
        Some(instances.find_call(program, callee, arguments)?)
    } else {
        None
    };
    let identity = (
        module,
        declaration,
        instance.map(|item| item.suffix.clone()),
    );
    let body = match instance {
        Some(instance) => &instance.body,
        None => unit.bodies.get(declaration)?.as_ref()?,
    };
    Some((Some(identity), body))
}

/// FN-9, UNIT-7: the parent has already evaluated the supplied arguments.
/// Only defaults and the selected graph body run while building this child.
pub(crate) fn callback_built(
    program: &Program,
    instances: &Instances,
    call: &Expr,
) -> crate::selection::Built {
    let body = composed_graph(program, instances, call).map(|(_, body)| body);
    let live_store = body.is_some_and(|body| {
        composes_store(program, instances, &body.locals, &body.statements, &[])
    });
    let fallible = default_may_fail(program, call)
        || body.is_some_and(|body| {
            computed_while_built(program, instances, &body.statements, &[]).is_some()
        });
    crate::selection::Built {
        live_store,
        fallible: fallible.then_some(call.at),
    }
}

/// FN-9, CRUN-7: follow graph composition through lowered specializations
/// and anonymous bodies. Node bodies run later in their hooks.
fn composes_store_in(
    program: &Program,
    instances: &Instances,
    locals: &[Local],
    statements: &[Stmt],
    tails: &[&Expr],
    visited: &mut Vec<GraphIdentity>,
) -> bool {
    let mut found = false;
    let mut calls = Vec::new();
    let mut visit = |node: Node| match node {
        Node::Statement(Stmt::Inject { local, .. }) => {
            found |= locals[*local].kind == LocalKind::Inject(Injectable::GlobalState);
        }
        Node::Expression(
            value @ Expr {
                kind: ExprKind::Call { .. },
                ..
            },
        ) => calls.push(value.clone()),
        _ => {}
    };
    walk_statement_nodes(statements, &mut visit);
    for tail in tails {
        tail.walk_nodes(&mut visit);
    }
    if found {
        return true;
    }
    for call in &calls {
        let Some((identity, body)) = composed_graph(program, instances, call) else {
            continue;
        };
        if let Some(identity) = identity {
            if visited.contains(&identity) {
                continue;
            }
            visited.push(identity);
        }
        if composes_store_in(
            program,
            instances,
            &body.locals,
            &body.statements,
            &[],
            visited,
        ) {
            return true;
        }
    }
    false
}

/// CTRL-2, CTRL-6, FN-9: composing a temporal selection wires its key and
/// evaluates its labels. Its arms are scanned separately so each can defer
/// its own fallible work until activation.
fn walk_built_nodes<'a>(
    statements: &'a [Stmt],
    tail: Option<&'a Expr>,
    visit: &mut dyn FnMut(Node<'a>) -> bool,
) {
    walk_block_nodes_if(statements, tail, &mut |node| {
        if !visit(node) {
            return false;
        }
        match node {
            Node::Expression(Expr {
                kind: ExprKind::If { condition, .. },
                ..
            }) if condition.is_connection() => {
                walk_built_nodes(&[], Some(condition), visit);
            }
            Node::Statement(Stmt::Switch {
                selector, cases, ..
            }) if selector.is_connection() => {
                walk_built_nodes(&[], Some(selector), visit);
                for case in cases {
                    walk_built_nodes(&[], Some(&case.label), visit);
                }
            }
            _ => return true,
        }
        false
    });
}

/// TYPE-8, OPS-2: equality can reach a box through a compound value.
/// Visit each applied struct once, including recursive fields (TYPE-6).
fn may_hold_any(program: &Program, ty: &Type, seen: &mut Vec<Type>) -> bool {
    match ty {
        Type::Scalar(Scalar::Any)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Unknown => true,
        Type::Named {
            kind: hgl_analyser::NamedKind::Struct,
            module,
            declaration,
            ..
        } => {
            if seen.contains(ty) {
                return false;
            }
            seen.push(ty.clone());
            // A descendant may add a field absent from its parent.
            crate::types::inherited(program, *module, *declaration)
                || program.field_types(ty).is_some_and(|fields| {
                    fields
                        .iter()
                        .any(|field| may_hold_any(program, field, seen))
                })
        }
        Type::Set(inner)
        | Type::Delta(inner)
        | Type::Atomic(inner)
        | Type::RollingWindow { value: inner, .. } => may_hold_any(program, inner, seen),
        Type::Dict { key, value } => {
            may_hold_any(program, key, seen) || may_hold_any(program, value, seen)
        }
        _ => program
            .equality_parts(ty)
            .iter()
            .any(|part| may_hold_any(program, part, seen)),
    }
}

/// FN-9, ERR-5: follow ordinary fallible composition through graphs called
/// at build time, visiting each lowered specialization once. A node's hook
/// runs later and is not traversed. A graph with an `expect` line is
/// fallible: its lines are checked where it is built (FN-20).
fn computed_in(
    program: &Program,
    instances: &Instances,
    statements: &[Stmt],
    tails: &[&Expr],
    composed: &mut Vec<GraphIdentity>,
) -> Option<Location> {
    use hgl_analyser::hir::BinaryOperator;

    let mut found = None;
    let mut graphs = Vec::new();
    let mut visit = |node: Node| {
        if found.is_some() {
            return false;
        }
        let value = match node {
            // CTRL-2, CTRL-6: defer a wiring-time switch that can raise
            // switch.unmatched until this child is selected. A temporal
            // selector can miss only when it ticks.
            Node::Statement(Stmt::Switch {
                selector,
                cases,
                default: None,
                at,
            }) if !selector.is_connection()
                && !switch_cases_cover(program, &selector.ty, cases) =>
            {
                found = Some(*at);
                return false;
            }
            Node::Expression(value) => value,
            _ => return true,
        };
        if default_may_fail(program, value) {
            found = Some(value.at);
            return false;
        }
        if composed_graph(program, instances, value).is_some() {
            graphs.push(value.clone());
            return true;
        }
        if value.is_connection() {
            return true;
        }
        let computed = match &value.kind {
            ExprKind::Call { callee, .. } => {
                !callee.declaration().is_some_and(|(module, declaration)| {
                    program.modules[module].declarations[declaration]
                        .kind
                        .role()
                        == Some(hgl_analyser::Role::Temporal)
                })
            }
            // CTRL-2, FN-9, RUN-4, TYPE-8: a boxed value may lack equality.
            // Only the selected arm may try the comparison.
            ExprKind::Binary {
                operator: BinaryOperator::Equal | BinaryOperator::NotEqual,
                left,
                right,
                ..
            } => {
                let mut seen = Vec::new();
                may_hold_any(program, &left.ty, &mut seen)
                    || may_hold_any(program, &right.ty, &mut seen)
            }
            // ERR-12, ERR-15, TYPE-7: a null read, a raised result and an
            // enum made from its number or name are checked as the graph
            // is built. LEX-12: so is a zoned literal. TYPE-1: inserting
            // into a set or dictionary checks a key that may hold an `any`
            // (`key.unstable`). `may_fail` says which of these can fail.
            ExprKind::Index { .. }
            | ExprKind::Constant { .. }
            | ExprKind::NullRead { .. }
            | ExprKind::Raised { .. }
            | ExprKind::EnumFrom { .. }
            | ExprKind::DeferredEnumFrom(_)
            | ExprKind::Literal(_)
            | ExprKind::Sequence(_)
            | ExprKind::Pairs(_) => true,
            _ => false,
        };
        if computed && may_fail(value) {
            found = Some(value.at);
        }
        found.is_none()
    };
    walk_built_nodes(statements, None, &mut visit);
    for tail in tails {
        walk_built_nodes(&[], Some(tail), &mut visit);
    }
    if found.is_some() {
        return found;
    }
    for call in &graphs {
        let Some((identity, body)) = composed_graph(program, instances, call) else {
            continue;
        };
        if let Some(identity) = identity {
            if composed.contains(&identity) {
                continue;
            }
            let (module, declaration, _) = identity;
            if program.modules[module]
                .expectations
                .get(declaration)
                .is_some_and(|expectations| !expectations.lines.is_empty())
            {
                return Some(call.at);
            }
            composed.push(identity);
        }
        if computed_in(program, instances, &body.statements, &[], composed).is_some() {
            return Some(call.at);
        }
    }
    None
}

/// True where `value` is a call that leaves out a parameter, or a struct
/// construction that leaves out a field, whose default may fail
/// (`calls::may_fail`): the default is evaluated as the call or
/// construction is (UNIT-7, TYPE-5), and so, in a precompiled child, while
/// the graph around it is built (CTRL-2, FN-9, RUN-4).
fn default_may_fail(program: &Program, value: &Expr) -> bool {
    let (callee, arguments) = match &value.kind {
        ExprKind::Call {
            callee, arguments, ..
        } => (callee, arguments),
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => return field_default_may_fail(program, value, (*module, *declaration), arguments),
        _ => return false,
    };
    let Some((module, declaration)) = callee.declaration() else {
        return false;
    };
    let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration) else {
        return false;
    };
    signature
        .parameters
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            !arguments
                .iter()
                .any(|argument| argument.parameter == Some(*index))
        })
        .any(|(index, parameter)| {
            matches!(
                left_out(program, callee, index, parameter),
                Some(LeftOut::Default(default)) if may_fail(&default)
            )
        })
}

/// TYPE-5, UNIT-7: true where the construction `value` of the struct
/// `structure` leaves out a field whose default, at `value`'s applied
/// type (a generic struct's arguments in place, an inherited field's
/// default from the parent that gives it), may fail.
fn field_default_may_fail(
    program: &Program,
    value: &Expr,
    (module, declaration): (usize, usize),
    arguments: &[hgl_analyser::hir::Argument],
) -> bool {
    let Some(Detail::Struct(read)) = program.modules[module].details.get(declaration) else {
        return false;
    };
    let Some(field_types) = program.field_types(&value.ty) else {
        return false;
    };
    read.members
        .iter()
        .zip(&field_types)
        .enumerate()
        .filter(|(slot, _)| {
            !arguments
                .iter()
                .any(|argument| argument.parameter == Some(*slot))
        })
        .any(|(_, (member, field_type))| {
            member.default.is_some_and(|field| {
                // A default not specialised here is refused where it is
                // written; its declared form says whether it may fail.
                applied_field_default(program, field, &value.ty, field_type).map_or_else(
                    || field_default(program, field).is_some_and(|d| may_fail(&d.value)),
                    |default| may_fail(&default),
                )
            })
        })
}
