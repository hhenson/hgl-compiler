//! The directory a program is built in: a Cargo workspace.
//!
//! ```text
//! Cargo.toml                the workspace, its profile
//! program/                  the `main` that runs the program's tests
//! crates/NAME/              a generated crate for each module
//! runtime/engine/           what `hgl` carries: hgl_engine,
//! runtime/test_host/        hgl_test_host
//! runtime/value_rules/      and hgl_value_rules
//! target/, results/         Cargo's, and the results files of a run
//! ```
//!
//! It is kept between runs, so that a second one compiles what changed. There
//! is no stamp of a build: Cargo knows what is new. A run holds the lock of the
//! directory from its first write until its last test has ended, so two runs
//! of one program take turns.
//!
//! The place, the lock and the write are what the hgraph target's workspace
//! does (`hgl_hgraph_driver`). They become one with it in the shared build
//! layer (hgl-compiler#1942, stage 7).

use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::Write as _;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};

use hgl_driver::progress::{self, Phase};
use hgl_driver::tree::SourcePath;
use hgl_rust::Output;
use hgl_rust::runtime::FILES;

use crate::cargo::{self, Built};
use crate::manifests;

/// The variable that names the cache of the native builds, the hgraph
/// target's too.
const CACHE: &str = "HGL_NATIVE_CACHE";

/// The file the workspace's lock is taken on.
const LOCK: &str = ".hgl-lock";

/// A workspace that this process alone writes in and runs from.
pub(crate) struct Workspace {
    /// The directory, by its absolute path.
    pub(crate) directory: PathBuf,
    /// The lock, let go when it is dropped.
    _lock: fs::File,
}

impl Workspace {
    /// Opens the directory `keep`, or one under the cache for the program's
    /// source `roots`, and waits for the run that has it.
    pub(crate) fn open(keep: Option<&Path>, roots: &[SourcePath]) -> Result<Self, String> {
        let directory = match keep {
            Some(directory) => directory.to_path_buf(),
            None => {
                let mut hash = DefaultHasher::new();
                for root in roots {
                    fs::canonicalize(&root.path)
                        .unwrap_or_else(|_| root.path.clone())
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
    ) -> Result<Built, String> {
        progress::begin(Phase::Generating);
        write(output, &self.directory)?;
        cargo::build(&self.directory, jobs)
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
pub(crate) fn write(output: &Output, directory: &Path) -> Result<usize, String> {
    let manifests = manifests::of(output);
    let generated = output.files.iter().chain(&manifests);
    let files: Vec<_> = generated
        .map(|file| (file.path.as_str(), file.text.as_str()))
        .chain(FILES.iter().copied())
        .collect();
    for (path, text) in &files {
        write_if_changed(&directory.join(path), text)
            .map_err(|error| format!("{path} cannot be written: {error}"))?;
    }
    Ok(files.len())
}

/// Writes `text` to `path` where the file does not already hold it. One that
/// does keeps its time, by which Cargo knows that nothing changed. The text is
/// written beside it and renamed onto it, so that nothing reads half of it.
fn write_if_changed(path: &Path, text: &str) -> std::io::Result<()> {
    if fs::read(path).is_ok_and(|held| held == text.as_bytes()) {
        return Ok(());
    }
    let parent = path.parent().unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(text.as_bytes())?;
    temporary.persist(path)?;
    Ok(())
}
