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
//! reads, and its test holds every file to its row exactly. The count
//! reads the file's tokens, so spacing, line breaks and comments do not
//! move it, and no file outside the builder may hide a tag from it: by
//! importing a tag, renaming or aliasing the type, holding a tag in a
//! constant or implementing a method on the type ([`hidden_forms`]).
//! The count is a measure, not a proof: a predicate the builder defines
//! on `WrittenForm` is outside it, and review still holds each read to
//! rule 7.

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

/// The `WrittenForm::` reads of each converted file's code, counted by
/// [`written_forms`] over its tokens (body-tree design, rule 7; #1552).
/// The test fails on a count above its row, and on one below it until the
/// row is lowered, so the table stays exact. A change that lowers a count
/// lowers its row. A change that raises one raises its row in view of the
/// reviewer, and its pull request names the rule that judges the written
/// form there (the design's "Rule and origin evidence" column). Every
/// converted file has a row, and every row is a converted file. The
/// counts were set on main `a416baf4`, before the rule; #1558 lowers
/// those of `phases.rs`, `forms.rs`, `read.rs` and `read/forms.rs`, and
/// #1041 replaces `constant.rs`.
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

/// The type whose paths [`WRITTEN_FORMS`] counts.
const WRITTEN_FORM: &str = "WrittenForm";

/// What a converted file's code may not write: the parser's syntax types
/// and AST, rowan, the shared syntax helpers, a record's syntax handle
/// and the bridge's readers.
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
];

/// The one use of the parser a converted file may make: its reader of a
/// documentation comment's text layout (SDOC-2, SDOC-3), which reads
/// text and no tree.
const ALLOWED: &[&str] = &["use hgl_parser::documentation::Comment;"];

/// A line's code: what stands before a comment.
fn code(line: &str) -> &str {
    line.split("//").next().unwrap_or("").trim()
}

/// One token of Rust code and the line it starts on: an identifier or
/// keyword, a `::`, or one other punctuation character. Comments, string,
/// character and byte literals and whitespace make no token.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Token<'a> {
    text: &'a str,
    line: usize,
}

/// The tokens of a file's code, enough of Rust's lexical grammar to find
/// paths and items whatever their spacing.
fn tokens(text: &str) -> Vec<Token<'_>> {
    let bytes = text.as_bytes();
    let mut found = Vec::new();
    let mut line = 1;
    let mut at = 0;
    // Skips a quoted literal whose opening quote is at `start`, honouring
    // backslash escapes; returns the offset after its closing quote.
    let quoted = |start: usize, line: &mut usize| {
        let mut i = start + 1;
        while i < bytes.len() && bytes[i] != bytes[start] {
            if bytes[i] == b'\\' {
                i += 1;
            }
            if bytes.get(i) == Some(&b'\n') {
                *line += 1;
            }
            i += 1;
        }
        i + 1
    };
    while at < bytes.len() {
        let c = bytes[at];
        let rest = &text[at..];
        if c == b'\n' {
            line += 1;
            at += 1;
        } else if c.is_ascii_whitespace() {
            at += 1;
        } else if rest.starts_with("//") {
            at += rest.find('\n').unwrap_or(rest.len());
        } else if rest.starts_with("/*") {
            // Block comments nest.
            let mut depth = 0;
            while at < bytes.len() {
                let rest = &text[at..];
                if rest.starts_with("/*") {
                    depth += 1;
                    at += 2;
                } else if rest.starts_with("*/") {
                    depth -= 1;
                    at += 2;
                    if depth == 0 {
                        break;
                    }
                } else {
                    line += usize::from(bytes[at] == b'\n');
                    at += 1;
                }
            }
        } else if c == b'"' {
            at = quoted(at, &mut line);
        } else if c == b'\'' {
            // A character literal, or a lifetime or label (`'static`),
            // whose name is no keyword and makes no token.
            let mut chars = rest.chars().skip(1);
            match (chars.next(), chars.next()) {
                (Some('\\'), _) | (Some(_), Some('\'')) => at = quoted(at, &mut line),
                _ => {
                    at += 1 + rest[1..]
                        .find(|c: char| !(c == '_' || c.is_alphanumeric()))
                        .unwrap_or(rest.len() - 1)
                }
            }
        } else if c == b'_' || c.is_ascii_alphabetic() || !c.is_ascii() {
            let end = rest
                .find(|c: char| !(c == '_' || c.is_alphanumeric()))
                .map_or(text.len(), |end| at + end);
            let word = &text[at..end];
            at = end;
            // A raw or prefixed string literal: `r"…"`, `r#"…"#`, `b"…"`.
            let raw = matches!(word, "r" | "br" | "cr");
            let next = bytes.get(at).copied();
            if raw && matches!(next, Some(b'"' | b'#')) {
                let hashes = text[at..].bytes().take_while(|&b| b == b'#').count();
                let close = format!("\"{}", "#".repeat(hashes));
                let body = at + hashes + 1;
                let end = text[body..].find(&close).map_or(text.len(), |e| body + e);
                line += text[at..end].matches('\n').count();
                at = (end + close.len()).min(text.len());
            } else if matches!((word, next), ("b" | "c", Some(b'"')) | ("b", Some(b'\''))) {
                // A byte or C string, or a byte character.
                at = quoted(at, &mut line);
            } else {
                found.push(Token { text: word, line });
            }
        } else if rest.starts_with("::") {
            found.push(Token { text: "::", line });
            at += 2;
        } else {
            let width = rest.chars().next().map_or(1, char::len_utf8);
            found.push(Token {
                text: &text[at..at + width],
                line,
            });
            at += width;
        }
    }
    found
}

/// The number of `WrittenForm::` reads in one file's code: the type's
/// name followed by a path separator, whatever the spacing between them.
fn written_forms(text: &str) -> usize {
    let tokens = tokens(text);
    tokens
        .windows(2)
        .filter(|pair| pair[0].text == WRITTEN_FORM && pair[1].text == "::")
        .count()
}

/// The places in a file's code that would let it read a written-form tag
/// without the counted path, with their line numbers: a `use` that
/// imports a tag (`WrittenForm::Paren`, `WrittenForm::*`,
/// `WrittenForm::{…}`), a rename (`WrittenForm as F`), a type alias, a
/// constant or static that names the type, and an `impl` of the type,
/// whose `Self::` would name a tag. Grouped imports and line breaks do
/// not hide one.
fn hidden_forms(text: &str) -> Vec<(usize, &'static str)> {
    let tokens = tokens(text);
    let mut found = Vec::new();
    // The item being read and where it ends: a `use`, `type`, `const`
    // or `static` runs to its `;`, an `impl` header to its `{`.
    let mut item: Option<(&str, &str)> = None;
    for (index, token) in tokens.iter().enumerate() {
        let next = tokens.get(index + 1).map(|token| token.text);
        match (item, token.text) {
            (Some((_, end)), text) if text == end => item = None,
            (None, "use" | "type") => item = Some((token.text, ";")),
            (None, "const" | "static") if !matches!(next, Some("fn" | "{" | "unsafe")) => {
                item = Some((token.text, ";"))
            }
            (None, "impl") => item = Some(("impl", "{")),
            (_, WRITTEN_FORM) => {
                let what = match (item.map(|(kind, _)| kind), next) {
                    (_, Some("as")) => Some("a rename of `WrittenForm`"),
                    (Some("use"), Some("::")) => Some("an import of a `WrittenForm` tag"),
                    (Some("type"), _) => Some("an alias of `WrittenForm`"),
                    (Some("const" | "static"), _) => Some("a constant naming `WrittenForm`"),
                    (Some("impl"), _) => Some("an `impl` of `WrittenForm`"),
                    _ => None,
                };
                found.extend(what.map(|what| (token.line, what)));
            }
            _ => {}
        }
    }
    found
}

/// Every Rust file of the crate outside the builder module, relative to
/// its `src`: the files [`hidden_forms`] reads.
fn outside_builder(root: &std::path::Path) -> Vec<String> {
    let mut files = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        let entries = std::fs::read_dir(&directory)
            .unwrap_or_else(|error| panic!("{} cannot be read: {error}", directory.display()));
        for entry in entries {
            let path = entry.expect("a directory entry").path();
            let relative = path
                .strip_prefix(root)
                .expect("under the root")
                .to_string_lossy()
                .replace('\\', "/");
            if relative == "body" || relative == "body.rs" {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else if relative.ends_with(".rs") {
                files.push(relative);
            }
        }
    }
    files.sort();
    files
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
                    "{file}: {count} `{WRITTEN_FORM}::` reads, above its row of {row}; \
                     select on the term, or raise the row and name the rule that \
                     judges the written form"
                ));
            } else if count < *row {
                report.push(format!(
                    "{file}: {count} `{WRITTEN_FORM}::` reads, below its row of {row}; \
                     lower the row"
                ));
            }
        }
        assert!(report.is_empty(), "{}", report.join("\n"));
    }

    /// No file outside the builder hides a written-form tag from the
    /// count (rule 7, #1552).
    #[test]
    fn no_file_hides_a_written_form() {
        let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src"));
        let mut report = Vec::new();
        for file in outside_builder(root) {
            let text = std::fs::read_to_string(root.join(&file))
                .unwrap_or_else(|error| panic!("{file} cannot be read: {error}"));
            for (line, what) in hidden_forms(&text) {
                report.push(format!("{file}:{line}: {what}"));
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
        assert_eq!(written_forms("/* WrittenForm::Paren /* nested */ */ x"), 0);
        assert_eq!(written_forms(r#"let s = "WrittenForm::Paren";"#), 0);
        assert_eq!(
            written_forms(r#"let s = (b"WrittenForm::Paren", b'"'); WrittenForm::Call"#),
            1
        );
        assert_eq!(written_forms(r##"let s = r#"WrittenForm::Paren"#;"##), 0);
        assert_eq!(written_forms("let c = '\"'; WrittenForm::Paren"), 1);
        assert_eq!(
            written_forms("fn f<'a>(x: &'a WrittenForm) { WrittenForm::Paren }"),
            1
        );
    }

    /// Spacing and line breaks do not hide a read from the count.
    #[test]
    fn the_count_reads_paths_across_spacing() {
        assert_eq!(written_forms("WrittenForm :: Paren"), 1);
        assert_eq!(written_forms("WrittenForm\n    ::Paren"), 1);
        assert_eq!(written_forms("WrittenForm:: /* tag */ Paren"), 1);
        assert_eq!(written_forms("crate::body::WrittenForm::Paren"), 1);
        assert_eq!(written_forms("MyWrittenForm::Paren"), 0);
    }

    /// An import of a tag, a rename, an alias, a constant or an `impl`
    /// is found however it is spaced or grouped.
    #[test]
    fn the_check_finds_a_hidden_written_form() {
        let tag = "an import of a `WrittenForm` tag";
        let rename = "a rename of `WrittenForm`";
        assert_eq!(hidden_forms("use crate::body::WrittenForm::*;"), [(1, tag)]);
        assert_eq!(
            hidden_forms("use crate::body::WrittenForm::{Paren, Call};"),
            [(1, tag)]
        );
        assert_eq!(
            hidden_forms("use crate::body::WrittenForm::Paren;"),
            [(1, tag)]
        );
        assert_eq!(
            hidden_forms("use crate::body::{\n    Term,\n    WrittenForm :: Paren,\n};"),
            [(3, tag)]
        );
        assert_eq!(
            hidden_forms("use crate::body::WrittenForm as Form;"),
            [(1, rename)]
        );
        assert_eq!(
            hidden_forms("use crate::body::WrittenForm\n    as Form;"),
            [(1, rename)]
        );
        assert_eq!(
            hidden_forms("use crate::body::{Term, WrittenForm as Form};"),
            [(1, rename)]
        );
        assert_eq!(
            hidden_forms("type Form = crate::body::WrittenForm;"),
            [(1, "an alias of `WrittenForm`")]
        );
        assert_eq!(
            hidden_forms("const PAREN: WrittenForm = WrittenForm::Paren;"),
            [
                (1, "a constant naming `WrittenForm`"),
                (1, "a constant naming `WrittenForm`")
            ]
        );
        assert_eq!(
            hidden_forms("impl Trait for\nWrittenForm {}"),
            [(2, "an `impl` of `WrittenForm`")]
        );
        assert!(hidden_forms("use crate::body::{Term, WrittenForm};").is_empty());
        assert!(
            hidden_forms("fn f(form: WrittenForm) -> bool { form == WrittenForm::Paren }")
                .is_empty()
        );
        assert!(hidden_forms("const fn f() -> WrittenForm { WrittenForm::Paren }").is_empty());
        assert!(hidden_forms("// use crate::body::WrittenForm::*;").is_empty());
        assert!(
            hidden_forms("fn name(self) -> &'static str { x }\nfn f() -> WrittenForm { y }")
                .is_empty()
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
