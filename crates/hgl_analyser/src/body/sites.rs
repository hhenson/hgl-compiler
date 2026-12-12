//! The site index, and the temporary bridge to the parser's tree.
//!
//! The **site index** answers "which written occurrence has exactly this
//! span?" for one owner. It gives the same answer as the original
//! preorder scan of the declaration: the outermost node with that span, equal-span wrappers
//! included (an expression statement before its call), and nothing for a
//! span no node has or a location in another file. An owner's index
//! covers the owners written inside it too (a test's helpers), as
//! `node_at`'s scan of the test's syntax does.
//!
//! The **bridge** maps each written origin to its rowan node and back,
//! and each node to the [`Use`] it lowered to, for readers not yet
//! converted to the core (body-tree design, "Mixed readers"). It holds the parser's nodes, which are neither `Send` nor
//! `Sync`, so it lives beside the frozen [`super::BodyStore`], not in it.
//! Slice 7 (#1443) deletes it.

use hgl_diagnostics::Location;
use hgl_parser::{HasSpan, SyntaxNode};
use hgl_source::{FileId, Span};

use std::collections::HashMap;

use super::BodyStore;
use super::handle::ParseHandle;
use super::origin::OriginId;
use super::owner::OwnerId;
use super::terms::Use;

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

    /// The owner whose terms hold the term. Only tests read a key back
    /// until the readers of slice 3 key by it.
    #[cfg(test)]
    pub(crate) fn owner(self) -> OwnerId {
        self.owner
    }

    /// The term.
    #[cfg(test)]
    pub(crate) fn term(self) -> super::terms::TermId {
        self.term
    }
}

/// The owner-local bridge between written origins and rowan nodes.
/// Its tables are private to the builder module: a pass outside it
/// reaches a node only through a reader the syntax-access check names,
/// or holds an opaque [`ParseHandle`] (#1554).
#[derive(Debug, Clone, Default)]
pub(crate) struct Bridge {
    /// For each owner, the node of each written origin, by origin.
    pub(super) owners: Vec<Vec<SyntaxNode>>,
    /// For each file header, the node of each origin, by origin.
    pub(super) files: Vec<Vec<SyntaxNode>>,
    /// For each owner, the written origin of each of its nodes.
    pub(super) origins: Vec<HashMap<SyntaxNode, OriginId>>,
    /// The owner each owner's own node opens.
    pub(super) owner_nodes: HashMap<SyntaxNode, OwnerId>,
}

impl Bridge {
    /// The parse handle of an owner's own node, which the records of
    /// the program keep for the readers not yet converted. A converted
    /// pass attaches it to the record it makes and cannot read it
    /// (#1554).
    pub(crate) fn handle(&self, owner: OwnerId) -> ParseHandle {
        ParseHandle::new(self.owner_node(owner).clone())
    }

    /// TYPE-18: an ownerless stand-in sees only its written query,
    /// even when a test or application surrounds the query.
    pub(crate) fn site_handle(&self, site: Site) -> Option<ParseHandle> {
        self.node_of_site(site).cloned().map(ParseHandle::new)
    }

    /// The parse handle of a file's root, as the module file record
    /// keeps it. `None` for a tree that is no source file.
    pub(crate) fn file_handle(
        &self,
        header: usize,
    ) -> Option<ParseHandle<hgl_parser::ast::SourceFile>> {
        use hgl_parser::ast::AstNode;
        hgl_parser::ast::SourceFile::cast(self.files[header].first()?.clone()).map(ParseHandle::new)
    }

    /// The parse handle of an `errors` block, as its module keeps it
    /// for the registry check (ERR-16). `None` for an owner that is no
    /// `errors` block.
    pub(crate) fn error_codes_handle(
        &self,
        owner: OwnerId,
    ) -> Option<ParseHandle<hgl_parser::ast::ErrorCodesDecl>> {
        use hgl_parser::ast::AstNode;
        hgl_parser::ast::ErrorCodesDecl::cast(self.owner_node(owner).clone()).map(ParseHandle::new)
    }

    /// An owner's own node: the first of its written origins.
    fn owner_node(&self, owner: OwnerId) -> &SyntaxNode {
        &self.owners[owner.index()][0]
    }

    /// The rowan node of a written site; `None` for a synthetic origin
    /// (`Missing`, `Recovered`, `UnreadComparison`), which has none.
    pub(crate) fn node_of_site(&self, site: Site) -> Option<&SyntaxNode> {
        self.owners[site.owner.index()].get(site.origin.index())
    }

    /// The written occurrence of a node, including one with no term of its own.
    pub(crate) fn locate_site(&self, node: &SyntaxNode) -> Option<Site> {
        let owner = node
            .ancestors()
            .find_map(|node| self.owner_nodes.get(&node).copied())?;
        Some(Site {
            owner,
            origin: *self.origins[owner.index()].get(node)?,
        })
    }

    /// The exact site in this input file. Two files can share a parsed tree (#1469).
    pub(crate) fn site_in_file(
        &self,
        store: &BodyStore,
        header: usize,
        node: &SyntaxNode,
    ) -> Option<Site> {
        let site = self.locate_site(node)?;
        if store.owner(site.owner).key.file as usize == header {
            return Some(site);
        }
        store
            .owners
            .iter()
            .enumerate()
            .filter(|(_, b)| b.key.file as usize == header)
            .find_map(|(i, _)| {
                self.origins[i].get(node).map(|&origin| Site {
                    owner: OwnerId(i as u32),
                    origin,
                })
            })
    }

    /// The use `node`, written in `owner`, lowered to: what an
    /// unconverted reader holding a node passes to a converted one
    /// (body-tree design, "Mixed readers"). The use of `(x)` is `x`'s
    /// term at the group; of `x += 1` its `store`; of a node the
    /// builder recovered, the `Recovered` gap. `None` for a node of
    /// another owner, and for one that is no term's use: an argument
    /// list, a binder, the owner's own node.
    pub(crate) fn use_of(
        &self,
        store: &BodyStore,
        owner: OwnerId,
        node: &SyntaxNode,
    ) -> Option<Use> {
        let origin = self.origins[owner.index()].get(node)?;
        store.owner(owner).use_at(*origin)
    }

    /// The owner `node` is written in, and the use it lowered to: what
    /// an unconverted reader that holds a node but not its owner passes
    /// to a converted one. The owner is the innermost whose own node
    /// holds `node`. `None` for a node of no owner, and for one that is
    /// no term's use ([`Bridge::use_of`]).
    pub(crate) fn locate_node(
        &self,
        store: &BodyStore,
        node: &SyntaxNode,
    ) -> Option<(OwnerId, Use)> {
        let site = self.locate_site(node)?;
        Some((site.owner, store.owner(site.owner).use_at(site.origin)?))
    }

    /// The written node `used` of `owner` was made at, for an
    /// unconverted reader a converted pass hands a use to: its origin's
    /// node, or for a node the builder recovered, the node of the use
    /// its `Recovered` gap wraps. `None` for a missing child, which has
    /// no node.
    pub(crate) fn node_of_use(
        &self,
        store: &BodyStore,
        owner: OwnerId,
        used: Use,
    ) -> Option<&SyntaxNode> {
        let origin = store.owner(owner).origin(used.at);
        let at = match origin.form {
            super::origin::WrittenForm::Recovered => origin.wrapped?,
            _ => used.at,
        };
        self.node_of_site(Site { owner, origin: at })
    }

    /// The written site of `node`, searched in `owner`'s index: the
    /// origin whose node it is.
    pub(crate) fn site_of(
        &self,
        store: &BodyStore,
        owner: OwnerId,
        node: &SyntaxNode,
    ) -> Option<Site> {
        store.owners[owner.index()]
            .sites
            .all_at(node.span())
            .find(|site| self.node_of_site(*site) == Some(node))
    }
}
