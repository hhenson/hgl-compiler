//! Parts of a struct, a tuple, a fixed list or a dictionary in a node's hooks: a
//! read or a question of a part of an input (TIME-1, TIME-9) or of an entry of
//! `out` (TIME-7), a read of a part of an ordinary value in a local, and a value or
//! the change of a struct or a tuple put together from its parts (TYPE-5, TYPE-16, EXPR-8, EXPR-9).
//!
//! Both stay typed leaves ([`super::ValueKind::Typed`]), as an
//! [element](super::Element) does. What they evaluate stands beside them in
//! [`Value::part`] and [`Value::make`], for a target that reads no typed
//! expression. Of the writes of a part of `out`, that of a dictionary's entry and
//! that of a part of one have a plan (`collection`).

use super::{Value, Values};
use crate::endpoints::{self, Root, key_before_parent, read_path};
use crate::types::{fields_of, fixed_list_size};
use hgl_analyser::hir::{EndpointOperation, Expr, ExprKind, LocalId};
use hgl_analyser::{LocalKind, NamedKind, Type};

/// A part of an input, of an entry of `out` or of the value of a local, that is read
/// or asked.
#[derive(Debug, Clone)]
pub struct Part {
    /// The input, `out`, or a local that holds an ordinary value, which is only read.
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
        let read = self.reads.input(root)
            || self.keyed_out(root)
            || (asks.is_none() && self.holds_parts(root));
        if !read || path.steps.is_empty() {
            return None;
        }
        let steps = path.steps.into_iter().map(|step| self.step(step));
        let path: Vec<_> = steps.collect::<Option<_>>()?;
        if asks == Some(EndpointOperation::LastModified)
            && !matches!(path.as_slice(), [Step::Key(_)])
        {
            return None;
        }
        Some(Part { root, path, asks })
    }

    /// One step of the way to a part. `None` where an index or a key is evaluated
    /// before what it indexes (IDX-2).
    pub(super) fn step(&self, step: endpoints::Step<'_>) -> Option<Step> {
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
    }

    /// Whether `local` is a name of the hook for an ordinary value that has parts.
    fn holds_parts(&self, local: LocalId) -> bool {
        let local = &self.locals[local];
        let named = matches!(
            local.kind,
            LocalKind::Let | LocalKind::Var | LocalKind::Iteration
        );
        named
            && match &local.ty {
                Type::Tuple(_) => true,
                Type::List { size, .. } => fixed_list_size(size.as_ref()).is_some(),
                ty => is_struct(ty),
            }
    }

    /// The local that `place`, the target of an assignment, is a part of, and the
    /// way to that part (EXPR-3). `None` where a step goes through a nullable.
    pub(super) fn place(&self, place: &Expr) -> Option<(LocalId, Vec<Step>)> {
        let path = read_path(place)?;
        let Root::Local(root) = path.root else {
            return None;
        };
        let steps = path.steps.into_iter().map(|step| self.step(step));
        Some((root, steps.collect::<Option<_>>()?))
    }

    /// What `whole` is made of, where it is a struct, a tuple or a list with every
    /// part written, or the change of a struct or a tuple with the parts that it sets,
    /// each null where it has no update (TYPE-16c). `None` where a field takes its
    /// default, whose value has a scope of its own (TYPE-5), and for a change that
    /// names what it removes.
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
            (ExprKind::Delta { arguments }, Type::Delta(of)) if is_struct(of) => {
                let fields = fields_of(self.program, of)?.len();
                let part = |argument: &hgl_analyser::hir::Argument| {
                    // TYPE-16i: `removed` comes after the fields.
                    let field = argument.parameter.filter(|place| *place < fields)?;
                    Some((field, self.apart(&argument.value)))
                };
                arguments.iter().map(part).collect::<Option<_>>()?
            }
            (ExprKind::Delta { arguments }, Type::Delta(of)) if matches!(**of, Type::Tuple(_)) => {
                self.entries(crate::simple::updated_positions(arguments)?)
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

/// Whether `ty` is a struct itself, and not a nullable or an `atomic` one.
fn is_struct(ty: &Type) -> bool {
    matches!(ty, Type::Named { kind, .. } if *kind == NamedKind::Struct)
}
