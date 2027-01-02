//! The manifest `hgl.toml` (LIB-2, LIB-6, LIB-7).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::{Component, Path, PathBuf};

use hgl_lexer::is_identifier;
use toml::Value;

use crate::error::{Error, Reader, Warning};
use crate::lock::toml_key;
use crate::release::Release;

/// The manifest's file name (LIB-2).
pub const MANIFEST_FILE: &str = "hgl.toml";
/// The lock's file name, beside the manifest (LIB-10).
pub const LOCK_FILE: &str = "hgl.lock";
/// The address of std's repository, which an entry for `std` may leave out
/// (LIB-14). It is the address in the page's example lock.
pub const STD_ADDRESS: &str = "https://github.com/hhenson/hgl_std";

/// The widths `[format]` and `hgl format --width` may give, in columns.
pub const WIDTHS: RangeInclusive<i64> = 40..=400;

/// The one library that is found by name (LIB-4).
pub(crate) const STD: &str = "std";

/// A table of entries, by library name: ordered, so two tables are equal
/// whatever order their entries were written in.
pub type Entries = BTreeMap<String, Requirement>;

/// One entry of `[dependencies]` or `[test-dependencies]`, in one of the four
/// forms of LIB-7.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Requirement {
    /// `NAME = "RELEASE"`, or `{ git = "ADDRESS", release = "RELEASE" }`.
    /// `git` is `None` only in the bare form, which only `std` may take: it
    /// has a built-in address (LIB-14).
    Release {
        /// The address to fetch from.
        git: Option<String>,
        /// The release wanted: a minimum (LIB-3).
        release: Release,
    },
    /// `{ git = "ADDRESS", rev = "COMMIT" }`: one whole commit id, held in
    /// lower case so two of them compare as commits.
    Rev {
        /// The address to fetch from.
        git: String,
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
            Requirement::Release { git, .. } => {
                git.as_deref().or((name == STD).then_some(STD_ADDRESS))
            }
            Requirement::Rev { git, .. } => Some(git),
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

    /// The release named, for an entry that names one.
    pub(crate) fn release(&self) -> Option<Release> {
        match self {
            Requirement::Release { release, .. } => Some(*release),
            _ => None,
        }
    }

    /// Whether one library's tree can serve both entries for `name` (LIB-3,
    /// LIB-9): two releases at one address, of which the greater is used, one
    /// commit, or one directory. Relative directories are taken from
    /// `project`, the project's directory.
    pub(crate) fn agrees(&self, other: &Requirement, name: &str, project: &Path) -> bool {
        let same_address = || match (self.address(name), other.address(name)) {
            (Some(a), Some(b)) => {
                a == b
                    || (!is_remote(a)
                        && !is_remote(b)
                        && same_directory(&project.join(a), &project.join(b)))
            }
            _ => false,
        };
        match (self, other) {
            (Requirement::Release { .. }, Requirement::Release { .. }) => same_address(),
            (Requirement::Rev { rev: a, .. }, Requirement::Rev { rev: b, .. }) => {
                a == b && same_address()
            }
            (Requirement::Path { path: a }, Requirement::Path { path: b }) => {
                same_directory(&project.join(a), &project.join(b))
            }
            _ => false,
        }
    }

    /// This entry of the `path` library at `library`, as the project's own
    /// manifest would write it: a relative directory starts at the manifest
    /// that names it (LIB-7), and the lock's start at the project (LIB-10).
    pub(crate) fn rebased(&self, library: &Path) -> Requirement {
        let moved = |text: &str| {
            let base = library.to_string_lossy();
            if Path::new(text).has_root() || base.is_empty() {
                return text.to_owned();
            }
            // `/` on every system, so a lock is the same text on each.
            let moved = format!("{}/{text}", base.trim_end_matches('/'));
            // It is still a directory: the lock's reader takes a `-` in front
            // for an option, and `a:b/c` for a host.
            if moved.starts_with('-') || is_remote(&moved) {
                format!("./{moved}")
            } else {
                moved
            }
        };
        let mut entry = self.clone();
        match &mut entry {
            Requirement::Path { path } => *path = moved(&path.to_string_lossy()).into(),
            Requirement::Release { git: Some(git), .. } | Requirement::Rev { git, .. }
                if !is_remote(git) =>
            {
                *git = moved(git);
            }
            _ => {}
        }
        entry
    }

    /// Whether the entry means another tree in another checkout: a `path`, or
    /// an address that is a relative directory.
    pub(crate) fn is_local(&self) -> bool {
        match self {
            Requirement::Path { .. } => true,
            Requirement::Release { git: Some(git), .. } | Requirement::Rev { git, .. } => {
                !is_remote(git) && !Path::new(git).has_root()
            }
            Requirement::Release { git: None, .. } => false,
        }
    }
}

/// Whether `address` is an `https` or `ssh` address, a URL or git's
/// `host:path` form, rather than a directory (LIB-7). On Windows a colon
/// after one letter is a drive, so `C:\libs\x` is a directory there; on
/// other systems `g:team/pricing` is the host `g`, as git reads it. A colon
/// after a slash, `://` too, is in a directory's name: `./libs://a`.
pub fn is_remote(address: &str) -> bool {
    match address.split_once(':') {
        Some((host, _)) if cfg!(windows) && host.len() == 1 => false,
        Some((host, _)) => !host.is_empty() && !host.contains(['/', '\\']),
        None => false,
    }
}

/// Whether two paths are one directory, whatever links or `..` each goes
/// through. Paths that cannot be resolved are compared as written.
fn same_directory(a: &Path, b: &Path) -> bool {
    a == b || matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b)
}

/// The `[library]` table (LIB-6).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryTable {
    /// The name others list the library under: one identifier, as its
    /// modules begin with it (LIB-16).
    pub name: String,
    /// The earliest compiler release that can use the library (FND-12).
    pub compiler: Option<Release>,
}

/// The `[format]` table: what the project sets of its layout.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FormatTable {
    /// `width`: the columns a line may take, one of [`WIDTHS`]. `None` where
    /// it is not set; the formatter has the default.
    pub width: Option<u16>,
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
    /// `[format]`, empty where it is left out.
    pub format: FormatTable,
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
    /// Each key that is not known (LIB-6), in key order: the TOML table is
    /// sorted, so a key later in the file may be named first.
    pub warnings: Vec<Warning>,
}

impl Manifest {
    /// Reads the manifest `text`, which came from `file` (LIB-6, LIB-7), as
    /// that of a library the project uses. [`Manifest::parse_project`] is the
    /// reading of the project's own, which also checks its two tables.
    pub fn parse(file: &Path, text: &str) -> Result<Parsed, Error> {
        let table: toml::Table = text.parse().map_err(|e: toml::de::Error| {
            // `Display` keeps the line, the column and the source excerpt.
            Error::new(
                file,
                None,
                format!("is not valid TOML: {}", e.to_string().trim_end()),
            )
        })?;
        let mut reader = Reader::new(file);
        let mut manifest = Manifest {
            file: file.to_path_buf(),
            source: None,
            tests: None,
            library: None,
            format: FormatTable::default(),
            dependencies: Entries::new(),
            test_dependencies: Entries::new(),
        };
        for (key, value) in &table {
            match key.as_str() {
                "source" => manifest.source = Some(directories(&reader, key, value)?),
                "tests" => manifest.tests = Some(directories(&reader, key, value)?),
                "library" => manifest.library = Some(library_table(&mut reader, value)?),
                "format" => manifest.format = format_table(&mut reader, value)?,
                "dependencies" => manifest.dependencies = entries(&mut reader, key, value)?,
                "test-dependencies" => {
                    manifest.test_dependencies = entries(&mut reader, key, value)?;
                }
                _ => reader.unknown(toml_key(key).into_owned()),
            }
        }
        Ok(Parsed {
            manifest,
            warnings: reader.warnings,
        })
    }

    /// Reads the project's own manifest `text`: as [`Manifest::parse`], and
    /// its two tables must agree (LIB-9, see [`Manifest::check_project_tables`]).
    pub fn parse_project(file: &Path, text: &str) -> Result<Parsed, Error> {
        let parsed = Manifest::parse(file, text)?;
        parsed.manifest.check_project_tables()?;
        Ok(parsed)
    }

    /// Reads the manifest of a library at `file`.
    pub fn read(file: &Path) -> Result<Parsed, Error> {
        Manifest::parse(file, &read_text(file)?)
    }

    /// Reads the project's own manifest at `file`.
    pub fn read_project(file: &Path) -> Result<Parsed, Error> {
        Manifest::parse_project(file, &read_text(file)?)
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

    /// Whether this is the manifest of the library `name`.
    pub(crate) fn is_library(&self, name: &str) -> bool {
        self.library.as_ref().is_some_and(|own| own.name == name)
    }

    /// LIB-9, for the project's own manifest only: where both tables name one
    /// library, one tree can serve both entries: two releases at one address
    /// (the greater is used), one commit or one directory. Any other pair is refused, naming both keys. A
    /// library's `[test-dependencies]` are for its own tests and are not
    /// compared. [`resolve`](crate::resolve) calls this too.
    pub fn check_project_tables(&self) -> Result<(), Error> {
        for (name, ordinary) in &self.dependencies {
            let Some(test) = self.test_dependencies.get(name) else {
                continue;
            };
            if !ordinary.agrees(test, name, self.directory()) {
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

    /// The project's own entry that counts for the library `name`. Where both
    /// tables name it, [`Manifest::check_project_tables`] has made sure they
    /// agree, so the greater release is the one to use (LIB-3).
    pub fn requirement(&self, name: &str) -> Option<&Requirement> {
        self.counting(name).map(|(_, requirement)| requirement)
    }

    /// [`Manifest::requirement`] with the table that holds it.
    fn counting(&self, name: &str) -> Option<(&'static str, &Requirement)> {
        let ordinary = self.dependencies.get(name);
        let test = self.test_dependencies.get(name);
        match (ordinary, test) {
            (Some(a), Some(b)) if b.release() > a.release() => Some(("test-dependencies", b)),
            (Some(a), _) => Some(("dependencies", a)),
            (None, Some(b)) => Some(("test-dependencies", b)),
            (None, None) => None,
        }
    }

    /// The entry that counts for each library the two tables name, by name.
    pub(crate) fn requirements(&self) -> BTreeMap<String, Wanted> {
        let names: BTreeSet<&String> = self
            .dependencies
            .keys()
            .chain(self.test_dependencies.keys())
            .collect();
        let mut wanted = BTreeMap::new();
        for name in names {
            let Some((table, requirement)) = self.counting(name) else {
                continue;
            };
            wanted.insert(
                name.clone(),
                Wanted {
                    requirement: requirement.clone(),
                    table,
                    test_only: !self.dependencies.contains_key(name),
                },
            );
        }
        wanted
    }
}

/// The entry that counts for one library, and where it is.
pub(crate) struct Wanted {
    /// The entry.
    pub requirement: Requirement,
    /// The table it is in: `dependencies` or `test-dependencies`.
    pub table: &'static str,
    /// Only `[test-dependencies]` name the library.
    pub test_only: bool,
}

impl Wanted {
    /// Whether the project's entry decides the library whatever its libraries
    /// name (LIB-9): a `rev` or a `path` does, and a release is a minimum
    /// (LIB-3).
    pub(crate) fn decides(&self) -> bool {
        self.requirement.release().is_none()
    }
}

/// The text of `file`.
fn read_text(file: &Path) -> Result<String, Error> {
    fs::read_to_string(file).map_err(|e| Error::new(file, None, format!("cannot be read: {e}")))
}

/// The `hgl.toml` of `directory` itself (LIB-2): a file, or a link to one.
/// `None` where it has no entry of that name, or one that is something else,
/// such as a directory or a pipe. Nothing is opened, so a pipe that no one
/// writes to holds nobody up.
///
/// It fails where the entry cannot be inspected, including a symbolic link
/// whose target cannot be resolved.
pub fn manifest_in(directory: &Path) -> Result<Option<PathBuf>, io::Error> {
    let candidate = directory.join(MANIFEST_FILE);
    let failed = |error: io::Error| {
        io::Error::new(error.kind(), format!("{}: {error}", candidate.display()))
    };
    // LIB-12: a missing link target is a lookup failure. Only a missing
    // directory entry is no manifest.
    let metadata = match fs::symlink_metadata(&candidate) {
        Ok(entry) if entry.is_symlink() => fs::metadata(&candidate).map_err(failed)?,
        Ok(entry) => entry,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(failed(error)),
    };
    Ok(metadata.is_file().then_some(candidate))
}

/// The first `hgl.toml` from `start` upward: in `start` itself, then in each
/// parent directory (LIB-12). `None` where there is none.
///
/// `start` is resolved first, as the file system does: a relative one, `.`
/// among them, from the current directory, and a link or a `..` to the
/// directory it really is, so the parents searched are that directory's own.
/// It fails where `start` cannot be resolved or a candidate cannot be
/// inspected, including a symbolic link whose target cannot be resolved.
pub fn find_manifest(start: &Path) -> Result<Option<PathBuf>, io::Error> {
    find_manifest_from(start, &std::env::current_dir()?)
}

/// [`find_manifest`] with the current directory given.
pub(crate) fn find_manifest_from(
    start: &Path,
    current: &Path,
) -> Result<Option<PathBuf>, io::Error> {
    let dir = fs::canonicalize(current.join(start))?;
    for parent in dir.ancestors() {
        if let Some(found) = manifest_in(parent)? {
            return Ok(Some(found));
        }
    }
    Ok(None)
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
        let full = format!("library.{}", toml_key(key));
        match (key.as_str(), value) {
            ("name", Value::String(text)) if is_identifier(text) => name = Some(text.clone()),
            ("name", Value::String(text)) if !text.is_empty() => {
                return Err(reader.refuse(
                    &full,
                    format!(
                        "is `{text}`, which is not one name of a module path: ASCII letters, \
                         digits and `_`, not beginning with a digit, and no reserved word"
                    ),
                ));
            }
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

/// The `[format]` table.
fn format_table(reader: &mut Reader, value: &Value) -> Result<FormatTable, Error> {
    let Value::Table(table) = value else {
        return Err(reader.refuse("format", "must be a table"));
    };
    let mut format = FormatTable::default();
    for (key, value) in table {
        let full = format!("format.{}", toml_key(key));
        if key != "width" {
            reader.unknown(full);
            continue;
        }
        let width = value.as_integer().filter(|width| WIDTHS.contains(width));
        // Each of `WIDTHS` fits, so only a wrong value gives `None`.
        format.width = width.and_then(|width| u16::try_from(width).ok());
        if format.width.is_none() {
            let (least, most) = (WIDTHS.start(), WIDTHS.end());
            return Err(reader.refuse(
                &full,
                format!("must be a whole number from {least} to {most}"),
            ));
        }
    }
    Ok(format)
}

/// One table of entries: `[dependencies]`, `[test-dependencies]`, or a
/// table of the lock. `table` is its dotted key, used to name the keys in it.
pub(crate) fn entries(reader: &mut Reader, table: &str, value: &Value) -> Result<Entries, Error> {
    let Value::Table(items) = value else {
        return Err(reader.refuse(table, "must be a table of entries"));
    };
    let mut found = Entries::new();
    for (name, value) in items {
        let key = format!("{table}.{}", toml_key(name));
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
        let full = format!("{key}.{}", toml_key(field));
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
    // Only the bare release string leaves out `git`.
    let Some(git) = git else {
        return Err(no_address(reader, key));
    };
    check_address(reader, &format!("{key}.git"), &git)?;
    match (release, rev) {
        (Some(text), None) => {
            let release =
                Release::parse(&text).map_err(|m| reader.refuse(&format!("{key}.release"), m))?;
            Ok(Requirement::Release {
                git: Some(git),
                release,
            })
        }
        (None, Some(rev)) => Ok(Requirement::Rev {
            git,
            rev: check_commit(reader, &format!("{key}.rev"), &rev)?,
        }),
        _ => Err(reader.refuse(key, "needs `release` or `rev` beside `git`")),
    }
}

/// The refusal of an entry that has no address and is not `std` (LIB-4).
fn no_address(reader: &Reader, key: &str) -> Error {
    reader.refuse(
        key,
        "has no address: give `git` or `path`; only `std = \"RELEASE\"` is found by name",
    )
}

/// Refuses an address that is empty or begins with `-`: it would be read as
/// an option (LIB-7).
pub(crate) fn check_address(reader: &Reader, key: &str, address: &str) -> Result<(), Error> {
    if address.is_empty() {
        return Err(reader.refuse(key, "must not be empty"));
    }
    if address.starts_with('-') {
        return Err(reader.refuse(
            key,
            "must not begin with `-`: it would be read as an option",
        ));
    }
    Ok(())
}

/// A whole commit id (40 or 64 hexadecimal digits, either case) in lower
/// case, or the refusal (LIB-7).
pub(crate) fn check_commit(reader: &Reader, key: &str, text: &str) -> Result<String, Error> {
    if matches!(text.len(), 40 | 64) && text.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(text.to_ascii_lowercase())
    } else {
        Err(reader.refuse(
            key,
            "must be a whole commit id, 40 or 64 hexadecimal digits",
        ))
    }
}
