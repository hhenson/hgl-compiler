//! `hgl prepare`: writes the header of each provider the project owes, and
//! its source once where there is none (NATIVE-4, NATIVE-7).
//!
//! `hgl_hgraph::provider` says what the files hold. This module decides
//! what may be written: only under the project's own `native/hgraph/`, and
//! never over a file the author wrote. A library's tree is not written: a
//! path library is prepared in its own directory, and a fetched one is
//! never changed (LIB-11). No C++ compiler and no SDK is needed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use hgl_analyser::Program;
use hgl_diagnostics::{Diagnostic, Diagnostics, Severity};
use hgl_driver::tree::{SourceTrees, Tree, TreeKind};
use hgl_hgraph::provider::{self, Provider};
use hgl_source::SourceMap;
use walkdir::WalkDir;

use crate::{EXIT_FAILED, report};

/// The directory of this target's providers in a tree, by its parts.
const DIRECTORY: [&str; 2] = ["native", hgl_hgraph::TARGET];

/// What became of one file.
enum Outcome {
    Written,
    Unchanged,
    /// Left as it was, and why.
    Refused(String),
}

/// Writes the project's providers and prints a line for each file.
/// `diagnostics` holds what checking the accepted program reported.
pub(super) fn run(
    program: &Program,
    sources: &SourceMap,
    trees: &SourceTrees,
    mut diagnostics: Diagnostics,
) -> ExitCode {
    let mut unwritten = Diagnostics::new();
    let found = provider::providers(program, &mut unwritten);
    // A library's own natives are its author's to prepare. The rest of the
    // project is prepared all the same, so what is not written is a warning.
    for diagnostic in unwritten.as_slice() {
        if owner(trees, diagnostic.primary.file).is_ok() {
            diagnostics.emit(Diagnostic {
                severity: Severity::Warning,
                ..diagnostic.clone()
            });
        }
    }
    let mut project = None;
    let mut mine = Vec::new();
    let mut elsewhere = BTreeSet::new();
    let mut failed = false;
    for provider in found {
        let owners: Vec<_> = provider
            .functions
            .iter()
            .map(|function| owner(trees, function.at.file))
            .collect();
        match (
            owners.iter().find_map(|owner| owner.ok()),
            owners.iter().find_map(|owner| owner.err()),
        ) {
            (Some(tree), None) => {
                project = Some(tree);
                mine.push(provider);
            }
            (Some(_), Some(_)) => {
                failed = true;
                eprintln!(
                    "hgl: module {} declares natives in the project and in a library: a \
                     provider belongs to one of them",
                    provider.module
                );
            }
            (None, other) => {
                if let Some(Some(tree)) = other
                    && tree.kind == TreeKind::Path
                {
                    elsewhere.insert(&tree.directory);
                }
            }
        }
    }
    for directory in elsewhere {
        eprintln!(
            "hgl: the library in {} has natives of its own: run `hgl prepare` there",
            directory.display()
        );
    }
    match project {
        Some(tree) => failed |= !write(&tree.directory, &mine),
        None if !failed => println!("nothing to prepare for {}", hgl_hgraph::TARGET),
        None => {}
    }
    // The headers no module needs any more are looked for in the project's
    // tree, which any of its files gives.
    let root = (0..program.modules.len())
        .flat_map(|module| &program.modules[module].files)
        .find_map(|file| owner(trees, file.file).ok());
    if let Some(tree) = root {
        for path in unneeded(&tree.directory, &mine) {
            println!("unneeded   {path}");
            eprintln!(
                "hgl: {path}: its module declares no native this header is written for. It is \
                 left in place"
            );
        }
    }
    let status = report(sources, diagnostics);
    if failed {
        ExitCode::from(EXIT_FAILED)
    } else {
        status
    }
}

/// The project's tree where it holds `file`, and otherwise the tree that
/// does, where one does.
fn owner(trees: &SourceTrees, file: hgl_source::FileId) -> Result<&Tree, Option<&Tree>> {
    match trees.tree(file) {
        Some(tree) if tree.kind == TreeKind::Project => Ok(tree),
        other => Err(other),
    }
}

/// Writes `providers` under `project`, and says whether each could be.
fn write(project: &Path, providers: &[Provider]) -> bool {
    // Two modules whose names differ in case alone are one file on macOS.
    let mut folded: BTreeMap<String, usize> = BTreeMap::new();
    for provider in providers {
        *folded
            .entry(provider.header.to_ascii_lowercase())
            .or_default() += 1;
    }
    let mut good = true;
    let mut say = |path: &str, outcome: Outcome| {
        let word = match &outcome {
            Outcome::Written => "written",
            Outcome::Unchanged => "unchanged",
            Outcome::Refused(_) => "refused",
        };
        println!("{word:<10} {}", shown(path));
        if let Outcome::Refused(why) = outcome {
            eprintln!("hgl: {}: {why}", shown(path));
            good = false;
        }
    };
    for provider in providers {
        let outcome = if folded[&provider.header.to_ascii_lowercase()] > 1 {
            Outcome::Refused("another module's path differs from this one in case alone".into())
        } else {
            place(project, &provider.header)
                .and_then(|path| header(&path, &provider.text))
                .unwrap_or_else(Outcome::Refused)
        };
        let refused = matches!(outcome, Outcome::Refused(_));
        say(&provider.header, outcome);
        // A source for a header that is not ours would include that one.
        if !refused {
            let outcome = place(project, &provider.source)
                .and_then(|path| source(&path, &provider.stub))
                .unwrap_or_else(Outcome::Refused);
            say(&provider.source, outcome);
        }
    }
    good
}

/// A provider's file as it is printed: from the project's directory.
fn shown(path: &str) -> String {
    format!("{}/{path}", DIRECTORY.join("/"))
}

/// Where `path` goes under `project`. A directory on the way that is a
/// link is refused: what it leads to may be no part of the project.
fn place(project: &Path, path: &str) -> Result<PathBuf, String> {
    let mut at = project.to_path_buf();
    let parts: Vec<_> = DIRECTORY.into_iter().chain(path.split('/')).collect();
    let (name, directories) = parts.split_last().expect("a provider's file has a name");
    for part in directories {
        at.push(part);
        if fs::symlink_metadata(&at).is_ok_and(|found| found.is_symlink()) {
            return Err(format!(
                "{} is a link, and only the project's own directory is written",
                at.display()
            ));
        }
    }
    Ok(at.join(name))
}

/// Writes a header where there is none, or where a marked one differs.
fn header(path: &Path, text: &str) -> Result<Outcome, String> {
    match fs::read(path) {
        Ok(found) if found == text.as_bytes() => return Ok(Outcome::Unchanged),
        Ok(found) if !found.starts_with(provider::MARK.as_bytes()) => {
            return Err(
                "hgl prepare did not write this file. Move it, then run `hgl prepare` again".into(),
            );
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(format!("it cannot be read: {error}")),
    }
    staged(path, text)?
        .persist(path)
        .map_err(|error| unwritable(&error.error))?;
    Ok(Outcome::Written)
}

/// Creates a provider's source where there is none. Whatever is there is
/// the author's: it is not opened, and one that appears meanwhile is kept.
fn source(path: &Path, text: &str) -> Result<Outcome, String> {
    if fs::symlink_metadata(path).is_ok() {
        return Ok(Outcome::Unchanged);
    }
    match staged(path, text)?.persist_noclobber(path) {
        Ok(_) => Ok(Outcome::Written),
        Err(error) if error.error.kind() == ErrorKind::AlreadyExists => Ok(Outcome::Unchanged),
        Err(error) => Err(unwritable(&error.error)),
    }
}

/// `text` in a new file beside `path`, to be renamed to it, so that a run
/// that stops leaves no half of a file.
fn staged(path: &Path, text: &str) -> Result<tempfile::NamedTempFile, String> {
    let parent = path.parent().expect("a provider's file has a directory");
    fs::create_dir_all(parent).map_err(|error| unwritable(&error))?;
    let mut builder = tempfile::Builder::new();
    builder.prefix(".hgl-prepare-");
    // A temporary file is private to its owner. A source file is as open as
    // the user's mask, which the system applies, makes any other.
    #[cfg(unix)]
    builder.permissions(std::os::unix::fs::PermissionsExt::from_mode(0o666));
    let mut file = builder
        .tempfile_in(parent)
        .map_err(|error| unwritable(&error))?;
    file.write_all(text.as_bytes())
        .map_err(|error| unwritable(&error))?;
    Ok(file)
}

fn unwritable(error: &std::io::Error) -> String {
    format!("it cannot be written: {error}")
}

/// The marked headers under `project` that no provider of `written` has.
fn unneeded(project: &Path, written: &[Provider]) -> Vec<String> {
    let root = DIRECTORY
        .iter()
        .fold(project.to_path_buf(), |path, part| path.join(part));
    let needed: BTreeSet<_> = written
        .iter()
        .map(|provider| root.join(&provider.header))
        .collect();
    WalkDir::new(&root)
        .sort_by_file_name()
        .into_iter()
        // A directory that is not there holds none.
        .filter_map(Result::ok)
        .filter(|entry| {
            entry.file_type().is_file()
                && entry.path().extension().is_some_and(|ext| ext == "hpp")
                && !needed.contains(entry.path())
                && fs::read(entry.path())
                    .is_ok_and(|text| text.starts_with(provider::MARK.as_bytes()))
        })
        .filter_map(|entry| {
            let path = entry.path().strip_prefix(&root).ok()?;
            Some(shown(&path.to_string_lossy()))
        })
        .collect()
}
