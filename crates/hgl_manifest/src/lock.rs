//! The lock `hgl.lock` (LIB-10): its types, its text, and whether it is in
//! step with the manifest.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Write as _};
use std::path::{Path, PathBuf};

use toml::Value;

use crate::error::{Error, Reader, Warning};
use crate::manifest::{
    Entries, Manifest, Requirement, STD, STD_ADDRESS, Wanted, check_address, check_commit, entries,
};
use crate::release::Release;

/// How a locked library is named, and what fixes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A release: its tag, the address and the commit the tag was at.
    Release {
        /// The release.
        release: Release,
        /// The address it was fetched from.
        git: String,
        /// The commit of the tag.
        commit: String,
    },
    /// A `rev`: the commit named, the address and the commit.
    Rev {
        /// The commit as the manifest names it.
        rev: String,
        /// The address it was fetched from.
        git: String,
        /// The commit.
        commit: String,
    },
    /// A tree on the machine, read where it lies. Its own `[dependencies]` as
    /// resolved are kept, since the tree is live (LIB-10).
    Path {
        /// The path from the project's directory, as the project's manifest or
        /// the `path` library that names it gives it.
        path: PathBuf,
        /// That library's `[dependencies]`.
        dependencies: Entries,
    },
}

/// One `[[library]]` of the lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Library {
    /// The library's name.
    pub name: String,
    /// How it is named and what fixes it.
    pub source: Source,
    /// Reached only through the project's `[test-dependencies]`.
    pub test: bool,
}

impl Library {
    /// The line that names this very source in the project's manifest
    /// (LIB-7): `NAME = VALUE`. std at its own address has the short form
    /// (LIB-14).
    pub fn entry(&self) -> String {
        let requirement = match &self.source {
            Source::Release { release, git, .. } => Requirement::Release {
                git: (self.name != STD || git != STD_ADDRESS).then(|| git.clone()),
                release: *release,
            },
            Source::Rev { rev, git, .. } => Requirement::Rev {
                git: git.clone(),
                rev: rev.clone(),
            },
            Source::Path { path, .. } => Requirement::Path { path: path.clone() },
        };
        let mut line = String::new();
        write_entries(
            &mut line,
            &Entries::from([(self.name.clone(), requirement)]),
        );
        line.trim_end().to_owned()
    }
}

/// The lock: what the project's two tables were resolved from, and the
/// libraries of the build.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    /// The project's `[dependencies]` as they were resolved.
    pub dependencies: Entries,
    /// The project's `[test-dependencies]` as they were resolved.
    pub test_dependencies: Entries,
    /// One entry for each library of the build.
    pub libraries: Vec<Library>,
}

impl Lock {
    /// The lock for `project` resolved to `libraries` (see
    /// [`resolve`](crate::resolve)).
    pub fn new(project: &Manifest, libraries: Vec<Library>) -> Lock {
        Lock {
            dependencies: project.dependencies.clone(),
            test_dependencies: project.test_dependencies.clone(),
            libraries,
        }
    }

    /// Reads the lock `text` that came from `file`.
    pub fn parse(file: &Path, text: &str) -> Result<(Lock, Vec<Warning>), Error> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| {
            Error::new(file, None, format!("is not valid TOML: {}", e.message()))
        })?;
        let mut reader = Reader::new(file);
        let mut lock = Lock {
            dependencies: Entries::new(),
            test_dependencies: Entries::new(),
            libraries: Vec::new(),
        };
        for (key, value) in &table {
            match key.as_str() {
                "project" => read_project(&mut reader, value, &mut lock)?,
                "library" => lock.libraries = read_libraries(&mut reader, value)?,
                _ => reader.unknown(toml_key(key).into_owned()),
            }
        }
        Ok((lock, reader.warnings))
    }

    /// The lock's text: the same bytes for the same content, whatever order
    /// the libraries are held in (LIB-10).
    pub fn write(&self) -> String {
        let mut out = String::new();
        for (table, held) in [
            ("project.dependencies", &self.dependencies),
            ("project.test-dependencies", &self.test_dependencies),
        ] {
            if !held.is_empty() {
                section(&mut out, &format!("[{table}]"));
                write_entries(&mut out, held);
            }
        }
        let mut libraries: Vec<&Library> = self.libraries.iter().collect();
        libraries.sort_by(|a, b| a.name.cmp(&b.name));
        for library in libraries {
            section(&mut out, "[[library]]");
            write_library(&mut out, library);
        }
        out
    }
}

/// Starts a table, with a blank line before it unless it is first.
fn section(out: &mut String, header: &str) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(header);
    out.push('\n');
}

/// A TOML basic string, quoted and escaped, on one line. It does for a value
/// and for a key alike; a multi-line string is not a key.
fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{:04X}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// One TOML key component. Quote literal dots in diagnostic paths (LIB-6)
/// just as in the written lock (LIB-10).
pub(crate) fn toml_key(name: &str) -> Cow<'_, str> {
    let bare = !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    // Cow borrows a bare key and owns only the escaped spelling.
    if bare {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(quoted(name))
    }
}

/// A table's entries, one line each, in name order, in the forms of LIB-7.
pub(crate) fn write_entries(out: &mut String, entries: &Entries) {
    for (name, requirement) in entries {
        let value = match requirement {
            Requirement::Release { git: None, release } => quoted(&release.to_string()),
            Requirement::Release {
                git: Some(git),
                release,
            } => format!(
                "{{ git = {}, release = {} }}",
                quoted(git),
                quoted(&release.to_string())
            ),
            Requirement::Rev { git, rev } => {
                format!("{{ git = {}, rev = {} }}", quoted(git), quoted(rev))
            }
            Requirement::Path { path } => {
                format!("{{ path = {} }}", quoted(&path.to_string_lossy()))
            }
        };
        let _ = writeln!(out, "{} = {value}", toml_key(name));
    }
}

/// The keys of one `[[library]]`.
fn write_library(out: &mut String, library: &Library) {
    let _ = writeln!(out, "name = {}", quoted(&library.name));
    match &library.source {
        Source::Release {
            release,
            git,
            commit,
        } => {
            let _ = writeln!(out, "release = {}", quoted(&release.to_string()));
            let _ = writeln!(out, "git = {}", quoted(git));
            let _ = writeln!(out, "commit = {}", quoted(commit));
        }
        Source::Rev { rev, git, commit } => {
            let _ = writeln!(out, "rev = {}", quoted(rev));
            let _ = writeln!(out, "git = {}", quoted(git));
            let _ = writeln!(out, "commit = {}", quoted(commit));
        }
        Source::Path { path, .. } => {
            let _ = writeln!(out, "path = {}", quoted(&path.to_string_lossy()));
        }
    }
    if library.test {
        out.push_str("test = true\n");
    }
    if let Source::Path { dependencies, .. } = &library.source
        && !dependencies.is_empty()
    {
        out.push_str("\n[library.dependencies]\n");
        write_entries(out, dependencies);
    }
}

/// `[project]`: the two tables of the project's manifest.
fn read_project(reader: &mut Reader, value: &Value, lock: &mut Lock) -> Result<(), Error> {
    let Value::Table(table) = value else {
        return Err(reader.refuse("project", "must be a table"));
    };
    for (name, value) in table {
        let full = format!("project.{}", toml_key(name));
        match name.as_str() {
            "dependencies" => lock.dependencies = entries(reader, &full, value)?,
            "test-dependencies" => lock.test_dependencies = entries(reader, &full, value)?,
            _ => reader.unknown(full),
        }
    }
    Ok(())
}

/// The list of `[[library]]` tables.
fn read_libraries(reader: &mut Reader, value: &Value) -> Result<Vec<Library>, Error> {
    let Value::Array(items) = value else {
        return Err(reader.refuse("library", "must be a list of `[[library]]` tables"));
    };
    let mut libraries: Vec<Library> = Vec::new();
    let mut names = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let library = read_library(reader, &format!("library[{index}]"), item)?;
        if !names.insert(library.name.clone()) {
            return Err(reader.refuse(
                &format!("library[{index}].name"),
                format!("`{}` is locked twice", library.name),
            ));
        }
        libraries.push(library);
    }
    Ok(libraries)
}

/// One `[[library]]`; `at` is its key, such as `library[2]`.
fn read_library(reader: &mut Reader, at: &str, value: &Value) -> Result<Library, Error> {
    let Value::Table(table) = value else {
        return Err(reader.refuse(at, "must be a table"));
    };
    let mut text: BTreeMap<&str, &str> = BTreeMap::new();
    let mut test = false;
    let mut dependencies = None;
    for (name, value) in table {
        let full = format!("{at}.{}", toml_key(name));
        match (name.as_str(), value) {
            ("name" | "release" | "rev" | "git" | "commit" | "path", Value::String(s)) => {
                text.insert(name, s);
            }
            ("name" | "release" | "rev" | "git" | "commit" | "path", _) => {
                return Err(reader.refuse(&full, "must be a string"));
            }
            ("test", Value::Boolean(flag)) => test = *flag,
            ("test", _) => return Err(reader.refuse(&full, "must be true or false")),
            ("dependencies", value) => dependencies = Some(entries(reader, &full, value)?),
            _ => reader.unknown(full),
        }
    }
    let field = |name: &str| text.get(name).map(|s| (*s).to_owned());
    let need =
        |name: &str| field(name).ok_or_else(|| reader.refuse(at, format!("has no `{name}`")));
    let address = || {
        let git = need("git")?;
        check_address(reader, &format!("{at}.git"), &git)?;
        Ok(git)
    };
    let commit = || check_commit(reader, &format!("{at}.commit"), &need("commit")?);
    let library_name = need("name")?;
    let release = match field("release") {
        Some(s) => {
            Some(Release::parse(&s).map_err(|m| reader.refuse(&format!("{at}.release"), m))?)
        }
        None => None,
    };
    let source = match (release, field("rev"), field("path")) {
        (None, None, Some(path)) => {
            if let Some(extra) = ["git", "commit"].into_iter().find(|k| text.contains_key(k)) {
                return Err(reader.refuse(at, format!("has `path` with `{extra}`")));
            }
            Source::Path {
                path: PathBuf::from(path),
                dependencies: dependencies.take().unwrap_or_default(),
            }
        }
        (Some(release), None, None) => Source::Release {
            release,
            git: address()?,
            commit: commit()?,
        },
        (None, Some(rev), None) => {
            let rev = check_commit(reader, &format!("{at}.rev"), &rev)?;
            let commit = commit()?;
            // A `rev` is the whole commit: the two are one.
            if rev != commit {
                return Err(reader.refuse(
                    &format!("{at}.commit"),
                    format!("is {commit}, but `rev` is {rev}"),
                ));
            }
            Source::Rev {
                rev,
                git: address()?,
                commit,
            }
        }
        _ => {
            return Err(reader.refuse(at, "needs exactly one of `release`, `rev` and `path`"));
        }
    };
    if dependencies.is_some() {
        return Err(reader.refuse(
            &format!("{at}.dependencies"),
            "is only for a `path` library",
        ));
    }
    Ok(Library {
        name: library_name,
        source,
        test,
    })
}

/// Why a lock is not in step with the manifest (LIB-10).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutOfStep {
    /// There is no lock, and the manifest names libraries.
    NoLock,
    /// An entry of one of the project's tables differs, or is in only one of
    /// the lock and the manifest.
    Entry {
        /// `dependencies` or `test-dependencies`.
        table: &'static str,
        /// The library's name.
        name: String,
    },
    /// A library that a manifest names has no `[[library]]` in the lock.
    NoLibrary {
        /// The library's name.
        name: String,
    },
    /// The lock has a `[[library]]` that no manifest of the build names.
    Orphan {
        /// The library's name.
        name: String,
    },
    /// A library has multiple rows, or its `[[library]]` is not what an entry
    /// for it resolves to: another kind, release, `rev`, address or `path`, or a
    /// wrong `test` mark.
    Library {
        /// The library's name.
        name: String,
    },
    /// A library of the lock names the project's own library, which
    /// [`resolve`](crate::resolve) refuses.
    OwnLibrary {
        /// The library that names it.
        library: String,
        /// The project's own name.
        name: String,
    },
    /// The caller gave no manifest for a `path` library of the lock.
    PathManifestMissing {
        /// The library's name.
        name: String,
    },
    /// A `path` library's `[dependencies]` differ from the lock's.
    PathDependencies {
        /// The library's name.
        name: String,
    },
}

impl fmt::Display for OutOfStep {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OutOfStep::NoLock => write!(f, "there is no hgl.lock"),
            OutOfStep::Entry { table, name } => {
                write!(f, "`{table}.{name}` is not as hgl.lock was resolved")
            }
            OutOfStep::NoLibrary { name } => {
                write!(f, "hgl.lock has no `[[library]]` for `{name}`")
            }
            OutOfStep::Orphan { name } => {
                write!(
                    f,
                    "hgl.lock has a `[[library]]` for `{name}`, which no manifest names"
                )
            }
            OutOfStep::Library { name } => {
                write!(
                    f,
                    "the `[[library]]` of `{name}` is not what the entries for it resolve to"
                )
            }
            OutOfStep::OwnLibrary { library, name } => {
                write!(
                    f,
                    "the library `{library}` names `{name}`, which is the project's own library"
                )
            }
            OutOfStep::PathManifestMissing { name } => {
                write!(
                    f,
                    "the manifest of the `path` library `{name}` was not read"
                )
            }
            OutOfStep::PathDependencies { name } => write!(
                f,
                "the `[dependencies]` of the `path` library `{name}` are not as hgl.lock was resolved"
            ),
        }
    }
}

/// Whether the lock is in step with the manifests as they are now (LIB-10).
///
/// It is when its `[project]` tables have the same entries as `project` has,
/// compared as values; each library that a manifest of the build names has
/// exactly one `[[library]]`, which every entry for it resolves to; the lock
/// has no other, and marks as `test` those that only `[test-dependencies]`
/// reach; and each `path` library's `dependencies` are the same as that
/// library's manifest has.
///
/// `manifests` holds libraries' own manifests, by name: that of each `path`
/// library, and those of fetched ones the caller has. A fetched tree is fixed
/// by its commit. What only a manifest that is not given would show is not
/// refused: [`LockGraph::unread`] says which those are. A missing lock is in
/// step with a manifest that names no library.
pub fn check_in_step(
    lock: Option<&Lock>,
    project: &Manifest,
    manifests: &BTreeMap<String, Manifest>,
) -> Result<(), OutOfStep> {
    match lock {
        Some(lock) => LockGraph::new(lock, project)?
            .unread(manifests, true)
            .map(drop),
        None if project.dependencies.is_empty() && project.test_dependencies.is_empty() => Ok(()),
        None => Err(OutOfStep::NoLock),
    }
}

/// A lock held to the project's own tables, and its rows by name: what stays
/// the same while the manifests of its libraries are read.
pub struct LockGraph<'a> {
    /// Loaded rows expanded across all advances and both dependency tables.
    #[cfg(test)]
    pub(crate) expansions: std::cell::Cell<usize>,
    lock: &'a Lock,
    project: &'a Manifest,
    /// The project's own entries.
    requirements: BTreeMap<String, Wanted>,
    /// The lock's libraries, by name.
    rows: BTreeMap<&'a str, usize>,
}

/// The libraries that one of the project's tables reaches.
#[derive(Default)]
struct Reach {
    seen: BTreeSet<usize>,
    unread: BTreeSet<usize>,
}

/// LIB-9, LIB-10: incremental reachability by lock row for an expanding
/// collection of manifests. A row can be reached through both tables.
pub struct Frontier<'g, 'a> {
    graph: &'g LockGraph<'a>,
    ordinary: Reach,
    tests: Reach,
    test: bool,
    new: BTreeSet<usize>,
    checked_ordinary: bool,
    checked_all: bool,
}

impl Frontier<'_, '_> {
    /// Newly requested indices in lock order, for cached-first scheduling.
    pub fn take_new(&mut self) -> Vec<usize> {
        std::mem::take(&mut self.new)
            .into_iter()
            .filter(|index| self.test || self.ordinary.unread.contains(index))
            .collect()
    }

    /// Expand just the manifests added since the previous step.
    pub fn advance(
        &mut self,
        manifests: &BTreeMap<String, Manifest>,
        loaded: &[usize],
    ) -> Result<(), OutOfStep> {
        for (reach, ordinary) in [(&mut self.ordinary, true), (&mut self.tests, false)] {
            let next = loaded
                .iter()
                .copied()
                .filter(|index| reach.unread.remove(index))
                .collect::<Vec<_>>();
            for index in &next {
                reach.seen.remove(index);
            }
            self.graph
                .expand(reach, next, manifests, ordinary, &mut self.new)?;
        }
        self.check()
    }

    /// When ordinary reach is complete the test marks are decidable.
    /// Only after both tables are complete can all orphans be ruled out.
    fn check(&mut self) -> Result<(), OutOfStep> {
        let whole = self.ordinary.unread.is_empty();
        let all = whole && self.tests.unread.is_empty();
        if (whole && !self.checked_ordinary) || (all && !self.checked_all) {
            for (index, row) in self.graph.lock.libraries.iter().enumerate() {
                if self.ordinary.seen.contains(&index) {
                    continue;
                }
                if self.tests.seen.contains(&index) {
                    if !row.test {
                        return Err(OutOfStep::Library {
                            name: row.name.clone(),
                        });
                    }
                } else if all || !row.test {
                    return Err(OutOfStep::Orphan {
                        name: row.name.clone(),
                    });
                }
            }
            self.checked_ordinary = whole;
            self.checked_all = all;
        }
        Ok(())
    }
}

impl<'a> LockGraph<'a> {
    /// Checks what [`check_in_step`] can with no library's manifest: the
    /// lock's `[project]` tables, and a row for each entry in them.
    pub fn new(lock: &'a Lock, project: &'a Manifest) -> Result<Self, OutOfStep> {
        for (table, held, now) in [
            ("dependencies", &lock.dependencies, &project.dependencies),
            (
                "test-dependencies",
                &lock.test_dependencies,
                &project.test_dependencies,
            ),
        ] {
            if let Some(name) = differing_entry(held, now) {
                return Err(OutOfStep::Entry { table, name });
            }
        }
        // A lock built in memory can bypass the reader, which refuses this.
        let mut rows = BTreeMap::new();
        for (index, row) in lock.libraries.iter().enumerate() {
            if rows.insert(row.name.as_str(), index).is_some() {
                return Err(OutOfStep::Library {
                    name: row.name.clone(),
                });
            }
        }
        let requirements = project.requirements();
        for (name, wanted) in &requirements {
            let Some(&index) = rows.get(name.as_str()) else {
                return Err(OutOfStep::NoLibrary { name: name.clone() });
            };
            let row = &lock.libraries[index];
            // One that only `[test-dependencies]` name may still be reached
            // through an ordinary library; `unread` sees that.
            let marked = row.test && !wanted.test_only;
            if marked || !resolves_to(name, &wanted.requirement, &row.source) {
                return Err(OutOfStep::Library { name: name.clone() });
            }
        }
        Ok(LockGraph {
            #[cfg(test)]
            expansions: std::cell::Cell::new(0),
            lock,
            project,
            requirements,
            rows,
        })
    }

    /// Checks the rest of what [`check_in_step`] does, and gives the libraries
    /// whose manifests it still needs: those that the project reaches through
    /// the `manifests` given, in the lock's order. With `test` false, those
    /// that only `[test-dependencies]` reach are left out.
    ///
    /// A caller reads these and asks again until there are none. So it reads,
    /// and fetches, only what a manifest it has checked names, and a row that
    /// no manifest accounts for is refused unread.
    pub fn unread(
        &self,
        manifests: &BTreeMap<String, Manifest>,
        test: bool,
    ) -> Result<Vec<&'a Library>, OutOfStep> {
        Ok(self
            .frontier(manifests, test)?
            .take_new()
            .into_iter()
            .map(|index| &self.lock.libraries[index])
            .collect())
    }

    /// Check live path entries once and seed both dependency tables (LIB-10).
    pub fn frontier(
        &self,
        manifests: &BTreeMap<String, Manifest>,
        test: bool,
    ) -> Result<Frontier<'_, 'a>, OutOfStep> {
        for library in &self.lock.libraries {
            let Source::Path { dependencies, .. } = &library.source else {
                continue;
            };
            let Some(manifest) = manifests.get(&library.name) else {
                return Err(OutOfStep::PathManifestMissing {
                    name: library.name.clone(),
                });
            };
            if *dependencies != manifest.dependencies {
                return Err(OutOfStep::PathDependencies {
                    name: library.name.clone(),
                });
            }
        }
        let mut frontier = Frontier {
            graph: self,
            ordinary: Reach::default(),
            tests: Reach::default(),
            test,
            new: BTreeSet::new(),
            checked_ordinary: false,
            checked_all: false,
        };
        for (entries, reach, ordinary) in [
            (&self.project.dependencies, &mut frontier.ordinary, true),
            (&self.project.test_dependencies, &mut frontier.tests, false),
        ] {
            // The constructor checked every direct requirement.
            let next = entries
                .keys()
                .map(|name| self.rows[name.as_str()])
                .collect();
            self.expand(reach, next, manifests, ordinary, &mut frontier.new)?;
        }
        frontier.check()?;
        Ok(frontier)
    }

    /// Check every incoming requirement but expand a row only once per table.
    fn expand(
        &self,
        reach: &mut Reach,
        mut next: Vec<usize>,
        manifests: &BTreeMap<String, Manifest>,
        ordinary: bool,
        new: &mut BTreeSet<usize>,
    ) -> Result<(), OutOfStep> {
        while let Some(index) = next.pop() {
            if !reach.seen.insert(index) {
                continue;
            }
            let row = &self.lock.libraries[index];
            let name = &row.name;
            if ordinary && row.test {
                return Err(OutOfStep::Library { name: name.clone() });
            }
            let Some(manifest) = manifests.get(name) else {
                reach.unread.insert(index);
                new.insert(index);
                continue;
            };
            #[cfg(test)]
            self.expansions.set(self.expansions.get() + 1);
            for (dependency, entry) in &manifest.dependencies {
                if self.project.is_library(dependency) {
                    return Err(OutOfStep::OwnLibrary {
                        library: name.clone(),
                        name: dependency.clone(),
                    });
                }
                let Some(&target) = self.rows.get(dependency.as_str()) else {
                    return Err(OutOfStep::NoLibrary {
                        name: dependency.clone(),
                    });
                };
                let locked = &self.lock.libraries[target];
                let decided = self
                    .requirements
                    .get(dependency)
                    .is_some_and(Wanted::decides);
                let entry = match &row.source {
                    Source::Path { path, .. } => entry.rebased(path),
                    _ => entry.clone(),
                };
                if !decided && !self.serves(dependency, &entry, &locked.source) {
                    return Err(OutOfStep::Library {
                        name: dependency.clone(),
                    });
                }
                next.push(target);
            }
        }
        Ok(())
    }

    /// Whether the locked `source` serves a library's `entry` for `name`. The
    /// lock spells a directory as one of the entries does.
    fn serves(&self, name: &str, entry: &Requirement, source: &Source) -> bool {
        let locked = match source {
            Source::Release { release, git, .. } => Requirement::Release {
                git: Some(git.clone()),
                release: *release,
            },
            Source::Rev { rev, git, .. } => Requirement::Rev {
                git: git.clone(),
                rev: rev.clone(),
            },
            Source::Path { path, .. } => Requirement::Path { path: path.clone() },
        };
        locked.release() >= entry.release() && locked.agrees(entry, name, self.project.directory())
    }
}

/// Whether the locked `source` is what the project's entry for `name` gives.
/// A later release may be locked than the entry names (LIB-3: the greatest
/// named wins), but at the entry's address. The project's own `rev` decides
/// the library, so it is locked as that `rev`, and as no release (LIB-9).
fn resolves_to(name: &str, wanted: &Requirement, source: &Source) -> bool {
    match (wanted, source) {
        (
            Requirement::Release { release, .. },
            Source::Release {
                release: locked,
                git,
                ..
            },
        ) => locked >= release && wanted.address(name) == Some(git.as_str()),
        (
            Requirement::Rev { rev, git },
            Source::Rev {
                rev: locked,
                git: at,
                ..
            },
        ) => rev == locked && git == at,
        (Requirement::Path { path }, Source::Path { path: locked, .. }) => path == locked,
        _ => false,
    }
}

/// The first name, in name order, whose entry is not the same in both.
fn differing_entry(held: &Entries, now: &Entries) -> Option<String> {
    held.keys()
        .chain(now.keys())
        .filter(|name| held.get(*name) != now.get(*name))
        .min()
        .cloned()
}
