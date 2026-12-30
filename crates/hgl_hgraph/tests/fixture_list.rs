//! Every `.hgl` file of the compiler that holds `eval` or `run` says why it
//! is here (hgl-compiler#1261, #2635).
//!
//! A `.hgl` file under `crates/` that holds an `eval` or a `run` is a
//! behaviour test: it asserts what a program observes when it runs. Those
//! belong in hgl_core's `tests/conformance`, not in the compiler. A file
//! that may still hold one carries its own mark, a comment line on its own:
//!
//! ```text
//! # eval-run: compiler, 12 tests: why this is a test of the compiler
//! ```
//!
//! The kind is `compiler` (how this compiler reaches a result) or `golden`
//! (the emitter's goldens), and the number is that of the file's `test`
//! declarations. There is no shared list, so two changes that each add a
//! fixture touch no file in common.
//!
//! The check fails when a `.hgl` file that holds `eval` or `run` has no
//! mark, or has more tests than its mark says. A count may fall: that needs
//! no edit. A new mark, or a raised count, is a line of the change, so a
//! reviewer sees it. A `runtime` or `language` test is not marked: it goes
//! to hgl_core.
//!
//! `eval` and `run` are found in the lexer's tokens, so a comment or a
//! string that merely says the word needs no mark.

use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::Diagnostics;
use hgl_lexer::{TokenKind, lex};
use hgl_source::SourceMap;

/// What a mark line begins with.
const MARK: &str = "# eval-run:";

/// What a fixture's mark says about it.
#[derive(Debug, PartialEq)]
struct Mark {
    /// The number of `test` declarations the file may hold.
    tests: usize,
    /// `compiler` or `golden`.
    kind: String,
    /// Why the file is a compiler or golden test.
    reason: String,
}

/// The repository's root: this crate sits at `crates/hgl_hgraph`.
fn repository_root() -> PathBuf {
    hgl_test_paths::path!("CARGO_MANIFEST_DIR").join("../..")
}

/// The path of `path` from `root`, with `/` separators so that the list is
/// the same on every platform.
fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .expect("a scanned path is under the root")
        .components()
        .map(|part| part.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Adds every `.hgl` file under `directory` to `found`.
fn walk(directory: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(directory).expect("the searched directory is readable") {
        let path = entry.expect("the directory entry is readable").path();
        if path.is_dir() {
            walk(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "hgl") {
            found.push(path);
        }
    }
}

/// The number of `test` declarations in `text`, if it holds an `eval` or a
/// `run`.
fn eval_run_and_tests(name: &str, text: &str) -> Option<usize> {
    let mut sources = SourceMap::new();
    let file = sources
        .add(name, text.to_string())
        .expect("the fixture is UTF-8 and not too large");
    let mut diagnostics = Diagnostics::new();
    let tokens = lex(&sources, file, &mut diagnostics);
    let mut holds_eval_or_run = false;
    let mut tests = 0;
    for token in &tokens {
        match token.kind {
            TokenKind::KwEval | TokenKind::KwRun => holds_eval_or_run = true,
            TokenKind::KwTest => tests += 1,
            _ => {}
        }
    }
    holds_eval_or_run.then_some(tests)
}

/// Reads what follows [`MARK`]: `KIND, N tests: REASON`.
fn parse_mark(rest: &str) -> Option<Mark> {
    // `?` gives up with `None` at the first part that is not there.
    let (kind, rest) = rest.trim().split_once(", ")?;
    let (count, reason) = rest.split_once(": ")?;
    let (tests, noun) = count.split_once(' ')?;
    let known = (kind == "compiler" || kind == "golden")
        && (noun == "test" || noun == "tests")
        && !reason.trim().is_empty();
    known.then_some(Mark {
        tests: tests.parse().ok()?,
        kind: kind.to_string(),
        reason: reason.trim().to_string(),
    })
}

/// `count` with a singular or plural `test`.
fn tests(count: usize) -> String {
    format!("{count} test{}", if count == 1 { "" } else { "s" })
}

/// What is wrong with the file `path`, whose text is `text`.
fn problems_of(path: &str, text: &str) -> Vec<String> {
    let Some(held) = eval_run_and_tests(path, text) else {
        return Vec::new();
    };
    let form = format!("`{MARK} compiler, {}: REASON` (or `golden`)", tests(held));
    // `lines` ends a line at LF or CRLF; a lone CR ends one too (LEX-2).
    let marks: Vec<&str> = text
        .lines()
        .flat_map(|line| line.split('\r'))
        .filter_map(|line| line.trim_start().strip_prefix(MARK))
        .collect();
    match marks[..] {
        [] => vec![format!(
            "{path} holds `eval` or `run` and has no mark: a behaviour or language test belongs in hgl_core's `tests/conformance`; a compiler or golden test says so on a line of its own, {form}"
        )],
        [rest] => match parse_mark(rest) {
            None => vec![format!(
                "{path}: its mark `{MARK}{rest}` is not of the form {form}"
            )],
            Some(mark) if held > mark.tests => vec![format!(
                "{path} now has {}, more than the {} its mark gives: a behaviour or language test belongs in hgl_core's `tests/conformance`; a raised count is an edit of the mark",
                tests(held),
                tests(mark.tests)
            )],
            Some(_) => Vec::new(),
        },
        _ => vec![format!("{path} has {} marks; a file has one", marks.len())],
    }
}

#[test]
fn eval_run_fixtures_are_marked() {
    let root = repository_root();
    let mut paths = Vec::new();
    walk(&root.join("crates"), &mut paths);
    paths.sort();
    assert!(!paths.is_empty(), "no fixture found");
    let problems: Vec<String> = paths
        .iter()
        .flat_map(|path| {
            let name = relative(&root, path);
            let text = fs::read_to_string(path)
                .unwrap_or_else(|error| panic!("could not read {name}: {error}"));
            problems_of(&name, &text)
        })
        .collect();
    assert!(problems.is_empty(), "\n{}", problems.join("\n"));
}

/// A fixture with one `eval` in its one test, then `last`.
fn fixture(last: &str) -> String {
    format!("module m\ntest one {{\n    eval(f)\n}}\n{last}")
}

#[test]
fn a_fixture_with_no_mark_is_refused() {
    let [problem] = &problems_of("a.hgl", &fixture(""))[..] else {
        panic!("one problem");
    };
    assert!(problem.contains("has no mark"), "{problem}");
    assert!(problem.contains("compiler, 1 test: REASON"), "{problem}");
    // A file that runs nothing needs none.
    assert_eq!(problems_of("a.hgl", "module m\n# eval and run\n"), [""; 0]);
}

#[test]
fn a_mark_gives_a_kind_a_count_and_a_reason() {
    for good in ["compiler, 1 test: why", "golden, 3 tests: why: and more"] {
        let text = fixture(&format!("{MARK} {good}\n"));
        assert_eq!(problems_of("a.hgl", &text), [""; 0], "{good}");
    }
    for bad in [
        "runtime, 1 test: why",
        "compiler, 1 test: ",
        "compiler, one test: why",
        "compiler: why",
    ] {
        let text = fixture(&format!("{MARK} {bad}\n"));
        assert_eq!(problems_of("a.hgl", &text).len(), 1, "{bad}");
    }
}

#[test]
fn a_raised_count_and_a_second_mark_are_refused() {
    let raised = fixture(&format!("{MARK} compiler, 0 tests: why\n"));
    let [problem] = &problems_of("a.hgl", &raised)[..] else {
        panic!("one problem");
    };
    assert!(problem.contains("more than the 0 tests"), "{problem}");
    let line = format!("{MARK} compiler, 1 test: why\n");
    let twice = fixture(&line.repeat(2));
    assert_eq!(problems_of("a.hgl", &twice).len(), 1);
}
