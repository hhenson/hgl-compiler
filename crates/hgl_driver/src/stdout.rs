//! Shared command output. A reader may close its pipe while a command
//! still has diagnostics to report and an exit status to return.

use std::fmt;
use std::io::{self, StdoutLock, Write};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

use crate::EXIT_FAILED;

static CLOSED: AtomicBool = AtomicBool::new(false);
static FAILED: AtomicBool = AtomicBool::new(false);

/// A locked stdout writer that treats a closed pipe as a finished stream.
pub fn lock() -> impl Write {
    Output(io::stdout().lock())
}

struct Output(StdoutLock<'static>);

fn unless_closed<T>(discarded: T, write: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    if CLOSED.load(Relaxed) {
        return Ok(discarded);
    }
    match write() {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => {
            CLOSED.store(true, Relaxed);
            Ok(discarded)
        }
        result => result,
    }
}

impl Write for Output {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        unless_closed(bytes.len(), || self.0.write(bytes))
    }

    fn flush(&mut self) -> io::Result<()> {
        unless_closed((), || self.0.flush())
    }
}

/// Records a write failure from text output for the command's final status.
pub fn record(result: io::Result<()>) {
    if let Err(error) = result
        && !FAILED.swap(true, Relaxed)
    {
        let _ = writeln!(
            io::stderr().lock(),
            "hgl: cannot write standard output: {error}"
        );
    }
}

/// Prints a formatted fragment with an optional trailing newline.
pub fn print(args: fmt::Arguments<'_>, newline: bool) {
    let mut output = lock();
    let written = if newline {
        writeln!(output, "{args}")
    } else {
        output.write_fmt(args)
    };
    record(written);
}

/// Flushes stdout and returns the command's status or an output failure.
pub fn finish(status: ExitCode) -> ExitCode {
    record(lock().flush());
    if FAILED.load(Relaxed) {
        ExitCode::from(EXIT_FAILED)
    } else {
        status
    }
}

/// Writes a formatted fragment to command stdout.
#[macro_export]
macro_rules! out {
    ($($arg:tt)*) => {
        $crate::stdout::print(format_args!($($arg)*), false)
    };
}

/// Writes a formatted line to command stdout.
#[macro_export]
macro_rules! outln {
    ($($arg:tt)*) => {
        $crate::stdout::print(format_args!($($arg)*), true)
    };
}
