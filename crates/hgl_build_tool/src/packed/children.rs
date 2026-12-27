//! Forward cancellation of a packed step to its active process groups.
//! In particular the SDK supervisor must get TERM to stop its own workers.

use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus};
use std::sync::Mutex;
use std::thread::sleep;
use std::time::{Duration, Instant};

use rustix::io::Errno;
use rustix::process::{
    Pid, Signal, WaitId, WaitIdOptions, kill_process_group, test_kill_process_group, waitid,
};

use crate::Result;

// Match the SDK pool's grace period for Ninja to stop its own builds.
const GRACE: Duration = Duration::from_secs(5);

/// Who escalates TERM to KILL for the active work.
enum Escalation {
    Launcher,
    SdkPool,
}

#[derive(Default)]
struct Groups {
    active: Vec<(Pid, Escalation)>,
    stop_deadline: Option<Instant>,
}

// None for ordinary check-lists, where Cargo shares the terminal's group.
static GROUPS: Mutex<Option<Groups>> = Mutex::new(None);

/// Only the packed commands install an interrupt handler.
pub(super) fn watch() -> Result<()> {
    *GROUPS.lock().unwrap() = Some(Groups::default());
    ctrlc::set_handler(|| {
        {
            let mut groups = GROUPS.lock().unwrap();
            let groups = groups.as_mut().unwrap();
            groups.stop_deadline = Some(Instant::now() + GRACE);
            for &(group, _) in &groups.active {
                let _ = kill_process_group(group, Signal::TERM);
            }
        }
        // A leader ignoring TERM can still be blocking waitid. Leave
        // the registry unlocked so cooperative groups can be reaped.
        sleep(GRACE);
        let groups = GROUPS.lock().unwrap();
        for (group, owner) in &groups.as_ref().unwrap().active {
            if matches!(owner, Escalation::Launcher) {
                let _ = kill_process_group(*group, Signal::KILL);
            }
        }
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

/// The SDK pool starts cases in separate sessions. Forward TERM and let
/// the pool finish its own escalation and reaping before it exits.
pub(super) fn spawn_sdk_pool(command: &mut Command) -> std::io::Result<Child> {
    start(command, Escalation::SdkPool)
}

/// Supervise a command whose workers share its process group.
pub(crate) fn spawn(command: &mut Command) -> std::io::Result<Child> {
    start(command, Escalation::Launcher)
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
            let _ = kill_process_group(group, Signal::TERM);
        }
        groups.active.retain(|(pid, _)| *pid != group);
        (child.wait()?, groups.stop_deadline)
    };
    if !status.success() || stop_deadline.is_some() {
        drain(
            group,
            stop_deadline.unwrap_or_else(|| Instant::now() + GRACE),
        )?;
    }
    if stop_deadline.is_some() {
        return Err("packed tests interrupted".into());
    }
    Ok(status)
}

/// A failed leader can leave hgl or Ninja using its slots and writing
/// the log. Hold the slots until the last process in the group has gone.
fn drain(group: Pid, deadline: Instant) -> Result<()> {
    let tick = Duration::from_secs(1) / u32::try_from(rustix::param::clock_ticks_per_second())?;
    loop {
        let now = Instant::now();
        let result = if now < deadline {
            test_kill_process_group(group)
        } else {
            kill_process_group(group, Signal::KILL)
        };
        match result {
            Err(Errno::SRCH) => return Ok(()),
            Err(error) => return Err(error.into()),
            // Refuse to start the next build if cleanup cannot be verified.
            Ok(()) if now >= deadline + GRACE => {
                return Err("packed process group did not exit".into());
            }
            Ok(()) => sleep(tick),
        }
    }
}
