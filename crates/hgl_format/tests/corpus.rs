//! Every `.hgl` file of the repository is formatted without damage: those of
//! core, the examples, the documents and the fixtures.
//!
//! A file with a syntax error must be refused. For every other this checks
//! that the result has the source's lines but for blank lines, and that a
//! second run changes nothing. `hgl_format::format` compares the tokens, the
//! comments and the tree itself, and refuses where they differ.

use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::Diagnostics;
use hgl_format::{Refusal, Settings, format};
use hgl_source::SourceMap;

/// Where the repository keeps HGL. Build output is under none of these.
const ROOTS: [&str; 5] = ["spec", "examples", "docs", "crates", "runtime"];

/// Collects the `.hgl` files under `directory`, in name order.
fn sources_under(directory: &Path, found: &mut Vec<PathBuf>) {
    let entries =
        fs::read_dir(directory).unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
    let mut entries: Vec<_> = entries.map(|entry| entry.expect("an entry")).collect();
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let path = entry.path();
        // A link's own kind is asked, so none is followed.
        if entry.file_type().expect("a file type").is_dir() {
            sources_under(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "hgl") {
            found.push(path);
        }
    }
}

/// The lines of `text` that hold anything, without their whitespace.
fn lines(text: &str) -> Vec<String> {
    text.split(['\n', '\r'])
        .map(|line| line.split_whitespace().collect::<String>())
        .filter(|line| !line.is_empty())
        .collect()
}

/// Formats `bytes`: the text read from them, and the result.
fn run(bytes: Vec<u8>) -> (String, Result<String, Refusal>, bool) {
    let mut sources = SourceMap::new();
    let file = sources.add_bytes("test.hgl", bytes).expect("a small file");
    let mut diagnostics = Diagnostics::new();
    let result = format(&sources, file, Settings::default(), &mut diagnostics);
    let text = sources.file(file).text().to_string();
    (text, result, diagnostics.has_errors())
}

/// Checks one file. `Ok(true)` where it was formatted, `Ok(false)` where it
/// has a syntax error.
fn check(path: &Path) -> Result<bool, String> {
    let at = |problem: &str| format!("{}: {problem}", path.display());
    let bytes = fs::read(path).map_err(|error| at(&error.to_string()))?;
    let (source, result, rejected) = run(bytes);
    let formatted = match result {
        Ok(formatted) => formatted,
        Err(Refusal::Rejected) if rejected => return Ok(false),
        Err(refusal) => return Err(at(&refusal.to_string())),
    };
    if rejected {
        return Err(at("formatted despite a syntax error"));
    }
    let (kept, again, _) = run(formatted.clone().into_bytes());
    if lines(&kept) != lines(&source) {
        return Err(at("a line break moved"));
    }
    if again.as_ref() != Ok(&formatted) {
        return Err(at("a second run changes it"));
    }
    Ok(true)
}

#[test]
fn every_source_keeps_its_program_and_a_second_run_changes_nothing() {
    let workspace = hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..");
    let mut paths = Vec::new();
    for root in ROOTS {
        let before = paths.len();
        sources_under(&workspace.join(root), &mut paths);
        assert!(paths.len() > before, "no HGL under {root}/");
    }
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let checked: Vec<Result<bool, String>> = std::thread::scope(|scope| {
        let workers: Vec<_> = paths
            .chunks(paths.len().div_ceil(threads))
            .map(|share| {
                scope.spawn(move || share.iter().map(|path| check(path)).collect::<Vec<_>>())
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| worker.join().expect("a worker ends"))
            .collect()
    });
    let formatted = checked.iter().filter(|one| **one == Ok(true)).count();
    let refused = checked.iter().filter(|one| **one == Ok(false)).count();
    // Shown by `cargo test -- --nocapture`.
    println!("{formatted} files formatted, {refused} with a syntax error");
    let problems: Vec<String> = checked.into_iter().filter_map(Result::err).collect();
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    assert!(formatted > refused && refused > 0, "{formatted}, {refused}");
}
