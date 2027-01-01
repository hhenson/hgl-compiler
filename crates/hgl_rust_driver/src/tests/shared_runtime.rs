//! The crates that `hgl` carries, built once for the driver's explicit host
//! target and once for standalone Cargo.
//!
//! Each workspace of a `dev` build has the same three, at `opt-level = 3`: most
//! of what a test's build costs. A test gets them with what Cargo made of them,
//! and its own Cargo then finds them fresh and compiles the generated crates
//! alone. Cargo names a package by its place in the workspace and dates it by
//! its files' times, so files with the same times are as good as the build.
//!
//! A test of a first build, or of what an emitted workspace needs, does not
//! use them.

use std::sync::OnceLock;
use std::time::SystemTime;

use hgl_test_paths::copy::{self, Contents, Entry};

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
        copy::copy_file(Contents::Memory(&file.bytes, file.modified), &path).unwrap();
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
    let profile = Profile::of(Optimisation::None);
    workspace.write_settings(&nothing, profile).unwrap();
    for command in [cargo::command(root, None, profile), by_hand(root, "build")] {
        assert_eq!(said_by(command), "");
    }
    let mut files = Vec::new();
    for part in ["runtime", "target"] {
        copy::copy_tree(&root.join(part), Path::new(part), &mut |from, to, entry| {
            if let Entry::File = entry {
                files.push(Built {
                    path: to.to_path_buf(),
                    bytes: fs::read(from)?,
                    modified: fs::metadata(from)?.modified()?,
                });
            }
            Ok(())
        })
        .unwrap();
    }
    files
}
