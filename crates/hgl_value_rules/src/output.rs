//! `write`: text on one of the process's two output streams (core's OUT-1 and
//! OUT-2).

use std::io::Write;
use std::time::SystemTime;

use crate::Fault;
use crate::once::once;
use crate::temporal::{DateTime, utc_micros};

/// The stream that `write` writes to: core's enum `Stream`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stream {
    /// `.out`, standard output.
    Out,
    /// `.err`, standard error.
    Err,
}

/// Writes the characters of `text` to `stream` as they are, with no line end
/// of its own (OUT-1). With `flush` they are seen before it returns; without
/// it the stream decides when (OUT-2): Rust's standard output holds what
/// follows the last line end, and its standard error holds nothing.
///
/// `write` gives no result in the language and OUT-1 names no failure, so a
/// stream that takes no more, such as a closed pipe, is no failure here.
///
/// The copies of what follows a selection write it [`once`] (FN-3, CTRL-5).
pub fn write(text: &str, stream: Stream, flush: bool) {
    once(|| match stream {
        Stream::Out => put(&mut std::io::stdout().lock(), text, flush),
        Stream::Err => put(&mut std::io::stderr().lock(), text, flush),
    });
}

/// The time on the clock of the process, for the place `{wall_time}` of a text (FMT-9):
/// down to the microsecond. One outside the years 1 to 9999 is no datetime (TYPE-2).
/// The copies of what follows a selection read it [`once`] (FN-3, CTRL-5).
pub fn wall_time() -> Result<DateTime, Fault> {
    once(|| time_of(SystemTime::now()))
}

/// The datetime of `clock`.
pub(crate) fn time_of(clock: SystemTime) -> Result<DateTime, Fault> {
    DateTime::from_micros(utc_micros(clock)).ok_or(Fault::OutOfRange)
}

/// [`write`] to any stream: a test gives one it can read.
pub(crate) fn put(to: &mut impl Write, text: &str, flush: bool) {
    // As above: nothing is there to be told of a failure.
    let _ = to.write_all(text.as_bytes());
    if flush {
        // Also where that failed: the stream may hold a part of this text,
        // and what was written to it before.
        let _ = to.flush();
    }
}
