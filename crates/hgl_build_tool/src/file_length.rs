//! Bound Rust file length in the workspace (#1248, #1658).

use std::path::Path;
use walkdir::WalkDir;

/// Line limits for source and for files below a `tests` directory.
pub(crate) const LIMITS: [usize; 2] = [5577, 7186];

/// Report every oversized file and return the longest of each kind.
pub(crate) fn check(root: &Path, limits: [usize; 2]) -> crate::Result<[usize; 2]> {
    let manifest = hgl_test_paths::path!("CARGO_MANIFEST_DIR");
    let root = root.canonicalize()?;
    if !root.is_dir() {
        return Err(format!("{} is not a directory", root.display()).into());
    }
    // Count a narrowed root's `tests` ancestors only inside this checkout.
    let workspace = manifest.join("../..").canonicalize()?;
    let outside = root.parent().unwrap_or(&root);
    let base = if root.starts_with(&workspace) {
        &workspace
    } else {
        outside
    };
    let mut longest = [0; 2];
    let mut checked = 0;
    for entry in WalkDir::new(&root).sort_by_file_name() {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type().is_file() && path.extension().is_some_and(|ext| ext == "rs") {
            let kind = usize::from(path.strip_prefix(base)?.iter().any(|part| part == "tests"));
            let lines = std::fs::read_to_string(path)?.lines().count();
            let limit = limits[kind];
            longest[kind] = longest[kind].max(lines);
            checked += 1;
            if lines > limit {
                eprintln!("{}: {lines} lines exceeds limit {limit}", path.display());
            }
        }
    }
    if checked == 0 {
        return Err(format!("no Rust source files found under {}", root.display()).into());
    }
    let [source, test] = longest;
    println!("checked {checked} Rust files (longest source {source}, test {test})");
    Ok(longest)
}

#[test]
fn workspace_crates_fit_within_limit() -> crate::Result<()> {
    let longest = check(
        &hgl_test_paths::path!("CARGO_MANIFEST_DIR").join(".."),
        LIMITS,
    )?;
    for (lines, limit) in longest.into_iter().zip(LIMITS) {
        assert!(
            lines <= limit && limit <= lines + 100,
            "set limit {limit} to {lines}"
        );
    }
    Ok(())
}
