//! Keep the CI file-length gate anchored on the workspace crates and edge cases.

use std::fs;
use std::path::Path;

use super::*;

#[test]
fn workspace_crates_fit_within_limit() -> Result<()> {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join("crates");
    let report = scan(&crates, MAX_FILE_LINES)?;
    assert!(report.checked > 0);
    assert!(
        report.max_seen <= MAX_FILE_LINES,
        "longest file ({}) exceeds {MAX_FILE_LINES}: {:?}",
        report.max_seen,
        report.violations
    );
    assert!(
        report.violations.is_empty(),
        "unexpected violations: {:?}",
        report.violations
    );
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

    let report = scan(root, 5)?;
    assert_eq!(report.checked, 2);
    assert_eq!(report.max_seen, 6);
    assert_eq!(
        report.violations,
        vec![Violation {
            path: PathBuf::from("pkg/src/over_limit.rs"),
            lines: 6,
        }]
    );
    assert!(!check(root, 5)?);
    assert!(check(root, 6)?);
    Ok(())
}

#[test]
fn missing_root_or_empty_dir_is_rejected() -> Result<()> {
    let scratch = tempfile::tempdir()?;
    assert!(scan(&scratch.path().join("missing"), 10).is_err());
    assert!(scan(scratch.path(), 10).is_err());
    Ok(())
}
