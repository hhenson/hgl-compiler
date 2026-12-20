//! Which tree each library of a build uses (LIB-3, LIB-7, LIB-9).

use crate::error::{Error, Reader};
use crate::lock::{Library, Source};
use crate::manifest::{Manifest, Requirement, check_commit};

/// What the caller gives for a library: its own manifest, and the commit of
/// the tree that holds it.
///
/// The commit is `None` for a `path` library, which is read where it lies.
/// Nothing in this slice compares commits; a later one does (LIB-9), so the
/// type holds it from the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    /// The library's own manifest.
    pub manifest: Manifest,
    /// The commit of its tree.
    pub commit: Option<String>,
}

/// Gives, for each library the project names, its name, how it is named, and
/// its commit, in name order: the lock's entries, each with `test` set where
/// only `[test-dependencies]` reach it (LIB-10).
///
/// `library` is the way to get a library's tree. It is called once for each
/// entry with the library's name and the requirement, whose `path` is taken
/// from the project's directory (LIB-7); it fails with a message. Where both
/// of the project's tables name one library, the greater release is used
/// (LIB-3, LIB-9).
///
/// In this slice a library whose manifest has `[dependencies]` of its own is
/// refused; its `[test-dependencies]` are read and not used (LIB-9).
pub fn resolve<F>(project: &Manifest, mut library: F) -> Result<Vec<Library>, Error>
where
    F: FnMut(&str, &Requirement) -> Result<Tree, String>,
{
    project.check_project_tables()?;
    let mut libraries = Vec::new();
    for (name, wanted) in project.requirements() {
        let key = format!("{}.{name}", wanted.table);
        let tree = library(&name, &wanted.requirement.in_directory(project.directory()))
            .map_err(|message| Error::new(&project.file, Some(&key), message))?;
        check_tree(&name, &tree)?;
        libraries.push(Library {
            source: source_of(project, &name, &key, &wanted.requirement, tree)?,
            name,
            test: wanted.test_only,
        });
    }
    Ok(libraries)
}

/// LIB-7 and LIB-2: the library's manifest has `[library]` with the name the
/// entry gives it, and, in this slice, no `[dependencies]` of its own.
fn check_tree(name: &str, tree: &Tree) -> Result<(), Error> {
    let manifest = &tree.manifest;
    manifest.check_library_name(name)?;
    if !manifest.dependencies.is_empty() {
        return Err(Error::new(
            &manifest.file,
            Some("dependencies"),
            "libraries that use libraries are not supported yet",
        ));
    }
    Ok(())
}

impl Manifest {
    /// Checks the library's own name against its entry (LIB-2, LIB-7).
    pub fn check_library_name(&self, name: &str) -> Result<(), Error> {
        match &self.library {
            None => {
                return Err(Error::new(
                    &self.file,
                    Some("library"),
                    format!(
                        "is missing: a library's manifest has a `[library]` table, and `{name}` is named"
                    ),
                ));
            }
            Some(table) if table.name != name => {
                return Err(Error::new(
                    &self.file,
                    Some("library.name"),
                    format!(
                        "is `{}`, but it is named `{name}` where it is listed",
                        table.name
                    ),
                ));
            }
            Some(_) => {}
        }
        Ok(())
    }
}

/// The lock's source for one library.
fn source_of(
    project: &Manifest,
    name: &str,
    key: &str,
    wanted: &Requirement,
    tree: Tree,
) -> Result<Source, Error> {
    let refuse = |message: String| Error::new(&project.file, Some(key), message);
    let reader = Reader::new(&project.file);
    // The commit of a tree is a whole commit id, held in lower case.
    let commit = tree
        .commit
        .as_deref()
        .map(|text| {
            check_commit(&reader, key, text)
                .map_err(|e| refuse(format!("the commit of the tree of `{name}`: {}", e.message)))
        })
        .transpose()?;
    Ok(match wanted {
        Requirement::Release { release, .. } => Source::Release {
            release: *release,
            git: wanted
                .address(name)
                .ok_or_else(|| refuse(format!("`{name}` has no address: give `git` or `path`")))?
                .to_owned(),
            commit: commit.ok_or_else(|| refuse(format!("the tree of `{name}` has no commit")))?,
        },
        Requirement::Rev { git, rev } => {
            // A `rev` is the whole commit, so the tree must be at it.
            if let Some(found) = commit.as_ref().filter(|found| *found != rev) {
                return Err(refuse(format!(
                    "is the commit {rev}, but its tree is at {found}"
                )));
            }
            Source::Rev {
                rev: rev.clone(),
                git: git.clone(),
                commit: rev.clone(),
            }
        }
        Requirement::Path { path } => Source::Path {
            path: path.clone(),
            dependencies: tree.manifest.dependencies,
        },
    })
}
