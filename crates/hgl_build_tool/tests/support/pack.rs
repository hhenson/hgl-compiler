//! A small unpacked test archive, for the tests that start its launcher.

use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use hgl_test_paths::path;

// Each test program that includes this file also declares `mod executable`.
use crate::executable::publish_executable;

/// Write a full pack to `root/tree`, whose programs are all this test program.
pub(crate) fn unpack(root: &Path, crate_dir: &str, names: &[&str]) {
    let tree = root.join("tree");
    let tests = tree.join("target/debug/tests");
    fs::create_dir_all(&tests).unwrap();
    fs::create_dir_all(tree.join(crate_dir)).unwrap();
    let mut programs = Vec::new();
    for name in names {
        symlink(env::current_exe().unwrap(), tests.join(name)).unwrap();
        programs.push(serde_json::json!({
            "crate_dir": crate_dir, "kind": "test", "label": name,
            "path": format!("target/debug/tests/{name}"),
        }));
    }
    let manifest = serde_json::json!({"kind": "full", "programs": programs});
    fs::write(
        tree.join("target/debug/programs.json"),
        manifest.to_string(),
    )
    .unwrap();
}

/// Put the launcher of a pack into `directory`: a hard link to the build tool,
/// or a copy that a child writes where no link can be made, as between two file
/// systems. This process must not have the launcher open for writing: a program
/// that another test starts meanwhile would inherit the open file, and the
/// launcher could not run ("Text file busy", #5714).
pub(crate) fn launcher(directory: &Path) -> PathBuf {
    launcher_of(path!("CARGO_BIN_EXE_hgl_build_tool"), directory)
}

/// [`launcher`] for the build tool at `tool`, which can be a symbolic link.
pub(crate) fn launcher_of(tool: &Path, directory: &Path) -> PathBuf {
    let launcher = directory.join("hgl-tests");
    // On Linux a hard link to a symbolic link is that link again, and a relative
    // target is then looked for in `directory` (#5832). So link the file itself.
    let tool = tool.canonicalize().unwrap();
    if fs::hard_link(&tool, &launcher).is_err() {
        let source = fs::File::open(&tool).unwrap();
        let permissions = source.metadata().unwrap().permissions();
        publish_executable(&launcher, source, permissions);
    }
    launcher
}
