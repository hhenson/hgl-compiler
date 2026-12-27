//! Shared Markdown input for document checks and the pinned rule index.

use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, Options, Parser};

/// Markdown events with source ranges and one-based lines, shared by
/// checked documents, the rule table and pinned chapters.
pub(super) fn markdown(text: &str) -> impl Iterator<Item = (Event<'_>, Range<usize>, usize)> {
    let breaks: Vec<_> = text.match_indices('\n').map(|(at, _)| at).collect();
    Parser::new_ext(text, Options::ENABLE_TABLES)
        .into_offset_iter()
        .map(move |(event, range)| {
            let line = breaks.partition_point(|at| *at < range.start) + 1;
            (event, range, line)
        })
}

/// Markdown files directly in a directory, in stable order.
pub(super) fn markdown_in(directory: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(directory)
        .unwrap_or_else(|err| panic!("{}: {err}", directory.display()))
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
        .collect();
    paths.sort();
    paths
}

/// A file as text, with each line ending in `\n` alone: a checkout on
/// Windows may end lines in `\r\n`.
pub fn read_text(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", path.display()))
        .replace("\r\n", "\n")
}
