//! Core's native functions for operations that need other parts of the Rust target in the Rust transpiler.

use super::Native;

/// The declarations with Rust bodies.
pub(super) const WRITTEN: &[Native] = &[];

/// The declarations waiting for Rust bodies.
#[cfg(test)]
pub(super) const DEFERRED: &[super::Deferred] = &[];
