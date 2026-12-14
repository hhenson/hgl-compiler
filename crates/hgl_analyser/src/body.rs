//! The body tree: one desugared, untyped tree of core terms per source
//! owner (body-tree design, `docs/design/body-tree.md`, #1254).
//!
//! ```text
//! (parser) --> rowan trees --[body::build]--> file headers, owners, core terms, origins
//!                                                   |
//!                                                   v
//!                            (assemble, declare, resolve, read, typing: slices 2 to 6)
//! ```
//!
//! At entry to analysis, before assembly, the builder reads each parsed
//! file and its runnable documentation examples, and makes:
//!
//! * a **file header** for each file: its module line, imports and
//!   top-level owners;
//! * one **owner body** for each declaration, named test, documentation
//!   example, test context, `instantiate` item, and application run or
//!   store statement: a descriptor, roots by slot, and an immutable list
//!   of core terms (`terms`);
//! * an **origin** for every rowan node, and for what has no node of its
//!   own (`origin`): its written form, span, tokens and written node count;
//! * a **site index** per owner for exact HIR locations (`sites`).
//!   The builder retains just the roots needed to attach opaque parse
//!   handles to the result after the passes finish (`handle`, `input`).
//!
//! The builder is the one module of the analyser that reads rowan (rule
//! 1). It resolves no name and decides no type. The store is frozen once
//! built: [`BodyStore`] is `Send + Sync`, and IDs are local to their owner.
//!
//! Assembly, declaration, imports, the documentation check and resolution
//! read it (slice 2, #1438), and so do `forms`, `phases`, `laws` and
//! `signatures` (slice 3, #1439), through `walk`, and the type reader
//! `read` and the early constant reader `constant` (slice 4, #1440).
//! Shared typing infrastructure uses origins for ordinary fuel and the
//! index for HIR source lookups (slice 5, #1441). Instances project lexical
//! facts by owner and term (slice 6, #1442). `boundary` checks the
//! whole crate outside the builder. Debug builds verify the store against
//! the parser's tree once per build, before TST-13 item checks reuse it.
//! `dump` prints the store for goldens.

mod accessors;
#[cfg(test)]
mod boundary;
mod build;
pub(crate) mod clean;
pub(crate) mod dump;
mod handle;
pub(crate) mod input;
pub(crate) mod origin;
pub(crate) mod owner;
mod selected;
pub(crate) use selected::select;
mod sites;
pub(crate) mod terms;
#[cfg(test)]
pub(crate) mod tests;
mod verify;
pub(crate) mod walk;

pub(crate) use handle::ParseHandle;
pub(crate) use origin::{OriginId, TokenRole, TokenSite, WrittenForm};
pub(crate) use owner::{
    Documented, FileHeader, ForbiddenWord, ImportDescriptor, OwnerBody, OwnerId, OwnerRole, Slot,
};
pub(crate) use sites::{Site, TermKey};
pub(crate) use terms::{Policy, Term, TermId, Use};
use verify::Stats;

use hgl_diagnostics::Location;

use crate::ParsedFile;

/// The frozen store of one analysis: every file's header and every
/// owner's body, in file order and lexical preorder.
#[derive(Debug, Clone, Default)]
pub(crate) struct BodyStore {
    /// One header per parsed file, in the order the files were given.
    pub(crate) files: Vec<FileHeader>,
    /// Every owner. An [`owner::OwnerId`] is a position here.
    pub(crate) owners: Vec<std::sync::Arc<OwnerBody>>,
}

impl BodyStore {
    /// The origin of a written occurrence.
    pub(crate) fn origin(&self, site: Site) -> &origin::Origin {
        self.owner(site.owner).origin(site.origin)
    }

    /// The outermost written occurrence at exactly this location under `root`.
    /// A cold query outside a declaration uses its own subtree as the scope (TYPE-18).
    pub(crate) fn site_at(&self, root: Site, at: Location) -> Option<Site> {
        let body = self.owner(root.owner);
        if root.origin == body.at {
            return body.sites.at(at);
        }
        if self.files[body.key.file as usize].file != at.file {
            return None;
        }
        let scope = self.origin(root);
        let end = scope.source_order.saturating_add(scope.written_node_count);
        body.sites
            .all_at(at.span)
            .find(|site| (scope.source_order..end).contains(&self.origin(*site).source_order))
    }

    /// EXPR-2, CTRL-10: equal-span wrappers precede their operand in
    /// written order. Keep the outer occurrence within this read (#1617).
    pub(crate) fn outer_site(&self, root: Site, mut site: Site) -> Site {
        let body = self.owner(site.owner);
        for position in (0..body.written_position(site.origin)).rev() {
            if site == root {
                break;
            }
            let previous = body.written_id(position);
            let outer = body.origin(previous);
            if outer.span != body.origin(site.origin).span || !outer.is_written() {
                break;
            }
            site.origin = previous;
        }
        site
    }

    /// Migration check for #1645. Converted readers carry their own site
    /// and compare it with the old index only in debug builds.
    pub(crate) fn assert_read_site(&self, root: Site, at: Location, site: Option<Site>) {
        debug_assert_eq!(site, self.site_at(root, at), "source of {at:?} in {root:?}");
    }

    /// The owner `id`.
    pub(crate) fn owner(&self, id: OwnerId) -> &OwnerBody {
        &self.owners[id.index()]
    }
}

/// Only the builder keeps parser roots. No origin-to-node table survives lowering.
struct Built {
    store: std::sync::Arc<BodyStore>,
    roots: Vec<hgl_parser::SyntaxNode>,
}

/// The store is shared by reference across threads once built (rule 6):
/// this fails to compile if it ever holds something that cannot be.
const _: fn() = assert_send_sync::<BodyStore>;

/// Accepts only a type that is `Send` and `Sync`.
fn assert_send_sync<T: Send + Sync>() {}

/// Builds the store for `files`: each owner once, in file
/// order and lexical preorder, each file's examples after its owners.
fn build(files: &[ParsedFile]) -> Built {
    build::build(files)
}

/// Checks the store against the parser's trees: every rowan node has one
/// origin of its form, span and descendant count; every owner's site
/// index answers as `Typer::node_at` does, equal spans and misses
/// included; every term is reached. Panics on a difference. Debug builds
/// run it on every new analysis tree.
fn verify(built: &Built, files: &[ParsedFile]) -> Stats {
    verify::verify(built, files)
}
