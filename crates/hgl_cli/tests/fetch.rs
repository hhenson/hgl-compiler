//! `hgl fetch`, `hgl add` and `hgl update`, and the locked libraries that a
//! build command fetches and `hgl libraries` lists (LIB-10 to LIB-14).
//!
//! Every address is a git repository made in a temporary directory, so no
//! test uses the network, and the cache is a temporary directory too
//! (`HGL_LIBRARY_CACHE`). One Unix test wraps git to move a tag after listing it.

mod common;
#[cfg(unix)]
#[path = "../../hgl_driver/tests/support/executable.rs"]
mod executable;

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use hgl_manifest::{LOCK_FILE, Lock, STD_ADDRESS, Source};
use tempfile::TempDir;

/// A place for the repositories, the project and the cache of one test.
struct World {
    /// Holds everything; removed when the test ends.
    root: TempDir,
}

impl World {
    fn new() -> World {
        let world = World {
            root: tempfile::tempdir().expect("a temporary directory"),
        };
        fs::create_dir_all(world.project()).expect("the project directory");
        // An empty global git configuration, so the user's own is not read.
        fs::write(world.git_config(), "").expect("the git configuration");
        world
    }

    fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    fn project(&self) -> PathBuf {
        self.path("project")
    }

    fn cache(&self) -> PathBuf {
        self.path("cache")
    }

    fn git_config(&self) -> PathBuf {
        self.path("gitconfig")
    }

    /// `program` with the test's empty git configuration, and without the
    /// variables by which a calling git names a repository, so a test
    /// cannot write to the repository it runs in.
    fn command(&self, program: impl AsRef<std::ffi::OsStr>) -> Command {
        let mut command = Command::new(program);
        command
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", self.git_config());
        for variable in hgl_fetch::GIT_REPOSITORY_VARIABLES {
            command.env_remove(variable);
        }
        command
    }

    /// Runs `git` in `directory`, with the test's empty configuration.
    fn git(&self, directory: &Path, arguments: &[&str]) -> String {
        let output = self
            .command("git")
            .current_dir(directory)
            .args([
                "-c",
                "user.name=test",
                "-c",
                "user.email=test@example.com",
                "-c",
                "commit.gpgsign=false",
                "-c",
                "tag.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(arguments)
            .output()
            .expect("git runs");
        assert!(
            output.status.success(),
            "git {arguments:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    }

    /// A new repository `directory` whose one commit holds `manifest` as
    /// `hgl.toml` and a module file; gives the repository and the commit.
    fn repository(&self, directory: &str, manifest: &str) -> (PathBuf, String) {
        self.repository_as(directory, manifest, "sha1")
    }

    /// [`World::repository`] with object ids of `format`, `sha1` or `sha256`.
    fn repository_as(&self, directory: &str, manifest: &str, format: &str) -> (PathBuf, String) {
        let repository = self.path(directory);
        fs::create_dir_all(&repository).expect("the repository directory");
        let format = format!("--object-format={format}");
        self.git(&repository, &["init", "--quiet", &format]);
        let commit = self.commit(&repository, manifest);
        (repository, commit)
    }

    /// Commits `manifest` as `hgl.toml` in `repository`, and gives the commit.
    fn commit(&self, repository: &Path, manifest: &str) -> String {
        fs::write(repository.join("hgl.toml"), manifest).expect("the manifest");
        fs::write(repository.join("README.md"), "A library.\n").expect("a file");
        self.git(repository, &["add", "--all"]);
        self.git(
            repository,
            &[
                "commit",
                "--quiet",
                "--allow-empty",
                "--message",
                "a commit",
            ],
        );
        self.git(repository, &["rev-parse", "HEAD"])
    }

    /// Writes the project's manifest.
    fn manifest(&self, text: &str) {
        fs::write(self.project().join("hgl.toml"), text).expect("the project's manifest");
    }

    /// `hgl fetch` with `arguments`, to run in the project's directory.
    fn fetch_command(&self, arguments: &[&str]) -> Command {
        self.library_command("fetch", arguments)
    }

    fn library_command(&self, command_name: &str, arguments: &[&str]) -> Command {
        let mut command = self.command(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
        command
            .current_dir(self.project())
            .arg(command_name)
            .args(arguments)
            .env(common::PROGRESS, "off")
            .env(hgl_fetch::CACHE, self.cache());
        command
    }

    /// Runs `hgl fetch` with `arguments` in the project's directory.
    fn fetch(&self, arguments: &[&str]) -> Output {
        self.fetch_command(arguments)
            .output()
            .expect("the hgl binary runs")
    }

    fn run(&self, command: &str, arguments: &[&str]) -> Output {
        self.library_command(command, arguments)
            .output()
            .expect("the hgl binary runs")
    }

    fn manifest_text(&self) -> String {
        fs::read_to_string(self.project().join("hgl.toml")).unwrap()
    }

    fn lock_file(&self) -> PathBuf {
        self.project().join(LOCK_FILE)
    }

    fn lock_text(&self) -> Option<String> {
        fs::read_to_string(self.lock_file()).ok()
    }

    fn lock(&self) -> Lock {
        let text = self.lock_text().expect("the lock is written");
        Lock::parse(&self.lock_file(), &text)
            .expect("the lock is readable")
            .0
    }

    /// The names in the cache's directory of library `name`, the staging
    /// directories left out.
    fn trees(&self, name: &str) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.cache().join(name)) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .map(|entry| entry.expect("an entry").file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

/// A library's manifest with the name `name`.
fn library(name: &str) -> String {
    format!("source = [\"hgl\"]\n\n[library]\nname = \"{name}\"\n")
}

/// An address or path as a TOML literal string.
fn literal(path: &Path) -> String {
    format!("'{}'", path.display())
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_status(output: &Output, status: i32) {
    assert_eq!(
        output.status.code(),
        Some(status),
        "stdout:\n{}\nstderr:\n{}",
        stdout(output),
        stderr(output)
    );
}

/// The commit of `name` in the lock.
fn locked_commit(lock: &Lock, name: &str) -> String {
    let library = lock
        .libraries
        .iter()
        .find(|library| library.name == name)
        .unwrap_or_else(|| panic!("the lock has `{name}`"));
    match &library.source {
        Source::Release { commit, .. } | Source::Rev { commit, .. } => commit.clone(),
        Source::Path { .. } => panic!("`{name}` is a path"),
    }
}

/// Items 1, 3 and 7 (LIB-10, LIB-11): a release, a `rev` and a `path`, one
/// only a test dependency; one lock entry each, and each fetched tree in
/// the cache under its commit, with no `.git`.
#[test]
fn fetch_brings_each_library_into_the_cache_and_locks_it() {
    let world = World::new();
    let (pricing, released) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.11.2"]);
    let (curves, pinned) = world.repository("hgl_curves", &library("curves"));
    // A later commit, so the `rev` is not the tip.
    world.commit(&curves, &format!("{}# later\n", library("curves")));
    let local = world.path("local");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("hgl.toml"), library("local")).unwrap();
    world.manifest(&format!(
        "source = [\"src\"]\n\n[dependencies]\npricing = {{ git = {}, release = \"2026.11.2\" }}\n\
         curves = {{ git = {}, rev = \"{pinned}\" }}\n\n[test-dependencies]\nlocal = {{ path = \"../local\" }}\n",
        literal(&pricing),
        literal(&curves)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 0);
    let printed = stdout(&output);
    assert!(
        printed.contains(&format!("pricing 2026.11.2  fetched  ({})", &released[..8])),
        "{printed}"
    );
    assert!(
        printed.contains(&format!("curves rev {}  fetched", &pinned[..8])),
        "{printed}"
    );
    assert!(printed.contains("local  path"), "{printed}");
    assert!(printed.ends_with("wrote hgl.lock\n"), "{printed}");

    let lock = world.lock();
    let names: Vec<&str> = lock.libraries.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["curves", "local", "pricing"]);
    assert_eq!(locked_commit(&lock, "pricing"), released);
    assert_eq!(locked_commit(&lock, "curves"), pinned);
    let local_entry = lock.libraries.iter().find(|l| l.name == "local").unwrap();
    assert!(local_entry.test, "a test dependency is marked");
    assert!(
        matches!(&local_entry.source, Source::Path { path, .. } if path == Path::new("../local"))
    );

    assert_eq!(world.trees("pricing"), std::slice::from_ref(&released));
    assert_eq!(world.trees("curves"), std::slice::from_ref(&pinned));
    assert!(
        world.trees("local").is_empty(),
        "a path is not kept in the cache"
    );
    let tree = world.cache().join("pricing").join(&released);
    assert!(tree.join("hgl.toml").is_file());
    assert!(tree.join("README.md").is_file());
    assert!(!tree.join(".git").exists(), "the tree has no .git");
}

/// Item 3 and the architect's addition: a tag with a message is locked at
/// the commit it names, not at the tag's own id.
#[test]
fn an_annotated_tag_is_locked_at_its_commit() {
    let world = World::new();
    let (pricing, commit) = world.repository("hgl_pricing", &library("pricing"));
    world.git(
        &pricing,
        &["tag", "--annotate", "--message", "a release", "2026.12.1"],
    );
    let tag_object = world.git(&pricing, &["rev-parse", "2026.12.1"]);
    assert_ne!(tag_object, commit, "the tag has its own id");
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));

    assert_status(&world.fetch(&[]), 0);
    assert_eq!(locked_commit(&world.lock(), "pricing"), commit);
    assert_eq!(world.trees("pricing"), [commit]);
}

/// Item 2 (LIB-14): `std` by name. Its address is replaced for the test;
/// the lock holds std's own address, and a second run is in step.
#[test]
fn std_by_name_is_fetched_and_locked_at_its_own_address() {
    let world = World::new();
    let (std_repository, commit) = world.repository("hgl_std", &library("std"));
    world.git(&std_repository, &["tag", "2026.12.1"]);
    world.manifest("[dependencies]\nstd = \"2026.12.1\"\n");
    let replacement = std_repository.display().to_string();

    assert_status(&world.fetch(&["--std-address", &replacement]), 0);
    let lock = world.lock();
    assert!(matches!(
        &lock.libraries[0].source,
        Source::Release { git, commit: locked, .. } if git == STD_ADDRESS && *locked == commit
    ));
    let second = world.fetch(&["--std-address", &replacement]);
    assert_status(&second, 0);
    assert!(!stdout(&second).contains("wrote"), "{}", stdout(&second));
}

/// Item 4 (LIB-7): a fetched tree with no `[library]` is refused, and the
/// message names the library.
#[test]
fn a_tree_without_a_library_table_is_refused() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", "source = [\"hgl\"]\n");
    world.git(&pricing, &["tag", "2026.12.1"]);
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 1);
    let message = stderr(&output);
    assert!(message.contains("library `pricing`"), "{message}");
    assert!(message.contains("`library`: is missing"), "{message}");
    assert!(world.lock_text().is_none(), "no lock is written");
}

/// Item 4 (LIB-7): a tree whose `[library]` has another name is refused.
#[test]
fn a_tree_with_another_name_is_refused() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", &library("hgl_pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 1);
    let message = stderr(&output);
    assert!(
        message.contains("is `hgl_pricing`, but it is named `pricing`"),
        "{message}"
    );
    assert!(world.lock_text().is_none());
}

/// `manifest` with `[dependencies]` that name each library by its repository
/// and release.
fn uses(manifest: &str, libraries: &[(&str, &PathBuf, &str)]) -> String {
    let mut text = format!("{manifest}\n[dependencies]\n");
    for (name, repository, release) in libraries {
        let git = literal(repository);
        text.push_str(&format!(
            "{name} = {{ git = {git}, release = \"{release}\" }}\n"
        ));
    }
    text
}

/// LIB-3, LIB-9, LIB-10: the project names A1 and B1, B1 names A2, A1 names
/// C2 and A2 names C1. The greatest named of each is locked, and a lock in
/// step is kept.
#[test]
fn a_librarys_own_libraries_are_resolved_and_locked() {
    let world = World::new();
    let (one, two) = ("2026.1.1", "2026.1.2");
    let (c, _) = world.repository("c", &library("c"));
    world.git(&c, &["tag", one]);
    let c2 = world.commit(&c, &format!("{}# 2\n", library("c")));
    world.git(&c, &["tag", two]);
    let (a, _) = world.repository("a", &uses(&library("a"), &[("c", &c, two)]));
    world.git(&a, &["tag", one]);
    let a2 = world.commit(&a, &uses(&library("a"), &[("c", &c, one)]));
    world.git(&a, &["tag", two]);
    let (b, b1) = world.repository("b", &uses(&library("b"), &[("a", &a, two)]));
    world.git(&b, &["tag", one]);
    world.manifest(&uses("", &[("a", &a, one), ("b", &b, one)]));

    let output = world.fetch(&[]);
    assert_status(&output, 0);
    // The releases that are not used are not said to be of the build.
    let short = |commit: &str| commit[..8].to_owned();
    assert_eq!(
        stdout(&output),
        format!(
            "a {two}  fetched  ({})\nb {one}  fetched  ({})\nc {two}  fetched  ({})\n\
             wrote hgl.lock\n",
            short(&a2),
            short(&b1),
            short(&c2)
        )
    );
    let lock = world.lock();
    assert_eq!(lock.libraries.len(), 3);
    for (name, commit) in [("a", &a2), ("b", &b1), ("c", &c2)] {
        assert_eq!(locked_commit(&lock, name), *commit);
    }
    assert!(lock.libraries.iter().all(|library| !library.test));

    let text = world.lock_text();
    for arguments in [&[][..], &["--offline"]] {
        let again = world.fetch(arguments);
        assert_status(&again, 0);
        assert!(!stdout(&again).contains("wrote"), "{}", stdout(&again));
        assert_eq!(world.lock_text(), text);
    }
    // A tree only a library names is fetched again at the locked commit.
    fs::remove_dir_all(world.cache().join("c")).unwrap();
    let again = world.fetch(&[]);
    assert_status(&again, 0);
    assert!(stdout(&again).contains("c 2026.1.2  fetched"));
    assert_eq!(world.trees("c"), std::slice::from_ref(&c2));

    // A lock whose rows are not what the libraries name is resolved anew.
    let old = text.clone().unwrap();
    let without = old.split("\n[[library]]\nname = \"c\"").next().unwrap();
    assert_ne!(without, old);
    fs::write(world.lock_file(), without).unwrap();
    assert_status(&world.fetch(&[]), 0);
    assert_eq!(world.lock_text(), text);
}

/// LIB-9: two libraries that name one library at two addresses are refused,
/// naming both, until the project's own entry decides.
#[test]
fn a_conflict_between_libraries_is_refused_until_the_project_decides() {
    let world = World::new();
    let one = "2026.1.1";
    let (c, pinned) = world.repository("c", &library("c"));
    let (fork, _) = world.repository("fork", &library("c"));
    let mut entries = Vec::new();
    for (name, at) in [("a", &c), ("b", &fork)] {
        world.git(at, &["tag", one]);
        let (repository, _) = world.repository(name, &uses(&library(name), &[("c", at, one)]));
        world.git(&repository, &["tag", one]);
        entries.push((name, repository));
    }
    let named: Vec<(&str, &PathBuf, &str)> = entries
        .iter()
        .map(|(name, repository)| (*name, repository, one))
        .collect();
    let manifest = uses("", &named);
    world.manifest(&manifest);
    let output = world.fetch(&[]);
    assert_status(&output, 1);
    let message = stderr(&output);
    for part in [
        "library `b`".to_owned(),
        c.display().to_string(),
        fork.display().to_string(),
    ] {
        assert!(message.contains(&part), "{message}");
    }
    assert!(world.lock_text().is_none());

    world.manifest(&format!(
        "{manifest}c = {{ git = {}, rev = \"{pinned}\" }}\n",
        literal(&c)
    ));
    assert_status(&world.fetch(&[]), 0);
    assert_eq!(locked_commit(&world.lock(), "c"), pinned);
}

/// Item 4 and LIB-10, a tag moved after the lock was written: while the
/// lock is in step and the tree is in the cache, nothing is looked up and
/// the lock keeps its commit. Once the lock is out of step, the tag is
/// found at another commit and refused, naming both.
#[test]
fn a_tag_moved_after_the_lock_was_written_is_refused() {
    let world = World::new();
    let (pricing, first) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    let one = format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    );
    world.manifest(&one);
    assert_status(&world.fetch(&[]), 0);

    let second = world.commit(&pricing, &format!("{}# moved\n", library("pricing")));
    world.git(&pricing, &["tag", "--force", "2026.12.1"]);
    let in_step = world.fetch(&[]);
    assert_status(&in_step, 0);
    assert!(stdout(&in_step).contains("pricing 2026.12.1  in the cache"));
    assert_eq!(locked_commit(&world.lock(), "pricing"), first);

    // Out of step: another library is named.
    let local = world.path("local");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("hgl.toml"), library("local")).unwrap();
    world.manifest(&format!("{one}local = {{ path = \"../local\" }}\n"));
    let before = world.lock_text();
    let output = world.fetch(&[]);
    assert_status(&output, 1);
    let message = stderr(&output);
    assert!(
        message.contains(&first) && message.contains(&second),
        "{message}"
    );
    assert_eq!(world.lock_text(), before, "the lock is not written");
}

/// Item 5: a second run, the lock in step and every tree in the cache,
/// writes nothing and uses no network: it passes with the repository gone.
#[test]
fn a_second_run_writes_nothing_and_fetches_nothing() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));
    assert_status(&world.fetch(&[]), 0);
    let written = world.lock_text();

    fs::remove_dir_all(&pricing).expect("the repository is removed");
    let output = world.fetch(&[]);
    assert_status(&output, 0);
    assert_eq!(stdout(&output), "pricing 2026.12.1  in the cache\n");
    assert_eq!(world.lock_text(), written);
}

/// Item 5 (LIB-10): a lock out of step is resolved anew, and what it chose
/// before decides nothing: the lock is what a fresh fetch writes.
#[test]
fn a_lock_out_of_step_is_resolved_anew() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    world.git(&pricing, &["tag", "2026.12.2"]);
    let manifest = |release: &str| {
        format!(
            "[dependencies]\npricing = {{ git = {}, release = \"{release}\" }}\n",
            literal(&pricing)
        )
    };
    world.manifest(&manifest("2026.12.2"));
    assert_status(&world.fetch(&[]), 0);
    let fresh = world.lock_text();

    world.manifest(&manifest("2026.12.1"));
    assert_status(&world.fetch(&[]), 0);
    assert_ne!(world.lock_text(), fresh);
    world.manifest(&manifest("2026.12.2"));
    let output = world.fetch(&[]);
    assert_status(&output, 0);
    assert!(
        stdout(&output).contains("in the cache"),
        "{}",
        stdout(&output)
    );
    assert_eq!(world.lock_text(), fresh);
}

/// Item 5 (LIB-13): a library that needs a later compiler is a warning that
/// names both releases, and it is still fetched and locked.
#[test]
fn a_library_for_a_later_compiler_is_locked_with_a_warning() {
    let world = World::new();
    let (pricing, commit) = world.repository(
        "hgl_pricing",
        &format!("{}compiler = \"9999.12.1\"\n", library("pricing")),
    );
    world.git(&pricing, &["tag", "2026.12.1"]);
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 0);
    let warning = stderr(&output);
    assert!(
        warning.contains("library `pricing` needs compiler 9999.12.1"),
        "{warning}"
    );
    assert!(warning.contains(env!("CARGO_PKG_VERSION")), "{warning}");
    assert_eq!(locked_commit(&world.lock(), "pricing"), commit);
}

/// Item 6: `--offline` refuses where anything would be fetched, and writes
/// nothing; once the cache and lock are in place it passes.
#[test]
fn offline_refuses_to_fetch() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));

    let output = world.fetch(&["--offline"]);
    assert_status(&output, 2);
    assert!(stderr(&output).contains("--offline"), "{}", stderr(&output));
    assert!(world.lock_text().is_none());
    assert!(world.trees("pricing").is_empty());

    assert_status(&world.fetch(&[]), 0);
    assert_status(&world.fetch(&["--offline"]), 0);
}

/// Item 6: `--offline` with a `rev` whose tree is not in the cache.
#[test]
fn offline_refuses_a_rev_not_in_the_cache() {
    let world = World::new();
    let (curves, commit) = world.repository("hgl_curves", &library("curves"));
    world.manifest(&format!(
        "[dependencies]\ncurves = {{ git = {}, rev = \"{commit}\" }}\n",
        literal(&curves)
    ));
    let output = world.fetch(&["--offline"]);
    assert_status(&output, 2);
    assert!(
        stderr(&output).contains("not in the cache"),
        "{}",
        stderr(&output)
    );
}

/// Item 7: a `path` library's manifest is checked as a fetched one is.
#[test]
fn a_path_library_with_another_name_is_refused() {
    let world = World::new();
    let local = world.path("local");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("hgl.toml"), library("other")).unwrap();
    world.manifest("[dependencies]\nlocal = { path = \"../local\" }\n");

    let output = world.fetch(&[]);
    assert_status(&output, 1);
    let message = stderr(&output);
    assert!(message.contains("library `local`"), "{message}");
    assert!(
        message.contains("is `other`, but it is named `local`"),
        "{message}"
    );
}

/// LIB-10, #2226: a new lock follows the project umask, and rewrites
/// preserve the permissions set on the existing lock.
#[cfg(unix)]
#[test]
fn fetch_keeps_a_shared_lock_readable() {
    use std::os::unix::fs::PermissionsExt;

    let world = World::new();
    for name in ["local", "extra"] {
        let path = world.path(name);
        fs::create_dir(&path).unwrap();
        fs::write(path.join("hgl.toml"), library(name)).unwrap();
    }
    let one = "[dependencies]\nlocal = { path = \"../local\" }\n";
    let two = format!("{one}extra = {{ path = \"../extra\" }}\n");
    world.manifest(one);
    let lock = world.lock_file();
    let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_status(&world.fetch(&[]), 0);
    assert_eq!(mode(&lock), mode(&world.project().join("hgl.toml")));

    for (permissions, manifest, libraries) in [(0o664, two.as_str(), 2), (0o640, one, 1)] {
        fs::set_permissions(&lock, fs::Permissions::from_mode(permissions)).unwrap();
        world.manifest(manifest);
        assert_status(&world.fetch(&[]), 0);
        assert_eq!(world.lock().libraries.len(), libraries);
        assert_eq!(mode(&lock), permissions);
    }

    fs::remove_file(&lock).unwrap();
    let missing = world.project().join("missing.lock");
    std::os::unix::fs::symlink(&missing, &lock).unwrap();
    assert_status(&world.fetch(&[]), 0);
    assert!(fs::symlink_metadata(&lock).unwrap().is_file());
    assert_eq!(mode(&lock), mode(&world.project().join("hgl.toml")));
    assert!(!missing.exists());
}

/// Item 8: no such address is one message with the library, the address
/// and git's own last line, status 2.
#[test]
fn a_missing_repository_is_a_git_failure() {
    let world = World::new();
    let missing = world.path("no_such_repository");
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&missing)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 2);
    let message = stderr(&output);
    assert!(message.contains("library `pricing`"), "{message}");
    assert!(
        message.contains(&missing.display().to_string()),
        "{message}"
    );
    assert_eq!(message.lines().count(), 1, "{message}");
    assert!(world.lock_text().is_none());
}

/// Item 8: no such tag is a git failure too.
#[test]
fn a_missing_tag_is_a_git_failure() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", &library("pricing"));
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 2);
    assert!(
        stderr(&output).contains("there is no tag 2026.12.1"),
        "{}",
        stderr(&output)
    );
}

/// Items 3 and 8: a fetch that fails after it began leaves no tree.
#[test]
fn a_failed_fetch_leaves_no_tree() {
    let world = World::new();
    let (curves, _) = world.repository("hgl_curves", &library("curves"));
    let absent = "1111111111111111111111111111111111111111";
    world.manifest(&format!(
        "[dependencies]\ncurves = {{ git = {}, rev = \"{absent}\" }}\n",
        literal(&curves)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 2);
    let message = stderr(&output);
    assert!(
        message.contains("library `curves` cannot be fetched"),
        "{message}"
    );
    assert!(
        world.trees("curves").is_empty(),
        "{:?}",
        world.trees("curves")
    );
}

/// LIB-10: a manifest that names no library needs no lock, and none is
/// written.
#[test]
fn a_manifest_with_no_library_writes_no_lock() {
    let world = World::new();
    world.manifest("source = [\"src\"]\n");
    let output = world.fetch(&[]);
    assert_status(&output, 0);
    assert_eq!(stdout(&output), "");
    assert!(world.lock_text().is_none());
}

/// Finding 1 (LIB-10, LIB-11): a lock in step is kept whole. A missing tree
/// is fetched at the commit the lock holds, a library whose tree is in the
/// cache is not looked up (its repository is gone), and a locked release
/// later than the manifest's minimum stays.
#[test]
fn a_lock_in_step_is_kept_and_a_missing_tree_fetched_at_its_commit() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    let (curves, first) = world.repository("hgl_curves", &library("curves"));
    world.git(&curves, &["tag", "2026.12.1"]);
    let later = world.commit(&curves, &format!("{}# later\n", library("curves")));
    world.git(&curves, &["tag", "2026.12.2"]);
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n\
         curves = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing),
        literal(&curves)
    ));
    assert_status(&world.fetch(&[]), 0);
    assert_eq!(locked_commit(&world.lock(), "curves"), first);

    // The lock holds curves at a later release than the manifest's
    // minimum, which is in step (LIB-3); its tree is not in the cache.
    let text = world.lock_text().unwrap();
    let raised = text.replace(&first, &later).replace(
        "name = \"curves\"\nrelease = \"2026.12.1\"",
        "name = \"curves\"\nrelease = \"2026.12.2\"",
    );
    assert_ne!(raised, text);
    fs::write(world.lock_file(), &raised).unwrap();
    fs::remove_dir_all(world.cache().join("curves")).unwrap();
    fs::remove_dir_all(&pricing).unwrap();

    let output = world.fetch(&[]);
    assert_status(&output, 0);
    let printed = stdout(&output);
    assert!(
        printed.contains("pricing 2026.12.1  in the cache"),
        "{printed}"
    );
    // The line names the release the lock holds, not the minimum.
    assert!(printed.contains("curves 2026.12.2  fetched"), "{printed}");
    assert!(!printed.contains("wrote"), "{printed}");
    assert_eq!(world.lock_text().unwrap(), raised, "the lock is unchanged");
    assert_eq!(world.trees("curves"), std::slice::from_ref(&later));

    let again = world.fetch(&[]);
    assert_status(&again, 0);
    assert!(
        stdout(&again).contains("curves 2026.12.2  in the cache"),
        "{}",
        stdout(&again)
    );
    assert_eq!(world.lock_text().unwrap(), raised);
}

/// Finding 2 (LIB-7, LIB-8): a repository with SHA-256 object ids, by an
/// annotated release tag and by `rev`.
#[test]
fn a_sha256_repository_is_fetched_by_release_and_by_rev() {
    let world = World::new();
    let (pricing, commit) = world.repository_as("hgl_pricing", &library("pricing"), "sha256");
    assert_eq!(commit.len(), 64);
    world.git(
        &pricing,
        &["tag", "--annotate", "--message", "a release", "2026.12.1"],
    );
    let (curves, pinned) = world.repository_as("hgl_curves", &library("curves"), "sha256");
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n\
         curves = {{ git = {}, rev = \"{pinned}\" }}\n",
        literal(&pricing),
        literal(&curves)
    ));

    assert_status(&world.fetch(&[]), 0);
    let lock = world.lock();
    assert_eq!(locked_commit(&lock, "pricing"), commit);
    assert_eq!(locked_commit(&lock, "curves"), pinned);
    assert_eq!(world.trees("pricing"), [commit]);
    assert_eq!(world.trees("curves"), [pinned]);
}

/// Finding 3 (LIB-7): a `rev` that is the id of an annotated tag, not of a
/// commit, is refused with both ids, status 1.
#[test]
fn a_rev_naming_a_tag_object_is_refused() {
    let world = World::new();
    let (curves, commit) = world.repository("hgl_curves", &library("curves"));
    world.git(
        &curves,
        &["tag", "--annotate", "--message", "a release", "2026.12.1"],
    );
    let tag_object = world.git(&curves, &["rev-parse", "2026.12.1"]);
    world.manifest(&format!(
        "[dependencies]\ncurves = {{ git = {}, rev = \"{tag_object}\" }}\n",
        literal(&curves)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 1);
    let message = stderr(&output);
    assert!(
        message.contains(&tag_object) && message.contains(&commit),
        "{message}"
    );
    assert!(world.lock_text().is_none());
}

/// Finding 4: an address that is a directory is taken from the project's
/// directory, even where the project's own repository has a remote of
/// that name.
#[test]
fn a_directory_address_is_not_taken_for_a_remote() {
    let world = World::new();
    // A comment of its own, so the two repositories' commits differ.
    let (other, unwanted) =
        world.repository("other", &format!("{}# the remote's\n", library("pricing")));
    world.git(&other, &["tag", "2026.12.1"]);
    world.git(&world.project(), &["init", "--quiet"]);
    let other_address = other.display().to_string();
    world.git(
        &world.project(),
        &["remote", "add", "origin", &other_address],
    );
    let (_, wanted) = world.repository("project/origin", &library("pricing"));
    world.git(&world.path("project/origin"), &["tag", "2026.12.1"]);
    assert_ne!(wanted, unwanted);
    world.manifest("[dependencies]\npricing = { git = \"origin\", release = \"2026.12.1\" }\n");

    assert_status(&world.fetch(&[]), 0);
    assert_eq!(locked_commit(&world.lock(), "pricing"), wanted);
}

/// LIB-7, LIB-10, LIB-12: list the tags and fetch from a drive, even when the
/// root looks like a URL. Only the arguments passed to git may change.
#[cfg(windows)]
#[test]
fn add_keeps_a_verbatim_address_with_a_doubled_drive_separator() {
    let world = World::new();
    let (repo, commit) = world.repository("pricing", &library("pricing"));
    world.git(&repo, &["tag", "2026.12.1"]);
    world.manifest("source = ['src']\n");
    let canonical = repo.canonicalize().unwrap();
    let disk = canonical.to_str().unwrap().strip_prefix(r"\\?\").unwrap();
    let address = format!(r"\\?\{}", disk.replace('\\', "/").replacen(":/", "://", 1));
    assert!(address.contains("://"), "expected a drive path: {address}");

    assert_status(&world.run("add", &["--git", &address]), 0);
    let project = hgl_manifest::Manifest::read_project(&world.project().join("hgl.toml"))
        .unwrap()
        .manifest;
    assert_eq!(
        project.dependencies["pricing"].address("pricing"),
        Some(address.as_str())
    );
    let lock = world.lock();
    assert_eq!(locked_commit(&lock, "pricing"), commit);
    assert!(matches!(&lock.libraries[0].source, Source::Release { git, .. } if git == &address));
}

/// LIB-7, LIB-10, LIB-12: an incomplete UNC must never select a repository
/// on the project's drive or publish its commit under the UNC address.
#[cfg(windows)]
#[test]
fn add_refuses_a_shareless_unc_even_with_a_local_repository() {
    let world = World::new();
    let (decoy, commit) = world.repository("decoy", &library("rates"));
    world.git(&decoy, &["tag", "2026.12.1"]);
    let original = "source = ['src']\n";
    world.manifest(original);

    // Redirect the mistaken drive-root path to a fixture without writing at the drive root.
    let project = world.project().canonicalize().unwrap();
    let ordinary = project.to_str().unwrap().strip_prefix(r"\\?\").unwrap();
    // Join by text: `Path::join` with a rooted path is what Clippy rejects, and
    // the drive-root address must keep the doubled separator.
    let drive = ordinary.get(..2).filter(|drive| drive.ends_with(':'));
    let local = format!(r"{}\\rates", drive.expect("a drive path"));
    let local = local.as_str();
    world.git(
        &world.project(),
        &[
            "config",
            "--file",
            world.git_config().to_str().unwrap(),
            &format!("url.{}.insteadOf", decoy.display()),
            local,
        ],
    );
    let tags = world.git(&world.project(), &["ls-remote", "--tags", "--", local]);
    assert!(tags.contains(&commit), "{tags}");

    let output = world.run("add", &["--git", r"\\?\UNC\rates"]);
    assert_status(&output, 1);
    assert!(stderr(&output).contains("a server and a share"));
    assert_eq!(world.manifest_text(), original);
    assert!(world.lock_text().is_none());
    assert!(world.trees("rates").is_empty());
}

/// LIB-10, LIB-12: git init and checkout use a canonical cache directory
/// containing spaces. Verify the installed file and the commit in the lock.
#[cfg(windows)]
#[test]
fn fetch_checks_out_into_a_verbatim_cache_with_spaces() {
    let world = World::new();
    let (repo, commit) = world.repository("pricing", &library("pricing"));
    world.git(&repo, &["tag", "2026.12.1"]);
    world.manifest("[dependencies]\npricing = { git = '../pricing', release = '2026.12.1' }\n");
    let cache = world.path("library cache");
    fs::create_dir(&cache).unwrap();
    let cache = cache.canonicalize().unwrap();
    assert!(cache.to_str().unwrap().starts_with(r"\\?\"));

    let output = world
        .fetch_command(&[])
        .env(hgl_fetch::CACHE, &cache)
        .output()
        .unwrap();
    assert_status(&output, 0);
    assert_eq!(locked_commit(&world.lock(), "pricing"), commit);
    let file = cache.join("pricing").join(commit).join("README.md");
    assert_eq!(fs::read_to_string(file).unwrap(), "A library.\n");
}

/// Round 1 finding 5 and round 2 finding 1 (LIB-10): a fetch of a project
/// waits for another fetch of it, whatever cache each uses, and reads the
/// manifests only once it has the project. The test holds the project's
/// fetch lock in place of a fetch that uses one cache, starts a fetch that
/// uses another, waits until it says it waits, changes the manifest, and
/// lets go. A fetch with the first cache then keeps that lock.
#[test]
fn a_fetch_waits_for_another_of_the_project_whatever_its_cache() {
    let world = World::new();
    let (pricing, first) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    let second = world.commit(&pricing, &format!("{}# later\n", library("pricing")));
    world.git(&pricing, &["tag", "2026.12.2"]);
    let manifest = |release: &str| {
        format!(
            "[dependencies]\npricing = {{ git = {}, release = \"{release}\" }}\n",
            literal(&pricing)
        )
    };
    world.manifest(&manifest("2026.12.1"));

    let held = fs::File::create(world.project().join(hgl_fetch::FETCH_LOCK_FILE)).unwrap();
    held.lock().expect("the test holds the project");
    let other_cache = world.path("other_cache");
    let mut child = world
        .fetch_command(&[])
        .env(hgl_fetch::CACHE, &other_cache)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the hgl binary starts");
    let mut errors = BufReader::new(child.stderr.take().unwrap());
    let mut line = String::new();
    errors.read_line(&mut line).unwrap();
    assert!(line.contains("waiting for another fetch"), "{line:?}");

    world.manifest(&manifest("2026.12.2"));
    held.unlock().unwrap();
    let output = child.wait_with_output().unwrap();
    assert_status(&output, 0);
    let lock = world.lock();
    assert_eq!(locked_commit(&lock, "pricing"), second);
    assert_ne!(second, first);
    assert!(other_cache.join("pricing").join(&second).is_dir());

    // The other cache has no tree: it is fetched at the locked commit.
    let written = world.lock_text();
    let output = world.fetch(&[]);
    assert_status(&output, 0);
    assert_eq!(world.lock_text(), written);
    assert_eq!(world.trees("pricing"), [second]);
}

/// Finding 7: a name that cannot be a directory of the cache is refused
/// before anything is fetched.
#[test]
fn a_name_that_is_no_cache_directory_is_refused() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    world.manifest(&format!(
        "[dependencies]\n\"../escape\" = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));

    let output = world.fetch(&[]);
    assert_status(&output, 1);
    assert!(
        stderr(&output).contains("library `../escape`"),
        "{}",
        stderr(&output)
    );
    assert!(!world.path("escape").exists());
}

/// Round 3 (#1924 item 5): a second checkout of a project, with its
/// manifest and committed lock and the cache filled, is in step. A fetch
/// there, online or not, passes and leaves the checkout as it was: no
/// fetch lock is made, so a checkout that cannot be written passes too.
#[test]
fn an_in_step_checkout_with_the_cache_filled_is_not_written() {
    let world = World::new();
    let (pricing, _) = world.repository("hgl_pricing", &library("pricing"));
    world.git(&pricing, &["tag", "2026.12.1"]);
    world.manifest(&format!(
        "[dependencies]\npricing = {{ git = {}, release = \"2026.12.1\" }}\n",
        literal(&pricing)
    ));
    assert_status(&world.fetch(&[]), 0);

    let checkout = world.path("checkout");
    fs::create_dir_all(&checkout).unwrap();
    for file in ["hgl.toml", LOCK_FILE] {
        fs::copy(world.project().join(file), checkout.join(file)).unwrap();
    }
    let contents = |directory: &Path| {
        let mut found: Vec<(String, Vec<u8>)> = fs::read_dir(directory)
            .unwrap()
            .map(|entry| {
                let entry = entry.unwrap();
                let name = entry.file_name().into_string().unwrap();
                (name, fs::read(entry.path()).unwrap())
            })
            .collect();
        found.sort();
        found
    };
    let before = contents(&checkout);
    for arguments in [&[][..], &["--offline"][..]] {
        let output = world
            .fetch_command(arguments)
            .current_dir(&checkout)
            .output()
            .expect("the hgl binary runs");
        assert_status(&output, 0);
        assert_eq!(stdout(&output), "pricing 2026.12.1  in the cache\n");
        assert_eq!(contents(&checkout), before, "{arguments:?}");
    }
}

/// LIB-7, LIB-8, LIB-12, LIB-13: choose by compiler, not by tag spelling or
/// repository name. The invalid older manifest must never be read.
#[test]
fn add_git_stops_at_the_first_compatible_release_and_fetches_it() {
    let world = World::new();
    let (repo, _) = world.repository("repo name", "invalid TOML");
    world.git(&repo, &["tag", "2026.12.9"]);
    let chosen = world.commit(
        &repo,
        &format!(
            "{}compiler = '{}'\n",
            library("pricing"),
            hgl_manifest::compiler_release()
        ),
    );
    world.git(&repo, &["tag", "-a", "2026.12.10", "-m", "release"]);
    world.commit(
        &repo,
        &format!("{}compiler = '9999.1.1'\n", library("pricing")),
    );
    world.git(&repo, &["tag", "2026.12.11"]);
    world.commit(&repo, "invalid TOML again");
    world.git(&repo, &["tag", "v2027.1.1"]);
    world.manifest("# source\nsource = ['src']\n");
    let nested = world.project().join("src");
    fs::create_dir(&nested).unwrap();
    let output = world
        .library_command("add", &["--git", "../repo name"])
        .current_dir(nested)
        .output()
        .unwrap();
    assert_status(&output, 0);
    assert_eq!(
        world.manifest_text(),
        "# source\nsource = ['src']\n[dependencies]\npricing = { git = \"../repo name\", release = \"2026.12.10\" }\n"
    );
    assert_eq!(world.trees("pricing"), std::slice::from_ref(&chosen));
    assert_eq!(locked_commit(&world.lock(), "pricing"), chosen);
    assert_status(&world.fetch(&["--offline"]), 0);
}

/// LIB-4, LIB-12, LIB-14: only std has an address by name. Its short entry
/// and the real address in the lock survive a named update.
#[test]
fn add_std_and_update_by_name_use_the_builtin_address() {
    let world = World::new();
    let (repo, _) = world.repository("hgl_std", &library("std"));
    world.git(&repo, &["tag", "2026.11.1"]);
    world.manifest("[dependencies] # keep\n");
    for args in [&[][..], &["std", "--git", "../hgl_std"]] {
        assert_status(&world.run("add", args), 2);
    }
    assert_status(&world.run("add", &["hgl_std"]), 1);
    assert_status(
        &world.run("add", &["std", "--std-address", "../hgl_std"]),
        0,
    );
    assert_eq!(
        world.manifest_text(),
        "[dependencies] # keep\nstd = \"2026.11.1\"\n"
    );
    let chosen = world.commit(&repo, &library("std"));
    world.git(&repo, &["tag", "2026.11.2"]);
    // LIB-13: plain fetch keeps the locked release.
    assert_status(&world.fetch(&[]), 0);
    assert_ne!(locked_commit(&world.lock(), "std"), chosen);
    assert_status(
        &world.run("update", &["std", "--std-address", "../hgl_std"]),
        0,
    );
    assert_eq!(
        world.manifest_text(),
        "[dependencies] # keep\nstd = \"2026.11.2\"\n"
    );
    assert!(world.lock_text().unwrap().contains(STD_ADDRESS));
    assert_eq!(locked_commit(&world.lock(), "std"), chosen);
}

/// LIB-9, LIB-12: one named update touches both entries of that name. A
/// full update also raises test-only releases and keeps rev and path pins.
#[test]
fn update_preserves_the_two_tables_and_pins() {
    let world = World::new();
    for name in ["pricing", "other"] {
        let (repo, _) = world.repository(name, &library(name));
        world.git(&repo, &["tag", "2026.11.1"]);
        world.commit(&repo, &library(name));
        world.git(&repo, &["tag", "2026.11.10"]);
    }
    let (_, rev) = world.repository("pinned", &library("pinned"));
    world.repository("local", &library("local"));
    let original = format!(
        "[dependencies]\n# pinned\npinned={{git='../pinned',rev='{rev}'}}\n\
        pricing = {{ git = '../pricing', release = '2026.11.1' }} # keep\n\
        local = {{path = '../local'}}\n[test-dependencies]\n\
        other={{git='../other',release='2026.11.1'}}\n\
        pricing = {{ git = '../pricing', release = '2026.11.1' }}\n"
    );
    world.manifest(&original);
    assert_status(&world.run("update", &["unknown"]), 1);
    assert_status(&world.run("update", &["pricing"]), 0);
    assert_eq!(
        world.manifest_text(),
        original.replace("release = '2026.11.1'", "release = '2026.11.10'")
    );
    assert_eq!(locked_commit(&world.lock(), "pinned"), rev);
    assert_status(&world.run("update", &[]), 0);
    assert_eq!(
        world.manifest_text(),
        original.replace("'2026.11.1'", "'2026.11.10'")
    );
    assert!(
        world
            .lock()
            .libraries
            .iter()
            .any(|l| l.name == "other" && l.test)
    );
}

/// LIB-12, LIB-13: selection failure publishes no partial edits or lock.
#[test]
fn no_compatible_release_leaves_the_manifest_and_lock_alone() {
    let world = World::new();
    let (repo, _) = world.repository(
        "future",
        &format!("{}compiler='9999.1.1'\n", library("future")),
    );
    world.git(&repo, &["tag", "2026.1.1"]);
    world.manifest("# keep\n");
    let output = world.run("add", &["--git", "../future"]);
    assert_status(&output, 1);
    assert!(stderr(&output).contains(&hgl_manifest::compiler_release().to_string()));
    assert_eq!(world.manifest_text(), "# keep\n");
    assert!(world.lock_text().is_none());
    let (repo, _) = world.repository("a", &library("a"));
    world.git(&repo, &["tag", "2026.1.1"]);
    world.git(&repo, &["tag", "2026.1.2"]);
    let original = "[dependencies]\na={git='../a',release='2026.1.1'}\nfuture={git='../future',release='2026.1.1'}\n";
    world.manifest(original);
    assert_status(&world.fetch(&[]), 0);
    let before = world.lock_text();
    assert_status(&world.run("update", &[]), 1);
    assert_eq!(world.manifest_text(), original);
    assert_eq!(world.lock_text(), before);
}

/// LIB-7, LIB-9, LIB-12: a release that names a directory beside itself is of
/// no use once fetched, and must fail before publication, even with a usable
/// older tag.
#[test]
fn a_local_dependency_refuses_the_selection_before_editing() {
    let world = World::new();
    let (repo, _) = world.repository("rates", &library("rates"));
    world.git(&repo, &["tag", "2026.1.1"]);
    world.commit(
        &repo,
        &format!(
            "{}[dependencies]\nstd = {{ path = '../std' }}\n",
            library("rates")
        ),
    );
    world.git(&repo, &["tag", "2026.1.2"]);
    assert_candidate_refused(&world, "names a local directory");
}

/// LIB-9, LIB-12: add takes a library with its own libraries.
#[test]
fn add_brings_the_librarys_own_libraries() {
    let world = World::new();
    let (rates, _) = world.repository("rates", &library("rates"));
    world.git(&rates, &["tag", "2026.1.1"]);
    let pricing = uses(&library("pricing"), &[("rates", &rates, "2026.1.1")]);
    let (pricing, _) = world.repository("pricing", &pricing);
    world.git(&pricing, &["tag", "2026.1.1"]);
    world.manifest("source = ['src']\n");
    assert_status(&world.run("add", &["--git", "../pricing"]), 0);
    assert!(!world.manifest_text().contains("rates"));
    let names: Vec<String> = world.lock().libraries.into_iter().map(|l| l.name).collect();
    assert_eq!(names, ["pricing", "rates"]);
}

/// LIB-2, LIB-8: a repository can be fetched successfully yet have no
/// manifest file at the tagged root. A directory is not a manifest either.
#[test]
fn missing_or_non_blob_candidate_manifests_are_refused() {
    for directory in [false, true] {
        let world = World::new();
        let (repo, _) = world.repository("rates", &library("rates"));
        world.git(&repo, &["tag", "2026.1.1"]);
        world.git(&repo, &["rm", "hgl.toml"]);
        if directory {
            fs::create_dir(repo.join("hgl.toml")).unwrap();
            fs::write(repo.join("hgl.toml/child"), "child").unwrap();
            world.git(&repo, &["add", "hgl.toml/child"]);
        }
        world.git(&repo, &["commit", "-m", "no root manifest file"]);
        world.git(&repo, &["tag", "2026.1.2"]);
        assert_candidate_refused(&world, "hgl.toml");
    }
}

/// Neither command may publish the bad second release (LIB-10, LIB-12).
fn assert_candidate_refused(world: &World, reason: &str) {
    world.manifest("# keep\n");
    for (command, args) in [("add", &["--git", "../rates"][..]), ("update", &[][..])] {
        if command == "update" {
            world.manifest("[dependencies]\nrates = { git = '../rates', release = '2026.1.1' }\n");
            assert_status(&world.fetch(&[]), 0);
        }
        let manifest = world.manifest_text();
        let lock = world.lock_text();
        let output = world.run(command, args);
        assert_status(&output, 1);
        let message = stderr(&output);
        assert!(
            message.contains("2026.1.2") && message.contains(reason),
            "{message}"
        );
        assert_eq!(world.manifest_text(), manifest);
        assert_eq!(world.lock_text(), lock);
    }
}

/// LIB-10, LIB-12: refuse a moved tag even when there is a newer release.
#[test]
fn update_refuses_a_moved_tag_even_with_a_warm_cache() {
    let world = World::new();
    let (repo, first) = world.repository_as("rates", &library("rates"), "sha256");
    world.git(&repo, &["tag", "2026.1.1"]);
    world.manifest("");
    assert_status(&world.run("add", &["--git", "../rates"]), 0);
    let next = world.commit(&repo, &library("rates"));
    world.git(&repo, &["tag", "-f", "2026.1.1"]);
    let output = world.run("update", &[]);
    assert_status(&output, 1);
    assert!(stderr(&output).contains(&first) && stderr(&output).contains(&next));
    world.git(&repo, &["tag", "2026.1.2"]);
    let before = world.manifest_text();
    assert_status(&world.run("update", &[]), 1);
    assert_eq!(world.manifest_text(), before);
    assert_eq!(locked_commit(&world.lock(), "rates"), first);
}

/// LIB-12, LIB-13: a check uses the lock and cache even after the repository
/// disappears. An update that finds a different library cannot rename the entry.
#[test]
fn check_uses_the_locked_tree_and_update_checks_the_name() {
    let world = World::new();
    let (repo, _) = world.repository("repo", &library("rates"));
    fs::create_dir(repo.join("hgl")).unwrap();
    fs::write(
        repo.join("hgl/rates.hgl"),
        "module rates\nexport fn value() {}\n",
    )
    .unwrap();
    world.commit(&repo, &library("rates"));
    world.git(&repo, &["tag", "2026.1.1"]);
    world.manifest("source = ['src']\n");
    fs::create_dir(world.project().join("src")).unwrap();
    fs::write(
        world.project().join("src/app.hgl"),
        "module app\nexport fn run_app() {}\n",
    )
    .unwrap();
    assert_status(&world.run("add", &["--git", "../repo"]), 0);
    let before = world.manifest_text();
    let lock = world.lock_text();
    world.commit(&repo, &library("other"));
    world.git(&repo, &["tag", "2026.1.2"]);
    let output = world.run("update", &["rates"]);
    assert_status(&output, 1);
    assert!(stderr(&output).contains("other"));
    fs::rename(repo, world.path("away")).unwrap();
    assert_status(&world.run("check", &[]), 0);
    assert_eq!(world.manifest_text(), before);
    assert_eq!(world.lock_text(), lock);
}

/// LIB-12: an edit must not detach the project from a shared manifest.
#[cfg(unix)]
#[test]
fn add_and_update_leave_a_manifest_symlink_in_place() {
    let world = World::new();
    let (repo, _) = world.repository("rates", &library("rates"));
    world.git(&repo, &["tag", "2026.1.2"]);
    let shared = world.path("shared.toml");
    let file = world.project().join("hgl.toml");
    std::os::unix::fs::symlink(&shared, &file).unwrap();
    for (command, args, original) in [
        ("add", &["--git", "../rates"][..], "# shared\n"),
        (
            "update",
            &[][..],
            "[dependencies]\nrates={git='../rates',release='2026.1.1'}\n",
        ),
    ] {
        fs::write(&shared, original).unwrap();
        let output = world.run(command, args);
        assert_status(&output, 2);
        assert!(stderr(&output).contains("symbolic link"));
        assert_eq!(fs::read_link(&file).unwrap(), shared);
        assert_eq!(world.manifest_text(), original);
        assert!(world.lock_text().is_none());
    }
}

/// LIB-6, LIB-12: git supplied the blob, but it is not a UTF-8 manifest.
#[test]
fn invalid_candidate_encoding_is_a_manifest_refusal() {
    let world = World::new();
    let (repo, _) = world.repository("rates", &library("rates"));
    fs::write(repo.join("hgl.toml"), [0xff]).unwrap();
    world.git(&repo, &["commit", "-am", "invalid encoding"]);
    world.git(&repo, &["tag", "2026.1.1"]);
    world.manifest("# keep\n");
    let output = world.run("add", &["--git", "../rates"]);
    assert_status(&output, 1);
    let message = stderr(&output);
    assert!(
        message.contains("2026.1.1") && message.contains("hgl.toml is not UTF-8"),
        "{message}"
    );
    assert_eq!(world.manifest_text(), "# keep\n");
    assert!(world.lock_text().is_none());
}

/// LIB-10: a moved tag takes precedence over a missing manifest at the
/// new commit. Move the tag only after git has printed the original listing.
#[cfg(unix)]
#[test]
fn a_tag_moved_to_a_tree_without_a_manifest_names_both_commits() {
    use std::os::unix::fs::PermissionsExt;

    let world = World::new();
    let (repo, first) = world.repository("rates", &library("rates"));
    world.git(&repo, &["tag", "2026.1.1"]);
    world.manifest("[dependencies]\nrates={git='../rates',release='2026.1.1'}\n");
    assert_status(&world.fetch(&[]), 0);
    world.git(&repo, &["rm", "hgl.toml"]);
    world.git(&repo, &["commit", "-m", "remove manifest"]);
    let second = world.git(&repo, &["rev-parse", "HEAD"]);

    let wrapper = world.path("git");
    executable::publish_executable(
        &wrapper,
        r#"#!/bin/sh
set -e
"$REAL_GIT" "$@"
for arg do
    if [ "$arg" = ls-remote ]; then
        "$REAL_GIT" -C "$REPO" tag -f 2026.1.1 >/dev/null
    fi
done
"#
        .as_bytes(),
        fs::Permissions::from_mode(0o755),
    );
    let path = std::env::join_paths(
        std::iter::once(world.path(""))
            .chain(std::env::split_paths(&std::env::var_os("PATH").unwrap())),
    )
    .unwrap();
    let output = world
        .library_command("update", &[])
        .env("REAL_GIT", which::which("git").unwrap())
        .env("REPO", repo)
        .env("PATH", path)
        .output()
        .unwrap();
    assert_status(&output, 1);
    let message = stderr(&output);
    assert!(
        message.contains(&first) && message.contains(&second),
        "{message}"
    );
    assert_eq!(locked_commit(&world.lock(), "rates"), first);
}

/// A project that uses `pricing`, which uses `rates`, each with a module, and
/// names `probe` for its tests. All are fetched and locked. Gives the
/// repository of `rates` and its commit.
fn locked_project(world: &World) -> (PathBuf, String) {
    let one = "2026.1.1";
    let publish = |name: &str, manifest: &str, module: &str| {
        let (repository, _) = world.repository(name, manifest);
        fs::create_dir(repository.join("hgl")).unwrap();
        fs::write(repository.join("hgl/m.hgl"), module).unwrap();
        let commit = world.commit(&repository, manifest);
        world.git(&repository, &["tag", "-a", one, "-m", "a release"]);
        (repository, commit)
    };
    let (rates, commit) = publish(
        "rates",
        &library("rates"),
        "module rates\nexport fn rate() {}\n",
    );
    let (pricing, _) = publish(
        "pricing",
        &uses(&library("pricing"), &[("rates", &rates, one)]),
        "module pricing\nuse rates::{rate}\nexport fn quote() {}\n",
    );
    let (probe, _) = publish("probe", &library("probe"), "module probe\n");
    world.manifest(&format!(
        "{}[test-dependencies]\nprobe = {{ git = {}, release = \"{one}\" }}\n",
        uses("source = ['src']\n", &[("pricing", &pricing, one)]),
        literal(&probe)
    ));
    fs::create_dir(world.project().join("src")).unwrap();
    fs::write(
        world.project().join("src/app.hgl"),
        "module app\nuse pricing::{quote}\n",
    )
    .unwrap();
    assert_status(&world.fetch(&[]), 0);
    (rates, commit)
}

/// LIB-11, LIB-12: a build command fetches a missing tree at the commit the
/// lock holds, whatever its tag is at now, and only a tree it reads.
#[test]
fn a_build_command_fetches_a_missing_tree_at_the_locked_commit() {
    let world = World::new();
    let (rates, commit) = locked_project(&world);
    let lock = world.lock_text();
    world.commit(&rates, "not a manifest");
    world.git(&rates, &["tag", "--force", "2026.1.1"]);
    for name in ["rates", "probe"] {
        fs::remove_dir_all(world.cache().join(name)).unwrap();
    }
    fs::remove_file(world.project().join(hgl_fetch::FETCH_LOCK_FILE)).unwrap();

    let output = world.run("check", &["--offline"]);
    assert_status(&output, 2);
    assert!(stderr(&output).contains(&commit), "{}", stderr(&output));
    assert!(world.trees("rates").is_empty());

    let output = world.run("check", &["--json"]);
    assert_status(&output, 0);
    let line = format!("hgl: rates 2026.1.1  fetched  ({})\n", &commit[..8]);
    assert_eq!(stderr(&output), line);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert!(report["diagnostics"].is_array());
    assert_eq!(world.trees("rates"), std::slice::from_ref(&commit));
    assert!(world.trees("probe").is_empty(), "only `hgl test` reads it");
    // Nothing in the project is written.
    assert_eq!(world.lock_text(), lock);
    let fetch_lock = world.project().join(hgl_fetch::FETCH_LOCK_FILE);
    assert!(!fetch_lock.exists());

    let again = world.run("check", &["--offline"]);
    assert_status(&again, 0);
    assert!(!stderr(&again).contains("fetched"));
    fs::remove_dir_all(world.cache().join("rates")).unwrap();
    let quiet = world.run("check", &["--quiet"]);
    assert_status(&quiet, 0);
    assert!(!stderr(&quiet).contains("fetched"));
    assert_eq!(world.trees("rates").len(), 1);
    world.run("test", &[]);
    assert_eq!(world.trees("probe").len(), 1);
}

/// LIB-10, LIB-11: a lock whose commit is not what is there is refused, and
/// so is one out of step, which no build command repairs.
#[test]
fn a_build_command_refuses_a_lock_that_does_not_match() {
    let world = World::new();
    let (rates, commit) = locked_project(&world);
    let good = world.lock_text().unwrap();
    let tag = world.git(&rates, &["rev-parse", "2026.1.1"]);
    assert_ne!(tag, commit);
    fs::write(world.lock_file(), good.replace(&commit, &tag)).unwrap();
    let output = world.run("check", &[]);
    assert_status(&output, 2);
    let message = stderr(&output);
    assert!(
        message.contains(&tag) && message.contains(&commit),
        "{message}"
    );
    assert_eq!(world.trees("rates"), std::slice::from_ref(&commit));

    let absent = "0123456789abcdef0123456789abcdef01234567";
    fs::write(world.lock_file(), good.replace(&commit, absent)).unwrap();
    let output = world.run("check", &[]);
    assert_status(&output, 2);
    assert!(stderr(&output).contains("library `rates` cannot be fetched"));

    let marked = good.replace(
        &format!("commit = \"{commit}\"\n"),
        &format!("commit = \"{commit}\"\ntest = true\n"),
    );
    assert_ne!(marked, good);
    fs::write(world.lock_file(), &marked).unwrap();
    let output = world.run("check", &[]);
    assert_status(&output, 2);
    let message = stderr(&output);
    assert!(
        message.contains("`rates`") && message.contains("run `hgl fetch`"),
        "{message}"
    );
    assert_eq!(world.lock_text().unwrap(), marked);
}

/// LIB-9 to LIB-11: a row that no manifest accounts for is not fetched. A
/// build command refuses the lock, and `hgl fetch` writes it anew, though the
/// row's repository is not there.
#[test]
fn a_locked_library_that_nothing_names_is_not_fetched() {
    let world = World::new();
    locked_project(&world);
    let good = world.lock_text().unwrap();
    let extra = format!(
        "{good}\n[[library]]\nname = \"zeta\"\nrelease = \"2026.1.1\"\ngit = \"../absent\"\n\
         commit = \"{}\"\n",
        "0".repeat(40)
    );
    fs::write(world.lock_file(), &extra).unwrap();
    let output = world.run("check", &[]);
    assert_status(&output, 2);
    let message = stderr(&output);
    assert!(
        message.contains("`zeta`, which no manifest names") && message.contains("run `hgl fetch`"),
        "{message}"
    );
    assert_status(&world.fetch(&[]), 0);
    assert_eq!(world.lock_text().unwrap(), good);
}

/// LIB-10, LIB-14: `--std-address` stands for std's address only where the
/// entry that counts leaves it out, also where a locked tree is fetched again.
/// The lock holds the same address for both forms.
#[test]
fn a_locked_std_is_fetched_from_the_address_its_entry_means() {
    let world = World::new();
    let (repository, first) = world.repository("hgl_std", &library("std"));
    world.git(&repository, &["tag", "2026.12.1"]);
    let second = world.commit(&repository, &format!("{}# 2\n", library("std")));
    world.git(&repository, &["tag", "2026.12.2"]);
    // git takes the test's repository for std's own address.
    let config = format!(
        "[url \"{}\"]\n\tinsteadOf = {STD_ADDRESS}\n",
        repository.display().to_string().replace('\\', "/")
    );
    fs::write(world.git_config(), config).unwrap();
    let absent = world.path("absent").display().to_string();
    let bare = |release: &str| format!("std = \"{release}\"\n");
    let explicit =
        |release: &str| format!("std = {{ git = \"{STD_ADDRESS}\", release = \"{release}\" }}\n");
    let (one, two) = ("2026.12.1", "2026.12.2");
    for (ordinary, test, commit, status) in [
        (explicit(one), String::new(), &first, 0),
        (bare(one), String::new(), &first, 2),
        (bare(one), explicit(two), &second, 0),
        (explicit(one), bare(two), &second, 2),
        (explicit(two), bare(one), &second, 0),
        (bare(two), explicit(one), &second, 2),
    ] {
        world.manifest(&format!(
            "[dependencies]\n{ordinary}[test-dependencies]\n{test}"
        ));
        assert_status(&world.fetch(&[]), 0);
        assert_eq!(locked_commit(&world.lock(), "std"), *commit);
        fs::remove_dir_all(world.cache().join("std")).unwrap();
        assert_status(&world.fetch(&["--std-address", &absent]), status);
    }
}

/// LIB-12: each library of the build, what names it in either table, its
/// source, commit, directory and state, with nothing fetched.
#[test]
fn libraries_lists_what_the_lock_holds() {
    let world = World::new();
    let (rates, commit) = locked_project(&world);
    let list = |arguments: &[&str]| {
        let output = world.run("libraries", arguments);
        assert_status(&output, 0);
        output
    };
    let read = |output: &Output| -> serde_json::Value {
        serde_json::from_slice(&output.stdout).expect("JSON")
    };
    let report = read(&list(&["--json"]));
    assert_eq!(report["version"], 1);
    let libraries = report["libraries"].as_array().unwrap();
    let names: Vec<&str> = libraries
        .iter()
        .map(|library| library["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["pricing", "probe", "rates"]);
    let directory = world.cache().join("rates").join(&commit);
    assert_eq!(
        libraries[2],
        serde_json::json!({
            "name": "rates",
            "namedBy": [{ "library": "pricing", "table": "dependencies" }],
            "source": {
                "kind": "release",
                "release": "2026.1.1",
                "git": rates.display().to_string(),
            },
            "commit": commit,
            "directory": directory.display().to_string(),
            "state": "cached",
            "test": false,
        })
    );
    for (index, table, test) in [(0, "dependencies", false), (1, "test-dependencies", true)] {
        assert_eq!(
            libraries[index]["namedBy"],
            serde_json::json!([{ "library": null, "table": table }])
        );
        assert_eq!(libraries[index]["test"], test);
    }

    let printed = stdout(&list(&[]));
    for part in [
        format!(
            "rates 2026.1.1  {}\n  named by   pricing\n  commit     {commit}\n  directory  {}\n  \
             state      cached\n",
            rates.display(),
            directory.display()
        ),
        "named by   hgl.toml [dependencies]\n".to_owned(),
        "(tests only)\n  named by   hgl.toml [test-dependencies]\n".to_owned(),
    ] {
        assert!(printed.contains(&part), "{printed}");
    }

    // A missing tree is said to be missing, and stays so.
    fs::remove_dir_all(world.cache().join("pricing")).unwrap();
    let output = list(&["--json"]);
    let report = read(&output);
    assert_eq!(report["libraries"][0]["state"], "missing");
    assert_eq!(report["libraries"][2]["namedBy"], serde_json::json!([]));
    assert!(stderr(&output).contains("`pricing` is missing from the cache"));
    assert!(world.trees("pricing").is_empty());
}

/// LIB-10, LIB-12: a path library has no commit, a project with no library
/// lists none, and a lock out of step is not listed.
#[test]
fn libraries_lists_a_path_and_refuses_a_stale_lock() {
    let world = World::new();
    world.manifest("source = ['src']\n");
    let none = world.run("libraries", &[]);
    assert_status(&none, 0);
    assert_eq!(stdout(&none), "no libraries\n");

    let local = world.path("local");
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("hgl.toml"), library("local")).unwrap();
    world.manifest("[dependencies]\nlocal = { path = \"../local\" }\n");
    let stale = world.run("libraries", &["--json"]);
    assert_status(&stale, 2);
    assert!(stdout(&stale).is_empty());
    assert!(stderr(&stale).contains("run `hgl fetch`"));

    assert_status(&world.fetch(&[]), 0);
    let output = world.run("libraries", &["--json"]);
    assert_status(&output, 0);
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let library = &report["libraries"][0];
    assert_eq!(
        library["source"],
        serde_json::json!({ "kind": "path", "path": "../local" })
    );
    assert_eq!(library["commit"], serde_json::Value::Null);
    assert_eq!(library["state"], "path");
}

/// A pinned library with a source file consumed by the project.
fn pricing_project(setup: impl FnOnce(&Path)) -> (World, String, &'static str) {
    let world = World::new();
    let manifest = library("pricing");
    let (repo, _) = world.repository("pricing", &manifest);
    fs::create_dir(repo.join("hgl")).unwrap();
    let source = "module pricing\nexport const fn answer() -> i64 => 42\n";
    fs::write(repo.join("hgl/answer.hgl"), source).unwrap();
    setup(&repo);
    let commit = world.commit(&repo, &manifest);
    world.manifest(&format!(
        "source = ['src']\n[dependencies]\npricing = {{ git = {}, rev = '{commit}' }}\n",
        literal(&repo)
    ));
    fs::create_dir(world.project().join("src")).unwrap();
    fs::write(
        world.project().join("src/app.hgl"),
        "module app\nuse pricing::{answer}\ntest first { assert answer() == 42 }\n",
    )
    .unwrap();
    (world, commit, source)
}

/// LIB-11: a dangling sibling is inventoried by its spelling. The source
/// walker still reports it when the cached checkout is used offline.
#[cfg(unix)]
#[test]
fn a_dangling_source_link_survives_fetch_and_offline_reuse() {
    let (world, commit, _) = pricing_project(|repo| {
        std::os::unix::fs::symlink("missing.hgl", repo.join("hgl/old.hgl")).unwrap();
    });
    assert_status(&world.fetch(&[]), 0);
    assert_status(&world.fetch(&["--offline"]), 0);
    let output = world.run("check", &["--offline"]);
    assert_status(&output, 0);
    assert!(
        stderr(&output).contains("old.hgl: its link has no target"),
        "{}",
        stderr(&output)
    );
    let link = world
        .cache()
        .join("pricing")
        .join(commit)
        .join("hgl/old.hgl");
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink("another.hgl", link).unwrap();
    assert_status(&world.fetch(&["--offline"]), 2);
}

/// LIB-10, LIB-11: a good manifest alone cannot vouch for the locked source.
#[test]
fn a_changed_cached_module_is_refused_offline_and_restored_online() {
    let (world, commit, source) = pricing_project(|_| {});
    assert_status(&world.fetch(&[]), 0);
    assert_status(&world.run("check", &["--offline"]), 0);
    let cached = world
        .cache()
        .join("pricing")
        .join(&commit)
        .join("hgl/answer.hgl");
    fs::write(&cached, source.replace("42", "41")).unwrap();
    assert_status(&world.fetch(&["--offline"]), 2);
    assert_status(&world.run("check", &["--offline"]), 2);
    assert_status(&world.fetch(&[]), 0);
    assert_eq!(fs::read_to_string(&cached).unwrap(), source);
    fs::write(&cached, source.replace("42", "41")).unwrap();
    assert_status(&world.run("check", &[]), 0);
    assert_eq!(fs::read_to_string(&cached).unwrap(), source);
    assert_eq!(locked_commit(&world.lock(), "pricing"), commit);
}
