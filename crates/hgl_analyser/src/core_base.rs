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
use hgl_source::{FileId, SourceMap, Span};

use crate::{CORE_FILES, CoreInput, ParsedFile};

/// Use exactly the same front end for a fresh file and a shared one.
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
    /// a warning, the caller reads core normally into its own diagnostics.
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

/// TST-14: only explicit source contributes named tests and their diagnostics.
/// Gives the tests of a supplied file, to leave out of the program.
pub fn supplied_omissions(root: &SyntaxNode) -> Vec<Span> {
    root.descendants()
        .filter_map(TestDecl::cast)
        .map(|test| test.syntax().span())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::CoreBase;

    /// UNIT-11: never publish a partial base or hide a front-end report.
    #[test]
    fn a_report_disables_the_whole_base() {
        assert!(CoreBase::read(&[("ok", "module core\n"), ("bad", "module \n")]).is_none());
    }
}
