//! The formatter: HGL source text in, the same program in its one layout
//! out.
//!
//! ```text
//! source text --[lex, parse]--> syntax tree --[lay out]--> document --[print]--> source text
//!                                    |                                               |
//!                                    +------------------[compare]--------------------+
//! ```
//!
//! It is a leaf of the pipeline beside the analyser: it reads the lossless
//! tree and knows no name, type or target. So this crate depends on
//! `hgl_source`, `hgl_diagnostics`, `hgl_lexer` and `hgl_parser` only.
//!
//! Lines are kept as written. The formatter sets the indentation, the
//! spaces between tokens, blank lines, the place of comments and the ends
//! of lines (SDOC-5). The modules, in the order a file passes through them:
//!
//! * `tokens` lists what is written, and says where a space stands;
//! * `layout` gives each line its indentation and places blank lines;
//! * `document` is the result, and prints it;
//! * [`check`] compares the printed text with the source.
//!
//! No text leaves [`format`] unless that comparison finds the same tokens,
//! comments, line breaks and tree. A fault of the formatter is then a
//! refusal, and never a damaged file.

pub mod check;
mod document;
mod layout;
mod tokens;

use std::fmt;

use hgl_diagnostics::Diagnostics;
use hgl_lexer::lex;
use hgl_parser::{Entry, Limits, SyntaxNode, parse};
use hgl_source::{FileId, SourceError, SourceMap};

use check::Damage;

/// What a user may set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    /// The columns a line may take. It has no effect yet: lines are kept
    /// as written.
    pub width: usize,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { width: 120 }
    }
}

/// Why a file was not formatted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refusal {
    /// The source has a syntax error, which the diagnostics report.
    Rejected,
    /// The formatted text is too long for a source file.
    TooLarge(SourceError),
    /// The formatted text is not the same program: a fault of the
    /// formatter.
    Damaged(Damage),
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Refusal::Rejected => f.write_str("the source has a syntax error"),
            Refusal::TooLarge(error) => error.fmt(f),
            Refusal::Damaged(damage) => {
                write!(f, "a fault of the formatter would damage it: {damage}")
            }
        }
    }
}

impl std::error::Error for Refusal {}

/// Formats one source file and gives its new text.
///
/// What the lexer and the parser report goes to `diagnostics`. A file they
/// reject is not formatted. A byte order mark at the start is kept.
pub fn format(
    sources: &SourceMap,
    file: FileId,
    settings: Settings,
    diagnostics: &mut Diagnostics,
) -> Result<String, Refusal> {
    // Read by the slice that breaks lines.
    let Settings { width: _ } = settings;
    let before = read(sources, file, diagnostics).ok_or(Refusal::Rejected)?;
    let text = layout::lay_out(&before).print();

    let mut printed = SourceMap::new();
    let again = printed
        .add("<formatted>", text)
        .map_err(Refusal::TooLarge)?;
    let after =
        read(&printed, again, &mut Diagnostics::new()).ok_or(Refusal::Damaged(Damage::Rejected))?;
    check::compare(&before, &after).map_err(Refusal::Damaged)?;

    let mark = if sources.file(file).has_byte_order_mark() {
        "\u{feff}"
    } else {
        ""
    };
    Ok(format!("{mark}{}", printed.file(again).text()))
}

/// The tree of a file, or `None` where the lexer or the parser rejects it.
fn read(sources: &SourceMap, file: FileId, diagnostics: &mut Diagnostics) -> Option<SyntaxNode> {
    // A sink of its own: the caller's may hold the errors of other files.
    let mut found = Diagnostics::new();
    let tokens = lex(sources, file, &mut found);
    let parsed = parse(
        sources,
        file,
        &tokens,
        Entry::SourceFile,
        Limits::default(),
        &mut found,
    );
    let rejected = found.has_errors() || parsed.has_errors();
    for diagnostic in found.as_slice() {
        diagnostics.emit(diagnostic.clone());
    }
    (!rejected).then(|| parsed.syntax())
}
