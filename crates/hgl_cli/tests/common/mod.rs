//! Helpers shared by the test files of this directory, which run the
//! built `hgl` program the way a user would.
//!
//! Cargo compiles each file directly under `tests/` as a program of its
//! own. A file in a subdirectory is not one; the test files pull this one
//! in with `mod common;`.

// Each test file uses some of these helpers and not others; without this,
// every unused one would be a warning in that file's build.
#![allow(dead_code)]

pub mod heard;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{LazyLock, Mutex};

use hgl_driver::case_results::CaseResult;

/// The SDK tag pinned by the workspace.
pub const HGRAPH_TAG: &str = include_str!("../../../../HGRAPH_TAG").trim_ascii();

/// The commit the workspace locks [`HGRAPH_TAG`] to.
pub const HGRAPH_COMMIT: &str = include_str!("../../../../HGRAPH_COMMIT").trim_ascii();

/// The workspace root, the directory of the top `Cargo.toml`.
pub fn workspace() -> PathBuf {
    // The workspace root is two levels above the crate.
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..")
}

/// Runs `hgl` with `arguments` and waits for it to finish.
pub fn hgl(arguments: &[&str]) -> Output {
    hgl_with(arguments, &[])
}

/// Runs `hgl` with `arguments` in the directory `project`: its status, and
/// all it says.
pub fn hgl_at(project: &Path, arguments: &[&str]) -> (Option<i32>, String) {
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .current_dir(project)
        .env(PROGRESS, "off")
        .args(arguments)
        .output()
        .unwrap();
    let said = text(&output.stdout) + &text(&output.stderr);
    (output.status.code(), said)
}

/// Runs `hgl` with `arguments` and with each of `environment`, a name
/// and a value, set in its environment. It shows no progress unless
/// `environment` sets [`PROGRESS`].
pub fn hgl_with(arguments: &[&str], environment: &[(&str, &str)]) -> Output {
    Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .args(arguments)
        .env(PROGRESS, "off")
        .envs(environment.iter().copied())
        .output()
        .expect("the hgl binary runs")
}

/// Runs `hgl` with `arguments`, with `set` in its environment and each
/// of `unset` taken out of it. It shows no progress unless `set` sets
/// [`PROGRESS`].
pub fn hgl_in(arguments: &[&str], set: &[(&str, &str)], unset: &[&str]) -> Output {
    let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
    command
        .args(arguments)
        .env(PROGRESS, "off")
        .envs(set.iter().copied());
    for name in unset {
        command.env_remove(name);
    }
    command.output().expect("the hgl binary runs")
}

/// What one `hgl test` with `--results-json` gave.
pub struct TestRun {
    /// The exit status, and what it printed.
    pub output: Output,
    /// The results, which a run with a failed case has too. Where it wrote none,
    /// what it printed.
    pub results: Result<Vec<CaseResult>, String>,
}

/// Runs `hgl test` on `root` with `arguments`, in `directory`. With `None`,
/// `hgl` finds `hgl.toml` in `directory` (LIB-12). The results name each file
/// as `root` or the manifest does.
pub fn test_run(directory: &Path, root: Option<&str>, arguments: &[String]) -> TestRun {
    let scratch = tempfile::tempdir().expect("a directory for the results");
    let report = scratch.path().join("results.json");
    let output = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"))
        .arg("test")
        .args(root)
        .arg("--results-json")
        .arg(&report)
        .args(arguments)
        .current_dir(directory)
        .env(PROGRESS, "off")
        .output()
        .expect("the hgl binary runs");
    let results = match fs::read(&report) {
        Ok(rows) => serde_json::from_slice(&rows).map_err(|error| error.to_string()),
        Err(_) => {
            let printed = [&output.stdout, &output.stderr];
            Err(printed.map(|text| String::from_utf8_lossy(text)).concat())
        }
    };
    TestRun { output, results }
}

/// Lists the cases in `files` of the program in `root`, as [`test_run`] gives
/// them. It names no target, so that nothing is built. A rejection case can
/// fail the command, and the list is still whole.
pub fn test_list(
    directory: &Path,
    root: Option<&str>,
    files: &[String],
    integration: bool,
) -> TestRun {
    let mut arguments = test_paths(files);
    if integration {
        arguments.push("--integration".to_owned());
    }
    test_run(directory, root, &arguments)
}

/// The options that select the cases in `files` (TST-14).
pub fn test_paths(files: &[String]) -> Vec<String> {
    files
        .iter()
        .map(|file| format!("--test-path={file}"))
        .collect()
}

/// The variable that chooses how `hgl` shows its progress on standard
/// error. A test of another output sets it to `off`, so that standard
/// error holds only what that test reads.
pub const PROGRESS: &str = "HGL_PROGRESS";

/// A stream's bytes as text.
pub fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).expect("hgl writes UTF-8")
}

/// An empty directory for the test named `test`, in a directory named
/// after the test file: `check/listed` for the test of `check.rs` that
/// asks for `listed`. A directory belongs to one test for the lifetime of
/// the harness process, since taking it again deletes its contents.
pub fn scratch(test: &str) -> PathBuf {
    static OWNERS: LazyLock<Mutex<HashMap<PathBuf, String>>> =
        LazyLock::new(|| Mutex::new(HashMap::new()));

    // Cargo gives integration tests a scratch directory under `target/`,
    // and names the program it compiles from `tests/check.rs` `check`.
    let directory = hgl_test_paths::path!("CARGO_TARGET_TMPDIR")
        .join(env!("CARGO_CRATE_NAME"))
        .join(test);
    let thread = std::thread::current();
    let name = thread.name().expect("scratch requires a named test thread");
    let previous = {
        let mut owners = OWNERS.lock().unwrap();
        let owner = owners
            .entry(directory.clone())
            .or_insert_with(|| name.to_owned());
        (owner.as_str() != name).then(|| owner.clone())
    };
    if let Some(owner) = previous {
        panic!(
            "scratch directory {} belongs to test {owner}, also requested by test {name}",
            directory.display()
        );
    }
    // Left over from an earlier run, perhaps; `ok()` ignores "not there".
    fs::remove_dir_all(&directory).ok();
    fs::create_dir_all(&directory).unwrap();
    directory
}

/// What [`copy_directory`] copies of the directory `from`, itself first.
fn entries_to_copy(from: &Path) -> impl Iterator<Item = walkdir::DirEntry> {
    walkdir::WalkDir::new(from)
        .into_iter()
        .map(|entry| entry.expect("a directory entry"))
}

/// Copies every file under `from` to the same place under `to`.
pub fn copy_directory(from: &Path, to: &Path) {
    for entry in entries_to_copy(from) {
        let target = to.join(entry.path().strip_prefix(from).expect("under the root"));
        if entry.file_type().is_dir() {
            fs::create_dir_all(&target).expect("a directory of the copy");
        } else {
            fs::copy(entry.path(), &target).expect("a file of the copy");
        }
    }
}

/// The files of the directory `from` that [`copy_directory`] copies.
pub fn copied_files(from: &Path) -> impl Iterator<Item = PathBuf> {
    entries_to_copy(from)
        .filter(|entry| !entry.file_type().is_dir())
        .map(walkdir::DirEntry::into_path)
}

/// Writes `text` to `directory/name`, making the directories on the way,
/// and gives the path as `hgl` will print it. `name` is written with `/`
/// between its parts on every system.
pub fn write(directory: &Path, name: &str, text: &str) -> String {
    // Joined a part at a time, so that the path has the system's own
    // separator throughout: `hgl` prints paths as the system gives them.
    let mut path = directory.to_path_buf();
    for part in name.split('/') {
        path.push(part);
    }
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path.display().to_string()
}

/// Writes an SDK and a dependency prefix in `root` that hold only what the
/// hgraph driver looks for before it asks the compiler, and gives the
/// variables that name them.
pub fn stub_sdk(root: &Path) -> [(&'static str, String); 2] {
    let sdk = root.join("sdk");
    write(&sdk, "lib/cmake/hgraph/hgraphConfig.cmake", "");
    write(
        &sdk,
        "hgl-sdk.txt",
        &format!("tag={HGRAPH_TAG}\ncommit={HGRAPH_COMMIT}\narrow=off\n"),
    );
    let deps = root.join("deps");
    for part in ["include", "lib"] {
        fs::create_dir_all(deps.join(part)).unwrap();
    }
    [
        ("HGL_HGRAPH_SDK", argument(&sdk)),
        ("HGL_HGRAPH_DEPS", argument(&deps)),
    ]
}

/// The emit summary counts every file, including the units of the
/// bundled core, whose number can change with its parts (UNIT-1).
pub fn emit_summary(out: &Path) -> String {
    let files: usize = ["modules", "tests"]
        .iter()
        .map(|dir| fs::read_dir(out.join(dir)).unwrap().count())
        .sum();
    format!("wrote {files} files for hgraph to {}\n", argument(out))
}

/// A path as an argument.
pub fn argument(path: &Path) -> String {
    path.display().to_string()
}

/// The path of a file in `tests/fixtures`.
pub fn fixture(name: &str) -> String {
    let path: PathBuf = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
        .join("tests/fixtures")
        .join(name);
    path.display().to_string()
}
