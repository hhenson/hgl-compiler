//! Selects program roots before source discovery (LIB-12). The CLI reads the
//! local manifests and a lock, and never resolves releases here. A tree the
//! lock holds that is not in the cache is fetched at its commit (LIB-11).

use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::builder::{PathBufValueParser, TypedValueParser};
use clap::{Args, CommandFactory};
use hgl_driver::EXIT_FAILED;
use hgl_driver::target::PrepareArgs;
use hgl_driver::tree::{MISSING_STD, SourcePath, Tree, TreeKind};
use hgl_fetch::{Cache, Event, Missing};
use hgl_manifest::{
    MANIFEST_FILE, Manifest, Requirement, Source, compiler_release, find_manifest, manifest_in,
};

use crate::{Cli, Command};

/// The root options shared by commands that can read a project (LIB-12).
#[derive(Args)]
pub(super) struct ProjectArgs {
    /// Source roots. A directory is searched recursively for .hgl files.
    /// A file is taken as it is. With none, find hgl.toml here or above.
    #[arg(value_name = "ROOT", value_parser = given_root())]
    pub(super) roots: Vec<SourcePath>,

    /// Use libraries that require a later compiler release (LIB-13).
    #[arg(long)]
    ignore_library_compiler: bool,

    /// Fetch nothing: stop where a library the lock holds is not in the
    /// cache (LIB-11).
    #[arg(long)]
    offline: bool,

    /// The directory of the project's manifest, where the roots came from
    /// one. It is no option: `resolve` sets it.
    #[arg(skip)]
    directory: Option<PathBuf>,
}

impl ProjectArgs {
    /// The project a target prepares, once `resolve` has found it.
    pub(super) fn prepared(&self) -> Option<PrepareArgs> {
        Some(PrepareArgs {
            directory: self.directory.clone()?,
            manifest: MANIFEST_FILE,
            cache: Cache::from_environment()
                .ok()
                .map(|cache| cache.root().to_path_buf()),
        })
    }
}

/// Reads a root of the command line: a path with no tree (LIB-12).
pub(super) fn given_root() -> impl TypedValueParser<Value = SourcePath> {
    PathBufValueParser::new().map(SourcePath::given)
}

/// LIB-12: explicit roots bypass discovery even beside an invalid manifest.
/// `quiet` leaves out the lines of the trees that are fetched.
pub(super) fn resolve(command: &mut Command, quiet: bool) -> Result<(), ExitCode> {
    let (name, args) = match command {
        Command::Check(args) => ("check", &mut args.project),
        Command::Doc(args) => ("doc", &mut args.project),
        Command::Test(args) => ("test", &mut args.project),
        Command::Emit(args) => ("emit", &mut args.project),
        Command::Prepare(args) => ("prepare", &mut args.project),
        Command::Build(args) => ("build", &mut args.project),
        Command::Run(args) => ("run", &mut args.project),
        _ => return Ok(()),
    };
    let prepare = name == "prepare";
    if !args.roots.is_empty() {
        if prepare {
            return Err(failure(
                "a source root given has no hgl.toml to write beside. Run `hgl prepare` with \
                 none, in the project whose native functions it is to prepare",
            ));
        }
        return Ok(());
    }
    let Some(file) = find_manifest(Path::new(".")).map_err(failure)? else {
        // Let clap produce the original usage error, including the options
        // actually given on this invocation.
        // `prepare` has no roots to be given.
        let required = Cli::command().mut_subcommand(name, |cmd| {
            cmd.mut_arg("roots", |arg| arg.required(!prepare))
        });
        if let Err(error) = required.try_get_matches() {
            let _ = error.print();
        }
        return Err(failure(
            "no hgl.toml was found here or in any parent directory",
        ));
    };
    let hgl_manifest::Parsed {
        manifest: project,
        warnings,
    } = Manifest::read_project(&file).map_err(failure)?;
    if prepare && in_cache(project.directory()) {
        return Err(failure(format!(
            "{}: a fetched library's tree is never changed (LIB-11)",
            project.directory().display()
        )));
    }
    let mut warnings: Vec<String> = warnings.iter().map(ToString::to_string).collect();
    let missing = if args.offline {
        Missing::Refuse
    } else {
        Missing::Fetch
    };
    args.roots = roots(
        &project,
        name == "test",
        args.ignore_library_compiler,
        missing,
        Cache::from_environment,
        &mut warnings,
        &mut |event| {
            if let Event::Library(line) = event
                && !quiet
            {
                // Standard output is the command's own.
                eprintln!("hgl: {line}");
            }
        },
    )
    .map_err(failure)?;
    // LIB-6: report unknown keys even if a selected directory fails to resolve.
    for warning in warnings {
        eprintln!("hgl: {warning}");
    }
    // Source discovery resolves the roots, after the lock, cache and compiler
    // checks above (LIB-10 to LIB-13). A build does so under its workspace's
    // lock, so that a root that fails withdraws the previous build.
    args.directory = Some(project.directory().to_path_buf());
    if !project.dependencies.contains_key("std") && !project.test_dependencies.contains_key("std") {
        hgl_driver::report::install_hint(missing_std);
    }
    Ok(())
}

/// Whether `path` is in the cache, where each library's tree is as it was
/// fetched (LIB-11). Links are followed.
pub(super) fn in_cache(path: &Path) -> bool {
    cache_directory()
        .zip(path.canonicalize().ok())
        .is_some_and(|(cache, path)| path.starts_with(cache))
}

/// The directory that holds the trees of all fetched libraries (LIB-11), with
/// its links resolved. `None` where nothing has made it yet.
pub(super) fn cache_directory() -> Option<PathBuf> {
    let cache = Cache::from_environment().ok()?;
    cache.root().canonicalize().ok()
}

/// Whether `directory`, which has its links resolved, is the root `NAME/COMMIT`
/// of a fetched tree in the cache (LIB-11). The cache holds an inventory for
/// it, which a damaged tree no longer matches. Any other directory below the
/// cache, including a nested directory inside a fetched checkout, is an
/// ordinary `path` library whose manifest can name local dependencies (LIB-7).
fn is_fetched_root(directory: &Path) -> bool {
    let Some(root) = cache_directory() else {
        return false;
    };
    let Ok(relative) = directory.strip_prefix(&root) else {
        return false;
    };
    let mut below = relative.iter();
    let (Some(name), Some(commit), None) = (below.next(), below.next(), below.next()) else {
        return false;
    };
    let (Some(name), Some(commit)) = (name.to_str(), commit.to_str()) else {
        return false;
    };
    Cache::check_name(name).is_ok() && Cache::new(root).placed(name, commit)
}

/// The directories of the project's `path` libraries, those for its tests and
/// those that only a library names included (LIB-7, LIB-10). Links are
/// resolved. No lock is asked for. A directory that is not there is left out.
/// One with no manifest names no other, and nor does the root of a fetched
/// tree, unless the project is in that tree too. Any other fault of either is
/// refused, as the libraries it may name are not known.
pub(super) fn path_libraries(project: &Manifest) -> Result<BTreeSet<PathBuf>, String> {
    // `chain` goes over both tables. A library's own test table is not read:
    // it is for that library's tests only.
    let tables = project.dependencies.iter();
    let mut next = local(
        project.directory(),
        tables.chain(&project.test_dependencies),
    );
    // LIB-9: a `rev` or a `path` of the project decides its library, and what
    // a library names for that one does not count.
    let decided = |name: &str| {
        project
            .requirement(name)
            .is_some_and(|own| !matches!(own, Requirement::Release { .. }))
    };
    let own = project.directory().canonicalize();
    let own = own.map_err(|error| format!("{}: {error}", project.directory().display()))?;
    let mut found = BTreeSet::new();
    while let Some(written) = next.pop() {
        let directory = match written.canonicalize() {
            Ok(directory) => directory,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("{}: {error}", written.display())),
        };
        // `insert` is false for one that was found before, as in a cycle.
        if !found.insert(directory.clone()) {
            continue;
        }
        // A fetched library's root names no directory (LIB-7), so its manifest
        // leads to no other library. The tests of a project may name one in its
        // tree. A nested directory inside a fetched checkout used by `path` is
        // an ordinary library and may name local directories.
        if is_fetched_root(&directory) && !own.starts_with(&directory) {
            continue;
        }
        let Some(file) = manifest_in(&directory).map_err(|error| error.to_string())? else {
            continue;
        };
        let library = Manifest::read(&file)
            .map_err(|error| error.to_string())?
            .manifest;
        let named = library.dependencies.iter();
        next.extend(local(&directory, named.filter(|(name, _)| !decided(name))));
    }
    Ok(found)
}

/// The directories that the `path` entries of the manifest in `base` name.
fn local<'a>(
    base: &Path,
    entries: impl Iterator<Item = (&'a String, &'a Requirement)>,
) -> Vec<PathBuf> {
    entries
        .filter_map(|(_, entry)| match entry {
            Requirement::Path { path } => Some(base.join(path)),
            Requirement::Release { .. } | Requirement::Rev { .. } => None,
        })
        .collect()
}

pub(super) fn failure(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("hgl: {message}");
    ExitCode::from(EXIT_FAILED)
}

/// The project's own roots, without its libraries: `source`, and with `test`
/// its `tests`. `uses` names the libraries that are read with it.
pub(super) fn own_roots(
    project: &Manifest,
    test: bool,
    uses: &BTreeSet<String>,
) -> Result<Vec<SourcePath>, String> {
    let roots = |kind, paths: &[PathBuf]| -> Vec<SourcePath> {
        let tree = Arc::new(tree(project, kind, None, uses.clone()));
        paths.iter().map(|path| root(&tree, path)).collect()
    };
    let mut own = roots(TreeKind::Project, source(project)?);
    if test && let Some(tests) = &project.tests {
        own.extend(roots(TreeKind::Tests, tests));
    }
    Ok(own)
}

/// LIB-12: include test roots and test-only libraries only for `hgl test`.
/// Each root has the tree of its manifest. `cache` is called only for a
/// library that is fetched, as a project without one needs no cache. `report`
/// is told of each tree that `missing` has fetched.
fn roots(
    project: &Manifest,
    test: bool,
    ignore_compiler: bool,
    missing: Missing,
    cache: impl FnOnce() -> Result<Cache, String>,
    warnings: &mut Vec<String>,
    report: &mut dyn FnMut(Event),
) -> Result<Vec<SourcePath>, String> {
    // Before anything is fetched: a project with no `source` has no roots.
    source(project)?;
    let locked = hgl_fetch::locked(project, test, missing, cache, report)?;
    warnings.extend(locked.warnings);
    let uses: BTreeSet<String> = locked
        .libraries
        .iter()
        .map(|held| held.library.name.clone())
        .collect();
    let mut roots = own_roots(project, test, &uses)?;
    let compiler = compiler_release();
    for held in locked.libraries {
        let name = &held.library.name;
        // Only `Missing::Allow` gives a library without its manifest.
        let Some(manifest) = held.manifest else {
            return Err(format!("library `{name}` has no manifest"));
        };
        // LIB-13, FND-12: the override skips only this comparison.
        if !ignore_compiler
            && manifest.needs_later_compiler(&compiler)
            && let Some(wanted) = manifest.library.as_ref().and_then(|table| table.compiler)
        {
            return Err(format!(
                "library `{name}` needs compiler {wanted}, and this compiler is {compiler}. \
                 Upgrade or pass --ignore-library-compiler to continue"
            ));
        }
        let (kind, release) = match &held.library.source {
            Source::Path { .. } => (TreeKind::Path, None),
            Source::Release { release, .. } => (TreeKind::Fetched, Some(release.to_string())),
            Source::Rev { rev, .. } => (TreeKind::Fetched, Some(rev.clone())),
        };
        let mut tree = tree(&manifest, kind, release, BTreeSet::new());
        tree.entry = held.library.entry();
        let tree = Arc::new(tree);
        roots.extend(source(&manifest)?.iter().map(|path| root(&tree, path)));
    }
    Ok(roots)
}

/// The source directories a manifest names, which it has to (LIB-6).
fn source(manifest: &Manifest) -> Result<&[PathBuf], String> {
    let source = manifest.source.as_deref();
    source.ok_or_else(|| format!("{}: missing `source`", manifest.file.display()))
}

/// The tree `manifest` heads, with the names of the libraries it `uses` where
/// it is the project's. A library's `[test-dependencies]` are for its own
/// tests, which no user of it reads.
fn tree(
    manifest: &Manifest,
    kind: TreeKind,
    release: Option<String>,
    uses: BTreeSet<String>,
) -> Tree {
    let test_names = match kind {
        TreeKind::Project | TreeKind::Tests => manifest.test_dependencies.keys().cloned().collect(),
        TreeKind::Path | TreeKind::Fetched => BTreeSet::new(),
    };
    Tree {
        directory: manifest.directory().to_path_buf(),
        manifest: manifest.file.clone(),
        library: manifest.library.as_ref().map(|table| table.name.clone()),
        release,
        kind,
        uses,
        names: manifest.dependencies.keys().cloned().collect(),
        test_names,
        entry: String::new(),
    }
}

/// The root a manifest writes as `path`, relative to its directory.
fn root(tree: &Arc<Tree>, path: &Path) -> SourcePath {
    SourcePath {
        path: tree.directory.join(path),
        tree: Some(Arc::clone(tree)),
        tests: tree.kind == TreeKind::Tests,
    }
}

/// LIB-14: UNIT-2 points at the module path of the failed import. Match
/// its first identifier only, so e.g. `stdout` never gets this advice. A
/// `use` refused for want of the project's entry points there too (LIB-12).
fn missing_std(
    sources: &hgl_source::SourceMap,
    diagnostic: &hgl_diagnostics::Diagnostic,
) -> Option<&'static str> {
    if diagnostic.code.as_str() != hgl_analyser::codes::IMPORT_UNKNOWN_MODULE
        && !diagnostic.project_lacks_entry
    {
        return None;
    }
    let at = diagnostic.primary;
    let path = sources.file(at.file).slice(at.span);
    let first = path
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next();
    (first == Some("std")).then_some(MISSING_STD)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use hgl_driver::source::discover_sources;
    use tempfile::tempdir;

    use super::*;

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    fn write(path: PathBuf, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// A project that is itself a library, with one path library, one
    /// fetched one, and one fetched for its tests only.
    fn project(dir: &Path) -> Manifest {
        let git = "https://example.org/x";
        let tables = format!(
            "[dependencies]\nlocal = {{ path = 'local' }}\n\
             far = {{ git = '{git}', rev = '{COMMIT}' }}\n\
             [test-dependencies]\nprobe = {{ git = '{git}', rev = '{COMMIT}' }}\n"
        );
        write(
            dir.join("hgl.toml"),
            &format!("source = ['src']\ntests = ['cases']\n[library]\nname = 'mine'\n{tables}"),
        );
        let locked = |name: &str, test: bool| {
            format!(
                "[[library]]\nname = '{name}'\ngit = '{git}'\nrev = '{COMMIT}'\n\
                 commit = '{COMMIT}'\ntest = {test}\n"
            )
        };
        write(
            dir.join("hgl.lock"),
            &format!(
                "{}[[library]]\nname = 'local'\npath = 'local'\n{}{}",
                tables
                    .replace("[dependencies]", "[project.dependencies]")
                    .replace("[test-dependencies]", "[project.test-dependencies]"),
                locked("far", false),
                locked("probe", true),
            ),
        );
        for (tree, name) in [
            (dir.join("local"), "local"),
            (dir.join("cache/far").join(COMMIT), "far"),
            (dir.join("cache/probe").join(COMMIT), "probe"),
        ] {
            write(
                tree.join("hgl.toml"),
                &format!("source = ['lib']\n[library]\nname = '{name}'\n"),
            );
            write(tree.join("lib/m.hgl"), &format!("module {name}\n"));
        }
        let cache = Cache::new(dir.join("cache"));
        for name in ["far", "probe"] {
            cache.index_fixture(name, COMMIT);
        }
        write(dir.join("src/m.hgl"), "module app\n");
        write(dir.join("cases/m.hgl"), "module cases\n");
        Manifest::read_project(&dir.join("hgl.toml"))
            .unwrap()
            .manifest
    }

    /// LIB-10 to LIB-12: each file has the tree and the kind of the
    /// manifest that named its root. `hgl test` adds the project's tests
    /// and the libraries for them, with theirs.
    #[test]
    fn each_file_has_the_tree_of_its_manifest() {
        let dir = tempdir().unwrap();
        let dir = dir.path();
        let project = project(dir);
        let cached = |name: &str| dir.join("cache").join(name).join(COMMIT);
        let mine = ("mine", dir.to_path_buf(), TreeKind::Project);
        let cases = ("mine", dir.to_path_buf(), TreeKind::Tests);
        let local = ("local", dir.join("local"), TreeKind::Path);
        let far = ("far", cached("far"), TreeKind::Fetched);
        let probe = ("probe", cached("probe"), TreeKind::Fetched);
        for (test, wanted) in [
            (false, vec![("src", &mine), ("lib", &far), ("lib", &local)]),
            (
                true,
                vec![
                    ("src", &mine),
                    ("cases", &cases),
                    ("lib", &far),
                    ("lib", &local),
                    ("lib", &probe),
                ],
            ),
        ] {
            let cache = || Ok(Cache::new(dir.join("cache")));
            let roots = roots(
                &project,
                test,
                false,
                Missing::Refuse,
                cache,
                &mut Vec::new(),
                &mut |_| {},
            )
            .unwrap();
            let Ok(mut found) = discover_sources(&roots, |_, _, _| {}) else {
                panic!("the roots hold sources");
            };
            let names: &[&str] = if test {
                &["far", "local", "probe"]
            } else {
                &["far", "local"]
            };
            let uses: BTreeSet<String> = names.iter().map(ToString::to_string).collect();
            let declared = |kind: TreeKind, names: &[&str]| -> BTreeSet<String> {
                match kind {
                    TreeKind::Project | TreeKind::Tests => {
                        names.iter().map(ToString::to_string).collect()
                    }
                    TreeKind::Path | TreeKind::Fetched => BTreeSet::new(),
                }
            };
            let mut wanted: Vec<_> = wanted
                .into_iter()
                .map(|(source, (name, directory, kind))| SourcePath {
                    path: directory.join(source).join("m.hgl"),
                    tree: Some(Arc::new(Tree {
                        directory: directory.clone(),
                        manifest: directory.join(MANIFEST_FILE),
                        library: Some(name.to_string()),
                        release: (*kind == TreeKind::Fetched).then(|| COMMIT.to_string()),
                        kind: *kind,
                        uses: match kind {
                            TreeKind::Project | TreeKind::Tests => uses.clone(),
                            TreeKind::Path | TreeKind::Fetched => BTreeSet::new(),
                        },
                        names: declared(*kind, &["far", "local"]),
                        test_names: declared(*kind, &["probe"]),
                        entry: match kind {
                            TreeKind::Project | TreeKind::Tests => String::new(),
                            TreeKind::Path => format!("{name} = {{ path = \"{name}\" }}"),
                            TreeKind::Fetched => format!(
                                "{name} = {{ git = \"https://example.org/x\", \
                                 rev = \"{COMMIT}\" }}"
                            ),
                        },
                    })),
                    tests: *kind == TreeKind::Tests,
                })
                .collect();
            // The lock orders the libraries.
            found.sort_by(|left, right| left.path.cmp(&right.path));
            wanted.sort_by(|left, right| left.path.cmp(&right.path));
            assert_eq!(found, wanted);
        }
    }

    /// LIB-12: a root given on the command line has no tree, even beside a
    /// manifest.
    #[test]
    fn a_given_root_has_no_tree() {
        let dir = tempdir().unwrap();
        project(dir.path());
        let source = dir.path().join("src");
        let mut cli = <Cli as clap::Parser>::try_parse_from([
            "hgl".as_ref(),
            "build".as_ref(),
            source.as_os_str(),
        ])
        .unwrap_or_else(|error| panic!("{error}"));
        assert!(resolve(&mut cli.command, false).is_ok());
        let Command::Build(arguments) = cli.command else {
            panic!("`build` was given");
        };
        assert_eq!(arguments.project.roots, [SourcePath::given(source)]);
    }
}
