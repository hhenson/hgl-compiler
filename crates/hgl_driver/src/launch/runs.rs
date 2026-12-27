//! The test executables of one command while they run: each is started,
//! held to its own time limit and waited for here, and an interrupt of the
//! command ends them all (TST-17).

use std::io::{self, Read as _};
use std::process::{Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

// Unlike the standard library's child, one that a thread can end while
// another waits for it. It never signals a process already waited for.
use shared_child::SharedChild;

/// One command's test executables, shared with its interrupt handler. A
/// clone is another handle on the same ones.
#[derive(Clone, Default)]
pub struct TestRuns(Arc<Shared>);

/// What the handles of a [`TestRuns`] share.
#[derive(Default)]
struct Shared {
    /// Set once a stop is asked for, before the lock is waited for: no
    /// executable is let start after it.
    stopping: AtomicBool,
    /// Held only to look and to change. Nothing starts or is waited for
    /// under it, so that no launch holds up the time limit of another.
    active: Mutex<Active>,
    /// Told each time a start is over.
    started: Condvar,
}

/// The executables that a stop has to end.
#[derive(Default)]
struct Active {
    /// How many are being started, and are not in `running` yet.
    starting: usize,
    running: Vec<Arc<SharedChild>>,
}

impl TestRuns {
    /// Stops every test and exits the interrupted command. The workspace
    /// stays locked until the last executable has ended.
    pub fn stop(&self) -> ! {
        self.request();
        self.end();
        std::process::exit(130)
    }

    /// From here on nothing starts.
    fn request(&self) {
        self.0.stopping.store(true, Ordering::SeqCst);
    }

    /// Whether a stop was asked for.
    fn stopping(&self) -> bool {
        self.0.stopping.load(Ordering::SeqCst)
    }

    /// Ends each executable and waits for it, after [`TestRuns::request`].
    /// One that was already being started is ended once it has.
    fn end(&self) {
        let mut active = self.lock();
        loop {
            for child in &active.running {
                // It may have ended by itself already.
                let _ = child.kill();
            }
            if active.starting == 0 {
                break;
            }
            active = self
                .0
                .started
                .wait(active)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        let running = active.running.clone();
        drop(active);
        for child in running {
            let _ = child.wait();
        }
    }

    /// Starts an executable with `spawn`, or gives `None` where a stop was
    /// asked for before or meanwhile. The stop then ends what was started.
    fn start(
        &self,
        spawn: impl FnOnce() -> io::Result<SharedChild>,
    ) -> io::Result<Option<Arc<SharedChild>>> {
        {
            let mut active = self.lock();
            if self.stopping() {
                return Ok(None);
            }
            active.starting += 1;
        }
        let child = spawn().map(Arc::new);
        let mut active = self.lock();
        active.starting -= 1;
        active.running.extend(child.iter().cloned());
        self.0.started.notify_all();
        if self.stopping() {
            return Ok(None);
        }
        child.map(Some)
    }

    /// Takes out an executable that was waited for. It is found by its
    /// handle: another may have its process number by now.
    fn leave(&self, child: &Arc<SharedChild>) {
        self.lock()
            .running
            .retain(|running| !Arc::ptr_eq(running, child));
    }

    /// The executables, even where a thread died holding their lock.
    fn lock(&self) -> MutexGuard<'_, Active> {
        self.0
            .active
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Runs `command` to its end, and gives what it printed and how it
/// ended; or, where `limit` is given and the run is still going when it
/// passes, ends it and says so. Only this run's own process is ended.
/// Where `stop` was asked to stop it does not return: the command exits.
pub(super) fn finish(
    command: &mut Command,
    limit: Option<Duration>,
    stop: Option<&TestRuns>,
) -> io::Result<(Output, bool)> {
    if limit.is_none() && stop.is_none() {
        return command.output().map(|output| (output, false));
    }
    let runs = stop.cloned().unwrap_or_default();
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let Some(child) = runs.start(|| SharedChild::spawn(command))? else {
        until_exit();
    };
    let mut stderr = child.take_stderr().expect("piped above");
    // What it prints is read as it runs, so that it never waits on a full
    // pipe. With no limit this thread can read it before it waits.
    let mut read = move || {
        let mut printed = Vec::new();
        let _ = stderr.read_to_end(&mut printed);
        printed
    };
    let (reader, stderr) = if limit.is_some() {
        (Some(std::thread::spawn(read)), Vec::new())
    } else {
        (None, read())
    };
    let ended = wait(&child, limit);
    if ended.is_err() {
        // A failed wait must not leave the executable behind.
        let _ = child.kill();
        let _ = child.wait();
    }
    runs.leave(&child);
    if runs.stopping() {
        // The stop may be what ended it, which is no outcome of the test.
        until_exit();
    }
    let (status, timed_out) = ended?;
    let stderr = reader.map_or(stderr, |reader| reader.join().unwrap_or_default());
    let output = Output {
        status,
        stdout: Vec::new(),
        stderr,
    };
    Ok((output, timed_out))
}

/// Waits for `child` to end, and gives how it did and whether it was
/// ended here, once `limit` had passed.
fn wait(child: &Arc<SharedChild>, limit: Option<Duration>) -> io::Result<(ExitStatus, bool)> {
    let Some(limit) = limit else {
        return Ok((child.wait()?, false));
    };
    // A thread of its own waits for the end, so that the limit needs no
    // signal: `hgl` may have been started with SIGCHLD blocked.
    let (end, ended) = channel();
    let waited = Arc::clone(child);
    std::thread::spawn(move || end.send(waited.wait()));
    match ended.recv_timeout(limit) {
        Ok(status) => Ok((status?, false)),
        Err(RecvTimeoutError::Disconnected) => Err(io::Error::other("its wait was lost")),
        Err(RecvTimeoutError::Timeout) => {
            if let Some(status) = child.try_wait()? {
                return Ok((status, false));
            }
            // It may have ended by itself since.
            let _ = child.kill();
            Ok((child.wait()?, true))
        }
    }
}

/// Holds a thread that has nothing left to do until the stop exits the
/// command.
fn until_exit() -> ! {
    loop {
        std::thread::park();
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::path::Path;
    use std::sync::mpsc::Sender;
    use std::thread::{Scope, ScopedJoinHandle};

    use nix::errno::Errno;
    use nix::sys::wait::{WaitPidFlag, waitpid};
    use nix::unistd::Pid;

    use super::*;

    /// A process that runs until it is ended: nothing writes to its pipe.
    fn endless(directory: &Path) -> Command {
        let pipe = directory.join("pipe");
        if !pipe.exists() {
            let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
            assert!(made.success());
        }
        let mut command = Command::new("cat");
        command.arg(pipe);
        command
    }

    /// What [`TestRuns::start`] gives.
    type Started = io::Result<Option<Arc<SharedChild>>>;

    /// Begins a start in a thread of its own, and returns while it is
    /// going on. It gives what `spawn` does once the sender is told. One
    /// that holds the lock meanwhile fails here, and does not hang.
    fn paused_start<'scope>(
        scope: &'scope Scope<'scope, '_>,
        runs: &'scope TestRuns,
        spawn: impl FnOnce() -> io::Result<SharedChild> + Send + 'scope,
    ) -> (Sender<()>, ScopedJoinHandle<'scope, Started>) {
        let (begin, begun) = channel();
        let (release, released) = channel();
        let start = scope.spawn(move || {
            runs.start(|| {
                let free = runs.0.active.try_lock().is_ok();
                assert!(free, "started under the lock");
                begin.send(()).unwrap();
                released.recv().unwrap();
                spawn()
            })
        });
        begun.recv().expect("the start reaches its pause");
        (release, start)
    }

    /// TST-17: a launch is ended at its own limit while another is still
    /// being started. The start is over only after the limit was enforced.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn a_slow_start_does_not_hold_up_another_limit() {
        let directory = tempfile::tempdir().unwrap();
        let runs = TestRuns::default();
        std::thread::scope(|scope| {
            let (release, slow) =
                paused_start(scope, &runs, || Err(io::Error::other("it did not start")));
            let limit = Some(Duration::from_millis(1));
            let (_, timed_out) =
                finish(&mut endless(directory.path()), limit, Some(&runs)).unwrap();
            assert!(timed_out);
            assert!(runs.lock().running.is_empty());
            release.send(()).unwrap();
            assert!(slow.join().unwrap().is_err());
        });
    }

    /// TST-17: a limit that passes ends its own executable and not one
    /// that was running before it. That one ends by itself, as its input
    /// does; one that was sent a kill first cannot.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn a_limit_ends_only_its_own_executable() {
        let directory = tempfile::tempdir().unwrap();
        let runs = TestRuns::default();
        let sibling = runs
            .start(|| SharedChild::spawn(Command::new("cat").stdin(Stdio::piped())))
            .unwrap()
            .unwrap();
        let input = sibling.take_stdin().unwrap();
        let limit = Some(Duration::from_millis(1));
        let finished = finish(&mut endless(directory.path()), limit, Some(&runs));
        // The sibling is gone before anything is checked.
        drop(input);
        let ended = sibling.wait().unwrap();
        assert!(finished.unwrap().1);
        assert!(ended.success(), "the sibling was ended: {ended}");
        let running = &runs.lock().running;
        assert!(matches!(&running[..], [one] if Arc::ptr_eq(one, &sibling)));
    }

    /// TST-17, #2216: a stop asked for while an executable is being
    /// started lets no other start, and ends and reaps that one too.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn a_stop_during_a_start_ends_what_was_started() {
        let directory = tempfile::tempdir().unwrap();
        let runs = TestRuns::default();
        std::thread::scope(|scope| {
            let (release, starting) = paused_start(scope, &runs, || {
                SharedChild::spawn(&mut endless(directory.path()))
            });
            runs.request();
            let queued = runs.start(|| panic!("a queued executable was started"));
            assert!(queued.unwrap().is_none());
            let stop = scope.spawn(|| runs.end());
            release.send(()).unwrap();
            stop.join().unwrap();
            assert!(starting.join().unwrap().unwrap().is_none());
        });
        let active = runs.lock();
        assert_eq!((active.starting, active.running.len()), (0, 1));
        // Only the stop waited for it. The system no longer has it as a
        // child of this process, as it has one that ended and was not reaped.
        let process = Pid::from_raw(active.running[0].id().cast_signed());
        assert_eq!(
            waitpid(process, Some(WaitPidFlag::WNOHANG)),
            Err(Errno::ECHILD)
        );
    }
}
