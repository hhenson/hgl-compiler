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
//!
//! Where [`KEPT`] names a directory, the crates are kept there for the next run
//! (#5596). That run takes them if their files are the same and Cargo, asked
//! both ways, compiles none of them again. Otherwise it builds them anew.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Write as _};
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

/// The variable that names the directory of the crates kept between runs. The
/// step `hgl-rust-cargo` of `recipe.toml` sets it.
const KEPT: &str = "HGL_KEPT_ENGINE";

/// What is kept of a workspace: its manifest, the carried crates and Cargo's
/// directory. The first two say which crates they are.
const PARTS: [&str; 3] = ["Cargo.toml", "runtime", "target"];

/// Puts the built crates into the new workspace `directory`.
pub(super) fn write_to(directory: &Path) {
    // Kept in memory: a directory in a `static` would never be removed.
    static BUILT: OnceLock<Vec<Built>> = OnceLock::new();
    for file in BUILT.get_or_init(built) {
        let path = directory.join(&file.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        copy::copy_file(Contents::Memory(&file.bytes, file.modified), &path).unwrap();
    }
}

/// The crates that an earlier run kept, or else new ones, kept for the next.
fn built() -> Vec<Built> {
    let kept = std::env::var_os(KEPT).filter(|named| !named.is_empty());
    let Some(kept) = kept.map(PathBuf::from) else {
        return read(build().path()).unwrap();
    };
    if let Some(files) = take(&kept) {
        say("taken from an earlier run");
        return files;
    }
    let directory = build();
    match keep(directory.path(), &kept) {
        Ok(()) => say("built, and kept for the next run"),
        Err(error) => say(&format!("built, and not kept: {error}")),
    }
    read(directory.path()).unwrap()
}

/// Says in the log of the run where the crates are from. The test harness
/// captures what `println!` writes, but not this.
fn say(what: &str) {
    writeln!(io::stdout().lock(), "\nThe engine crates were {what}").unwrap();
}

/// A new workspace that has the carried crates and nothing else. It lies where
/// the tests' own do, so that Cargo reads the same configuration files.
fn unbuilt() -> tempfile::TempDir {
    let directory = tempfile::tempdir().unwrap();
    let nothing = Output {
        files: Vec::new(),
        crates: Vec::new(),
        tests: Vec::new(),
    };
    let workspace = Workspace::open(Some(directory.path()), &[]).unwrap();
    workspace.write(&nothing).unwrap();
    directory
}

/// The driver's build and one by hand, which have directories of their own. Each
/// has the jobs of one test's Cargo: a test that needs no copy can run beside it.
fn commands(root: &Path) -> [std::process::Command; 2] {
    [cargo::command(root, None), by_hand(root, "build")]
}

/// Builds the carried crates in a new workspace.
fn build() -> tempfile::TempDir {
    let directory = unbuilt();
    for command in commands(directory.path()) {
        assert_eq!(said_by(command), "");
    }
    directory
}

/// The crates in `kept`, where they are those that this driver carries and Cargo
/// finds them fresh. Cargo compares the compiler, the profile and the flags.
fn take(kept: &Path) -> Option<Vec<Built>> {
    // Compared first: Cargo would compile other sources here and then again.
    if sources(kept).ok()? != sources(unbuilt().path()).unwrap() {
        return None;
    }
    // Cargo looks at a copy, so `kept` stays as it was written.
    let directory = tempfile::tempdir().unwrap();
    copy_parts(kept, directory.path()).ok()?;
    let [driver, mut hand] = commands(directory.path());
    // The driver asks for JSON itself, and Cargo takes the option only once.
    hand.args(["--message-format", "json"]);
    for mut command in [driver, hand] {
        let output = command.output().unwrap();
        let fresh = output.status.success() && all_fresh(&output.stdout);
        if !fresh || !output.stderr.is_empty() {
            return None;
        }
    }
    read(directory.path()).ok()
}

/// Whether Cargo's `messages` name each carried crate, and none as compiled.
fn all_fresh(messages: &[u8]) -> bool {
    let messages = String::from_utf8_lossy(messages);
    let fresh: Vec<_> = messages
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter(|message| message["reason"] == "compiler-artifact")
        .map(|message| message["fresh"] == true)
        .collect();
    fresh.len() == hgl_rust::runtime::CRATES.len() && fresh.iter().all(|fresh| *fresh)
}

/// Puts the built workspace `root` in the place of `kept`. It is copied beside it
/// first, so that a run that is stopped leaves no half of one there.
fn keep(root: &Path, kept: &Path) -> io::Result<()> {
    let parent = kept.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let new = tempfile::tempdir_in(parent)?;
    let whole = new.path().join("whole");
    fs::create_dir(&whole)?;
    copy_parts(root, &whole)?;
    match fs::remove_dir_all(kept) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    fs::rename(whole, kept)
}

/// Copies what is kept of a workspace, with the times of its files.
fn copy_parts(from: &Path, to: &Path) -> io::Result<()> {
    visit_files(from, &PARTS, &mut |file, path| {
        let path = to.join(path);
        fs::create_dir_all(path.parent().unwrap())?;
        copy::copy_file(Contents::Disk(file), &path)
    })
}

/// The manifests and sources of the carried crates, by their paths.
fn sources(root: &Path) -> io::Result<BTreeMap<PathBuf, Vec<u8>>> {
    let mut found = BTreeMap::new();
    visit_files(root, &PARTS[..2], &mut |file, path| {
        found.insert(path.to_path_buf(), fs::read(file)?);
        Ok(())
    })?;
    Ok(found)
}

/// The files that a test's workspace gets. It writes a root manifest of its own.
fn read(root: &Path) -> io::Result<Vec<Built>> {
    let mut files = Vec::new();
    visit_files(root, &PARTS[1..], &mut |file, path| {
        files.push(Built {
            path: path.to_path_buf(),
            bytes: fs::read(file)?,
            modified: fs::metadata(file)?.modified()?,
        });
        Ok(())
    })?;
    Ok(files)
}

/// Gives `visit` each file of `parts` under `root`, and its path from there.
fn visit_files(
    root: &Path,
    parts: &[&str],
    visit: &mut impl FnMut(&Path, &Path) -> io::Result<()>,
) -> io::Result<()> {
    for part in parts {
        let from = root.join(part);
        if from.is_file() {
            visit(&from, Path::new(part))?;
            continue;
        }
        copy::copy_tree(&from, Path::new(part), &mut |file, path, entry| {
            if let Entry::File = entry {
                visit(file, path)?;
            }
            Ok(())
        })?;
    }
    Ok(())
}

/// #5596: what a run keeps, the next one takes with nothing compiled, unless the
/// carried sources are others.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn kept_engine_crates_are_taken_while_their_sources_are_the_same() {
    let directory = scratch();
    let kept = directory.path().join("target/kept");
    assert!(take(&kept).is_none());

    let root = unbuilt();
    write_to(root.path());
    keep(root.path(), &kept).unwrap();
    let paths =
        |files: Vec<Built>| -> BTreeSet<_> { files.into_iter().map(|file| file.path).collect() };
    let taken = take(&kept).expect("Cargo finds the kept crates fresh");
    assert!(paths(taken).is_superset(&paths(read(root.path()).unwrap())));

    // A later run replaces what is there, and leaves nothing else beside it.
    fs::write(kept.join("runtime/old.rs"), "").unwrap();
    assert!(take(&kept).is_none());
    keep(root.path(), &kept).unwrap();
    assert!(!kept.join("runtime/old.rs").exists());
    assert_eq!(fs::read_dir(kept.parent().unwrap()).unwrap().count(), 1);

    let engine = kept.join("runtime/engine/src/lib.rs");
    let text = fs::read_to_string(&engine).unwrap();
    fs::write(&engine, format!("{text}\n")).unwrap();
    assert!(take(&kept).is_none());
}

/// Crates count as kept only where Cargo names all of them and compiled none.
#[test]
fn kept_engine_crates_are_fresh_only_if_cargo_says_so_of_each() {
    let said = |fresh: &[bool]| {
        let mut lines = String::new();
        for fresh in fresh {
            lines += &format!("{{\"reason\":\"compiler-artifact\",\"fresh\":{fresh}}}\n");
        }
        lines + "{\"reason\":\"build-finished\",\"success\":true}\n"
    };
    assert!(all_fresh(said(&[true, true, true]).as_bytes()));
    assert!(!all_fresh(said(&[true, false, true]).as_bytes()));
    assert!(!all_fresh(said(&[true, true]).as_bytes()));
    assert!(!all_fresh(b""));
}
