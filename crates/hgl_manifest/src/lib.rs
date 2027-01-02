//! The manifest `hgl.toml` and the lock `hgl.lock` (LIB-2, LIB-6 to LIB-10).
//!
//! This crate sits beside the pipeline, not in it: it reads the two files
//! that name the libraries a project uses and gives the rest of the compiler
//! typed values. It has no command of its own, uses no network and reads no
//! file beyond the ones it is told to with [`find_manifest`] and
//! [`Manifest::read`]. Two entries that name directories are compared by where
//! the directories are. A library's name is an identifier as [`hgl_lexer`] has it.
//! Fetching a library,
//! the cache and every command that uses these types are other crates' work.
//!
//! * [`Release`]: a release `YEAR.MONTH.COUNT`, compared number by number, and
//!   [`Manifest::needs_later_compiler`] for FND-12.
//! * [`Manifest`]: the manifest's keys and the four forms of an entry
//!   ([`Requirement`]). A refusal is an [`Error`] that names the file and the
//!   key; a key the compiler does not know is a [`Warning`].
//! * [`edit_project`]: edits to release requirements for add and update (LIB-12).
//! * [`resolve`]: which tree each library of a build uses (LIB-3, LIB-9).
//! * [`Lock`]: the lock, read and written, [`check_in_step`] and
//!   [`LockGraph`] (LIB-10).
//!
//! # For readers coming from C++
//!
//! * `Option<T>` is `std::optional<T>`; `Result<T, E>` is `std::expected<T, E>`.
//! * `BTreeMap` is an ordered `std::map`: its entries compare equal whatever
//!   order they were inserted in, which is what "compared as values" needs.

mod edit;
mod error;
mod lock;
mod manifest;
mod release;
mod resolve;

#[cfg(test)]
mod tests;

pub use edit::{Edit, edit_project};
pub use error::{Error, Warning};
pub use lock::{Frontier, Library, Lock, LockGraph, OutOfStep, Source, check_in_step};
pub use manifest::{
    Entries, FormatTable, LOCK_FILE, LibraryTable, MANIFEST_FILE, Manifest, Parsed, Requirement,
    STD_ADDRESS, WIDTHS, find_manifest, is_remote, manifest_in,
};
pub use release::{Release, compiler_release};
pub use resolve::{Tree, resolve};
