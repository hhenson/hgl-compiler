//! Component walk shared by provider preparation and the release audit.
//! Both inspect paths whose final directories may not exist yet.

use std::io;
use std::path::{Component, Path, PathBuf};

/// Whether `path` ends in a separator, or in `.` after one.
fn needs_directory(path: &Path) -> bool {
    let bytes = path.as_os_str().as_encoded_bytes();
    let bytes = bytes.strip_suffix(b".").unwrap_or(bytes);
    bytes
        .last()
        .is_some_and(|&last| std::path::is_separator(last.into()))
}

/// Resolve each link before processing the next component. The caller
/// decides which lookup errors can be ignored, including at `..` and
/// where a link's target must be a directory.
pub(crate) fn resolve_path(
    path: &Path,
    lookup: fn(&Path) -> io::Result<Option<PathBuf>>,
) -> io::Result<PathBuf> {
    fn follow(
        resolved: &mut PathBuf,
        path: &Path,
        lookup: fn(&Path) -> io::Result<Option<PathBuf>>,
        links: &mut usize,
    ) -> io::Result<()> {
        for part in path.components() {
            match part {
                Component::ParentDir => {
                    // Looking up the parent requires search permission.
                    lookup(&resolved.join(".."))?;
                    resolved.pop();
                }
                Component::CurDir => {}
                Component::Normal(name) => {
                    resolved.push(name);
                    if let Some(target) = lookup(resolved)? {
                        if *links == 40 {
                            return Err(io::Error::new(
                                io::ErrorKind::InvalidData,
                                "too many symlinks",
                            ));
                        }
                        *links += 1;
                        resolved.pop();
                        // A relative target starts beside its link. An
                        // absolute target replaces the path at its root.
                        follow(resolved, &target, lookup, links)?;
                    }
                }
                other => resolved.push(other.as_os_str()),
            }
        }
        // `components` drops a last `/` or `/.`, which only a directory
        // may have. An empty name keeps it for the lookup.
        if needs_directory(path) {
            lookup(&resolved.join(""))?;
        }
        Ok(())
    }

    let mut resolved = PathBuf::new();
    follow(&mut resolved, &std::path::absolute(path)?, lookup, &mut 0)?;
    Ok(resolved)
}
