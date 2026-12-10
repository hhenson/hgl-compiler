//! The builder's checks against the parser's trees (slice 1's exit
//! check).
//!
//! Debug builds run [`verify`] on every analysis, so the workspace's test
//! suite and the corpus check every program they analyse:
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
//! * the bridge maps each written origin to its node and back, and each
//!   node it gives a use for to a use at its origin, or at the origin it
//!   stands around (a wrapper's) or recovers;
//! * each owner node opens exactly one owner, no two owners have one
//!   key, and every term is reached from its owner's roots;
//! * each input edge stands at its value's origin or around it, a function
//!   type's result at its `->` annotation, and the operands of `!`, `&&`
//!   and `||` have their own places and modes.
//!
//! A difference panics. With `HGL_BODY_TREE_STATS` set to a file, each
//! run appends one line of counts to it, for the acceptance evidence,
//! the `Recovered` and `Missing` origins and the gaps of the clean-parse
//! check (`clean`) included.

use std::collections::{HashMap, HashSet};
use std::io::Write;

use hgl_diagnostics::Location;
use hgl_parser::{HasSpan, SyntaxNode};
use hgl_source::{FileId, Span};

use super::Built;
use super::build::{form_of, is_owner_node};
use super::origin::{OriginId, WrittenForm};
use super::owner::OwnerId;
use super::sites::Site;
use super::terms::{
    Head, Match, Operand, Predicate, Primitive, ReadMode, Role, Term, TermId, TypeConstructor, Use,
};
use crate::ParsedFile;

/// The counts of one verification.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Stats {
    /// Files checked.
    pub(crate) files: usize,
    /// Owners checked.
    pub(crate) owners: usize,
    /// Rowan nodes, each with its one written origin.
    pub(crate) nodes: usize,
    /// Synthetic origins: missing, recovered and unread comparisons.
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
    /// Written nodes the bridge gives a use for.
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

/// Checks `built` against `files`' trees. Panics on a difference.
pub(crate) fn verify(built: &Built, files: &[ParsedFile]) -> Stats {
    let store = &built.store;
    let bridge = &built.bridge;
    let mut stats = Stats {
        files: files.len(),
        owners: store.owners.len(),
        ..Stats::default()
    };
    assert_eq!(store.files.len(), files.len(), "one header per file");

    // Every rowan node has exactly one written origin. A node is counted
    // with its input file: two files may hold clones of one tree, whose
    // nodes compare equal.
    let mut seen: HashSet<(usize, SyntaxNode)> = HashSet::new();
    let mut expected = 0usize;
    let mut owner_nodes = 0usize;
    for parsed in files {
        let mut trees = vec![parsed.root.clone()];
        trees.extend(
            parsed
                .examples
                .first()
                .and_then(|example| example.test.parent()),
        );
        for tree in trees {
            for node in tree.descendants() {
                expected += 1;
                owner_nodes += usize::from(is_owner_node(&node));
            }
        }
    }
    // `at` names the table: `("file", 0)` or `("owner", 3)`.
    let mut check =
        |node: &SyntaxNode, origin: &super::origin::Origin, file: usize, at: (&str, usize)| {
            let (table, index) = at;
            let at = format_args!("{table} {index}");
            assert!(origin.written, "{at}: a node's origin is written");
            assert_eq!(origin.span, node.span(), "{at}: span");
            assert_eq!(origin.form, form_of(node), "{at}: form");
            assert_eq!(
                origin.written_node_count as usize,
                node.descendants().count(),
                "{at}: written node count of {:?}",
                node.kind()
            );
            assert!(
                seen.insert((file, node.clone())),
                "{at}: node {node:?} has one origin"
            );
        };
    for (index, header) in store.files.iter().enumerate() {
        let nodes = &bridge.files[index];
        assert_eq!(nodes.len(), header.origins.len(), "file {index}: bridge");
        for (origin, node) in header.origins.iter().zip(nodes) {
            check(node, origin, index, ("file", index));
        }
    }
    for (index, body) in store.owners.iter().enumerate() {
        let nodes = &bridge.owners[index];
        let written = body
            .origins
            .iter()
            .take_while(|origin| origin.written)
            .count();
        assert_eq!(nodes.len(), written, "owner {index}: written origins first");
        assert!(
            body.origins[written..].iter().all(|origin| !origin.written),
            "owner {index}: synthetic origins last"
        );
        stats.synthetic += body.origins.len() - written;
        stats.terms += body.terms.len();
        for (origin, node) in body.origins.iter().zip(nodes) {
            check(node, origin, body.key.file as usize, ("owner", index));
        }
    }
    stats.nodes = seen.len();
    assert_eq!(seen.len(), expected, "every rowan node has an origin");
    assert_eq!(
        store.owners.len(),
        owner_nodes,
        "each owner node opens one owner"
    );
    let mut keys = HashSet::new();
    for (index, body) in store.owners.iter().enumerate() {
        assert!(
            keys.insert(body.key),
            "owner {index}: no other owner has the key {:?}",
            body.key
        );
    }

    for index in 0..store.owners.len() {
        let owner = OwnerId(index as u32);
        let body = &store.owners[index];
        let file = store.files[body.key.file as usize].file;
        sites(built, owner, file, &mut stats);
        reached(body, index);
        edges(body, index);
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

/// The site index of `owner` against the preorder answer and `node_at`'s
/// literal scan, and the bridge both ways.
fn sites(built: &Built, owner: OwnerId, file: FileId, stats: &mut Stats) {
    let store = &built.store;
    let bridge = &built.bridge;
    let body = &store.owners[owner.index()];
    let root = bridge
        .node(Site {
            owner,
            origin: body.at,
        })
        .expect("an owner's own origin is written");
    // `descendants().find` answers with the first node in preorder of a
    // span: the outermost.
    let mut first: HashMap<Span, SyntaxNode> = HashMap::new();
    let mut spans: Vec<Span> = Vec::new();
    for node in root.descendants() {
        let span = node.span();
        if let Some(outer) = first.get(&span) {
            if outer != &node {
                stats.equal_spans += 1;
            }
            continue;
        }
        first.insert(span, node);
        spans.push(span);
    }
    let mut queries = spans.clone();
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
    let end = root.span().end;
    queries.push(Span::new(root.span().start, end + 1));
    queries.sort();
    queries.dedup();
    let literal_every = if first.len() <= LITERAL_ALL {
        1
    } else {
        (queries.len() / LITERAL_SAMPLE).max(1)
    };
    for (index, span) in queries.iter().enumerate() {
        let at = Location::new(file, *span);
        let found = body
            .sites
            .at(at)
            .and_then(|site| bridge.node(site).cloned());
        let expected = first.get(span).cloned();
        assert_eq!(found, expected, "owner {}: site at {span:?}", owner.0);
        if index % literal_every == 0 {
            // `Typer::node_at`'s own code.
            let literal = root.descendants().find(|node| node.span() == *span);
            assert_eq!(found, literal, "owner {}: node_at at {span:?}", owner.0);
            stats.literal += 1;
        }
        stats.lookups += 1;
        stats.hits += usize::from(found.is_some());
    }
    // Another file has no node here.
    if let Some(elsewhere) = store
        .files
        .iter()
        .map(|header| header.file)
        .find(|other| *other != file)
    {
        assert_eq!(body.sites.at(Location::new(elsewhere, root.span())), None);
        stats.lookups += 1;
    }

    let mut made_at = vec![false; body.origins.len()];
    for site in &body.term_sites {
        made_at[site.index()] = true;
    }
    // The bridge both ways, for every written origin, and the use each
    // node lowered to: its own origin's, or one it stands around, a
    // wrapper's or a recovered node's.
    for (index, origin) in body.origins.iter().enumerate() {
        let site = Site {
            owner,
            origin: OriginId(index as u32),
        };
        let Some(node) = bridge.node(site) else {
            assert!(
                !origin.written,
                "owner {}: a written origin has a node",
                owner.0
            );
            continue;
        };
        assert_eq!(
            bridge.site_of(store, owner, node),
            Some(site),
            "owner {}: bridge back from {node:?}",
            owner.0
        );
        let Some(used) = bridge.use_of(owner, node) else {
            // A node a term was made at lowered to a use, but the owner's
            // own node and a clause that makes several terms (`for f
            // without key`).
            assert!(
                !made_at[index]
                    || index == body.at.index()
                    || origin.form == super::origin::WrittenForm::PackFor,
                "owner {}: {node:?} made a term and records no use",
                owner.0
            );
            continue;
        };
        stats.uses += 1;
        assert!(
            used.term.index() < body.terms.len(),
            "owner {}: use of {node:?}",
            owner.0
        );
        let at = body.origin(used.at);
        let recovered = at.form == super::origin::WrittenForm::Recovered && at.span == origin.span;
        assert!(
            used.at == site.origin || origin.wrapped == Some(used.at) || recovered,
            "owner {}: {node:?} lowered to a use at {:?}",
            owner.0,
            at.form
        );
    }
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
        stack.extend(children(&body.terms[term]));
    }
    if let Some(lost) = reached.iter().position(|reached| !reached) {
        panic!("owner {index}: term n{lost} is reached from no root");
    }
}

/// Where each input edge of an owner stands, and the places and modes of
/// the logical predicates' operands (GEN-15).
fn edges(body: &super::OwnerBody, index: usize) {
    for term in &body.terms {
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
            }
            _ => {}
        }
    }
}

/// The uses a term holds.
fn children(term: &Term) -> Vec<Use> {
    match term {
        Term::Atom(_) | Term::Ref(_) => Vec::new(),
        Term::Apply { head, inputs } => {
            let mut out: Vec<Use> = inputs.iter().map(|input| input.value).collect();
            if let Head::Callable(callee) = head {
                out.push(*callee);
            }
            out
        }
        Term::Region { steps, tail } => steps.iter().copied().chain(*tail).collect(),
        Term::Bind { binder } => binder
            .annotation
            .iter()
            .chain(&binder.default)
            .copied()
            .collect(),
        Term::Lambda {
            params,
            result,
            body,
        } => params
            .iter()
            .flat_map(|param| param.annotation.into_iter().chain(param.default))
            .chain(*result)
            .chain([*body])
            .collect(),
        Term::Select { subject, arms } => {
            let mut out: Vec<Use> = subject.iter().copied().collect();
            for arm in arms {
                out.push(arm.body);
                if let Match::Boolean(test) | Match::Label(test) = arm.test {
                    out.push(test);
                }
            }
            out
        }
        Term::Iterate { domain, body, .. } => vec![*domain, *body],
        Term::Leave { value, .. } => value.iter().copied().collect(),
        Term::Gap { surviving } => surviving.clone(),
    }
}
