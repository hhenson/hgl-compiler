//! What a graph's `if`, `switch` and `for` over connections need of
//! their statements, as the language says it: what each child graph
//! takes of the graph it is in, the `var`s a branch assigns, and which
//! paths return. Part of lowering: a transpiler writes each branch or
//! loop body as a child graph with these (CTRL-2, CTRL-7, CTRL-11,
//! CTRL-14, CTRL-15).

use crate::calls::{
    LeftOut, applied_field_default, field_default, left_out, may_fail, reads_native,
};
use crate::instances::Instances;
use crate::selection::{Built, BuiltIn};
use crate::wire::{ProgramId, programs};
use hgl_analyser::LayoutChecks;
use hgl_analyser::hir::{
    Argument, Body, Callee, Case, Expr, ExprKind, IfInference, LabelValue, Local, LocalId, Node,
    Stmt, Value, ValueCategory, walk_block_nodes_if, walk_statement_nodes,
};
use hgl_analyser::{
    Detail, Injectable, LocalKind, Phase, Program, Scalar, Type, dispatch_choices,
    dispatch_selector,
};
use hgl_diagnostics::Location;

/// EXPR-6: a scalar binary expression evaluates its right operand on every
/// path unless its left operand can short-circuit it.
pub fn always_evaluates_right(operator: hgl_analyser::hir::BinaryOperator, left: &Expr) -> bool {
    use hgl_analyser::hir::BinaryOperator;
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
/// given.
pub fn taken(
    locals: &[Local],
    bound: &[usize],
    mut read: Vec<usize>,
    declared: &[usize],
) -> Vec<usize> {
    read.retain(|local| {
        !declared.contains(local)
            && bound.contains(local)
            && locals[*local].category == ValueCategory::Connection
    });
    read.sort_unstable();
    read.dedup();
    read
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

/// The one test of whether [`crate::statement::lower`] writes `statement`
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

/// CTRL-5, CTRL-10: put a returning connection block's consumer after
/// its statements. Only a path that reaches the tail evaluates it.
/// A discarded block already stands as a statement.
pub(crate) fn block_arm(statement: &Stmt) -> Option<(Location, Vec<Stmt>)> {
    if matches!(statement, Stmt::Expr(_)) {
        return None;
    }
    let block = statement_value(statement)?;
    let ExprKind::Block {
        statements,
        value: Some(tail),
    } = &block.kind
    else {
        return None;
    };
    if !block.is_connection() || !temporal_return_in_block(statements, Some(tail)) {
        return None;
    }
    let mut arm = statements.clone();
    let mut value = (**tail).clone();
    // TYPE-14: the consumer may take the whole block as nullable.
    value.widened |= block.widened;
    arm.push(with_argument(statement, &[], value));
    Some((block.at, arm))
}

/// The value a statement evaluates, where [`argument_arms`] and [`block_arm`] look.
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
            _ if value.kind.placed_literal().is_some() && !may_fail(value) => {}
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
    temporal_return_in_block(body, None)
}

/// CTRL-5, CTRL-10: only a temporal exit needs a copy of the continuation.
/// A wiring-time exit can return directly before the block's consumer.
pub(crate) fn temporal_return_in_block(body: &[Stmt], tail: Option<&Expr>) -> bool {
    let mut found = false;
    walk_block_nodes_if(body, tail, &mut |node| {
        found |= match node {
            Node::Expression(expr) => returning_temporal_if(expr),
            Node::Statement(Stmt::Switch {
                selector,
                cases,
                default,
                ..
            }) if selector.is_connection() => {
                cases.iter().any(|case| may_return(&case.body))
                    || default.as_deref().is_some_and(may_return)
            }
            _ => false,
        };
        !found
    });
    found
}

/// True where a statement needs the enclosing continuation to lower a
/// returning temporal selection (CTRL-5, CTRL-14). Wiring-time returns
/// leave the enclosing function directly, so fallthrough can share the
/// statements and any block result that follow the selection.
pub fn nested_return(program: &Program, statements: &[Stmt]) -> bool {
    statements.iter().any(|statement| match statement {
        // CTRL-14: a directly bound temporal selection can return just as
        // one standing as a statement can.
        Stmt::Declare {
            value: Some(value), ..
        } if returning_temporal_if(value) => true,
        // CTRL-5, CTRL-10: the block's consumer continues in its arm.
        _ if block_arm(statement).is_some() => true,
        // CTRL-5: an argument that returns is lowered as an `if` standing
        // as a statement.
        _ if argument_arms(program, statement).is_some() => true,
        Stmt::Switch { .. }
        | Stmt::Expr(Expr {
            kind: ExprKind::If { .. } | ExprKind::Block { .. },
            ..
        }) => temporal_return(std::slice::from_ref(statement)),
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
            if let Some(local) = place.place_root().local_read() {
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
/// `read`, and what it declares to `declared`: a local read or assigned,
/// an anonymous capture (FN-14), and a `let`, a `var` or a loop's names.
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
        Node::Expression(expression) => read.extend_from_slice(anonymous_captures(expression)),
        _ => {}
    }
}

/// FN-14: a direct call or a static function argument can read locals
/// through its captures. The callee's body has its own local table.
pub(crate) fn anonymous_captures(expression: &Expr) -> &[LocalId] {
    let callee = match &expression.kind {
        ExprKind::Call { callee, .. } => callee,
        ExprKind::StaticCallable(callee) => callee.as_ref(),
        _ => return &[],
    };
    match callee {
        Callee::Anonymous(function) => &function.captures,
        _ => &[],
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
    let mut found = false;
    if let Some(value) = value {
        value.walk_nodes(&mut |node| {
            found |= matches!(
                node,
                hgl_analyser::hir::Node::Statement(Stmt::Return { .. })
            );
        });
    }
    found
}

/// The statements that give what `value`, a block or an `if`, gives,
/// as a function's do: each value a branch ends with is the function's
/// `return`. An ordinary `if` with no `else` returns null where its condition
/// does not hold (CTRL-10). `None` where a branch has no value to give.
pub fn value_statements(value: &Expr) -> Option<Vec<Stmt>> {
    match &value.kind {
        ExprKind::Block {
            statements,
            value: Some(last),
        } => {
            let mut all = statements.clone();
            all.extend(value_statements(last)?);
            Some(all)
        }
        ExprKind::If {
            condition,
            then,
            otherwise,
            ..
        } => {
            let null = match otherwise {
                Some(_) => None,
                // CTRL-13: a connection never ticks there, and is no null.
                None if value.is_connection() || !matches!(value.ty, Type::Nullable(_)) => {
                    return None;
                }
                None => Some(Expr {
                    kind: ExprKind::Literal(Value::Null),
                    ty: value.ty.clone(),
                    at: value.at,
                    category: ValueCategory::Value,
                    widened: false,
                }),
            };
            let otherwise = otherwise.as_deref().or(null.as_ref())?;
            let branch = |branch: &Expr| -> Option<Box<Expr>> {
                Some(Box::new(Expr {
                    kind: ExprKind::Block {
                        statements: value_statements(branch)?,
                        value: None,
                    },
                    ty: branch.ty.clone(),
                    at: branch.at,
                    category: branch.category,
                    widened: false,
                }))
            };
            Some(vec![Stmt::Expr(Expr {
                kind: ExprKind::If {
                    condition: condition.clone(),
                    then: branch(then)?,
                    otherwise: Some(branch(otherwise)?),
                    inference: IfInference::None,
                },
                ty: value.ty.clone(),
                at: value.at,
                category: value.category,
                widened: false,
            })])
        }
        ExprKind::Block { value: None, .. } => None,
        _ => Some(vec![Stmt::Return {
            value: Some(value.clone()),
            at: value.at,
        }]),
    }
}

/// True where `branch`, a branch of an `if`, is a value alone: a block
/// with no statement, or an expression.
pub fn plain(branch: &Expr) -> bool {
    match &branch.kind {
        ExprKind::Block {
            statements,
            value: Some(value),
        } => statements.is_empty() && plain(value),
        ExprKind::Block { value: None, .. } => false,
        ExprKind::If {
            then, otherwise, ..
        } => plain(then) && otherwise.as_deref().is_some_and(plain),
        _ => true,
    }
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
        None,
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
    computed_in(program, instances, statements, tails, None, &mut Vec::new())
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

/// The lowered graph bodies that a call composes, each with its
/// specialization identity, if it is named: one, or for a call of a dispatch
/// each that the program `view` can choose there (GEN-39e.7), and none with no
/// `view`, since what is chosen is not the same in every program.
/// Anonymous graph bodies have no identity and cannot recursively name themselves.
fn composed_graphs<'a>(
    program: &'a Program,
    instances: &'a Instances,
    value: &'a Expr,
    view: Option<ProgramId>,
) -> Vec<ComposedGraph<'a>> {
    let ExprKind::Call {
        callee, arguments, ..
    } = &value.kind
    else {
        return Vec::new();
    };
    if let Callee::Anonymous(function) = callee {
        return if function.template.value {
            Vec::new()
        } else {
            vec![(None, &function.body)]
        };
    }
    if dispatch_selector(program, callee, arguments).is_none() {
        let named = named_graph(program, instances, callee, arguments);
        return named.into_iter().collect();
    }
    let mut choices = dispatch_choices(program, callee, arguments);
    choices.retain(|choice| view.is_some_and(|view| choice.programs.contains(&view)));
    let mut found = Vec::new();
    for arm in choices.iter().flat_map(|choice| &choice.arms) {
        let arguments = arm.arguments(arguments);
        found.extend(named_graph(program, instances, &arm.callee, &arguments));
    }
    found
}

/// [`composed_graphs`] of a declaration that is called itself. `None` where
/// it is no graph.
fn named_graph<'a>(
    program: &'a Program,
    instances: &'a Instances,
    callee: &Callee,
    arguments: &[Argument],
) -> Option<ComposedGraph<'a>> {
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

/// FN-9, CRUN-7: follow graph composition through lowered specializations
/// and anonymous bodies. Node bodies run later in their hooks.
fn composes_store_in(
    program: &Program,
    instances: &Instances,
    locals: &[Local],
    statements: &[Stmt],
    tails: &[&Expr],
    view: Option<ProgramId>,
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
    for (identity, body) in calls
        .iter()
        .flat_map(|call| composed_graphs(program, instances, call, view))
    {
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
            view,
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

/// FN-9, ERR-5: follow ordinary fallible composition through graphs called
/// at build time, visiting each lowered specialization once. A node's hook
/// runs later and is not traversed. A graph with an `expect` line is
/// fallible: its lines are checked where it is built (FN-20).
fn computed_in(
    program: &Program,
    instances: &Instances,
    statements: &[Stmt],
    tails: &[&Expr],
    view: Option<ProgramId>,
    composed: &mut Vec<GraphIdentity>,
) -> Option<Location> {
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
        if !composed_graphs(program, instances, value, view).is_empty() {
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
            // NATIVE-6: so is a property, which its provider's function gives.
            ExprKind::Field { base, .. } => reads_native(base),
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
        for graph in composed_graphs(program, instances, call, view) {
            if graph_may_fail(program, instances, graph, view, composed) {
                return Some(call.at);
            }
        }
    }
    None
}

/// [`computed_in`] of a called graph. False for one in `composed`.
fn graph_may_fail(
    program: &Program,
    instances: &Instances,
    (identity, body): ComposedGraph,
    view: Option<ProgramId>,
    composed: &mut Vec<GraphIdentity>,
) -> bool {
    if let Some(identity) = identity {
        if composed.contains(&identity) {
            return false;
        }
        let (module, declaration, _) = identity;
        if program.modules[module]
            .expectations
            .get(declaration)
            .is_some_and(|expectations| !expectations.lines.is_empty())
        {
            return true;
        }
        composed.push(identity);
    }
    computed_in(program, instances, &body.statements, &[], view, composed).is_some()
}

/// Whether building a graph uses the run's store, and where it can fail.
type BuiltFacts = (bool, Option<Location>);

/// `facts` with no program, and beside them what each of `programs` adds.
fn built_by_program(
    programs: impl IntoIterator<Item = ProgramId>,
    facts: impl Fn(Option<ProgramId>) -> BuiltFacts,
) -> Built {
    let (live_store, fallible) = facts(None);
    let only = programs.into_iter().filter_map(|program| {
        let (stores, fails) = facts(Some(program));
        let only = BuiltIn {
            program,
            live_store: stores && !live_store,
            fallible: fails.filter(|_| fallible.is_none()),
        };
        (only.live_store || only.fallible.is_some()).then_some(only)
    });
    Built {
        live_store,
        fallible,
        only: only.collect(),
    }
}

/// FN-9, ERR-5: what happens when the graph of a branch is built, which has
/// `statements` and `tails` over `locals`. `reads_store` says that it reads a
/// store it captures.
pub(crate) fn built_with(
    program: &Program,
    instances: &Instances,
    (locals, statements, tails): (&[Local], &[Stmt], &[&Expr]),
    reads_store: bool,
) -> Built {
    built_by_program(programs(program), |view| {
        let mut visited = Vec::new();
        let stores = reads_store
            || composes_store_in(
                program,
                instances,
                locals,
                statements,
                tails,
                view,
                &mut visited,
            );
        let fails = computed_in(program, instances, statements, tails, view, &mut Vec::new());
        (stores, fails)
    })
}

/// GEN-39e.7, FN-9, ERR-5: what happens when the graph of `callee`, an
/// implementation that the dispatch call at `at` can choose in `programs`, is
/// built. A node does its work when it runs.
pub(crate) fn implementation_built(
    program: &Program,
    instances: &Instances,
    (callee, arguments): (&Callee, &[Argument]),
    at: Location,
    programs: &[ProgramId],
) -> Built {
    let graph = named_graph(program, instances, callee, arguments);
    built_by_program(programs.iter().copied(), |view| {
        let Some((identity, body)) = &graph else {
            return (false, None);
        };
        let stores = composes_store_in(
            program,
            instances,
            &body.locals,
            &body.statements,
            &[],
            view,
            &mut Vec::new(),
        );
        let graph = (identity.clone(), *body);
        let fails = graph_may_fail(program, instances, graph, view, &mut Vec::new());
        (stores, fails.then_some(at))
    })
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
