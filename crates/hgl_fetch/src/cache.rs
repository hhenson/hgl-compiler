//! The cache of library trees: `libraries/NAME/COMMIT/` (LIB-11).
//!
//! A tree is written under another name and renamed into place, so a fetch
//! that stops half way leaves no tree. A verified tree is never changed.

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
    /// The library's manifest holds the name to LIB-16's form.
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
        let Ok(expected) = fs::read(self.inventory(name).join(commit)) else {
            return false;
        };
        inventory(&self.tree(name, commit))
            .is_ok_and(|actual| expected.as_slice() == actual.as_bytes())
    }

    /// Keep metadata outside the checkout, even when the release uses every filename.
    fn inventory(&self, name: &str) -> PathBuf {
        self.root.join(".inventory").join(name)
    }

    /// Supply the inventory for a synthetic checkout in a CLI test.
    #[cfg(feature = "test_hooks")]
    pub fn index_fixture(&self, name: &str, commit: &str) {
        let metadata = self.inventory(name);
        fs::create_dir_all(&metadata).unwrap();
        let digest = inventory(&self.tree(name, commit)).unwrap();
        fs::write(metadata.join(commit), digest.as_bytes()).unwrap();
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

    /// LIB-11: only publish the inventory of a fresh checkout. Projects
    /// sharing a cache may repair the same entry at the same time.
    pub(crate) fn install(&self, tree: &Path, name: &str, commit: &str) -> io::Result<()> {
        let digest = inventory(tree)?;
        let metadata = self.inventory(name);
        fs::create_dir_all(&metadata)?;
        let guard = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(metadata.join("install.lock"))?;
        guard.lock()?;
        if self.has(name, commit) {
            return Ok(());
        }
        let place = self.tree(name, commit);
        // Move damage aside into a disposable directory on the same volume.
        let old = self.stage(name)?;
        match fs::rename(&place, old.path().join("old")) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        fs::rename(tree, place)?;
        let mut staged = tempfile::NamedTempFile::new_in(&metadata)?;
        io::Write::write_all(&mut staged, digest.as_bytes())?;
        staged.persist(metadata.join(commit))?;
        Ok(())
    }
}

/// LIB-11: frame relative names, kinds and contents in deterministic order.
/// Hash a link as a link, without walking out of the staged Git tree.
fn inventory(root: &Path) -> io::Result<blake3::Hash> {
    if !root.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("expected a library directory"));
    }
    let mut hash = blake3::Hasher::new();
    for entry in walkdir::WalkDir::new(root).sort_by_file_name().min_depth(1) {
        let entry = entry?;
        let path = entry.path();
        let name = path
            .strip_prefix(root)
            .map_err(io::Error::other)?
            .as_os_str()
            .as_encoded_bytes();
        hash.update(&(name.len() as u64).to_le_bytes()).update(name);
        let kind = entry.file_type();
        if kind.is_dir() {
            hash.update(b"d");
        } else if kind.is_symlink() {
            let target = fs::read_link(path)?;
            hash.update(b"l")
                .update(blake3::hash(target.as_os_str().as_encoded_bytes()).as_bytes());
        } else if kind.is_file() {
            let mut contents = blake3::Hasher::new();
            contents.update_reader(fs::File::open(path)?)?;
            hash.update(b"f").update(contents.finalize().as_bytes());
        } else {
            return Err(io::Error::other("unexpected library file type"));
        }
    }
    Ok(hash.finalize())
}
