//! Core's native functions for dates, times and durations in the Rust transpiler.

use super::Native;

/// The declarations with Rust bodies.
pub(super) const WRITTEN: &[Native] = &[];

/// The declarations waiting for Rust bodies.
#[cfg(test)]
pub(super) const DEFERRED: &[super::Deferred] = &[];
