//! Whether a library has documentation tests, from its comments as rustdoc
//! reads them (#5379). Where that cannot be told, it has some.

use std::fs;
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag};

/// The words after a fence with which rustdoc still takes the code for Rust.
/// It also takes `ignore-…`, `edition…`, the code of an error and a class.
const RUST: [&str; 6] = [
    "compile_fail",
    "no_run",
    "rust",
    "should_panic",
    "standalone_crate",
    "test_harness",
];

/// Whether a Rust file below `folder` has a documentation test.
pub(super) fn any_below(folder: &Path) -> bool {
    walkdir::WalkDir::new(folder).into_iter().any(|entry| {
        let Ok(entry) = entry else {
            return true;
        };
        if entry.path().extension().is_none_or(|end| end != "rs") {
            return false;
        }
        match fs::read_to_string(entry.path()) {
            Ok(text) => any_in(&text),
            Err(_) => true,
        }
    })
}

fn any_in(source: &str) -> bool {
    // The lexer gives each comment of documentation as its attribute.
    source.parse::<TokenStream>().map_or(true, any_of)
}

/// Look through tokens, and so into what a macro is given too.
fn any_of(tokens: TokenStream) -> bool {
    let mut documentation = String::new();
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        if !is_mark(Some(&token), '#') {
            // Here the attributes of one item end.
            if compiles(&std::mem::take(&mut documentation)) {
                return true;
            }
            if let TokenTree::Group(group) = token
                && any_of(group.stream())
            {
                return true;
            }
            continue;
        }
        if is_mark(tokens.peek(), '!') {
            tokens.next();
        }
        let given = match tokens.peek() {
            Some(TokenTree::Group(group)) if group.delimiter() == Delimiter::Bracket => {
                attribute(group.stream())
            }
            _ => continue,
        };
        tokens.next();
        match given {
            Attribute::Documentation(text) => {
                documentation.push_str(&text);
                documentation.push('\n');
            }
            Attribute::Unknown => return true,
            Attribute::Other => {}
        }
    }
    compiles(&documentation)
}

fn is_mark(token: Option<&TokenTree>, mark: char) -> bool {
    matches!(token, Some(TokenTree::Punct(found)) if found.as_char() == mark)
}

enum Attribute {
    Documentation(String),
    /// Documentation that a macro, a file or a `cfg` decides.
    Unknown,
    Other,
}

fn attribute(tokens: TokenStream) -> Attribute {
    let parts: Vec<_> = tokens.into_iter().collect();
    let gives = |parts: &[TokenTree]| {
        matches!(&parts[0], TokenTree::Ident(name) if name == "doc") && is_mark(parts.get(1), '=')
    };
    match parts.as_slice() {
        [TokenTree::Ident(name), TokenTree::Group(given)] if name == "cfg_attr" => {
            let given: Vec<_> = given.stream().into_iter().collect();
            if given.windows(2).any(gives) {
                Attribute::Unknown
            } else {
                Attribute::Other
            }
        }
        [_, _, TokenTree::Literal(text)] if gives(&parts) => {
            syn::parse_str::<syn::LitStr>(&text.to_string()).map_or(Attribute::Unknown, |text| {
                Attribute::Documentation(without_stars(&text.value()))
            })
        }
        [_, ..] if gives(&parts) => Attribute::Unknown,
        _ => Attribute::Other,
    }
}

/// The text of a block comment without the `*` that begins each line.
fn without_stars(text: &str) -> String {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or_default();
    let rest: Vec<_> = lines.map(str::trim_start).collect();
    if rest.is_empty()
        || !rest
            .iter()
            .all(|line| line.is_empty() || line.starts_with('*'))
    {
        return text.to_owned();
    }
    let rest = rest.into_iter().map(|line| line.trim_start_matches('*'));
    [first]
        .into_iter()
        .chain(rest)
        .collect::<Vec<_>>()
        .join("\n")
}

/// Whether rustdoc compiles a code block of `documentation`.
fn compiles(documentation: &str) -> bool {
    // It first takes away the indentation that all the lines have.
    let lines = || documentation.lines();
    let indent = |line: &str| line.len() - line.trim_start().len();
    let shared = lines()
        .filter(|line| !line.trim().is_empty())
        .map(indent)
        .min()
        .unwrap_or_default();
    let text: Vec<_> = lines()
        .map(|line| line.get(shared..).unwrap_or_default())
        .collect();
    Parser::new(&text.join("\n")).any(|event| match event {
        Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => true,
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => is_rust(&info),
        _ => false,
    })
}

fn is_rust(info: &str) -> bool {
    let words = || info.split([',', ' ', '\t']).filter(|word| !word.is_empty());
    let known = |word: &str| {
        RUST.contains(&word)
            || word.starts_with(['{', '.'])
            || word.starts_with("ignore")
            || word.starts_with("edition")
            || word.strip_prefix('E').is_some_and(|code| {
                code.len() == 4 && code.bytes().all(|digit| digit.is_ascii_digit())
            })
    };
    words().all(known) || words().any(|word| word == "rust")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_way_to_write_a_documentation_test_is_found() {
        for text in [
            "/// ```\n/// f();\n/// ```\nfn f() {}",
            "    //! ```compile_fail,E0277\n    //! f();\n",
            "/// ~~~rust\n/// f();\n/// ~~~\nfn f() {}",
            "/// ```no_run\n/// f();\n/// ```\nfn f() {}",
            "/// A call:\n///\n///     f();\nfn f() {}",
            "/** A call.\n\n```\nf();\n```\n*/\nfn f() {}",
            "/**\n * A call.\n *\n * ~~~\n * f();\n * ~~~\n */\nfn f() {}",
            "/*! ~~~\nf();\n~~~ */",
            "#[doc = \"```\"]\n#[inline]\n#[doc = \"f();\"]\n#[doc = \"```\"]\nfn f() {}",
            "#[doc = include_str!(\"f.md\")]\nfn f() {}",
            "#[cfg_attr(unix, doc = \"```\")]\nfn f() {}",
            "made! { /// ```\n /// f();\n /// ```\n fn f(); }",
            "macro_rules! m { ($d:expr) => { #[doc = $d] fn f() {} }; }",
            "fn f( {",
        ] {
            assert!(any_in(text), "{text}");
        }
    }

    #[test]
    fn other_comments_and_code_are_no_documentation_test() {
        for text in [
            "/// ```text\n/// a --> b\n/// ```\nfn f() {}",
            "/// ~~~hgl\n/// module m\n/// ~~~\nfn f() {}",
            "/// * one\n///   and more of it\n///\n///   also of one\nfn f() {}",
            "/** Words.\n * * a list\n */\nfn f() {}",
            "// ```\n// f();\n// ```\nfn f() {}",
            "#[doc(hidden)]\n#[cfg_attr(unix, doc(hidden))]\nfn f() {}",
            "const TEXT: &str = \"/// ```\";",
        ] {
            assert!(!any_in(text), "{text}");
        }
    }
}
