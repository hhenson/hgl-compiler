//! The builder's checks against the parser's trees (slice 1's exit
//! check).
//!
//! Debug builds verify each bundled input once and every other input
//! on each build. Checks between files always see the complete store:
//!
//! * every rowan node of each input file has exactly one written origin,
//!   of its form and span, whose `written_node_count` is its
//!   `descendants().count()`;
//! * every owner's site index answers as `Typer::node_at` does, for every
//!   node span, every token span, the empty span at every token boundary,
//!   a span past the owner, and a location in another file: the outermost
//!   node of an equal span, and no answer for a miss. A literal
//!   `descendants().find` scan, `node_at`'s own code, checks every answer
//!   of a small owner and a sample of a large one;
//! * every site the index gives is of the same file and span;
//! * every written use is at its origin, a wrapper or a recovery gap, and
//!   names the term made there;
//! * each owner node opens exactly one owner, no two owners have one
//!   key, and every term is reached from its owner's roots;
//! * each input edge stands at its value's origin or around it, a function
//!   type's result at its `->` annotation where one is written, and the
//!   operands of `!`, `&&` and `||` have their own places and modes.
//!
//! A difference panics. With `HGL_BODY_TREE_STATS` set to a file, each
//! run appends one line of counts to it, for the acceptance evidence,
//! the `Recovered` and `Missing` origins and the gaps of the clean-parse
//! check (`clean`) included.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::io::Write;

use hgl_diagnostics::Location;
use hgl_parser::HasSpan;
use hgl_source::{FileId, Span};

use super::BodyStore;
use super::build::{form_of, is_owner_node};
use super::origin::{OriginId, WrittenForm};
use super::owner::OwnerId;
use super::terms::{
    Head, Operand, Predicate, Primitive, ReadMode, Role, Term, TermId, TypeConstructor, Use,
};
use crate::ParsedFile;
use rowan::WalkEvent;

/// The counts of one verification.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    /// Files checked.
    pub(crate) files: usize,
    /// Owners checked.
    pub(crate) owners: usize,
    /// Rowan nodes, each with its one written origin.
    pub(crate) nodes: usize,
    /// Synthetic origins for missing or recovered syntax.
    pub(crate) synthetic: usize,
    /// Core terms.
    pub(crate) terms: usize,
    /// Site lookups compared with the preorder answer.
    pub(crate) lookups: usize,
    /// Of those, lookups that found a node.
    pub(crate) hits: usize,
    /// Of those, lookups where an equal-span wrapper was outermost.
    pub(crate) equal_spans: usize,
    /// Lookups also compared with `node_at`'s literal scan.
    pub(crate) literal: usize,
    /// Written origins that record a use.
    pub(crate) uses: usize,
    /// `Recovered` origins (#1468): none for a clean parse.
    pub(crate) recovered: usize,
    /// `Missing` origins: none for a clean parse.
    pub(crate) missing: usize,
    /// Gaps at written nodes (an `Error` node, or one with no reading):
    /// none for a clean parse.
    pub(crate) gaps: usize,
}

/// Above this many nodes, an owner's literal scans are sampled.
const LITERAL_ALL: usize = 256;
/// How many literal scans a large owner gets.
const LITERAL_SAMPLE: usize = 64;

/// Checks `store` against `files`' trees. Panics on a difference.
pub(super) fn verify(store: &BodyStore, files: &[impl Borrow<ParsedFile>]) -> Stats {
    let mut stats = Stats {
        files: files.len(),
        owners: store.owners.len(),
        ..Stats::default()
    };
    assert_eq!(store.files.len(), files.len(), "one header per file");

    let mut first = 0;
    for (file, parsed) in files.iter().enumerate() {
        let parsed = parsed.borrow();
        let check = || verify_file(store, file, parsed, first);
        // OnceLock publishes counts only after every local assertion passed.
        let local = match parsed.verification() {
            Some(slot) => *slot.get_or_init(check),
            None => check(),
        };
        let end = first + local.owners;
        let elsewhere = store
            .files
            .iter()
            .map(|header| header.file)
            .find(|other| *other != parsed.file);
        for (offset, body) in store.owners[first..end].iter().enumerate() {
            assert_eq!(body.key.file as usize, file);
            let root = body.sites.at(Location::new(parsed.file, body.span()));
            assert_eq!(root.map(|site| site.owner.index()), Some(first + offset));
            // Check cross-file misses even when local checks were reused.
            if let Some(other) = elsewhere {
                assert_eq!(body.sites.at(Location::new(other, body.span())), None);
                stats.lookups += 1;
            }
        }
        first = end;
        stats.nodes += local.nodes;
        stats.synthetic += local.synthetic;
        stats.terms += local.terms;
        stats.lookups += local.lookups;
        stats.hits += local.hits;
        stats.equal_spans += local.equal_spans;
        stats.literal += local.literal;
        stats.uses += local.uses;
    }
    assert_eq!(first, store.owners.len(), "one body per owner");
    let mut keys = HashSet::new();
    for (index, body) in store.owners.iter().enumerate() {
        assert!(
            keys.insert(body.key),
            "owner {index}: no other owner has the key {:?}",
            body.key
        );
    }

    let counts = super::clean::counts(store);
    stats.recovered = counts.recovered;
    stats.missing = counts.missing;
    stats.gaps = counts.gaps;
    if let Ok(path) = std::env::var("HGL_BODY_TREE_STATS")
        && let Ok(mut out) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
    {
        let _ = writeln!(
            out,
            "files={} owners={} nodes={} synthetic={} terms={} lookups={} hits={} equal_spans={} literal={} recovered={} missing={} gaps={}",
            stats.files,
            stats.owners,
            stats.nodes,
            stats.synthetic,
            stats.terms,
            stats.lookups,
            stats.hits,
            stats.equal_spans,
            stats.literal,
            stats.recovered,
            stats.missing,
            stats.gaps
        );
    }
    stats
}

/// Walk one file independently in preorder, counting each owner's written
/// origins. Only offsets relative to this file survive in the cached counts.
fn verify_file(store: &BodyStore, file: usize, parsed: &ParsedFile, first: usize) -> Stats {
    let mut stats = Stats::default();
    let mut counts = Vec::new();
    let mut next_owner = first;
    let mut header = store.files[file].origins.iter();
    let fence = parsed
        .examples
        .first()
        .and_then(|example| example.test.parent());
    for tree in std::iter::once(parsed.root.clone()).chain(fence) {
        let mut owners = Vec::new();
        let mut order = 0;
        for event in tree.preorder() {
            let node = match event {
                WalkEvent::Enter(node) => node,
                WalkEvent::Leave(node) => {
                    if is_owner_node(&node) {
                        owners.pop().expect("an open owner");
                    }
                    continue;
                }
            };
            if is_owner_node(&node) {
                sites(
                    store,
                    OwnerId(next_owner as u32),
                    parsed.file,
                    &node,
                    &mut stats,
                );
                assert_eq!(store.owners[next_owner].key.file as usize, file);
                owners.push(next_owner);
                counts.push(0);
                next_owner += 1;
            }
            let origin = if let Some(&owner) = owners.last() {
                let index = counts[owner - first];
                counts[owner - first] += 1;
                &store.owners[owner].origins[index]
            } else {
                header.next().expect("a header origin")
            };
            assert!(origin.written, "{node:?}: written origins first");
            assert_eq!(origin.source_order, order);
            assert_eq!(origin.span, node.span());
            assert_eq!(origin.form, form_of(&node));
            assert_eq!(
                origin.written_node_count as usize,
                node.descendants().count()
            );
            order += 1;
            stats.nodes += 1;
        }
    }
    assert!(header.next().is_none(), "one origin per header node");

    stats.owners = counts.len();
    for (index, written) in (first..next_owner).zip(counts) {
        let body = &store.owners[index];
        reached(body, index);
        edges(body, index);
        assert_eq!(body.primary, written);
        let mut alternate = HashSet::new();
        for (term, order) in &body.comparisons {
            let slot = body.origin(body.term_site(*term)).span;
            let ids: Vec<_> = order.ids().collect();
            let (mut at, mut roots) = (0, Vec::new());
            while at < ids.len() {
                let root = body.origin(ids[at]);
                assert!(root.written_node_count > 0);
                roots.push(root.span);
                at += root.written_node_count as usize;
            }
            assert_eq!(at, ids.len());
            assert_eq!(roots.len(), order.separators.len() + 1);
            assert_eq!(roots[0].start, slot.start);
            assert_eq!(roots[roots.len() - 1].end, slot.end);
            for at in order.ids() {
                assert!(body.origin(at).written);
                alternate.insert(at);
            }
        }
        for (index, origin) in body.origins.iter().enumerate().skip(written) {
            if origin.written {
                assert!(alternate.contains(&OriginId(index as u32)));
                stats.nodes += 1;
            } else {
                stats.synthetic += 1;
            }
        }
        stats.terms += body.terms.len();
    }
    stats
}

/// The site index of `owner` against the preorder answer and `node_at`'s
/// literal scan. Compare preorder positions to distinguish equal spans.
fn sites(
    store: &BodyStore,
    owner: OwnerId,
    file: FileId,
    root: &hgl_parser::SyntaxNode,
    stats: &mut Stats,
) {
    let body = &store.owners[owner.index()];
    let start = body.origin(body.at).source_order;
    // `descendants().find` answers with the first node in preorder of a
    // span: the outermost.
    let mut first: HashMap<Span, u32> = HashMap::new();
    for (offset, node) in root.descendants().enumerate() {
        if let std::collections::hash_map::Entry::Vacant(entry) = first.entry(node.span()) {
            entry.insert(start + offset as u32);
        } else {
            stats.equal_spans += 1;
        }
    }
    let mut queries: Vec<_> = first.keys().copied().collect();
    // Every span the index holds, a nested owner's included.
    queries.extend(body.sites.entries().map(|(span, ..)| span));
    for token in root
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
    {
        let span = token.span();
        queries.push(span);
        queries.push(Span::empty(span.start));
        queries.push(Span::empty(span.end));
    }
    queries.extend(past(root.span()));
    queries.sort();
    queries.dedup();
    let literal_every = if first.len() <= LITERAL_ALL {
        1
    } else {
        (queries.len() / LITERAL_SAMPLE).max(1)
    };
    for (index, span) in queries.iter().enumerate() {
        let at = Location::new(file, *span);
        let site = body.sites.at(at);
        if let Some(site) = site {
            // Preorder positions start again in each tree, so they do not
            // tell two files, or a file and its examples, apart.
            assert_eq!(
                store.owner(site.owner).key.file,
                body.key.file,
                "owner {}: site at {span:?} is of another file",
                owner.0
            );
            assert_eq!(
                store.origin(site).span,
                *span,
                "owner {}: site at {span:?} is elsewhere",
                owner.0
            );
        }
        let found = site.map(|site| store.origin(site).source_order);
        let expected = first.get(span).cloned();
        assert_eq!(found, expected, "owner {}: site at {span:?}", owner.0);
        if index % literal_every == 0 {
            // `Typer::node_at`'s own code.
            let literal = root
                .descendants()
                .position(|node| node.span() == *span)
                .map(|offset| start + offset as u32);
            assert_eq!(found, literal, "owner {}: node_at at {span:?}", owner.0);
            stats.literal += 1;
        }
        stats.lookups += 1;
        stats.hits += usize::from(found.is_some());
    }
    let mut made_at = vec![false; body.origins.len()];
    for site in &body.term_sites {
        made_at[site.index()] = true;
    }
    // Check written uses directly, including wrappers and recovery.
    for (index, origin) in body
        .origins
        .iter()
        .enumerate()
        .filter(|(_, origin)| origin.written)
    {
        let id = OriginId(index as u32);
        let Some(used) = body.use_at(id) else {
            // A node a term was made at lowered to a use, but the owner's
            // own node and a clause that makes several terms (`for f
            // without key`).
            assert!(
                !made_at[index]
                    || index == body.at.index()
                    || origin.form == super::origin::WrittenForm::PackFor,
                "owner {}: origin {index} made a term and records no use",
                owner.0
            );
            continue;
        };
        stats.uses += 1;
        assert!(
            used.term.index() < body.terms.len(),
            "owner {}: use of origin {index}",
            owner.0
        );
        let at = body.origin(used.at);
        let recovered = at.form == super::origin::WrittenForm::Recovered && at.span == origin.span;
        assert!(
            used.at == id || origin.wrapped == Some(used.at) || recovered,
            "owner {}: origin {index} lowered to a use at {:?}",
            owner.0,
            at.form
        );
        // A group makes no term: it has the one of what it holds. A name that
        // two readings share is made at one of them (GEN-14).
        let mut made = used.at;
        while !made_at[made.index()]
            && let Some(inner) = body.origin(made).wrapped
        {
            made = inner;
        }
        if made_at[made.index()] {
            assert_eq!(
                body.term_site(used.term),
                made,
                "owner {}: origin {index} uses a term made elsewhere",
                owner.0
            );
        }
    }
}

/// A span one byte past `span`, which no node has: `None` where a file can
/// be no longer.
fn past(span: Span) -> Option<Span> {
    Some(Span::new(span.start, span.end.checked_add(1)?))
}

/// Whether the function type written at `site` has its own `-> T`. `None`
/// where the comparison reading of a choice wrote it (GEN-14): the origins
/// of that reading are not in one row.
fn writes_a_result(body: &super::OwnerBody, site: OriginId) -> Option<bool> {
    let own = site.index();
    if own >= body.primary {
        return None;
    }
    // The children of a node follow it, each before what it holds.
    let end = own + body.origin(site).written_node_count as usize;
    let mut child = own + 1;
    while child < end {
        let origin = &body.origins[child];
        if origin.form == WrittenForm::ReturnType {
            return Some(true);
        }
        child += origin.written_node_count as usize;
    }
    Some(false)
}

/// Every term of an owner is reached from its roots, and every use names
/// a term and an origin of the owner.
fn reached(body: &super::OwnerBody, index: usize) {
    let mut reached = vec![false; body.terms.len()];
    let mut stack: Vec<Use> = body.roots.iter().map(|(_, root)| *root).collect();
    for binder in body
        .declaration
        .generics
        .iter()
        .chain(&body.declaration.configuration)
        .chain(&body.declaration.parameters)
        .chain(&body.declaration.members)
    {
        stack.extend(binder.annotation);
        stack.extend(binder.default);
    }
    while let Some(used) = stack.pop() {
        assert!(
            used.at.index() < body.origins.len(),
            "owner {index}: use of origin {}",
            used.at.0
        );
        let TermId(term) = used.term;
        let term = term as usize;
        assert!(term < body.terms.len(), "owner {index}: use of term {term}");
        if std::mem::replace(&mut reached[term], true) {
            continue;
        }
        stack.extend(body.terms[term].uses());
    }
    if let Some(lost) = reached.iter().position(|reached| !reached) {
        panic!("owner {index}: term n{lost} is reached from no root");
    }
}

/// Where each input edge of an owner stands, and the places and modes of
/// the logical predicates' operands (GEN-15).
fn edges(body: &super::OwnerBody, index: usize) {
    for (term, site) in body.terms.iter().zip(&body.term_sites) {
        let Term::Apply { head, inputs } = term else {
            continue;
        };
        for input in inputs {
            assert!(
                input.at.index() < body.origins.len(),
                "owner {index}: edge at origin {}",
                input.at.0
            );
            let (edge, value) = (body.origin(input.at), body.origin(input.value.at));
            assert!(
                edge.span.start <= value.span.start && value.span.end <= edge.span.end,
                "owner {index}: edge at {:?} does not hold its value at {:?}",
                edge.span,
                value.span
            );
        }
        let Head::Primitive(primitive) = head else {
            continue;
        };
        match primitive {
            Primitive::Type(TypeConstructor::Function(_)) => {
                let results = inputs
                    .iter()
                    .filter(|input| input.role == Role::Operand(Operand::Result))
                    .count();
                if let Some(written) = writes_a_result(body, *site) {
                    assert_eq!(
                        results,
                        usize::from(written),
                        "owner {index}: a function type has the result it writes"
                    );
                }
                for input in inputs
                    .iter()
                    .filter(|input| input.role == Role::Operand(Operand::Result))
                {
                    assert_eq!(
                        body.origin(input.at).form,
                        WrittenForm::ReturnType,
                        "owner {index}: a function type's result edge is at its annotation"
                    );
                }
            }
            Primitive::Predicate(predicate @ (Predicate::And | Predicate::Or | Predicate::Not)) => {
                let places: Vec<(&Role, bool)> = inputs
                    .iter()
                    .map(|input| (&input.role, input.mode == ReadMode::Conditional))
                    .collect();
                let expected: &[(&Role, bool)] = if *predicate == Predicate::Not {
                    &[(&Role::Operand(Operand::Sole), false)]
                } else {
                    &[
                        (&Role::Operand(Operand::Left), false),
                        (&Role::Operand(Operand::Right), true),
                    ]
                };
                assert_eq!(places, expected, "owner {index}: operands of {predicate:?}");
                // Both are read, as a value or as a type, where they stand.
                assert!(
                    inputs.iter().all(|input| matches!(
                        input.mode,
                        ReadMode::Value | ReadMode::Type | ReadMode::Conditional
                    )),
                    "owner {index}: read modes of {predicate:?}"
                );
            }
            _ => {}
        }
    }
}

/// The longest file ends at the last position there is.
#[test]
fn the_miss_past_an_owner_ends_within_a_position() {
    let end = u32::MAX;
    assert_eq!(past(Span::new(5, end - 1)), Some(Span::new(5, end)));
    assert_eq!(past(Span::new(5, end)), None);
}
