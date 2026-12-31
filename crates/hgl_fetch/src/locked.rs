//! The locked libraries of a project, for the commands that use the lock and
//! never change it: the build commands and `hgl libraries` (LIB-10 to
//! LIB-12). `hgl fetch` holds its lock to the same checks.

use std::collections::BTreeMap;
use std::path::PathBuf;

use hgl_manifest::{
    LOCK_FILE, Library, Lock, MANIFEST_FILE, Manifest, OutOfStep, Source, check_in_step,
};

use crate::{Cache, Event, Fetcher, Options, Selections, fetched_line, read_lock};

/// What to do where a locked tree is not in the cache.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Missing {
    /// Fetch it, at the commit the lock holds and no other (LIB-11).
    Fetch,
    /// Refuse (`--offline`).
    Refuse,
    /// Give the library without its manifest.
    Allow,
}

/// One library of the lock and where it is.
#[derive(Clone, Debug)]
pub struct LockedLibrary {
    /// Its entry in the lock.
    pub library: Library,
    /// The directory of its tree. The tree of a fetched library may be
    /// missing from it ([`Missing::Allow`]).
    pub directory: PathBuf,
    /// Its own manifest: `None` where its tree is missing.
    pub manifest: Option<Manifest>,
}

/// What names a library of the build.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Namer<'a> {
    /// The library whose manifest names it; `None` for the project.
    pub library: Option<&'a str>,
    /// The table: `dependencies`, or the project's `test-dependencies`.
    pub table: &'static str,
}

/// The libraries of a lock that is in step with the manifests.
#[derive(Clone, Debug, Default)]
pub struct Locked {
    /// The libraries, in the lock's order.
    pub libraries: Vec<LockedLibrary>,
    /// Keys the compiler does not know, in the lock and in each library's
    /// manifest (LIB-6), as they are shown.
    pub warnings: Vec<String>,
}

impl Locked {
    /// What names the library `name`: `project` first, then each library of
    /// the build whose manifest is here.
    pub fn named_by<'a>(&'a self, project: &Manifest, name: &str) -> Vec<Namer<'a>> {
        let own = [
            ("dependencies", &project.dependencies),
            ("test-dependencies", &project.test_dependencies),
        ]
        .into_iter()
        .filter(|(_, entries)| entries.contains_key(name))
        .map(|(table, _)| Namer {
            library: None,
            table,
        });
        let libraries = self.libraries.iter().filter_map(|held| {
            let manifest = held.manifest.as_ref()?;
            manifest.dependencies.contains_key(name).then_some(Namer {
                library: Some(held.library.name.as_str()),
                table: "dependencies",
            })
        });
        own.chain(libraries).collect()
    }
}

/// Reads the lock of `project`, holds it to the manifests (LIB-10), and gives
/// its libraries, those marked `test` only where `test` is set (LIB-12).
///
/// Nothing in the project is written, so this takes no lock of it: a tree is
/// put in the cache whole and never changed, whoever fetches it (LIB-11).
/// `cache` is called only where a library is fetched, as a project without
/// one needs no cache. A tree fetched here is reported as
/// [`Event::Library`]. An `Err` is the message that says why the libraries
/// cannot be used.
pub fn locked(
    project: &Manifest,
    test: bool,
    missing: Missing,
    cache: impl FnOnce() -> Result<Cache, String>,
    report: &mut dyn FnMut(Event),
) -> Result<Locked, String> {
    let mut warnings = Vec::new();
    let file = project.directory().join(LOCK_FILE);
    let (lock, _) = read_lock(&file, &mut |event| {
        if let Event::Warning(warning) = event {
            warnings.push(warning);
        }
    })
    .map_err(|failure| failure.message().to_owned())?;
    let PathManifests {
        mut manifests,
        mut unread,
        warnings: found,
    } = path_manifests(project, lock.as_ref());
    warnings.extend(found);
    check_in_step(lock.as_ref(), project, &manifests).map_err(|reason| {
        let unread = match &reason {
            OutOfStep::PathManifestMissing { name } => unread.remove(name),
            _ => None,
        };
        // A fetch cannot repair a manifest that is wrong.
        unread.unwrap_or_else(|| ask_to_fetch(&reason))
    })?;
    let Some(lock) = lock else {
        return Ok(Locked {
            libraries: Vec::new(),
            warnings,
        });
    };
    let selected = |library: &&Library| test || !library.test;
    let cache = if lock
        .libraries
        .iter()
        .filter(selected)
        .any(|library| !matches!(library.source, Source::Path { .. }))
    {
        cache()?
    } else {
        Cache::new("")
    };
    let options = Options {
        start: project.directory().to_path_buf(),
        offline: missing != Missing::Fetch,
        cache,
        std_address: None,
    };
    let selections = Selections::new();
    let mut fetcher = Fetcher::new(&options, &selections, project, Some(&lock), true);
    let mut libraries = Vec::new();
    for library in lock.libraries.iter().filter(selected) {
        let name = &library.name;
        let (directory, manifest) = match &library.source {
            Source::Path { path, .. } => {
                let manifest = manifests[name].clone();
                manifest
                    .check_library_name(name)
                    .map_err(|error| error.to_string())?;
                (project.directory().join(path), Some(manifest))
            }
            Source::Release { commit, .. } | Source::Rev { commit, .. } => {
                Cache::check_name(name)?;
                let directory = options.cache.tree(name, commit);
                let held = options.cache.has(name, commit);
                if !held && missing == Missing::Refuse {
                    return Err(ask_to_fetch(format!(
                        "library `{name}` at {commit} is missing from the cache, and --offline \
                         fetches nothing"
                    )));
                }
                if !held && missing == Missing::Fetch {
                    fetcher
                        .keep(library)
                        .map_err(|failure| failure.message().to_owned())?;
                    report(Event::Library(fetched_line(library)));
                }
                let manifest = if held || missing == Missing::Fetch {
                    let parsed = Manifest::read(&directory.join(MANIFEST_FILE))
                        .map_err(|error| error.to_string())?;
                    warnings.extend(parsed.warnings.iter().map(ToString::to_string));
                    parsed
                        .manifest
                        .check_library(name)
                        .map_err(|error| error.to_string())?;
                    manifests.insert(name.clone(), parsed.manifest.clone());
                    Some(parsed.manifest)
                } else {
                    None
                };
                (directory, manifest)
            }
        };
        libraries.push(LockedLibrary {
            library: library.clone(),
            directory,
            manifest,
        });
    }
    // Again with what the fetched libraries name themselves (LIB-9).
    check_in_step(Some(&lock), project, &manifests).map_err(ask_to_fetch)?;
    Ok(Locked {
        libraries,
        warnings,
    })
}

/// The refusal that a fetch repairs.
fn ask_to_fetch(reason: impl std::fmt::Display) -> String {
    format!("{reason}. Please run `hgl fetch`")
}

/// The manifests of the `path` libraries a lock holds.
#[derive(Default)]
pub(crate) struct PathManifests {
    /// Those that were read, by name.
    pub manifests: BTreeMap<String, Manifest>,
    /// Why another could not be, by name.
    pub unread: BTreeMap<String, String>,
    /// The keys in them that are not known, as they are shown.
    pub warnings: Vec<String>,
}

/// Reads the manifest of each `path` library of `lock`, one that only a
/// library names included: all are live trees (LIB-10).
pub(crate) fn path_manifests(project: &Manifest, lock: Option<&Lock>) -> PathManifests {
    let mut read = PathManifests::default();
    for library in lock.iter().flat_map(|lock| &lock.libraries) {
        let Source::Path { path, .. } = &library.source else {
            continue;
        };
        let name = library.name.clone();
        match Manifest::read(&project.directory().join(path).join(MANIFEST_FILE)) {
            Ok(parsed) => {
                let warnings = parsed.warnings.iter().map(ToString::to_string);
                read.warnings.extend(warnings);
                read.manifests.insert(name, parsed.manifest);
            }
            Err(error) => {
                read.unread.insert(name, error.to_string());
            }
        }
    }
    read
}
