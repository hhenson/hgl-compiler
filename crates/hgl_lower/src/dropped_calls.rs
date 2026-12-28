//! ERR-10: identifies discarded calls in graph statements and the ordinary
//! computations that keep a call from being diagnosed. The shared sink walk
//! follows the calls and their wiring operands after lowering.

use std::collections::{HashMap, HashSet};

use hgl_analyser::hir::{
    BinaryOperator, Callee, Expr, ExprKind, Form, Node, Stmt, Value, walk_block_nodes_if,
};
use hgl_analyser::{Phase, Program, Role, codes};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location, Severity};

use crate::instances::Instances;
use crate::wire::Call;

/// The dropped result must belong to the whole statement. An assignment or
/// return in its arguments belongs to the caller, even inside a block.
pub(crate) fn candidate(program: &Program, statement: &Stmt) -> bool {
    let Stmt::Expr(value) = statement else {
        return false;
    };
    candidate_value(program, value)
}

fn candidate_value(program: &Program, value: &Expr) -> bool {
    let ExprKind::Call {
        callee,
        form: Form::Named,
        ..
    } = &value.kind
    else {
        return false;
    };
    if callee.has_result(program) != Some(true) {
        return false;
    }
    !any_node(&[], Some(value), |node| {
        matches!(
            node,
            Node::Statement(
                Stmt::Assign { .. }
                    | Stmt::AssignPlace { .. }
                    | Stmt::Output { .. }
                    | Stmt::ChannelStatus { .. }
                    | Stmt::Return { .. }
            )
        ) || matches!(node, Node::Expression(value) if depends_on_argument(value))
    })
}

fn depends_on_argument(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::GenericValue { .. }
            | ExprKind::DeferredPackRead
            | ExprKind::DeferredPackKeyLoop
            | ExprKind::DeferredPackCondition
            | ExprKind::DeferredPresent(_)
            | ExprKind::DeferredBinary { .. }
            | ExprKind::DeferredNegation { .. }
            | ExprKind::Call {
                callee: Callee::Parameter { .. }
                    | Callee::Required { .. }
                    | Callee::DeferredOperator(_)
                    | Callee::DeferredPackCall
                    | Callee::DeferredValue,
                ..
            }
    )
}

/// Whether ordinary code evaluates a value function, candidate or collection
/// read during wiring. A temporal call or lifted candidate in this tree is
/// accounted for by its wire, including any separately evaluated operands.
pub(crate) fn evaluates(program: &Program, statements: &[Stmt], value: Option<&Expr>) -> bool {
    any_evaluated_node(statements, value, &mut |node| {
        let Node::Expression(value) = node else {
            return false;
        };
        match &value.kind {
            ExprKind::Call {
                callee,
                lifted: false,
                ..
            } => match callee {
                Callee::Anonymous(function) => function.template.value,
                _ => callee.declaration().is_none_or(|(module, declaration)| {
                    program.modules[module].declarations[declaration]
                        .kind
                        .role()
                        == Some(Role::Value)
                }),
            },
            ExprKind::Binary { operator, .. } => {
                !value.is_connection()
                    && !matches!(operator, BinaryOperator::And | BinaryOperator::Or)
            }
            ExprKind::Unary { .. } | ExprKind::Index { .. } => !value.is_connection(),
            ExprKind::DeferredBinary { .. }
            | ExprKind::DeferredNegation { .. }
            | ExprKind::GenericValue { .. } => true,
            _ => false,
        }
    })
}

fn any_node<'a>(
    statements: &'a [Stmt],
    value: Option<&'a Expr>,
    mut matches: impl FnMut(Node<'a>) -> bool,
) -> bool {
    let mut found = false;
    walk_block_nodes_if(statements, value, &mut |node| {
        found |= matches(node);
        !found
    });
    found
}

// EXPR-6: the left operand still evaluates when it decides a scalar link.
fn any_evaluated_node<'a>(
    statements: &'a [Stmt],
    value: Option<&'a Expr>,
    matches: &mut dyn FnMut(Node<'a>) -> bool,
) -> bool {
    let mut found = false;
    walk_block_nodes_if(statements, value, &mut |node| {
        if found || matches(node) {
            found = true;
            return false;
        }
        if let Node::Expression(value) = node
            && let ExprKind::Binary { operator, left, .. } = &value.kind
            && !value.is_connection()
            && matches!(
                (operator, scalar_bool(left)),
                (BinaryOperator::And, Some(false)) | (BinaryOperator::Or, Some(true))
            )
        {
            found = any_evaluated_node(&[], Some(left), matches);
            return false;
        }
        true
    });
    found
}

// A Boolean result can be fixed even if reaching it evaluates a value call.
fn scalar_bool(value: &Expr) -> Option<bool> {
    if value.is_connection() {
        return None;
    }
    match &value.kind {
        ExprKind::Literal(Value::Bool(value)) => Some(*value),
        ExprKind::Binary {
            operator: BinaryOperator::And,
            left,
            right,
            ..
        } => match scalar_bool(left) {
            Some(false) => Some(false),
            Some(true) => scalar_bool(right),
            None => scalar_bool(right).filter(|&right| !right),
        },
        ExprKind::Binary {
            operator: BinaryOperator::Or,
            left,
            right,
            ..
        } => match scalar_bool(left) {
            Some(true) => Some(true),
            Some(false) => scalar_bool(right),
            None => scalar_bool(right).filter(|&right| right),
        },
        _ => None,
    }
}

fn body_depends_on_argument(program: &Program, statements: &[Stmt]) -> bool {
    any_evaluated_node(statements, None, &mut |node| {
        let Node::Expression(value) = node else {
            return false;
        };
        if depends_on_argument(value) {
            return true;
        }
        // FN-17: a callable merely passed as an argument does not run.
        // Map and reduction explicitly call their selected child.
        match &value.kind {
            ExprKind::Call {
                callee: Callee::Anonymous(function),
                ..
            } => body_depends_on_argument(program, &function.body.statements),
            ExprKind::Call { .. } => {
                let map = crate::calls::keyed_map_call(program, value).and_then(Result::ok);
                if let Some(map) = map {
                    return match map.target {
                        Callee::Anonymous(function) => {
                            body_depends_on_argument(program, &function.body.statements)
                        }
                        Callee::Parameter { .. } | Callee::Required { .. } => true,
                        _ => false,
                    };
                }
                crate::calls::ordered_list_reduction(program, value).is_some_and(|fold| match &fold
                    .combiner
                    .kind
                {
                    ExprKind::Call {
                        callee: Callee::Anonymous(function),
                        ..
                    } => body_depends_on_argument(program, &function.body.statements),
                    _ => depends_on_argument(&fold.combiner),
                })
            }
            _ => false,
        }
    })
}

/// Direct effects and calls whose answer depends on a specialization.
/// The wiring walk supplies the transitive graph facts.
pub(crate) fn call_is_effectful(
    program: &Program,
    instances: &Instances,
    call: &Call,
    (module, declaration): (usize, usize),
) -> bool {
    let unit = &program.modules[module];
    let instance = call.instance.and_then(|position| instances.at(position));
    let has_result = instance
        .map(|instance| instance.signature.result.is_some())
        .or_else(|| call.callee.has_result(program));
    if has_result != Some(true) {
        return true;
    }
    let graph = unit.phases.get(declaration).copied().flatten() == Some(Phase::Graph);
    if !graph {
        return false;
    }
    // The declared body still shows calls through parameters and operations
    // resolved away by instantiation. A signature alone says nothing about
    // whether the body uses them.
    if let Some(body) = unit.bodies.get(declaration).and_then(Option::as_ref)
        && body_depends_on_argument(program, &body.statements)
    {
        return true;
    }
    let checks = match instance {
        Some(instance) => instance.expectations.as_ref(),
        None => unit.expectations.get(declaration),
    };
    checks.is_some_and(|checks| !checks.lines.is_empty())
}

/// A statement copied by control-flow lowering still gets one report at its
/// written location. An effect in any copy suppresses the warning.
pub(crate) fn report(
    program: &Program,
    drops: HashMap<Location, bool>,
    diagnostics: &mut Diagnostics,
) {
    if drops.values().all(|&effect| effect) {
        return;
    }
    // Instantiation can replace a required call, a function parameter or a
    // compile-time branch. Its original statement can still rule out a warning.
    let mut dependent = HashSet::new();
    for module in &program.modules {
        for body in module.bodies.iter().flatten() {
            walk_block_nodes_if(&body.statements, None, &mut |node| {
                if let Node::Statement(Stmt::Expr(value)) = node
                    && drops.contains_key(&value.at)
                    && !candidate_value(program, value)
                {
                    dependent.insert(value.at);
                }
                true
            });
        }
    }
    let mut sites: Vec<_> = drops
        .into_iter()
        .filter_map(|(at, effect)| (!effect && !dependent.contains(&at)).then_some(at))
        .collect();
    sites.sort_by_key(|at| (at.file, at.span.start, at.span.end));
    for at in sites {
        if program.acknowledges_warning_at(at, codes::STATEMENT_NO_EFFECT)
            || diagnostics.as_slice().iter().any(|report| {
                let other = report.primary;
                other.file == at.file
                    && ((report.severity == Severity::Error
                        && other.span.start < at.span.end
                        && at.span.start < other.span.end)
                        || (report.code.as_str() == codes::STATEMENT_NO_EFFECT && other == at))
            })
        {
            continue;
        }
        diagnostics.emit(
            Diagnostic::warning(
                Category::Type,
                Code::Catalogued(codes::STATEMENT_NO_EFFECT),
                at,
                "this call has no effect, and its result is dropped",
            )
            .with_rule("ERR-10")
            .with_note("remove the call or keep the node by passing its result to `null_sink`")
            .with_note(
                "if `null_sink` is unavailable, define a sink for the result type, for example `fn null_sink(value: i64) { when modified(value) { } }`",
            ),
        );
    }
}
