//! #5722: the edits of a document's sources that the packer or the launcher
//! once missed, each from its patch to what the step runs.

use std::os::unix::fs::PermissionsExt;

use super::*;
use crate::executable::publish_executable;

const SHEET: &str = "docs/cheat-sheet.md";

/// A pack of a change that gave the file at `path` the text `source` by
/// `patch`. The gate runs the pricing example's commands.
fn packed(path: &str, source: &str, patch: &str) -> Result<tempfile::TempDir> {
    let root = tempfile::tempdir()?;
    let tree = root.path();
    let write = |path: &str, text: &str| {
        let path = tree.join(path);
        fs::create_dir_all(path.parent().expect("a folder"))?;
        fs::write(path, text)
    };
    write(path, source)?;
    write(
        &format!("{HARNESS}/gate.txt"),
        "documents::the_pricing_example_runs_as_shown\n",
    )?;
    write(&format!("{HARNESS}/integration.txt"), "")?;
    write(
        "target/debug/changed-test-cases.json",
        r#"{"Compared":{"cases":[],"deferred_harnesses":[],"unexamined_harnesses":[]}}"#,
    )?;
    for list in ["changed-test-paths", "changed-and-removed-paths"] {
        write(&format!("target/debug/{list}"), path)?;
    }
    documents::pack(tree, tree, path.as_bytes(), |_| {
        Ok(patch.as_bytes().to_vec())
    })?;
    Ok(root)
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
