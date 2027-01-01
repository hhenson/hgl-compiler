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

/// Whether a path of the repository is Rust source in `crates/*/src`. A crate
/// elsewhere, as under `runtime/`, gets no unit tests from this group.
pub(super) fn in_src(path: &Path) -> bool {
    let mut parts = path.iter();
    parts.next().is_some_and(|part| part == "crates")
        && parts.nth(1).is_some_and(|part| part == "src")
        && path.extension().is_some_and(|extension| extension == "rs")
}

/// Whether a change touches more than the tests written in the file: whether
/// the lines outside test items differ before and after it. So a function
/// that becomes a test, or stops being one, counts as source. Text that is no
/// sequence of Rust tokens does too, so a doubt adds tests.
pub(super) fn edits_source(text: &str, hunks: &[Hunk]) -> bool {
    let Some(before) = before(text, hunks) else {
        return true;
    };
    match (source_lines(&before), source_lines(text)) {
        (Some(before), Some(after)) => before != after,
        _ => true,
    }
}

/// The file as it was: each hunk's lines replaced by those that it removed.
fn before(text: &str, hunks: &[Hunk]) -> Option<String> {
    let lines: Vec<_> = text.split_inclusive('\n').collect();
    let mut before = String::new();
    let mut next = 0;
    for hunk in hunks {
        // A hunk that wrote nothing names the line before it.
        let start = hunk.start.checked_sub(usize::from(hunk.count != 0))?;
        before.extend(lines.get(next..start)?.iter().copied());
        // The file's last line can lack its end.
        if !before.is_empty() && !before.ends_with('\n') {
            before.push('\n');
        }
        before.push_str(&hunk.removed);
        next = start + hunk.count;
    }
    before.extend(lines.get(next..)?.iter().copied());
    Some(before)
}

/// The lines outside test items, without the blank ones between tokens. A
/// blank line within a literal is part of its value and stays (#5545). None
/// where the text is not a sequence of Rust tokens.
fn source_lines(text: &str) -> Option<Vec<&str>> {
    let tokens: TokenStream = text.parse().ok()?;
    let mut literals = Vec::new();
    long_literals(tokens.clone(), &mut literals);
    let mut tests = Vec::new();
    test_items(tokens, &mut tests);
    let within = |items: &[RangeInclusive<usize>], line| items.iter().any(|i| i.contains(&line));
    let lines = text.lines().enumerate().filter(|(index, line)| {
        let number = index + 1;
        (!line.trim().is_empty() || within(&literals, number)) && !within(&tests, number)
    });
    Some(lines.map(|(_, line)| line).collect())
}

/// Find the lines of each literal that spans more than one. The text of a doc
/// comment is a literal too.
fn long_literals(tokens: TokenStream, found: &mut Vec<RangeInclusive<usize>>) {
    for token in tokens {
        match token {
            TokenTree::Group(group) => long_literals(group.stream(), found),
            TokenTree::Literal(literal) => {
                let span = literal.span();
                let (start, end) = (span.start().line, span.end().line);
                if start != end {
                    found.push(start..=end);
                }
            }
            _ => {}
        }
    }
}

/// Find the lines of each item marked `#[test]` or `#[cfg(test)]`, with its
/// other attributes. Read tokens and not syntax, so that a method or an item in
/// a macro is found in the same way. An item ends at its first `;` or `{}`.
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

/// The changed modules of each library or binary of the pack, by its index, and
/// of each program that holds unit tests of the crate (#5601).
/// None are named where no changed file is in a module that the walk could
/// follow: the tests of the program then keep the order of the listing.
pub(super) fn changed_modules(
    source: &Path,
    pack: &Pack,
    files: &ChangedFiles,
) -> BTreeMap<usize, Vec<Vec<String>>> {
    let mut changed = BTreeMap::new();
    let mut owned = BTreeSet::new();
    let mut unresolved = Vec::new();
    for (index, program) in pack.programs.iter().enumerate() {
        if !matches!(program.kind.as_str(), "lib" | "bin")
            || !program.crate_dir.starts_with("crates")
        {
            continue;
        }
        let krate = source.join(&program.crate_dir);
        let src = krate.join("src");
        let edited: Vec<_> = files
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
        let modules = selection::known_modules(source, &krate.join(root));
        let mut near = Vec::new();
        for path in &edited {
            if let Some(module) = modules.files.get(*path) {
                owned.insert(*path);
                if !module.test {
                    near.push(module.path.clone());
                }
            }
        }
        if !near.is_empty() {
            changed.insert(index, near);
        }
        if let Some(error) = modules.error {
            eprintln!("{}: not all its modules are known: {error}", program.id());
            unresolved.push((index, edited));
        }
    }
    // Another program of the crate can own each of the files.
    for (index, edited) in unresolved {
        if edited.iter().any(|path| !owned.contains(path)) {
            changed.entry(index).or_default();
        }
    }
    // A program of unit tests names its modules as the crate's source does, so
    // it takes the places of the changes from the crate's own programs.
    for (index, program) in pack.programs.iter().enumerate() {
        if program.kind != "test"
            || !selection::holds_unit_tests(&program.crate_dir, Path::new(&program.label))
        {
            continue;
        }
        let of_crate: Vec<_> = changed
            .iter()
            .filter(|(unit, _)| pack.programs[**unit].crate_dir == program.crate_dir)
            .map(|(_, near)| near.clone())
            .collect();
        if !of_crate.is_empty() {
            changed.insert(index, of_crate.concat());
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
    use crate::test_pack::{Program, changed::ChangedFile};
    use std::fs;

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

    /// Replace `count` lines from line `at`, and say whether that edits source.
    fn replaces(text: &str, at: usize, count: usize, new: &str) -> bool {
        let lines: Vec<_> = text.split_inclusive('\n').collect();
        let written = new.lines().count();
        let hunk = Hunk {
            start: if written == 0 { at - 1 } else { at },
            count: written,
            removed: lines[at - 1..at - 1 + count].concat(),
        };
        let (head, tail) = (lines[..at - 1].concat(), lines[at - 1 + count..].concat());
        let after = format!("{head}{new}{tail}");
        assert_eq!(before(&after, std::slice::from_ref(&hunk)).unwrap(), text);
        edits_source(&after, &[hunk])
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
        for (at, count, new, expected) in [
            (1, 1, "fn f() { g() }\n", true),
            (1, 0, "fn g() {}\n", true),
            (1, 1, "", true),
            (2, 0, "\n#[test]\nfn new() {}\n", false),
            (3, 1, "/// Helps much.\n", false),
            (5, 1, "fn help() { f() }\n", false),
            (8, 1, "    #[cfg(test)]\n", false),
            (10, 1, "    fn method() { f() }\n", true),
            // The whole module goes, with the blank line before it.
            (12, 8, "", false),
            (15, 1, "", false),
            (18, 1, "    fn works() { f() }\n", false),
            // What was source becomes a test, and the reverse.
            (7, 0, "#[cfg(test)]\n", true),
            (4, 1, "", true),
            (1, 1, "fn open( {\n", true),
        ] {
            assert_eq!(replaces(text, at, count, new), expected, "{at}: {new:?}");
        }
        // The first attribute of a test that stands by itself.
        let text = "#[cfg(unix)]\n#[test]\nfn a() {}\nfn f() {}\n";
        assert!(!replaces(text, 1, 1, "#[cfg(windows)]\n"));
        assert!(!replaces(text, 1, 1, ""));
        assert!(replaces(text, 2, 1, ""));
        // A test's own field hides no field after it, and a comma ends no function.
        let text = "struct A {\n    #[cfg(test)]\n    pub a: u8,\n    b: u8,\n}\n\
                    #[cfg(test)]\nfn f<A, B>(\n) {}\n";
        assert!(!replaces(text, 3, 1, "    pub a: u16,\n"));
        assert!(replaces(text, 4, 1, "    b: u16,\n"));
        assert!(!replaces(text, 7, 1, "fn f<A, C>(\n"));
    }

    /// #5545: a blank line is part of a string's value, but not of the code.
    #[test]
    fn a_blank_line_within_a_literal_is_source() {
        let text = "\
fn f() -> String {
    format!(
        r#\"set -eu

exit 0\"#
    )
}

#[cfg(test)]
const T: &str = \"a
b\";
";
        for (at, count, new, expected) in [
            // Beside the literal's blank line, without it and in its place.
            (4, 0, "\n", true),
            (4, 1, "", true),
            (4, 1, "  \n", true),
            // Before the literal, after it and between items.
            (3, 0, "\n", false),
            (6, 0, "\n", false),
            (8, 1, "", false),
            // Within a literal of a test.
            (11, 0, "\n", false),
        ] {
            assert_eq!(replaces(text, at, count, new), expected, "{at}: {new:?}");
        }
    }

    /// A module that the walk cannot follow leaves the crate its tests, and
    /// the other modules their places.
    #[test]
    fn a_program_with_unknown_modules_keeps_its_tests() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        let src = source.join("crates/sample/src");
        fs::create_dir_all(&src)?;
        fs::write(
            src.join("lib.rs"),
            "#[cfg_attr(unix, path = \"a.rs\")]\nmod odd;\nmod values;\n\
             #[cfg(test)]\nmod helpers;\n#[cfg(test)]\nmod both;\n\
             #[path = \"both.rs\"]\nmod again;",
        )?;
        for name in ["a.rs", "values.rs", "helpers.rs", "both.rs"] {
            fs::write(src.join(name), "pub fn f() {}")?;
        }
        fs::write(src.join("main.rs"), "fn main() {}")?;
        let program = |kind: &str, root: &str| Program {
            crate_dir: "crates/sample".into(),
            kind: kind.into(),
            label: format!("unittests {root}"),
            path: kind.into(),
        };
        let pack = Pack {
            kind: crate::test_pack::Kind::Full,
            programs: vec![program("bin", "src/main.rs"), program("lib", "src/lib.rs")],
        };
        let values = || vec![vec!["values".to_owned()]];
        for (paths, expected) in [
            (&["values.rs"][..], Some((1, values()))),
            (&["main.rs"][..], Some((0, vec![Vec::new()]))),
            // The file of the module that the walk could not follow.
            (&["a.rs"][..], Some((1, Vec::new()))),
            (&["a.rs", "values.rs"][..], Some((1, values()))),
            // A module of tests alone is no source of the crate.
            (&["helpers.rs"][..], None),
            // One that is also compiled outside the tests is.
            (&["both.rs"][..], Some((1, vec![vec!["again".to_owned()]]))),
        ] {
            let files: ChangedFiles = paths
                .iter()
                .map(|path| {
                    let file = ChangedFile {
                        edits_source: true,
                        ..ChangedFile::default()
                    };
                    (src.join(path), file)
                })
                .collect();
            let changed = changed_modules(&source, &pack, &files);
            assert_eq!(changed, BTreeMap::from_iter(expected), "{paths:?}");
        }
        Ok(())
    }

    /// #5601: the tests in the program `lower` are as near to a change of the
    /// source as those in the library, for a nested module too.
    #[test]
    fn a_program_of_unit_tests_takes_the_places_of_the_source() -> Result<()> {
        let root = tempfile::tempdir()?;
        let source = root.path().canonicalize()?;
        for (krate, both) in [("crates/hgl_lower", true), ("crates/sample", false)] {
            let src = source.join(krate).join("src");
            fs::create_dir_all(&src)?;
            fs::write(src.join("lib.rs"), "mod meshes;\nmod services;")?;
            fs::write(src.join("meshes.rs"), "pub fn f() {}")?;
            fs::create_dir_all(src.join("services"))?;
            fs::write(src.join("services.rs"), "mod flow;")?;
            fs::write(src.join("services/flow.rs"), "pub fn f() {}")?;
            let program = |kind: &str, label: &str| Program {
                crate_dir: krate.into(),
                kind: kind.into(),
                label: label.into(),
                path: label.into(),
            };
            let pack = Pack {
                kind: crate::test_pack::Kind::Full,
                programs: vec![
                    program("test", "tests/lower/main.rs"),
                    program("lib", "unittests src/lib.rs"),
                    program("test", "tests/whole.rs"),
                ],
            };
            for (path, module, edits_source) in [
                ("meshes.rs", &["meshes"][..], true),
                ("meshes.rs", &["meshes"][..], false),
                ("services/flow.rs", &["services", "flow"][..], true),
            ] {
                let file = ChangedFile {
                    edits_source,
                    ..ChangedFile::default()
                };
                let files = ChangedFiles::from_iter([(src.join(path), file)]);
                let near = vec![
                    module
                        .iter()
                        .map(|&name| name.to_owned())
                        .collect::<Vec<_>>(),
                ];
                let mut expected = BTreeMap::new();
                if edits_source {
                    expected.insert(1, near.clone());
                }
                if edits_source && both {
                    expected.insert(0, near);
                }
                let changed = changed_modules(&source, &pack, &files);
                assert_eq!(changed, expected, "{krate} {path} {edits_source}");
            }
        }
        // The names as `tests/lower/` has them: a change of `services/flow.rs`.
        let changed = [["services", "flow"].map(String::from).to_vec()];
        for (name, expected) in [
            ("services::flow::a", 0),
            ("services::plans::a", 1),
            ("meshes::a", usize::MAX),
        ] {
            assert_eq!(distance(name, &changed), expected, "{name}");
        }
        Ok(())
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
