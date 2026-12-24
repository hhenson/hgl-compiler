//! What `check-lists` reads from Git, held to scratch repositories: a
//! superproject with one submodule under `spec/` (hgl-compiler#2764). The
//! tool is a program with no library, so the file that asks Git is compiled
//! into this test as it is.

// Unix-only as the other tests of this crate that run programs are.
#![cfg(unix)]

// The path attribute compiles a file of the crate's sources as a module here.
#[path = "../src/list_checks/checkout.rs"]
mod checkout;

use std::path::{Path, PathBuf};
use std::process::Command;

/// The submodule's place in the superproject.
const PIN: &str = "spec/lib";

/// The layer table's place.
const TABLE: &str = "crates/hgl_analyser/layers.toml";

/// Runs `git` in `directory` with no configuration of the host, and gives
/// what it prints.
fn git(directory: &Path, arguments: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(["-c", "user.name=test", "-c", "user.email=test@invalid"])
        .args(arguments)
        // A file that is not there reads as an empty configuration.
        .env("GIT_CONFIG_GLOBAL", directory.join("no-config"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // The submodule is cloned from a directory, which Git refuses unasked.
        .env("GIT_ALLOW_PROTOCOL", "file")
        .output()
        .expect("git runs");
    assert!(
        output.status.success(),
        "git {arguments:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_string()
}

fn write(root: &Path, path: &str, text: &str) {
    let path = root.join(path);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn commit(directory: &Path, message: &str) {
    git(directory, &["add", "--all"]);
    git(directory, &["commit", "--quiet", "--message", message]);
}

/// A superproject on the branch `change`, which has left `main` with nothing
/// yet, and whose submodule has a later commit to be pinned.
struct Scratch {
    /// Removed with everything in it when the test ends.
    _directory: tempfile::TempDir,
    root: PathBuf,
    later: String,
}

impl Scratch {
    fn new() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let lib = directory.path().join("lib");
        std::fs::create_dir(&lib).unwrap();
        git(&lib, &["init", "--quiet", "--initial-branch=main"]);
        write(&lib, "rules.md", "one\n");
        commit(&lib, "one");

        let root = directory.path().join("super");
        std::fs::create_dir(&root).unwrap();
        git(&root, &["init", "--quiet", "--initial-branch=main"]);
        let url = lib.to_str().unwrap();
        git(&root, &["submodule", "--quiet", "add", url, PIN]);
        write(&root, "README.md", "scratch\n");
        write(&root, TABLE, "base\n");
        commit(&root, "base");
        git(&root, &["switch", "--quiet", "--create", "change"]);

        write(&lib, "rules.md", "two\n");
        commit(&lib, "two");
        let later = git(&lib, &["rev-parse", "HEAD"]);
        git(&root.join(PIN), &["fetch", "--quiet"]);
        Self {
            _directory: directory,
            root,
            later,
        }
    }

    /// Whether the command would run the pins' checks, against `main`.
    fn differs(&self) -> bool {
        let base = checkout::merge_base(&self.root, "main").expect("main is the base");
        checkout::pins_differ(&self.root, &base)
    }

    fn unpinned(&self) -> Vec<String> {
        checkout::unpinned(&self.root).expect("git tells")
    }

    /// Stages the later commit as the pin, and leaves the checkout.
    fn stage_the_later_pin(&self) {
        let entry = format!("160000,{},{PIN}", self.later);
        git(&self.root, &["update-index", "--cacheinfo", &entry]);
    }

    fn check_out_the_later_commit(&self) {
        git(
            &self.root.join(PIN),
            &["checkout", "--quiet", "--detach", &self.later],
        );
    }
}

#[test]
fn a_change_of_nothing_that_follows_the_pins_leaves_their_checks_out() {
    let scratch = Scratch::new();
    write(&scratch.root, "README.md", "changed\n");
    // The compiler's sources are no list that follows the pins.
    write(&scratch.root, "crates/hgl_analyser/src/new.rs", "changed\n");
    commit(&scratch.root, "unrelated");
    // Uncommitted files of a submodule are no change of its pin.
    write(&scratch.root, "spec/lib/rules.md", "edited\n");
    assert!(!scratch.differs());
    assert_eq!(scratch.unpinned(), [""; 0]);
}

/// The defect: a branch pulled without `git submodule update` showed no
/// difference.
#[test]
fn a_committed_pin_that_is_not_checked_out_is_a_change_and_is_named() {
    let scratch = Scratch::new();
    scratch.stage_the_later_pin();
    git(&scratch.root, &["commit", "--quiet", "--message", "pin"]);
    assert!(scratch.differs());
    assert_eq!(scratch.unpinned(), [PIN]);
    scratch.check_out_the_later_commit();
    assert!(scratch.differs());
    assert_eq!(scratch.unpinned(), [""; 0]);
}

#[test]
fn a_staged_pin_is_a_change_whatever_is_checked_out() {
    let scratch = Scratch::new();
    scratch.stage_the_later_pin();
    assert!(scratch.differs());
    assert_eq!(scratch.unpinned(), [PIN]);
}

#[test]
fn a_checkout_moved_off_its_pin_or_never_made_is_named() {
    let scratch = Scratch::new();
    scratch.check_out_the_later_commit();
    assert!(scratch.differs());
    assert_eq!(scratch.unpinned(), [PIN]);
    git(
        &scratch.root,
        &["submodule", "--quiet", "deinit", "-f", PIN],
    );
    assert_eq!(scratch.unpinned(), [PIN]);
}

#[test]
fn a_list_that_follows_the_pins_is_a_change_though_not_committed() {
    for path in checkout::PIN_PATHS.iter().skip(1) {
        let scratch = Scratch::new();
        write(&scratch.root, path, "changed\n");
        git(&scratch.root, &["add", "--all"]);
        assert!(scratch.differs(), "{path}");
    }
}

#[test]
fn the_bases_file_is_the_one_where_the_change_left_it() {
    let scratch = Scratch::new();
    write(&scratch.root, TABLE, "head\n");
    commit(&scratch.root, "raise");
    let base = checkout::merge_base(&scratch.root, "main").unwrap();
    let table = checkout::show(&scratch.root, &base, TABLE);
    assert_eq!(table.as_deref(), Some("base\n"));
    assert_eq!(checkout::merge_base(&scratch.root, "nowhere"), None);
}

/// A run that cannot read its base stops before the checks, and is told what
/// its tree allows (#2772).
#[test]
fn a_base_that_cannot_be_read_says_what_to_do() {
    let scratch = Scratch::new();
    let (commit, text) = checkout::base_file(&scratch.root, "main", TABLE).unwrap();
    assert_eq!(commit, git(&scratch.root, &["rev-parse", "main"]));
    assert_eq!(text, "base\n");
    let absent = checkout::base_file(&scratch.root, "nowhere", TABLE).unwrap_err();
    assert!(absent.contains("fetch the base"), "{absent}");
    let packed = scratch.root.join("crates");
    let packed = checkout::base_file(&packed, "nowhere", TABLE).unwrap_err();
    assert!(packed.contains("--no-pins"), "{packed}");
}
