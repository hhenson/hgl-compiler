//! Counts the rejection cases that sources annotate, so that a test which
//! runs them holds no number of its own (hgl-compiler#2685).
//!
//! This reads the sources apart from `hgl test`: it does not use the
//! runner's discovery, so a case the runner leaves out still counts here
//! and the two numbers differ.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::ast::{AstNode, Item, SourceFile};
use hgl_parser::{Entry, HasSpan, Limits, SyntaxKind, SyntaxNode, parse};
use hgl_source::SourceMap;

/// Every `.hgl` file at or below `path`, in name order.
pub fn sources_below(path: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut pending = vec![path.to_path_buf()];
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            let entries = fs::read_dir(&path)
                .unwrap_or_else(|error| panic!("cannot list {}: {error}", path.display()));
            pending.extend(entries.map(|entry| entry.expect("a directory entry").path()));
        } else if path.extension().is_some_and(|extension| extension == "hgl") {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// The number of rejection cases that `files` annotate (TST-12): each item
/// that holds an annotated line, or the whole file where its `module` or
/// `application` line is annotated (TST-18, TST-19).
pub fn annotated_cases(files: &[PathBuf]) -> usize {
    files.iter().map(|path| cases_of(path)).sum()
}

/// The number of rejection cases of one file.
fn cases_of(path: &Path) -> usize {
    let name = path.display().to_string();
    let text =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("cannot read {name}: {error}"));
    let mut sources = SourceMap::new();
    let file = sources.add(&name, text).expect("a source of a usable size");
    // What the sources get wrong is what the cases are about.
    let mut ignored = Diagnostics::new();
    let tokens = lex(&sources, file, &mut ignored);
    let tree = parse(
        &sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        &mut ignored,
    )
    .syntax();
    let source = sources.file(file);
    let line_of = |offset: u32| source.line_index(offset);
    let lines_of = |node: &SyntaxNode| {
        let span = node.span();
        line_of(span.start)..=line_of(span.end.saturating_sub(1).max(span.start))
    };

    let annotations: BTreeSet<usize> = tree
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| {
            token.kind() == SyntaxKind::LineComment
                && token
                    .text()
                    .trim_start_matches('#')
                    .trim_start()
                    .starts_with("expect-error")
        })
        .map(|token| line_of(token.span().start))
        .collect();
    // An annotation applies to the next line that is not one (TST-12).
    let annotated: BTreeSet<usize> = annotations
        .iter()
        .map(|line| {
            (line + 1..)
                .find(|next| !annotations.contains(next))
                .expect("a line after the last annotation")
        })
        .collect();
    if annotated.is_empty() {
        return 0;
    }

    // The whole file is one case where its header line is annotated. A
    // documentation comment on the header is part of its node (SDOC-1).
    let header = tree.first_child().filter(|node| {
        matches!(
            node.kind(),
            SyntaxKind::ModuleDecl | SyntaxKind::ApplicationDecl
        )
    });
    if header.is_some_and(|node| annotated.iter().any(|line| lines_of(&node).contains(line))) {
        return 1;
    }

    // The items that can own a case: those of an unnamed `test` context
    // stand in its place.
    let mut pending: Vec<Item> = SourceFile::cast(tree.clone())
        .expect("the root of a source file")
        .items()
        .collect();
    let mut items = Vec::new();
    while let Some(item) = pending.pop() {
        match item {
            Item::TestContext(context) => pending.extend(context.items()),
            item => items.push(lines_of(item.syntax())),
        }
    }
    items.sort_by_key(|lines| *lines.start());
    let owners: BTreeSet<usize> = annotated
        .iter()
        .map(|line| {
            items
                .iter()
                .position(|lines| lines.contains(line))
                // TST-12: what follows the last item belongs to it.
                .or_else(|| {
                    items
                        .last()
                        .filter(|lines| line > lines.end())
                        .map(|_| items.len() - 1)
                })
                .unwrap_or_else(|| panic!("{name}:{}: an annotation nothing owns", line + 1))
        })
        .collect();
    owners.len()
}
