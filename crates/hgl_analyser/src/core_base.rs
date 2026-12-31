//! Core's bundled files, parsed once in a process (UNIT-11).
//!
//! Whoever calls [`analyse`](crate::analyse) passes core's files along with
//! the program's. This module reads them once, and gives each program its own
//! attachment of them. `hgl` takes core from here, and so do the tests of the
//! stages after the analyser. It stands before the passes: none of them uses it.

use std::sync::{Arc, OnceLock};

use hgl_diagnostics::Diagnostics;
use hgl_lexer::{Token, lex, literal};
use hgl_parser::ast::{AstNode, TestDecl};
use hgl_parser::{Entry, HasSpan, Limits, Parse, SyntaxNode, parse};
use hgl_source::{FileId, SourceError, SourceMap, Span};

use crate::{CORE_FILES, CoreInput, ParsedFile};

/// Use exactly the same front end for a fresh file and a shared one. The
/// driver reads the program's own files with it too.
pub fn parse_input(
    sources: &SourceMap,
    file: FileId,
    limits: Limits,
    diagnostics: &mut Diagnostics,
) -> (Vec<Token>, Parse) {
    let tokens = lex(sources, file, diagnostics);
    literal::validate_literals(sources, file, &tokens, diagnostics);
    let entry = Entry::SourceFile;
    let tree = parse(sources, file, &tokens, entry, limits, diagnostics);
    (tokens, tree)
}

/// UNIT-11: the silent front end of the bundled core, shared by checks in
/// this process. The tokens and green trees contain byte spans, independent
/// of file IDs. The analyser reuses unbound bodies at fixed IDs only.
pub struct CoreBase {
    files: Vec<(Vec<Token>, Arc<CoreInput>)>,
}

impl CoreBase {
    /// A failing initialisation is remembered too. With any report, including
    /// a warning, the caller reads core normally into its own diagnostics
    /// ([`supply_core`], [`read_core`]).
    pub fn shared() -> Option<Arc<Self>> {
        static BASE: OnceLock<Option<Arc<CoreBase>>> = OnceLock::new();
        BASE.get_or_init(|| Self::read(&CORE_FILES).map(Arc::new))
            .clone()
    }

    fn read(inputs: &[(&str, &str)]) -> Option<Self> {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let mut files = Vec::new();
        for &(name, text) in inputs {
            let file = sources.add_supplied(name, text).ok()?;
            let (tokens, tree) = parse_input(&sources, file, Limits::DEFAULT, &mut diagnostics);
            diagnostics.publish_warnings();
            if !diagnostics.is_empty() {
                return None;
            }
            let omit = supplied_omissions(&tree.syntax());
            let input = CoreInput::new(sources.file(file).clone(), tree, omit);
            files.push((tokens, Arc::new(input)));
        }
        Some(Self { files })
    }

    /// Append core after the explicit files, retaining their original IDs.
    /// Each input carries its own unbound bodies and verification across checks.
    pub fn attach(&self, sources: &mut SourceMap) -> Vec<ParsedFile> {
        CORE_FILES
            .iter()
            .zip(&self.files)
            .map(|(&(name, text), (_, input))| {
                let file = sources
                    .add_supplied(name, text)
                    .expect("core fit when parsed");
                input.attach(file)
            })
            .collect()
    }
}

/// Core for one program, after its explicit files (UNIT-11): the shared parse,
/// or where that has a report, a parse of its own that reports to `diagnostics`.
pub fn supply_core(
    sources: &mut SourceMap,
    diagnostics: &mut Diagnostics,
) -> Result<Vec<ParsedFile>, SourceError> {
    match CoreBase::shared() {
        Some(base) => Ok(base.attach(sources)),
        None => read_core(&CORE_FILES, sources, diagnostics),
    }
}

/// Parses core's files afresh, as the compiler's own: each is marked as
/// supplied, and its tests and what is reported in them are left out (TST-14).
/// The limits a program is held to are for its own source, so these files are
/// read under the default ones.
pub fn read_core(
    inputs: &[(&str, &str)],
    sources: &mut SourceMap,
    diagnostics: &mut Diagnostics,
) -> Result<Vec<ParsedFile>, SourceError> {
    let mut files = Vec::new();
    for &(name, text) in inputs {
        let file = sources.add_supplied(name, text)?;
        let mut reported = Diagnostics::new();
        let (_, tree) = parse_input(sources, file, Limits::DEFAULT, &mut reported);
        let mut parsed = ParsedFile::new(file, &tree).with_source(sources.file(file).clone());
        parsed.compiler_supplied = true;
        parsed.omit = supplied_omissions(&parsed.root);
        for diagnostic in reported.as_slice() {
            let span = diagnostic.primary.span;
            if !parsed
                .omit
                .iter()
                .any(|omitted| omitted.start <= span.start && span.end <= omitted.end)
            {
                diagnostics.emit(diagnostic.clone());
            }
        }
        files.push(parsed);
    }
    Ok(files)
}

/// TST-14: only explicit source contributes named tests and their diagnostics.
/// Gives the tests of a supplied file, to leave out of the program.
fn supplied_omissions(root: &SyntaxNode) -> Vec<Span> {
    root.descendants()
        .filter_map(TestDecl::cast)
        .map(|test| test.syntax().span())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{CoreBase, read_core};
    use hgl_diagnostics::Diagnostics;
    use hgl_source::SourceMap;

    /// UNIT-11: never publish a partial base or hide a front-end report.
    #[test]
    fn a_report_disables_the_whole_base() {
        assert!(CoreBase::read(&[("ok", "module core\n"), ("bad", "module \n")]).is_none());
    }

    /// UNIT-11, TST-14: a fresh read keeps core's reports for its caller, and
    /// gives its files the marks and omissions that a shared one has.
    #[test]
    fn a_fresh_read_keeps_reports_and_supplied_marks() {
        let mut sources = SourceMap::new();
        let mut diagnostics = Diagnostics::new();
        let inputs = [
            ("ok", "module core\ntest a { assert true }\n"),
            ("bad", "module \n"),
        ];
        let files = read_core(&inputs, &mut sources, &mut diagnostics).unwrap();
        assert!(!diagnostics.is_empty());
        for diagnostic in diagnostics.as_slice() {
            assert_eq!(diagnostic.primary.file, files[1].file);
        }
        for (index, file) in files.iter().enumerate() {
            assert!(file.compiler_supplied && file.source.is_some());
            assert_eq!(file.file.supplied_index(), Some(index));
        }
        assert_eq!((files[0].omit.len(), files[1].omit.len()), (1, 0));
    }
}
