//! A toolchain's directory in the cache, and the marker by which cleaning
//! and the scan for headers know it as this driver's ([`owns_toolchain`]).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use super::description::{cached_description, local_regular_file};

/// The directory of the cache that holds an entry for each toolchain.
pub(super) const TOOLCHAINS: &str = "toolchains";

/// The file in an entry that marks it as this driver's. It is written before
/// preparation writes its files there.
pub(super) const TOOLCHAIN_MARKER: &str = ".hgl-toolchain";

/// What [`TOOLCHAIN_MARKER`] holds. A file with other text is not the driver's.
const TOOLCHAIN_MARK: &str = "HGL hgraph toolchain cache\n";

/// Both native keys must recognize outputs through aliases of the cache
/// (#2543). On a cold build the directory may not exist yet.
pub(super) fn toolchains_root(cache: &Path) -> Result<Option<PathBuf>, String> {
    let path = cache.join(TOOLCHAINS);
    match fs::canonicalize(&path) {
        Ok(root) => Ok(Some(root)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("{}: {error}", path.display())),
    }
}

/// The entry reserved for the toolchain selected for this build.
pub(in crate::hgraph) fn toolchain_directory(cache: &Path, key: &str) -> PathBuf {
    cache.join(TOOLCHAINS).join(key)
}

/// Whether a locked directory holds a toolchain cache entry. The marker
/// covers preparation in progress, and the description covers older entries.
pub(in crate::hgraph) fn owns_toolchain(directory: &Path, toolchains_root: Option<&Path>) -> bool {
    let Some(parent) = directory.parent() else {
        return false;
    };
    // A linked cache directory can have a different name at its destination.
    if (parent.file_name() != Some(TOOLCHAINS.as_ref()) && Some(parent) != toolchains_root)
        || !directory
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|key| {
                key.len() == 16
                    && key
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            })
    {
        return false;
    }
    marked_toolchain(&directory.join(TOOLCHAIN_MARKER)) || cached_description(directory).is_some()
}

fn marked_toolchain(marker: &Path) -> bool {
    local_regular_file(marker)
        && fs::read_to_string(marker).is_ok_and(|text| text == TOOLCHAIN_MARK)
}

/// Publishes ownership before preparation writes files into the cache.
/// The caller holds the entry lock. A foreign file at the marker path survives.
pub(super) fn mark_toolchain(directory: &Path) -> Result<(), String> {
    let marker = directory.join(TOOLCHAIN_MARKER);
    if marked_toolchain(&marker) {
        return Ok(());
    }
    let failed =
        |error: std::io::Error| format!("{} could not be written: {error}", marker.display());
    let mut temporary = tempfile::NamedTempFile::new_in(directory).map_err(failed)?;
    temporary
        .write_all(TOOLCHAIN_MARK.as_bytes())
        .map_err(failed)?;
    temporary
        .persist_noclobber(&marker)
        .map_err(|error| failed(error.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::{TOOLCHAIN_MARKER, cached_description, mark_toolchain, owns_toolchain};
    use crate::hgraph::build::lock;

    #[test]
    fn cache_ownership_is_published_before_the_toolchain_is_ready() {
        let cache = tempfile::tempdir().unwrap();
        let directory = cache.path().join("toolchains/0123456789abcdef");
        fs::create_dir_all(&directory).unwrap();
        let _held = lock(&directory).unwrap();
        assert!(!owns_toolchain(&directory, None));

        let marker = directory.join(TOOLCHAIN_MARKER);
        fs::write(&marker, "a file of the user's own").unwrap();
        assert!(mark_toolchain(&directory).is_err());
        assert_eq!(
            fs::read_to_string(&marker).unwrap(),
            "a file of the user's own"
        );

        fs::remove_file(marker).unwrap();
        mark_toolchain(&directory).unwrap();
        mark_toolchain(&directory).unwrap();
        assert!(owns_toolchain(&directory, None));
        assert!(cached_description(&directory).is_none());
    }
}
