//! Shared workspace and Bash setup for the Unix release script tests.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The workspace root, two levels above this crate.
pub(super) fn workspace() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The shell the release scripts run under: `/bin/bash` (Bash 3.2) on
/// macOS and the `bash` on `PATH` elsewhere.
pub(super) fn shell() -> Command {
    Command::new(if cfg!(target_os = "macos") {
        "/bin/bash"
    } else {
        "bash"
    })
}
