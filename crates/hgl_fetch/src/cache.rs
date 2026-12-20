//! The cache of library trees: `libraries/NAME/COMMIT/` (LIB-11).
//!
//! A tree is written under another name and renamed into place, so a fetch
//! that stops half way leaves no tree. A tree in place is never changed.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

/// The variable that names the cache's `libraries` directory, where the
/// user's cache directory is not the place (a test sets it).
pub const CACHE: &str = "HGL_LIBRARY_CACHE";

/// The directory that holds every fetched tree, one `NAME/COMMIT/` each.
#[derive(Clone, Debug)]
pub struct Cache {
    /// The `libraries` directory.
    root: PathBuf,
}

impl Cache {
    /// The cache at `root`, its `libraries` directory.
    pub fn new(root: impl Into<PathBuf>) -> Cache {
        Cache { root: root.into() }
    }

    /// The cache the environment names: `HGL_LIBRARY_CACHE`, or
    /// `hgl/libraries` in the user's cache directory, beside the build
    /// cache (`hgl/native`). It is made absolute, so a tree's directory is
    /// the same from wherever it is read.
    pub fn from_environment() -> Result<Cache, String> {
        let root = match std::env::var_os(CACHE).filter(|named| !named.is_empty()) {
            Some(named) => PathBuf::from(named),
            None => dirs::cache_dir()
                .map(|directory| directory.join("hgl").join("libraries"))
                .ok_or_else(|| {
                    format!(
                        "there is no cache directory for the user: set {CACHE} to a directory to keep libraries in"
                    )
                })?,
        };
        let root = std::path::absolute(&root)
            .map_err(|error| format!("{} cannot be made absolute: {error}", root.display()))?;
        Ok(Cache::new(root))
    }

    /// The `libraries` directory.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The file whose lock one fetch holds while it reads the manifests,
    /// fills the cache and writes a lock, so two fetches run one after the
    /// other.
    pub fn lock_file(&self) -> PathBuf {
        self.root.join(".lock")
    }

    /// Takes the lock of [`Cache::lock_file`], calling `waiting` first where
    /// another fetch holds it. The lock is let go when the file is dropped.
    pub(crate) fn lock(&self, waiting: impl FnOnce()) -> io::Result<fs::File> {
        fs::create_dir_all(&self.root)?;
        let file = fs::File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(self.lock_file())?;
        match file.try_lock() {
            Ok(()) => {}
            Err(fs::TryLockError::WouldBlock) => {
                waiting();
                file.lock()?;
            }
            Err(fs::TryLockError::Error(error)) => return Err(error),
        }
        Ok(file)
    }

    /// The directory of the tree of library `name` at `commit`. It is used
    /// only for a lock entry of that name and that commit (LIB-11).
    pub fn tree(&self, name: &str, commit: &str) -> PathBuf {
        self.root.join(name).join(commit)
    }

    /// Whether the tree of `name` at `commit` is in place.
    pub fn has(&self, name: &str, commit: &str) -> bool {
        self.tree(name, commit).is_dir()
    }

    /// A new staging directory for a tree of `name`, beside the trees of
    /// that library so the rename into place stays on one file system. It
    /// is removed when the value is dropped.
    pub(crate) fn stage(&self, name: &str) -> io::Result<TempDir> {
        let directory = self.root.join(name);
        fs::create_dir_all(&directory)?;
        tempfile::Builder::new()
            .prefix(".fetch-")
            .tempdir_in(directory)
    }

    /// Renames the staged `tree` into place as the tree of `name` at
    /// `commit`. A tree already in place, which another fetch may have put
    /// there meanwhile, is kept as it is: it is the same commit.
    pub(crate) fn install(&self, tree: &Path, name: &str, commit: &str) -> io::Result<()> {
        let place = self.tree(name, commit);
        match fs::rename(tree, &place) {
            Ok(()) => Ok(()),
            Err(_) if place.is_dir() => Ok(()),
            Err(error) => Err(error),
        }
    }
}
