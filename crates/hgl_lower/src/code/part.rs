//! Parts of a struct, a tuple, a fixed list or a dictionary in a node's hooks: a
//! read or a question of a part of an input (TIME-1, TIME-9) or of an entry of
//! `out` (TIME-7), and a value put together from its parts (TYPE-5, EXPR-8,
//! EXPR-9).
//!
//! Both stay typed leaves ([`super::ValueKind::Typed`]), as an
//! [element](super::Element) does. What they evaluate stands beside them in
//! [`Value::part`] and [`Value::make`], for a target that reads no typed
//! expression. Of the writes of a part of `out`, that of a dictionary's entry has
//! a plan (`collection`).

use super::{Value, Values};
use crate::endpoints::{self, Root, key_before_parent, read_path};
use crate::types::fields_of;
use hgl_analyser::Type;
use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, LocalId};

/// A part of an input, or an entry of `out`, that is read or asked.
#[derive(Debug, Clone)]
pub struct Part {
    /// The input, or `out`.
    pub root: LocalId,
    /// The way to the part, the outermost step first.
    pub path: Vec<Step>,
    /// The question asked of it, `None` where its value is read.
    pub asks: Option<EndpointOperation>,
}

/// One step into a composite.
#[derive(Debug, Clone)]
pub enum Step {
    /// A field of a struct or a position of a tuple, by its place in the type.
    Member(usize),
    /// An element of a list. An index below zero counts from the end (EXPR-7).
    Position(Box<Value>),
    /// The entry of a dictionary that has this key (END-8).
    Key(Box<Value>),
}

/// The parts of a value that is put together.
#[derive(Debug, Clone)]
pub struct Make {
    /// Each part with its place in the type, in the order of evaluation
    /// (EXPR-2).
    pub parts: Vec<(usize, Value)>,
}

impl Values<'_> {
    /// The part of an input that `whole` reads or asks. `None` for any other
    /// expression, and where an index or a key is evaluated before what it
    /// indexes (IDX-2). An entry of the dictionary that `out` is is such a part
    /// too, and it alone is asked when it was last published (END-6).
    pub(super) fn part(&self, whole: &Expr) -> Option<Part> {
        let (child, asks) = match &whole.kind {
            ExprKind::Field { .. } | ExprKind::Index { .. } => (whole, None),
            // TIME-1: the same read, whose child's value is asked for as it runs.
            ExprKind::CheckedChild {
                read,
                result: false,
                ..
            } => (&**read, None),
            ExprKind::ChildEndpoint {
                operation:
                    operation @ (EndpointOperation::Valid
                    | EndpointOperation::AllValid
                    | EndpointOperation::Modified
                    | EndpointOperation::LastModified),
                child,
            } => (&**child, Some(*operation)),
            _ => return None,
        };
        let path = read_path(child)?;
        let Root::Local(root) = path.root else {
            return None;
        };
        let read = self.reads.input(root) || self.keyed_out(root);
        if !read || path.steps.is_empty() {
            return None;
        }
        let steps = path.steps.into_iter().map(|step| {
            Some(match step.read()? {
                endpoints::Read::Field(member) => Step::Member(member),
                endpoints::Read::Tuple(position) => Step::Member(usize::try_from(position).ok()?),
                endpoints::Read::Position(index) if !key_before_parent(step.base, index) => {
                    Step::Position(Box::new(self.apart(index)))
                }
                endpoints::Read::Key(key) if !key_before_parent(step.base, key) => {
                    Step::Key(Box::new(self.apart(key)))
                }
                endpoints::Read::Position(_) | endpoints::Read::Key(_) => return None,
            })
        });
        let path: Vec<_> = steps.collect::<Option<_>>()?;
        if asks == Some(EndpointOperation::LastModified)
            && !matches!(path.as_slice(), [Step::Key(_)])
        {
            return None;
        }
        Some(Part { root, path, asks })
    }

    /// The local that `place`, the target of an assignment, is a part of, and the
    /// way to that part (EXPR-3). `None` where a step goes through a nullable.
    pub(super) fn place(&self, place: &Expr) -> Option<(LocalId, Vec<Step>)> {
        let path = read_path(place)?;
        let Root::Local(root) = path.root else {
            return None;
        };
        let steps = path.steps.into_iter().map(|step| {
            Some(match step.read()? {
                endpoints::Read::Field(member) => Step::Member(member),
                endpoints::Read::Tuple(position) => Step::Member(usize::try_from(position).ok()?),
                endpoints::Read::Position(index) => Step::Position(Box::new(self.apart(index))),
                endpoints::Read::Key(key) => Step::Key(Box::new(self.apart(key))),
            })
        });
        Some((root, steps.collect::<Option<_>>()?))
    }

    /// What `whole` is made of, where it is a struct, a tuple or a list
    /// with every part written. `None` where a field takes its default, whose
    /// value has a scope of its own (TYPE-5).
    pub(super) fn make(&self, whole: &Expr) -> Option<Make> {
        let parts = match (&whole.kind, &whole.ty) {
            (ExprKind::Construct { arguments, .. }, ty) => {
                if arguments.len() != fields_of(self.program, ty)?.len() {
                    return None;
                }
                let part = |argument: &hgl_analyser::hir::Argument| {
                    Some((argument.parameter?, self.apart(&argument.value)))
                };
                arguments.iter().map(part).collect::<Option<_>>()?
            }
            (ExprKind::Tuple(entries), Type::Tuple(positions))
                if entries.len() == positions.len() =>
            {
                self.entries(entries)
            }
            (ExprKind::Sequence(entries), Type::List { .. }) => self.entries(entries),
            _ => return None,
        };
        Some(Make { parts })
    }

    fn entries(&self, entries: &[Expr]) -> Vec<(usize, Value)> {
        let entries = entries.iter().enumerate();
        entries
            .map(|(place, entry)| (place, self.apart(entry)))
            .collect()
    }

    /// The value of `expr` in a plan. The pending choices are for the first call
    /// that the target itself lowers, and no call inside a plan is that.
    pub(super) fn apart(&self, expr: &Expr) -> Value {
        let pending = self.calls.pending;
        let (selected, updating) = (pending.selected.take(), pending.updating.take());
        let value = self.value(expr);
        pending.selected.set(selected);
        pending.updating.set(updating);
        value
    }
}
