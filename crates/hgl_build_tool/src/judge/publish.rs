//! Writes the expected records: each file whole, and all of them or none.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use tempfile::NamedTempFile;

use super::Read;
use crate::Result;

/// The file that `path` names, through its links. Where it is not there yet,
/// that is its name in the nearest directory above it that is.
pub(super) fn resolved(path: &Path) -> io::Result<PathBuf> {
    match path.canonicalize() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            match (path.parent(), path.file_name()) {
                (Some(parent), Some(name)) => {
                    // The parent of a bare name is the empty path.
                    let here = parent.as_os_str().is_empty();
                    let parent = if here { Path::new(".") } else { parent };
                    Ok(resolved(parent)?.join(name))
                }
                _ => Err(error),
            }
        }
        found => found,
    }
}

/// Refuses two of `files` that are one file. Names that differ only in case
/// are one on some file systems, so they are refused on all.
pub(super) fn distinct(files: &[PathBuf]) -> Read<()> {
    let mut seen = std::collections::BTreeMap::new();
    for file in files {
        let found = resolved(file).map_err(|error| format!("{}: {error}", file.display()))?;
        if let Some(other) = seen.insert(found.to_string_lossy().to_lowercase(), file) {
            return Err(format!(
                "{} and {} are one file",
                other.display(),
                file.display()
            ));
        }
    }
    Ok(())
}

/// A new file beside `path` with `bytes`, to take its place by a rename.
fn staged(path: &Path, bytes: &[u8]) -> io::Result<NamedTempFile> {
    #[cfg_attr(not(unix), expect(unused_mut, reason = "set on Unix alone"))]
    let mut builder = tempfile::Builder::new();
    // A temporary file is its owner's alone by default. This one stays, so it
    // gets the rights of any new file, less the process's mask.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let mut file = builder.tempfile_in(path.parent().unwrap_or(Path::new(".")))?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    Ok(file)
}

/// Puts a staged file in its place, in one step.
pub(super) fn rename(file: NamedTempFile, path: &Path) -> io::Result<()> {
    file.persist(path).map(drop).map_err(|error| error.error)
}

/// Writes each text to its file. Every new file, and a copy of each old one,
/// is staged before the first is replaced. Where a later `put` fails, the
/// files that were replaced get their old text again. `put` is [`rename`], or
/// one that fails in a test.
pub(super) fn publish(
    files: &[(PathBuf, String)],
    mut put: impl FnMut(NamedTempFile, &Path) -> io::Result<()>,
) -> Result<()> {
    let mut all = Vec::new();
    for (path, text) in files {
        // Through a link, its target is replaced and not the link.
        let path = resolved(path)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let old = match fs::read(&path) {
            Ok(bytes) => Some(staged(&path, &bytes)?),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(format!("{}: {error}", path.display()).into()),
        };
        let new = staged(&path, text.as_bytes())?;
        all.push((path, new, old));
    }
    let mut replaced: Vec<(PathBuf, Option<NamedTempFile>)> = Vec::new();
    for (path, new, old) in all {
        let Err(error) = put(new, &path) else {
            replaced.push((path, old));
            continue;
        };
        let mut said = format!("{}: {error}", path.display());
        for (path, old) in replaced {
            let undone = match old {
                Some(old) => put(old, &path),
                None => fs::remove_file(&path),
            };
            if let Err(error) = undone {
                said += &format!(
                    "\n{}: has its new text, and the old could not be put back: {error}",
                    path.display()
                );
            }
        }
        return Err(said.into());
    }
    Ok(())
}
