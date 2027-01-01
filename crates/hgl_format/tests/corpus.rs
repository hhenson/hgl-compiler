//! Every `.hgl` file of the repository is formatted without damage: those of
//! core, the examples, the documents and the fixtures. std is in a repository
//! of its own; an ignored test checks a checkout of it.
//!
//! A file with a syntax error must be rejected. For every other this checks
//! that a second run changes nothing, for a narrow, a middling and the usual
//! width. `hgl_format::format` compares the tokens, the comments and the tree
//! itself, and gives a fault where they differ.

use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::Diagnostics;
use hgl_format::{Options, Outcome, format};
use hgl_parser::Limits;
use hgl_source::SourceMap;
use walkdir::WalkDir;

/// Where the repository keeps HGL. Build output is under none of these.
const ROOTS: [&str; 5] = ["spec", "examples", "docs", "crates", "runtime"];

/// Collects the `.hgl` files under `directory`, in name order. No link is
/// followed.
fn sources_under(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in WalkDir::new(directory).sort_by_file_name() {
        let entry = entry.unwrap_or_else(|error| panic!("{error}"));
        let path = entry.path();
        if entry.file_type().is_file() && path.extension().is_some_and(|end| end == "hgl") {
            found.push(entry.into_path());
        }
    }
}

/// Checks one file at one width. `Ok(true)` where it was formatted, `Ok(false)` where it
/// has a syntax error.
fn check(path: &Path, width: usize) -> Result<bool, String> {
    let at = |problem: &str| format!("{} at {width}: {problem}", path.display());
    let bytes = fs::read(path).map_err(|error| at(&error.to_string()))?;
    let mut sources = SourceMap::new();
    let mut run = |bytes: Vec<u8>| -> Result<Outcome, String> {
        let file = sources.add_bytes("test.hgl", bytes).expect("a small file");
        let mut diagnostics = Diagnostics::new();
        let options = Options { width };
        let outcome = format(&sources, file, options, Limits::default(), &mut diagnostics)
            .map_err(|fault| at(&fault.to_string()))?;
        if (outcome == Outcome::Rejected) != diagnostics.has_errors() {
            return Err(at("rejected without a report, or formatted despite one"));
        }
        Ok(outcome)
    };
    let changed = match run(bytes)? {
        Outcome::Rejected => return Ok(false),
        Outcome::Unchanged => return Ok(true),
        Outcome::Changed(text) => text,
    };
    if run(changed.into_bytes())? != Outcome::Unchanged {
        return Err(at("a second run changes it"));
    }
    Ok(true)
}

/// Checks every file at one width.
fn check_all(width: usize) {
    let workspace = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    let mut paths = Vec::new();
    for root in ROOTS {
        let before = paths.len();
        sources_under(&workspace.join(root), &mut paths);
        assert!(paths.len() > before, "no HGL under {root}/");
    }
    let (formatted, rejected) = check_paths(&paths, width);
    assert!(
        formatted > rejected && rejected > 0,
        "{formatted}, {rejected}"
    );
}

/// Checks each of `paths` at one width. Gives how many were formatted, and
/// how many have a syntax error.
fn check_paths(paths: &[PathBuf], width: usize) -> (usize, usize) {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let checked: Vec<Result<bool, String>> = std::thread::scope(|scope| {
        let workers: Vec<_> = paths
            .chunks(paths.len().div_ceil(threads))
            .map(|share| {
                scope.spawn(move || {
                    share
                        .iter()
                        .map(|path| check(path, width))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a worker ends"))
            .collect()
    });
    let formatted = checked.iter().filter(|one| **one == Ok(true)).count();
    let rejected = checked.iter().filter(|one| **one == Ok(false)).count();
    // Shown by `cargo test -- --nocapture`.
    println!("{formatted} files formatted, {rejected} with a syntax error");
    let problems: Vec<String> = checked.into_iter().filter_map(Result::err).collect();
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    (formatted, rejected)
}

// A test for each width: they run at the same time.

#[test]
fn every_source_keeps_its_program_at_width_40() {
    check_all(40);
}

#[test]
fn every_source_keeps_its_program_at_width_80() {
    check_all(80);
}

#[test]
fn every_source_keeps_its_program_at_width_120() {
    check_all(120);
}

/// The same for std (#4690), whose every file must parse. `HGL_STD_SOURCE` is
/// the directory of a checkout at the commit to check:
///
/// ```text
/// HGL_STD_SOURCE=... cargo test -p hgl_format --test corpus -- --ignored --nocapture
/// ```
#[test]
#[ignore = "reads a checkout of std, which HGL_STD_SOURCE names"]
fn std_keeps_its_program_at_each_width() {
    let std = std::env::var_os("HGL_STD_SOURCE").expect("HGL_STD_SOURCE names a checkout of std");
    let mut paths = Vec::new();
    sources_under(Path::new(&std), &mut paths);
    assert!(!paths.is_empty(), "no HGL under HGL_STD_SOURCE");
    for width in [40, 80, 120] {
        let (_, rejected) = check_paths(&paths, width);
        assert_eq!(rejected, 0, "files of std with a syntax error at {width}");
    }
}
