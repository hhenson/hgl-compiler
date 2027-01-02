//! Sets and dictionaries: one written out in any value code (EXPR-9), and in a node's
//! hooks a change of one (TYPE-16), what an input of any type published (END-3), a change
//! of a nullable, of a fixed list, or of a struct or a tuple that takes a part away, a write of one
//! part of `out` (TIME-7) and an `invalidate` of `out`, of any type, or of a part of it
//! (END-11). A list made by a loop, in any value code, is here too (EXPR-17).
//!
//! Each stays a typed leaf or a typed statement. What it evaluates stands beside it,
//! in [`Value::collection`] or in [`Statement::plan`](super::Statement::plan), for a
//! target that reads no typed expression.

use super::{Change, Effect, Over, Part, Place, StatementKind, Step, Value, Values};
use crate::endpoints::{self, Root, key_before_parent, read_path};
use crate::nodes::is_out;
use crate::simple::removed_slot;
use crate::types::fixed_list_size;
use hgl_analyser::Type;
use hgl_analyser::hir::{Argument, EndpointOperation, Expr, ExprKind, LocalId, Value as Literal};
use hgl_analyser::{Constant, ConstantValue};

/// What a typed value of a set, a dictionary or a change of one or of a list that grows is,
/// a list made by a loop, and an `invalidate` of an `out` that is one of these or a scalar.
/// A list written out is a [`Make`](super::Make).
#[derive(Debug, Clone)]
pub enum Collection {
    /// The members of a set written out, in the order of evaluation (EXPR-2). Two
    /// may be of one value (COLL-7).
    Set(Vec<Value>),
    /// The keys of a dictionary written out, each with its value.
    Dict(Vec<(Value, Value)>),
    /// EXPR-17. A list with an entry for each pass of a loop.
    Each(Box<Comprehension>),
    /// A change put together from its properties, in the order written. One that is
    /// left out is empty (TYPE-16d).
    Delta(Vec<(Changes, Value)>),
    /// The change of a fixed list, or that of a struct or a tuple which takes a part away:
    /// what it does, in the order written (EXPR-2). Any other change of a struct or a tuple
    /// is a [`Make`](super::Make).
    Moves(Vec<Move>),
    /// TYPE-16g. The change of a nullable: the value that it publishes, or `None` for the
    /// null.
    Published(Option<Box<Value>>),
    /// `delta_value` of this input, of any type but a window, whose change is an
    /// [`Arrival`](super::ResultOp::Arrival), and a signal, which has none. Where the input
    /// published nothing it fails (ERR-14), or is a failure as data where the type of the
    /// value is a `result` and that of the input is not.
    Received(LocalId),
    /// It gives nothing, and takes the value of `out` away, or of the entry of `out`
    /// that has this key or is at this position (END-4, END-11).
    Invalidate(Option<Box<Value>>),
}

/// A list made by a loop of value code, `[for i in 0..<n: i * i]` (EXPR-17).
#[derive(Debug, Clone)]
pub struct Comprehension {
    /// The names that each pass binds: one, or the key and the value over a dictionary
    /// (CTRL-12).
    pub names: Vec<LocalId>,
    /// What is evaluated before the first pass, as that of a `for` is (CTRL-17).
    pub over: Over,
    /// What each pass evaluates. A failure of it ends the whole.
    pub entry: Value,
    /// How many passes there are, where that is known: by the type of the list (TYPE-10) or
    /// of the one that is walked, or by constant bounds or entries.
    pub passes: Option<usize>,
}

/// A property of a change (TYPE-16c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changes {
    /// `added` of a set, `updated` of a dictionary, a list or a tuple, or `value` of a
    /// nullable.
    Given,
    /// `removed`.
    Removed,
    /// `size_modified` of a list (TYPE-16e).
    Size,
}

/// What the change of a struct, a tuple or a fixed list does (TYPE-16d).
#[derive(Debug, Clone)]
pub enum Move {
    /// The field or the position at this place gets this change. Null is no update.
    Part(usize, Value),
    /// The element at a position, which can be computed, gets this change (TYPE-16f).
    Element(Box<Value>, Value),
    /// What a set names loses its value: fields by their names, or positions (TYPE-16i).
    Lost(Value),
}

/// TYPE-10. The number of elements that the type `ty` of a list says.
fn extent(ty: &Type) -> Option<usize> {
    let Type::List { size, .. } = ty else {
        return None;
    };
    counted(fixed_list_size(size.as_ref())?)
}

/// The number that the constant `size` is, where it is worked out.
fn counted(size: &Constant) -> Option<usize> {
    match size.value {
        ConstantValue::Int(count) => usize::try_from(count).ok(),
        _ => None,
    }
}

/// Whether `ty` is a set, a dictionary or a list that grows itself, and not an `atomic`
/// one.
fn keyed(ty: &Type) -> bool {
    matches!(ty, Type::Set(_) | Type::Dict { .. }) || grows(ty)
}

/// TYPE-10. Whether `ty` is a list that grows.
pub(super) fn grows(ty: &Type) -> bool {
    matches!(ty, Type::List { size: None, .. })
}

impl Values<'_> {
    /// The plan of `whole`. `None` for any other expression.
    pub(super) fn collection(&self, whole: &Expr) -> Option<Collection> {
        Some(match (&whole.kind, &whole.ty) {
            (ExprKind::Sequence(members), Type::Set(_)) => {
                Collection::Set(members.iter().map(|member| self.apart(member)).collect())
            }
            (ExprKind::Pairs(entries), Type::Dict { .. }) => {
                let entries = entries.iter();
                let entries = entries.map(|(key, value)| (self.apart(key), self.apart(value)));
                Collection::Dict(entries.collect())
            }
            (
                ExprKind::ListComprehension {
                    composition,
                    names,
                    sequence,
                    entry,
                    collection_size,
                    ..
                },
                Type::List { .. },
            ) => {
                // In a graph one with a connection in it wires a pass for each entry. Any
                // other is an ordinary value there too.
                let parts = [whole, &**sequence, &**entry];
                if *composition && parts.iter().any(|part| part.is_connection()) {
                    return None;
                }
                Collection::Each(Box::new(Comprehension {
                    names: names.clone(),
                    over: self.aside(|| self.over(sequence)),
                    entry: self.apart(entry),
                    passes: extent(&whole.ty)
                        .or_else(|| extent(&sequence.ty))
                        .or_else(|| counted(collection_size.as_deref()?)),
                }))
            }
            (ExprKind::Delta { arguments }, Type::Delta(of)) if keyed(of) => {
                let property = |argument: &Argument| {
                    let property = match argument.parameter? {
                        0 => Changes::Given,
                        1 => Changes::Removed,
                        2 => Changes::Size,
                        _ => return None,
                    };
                    Some((property, self.apart(&argument.value)))
                };
                Collection::Delta(arguments.iter().map(property).collect::<Option<_>>()?)
            }
            (ExprKind::Delta { arguments }, Type::Delta(of)) => match &**of {
                Type::Nullable(_) | Type::Atomic(_) => {
                    // TYPE-16c: `value` is its one property.
                    let value = arguments.first().map(|given| self.apart(&given.value));
                    Collection::Published(value.map(Box::new))
                }
                of => Collection::Moves(self.moves(of, arguments)?),
            },
            (ExprKind::CheckedDelta(read), _) => Collection::Received(self.received(read)?),
            (ExprKind::Endpoint { .. }, _) if let Some(input) = self.received(whole) => {
                Collection::Received(input)
            }
            (
                ExprKind::Endpoint {
                    operation: EndpointOperation::Invalidate,
                    inputs: Some(inputs),
                },
                _,
            ) => match inputs.as_slice() {
                // What has fixed parts is a `Part` instead (`invalidation`).
                [out] if is_out(self.locals, *out) && !self.output_parts(*out) => {
                    Collection::Invalidate(None)
                }
                _ => return None,
            },
            (
                ExprKind::ChildEndpoint {
                    operation: EndpointOperation::Invalidate,
                    child,
                },
                _,
            ) => {
                let (_, key) = self.out_entry(child)?;
                Collection::Invalidate(Some(Box::new(self.apart(key))))
            }
            _ => return None,
        })
    }

    /// CTRL-17, EXPR-16. What a loop over `sequence` evaluates before its first pass.
    pub(super) fn over(&self, sequence: &Expr) -> Over {
        match &sequence.kind {
            ExprKind::Range { lower, upper } => Over::Range {
                from: Box::new(self.value(lower)),
                to: Box::new(self.value(upper)),
            },
            _ => Over::Values {
                value: Box::new(self.value(sequence)),
                temporary: !self.reads.refers(self.program, self.locals, sequence),
            },
        }
    }

    /// END-3. The input whose `delta_value` `read` is, where its type has a change that is no
    /// arrival in a window.
    fn received(&self, read: &Expr) -> Option<LocalId> {
        let ExprKind::Endpoint {
            operation: EndpointOperation::DeltaValue,
            inputs: Some(inputs),
        } = &read.kind
        else {
            return None;
        };
        let [input] = inputs.as_slice() else {
            return None;
        };
        let published = self.locals[*input].ty.omission_removed();
        let other = matches!(published, Type::RollingWindow { .. } | Type::Signal);
        (self.reads.input(*input) && !other).then_some(*input)
    }

    /// TYPE-16d. What the change of `of` that `arguments` write does. `None` for the change
    /// of a list that grows, for one whose updates are not written out, and for that of a
    /// struct or a tuple which takes nothing away ([`make`](Self::make) has its plan).
    fn moves(&self, of: &Type, arguments: &[Argument]) -> Option<Vec<Move>> {
        let list =
            matches!(of, Type::List { size, .. } if fixed_list_size(size.as_ref()).is_some());
        let members = matches!(
            of,
            Type::Tuple(_)
                | Type::Named {
                    kind: hgl_analyser::NamedKind::Struct,
                    ..
                }
        );
        let slot = removed_slot(self.program, of).filter(|_| list || members)?;
        let removes = |argument: &Argument| argument.parameter == Some(slot);
        if members && !arguments.iter().any(removes) {
            return None;
        }
        let mut moves = Vec::new();
        for argument in arguments {
            let value = &argument.value;
            match (argument.parameter?, of, &value.kind) {
                (place, _, _) if place == slot => moves.push(Move::Lost(self.apart(value))),
                (0, Type::List { .. }, ExprKind::Pairs(entries)) => {
                    let entries = entries.iter();
                    moves.extend(entries.map(|(place, change)| {
                        Move::Element(Box::new(self.apart(place)), self.apart(change))
                    }));
                }
                // TYPE-16e. A null leaves the size as it is.
                (2, Type::List { .. }, kind)
                    if matches!(kind.placed_literal(), Some(Literal::Null)) => {}
                (0, Type::Tuple(_), ExprKind::Tuple(entries)) => {
                    let entries = entries.iter().enumerate();
                    moves.extend(
                        entries.map(|(place, change)| Move::Part(place, self.apart(change))),
                    );
                }
                (_, Type::List { .. } | Type::Tuple(_), _) => return None,
                (place, _, _) => moves.push(Move::Part(place, self.apart(value))),
            }
        }
        Some(moves)
    }

    /// TIME-7, END-11. A fixed composite output, including the whole.
    fn output_parts(&self, root: LocalId) -> bool {
        is_out(self.locals, root)
            && matches!(
                self.locals[root].ty,
                Type::Tuple(_)
                    | Type::Named {
                        kind: hgl_analyser::NamedKind::Struct,
                        ..
                    }
                    | Type::List { size: Some(_), .. }
            )
    }

    /// Whether `local` is `out`, and a dictionary.
    pub(super) fn keyed_out(&self, local: LocalId) -> bool {
        is_out(self.locals, local) && matches!(self.locals[local].ty, Type::Dict { .. })
    }

    /// Whether `local` is `out`, and a list that grows.
    fn listed_out(&self, local: LocalId) -> bool {
        is_out(self.locals, local) && grows(&self.locals[local].ty)
    }

    /// `out` and the key, where `place` is an entry of the dictionary that `out` is, or the
    /// index, where that is a list that grows.
    fn out_entry<'e>(&self, place: &'e Expr) -> Option<(LocalId, &'e Expr)> {
        let path = read_path(place)?;
        let Root::Local(root) = path.root else {
            return None;
        };
        let [step] = path.steps.as_slice() else {
            return None;
        };
        match step.read()? {
            endpoints::Read::Key(key)
                if self.keyed_out(root) && !key_before_parent(step.base, key) =>
            {
                Some((root, key))
            }
            endpoints::Read::Position(index)
                if self.listed_out(root) && !key_before_parent(step.base, index) =>
            {
                Some((root, index))
            }
            _ => None,
        }
    }

    /// TIME-7: a part of a fixed output, `out[index] = value` of a list that grows,
    /// `out[key] = value` and `out[key].field = value`, whose key and indexes
    /// are evaluated before the value (EXPR-2).
    pub(super) fn part_write(&self, place: &Expr, value: &Expr) -> Option<StatementKind> {
        let (root, steps) = self.place(place)?;
        let parts = match steps.as_slice() {
            [Step::Key(_), parts @ ..] if self.keyed_out(root) => parts,
            [Step::Position(_)] if self.listed_out(root) => &[],
            parts if self.output_parts(root) => parts,
            _ => return None,
        };
        if parts.iter().any(|step| matches!(step, Step::Key(_))) {
            return None;
        }
        let to = Place {
            root: Some(root),
            path: steps,
        };
        let change = Change::Whole(self.apart(value));
        Some(StatementKind::Publish { to, change })
    }

    /// END-11: an `invalidate` that stands as a statement of a node's hook.
    pub(super) fn invalidation(&self, value: &Expr) -> Option<StatementKind> {
        if !self.reads.plans_parts() {
            return None;
        }
        let target = match &value.kind {
            ExprKind::ChildEndpoint {
                operation: EndpointOperation::Invalidate,
                child,
            } => self.place(child),
            ExprKind::Endpoint {
                operation: EndpointOperation::Invalidate,
                inputs: Some(inputs),
            } if inputs.len() == 1 => Some((inputs[0], Vec::new())),
            _ => None,
        };
        if let Some((root, path)) = target
            && self.output_parts(root)
        {
            let part = Part {
                root,
                path,
                asks: Some(EndpointOperation::Invalidate),
                nullable: false,
                admitted: true,
            };
            return Some(StatementKind::Do {
                value: Value {
                    part: Some(Box::new(part)),
                    ..self.typed(value)
                },
                effect: Effect::Void,
            });
        }
        let value = Value {
            collection: Some(Box::new(self.collection(value)?)),
            ..self.typed(value)
        };
        matches!(value.collection.as_deref(), Some(Collection::Invalidate(_))).then_some(
            StatementKind::Do {
                value,
                effect: Effect::Void,
            },
        )
    }
}
