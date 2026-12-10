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
//! * a **site index** per owner, which answers as `Typer::node_at` does,
//!   and the temporary **bridge** between origins and rowan nodes for the
//!   readers not yet converted (`sites`).
//!
//! The builder is the one module of the analyser that reads rowan (rule
//! 1). It resolves no name and decides no type. The store is frozen once
//! built: [`BodyStore`] is `Send + Sync`, and IDs are local to their owner.
//!
//! This is slice 1 (#1437): the store is built beside the current readers
//! and no reader reads it yet. Debug builds check it against the parser's
//! tree on every analysis (`verify`), and `dump` prints it for goldens.

mod build;
pub(crate) mod dump;
mod origin;
mod owner;
mod sites;
mod terms;
#[cfg(test)]
mod tests;
mod verify;

pub(crate) use owner::{FileHeader, OwnerBody};
pub(crate) use sites::Bridge;
pub(crate) use verify::Stats;

use crate::ParsedFile;

/// The frozen store of one analysis: every file's header and every
/// owner's body, in file order and lexical preorder.
#[derive(Debug, Clone, Default)]
pub(crate) struct BodyStore {
    /// One header per parsed file, in the order the files were given.
    pub(crate) files: Vec<FileHeader>,
    /// Every owner. An [`owner::OwnerId`] is a position here.
    pub(crate) owners: Vec<OwnerBody>,
}

/// What the builder makes: the frozen store and the bridge beside it.
pub(crate) struct Built {
    /// The store.
    pub(crate) store: BodyStore,
    /// The bridge to the parser's nodes, for readers not yet converted.
    pub(crate) bridge: Bridge,
}

/// The store is shared by reference across threads once built (rule 6):
/// this fails to compile if it ever holds something that cannot be.
const _: fn() = assert_send_sync::<BodyStore>;

/// Accepts only a type that is `Send` and `Sync`.
fn assert_send_sync<T: Send + Sync>() {}

/// Builds the store and the bridge for `files`: each owner once, in file
/// order and lexical preorder, each file's examples after its owners.
pub(crate) fn build(files: &[ParsedFile]) -> Built {
    build::build(files)
}

/// Checks the store against the parser's trees: every rowan node has one
/// origin of its form, span and descendant count; every owner's site
/// index answers as `Typer::node_at` does, equal spans and misses
/// included; every term is reached. Panics on a difference. Debug builds
/// run it on every analysis.
pub(crate) fn verify(built: &Built, files: &[ParsedFile]) -> Stats {
    verify::verify(built, files)
}
