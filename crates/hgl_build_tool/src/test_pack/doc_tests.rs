//! Whether a library has documentation tests, from its comments as rustdoc
//! reads them, and which other files its documentation takes in (#5379). Where
//! that cannot be told, it has some, and any change can be one of them.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd};

use crate::includes::{self, plain};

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

/// The folders by which the file is found that a source includes.
#[derive(Clone, Copy)]
struct Place<'a> {
    /// The source's own.
    beside: &'a Path,
    /// The package's.
    folder: &'a Path,
}

/// Whether one of the Rust `files` of the package in `folder` has a documentation
/// test, written there or in a file that its documentation includes.
pub(super) fn any_of_files(folder: &Path, files: &BTreeSet<PathBuf>) -> bool {
    files.iter().any(|file| {
        let (Some(beside), Ok(text)) = (file.parent(), fs::read_to_string(file)) else {
            return true;
        };
        any_in(&text, Place { beside, folder })
    })
}

/// The files that `include_str!` puts into the documentation of a library with
/// the Rust sources `files`, in the package's `folder`. None where one of them
/// cannot be told.
pub(super) fn included(folder: &Path, files: &BTreeSet<PathBuf>) -> Option<BTreeSet<PathBuf>> {
    // Most files have neither, and need no lexer.
    static CANDIDATE: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r#"\bdoc\s*=\s*[^\s"]|\binclude_str\b"#).unwrap()
    });
    let mut found = Included::default();
    for file in files {
        let text = fs::read_to_string(file).ok()?;
        if CANDIDATE.is_match(&text) {
            let tokens = text.parse::<TokenStream>().ok()?;
            let beside = file.parent()?;
            found.gather(tokens, false, Place { beside, folder });
        }
    }
    if found.decided {
        if found.unknown {
            return None;
        }
        found.files.append(&mut found.given);
    }
    Some(found.files)
}

/// What the sources of a library include where documentation can take it.
#[derive(Default)]
struct Included {
    /// The files that an attribute of documentation names.
    files: BTreeSet<PathBuf>,
    /// Some documentation is made by a macro, which can take what it is given.
    decided: bool,
    given: BTreeSet<PathBuf>,
    /// A macro is given a file that cannot be told.
    unknown: bool,
}

impl Included {
    /// `given` holds in documentation that a macro makes and in what any macro is
    /// given, which can make documentation of it. Elsewhere a text is none.
    fn gather(&mut self, tokens: TokenStream, given: bool, place: Place) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            let TokenTree::Group(group) = token else {
                continue;
            };
            let before = |back: usize| at.checked_sub(back).map(|at| &tokens[at]);
            let inner = is_mark(before(1), '!');
            if group.delimiter() == Delimiter::Bracket
                && (is_mark(before(1), '#') || inner && is_mark(before(2), '#'))
            {
                let texts = match attribute(group.stream(), place) {
                    Attribute::Documentation(text) => vec![text],
                    Attribute::Conditional(texts) => texts,
                    Attribute::Other => Vec::new(),
                };
                let mut made = false;
                for text in texts {
                    match text {
                        Text::Written(_) => {}
                        Text::Included(file) => {
                            self.files.insert(file);
                        }
                        Text::Unknown => made = true,
                    }
                }
                if made {
                    self.decided = true;
                    self.gather(group.stream(), true, place);
                }
                continue;
            }
            let called = match before(2) {
                Some(TokenTree::Ident(name)) if inner => Some(plain(name)),
                _ => None,
            };
            if called.as_deref() == Some("include_str") {
                if given {
                    match included_file(group.stream(), place) {
                        Some(file) => {
                            self.given.insert(file);
                        }
                        None => self.unknown = true,
                    }
                }
                continue;
            }
            self.gather(group.stream(), given || called.is_some(), place);
        }
    }
}

/// The file that `include_str!` reads with what it is `given`, or none where
/// that cannot be told or the build script writes it.
fn included_file(given: TokenStream, place: Place) -> Option<PathBuf> {
    let given = includes::included(given)?;
    let from = match given.base {
        includes::Base::Beside => place.beside,
        includes::Base::Package => place.folder,
        includes::Base::Out => return None,
    };
    let mut file = PathBuf::new();
    for part in from.join(given.path).components() {
        match part {
            Component::ParentDir => {
                file.pop();
            }
            Component::CurDir => {}
            part => file.push(part),
        }
    }
    Some(file)
}

fn any_in(source: &str, place: Place) -> bool {
    // The lexer gives each comment of documentation as its attribute.
    let tokens = source.parse::<TokenStream>();
    tokens.map_or(true, |tokens| any_of(tokens, place))
}

/// Look through tokens, and so into what a macro is given too.
fn any_of(tokens: TokenStream, place: Place) -> bool {
    let mut documentation = String::new();
    let mut tokens = tokens.into_iter().peekable();
    while let Some(token) = tokens.next() {
        if !is_mark(Some(&token), '#') {
            // Here the attributes of one item end.
            if compiles(&std::mem::take(&mut documentation)) {
                return true;
            }
            if let TokenTree::Group(group) = token
                && any_of(group.stream(), place)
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
                attribute(group.stream(), place)
            }
            _ => continue,
        };
        tokens.next();
        match given {
            Attribute::Documentation(text) => {
                let Some(text) = text.read() else {
                    return true;
                };
                documentation.push_str(&text);
                documentation.push('\n');
            }
            Attribute::Conditional(texts) if texts.is_empty() => {}
            // It is read apart, as the documentation can be without it. That is
            // no answer where a block goes on from the one into the other. A
            // paragraph stands for it: beside one, indented lines are code.
            Attribute::Conditional(texts) => {
                let has_none = |text: Text| {
                    let text = text.read();
                    text.is_some_and(|text| is_closed(&text) && !compiles(&format!("x\n\n{text}")))
                };
                if !is_closed(&documentation) || !texts.into_iter().all(has_none) {
                    return true;
                }
                documentation.push_str("\n\nx\n\n");
            }
            Attribute::Other => {}
        }
    }
    compiles(&documentation)
}

fn is_mark(token: Option<&TokenTree>, mark: char) -> bool {
    matches!(token, Some(TokenTree::Punct(found)) if found.as_char() == mark)
}

/// One text of documentation.
enum Text {
    Written(String),
    Included(PathBuf),
    /// A macro makes it, or includes a file that cannot be told.
    Unknown,
}

impl Text {
    fn read(self) -> Option<String> {
        match self {
            Self::Written(text) => Some(text),
            Self::Included(file) => fs::read_to_string(file).ok(),
            Self::Unknown => None,
        }
    }
}

enum Attribute {
    Documentation(Text),
    /// What a `cfg_attr` gives of documentation.
    Conditional(Vec<Text>),
    Other,
}

fn attribute(tokens: TokenStream, place: Place) -> Attribute {
    let parts: Vec<_> = tokens.into_iter().collect();
    match parts.as_slice() {
        [TokenTree::Ident(name), TokenTree::Group(given)] if name == "cfg_attr" => {
            let given: Vec<_> = given.stream().into_iter().collect();
            let mut texts = Vec::new();
            // The condition comes first.
            for part in given.split(|token| is_mark(Some(token), ',')).skip(1) {
                match attribute(part.iter().cloned().collect(), place) {
                    Attribute::Documentation(text) => texts.push(text),
                    Attribute::Conditional(inner) => texts.extend(inner),
                    Attribute::Other if gives_within(part) => texts.push(Text::Unknown),
                    Attribute::Other => {}
                }
            }
            Attribute::Conditional(texts)
        }
        [_, _, value @ ..] if gives(&parts) => Attribute::Documentation(text(value, place)),
        _ => Attribute::Other,
    }
}

/// The text that `value` is after `doc =`.
fn text(value: &[TokenTree], place: Place) -> Text {
    match value {
        [TokenTree::Literal(text)] => syn::parse_str::<syn::LitStr>(&text.to_string())
            .map_or(Text::Unknown, |text| {
                Text::Written(without_stars(&text.value()))
            }),
        [.., TokenTree::Ident(name), mark, TokenTree::Group(given)]
            if plain(name) == "include_str" && is_mark(Some(mark), '!') =>
        {
            included_file(given.stream(), place).map_or(Text::Unknown, Text::Included)
        }
        _ => Text::Unknown,
    }
}

/// Whether `parts` begin with `doc =`.
fn gives(parts: &[TokenTree]) -> bool {
    matches!(&parts[0], TokenTree::Ident(name) if name == "doc") && is_mark(parts.get(1), '=')
}

/// Whether `doc =` is anywhere in `tokens`, as where a macro repeats it.
fn gives_within(tokens: &[TokenTree]) -> bool {
    tokens.windows(2).any(gives)
        || tokens.iter().any(|token| {
            matches!(token, TokenTree::Group(group)
                if gives_within(&group.stream().into_iter().collect::<Vec<_>>()))
        })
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
    Parser::new(&unindented(documentation)).any(|event| match event {
        Event::Start(Tag::CodeBlock(CodeBlockKind::Indented)) => true,
        Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) => is_rust(&info),
        _ => false,
    })
}

/// Whether no block of `documentation` takes in what follows it.
fn is_closed(documentation: &str) -> bool {
    let text = format!("{}\n\n# Next", unindented(documentation));
    matches!(
        Parser::new(&text).last(),
        Some(Event::End(TagEnd::Heading(_)))
    )
}

/// Without the indentation that all the lines have, as rustdoc reads it.
fn unindented(documentation: &str) -> String {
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
    text.join("\n")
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

    fn any(source: &str) -> bool {
        let here = Path::new("");
        let place = Place {
            beside: here,
            folder: here,
        };
        any_in(source, place)
    }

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
            "#[cfg_attr(unix, cfg_attr(unix, doc = \"```\"))]\nfn f() {}",
            "#[cfg_attr(unix, doc = \"    f();\", doc(hidden))]\nfn f() {}",
            "#[cfg_attr(unix, doc = \"Example:\\n\\n\")]\n#[doc = \"    f();\"]\nfn f() {}",
            "#[doc = \"    f();\"]\n#[cfg_attr(unix, doc = \"An example.\")]\nfn f() {}",
            "/// ~~~text\n#[cfg_attr(unix, doc = \"~~~\")]\n/// ~~~\nfn f() {}",
            "macro_rules! m { ($($d:expr)*) => { #[cfg_attr(unix, $(doc = $d),*)] fn f() {} }; }",
            "made! { /// ```\n /// f();\n /// ```\n fn f(); }",
            "macro_rules! m { ($d:expr) => { #[doc = $d] fn f() {} }; }",
            "fn f( {",
        ] {
            assert!(any(text), "{text}");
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
            "#[doc(hidden)]\n#[cfg_attr(unix, cfg_attr(unix, doc(hidden)))]\nfn f() {}",
            "/// One.\n#[cfg_attr(unix, doc = \"~~~text\\na\\n~~~\")]\n/// Two.\nfn f() {}",
            "const TEXT: &str = \"/// ```\";",
        ] {
            assert!(!any(text), "{text}");
        }
    }

    /// A file that documentation includes is read as what is written there.
    #[test]
    fn an_included_file_has_a_test_where_its_text_has_one() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path();
        let place = Place {
            beside: &folder.join("src"),
            folder,
        };
        for (guide, expected) in [
            ("Words.\n\n* one\n* two\n", false),
            ("~~~text\na --> b\n~~~\n", false),
            ("Words.\n\n~~~\nf();\n~~~\n", true),
            ("Words.\n\n    f();\n", true),
        ] {
            fs::write(folder.join("guide.md"), guide).unwrap();
            for source in [
                "#![doc = include_str!(\"../guide.md\")]",
                "#![doc = ::core::include_str!(\"../guide.md\",)]",
                "#![doc = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/guide.md\"))]",
                "/// One.\n#[cfg_attr(unix, doc = include_str!(\"../guide.md\"))]\nfn f() {}",
            ] {
                assert_eq!(any_in(source, place), expected, "{source} {guide}");
            }
        }
        assert!(any_in("#![doc = include_str!(\"../gone.md\")]", place));
    }
}
