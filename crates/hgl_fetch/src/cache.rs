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

/// Whether `path` ends in `/.`, with or without more separators after it.
fn ends_in_dot(path: &Path) -> bool {
    let bytes = path.as_os_str().as_encoded_bytes();
    let separator = |byte: &u8| std::path::is_separator((*byte).into());
    let Some(last) = bytes.iter().rposition(|byte| !separator(byte)) else {
        return false;
    };
    bytes[last] == b'.' && last > 0 && separator(&bytes[last - 1])
}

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
        let mut absolute = std::path::absolute(&root)
            .map_err(|error| format!("{} cannot be made absolute: {error}", root.display()))?;
        // `absolute` drops a last `/.`, which asks for a directory that can
        // be searched. `hgl prepare` checks the name as it is written.
        if ends_in_dot(&root) {
            absolute.push(".");
        }
        Ok(Cache::new(absolute))
    }

    /// The `libraries` directory, with a last `/.` where the name has one.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Checks that a cache name is one directory component (LIB-11).
    /// The language check for a module name belongs to LIB-16 (#1933).
    pub fn check_name(name: &str) -> Result<(), String> {
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!(
                "library `{name}`: a library's name in the cache is ASCII letters, digits and `_`"
            ));
        }
        Ok(())
    }

    /// The directory of the tree of library `name` at `commit`. It is used
    /// only for a lock entry of that name and that commit (LIB-11).
    pub fn tree(&self, name: &str, commit: &str) -> PathBuf {
        self.library(name).join(commit)
    }

    /// The directory of the trees of library `name`. Going by components
    /// leaves out a last `/.` of the root.
    fn library(&self, name: &str) -> PathBuf {
        self.root.components().collect::<PathBuf>().join(name)
    }

    /// Whether the tree of `name` at `commit` is in place.
    pub fn has(&self, name: &str, commit: &str) -> bool {
        self.tree(name, commit).is_dir()
    }

    /// A new staging directory for a tree of `name`, beside the trees of
    /// that library so the rename into place stays on one file system. It
    /// is removed when the value is dropped.
    pub(crate) fn stage(&self, name: &str) -> io::Result<TempDir> {
        let directory = self.library(name);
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
