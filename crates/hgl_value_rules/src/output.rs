//! `write`: text on one of the process's two output streams (core's OUT-1 and
//! OUT-2).

use std::io::Write;
use std::time::SystemTime;

use crate::temporal::{DateTime, FIRST_INSTANT, LAST_INSTANT, utc_micros};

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
pub fn write(text: &str, stream: Stream, flush: bool) {
    match stream {
        Stream::Out => put(&mut std::io::stdout().lock(), text, flush),
        Stream::Err => put(&mut std::io::stderr().lock(), text, flush),
    }
}

/// The time on the clock of the process, for the place `{wall_time}` of a text (FMT-9):
/// down to the microsecond. One outside the years 1 to 9999 is the nearest in them.
pub fn wall_time() -> DateTime {
    let micros = utc_micros(SystemTime::now());
    DateTime::from_micros(micros.clamp(FIRST_INSTANT, LAST_INSTANT))
        .expect("an instant of these years")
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
