//! The test of `support/executable.rs`. Many test programs include that file, and
//! each would run a test in it again (#5832).

#![cfg(target_os = "linux")]

use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

#[path = "support/executable.rs"]
mod executable;

use executable::publish_executable;

struct ObservedTransfer<'a> {
    contents: &'a [u8],
    destination: &'a Path,
    directory: &'a Path,
}

impl Read for ObservedTransfer<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        assert_eq!(fs::read(self.destination).unwrap(), b"previous fixture");
        let owns_staged_file = fs::read_dir("/proc/self/fd")
            .unwrap()
            .filter_map(|entry| fs::read_link(entry.ok()?.path()).ok())
            .any(|path| path.starts_with(self.directory));
        assert!(
            !owns_staged_file,
            "the test process holds a descriptor to the staged fixture"
        );
        self.contents.read(buffer)
    }
}

#[test]
fn fixture_writer_keeps_the_staging_descriptor_out_of_the_test_process() {
    let temporary = tempfile::tempdir().unwrap();
    let directory = temporary.path().canonicalize().unwrap();
    let destination = directory.join("fixture");
    fs::write(&destination, b"previous fixture").unwrap();
    let contents = b"#!/bin/sh\nexit 19\n";
    let bytes = ObservedTransfer {
        contents,
        destination: &destination,
        directory: &directory,
    };
    publish_executable(&destination, bytes, fs::Permissions::from_mode(0o700));
    assert_eq!(fs::read(&destination).unwrap(), contents);
    assert_eq!(
        fs::metadata(&destination).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        Command::new(&destination).status().unwrap().code(),
        Some(19)
    );
}
