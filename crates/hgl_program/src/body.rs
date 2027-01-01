//! The body tree: one desugared, untyped tree of core terms per source
//! owner (body-tree design, `docs/design/body-tree.md`, #1254).
//!
//! ```text
//! (parser) --> rowan trees --[body::build]--> file headers, owners, core terms, origins
//!                                                   |
//!                                                   v
//!                            (assemble, declare, resolve, read, typing, instances)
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
//!
//! The result keeps only the store and analysed facts. The written
//! views read source spans and classified names from them (#1653).
//!
//! The builder is the one module of the analyser that reads rowan (rule
//! 1). It resolves no name and decides no type. The store is frozen once
//! built: [`BodyStore`] is `Send + Sync`, and IDs are local to their owner.
//!
//! Every pass reads it: assembly, declaration, imports, the documentation
//! check and resolution; `forms`, `phases`, `laws`, `signatures` and the
//! type reader `read` through `walk`; the early constant reader
//! `constant`; typing; and instance requests. A lexical fact is keyed by
//! owner and term (`TermKey`). `boundary`, a test of
//! `hgl_analyser`, checks both crates outside the builder. Debug builds verify the store against the parser's tree
//! before TST-13 item checks reuse it. Unchanged bundled files can reuse
//! local verification, and at fixed positions their unbound bodies (#3221).
//! `dump` prints the store for goldens. [`BodyStore::with_return_ended`]
//! builds the other reading of `return case default:` (CTRL-6).

mod build;
pub mod clean;
pub(crate) mod dump;
pub mod input;
pub mod operators;
pub mod origin;
pub mod owner;
mod selected;
pub use selected::{select, select_after};
mod sites;
pub mod terms;
// In the folder of unit tests, which a build that tests another crate does not read (#4992).
#[cfg(test)]
#[path = "body/tests/inputs.rs"]
pub(crate) mod test_inputs;
#[cfg(test)]
mod tests;
mod verify;
pub mod walk;

pub use origin::{OriginId, TokenRole, TokenSite, WrittenForm};
pub(crate) use owner::{Documented, FileHeader, ImportDescriptor};
pub use owner::{ForbiddenWord, LabelReturn, OwnerBody, OwnerId, OwnerRole, Slot};
pub use sites::{Site, TermKey};
pub use terms::{Policy, Term, TermId, Use};
use verify::Stats;

use std::borrow::Borrow;

use crate::ParsedFile;

/// The frozen store of one analysis: every file's header and every
/// owner's body, in file order and lexical preorder.
#[derive(Debug, Clone, Default)]
pub struct BodyStore {
    /// One header per parsed file, in the order the files were given.
    pub files: Vec<FileHeader>,
    /// Every owner. An [`owner::OwnerId`] is a position here.
    pub owners: Vec<std::sync::Arc<OwnerBody>>,
}

impl BodyStore {
    /// The origin of a written occurrence.
    pub fn origin(&self, site: Site) -> &origin::Origin {
        self.owner(site.owner).origin(site.origin)
    }

    /// EXPR-2, CTRL-10: equal-span wrappers precede their operand in
    /// written order. Keep the outer occurrence within this read (#1617).
    pub fn outer_site(&self, root: Site, mut site: Site) -> Site {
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

    /// The owner `id`.
    pub fn owner(&self, id: OwnerId) -> &OwnerBody {
        &self.owners[id.index()]
    }

    /// Membership in a written subtree by owner and preorder, even for
    /// a recovered or empty use sharing a neighbour's span.
    pub fn contains_term(&self, root: Site, key: TermKey) -> bool {
        self.contains_site(root, self.term_site(key))
    }

    /// [`Self::contains_term`] for a written occurrence: whether `site`
    /// is in the subtree written at `root`, by owner and preorder (#1649).
    pub fn contains_site(&self, root: Site, site: Site) -> bool {
        site.owner == root.owner && self.subtree(root).contains(&self.origin(site).source_order)
    }

    /// The preorder positions of the subtree written at `root`. A
    /// missing or generated node has none (`written_node_count`).
    pub fn subtree(&self, root: Site) -> std::ops::Range<u32> {
        let root = self.origin(root);
        root.source_order..root.source_order.saturating_add(root.written_node_count)
    }

    /// The site a term was made at, where its membership is decided.
    pub fn term_site(&self, key: TermKey) -> Site {
        Site {
            owner: key.owner(),
            origin: self.owner(key.owner()).term_site(key.term()),
        }
    }

    /// A wrapper shares the enclosed term's annotation (EXPR-1, ERR-9).
    pub fn annotation_key(&self, owner: OwnerId, used: Use) -> TermKey {
        TermKey::new(owner, walk::own(self.owner(owner), used).term)
    }
}

/// The store is shared by reference across threads once built (rule 6):
/// this fails to compile if it ever holds something that cannot be.
const _: fn() = assert_send_sync::<BodyStore>;

/// Accepts only a type that is `Send` and `Sync`.
fn assert_send_sync<T: Send + Sync>() {}

/// Builds the store for `files`: each owner once, in file
/// order and lexical preorder, each file's examples after its owners.
/// `Borrow` accepts both a slice of files and the reordered references at entry.
pub fn build(files: &[impl Borrow<ParsedFile>]) -> std::sync::Arc<BodyStore> {
    build::build(files)
}

/// Checks the store against the parser's trees: every rowan node has one
/// origin of its form, span and descendant count; every owner's site
/// index answers as a preorder scan of the syntax does, equal spans and
/// misses included; every term is reached. Panics on a difference. Debug builds
/// run it on every new analysis tree.
pub fn verify(store: &BodyStore, files: &[impl Borrow<ParsedFile>]) -> Stats {
    verify::verify(store, files)
}
