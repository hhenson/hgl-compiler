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

/// The lock file held beside a library's inventory digests while installing a
/// tree.
const INSTALL_LOCK: &str = "install.lock";

/// Whether `commit` is a whole lowercase commit id (40 or 64 hexadecimal
/// digits), as every fetched tree and its inventory file are named
/// (LIB-7, LIB-11).
fn is_commit(commit: &str) -> bool {
    matches!(commit.len(), 40 | 64)
        && commit
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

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
        let Some(path) = self.inventory_file(name, commit) else {
            return false;
        };
        let Ok(expected) = fs::read(path) else {
            return false;
        };
        inventory(&self.tree(name, commit))
            .is_ok_and(|actual| expected.as_slice() == actual.as_bytes())
    }

    /// Whether the cache has put a tree of `name` at `commit`, also one whose
    /// files were damaged since and that [`Cache::has`] gives as missing.
    /// Auxiliary entries such as `install.lock`, staged temporary files and
    /// malformed inventory entries are not counted (LIB-11).
    pub fn placed(&self, name: &str, commit: &str) -> bool {
        self.inventory_file(name, commit).is_some()
    }

    /// The inventory digest file of `name` at `commit`, where it is a regular
    /// file of the digest's size: never a lock, temporary file, link, pipe or
    /// truncated entry (LIB-11).
    fn inventory_file(&self, name: &str, commit: &str) -> Option<PathBuf> {
        Cache::check_name(name).ok()?;
        if !is_commit(commit) {
            return None;
        }
        let path = self.inventory(name).join(commit);
        // A damaged entry can be a pipe, which would wait for a writer.
        path.symlink_metadata()
            .is_ok_and(|meta| meta.is_file() && meta.len() == blake3::OUT_LEN as u64)
            .then_some(path)
    }

    /// Keep metadata outside the checkout, even when the release uses every filename.
    fn inventory(&self, name: &str) -> PathBuf {
        self.root.join(".inventory").join(name)
    }

    /// Supply the inventory for a synthetic checkout in a CLI test.
    #[cfg(feature = "test_hooks")]
    pub fn index_fixture(&self, name: &str, commit: &str) {
        assert!(
            Cache::check_name(name).is_ok(),
            "invalid library name: {name}"
        );
        assert!(is_commit(commit), "invalid commit id: {commit}");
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
        Cache::check_name(name).map_err(io::Error::other)?;
        if !is_commit(commit) {
            return Err(io::Error::other(format!("invalid commit id `{commit}`")));
        }
        let digest = inventory(tree)?;
        let metadata = self.inventory(name);
        fs::create_dir_all(&metadata)?;
        let guard = fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(metadata.join(INSTALL_LOCK))?;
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
/// Every existing link target must stay inside the inventory.
fn inventory(root: &Path) -> io::Result<blake3::Hash> {
    if !root.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("expected a library directory"));
    }
    let canonical = root.canonicalize()?;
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
            // Check each prefix so a path cannot leave the tree and return
            // through a mutable external link. Every internal link is checked
            // in turn, and its target file is hashed under its own name.
            let outside =
                || io::Error::other(format!("{} links outside the locked tree", path.display()));
            if target.is_absolute() {
                return Err(outside());
            }
            let mut current = path.parent().unwrap_or(root).to_owned();
            for component in target.components() {
                current.push(component);
                match current.canonicalize() {
                    Ok(resolved) if !resolved.starts_with(&canonical) => return Err(outside()),
                    Ok(_) => {}
                    // A dangling link supplies no bytes. Hash its spelling
                    // below and check every prefix again on reuse.
                    Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                    Err(error) => return Err(error),
                }
            }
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

#[cfg(test)]
mod tests {
    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    /// LIB-11: auxiliary files in `.inventory/NAME` (the install lock,
    /// temporary files, or malformed entries) are never mistaken for an
    /// installed commit's inventory.
    #[test]
    fn install_lock_and_non_commit_entries_are_not_placed() {
        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::new(temp.path());
        let stage = cache.stage("lib").unwrap();
        let tree = stage.path().join("tree");
        fs::create_dir(&tree).unwrap();
        fs::write(tree.join("a.hgl"), "module lib\n").unwrap();
        cache.install(&tree, "lib", COMMIT).unwrap();

        let metadata = cache.inventory("lib");
        assert!(metadata.join(INSTALL_LOCK).is_file());
        assert!(cache.has("lib", COMMIT));
        assert!(cache.placed("lib", COMMIT));
        assert!(!cache.placed("lib", INSTALL_LOCK));
        assert!(!cache.has("lib", INSTALL_LOCK));

        // Even a digest-sized non-commit file (such as an interrupted staging
        // file) or a malformed entry at a commit id is not a placed inventory.
        fs::write(metadata.join(".tmp12345"), [0u8; blake3::OUT_LEN]).unwrap();
        assert!(!cache.placed("lib", ".tmp12345"));
        let other = "fedcba9876543210fedcba9876543210fedcba98";
        fs::write(metadata.join(other), "short").unwrap();
        assert!(!cache.placed("lib", other));

        // A damaged tree still counts as placed while its digest stands.
        fs::write(cache.tree("lib", COMMIT).join("a.hgl"), "module changed\n").unwrap();
        assert!(!cache.has("lib", COMMIT));
        assert!(cache.placed("lib", COMMIT));
    }

    /// LIB-11: neither a manifest nor a source reached through a directory
    /// link may take its contents from outside the locked commit.
    #[cfg(unix)]
    #[test]
    fn external_targets_cannot_supply_locked_files() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::new(temp.path());
        for link in ["hgl/answer.hgl", "hgl/sub", "hgl.toml"] {
            let stage = cache.stage("pricing").unwrap();
            let tree = stage.path().join("tree");
            fs::create_dir_all(tree.join("hgl")).unwrap();
            let outside = stage.path().join("outside");
            fs::create_dir(&outside).unwrap();
            let file = outside.join("answer.hgl");
            fs::write(&file, "42").unwrap();
            let target = match link {
                "hgl/sub" => PathBuf::from("../../outside"),
                "hgl.toml" => PathBuf::from("../outside/answer.hgl"),
                _ => file.clone(),
            };
            symlink(&target, tree.join(link)).unwrap();
            assert!(tree.join(link).exists());
            assert!(cache.install(&tree, "pricing", COMMIT).is_err());
            fs::write(&file, "41").unwrap();
            assert_eq!(fs::read_link(tree.join(link)).unwrap(), target);
            assert!(!cache.has("pricing", COMMIT));
            assert!(cache.install(&tree, "pricing", COMMIT).is_err());
        }
    }

    /// LIB-11: a relative link within the checkout survives publication.
    /// Its unchanged spelling cannot hide an edit to the file it names.
    #[cfg(unix)]
    #[test]
    fn internal_link_targets_are_inventoried() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::new(temp.path());
        let stage = cache.stage("pricing").unwrap();
        let tree = stage.path().join("tree");
        fs::create_dir_all(tree.join("hgl")).unwrap();
        fs::write(tree.join("source"), "42").unwrap();
        symlink("../source", tree.join("hgl/answer.hgl")).unwrap();
        cache.install(&tree, "pricing", COMMIT).unwrap();
        assert!(cache.has("pricing", COMMIT));
        fs::write(cache.tree("pricing", COMMIT).join("source"), "41").unwrap();
        assert!(!cache.has("pricing", COMMIT));
    }

    /// LIB-11: never open a pipe or follow a link for the inventory.
    #[cfg(unix)]
    #[test]
    fn malformed_inventory_is_a_miss_and_can_be_replaced() {
        use std::os::unix::fs::symlink;

        let temp = tempfile::tempdir().unwrap();
        let cache = Cache::new(temp.path());
        let install = || {
            let stage = cache.stage("pricing").unwrap();
            let tree = stage.path().join("tree");
            fs::create_dir(&tree).unwrap();
            cache.install(&tree, "pricing", COMMIT).unwrap();
        };
        install();
        let path = cache.inventory("pricing").join(COMMIT);
        let other = temp.path().join("saved");
        fs::rename(&path, &other).unwrap();
        symlink(&other, &path).unwrap();
        assert!(!cache.has("pricing", COMMIT));
        assert!(!cache.placed("pricing", COMMIT));
        fs::remove_file(&path).unwrap();
        fs::write(&path, "short").unwrap();
        assert!(!cache.has("pricing", COMMIT));
        assert!(!cache.placed("pricing", COMMIT));
        fs::remove_file(&path).unwrap();
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&path)
                .status()
                .unwrap()
                .success()
        );
        assert!(!cache.has("pricing", COMMIT));
        assert!(!cache.placed("pricing", COMMIT));
        install();
        assert!(cache.has("pricing", COMMIT));
        assert!(cache.placed("pricing", COMMIT));
    }
}
