//! Forward cancellation of a packed step to its active process groups.
//! In particular the SDK supervisor must get TERM to stop its own workers.

use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus};
use std::sync::Mutex;

use rustix::process::{Pid, Signal, WaitId, WaitIdOptions, kill_process_group, waitid};

use crate::Result;

#[derive(Default)]
struct Groups {
    active: Vec<Pid>,
    stopped: bool,
}

// None for ordinary check-lists, where Cargo shares the terminal's group.
static GROUPS: Mutex<Option<Groups>> = Mutex::new(None);

/// Only the packed commands install an interrupt handler.
pub(super) fn watch() -> Result<()> {
    *GROUPS.lock().unwrap() = Some(Groups::default());
    ctrlc::set_handler(|| {
        let mut groups = GROUPS.lock().unwrap();
        let groups = groups.as_mut().unwrap();
        groups.stopped = true;
        for &group in &groups.active {
            let _ = kill_process_group(group, Signal::TERM);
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
        .is_some_and(|groups| groups.stopped)
}

/// Start a new group without a window in which a stop could miss it.
pub(crate) fn spawn(command: &mut Command) -> std::io::Result<Child> {
    let mut groups = GROUPS.lock().unwrap();
    let Some(groups) = groups.as_mut() else {
        return command.spawn();
    };
    if groups.stopped {
        return Err(std::io::Error::other("packed tests interrupted"));
    }
    let child = command.process_group(0).spawn()?;
    groups.active.push(Pid::from_child(&child));
    Ok(child)
}

/// Keep the PID reserved until it is no longer a cancellation target.
pub(crate) fn wait(mut child: Child) -> Result<ExitStatus> {
    if GROUPS.lock().unwrap().is_none() {
        return Ok(child.wait()?);
    }
    let group = Pid::from_child(&child);
    rustix::io::retry_on_intr(|| {
        waitid(
            WaitId::Pid(group),
            WaitIdOptions::EXITED | WaitIdOptions::NOWAIT,
        )
    })?;
    let mut groups = GROUPS.lock().unwrap();
    let groups = groups.as_mut().unwrap();
    groups.active.retain(|pid| *pid != group);
    let status = child.wait()?;
    if groups.stopped {
        return Err("packed tests interrupted".into());
    }
    Ok(status)
}
