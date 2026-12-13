//! The exact-span site index and the keys of lexical facts.
//!
//! The **site index** answers "which written occurrence has exactly this
//! span?" for one owner. It gives the same answer as the original
//! preorder scan of the declaration: the outermost node with that span, equal-span wrappers
//! included (an expression statement before its call), and nothing for a
//! span no node has or a location in another file. An owner's index
//! covers the owners written inside it too (a test's helpers), as
//! `node_at`'s scan of the test's syntax does.

use hgl_diagnostics::Location;
use hgl_source::{FileId, Span};

use super::origin::OriginId;
use super::owner::OwnerId;

/// A written occurrence: an origin of one owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Site {
    /// The owner whose origin table holds it.
    pub(crate) owner: OwnerId,
    /// The origin.
    pub(crate) origin: OriginId,
}

/// One indexed span.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    span: Span,
    /// The written node's preorder position: the outermost of equal
    /// spans has the smallest.
    order: u32,
    site: Site,
}

/// The sorted spans of one owner's written origins, nested owners'
/// included.
#[derive(Debug, Clone, Default)]
pub(crate) struct SiteIndex {
    file: Option<FileId>,
    entries: Vec<Entry>,
}

impl SiteIndex {
    /// An index of `sites`, each a span, a preorder position and a site,
    /// in `file`.
    pub(crate) fn new(file: FileId, sites: impl IntoIterator<Item = (Span, u32, Site)>) -> Self {
        let mut entries: Vec<Entry> = sites
            .into_iter()
            .map(|(span, order, site)| Entry { span, order, site })
            .collect();
        entries.sort_by_key(|entry| (entry.span.start, entry.span.end, entry.order));
        entries.shrink_to_fit();
        SiteIndex {
            file: Some(file),
            entries,
        }
    }

    /// The outermost written occurrence at exactly `at`, as
    /// `Typer::node_at` finds it: `None` for another file and for a span
    /// no written node has.
    pub(crate) fn at(&self, at: Location) -> Option<Site> {
        if self.file != Some(at.file) {
            return None;
        }
        self.all_at(at.span).next()
    }

    /// Every written occurrence at exactly `span`, outermost first.
    pub(crate) fn all_at(&self, span: Span) -> impl Iterator<Item = Site> + '_ {
        // `partition_point` is a binary search: the first entry not
        // before `span` in the index's order.
        let first = self
            .entries
            .partition_point(|entry| (entry.span.start, entry.span.end) < (span.start, span.end));
        self.entries[first..]
            .iter()
            .take_while(move |entry| entry.span == span)
            .map(|entry| entry.site)
    }

    /// The indexed spans, in index order, with their preorder positions.
    pub(crate) fn entries(&self) -> impl Iterator<Item = (Span, u32, Site)> + '_ {
        self.entries
            .iter()
            .map(|entry| (entry.span, entry.order, entry.site))
    }
}

/// The key of a fact about one core term: its owner and the term. What
/// a reference is bound to, what an undecided `<…>` run was decided to
/// be, a written type's meaning and a call's selection are each keyed by
/// it (#1254).
///
/// A term has one key, whichever of its uses a reader holds: `(x)` and
/// `x`, or an expression statement and its call, are two uses of one
/// term. An origin is no key: `x += 1` makes a `store` and an `add_` at
/// one origin, and an undecided run a `Select` and its construction. A
/// [`super::terms::Use`] stays the key of what a rule asks of one
/// written occurrence. The fields are private: a key is made only from
/// an owner and a term.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct TermKey {
    owner: OwnerId,
    term: super::terms::TermId,
}

impl TermKey {
    /// The key of term `term` of owner `owner`.
    pub(crate) fn new(owner: OwnerId, term: super::terms::TermId) -> TermKey {
        TermKey { owner, term }
    }

    /// The owner whose terms hold the term.
    pub(crate) fn owner(self) -> OwnerId {
        self.owner
    }

    /// The term.
    pub(crate) fn term(self) -> super::terms::TermId {
        self.term
    }
}
