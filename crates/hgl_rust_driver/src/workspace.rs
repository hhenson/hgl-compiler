//! The directory a program is built in: a Cargo workspace.
//!
//! ```text
//! Cargo.toml                the workspace, its profile
//! hgl-profile.toml          the profile again, which a build holds Cargo to
//! program/                  the `main` that runs the program's tests
//! crates/NAME/              a generated crate for each module
//! runtime/engine/           what `hgl` carries: hgl_engine,
//! runtime/test_host/        hgl_test_host
//! runtime/value_rules/      and hgl_value_rules
//! target/, results/         Cargo's, and the results files of a run
//! ```
//!
//! It is kept between runs. The manifests give Cargo a version for each
//! package's sources (#3439). A run holds the lock of the
//! directory from its first write until its last test has ended, so two runs
//! of one program take turns.
//!
//! The place, the lock and the write are what the hgraph target's workspace
//! does (`hgl_hgraph_driver`). They become one with it in the shared build
//! layer (hgl-compiler#1942, stage 7).

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::io::Write as _;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use hgl_driver::progress::{self, Phase};
use hgl_driver::target::Optimisation;
use hgl_driver::tree::SourcePath;
use hgl_rust::runtime::FILES;
use hgl_rust::{File, Output};

use crate::cargo::{self, Built};
use crate::manifests;
use crate::profile::Profile;

/// The variable that names the cache of the native builds, the hgraph
/// target's too.
const CACHE: &str = "HGL_NATIVE_CACHE";

/// The file the workspace's lock is taken on.
const LOCK: &str = ".hgl-lock";

/// The record of writes used for cleanup, separate from Cargo's build state.
const SOURCES: &str = ".hgl-rust-sources.json";

/// Refuse to overwrite a different file at the record's path.
#[derive(Default, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Sources {
    /// Sorted workspace-relative paths keep the record stable across runs.
    #[serde(rename = "hgl-rust-sources-v1")]
    digests: BTreeMap<PathBuf, String>,
}

/// A workspace that this process alone writes in and runs from.
pub(crate) struct Workspace {
    /// The directory, by its absolute path.
    pub(crate) directory: PathBuf,
    /// The lock, let go when it is dropped.
    _lock: fs::File,
}

impl Workspace {
    /// Opens the directory `keep`, or one under the cache for the program's
    /// source paths, and waits for the run that has it.
    pub(crate) fn open(keep: Option<&Path>, sources: &[SourcePath]) -> Result<Self, String> {
        let directory = match keep {
            Some(directory) => directory.to_path_buf(),
            None => {
                let mut hash = DefaultHasher::new();
                for source in sources {
                    fs::canonicalize(&source.path)
                        .unwrap_or_else(|_| source.path.clone())
                        .hash(&mut hash);
                }
                let program = format!("{:016x}", hash.finish());
                cache()?.join(hgl_rust::TARGET).join(program)
            }
        };
        let failed = |error| format!("{} cannot be built in: {error}", directory.display());
        let directory = std::path::absolute(&directory).map_err(failed)?;
        fs::create_dir_all(&directory).map_err(failed)?;
        let lock = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(directory.join(LOCK))
            .map_err(failed)?;
        lock.lock().map_err(failed)?;
        Ok(Self {
            directory,
            _lock: lock,
        })
    }

    /// Writes the program and has Cargo build it, with `jobs` at once where
    /// that is given.
    pub(crate) fn build(
        &self,
        output: &Output,
        jobs: Option<NonZeroUsize>,
        optimisation: Optimisation,
    ) -> Result<Built, String> {
        progress::begin(Phase::Generating);
        let profile = Profile::of(optimisation);
        write(output, &self.directory, profile)?;
        self.write_settings(output, profile)?;
        cargo::build(&self.directory, jobs, profile)
    }

    /// Writes the file that [`cargo::command`] gives to Cargo. It is of a build
    /// by the driver alone: an emitted workspace is the user's to configure.
    pub(crate) fn write_settings(&self, output: &Output, profile: Profile) -> Result<(), String> {
        let File { path, text } = manifests::settings(output, profile);
        write_if_changed(&self.directory.join(&path), &text)
            .map(drop)
            .map_err(|error| format!("{path} cannot be written: {error}"))
    }

    /// Emits an unoptimised workspace while holding its lock.
    pub(crate) fn write(&self, output: &Output) -> Result<usize, String> {
        write(output, &self.directory, Profile::of(Optimisation::None))
    }
}

/// The directory of the native builds' cache.
fn cache() -> Result<PathBuf, String> {
    match std::env::var_os(CACHE).filter(|named| !named.is_empty()) {
        Some(named) => Ok(PathBuf::from(named)),
        None => dirs::cache_dir()
            .map(|directory| directory.join("hgl").join("native"))
            .ok_or_else(|| {
                format!("there is no cache directory for the user: set {CACHE} to a directory")
            }),
    }
}

/// Writes all that Cargo builds the program of `output` from under
/// `directory`, and gives the number of files.
fn write(output: &Output, directory: &Path, profile: Profile) -> Result<usize, String> {
    let inputs = output
        .files
        .iter()
        .map(|file| (file.path.as_str(), file.text.as_str()))
        .chain(FILES.iter().copied());
    // Sort a copy of the iterator for hashing, keeping the write order.
    let manifests = manifests::of(output, &inputs.clone().collect(), profile);
    let files: Vec<_> = manifests
        .iter()
        .map(|file| (file.path.as_str(), file.text.as_str()))
        .chain(inputs)
        .collect();
    let current: HashSet<&Path> = files.iter().map(|(path, _)| Path::new(path)).collect();
    let record = directory.join(SOURCES);
    let mut sources =
        read_sources(&record).map_err(|error| format!("{SOURCES} cannot be read: {error}"))?;
    prune(directory, &current, &sources)
        .map_err(|error| format!("stale Rust files cannot be removed: {error}"))?;
    sources
        .digests
        .retain(|path, _| current.contains(path.as_path()));

    // #3442: save even a partial run's successful writes before returning
    // its error. A manifest can precede every source in its package.
    let result = files.iter().try_for_each(|&(path, text)| {
        let written = write_if_changed(&directory.join(path), text)
            .map_err(|error| format!("{path} cannot be written: {error}"))?;
        if written && path.ends_with(".rs") {
            let digest = blake3::hash(text.as_bytes());
            sources.digests.insert(path.into(), digest.to_string());
        }
        Ok(())
    });
    let json = serde_json::to_string(&sources).map_err(|error| error.to_string())?;
    write_if_changed(&record, &json)
        .map_err(|error| format!("{SOURCES} cannot be written: {error}"))?;
    result.map(|()| files.len())
}

/// An older workspace has no evidence of which sources the driver wrote.
fn read_sources(path: &Path) -> io::Result<Sources> {
    match fs::symlink_metadata(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Sources::default()),
        Err(error) => Err(error),
        Ok(info) if info.is_file() => {
            let bytes = fs::read(path)?;
            // #3442: Serde also accepts a struct's fields as a positional
            // array, which would bypass the required version key.
            if !bytes.trim_ascii_start().starts_with(b"{") {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected a versioned JSON object",
                ));
            }
            Ok(serde_json::from_slice(&bytes)?)
        }
        Ok(_) => Err(io::Error::other("expected a regular file")),
    }
}

/// Cleans only packages with a manifest from the generator. Cargo's build
/// products, results and other directories in the output are left alone.
fn prune(directory: &Path, current: &HashSet<&Path>, sources: &Sources) -> io::Result<()> {
    let prune_package = |package: &Path| -> io::Result<()> {
        let manifest = package.join("Cargo.toml");
        if !fs::symlink_metadata(&manifest).is_ok_and(|info| info.is_file())
            || !fs::read(&manifest)?.starts_with(manifests::HEADER.as_bytes())
        {
            return Ok(());
        }
        prune_sources(directory, &package.join("src"), current, sources)?;
        if !is_current(directory, &manifest, current) {
            fs::remove_file(manifest)?;
            remove_empty(package)?;
        }
        Ok(())
    };
    for group in ["crates", "runtime"] {
        let group = directory.join(group);
        if !fs::symlink_metadata(&group).is_ok_and(|info| info.is_dir()) {
            continue;
        }
        for entry in fs::read_dir(group)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                prune_package(&entry.path())?;
            }
        }
    }
    let program = directory.join("program");
    if fs::symlink_metadata(&program).is_ok_and(|info| info.is_dir()) {
        prune_package(&program)?;
    }
    Ok(())
}

/// Walk the package without following links. Use recorded paths only for
/// lookup, never to choose a directory or file to visit.
fn prune_sources(
    directory: &Path,
    sources: &Path,
    current: &HashSet<&Path>,
    recorded: &Sources,
) -> io::Result<()> {
    if !fs::symlink_metadata(sources).is_ok_and(|info| info.is_dir()) {
        return Ok(());
    }
    for entry in fs::read_dir(sources)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            prune_sources(directory, &path, current, recorded)?;
        } else if kind.is_file()
            && path.extension().is_some_and(|extension| extension == "rs")
            && let Ok(relative) = path.strip_prefix(directory)
            && !current.contains(relative)
            && let Some(digest) = recorded.digests.get(relative)
            && matches_digest(&path, digest)?
        {
            fs::remove_file(&path)?;
        }
    }
    remove_empty(sources)
}

/// A user may have replaced a generated file, even with a much larger one.
fn matches_digest(path: &Path, digest: &str) -> io::Result<bool> {
    let mut hasher = blake3::Hasher::new();
    hasher.update_reader(fs::File::open(path)?)?;
    Ok(hasher.finalize().to_hex().as_str() == digest)
}

fn is_current(directory: &Path, path: &Path, current: &HashSet<&Path>) -> bool {
    path.strip_prefix(directory)
        .is_ok_and(|path| current.contains(path))
}

fn remove_empty(directory: &Path) -> io::Result<()> {
    if fs::read_dir(directory)?.next().is_none() {
        fs::remove_dir(directory)?;
    }
    Ok(())
}

/// Writes `text` to `path` where the file does not already hold it. One that
/// does keeps its time, by which Cargo knows that nothing changed. The text is
/// written beside it and renamed onto it, so that nothing reads half of it.
/// Returns whether the driver actually replaced or created the file.
fn write_if_changed(path: &Path, text: &str) -> io::Result<bool> {
    if fs::read(path).is_ok_and(|held| held == text.as_bytes()) {
        return Ok(false);
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(text.as_bytes())?;
    temporary.persist(path)?;
    Ok(true)
}
