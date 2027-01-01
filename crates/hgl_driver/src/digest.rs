//! Digests of files by their contents, for keys of native artefacts: the
//! hgraph driver's kept runtime library, and the objects that the SDK gate
//! takes from earlier runs. Both must see the same change of a header.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::Path;

use blake3::{Hash, Hasher};
use walkdir::WalkDir;

/// The digest of the contents of `path`.
pub fn file_digest(path: &Path) -> io::Result<Hash> {
    let mut hash = Hasher::new();
    hash.update_reader(File::open(path)?)?;
    Ok(hash.finalize())
}

/// Adds `bytes` with their length, so that two fields never read as one.
pub fn field(hash: &mut Hasher, bytes: &[u8]) {
    hash.update(&(bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

/// Adds the contents of the file `path`, and not its name.
pub fn file(hash: &mut Hasher, path: &Path) -> Result<(), String> {
    let digest = file_digest(path)
        .map_err(|error| format!("{} could not be read: {error}", path.display()))?;
    field(hash, digest.as_bytes());
    Ok(())
}

/// Adds every file under `root`, by its path there and its contents. Links
/// are followed, as the compiler follows them. One that leads nowhere is
/// added by its name, and one that leads back to `root` is an error.
pub fn tree(hash: &mut Hasher, root: &Path) -> Result<(), String> {
    let inside = |path: &Path| -> Vec<u8> {
        let inside = path.strip_prefix(root).unwrap_or(path);
        inside.as_os_str().as_encoded_bytes().to_vec()
    };
    for entry in WalkDir::new(root).follow_links(true).sort_by_file_name() {
        match entry {
            Ok(entry) if entry.file_type().is_file() => {
                field(hash, &inside(entry.path()));
                file(hash, entry.path())?;
            }
            Ok(_) => {}
            Err(error) => {
                let gone = error
                    .io_error()
                    .is_some_and(|error| error.kind() == ErrorKind::NotFound);
                match error.path() {
                    Some(path) if gone && error.depth() > 0 => {
                        field(hash, &inside(path));
                        field(hash, b"");
                    }
                    _ => return Err(format!("{} could not be read: {error}", root.display())),
                }
            }
        }
    }
    Ok(())
}

/// The digest of the files under `root`.
pub fn tree_digest(root: &Path) -> Result<String, String> {
    let mut hash = Hasher::new();
    tree(&mut hash, root)?;
    Ok(hash.finalize().to_hex().to_string())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// The names and the contents count, and the place of the tree does not.
    #[test]
    fn a_tree_is_known_by_its_files() {
        let digest = |path: &str, text: &str| {
            let root = tempfile::tempdir().unwrap();
            let file = root.path().join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
            tree_digest(root.path()).unwrap()
        };
        let first = digest("include/a.h", "one");
        assert_eq!(first, digest("include/a.h", "one"));
        assert_ne!(first, digest("include/a.h", "two"));
        assert_ne!(first, digest("include/b.h", "one"));
    }

    /// A link counts as what it leads to, and one that leads nowhere by name.
    #[cfg(unix)]
    #[test]
    fn links_are_followed() {
        use std::os::unix::fs::symlink;

        let outside = tempfile::tempdir().unwrap();
        let header = outside.path().join("a.h");
        let root = tempfile::tempdir().unwrap();
        let empty = tree_digest(root.path()).unwrap();
        symlink(&header, root.path().join("a.h")).unwrap();
        let dangling = tree_digest(root.path()).unwrap();
        fs::write(&header, "one").unwrap();
        let one = tree_digest(root.path()).unwrap();
        fs::write(&header, "two").unwrap();
        let two = tree_digest(root.path()).unwrap();
        assert!(empty != dangling && dangling != one && one != two);
    }
}
