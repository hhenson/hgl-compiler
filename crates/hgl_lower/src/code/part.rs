//! Parts of a struct, a tuple, a list or a dictionary: in a node's hooks a read or
//! a question of a part of an input (TIME-1, TIME-9) or of `out`
//! (TIME-7), and in any value code a part of an ordinary value (EXPR-7), a value or
//! the change of a struct or a tuple put together from its parts (TYPE-5, TYPE-16,
//! EXPR-8, EXPR-9) and an `==` of nullable values (TYPE-14, OPS-2).
//!
//! Each stays a typed leaf ([`super::ValueKind::Typed`]) with its plan in
//! [`Value::part`], [`Value::member`], [`Value::make`] and [`Value::compare`], for a
//! target that reads no typed expression. A part of a local can have both of the first
//! two. Writes of parts have a statement plan (`collection`).

use super::collection::grows;
use super::{Changes, Value, Values};
use crate::endpoints::{self, Root, Selector, key_before_parent, read_path};
use crate::nodes::is_out;
use crate::types::{fields_of, fixed_list_size};
use hgl_analyser::hir::{BinaryOperator, EndpointOperation, Expr, ExprKind, LocalId, Raise};
use hgl_analyser::{LocalKind, NamedKind, TestCandidateScope, Type};
use std::cell::{Cell, RefCell};
use std::sync::Arc;

/// A part of an input, of `out` or of a local, read, queried or invalidated.
#[derive(Debug, Clone)]
pub struct Part {
    /// The input, `out`, or a local that holds an ordinary value. That is only read,
    /// but for a place that a call changes (FN-15). It can be the name of a `let` for a window
    /// that is a part of an input (ERR-14).
    pub root: LocalId,
    /// The way to the part, the outermost step first. It is empty for such a name alone.
    pub path: Vec<Step>,
    /// The operation on it, `None` where its value is read.
    pub asks: Option<EndpointOperation>,
    /// Whether `root` is a nullable, whose V the path starts in (TYPE-9). A read fails with
    /// `value.null` before it evaluates any step, where `root` holds a null (TIME-9). A
    /// question asks the child, which has no value then.
    pub nullable: bool,
}

/// One step into a composite.
#[derive(Debug, Clone)]
pub enum Step {
    /// A field of a struct or a position of a tuple, by its place in the type.
    Member(usize),
    /// An element of a list. An index below zero counts from the end (EXPR-7).
    /// An [`Element`](super::Element) in the same expression shares it.
    Position(Arc<Value>),
    /// The entry of a dictionary that has this key (END-8). The [`Part`] and the
    /// [`Member`] of one expression share it.
    Key(Arc<Value>),
    /// A property of the change of a set, a dictionary, a list or a tuple, or what a
    /// struct's change says it lost (TYPE-16c). Only a [`Member`] has one. Each field that
    /// a struct's change has is a [`Step::Member`].
    Property(Changes),
}

/// A part of an ordinary value: a field of a struct, a position of a tuple, the
/// value that a dictionary has for a key (EXPR-7) or a property of a change (TYPE-16c). An element of a list is an
/// [`Element`](super::Element).
/// A property of a capability is one too (CAP-8).
#[derive(Debug, Clone)]
pub struct Member {
    /// The value that the part is read from.
    pub of: Value,
    /// The part. A [`Step::Key`] is evaluated after `of` (EXPR-2), and one that the
    /// dictionary does not have fails the read (ERR-6).
    pub step: Step,
}

/// `left == right`, or `!=`, where one is a `T?` and the other a `T` or a `T?`: equal
/// where both are null or both hold equal values (TYPE-14, OPS-2). A comparison with a
/// written `null` is a [`TestNull`](super::ValueKind::TestNull) instead.
#[derive(Debug, Clone)]
pub struct Compare {
    /// The operand that is evaluated first (EXPR-2).
    pub left: Value,
    /// The other one.
    pub right: Value,
    /// Whether it is `==`.
    pub equal: bool,
    /// The candidates of a test that its selection saw (TST-1).
    pub tests: Option<TestCandidateScope>,
}

/// The parts of a value that is put together.
#[derive(Debug, Clone)]
pub struct Make {
    /// Each part with its place in the type, in the order of evaluation
    /// (EXPR-2).
    pub parts: Vec<(usize, Value)>,
}

/// The indexes and keys lowered for the expression at hand.
///
/// An expression can have both a [`Part`] and a [`Member`], and each holds the same
/// indexes. An index can have such an expression in it, so lowering it once for each
/// plan would double the work at each level.
#[derive(Debug, Default)]
pub(super) struct Selectors {
    /// How many expressions whose plans are being made enclose this point.
    open: Cell<usize>,
    /// Each index by its address. The expression whose plans are being made borrows it,
    /// so the address stays its own until [`close`](Self::close) forgets it.
    lowered: RefCell<Vec<(*const Expr, Arc<Value>)>>,
}

impl Selectors {
    /// Starts the plans of one expression. Gives what [`close`](Self::close) takes.
    pub(super) fn open(&self) -> usize {
        self.open.set(self.open.get() + 1);
        self.lowered.borrow().len()
    }

    /// Ends the plans of one expression, and forgets the indexes lowered for it.
    pub(super) fn close(&self, before: usize) {
        self.open.set(self.open.get() - 1);
        self.lowered.borrow_mut().truncate(before);
    }

    fn find(&self, index: &Expr) -> Option<Arc<Value>> {
        let lowered = self.lowered.borrow();
        let known = lowered.iter().find(|(at, _)| std::ptr::eq(*at, index));
        known.map(|(_, value)| Arc::clone(value))
    }

    fn keep(&self, index: &Expr, value: &Arc<Value>) {
        if self.open.get() > 0 {
            let at: *const Expr = index;
            self.lowered.borrow_mut().push((at, Arc::clone(value)));
        }
    }
}

impl Values<'_> {
    /// The value of an index or a key, lowered once for all the plans of the expression
    /// that it is in.
    pub(super) fn selector(&self, index: &Expr) -> Arc<Value> {
        let selectors = &self.calls.pending.selectors;
        selectors.find(index).unwrap_or_else(|| {
            let value = Arc::new(self.apart(index));
            selectors.keep(index, &value);
            value
        })
    }

    /// The part of an input that `whole` reads or asks. `None` for any other
    /// expression, and where an index or a key is evaluated before what it
    /// indexes (IDX-2). An entry of the dictionary that `out` is is such a part
    /// too. It alone is asked when it was last published, or a position of a list that
    /// grows (END-6).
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
            // ERR-14, TYPE-11. The window that a `let` holds, and the part that it is given.
            ExprKind::ChildEndpointOf(child) if matches!(child.ty, Type::RollingWindow { .. }) => {
                (&**child, None)
            }
            ExprKind::BoundChild(_) => (whole, None),
            _ => return None,
        };
        let path = read_path(child)?;
        let root = match path.root {
            Root::Local(root) => root,
            Root::Bound(root) if path.steps.is_empty() && self.holds_window(root) => {
                let path = Vec::new();
                let asked = asks != Some(EndpointOperation::LastModified);
                return asked.then_some(Part {
                    root,
                    path,
                    asks,
                    nullable: false,
                });
            }
            Root::Bound(_) => return None,
        };
        let read = self.reads.input(root)
            || is_out(self.locals, root)
            || (asks.is_none() && self.holds_parts(root));
        // TYPE-9. The V of a nullable endpoint has the children of that.
        let nullable = match path.steps.first()?.selector {
            // No hook gives a null on as its failure.
            Selector::Payload(Some(Raise::Return)) => return None,
            Selector::Payload(_) => true,
            _ => false,
        };
        if !read || path.steps.len() == usize::from(nullable) {
            return None;
        }
        let steps = path.steps.into_iter().skip(usize::from(nullable));
        let steps = steps.map(|step| self.step(step));
        let path: Vec<_> = steps.collect::<Option<_>>()?;
        // An entry, or a position of a list that grows, has a stamp of its own.
        let stamped = match path.as_slice() {
            [Step::Key(_)] => true,
            [Step::Position(_)] => match &self.locals[root].ty {
                Type::Nullable(held) if nullable => grows(held),
                ty => grows(ty),
            },
            _ => false,
        };
        if asks == Some(EndpointOperation::LastModified) && !stamped {
            return None;
        }
        Some(Part {
            root,
            path,
            asks,
            nullable,
        })
    }

    /// The part of an ordinary value that `whole` reads. `None` for any other
    /// expression, for a part of an endpoint, and where a key is evaluated before the
    /// dictionary (IDX-2).
    pub(super) fn member(&self, whole: &Expr) -> Option<Member> {
        let (base, selector) = match &whole.kind {
            ExprKind::Field { base, member } => (&**base, Selector::Field(*member)),
            ExprKind::Index { base, index } => (&**base, Selector::Index(index)),
            _ => return None,
        };
        // TIME-1. A part of an endpoint is read through the endpoint.
        let endpoint = match endpoints::path(whole).map(|path| path.root) {
            Some(Root::Bound(_)) => true,
            Some(Root::Local(root)) => self.reads.input(root) || is_out(self.locals, root),
            None => false,
        };
        if endpoint {
            return None;
        }
        // NATIVE-6, CAP-8. A property of a capability, by its place in the native type.
        if let Selector::Field(property) = selector
            && self.program.is_capability_type(&base.ty)
        {
            return Some(Member {
                of: self.apart(base),
                step: Step::Member(property),
            });
        }
        if let (Type::Delta(of), Selector::Field(nth)) = (&base.ty, selector) {
            return Some(Member {
                step: self.property(of, nth)?,
                of: self.apart(base),
            });
        }
        let selected = endpoints::Step {
            base,
            selector,
            at: whole.at,
        };
        let step = self.step(selected)?;
        if matches!(step, Step::Position(_)) {
            return None;
        }
        Some(Member {
            of: self.apart(base),
            step,
        })
    }

    /// TYPE-16c: the property `nth` of the change of an `of`, in the order that the type
    /// has them. A struct has one for each field, and after them what lost its value,
    /// which a field named `removed` hides (TYPE-16i). A list has its size last.
    fn property(&self, of: &Type, nth: usize) -> Option<Step> {
        let nth = match of {
            Type::Set(_) | Type::Dict { .. } | Type::Tuple(_) | Type::List { .. } => nth,
            // TYPE-16g: `value` alone.
            Type::Nullable(_) | Type::Atomic(_) => 0,
            ty if is_struct(ty) => match nth.checked_sub(fields_of(self.program, ty)?.len()) {
                None => return Some(Step::Member(nth)),
                // It has no `updated` before its `removed`.
                Some(after) => after + 1,
            },
            _ => return None,
        };
        match nth {
            0 => Some(Step::Property(Changes::Given)),
            1 => Some(Step::Property(Changes::Removed)),
            2 if matches!(of, Type::List { .. }) => Some(Step::Property(Changes::Size)),
            _ => None,
        }
    }

    /// The operands of `whole`, where it is an `==` or a `!=` that the analyser left to
    /// its symbol (TYPE-14). `None` for any other expression.
    pub(super) fn compare(&self, whole: &Expr) -> Option<Compare> {
        let ExprKind::Binary {
            operator: operator @ (BinaryOperator::Equal | BinaryOperator::NotEqual),
            left,
            right,
            test_candidates,
        } = &whole.kind
        else {
            return None;
        };
        Some(Compare {
            left: self.apart(left),
            right: self.apart(right),
            equal: *operator == BinaryOperator::Equal,
            tests: *test_candidates,
        })
    }

    /// One step of the way to a part. `None` where an index or a key is evaluated
    /// before what it indexes (IDX-2).
    pub(super) fn step(&self, step: endpoints::Step<'_>) -> Option<Step> {
        Some(match step.read()? {
            endpoints::Read::Field(member) => Step::Member(member),
            endpoints::Read::Tuple(position) => Step::Member(usize::try_from(position).ok()?),
            endpoints::Read::Position(index) if !key_before_parent(step.base, index) => {
                Step::Position(self.selector(index))
            }
            endpoints::Read::Key(key) if !key_before_parent(step.base, key) => {
                Step::Key(self.selector(key))
            }
            // TIME-9: a null on the way fails the read, which no plan says.
            endpoints::Read::Position(_)
            | endpoints::Read::Key(_)
            | endpoints::Read::Payload(_) => return None,
        })
    }

    /// ERR-14, TYPE-11. Whether `local` is the name that a `let` gives to a window, a part of
    /// an input (`let w = d[0]`).
    fn holds_window(&self, local: LocalId) -> bool {
        matches!(&self.locals[local].ty, Type::Endpoint(of)
            if matches!(**of, Type::RollingWindow { .. }))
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

    /// FN-15. The way to `place`, which a call is given to change, where that is inside a
    /// local. `None` for the whole of one, and as [`place`](Self::place) says.
    pub(super) fn place_inside(&self, place: &Expr) -> Option<Part> {
        let (root, path) = self.place(place)?;
        (!path.is_empty()).then_some(Part {
            root,
            path,
            asks: None,
            nullable: false,
        })
    }

    /// What `whole` is made of, where it is a struct, a tuple or a list with
    /// every part written, or the change of a struct or a tuple with the parts
    /// that it sets, each null where it has no update (TYPE-16c). `None` where a
    /// field takes its default, whose value has a scope of its own (TYPE-5), and for a
    /// change that names what it removes, which is a [`Moves`](super::Collection::Moves).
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
            (ExprKind::Delta { arguments }, Type::Delta(of))
                if matches!(**of, Type::Tuple(_))
                    && !arguments.iter().any(|given| given.parameter == Some(1)) =>
            {
                self.entries(crate::simple::updated_positions(arguments)?)
            }
            (ExprKind::Tuple(entries), Type::Tuple(positions))
                if entries.len() == positions.len() =>
            {
                self.entries(entries)
            }
            // EXPR-9, TYPE-11. A list arriving in a window can be unsized.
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
