//! CI gate that bounds Rust source file length under `crates/` (hgl-compiler#1248).

use std::fs;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::Result;

/// Longest Rust source file under `crates/` at the time the gate was added,
/// ratcheted down as restructuring lands.
pub(crate) const MAX_FILE_LINES: usize = 8434;

/// A single Rust source file that exceeded the line limit.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Violation {
    pub(crate) path: PathBuf,
    pub(crate) lines: usize,
}

/// Summary of scanning a directory of Rust source files against a line limit.
#[derive(Debug)]
pub(crate) struct ScanReport {
    pub(crate) checked: usize,
    pub(crate) max_seen: usize,
    pub(crate) violations: Vec<Violation>,
}

/// Walk `root` for `.rs` files and return a report of every file exceeding `max_lines`,
/// sorted largest first.
pub(crate) fn scan(root: &Path, max_lines: usize) -> Result<ScanReport> {
    if !root.is_dir() {
        return Err(format!("file-length root is not a directory: {}", root.display()).into());
    }

    let mut checked = 0usize;
    let mut max_seen = 0usize;
    let mut violations = Vec::new();

    for entry in WalkDir::new(root).sort_by_file_name() {
        let entry = entry?;
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let contents = fs::read_to_string(path)?;
        let lines = contents.lines().count();
        checked += 1;
        max_seen = max_seen.max(lines);
        if lines > max_lines {
            let relative = path.strip_prefix(root).unwrap_or(path).to_path_buf();
            violations.push(Violation {
                path: relative,
                lines,
            });
        }
    }

    if checked == 0 {
        return Err(format!("no Rust source files found under {}", root.display()).into());
    }

    violations.sort_by(|a, b| b.lines.cmp(&a.lines).then_with(|| a.path.cmp(&b.path)));
    Ok(ScanReport {
        checked,
        max_seen,
        violations,
    })
}

/// Check every `.rs` file under `root` against `max_lines` and report violations.
pub(crate) fn check(root: &Path, max_lines: usize) -> Result<bool> {
    let report = scan(root, max_lines)?;
    if report.violations.is_empty() {
        println!(
            "checked {} Rust files under {} (longest {}, limit {max_lines})",
            report.checked,
            root.display(),
            report.max_seen
        );
        return Ok(true);
    }

    for violation in &report.violations {
        eprintln!(
            "{}: {} lines exceeds limit {max_lines}",
            root.join(&violation.path).display(),
            violation.lines
        );
    }
    Ok(false)
}

#[cfg(test)]
mod tests;
