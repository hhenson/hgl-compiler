//! Inputs of unit tests: text parsed as the driver parses it, and its verified store.
//! The analyser's unit tests include this file too, so it reads only what both crates name.

use std::sync::Arc;

use hgl_diagnostics::Diagnostics;
use hgl_lexer::{lex, literal};
use hgl_parser::documentation::parse_examples;
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

use crate::ParsedFile;
use crate::body::{BodyStore, build, verify};

/// Parses `text` as one file with its runnable examples (SDOC-9), as the
/// driver does for analysis with tests.
pub(crate) fn parsed(sources: &mut SourceMap, name: &str, text: &str) -> ParsedFile {
    let file = sources.add(name, text).expect("a source file");
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(sources, file, &mut diagnostics);
    literal::validate_literals(sources, file, &tokens, &mut diagnostics);
    let tree = parse(
        sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        &mut diagnostics,
    );
    let root = tree.syntax();
    let mut parsed = ParsedFile::new(file, &tree);
    // As the driver marks them: Core's own source is not warned of.
    parsed.compiler_supplied = name.starts_with("<core>/");
    parsed.examples = parse_examples(sources, file, &root, Limits::default(), &mut diagnostics);
    parsed
}

/// Builds the text alone, and verifies it.
pub(crate) fn built(text: &str) -> (Vec<ParsedFile>, Arc<BodyStore>) {
    let mut sources = SourceMap::new();
    let files = vec![parsed(&mut sources, "fixture.hgl", text)];
    let built = build(&files);
    verify(&built, &files);
    (files, built)
}

/// Unit tests of readers receive only the verified store.
pub(crate) fn store(text: &str) -> Arc<BodyStore> {
    built(text).1
}
