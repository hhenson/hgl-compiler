//! Waits for what a running `hgl` says or does, each with a limit for a hang.

use std::io::{BufRead as _, BufReader, Read as _};
use std::process::{Child, Output};
use std::sync::mpsc::{Receiver, channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use super::text;

/// How long a test waits for an event: a limit for a hang.
pub const HANG: Duration = Duration::from_secs(30);

/// Waits for `condition`, and no longer than a limit for a hang.
pub fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while !condition() && start.elapsed() < HANG {
        std::thread::sleep(Duration::from_millis(10));
    }
    condition()
}

/// The output of a running hgl. Each stream is read on a thread of its own as it comes, so
/// that hgl can fill neither pipe while the test waits on the other.
pub struct Heard {
    stdout: Option<JoinHandle<Vec<u8>>>,
    lines: Receiver<Vec<u8>>,
    stderr: Vec<u8>,
}

impl Heard {
    /// Takes the piped streams of `hgl`; its standard output may be piped or not.
    pub fn of(hgl: &mut Child) -> Self {
        let stdout = hgl.stdout.take().map(|mut stdout| {
            std::thread::spawn(move || {
                let mut all = Vec::new();
                stdout.read_to_end(&mut all).unwrap();
                all
            })
        });
        let mut stderr = BufReader::new(hgl.stderr.take().expect("standard error is piped"));
        let (send, lines) = channel();
        std::thread::spawn(move || {
            loop {
                let mut line = Vec::new();
                let read = stderr.read_until(b'\n', &mut line);
                if matches!(read, Ok(0) | Err(_)) || send.send(line).is_err() {
                    break;
                }
            }
        });
        Heard {
            stdout,
            lines,
            stderr: Vec::new(),
        }
    }

    /// Waits for the line that has `notice`. False where hgl ends without it, or it has not
    /// come within the limit for a hang.
    pub fn until(&mut self, notice: &str) -> bool {
        let deadline = Instant::now() + HANG;
        loop {
            // Looked at for each line: one that is queued is given even with no time left.
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            let Ok(line) = self.lines.recv_timeout(left) else {
                return false;
            };
            let found = text(&line).contains(notice);
            self.stderr.extend(line);
            if found {
                return true;
            }
        }
    }

    /// Waits for `hgl` to end, and gives all that it wrote.
    pub fn ended(mut self, mut hgl: Child) -> Output {
        self.stderr.extend(self.lines.iter().flatten());
        let stdout = self.stdout.map(|reader| reader.join().unwrap());
        Output {
            status: hgl.wait().unwrap(),
            stdout: stdout.unwrap_or_default(),
            stderr: self.stderr,
        }
    }
}
