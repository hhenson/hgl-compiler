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
    // Slice 5 (#1441), family 1: shared typing infrastructure.
    "values.rs",
    "values/modes.rs",
    "values/fit.rs",
];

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
    ".site_of(",
    ".site_in_file(",
    "locate_node",
    "locate_site",
    "node_of_use",
    ".written_node(",
    ".written_site(",
    ".node_at(",
    ".syntax_of(",
    ".use_of(",
    "bridge.files",
    "bridge.owners",
];

/// The one use of the parser a converted file may make: its reader of a
/// documentation comment's text layout (SDOC-2, SDOC-3), which reads
/// text and no tree.
const ALLOWED: &[&str] = &["use hgl_parser::documentation::Comment;"];

/// The forbidden words of one file's code, with their line numbers.
/// Comments are left out: a comment may name what the code does not use.
fn violations(text: &str) -> Vec<(usize, &'static str)> {
    let mut found = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let code = line.split("//").next().unwrap_or("").trim();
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
