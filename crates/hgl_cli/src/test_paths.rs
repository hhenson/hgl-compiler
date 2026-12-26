//! Validates `hgl test` path selectors against the supplied source roots.
//! Returns source names as the runner and native build inventory see them.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::process::ExitCode;

use hgl_driver::EXIT_FAILED;
use hgl_driver::source::discover_sources;
use hgl_driver::tree::SourcePath;

/// The program's complete source list and the names selected from it.
pub(super) struct SelectedSources {
    /// Each source path, once, in the same order discovery found it.
    pub(super) paths: Vec<SourcePath>,
    /// The selected sources' display names as cases will carry them.
    pub(super) names: HashSet<String>,
}

/// Resolves a union of files and directories. None means there was no
/// path filter and ordinary source discovery will supply the program.
pub(super) fn sources(
    roots: &[SourcePath],
    selectors: &[PathBuf],
) -> Result<Option<SelectedSources>, ExitCode> {
    if selectors.is_empty() {
        return Ok(None);
    }
    let source_roots: Vec<_> = roots
        .iter()
        .filter_map(|root| Place::new(&root.path).ok())
        .collect();
    let mut canonical_directories = HashMap::new();
    let selected = selectors
        .iter()
        .map(|path| {
            let selected = Place::new(path)
                .map_err(|error| failure(path, &format!("cannot read the path: {error}")))?;
            if !selected.file && !selected.directory {
                return Err(failure(path, "expected a file or directory"));
            }
            if !source_roots.iter().any(|root| {
                root.includes(
                    Some(&selected.absolute),
                    &selected.canonical,
                    &mut canonical_directories,
                )
            }) {
                return Err(failure(path, "the path is outside the source roots"));
            }
            Ok(selected)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut names = HashSet::new();
    let paths = discover_sources(roots, |written, canonical, source_name| {
        let absolute = std::path::absolute(written).ok();
        if selected
            .iter()
            .any(|path| path.includes(absolute.as_deref(), canonical, &mut canonical_directories))
        {
            names.insert(source_name.display().to_string());
        }
    })?;
    Ok(Some(SelectedSources { paths, names }))
}

fn failure(path: &Path, reason: &str) -> ExitCode {
    eprintln!("hgl: --test-path `{}`: {reason}", path.display());
    ExitCode::from(EXIT_FAILED)
}

/// A path as written and as identified by the filesystem.
struct Place {
    absolute: PathBuf,
    canonical: PathBuf,
    file: bool,
    directory: bool,
}

impl Place {
    fn new(path: &Path) -> io::Result<Self> {
        let canonical = fs::canonicalize(path)?;
        let metadata = fs::metadata(&canonical)?;
        Ok(Self {
            absolute: std::path::absolute(path)?,
            canonical,
            file: metadata.is_file(),
            directory: metadata.is_dir(),
        })
    }

    fn includes(
        &self,
        absolute: Option<&Path>,
        canonical: &Path,
        canonical_directories: &mut HashMap<PathBuf, Option<PathBuf>>,
    ) -> bool {
        if !self.directory {
            return self.file && self.canonical == canonical;
        }
        canonical.starts_with(&self.canonical)
            || absolute.is_some_and(|path| {
                path.strip_prefix(&self.absolute).is_ok_and(|tail| {
                    tail.components()
                        .all(|part| matches!(part, Component::Normal(_)))
                }) || self.includes_ancestor(path, canonical_directories)
            })
    }

    fn includes_ancestor(
        &self,
        path: &Path,
        canonical_directories: &mut HashMap<PathBuf, Option<PathBuf>>,
    ) -> bool {
        // A linked file or subtree can leave the physical directory, but
        // the written route still passes through it (#578, #3394). Pair
        // each ancestor with the component removed to reach it, so `..`
        // cannot count as a descent from an ancestor.
        path.ancestors()
            .skip(1)
            .zip(path.components().rev())
            .take_while(|(_, removed)| matches!(removed, Component::Normal(_)))
            .any(|(ancestor, _)| {
                canonical_directories
                    .entry(ancestor.to_owned())
                    .or_insert_with(|| ancestor.canonicalize().ok())
                    .as_ref()
                    .is_some_and(|directory| directory.starts_with(&self.canonical))
            })
    }
}
