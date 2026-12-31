//! A socket as a child's standard input. A script that stands in for a
//! program says on it that it has started, and then blocks in `read`.
//!
//! The launcher and its scripts share the other end. So a child that ends
//! before it has said anything shows as the end of the stream, and so does
//! the end of the last process of a child that was stopped.

use std::io::{BufRead, BufReader, ErrorKind, Read};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::process::{Child, Stdio};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process};

/// When a stuck child is given up. No passing test waits for it: each wait
/// here ends with an event.
pub(crate) const GUARD: Duration = Duration::from_secs(60);

/// The test's end of the socket. A `read` of the child ends when it drops.
pub(crate) struct Link(BufReader<UnixStream>);

impl Link {
    /// The test's end, and the standard input for one child.
    pub(crate) fn new() -> (Self, Stdio) {
        let (ours, theirs) = UnixStream::pair().unwrap();
        ours.set_read_timeout(Some(GUARD)).unwrap();
        (
            Self(BufReader::new(ours)),
            Stdio::from(OwnedFd::from(theirs)),
        )
    }

    /// The line that a script writes with `echo LINE >&0`.
    pub(crate) fn line(&mut self, child: &mut Child) -> String {
        let mut line = String::new();
        match self.0.read_line(&mut line) {
            Ok(_) if line.ends_with('\n') => line.trim_end().to_owned(),
            Ok(_) => self.give_up(child, "the child ended before it said that it runs"),
            Err(error) => self.give_up(child, &format!("the child does not start: {error}")),
        }
    }

    /// Wait until every process that has the child's standard input has ended.
    #[allow(dead_code, reason = "not every test program stops a child")]
    pub(crate) fn ended(&mut self, child: &mut Child) {
        if let Err(error) = self.rest() {
            self.give_up(child, &format!("the child does not end: {error}"));
        }
    }

    fn rest(&mut self) -> std::io::Result<()> {
        match self.0.read_to_end(&mut Vec::new()) {
            // A socket closed with unread input ends so.
            Err(error) if error.kind() == ErrorKind::ConnectionReset => Ok(()),
            result => result.map(|_| ()),
        }
    }

    /// TERM lets the launcher stop its own process groups. A launcher that
    /// does not end either is killed.
    fn give_up(&mut self, child: &mut Child, why: &str) -> ! {
        let _ = kill_process(Pid::from_child(child), Signal::TERM);
        let _ = self.rest();
        let _ = child.kill();
        let status = child.wait();
        panic!("{why} ({status:?})");
    }
}
