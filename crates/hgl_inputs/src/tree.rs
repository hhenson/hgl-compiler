//! The library tree each source root and source file comes from.
//!
//! The CLI selects the roots from the project's manifest and those of its
//! libraries (LIB-10 to LIB-12) and says which manifest each came from.
//! Source discovery carries that to each file, so a target driver can find
//! what a library keeps beside its manifest for one of its modules, and
//! knows whether the tree is the user's own. The lookup is by file: a
//! project that is no library has modules of any name but its libraries'
//! (LIB-16). The tree also has the names its manifest declares, to which the
//! `use` lines of its files are held (LIB-12).

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hgl_source::FileId;

/// Whose tree it is, which decides what a command may do in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TreeKind {
    /// The project the command runs in.
    Project,
    /// The same project, for a root its manifest names under `tests`, which
    /// only `hgl test` reads (LIB-12).
    Tests,
    /// A library the project takes from a local directory (LIB-10).
    Path,
    /// A library's tree in the cache, which is never changed (LIB-11).
    Fetched,
}

/// A directory that holds an `hgl.toml` and the sources it names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tree {
    /// The manifest's directory.
    pub directory: PathBuf,
    /// The manifest's file, which a report about one of its roots names.
    pub manifest: PathBuf,
    /// The library's name, where the manifest says it is one.
    pub library: Option<String>,
    /// The release a fetched library was asked for by, or its `rev` (LIB-9).
    pub release: Option<String>,
    /// Whose tree it is.
    pub kind: TreeKind,
    /// For the project, the names of the libraries this command reads with
    /// it, one with no source file among them (LIB-16). Empty for a library.
    pub uses: BTreeSet<String>,
    /// The names in the manifest's own `[dependencies]` (LIB-12).
    pub names: BTreeSet<String>,
    /// For the project, the names in its `[test-dependencies]`, which only
    /// its files under `tests` may use (LIB-12). Empty for a library.
    pub test_names: BTreeSet<String>,
    /// For a library, the line that names its source in the project's
    /// manifest (LIB-7). Empty for the project.
    pub entry: String,
}

/// LIB-14: what a project that does not name `std` is told.
pub const MISSING_STD: &str = "`std` is missing from `hgl.toml`. Run `hgl add std`";

impl Tree {
    /// Whether a file of this tree may be of `module`, a dotted path (LIB-16).
    /// `Err` says why not.
    pub(crate) fn owns(&self, module: &str) -> Result<(), String> {
        // `split` gives the whole path where it has no dot.
        let first = module.split('.').next().unwrap_or(module);
        let library = match self.kind {
            TreeKind::Project | TreeKind::Tests if self.uses.contains(first) => {
                return Err(format!(
                    "module `{module}` is in the names of the library `{first}`, to which a \
                     project cannot add"
                ));
            }
            // The tests of a library are not given to who uses it.
            TreeKind::Tests => None,
            TreeKind::Project | TreeKind::Path | TreeKind::Fetched => self.library.as_deref(),
        };
        match library {
            Some(library) if library != first => Err(format!(
                "module `{module}` is not `{library}` and does not begin with `{library}.`, as \
                 each module of the library `{library}` does"
            )),
            _ => Ok(()),
        }
    }

    /// The name of the library this tree is; `None` for the project's own,
    /// which no manifest of the build names.
    pub(crate) fn as_library(&self) -> Option<&str> {
        match self.kind {
            TreeKind::Project | TreeKind::Tests => None,
            TreeKind::Path | TreeKind::Fetched => self.library.as_deref(),
        }
    }

    /// Whether both trees are of one manifest: the project's `source` and its
    /// `tests` are.
    fn same_owner(&self, other: &Tree) -> bool {
        self.directory == other.directory
    }

    /// LIB-12: whether a file of this tree may name a module of `other` in a
    /// `use`: one of its own manifest, or of a library the manifest names.
    /// `tests` says whether the file is under the project's `tests`.
    pub(crate) fn may_use(&self, other: &Tree, tests: bool) -> bool {
        self.same_owner(other)
            || other.as_library().is_some_and(|library| {
                self.names.contains(library) || (tests && self.test_names.contains(library))
            })
    }

    /// Why a file of this tree may not `use` the `module` of `other`, and the
    /// notes that say what to do. `all` are the trees of the program.
    pub(crate) fn refusal<'a>(
        &self,
        module: &str,
        other: &Tree,
        all: impl Iterator<Item = &'a Tree>,
    ) -> (String, Vec<String>) {
        let manifest = self.manifest.display();
        let Some(library) = other.as_library() else {
            let message = format!(
                "module `{module}` is the project's, and {manifest} is a library's: a library \
                 uses only its own modules and those of the libraries its manifest names"
            );
            return (message, Vec::new());
        };
        let for_tests = self.test_names.contains(library);
        let named = if for_tests {
            "names in `[test-dependencies]` only: a file under `source` cannot use it"
        } else {
            "does not name"
        };
        let project = self.as_library().is_none();
        let which = if project {
            "which the project's "
        } else {
            "which "
        };
        let message =
            format!("module `{module}` is of the library `{library}`, {which}{manifest} {named}");
        let mut notes = Vec::new();
        // A set, as a tree is given once for each of its files.
        let through: BTreeSet<String> = all
            .filter(|tree| !self.same_owner(tree))
            .filter(|tree| tree.names.contains(library) || tree.test_names.contains(library))
            .map(|tree| match tree.as_library() {
                Some(name) => format!("the library `{name}`"),
                None => "the project".to_string(),
            })
            .collect();
        if !through.is_empty() {
            let through: Vec<String> = through.into_iter().collect();
            notes.push(format!(
                "the build has `{library}` through {}",
                through.join(" and ")
            ));
        }
        if self.kind == TreeKind::Fetched {
            // LIB-11: its tree is never changed, so its user cannot repair it.
            notes.push(format!(
                "a fetched library is not edited: a release of `{}` has to name `{library}`",
                self.library.as_deref().unwrap_or_default()
            ));
            return (message, notes);
        }
        // A `path` starts at the manifest that has it (LIB-7), and the entry
        // is the project's.
        let entry = if other.kind == TreeKind::Path && !project {
            format!("a `path` to {}", other.directory.display())
        } else {
            format!("`{}`", other.entry)
        };
        if library != "std" || for_tests {
            notes.push(format!(
                "name it in `[dependencies]` in {manifest}: {entry}"
            ));
            return (message, notes);
        }
        // The report has LIB-14's advice for the project, once for them all.
        if !project {
            notes.push(format!(
                "`std` is missing from `[dependencies]` in {manifest}. Run `hgl add std` in that \
                 directory"
            ));
        }
        // `hgl add std` writes a release at std's own address, the one bare
        // form. That and another source do not agree (LIB-9).
        if !other.entry.starts_with("std = \"") {
            notes.push(format!(
                "the build has `std` from a source that `hgl add std` does not write. To use that \
                 one, name it in `[dependencies]` in {manifest} by hand: {entry}"
            ));
        }
        (message, notes)
    }
}

/// A source root, or a source file found under one, and its tree. `Arc`
/// shares one [`Tree`] among all of its paths, also across threads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePath {
    /// The root or file, as it was written or reached.
    pub path: PathBuf,
    /// Its tree. A root given on the command line has none (LIB-12).
    pub tree: Option<Arc<Tree>>,
    /// Whether a root the project names under `tests` is this or reaches it.
    /// One under `source` may reach it too, and then its tree is that one's:
    /// it is production source that may use the test libraries (LIB-12).
    pub tests: bool,
}

impl SourcePath {
    /// A root given on the command line, for which no manifest is read
    /// (LIB-12).
    pub fn given(path: PathBuf) -> Self {
        Self {
            path,
            tree: None,
            tests: false,
        }
    }

    /// LIB-6: a root a manifest names is a directory within the manifest's
    /// own. The manifest's reader checks the spelling; this resolves the
    /// links in both paths. A root given on the command line has no manifest
    /// to keep to (LIB-12).
    pub(crate) fn check_root(&self) -> Result<(), String> {
        let Some(tree) = &self.tree else {
            return Ok(());
        };
        let key = if tree.kind == TreeKind::Tests {
            "tests"
        } else {
            "source"
        };
        let path = self.path.display();
        let at = format!("{}: `{key}`", tree.manifest.display());
        let failed = |error: io::Error| format!("{at}: cannot resolve `{path}`: {error}");
        let directory = tree.directory.canonicalize().map_err(failed)?;
        let target = self.path.canonicalize().map_err(failed)?;
        if !target.starts_with(directory) {
            return Err(format!("{at}: `{path}` leaves the manifest's directory"));
        }
        if !target.metadata().map_err(failed)?.is_dir() {
            return Err(format!("{at}: `{path}` is not a directory"));
        }
        Ok(())
    }
}

/// The tree of each source file of a program, by its [`FileId`].
#[derive(Clone, Debug, Default)]
pub struct SourceTrees {
    /// Share the original paths and trees with a build that outlives parsing.
    files: Arc<[SourcePath]>,
}

impl SourceTrees {
    /// The trees of `files`, which are in discovery order.
    pub(crate) fn of(files: &[SourcePath]) -> Self {
        Self {
            files: files.into(),
        }
    }

    /// Discovered inputs in file order, before display names lose non-UTF-8 bytes.
    pub fn paths(&self) -> &[SourcePath] {
        &self.files
    }

    /// The tree `file` was found in: none for a file under a root given
    /// on the command line, or for one the compiler supplied (UNIT-11).
    pub fn tree(&self, file: FileId) -> Option<&Tree> {
        if file.supplied_index().is_some() {
            return None;
        }
        self.files.get(file.index())?.tree.as_deref()
    }

    /// Whether `file` is under the project's `tests` ([`SourcePath::tests`]).
    pub(crate) fn in_tests(&self, file: FileId) -> bool {
        file.supplied_index().is_none()
            && self.files.get(file.index()).is_some_and(|file| file.tests)
    }

    /// The tree of each input in order, where it has one.
    pub fn by_file(&self) -> impl Iterator<Item = Option<&Tree>> {
        self.files.iter().map(|file| file.tree.as_deref())
    }

    /// The tree of each file that has one, a tree once for each of its files.
    pub fn all(&self) -> impl Iterator<Item = &Tree> {
        self.by_file().flatten()
    }
}

/// How closely `tree` holds the file at `canonical`: the depth of its
/// directory, or 0 where the file is not under it or there is no tree.
/// A library's directory may be inside a project's source root, and its
/// file, reached through both, is the library's.
pub(crate) fn closeness(tree: Option<&Tree>, canonical: &Path) -> usize {
    tree.and_then(|tree| tree.directory.canonicalize().ok())
        .map_or(0, |directory| depth_over(&directory, canonical))
}

/// The depth of `directory` where it holds `canonical`, and 0 where it does
/// not. Both are canonical paths.
pub(crate) fn depth_over(directory: &Path, canonical: &Path) -> usize {
    if canonical.starts_with(directory) {
        directory.components().count()
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use hgl_parser::Limits;
    use tempfile::tempdir;

    use super::*;
    use crate::source::{ProgramSources, parse_program, parse_sources};

    fn tree(directory: &Path, library: Option<&str>, kind: TreeKind) -> Arc<Tree> {
        Arc::new(Tree {
            directory: directory.to_path_buf(),
            manifest: directory.join("hgl.toml"),
            library: library.map(str::to_string),
            release: None,
            kind,
            uses: BTreeSet::new(),
            names: BTreeSet::new(),
            test_names: BTreeSet::new(),
            entry: library.map_or(String::new(), |name| {
                format!("{name} = {{ path = \"../{name}\" }}")
            }),
        })
    }

    fn root(path: PathBuf, tree: &Arc<Tree>) -> SourcePath {
        SourcePath {
            path,
            tree: Some(Arc::clone(tree)),
            tests: tree.kind == TreeKind::Tests,
        }
    }

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// LIB-10 to LIB-12: a parsed file has its root's tree, whatever its
    /// module is called; a given root's file and core's have none.
    #[test]
    fn a_parsed_file_is_asked_for_its_tree() {
        let dir = tempdir().unwrap();
        let dir = dir.path();
        write(dir.join("app/src/a.hgl"), "module any.name\n");
        write(dir.join("std/hgl/b.hgl"), "module std.b\n");
        write(dir.join("given.hgl"), "module given\n");
        let project = tree(&dir.join("app"), None, TreeKind::Project);
        let library = tree(&dir.join("std"), Some("std"), TreeKind::Fetched);
        let roots = [
            root(dir.join("app/src"), &project),
            root(dir.join("std/hgl"), &library),
            SourcePath::given(dir.join("given.hgl")),
        ];
        let Ok(inputs) = ProgramSources::read(&roots) else {
            panic!("the sources are readable");
        };
        // RUN-2 reads one file's text again: the trees stay with the files.
        let name = inputs.files[0].0.clone();
        for replaced in [None, Some((name.as_str(), "module other\n"))] {
            let Ok(parsed) = parse_sources(&inputs, Limits::DEFAULT, replaced, false) else {
                panic!("the sources are read");
            };
            let trees: Vec<_> = parsed
                .files
                .iter()
                .map(|file| parsed.trees.tree(file.file))
                .collect();
            assert_eq!(trees[..3], [Some(&*project), Some(&*library), None]);
            assert_eq!(trees.len(), 3 + parsed.supplied);
            assert!(parsed.supplied > 0 && trees[3..].iter().all(Option::is_none));
        }
    }

    /// LIB-16: a library's name is compared as a whole name of the path. A
    /// project adds nothing to a library it uses, in its tests neither, and
    /// is held to its own name where it is a library.
    #[test]
    fn a_module_belongs_to_the_library_it_begins_with() {
        let at = Path::new("t");
        for (library, kind, module, owned) in [
            (Some("pricing"), TreeKind::Fetched, "pricing", true),
            (Some("pricing"), TreeKind::Fetched, "pricing.curve", true),
            (Some("pricing"), TreeKind::Fetched, "pricingx.curve", false),
            (Some("pricing"), TreeKind::Path, "std.curve", false),
            (Some("pricing"), TreeKind::Path, "curve.pricing", false),
            (None, TreeKind::Project, "pricingx.curve", true),
            (None, TreeKind::Project, "pricing.extra", false),
            (None, TreeKind::Tests, "pricing", false),
            (Some("mine"), TreeKind::Project, "mine.a", true),
            (Some("mine"), TreeKind::Project, "app", false),
            (Some("mine"), TreeKind::Tests, "cases", true),
            (Some("mine"), TreeKind::Tests, "std.cases", false),
        ] {
            let mut tree = Arc::unwrap_or_clone(tree(at, library, kind));
            if matches!(kind, TreeKind::Project | TreeKind::Tests) {
                tree.uses = ["pricing", "std"].map(str::to_string).into();
            }
            let result = tree.owns(module);
            assert_eq!(result.is_ok(), owned, "{library:?} {kind:?} {module}");
        }
    }

    /// LIB-12, LIB-16: the report is at the module's path, and a root given
    /// on the command line has none.
    #[test]
    fn a_module_outside_its_library_is_reported_at_its_path() {
        let dir = tempdir().unwrap();
        let dir = dir.path();
        write(dir.join("lib/a.hgl"), "module pricing.curve\n");
        write(dir.join("lib/b.hgl"), "module pricingx.curve\n");
        let library = tree(dir, Some("pricing"), TreeKind::Path);
        for (root, wanted) in [
            (root(dir.join("lib"), &library), 1),
            (SourcePath::given(dir.join("lib")), 0),
        ] {
            let Ok(parsed) = parse_program(&[root], Limits::DEFAULT, false) else {
                panic!("the sources are read");
            };
            let found = parsed.diagnostics.as_slice();
            assert_eq!(found.len(), wanted, "{found:?}");
            for diagnostic in found {
                assert_eq!(diagnostic.code.as_str(), crate::source::MODULE_OWNER);
                let file = parsed.sources.file(diagnostic.primary.file);
                assert_eq!(file.slice(diagnostic.primary.span), "pricingx.curve");
            }
        }
    }

    /// LIB-12: a file uses its own manifest's modules and those of the
    /// libraries it names. Only the project's tests have its test names, and
    /// no library has a module of the project.
    #[test]
    fn a_tree_uses_what_its_own_manifest_names() {
        let set = |names: &[&str]| -> BTreeSet<String> {
            names.iter().map(ToString::to_string).collect()
        };
        let make = |at: &str, library: Option<&str>, kind, names: &[&str], test_names: &[&str]| {
            let mut tree = Arc::unwrap_or_clone(tree(Path::new(at), library, kind));
            tree.names = set(names);
            tree.test_names = set(test_names);
            tree
        };
        let source = make("p", None, TreeKind::Project, &["a"], &["b"]);
        let tests = make("p", None, TreeKind::Tests, &["a"], &["b"]);
        let a = make("a", Some("a"), TreeKind::Path, &["c"], &[]);
        let b = make("b", Some("b"), TreeKind::Fetched, &[], &[]);
        let c = make("c", Some("c"), TreeKind::Path, &[], &[]);
        for (from, to, taken) in [
            (&source, &source, true),
            (&source, &tests, true),
            (&tests, &source, true),
            (&source, &a, true),
            (&tests, &a, true),
            (&source, &b, false),
            (&tests, &b, true),
            (&source, &c, false),
            (&tests, &c, false),
            (&a, &a, true),
            (&a, &c, true),
            (&a, &b, false),
            (&b, &c, false),
            (&a, &source, false),
            (&a, &tests, false),
        ] {
            let in_tests = from.kind == TreeKind::Tests;
            assert_eq!(from.may_use(to, in_tests), taken, "{from:?} {to:?}");
        }
        // A file under both `source` and `tests` has the source's tree.
        assert!(source.may_use(&b, true) && !source.may_use(&c, true));

        let all = || [&source, &tests, &a, &b, &c].into_iter();
        let (message, notes) = source.refusal("c.m", &c, all());
        assert!(message.ends_with("hgl.toml does not name"), "{message}");
        assert_eq!(notes[0], "the build has `c` through the library `a`");
        assert_eq!(
            notes[1],
            format!(
                "name it in `[dependencies]` in {}: `c = {{ path = \"../c\" }}`",
                source.manifest.display()
            )
        );
        let (_, notes) = a.refusal("b", &b, all());
        assert!(notes[1].ends_with("`b = { path = \"../b\" }`"), "{notes:?}");
        let (_, notes) = c.refusal("a", &a, all());
        assert!(notes[1].ends_with("a `path` to a"), "{notes:?}");
        // LIB-14: `hgl add std` writes a release, and no other source.
        let mut std = make("std", Some("std"), TreeKind::Path, &[], &[]);
        let (_, notes) = source.refusal("std", &std, all());
        assert!(
            notes.len() == 1 && notes[0].ends_with("`std = { path = \"../std\" }`"),
            "{notes:?}"
        );
        let (_, notes) = a.refusal("std", &std, all());
        assert!(notes[0].contains("Run `hgl add std` in that"), "{notes:?}");
        std.kind = TreeKind::Fetched;
        std.entry = "std = \"2026.12.1\"".to_string();
        assert!(source.refusal("std", &std, all()).1.is_empty());
        let (message, _) = source.refusal("b", &b, all());
        assert!(message.contains("`[test-dependencies]` only"), "{message}");
        let (_, notes) = b.refusal("a", &a, all());
        assert_eq!(notes[0], "the build has `a` through the project");
        assert!(notes[1].contains("a release of `b`"), "{notes:?}");
        let (message, notes) = a.refusal("app", &source, all());
        assert!(message.contains("is the project's"), "{message}");
        assert!(notes.is_empty(), "{notes:?}");
    }

    /// LIB-12: a file that a `source` and a `tests` root reach is under
    /// `tests` in either order, and is still the source's. A library's file
    /// beside it stays the library's.
    #[test]
    fn a_file_under_source_and_tests_is_known_as_both() {
        let dir = tempdir().unwrap();
        let dir = dir.path();
        write(dir.join("a.hgl"), "module a\n");
        write(dir.join("cases/t.hgl"), "module t\n");
        write(dir.join("cases/p/p.hgl"), "module p\n");
        let source = root(dir.to_path_buf(), &tree(dir, None, TreeKind::Project));
        let tests = root(dir.join("cases"), &tree(dir, None, TreeKind::Tests));
        let library = root(
            dir.join("cases/p"),
            &tree(&dir.join("cases/p"), Some("p"), TreeKind::Path),
        );
        for roots in [
            [source.clone(), tests.clone(), library.clone()],
            [source.clone(), library.clone(), tests.clone()],
        ] {
            let Ok(found) = crate::source::discover_sources(&roots, |_, _, _| {}) else {
                panic!("the roots hold sources");
            };
            assert_eq!(found.len(), 3);
            for file in found {
                let (kind, in_tests) = match file.path.file_name().unwrap().to_str().unwrap() {
                    "a.hgl" => (TreeKind::Project, false),
                    "t.hgl" => (TreeKind::Project, true),
                    _ => (TreeKind::Path, true),
                };
                assert_eq!((file.tree.unwrap().kind, file.tests), (kind, in_tests));
            }
        }
    }

    /// A path library inside the project's source root owns its files in
    /// either order of the roots, and only those.
    #[test]
    fn a_file_two_roots_reach_has_the_nearest_tree() {
        let dir = tempdir().unwrap();
        let dir = dir.path();
        write(dir.join("a.hgl"), "module a\n");
        write(dir.join("local/lib/p.hgl"), "module p\n");
        let project = root(dir.to_path_buf(), &tree(dir, None, TreeKind::Project));
        let library = root(
            dir.join("local/lib"),
            &tree(&dir.join("local"), Some("p"), TreeKind::Path),
        );
        for roots in [
            [project.clone(), library.clone()],
            [library.clone(), project.clone()],
        ] {
            let Ok(parsed) = parse_program(&roots, Limits::DEFAULT, false) else {
                panic!("the sources are read");
            };
            assert_eq!(parsed.files.len(), 2 + parsed.supplied);
            for file in &parsed.files[..2] {
                let wanted = if parsed.sources.file(file.file).name().ends_with("p.hgl") {
                    &library
                } else {
                    &project
                };
                assert_eq!(parsed.trees.tree(file.file), wanted.tree.as_deref());
            }
        }
    }
}
