//! Find the tests that a change adds or edits in the sources of a checked
//! document: the cheat sheet or an example (#5295). The packer does this while
//! Git is available, and `sdk_fixtures.rs` runs them from the pack. A whole
//! document can take longer than a Ready run has, so the nightly runs those.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;
use hgl_parser::HasSpan;
use hgl_parser::ast::{AstNode, TestDecl};
use serde::{Deserialize, Serialize};

use super::Result;
use super::changed::{self, Hunk};

const PLAN: &str = "target/debug/changed-document-tests.json";
const CHEAT_SHEET: &str = "docs/cheat-sheet.md";
const CHEAT_SHEET_SOURCES: &str = "docs/cheat-sheet";

/// The changed tests of one document.
#[derive(Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
pub(super) struct Tests {
    /// The sources that hold them, by their paths in the document's folder.
    pub(super) files: BTreeSet<PathBuf>,
    /// Their identities, as `hgl test` prints them: `sheet.values::holds`. The
    /// module tells two tests of one name apart.
    pub(super) names: BTreeSet<String>,
}

/// Each document with a changed test, by its path in the workspace.
pub(super) type Documents = BTreeMap<PathBuf, Tests>;

/// The document that `source` is part of, and the path of `source` in the
/// document's folder. A release note is not among them: its steps run every suite.
fn document_of(source: &Path) -> Option<(PathBuf, PathBuf)> {
    if let Ok(file) = source.strip_prefix(CHEAT_SHEET_SOURCES) {
        return Some((CHEAT_SHEET.into(), file.to_owned()));
    }
    let example = source.strip_prefix("examples").ok()?.iter().next()?;
    let file = source
        .strip_prefix(Path::new("examples").join(example))
        .ok()?;
    let document = Path::new(example).join("README.md");
    Some((Path::new("examples").join(document), file.to_owned()))
}

/// The test of `hgraph/documents.rs` that runs `document`.
pub(super) fn harness_test(document: &Path) -> Option<String> {
    if document == Path::new(CHEAT_SHEET) {
        return Some("documents::the_cheat_sheet_runs_as_shown".into());
    }
    let example = document.strip_prefix("examples").ok()?.parent()?.to_str()?;
    let example = example.replace('-', "_");
    Some(format!("documents::the_{example}_example_runs_as_shown"))
}

/// The identities of the tests in `file` that one of `hunks` changes: a line of
/// the test is written, or one between its first and its last is deleted.
fn tests_on(file: &Path, hunks: &[Hunk]) -> Result<BTreeSet<String>> {
    let parsed = parse_program_as_written(
        &[SourcePath::given(file.to_owned())],
        Default::default(),
        false,
    )
    .map_err(|_| format!("cannot read {}", file.display()))?;
    let mut names = BTreeSet::new();
    for parsed_file in parsed.files.iter().filter(|file| !file.compiler_supplied) {
        let source = parsed.sources.file(parsed_file.file);
        let root = &parsed_file.root;
        let module = hgl_runner::unit_path(root);
        for test in root.descendants().filter_map(TestDecl::cast) {
            // Blank lines and comments before a test can be part of its node.
            let mut tokens = (test.syntax().descendants_with_tokens())
                .filter_map(|part| part.into_token())
                .filter(|token| !token.kind().is_trivia());
            let Some(start) = tokens.next() else {
                continue;
            };
            let end = tokens.last().unwrap_or_else(|| start.clone());
            let first = source.line_number(start.span().start);
            let last = source.line_number(end.span().start);
            if let Some(name) = test.name()
                && hunks.iter().any(|hunk| hunk.changes(first, last))
            {
                names.insert(format!("{module}::{}", name.text()));
            }
        }
    }
    Ok(names)
}

/// Write the changed tests among the paths of `diff` into the pack. `patch`
/// gives the change of one path.
pub(super) fn pack(
    tree: &Path,
    source: &Path,
    diff: &[u8],
    mut patch: impl FnMut(&Path) -> Result<Vec<u8>>,
) -> Result<()> {
    let mut documents = Documents::new();
    for path in diff.split(|&byte| byte == 0) {
        let path = Path::new(OsStr::from_bytes(path));
        let Some((document, file)) = document_of(path) else {
            continue;
        };
        let written = source.join(path);
        if path.extension() != Some(OsStr::new("hgl")) || !written.is_file() {
            continue;
        }
        let names = tests_on(&written, &changed::hunks(&patch(path)?)?)?;
        if !names.is_empty() {
            let tests = documents.entry(document).or_default();
            tests.files.insert(file);
            tests.names.extend(names);
        }
    }
    fs::write(tree.join(PLAN), serde_json::to_vec(&documents)?)?;
    Ok(())
}

/// The changed tests in the pack. One made without a comparison has none.
pub(super) fn read(tree: &Path) -> Result<Documents> {
    match fs::read(tree.join(PLAN)) {
        Ok(plan) => Ok(serde_json::from_slice(&plan)?),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(Documents::new()),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOURCE: &str = "\
module m

test kept { assert true }

# Of the next test.
test edited {
    assert true
}
const fn helper() -> i64 => 1

test added { assert true }
";

    /// A test is taken where one of its own lines changed: not for a helper
    /// or a comment beside it, nor for the test that follows it.
    #[test]
    fn only_the_tests_with_a_changed_line_are_packed() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        fs::create_dir_all(root.join("target/debug"))?;
        assert!(read(root)?.is_empty());
        let paths = [
            "docs/cheat-sheet/values.hgl",
            "docs/cheat-sheet/units/m.hgl",
            "docs/cheat-sheet/values.md",
            "examples/two-words/src/main.hgl",
            "crates/m/tests/fixtures/m.hgl",
        ];
        for path in paths {
            fs::create_dir_all(root.join(path).parent().unwrap())?;
            fs::write(root.join(path), SOURCE)?;
        }
        let diff = format!("{}\0examples/gone/main.hgl\0", paths.join("\0"));
        pack(root, root, diff.as_bytes(), |path| {
            Ok(if path.ends_with("values.hgl") {
                b"@@ -7 +7 @@\n@@ -10,0 +11 @@\n".to_vec()
            } else if path.ends_with("units/m.hgl") {
                b"@@ -5 +5 @@\n@@ -9 +9 @@\n".to_vec()
            } else {
                b"@@ -3 +3,2 @@\n".to_vec()
            })
        })?;
        let tests = |file: &str, names: &[&str]| Tests {
            files: [file.into()].into(),
            names: names.iter().map(|&name| name.to_owned()).collect(),
        };
        let expected = Documents::from([
            (
                "docs/cheat-sheet.md".into(),
                tests("values.hgl", &["m::added", "m::edited"]),
            ),
            (
                "examples/two-words/README.md".into(),
                tests("src/main.hgl", &["m::kept"]),
            ),
        ]);
        assert_eq!(read(root)?, expected);
        Ok(())
    }

    /// A deletion leaves no line of its own. It changes the test that it was in,
    /// and not one that it stood before or after.
    #[test]
    fn a_deleted_line_selects_the_test_that_it_was_in() -> Result<()> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("m.hgl");
        fs::write(&file, SOURCE)?;
        let on = |patch: &str| tests_on(&file, &changed::hunks(patch.as_bytes())?);
        for patch in ["@@ -7 +6,0 @@\n", "@@ -8,2 +7,0 @@\n"] {
            assert_eq!(on(patch)?, ["m::edited".to_owned()].into(), "{patch}");
        }
        for patch in ["@@ -6 +5,0 @@\n", "@@ -9 +8,0 @@\n", "@@ -4 +3,0 @@\n"] {
            assert!(on(patch)?.is_empty(), "{patch}");
        }
        Ok(())
    }

    /// Two modules of one document can each have a test of the same name.
    #[test]
    fn a_test_is_known_by_its_module_and_its_name() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        fs::create_dir_all(root.join("target/debug"))?;
        fs::create_dir_all(root.join(CHEAT_SHEET_SOURCES))?;
        let paths = ["docs/cheat-sheet/one.hgl", "docs/cheat-sheet/two.hgl"];
        for (path, module) in paths.iter().zip(["sheet.one", "sheet.two"]) {
            let source = format!("module {module}\ntest smoke {{ assert true }}\n");
            fs::write(root.join(path), source)?;
        }
        pack(root, root, paths.join("\0").as_bytes(), |_| {
            Ok(b"@@ -2 +2 @@\n".to_vec())
        })?;
        let changed = &read(root)?[Path::new(CHEAT_SHEET)];
        let names = ["sheet.one::smoke", "sheet.two::smoke"].map(str::to_owned);
        assert_eq!(changed.names, names.into());
        Ok(())
    }

    /// [`harness_test`] finds the test of each document but the release notes.
    #[test]
    fn each_document_test_is_named_by_its_document() {
        let mut documents = 0;
        for line in include_str!("../../../hgl_cli/tests/hgraph/documents.rs").lines() {
            let Some((test, document)) = line
                .trim()
                .strip_suffix("\";")
                .and_then(|entry| entry.split_once(": \""))
                .filter(|(_, document)| !document.starts_with("docs/releases/"))
            else {
                continue;
            };
            let expected = Some(format!("documents::{test}"));
            assert_eq!(harness_test(Path::new(document)), expected);
            documents += 1;
        }
        assert!(documents > 1, "no document");
    }
}
