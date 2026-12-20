//! The manifest `hgl.toml` (LIB-2, LIB-6, LIB-7).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Component, Path, PathBuf};

use toml::Value;

use crate::error::{Error, Reader, Warning};
use crate::release::Release;

/// The manifest's file name (LIB-2).
pub const MANIFEST_FILE: &str = "hgl.toml";
/// The lock's file name, beside the manifest (LIB-10).
pub const LOCK_FILE: &str = "hgl.lock";
/// The address of std's repository, which an entry for `std` may leave out
/// (LIB-14). It is the address in the page's example lock.
pub const STD_ADDRESS: &str = "https://github.com/hhenson/hgl_std";

/// The one library that is found by name (LIB-4).
const STD: &str = "std";

/// A table of entries, by library name: ordered, so two tables are equal
/// whatever order their entries were written in.
pub type Entries = BTreeMap<String, Requirement>;

/// One entry of `[dependencies]` or `[test-dependencies]`, in one of the four
/// forms of LIB-7.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Requirement {
    /// `NAME = "RELEASE"`, or `{ git = "ADDRESS", release = "RELEASE" }`.
    /// `git` is `None` only for `std`, which has a built-in address.
    Release {
        /// The address to fetch from.
        git: Option<String>,
        /// The release wanted: a minimum (LIB-3).
        release: Release,
    },
    /// `{ git = "ADDRESS", rev = "COMMIT" }`: one whole commit id.
    Rev {
        /// The address to fetch from.
        git: Option<String>,
        /// The commit.
        rev: String,
    },
    /// `{ path = "DIRECTORY" }`: a tree on this machine, as written. The
    /// directory of the manifest that holds it is its base (LIB-7); see
    /// [`Requirement::in_directory`].
    Path {
        /// The path as written.
        path: PathBuf,
    },
}

impl Requirement {
    /// The address this entry fetches from, with std's built-in address
    /// filled in. `None` for a `path`.
    pub fn address(&self, name: &str) -> Option<&str> {
        match self {
            Requirement::Release { git, .. } | Requirement::Rev { git, .. } => {
                git.as_deref().or((name == STD).then_some(STD_ADDRESS))
            }
            Requirement::Path { .. } => None,
        }
    }

    /// This entry with a relative `path` taken from `directory`, the
    /// directory of the manifest that holds it (LIB-7).
    pub fn in_directory(&self, directory: &Path) -> Requirement {
        match self {
            Requirement::Path { path } => Requirement::Path {
                path: directory.join(path),
            },
            other => other.clone(),
        }
    }
}

/// The `[library]` table (LIB-6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryTable {
    /// The name others list the library under (LIB-16 owns its form).
    pub name: String,
    /// The earliest compiler release that can use the library (FND-12).
    pub compiler: Option<Release>,
}

/// A manifest read from `hgl.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    /// The file it was read from.
    pub file: PathBuf,
    /// `source`: the source roots, relative to the manifest. There is no
    /// default, so a command that needs them and finds `None` refuses.
    pub source: Option<Vec<PathBuf>>,
    /// `tests`: the test roots, relative to the manifest.
    pub tests: Option<Vec<PathBuf>>,
    /// `[library]`, present in a library's manifest.
    pub library: Option<LibraryTable>,
    /// `[dependencies]`.
    pub dependencies: Entries,
    /// `[test-dependencies]`.
    pub test_dependencies: Entries,
}

/// A manifest and the warnings found reading it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parsed {
    /// The manifest.
    pub manifest: Manifest,
    /// Each key that is not known (LIB-6), in file order.
    pub warnings: Vec<Warning>,
}

impl Manifest {
    /// Reads the manifest `text`, which came from `file` (LIB-6, LIB-7).
    pub fn parse(file: &Path, text: &str) -> Result<Parsed, Error> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| {
            let line = e
                .span()
                .map(|s| text[..s.start].matches('\n').count() + 1)
                .map(|n| format!(" at line {n}"))
                .unwrap_or_default();
            Error::new(
                file,
                None,
                format!("is not valid TOML{line}: {}", e.message()),
            )
        })?;
        let mut reader = Reader::new(file);
        let mut manifest = Manifest {
            file: file.to_path_buf(),
            source: None,
            tests: None,
            library: None,
            dependencies: Entries::new(),
            test_dependencies: Entries::new(),
        };
        for (key, value) in &table {
            match key.as_str() {
                "source" => manifest.source = Some(directories(&reader, key, value)?),
                "tests" => manifest.tests = Some(directories(&reader, key, value)?),
                "library" => manifest.library = Some(library_table(&mut reader, value)?),
                "dependencies" => manifest.dependencies = entries(&mut reader, key, value)?,
                "test-dependencies" => {
                    manifest.test_dependencies = entries(&mut reader, key, value)?;
                }
                _ => reader.unknown(key.clone()),
            }
        }
        manifest.check_tables_agree()?;
        Ok(Parsed {
            manifest,
            warnings: reader.warnings,
        })
    }

    /// Reads the manifest at `file`.
    pub fn read(file: &Path) -> Result<Parsed, Error> {
        let text = fs::read_to_string(file)
            .map_err(|e| Error::new(file, None, format!("cannot be read: {e}")))?;
        Manifest::parse(file, &text)
    }

    /// The directory that holds the manifest: the base of its relative paths.
    pub fn directory(&self) -> &Path {
        match self.file.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir,
            _ => Path::new("."),
        }
    }

    /// Whether the library asks for a later compiler than `compiler`
    /// (FND-12). With no `compiler` key, or no `[library]`, it is used as
    /// given, so this is `false`.
    pub fn needs_later_compiler(&self, compiler: &Release) -> bool {
        self.library
            .as_ref()
            .and_then(|library| library.compiler)
            .is_some_and(|wanted| wanted > *compiler)
    }

    /// LIB-9: where both tables name one library, the entries are the same,
    /// or two releases at one address (the greater is used). Any other pair
    /// is refused, naming both keys.
    fn check_tables_agree(&self) -> Result<(), Error> {
        for (name, ordinary) in &self.dependencies {
            let Some(test) = self.test_dependencies.get(name) else {
                continue;
            };
            let same_address = ordinary.address(name) == test.address(name);
            let agree = match (ordinary, test) {
                (Requirement::Release { .. }, Requirement::Release { .. }) => same_address,
                (Requirement::Rev { rev: a, .. }, Requirement::Rev { rev: b, .. }) => {
                    a == b && same_address
                }
                (Requirement::Path { path: a }, Requirement::Path { path: b }) => a == b,
                _ => false,
            };
            if !agree {
                return Err(Error::new(
                    &self.file,
                    Some(&format!("dependencies.{name}")),
                    format!(
                        "and `test-dependencies.{name}` name `{name}` differently: the same \
                         entry, or two releases at one address, is needed"
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// The first `hgl.toml` from `start` upward: in `start` itself, then in each
/// parent directory (LIB-12). `None` where there is none.
pub fn find_manifest(start: &Path) -> Option<PathBuf> {
    start
        .ancestors()
        .map(|dir| dir.join(MANIFEST_FILE))
        .find(|candidate| candidate.is_file())
}

/// `source` or `tests`: a list of directories inside the manifest's own
/// directory (LIB-6).
fn directories(reader: &Reader, key: &str, value: &Value) -> Result<Vec<PathBuf>, Error> {
    let not_list = || reader.refuse(key, "must be a list of strings");
    let Value::Array(items) = value else {
        return Err(not_list());
    };
    let mut roots = Vec::new();
    for item in items {
        let Value::String(text) = item else {
            return Err(not_list());
        };
        let path = PathBuf::from(text);
        if !stays_inside(&path) {
            return Err(reader.refuse(
                key,
                format!(
                    "`{text}` is absolute or leaves the manifest's directory; \
                     name a shared tree as a `path` library"
                ),
            ));
        }
        roots.push(path);
    }
    Ok(roots)
}

/// Whether a relative path stays inside the directory it is taken from.
fn stays_inside(path: &Path) -> bool {
    let mut depth = 0usize;
    for part in path.components() {
        match part {
            Component::Normal(_) => depth += 1,
            Component::CurDir => {}
            Component::ParentDir => {
                let Some(up) = depth.checked_sub(1) else {
                    return false;
                };
                depth = up;
            }
            Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    true
}

/// The `[library]` table.
fn library_table(reader: &mut Reader, value: &Value) -> Result<LibraryTable, Error> {
    let Value::Table(table) = value else {
        return Err(reader.refuse("library", "must be a table"));
    };
    let mut name = None;
    let mut compiler = None;
    for (key, value) in table {
        let full = format!("library.{key}");
        match (key.as_str(), value) {
            ("name", Value::String(text)) if !text.is_empty() => name = Some(text.clone()),
            ("name", _) => return Err(reader.refuse(&full, "must be a non-empty string")),
            ("compiler", Value::String(text)) => {
                compiler = Some(Release::parse(text).map_err(|m| reader.refuse(&full, m))?);
            }
            ("compiler", _) => return Err(reader.refuse(&full, "must be a release string")),
            _ => reader.unknown(full),
        }
    }
    let name = name.ok_or_else(|| reader.refuse("library.name", "is missing"))?;
    Ok(LibraryTable { name, compiler })
}

/// One table of entries: `[dependencies]`, `[test-dependencies]`, or a
/// table of the lock. `table` is its dotted key, used to name the keys in it.
pub(crate) fn entries(reader: &mut Reader, table: &str, value: &Value) -> Result<Entries, Error> {
    let Value::Table(items) = value else {
        return Err(reader.refuse(table, "must be a table of entries"));
    };
    let mut found = Entries::new();
    for (name, value) in items {
        let key = format!("{table}.{name}");
        found.insert(name.clone(), entry(reader, &key, name, value)?);
    }
    Ok(found)
}

/// One entry, in one of the four forms (LIB-7). `key` is its dotted key.
pub(crate) fn entry(
    reader: &mut Reader,
    key: &str,
    name: &str,
    value: &Value,
) -> Result<Requirement, Error> {
    let fields = match value {
        Value::String(text) => {
            let release = Release::parse(text).map_err(|m| reader.refuse(key, m))?;
            if name != STD {
                return Err(no_address(reader, key));
            }
            return Ok(Requirement::Release { git: None, release });
        }
        Value::Table(fields) => fields,
        _ => {
            return Err(reader.refuse(
                key,
                "must be a release string or a table with `git`, `release`, `rev` or `path`",
            ));
        }
    };
    let mut git = None;
    let mut release = None;
    let mut rev = None;
    let mut path = None;
    for (field, value) in fields {
        let full = format!("{key}.{field}");
        let slot = match field.as_str() {
            "git" => &mut git,
            "release" => &mut release,
            "rev" => &mut rev,
            "path" => &mut path,
            _ => {
                reader.unknown(full);
                continue;
            }
        };
        match value {
            Value::String(text) if !text.is_empty() => *slot = Some(text.clone()),
            _ => return Err(reader.refuse(&full, "must be a non-empty string")),
        }
    }
    if release.is_some() && rev.is_some() {
        return Err(reader.refuse(key, "has both `release` and `rev`; give one"));
    }
    if let Some(path) = path {
        let others: Vec<&str> = [
            ("git", git.is_some()),
            ("release", release.is_some()),
            ("rev", rev.is_some()),
        ]
        .into_iter()
        .filter_map(|(field, present)| present.then_some(field))
        .collect();
        if !others.is_empty() {
            return Err(reader.refuse(
                key,
                format!(
                    "has `path` with `{}`; a `path` entry has no other key",
                    others.join("`, `")
                ),
            ));
        }
        return Ok(Requirement::Path {
            path: PathBuf::from(path),
        });
    }
    if git.is_none() && name != STD {
        return Err(no_address(reader, key));
    }
    if let Some(address) = &git
        && address.starts_with('-')
    {
        return Err(reader.refuse(
            &format!("{key}.git"),
            "must not begin with `-`: it would be read as an option",
        ));
    }
    match (release, rev) {
        (Some(text), None) => {
            let release =
                Release::parse(&text).map_err(|m| reader.refuse(&format!("{key}.release"), m))?;
            Ok(Requirement::Release { git, release })
        }
        (None, Some(rev)) => {
            if !is_commit_id(&rev) {
                return Err(reader.refuse(
                    &format!("{key}.rev"),
                    "must be a whole commit id, 40 or 64 hexadecimal digits",
                ));
            }
            Ok(Requirement::Rev { git, rev })
        }
        _ => Err(reader.refuse(key, "needs `release` or `rev` beside `git`")),
    }
}

/// The refusal of an entry that has no address and is not `std` (LIB-4).
fn no_address(reader: &Reader, key: &str) -> Error {
    reader.refuse(
        key,
        "has no address: give `git` or `path`; only `std` is found by name",
    )
}

/// Whether `text` is a whole commit id (a SHA-1 or a SHA-256 in lower case).
fn is_commit_id(text: &str) -> bool {
    matches!(text.len(), 40 | 64) && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
