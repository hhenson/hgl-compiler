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
//!
//! Where [`KEPT`] names a directory, the crates are kept there for the next run
//! (#5596). That run has Cargo bring a copy up to date, both ways, if the carried
//! files are the same, and otherwise builds them anew. The build step
//! `kept-engine` of `recipe.toml` packs such a directory for `hgl-rust-cargo`.

use std::cell::Cell;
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
/// steps `kept-engine` and `hgl-rust-cargo` of `recipe.toml` set it.
const KEPT: &str = "HGL_KEPT_ENGINE";

/// The file that marks such a directory. No other directory is ever replaced.
const MARKER: &str = ".hgl-kept-engine";

/// What is said of crates that could not be kept, before the reason.
const NOT_KEPT: &str = ", and not kept: ";

/// What is kept of a workspace: its manifest, the carried crates and Cargo's
/// directory. The first two say which crates they are.
const PARTS: [&str; 3] = ["Cargo.toml", "runtime", "target"];

/// Puts the built crates into the new workspace `directory`.
pub(super) fn write_to(directory: &Path) {
    for file in &shared().0 {
        let path = directory.join(&file.path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        copy::copy_file(Contents::Memory(&file.bytes, file.modified), &path).unwrap();
    }
}

/// The crates for this run, from the directory that [`KEPT`] names if it does,
/// and where they are from.
fn shared() -> &'static (Vec<Built>, String) {
    // Kept in memory: a directory in a `static` would never be removed.
    static BUILT: OnceLock<(Vec<Built>, String)> = OnceLock::new();
    BUILT.get_or_init(|| {
        let kept = std::env::var_os(KEPT).filter(|named| !named.is_empty());
        let (files, from) = obtain(kept.as_ref().map(Path::new), compile);
        if kept.is_some() {
            say(&from);
        }
        (files, from)
    })
}

/// The crates and where they are from: taken from `kept`, or built by `compile`
/// and then kept there. `compile` has the workspace of its argument built, and
/// gives the number of crates that were compiled for it.
fn obtain(
    kept: Option<&Path>,
    compile: impl Fn(&Path) -> Result<usize, String>,
) -> (Vec<Built>, String) {
    let mut from = "built".to_string();
    let mut done = None;
    if let Some(copy) = kept.and_then(copy_of) {
        match compile(copy.path()) {
            Ok(0) => {
                let files = read(copy.path()).unwrap();
                return (files, "taken from an earlier run".to_string());
            }
            // Another compiler or other flags. What Cargo made of it is as good
            // as a new build. The old files go when the sources next change.
            Ok(_) => {
                from = "brought up to date".to_string();
                done = Some(copy);
            }
            Err(error) => from = format!("built, as the kept ones failed ({error})"),
        }
    }
    let directory = done.unwrap_or_else(|| {
        let directory = unbuilt();
        compile(directory.path()).unwrap_or_else(|error| panic!("{error}"));
        directory
    });
    if let Some(kept) = kept {
        from += &match keep(directory.path(), kept) {
            Ok(()) => ", and kept for the next run".to_string(),
            Err(error) => format!("{NOT_KEPT}{error}"),
        };
    }
    (read(directory.path()).unwrap(), from)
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

/// Has Cargo build the workspace `root` as the driver does and as one does by
/// hand, which have directories of their own: how many crates it compiled. Each
/// has the jobs of one test's Cargo: a test that needs no copy can run beside it.
fn compile(root: &Path) -> Result<usize, String> {
    let mut hand = by_hand(root, "build");
    // The driver asks for JSON itself, and Cargo takes the option only once.
    hand.args(["--message-format", "json"]);
    let profile = Profile::of(Optimisation::None);
    let mut compiled = 0;
    for mut command in [cargo::command(root, None, profile), hand] {
        let output = command.output().map_err(|error| error.to_string())?;
        let said = cargo::Said::read(&output.stdout, &output.stderr);
        let all = said.compiled + said.fresh == hgl_rust::runtime::CRATES.len();
        if !output.status.success() || !all || !said.problems.is_empty() {
            return Err(format!("{}: {said:?}", output.status));
        }
        compiled += said.compiled;
    }
    Ok(compiled)
}

/// A copy of `kept`, where its crates are those that this driver carries. Cargo
/// works on the copy, so `kept` stays as it was written.
fn copy_of(kept: &Path) -> Option<tempfile::TempDir> {
    if sources(kept).ok()? != sources(unbuilt().path()).unwrap() {
        return None;
    }
    let directory = tempfile::tempdir().unwrap();
    copy_parts(kept, directory.path()).ok()?;
    Some(directory)
}

/// Puts the built workspace `root` in the place of `kept`. It is copied beside it
/// first, and the old one is moved aside before it is deleted. So a run that is
/// stopped leaves a whole one there or none, and never one without its marker,
/// which each later run would refuse (#5874).
fn keep(root: &Path, kept: &Path) -> io::Result<()> {
    // The caller names the directory, and may name a wrong one.
    if fs::symlink_metadata(kept).is_ok() && !kept.join(MARKER).is_file() {
        let why = format!("{} holds something else", kept.display());
        return Err(io::Error::new(io::ErrorKind::AlreadyExists, why));
    }
    let parent = kept.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let new = tempfile::tempdir_in(parent)?;
    let whole = new.path().join("whole");
    fs::create_dir(&whole)?;
    copy_parts(root, &whole)?;
    fs::write(whole.join(MARKER), "")?;
    // `new` takes the old one with it when it is dropped.
    match fs::rename(kept, new.path().join("old")) {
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

/// #5596: with a stand-in for Cargo, whose one product holds the flags that it was
/// made with: what is taken, what is compiled again, and what is replaced.
#[test]
fn kept_engine_crates_are_compiled_again_only_where_something_changed() {
    let directory = scratch();
    let kept = directory.path().join("target/kept");
    let (flags, calls, breaks) = (Cell::new("one"), Cell::new(0), Cell::new(false));
    let compile = |root: &Path| {
        calls.set(calls.get() + 1);
        let product = root.join("target/engine");
        if product.exists() && breaks.get() {
            return Err("damaged".to_string());
        }
        if fs::read_to_string(&product).is_ok_and(|held| held == flags.get()) {
            return Ok(0);
        }
        fs::create_dir_all(product.parent().unwrap()).unwrap();
        fs::write(&product, flags.get()).unwrap();
        Ok(1)
    };
    // What one run says, how often it asked Cargo, and the product that it got.
    let run = || {
        calls.set(0);
        let (files, from) = obtain(Some(&kept), compile);
        let product = files
            .into_iter()
            .find(|file| file.path == Path::new("target/engine"))
            .unwrap();
        (from, calls.get(), String::from_utf8(product.bytes).unwrap())
    };
    let is = |from: &str, calls: i32, product: &str| (from.to_string(), calls, product.to_string());
    let taken = "taken from an earlier run";

    assert_eq!(run(), is("built, and kept for the next run", 1, "one"));
    assert_eq!(run(), is(taken, 1, "one"));
    // Nothing is left beside what is kept.
    assert_eq!(fs::read_dir(kept.parent().unwrap()).unwrap().count(), 1);

    // Other flags: the work of the one call to Cargo is used and kept.
    flags.set("two");
    let updated = "brought up to date, and kept for the next run";
    assert_eq!(run(), is(updated, 1, "two"));
    assert_eq!(run(), is(taken, 1, "two"));

    // Other sources: nothing of the old crates stays.
    let engine = kept.join("runtime/engine/src/lib.rs");
    let text = fs::read_to_string(&engine).unwrap();
    fs::write(&engine, format!("{text}\n")).unwrap();
    fs::write(kept.join("target/old"), "").unwrap();
    assert_eq!(run(), is("built, and kept for the next run", 1, "two"));
    assert_eq!(fs::read_to_string(&engine).unwrap(), text);
    assert!(!kept.join("target/old").exists());

    // Kept files that Cargo cannot use are built anew.
    breaks.set(true);
    let damaged = "built, as the kept ones failed (damaged), and kept for the next run";
    assert_eq!(run(), is(damaged, 2, "two"));
}

/// #5874: old crates that are deleted only in part, as by a run that is stopped,
/// do not stand in the way of the new ones or of a later run.
#[cfg(unix)]
#[test]
fn kept_engine_crates_are_replaced_where_the_old_ones_cannot_be_deleted() {
    use std::os::unix::fs::PermissionsExt as _;

    let directory = scratch();
    let root = unbuilt();
    fs::create_dir(root.path().join("target")).unwrap();
    let parent = directory.path().join("target");
    let kept = parent.join("kept");
    keep(root.path(), &kept).unwrap();
    // Nobody but root can delete a file of a directory that is read-only.
    let locked = Path::new("target/locked");
    let allow = |path: &Path, mode| {
        fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
    };
    fs::create_dir_all(kept.join(locked)).unwrap();
    fs::write(kept.join(locked).join("old"), "").unwrap();
    allow(&kept.join(locked), 0o555);

    for _ in 0..2 {
        keep(root.path(), &kept).unwrap();
        assert!(kept.join(MARKER).is_file());
        assert!(!kept.join(locked).exists());
    }
    // So that `directory` can be deleted.
    for beside in fs::read_dir(&parent).unwrap() {
        let left = beside.unwrap().path().join("old").join(locked);
        if left.exists() {
            allow(&left, 0o755);
        }
    }
}

/// A directory that the variable names by mistake keeps its files.
#[test]
fn a_directory_of_something_else_is_not_replaced_by_engine_crates() {
    let directory = scratch();
    let other = directory.path().join("checkout");
    fs::create_dir(&other).unwrap();
    fs::write(other.join("notes.txt"), "mine").unwrap();
    let compile = |root: &Path| {
        fs::create_dir(root.join("target")).unwrap();
        Ok(1)
    };
    let (_, from) = obtain(Some(&other), compile);
    assert!(from.starts_with(&format!("built{NOT_KEPT}")), "{from}");
    assert_eq!(fs::read_dir(&other).unwrap().count(), 1);
    assert_eq!(fs::read_to_string(other.join("notes.txt")).unwrap(), "mine");
}

/// What a run keeps, Cargo itself finds fresh in the next one. The step
/// `kept-engine` runs this test alone to have the crates in [`KEPT`] to pack.
#[test]
#[ignore = "needs Cargo, which builds the generated crates"]
fn kept_engine_crates_are_fresh_to_cargo() {
    let directory = scratch();
    let root = unbuilt();
    write_to(root.path());
    // An older run's crates may still be there, and are not to be packed.
    let from = &shared().1;
    assert!(!from.contains(NOT_KEPT), "{from}");
    let kept = directory.path().join("kept");
    keep(root.path(), &kept).unwrap();
    let (files, from) = obtain(Some(&kept), compile);
    assert_eq!(from, "taken from an earlier run");
    let paths =
        |files: Vec<Built>| -> BTreeSet<_> { files.into_iter().map(|file| file.path).collect() };
    assert!(paths(files).is_superset(&paths(read(root.path()).unwrap())));
}

/// Cargo takes the packed crates only with the settings they were built with, and
/// each build with the packed test program has them.
#[test]
fn the_engine_pack_is_made_as_the_rust_driver_step_needs_it() {
    let recipe: toml::Table = include_str!("../../../../recipe.toml").parse().unwrap();
    let steps = recipe["step"].as_array().unwrap();
    let step = |name: &str| {
        let mut steps = steps.iter();
        let step = steps.find(|step| step["name"].as_str() == Some(name));
        step.unwrap_or_else(|| panic!("the step {name}"))
    };
    let (made, used) = (step("kept-engine"), step("hgl-rust-cargo"));
    for field in ["env", "cargo_group", "platforms"] {
        assert_eq!(made.get(field), used.get(field), "{field}");
    }
    assert!(made.get("paths").is_none(), "kept-engine has `paths`");
    assert_eq!(made.get("on"), step("test-programs").get("on"));
    let needs = used["needs"].as_array().unwrap();
    assert!(needs.contains(&toml::Value::from("step:kept-engine")));
}
