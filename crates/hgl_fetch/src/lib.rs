//! `hgl fetch`: the libraries of `hgl.toml` brought into the cache, and
//! `hgl.lock` written (LIB-10, LIB-11, LIB-13, LIB-14).
//!
//! This crate sits beside the compiler's pipeline, not in it. It reads the
//! project's manifest with [`hgl_manifest`], resolves it, makes sure that the
//! tree of each library that is not a `path` entry is in the [`Cache`], and
//! writes the lock. It fetches with the `git` program, one commit at a time
//! and with no history. A build that reads the lock is another crate's work.
//!
//! [`fetch`] is the one entry. It reports each library as it goes through a
//! callback, and ends in an [`Outcome`] or a [`Failure`], whose
//! [`Failure::status`] is the command's exit status.
//!
//! # For readers coming from C++
//!
//! * `&mut dyn FnMut(Event)` is a reference to any callable taking an
//!   [`Event`], as `std::function<void(Event)>&` is.
//! * `?` returns early with the error of a `Result`, converted where a
//!   `From` or `map_err` says how.

mod cache;
mod git;

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hgl_manifest::{
    LOCK_FILE, Library, Lock, MANIFEST_FILE, Manifest, Release, Requirement, Source, Tree,
    check_in_step, compiler_release, find_manifest, resolve,
};

pub use cache::{CACHE, Cache};

use git::Want;

/// The one library that is found by name (LIB-4, LIB-14).
const STD: &str = "std";

/// What `hgl fetch` is asked to do.
#[derive(Clone, Debug)]
pub struct Options {
    /// Where `hgl.toml` is looked for, and then in each directory above.
    pub start: PathBuf,
    /// Refuse to fetch anything (`--offline`).
    pub offline: bool,
    /// The cache of trees.
    pub cache: Cache,
    /// An address that std is fetched from in place of its own (LIB-14),
    /// where its entry gives none. The lock still holds std's own address:
    /// this changes where the commits come from, not which library it is.
    /// Tests set it, so that none uses the network.
    pub std_address: Option<String>,
}

/// Something to tell the user while fetching.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// One library of the build and where its tree came from, such as
    /// `std 2026.12.1  fetched  (62f36548)`.
    Library(String),
    /// A warning, its text beginning with the file or with `warning:`: a
    /// key the compiler does not know (LIB-6), or a library that needs a
    /// later compiler than this one (LIB-13).
    Warning(String),
}

/// How `hgl fetch` ended, where it ended well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The lock's file, beside the manifest.
    pub lock: PathBuf,
    /// Whether the lock was written. It is not where it was in step and
    /// every tree in the cache, or where it already held these bytes.
    pub wrote: bool,
}

/// Why `hgl fetch` ended with nothing written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// A manifest, a library's tree or the lock is refused (status 1).
    Refused(String),
    /// The fetch could not run: no manifest, git failed, `--offline` and a
    /// tree to fetch, or a file that cannot be written (status 2).
    CannotRun(String),
}

impl Failure {
    /// The exit status of the command that ends with this failure.
    pub fn status(&self) -> u8 {
        match self {
            Failure::Refused(_) => 1,
            Failure::CannotRun(_) => 2,
        }
    }

    /// The one message that says what failed.
    pub fn message(&self) -> &str {
        match self {
            Failure::Refused(message) | Failure::CannotRun(message) => message,
        }
    }
}

/// Fetches the libraries of the project whose manifest is found from
/// `options.start` upward, and writes its lock (LIB-10, LIB-11).
///
/// Where the lock is in step with the manifests and every tree is in the
/// cache, nothing is written and nothing is fetched. Otherwise the
/// manifests are resolved anew, each release's tag is looked up at its
/// address, each missing tree fetched, and the lock written whole, under
/// another name and renamed, only when every library passed.
pub fn fetch(options: &Options, report: &mut dyn FnMut(Event)) -> Result<Outcome, Failure> {
    let start = &options.start;
    let file = find_manifest(start)
        .map_err(|error| Failure::CannotRun(format!("{}: {error}", start.display())))?
        .ok_or_else(|| {
            Failure::CannotRun(format!(
                "there is no {MANIFEST_FILE} in {} or a directory above it",
                start.display()
            ))
        })?;
    let parsed = Manifest::read_project(&file).map_err(|e| Failure::Refused(e.to_string()))?;
    for warning in &parsed.warnings {
        report(Event::Warning(warning.to_string()));
    }
    let project = parsed.manifest;
    let lock_file = project.directory().join(LOCK_FILE);
    let (old, old_text) = read_lock(&lock_file, report)?;

    // In step, and every tree in place: the lock's commits are used as they
    // are, so nothing is fetched and the network is not used.
    let paths = path_manifests(&project);
    let kept = old.as_ref().filter(|lock| {
        check_in_step(Some(lock), &project, &paths).is_ok()
            && lock.libraries.iter().all(|library| {
                commit_of(&library.source)
                    .is_none_or(|commit| options.cache.has(&library.name, commit))
            })
    });
    let in_step_without_lock = old.is_none() && check_in_step(None, &project, &paths).is_ok();

    let mut fetcher = Fetcher {
        options,
        directory: project.directory().to_path_buf(),
        old: old.as_ref(),
        kept,
        compiler: compiler_release(),
        report,
        failure: None,
        current: None,
    };
    let resolved = resolve(&project, |name, requirement| {
        fetcher.current = Some(name.to_owned());
        fetcher.tree(name, requirement).map_err(|failure| {
            let message = failure.message().to_owned();
            fetcher.failure = Some(failure);
            message
        })
    });
    let libraries = match resolved {
        Ok(libraries) => libraries,
        Err(error) => {
            if let Some(failure) = fetcher.failure {
                return Err(failure);
            }
            // A refusal of a library's own manifest (LIB-7) names the
            // library, whose tree's path need not.
            return Err(Failure::Refused(match fetcher.current {
                Some(name) if error.file != project.file => format!("library `{name}`: {error}"),
                _ => error.to_string(),
            }));
        }
    };
    let unchanged = kept.is_some() || in_step_without_lock;
    let text = Lock::new(&project, libraries).write();
    let wrote = !unchanged && old_text.as_deref() != Some(text.as_str());
    if wrote {
        write_atomically(&lock_file, &text).map_err(|error| {
            Failure::CannotRun(format!(
                "{} cannot be written: {error}",
                lock_file.display()
            ))
        })?;
    }
    Ok(Outcome {
        lock: lock_file,
        wrote,
    })
}

/// The lock at `file` and its text, or `None` where there is none.
fn read_lock(
    file: &Path,
    report: &mut dyn FnMut(Event),
) -> Result<(Option<Lock>, Option<String>), Failure> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((None, None)),
        Err(error) => {
            return Err(Failure::CannotRun(format!(
                "{} cannot be read: {error}",
                file.display()
            )));
        }
    };
    let (lock, warnings) = Lock::parse(file, &text).map_err(|e| Failure::Refused(e.to_string()))?;
    for warning in warnings {
        report(Event::Warning(warning.to_string()));
    }
    Ok((Some(lock), Some(text)))
}

/// The manifest of each `path` library the project names, by name, where it
/// can be read; one that cannot is refused by [`resolve`] later.
fn path_manifests(project: &Manifest) -> BTreeMap<String, Manifest> {
    project
        .dependencies
        .iter()
        .chain(&project.test_dependencies)
        .filter_map(|(name, requirement)| {
            let Requirement::Path { path } = requirement.in_directory(project.directory()) else {
                return None;
            };
            let parsed = Manifest::read(&path.join(MANIFEST_FILE)).ok()?;
            Some((name.clone(), parsed.manifest))
        })
        .collect()
}

/// The commit a locked library's tree is kept under; `None` for a `path`.
fn commit_of(source: &Source) -> Option<&str> {
    match source {
        Source::Release { commit, .. } | Source::Rev { commit, .. } => Some(commit),
        Source::Path { .. } => None,
    }
}

/// Writes `text` to `file` under another name in its directory and renames
/// it into place, so a reader sees the old lock or the new one, whole.
fn write_atomically(file: &Path, text: &str) -> io::Result<()> {
    let directory = file.parent().unwrap_or(Path::new("."));
    let mut staged = tempfile::NamedTempFile::new_in(directory)?;
    staged.write_all(text.as_bytes())?;
    staged.persist(file).map_err(|error| error.error)?;
    Ok(())
}

/// What one fetch keeps while [`resolve`] asks for each library's tree.
struct Fetcher<'a> {
    options: &'a Options,
    /// The project's directory: a relative address is taken from it.
    directory: PathBuf,
    /// The lock that was there, if any.
    old: Option<&'a Lock>,
    /// That lock, where it is in step and every tree is in the cache.
    kept: Option<&'a Lock>,
    /// This compiler's release (FND-12).
    compiler: Release,
    report: &'a mut dyn FnMut(Event),
    /// The failure behind the last message given to [`resolve`].
    failure: Option<Failure>,
    /// The library asked for last.
    current: Option<String>,
}

impl Fetcher<'_> {
    /// The tree of library `name`, which `requirement` names.
    fn tree(&mut self, name: &str, requirement: &Requirement) -> Result<Tree, Failure> {
        // The name is a directory of the cache, so it is one name (LIB-16).
        let one_name = !name.is_empty()
            && !name.starts_with(|c: char| c.is_ascii_digit())
            && name.chars().all(|c| c.is_alphanumeric() || c == '_');
        if !one_name && !matches!(requirement, Requirement::Path { .. }) {
            return Err(Failure::Refused(format!(
                "library `{name}`: a library's name is one name of a module path (LIB-16)"
            )));
        }
        let (directory, commit, line) = match requirement {
            Requirement::Path { path } => (path.clone(), None, format!("{name}  path")),
            Requirement::Rev { git, rev } => {
                let state = self.obtain(name, git, Want::Commit(rev), rev)?;
                let line = format!("{name} rev {}  {state}", short(rev));
                (self.options.cache.tree(name, rev), Some(rev.clone()), line)
            }
            Requirement::Release { release, .. } => {
                let (commit, state) = self.release(name, requirement, *release)?;
                let line = match state {
                    "fetched" => format!("{name} {release}  fetched  ({})", short(&commit)),
                    _ => format!("{name} {release}  {state}"),
                };
                (self.options.cache.tree(name, &commit), Some(commit), line)
            }
        };
        let parsed = Manifest::read(&directory.join(MANIFEST_FILE))
            .map_err(|error| Failure::Refused(format!("library `{name}`: {error}")))?;
        (self.report)(Event::Library(line));
        for warning in &parsed.warnings {
            (self.report)(Event::Warning(warning.to_string()));
        }
        let manifest = parsed.manifest;
        // LIB-13: fetch refuses nothing on this ground; it names the library.
        if manifest.needs_later_compiler(&self.compiler)
            && let Some(wanted) = manifest.library.as_ref().and_then(|table| table.compiler)
        {
            (self.report)(Event::Warning(format!(
                "warning: library `{name}` needs compiler {wanted}, and this compiler is {}: a build \
                 refuses it unless told to go on (FND-12)",
                self.compiler
            )));
        }
        Ok(Tree { manifest, commit })
    }

    /// The commit of the release `release` of `name`, and how its tree came
    /// to be in the cache.
    fn release(
        &mut self,
        name: &str,
        requirement: &Requirement,
        release: Release,
    ) -> Result<(String, &'static str), Failure> {
        let address = requirement.address(name).ok_or_else(|| {
            Failure::Refused(format!("`{name}` has no address: give `git` or `path`"))
        })?;
        if let Some(commit) = self.kept.and_then(|lock| locked_commit(lock, name)) {
            return Ok((commit.to_owned(), "in the cache"));
        }
        let from = self.source_address(name, requirement, address);
        let tag = release.to_string();
        if self.options.offline {
            return Err(Failure::CannotRun(format!(
                "--offline: the commit of `{name}` {tag} would be looked up at {from}"
            )));
        }
        let commit = git::tag_commit(&self.directory, &from, &tag)
            .map_err(|line| git_failure(name, &from, &line))?
            .ok_or_else(|| git_failure(name, &from, &format!("there is no tag {tag}")))?;
        // LIB-10: a tag found at another commit than the lock's is refused.
        if let Some(locked) = self.old.and_then(|lock| {
            lock.libraries
                .iter()
                .find_map(|library| match &library.source {
                    Source::Release {
                        release: held,
                        git,
                        commit,
                    } if library.name == name && *held == release && git == address => Some(commit),
                    _ => None,
                })
        }) && *locked != commit
        {
            return Err(Failure::Refused(format!(
                "library `{name}`: the tag {tag} at {from} is at {commit}, but {} holds it at \
                 {locked}; a release's tag does not move",
                LOCK_FILE
            )));
        }
        let state = self.obtain(name, &from, Want::Tag(&tag), &commit)?;
        Ok((commit, state))
    }

    /// The address the commits of `name` are fetched from: std's
    /// replacement where it has one and its entry gives no address.
    fn source_address(&self, name: &str, requirement: &Requirement, address: &str) -> String {
        match (requirement, &self.options.std_address) {
            (Requirement::Release { git: None, .. }, Some(replacement)) if name == STD => {
                replacement.clone()
            }
            _ => address.to_owned(),
        }
    }

    /// Makes sure the tree of `name` at `commit` is in the cache, fetching
    /// `want` from `address` where it is not. Says which it was.
    fn obtain(
        &mut self,
        name: &str,
        address: &str,
        want: Want,
        commit: &str,
    ) -> Result<&'static str, Failure> {
        let cache = &self.options.cache;
        if cache.has(name, commit) {
            return Ok("in the cache");
        }
        if self.options.offline {
            return Err(Failure::CannotRun(format!(
                "--offline: `{name}` at {commit} is not in the cache and would be fetched from \
                 {address}"
            )));
        }
        let unwritable = |error: io::Error| {
            Failure::CannotRun(format!(
                "the cache {} cannot be written: {error}",
                cache.root().display()
            ))
        };
        let stage = cache.stage(name).map_err(unwritable)?;
        let tree = stage.path().join("tree");
        fs::create_dir(&tree).map_err(unwritable)?;
        let fetched = git::fetch_tree(
            &self.directory,
            address,
            want,
            &stage.path().join("git"),
            &tree,
        )
        .map_err(|line| git_failure(name, address, &line))?;
        if fetched != commit {
            return Err(git_failure(
                name,
                address,
                &format!("the tag moved to {fetched} while it was fetched; fetch again"),
            ));
        }
        cache.install(&tree, name, commit).map_err(unwritable)?;
        Ok("fetched")
    }
}

/// The commit `lock` holds for `name`, where its tree is kept.
fn locked_commit<'a>(lock: &'a Lock, name: &str) -> Option<&'a str> {
    lock.libraries
        .iter()
        .find(|library: &&Library| library.name == name)
        .and_then(|library| commit_of(&library.source))
}

/// The failure of git: the library, the address and git's own last line.
fn git_failure(name: &str, address: &str, line: &str) -> Failure {
    Failure::CannotRun(format!(
        "library `{name}` cannot be fetched from {address}: {line}"
    ))
}

/// A commit id cut to eight digits, for a line the user reads.
fn short(commit: &str) -> &str {
    commit.get(..8).unwrap_or(commit)
}
