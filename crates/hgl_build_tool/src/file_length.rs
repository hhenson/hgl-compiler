//! CI gate that bounds Rust source file length under `crates/` (hgl-compiler#1248).

use std::fs;
use std::path::{Path, PathBuf};

use walkdir::WalkDir;

use crate::Result;

/// Longest non-test Rust source file under `crates/` when the limit was last set
/// (hgl-compiler#1658). It holds itself down: the workspace test fails when the limit
/// is more than [`SLACK_LINES`] above the longest file, and names the number to write.
pub(crate) const MAX_SOURCE_LINES: usize = 7330;

/// Longest Rust test file (a path under a `tests` directory) under `crates/` when the
/// limit was last set (hgl-compiler#1658). It holds itself down like [`MAX_SOURCE_LINES`].
pub(crate) const MAX_TEST_LINES: usize = 7820;

/// How far a limit may sit above the longest file it measures before the workspace
/// test asks for it to be lowered.
pub(crate) const SLACK_LINES: usize = 100;

/// Which of the two limits a file is measured against.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A file outside every `tests` directory.
    Source,
    /// A file under a `tests` directory (an `emit/tests.rs` file is source).
    Test,
}

impl Kind {
    /// The word used in messages.
    fn name(self) -> &'static str {
        match self {
            Kind::Source => "source",
            Kind::Test => "test",
        }
    }

    /// The constant that holds this kind's limit, named in messages.
    fn constant(self) -> &'static str {
        match self {
            Kind::Source => "MAX_SOURCE_LINES",
            Kind::Test => "MAX_TEST_LINES",
        }
    }
}

/// The two line limits, one per [`Kind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Limits {
    pub(crate) source: usize,
    pub(crate) test: usize,
}

impl Limits {
    /// The limit for `kind`.
    pub(crate) fn of(self, kind: Kind) -> usize {
        match kind {
            Kind::Source => self.source,
            Kind::Test => self.test,
        }
    }
}

/// A single Rust source file that exceeded its line limit.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Violation {
    pub(crate) path: PathBuf,
    pub(crate) kind: Kind,
    pub(crate) lines: usize,
}

/// Summary of scanning a directory of Rust source files against the line limits.
#[derive(Debug)]
pub(crate) struct ScanReport {
    pub(crate) checked: usize,
    /// Longest non-test file seen, in lines.
    pub(crate) max_source: usize,
    /// Longest test file seen, in lines.
    pub(crate) max_test: usize,
    pub(crate) violations: Vec<Violation>,
}

impl ScanReport {
    /// The longest file seen of `kind`.
    pub(crate) fn max_seen(&self, kind: Kind) -> usize {
        match kind {
            Kind::Source => self.max_source,
            Kind::Test => self.max_test,
        }
    }

    /// One message per limit set more than [`SLACK_LINES`] above the longest file it
    /// measures, each naming the number to write. Empty when every limit is tight.
    pub(crate) fn loose_limits(&self, limits: Limits) -> Vec<String> {
        [Kind::Source, Kind::Test]
            .into_iter()
            .filter_map(|kind| {
                let limit = limits.of(kind);
                let seen = self.max_seen(kind);
                (limit > seen + SLACK_LINES).then(|| {
                    format!(
                        "the {} limit {limit} is more than {SLACK_LINES} lines above the longest \
                         {} file ({seen}): set {} to {seen}",
                        kind.name(),
                        kind.name(),
                        kind.constant()
                    )
                })
            })
            .collect()
    }
}

/// Classify a path relative to the scan root: a file under any `tests` directory is a
/// test file, and the file's own name does not count (so `emit/tests.rs` is source).
fn kind_of(relative: &Path) -> Kind {
    let directories = relative.parent().unwrap_or(Path::new(""));
    if directories
        .components()
        .any(|part| part.as_os_str() == "tests")
    {
        Kind::Test
    } else {
        Kind::Source
    }
}

/// Walk `root` for `.rs` files and return a report of every file exceeding its limit,
/// sorted largest first.
pub(crate) fn scan(root: &Path, limits: Limits) -> Result<ScanReport> {
    if !root.is_dir() {
        return Err(format!("file-length root is not a directory: {}", root.display()).into());
    }

    let mut checked = 0usize;
    let mut max_source = 0usize;
    let mut max_test = 0usize;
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
        let relative = path.strip_prefix(root).unwrap_or(path).to_path_buf();
        let kind = kind_of(&relative);
        checked += 1;
        match kind {
            Kind::Source => max_source = max_source.max(lines),
            Kind::Test => max_test = max_test.max(lines),
        }
        if lines > limits.of(kind) {
            violations.push(Violation {
                path: relative,
                kind,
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
        max_source,
        max_test,
        violations,
    })
}

/// Check every `.rs` file under `root` against `limits`, and that no limit sits more
/// than [`SLACK_LINES`] above the longest file it measures. Report what fails.
pub(crate) fn check(root: &Path, limits: Limits) -> Result<bool> {
    let report = scan(root, limits)?;
    let loose = report.loose_limits(limits);
    if report.violations.is_empty() && loose.is_empty() {
        println!(
            "checked {} Rust files under {} (longest source {}, limit {}; longest test {}, limit {})",
            report.checked,
            root.display(),
            report.max_source,
            limits.source,
            report.max_test,
            limits.test
        );
        return Ok(true);
    }

    for violation in &report.violations {
        eprintln!(
            "{}: {} lines exceeds the {} limit {}",
            root.join(&violation.path).display(),
            violation.lines,
            violation.kind.name(),
            limits.of(violation.kind)
        );
    }
    for message in &loose {
        eprintln!("{message}");
    }
    Ok(false)
}

#[cfg(test)]
mod tests;
