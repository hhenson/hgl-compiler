//! Reading an owner's terms by their core edges, for the passes that ask
//! which constructs a body holds and where they stand (slice 3, #1439).
//!
//! The phase passes ask "does this body hold a `state`?", "is this
//! `yield` inside an anonymous function?", "which statements stand in
//! the body itself?". [`reached`] follows every edge from a set of roots
//! ([`super::Term::uses`]), each term once, and says whether a
//! [`super::Term::Lambda`] holds it. [`written`] gives the written
//! origins those terms were made at, each once, in the order their nodes
//! were written, which is the order the passes report in.
//!
//! A node the parser recovered stands under a `Recovered` gap that holds
//! the node's own use first and then the children its grammar had no
//! place for ([`own`] and [`extras`]).

use std::collections::{HashMap, HashSet};

use super::origin::{OriginId, WrittenForm};
use super::owner::OwnerBody;
use super::terms::{Term, TermId, Use};

/// A term reached from the roots of a walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Reached {
    /// The term.
    pub(crate) term: TermId,
    /// True when a function expression (FN-14) holds it: it is reached
    /// through a lambda's parameters, result or body.
    pub(crate) in_lambda: bool,
}

/// Every term reachable from `roots`, each once: the first time it is
/// met, depth first, in the order of each term's edges.
pub(crate) fn reached(body: &OwnerBody, roots: impl IntoIterator<Item = Use>) -> Vec<Reached> {
    reached_short_of(body, roots, |_| false)
}

/// [`reached`], short of every term below a root made at a written form
/// `stop` names: that term and all it reaches only through it are left
/// out, and the walk goes on with the term's next sibling.
fn reached_short_of(
    body: &OwnerBody,
    roots: impl IntoIterator<Item = Use>,
    stop: impl Fn(WrittenForm) -> bool,
) -> Vec<Reached> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    // The stack holds what is left to visit, last first, so the roots
    // and each term's edges are pushed in reverse.
    // Each entry: the use, whether a lambda holds it, whether it is a root.
    let mut stack: Vec<(Use, bool, bool)> =
        roots.into_iter().map(|root| (root, false, true)).collect();
    stack.reverse();
    while let Some((used, in_lambda, at_root)) = stack.pop() {
        if !seen.insert(used.term) {
            continue;
        }
        if !at_root && stop(body.origin(body.term_site(used.term)).form) {
            continue;
        }
        out.push(Reached {
            term: used.term,
            in_lambda,
        });
        let term = body.term(used.term);
        let inner = in_lambda || matches!(term, Term::Lambda { .. });
        stack.extend(
            term.uses()
                .into_iter()
                .rev()
                .map(|child| (child, inner, false)),
        );
    }
    out
}

/// A written node a walk reached: the origin a term was made at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Written {
    /// The node's origin.
    pub(crate) site: OriginId,
    /// The first term reached that was made there: the node's own term,
    /// which holds any term generated at it.
    pub(crate) term: TermId,
    /// True when a function expression (FN-14) holds it.
    pub(crate) in_lambda: bool,
}

/// The written nodes whose terms are reachable from `roots`, each once,
/// in the order they were written. A synthetic origin (a missing child,
/// a recovered wrapper) is left out: it is no written node.
pub(crate) fn written(body: &OwnerBody, roots: impl IntoIterator<Item = Use>) -> Vec<Written> {
    written_short_of(body, roots, |_| false)
}

/// [`written`], short of every term below a root made at a written form
/// `stop` names, and of what it alone reaches ([`reached_short_of`]).
/// A named function the parser recovered inside another owner's body
/// (TST-1) stays in that owner; a walk of the owner's own body stops at
/// it.
pub(crate) fn written_short_of(
    body: &OwnerBody,
    roots: impl IntoIterator<Item = Use>,
    stop: impl Fn(WrittenForm) -> bool,
) -> Vec<Written> {
    let mut seen = HashSet::new();
    let mut out: Vec<Written> = reached_short_of(body, roots, stop)
        .into_iter()
        .filter_map(|reached| {
            let site = body.term_site(reached.term);
            (body.origin(site).written && seen.insert(site)).then_some(Written {
                site,
                term: reached.term,
                in_lambda: reached.in_lambda,
            })
        })
        .collect();
    out.sort_by_key(|written| body.origin(written.site).source_order);
    out
}

/// Every root of `body`, in slot order.
pub(crate) fn roots(body: &OwnerBody) -> impl Iterator<Item = Use> + '_ {
    body.roots.iter().map(|(_, root)| *root)
}

/// The use of a node itself where `used` is the `Recovered` gap around
/// it: the gap's first surviving child. Any other use is returned as it
/// is.
pub(crate) fn own(body: &OwnerBody, used: Use) -> Use {
    let origin = body.origin(used.at);
    match body.term(used.term) {
        Term::Gap { surviving }
            if origin.form == WrittenForm::Recovered && origin.wrapped.is_some() =>
        {
            surviving.first().copied().unwrap_or(used)
        }
        _ => used,
    }
}

/// The children the parser left a recovered node with beyond its
/// grammar, by the origin of the node's own use: the surviving children
/// of each `Recovered` gap after the first.
pub(crate) fn extras(body: &OwnerBody) -> HashMap<OriginId, &[Use]> {
    body.terms
        .iter()
        .enumerate()
        .filter_map(|(index, term)| {
            let Term::Gap { surviving } = term else {
                return None;
            };
            let origin = body.origin(body.term_site(TermId(index as u32)));
            let main = origin
                .wrapped
                .filter(|_| origin.form == WrittenForm::Recovered)?;
            Some((main, surviving.get(1..).unwrap_or(&[])))
        })
        .collect()
}
