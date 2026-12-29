//! The test executables of one command while they run: each is started,
//! held to its own time limit and waited for here, and an interrupt of the
//! command ends them all (TST-17).

use std::io;
use std::process::{Command, ExitStatus, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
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

/// What a launch with a limit asks of the system. The methods given here are
/// the real ones; a test puts its own in their place.
trait Threads {
    /// Starts a thread, or says why the system refuses one.
    fn spawn(&self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
        // Unlike `std::thread::spawn`, a builder does not panic.
        std::thread::Builder::new().spawn(work).map(drop)
    }

    /// What a thread waits for an executable's end with. It blocks until
    /// then and needs no signal: `hgl` may have been started with SIGCHLD
    /// blocked.
    fn waiter(&self) -> impl FnOnce(&SharedChild) -> io::Result<ExitStatus> + Send + 'static {
        SharedChild::wait
    }

    /// Waits for what a thread sends, up to `limit`.
    fn receive<T>(&self, sent: &Receiver<T>, limit: Duration) -> Result<T, RecvTimeoutError> {
        sent.recv_timeout(limit)
    }
}

/// The system's own threads and clock.
struct System;

impl Threads for System {}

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
    finish_on(&System, command, limit, &stop.cloned().unwrap_or_default())
}

/// [`finish`] for one of `runs`, on the threads of `threads`.
fn finish_on(
    threads: &impl Threads,
    command: &mut Command,
    limit: Option<Duration>,
    runs: &TestRuns,
) -> io::Result<(Output, bool)> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let Some(child) = runs.start(|| SharedChild::spawn(command))? else {
        until_exit();
    };
    let stderr = child.take_stderr().expect("piped by the caller");
    let finished = wait(threads, &child, limit, stderr);
    if finished.is_err() {
        // A failed wait must not leave the executable behind.
        let _ = child.kill();
        let _ = child.wait();
    }
    runs.leave(&child);
    if runs.stopping() {
        // The stop may be what ended it, which is no outcome of the test.
        until_exit();
    }
    finished
}

/// Waits for `child` to end, and gives what it printed and how it ended,
/// and whether that was here, once `limit` had passed. An error can leave
/// it running.
fn wait(
    threads: &impl Threads,
    child: &Arc<SharedChild>,
    limit: Option<Duration>,
    mut stderr: impl io::Read + Send + 'static,
) -> io::Result<(Output, bool)> {
    // What it prints is read as it runs, so that it never waits on a full
    // pipe. With no limit this thread can read it before it waits.
    let mut read = move || {
        let mut printed = Vec::new();
        let _ = stderr.read_to_end(&mut printed);
        printed
    };
    let output = |status, stderr| Output {
        status,
        stdout: Vec::new(),
        stderr,
    };
    let Some(limit) = limit else {
        let printed = read();
        return Ok((output(child.wait()?, printed), false));
    };
    let (print, printed) = channel();
    threads.spawn(move || drop(print.send(read())))?;
    // A thread of its own waits for the end, and this one for the limit.
    let (end, ended) = channel();
    let waited = Arc::clone(child);
    let wait = threads.waiter();
    threads.spawn(move || drop(end.send(wait(&waited))))?;
    let status = match threads.receive(&ended, limit) {
        Ok(status) => status?,
        Err(RecvTimeoutError::Disconnected) => return Err(io::Error::other("its wait was lost")),
        Err(RecvTimeoutError::Timeout) => match child.try_wait()? {
            Some(status) => status,
            None => {
                // It may have ended by itself since.
                let _ = child.kill();
                // TST-17: timeout discards stderr. A helper may still
                // hold the pipe open after the executable is reaped.
                return Ok((output(child.wait()?, Vec::new()), true));
            }
        },
    };
    Ok((output(status, printed.recv().unwrap_or_default()), false))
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
    use std::cell::{Cell, RefCell};
    use std::fs::File;
    use std::io::Write as _;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::Sender;
    use std::thread::{Scope, ScopedJoinHandle};

    use nix::errno::Errno;
    use nix::sys::signal::{SigSet, SigmaskHow, Signal};
    use nix::sys::wait::{WaitPidFlag, waitpid};
    use nix::unistd::Pid;

    use super::*;

    /// A new named pipe in `directory`.
    fn pipe(directory: &Path) -> PathBuf {
        let pipe = directory.join("pipe");
        let made = Command::new("mkfifo").arg(&pipe).status().unwrap();
        assert!(made.success());
        pipe
    }

    /// A process that runs until it is ended: nothing writes to its pipe.
    fn endless(directory: &Path) -> Command {
        let mut command = Command::new("cat");
        command.arg(pipe(directory));
        command
    }

    /// Whether the system has no such child of this process: one that was
    /// waited for, and not one that ended only.
    fn reaped(id: u32) -> bool {
        let process = Pid::from_raw(id.cast_signed());
        waitpid(process, Some(WaitPidFlag::WNOHANG)) == Err(Errno::ECHILD)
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
        // Only the stop waited for it.
        assert!(reaped(active.running[0].id()));
    }

    /// Refuses the thread that comes after `allowed` others.
    struct Refusing<'a> {
        allowed: Cell<usize>,
        runs: &'a TestRuns,
        /// The executables registered as a thread was refused.
        registered: RefCell<Vec<u32>>,
    }

    impl Threads for Refusing<'_> {
        fn spawn(&self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
            if let Some(left) = self.allowed.get().checked_sub(1) {
                self.allowed.set(left);
                return System.spawn(work);
            }
            let running = self
                .runs
                .lock()
                .running
                .iter()
                .map(|child| child.id())
                .collect();
            self.registered.replace(running);
            Err(io::Error::other("no thread is left"))
        }
    }

    /// TST-17: a launch that the system gives no thread to wait with is an
    /// error, and leaves no executable running past its limit.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn a_refused_thread_leaves_no_executable() {
        // The one that reads what it prints, then the one that waits.
        for allowed in [0, 1] {
            let directory = tempfile::tempdir().unwrap();
            let runs = TestRuns::default();
            let threads = Refusing {
                allowed: Cell::new(allowed),
                runs: &runs,
                registered: RefCell::default(),
            };
            let mut command = endless(directory.path());
            let finished = finish_on(&threads, &mut command, Some(Duration::MAX), &runs);
            assert_eq!(finished.unwrap_err().to_string(), "no thread is left");
            assert!(runs.lock().running.is_empty());
            let registered = threads.registered.take();
            assert!(
                matches!(registered[..], [id] if reaped(id)),
                "{registered:?}"
            );
        }
    }

    /// TST-17: the helper holds a copy of the executable's stderr until
    /// released. Only the executable is killed and reaped on timeout.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn timeout_does_not_wait_for_a_helpers_stderr() {
        struct Expired;
        impl Threads for Expired {
            fn receive<T>(&self, _: &Receiver<T>, _: Duration) -> Result<T, RecvTimeoutError> {
                Err(RecvTimeoutError::Timeout)
            }
        }
        let (reader, writer) = io::pipe().unwrap();
        let mut helper = Command::new("sh")
            .args(["-c", "echo ready; read release"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(writer.try_clone().unwrap())
            .spawn()
            .unwrap();
        let mut ready = [0; 6];
        io::Read::read_exact(&mut helper.stdout.take().unwrap(), &mut ready).unwrap();
        let directory = tempfile::tempdir().unwrap();
        let child = Arc::new(SharedChild::spawn(endless(directory.path()).stderr(writer)).unwrap());
        let id = child.id();
        let (send, received) = channel();
        std::thread::spawn(move || {
            let _ = send.send(wait(&Expired, &child, Some(Duration::ZERO), reader));
        });
        // Bound a regression so cleanup can still release and reap the helper.
        let result = received.recv_timeout(Duration::from_secs(30));
        let done = reaped(id);
        helper.stdin.take().unwrap().write_all(b"go\n").unwrap();
        assert!(helper.wait().unwrap().success());
        let (output, expired) = result.unwrap().unwrap();
        assert!(done && expired && output.stderr.is_empty());

        let mut normal = Command::new("sh");
        normal.args(["-c", "echo complete >&2"]);
        let (output, expired) = finish(&mut normal, Some(Duration::MAX), None).unwrap();
        assert!(!expired && output.status.success());
        assert_eq!(output.stderr, b"complete\n");
    }

    /// Threads whose limit never passes, whatever the clock says.
    struct Unlimited {
        /// Told as the wait for the executable's end is entered. It is gone
        /// once the launch waits for its limit without having asked for one.
        entered: Cell<Option<Sender<()>>>,
    }

    impl Threads for Unlimited {
        fn spawn(&self, work: impl FnOnce() + Send + 'static) -> io::Result<()> {
            System.spawn(move || {
                assert!(child_signal_blocked());
                work();
            })
        }

        fn waiter(&self) -> impl FnOnce(&SharedChild) -> io::Result<ExitStatus> + Send + 'static {
            let entered = self.entered.take().expect("one wait for each launch");
            let wait = System.waiter();
            move |child: &SharedChild| {
                assert!(child.try_wait()?.is_none(), "it ended before the wait");
                entered.send(()).unwrap();
                wait(child)
            }
        }

        fn receive<T>(&self, sent: &Receiver<T>, _: Duration) -> Result<T, RecvTimeoutError> {
            drop(self.entered.take());
            sent.recv().map_err(|_| RecvTimeoutError::Disconnected)
        }
    }

    /// Whether this thread has SIGCHLD blocked.
    fn child_signal_blocked() -> bool {
        SigSet::thread_get_mask().unwrap().contains(Signal::SIGCHLD)
    }

    /// Runs `body` with SIGCHLD blocked in every thread of its process, as
    /// where a supervisor started `hgl` so. The signal goes to any thread
    /// that takes it, so the test named `test` runs again in a process of
    /// its own: that has the signals blocked that this thread has.
    fn with_child_signal_blocked(test: &str, body: impl FnOnce()) {
        if child_signal_blocked() {
            return body();
        }
        // The test program names a test without the crate.
        let (_, module) = module_path!().split_once("::").unwrap();
        let mut again = Command::new(std::env::current_exe().unwrap());
        again
            .args(["--include-ignored", "--exact"])
            .arg(format!("{module}::{test}"))
            .stdout(Stdio::piped());
        let before = SigSet::from(Signal::SIGCHLD)
            .thread_swap_mask(SigmaskHow::SIG_BLOCK)
            .unwrap();
        let started = again.spawn();
        before.thread_set_mask().unwrap();
        let output = started.unwrap().wait_with_output().unwrap();
        let printed = String::from_utf8_lossy(&output.stdout);
        assert!(output.status.success(), "{printed}");
        assert!(printed.contains("1 passed"), "{printed}");
    }

    /// An executable of `runs` that is held, and is waited for with a limit
    /// that never passes.
    struct Held {
        id: u32,
        /// A byte written here lets the executable end by itself.
        release: File,
        /// What [`finish_on`] gives, if it returns.
        finished: Receiver<io::Result<(Output, bool)>>,
    }

    /// Launches one, and returns once its blocking wait was entered. It fails
    /// where the launch waits in another way.
    fn held(directory: &Path, runs: &TestRuns) -> Held {
        let pipe = pipe(directory);
        // Open for both, so that a byte written stays until it is read.
        let release = File::options().read(true).write(true).open(&pipe).unwrap();
        let mut command = Command::new("head");
        command.args(["-c", "1"]).arg(pipe);
        let (enter, entered) = channel();
        let (finish, finished) = channel();
        let launched = runs.clone();
        // Not a scope's: after a stop it does not return.
        std::thread::spawn(move || {
            let threads = Unlimited {
                entered: Cell::new(Some(enter)),
            };
            let limit = Some(Duration::MAX);
            let _ = finish.send(finish_on(&threads, &mut command, limit, &launched));
        });
        entered.recv().expect("the launch enters its blocking wait");
        let id = runs.lock().running[0].id();
        Held {
            id,
            release,
            finished,
        }
    }

    /// TST-17, #3697: with SIGCHLD blocked, a limited executable that ends
    /// is found to have ended, and not at its limit: that never passes.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn a_blocked_child_signal_does_not_hide_an_end() {
        with_child_signal_blocked("a_blocked_child_signal_does_not_hide_an_end", || {
            let directory = tempfile::tempdir().unwrap();
            let runs = TestRuns::default();
            let mut held = held(directory.path(), &runs);
            held.release.write_all(b"\n").unwrap();
            let (output, timed_out) = held.finished.recv().unwrap().unwrap();
            assert!(output.status.success() && !timed_out, "{output:?}");
            assert!(runs.lock().running.is_empty());
            assert!(reaped(held.id));
        });
    }

    /// TST-17, #3697: with SIGCHLD blocked, a stop ends and reaps a limited
    /// executable before its limit: that never passes.
    #[cfg_attr(not(feature = "nightly"), ignore = "nightly: process")]
    #[test]
    fn a_blocked_child_signal_does_not_hold_up_a_stop() {
        with_child_signal_blocked("a_blocked_child_signal_does_not_hold_up_a_stop", || {
            let directory = tempfile::tempdir().unwrap();
            let runs = TestRuns::default();
            let held = held(directory.path(), &runs);
            runs.request();
            runs.end();
            assert!(reaped(held.id));
            // The launch gives no outcome of a test that was stopped.
            assert!(held.finished.try_recv().is_err());
        });
    }
}
