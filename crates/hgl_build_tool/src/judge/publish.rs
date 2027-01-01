//! Writes the expected records. Each file is replaced in one step, so it is
//! whole at any time. Several files are not one step: where a later one cannot
//! be replaced, the earlier ones are put back as far as that succeeds.

use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hgl_stamp_and_path::resolve_path;
use tempfile::{NamedTempFile, PersistError};

use super::Read;
use crate::Result;

/// The file that `path` names, through its links. The end of the path, or of
/// what a link names, need not be there yet.
pub(super) fn resolved(path: &Path) -> io::Result<PathBuf> {
    resolve_path(path, |part| match part.symlink_metadata() {
        Ok(found) if found.is_symlink() => part.read_link().map(Some),
        Ok(_) => Ok(None),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    })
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

/// A new file beside `path` with `bytes`, to take its place by a rename. It
/// gets the `rights` of the file that is there, or those of any new file.
fn staged(path: &Path, bytes: &[u8], rights: Option<&Permissions>) -> io::Result<NamedTempFile> {
    #[cfg_attr(not(unix), expect(unused_mut, reason = "set on Unix alone"))]
    let mut builder = tempfile::Builder::new();
    // A temporary file is its owner's alone by default, and is so until it has
    // the rights of the old one. The process's mask applies to a new one.
    #[cfg(unix)]
    if rights.is_none() {
        builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    }
    let mut file = builder.tempfile_in(path.parent().unwrap_or(Path::new(".")))?;
    file.write_all(bytes)?;
    if let Some(rights) = rights {
        file.as_file().set_permissions(rights.clone())?;
    }
    file.as_file().sync_all()?;
    Ok(file)
}

/// Puts a staged file in its place, in one step. An error has the file.
pub(super) fn rename(file: NamedTempFile, path: &Path) -> std::result::Result<(), PersistError> {
    file.persist(path).map(drop)
}

/// The one writer of a pack. The lock ends as this is dropped, which closes
/// the file.
pub(super) struct Lock {
    _file: File,
}

impl Lock {
    /// Waits for the lock on the file `path`, which is made if need be and
    /// stays. It is no file of the pack: a file that is replaced, as an editor
    /// does with `pack.toml`, takes its lock with it.
    pub(super) fn of(path: &Path) -> io::Result<Self> {
        // Windows locks no file that is open for appending alone.
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        file.lock()?;
        Ok(Self { _file: file })
    }
}

/// A file to replace, by its resolved path.
struct Replacement {
    path: PathBuf,
    new: NamedTempFile,
    /// A copy of the file that is there, if one is.
    old: Option<NamedTempFile>,
}

impl Replacement {
    fn of(path: &Path, text: &str) -> Result<Self> {
        // Through a link, its target is replaced and not the link.
        let path = resolved(path)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let at = |error: io::Error| format!("{}: {error}", path.display());
        let rights = match fs::metadata(&path) {
            Ok(found) => Some(found.permissions()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(at(error).into()),
        };
        let old = match &rights {
            Some(rights) => {
                let bytes = fs::read(&path).map_err(at)?;
                Some(staged(&path, &bytes, Some(rights)).map_err(at)?)
            }
            None => None,
        };
        let new = staged(&path, text.as_bytes(), rights.as_ref()).map_err(at)?;
        Ok(Self { path, new, old })
    }
}

/// Writes each text to its file. Every new file, and a copy of each old one,
/// is staged before the first is replaced. Where a later `put` fails, the
/// files that were replaced are put back. A copy that cannot be put back is
/// kept, and the error names it. `put` is [`rename`], or one that fails in a
/// test.
///
/// The caller holds the [`Lock`] of the pack until this ends, so that no writer
/// puts back a copy over what another has written.
pub(super) fn publish(
    _held: &Lock,
    files: &[(PathBuf, String)],
    mut put: impl FnMut(NamedTempFile, &Path) -> std::result::Result<(), PersistError>,
) -> Result<()> {
    let all = files
        .iter()
        .map(|(path, text)| Replacement::of(path, text))
        .collect::<Result<Vec<_>>>()?;
    let mut replaced = Vec::new();
    for Replacement { path, new, old } in all {
        let Err(failed) = put(new, &path) else {
            replaced.push((path, old));
            continue;
        };
        let mut said = format!("{}: {}", path.display(), failed.error);
        for (path, old) in replaced {
            let undone = match old {
                Some(old) => put(old, &path).map_err(kept),
                None => fs::remove_file(&path)
                    .map_err(|error| format!("it was not there before, and stays: {error}")),
            };
            if let Err(error) = undone {
                said += &format!("\n{}: has its new text: {error}", path.display());
            }
        }
        return Err(said.into());
    }
    Ok(())
}

/// Keeps the copy of an old file that could not be put back, and says where.
fn kept(failed: PersistError) -> String {
    let PersistError { error, file } = failed;
    let path = file.path().to_path_buf();
    match file.keep() {
        Ok(_) => format!("the old is kept in {}: {error}", path.display()),
        Err(lost) => format!("{error}, and the old is lost: {}", lost.error),
    }
}
