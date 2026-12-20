//! Which tree each library of a build uses (LIB-3, LIB-7, LIB-9).

use std::collections::BTreeSet;

use crate::error::Error;
use crate::lock::{Library, Source};
use crate::manifest::{Manifest, Requirement};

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
    let names: BTreeSet<&String> = project
        .dependencies
        .keys()
        .chain(project.test_dependencies.keys())
        .collect();
    let mut libraries = Vec::new();
    for name in names {
        let ordinary = project.dependencies.get(name);
        let test_only = ordinary.is_none();
        let (table, wanted) = chosen(name, ordinary, project.test_dependencies.get(name));
        let key = format!("{table}.{name}");
        let tree = library(name, &wanted.in_directory(project.directory()))
            .map_err(|message| Error::new(&project.file, Some(&key), message))?;
        check_tree(name, &tree)?;
        libraries.push(Library {
            name: name.clone(),
            source: source_of(project, name, &key, wanted, tree)?,
            test: test_only,
        });
    }
    Ok(libraries)
}

/// The entry that counts for `name`, and the table it is in. Where both
/// tables name it, the manifest's reading has made sure they agree, so the
/// greater release is the one to use (LIB-3).
fn chosen<'a>(
    name: &str,
    ordinary: Option<&'a Requirement>,
    test: Option<&'a Requirement>,
) -> (&'static str, &'a Requirement) {
    match (ordinary, test) {
        (Some(a), Some(b)) => match (a, b) {
            (Requirement::Release { release: x, .. }, Requirement::Release { release: y, .. })
                if y > x =>
            {
                ("test-dependencies", b)
            }
            _ => ("dependencies", a),
        },
        (Some(a), None) => ("dependencies", a),
        (None, Some(b)) => ("test-dependencies", b),
        (None, None) => unreachable!("`{name}` came from one of the two tables"),
    }
}

/// LIB-7 and LIB-2: the library's manifest has `[library]` with the name the
/// entry gives it, and, in this slice, no `[dependencies]` of its own.
fn check_tree(name: &str, tree: &Tree) -> Result<(), Error> {
    let manifest = &tree.manifest;
    match &manifest.library {
        None => {
            return Err(Error::new(
                &manifest.file,
                Some("library"),
                format!(
                    "is missing: a library's manifest has a `[library]` table, and `{name}` is named"
                ),
            ));
        }
        Some(table) if table.name != name => {
            return Err(Error::new(
                &manifest.file,
                Some("library.name"),
                format!(
                    "is `{}`, but it is named `{name}` where it is listed",
                    table.name
                ),
            ));
        }
        Some(_) => {}
    }
    if !manifest.dependencies.is_empty() {
        return Err(Error::new(
            &manifest.file,
            Some("dependencies"),
            "libraries that use libraries are not supported yet",
        ));
    }
    Ok(())
}

/// The lock's source for one library.
fn source_of(
    project: &Manifest,
    name: &str,
    key: &str,
    wanted: &Requirement,
    tree: Tree,
) -> Result<Source, Error> {
    let no_commit = |what: &str| {
        Error::new(
            &project.file,
            Some(key),
            format!("{what} of `{name}` has no commit"),
        )
    };
    let no_address = || {
        Error::new(
            &project.file,
            Some(key),
            format!("`{name}` has no address: give `git` or `path`"),
        )
    };
    Ok(match wanted {
        Requirement::Release { release, .. } => Source::Release {
            release: *release,
            git: address(wanted, name).ok_or_else(no_address)?,
            commit: tree.commit.ok_or_else(|| no_commit("the tree"))?,
        },
        Requirement::Rev { rev, .. } => Source::Rev {
            rev: rev.clone(),
            git: address(wanted, name).ok_or_else(no_address)?,
            // A `rev` is the whole commit, so it is the commit where the
            // caller gave none.
            commit: tree.commit.unwrap_or_else(|| rev.clone()),
        },
        Requirement::Path { path } => Source::Path {
            path: path.clone(),
            dependencies: tree.manifest.dependencies,
        },
    })
}

/// The address of a release or `rev` entry, std's built-in one included.
fn address(wanted: &Requirement, name: &str) -> Option<String> {
    wanted.address(name).map(str::to_owned)
}
