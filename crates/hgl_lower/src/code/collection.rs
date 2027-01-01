//! Sets and dictionaries: one written out in any value code (EXPR-9), and in a node's
//! hooks a change of one (TYPE-16), what an input published (END-3), a write of one
//! part of `out` (TIME-7) and an `invalidate` of `out`, of any type, or of a part of it
//! (END-11).
//!
//! Each stays a typed leaf or a typed statement. What it evaluates stands beside it,
//! in [`Value::collection`] or in [`Statement::plan`](super::Statement::plan), for a
//! target that reads no typed expression.

use super::{Change, Effect, Part, Place, StatementKind, Step, Value, Values};
use crate::endpoints::{self, Root, key_before_parent, read_path};
use crate::nodes::is_out;
use hgl_analyser::Type;
use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, LocalId};

/// What a typed value of a set, a dictionary or a change of one or of a list that grows is,
/// and an `invalidate` of an `out` that is one of these or a scalar. A list written out is
/// a [`Make`](super::Make).
#[derive(Debug, Clone)]
pub enum Collection {
    /// The members of a set written out, in the order of evaluation (EXPR-2). Two
    /// may be of one value (COLL-7).
    Set(Vec<Value>),
    /// The keys of a dictionary written out, each with its value.
    Dict(Vec<(Value, Value)>),
    /// A change put together from its properties, in the order written. One that is
    /// left out is empty (TYPE-16d).
    Delta(Vec<(Changes, Value)>),
    /// `delta_value` of this input, which fails where it published nothing
    /// (ERR-14).
    Received(LocalId),
    /// It gives nothing, and takes the value of `out` away, or of the entry of `out`
    /// that has this key or is at this position (END-4, END-11).
    Invalidate(Option<Box<Value>>),
}

/// A property of a change (TYPE-16c).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Changes {
    /// `added` of a set, or `updated` of a dictionary, a list or a tuple.
    Given,
    /// `removed`.
    Removed,
    /// `size_modified` of a list (TYPE-16e).
    Size,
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
            (ExprKind::Delta { arguments }, Type::Delta(of)) if keyed(of) => {
                let property = |argument: &hgl_analyser::hir::Argument| {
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
            (
                ExprKind::Endpoint {
                    operation: EndpointOperation::DeltaValue,
                    inputs: Some(inputs),
                },
                Type::Delta(_),
            ) => match inputs.as_slice() {
                [input] if self.reads.input(*input) && keyed(&self.locals[*input].ty) => {
                    Collection::Received(*input)
                }
                _ => return None,
            },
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
