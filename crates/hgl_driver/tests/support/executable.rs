//! Installs disposable executables for the CLI's unit and integration tests.
//! Many test programs include this file, so its own test is in
//! `tests/executable_fixture.rs` of `hgl_driver`.

use std::fs;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};

/// Publishes a complete executable fixture at `path`. The writer runs in
/// its own process so a concurrent fork from the test process cannot
/// inherit its file descriptor. Publish only after the writer exits.
pub(crate) fn publish_executable(path: &Path, mut bytes: impl Read, permissions: fs::Permissions) {
    let parent = path.parent().unwrap();
    fs::create_dir_all(parent).unwrap();
    let staging = tempfile::tempdir_in(parent).unwrap();
    let staged = staging.path().join("fixture");
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "exec cat > \"$1\"", "fixture-writer"])
        .arg(&staged)
        .stdin(Stdio::piped())
        .spawn()
        .expect("start the executable fixture writer");
    let transferred = {
        let mut input = writer.stdin.take().unwrap();
        io::copy(&mut bytes, &mut input)
    };
    let status = writer
        .wait()
        .expect("wait for the executable fixture writer");
    transferred.expect("stream the executable fixture");
    assert!(status.success(), "the executable fixture writer failed");
    fs::set_permissions(&staged, permissions).unwrap();
    fs::rename(staged, path).unwrap();
}
