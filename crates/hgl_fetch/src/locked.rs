//! The locked libraries of a project, for the commands that use the lock and
//! never change it: the build commands and `hgl libraries` (LIB-10 to
//! LIB-12). `hgl fetch` holds its lock to the same checks.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use hgl_manifest::{
    LOCK_FILE, Library, Lock, LockGraph, MANIFEST_FILE, Manifest, OutOfStep, Source, check_in_step,
};

use crate::{Cache, Event, FETCHED, Fetcher, Options, Selections, Version, read_lock};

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
    for library in lock.libraries.iter().filter(selected) {
        if let Some(manifest) = manifests.get(&library.name) {
            manifest
                .check_library_name(&library.name)
                .map_err(|error| error.to_string())?;
        }
    }
    let selections = Selections::new();
    let mut fetcher = Fetcher::new(&options, &selections, project, Some(&lock), true);
    let load = |library: &Library,
                known: &BTreeMap<String, Manifest>,
                verified: bool|
     -> Result<Manifest, String> {
        let name = &library.name;
        Cache::check_name(name)?;
        let state = fetcher.keep(library, known, verified).map_err(|failure| {
            let message = failure.message();
            match missing {
                Missing::Fetch => message.to_owned(),
                Missing::Refuse | Missing::Allow => ask_to_fetch(message),
            }
        })?;
        let version = Version::of(&library.source, project.directory());
        if state == FETCHED {
            report(Event::Library(version.line(name, state)));
        }
        let file = version.directory(name, &options.cache).join(MANIFEST_FILE);
        let parsed = Manifest::read(&file).map_err(|error| error.to_string())?;
        warnings.extend(parsed.warnings.iter().map(ToString::to_string));
        let manifest = parsed.manifest;
        manifest
            .check_library(name)
            .map_err(|error| error.to_string())?;
        Ok(manifest)
    };
    walk(
        &lock,
        project,
        &mut manifests,
        test,
        missing,
        &options.cache,
        load,
    )
    .map_err(|stopped| match stopped {
        Stopped::OutOfStep(reason) => ask_to_fetch(reason),
        Stopped::Failed(message) => message,
    })?;
    let libraries = lock
        .libraries
        .iter()
        .filter(selected)
        .map(|library| LockedLibrary {
            directory: Version::of(&library.source, project.directory())
                .directory(&library.name, &options.cache),
            manifest: manifests.get(&library.name).cloned(),
            library: library.clone(),
        })
        .collect();
    Ok(Locked {
        libraries,
        warnings,
    })
}

/// Why [`walk`] stopped.
pub(crate) enum Stopped<E> {
    /// The lock is not what the manifests name, which a fetch repairs.
    OutOfStep(OutOfStep),
    /// The caller's `load` failed.
    Failed(E),
}

/// Reads the fetched libraries of `lock` into `manifests`, which holds those
/// of its `path` libraries, from the project outwards (LIB-9, LIB-10).
///
/// `load` puts one library's tree in the cache where it is not, and gives its
/// manifest. It is told the manifests known so far. It is called only for a
/// library that a checked manifest names, and first for all of those in the
/// cache: a lock that they show to be out of step is refused with nothing
/// fetched for it. With [`Missing::Allow`] only trees in the cache are read, those among
/// them that a missing one would lead to.
pub(crate) fn walk<E>(
    lock: &Lock,
    project: &Manifest,
    manifests: &mut BTreeMap<String, Manifest>,
    test: bool,
    missing: Missing,
    cache: &Cache,
    mut load: impl FnMut(&Library, &BTreeMap<String, Manifest>, bool) -> Result<Manifest, E>,
) -> Result<(), Stopped<E>> {
    let in_cache = |library: &Library| match &library.source {
        Source::Release { commit, .. } | Source::Rev { commit, .. } => {
            cache.has(&library.name, commit)
        }
        Source::Path { .. } => false,
    };
    let graph = LockGraph::new(lock, project).map_err(Stopped::OutOfStep)?;
    let mut frontier = graph
        .frontier(manifests, test)
        .map_err(Stopped::OutOfStep)?;
    let mut absent = BTreeSet::new();
    let mut listed = false;
    loop {
        let mut next = Vec::new();
        for index in frontier.take_new() {
            // A second route can reach an already queued missing row.
            if absent.contains(&index) {
                continue;
            }
            if in_cache(&lock.libraries[index]) {
                next.push(index);
            } else {
                absent.insert(index);
            }
        }
        // Only a fetch/refusal batch can contain an unverified tree.
        let verified = !next.is_empty() || missing == Missing::Allow;
        if next.is_empty() {
            match missing {
                // One at a time: it may lead to a tree in the cache.
                Missing::Fetch | Missing::Refuse => next.extend(absent.pop_first()),
                // A listing also shows cached rows behind a missing manifest.
                Missing::Allow if !listed => {
                    listed = true;
                    for (index, library) in lock.libraries.iter().enumerate() {
                        if (test || !library.test)
                            && !manifests.contains_key(&library.name)
                            && !absent.contains(&index)
                            && in_cache(library)
                        {
                            next.push(index);
                        }
                    }
                }
                Missing::Allow => {}
            }
        }
        if next.is_empty() {
            return Ok(());
        }
        for &index in &next {
            let library = &lock.libraries[index];
            let manifest = load(library, manifests, verified).map_err(Stopped::Failed)?;
            manifests.insert(library.name.clone(), manifest);
        }
        frontier
            .advance(manifests, &next)
            .map_err(Stopped::OutOfStep)?;
    }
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
