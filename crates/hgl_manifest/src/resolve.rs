//! Which tree each library of a build uses (LIB-3, LIB-7, LIB-9).

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;

use crate::error::{Error, Reader};
use crate::lock::{Library, Source};
use crate::manifest::{Entries, Manifest, Requirement, check_commit};

/// What the caller gives for a library: its own manifest, and the commit of
/// the tree that holds it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    /// The library's own manifest.
    pub manifest: Manifest,
    /// The commit of its tree: `None` for a `path` library, which is read
    /// where it lies.
    pub commit: Option<String>,
}

/// An entry that names a library, and where it is written.
#[derive(Clone)]
struct Named {
    /// The entry, as the project's own manifest would write it.
    requirement: Requirement,
    /// The manifest that holds it.
    file: PathBuf,
    /// Its key there.
    key: String,
}

impl Named {
    /// A refusal of this entry.
    fn refuse(&self, message: impl Into<String>) -> Error {
        Error::new(&self.file, Some(&self.key), message)
    }
}

/// Gives, for each library of the build, its name, how it is named, and its
/// commit, in name order: the lock's entries, each with `test` set where only
/// the project's `[test-dependencies]` reach it (LIB-10).
///
/// The manifest of every tree that is named is read, and the greatest release
/// named for a library is the one used (LIB-3). A release that is not used
/// still counts with what it names, so the answer does not depend on the
/// order of reading. A `rev` or a `path` of the project's own decides its
/// library, and what libraries name for that one does not count (LIB-9). Any
/// other two entries that one tree cannot serve are refused. A library that
/// only unused trees name is left out. A library's own `[test-dependencies]`
/// are for its own tests and are not used.
///
/// `library` is the way to get a library's tree. It is called once for each
/// tree that is named, with the library's name and the requirement, whose
/// `path` is taken from the project's directory (LIB-7); it fails with a
/// message.
pub fn resolve<F>(project: &Manifest, mut library: F) -> Result<Vec<Library>, Error>
where
    F: FnMut(&str, &Requirement) -> Result<Tree, String>,
{
    project.check_project_tables()?;
    let wanted = project.requirements();
    let mut named: BTreeMap<String, Vec<Named>> = BTreeMap::new();
    let mut queue = VecDeque::new();
    for (name, wanted) in &wanted {
        let entry = Named {
            requirement: wanted.requirement.clone(),
            file: project.file.clone(),
            key: format!("{}.{name}", wanted.table),
        };
        named.insert(name.clone(), vec![entry.clone()]);
        queue.push_back((name.clone(), entry));
    }
    let mut trees: BTreeMap<String, Vec<(Named, Tree)>> = BTreeMap::new();
    while let Some((name, entry)) = queue.pop_front() {
        let tree = library(&name, &entry.requirement.in_directory(project.directory()))
            .map_err(|message| entry.refuse(message))?;
        let manifest = &tree.manifest;
        if let Requirement::Path { .. } = entry.requirement {
            manifest.check_library_name(&name)?;
        } else {
            manifest.check_library(&name)?;
        }
        for (dependency, requirement) in &manifest.dependencies {
            let mut next = Named {
                requirement: match &entry.requirement {
                    Requirement::Path { path } => requirement.from_library(path),
                    _ => requirement.clone(),
                },
                file: manifest.file.clone(),
                key: format!("dependencies.{dependency}"),
            };
            // Which tree would serve the project's own modules is open.
            if project
                .library
                .as_ref()
                .is_some_and(|own| own.name == *dependency)
            {
                return Err(
                    next.refuse("names the project's own library, which is not supported yet")
                );
            }
            if wanted.get(dependency).is_some_and(|own| own.decides()) {
                continue;
            }
            let held = named.entry(dependency.clone()).or_default();
            if let Some(first) = held.first() {
                if !next
                    .requirement
                    .agrees(&first.requirement, dependency, project.directory())
                {
                    return Err(next.refuse(format!(
                        "is {}, but `{}` in {} is {}: give `{dependency}` a `rev` or a `path` \
                         in {} to decide",
                        shown(&next.requirement, dependency),
                        first.key,
                        first.file.display(),
                        shown(&first.requirement, dependency),
                        project.file.display(),
                    )));
                }
                // One library has one address in the lock, however each
                // entry spells it.
                if let (
                    Requirement::Release { git, .. },
                    Requirement::Release { git: spelled, .. },
                ) = (&mut next.requirement, &first.requirement)
                {
                    git.clone_from(spelled);
                }
                let release = next.requirement.release();
                if held.iter().any(|one| one.requirement.release() == release) {
                    continue;
                }
            }
            held.push(next.clone());
            queue.push_back((dependency.clone(), next));
        }
        trees.entry(name).or_default().push((entry, tree));
    }
    // Entries that agree differ only by release, so the greatest is the one.
    let used: BTreeMap<String, (Named, Tree)> = trees
        .into_iter()
        .filter_map(|(name, trees)| {
            let greatest = trees
                .into_iter()
                .max_by_key(|(entry, _)| entry.requirement.release())?;
            Some((name, greatest))
        })
        .collect();
    let ordinary = reached(&project.dependencies, &used);
    let test = reached(&project.test_dependencies, &used);
    let mut libraries = Vec::new();
    for (name, (entry, tree)) in used {
        if ordinary.contains(&name) || test.contains(&name) {
            libraries.push(Library {
                source: source_of(&name, &entry, tree)?,
                test: !ordinary.contains(&name),
                name,
            });
        }
    }
    Ok(libraries)
}

/// The libraries `entries` name, those that these name, and so on.
fn reached(entries: &Entries, used: &BTreeMap<String, (Named, Tree)>) -> BTreeSet<String> {
    let mut reached = BTreeSet::new();
    let mut next: Vec<&String> = entries.keys().collect();
    while let Some(name) = next.pop() {
        if reached.insert(name.clone())
            && let Some((_, tree)) = used.get(name)
        {
            next.extend(tree.manifest.dependencies.keys());
        }
    }
    reached
}

/// An entry as a refusal shows it.
fn shown(requirement: &Requirement, name: &str) -> String {
    let at = requirement.address(name).unwrap_or_default();
    match requirement {
        Requirement::Release { release, .. } => format!("release {release} at {at}"),
        Requirement::Rev { rev, .. } => format!("rev {rev} at {at}"),
        Requirement::Path { path } => format!("path {}", path.display()),
    }
}

impl Manifest {
    /// Checks a fetched library before adding its release or using its tree
    /// (LIB-2, LIB-7, LIB-9). Its tree is in the cache, where a directory it
    /// names beside itself is not.
    pub fn check_library(&self, name: &str) -> Result<(), Error> {
        self.check_library_name(name)?;
        if let Some((dependency, _)) = self
            .dependencies
            .iter()
            .find(|(_, requirement)| requirement.is_local())
        {
            return Err(Error::new(
                &self.file,
                Some(&format!("dependencies.{dependency}")),
                "names a local directory, which a fetched library cannot: the directory is not \
                 beside its tree in the cache",
            ));
        }
        Ok(())
    }

    /// Checks the library's own name against its entry (LIB-2, LIB-7). Its
    /// modules begin with the name, so it is one name of a module path (LIB-16).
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
        let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if !is_name {
            return Err(Error::new(
                &self.file,
                Some("library.name"),
                format!(
                    "is `{name}`, which is not one name of a module path: ASCII letters, digits \
                     and `_`, not beginning with a digit"
                ),
            ));
        }
        Ok(())
    }
}

/// The lock's source for one library.
fn source_of(name: &str, entry: &Named, tree: Tree) -> Result<Source, Error> {
    let refuse = |message: String| entry.refuse(message);
    let reader = Reader::new(&entry.file);
    let wanted = &entry.requirement;
    // The commit of a tree is a whole commit id, held in lower case.
    let commit = tree
        .commit
        .as_deref()
        .map(|text| {
            check_commit(&reader, &entry.key, text)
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
