//! Count a node's actions on its keyed result along evaluation paths, and
//! check which observations of `out` let those actions be combined into
//! one net change (TIME-7, END-5). Part of lowering.

use hgl_analyser::hir::{
    BinaryOperator, EndpointOperation, Expr, ExprKind, Node, Stmt, walk_statement_nodes,
};

/// How many keyed output actions (writes or `invalidate(out)`) a path can make
/// before it finishes or reaches the next statement. We only need to
/// distinguish zero, one and many.
#[derive(Clone, Copy)]
struct Writes {
    continuing: Option<usize>,
    maximum: usize,
}

impl Writes {
    const NONE: Self = Self {
        continuing: Some(0),
        maximum: 0,
    };

    const ONE: Self = Self {
        continuing: Some(1),
        maximum: 1,
    };

    fn followed_by(self, next: Self) -> Self {
        let Some(prior) = self.continuing else {
            return self;
        };
        Self {
            continuing: next.continuing.map(|count| (prior + count).min(2)),
            maximum: self.maximum.max((prior + next.maximum).min(2)),
        }
    }

    fn alternative(self, other: Self) -> Self {
        Self {
            continuing: self.continuing.max(other.continuing),
            maximum: self.maximum.max(other.maximum),
        }
    }
}

fn loop_writes(iteration: Writes) -> Writes {
    let repeats = iteration.continuing.unwrap_or(0) > 0;
    Writes {
        continuing: Some(usize::from(repeats) * 2),
        maximum: if repeats { 2 } else { iteration.maximum },
    }
}

fn expression_writes(value: &Expr, out: usize) -> Writes {
    match &value.kind {
        ExprKind::Endpoint {
            operation: EndpointOperation::Invalidate,
            inputs: Some(inputs),
        } if inputs.contains(&out) => Writes::ONE,
        ExprKind::Literal(_)
        | ExprKind::Constant { .. }
        | ExprKind::Endpoint { .. }
        | ExprKind::Local(_)
        | ExprKind::Narrowed(_)
        | ExprKind::PackEntry { .. }
        | ExprKind::DeferredPackRead
        | ExprKind::DeferredPackKeyLoop
        | ExprKind::DeferredPackCondition
        | ExprKind::BoundChild(_)
        | ExprKind::DeferredPresent(_)
        | ExprKind::EndpointOf(_)
        | ExprKind::GenericValue { .. }
        | ExprKind::EnumMember { .. }
        | ExprKind::StaticCallable(_)
        | ExprKind::ServiceMember { .. }
        | ExprKind::Unread => Writes::NONE,
        ExprKind::Capture {
            restart: option,
            call,
            ..
        }
        | ExprKind::Receive {
            max_burst: option,
            call,
            ..
        } => option
            .as_deref()
            .map_or(Writes::NONE, |limit| expression_writes(limit, out))
            .followed_by(expression_writes(call, out)),
        ExprKind::Block {
            statements, value, ..
        } => statement_writes(statements, out).followed_by(
            value
                .as_deref()
                .map_or(Writes::NONE, |v| expression_writes(v, out)),
        ),
        ExprKind::If {
            condition,
            then,
            otherwise,
            ..
        } => expression_writes(condition, out).followed_by(
            expression_writes(then, out).alternative(
                otherwise
                    .as_deref()
                    .map_or(Writes::NONE, |v| expression_writes(v, out)),
            ),
        ),
        ExprKind::Binary {
            operator: BinaryOperator::And | BinaryOperator::Or,
            left,
            right,
            ..
        } => expression_writes(left, out)
            .followed_by(expression_writes(right, out).alternative(Writes::NONE)),
        ExprKind::ListComprehension {
            sequence, entry, ..
        } => {
            expression_writes(sequence, out).followed_by(loop_writes(expression_writes(entry, out)))
        }
        ExprKind::Unary { operand: inner, .. }
        | ExprKind::Widen(inner)
        | ExprKind::NullableValue(inner)
        | ExprKind::ParentList(inner)
        | ExprKind::EnumFrom { value: inner, .. }
        | ExprKind::DeferredEnumFrom(inner)
        | ExprKind::Field { base: inner, .. }
        | ExprKind::DeferredMember { base: inner, .. }
        | ExprKind::Tagged { payload: inner, .. }
        | ExprKind::TagTest { value: inner, .. }
        | ExprKind::StructTest { value: inner, .. }
        | ExprKind::StructCast { value: inner, .. }
        | ExprKind::CastPresence { value: inner, .. }
        | ExprKind::Payload { result: inner, .. }
        | ExprKind::ErrorPart { base: inner, .. }
        | ExprKind::Raised { result: inner, .. }
        | ExprKind::OrNull { result: inner, .. }
        | ExprKind::NullRead { value: inner, .. }
        | ExprKind::ProvedStruct(inner)
        | ExprKind::PresentChild(inner)
        | ExprKind::Captured { capture: inner, .. }
        | ExprKind::ChildEndpoint { child: inner, .. }
        | ExprKind::ChildEndpointOf(inner)
        | ExprKind::CheckedChild { read: inner, .. }
        | ExprKind::CheckedWindow(inner)
        | ExprKind::CheckedWhole(inner)
        | ExprKind::CheckedDelta(inner)
        | ExprKind::Publications(inner) => expression_writes(inner, out),
        ExprKind::Binary { left, right, .. }
        | ExprKind::Range {
            lower: left,
            upper: right,
        }
        | ExprKind::Index {
            base: left,
            index: right,
        }
        | ExprKind::TraceCompare { left, right, .. } => {
            expression_writes(left, out).followed_by(expression_writes(right, out))
        }
        ExprKind::PackedEndpoint { inputs, .. }
        | ExprKind::Tuple(inputs)
        | ExprKind::Sequence(inputs) => inputs.iter().fold(Writes::NONE, |writes, entry| {
            writes.followed_by(expression_writes(entry, out))
        }),
        ExprKind::Pairs(entries) => entries.iter().fold(Writes::NONE, |writes, (key, value)| {
            writes
                .followed_by(expression_writes(key, out))
                .followed_by(expression_writes(value, out))
        }),
        ExprKind::Construct { arguments, .. } | ExprKind::Delta { arguments } => {
            arguments.iter().fold(Writes::NONE, |writes, argument| {
                writes.followed_by(expression_writes(&argument.value, out))
            })
        }
        ExprKind::Call {
            arguments, text, ..
        } => {
            let called = arguments.iter().fold(Writes::NONE, |writes, argument| {
                writes.followed_by(expression_writes(&argument.value, out))
            });
            text.as_ref().map_or(called, |formatted| {
                formatted
                    .conversions
                    .iter()
                    .flatten()
                    .fold(called, |writes, conversion| {
                        writes.followed_by(expression_writes(conversion, out))
                    })
            })
        }
        ExprKind::Error { message, code } => expression_writes(message, out).followed_by(
            code.as_deref()
                .map_or(Writes::NONE, |value| expression_writes(value, out)),
        ),
        ExprKind::DeferredNegation {
            configuration,
            operand,
            ..
        } => configuration
            .iter()
            .filter_map(|entry| entry.value.as_ref())
            .fold(Writes::NONE, |writes, value| {
                writes.followed_by(expression_writes(value, out))
            })
            .followed_by(expression_writes(operand, out)),
        ExprKind::DeferredBinary {
            left,
            configuration,
            right,
            ..
        } => configuration
            .iter()
            .filter_map(|entry| entry.value.as_ref())
            .fold(expression_writes(left, out), |writes, value| {
                writes.followed_by(expression_writes(value, out))
            })
            .followed_by(expression_writes(right, out)),
        ExprKind::Eval { call, config, .. } => config
            .iter()
            .fold(expression_writes(call, out), |writes, entry| {
                writes.followed_by(expression_writes(&entry.value, out))
            }),
        ExprKind::Trace(cells) => cells.iter().fold(Writes::NONE, |writes, cell| {
            [&cell.time, &cell.value]
                .into_iter()
                .flatten()
                .fold(writes, |writes, part| {
                    writes.followed_by(expression_writes(part, out))
                })
        }),
    }
}

fn statement_writes(statements: &[Stmt], out: usize) -> Writes {
    statements.iter().fold(Writes::NONE, |writes, statement| {
        let next = match statement {
            Stmt::Assign { local, value, .. } if *local == out => {
                expression_writes(value, out).followed_by(Writes::ONE)
            }
            Stmt::Return { value, .. } => {
                let evaluated = value
                    .as_ref()
                    .map_or(Writes::NONE, |v| expression_writes(v, out));
                let publish = if value.is_some() {
                    Writes::ONE
                } else {
                    Writes::NONE
                };
                Writes {
                    continuing: None,
                    maximum: evaluated.followed_by(publish).maximum,
                }
            }
            Stmt::Bind(bind) => bind
                .values()
                .map(|value| expression_writes(value, out))
                .fold(Writes::NONE, Writes::followed_by),
            Stmt::Output { value, .. }
            | Stmt::ChannelStatus { value, .. }
            | Stmt::Expr(value)
            | Stmt::Assign { value, .. }
            | Stmt::Assert {
                condition: value, ..
            } => expression_writes(value, out),
            Stmt::Declare { value, .. } => value
                .as_ref()
                .map_or(Writes::NONE, |v| expression_writes(v, out)),
            Stmt::AssignPlace { place, value, .. } => {
                expression_writes(place, out).followed_by(expression_writes(value, out))
            }
            Stmt::For { sequence, body, .. } => expression_writes(sequence, out)
                .followed_by(loop_writes(statement_writes(body, out))),
            Stmt::While {
                condition, body, ..
            } => {
                let checked = condition
                    .as_ref()
                    .map_or(Writes::NONE, |c| expression_writes(c, out));
                checked.followed_by(loop_writes(
                    statement_writes(body, out).followed_by(checked),
                ))
            }
            Stmt::Switch {
                selector,
                cases,
                default,
                ..
            } => expression_writes(selector, out).followed_by(
                cases.iter().fold(
                    default
                        .as_deref()
                        .map_or(Writes::NONE, |body| statement_writes(body, out)),
                    |paths, case| paths.alternative(statement_writes(&case.body, out)),
                ),
            ),
            Stmt::Yield { time, value, .. } => {
                expression_writes(time, out).followed_by(expression_writes(value, out))
            }
            Stmt::AssertRaises { body, .. } => statement_writes(body, out),
            Stmt::Inject { .. } | Stmt::Hook { .. } | Stmt::Unread { .. } => Writes::NONE,
        };
        writes.followed_by(next)
    })
}

/// Whether an evaluation can combine more than one action on `out` into
/// one net change (TIME-7, END-5). The iterator gives the selected handlers'
/// bodies and runtime condition conjuncts in order. A failed conjunct skips
/// the rest of its handler, and a return ends the path through the evaluation.
/// Both conditions and bodies are checked for actions and observations of `out`.
pub fn stages_writes<'a>(
    selected: impl IntoIterator<Item = (&'a [Stmt], impl IntoIterator<Item = &'a Expr>)>,
    out: usize,
) -> bool {
    let mut eligible = true;
    let mut writes = Writes::NONE;
    for (body, conditions) in selected {
        let mut check = |node| match node {
            Node::Expression(Expr {
                kind:
                    ExprKind::Endpoint {
                        operation,
                        inputs: Some(inputs),
                    },
                ..
            }) if inputs.contains(&out) => {
                eligible &= matches!(
                    operation,
                    // `last_modified(out)` is read before any handler runs
                    // (TIME-9).
                    EndpointOperation::Valid
                        | EndpointOperation::AllValid
                        | EndpointOperation::LastModified
                        | EndpointOperation::Invalidate
                );
            }
            Node::Expression(Expr {
                kind:
                    ExprKind::Local(local) | ExprKind::Narrowed(local) | ExprKind::EndpointOf(local),
                ..
            }) if *local == out => eligible = false,
            _ => {}
        };
        walk_statement_nodes(body, &mut check);
        let condition_writes: Vec<_> = conditions
            .into_iter()
            .map(|condition| {
                condition.walk_nodes(&mut check);
                expression_writes(condition, out)
            })
            .collect();
        let when = condition_writes
            .into_iter()
            .rfold(statement_writes(body, out), |after, condition| {
                condition.followed_by(after.alternative(Writes::NONE))
            });
        // A wake or validity guard can skip the entire handler.
        writes = writes.followed_by(when.alternative(Writes::NONE));
    }
    eligible && writes.maximum >= 2
}
