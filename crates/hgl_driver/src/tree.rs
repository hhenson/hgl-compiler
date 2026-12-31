//! The library tree each source root and source file comes from.
//!
//! The CLI selects the roots from the project's manifest and those of its
//! libraries (LIB-10 to LIB-12) and says which manifest each came from.
//! Source discovery carries that to each file, so a target driver can find
//! what a library keeps beside its manifest for one of its modules, and
//! knows whether the tree is the user's own. The lookup is by file: a
//! project that is no library has modules of any name but its libraries'
//! (LIB-16).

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
}

impl Tree {
    /// Whether a file of this tree may be of `module`, a dotted path, in a
    /// program that uses `libraries` (LIB-16). `Err` says why not.
    pub(crate) fn owns(&self, module: &str, libraries: &BTreeSet<&str>) -> Result<(), String> {
        // `split` gives the whole path where it has no dot.
        let first = module.split('.').next().unwrap_or(module);
        let library = match self.kind {
            TreeKind::Project | TreeKind::Tests if libraries.contains(first) => {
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
}

/// A source root, or a source file found under one, and its tree. `Arc`
/// shares one [`Tree`] among all of its paths, also across threads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourcePath {
    /// The root or file, as it was written or reached.
    pub path: PathBuf,
    /// Its tree. A root given on the command line has none (LIB-12).
    pub tree: Option<Arc<Tree>>,
}

impl SourcePath {
    /// A root given on the command line, for which no manifest is read
    /// (LIB-12).
    pub fn given(path: PathBuf) -> Self {
        Self { path, tree: None }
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

    /// The tree of each input in order, where it has one.
    pub fn by_file(&self) -> impl Iterator<Item = Option<&Tree>> {
        self.files.iter().map(|file| file.tree.as_deref())
    }

    /// The names of the libraries the project uses, by their files.
    pub(crate) fn libraries(&self) -> BTreeSet<&str> {
        self.all()
            .filter(|tree| matches!(tree.kind, TreeKind::Path | TreeKind::Fetched))
            .filter_map(|tree| tree.library.as_deref())
            .collect()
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
        .filter(|directory| canonical.starts_with(directory))
        .map_or(0, |directory| directory.components().count())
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
        })
    }

    fn root(path: PathBuf, tree: &Arc<Tree>) -> SourcePath {
        SourcePath {
            path,
            tree: Some(Arc::clone(tree)),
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
        let libraries = BTreeSet::from(["pricing", "std"]);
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
            let result = tree(at, library, kind).owns(module, &libraries);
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
