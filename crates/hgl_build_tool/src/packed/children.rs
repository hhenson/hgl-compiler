//! Forward cancellation of a packed step to its active process groups.
//! In particular the SDK supervisor must get TERM to stop its own workers.

use std::io::{self, Write};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, ExitStatus};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, kill_process_group, test_kill_process_group, waitid,
};
use wait4::Wait4;

use crate::Result;

// Match the SDK launcher's grace period for Ninja to stop its own builds.
const GRACE: Duration = Duration::from_secs(5);

/// Who escalates TERM to KILL for the active work.
enum Escalation {
    Launcher,
    Sdk,
}

#[derive(Default)]
struct Groups {
    active: Vec<(Pid, Escalation)>,
    stop_deadline: Option<Instant>,
}

impl Groups {
    fn signal_active(
        &self,
        signal: Signal,
        mut send: impl FnMut(Pid, Signal) -> rustix::io::Result<()>,
        diagnostics: &mut impl Write,
    ) {
        for &(group, ref owner) in &self.active {
            if signal == Signal::KILL && matches!(owner, Escalation::Sdk) {
                continue;
            }
            let _ = group_operation(group, signal_name(signal), send(group, signal), diagnostics);
        }
    }
}

fn signal_name(signal: Signal) -> &'static str {
    if signal == Signal::TERM {
        "TERM"
    } else {
        "KILL"
    }
}

// Keep the diagnostic best-effort so even a closed stderr cannot stop cancellation.
fn group_operation(
    group: Pid,
    operation: &str,
    result: rustix::io::Result<()>,
    diagnostics: &mut impl Write,
) -> rustix::io::Result<bool> {
    match result {
        Ok(()) => Ok(true),
        Err(Errno::SRCH) => Ok(false),
        Err(error) => {
            let _ = writeln!(
                diagnostics,
                "packed process group {}: {operation}: {error}",
                group.as_raw_pid()
            );
            Err(error)
        }
    }
}

/// The process groups of a step. A test has a registry of its own.
// None for ordinary check-lists, where Cargo shares the terminal's group.
struct Registry(Mutex<Option<Groups>>);

static GROUPS: Registry = Registry(Mutex::new(None));

/// Only the packed commands install an interrupt handler.
pub(crate) fn watch() -> Result<()> {
    *GROUPS.0.lock().unwrap() = Some(Groups::default());
    ctrlc::set_handler(|| {
        {
            let mut groups = GROUPS.0.lock().unwrap();
            let groups = groups.as_mut().unwrap();
            groups.stop_deadline = Some(Instant::now() + GRACE);
            groups.signal_active(Signal::TERM, kill_process_group, &mut io::stderr());
        }
        // A leader ignoring TERM can still be blocking waitid. Leave
        // the registry unlocked so cooperative groups can be reaped.
        sleep(GRACE);
        let groups = GROUPS.0.lock().unwrap();
        groups
            .as_ref()
            .unwrap()
            .signal_active(Signal::KILL, kill_process_group, &mut io::stderr());
    })?;
    Ok(())
}

/// Whether the packed step received a stop, even if a worker exited cleanly.
pub(crate) fn stopped() -> bool {
    GROUPS.stopped()
}

/// The SDK launcher starts its harness in a separate group. Forward TERM
/// and let it finish its own escalation and reaping before it exits.
pub(super) fn spawn_sdk(command: &mut Command) -> std::io::Result<Child> {
    GROUPS.start(command, Escalation::Sdk)
}

/// Supervise a command whose workers share its process group.
pub(crate) fn spawn(command: &mut Command) -> std::io::Result<Child> {
    GROUPS.start(command, Escalation::Launcher)
}

/// Wait until the child ends or `expired` says that its time is over, then
/// kill and reap the test's group. None where the limit stopped the child.
pub(crate) fn wait_until(child: Child, expired: impl Fn() -> bool) -> Result<Option<ExitStatus>> {
    GROUPS.wait_until(child, expired)
}

/// Keep the PID reserved until it is no longer a cancellation target.
pub(crate) fn wait(child: Child) -> Result<ExitStatus> {
    GROUPS.wait(child)
}

/// [`wait`], with the processor time of the child and of the descendants that
/// it waited for. A child that a stop ended has its time beside the error.
pub(crate) fn wait_timed(child: Child) -> (Result<ExitStatus>, Option<Duration>) {
    let mut cpu = None;
    let status = GROUPS.reap(child, false, &mut cpu, |group, stop| {
        GROUPS.see_gone(group, stop)
    });
    (status, cpu)
}

/// Whether the group's leader has ended. It stays unreaped, so its process
/// group ID is still reserved.
fn leader_ended(group: Pid) -> rustix::io::Result<bool> {
    rustix::io::retry_on_intr(|| {
        waitid(
            WaitId::Pid(group),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG,
        )
    })
    .map(|ended| ended.is_some())
}

/// Whether KILL reached a member of the group. macOS answers EPERM, not
/// ESRCH, where every member has ended and one is not yet reaped. With an
/// ended leader that is no error yet: [`drain`] then has to see the group go.
fn killed(
    group: Pid,
    result: rustix::io::Result<()>,
    leader_ended: impl FnOnce() -> rustix::io::Result<bool>,
) -> rustix::io::Result<bool> {
    if result == Err(Errno::PERM) && leader_ended()? {
        return Ok(false);
    }
    group_operation(group, "KILL", result, &mut io::stderr())
}

impl Registry {
    fn stopped(&self) -> bool {
        self.0
            .lock()
            .unwrap()
            .as_ref()
            .is_some_and(|groups| groups.stop_deadline.is_some())
    }

    /// Register a new group without a window in which a stop could miss it.
    fn start(&self, command: &mut Command, owner: Escalation) -> std::io::Result<Child> {
        let mut groups = self.0.lock().unwrap();
        let Some(groups) = groups.as_mut() else {
            return command.spawn();
        };
        if groups.stop_deadline.is_some() {
            return Err(std::io::Error::other("packed tests interrupted"));
        }
        let child = command.process_group(0).spawn()?;
        groups.active.push((Pid::from_child(&child), owner));
        Ok(child)
    }

    fn wait_until(&self, child: Child, expired: impl Fn() -> bool) -> Result<Option<ExitStatus>> {
        let kill = |group| kill_process_group(group, Signal::KILL);
        self.wait_until_with(child, expired, kill, |group, stop| {
            self.see_gone(group, stop)
        })
    }

    /// [`Self::wait_until`] with the KILL and the look at the
    /// rest of the group, [`Self::see_gone`], as values.
    fn wait_until_with(
        &self,
        child: Child,
        expired: impl Fn() -> bool,
        kill: impl FnOnce(Pid) -> rustix::io::Result<()>,
        see_gone: impl FnOnce(Pid, Option<Instant>) -> Result<()>,
    ) -> Result<Option<ExitStatus>> {
        let group = Pid::from_child(&child);
        loop {
            if leader_ended(group)? || self.stopped() {
                return self.wait(child).map(Some);
            }
            if expired() {
                let killed = killed(group, kill(group), || leader_ended(group))?;
                // A KILL that reached nobody shows nothing about the others,
                // however the leader ended.
                let status = self.reap(child, !killed, &mut None, see_gone)?;
                // Killing descendants or signaling an already exited leader
                // does not turn the leader's ordinary exit into a timeout.
                return Ok((!killed || status.signal() != Some(9)).then_some(status));
            }
            sleep(Duration::from_millis(5));
        }
    }

    fn wait(&self, child: Child) -> Result<ExitStatus> {
        self.reap(child, false, &mut None, |group, stop| {
            self.see_gone(group, stop)
        })
    }

    /// Reap the leader. See the rest of its group go where the leader failed,
    /// where a stop came, and always with `verify`. `cpu` takes the leader's
    /// processor time once it is reaped, also where an error follows.
    fn reap(
        &self,
        child: Child,
        verify: bool,
        cpu: &mut Option<Duration>,
        see_gone: impl FnOnce(Pid, Option<Instant>) -> Result<()>,
    ) -> Result<ExitStatus> {
        let group = Pid::from_child(&child);
        // Unlike `Child::wait` this also gives what the one child used.
        let reap = || -> Result<ExitStatus> {
            let ended = child.wait4()?;
            *cpu = Some(ended.rusage.utime + ended.rusage.stime);
            Ok(ended.status)
        };
        if !verify && self.0.lock().unwrap().is_none() {
            return reap();
        }
        let ended = rustix::io::retry_on_intr(|| {
            waitid(
                WaitId::Pid(group),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
            )
        })?;
        let (status, stop_deadline) = {
            let mut groups = self.0.lock().unwrap();
            let stop_deadline = groups.as_ref().and_then(|groups| groups.stop_deadline);
            // Signal a failed build before reaping its leader, while its
            // process group ID is still reserved. Cancellation already sent TERM.
            if stop_deadline.is_none() && ended.and_then(|s| s.exit_status()) != Some(0) {
                let result = kill_process_group(group, Signal::TERM);
                // The leader has ended, so on macOS EPERM can mean that no
                // member lives. `drain` reports a group that does not end.
                if result != Err(Errno::PERM) {
                    let _ = group_operation(group, "TERM", result, &mut io::stderr());
                }
            }
            if let Some(groups) = groups.as_mut() {
                groups.active.retain(|(pid, _)| *pid != group);
            }
            (reap()?, stop_deadline)
        };
        finish_wait(
            status,
            || self.stopped(),
            || {
                if !verify && status.success() && stop_deadline.is_none() {
                    return Ok(());
                }
                see_gone(group, stop_deadline)
            },
        )
    }

    /// Wait until no member of the group is left. After its grace period,
    /// which a stop has begun already, the rest is killed.
    fn see_gone(&self, group: Pid, stop_deadline: Option<Instant>) -> Result<()> {
        drain(
            group,
            stop_deadline.unwrap_or_else(|| Instant::now() + GRACE),
            Instant::now,
            |escalate| {
                if escalate {
                    kill_process_group(group, Signal::KILL)
                } else {
                    test_kill_process_group(group)
                }
            },
            || self.stopped(),
            tick,
        )
    }
}

/// The pause between two looks at a group: a tick of the system's clock.
fn tick() {
    let ticks = u32::try_from(rustix::param::clock_ticks_per_second()).expect("clock ticks");
    sleep(Duration::from_secs(1) / ticks);
}

/// Report an interruption even if the process group has already exited.
fn finish_wait(
    status: ExitStatus,
    stopped: impl FnOnce() -> bool,
    drain: impl FnOnce() -> Result<()>,
) -> Result<ExitStatus> {
    let drained = drain();
    // The stop handler can run after the leader exits, while its group drains.
    if stopped() {
        return Err("packed tests interrupted".into());
    }
    drained?;
    Ok(status)
}

/// A failed leader can leave hgl or Ninja using its slots and writing
/// the log. Hold the slots until the last process in the group has gone.
///
/// On macOS a group whose members have all ended answers EPERM until the
/// last is reaped, and ESRCH from then on. So EPERM alone does not say that
/// a member lives: poll on, and report it only if it lasts to the end.
fn drain(
    group: Pid,
    deadline: Instant,
    mut now: impl FnMut() -> Instant,
    mut poll: impl FnMut(bool) -> rustix::io::Result<()>,
    stopped: impl Fn() -> bool,
    mut pause: impl FnMut(),
) -> Result<()> {
    loop {
        let now = now();
        let escalate = now >= deadline;
        let operation = if escalate { "KILL" } else { "probe" };
        let result = poll(escalate);
        if result == Err(Errno::PERM) && now < deadline + GRACE && !stopped() {
            pause();
            continue;
        }
        if !group_remains(group, operation, result, stopped(), &mut io::stderr())? {
            return Ok(());
        }
        // Refuse to start the next build if the group still hasn't exited.
        if now >= deadline + GRACE {
            return Err("packed process group did not exit".into());
        }
        pause();
    }
}

fn group_remains(
    group: Pid,
    operation: &str,
    result: rustix::io::Result<()>,
    stopping: bool,
    diagnostics: &mut impl Write,
) -> rustix::io::Result<bool> {
    match group_operation(group, operation, result, diagnostics) {
        // During cancellation, leave the interruption as the primary error.
        Err(Errno::PERM) if stopping => Ok(false),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::io::{BufRead, BufReader};
    use std::process::Stdio;

    /// The one real stop. The child says that it runs, and the test then says
    /// that its time is over. `cat` and `wait` have no end of their own.
    #[test]
    fn a_child_at_the_limit_is_stopped_with_its_whole_group() -> Result<()> {
        let registry = Registry(Mutex::new(Some(Groups::default())));
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "exec 3<&0\ncat <&3 &\necho ready\nwait"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped());
        let mut child = registry.start(&mut command, Escalation::Launcher)?;
        let _held_open = child.stdin.take();
        let mut said = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut said)?;
        assert_eq!(said, "ready\n");
        let group = Pid::from_child(&child);
        assert_eq!(test_kill_process_group(group), Ok(()));
        assert_eq!(registry.wait_until(child, || true)?, None);
        assert_eq!(test_kill_process_group(group), Err(Errno::SRCH));
        assert!(
            registry
                .0
                .lock()
                .unwrap()
                .as_ref()
                .unwrap()
                .active
                .is_empty()
        );
        Ok(())
    }

    /// A leader that passes just before a denied KILL proves nothing about its
    /// group. The leader is real. The answers of its group and the clock are not.
    #[test]
    fn after_a_denied_kill_the_group_must_go_though_its_leader_passed() -> Result<()> {
        let registry = Registry(Mutex::new(Some(Groups::default())));
        let mut leader = Command::new("cat");
        leader.stdin(Stdio::piped()).stdout(Stdio::null());
        let mut child = registry.start(&mut leader, Escalation::Launcher)?;
        let group = Pid::from_child(&child);
        let input = Cell::new(child.stdin.take());
        let mut probes = [Ok(()), Err(Errno::PERM), Err(Errno::SRCH)].into_iter();
        let status = registry.wait_until_with(
            child,
            || {
                // `cat` ends between the look at it and the KILL.
                drop(input.take());
                let options = WaitIdOptions::EXITED | WaitIdOptions::NOWAIT;
                rustix::io::retry_on_intr(|| waitid(WaitId::Pid(group), options)).unwrap();
                true
            },
            |_| Err(Errno::PERM),
            |_, _| drained(|_| probes.next().unwrap()).0,
        )?;
        assert!(status.is_some_and(|status| status.success()), "{status:?}");
        assert_eq!(probes.next(), None, "nobody saw the group go");
        Ok(())
    }

    /// Drain with a clock that each pause moves by a second.
    fn drained(mut poll: impl FnMut(bool) -> rustix::io::Result<()>) -> (Result<()>, Duration) {
        let start = Instant::now();
        let clock = Cell::new(start);
        let result = drain(
            Pid::from_raw(101).unwrap(),
            start + GRACE,
            || clock.get(),
            &mut poll,
            || false,
            || clock.set(clock.get() + Duration::from_secs(1)),
        );
        (result, clock.get() - start)
    }

    /// #4701: macOS answers so while an ended member is not yet reaped.
    #[test]
    fn a_denied_probe_waits_for_the_group_to_go() {
        let mut results = [Err(Errno::PERM), Err(Errno::PERM), Err(Errno::SRCH)].into_iter();
        let (result, took) = drained(|_| results.next().unwrap());
        result.unwrap();
        assert_eq!(took, Duration::from_secs(2));
        assert_eq!(results.next(), None);
    }

    /// EPERM that lasts can hide a live member, so it stays an error.
    #[test]
    fn a_group_that_stays_denied_is_an_error() {
        let mut kills = 0;
        let (result, took) = drained(|escalate| {
            kills += u32::from(escalate);
            Err(Errno::PERM)
        });
        assert_eq!(result.unwrap_err().to_string(), Errno::PERM.to_string());
        assert_eq!(took, GRACE * 2);
        assert!(kills > 0);
    }

    #[test]
    fn a_denied_kill_is_an_error_only_while_the_leader_lives() {
        let group = Pid::from_raw(101).unwrap();
        let denied = Err(Errno::PERM);
        assert_eq!(killed(group, denied, || Ok(true)), Ok(false));
        assert_eq!(killed(group, denied, || Ok(false)), Err(Errno::PERM));
        assert_eq!(killed(group, Ok(()), || unreachable!()), Ok(true));
        assert_eq!(
            killed(group, Err(Errno::SRCH), || unreachable!()),
            Ok(false)
        );
    }

    #[test]
    fn drain_observes_a_stop_between_polls() {
        let stopping = Cell::new(false);
        let mut results = [Ok(()), Err(Errno::PERM)].into_iter();
        let result = finish_wait(
            ExitStatus::from_raw(1 << 8),
            || stopping.get(),
            || {
                drain(
                    Pid::from_raw(101).unwrap(),
                    Instant::now() + GRACE,
                    Instant::now,
                    |_| results.next().unwrap(),
                    || stopping.get(),
                    || assert!(!stopping.replace(true)),
                )
            },
        );
        let error = result.unwrap_err();
        assert_eq!(error.to_string(), "packed tests interrupted");
        assert!(stopping.get());
        assert_eq!(results.next(), None);
    }

    #[test]
    fn denied_signal_still_reaches_the_other_group() {
        let first = Pid::from_raw(101).unwrap();
        let second = Pid::from_raw(102).unwrap();
        let groups = Groups {
            active: vec![
                (first, Escalation::Launcher),
                (second, Escalation::Launcher),
            ],
            ..Groups::default()
        };
        for (signal, name) in [(Signal::TERM, "TERM"), (Signal::KILL, "KILL")] {
            let mut sent = Vec::new();
            let mut diagnostics = Vec::new();
            groups.signal_active(
                signal,
                |group, signal| {
                    sent.push((group, signal));
                    if group == first {
                        Err(Errno::PERM)
                    } else {
                        Ok(())
                    }
                },
                &mut diagnostics,
            );
            assert_eq!(sent, [(first, signal), (second, signal)]);
            assert!(String::from_utf8(diagnostics).unwrap().contains(&format!(
                "packed process group 101: {name}: {}",
                Errno::PERM
            )));
        }
    }

    #[test]
    fn denied_drain_during_stop_leaves_the_interruption_as_the_error() {
        let group = Pid::from_raw(101).unwrap();
        for operation in ["probe", "KILL"] {
            let mut diagnostics = Vec::new();
            assert_eq!(
                group_remains(group, operation, Err(Errno::PERM), true, &mut diagnostics),
                Ok(false)
            );
            assert!(String::from_utf8(diagnostics).unwrap().contains(operation));
            assert_eq!(
                group_remains(group, operation, Err(Errno::PERM), false, &mut io::sink()),
                Err(Errno::PERM)
            );
        }
    }
}
