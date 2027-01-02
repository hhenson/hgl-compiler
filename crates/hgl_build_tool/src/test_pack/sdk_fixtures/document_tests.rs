//! #5722: the edits of a document's sources that the packer or the launcher
//! once missed, each from its patch to what the step runs.

use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::executable::publish_executable;

const SHEET: &str = "docs/cheat-sheet.md";

/// Write a packed test tree with `files`, `diff`, and per-path `patch`.
/// The gate runs the pricing example's commands.
fn pack_with(
    diff: &changed::ChangedPaths,
    files: &[(&str, &str)],
    patch: impl FnMut(&Path) -> Result<Vec<u8>>,
) -> Result<tempfile::TempDir> {
    let root = tempfile::tempdir()?;
    let tree = root.path();
    let write = |path: &str, text: &[u8]| {
        let path = tree.join(path);
        fs::create_dir_all(path.parent().expect("a folder"))?;
        fs::write(path, text)
    };
    for (path, text) in files {
        write(path, text.as_bytes())?;
    }
    write(
        &format!("{HARNESS}/gate.txt"),
        b"documents::the_pricing_example_runs_as_shown\n",
    )?;
    write(&format!("{HARNESS}/integration.txt"), b"")?;
    write(
        "target/debug/changed-test-cases.json",
        br#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":[]}}"#,
    )?;
    write("target/debug/changed-test-paths", &diff.present)?;
    write("target/debug/changed-and-removed-paths", &diff.all)?;
    documents::pack(tree, tree, &diff.present, patch)?;
    Ok(root)
}

/// A pack of a change that gave the file at `path` the text `source` by
/// `patch`. The gate runs the pricing example's commands.
fn packed(path: &str, source: &str, patch: &str) -> Result<tempfile::TempDir> {
    let diff = changed::ChangedPaths {
        present: path.as_bytes().to_vec(),
        all: path.as_bytes().to_vec(),
    };
    pack_with(&diff, &[(path, source)], |_| Ok(patch.as_bytes().to_vec()))
}

/// The documents of which `selected` has cases.
fn with_cases(selected: &Selected) -> Vec<&Path> {
    selected.cases.keys().map(PathBuf::as_path).collect()
}

/// Point 1: Git and Linux take a colon in a source's name, and a path list does
/// not.
#[test]
fn a_source_with_a_colon_in_its_name_reaches_the_harness() -> Result<()> {
    let root = packed(
        "docs/cheat-sheet/desk:lots.hgl",
        "module m\ntest passes { assert true }\n",
        "@@ -2 +2 @@\n-test passes { assert 1 == 1 }\n+test passes { assert true }\n",
    )?;
    let tree = root.path();
    let path = PathBuf::from("target/debug/tests/hgl_cli-test-hgraph");
    publish_executable(
        &tree.join(&path),
        br#"#!/bin/sh
if [ "$1" = --list ]; then
    echo 'documents::the_cheat_sheet_runs_as_shown: test'
    exit 0
fi
echo "$5" >> "$HGL_TEST_ROOT/ran"
"#
        .as_slice(),
        fs::Permissions::from_mode(0o755),
    );
    let program = Program {
        crate_dir: "crates/hgl_cli".into(),
        kind: "test".into(),
        label: "tests/hgraph.rs".into(),
        path,
    };
    let chosen = selected(tree, false)?;
    let code = run_fixtures(tree, &program, &chosen, LIMITS[0], &mut Vec::<u8>::new())?;
    assert_eq!(code, 0);
    assert_eq!(
        fs::read_to_string(tree.join("ran"))?,
        "documents::the_cheat_sheet_runs_as_shown\n"
    );
    Ok(())
}

/// Point 6, SDOC-9: a runnable fence is a test.
#[test]
fn an_edited_fence_selects_its_document() -> Result<()> {
    let source = "\
module m
/**
Groups items.

Examples:
    ~~~hgl
    assert lots(7) == 3
    ~~~
*/
const fn lots(items: i64) -> i64 => items // 2
";
    let patch = "@@ -7 +7 @@\n-    assert lots(6) == 3\n+    assert lots(7) == 3\n";
    let root = packed("docs/cheat-sheet/m.hgl", source, patch)?;
    assert_eq!(
        with_cases(&selected(root.path(), false)?),
        [Path::new(SHEET)]
    );
    Ok(())
}

/// Point 7, TST-12: a declaration can own a rejection case, and its annotation
/// is part of that.
#[test]
fn an_edited_declaration_rejection_selects_its_document() -> Result<()> {
    let source = "\
module m
# expect-error(type, \"type.mismatch\")
const fn wrong() -> i64 => true
";
    for patch in [
        "@@ -2 +2 @@\n-# expect-error(type, \"type.other\")\n\
         +# expect-error(type, \"type.mismatch\")\n",
        "@@ -3 +3 @@\n-const fn wrong() -> i64 => false\n+const fn wrong() -> i64 => true\n",
    ] {
        let root = packed("docs/cheat-sheet/m.hgl", source, patch)?;
        let chosen = selected(root.path(), false)?;
        assert_eq!(with_cases(&chosen), [Path::new(SHEET)], "{patch}");
    }
    Ok(())
}

/// Point 8, TST-14, TST-18: a test in a rejected file is no case, and a run
/// that is asked for it stops at an unknown selector.
#[test]
fn a_test_in_a_rejected_file_is_not_asked_for() -> Result<()> {
    let root = packed(
        "docs/cheat-sheet/m.hgl",
        "# expect-error(module, \"module.duplicate_unnamed\")\nmodule m\n\
         test inside { assert true }\n",
        "@@ -3 +3 @@\n-test inside { assert 1 == 1 }\n+test inside { assert true }\n",
    )?;
    let tree = root.path();
    assert_eq!(with_cases(&selected(tree, false)?), [Path::new(SHEET)]);
    let plan = fs::read_to_string(tree.join("target/debug/changed-document-tests.json"))?;
    assert!(!plan.contains("inside"), "{plan}");
    Ok(())
}

/// Point 9, TST-17: the commands that the gate runs of the pricing example leave
/// out its integration tests, and no others.
#[test]
fn the_landing_step_keeps_an_edited_integration_test_of_pricing() -> Result<()> {
    let pricing = Path::new("examples/pricing/README.md");
    for (keyword, kept) in [("integration_test", true), ("test", false)] {
        let root = packed(
            "examples/pricing/feed.hgl",
            &format!("module m\n{keyword} feed {{ assert true }}\n"),
            &format!(
                "@@ -2 +2 @@\n-{keyword} feed {{ assert 1 == 1 }}\n\
                 +{keyword} feed {{ assert true }}\n"
            ),
        )?;
        let chosen = selected(root.path(), true)?;
        assert_eq!(with_cases(&chosen).contains(&pricing), kept, "{keyword}");
        assert!(chosen.whole.is_empty(), "{keyword}");
    }
    Ok(())
}

/// Build a pack from a raw `git diff --raw --no-abbrev -z --no-renames` output,
/// surviving `files` and per-path patches, with a stand-in harness that records
/// each run and any JSON cases payload.
fn packed_raw(
    raw: &[u8],
    files: &[(&str, &str)],
    patch: impl FnMut(&Path) -> Result<Vec<u8>>,
) -> Result<(tempfile::TempDir, Program)> {
    let diff = changed::content_paths(raw)?;
    let root = pack_with(&diff, files, patch)?;
    let tree = root.path();
    let path = PathBuf::from("target/debug/tests/hgl_cli-test-hgraph");
    publish_executable(
        &tree.join(&path),
        br#"#!/bin/sh
if [ "$1" = --list ]; then
    echo 'documents::the_cheat_sheet_runs_as_shown: test'
    exit 0
fi
if [ -n "$HGL_DOCUMENT_CASES" ]; then
    printf '%s cases=%s\n' "$5" "$(cat "$HGL_DOCUMENT_CASES")" >> "$HGL_TEST_ROOT/ran"
else
    printf '%s whole\n' "$5" >> "$HGL_TEST_ROOT/ran"
fi
"#
        .as_slice(),
        fs::Permissions::from_mode(0o755),
    );
    let program = Program {
        crate_dir: "crates/hgl_cli".into(),
        kind: "test".into(),
        label: "tests/hgraph.rs".into(),
        path,
    };
    Ok((root, program))
}

/// Check that the pack plans no whole run of the sheet, and runs the chosen case of
/// each source in `edited`, if any, before one bounded import check.
fn assert_bounded_sheet_check(
    (root, program): &(tempfile::TempDir, Program),
    landing: bool,
    edited: &[&str],
    name: &str,
) -> Result<()> {
    let tree = root.path();
    let chosen = selected(tree, landing)?;
    assert!(chosen.whole.is_empty(), "{name}");
    assert!(chosen.check_sheet, "{name}");
    let code = run_fixtures(tree, program, &chosen, LIMITS[0], &mut Vec::<u8>::new())?;
    assert_eq!(code, 0, "{name}");
    let log = fs::read_to_string(tree.join("ran"))?;
    let mut runs: Vec<Vec<String>> = Vec::new();
    for line in log.lines() {
        let payload = line
            .strip_prefix("documents::the_cheat_sheet_runs_as_shown cases=")
            .expect("a run of chosen cases");
        let cases: Vec<WrittenCase> = serde_json::from_str(payload)?;
        runs.push(cases.into_iter().map(|case| case.place.file).collect());
    }
    let mut expected: Vec<Vec<String>> = Vec::new();
    if !edited.is_empty() {
        expected.push(edited.iter().map(|&file| file.to_owned()).collect());
    }
    expected.push(Vec::new());
    assert_eq!(runs, expected, "{name}: {log}");
    fs::remove_file(tree.join("ran"))?;
    Ok(())
}

/// #5379, #6055: a cheat-sheet source that is deleted, moved out of the sheet or
/// has no cases runs a bounded check of the surviving sheet (an empty
/// `HGL_DOCUMENT_CASES` list, which checks all surviving sources and rejections
/// without compiling C++), instead of a whole cheat-sheet run that exceeds the
/// Linux Ready budget. The edited cases of another source run before it.
#[test]
fn a_sheet_source_without_a_case_to_run_checks_the_surviving_sheet() -> Result<()> {
    fn patch(path: &Path) -> Result<Vec<u8>> {
        let patch: &[u8] = if path.ends_with("values.hgl") {
            b"@@ -2 +2 @@\n-test ok { assert 1 == 1 }\n+test ok { assert true }\n"
        } else if path.ends_with("market.hgl") {
            b"@@ -2 +2 @@\n-export fn old() -> i64 => 1\n+export fn replay() -> i64 => 1\n"
        } else {
            b""
        };
        Ok(patch.to_vec())
    }
    let old = "1111111111111111111111111111111111111111";
    let new = "2222222222222222222222222222222222222222";
    let zero = "0000000000000000000000000000000000000000";
    let deleted = format!(":100644 000000 {old} {zero} D\0docs/cheat-sheet/test_imports.hgl\0");
    let moved = format!("{deleted}:000000 100644 {zero} {old} A\0docs/moved.hgl\0");
    let case_less = format!(":100644 100644 {old} {new} M\0docs/cheat-sheet/market.hgl\0");
    let passes = "module m\ntest ok { assert true }\n";
    let market = "module sheet.market\nexport fn replay() -> i64 => 1\n";
    for (name, raw, mut files) in [
        ("deleted", deleted, vec![]),
        ("moved", moved, vec![("docs/moved.hgl", passes)]),
        (
            "case-less",
            case_less,
            vec![("docs/cheat-sheet/market.hgl", market)],
        ),
    ] {
        let pack = packed_raw(raw.as_bytes(), &files, patch)?;
        for landing in [false, true] {
            let name = format!("{name} landing={landing}");
            assert_bounded_sheet_check(&pack, landing, &[], &name)?;
        }

        let values = "docs/cheat-sheet/values.hgl";
        files.push((values, passes));
        let raw = format!("{raw}:100644 100644 {old} {new} M\0{values}\0");
        let pack = packed_raw(raw.as_bytes(), &files, patch)?;
        let name = format!("{name} beside an edited case");
        assert_bounded_sheet_check(&pack, false, &["values.hgl"], &name)?;
    }
    Ok(())
}

/// #5379, TST-17: when a change triggers a whole cheat-sheet run (`run_sources`,
/// which omits integration tests) and also edits a cheat-sheet integration test,
/// the edited integration test runs first instead of being dropped. Ordinary
/// tests are not repeated.
#[test]
fn a_whole_cheat_sheet_run_still_runs_edited_integration_tests() -> Result<()> {
    let old = "1111111111111111111111111111111111111111";
    let new = "2222222222222222222222222222222222222222";
    let raw = format!(
        ":100644 100644 {old} {new} M\0docs/cheat-sheet/hgl.toml\0\
         :100644 100644 {old} {new} M\0docs/cheat-sheet/live.hgl\0\
         :100644 100644 {old} {new} M\0docs/cheat-sheet/market.hgl\0"
    );
    let source = "\
module m
test unit { assert true }
integration_test live { assert true }
";
    let files = [
        ("docs/cheat-sheet/hgl.toml", "source = [\".\"]\n"),
        ("docs/cheat-sheet/live.hgl", source),
        (
            "docs/cheat-sheet/market.hgl",
            "module sheet.market\nexport fn replay() -> i64 => 1\n",
        ),
    ];
    let both_patch = "\
@@ -2 +2 @@
-test unit { assert 1 == 1 }
+test unit { assert true }
@@ -3 +3 @@
-integration_test live { assert 1 == 1 }
+integration_test live { assert true }
";
    let (root, program) = packed_raw(raw.as_bytes(), &files, |path| {
        Ok(if path.ends_with("live.hgl") {
            both_patch.as_bytes().to_vec()
        } else {
            Vec::new()
        })
    })?;
    let tree = root.path();
    // The case-less market edit asks for an import check, but hgl.toml already
    // selects a whole run. It must not add a second whole run.
    for landing in [false, true] {
        let chosen = selected(tree, landing)?;
        assert!(chosen.check_sheet);
        assert_eq!(chosen.whole.len(), 1);
        let code = run_fixtures(tree, &program, &chosen, LIMITS[0], &mut Vec::<u8>::new())?;
        assert_eq!(code, 0, "landing={landing}");
        let log = fs::read_to_string(tree.join("ran"))?;
        let lines: Vec<_> = log.lines().collect();
        assert_eq!(lines.len(), 2, "{log}");
        let payload = lines[0]
            .strip_prefix("documents::the_cheat_sheet_runs_as_shown cases=")
            .expect("targeted integration run first");
        let ran_cases: Vec<WrittenCase> = serde_json::from_str(payload)?;
        assert_eq!(ran_cases.len(), 1, "{ran_cases:?}");
        assert_eq!(
            ran_cases[0].selection,
            CaseSelection::Named { integration: true }
        );
        assert_eq!(ran_cases[0].place.file, "live.hgl");
        assert_eq!(ran_cases[0].place.line, 3);
        assert_eq!(lines[1], "documents::the_cheat_sheet_runs_as_shown whole");
        fs::remove_file(tree.join("ran"))?;
    }

    // Without an edited integration test, the whole run alone suffices.
    let unit_only = "@@ -2 +2 @@\n-test unit { assert 1 == 1 }\n+test unit { assert true }\n";
    let (root, program) = packed_raw(raw.as_bytes(), &files, |path| {
        Ok(if path.ends_with("live.hgl") {
            unit_only.as_bytes().to_vec()
        } else {
            Vec::new()
        })
    })?;
    let tree = root.path();
    let chosen = selected(tree, false)?;
    assert!(chosen.check_sheet);
    let code = run_fixtures(tree, &program, &chosen, LIMITS[0], &mut Vec::<u8>::new())?;
    assert_eq!(code, 0);
    assert_eq!(
        fs::read_to_string(tree.join("ran"))?,
        "documents::the_cheat_sheet_runs_as_shown whole\n"
    );
    Ok(())
}
