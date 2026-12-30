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

// None for ordinary check-lists, where Cargo shares the terminal's group.
static GROUPS: Mutex<Option<Groups>> = Mutex::new(None);

/// Only the packed commands install an interrupt handler.
pub(crate) fn watch() -> Result<()> {
    *GROUPS.lock().unwrap() = Some(Groups::default());
    ctrlc::set_handler(|| {
        {
            let mut groups = GROUPS.lock().unwrap();
            let groups = groups.as_mut().unwrap();
            groups.stop_deadline = Some(Instant::now() + GRACE);
            groups.signal_active(Signal::TERM, kill_process_group, &mut io::stderr());
        }
        // A leader ignoring TERM can still be blocking waitid. Leave
        // the registry unlocked so cooperative groups can be reaped.
        sleep(GRACE);
        let groups = GROUPS.lock().unwrap();
        groups
            .as_ref()
            .unwrap()
            .signal_active(Signal::KILL, kill_process_group, &mut io::stderr());
    })?;
    Ok(())
}

/// Whether the packed step received a stop, even if a worker exited cleanly.
pub(crate) fn stopped() -> bool {
    GROUPS
        .lock()
        .unwrap()
        .as_ref()
        .is_some_and(|groups| groups.stop_deadline.is_some())
}

/// The SDK launcher starts its harness in a separate group. Forward TERM
/// and let it finish its own escalation and reaping before it exits.
pub(super) fn spawn_sdk(command: &mut Command) -> std::io::Result<Child> {
    start(command, Escalation::Sdk)
}

/// Supervise a command whose workers share its process group.
pub(crate) fn spawn(command: &mut Command) -> std::io::Result<Child> {
    start(command, Escalation::Launcher)
}

/// Wait within the change-test budget, then kill and reap the test's group.
pub(crate) fn wait_until(child: Child, deadline: Instant) -> Result<Option<ExitStatus>> {
    let group = Pid::from_child(&child);
    loop {
        let ended = rustix::io::retry_on_intr(|| {
            waitid(
                WaitId::Pid(group),
                WaitIdOptions::EXITED | WaitIdOptions::NOWAIT | WaitIdOptions::NOHANG,
            )
        })?;
        if ended.is_some() || stopped() {
            return wait(child).map(Some);
        }
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            let killed = group_operation(
                group,
                "KILL",
                kill_process_group(group, Signal::KILL),
                &mut io::stderr(),
            )?;
            let status = wait(child)?;
            // Killing descendants or signaling an already exited leader
            // does not turn the leader's ordinary exit into a timeout.
            return Ok((!killed || status.signal() != Some(9)).then_some(status));
        }
        sleep(remaining.min(Duration::from_millis(5)));
    }
}

/// Register a new group without a window in which a stop could miss it.
fn start(command: &mut Command, owner: Escalation) -> std::io::Result<Child> {
    let mut groups = GROUPS.lock().unwrap();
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

/// Keep the PID reserved until it is no longer a cancellation target.
pub(crate) fn wait(mut child: Child) -> Result<ExitStatus> {
    if GROUPS.lock().unwrap().is_none() {
        return Ok(child.wait()?);
    }
    let group = Pid::from_child(&child);
    let ended = rustix::io::retry_on_intr(|| {
        waitid(
            WaitId::Pid(group),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        )
    })?;
    let (status, stop_deadline) = {
        let mut groups = GROUPS.lock().unwrap();
        let groups = groups.as_mut().unwrap();
        // Signal a failed build before reaping its leader, while its
        // process group ID is still reserved. Cancellation already sent TERM.
        if groups.stop_deadline.is_none() && ended.and_then(|s| s.exit_status()) != Some(0) {
            let _ = group_operation(
                group,
                "TERM",
                kill_process_group(group, Signal::TERM),
                &mut io::stderr(),
            );
        }
        groups.active.retain(|(pid, _)| *pid != group);
        (child.wait()?, groups.stop_deadline)
    };
    finish_wait(status, stopped, || {
        if status.success() && stop_deadline.is_none() {
            return Ok(());
        }
        let tick = Duration::from_secs(1) / u32::try_from(rustix::param::clock_ticks_per_second())?;
        drain(
            group,
            stop_deadline.unwrap_or_else(|| Instant::now() + GRACE),
            |escalate| {
                if escalate {
                    kill_process_group(group, Signal::KILL)
                } else {
                    test_kill_process_group(group)
                }
            },
            stopped,
            || sleep(tick),
        )
    })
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
fn drain(
    group: Pid,
    deadline: Instant,
    mut poll: impl FnMut(bool) -> rustix::io::Result<()>,
    stopped: impl Fn() -> bool,
    mut pause: impl FnMut(),
) -> Result<()> {
    loop {
        let now = Instant::now();
        let escalate = now >= deadline;
        let operation = if escalate { "KILL" } else { "probe" };
        let result = poll(escalate);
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
    use std::os::unix::process::ExitStatusExt;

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
