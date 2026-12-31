//! What a graph's `if`, `switch` and `for` over connections need of
//! their statements, as the language says it: what each child graph
//! takes of the graph it is in, the `var`s a branch assigns, and which
//! paths return. Part of lowering: a transpiler writes each branch or
//! loop body as a child graph with these (CTRL-2, CTRL-7, CTRL-11,
//! CTRL-14, CTRL-15).

use crate::calls::may_fail;
use crate::wired_calls::matters;
use hgl_analyser::hir::{
    Callee, Case, Expr, ExprKind, IfInference, Local, LocalId, Node, Stmt, Value, ValueCategory,
    walk_block_nodes_if, walk_statement_nodes,
};
use hgl_analyser::{LocalKind, Phase, Program, Type};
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
            kind: ExprKind::Block {
                statements, value, ..
            },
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
    has_return(statements, None, false)
}

/// CTRL-5, CTRL-6: only a selectable arm can take the parent continuation.
pub(crate) fn switch_returns(cases: &[Case], default: Option<&[Stmt]>, covered: bool) -> bool {
    cases.iter().any(|case| may_return(&case.body)) || !covered && default.is_some_and(may_return)
}

/// CTRL-6, CTRL-14: a covered default still wires, but cannot return
/// from the enclosing graph. Skip that path even inside a block or an if.
fn has_return(body: &[Stmt], tail: Option<&Expr>, temporal: bool) -> bool {
    let mut found = false;
    walk_block_nodes_if(body, tail, &mut |node| {
        if found {
            return false;
        }
        match node {
            Node::Statement(Stmt::Switch {
                selector,
                cases,
                default,
                covered,
                ..
            }) => {
                let nested = temporal && !selector.is_connection();
                found = has_return(&[], Some(selector), temporal)
                    || cases
                        .iter()
                        .any(|case| has_return(&case.body, None, nested))
                    || !covered
                        && default
                            .as_deref()
                            .is_some_and(|arm| has_return(arm, None, nested));
                return false;
            }
            Node::Statement(Stmt::Return { .. }) => found = !temporal,
            Node::Expression(expr) if temporal => found = returning_temporal_if(expr),
            _ => {}
        }
        !found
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
    /// Which branch goes on. The other has the `return`.
    pub(crate) continuing: usize,
    /// The second branch returns and does work whose order can show: it belongs
    /// after the first one's value and before what else the statement evaluates
    /// (FN-3), which `arms` has together. [`held_argument`] keeps them apart.
    pub(crate) held: bool,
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
    let held = arms[0].1 && matters(program, &arms[1].0);
    // LEX-12: one pass over each continuing arm covers the arguments after
    // the `if`, every call around it and the branch itself.
    let mut seen = Vec::new();
    if arms.iter().any(|(arm, continuing)| {
        *continuing && builds_fallible_literal(program, arm, None, &mut seen)
    }) {
        return None;
    }
    let [(then, first), (otherwise, _)] = arms;
    Some(ArgumentReturn {
        at: found.at,
        condition,
        arms: [then, otherwise],
        continuing: usize::from(!first),
        held,
    })
}

/// FN-3, EXPR-2: `statement` as the two that wiring evaluates in the order
/// written, where it is an [`ArgumentReturn`] that has to be held: a `let` that
/// has the `if`, whose local `fresh` makes, and the statement with that local in
/// its place. The first is a returning `if` like any other (CTRL-14). One is held
/// too where another that has to be follows it in the statement: once its branch
/// that goes on has the statement, no `let` can be made.
pub(crate) fn held_argument(
    program: &Program,
    statement: &Stmt,
    fresh: &mut dyn FnMut(Local) -> LocalId,
) -> Option<[Stmt; 2]> {
    if !holds(program, statement) {
        return None;
    }
    let mut path = Vec::new();
    let found = returning_argument(statement_value(statement)?, &mut path, &mut Vec::new())?;
    let local = fresh(Local {
        name: String::new(),
        at: found.at,
        kind: LocalKind::Let,
        ty: found.ty.clone(),
        category: ValueCategory::Connection,
        holds: None,
    });
    let read = Expr {
        kind: ExprKind::Local(local),
        ..found.clone()
    };
    let value = Expr {
        widened: false,
        ..found.clone()
    };
    Some([
        Stmt::Declare {
            local,
            value: Some(value),
        },
        with_argument(statement, &path, read),
    ])
}

/// Whether an [`ArgumentReturn`] that has to be held is in `statement`, reached
/// through those before it as lowering takes them, one after another.
fn holds(program: &Program, statement: &Stmt) -> bool {
    let Some(ArgumentReturn {
        arms,
        continuing,
        held,
        ..
    }) = argument_arms(program, statement)
    else {
        return false;
    };
    // The branch that goes on ends in the statement, with its value.
    held || arms[continuing]
        .last()
        .is_some_and(|statement| holds(program, statement))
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
        ..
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
    has_return(body, tail, true)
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
    outside_writes(statements, value, true)
}

/// CTRL-6, CTRL-14: writes that can supply a selection's outgoing bindings.
/// A covered default can use storage while wiring, but has no selected exit.
pub(crate) fn escaping_writes(statements: &[Stmt], value: Option<&Expr>) -> Vec<usize> {
    outside_writes(statements, value, false)
}

fn outside_writes(
    statements: &[Stmt],
    value: Option<&Expr>,
    include_covered_defaults: bool,
) -> Vec<usize> {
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
    if include_covered_defaults {
        walk_statement_nodes(statements, &mut visit);
        if let Some(value) = value {
            value.walk_nodes(&mut visit);
        }
    } else {
        walk_selected_writes(statements, value, &mut visit);
    }
    assigned.retain(|local| !declared.contains(local));
    assigned.sort_unstable();
    assigned.dedup();
    assigned
}

/// Visits the selector and named cases of a covered switch, including switches
/// nested in their expressions and bodies (CTRL-6).
fn walk_selected_writes(statements: &[Stmt], value: Option<&Expr>, visit: &mut dyn FnMut(Node)) {
    walk_block_nodes_if(statements, value, &mut |node| {
        if let Node::Statement(Stmt::Switch {
            selector,
            cases,
            default: Some(_),
            covered: true,
            ..
        }) = node
        {
            walk_selected_writes(&[], Some(selector), visit);
            for case in cases {
                walk_selected_writes(&case.body, Some(&case.label), visit);
            }
            return false;
        }
        visit(node);
        true
    });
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

/// CTRL-5: a graph path is complete when one of its statements returns or
/// each path through a block or a selection among them returns. What is
/// written after that, a block's tail too, is not reached. CTRL-6: a
/// `switch` needs its default to return only if a value can select it.
pub fn always_returns(program: &Program, statements: &[Stmt]) -> bool {
    // Most often it is the last one.
    statements.iter().rev().any(|statement| match statement {
        Stmt::Return { .. } => true,
        Stmt::Expr(expr) => expression_always_returns(program, expr),
        Stmt::Switch {
            covered,
            cases,
            default,
            ..
        } => {
            cases.iter().all(|case| always_returns(program, &case.body))
                && (*covered
                    || default
                        .as_deref()
                        .is_some_and(|body| always_returns(program, body)))
        }
        _ => false,
    })
}

/// The last expression of a statement block can itself be a block or an `if`.
pub(crate) fn expression_always_returns(program: &Program, expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Block {
            statements, value, ..
        } => {
            always_returns(program, statements)
                || (value.as_deref()).is_some_and(|tail| expression_always_returns(program, tail))
        }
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
        ExprKind::Block {
            statements, value, ..
        } => (statements, value.as_deref()),
        _ => (&[], Some(branch)),
    }
}

/// True where `value`, a branch's value, returns from the graph inside.
pub fn returning(value: Option<&Expr>) -> bool {
    has_return(&[], value, false)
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
            ..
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
                        returns: false,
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
            ..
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
