//! Find the cases that a change adds or edits in the sources of a checked
//! document: the cheat sheet or an example (#5295). The packer does this while
//! Git is available, and `sdk_fixtures.rs` runs them from the pack, before the
//! other documents. The cheat sheet is too long to run whole there, so a source
//! of it in which no case changed gives all its cases (#5379).

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use hgl_driver::source::{Parsed, ProgramSources, parse_sources_as_written};
use hgl_driver::tree::SourcePath;
use hgl_runner::{CaseSelection, WrittenCase};

use super::Result;
use super::changed::{self, Hunk};

const PLAN: &str = "target/debug/changed-document-tests.json";
/// The cheat sheet, by its path in the workspace.
pub(super) const CHEAT_SHEET: &str = "docs/cheat-sheet.md";
pub(super) const CHEAT_SHEET_SOURCES: &str = "docs/cheat-sheet";

/// Each document with cases to run, by its path in the workspace, and those
/// cases. The file of a case's place is its path in the document's folder.
pub(super) type Documents = BTreeMap<PathBuf, Vec<WrittenCase>>;

/// The document that `source` is part of, and the path of `source` in the
/// document's folder. A release note is not among them: its whole case runs.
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

/// The cases in `file` that the change `hunks` adds or edits: each one that the
/// old text did not have at the same place with the same text. The runner says
/// for both texts which cases they have and which lines are theirs. So an
/// edited one can have only old lines, as where one of its annotations went
/// (TST-12), and so can an added one, where the annotation of the whole file
/// went (TST-18, TST-19) or a fence became runnable (SDOC-9). `shown` is the
/// file's path in the cases' places.
fn cases_on(file: &Path, shown: &str, hunks: &[Hunk]) -> Result<Vec<WrittenCase>> {
    let unread = |_| format!("cannot read {}", file.display());
    let sources = ProgramSources::read(&[SourcePath::given(file.to_owned())]).map_err(unread)?;
    let parsed = parse_sources_as_written(&sources, Default::default(), true).map_err(unread)?;
    let (_, text) = sources.files.first().ok_or("no source was read")?;
    let mut cases = written(&parsed);
    // Where the patch does not fit the file, or shows no change of its lines as
    // that of a binary file does, each case is taken.
    if !hunks.is_empty()
        && let Some((before, kept)) = changed::before(text, hunks)
    {
        // The bytes, as the parser says what is not UTF-8 (LEX-16).
        let old = ProgramSources {
            files: vec![(shown.to_owned(), before.clone())],
            trees: Default::default(),
        };
        let old = parse_sources_as_written(&old, Default::default(), true).map_err(unread)?;
        let then: Vec<_> = written(&old)
            .into_iter()
            .filter_map(|case| Some((spot(&case, &old, &before)?, case)))
            .collect();
        cases.retain(|case| {
            let same = spot(case, &parsed, text).and_then(|now| {
                let line = *kept.get(&now.line)?;
                then.iter().find(|(old, was)| {
                    was.kind == case.kind
                        && was.place.column == case.place.column
                        && *old == Spot { line, ..now }
                })
            });
            same.is_none()
        });
    }
    for case in &mut cases {
        case.place.file = shown.to_owned();
    }
    Ok(cases)
}

/// All the cases in `file` but the integration tests, which a run of the whole
/// document leaves out too (TST-17). `shown` is as for [`cases_on`].
fn ordinary_cases(file: &Path, shown: &str) -> Result<Vec<WrittenCase>> {
    let unread = |_| format!("cannot read {}", file.display());
    let sources = ProgramSources::read(&[SourcePath::given(file.to_owned())]).map_err(unread)?;
    let parsed = parse_sources_as_written(&sources, Default::default(), true).map_err(unread)?;
    let mut cases = written(&parsed);
    cases.retain(|case| case.selection != CaseSelection::Named { integration: true });
    for case in &mut cases {
        case.place.file = shown.to_owned();
    }
    Ok(cases)
}

/// Where a case is in the bytes of its file. Git ends a line at a line feed
/// alone, and HGL at a lone carriage return too (LEX-15), so a case's own line
/// numbers are not Git's.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Spot<'a> {
    /// Git's number of the line that the case's place is in, from 1.
    line: usize,
    /// How far into that line the place's own line starts.
    within: usize,
    /// The case's own lines.
    text: &'a [u8],
}

/// The spot of `case` in `text`, the bytes that `parsed` has as its first file.
/// None where its lines are not in them.
fn spot<'a>(case: &WrittenCase, parsed: &Parsed, text: &'a [u8]) -> Option<Spot<'a>> {
    let source = parsed.sources.file(parsed.files.first()?.file);
    // The parsed text leaves out a byte order mark.
    let mark = if source.has_byte_order_mark() { 3 } else { 0 };
    let range = |line: usize| source.line_range(line.checked_sub(1)?);
    let own = range(*case.lines.start())?.start + mark..range(*case.lines.end())?.end + mark;
    let place = range(usize::try_from(case.place.line).ok()?)?.start + mark;
    let above = text.get(..place)?;
    let ended = above.iter().rposition(|&byte| byte == b'\n');
    Some(Spot {
        line: above.iter().filter(|&&byte| byte == b'\n').count() + 1,
        within: place - ended.map_or(0, |end| end + 1),
        text: text.get(own)?,
    })
}

fn written(parsed: &Parsed) -> Vec<WrittenCase> {
    hgl_runner::written_cases(&parsed.sources, &parsed.files, &parsed.diagnostics)
}

/// Write the cases to run for the paths of `diff` into the pack. `patch`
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
        let mut cases = cases_on(&written, shown, &changed::hunks(&patch(path)?)?)?;
        if cases.is_empty() && document == Path::new(CHEAT_SHEET) {
            cases = ordinary_cases(&written, shown)?;
        }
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
    /// or a comment beside it, nor for the test that follows it. A source of the
    /// cheat sheet in which no test changed has all of them taken, but the
    /// integration tests.
    #[test]
    fn the_tests_with_a_changed_line_are_packed() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        fs::create_dir_all(root.join("target/debug"))?;
        assert!(read(root)?.is_empty());
        let paths = [
            "docs/cheat-sheet/values.hgl",
            "docs/cheat-sheet/units/m.hgl",
            "docs/cheat-sheet/values.md",
            "examples/two-words/src/main.hgl",
            "examples/two-words/src/helper.hgl",
            "crates/m/tests/fixtures/m.hgl",
        ];
        for path in paths {
            fs::create_dir_all(root.join(path).parent().unwrap())?;
            fs::write(root.join(path), SOURCE)?;
        }
        let live = format!("{SOURCE}integration_test live {{ assert true }}\n");
        fs::write(root.join(paths[1]), live)?;
        let diff = format!("{}\0examples/gone/main.hgl\0", paths.join("\0"));
        pack(root, root, diff.as_bytes(), |path| {
            Ok(if path.ends_with("values.hgl") {
                b"@@ -7 +7 @@\n@@ -10,0 +11 @@\n".to_vec()
            } else if path.ends_with("units/m.hgl") || path.ends_with("helper.hgl") {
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
            [
                ("values.hgl".to_owned(), 6),
                ("values.hgl".to_owned(), 11),
                ("units/m.hgl".to_owned(), 3),
                ("units/m.hgl".to_owned(), 6),
                ("units/m.hgl".to_owned(), 11)
            ]
        );
        assert_eq!(
            places("examples/two-words/README.md"),
            [("src/main.hgl".to_owned(), 3)]
        );
        Ok(())
    }

    /// The line of the place of each case of `source` that `patch` changes.
    fn lines_on(source: &str, patch: impl AsRef<[u8]>) -> Result<Vec<u64>> {
        let root = tempfile::tempdir()?;
        let file = root.path().join("m.hgl");
        fs::write(&file, source)?;
        let cases = cases_on(&file, "m.hgl", &changed::hunks(patch.as_ref())?)?;
        Ok(cases.iter().map(|case| case.place.line).collect())
    }

    /// The patch that took a space from the end of line `number` of `source`.
    fn edit(source: &str, number: usize) -> String {
        let line = source.lines().nth(number - 1).expect("a line");
        format!("@@ -{number} +{number} @@\n-{line} \n+{line}\n")
    }

    /// The patch that took `line` out of a source, where line `number` is now.
    fn removal(number: usize, line: &str) -> String {
        format!("@@ -{number} +{},0 @@\n-{line}\n", number - 1)
    }

    /// A deletion leaves no line of its own. It changes the test that it was in,
    /// and not one that it stood before or after.
    #[test]
    fn a_deleted_line_selects_the_test_that_it_was_in() -> Result<()> {
        for patch in [
            "@@ -7 +6,0 @@\n-    assert 1 == 1\n",
            "@@ -8,2 +7,0 @@\n-    assert 1 == 1\n-    assert 2 == 2\n",
        ] {
            assert_eq!(lines_on(SOURCE, patch)?, [6], "{patch}");
        }
        for patch in [
            "@@ -6 +5,0 @@\n-# A comment.\n",
            "@@ -9 +8,0 @@\n-# A comment.\n",
            "@@ -4 +3,0 @@\n-# A comment.\n",
        ] {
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
            let patch = edit(source, line);
            assert_eq!(lines_on(source, &patch)?, [6], "{patch}");
        }
        // Prose, a fence that is only shown, and the declaration.
        for line in [3, 5, 11, 14] {
            let patch = edit(source, line);
            assert!(lines_on(source, &patch)?.is_empty(), "{patch}");
        }
        // The heading made the fence a test.
        let heading = "@@ -5 +5 @@\n-For example:\n+Examples:\n";
        assert_eq!(lines_on(source, heading)?, [6]);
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
            let patch = edit(source, line);
            assert_eq!(lines_on(source, &patch)?, [owner], "{patch}");
        }
        assert!(lines_on(source, edit(source, 4))?.is_empty());

        let annotation = "# expect-error(type, \"type.mismatch\")";
        assert_eq!(lines_on(source, removal(7, annotation))?, [7]);
        assert!(lines_on(source, removal(7, "# Another comment."))?.is_empty());
        // One of two annotations went, the first or the second. The case is
        // still there, and expects another set of errors.
        for (line, owner) in [(2, 3), (3, 3), (5, 6), (6, 6)] {
            let patch = removal(line, annotation);
            assert_eq!(lines_on(source, &patch)?, [owner], "{patch}");
        }
        Ok(())
    }

    /// TST-12: an annotation after the last token of an item that the end of the
    /// file cut short is part of its case, together with its target line and
    /// any trailing lines to EOF; a non-cut-short final rejection stays
    /// distinct from a case appended after it.
    #[test]
    fn an_edited_annotation_at_the_end_of_the_file_is_packed() -> Result<()> {
        let annotation = "    # expect-error(parse, \"syntax.expected_token\")";
        let source = format!(
            "module m\ntest survives {{ assert true }}\nfn open() {{\n{annotation}\n{annotation}\n"
        );
        for line in 3..=5 {
            let patch = edit(&source, line);
            assert_eq!(lines_on(&source, &patch)?, [3], "{patch}");
        }
        assert_eq!(lines_on(&source, removal(6, annotation))?, [3]);
        assert_eq!(lines_on(&source, edit(&source, 2))?, [2]);

        // Appending a comment or blank line after a cut-short final item moves
        // its EOF error past the annotation's target line, so the case changes.
        for tail in ["# trailing", ""] {
            let extended = format!(
                "module m\ntest survives {{ assert true }}\nfn open() {{\n{annotation}\n{tail}\n"
            );
            let patch = format!("@@ -4,0 +5 @@\n+{tail}\n");
            assert_eq!(lines_on(&extended, &patch)?, [3], "{tail:?}");
        }

        // Closing or editing a trailing unclosed comment under a cut-short item
        // changes the case even though the annotations themselves are unchanged.
        let unclosed_comment = format!(
            "module m\ntest survives {{ assert true }}\nfn open() {{\n\
             {annotation}\n    # expect-error(parse, \"comment.unclosed\")\n    /* closed */\n"
        );
        let closed = "@@ -6 +6 @@\n-    /* never closed\n+    /* closed */\n";
        assert_eq!(lines_on(&unclosed_comment, closed)?, [3]);

        // Appending a new case after a non-cut-short final rejection packs only
        // the new case, not the unchanged rejection above it.
        let appended = "\
module m
# expect-error(type, \"type.mismatch\")
const fn wrong() -> i64 => true
test added { assert true }
";
        let added = "@@ -3,0 +4 @@\n+test added { assert true }\n";
        assert_eq!(lines_on(appended, added)?, [4]);
        Ok(())
    }

    /// #5992: a patch with no hunks does not say what changed.
    #[test]
    fn a_binary_patch_packs_every_case() -> Result<()> {
        let patch = "Binary files a/m.hgl and b/m.hgl differ\n";
        assert_eq!(lines_on(SOURCE, patch)?, [3, 6, 11]);
        Ok(())
    }

    /// TST-18, TST-19: without the annotation of its header, each case of a file
    /// is one that the change adds.
    #[test]
    fn a_file_that_is_no_longer_rejected_has_all_its_cases_packed() -> Result<()> {
        let annotation = "# expect-error(module, \"module.duplicate_unnamed\")";
        for header in ["module m", "application m"] {
            let source = format!(
                "{header}\ntest inside {{ assert true }}\n\
                 # expect-error(type, \"type.mismatch\")\ntest refused {{ assert 1 }}\n"
            );
            let mut lines = lines_on(&source, removal(1, annotation))?;
            lines.sort_unstable();
            assert_eq!(lines, [2, 4], "{header}");
            let commented = format!("# A comment.\n{source}");
            let patch = format!("@@ -1 +1 @@\n-{annotation}\n+# A comment.\n");
            let mut lines = lines_on(&commented, &patch)?;
            lines.sort_unstable();
            assert_eq!(lines, [3, 5], "{header}");
            assert!(lines_on(&source, removal(1, "# A comment."))?.is_empty());
        }
        Ok(())
    }

    /// LEX-15: a lone carriage return ends a line for HGL and not for Git.
    #[test]
    fn a_case_after_a_lone_carriage_return_is_packed() -> Result<()> {
        let source = "module m\rtest smoke { assert false }\n# tail\ntest kept { assert true }\n";
        let edited = "@@ -1 +1 @@\n-module m\rtest smoke { assert true }\n\
                      +module m\rtest smoke { assert false }\n";
        assert_eq!(lines_on(source, edited)?, [2]);
        let tail = "@@ -2 +2 @@\n-# Another tail.\n+# tail\n";
        assert!(lines_on(source, tail)?.is_empty());
        // The lines that the change put above move both counts, each its own way.
        let above = format!("# One.\r# Two.\n{source}");
        let added = "@@ -0,0 +1 @@\n+# One.\r# Two.\n";
        assert!(lines_on(&above, added)?.is_empty());
        Ok(())
    }

    /// LEX-16: the old text ended for the parser at a byte that the change took
    /// away, so that each case after it is new.
    #[test]
    fn a_case_after_a_repaired_byte_is_packed() -> Result<()> {
        let source = "module m\n# A comment.\ntest after { assert true }\n";
        let repaired = b"@@ -2 +2 @@\n-# \xff\n+# A comment.\n";
        assert_eq!(lines_on(source, repaired)?, [3]);
        assert!(lines_on(source, edit(source, 2))?.is_empty());
        Ok(())
    }

    /// LEX-16: a source that is not UTF-8 is the compiler's to report. It stops
    /// no other source from being packed.
    #[test]
    fn a_source_that_is_not_utf_8_does_not_stop_the_pack() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path();
        fs::create_dir_all(root.join("target/debug"))?;
        fs::create_dir_all(root.join(CHEAT_SHEET_SOURCES))?;
        let paths = ["docs/cheat-sheet/bytes.hgl", "docs/cheat-sheet/m.hgl"];
        fs::write(root.join(paths[0]), b"module bytes\n# \xff\n")?;
        fs::write(root.join(paths[1]), SOURCE)?;
        pack(root, root, paths.join("\0").as_bytes(), |path| {
            Ok(if path.ends_with("bytes.hgl") {
                b"@@ -2 +2 @@\n-# A comment.\n+# \xff\n".to_vec()
            } else {
                edit(SOURCE, 7).into_bytes()
            })
        })?;
        let documents = read(root)?;
        let cases = documents[Path::new(CHEAT_SHEET)].iter();
        assert_eq!(
            cases.filter(|case| case.place.file == "m.hgl").count(),
            1,
            "{documents:?}"
        );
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
            let patch = edit(source, line);
            let cases = cases_on(&file, "m.hgl", &changed::hunks(patch.as_bytes())?)?;
            assert_eq!(cases.len(), 1, "{patch}");
            assert_eq!(cases[0].kind, hgl_runner::CaseKind::Rejection);
            assert_eq!(cases[0].selection, hgl_runner::CaseSelection::Always);
            assert_eq!(cases[0].place.line, 2);
        }
        Ok(())
    }
}
