//! Counts of the work a documentation run requests, so a test
//! can show that the JSON path skips the HTML-only classification and
//! projection (#1521, #2004). It is part of the documentation stage and compiles to nothing unless the
//! `probe` feature is on, which only this crate's tests turn on.

#[cfg(feature = "probe")]
use std::cell::Cell;

/// The work requested on this thread since the last [`take`].
#[cfg(feature = "probe")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Written views read from the analyser with each header's name sites
    /// classified.
    pub classified: usize,
    /// Signatures split into display text and reference sites.
    pub projected: usize,
    /// Module file views read, including their error codes.
    pub file_reads: usize,
    /// Signature reference sites passed to the resolver.
    pub resolved: usize,
}

#[cfg(feature = "probe")]
thread_local! {
    // A `Cell` of a `Copy` value needs no lock; each test thread has its own.
    static COUNTS: Cell<Counts> = const { Cell::new(Counts { classified: 0, projected: 0, file_reads: 0, resolved: 0 }) };
}

/// Gives the counts for this thread and starts them again from zero.
#[cfg(feature = "probe")]
pub fn take() -> Counts {
    COUNTS.take()
}

/// Notes one written view read with its names classified.
pub(crate) fn classified() {
    #[cfg(feature = "probe")]
    COUNTS.with(|counts| {
        let mut now = counts.get();
        now.classified += 1;
        counts.set(now);
    });
}

/// Notes one signature projected into display parts.
pub(crate) fn projected() {
    #[cfg(feature = "probe")]
    COUNTS.with(|counts| {
        let mut now = counts.get();
        now.projected += 1;
        counts.set(now);
    });
}

/// Notes one module file view read.
pub(crate) fn file_read() {
    #[cfg(feature = "probe")]
    COUNTS.with(|counts| {
        let mut now = counts.get();
        now.file_reads += 1;
        counts.set(now);
    });
}

/// Notes one signature lookup.
pub(crate) fn resolved() {
    #[cfg(feature = "probe")]
    COUNTS.with(|counts| {
        let mut now = counts.get();
        now.resolved += 1;
        counts.set(now);
    });
}
