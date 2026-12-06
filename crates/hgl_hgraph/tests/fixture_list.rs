//! The checked-in list of the compiler's `.hgl` files that hold `eval` or
//! `run` (hgl-compiler#1261).
//!
//! A `.hgl` file under `crates/` that holds an `eval` or a `run` is a
//! behaviour test: it asserts what a program observes when it runs. Those
//! belong in hgl_core's `tests/conformance`, not in the compiler. The list
//! `ci/eval_run_fixtures.txt` names the files that may still hold one, with
//! the number of `test` declarations in each, and says on each line whether
//! the file is a `compiler` test (how this compiler reaches a result) or a
//! `golden` (the emitter's goldens).
//!
//! The check fails when a `.hgl` file that holds `eval` or `run` is not on
//! the list, or when a listed file has more tests than the list says. A
//! count may fall and a file may leave: neither needs an edit. Regenerate
//! the list with
//!
//! ```text
//! scripts/gather-eval-run-fixtures.sh
//! ```
//!
//! or with `HGL_UPDATE_FIXTURE_LIST=1 cargo test -p hgl_hgraph --test
//! fixture_list`. On an unchanged tree that changes nothing. A new entry,
//! or a raised count, is an edit of the list that gives the kind and the
//! reason on its line, so a reviewer sees it. A `runtime` or `language`
//! test is not added here: it goes to hgl_core.
//!
//! `eval` and `run` are found in the lexer's tokens, so a comment or a
//! string that merely says the word does not put a file on the list.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use hgl_diagnostics::Diagnostics;
use hgl_lexer::{TokenKind, lex};
use hgl_source::SourceMap;

/// The list, relative to this crate's directory. It is checked in beside
/// the target's other CI list.
const LIST: &str = "ci/eval_run_fixtures.txt";

/// The environment variable that rewrites the list instead of checking it.
const UPDATE: &str = "HGL_UPDATE_FIXTURE_LIST";

/// What the list says about one fixture file.
struct Entry {
    /// The file's path from the repository's root, with `/` separators.
    path: String,
    /// The number of `test` declarations in the file.
    tests: usize,
    /// `compiler` or `golden`, or empty for a new entry the change must
    /// annotate.
    kind: String,
    /// Why the file is a compiler or golden test, or empty for a new entry.
    reason: String,
}

/// The path of the checked-in list.
fn list_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(LIST)
}

/// The repository's root: this crate sits at `crates/hgl_hgraph`.
fn repository_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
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

/// The number of `test` declarations in `path`, if the file holds an `eval`
/// or a `run`.
fn eval_run_and_tests(path: &Path) -> Option<usize> {
    let name = path.to_string_lossy();
    let text = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!("could not read {name}: {error}");
    });
    let mut sources = SourceMap::new();
    let file = sources
        .add(name.as_ref(), text)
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

/// Reads the tree: every `.hgl` file under `crates/` that holds `eval` or
/// `run`, sorted by path, without a kind or a reason.
fn scan() -> Vec<Entry> {
    let root = repository_root();
    let mut paths = Vec::new();
    walk(&root.join("crates"), &mut paths);
    paths.sort();
    let mut entries = Vec::new();
    for path in paths {
        if let Some(tests) = eval_run_and_tests(&path) {
            entries.push(Entry {
                path: relative(&root, &path),
                tests,
                kind: String::new(),
                reason: String::new(),
            });
        }
    }
    entries
}

/// Reads the list. A line the check cannot read is a problem, not a panic:
/// a changed format must fail the gate with the other problems.
fn parse(text: &str) -> (Vec<Entry>, Vec<String>) {
    let mut entries = Vec::new();
    let mut problems = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line_number = number + 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() != 4 {
            problems.push(format!(
                "{LIST}:{line_number}: expected 4 tab-separated fields, found {}",
                fields.len()
            ));
            continue;
        }
        match fields[1].parse() {
            Ok(tests) => entries.push(Entry {
                path: fields[0].to_string(),
                tests,
                kind: fields[2].to_string(),
                reason: fields[3].to_string(),
            }),
            Err(_) => problems.push(format!(
                "{LIST}:{line_number}: `{}` is not a test count",
                fields[1]
            )),
        }
    }
    (entries, problems)
}

/// Writes every entry as one line, with the header that says what the list
/// is for.
fn render(entries: &[Entry]) -> String {
    let mut text = String::from(
        "\
# The `.hgl` files under `crates/` that hold `eval` or `run`, with the number
# of `test` declarations in each (hgl-compiler#1261).
#
# Such a file may hold only `compiler` tests, of how this compiler reaches a
# result, or `golden` tests, the emitter's goldens. A behaviour test or a
# language test belongs in hgl_core's `tests/conformance`, not here.
#
# Regenerate with scripts/gather-eval-run-fixtures.sh; on an unchanged tree
# that changes nothing. A new entry, or a raised count, is an edit of this
# list that gives the kind and the reason on its line, so a reviewer sees
# it; a count may fall and a file may leave. The baseline entries carry the
# provisional kind `compiler` until hgl-compiler#1260 writes their kinds.
#
# Columns: path, tests, kind, reason, separated by tabs.
",
    );
    for entry in entries {
        text.push_str(&format!(
            "{}\t{}\t{}\t{}\n",
            entry.path, entry.tests, entry.kind, entry.reason
        ));
    }
    text
}

/// Whether the list may hold `entry`: a known kind and a reason.
fn annotation_problems(entry: &Entry) -> Vec<String> {
    let mut problems = Vec::new();
    if entry.kind != "compiler" && entry.kind != "golden" {
        problems.push(format!(
            "{LIST}: `{}` has kind `{}`; a kind is `compiler` or `golden`",
            entry.path, entry.kind
        ));
    }
    if entry.reason.is_empty() {
        problems.push(format!(
            "{LIST}: `{}` has no reason; say on its line why it is a compiler or golden test",
            entry.path
        ));
    }
    problems
}

/// `count` with a singular or plural `test`.
fn tests(count: usize) -> String {
    format!("{count} test{}", if count == 1 { "" } else { "s" })
}

/// Every way the list and the tree disagree, as messages for the failure.
fn disagreements(text: &str) -> Vec<String> {
    let (listed, mut problems) = parse(text);
    let mut seen = BTreeMap::new();
    for entry in &listed {
        if seen.insert(entry.path.clone(), entry.tests).is_some() {
            problems.push(format!("{LIST}: `{}` is listed twice", entry.path));
        }
        problems.extend(annotation_problems(entry));
    }
    for entry in scan() {
        match seen.get(&entry.path) {
            None => problems.push(format!(
                "{} holds `eval` or `run` and is not on {LIST}: a behaviour or language test belongs in hgl_core's `tests/conformance`; a compiler or golden test is added to the list with a kind and a reason",
                entry.path
            )),
            Some(&listed_tests) if entry.tests > listed_tests => problems.push(format!(
                "{} now has {}, more than the {} the list gives: a behaviour or language test belongs in hgl_core's `tests/conformance`; a raised count is an edit of {LIST} that gives the kind and the reason on its line",
                entry.path,
                tests(entry.tests),
                tests(listed_tests)
            )),
            Some(_) => {}
        }
    }
    problems
}

/// Rewrites the list from the tree, keeping the kind and reason of every
/// file already on it. A file new to the list gets empty fields, which the
/// check rejects until the change fills them in.
fn update(text: &str) -> String {
    let (listed, problems) = parse(text);
    assert!(
        problems.is_empty(),
        "fix the list before regenerating it:\n{}",
        problems.join("\n")
    );
    let annotations: BTreeMap<_, _> = listed
        .into_iter()
        .map(|entry| (entry.path, (entry.kind, entry.reason)))
        .collect();
    let entries: Vec<_> = scan()
        .into_iter()
        .map(|mut entry| {
            if let Some((kind, reason)) = annotations.get(&entry.path) {
                entry.kind.clone_from(kind);
                entry.reason.clone_from(reason);
            }
            entry
        })
        .collect();
    render(&entries)
}

#[test]
fn eval_run_fixtures_are_on_the_list() {
    let path = list_path();
    let text = fs::read_to_string(&path).unwrap_or_default();
    if std::env::var_os(UPDATE).is_some() {
        let updated = update(&text);
        if updated != text {
            fs::write(&path, &updated).expect("the list is writable");
            println!("wrote {}", path.display());
        } else {
            println!("{} is unchanged", path.display());
        }
        return;
    }
    let disagreements = disagreements(&text);
    assert!(
        disagreements.is_empty(),
        "the compiler's eval/run fixtures and {LIST} disagree:\n{}",
        disagreements.join("\n")
    );
}
