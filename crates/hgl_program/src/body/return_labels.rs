//! A `return` that takes the name `case` before a label on its line
//! (CTRL-6), and the program in which it ends before that name.
//!
//! `return case default:` returns the value named `case` and begins the
//! default. It could also be a `return` with no value and the label of a
//! constant named `default`. The parser takes the value. To judge the other
//! reading as a whole, this module gives the parser the same file with the
//! `return` ended by a line break (LEX-5), and the analyser asks whether that
//! program is accepted. Like the builder beside it, it reads the syntax tree.

use hgl_diagnostics::{Diagnostics, Severity};
use hgl_parser::documentation::parse_examples;
use hgl_parser::{Entry, HasSpan, Limits, SyntaxKind, SyntaxNode, SyntaxToken};
use hgl_source::{SourceMap, Span};

use crate::ParsedFile;

/// A `return` that takes `case` before a label on its line.
#[derive(Debug, Clone)]
pub struct LabelledReturn {
    /// The position of its file among those asked about.
    pub file: usize,
    /// The name it returns.
    pub name: Span,
    /// The label as it stands, its colon included: `case -1:`.
    pub label: String,
    /// What stands between `return` and the name.
    gap: Span,
}

/// Every such `return` in the files the compiler did not supply. What a file
/// leaves out (TST-13) is no part of the program. The code of documentation
/// examples is not read.
pub fn labelled_returns(files: &[ParsedFile]) -> Vec<LabelledReturn> {
    let mut found = Vec::new();
    for (index, file) in files.iter().enumerate() {
        if file.compiler_supplied {
            continue;
        }
        found.extend(
            file.root
                .descendants()
                .filter(|node| node.kind() == SyntaxKind::ReturnStmt)
                .filter_map(|node| labelled_return(index, &node))
                .filter(|found| !left_out(file, found.name)),
        );
    }
    found
}

/// `node` where it is `return case` and a label follows on the line.
fn labelled_return(file: usize, node: &SyntaxNode) -> Option<LabelledReturn> {
    let mut written = node
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
        .filter(|token| !token.kind().is_trivia());
    let keyword = written.next()?;
    let name = written.next()?;
    // `default` begins a label only before its colon, where the parser
    // gives the `return` no value.
    if written.next().is_some() || name.kind() != SyntaxKind::Ident || name.text() != "case" {
        return None;
    }
    let mut next = name.next_token()?;
    while next.kind().is_trivia() {
        if breaks_line(&next) {
            return None;
        }
        next = next.next_token()?;
    }
    let arm = next.parent()?;
    if !matches!(
        arm.kind(),
        SyntaxKind::SwitchCase | SyntaxKind::SwitchDefault
    ) {
        return None;
    }
    let mut label = String::new();
    for token in arm
        .descendants_with_tokens()
        .filter_map(|element| element.into_token())
    {
        label.push_str(token.text());
        // A colon inside the label's value has another parent.
        if token.kind() == SyntaxKind::Colon && token.parent().as_ref() == Some(&arm) {
            return Some(LabelledReturn {
                file,
                name: name.span(),
                label,
                gap: Span::new(keyword.span().end, name.span().start),
            });
        }
    }
    None
}

/// LEX-5, LEX-21: whether the trivia `token` ends a line.
fn breaks_line(token: &SyntaxToken) -> bool {
    match token.kind() {
        SyntaxKind::Newline => true,
        SyntaxKind::BlockComment | SyntaxKind::DocComment => token.text().contains(['\n', '\r']),
        _ => false,
    }
}

/// Whether `span` is in what `file` leaves out.
fn left_out(file: &ParsedFile, span: Span) -> bool {
    file.omit
        .iter()
        .any(|omitted| omitted.start <= span.start && span.end <= omitted.end)
}

/// `files` with the `return` of `found` ended before the name. `None` where
/// the name then begins no label, or the file does not parse.
///
/// Every byte keeps its position, so what the file leaves out is the same.
pub fn with_return_ended(files: &[ParsedFile], found: &LabelledReturn) -> Option<Vec<ParsedFile>> {
    let file = &files[found.file];
    let mut text = file.root.text().to_string();
    // The two words do not touch, so there is a byte for the line break.
    let gap = format!("\n{}", " ".repeat(found.gap.len() as usize - 1));
    text.replace_range(found.gap.range(), &gap);

    let name = file.source.as_ref().map_or("", |source| source.name());
    let mut sources = SourceMap::new();
    let id = sources.add(name, text).ok()?;
    let mut reports = Diagnostics::new();
    let tokens = hgl_lexer::lex(&sources, id, &mut reports);
    hgl_lexer::literal::validate_literals(&sources, id, &tokens, &mut reports);
    // The same text was read within the caller's limits, on its stack.
    let limits = Limits {
        nesting: usize::MAX,
        tree_depth: usize::MAX,
    };
    let entry = Entry::SourceFile;
    let parse = hgl_parser::parse(&sources, id, &tokens, entry, limits, &mut reports);
    // TST-13: an item that is left out may have syntax errors of its own.
    let rejected = reports
        .as_slice()
        .iter()
        .any(|report| report.severity == Severity::Error && !left_out(file, report.primary.span));
    if rejected {
        return None;
    }
    let root = parse.syntax();
    // `return case case 2:` leaves the value `case` before the label of 2,
    // and no second reading of the label.
    root.descendants().find(|node| {
        node.kind() == SyntaxKind::SwitchCase && node.span().start == found.name.start
    })?;

    let mut ended = ParsedFile::new(file.file, &parse).with_source(sources.file(id).clone());
    ended.omit.clone_from(&file.omit);
    ended.rejection_owner = file.rejection_owner;
    ended.supplied_configuration = file.supplied_configuration;
    if !file.examples.is_empty() {
        // SDOC-9: an example names its declaration by a node of the tree.
        ended.examples = parse_examples(&sources, id, &root, limits, &mut Diagnostics::new());
        ended
            .examples
            .retain(|example| file.examples.iter().any(|kept| kept.at == example.at));
    }
    let mut files = files.to_vec();
    files[found.file] = ended;
    Some(files)
}
