//! Keep the CI file-length gate anchored on the workspace crates and edge cases.

use std::fs;
use std::path::Path;

use super::*;

/// The limits the gate enforces by default.
const WORKSPACE_LIMITS: Limits = Limits {
    source: MAX_SOURCE_LINES,
    test: MAX_TEST_LINES,
};

#[test]
fn workspace_crates_fit_within_limit() -> Result<()> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("crates");
    let report = scan(&crates, WORKSPACE_LIMITS)?;
    assert!(report.checked > 0);
    assert!(
        report.violations.is_empty(),
        "unexpected violations: {:?}",
        report.violations
    );
    // Each limit holds itself down: a change that shortens the longest file lowers it.
    let loose = report.loose_limits(WORKSPACE_LIMITS);
    assert!(loose.is_empty(), "{}", loose.join("; "));
    assert!(check(&crates, WORKSPACE_LIMITS)?);
    Ok(())
}

#[test]
fn file_at_limit_passes_and_over_limit_fails() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    fs::create_dir_all(root.join("pkg/src"))?;
    fs::write(root.join("pkg/src/at_limit.rs"), "line\n".repeat(5))?;
    fs::write(root.join("pkg/src/over_limit.rs"), "line\n".repeat(6))?;
    // Non-Rust files (such as vendored JS or fixtures) are ignored.
    fs::write(root.join("pkg/src/ignored.js"), "line\n".repeat(100))?;

    let limits = Limits { source: 5, test: 5 };
    let report = scan(root, limits)?;
    assert_eq!(report.checked, 2);
    assert_eq!(report.max_source, 6);
    assert_eq!(
        report.violations,
        vec![Violation {
            path: PathBuf::from("pkg/src/over_limit.rs"),
            kind: Kind::Source,
            lines: 6,
        }]
    );
    assert!(!check(root, limits)?);
    assert!(check(root, Limits { source: 6, test: 5 })?);
    Ok(())
}

#[test]
fn test_files_have_their_own_limit() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    fs::create_dir_all(root.join("pkg/tests/nested"))?;
    fs::create_dir_all(root.join("pkg/src/emit"))?;
    fs::write(root.join("pkg/tests/long.rs"), "line\n".repeat(8))?;
    fs::write(root.join("pkg/tests/nested/deep.rs"), "line\n".repeat(9))?;
    // A file named `tests.rs` is source: only a directory makes a file a test file.
    fs::write(root.join("pkg/src/emit/tests.rs"), "line\n".repeat(4))?;
    fs::write(root.join("pkg/src/lib.rs"), "line\n".repeat(5))?;

    let report = scan(root, Limits { source: 4, test: 8 })?;
    assert_eq!((report.max_source, report.max_test), (5, 9));
    assert_eq!(
        report.violations,
        vec![
            Violation {
                path: PathBuf::from("pkg/tests/nested/deep.rs"),
                kind: Kind::Test,
                lines: 9,
            },
            Violation {
                path: PathBuf::from("pkg/src/lib.rs"),
                kind: Kind::Source,
                lines: 5,
            },
        ]
    );
    Ok(())
}

#[test]
fn limit_over_the_slack_above_the_worst_file_is_loose() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    let root = scratch.path();
    fs::create_dir_all(root.join("pkg/src"))?;
    fs::create_dir_all(root.join("pkg/tests"))?;
    fs::write(root.join("pkg/src/lib.rs"), "line\n".repeat(200))?;
    fs::write(root.join("pkg/tests/it.rs"), "line\n".repeat(300))?;

    // Exactly SLACK_LINES above the worst file is allowed; one more is not.
    let tight = Limits {
        source: 200 + SLACK_LINES,
        test: 300,
    };
    let report = scan(root, tight)?;
    assert!(report.loose_limits(tight).is_empty());

    let loose = Limits {
        source: 200 + SLACK_LINES + 1,
        test: 300 + SLACK_LINES + 1,
    };
    let messages = scan(root, loose)?.loose_limits(loose);
    assert_eq!(messages.len(), 2);
    assert!(!check(root, loose)?);
    assert!(check(root, tight)?);
    assert!(
        messages[0].contains("set MAX_SOURCE_LINES to 200"),
        "{messages:?}"
    );
    assert!(
        messages[1].contains("set MAX_TEST_LINES to 300"),
        "{messages:?}"
    );
    Ok(())
}

#[test]
fn missing_root_or_empty_dir_is_rejected() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    assert!(
        scan(
            &scratch.path().join("missing"),
            Limits {
                source: 10,
                test: 10
            }
        )
        .is_err()
    );
    assert!(
        scan(
            scratch.path(),
            Limits {
                source: 10,
                test: 10
            }
        )
        .is_err()
    );
    Ok(())
}
