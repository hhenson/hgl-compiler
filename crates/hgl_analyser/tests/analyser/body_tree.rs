//! The body tree's clean-parse lowering check (#1468, designer finding 2
//! on #1437): a tree the parser reads without a fault lowers to core
//! terms with no `Recovered` or `Missing` origin, no gap but the
//! comparison arm of an undecided `<…>` run (GEN-14), and no name token
//! that no term or binder holds.
//!
//! The corpus is every piece of HGL of the pinned specification and core
//! (each fenced block and each `.hgl` file, the conformance cases
//! included), Core itself, and the workspace's examples. A whole file is
//! read as one; a run of declarations as a fragment; a run of statements
//! as the body of a function. What does not parse cleanly so is no
//! clean parse, and is left out.

use crate::common;

use hgl_analyser::ParsedFile;
use hgl_diagnostics::Diagnostics;
use hgl_lexer::{lex, literal};
use hgl_parser::documentation::parse_examples;
use hgl_parser::{Entry, Limits, parse};
use hgl_source::SourceMap;

/// Parses `text` as `entry`, with its runnable documentation examples
/// (SDOC-9), or `None` when lexing or parsing reports anything.
fn clean(name: &str, text: &str, entry: Entry) -> Option<ParsedFile> {
    let mut sources = SourceMap::new();
    let file = sources.add(name, text).expect("a source file");
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(&sources, file, &mut diagnostics);
    literal::validate_literals(&sources, file, &tokens, &mut diagnostics);
    let tree = parse(
        &sources,
        file,
        &tokens,
        entry,
        Limits::default(),
        &mut diagnostics,
    );
    let root = tree.syntax();
    let mut parsed = ParsedFile::new(file, root.clone()).with_source(sources.file(file).clone());
    parsed.examples = parse_examples(&sources, file, &root, Limits::default(), &mut diagnostics);
    diagnostics.is_empty().then_some(parsed)
}

/// `text` as a clean parse: a file, a run of declarations, or a run of
/// statements as a function's body, whichever parses cleanly first.
fn clean_parse(name: &str, text: &str) -> Option<ParsedFile> {
    clean(name, text, Entry::SourceFile)
        .or_else(|| clean(name, text, Entry::Declarations))
        .or_else(|| {
            let wrapped = format!("module sample\nfn sample() {{\n{text}}}\n");
            clean(name, &wrapped, Entry::SourceFile)
        })
}

#[test]
fn every_clean_parse_of_the_corpus_lowers_without_gaps() {
    let mut samples = common::spec_hgl();
    samples.extend(common::workspace_examples());
    samples.extend(
        hgl_analyser::CORE_FILES
            .iter()
            .map(|(name, text)| common::Sample {
                origin: name.to_string(),
                text: text.to_string(),
            }),
    );
    let mut lowered = 0;
    let mut faults = Vec::new();
    for sample in &samples {
        let Some(parsed) = clean_parse(&sample.origin, &sample.text) else {
            continue;
        };
        lowered += 1;
        faults.extend(hgl_analyser::body_tree_lowering_faults(&[parsed]));
    }
    println!("{lowered} of {} samples parse cleanly", samples.len());
    // Core and the examples are clean parses all, and most of the
    // specification's samples are.
    assert!(lowered > 400, "{lowered} of {}", samples.len());
    assert!(
        faults.is_empty(),
        "{} faults in clean parses:\n{}",
        faults.len(),
        faults.join("\n")
    );
}
