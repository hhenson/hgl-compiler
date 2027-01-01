//! Find the cases that a change adds or edits in the sources of a checked
//! document: the cheat sheet or an example (#5295). The packer does this while
//! Git is available, and `sdk_fixtures.rs` runs them from the pack. A whole
//! document can take longer than a Ready run has, so the nightly runs those.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use hgl_driver::source::parse_program_as_written;
use hgl_driver::tree::SourcePath;
use hgl_runner::WrittenCase;

use super::Result;
use super::changed::{self, Hunk};

const PLAN: &str = "target/debug/changed-document-tests.json";
const CHEAT_SHEET: &str = "docs/cheat-sheet.md";
const CHEAT_SHEET_SOURCES: &str = "docs/cheat-sheet";

/// Each document with a changed case, by its path in the workspace, and those
/// cases. The file of a case's place is its path in the document's folder.
pub(super) type Documents = BTreeMap<PathBuf, Vec<WrittenCase>>;

/// The document that `source` is part of, and the path of `source` in the
/// document's folder. A release note is not among them: its steps run every suite.
fn document_of(source: &Path) -> Option<(PathBuf, PathBuf)> {
    if let Ok(file) = source.strip_prefix(CHEAT_SHEET_SOURCES) {
        return Some((CHEAT_SHEET.into(), file.to_owned()));
    }
    let example = source.strip_prefix("examples").ok()?.iter().next()?;
    let folder = Path::new("examples").join(example);
    let file = source.strip_prefix(&folder).ok()?.to_owned();
    Some((folder.join("README.md"), file))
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

/// The cases in `file` that one of `hunks` changes: a line of the case is
/// written, or one between its first and its last is deleted. The runner says
/// which cases the file has and which lines are theirs (TST-12, TST-18,
/// SDOC-9). `shown` is the file's path in the cases' places.
fn cases_on(file: &Path, shown: &str, hunks: &[Hunk]) -> Result<Vec<WrittenCase>> {
    let parsed = parse_program_as_written(
        &[SourcePath::given(file.to_owned())],
        Default::default(),
        true,
    )
    .map_err(|_| format!("cannot read {}", file.display()))?;
    let text = fs::read_to_string(file)?;
    let freed: Vec<_> = hunks
        .iter()
        .filter_map(|hunk| line_without_annotation(hunk, &text))
        .collect();
    let mut cases = hgl_runner::written_cases(&parsed.sources, &parsed.files, &parsed.diagnostics);
    cases.retain(|case| {
        let (first, last) = (*case.lines.start(), *case.lines.end());
        hunks.iter().any(|hunk| hunk.changes(first, last))
            || freed.iter().any(|line| case.lines.contains(line))
    });
    for case in &mut cases {
        case.place.file = shown.to_owned();
    }
    Ok(cases)
}

/// The line that an `# expect-error` which `hunk` removed applied to: the next
/// one with code (TST-12). The annotation was above the lines of its test, which
/// now is to pass.
fn line_without_annotation(hunk: &Hunk, text: &str) -> Option<usize> {
    let annotation = |line: &str| {
        let comment = line.trim_start().strip_prefix('#');
        comment.is_some_and(|comment| comment.trim_start().starts_with("expect-error"))
    };
    if !hunk.removed().lines().any(annotation) {
        return None;
    }
    let code = |line: &str| !line.trim().is_empty() && !line.trim_start().starts_with('#');
    (1..)
        .zip(text.lines())
        .skip_while(|(number, _)| *number < hunk.after())
        .find_map(|(number, line)| code(line).then_some(number))
}

/// Write the changed cases among the paths of `diff` into the pack. `patch`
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
        let shown = file
            .to_str()
            .ok_or_else(|| format!("{} is not UTF-8", path.display()))?;
        let cases = cases_on(&written, shown, &changed::hunks(&patch(path)?)?)?;
        if !cases.is_empty() {
            documents.entry(document).or_default().extend(cases);
        }
    }
    fs::write(tree.join(PLAN), serde_json::to_vec(&documents)?)?;
    Ok(())
}

/// The changed cases in the pack. One made without a comparison has none.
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
        let places = |document: &str| -> Vec<_> {
            let packed = read(root).unwrap();
            let cases = packed[Path::new(document)].iter();
            cases
                .map(|case| (case.place.file.clone(), case.place.line))
                .collect()
        };
        assert_eq!(read(root)?.len(), 2);
        assert_eq!(
            places("docs/cheat-sheet.md"),
            [("values.hgl".to_owned(), 6), ("values.hgl".to_owned(), 11)]
        );
        assert_eq!(
            places("examples/two-words/README.md"),
            [("src/main.hgl".to_owned(), 3)]
        );
        Ok(())
    }

    /// The line of the place of each case of `source` that `patch` changes.
    fn lines_on(source: &str, patch: &str) -> Result<Vec<u64>> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("m.hgl");
        fs::write(&file, source)?;
        let cases = cases_on(&file, "m.hgl", &changed::hunks(patch.as_bytes())?)?;
        Ok(cases.iter().map(|case| case.place.line).collect())
    }

    /// A deletion leaves no line of its own. It changes the test that it was in,
    /// and not one that it stood before or after.
    #[test]
    fn a_deleted_line_selects_the_test_that_it_was_in() -> Result<()> {
        for patch in ["@@ -7 +6,0 @@\n", "@@ -8,2 +7,0 @@\n"] {
            assert_eq!(lines_on(SOURCE, patch)?, [6], "{patch}");
        }
        for patch in ["@@ -6 +5,0 @@\n", "@@ -9 +8,0 @@\n", "@@ -4 +3,0 @@\n"] {
            assert!(lines_on(SOURCE, patch)?.is_empty(), "{patch}");
        }
        Ok(())
    }

    /// SDOC-9: a runnable fence is a test, and its lines are those of the fence.
    #[test]
    fn an_edited_documentation_example_is_packed() -> Result<()> {
        let source = "\
module m
/**
Groups items.

Examples:
    ~~~hgl
    assert lots(7) == 3
    ~~~

~~~hgl
lots(1)
~~~
*/
const fn lots(items: i64) -> i64 => items // 2
";
        for line in 6..=8 {
            let patch = format!("@@ -{line} +{line} @@\n");
            assert_eq!(lines_on(source, &patch)?, [6], "{patch}");
        }
        // Prose, a fence that is only shown, and the declaration.
        for line in [3, 5, 11, 14] {
            let patch = format!("@@ -{line} +{line} @@\n");
            assert!(lines_on(source, &patch)?.is_empty(), "{patch}");
        }
        Ok(())
    }

    /// TST-12, TST-14: a rejection's annotation is part of its case, whether a
    /// declaration or a test owns it. A test that lost one is to pass.
    #[test]
    fn an_edited_rejection_is_packed_with_its_annotation() -> Result<()> {
        let source = "\
module m
# expect-error(type, \"type.mismatch\")
const fn wrong() -> i64 => true

# expect-error(type, \"type.mismatch\")
test refused { assert 1 }
test beside { assert true }
";
        for (line, owner) in [(2, 3), (3, 3), (5, 6), (6, 6), (7, 7)] {
            let patch = format!("@@ -{line} +{line} @@\n");
            assert_eq!(lines_on(source, &patch)?, [owner], "{patch}");
        }
        assert!(lines_on(source, "@@ -4 +4 @@\n")?.is_empty());

        let removed = "@@ -7 +6,0 @@\n-# expect-error(type, \"type.mismatch\")\n";
        assert_eq!(lines_on(source, removed)?, [7]);
        let comment = "@@ -7 +6,0 @@\n-# Another comment.\n";
        assert!(lines_on(source, comment)?.is_empty());
        Ok(())
    }

    /// TST-18: an annotated header owns its file, so that the tests in it are
    /// no cases that a run could be asked for.
    #[test]
    fn a_rejected_file_is_one_case() -> Result<()> {
        let source = "\
# expect-error(module, \"module.duplicate_unnamed\")
module m
test inside { assert true }
";
        let root = tempfile::tempdir()?;
        let file = root.path().join("m.hgl");
        fs::write(&file, source)?;
        for line in 1..=3 {
            let patch = format!("@@ -{line} +{line} @@\n");
            let cases = cases_on(&file, "m.hgl", &changed::hunks(patch.as_bytes())?)?;
            assert_eq!(cases.len(), 1, "{patch}");
            assert_eq!(cases[0].kind, hgl_runner::CaseKind::Rejection);
            assert_eq!(cases[0].selection, hgl_runner::CaseSelection::Always);
            assert_eq!(cases[0].place.line, 2);
        }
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
