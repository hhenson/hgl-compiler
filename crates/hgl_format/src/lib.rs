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
//! The modules, in the order a file passes through them:
//!
//! * `source` lists the tokens, and gives each comment to one of them;
//! * `tokens` says where a space stands between two;
//! * `layout` says in what forms each construct may stand, as a `document`;
//! * `printer` picks the first form that fits the width;
//! * [`check`] compares the printed text with the source.
//!
//! No text leaves [`format`] unless that comparison finds the same tokens
//! but for commas after the last item of a list, the same comments and tree,
//! and no `# expect-error` moved to another line. A fault of the formatter
//! is then an error, and never a damaged file.
//!
//! `docs/design/formatter.md` is the design. What of it is not there yet is
//! under SDOC-5 in `docs/rules/source-documentation.md`.

pub mod check;
mod document;
mod layout;
mod printer;
mod source;
mod tokens;

use std::fmt;

use hgl_diagnostics::Diagnostics;
use hgl_lexer::{lex, literal};
use hgl_parser::{Entry, Limits, SyntaxNode, parse};
use hgl_source::{FileId, SourceError, SourceMap};

use check::Damage;
use source::Source;
use tokens::first_break;

/// What a user may set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Options {
    /// The columns a line may take. A name, a text or a comment may be
    /// longer than that.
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
    /// Each further pass still changes the result.
    Unsettled,
    /// The result is too long for a source file.
    TooLarge(SourceError),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Damaged(damage) => damage.fmt(f),
            Fault::Unsettled => f.write_str("the layout does not settle"),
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
    let Options { width } = options;
    let Some(before) = read(sources, file, limits, diagnostics) else {
        return Ok(Outcome::Rejected);
    };
    let form = first_break(&before.text().to_string());
    // An added comma, or a line that moved, can lead the next pass to another
    // form. So the result is laid out again until nothing changes.
    let mut text = lay_out(&before, width, &form);
    let mut passes = 1;
    let after = loop {
        let mut printed = SourceMap::new();
        let again = printed
            .add("<formatted>", text.as_str())
            .map_err(Fault::TooLarge)?;
        let after = read(&printed, again, limits, &mut Diagnostics::new())
            .ok_or(Fault::Damaged(Damage::Rejected))?;
        let next = lay_out(&after, width, &form);
        if next == text {
            break after;
        }
        if passes == MOST_PASSES {
            return Err(Fault::Unsettled);
        }
        passes += 1;
        text = next;
    };
    check::compare(&before, &after).map_err(Fault::Damaged)?;

    let source = sources.file(file);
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

/// The passes after which a layout that still changes is a fault: far more
/// than the corpus needs at any width.
const MOST_PASSES: usize = 8;

/// The text of the file whose tree is `root`, laid out once.
fn lay_out(root: &SyntaxNode, width: usize, form: &str) -> String {
    let source = Source::new(root, form);
    let ending = source.ending.clone();
    let document = layout::lay_out(root, source, width);
    printer::print(&document, width, form) + &ending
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
