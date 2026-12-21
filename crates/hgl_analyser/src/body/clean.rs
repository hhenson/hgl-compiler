//! The clean-parse lowering check (#1468, designer finding 2 on #1437).
//!
//! A tree the parser read without a fault lowers to core terms that a
//! reader can read in full. So in such a tree the builder makes
//!
//! * no `Recovered` origin: every child of every node has a reading;
//! * no `Missing` origin: every required child is written;
//! * no [`Term::Gap`], including in either GEN-14 reading;
//! * no name token that no term and no binder holds: each identifier a
//!   written origin keeps as a name is a reference's, a binder's, a
//!   member key's or the descriptor's (designer finding 6).
//!
//! [`faults`] lists each, and [`Counts`] counts the first three for the
//! stats line. The workspace's corpus test runs it over every accepted
//! program that parses cleanly.
//!
//! What a construct of the services chapter holds is left out: the
//! builder lowers each to a gap on purpose, and the analyser reports it
//! as not supported yet (`crate::services`, hgl-compiler#1994).

use std::collections::HashSet;

use hgl_source::Span;

use super::BodyStore;
use super::origin::{OriginId, TokenRole, WrittenForm};
use super::owner::{OwnerBody, OwnerId};
use super::terms::{Binder, Literal, NameKey, Role, Term, TermId};

/// What a clean parse must not lower to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum FaultKind {
    /// A `Recovered` origin: children the builder had no place for.
    Recovered,
    /// A `Missing` origin: a required child that is not written.
    Missing,
    /// A gap at a written node.
    Gap,
    /// A name token of a written origin that no term or binder holds.
    Unheld(Box<str>),
}

/// One fault: where it is and what it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fault {
    /// The owner.
    pub(crate) owner: OwnerId,
    /// The origin at fault.
    pub(crate) origin: OriginId,
    /// Its form, for a reader of the list.
    pub(crate) form: WrittenForm,
    /// Where it is written: the origin's span, or the unheld token's.
    pub(crate) span: Span,
    /// What it is.
    pub(crate) kind: FaultKind,
}

/// The counts of the stats line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Counts {
    /// `Recovered` origins.
    pub(crate) recovered: usize,
    /// `Missing` origins.
    pub(crate) missing: usize,
    /// Gaps at written nodes.
    pub(crate) gaps: usize,
}

/// Counts what [`faults`] lists, but the unheld names.
pub(crate) fn counts(store: &BodyStore) -> Counts {
    let mut counts = Counts::default();
    for body in &store.owners {
        for origin in &body.origins {
            match origin.form {
                WrittenForm::Recovered => counts.recovered += 1,
                WrittenForm::Missing => counts.missing += 1,
                _ => {}
            }
        }
        counts.gaps += gaps(body)
            .filter(|term| !in_service(store, body, body.origin(body.term_site(*term)).span))
            .count();
    }
    counts
}

/// True when `span` of `body`'s file lies in a construct of the services
/// chapter (`FileHeader::services`).
fn in_service(store: &BodyStore, body: &OwnerBody, span: Span) -> bool {
    store.files[body.key.file as usize]
        .services
        .iter()
        .any(|construct| construct.span.start <= span.start && span.end <= construct.span.end)
}

/// Every fault of `store`, owner by owner, in origin order.
pub(crate) fn faults(store: &BodyStore) -> Vec<Fault> {
    let mut out = Vec::new();
    for (index, body) in store.owners.iter().enumerate() {
        let owner = OwnerId(index as u32);
        let mut found: Vec<Fault> = Vec::new();
        let fault = |origin: OriginId, span: Span, kind: FaultKind| Fault {
            owner,
            origin,
            form: body.origin(origin).form,
            span,
            kind,
        };
        for (at, origin) in body.origins.iter().enumerate() {
            let at = OriginId(at as u32);
            match origin.form {
                WrittenForm::Recovered => found.push(fault(at, origin.span, FaultKind::Recovered)),
                WrittenForm::Missing => found.push(fault(at, origin.span, FaultKind::Missing)),
                _ => {}
            }
        }
        for term in gaps(body) {
            let at = body.term_site(term);
            found.push(fault(at, body.origin(at).span, FaultKind::Gap));
        }
        let held = Held::of(body);
        for (at, origin) in body.origins.iter().enumerate() {
            if !origin.written {
                continue;
            }
            let at = OriginId(at as u32);
            for (role, token) in &origin.tokens {
                if *role == TokenRole::Name && !held.holds(at, token.span, &token.text) {
                    found.push(fault(at, token.span, FaultKind::Unheld(token.text.clone())));
                }
            }
        }
        found.retain(|fault| !in_service(store, body, fault.span));
        found.sort_by_key(|fault| (fault.origin, fault.span.start));
        out.extend(found);
    }
    out
}

/// The gaps of `body` at a written node: an `Error` node's, or a node's
/// the builder has no reading for. A `Missing` or `Recovered` gap is
/// counted by its origin.
fn gaps(body: &OwnerBody) -> impl Iterator<Item = TermId> + '_ {
    body.terms
        .iter()
        .enumerate()
        .filter(|(_, term)| matches!(term, Term::Gap { .. }))
        .map(|(index, _)| TermId(index as u32))
        .filter(|term| body.origin(body.term_site(*term)).written)
}

/// The name tokens an owner's terms, binders and descriptor hold.
#[derive(Default)]
struct Held {
    /// The bytes of each token a reference, a binder, a label or the
    /// descriptor holds as written.
    spans: HashSet<Span>,
    /// A word a term holds by its text at an origin: a member key, a
    /// builtin name, a category word.
    words: HashSet<(OriginId, Box<str>)>,
}

impl Held {
    fn of(body: &OwnerBody) -> Held {
        let mut held = Held::default();
        let declaration = &body.declaration;
        held.spans
            .extend(declaration.name.iter().map(|name| name.span));
        held.spans
            .extend(declaration.modifiers.iter().map(|word| word.span));
        held.spans
            .extend(declaration.export.iter().map(|word| word.span));
        held.spans
            .extend(declaration.timeout.iter().map(|word| word.span));
        for binder in declaration
            .generics
            .iter()
            .chain(&declaration.configuration)
            .chain(&declaration.parameters)
            .chain(&declaration.members)
        {
            held.binder(binder);
        }
        for (index, term) in body.terms.iter().enumerate() {
            let at = body.term_sites[index];
            match term {
                Term::Ref(NameKey::Lexical(path)) => {
                    held.spans.extend(path.iter().map(|token| token.span));
                }
                Term::Ref(NameKey::Builtin(word)) => {
                    held.words.insert((at, word.clone()));
                }
                Term::Atom(Literal::Member(word)) => {
                    held.words.insert((at, word.clone()));
                }
                Term::Atom(Literal::Category(words)) => {
                    for word in words.split(' ') {
                        held.words.insert((at, word.into()));
                    }
                }
                Term::Apply { inputs, .. } => {
                    for input in inputs {
                        match &input.role {
                            Role::Labelled(label)
                            | Role::Configuration(label)
                            | Role::Param(Some(label), _) => {
                                held.spans.insert(label.span);
                            }
                            _ => {}
                        }
                    }
                }
                Term::Bind { binder, .. } => held.binder(binder),
                Term::Lambda { params, .. } => {
                    for param in params {
                        held.binder(param);
                    }
                }
                Term::Iterate { binders, .. } => {
                    for binder in binders {
                        held.binder(binder);
                    }
                }
                _ => {}
            }
        }
        held
    }

    fn binder(&mut self, binder: &Binder) {
        self.spans.extend(binder.name.iter().map(|name| name.span));
        self.spans
            .extend(binder.modifiers.iter().map(|word| word.span));
    }

    fn holds(&self, at: OriginId, span: Span, text: &str) -> bool {
        self.spans.contains(&span) || self.words.contains(&(at, text.into()))
    }
}
