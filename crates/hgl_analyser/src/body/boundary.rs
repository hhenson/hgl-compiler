//! The mechanical boundary of the body-tree migration (body-tree design,
//! "Acceptance evidence"): the files converted to read the store, and a
//! test that fails when one of them reads the parser's tree.
//!
//! The list grows with each slice (#1437 to #1443). A listed file may not
//! name the parser's syntax types, use rowan, the parser's AST or its
//! tokens, or reach them through a renamed import, the analyser's shared
//! syntax helpers (`crate::syntax`, which hold the node readers the
//! unconverted passes share), a record's syntax handle or the bridge's
//! readers. It may attach a handle to a record it makes
//! (`Bridge::handle`) for the readers not yet converted; it never reads
//! one. Slice 7 (#1443) makes the list every Rust file of the analyser
//! but this module's builder.
//!
//! A converted reader selects on the term and its head, and reads the
//! written form only for a rule that judges it (body-tree design, rule 7;
//! #1552). [`WRITTEN_FORMS`] counts each converted file's `WrittenForm::`
//! reads, and its test holds every file to its row exactly.

/// The converted files, relative to the crate's `src`.
pub(crate) const CONVERTED: &[&str] = &[
    // Slice 2 (#1438): files, declarations and bindings.
    "assemble.rs",
    "declare.rs",
    "imports.rs",
    "documentation.rs",
    "resolve.rs",
    // Slice 3 (#1439): header and phase passes.
    "forms.rs",
    "phases.rs",
    "laws.rs",
    "signatures.rs",
    "signatures/native.rs",
    // Slice 4 (#1440): written types and the early constant reader.
    "read.rs",
    "read/applications.rs",
    "read/declarations.rs",
    "read/forms.rs",
    "read/packs.rs",
    "read/scan.rs",
    "types.rs",
    "constant.rs",
];

/// The `WrittenForm::` reads of each converted file's code, comments left
/// out as [`violations`] leaves them out (body-tree design, rule 7;
/// #1552). The test fails on a count above its row, and on one below it
/// until the row is lowered, so the table stays exact. A change that
/// lowers a count lowers its row. A change that raises one raises its row
/// in view of the reviewer, and its pull request names the rule that
/// judges the written form there (the design's "Rule and origin evidence"
/// column). Every converted file has a row, and every row is a converted
/// file. The counts were set on main `a416baf4`, before the rule; #1558
/// lowers those of `phases.rs`, `forms.rs`, `read.rs` and `read/forms.rs`,
/// and #1041 replaces `constant.rs`.
pub(crate) const WRITTEN_FORMS: &[(&str, usize)] = &[
    // Slice 2 (#1438).
    ("assemble.rs", 1),
    ("declare.rs", 6),
    ("imports.rs", 0),
    ("documentation.rs", 1),
    ("resolve.rs", 37),
    // Slice 3 (#1439).
    ("forms.rs", 12),
    ("phases.rs", 50),
    ("laws.rs", 11),
    ("signatures.rs", 7),
    ("signatures/native.rs", 2),
    // Slice 4 (#1440).
    ("read.rs", 31),
    ("read/applications.rs", 15),
    ("read/declarations.rs", 9),
    ("read/forms.rs", 44),
    ("read/packs.rs", 8),
    ("read/scan.rs", 33),
    ("types.rs", 0),
    ("constant.rs", 48),
];

/// What [`WRITTEN_FORMS`] counts.
const WRITTEN_FORM: &str = "WrittenForm::";

/// What a converted file's code may not write: the parser's syntax types
/// and AST, rowan, the shared syntax helpers, a record's syntax handle
/// and the bridge's readers. Nor may it import the written form's tags or
/// rename the type, which would read a tag without the counted path.
const FORBIDDEN: &[&str] = &[
    "SyntaxNode",
    "SyntaxKind",
    "SyntaxToken",
    "SyntaxElement",
    "AstNode",
    "HasSpan",
    "rowan",
    "hgl_parser",
    "crate::syntax",
    "syntax::",
    ".syntax",
    "syntax_node",
    ".node(",
    "site_of(&",
    "locate_node",
    "node_of_use",
    ".use_of(",
    "bridge.files",
    "bridge.owners",
    "WrittenForm::*",
    "WrittenForm::{",
    "WrittenForm as",
];

/// The one use of the parser a converted file may make: its reader of a
/// documentation comment's text layout (SDOC-2, SDOC-3), which reads
/// text and no tree.
const ALLOWED: &[&str] = &["use hgl_parser::documentation::Comment;"];

/// A line's code: what stands before a comment.
fn code(line: &str) -> &str {
    line.split("//").next().unwrap_or("").trim()
}

/// The number of `WrittenForm::` reads in one file's code.
fn written_forms(text: &str) -> usize {
    text.lines()
        .map(|line| code(line).matches(WRITTEN_FORM).count())
        .sum()
}

/// The forbidden words of one file's code, with their line numbers.
/// Comments are left out: a comment may name what the code does not use.
fn violations(text: &str) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let code = code(line);
        if ALLOWED.contains(&code) {
            continue;
        }
        for word in FORBIDDEN {
            if contains_word(code, word) {
                found.push((number + 1, *word));
            }
        }
    }
    found
}

/// True when `word` stands in `code` and is not part of a longer name.
fn contains_word(code: &str, word: &str) -> bool {
    let name = |c: char| c.is_alphanumeric() || c == '_';
    code.match_indices(word).any(|(start, _)| {
        let before = code[..start].chars().next_back();
        let after = code[start + word.len()..].chars().next();
        let starts_name = word.starts_with(name);
        let ends_name = word.ends_with(name);
        !(starts_name && before.is_some_and(name)) && !(ends_name && after.is_some_and(name))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every converted file reads the store and not the parser's tree.
    #[test]
    fn converted_files_do_not_read_the_syntax_tree() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src/");
        let mut report = Vec::new();
        for file in CONVERTED {
            let text = std::fs::read_to_string(format!("{root}{file}"))
                .unwrap_or_else(|error| panic!("{file} is listed and cannot be read: {error}"));
            for (line, word) in violations(&text) {
                report.push(format!("{file}:{line}: `{word}`"));
            }
        }
        assert!(report.is_empty(), "{}", report.join("\n"));
    }

    /// Every converted file reads the written form exactly as often as
    /// its row says (rule 7, #1552).
    #[test]
    fn written_form_counts_match_their_rows() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/src/");
        let mut report = Vec::new();
        for file in CONVERTED {
            if !WRITTEN_FORMS.iter().any(|(row, _)| row == file) {
                report.push(format!("{file}: converted, and has no row"));
            }
        }
        for (file, row) in WRITTEN_FORMS {
            if !CONVERTED.contains(file) {
                report.push(format!("{file}: has a row, and is not converted"));
                continue;
            }
            let text = std::fs::read_to_string(format!("{root}{file}"))
                .unwrap_or_else(|error| panic!("{file} has a row and cannot be read: {error}"));
            let count = written_forms(&text);
            if count > *row {
                report.push(format!(
                    "{file}: {count} `{WRITTEN_FORM}` reads, above its row of {row}; \
                     select on the term, or raise the row and name the rule that \
                     judges the written form"
                ));
            } else if count < *row {
                report.push(format!(
                    "{file}: {count} `{WRITTEN_FORM}` reads, below its row of {row}; \
                     lower the row"
                ));
            }
        }
        assert!(report.is_empty(), "{}", report.join("\n"));
    }

    /// The count reads code and leaves comments out.
    #[test]
    fn the_count_reads_code_only() {
        assert_eq!(
            written_forms("WrittenForm::Paren | WrittenForm::Call => x,"),
            2
        );
        assert_eq!(
            written_forms("let f = WrittenForm::Paren; // WrittenForm::Call"),
            1
        );
        assert_eq!(written_forms("// WrittenForm::Paren"), 0);
        assert_eq!(written_forms("form: WrittenForm,"), 0);
        assert_eq!(
            violations("use crate::body::WrittenForm::*;"),
            [(1, "WrittenForm::*")]
        );
        assert_eq!(
            violations("use crate::body::WrittenForm::{Paren, Call};"),
            [(1, "WrittenForm::{")]
        );
        assert_eq!(
            violations("use crate::body::WrittenForm as Form;"),
            [(1, "WrittenForm as")]
        );
    }

    /// The check finds what it looks for: a name, a path and a renamed
    /// import, and not a longer name or a comment.
    #[test]
    fn the_check_finds_a_syntax_read() {
        assert_eq!(violations("let node: SyntaxNode = x;"), [(1, "SyntaxNode")]);
        assert_eq!(
            violations("use hgl_parser::ast::Item as Thing;"),
            [(1, "hgl_parser")]
        );
        assert_eq!(
            violations("let s = declaration.syntax.span();"),
            [(1, ".syntax")]
        );
        assert_eq!(
            violations("use crate::syntax::child;"),
            [(1, "crate::syntax"), (1, "syntax::")]
        );
        assert_eq!(
            violations("let used = tree.bridge.use_of(owner, &node);"),
            [(1, ".use_of(")]
        );
        assert!(violations("let syntax_free = MySyntaxNodes;").is_empty());
        assert!(violations("// SyntaxNode in a comment").is_empty());
        assert!(violations("use hgl_parser::documentation::Comment;").is_empty());
    }
}
