//! Capabilities, what a node injects beside `out` (TIME-8): which local
//! is one and where it would be retained, including as a capture by an
//! anonymous function. Part of the typing pass
//! ([`super`]).

use super::SourceUse;
use crate::body::{
    Slot, Term,
    terms::{Aggregate, Head, Operand, Policy, Predicate, Primitive},
    walk::Edge,
};
use hgl_diagnostics::Category;

use super::Typer;
use crate::hir::{Expr, ExprKind, LocalId};
use crate::program::{DeclarationKind, LocalKind};
use crate::{codes, error};

impl<'a> Typer<'a> {
    /// True when `local` is a capability (TIME-8): one the node
    /// injects, other than `out`, which is its result; a parameter of a
    /// capability's type; or a local one of those has been bound to.
    pub(super) fn is_capability(&self, local: LocalId) -> bool {
        self.capability(local).is_some()
    }

    /// The capability `local` is: itself, when the node injects it or it
    /// is a parameter of a capability's type; and for a local one of
    /// those has been bound to, that one.
    pub(super) fn capability(&self, local: LocalId) -> Option<LocalId> {
        if let Some(capability) = self.flow.aliases.get(&local) {
            return Some(*capability);
        }
        let own = (matches!(self.flow.locals[local].kind, LocalKind::Inject(_))
            && Some(local) != self.flow.out)
            || self
                .env
                .program
                .is_capability_type(&self.flow.locals[local].ty);
        own.then_some(local)
    }

    /// The capability the value of `value` is: of a read of one, that
    /// one; of a block or an `if`, the one its value is.
    pub(super) fn capability_of(&self, value: &Expr) -> Option<LocalId> {
        match &value.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) => self.capability(*local),
            // The value of a block, or of a branch of an `if`.
            kind => kind
                .branch_values()?
                .into_iter()
                .find_map(|value| self.capability_of(value)),
        }
    }

    /// TIME-8 forbids capturing a capability through a `let` or a
    /// parameter as well as by its injected name. Look throughout the
    /// body, even where the typing pass cannot yet read an expression.
    pub(super) fn check_capability_captures(
        &mut self,
        function: &SourceUse,
    ) -> Vec<(SourceUse, LocalId)> {
        let mut keyed = Vec::new();
        for name in function.operations().filter(SourceUse::is_name) {
            let Some(local) = self.source_local(&name) else {
                continue;
            };
            // A capture of the enclosing anonymous function has already
            // been checked. The resolver reports injected names (FN-14).
            if self.is_capture(local)
                || matches!(self.flow.locals[local].kind, LocalKind::Inject(_))
                || !self.is_capability(local)
            {
                continue;
            }
            if name.keyed_field() {
                keyed.push((name, local));
            } else {
                self.report_capability_capture(&name, local);
            }
        }
        keyed
    }

    /// A field label does not read the name which happens to be in scope.
    /// Prefer the committed lookup from the anonymous body. An open pack
    /// or guarded branch can leave its entries unread. In that case an
    /// call or typed block can still supply a fixed schema, independent of the
    /// pack. Keep only the key classification from that tentative lookup.
    pub(super) fn check_keyed_captures(&mut self, keyed: Vec<(SourceUse, LocalId)>, start: usize) {
        for (name, local) in keyed {
            let literal = name.parent().and_then(|pair| pair.parent()).unwrap();
            let at = literal.at();
            let role = |typer: &Self| {
                let mut roles = typer.results.capture_key_reads.as_deref()?[start..]
                    .iter()
                    .filter_map(|(read, field)| (*read == at).then_some(*field));
                let first = roles.next()?;
                Some(first && roles.all(|field| field))
            };
            let field = role(self).or_else(|| {
                let contexts: Vec<_> =
                    std::iter::successors(Some(literal.clone()), SourceUse::parent)
                        .take_while(|p| {
                            !p.lambda()
                                && !p.pack_comprehension()
                                && !p
                                    .guard()
                                    .is_some_and(|g| g.predicate() == Some(Predicate::Membership))
                        })
                        .filter(|p| {
                            p.block()
                                || matches!(
                                    p.construction().term(),
                                    Term::Apply {
                                        head: Head::Callable(_),
                                        ..
                                    }
                                )
                        })
                        .collect();
                contexts.iter().rev().find_map(|context| {
                    let mark = self.mark();
                    self.expression(context, None);
                    let field = role(self);
                    self.take_back(mark, false);
                    field
                })
            });
            if field != Some(true) {
                self.report_capability_capture(&name, local);
            }
        }
    }

    fn report_capability_capture(&mut self, name: &SourceUse, local: LocalId) {
        self.results.diagnostics.emit(
            error(
                Category::Injectable,
                codes::CAPABILITY_AS_VALUE,
                name.at(),
                format!(
                    "`{}` is a capability, and is not retained: this is a capture of an \
                         anonymous function",
                    self.flow.locals[local].name
                ),
                "TIME-8",
            )
            .with_note("give the function what it needs of the capability as an argument"),
        );
    }

    /// How the capability named at `node` is retained where it stands,
    /// in a few words for the message; `None` where it is used and not
    /// retained.
    ///
    /// TIME-8: "it is not the value of a `state` or a `cache`, an entry
    /// of a tuple, list, set, dictionary, or struct, what a function
    /// returns, what a node publishes, or a capture of an anonymous
    /// function (FN-14). Binding one to a `let` and giving one to a
    /// parameter of its type are uses." A capture is the resolver's to
    /// report (`name.captured`).
    pub(super) fn retained(&self, node: &SourceUse) -> Option<&'static str> {
        // Where the capability goes: out through what only passes its
        // value on, to the place that takes it.
        let mut used = node.clone();
        let (parent, edge) = loop {
            let Some((parent, edge)) = used.parent_edge() else {
                return (used.block() && used.body().root(Slot::Body)?.term == used.outer_term())
                    .then(|| self.result_type())
                    .flatten()
                    .map(|_| "what is returned");
            };
            match parent.term() {
                Term::Region { .. } if edge == Edge::Tail && parent.block() => used = parent,
                // CTRL-9: the condition supplies no value to the enclosing if.
                Term::Select { .. }
                    if matches!(edge, Edge::ArmBody(_))
                        && parent.conditional()
                        && (used.block() || used.conditional()) =>
                {
                    used = parent
                }
                // TIME-8: a compound store's synthetic arithmetic shares its site.
                Term::Apply {
                    head: Head::Identity(_),
                    ..
                } if parent.parent().is_some_and(|p| {
                    p.site() == parent.site()
                        && matches!(
                            p.term(),
                            Term::Apply {
                                head: Head::Primitive(Primitive::Store),
                                ..
                            }
                        )
                }) =>
                {
                    used = parent
                }
                _ => break (parent, edge),
            }
        };
        match parent.term() {
            Term::Lambda { .. } if used.block() => self.result_type().map(|_| "what is returned"),
            Term::Region { .. } if edge == Edge::Tail && !parent.block() => {
                self.result_type().map(|_| "what is returned")
            }
            Term::Bind { binder } if binder.policy == Policy::State => {
                Some("the value of a `state`")
            }
            Term::Bind { binder } if binder.policy == Policy::Cache => {
                Some("the value of a `cache`")
            }
            _ if parent.view().pair() => Some("an entry of a dictionary"),
            _ if parent.view().aggregate() == Some(Aggregate::Product) => {
                Some("an entry of a tuple")
            }
            _ if parent.sequence() => Some("an entry of a list or a set"),
            _ if parent.view().aggregate() == Some(Aggregate::Braces) && !parent.view().keyed() => {
                Some("an entry of a set")
            }
            Term::Leave { .. } => Some("what is returned"),
            // `yield time: value`: the value is what the source
            // publishes.
            Term::Apply {
                head: Head::Primitive(Primitive::Yield),
                ..
            } => parent
                .operand(Operand::Value)
                .is_some_and(|value| {
                    value.used.term == used.outer_term() && parent.operand(Operand::Time).is_some()
                })
                .then_some("what the node publishes"),
            // `out = clock` publishes it; `kept = clock`, of a `state`
            // or a `cache`, keeps it.
            Term::Apply {
                head: Head::Primitive(Primitive::Store),
                ..
            } => {
                let place = parent.operand(Operand::Place)?;
                if place.used.term == used.outer_term() {
                    return None;
                }
                // `holder.clock = clock`, `kept[0] = clock`: the place
                // is a field or an element, which keeps it.
                if place.direct() && place.projection() {
                    return Some("a field or an element of a value");
                }
                let target = place
                    .is_name()
                    .then(|| self.source_local(&place))
                    .flatten()?;
                if Some(target) == self.flow.out {
                    return Some("what the node publishes");
                }
                match self.flow.locals[target].kind {
                    LocalKind::State => Some("the value of a `state`"),
                    LocalKind::Cache => Some("the value of a `cache`"),
                    _ => None,
                }
            }
            // An argument: of a struct's construction, an entry of the
            // struct; of any other call, a use.
            Term::Apply {
                head: Head::Callable(_),
                ..
            } => {
                let term = used.outer_term();
                if !parent
                    .view()
                    .arguments()
                    .any(|(_, arg)| arg.used.term == term)
                {
                    return None;
                }
                // What is called: `Name(...)`, or with generic
                // arguments written `Name<T>(...)`, which is a struct's
                // construction only where the name is a struct's.
                let callee = match parent.callee() {
                    Some(name) if name.is_name() => name,
                    Some(_) => return None,
                    None => parent,
                };
                let constructs =
                    self.named_declarations(&callee)
                        .is_some_and(|(module, declarations)| {
                            declarations.iter().any(|&declaration| {
                                self.env.program.modules[module].declarations[declaration].kind
                                    == DeclarationKind::Struct
                            })
                        });
                constructs.then_some("an entry of a struct")
            }
            _ => None,
        }
    }
}
impl SourceUse {
    /// TIME-8: only the key in a named aggregate can be a field label.
    pub(super) fn keyed_field(&self) -> bool {
        self.field_name().is_some()
            && self.parent().is_some_and(|pair| {
                pair.view().pair()
                    && pair.operand(Operand::Key).as_ref() == Some(self)
                    && pair.parent().is_some_and(|p| p.view().keyed())
            })
    }
}
