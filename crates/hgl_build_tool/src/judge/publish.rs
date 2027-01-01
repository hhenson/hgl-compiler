//! Writes the expected records. Each file is replaced in one step, so it is
//! whole at any time. Several files are not one step: where a later one cannot
//! be replaced, the earlier ones are put back as far as that succeeds.
//!
//! What may be written is one rule, [`writable`]: a regular file inside the
//! workspace that is no source of the pack, and gives it no new one.

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File, Permissions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use hgl_driver::tree::SourcePath;
use hgl_stamp_and_path::resolve_path;
use same_file::Handle;
use tempfile::{NamedTempFile, PersistError};

use super::Read;
use crate::Result;
use crate::core_gate::{Sources, names_source};

/// The file that `path` names, through its links. The end of the path, or of
/// what a link names, need not be there yet. A directory that a `..` leaves
/// does: without it the system opens no such path, and what is left once both
/// names are dropped is another file.
pub(super) fn resolved(path: &Path) -> io::Result<PathBuf> {
    resolved_with(path, |_| false)
}

/// What [`resolved`] will give once each directory that `made` accepts is
/// there.
fn resolved_with(path: &Path, made: impl Fn(&Path) -> bool) -> io::Result<PathBuf> {
    resolve_path(path, |part| match part.symlink_metadata() {
        Ok(found) if found.is_symlink() => part.read_link().map(Some),
        Ok(_) => Ok(None),
        // A path that ends with `..` has no file name, and its parent is the
        // directory that the `..` leaves.
        Err(error)
            if error.kind() == io::ErrorKind::NotFound
                && (part.file_name().is_some() || part.parent().is_some_and(&made)) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    })
}

/// What tells the file at `path` from any other, whatever its names are: two
/// hard links are one file. None where there is no regular file.
fn identity(path: &Path) -> Read<Option<Handle>> {
    // Asked first: opening a named pipe, as the handle does, would wait.
    let found = fs::metadata(path).and_then(|found| match found.is_file() {
        true => Handle::from_path(path).map(Some),
        false => Ok(None),
    });
    match found {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        found => found.map_err(|error| format!("{}: {error}", path.display())),
    }
}

/// Refuses two of `files` that are one file, by a link of either kind. Names
/// that differ only in case are one on some file systems, so they are refused
/// on all.
pub(super) fn distinct(files: &[PathBuf]) -> Read<()> {
    let mut names = BTreeMap::new();
    let mut identities = HashMap::new();
    for file in files {
        let found = resolved(file).map_err(|error| format!("{}: {error}", file.display()))?;
        let name = names.insert(found.to_string_lossy().to_lowercase(), file);
        let same = identity(file)?.and_then(|found| identities.insert(found, file));
        if let Some(other) = name.or(same) {
            return Err(format!(
                "{} and {} are one file",
                other.display(),
                file.display()
            ));
        }
    }
    Ok(())
}

/// What `path` names, through its links. Refuses what is outside `root`.
pub(super) fn inside(root: &Path, path: &Path) -> Read<PathBuf> {
    let at = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    let root = resolved(root).map_err(|error| at(root, error))?;
    let found = resolved(path).map_err(|error| at(path, error))?;
    if found.starts_with(&root) {
        return Ok(found);
    }
    Err(format!(
        "{} is {}, outside the workspace",
        path.display(),
        found.display()
    ))
}

/// The places to write `files` to, for [`publish`]: what each names through its
/// links. Refuses one unless it is a regular file, or none yet, inside `root`.
/// It may be none of `sources`, nor give a new one: see [`gives_source`].
pub(super) fn writable(root: &Path, files: &[PathBuf], sources: &Sources) -> Read<Vec<PathBuf>> {
    let at = |path: &Path, error: io::Error| format!("{}: {error}", path.display());
    let mut places = Vec::new();
    let mut present = Vec::new();
    for file in files {
        let found = inside(root, file)?;
        match fs::metadata(&found) {
            Ok(there) if !there.is_file() => {
                return Err(format!("{} is no regular file", file.display()));
            }
            Ok(_) => present.extend(identity(&found)?.map(|found| (found, file))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(at(file, error)),
        }
        places.push(found);
    }
    for SourcePath { path: source, .. } in &sources.files {
        let found = identity(source)?;
        let same = |(one, _): &&(Handle, &PathBuf)| found.as_ref() == Some(one);
        if let Some((_, file)) = present.iter().find(same) {
            return Err(format!(
                "{} is the source {}",
                file.display(),
                source.display()
            ));
        }
    }
    if let Some(at) = gives_source(&places, sources)? {
        return Err(format!(
            "{} would become a source or give one",
            files[at].display()
        ));
    }
    Ok(places)
}

/// The first of `places` that gives `sources` a new one once it is written, if
/// one does: by its own name in a directory of theirs, or by a link to nothing
/// that leads to a source or a directory from then on. [`publish`] also makes
/// the directories on the way to a place, and a link can go by one of those.
fn gives_source(places: &[PathBuf], sources: &Sources) -> Read<Option<usize>> {
    // Names that differ only in case can be one file, as in `distinct`.
    let folded = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let within = |place: &Path, directory: &Path| {
        let (place, directory) = (folded(place), folded(directory));
        place != directory && place.starts_with(directory)
    };
    let mut trees = Vec::new();
    for tree in &sources.trees {
        trees.push(resolved(tree).map_err(|error| format!("{}: {error}", tree.display()))?);
    }
    let made = |directory: &Path| places.iter().any(|place| within(place, directory));
    // A link that still leads nowhere gives nothing.
    let ends = sources.dangling.iter();
    let ends = ends.filter_map(|link| Some((link, resolved_with(link, made).ok()?)));
    let ends: Vec<_> = ends.collect();
    Ok(places.iter().position(|place| {
        let named = names_source(place);
        let in_tree = named && trees.iter().any(|tree| within(place, tree));
        in_tree
            || ends.iter().any(|(link, end)| {
                let source = names_source(link) && (end.is_file() || folded(end) == folded(place));
                source || end.is_dir() || (named && within(place, end))
            })
    }))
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

/// A file to replace, by its place.
struct Replacement {
    path: PathBuf,
    new: NamedTempFile,
    /// A copy of the file that is there, if one is.
    old: Option<NamedTempFile>,
}

impl Replacement {
    fn of(path: &Path, text: &str) -> Result<Self> {
        let path = path.to_path_buf();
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

/// Writes each text to its place, as [`writable`] gives it: what was checked is
/// what is written, and no link is followed again. Every new file, and a copy of each old one,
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
