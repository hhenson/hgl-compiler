//! Count a node's actions on its result along evaluation paths: one that
//! can make two holds them, and publishes their net change (TIME-7, END-5).
//! Part of lowering.

use hgl_analyser::hir::{
    Argument, BinaryOperator, Callee, EndpointOperation, Expr, ExprKind, Node, Stmt,
    walk_statement_nodes,
};
use hgl_analyser::{Detail, Program, Type};

use crate::endpoints::constant_path;

/// How many output actions (writes, calls that take `out` or a part of it to write,
/// or `invalidate` of either) a path makes. We only need to distinguish these.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Count {
    Zero,
    /// Writes of parts of `out` that stand apart, each made once at most
    /// ([`Out::apart`]).
    Parts,
    One,
    Many,
}

impl Count {
    fn and(self, next: Self) -> Self {
        match (self, next) {
            (Self::Zero, count) | (count, Self::Zero) => count,
            (Self::Parts, Self::Parts) => Self::Parts,
            _ => Self::Many,
        }
    }
}

/// The result whose actions are counted.
#[derive(Clone, Copy)]
struct Out<'a> {
    /// Says which parameters of a call are outputs ([`lent_outputs`]).
    program: &'a Program,
    local: usize,
    /// True where the handlers write parts of it that no two writes share, and
    /// invalidate nothing: `out.bid = 1` and `out.ask = 2`. However many of those a
    /// path makes, each place is written once, so each can publish as it is made.
    apart: bool,
}

/// The output actions that a path can make before it finishes or reaches the
/// next statement.
#[derive(Clone, Copy)]
struct Writes {
    continuing: Option<Count>,
    maximum: Count,
}

impl Writes {
    const NONE: Self = Self {
        continuing: Some(Count::Zero),
        maximum: Count::Zero,
    };

    const ONE: Self = Self {
        continuing: Some(Count::One),
        maximum: Count::One,
    };

    const PART: Self = Self {
        continuing: Some(Count::Parts),
        maximum: Count::Parts,
    };

    fn followed_by(self, next: Self) -> Self {
        let Some(prior) = self.continuing else {
            return self;
        };
        Self {
            continuing: next.continuing.map(|count| prior.and(count)),
            maximum: self.maximum.max(prior.and(next.maximum)),
        }
    }

    fn alternative(self, other: Self) -> Self {
        Self {
            continuing: self.continuing.max(other.continuing),
            maximum: self.maximum.max(other.maximum),
        }
    }
}

/// An endpoint that a call gives to a `var` `endpoint<T>` parameter.
#[derive(Clone, Copy)]
pub struct LentOutput<'a> {
    /// The local it is, or is a part of.
    pub local: usize,
    /// The part, where it is not the whole.
    pub part: Option<&'a Expr>,
}

/// The endpoints that the call of `callee` gives to its `var` `endpoint<T>`
/// parameters (FN-15), which only a native declares. The native may write each
/// (TIME-7), and nothing but its signature says so.
pub fn lent_outputs<'a>(
    program: &Program,
    callee: &Callee,
    arguments: &'a [Argument],
) -> impl Iterator<Item = LentOutput<'a>> {
    let signature = callee.declaration().and_then(|(module, declaration)| {
        match program.modules[module].details.get(declaration) {
            Some(Detail::Callable(signature)) => Some(signature),
            _ => None,
        }
    });
    arguments.iter().filter_map(move |argument| {
        let parameter = signature?.parameters.get(argument.parameter?)?;
        if !parameter.var || !matches!(parameter.ty, Type::Endpoint(_)) {
            return None;
        }
        match &argument.value.kind {
            ExprKind::EndpointOf(local) => Some(LentOutput {
                local: *local,
                part: None,
            }),
            ExprKind::ChildEndpointOf(child) => Some(LentOutput {
                local: child.place_root().local_read()?,
                part: Some(child),
            }),
            _ => None,
        }
    })
}

fn loop_writes(iteration: Writes) -> Writes {
    let repeats = iteration
        .continuing
        .is_some_and(|count| count > Count::Zero);
    Writes {
        continuing: Some(if repeats { Count::Many } else { Count::Zero }),
        maximum: if repeats {
            Count::Many
        } else {
            iteration.maximum
        },
    }
}

fn expression_writes(value: &Expr, out: Out<'_>) -> Writes {
    match &value.kind {
        ExprKind::Endpoint {
            operation: EndpointOperation::Invalidate,
            inputs: Some(inputs),
        } if inputs.contains(&out.local) => Writes::ONE,
        // END-11: a part of `out`, whose indices are evaluated first.
        ExprKind::ChildEndpoint {
            operation: EndpointOperation::Invalidate,
            child,
        } if child.place_root().local_read() == Some(out.local) => {
            expression_writes(child, out).followed_by(Writes::ONE)
        }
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
        } => expression_writes(left, out).followed_by(expression_writes(right, out)),
        ExprKind::TraceCompare {
            left,
            within,
            right,
            ..
        } => within
            .iter()
            .fold(expression_writes(left, out), |writes, entry| {
                writes.followed_by(expression_writes(&entry.value, out))
            })
            .followed_by(expression_writes(right, out)),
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
            callee,
            arguments,
            text,
            ..
        } => {
            let given = arguments.iter().fold(Writes::NONE, |writes, argument| {
                writes.followed_by(expression_writes(&argument.value, out))
            });
            // FN-15, EXPR-2: the native writes once every argument is evaluated.
            let called = lent_outputs(out.program, callee, arguments)
                .filter(|lent| lent.local == out.local)
                .fold(given, |writes, lent| {
                    writes.followed_by(if lent.part.is_some() && out.apart {
                        Writes::PART
                    } else {
                        Writes::ONE
                    })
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

fn statement_writes(statements: &[Stmt], out: Out<'_>) -> Writes {
    statements.iter().fold(Writes::NONE, |writes, statement| {
        let next = match statement {
            Stmt::Assign { local, value, .. } if *local == out.local => {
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
                let evaluated =
                    expression_writes(place, out).followed_by(expression_writes(value, out));
                // `out[key] = value` (GEN-20).
                if place.place_root().local_read() == Some(out.local) {
                    evaluated.followed_by(if out.apart { Writes::PART } else { Writes::ONE })
                } else {
                    evaluated
                }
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

/// Whether the parts of `out` that the handlers `selected` write, or give a native
/// to write (FN-15), stand apart
/// ([`Out::apart`]): each is named by fields and by positions known when compiled,
/// and none is another or within another.
fn parts_apart(program: &Program, selected: &[(&[Stmt], Vec<&Expr>)], out: usize) -> bool {
    let mut places: Vec<Option<Vec<usize>>> = Vec::new();
    let mut invalidates = false;
    let mut look = |node: Node<'_>| match node {
        Node::Statement(Stmt::AssignPlace { place, .. })
            if place.place_root().local_read() == Some(out) =>
        {
            places.push(constant_path(place));
        }
        Node::Expression(value) => {
            if let ExprKind::Call {
                callee, arguments, ..
            } = &value.kind
            {
                places.extend(
                    lent_outputs(program, callee, arguments)
                        .filter(|lent| lent.local == out)
                        .filter_map(|lent| lent.part)
                        .map(constant_path),
                );
            }
            invalidates |= match &value.kind {
                ExprKind::Endpoint {
                    operation: EndpointOperation::Invalidate,
                    inputs: Some(inputs),
                } => inputs.contains(&out),
                ExprKind::ChildEndpoint {
                    operation: EndpointOperation::Invalidate,
                    child,
                } => child.place_root().local_read() == Some(out),
                _ => false,
            };
        }
        Node::Statement(_) => {}
    };
    for (body, conditions) in selected {
        for condition in conditions {
            condition.walk_nodes(&mut look);
        }
        walk_statement_nodes(body, &mut look);
    }
    let Some(places) = places.into_iter().collect::<Option<Vec<_>>>() else {
        return false;
    };
    !invalidates
        && places.iter().enumerate().all(|(at, place)| {
            places[..at]
                .iter()
                .all(|other| !place.starts_with(other) && !other.starts_with(place))
        })
}

/// Whether an evaluation can make more than one action on `out`, which it then
/// combines into one net change (TIME-7, END-5). Writes of parts that stand apart
/// are no more than one: each place is written once. The iterator gives the
/// selected handlers' bodies and runtime condition conjuncts in order. A failed
/// conjunct skips the rest of its handler, and a return ends the path through
/// the evaluation. A read of `out` counts nothing and sees the writes held so
/// far, and so does a native that borrows it (TIME-9). One that takes it, or a part
/// of it, as a `var` `endpoint<T>` may write it, and counts as a write (FN-15).
pub fn stages_writes<'a>(
    program: &Program,
    selected: impl IntoIterator<Item = (&'a [Stmt], impl IntoIterator<Item = &'a Expr>)>,
    out: usize,
) -> bool {
    let selected: Vec<(&[Stmt], Vec<&Expr>)> = selected
        .into_iter()
        .map(|(body, conditions)| (body, conditions.into_iter().collect()))
        .collect();
    let out = Out {
        program,
        local: out,
        apart: parts_apart(program, &selected, out),
    };
    let mut writes = Writes::NONE;
    for (body, conditions) in selected {
        let condition_writes: Vec<_> = conditions
            .into_iter()
            .map(|condition| expression_writes(condition, out))
            .collect();
        let when = condition_writes
            .into_iter()
            .rfold(statement_writes(body, out), |after, condition| {
                condition.followed_by(after.alternative(Writes::NONE))
            });
        // A wake or validity guard can skip the entire handler.
        writes = writes.followed_by(when.alternative(Writes::NONE));
    }
    writes.maximum == Count::Many
}
