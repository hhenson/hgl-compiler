//! The third group of the changed-test plan (#5287): the unit tests of a crate
//! whose source changed, nearest first. It decides which changes count as
//! source and which library or binary owns a file. `changed.rs` lists the
//! tests and `runner.rs` starts them after the two groups of changed files.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ops::RangeInclusive;
use std::path::Path;

use proc_macro2::{Delimiter, TokenStream, TokenTree};

use super::{ChangedFiles, Hunk, Pack, Result};
use crate::test_pack::selection;

const DEFAULT_CASES: usize = 2_000;

/// The words that start an item or a statement, after any `pub`.
const ITEMS: &[&str] = &[
    "async",
    "const",
    "enum",
    "extern",
    "fn",
    "impl",
    "let",
    "macro_rules",
    "mod",
    "static",
    "struct",
    "trait",
    "type",
    "union",
    "unsafe",
    "use",
];

/// The most tests that the group may hold. Zero switches it off, here and in
/// the selection of a pull request's programs.
pub(in crate::test_pack) fn case_limit() -> Result<usize> {
    match env::var("HGL_CHANGED_CRATE_TESTS") {
        Ok(value) => value
            .parse()
            .map_err(|error| format!("HGL_CHANGED_CRATE_TESTS={value:?}: {error}").into()),
        Err(env::VarError::NotPresent) => Ok(DEFAULT_CASES),
        Err(error) => Err(error.into()),
    }
}

/// Whether a path of the repository is Rust source of a crate's `src`.
pub(super) fn in_src(path: &Path) -> bool {
    let mut parts = path.iter();
    parts.next().is_some_and(|part| part == "crates")
        && parts.nth(1).is_some_and(|part| part == "src")
        && path.extension().is_some_and(|extension| extension == "rs")
}

/// Whether a change touches more than the tests written in the file. Text that
/// is no Rust by itself counts as source, so a doubt adds tests.
pub(super) fn edits_source(text: &str, hunks: &[Hunk]) -> bool {
    let Some(tests) = test_lines(text) else {
        return true;
    };
    let lines: Vec<_> = text.lines().collect();
    hunks.iter().any(|hunk| {
        // The unchanged lines on either side. Within one test item, the
        // removed lines were of that item too.
        let (before, after) = hunk.around();
        if tests
            .iter()
            .any(|item| item.contains(&before) && item.contains(&after))
        {
            return false;
        }
        let added = (before + 1..after).any(|line| {
            let blank = lines
                .get(line - 1)
                .is_none_or(|text| text.trim().is_empty());
            !blank && !tests.iter().any(|item| item.contains(&line))
        });
        added || !only_tests(&hunk.removed)
    })
}

/// Whether every line that is not blank belongs to a test item.
fn only_tests(text: &str) -> bool {
    test_lines(text).is_some_and(|tests| {
        text.lines().enumerate().all(|(index, line)| {
            line.trim().is_empty() || tests.iter().any(|item| item.contains(&(index + 1)))
        })
    })
}

/// The lines of each item marked `#[test]` or `#[cfg(test)]`, with its other
/// attributes. None where the text is not a sequence of Rust tokens.
fn test_lines(text: &str) -> Option<Vec<RangeInclusive<usize>>> {
    let mut found = Vec::new();
    test_items(text.parse().ok()?, &mut found);
    Some(found)
}

/// Read tokens and not syntax, so that a method or an item in a macro is
/// found in the same way. An item ends at its first `;` or `{}`.
fn test_items(tokens: TokenStream, found: &mut Vec<RangeInclusive<usize>>) {
    let mut tokens = tokens.into_iter().peekable();
    // The first line of the attributes before an item, and whether one of
    // them makes it a test.
    let mut attributes: Option<(usize, bool)> = None;
    while let Some(token) = tokens.next() {
        if let TokenTree::Punct(mark) = &token
            && mark.as_char() == '#'
            && let Some(TokenTree::Group(group)) = tokens.peek()
            && group.delimiter() == Delimiter::Bracket
        {
            let test = syn::parse2::<syn::Meta>(group.stream())
                .is_ok_and(|meta| meta.path().is_ident("test") || selection::cfg_test(&meta));
            let (start, tests) = attributes.unwrap_or_else(|| (mark.span().start().line, false));
            attributes = Some((start, tests || test));
            tokens.next();
            continue;
        }
        let Some((start, true)) = attributes.take() else {
            if let TokenTree::Group(group) = token {
                test_items(group.stream(), found);
            }
            continue;
        };
        // A field, a variant and a match arm end at a comma. An item can have
        // one before its body, as in `fn f<A, B>() {}`.
        let mut item = None;
        let mut last = token;
        loop {
            let ends = match &last {
                TokenTree::Punct(mark) => {
                    mark.as_char() == ';' || (mark.as_char() == ',' && item != Some(true))
                }
                TokenTree::Group(group) => group.delimiter() == Delimiter::Brace,
                TokenTree::Ident(word) if item.is_none() && word != "pub" => {
                    item = Some(ITEMS.iter().any(|start| word == start));
                    false
                }
                _ => false,
            };
            if ends {
                break;
            }
            let Some(next) = tokens.next() else { break };
            last = next;
        }
        // `use a::{b, c};` has its semicolon after the braces.
        let semicolon =
            tokens.next_if(|next| matches!(next, TokenTree::Punct(mark) if mark.as_char() == ';'));
        let end = semicolon.unwrap_or(last).span().end().line;
        found.push(start..=end);
    }
}

/// The changed modules of each library or binary of the pack, by its index.
pub(super) fn changed_modules(
    source: &Path,
    pack: &Pack,
    files: &ChangedFiles,
) -> BTreeMap<usize, Vec<Vec<String>>> {
    let mut changed = BTreeMap::new();
    for (index, program) in pack.programs.iter().enumerate() {
        if !matches!(program.kind.as_str(), "lib" | "bin")
            || !program.crate_dir.starts_with("crates")
        {
            continue;
        }
        let krate = source.join(&program.crate_dir);
        let src = krate.join("src");
        let edited: BTreeSet<_> = files
            .iter()
            .filter(|(path, file)| file.edits_source && path.starts_with(&src))
            .map(|(path, _)| path)
            .collect();
        let Some(root) = program.label.strip_prefix("unittests ") else {
            continue;
        };
        if edited.is_empty() {
            continue;
        }
        match selection::modules(source, &krate.join(root)) {
            Ok(modules) => {
                let near: Vec<_> = edited
                    .into_iter()
                    .filter_map(|path| modules.get(path))
                    .filter(|module| !module.test)
                    .map(|module| module.path.clone())
                    .collect();
                if !near.is_empty() {
                    changed.insert(index, near);
                }
            }
            // The tests of the changed files still run.
            Err(error) => eprintln!("{}: no tests near the change: {error}", program.id()),
        }
    }
    changed
}

/// How many modules up from a changed one the test is found: zero within the
/// module, one within its parent. A test that shares only the crate is last.
pub(super) fn distance(name: &str, changed: &[Vec<String>]) -> usize {
    changed
        .iter()
        .map(|module| {
            let shared = module
                .iter()
                .zip(name.split("::"))
                .take_while(|(module, part)| module == part)
                .count();
            if shared == 0 {
                usize::MAX
            } else {
                module.len() - shared
            }
        })
        .min()
        .unwrap_or(usize::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearer_modules_come_first() {
        let changed = [["values", "calls", "lifts"].map(String::from).to_vec()];
        for (name, expected) in [
            ("values::calls::lifts::tests::a", 0),
            ("values::calls::tests::a", 1),
            ("values::calls::lifts_more::a", 1),
            ("values::tests::a", 2),
            ("types::calls::lifts::a", usize::MAX),
        ] {
            assert_eq!(distance(name, &changed), expected, "{name}");
        }
        // The crate's root is near to no test, and hides no nearer module.
        assert_eq!(distance("values::a", &[Vec::new()]), usize::MAX);
        let both = [Vec::new(), vec!["values".into()]];
        assert_eq!(distance("values::a", &both), 0);
    }

    #[test]
    fn a_change_of_the_written_tests_alone_edits_no_source() {
        let text = "\
fn f() {}

/// Helps.
#[cfg(test)]
fn help() {}

impl A {
    #[cfg(all(test, unix))]
    fn of_a_test() {}
    fn method() {}
}

#[cfg(test)]
mod tests {
    use super::{f, help};

    #[test]
    fn works() {}
}
";
        let hunk = |start, count, removed: &str| Hunk {
            start,
            count,
            removed: removed.into(),
        };
        for (hunk, expected) in [
            (hunk(1, 1, "fn f() { g() }\n"), true),
            (hunk(3, 3, ""), false),
            (hunk(8, 2, ""), false),
            (hunk(10, 1, ""), true),
            // The whole module is new, with the blank line before it.
            (hunk(12, 8, ""), false),
            (hunk(18, 1, "    fn worked() {}\n"), false),
            // Lines went from within the module, and from between two items.
            (hunk(15, 0, "    use std::fs;\n"), false),
            (hunk(1, 0, "fn g() {}\n"), true),
            (hunk(1, 0, "\n#[test]\nfn gone() {}\n"), false),
            (hunk(1, 0, "}\n"), true),
        ] {
            assert_eq!(
                edits_source(text, std::slice::from_ref(&hunk)),
                expected,
                "{hunk:?}"
            );
        }
        assert!(edits_source("fn open( {", &[hunk(1, 1, "")]));
        // A test's own field hides no field after it, and a comma ends no function.
        let text = "struct A {\n    #[cfg(test)]\n    pub a: u8,\n    b: u8,\n}\n\
                    #[cfg(test)]\nfn f<A, B>(\n) {}\n";
        for (line, expected) in [(3, false), (4, true), (7, false), (8, false)] {
            assert_eq!(edits_source(text, &[hunk(line, 1, "")]), expected, "{line}");
        }
    }

    #[test]
    fn only_rust_below_src_is_source() {
        assert!(in_src(Path::new("crates/a/src/b/c.rs")));
        for path in [
            "crates/a/tests/src/b.rs",
            "crates/a/src/b.txt",
            "runtime/a/src/b.rs",
        ] {
            assert!(!in_src(Path::new(path)), "{path}");
        }
    }
}
