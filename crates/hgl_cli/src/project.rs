//! Selects program roots before source discovery (LIB-12). The CLI reads
//! local manifests and a lock, and never resolves releases or fetches here.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use clap::builder::{PathBufValueParser, TypedValueParser};
use clap::{Args, CommandFactory};
use hgl_driver::EXIT_FAILED;
use hgl_driver::target::PrepareArgs;
use hgl_driver::tree::{SourcePath, Tree, TreeKind};
use hgl_fetch::Cache;
use hgl_manifest::{
    LOCK_FILE, Lock, MANIFEST_FILE, Manifest, Requirement, Source, Warning, check_in_step,
    compiler_release, find_manifest,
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
pub(super) fn resolve(command: &mut Command) -> Result<(), ExitCode> {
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
        mut warnings,
    } = Manifest::read_project(&file).map_err(failure)?;
    if prepare && in_cache(&project) {
        return Err(failure(format!(
            "{}: a fetched library's tree is never changed (LIB-11)",
            project.directory().display()
        )));
    }
    args.roots = roots(
        &project,
        name == "test",
        args.ignore_library_compiler,
        Cache::from_environment,
        &mut warnings,
    )
    .map_err(failure)?;
    // LIB-6: report unknown keys even if a selected directory fails to resolve.
    for warning in warnings {
        eprintln!("hgl: {warning}");
    }
    // Resolve directories only after lock, cache and compiler checks (LIB-10 to LIB-13).
    for root in &args.roots {
        check_manifest_root(root).map_err(failure)?;
    }
    args.directory = Some(project.directory().to_path_buf());
    if !project.dependencies.contains_key("std") && !project.test_dependencies.contains_key("std") {
        hgl_driver::report::install_hint(missing_std);
    }
    Ok(())
}

/// Whether `project` is a library's tree in the cache, entered by hand.
fn in_cache(project: &Manifest) -> bool {
    let canonical = |path: &Path| path.canonicalize().ok();
    let cache = Cache::from_environment().ok();
    cache
        .and_then(|cache| canonical(cache.root()))
        .zip(canonical(project.directory()))
        .is_some_and(|(cache, project)| project.starts_with(cache))
}

fn failure(message: impl std::fmt::Display) -> ExitCode {
    eprintln!("hgl: {message}");
    ExitCode::from(EXIT_FAILED)
}

/// LIB-12: include test roots and test-only libraries only for `hgl test`.
/// Each root has the tree of its manifest. `cache` is called only for a
/// library that is fetched, as a project without one needs no cache.
fn roots(
    project: &Manifest,
    test: bool,
    ignore_compiler: bool,
    cache: impl Fn() -> Result<Cache, String>,
    warnings: &mut Vec<Warning>,
) -> Result<Vec<SourcePath>, String> {
    let mine = tree(project, TreeKind::Project, None);
    let mut roots = source_roots(project, &mine)?;
    if test && let Some(tests) = &project.tests {
        let mine = tree(project, TreeKind::Tests, None);
        roots.extend(tests.iter().map(|path| root(&mine, path)));
    }
    let (lock, mut paths) = checked_lock(project, warnings)?;
    let Some(lock) = lock else { return Ok(roots) };

    let compiler = compiler_release();
    for library in lock.libraries {
        if library.test && !test {
            continue;
        }
        let name = &library.name;
        let release = match &library.source {
            Source::Path { .. } => None,
            Source::Release { release, .. } => Some(release.to_string()),
            Source::Rev { rev, .. } => Some(rev.clone()),
        };
        let (manifest, kind) = match library.source {
            // check_in_step verified the name and path against the project.
            Source::Path { .. } => (
                paths.remove(name).expect("checked path manifest"),
                TreeKind::Path,
            ),
            Source::Release { commit, .. } | Source::Rev { commit, .. } => {
                // LIB-11: use only the commit in the lock, even for a tag.
                Cache::check_name(name)?;
                let cache = cache()?;
                if !cache.has(name, &commit) {
                    return Err(fetch(format!(
                        "library `{name}` at {commit} is missing from the cache"
                    )));
                }
                let file = cache.tree(name, &commit).join(MANIFEST_FILE);
                let parsed = Manifest::read(&file).map_err(|error| error.to_string())?;
                warnings.extend(parsed.warnings);
                (parsed.manifest, TreeKind::Fetched)
            }
        };
        manifest
            .check_library_name(name)
            .map_err(|error| error.to_string())?;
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
        roots.extend(source_roots(&manifest, &tree(&manifest, kind, release))?);
    }
    Ok(roots)
}

/// LIB-10: preserve the path manifests we checked for later root selection.
fn checked_lock(
    project: &Manifest,
    warnings: &mut Vec<Warning>,
) -> Result<(Option<Lock>, BTreeMap<String, Manifest>), String> {
    let file = project.directory().join(LOCK_FILE);
    let lock = match fs::read_to_string(&file) {
        Ok(text) => {
            let (lock, found) = Lock::parse(&file, &text).map_err(|error| error.to_string())?;
            warnings.extend(found);
            Some(lock)
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(format!("{}: {error}", file.display())),
    };
    let mut paths = BTreeMap::new();
    if lock.is_some() {
        for (name, entry) in project
            .dependencies
            .iter()
            .chain(&project.test_dependencies)
        {
            if let Requirement::Path { path } = entry
                && !paths.contains_key(name)
            {
                let file = project.directory().join(path).join(MANIFEST_FILE);
                let parsed = Manifest::read(&file).map_err(|error| error.to_string())?;
                warnings.extend(parsed.warnings);
                paths.insert(name.clone(), parsed.manifest);
            }
        }
    }
    check_in_step(lock.as_ref(), project, &paths).map_err(fetch)?;
    Ok((lock, paths))
}

fn fetch(reason: impl std::fmt::Display) -> String {
    format!("{reason}. Please run `hgl fetch`")
}

/// LIB-6: every source directory is relative to its own manifest.
fn source_roots(manifest: &Manifest, tree: &Arc<Tree>) -> Result<Vec<SourcePath>, String> {
    let source = manifest
        .source
        .as_ref()
        .ok_or_else(|| format!("{}: missing `source`", manifest.file.display()))?;
    Ok(source.iter().map(|path| root(tree, path)).collect())
}

/// The tree `manifest` heads.
fn tree(manifest: &Manifest, kind: TreeKind, release: Option<String>) -> Arc<Tree> {
    Arc::new(Tree {
        directory: manifest.directory().to_path_buf(),
        library: manifest.library.as_ref().map(|table| table.name.clone()),
        release,
        kind,
    })
}

/// The root a manifest writes as `path`, relative to its directory.
fn root(tree: &Arc<Tree>, path: &Path) -> SourcePath {
    SourcePath {
        path: tree.directory.join(path),
        tree: Some(Arc::clone(tree)),
    }
}

/// LIB-6: the manifest reader checks the spelling. Resolve links in both
/// paths here, keeping the written root for discovery and diagnostics.
fn check_manifest_root(root: &SourcePath) -> Result<(), String> {
    let tree = root.tree.as_ref().expect("a manifest root has a tree");
    let key = if tree.kind == TreeKind::Tests {
        "tests"
    } else {
        "source"
    };
    let file = tree.directory.join(MANIFEST_FILE);
    let path = root.path.display();
    let at = format!("{}: `{key}`", file.display());
    let failed = |error: io::Error| format!("{at}: cannot resolve `{path}`: {error}");
    let directory = tree.directory.canonicalize().map_err(failed)?;
    let target = root.path.canonicalize().map_err(failed)?;
    if !target.starts_with(directory) {
        return Err(format!("{at}: `{path}` leaves the manifest's directory"));
    }
    if !target.metadata().map_err(failed)?.is_dir() {
        return Err(format!("{at}: `{path}` is not a directory"));
    }
    Ok(())
}

/// LIB-14: UNIT-2 points at the module path of the failed import. Match
/// its first identifier only, so e.g. `stdout` never gets this advice.
fn missing_std(
    sources: &hgl_source::SourceMap,
    diagnostic: &hgl_diagnostics::Diagnostic,
) -> Option<&'static str> {
    if diagnostic.code.as_str() != hgl_analyser::codes::IMPORT_UNKNOWN_MODULE {
        return None;
    }
    let at = diagnostic.primary;
    let path = sources.file(at.file).slice(at.span);
    let first = path
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next();
    (first == Some("std")).then_some("`std` is missing from `hgl.toml`. Run `hgl add std`")
}

#[cfg(test)]
mod tests {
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
            let roots = roots(&project, test, false, cache, &mut Vec::new()).unwrap();
            let Ok(mut found) = discover_sources(&roots, |_, _, _| {}) else {
                panic!("the roots hold sources");
            };
            let mut wanted: Vec<_> = wanted
                .into_iter()
                .map(|(source, (name, directory, kind))| SourcePath {
                    path: directory.join(source).join("m.hgl"),
                    tree: Some(Arc::new(Tree {
                        directory: directory.clone(),
                        library: Some(name.to_string()),
                        release: (*kind == TreeKind::Fetched).then(|| COMMIT.to_string()),
                        kind: *kind,
                    })),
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
        assert!(resolve(&mut cli.command).is_ok());
        let Command::Build(arguments) = cli.command else {
            panic!("`build` was given");
        };
        assert_eq!(arguments.project.roots, [SourcePath::given(source)]);
    }
}
