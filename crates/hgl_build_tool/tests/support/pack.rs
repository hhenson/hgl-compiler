//! A small unpacked test archive, for the tests that start its launcher.

use std::env;
use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use hgl_test_paths::path;

use super::executable::publish_executable;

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

/// Put the launcher of a pack into `directory`. Another process writes it: a
/// child that another test forks could else hold it open, and it would not start.
pub(crate) fn launcher(directory: &Path) -> PathBuf {
    let launcher = directory.join("hgl-tests");
    let tool = fs::File::open(path!("CARGO_BIN_EXE_hgl_build_tool")).unwrap();
    let permissions = tool.metadata().unwrap().permissions();
    publish_executable(&launcher, tool, permissions);
    launcher
}
