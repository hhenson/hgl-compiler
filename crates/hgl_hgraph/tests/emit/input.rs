//! The emit tests' front end, from named source text to analyser inputs.

use std::sync::{Arc, OnceLock};

use hgl_analyser::{CORE_FILES, CoreInput, ParsedFile, Program, analyse};
use hgl_diagnostics::Diagnostics;
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, Parse, parse};
use hgl_source::{FileId, SourceMap};

type Parsed = (SourceMap, Vec<ParsedFile>, Diagnostics);

/// Check explicit files with the unchanged bundled core (UNIT-11).
pub(super) fn read_bundled_program(files: &[(&str, &str)]) -> (SourceMap, Program, Diagnostics) {
    let (sources, parsed, mut diagnostics) = parse_files(files);
    let program = analyse(&parsed, &mut diagnostics);
    (sources, program, diagnostics)
}

/// Check the complete list as written, including any patched core.
pub(super) fn read_program<'a>(
    files: impl Iterator<Item = (&'a str, &'a str)>,
) -> (SourceMap, Program, Diagnostics) {
    let (sources, parsed, mut diagnostics) = parse_fresh_files(files);
    let program = analyse(&parsed, &mut diagnostics);
    (sources, program, diagnostics)
}

/// UNIT-1, UNIT-11: parse explicit files afresh in the supplied order,
/// then attach the bundled core at this call's file IDs.
pub(super) fn parse_files(files: &[(&str, &str)]) -> Parsed {
    let (mut sources, mut parsed, mut diagnostics) = parse_fresh_files(files.iter().copied());
    let bundled = bundled_core();
    for (index, (name, text)) in CORE_FILES.into_iter().enumerate() {
        let file = sources.add(name, text).unwrap();
        let input = match bundled {
            Some(core) => core[index].attach(file),
            None => parse_fresh_file(&sources, file, &mut diagnostics),
        };
        parsed.push(input);
    }
    (sources, parsed, diagnostics)
}

/// Share the silent parse and local verification of each bundled file.
/// Keep the emit harness's empty omissions. If core reports anything,
/// parse it in each caller so the reports keep that caller's locations.
fn bundled_core() -> Option<&'static [Arc<CoreInput>]> {
    static CORE: OnceLock<Option<Vec<Arc<CoreInput>>>> = OnceLock::new();
    CORE.get_or_init(|| {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut core = Vec::new();
        for (name, text) in CORE_FILES {
            let file = sources.add(name, text).unwrap();
            let tree = parse_file(&sources, file, &mut diagnostics);
            diagnostics.publish_warnings();
            if !diagnostics.is_empty() {
                return None;
            }
            core.push(Arc::new(CoreInput::new(
                sources.file(file).clone(),
                tree,
                Vec::new(),
            )));
        }
        Some(core)
    })
    .as_deref()
}

/// Parse exactly the supplied files, including any patched core.
fn parse_fresh_files<'a>(files: impl Iterator<Item = (&'a str, &'a str)>) -> Parsed {
    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut parsed = Vec::new();
    for (name, text) in files {
        let file = sources.add(name, text).unwrap();
        parsed.push(parse_fresh_file(&sources, file, &mut diagnostics));
    }
    (sources, parsed, diagnostics)
}

fn parse_fresh_file(
    sources: &SourceMap,
    file: FileId,
    diagnostics: &mut Diagnostics,
) -> ParsedFile {
    let source = sources.file(file);
    let tree = parse_file(sources, file, diagnostics);
    let mut parsed = ParsedFile::new(file, &tree).with_source(source.clone());
    parsed.compiler_supplied = source.name().starts_with("<core>/");
    parsed
}

fn parse_file(sources: &SourceMap, file: FileId, diagnostics: &mut Diagnostics) -> Parse {
    let tokens = lex(sources, file, diagnostics);
    literal::validate_literals(sources, file, &tokens, diagnostics);
    parse(
        sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        diagnostics,
    )
}

/// UNIT-1, UNIT-11: sharing the bundled input preserves each call's IDs,
/// reports and file order. Custom core still goes through the fresh path.
#[test]
fn bundled_core_reuses_inputs_across_calls() {
    let (_, first, rejected) = parse_files(&[("m.hgl", "module \n")]);
    let explicit = [("a.hgl", "module a\n"), ("m.hgl", "module m\n")];
    let (sources, second, diagnostics) = parse_files(&explicit);
    let (fresh_sources, fresh, fresh_diagnostics) =
        parse_fresh_files(explicit.into_iter().chain(CORE_FILES));
    assert!(rejected.has_errors());
    assert!(diagnostics.is_empty());
    assert_eq!(diagnostics, fresh_diagnostics);
    assert_eq!(second.len(), fresh.len());

    for (index, (shared, original)) in second.iter().zip(&fresh).enumerate() {
        assert_eq!(shared.file, original.file);
        let source = sources.file(shared.file);
        let fresh_source = fresh_sources.file(original.file);
        assert_eq!(
            (source.name(), source.text()),
            (fresh_source.name(), fresh_source.text())
        );
        assert_eq!(shared.compiler_supplied, original.compiler_supplied);
        assert!(shared.omit.is_empty());
        assert!(!original.shares_core());
        if index < explicit.len() {
            assert!(!shared.shares_core());
            continue;
        }
        // The first call has one fewer explicit file, moving each core ID.
        let prior = &first[index - 1];
        assert_ne!(prior.file, shared.file);
        assert!(prior.shares_core() && shared.shares_core());
        assert!(Arc::ptr_eq(
            prior.source.as_ref().unwrap(),
            shared.source.as_ref().unwrap()
        ));
        assert!(std::ptr::eq(prior.root.green(), shared.root.green()));
    }

    let custom = "module core part replacement\nexport struct Custom {}\n";
    let (sources, files, diagnostics) = parse_fresh_files([(CORE_FILES[0].0, custom)].into_iter());
    assert!(diagnostics.is_empty());
    assert_eq!(sources.file(files[0].file).text(), custom);
    assert!(files[0].compiler_supplied);
    assert!(!files[0].shares_core());
}
