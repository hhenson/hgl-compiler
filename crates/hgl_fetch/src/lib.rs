//! Library selection and fetching for `hgl add`, `hgl update` and `hgl fetch`,
//! and the locked libraries for the commands that read them (LIB-10 to LIB-14).
//!
//! This crate sits beside the compiler's pipeline, not in it. It reads the
//! project's manifest with [`hgl_manifest`], resolves it, makes sure that the
//! tree of each library that is not a `path` entry is in the [`Cache`], and
//! writes the lock. It fetches with the `git` program, one commit at a time
//! and with no history. [`locked()`] gives the build commands and
//! `hgl libraries` what the lock holds, and changes no file of the project.
//!
//! [`fetch`] and [`change`] report each library as they go through a
//! callback and end in an [`Outcome`] or a [`Failure`], whose
//! [`Failure::status`] is the command's exit status.
//!
//! # For readers coming from C++
//!
//! * `&mut dyn FnMut(Event)` is a reference to any callable taking an
//!   [`Event`], as `std::function<void(Event)>&` is.
//! * `?` returns early with the error of a `Result`, converted where a
//!   `From` or `map_err` says how.

mod cache;
mod choose;
mod git;
mod locked;

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hgl_manifest::{
    LOCK_FILE, Library, Lock, MANIFEST_FILE, Manifest, Release, Requirement, Source, Tree,
    check_in_step, compiler_release, find_manifest, is_remote, resolve,
};
use tempfile::TempDir;

pub use cache::{CACHE, Cache};

pub use choose::Change;
pub use locked::{Locked, LockedLibrary, Missing, Namer, locked};

use choose::Selections;
use git::Want;
use locked::{Stopped, path_manifests, walk};

/// The variables that name a repository, which `git` is run without.
/// Tests clear them too, for the repositories they make.
pub const GIT_REPOSITORY_VARIABLES: [&str; 8] = git::REPOSITORY_VARIABLES;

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
    /// Another fetch of the project is running, and this one waits for it.
    Waiting(String),
}

/// How `hgl fetch` ended, where it ended well.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The lock's file, beside the manifest.
    pub lock: PathBuf,
    /// Whether the lock was written. It is not where it was in step with
    /// the manifests, or where it already held these bytes.
    pub wrote: bool,
}

/// Why `hgl fetch` ended with the lock as it was. A tree fetched before
/// the failure stays in the cache: it is that commit's tree, whatever the
/// failure was.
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
/// Where the lock is in step with the manifests, it is kept as it is: a
/// tree that is missing is fetched at the commit the lock holds (LIB-11),
/// and where every tree is in the cache nothing is fetched and nothing in
/// the project is written, so a checkout that cannot be written passes.
/// Otherwise the manifests are resolved anew, each release's tag is looked
/// up at its address, each missing tree fetched, and the lock written
/// whole, under another name and renamed, only when every library passed.
///
/// One fetch that fetches or writes runs at a time on a project, whatever
/// cache each uses. It takes the lock of [`FETCH_LOCK_FILE`] beside the
/// manifest, reads the manifests and the lock again under it, and lets it
/// go after it writes the lock, so two fetches cannot publish locks from
/// opposite sides of a tag that moves.
pub fn fetch(options: &Options, report: &mut dyn FnMut(Event)) -> Result<Outcome, Failure> {
    execute(options, None, report)
}

/// Chooses releases for add or update, writes the manifest, then fetches
/// under the same project lock (LIB-10, LIB-12, LIB-13).
pub fn change(
    options: &Options,
    change: Change,
    report: &mut dyn FnMut(Event),
) -> Result<Outcome, Failure> {
    if options.offline {
        return Err(Failure::CannotRun(
            "choosing releases needs a tag lookup".to_owned(),
        ));
    }
    execute(options, Some(change), report)
}

fn execute(
    options: &Options,
    change: Option<Change>,
    report: &mut dyn FnMut(Event),
) -> Result<Outcome, Failure> {
    let start = &options.start;
    let file = find_manifest(start)
        .map_err(|error| Failure::CannotRun(format!("{}: {error}", start.display())))?
        .ok_or_else(|| {
            Failure::CannotRun(format!(
                "there is no {MANIFEST_FILE} in {} or a directory above it",
                start.display()
            ))
        })?;
    // First with no lock and no write: it ends here where the lock is in
    // step and every tree is in the cache. What it reports is kept back
    // until then, so a fetch that goes on reports each line once.
    if change.is_none() {
        let mut held_back = Vec::new();
        match attempt(
            options,
            &file,
            &mut |event| held_back.push(event),
            false,
            None,
        ) {
            Attempt::Done(ended) => {
                held_back.into_iter().for_each(&mut *report);
                return ended;
            }
            Attempt::NeedsLock => {}
        }
    }
    let directory = file.parent().unwrap_or(Path::new("."));
    let fetch_lock = directory.join(FETCH_LOCK_FILE);
    let _held = hold(&fetch_lock, || {
        report(Event::Waiting(format!(
            "waiting for another fetch of {} to finish",
            file.display()
        )));
    })
    .map_err(|error| {
        Failure::CannotRun(format!(
            "{} cannot be locked: {error}",
            fetch_lock.display()
        ))
    })?;
    match attempt(options, &file, report, true, change) {
        Attempt::Done(ended) => ended,
        Attempt::NeedsLock => unreachable!("a fetch that holds the lock needs no lock"),
    }
}

/// How one reading of the project ended.
enum Attempt {
    /// It ended, well or not.
    Done(Result<Outcome, Failure>),
    /// It read without the project's lock and has to fetch or write, so it
    /// stopped before either.
    NeedsLock,
}

/// Reads the manifests and the lock of the project whose manifest is
/// `file`, brings the trees into the cache and writes the lock. With
/// `locked` false it fetches and writes nothing, and asks for the lock
/// where it would have to.
fn attempt(
    options: &Options,
    file: &Path,
    report: &mut dyn FnMut(Event),
    locked: bool,
    change: Option<Change>,
) -> Attempt {
    let lock_file = file.with_file_name(LOCK_FILE);
    let (old, old_text) = match read_lock(&lock_file, report) {
        Ok(read) => read,
        Err(failure) => return Attempt::Done(Err(failure)),
    };
    let project = match change {
        Some(change) => choose::apply(options, file, change, old.as_ref()),
        None => Manifest::read_project(file)
            .map(|parsed| (parsed, Selections::new()))
            .map_err(|error| Failure::Refused(error.to_string())),
    };
    let (parsed, selections) = match project {
        Ok(pair) => pair,
        Err(failure) => return Attempt::Done(Err(failure)),
    };
    for warning in &parsed.warnings {
        report(Event::Warning(warning.to_string()));
    }
    let project = parsed.manifest;
    let paths = path_manifests(&project, old.as_ref()).manifests;
    let in_step = check_in_step(old.as_ref(), &project, &paths).is_ok();
    let mut fetcher = Fetcher::new(options, &selections, &project, old.as_ref(), locked);
    // A lock in step is kept: it may hold a later release than the
    // manifest's minimum, which a lock written anew would not (LIB-3).
    if in_step {
        let kept = match &old {
            Some(lock) => fetcher.keep_all(lock, paths),
            None => Ok(true),
        };
        if fetcher.needs_lock {
            return Attempt::NeedsLock;
        }
        match kept {
            Ok(true) => {
                let libraries = old
                    .as_ref()
                    .map_or(&[][..], |lock| lock.libraries.as_slice());
                fetcher.report_used(libraries, report);
                return Attempt::Done(Ok(Outcome {
                    lock: lock_file,
                    wrote: false,
                }));
            }
            // What the libraries name is not what the lock holds.
            Ok(false) => fetcher.pending.clear(),
            Err(failure) => {
                fetcher.report_all(report);
                return Attempt::Done(Err(failure));
            }
        }
    }
    // A lock out of step is written. Under `--offline` the reading goes on,
    // to refuse what it would fetch before the project is touched.
    if !locked && !options.offline {
        return Attempt::NeedsLock;
    }
    let resolved = resolve(&project, |name, requirement| {
        fetcher.current = Some(name.to_owned());
        fetcher.tree(name, requirement).map_err(|failure| {
            let message = failure.message().to_owned();
            fetcher.failure = Some(failure);
            message
        })
    });
    if fetcher.needs_lock {
        return Attempt::NeedsLock;
    }
    let libraries = match resolved {
        Ok(libraries) => libraries,
        Err(error) => {
            fetcher.report_all(report);
            if let Some(failure) = fetcher.failure {
                return Attempt::Done(Err(failure));
            }
            // A refusal of a library's own manifest (LIB-7) names the
            // library, whose tree's path need not.
            return Attempt::Done(Err(Failure::Refused(match fetcher.current {
                Some(name) if error.file != project.file => format!("library `{name}`: {error}"),
                _ => error.to_string(),
            })));
        }
    };
    fetcher.report_used(&libraries, report);
    let text = Lock::new(&project, libraries).write();
    let wrote = old_text.as_deref() != Some(text.as_str());
    if wrote {
        if !locked {
            return Attempt::NeedsLock;
        }
        if let Err(error) = write_atomically(&lock_file, &text) {
            return Attempt::Done(Err(Failure::CannotRun(format!(
                "{} cannot be written: {error}",
                lock_file.display()
            ))));
        }
    }
    Attempt::Done(Ok(Outcome {
        lock: lock_file,
        wrote,
    }))
}

/// The file, beside the manifest, whose lock one fetch of the project holds
/// from reading the manifests to writing `hgl.lock`. It holds nothing and is
/// left in place: a file lock ends with the process, so a fetch that stops
/// leaves no lock behind.
pub const FETCH_LOCK_FILE: &str = ".hgl-fetch.lock";

/// Takes the lock of `file`, making it where it is missing, and calls
/// `waiting` first where another process holds it. The lock is let go when
/// the file is dropped. The hgraph driver takes its locks with it too.
pub fn hold(file: &Path, waiting: impl FnOnce()) -> io::Result<fs::File> {
    let handle = fs::File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(file)?;
    match handle.try_lock() {
        Ok(()) => {}
        Err(fs::TryLockError::WouldBlock) => {
            waiting();
            handle.lock()?;
        }
        Err(fs::TryLockError::Error(error)) => return Err(error),
    }
    Ok(handle)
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

/// Stages a lock or manifest beside its destination so readers see a whole file.
fn write_atomically(file: &Path, text: &str) -> io::Result<()> {
    let directory = file.parent().unwrap_or(Path::new("."));
    let is_manifest = file.file_name().is_some_and(|name| name == MANIFEST_FILE);
    #[allow(unused_mut)]
    let mut builder = tempfile::Builder::new();
    let permissions = if is_manifest {
        // Persist replaces the directory entry itself, which would sever a link.
        let metadata = fs::symlink_metadata(file)?;
        if metadata.is_symlink() {
            return Err(io::Error::other(
                "cannot replace a symbolic link to a manifest",
            ));
        }
        Some(metadata.permissions())
    } else {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let permissions = match fs::symlink_metadata(file) {
                Ok(metadata) if metadata.is_file() => Some(metadata.permissions()),
                Ok(_) => None,
                Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            if permissions.is_none() {
                // A new regular lock follows the same umask as other project files.
                builder.permissions(fs::Permissions::from_mode(0o666));
            }
            permissions
        }
        #[cfg(not(unix))]
        None
    };
    let mut staged = builder.tempfile_in(directory)?;
    staged.write_all(text.as_bytes())?;
    if let Some(permissions) = permissions {
        staged.as_file().set_permissions(permissions)?;
    }
    staged.persist(file).map_err(|error| error.error)?;
    Ok(())
}

impl Options {
    /// Use the test replacement only for std by name (LIB-14).
    fn source_address<'a>(
        &'a self,
        name: &str,
        requirement: &Requirement,
        address: &'a str,
    ) -> &'a str {
        match requirement {
            Requirement::Release { git: None, .. } if name == STD => {
                self.std_address.as_deref().unwrap_or(address)
            }
            _ => address,
        }
    }
}

/// LIB-7, LIB-10, LIB-12: resolve a directory for git without changing the
/// address recorded in the manifest and lock.
fn locate(directory: &Path, address: &str) -> Result<String, Failure> {
    let address = plain_path(address).map_err(Failure::Refused)?;
    if is_remote(&address) {
        return Ok(address.into_owned());
    }
    // On a verbatim base, Path::join folds `..` even across junctions and
    // drops `.` and trailing separators.
    let directory = directory.to_string_lossy();
    let directory = plain_path(&directory).map_err(Failure::Refused)?;
    Ok(Path::new(directory.as_ref())
        .join(address.as_ref())
        .display()
        .to_string())
}

/// Git for Windows rejects verbatim paths (#2039). Change only the disk
/// or UNC prefix so git sees the exact spelling of the remaining path.
/// `Cow` borrows the original text unless we need to build a new prefix or root.
fn plain_path(path: &str) -> Result<Cow<'_, str>, String> {
    if !cfg!(windows) {
        return Ok(Cow::Borrowed(path));
    }
    let verbatim = path.strip_prefix(r"\\?\");
    let unc = match verbatim {
        Some("UNC") => Some(""),
        Some(rest) => rest.strip_prefix(r"UNC\"),
        None => path.strip_prefix(r"\\").or_else(|| path.strip_prefix("//")),
    };
    if let Some(unc) = unc {
        // LIB-7: without both names, join can attach the project drive to
        // the server name and select an unrelated local repository.
        let mut names = unc.split(['\\', '/']);
        let server = names.next().unwrap_or_default();
        let share = names.next().unwrap_or_default();
        if server.is_empty() || share.is_empty() {
            return Err(format!("{path}: a UNC path needs a server and a share"));
        }
        if verbatim.is_some() {
            return Ok(Cow::Owned(format!(r"\\{unc}")));
        }
    }
    let disk = verbatim.unwrap_or(path);
    if let [drive, b':', ..] = disk.as_bytes()
        && drive.is_ascii_alphabetic()
    {
        // The first two bytes are ASCII, so this split is on a character boundary.
        let (root, suffix) = disk.split_at(2);
        if suffix.starts_with("//") {
            // Git treats D:// as a transport. Collapse only slashes at the drive root.
            return Ok(Cow::Owned(format!(
                "{root}/{}",
                suffix.trim_start_matches('/')
            )));
        }
        if suffix.is_empty() && verbatim.is_some() {
            // A bare verbatim drive is rooted, whereas ordinary `C:` is relative.
            return Ok(Cow::Owned(format!(r"{root}\")));
        }
        if suffix.starts_with(['/', '\\']) {
            return Ok(Cow::Borrowed(disk));
        }
    }
    Ok(Cow::Borrowed(path))
}

/// What one fetch keeps while [`resolve`] asks for each library's tree.
struct Fetcher<'a> {
    /// Commits already inspected by add or update, by library name.
    selections: &'a Selections,
    options: &'a Options,
    /// The project's manifest: a relative directory address is taken from
    /// its directory.
    project: &'a Manifest,
    /// The lock that was there, if any.
    old: Option<&'a Lock>,
    /// This compiler's release (FND-12).
    compiler: Release,
    /// What to report of each tree, kept until it is known which are used.
    pending: Vec<Pending>,
    /// The failure behind the last message given to [`resolve`].
    failure: Option<Failure>,
    /// The library asked for last.
    current: Option<String>,
    /// Whether this fetch may fetch: it holds the project's lock, or it
    /// writes nothing in the project ([`locked()`]).
    locked: bool,
    /// Set where it may not and would have to fetch.
    needs_lock: bool,
}

/// What to report of one tree.
struct Pending {
    name: String,
    /// The release it was asked for by, where it was: two releases of one
    /// library may be read, and one is used (LIB-3).
    release: Option<Release>,
    events: Vec<Event>,
}

/// How a tree came to be in the cache where this run put it there.
const FETCHED: &str = "fetched";

/// Which tree of a library an entry or a row of the lock comes to.
enum Version {
    /// The directory it is read from.
    Path(PathBuf),
    /// The commit an entry's `rev` names.
    Rev(String),
    /// A release and the commit of its tag.
    Release(Release, String),
}

impl Version {
    /// That of a row of the lock, whose `path` starts at `project`, the
    /// project's directory.
    fn of(source: &Source, project: &Path) -> Version {
        match source {
            Source::Path { path, .. } => Version::Path(project.join(path)),
            Source::Rev { commit, .. } => Version::Rev(commit.clone()),
            Source::Release {
                release, commit, ..
            } => Version::Release(*release, commit.clone()),
        }
    }

    /// Where the tree of library `name` is.
    fn directory(&self, name: &str, cache: &Cache) -> PathBuf {
        match self {
            Version::Path(path) => path.clone(),
            Version::Rev(commit) | Version::Release(_, commit) => cache.tree(name, commit),
        }
    }

    /// The release, where it was asked for by one.
    fn release(&self) -> Option<Release> {
        match self {
            Version::Release(release, _) => Some(*release),
            Version::Path(_) | Version::Rev(_) => None,
        }
    }

    /// The line that says how the tree of `name` came to be there: `state`,
    /// as [`Fetcher::obtain`] gives it.
    fn line(&self, name: &str, state: &str) -> String {
        match self {
            Version::Path(_) => format!("{name}  path"),
            Version::Rev(commit) => format!("{name} rev {}  {state}", short(commit)),
            Version::Release(release, commit) if state == FETCHED => {
                format!("{name} {release}  {state}  ({})", short(commit))
            }
            Version::Release(release, _) => format!("{name} {release}  {state}"),
        }
    }
}

/// The entry that a locked library was resolved from, for the form of its
/// address: the project's own that counts, as [`resolve`] takes it, or one of
/// the libraries whose manifests are `known`.
fn entry_of<'m>(
    project: &'m Manifest,
    known: &'m BTreeMap<String, Manifest>,
    name: &str,
) -> Option<&'m Requirement> {
    project.requirement(name).or_else(|| {
        known
            .values()
            .find_map(|manifest| manifest.dependencies.get(name))
    })
}

impl<'a> Fetcher<'a> {
    fn new(
        options: &'a Options,
        selections: &'a Selections,
        project: &'a Manifest,
        old: Option<&'a Lock>,
        locked: bool,
    ) -> Self {
        Fetcher {
            selections,
            options,
            project,
            old,
            compiler: compiler_release(),
            pending: Vec::new(),
            failure: None,
            current: None,
            locked,
            needs_lock: false,
        }
    }

    /// Reports every tree that was read.
    fn report_all(&mut self, report: &mut dyn FnMut(Event)) {
        self.pending
            .drain(..)
            .flat_map(|pending| pending.events)
            .for_each(report);
    }

    /// Reports the trees that `libraries` use, in their order.
    fn report_used(&mut self, libraries: &[Library], report: &mut dyn FnMut(Event)) {
        // LIB-3: the first report for the chosen release, in lock order.
        let mut reports = BTreeMap::new();
        for pending in &mut self.pending {
            reports
                .entry((pending.name.as_str(), pending.release))
                .or_insert(&mut pending.events);
        }
        for library in libraries {
            let release = match &library.source {
                Source::Release { release, .. } => Some(*release),
                _ => None,
            };
            if let Some(events) = reports.remove(&(library.name.as_str(), release)) {
                events.drain(..).for_each(&mut *report);
            }
        }
    }

    /// Makes sure the tree of a locked library that is no `path` is in the
    /// cache, at the lock's commit (LIB-11). Says which it was. `known` holds
    /// the libraries' manifests that are read.
    fn keep(
        &mut self,
        library: &Library,
        known: &BTreeMap<String, Manifest>,
        verified: bool,
    ) -> Result<&'static str, Failure> {
        let name = &library.name;
        let (Source::Release { git, commit, .. } | Source::Rev { git, commit, .. }) =
            &library.source
        else {
            return Ok("path");
        };
        Cache::check_name(name).map_err(Failure::Refused)?;
        // The lock holds std's address whether its entry gives it or not.
        let address = if name == STD
            && let Some(entry) = entry_of(self.project, known, name)
        {
            self.options.source_address(name, entry, git)
        } else {
            git
        };
        let from = locate(self.project.directory(), address)?;
        // The cached-first walk already read this tree's whole inventory.
        if verified {
            return Ok("in the cache");
        }
        self.obtain(name, &from, Want::Commit(commit), commit)
    }

    /// Keeps each library of `lock`, which is in step with `manifests`, those
    /// of its `path` libraries. Gives whether it is with what the fetched ones
    /// name too.
    fn keep_all(
        &mut self,
        lock: &Lock,
        mut manifests: BTreeMap<String, Manifest>,
    ) -> Result<bool, Failure> {
        let (project, options) = (self.project, self.options);
        let refuse = |name: &str, error: hgl_manifest::Error| {
            Failure::Refused(format!("library `{name}`: {error}"))
        };
        for library in &lock.libraries {
            if let Source::Path { .. } = library.source {
                let name = &library.name;
                let version = Version::of(&library.source, project.directory());
                let manifest = self.read(name, &version, "path")?;
                manifest
                    .check_library_name(name)
                    .map_err(|error| refuse(name, error))?;
                // The tree is live: the lock is held to what is read last.
                manifests.insert(name.clone(), manifest);
            }
        }
        let load = |library: &Library,
                    known: &BTreeMap<String, Manifest>,
                    verified: bool|
         -> Result<Manifest, Failure> {
            let name = &library.name;
            let state = self.keep(library, known, verified)?;
            let version = Version::of(&library.source, project.directory());
            let manifest = self.read(name, &version, state)?;
            manifest
                .check_library(name)
                .map_err(|error| refuse(name, error))?;
            Ok(manifest)
        };
        match walk(
            lock,
            project,
            &mut manifests,
            true,
            Missing::Fetch,
            &options.cache,
            load,
        ) {
            Ok(()) => Ok(true),
            Err(Stopped::OutOfStep(_)) => Ok(false),
            Err(Stopped::Failed(failure)) => Err(failure),
        }
    }

    /// The tree of library `name`, which `requirement` names.
    fn tree(&mut self, name: &str, requirement: &Requirement) -> Result<Tree, Failure> {
        if !matches!(requirement, Requirement::Path { .. }) {
            Cache::check_name(name).map_err(Failure::Refused)?;
        }
        let (version, state) = match requirement {
            Requirement::Path { path } => (Version::Path(path.clone()), "path"),
            Requirement::Rev { git, rev } => {
                let from = locate(self.project.directory(), git)?;
                let state = self.obtain(name, &from, Want::Commit(rev), rev)?;
                (Version::Rev(rev.clone()), state)
            }
            Requirement::Release { release, .. } => {
                let (commit, state) = self.release(name, requirement, *release)?;
                (Version::Release(*release, commit), state)
            }
        };
        let manifest = self.read(name, &version, state)?;
        let commit = match version {
            Version::Path(_) => None,
            Version::Rev(commit) | Version::Release(_, commit) => Some(commit),
        };
        Ok(Tree { manifest, commit })
    }

    /// Reads the manifest of the tree `version` of `name`, and keeps its line,
    /// with `state`, and its warnings to be reported.
    fn read(&mut self, name: &str, version: &Version, state: &str) -> Result<Manifest, Failure> {
        let directory = version.directory(name, &self.options.cache);
        let parsed = Manifest::read(&directory.join(MANIFEST_FILE))
            .map_err(|error| Failure::Refused(format!("library `{name}`: {error}")))?;
        let mut events = vec![Event::Library(version.line(name, state))];
        for warning in &parsed.warnings {
            events.push(Event::Warning(warning.to_string()));
        }
        let manifest = parsed.manifest;
        // LIB-13: fetch refuses nothing on this ground; it names the library.
        if manifest.needs_later_compiler(&self.compiler)
            && let Some(wanted) = manifest.library.as_ref().and_then(|table| table.compiler)
        {
            events.push(Event::Warning(format!(
                "warning: library `{name}` needs compiler {wanted}, and this compiler is {}: a \
                 build refuses it unless told to go on (FND-12)",
                self.compiler
            )));
        }
        self.pending.push(Pending {
            name: name.to_owned(),
            release: version.release(),
            events,
        });
        Ok(manifest)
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
        let from = locate(
            self.project.directory(),
            self.options.source_address(name, requirement, address),
        )?;
        let tag = release.to_string();
        if self.options.offline {
            return Err(Failure::CannotRun(format!(
                "--offline: the commit of `{name}` {tag} would be looked up at {from}"
            )));
        }
        if !self.locked {
            return Err(self.ask_for_lock());
        }
        let commit = match self.selections.get(name) {
            Some((chosen, commit)) if *chosen == release => commit.clone(),
            _ => self.look_up(name, &from, release)?,
        };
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
                "library `{name}`: the tag {tag} at {from} is at {commit}, but {LOCK_FILE} holds \
                 it at {locked}; a release's tag does not move"
            )));
        }
        let state = self.obtain(name, &from, Want::Tag(&tag), &commit)?;
        Ok((commit, state))
    }

    /// The commit the tag `release` at `from` names, looked up from a new
    /// repository so no remote of one around it is taken for the address.
    fn look_up(&self, name: &str, from: &str, release: Release) -> Result<String, Failure> {
        let stage = self.stage(name)?;
        let probe = stage.path().join("probe");
        git::init(&probe, "")
            .and_then(|()| git::releases(&probe, from, Some(release)))
            .map_err(|line| git_failure(name, from, &line))?
            .remove(&release)
            .ok_or_else(|| git_failure(name, from, &format!("there is no tag {release}")))
    }

    /// Notes that this fetch has to take the project's lock to go on, and
    /// gives the failure that stops [`resolve`]; it is not reported.
    fn ask_for_lock(&mut self) -> Failure {
        self.needs_lock = true;
        Failure::CannotRun("the project's lock is needed".to_owned())
    }

    /// A staging directory in the cache for `name`.
    fn stage(&self, name: &str) -> Result<TempDir, Failure> {
        self.options
            .cache
            .stage(name)
            .map_err(|error| self.unwritable(&error))
    }

    /// The failure of a cache that cannot be written.
    fn unwritable(&self, error: &io::Error) -> Failure {
        Failure::CannotRun(format!(
            "the cache {} cannot be written: {error}",
            self.options.cache.root().display()
        ))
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
        if !self.locked {
            return Err(self.ask_for_lock());
        }
        let stage = self.stage(name)?;
        let tree = stage.path().join("tree");
        let git_dir = stage.path().join("git");
        fs::create_dir(&tree).map_err(|error| self.unwritable(&error))?;
        let fetched = git::init(&git_dir, commit)
            .and_then(|()| git::fetch_tree(&git_dir, &tree, address, want))
            .map_err(|line| git_failure(name, address, &line))?;
        if fetched != commit {
            return Err(match want {
                // Both git calls worked: the tag moved between them.
                Want::Tag(tag) => moved(name, tag, address, commit, &fetched),
                // LIB-11: a commit is named, not a tag that peels to one.
                Want::Commit(_) => Failure::Refused(format!(
                    "library `{name}`: {commit} at {address} is not a commit but a tag of the \
                     commit {fetched}; a `rev`, or a `commit` of {LOCK_FILE}, is a commit's own id"
                )),
            });
        }
        cache
            .install(&tree, name, commit)
            .map_err(|error| self.unwritable(&error))?;
        Ok(FETCHED)
    }
}

/// The refusal of a release whose tag moved between its lookup and its
/// fetch (LIB-10): both commits named.
fn moved(name: &str, tag: &str, address: &str, before: &str, now: &str) -> Failure {
    Failure::Refused(format!(
        "library `{name}`: the tag {tag} at {address} moved from {before} to {now} while it \
         was fetched; a release's tag does not move"
    ))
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

#[cfg(test)]
mod tests {
    use super::{
        Cache, Fetcher, Lock, Manifest, Options, Selections, is_remote, locate, path_manifests,
        plain_path,
    };
    use std::fs;
    use std::path::Path;

    /// LIB-10: a path library that changes after the lock was first checked
    /// is held to the lock as it is read last.
    #[test]
    fn a_path_library_changed_between_two_reads_is_out_of_step() {
        let dir = tempfile::tempdir().unwrap();
        let entry = "[dependencies]\nlocal = { path = \"local\" }\n";
        let library = dir.path().join("local/hgl.toml");
        fs::create_dir(dir.path().join("local")).unwrap();
        fs::write(&library, "[library]\nname = \"local\"\n").unwrap();
        let project = Manifest::parse_project(&dir.path().join("hgl.toml"), entry)
            .unwrap()
            .manifest;
        let text = format!(
            "{}\n[[library]]\nname = \"local\"\npath = \"local\"\n",
            entry.replace("[dep", "[project.dep")
        );
        let (lock, _) = Lock::parse(&dir.path().join("hgl.lock"), &text).unwrap();
        let options = Options {
            start: dir.path().to_path_buf(),
            offline: true,
            cache: Cache::new(dir.path().join("cache")),
            std_address: None,
        };
        let selections = Selections::new();
        let keep = |snapshot| {
            Fetcher::new(&options, &selections, &project, Some(&lock), true)
                .keep_all(&lock, snapshot)
        };
        let snapshot = path_manifests(&project, Some(&lock)).manifests;
        assert_eq!(keep(snapshot.clone()), Ok(true));
        fs::write(
            &library,
            "[library]\nname = \"local\"\n[dependencies]\nother = { path = \"../other\" }\n",
        )
        .unwrap();
        assert_eq!(keep(snapshot), Ok(false));
    }

    #[test]
    fn urls_and_host_paths_are_remote() {
        assert!(is_remote("https://github.com/hhenson/hgl_std"));
        assert!(is_remote("ssh://git@example.com/team/pricing"));
        assert!(is_remote("git@example.com:team/pricing"));
        assert!(!is_remote("origin"));
        assert!(!is_remote("../libs/pricing"));
        assert!(!is_remote("/srv/libs/pricing"));
        assert!(!is_remote("libs/a:b"), "a colon after a slash is in a path");
        assert!(!is_remote("./libs://a/../rates"), "and so is `://`");
    }

    /// LIB-7: a one-letter host is an ssh alias except on Windows, where it
    /// is a drive.
    #[test]
    fn a_colon_after_one_letter_is_a_drive_only_on_windows() {
        assert_eq!(is_remote("g:team/pricing"), !cfg!(windows));
        assert_eq!(is_remote("C:\\libs\\pricing"), !cfg!(windows));
    }

    /// LIB-7, LIB-12: only directory addresses are resolved against the project.
    #[test]
    fn locate_keeps_remotes_and_resolves_local_paths() {
        let dir = Path::new(if cfg!(windows) {
            r"C:\work\project"
        } else {
            "/work/project"
        });
        assert_eq!(
            locate(dir, "https://github.com/hhenson/hgl_std").unwrap(),
            "https://github.com/hhenson/hgl_std"
        );
        assert_eq!(
            locate(dir, "git@example.com:team/pricing").unwrap(),
            "git@example.com:team/pricing"
        );
        // Compare strings, not `Path`: `Path` equality ignores `.` and trailing `/`.
        for address in ["./pricing", "rates/", "junction/../rates/", r"rates\.\"] {
            assert_eq!(
                locate(dir, address).unwrap(),
                dir.join(address).display().to_string(),
                "{address}"
            );
        }
    }

    /// LIB-7, LIB-10, LIB-12: keep the root and the literal suffix of a git
    /// address. On other platforms these backslashes are ordinary characters.
    #[test]
    fn plain_path_changes_only_verbatim_windows_drives_and_shares() {
        for (path, windows) in [
            (r"\\?\C:", r"C:\"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\C:/", "C:/"),
            (r"\\?\d:/libs/./rates/", "d:/libs/./rates/"),
            (r"\\?\C:\libs\.\rates\", r"C:\libs\.\rates\"),
            (
                r"\\?\UNC\server\share\..\rates/",
                r"\\server\share\..\rates/",
            ),
            (r"\\?\Volume{abc}\rates", r"\\?\Volume{abc}\rates"),
            (r"\\?\C:rates", r"\\?\C:rates"),
            ("C://libs//rates/", "C:/libs//rates/"),
            (r"\\?\C:///libs//rates/", "C:/libs//rates/"),
            ("C:", "C:"),
            ("C:rates", "C:rates"),
            (r"C:\libs\..\rates\", r"C:\libs\..\rates\"),
            (r"\\server\share\rates", r"\\server\share\rates"),
        ] {
            let expected = if cfg!(windows) { windows } else { path };
            assert_eq!(plain_path(path).unwrap(), expected, "{path}");
        }
    }

    /// LIB-7: a missing server or share must never resolve on the project drive.
    #[test]
    fn incomplete_unc_addresses_are_refused_only_on_windows() {
        for path in [
            r"\\?\UNC",
            r"\\?\UNC\",
            r"\\?\UNC\rates",
            r"\\?\UNC\rates\",
            r"\\?\UNC\\rates",
            r"\\rates",
        ] {
            assert_eq!(
                locate(Path::new(r"C:\work"), path).is_err(),
                cfg!(windows),
                "{path}"
            );
        }
    }

    /// LIB-7, LIB-12: find_manifest gives us a canonical verbatim directory.
    /// Joining there directly would fold the address before git sees it.
    #[cfg(windows)]
    #[test]
    fn locate_strips_verbatim_windows_prefixes_before_joining() {
        for (directory, ordinary) in [
            (r"\\?\C:\work\project", r"C:\work\project"),
            (r"\\?\UNC\server\share\project", r"\\server\share\project"),
            (r"\\?\C:", r"C:\"),
            (r"\\?\C:/work/project", "C:/work/project"),
        ] {
            for address in [
                "origin",
                "./rates",
                "../rates",
                "link/../rates/",
                r".\rates\",
            ] {
                assert_eq!(
                    locate(Path::new(directory), address).unwrap(),
                    Path::new(ordinary).join(address).to_str().unwrap(),
                    "{directory} and {address}"
                );
            }
        }
        let project = Path::new(r"\\?\C:\work\project");
        assert_eq!(locate(project, r"\\?\D:").unwrap(), r"D:\");
        assert_eq!(
            locate(project, r"\\?\D://libs//rates/").unwrap(),
            "D:/libs//rates/"
        );
        assert_eq!(
            locate(project, r"\\?\UNC\host\share\.\rates/").unwrap(),
            r"\\host\share\.\rates/"
        );
        assert_eq!(
            locate(project, r"\\?\D:/libs/./rates/").unwrap(),
            "D:/libs/./rates/"
        );
        assert_eq!(
            locate(project, r"\\?\C:\libs\.\rates\").unwrap(),
            r"C:\libs\.\rates\"
        );
        assert_eq!(
            locate(project, "git@example.com:team/pricing").unwrap(),
            "git@example.com:team/pricing"
        );
    }

    /// LIB-7: Windows-looking relative names are literal on other platforms.
    #[cfg(not(windows))]
    #[test]
    fn locate_preserves_backslashes_on_other_platforms() {
        let project = Path::new(r"/work/\\?\C:\project");
        assert_eq!(
            locate(project, r"\\?\D:/libs/../rates/").unwrap(),
            r"/work/\\?\C:\project/\\?\D:/libs/../rates/"
        );
    }
}
