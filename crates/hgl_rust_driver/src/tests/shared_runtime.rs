//! The crates that `hgl` carries, built once for the driver's explicit host
//! target and once for standalone Cargo.
//!
//! Each workspace has the same three, at `opt-level = 3`: most of what a test's
//! build costs. A test gets them with what Cargo made of them, and its own
//! Cargo then finds them fresh and compiles the generated crates alone. Cargo
//! names a package by its place in the workspace and dates it by its files'
//! times, so files with the same times are as good as the build.
//!
//! A test of a first build, or of what an emitted workspace needs, does not
//! use them.

use std::sync::OnceLock;
use std::time::SystemTime;

use super::*;

/// A file of the built workspace, by its path there.
struct Built {
    path: PathBuf,
    bytes: Vec<u8>,
    modified: SystemTime,
}

/// Puts the built crates into the new workspace `directory`.
pub(super) fn write_to(directory: &Path) {
    // Kept in memory: a directory in a `static` would never be removed.
    static BUILT: OnceLock<Vec<Built>> = OnceLock::new();
    for file in BUILT.get_or_init(build) {
        let path = directory.join(&file.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &file.bytes).unwrap();
        let written = fs::File::options().write(true).open(&path).unwrap();
        written.set_modified(file.modified).unwrap();
    }
}

/// Builds a workspace that has the carried crates and nothing else. It lies
/// where the tests' own do, so that Cargo reads the same configuration files.
fn build() -> Vec<Built> {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let nothing = Output {
        files: Vec::new(),
        crates: Vec::new(),
        tests: Vec::new(),
    };
    let workspace = Workspace::open(Some(root), &[]).unwrap();
    workspace.write(&nothing).unwrap();
    // The driver's build and one by hand have directories of their own. Each has
    // the jobs of one test's Cargo: a test that needs no copy can run beside it.
    for command in [cargo::command(root, None), by_hand(root, "build")] {
        assert_eq!(said_by(command), "");
    }
    ["runtime", "target"]
        .into_iter()
        .flat_map(|part| walkdir::WalkDir::new(root.join(part)))
        .map(Result::unwrap)
        .filter(|entry| entry.file_type().is_file())
        .map(|entry| Built {
            path: entry.path().strip_prefix(root).unwrap().to_path_buf(),
            bytes: fs::read(entry.path()).unwrap(),
            modified: entry.metadata().unwrap().modified().unwrap(),
        })
        .collect()
}
