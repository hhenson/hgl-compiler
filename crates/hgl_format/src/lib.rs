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
//! comments, line breaks and tree, and no `# expect-error` moved to another
//! line. A fault of the formatter is then an
//! error, and never a damaged file.
//!
//! `docs/design/formatter.md` is the design. What of it is not there yet is
//! under SDOC-5 in `docs/rules/source-documentation.md`.

pub mod check;
mod document;
mod layout;
mod tokens;

use std::fmt;

use hgl_diagnostics::Diagnostics;
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, SyntaxNode, parse};
use hgl_source::{FileId, SourceError, SourceMap};

use check::Damage;

/// What a user may set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The columns a line may take. It has no effect yet: lines are kept
    /// as written.
    pub width: usize,
}

impl Default for Options {
    fn default() -> Options {
        Options { width: 120 }
    }
}

/// What formatting a file came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The file has the layout already.
    Unchanged,
    /// The file's new text.
    Changed(String),
    /// The text does not parse; the diagnostics say where.
    Rejected,
}

/// A fault of the formatter: its result did not pass its own check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The result is not the same program.
    Damaged(Damage),
    /// The result is too long for a source file.
    TooLarge(SourceError),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Damaged(damage) => damage.fmt(f),
            Fault::TooLarge(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for Fault {}

/// Formats `file`. `Err` is a fault of the formatter: the result did not
/// pass its own check.
///
/// What the lexer and the parser report goes to `diagnostics`. A byte order
/// mark at the start is kept (LEX-16). The parser's `limits` are for the
/// source and for the result alike.
pub fn format(
    sources: &SourceMap,
    file: FileId,
    options: Options,
    limits: Limits,
    diagnostics: &mut Diagnostics,
) -> Result<Outcome, Fault> {
    // Read by the slice that breaks lines.
    let Options { width: _ } = options;
    let Some(before) = read(sources, file, limits, diagnostics) else {
        return Ok(Outcome::Rejected);
    };
    let text = layout::lay_out(&before).print();

    let mut printed = SourceMap::new();
    let again = printed.add("<formatted>", text).map_err(Fault::TooLarge)?;
    let after = read(&printed, again, limits, &mut Diagnostics::new())
        .ok_or(Fault::Damaged(Damage::Rejected))?;
    check::compare(&before, &after).map_err(Fault::Damaged)?;

    let source = sources.file(file);
    let text = printed.file(again).text();
    if text == source.text() {
        return Ok(Outcome::Unchanged);
    }
    let mark = if source.has_byte_order_mark() {
        "\u{feff}"
    } else {
        ""
    };
    Ok(Outcome::Changed(format!("{mark}{text}")))
}

/// The tree of a file, or `None` where the lexer or the parser rejects it.
fn read(
    sources: &SourceMap,
    file: FileId,
    limits: Limits,
    diagnostics: &mut Diagnostics,
) -> Option<SyntaxNode> {
    // A sink of its own: the caller's may hold the errors of other files.
    let mut found = Diagnostics::new();
    let tokens = lex(sources, file, &mut found);
    // The lexer checks a literal's shape only: `@2026-02-30` is a syntax
    // error found here.
    literal::validate_literals(sources, file, &tokens, &mut found);
    let parsed = parse(
        sources,
        file,
        &tokens,
        Entry::SourceFile,
        limits,
        &mut found,
    );
    let rejected = found.has_errors() || parsed.has_errors();
    for diagnostic in found.as_slice() {
        diagnostics.emit(diagnostic.clone());
    }
    (!rejected).then(|| parsed.syntax())
}
