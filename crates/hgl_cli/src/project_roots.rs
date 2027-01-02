//! Resolves a project manifest and lock into [`SourcePath`] roots (LIB-6,
//! LIB-10 to LIB-13).
//!
//! Both the `hgl` binary (`src/project.rs`) and the checked-document test
//! harness (`tests/common/checked.rs`) call this module so case-name discovery
//! and execution read the exact same project inputs and apply the same checks.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hgl_driver::tree::{SourcePath, Tree, TreeKind};
use hgl_fetch::{Cache, Event, Missing};
use hgl_manifest::{Manifest, Source, compiler_release, find_manifest};

/// The project's own roots, without its libraries: `source`, and with `test`
/// its `tests`. `uses` names the libraries that are read with it.
pub fn own_roots(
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
pub fn roots(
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

/// Resolves the `hgl test` roots for the project whose `hgl.toml` holds
/// `directory` (LIB-6, LIB-10 to LIB-13), using the same manifest, lock, tree
/// and compiler-version checks as `hgl test` with no explicit root arguments.
pub fn test_roots(directory: &Path) -> Result<Vec<SourcePath>, String> {
    let file = find_manifest(directory)
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "no hgl.toml was found here or in any parent directory".to_owned())?;
    let project = Manifest::read_project(&file)
        .map_err(|error| error.to_string())?
        .manifest;
    roots(
        &project,
        true,
        false,
        Missing::Fetch,
        Cache::from_environment,
        &mut Vec::new(),
        &mut |_| {},
    )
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
