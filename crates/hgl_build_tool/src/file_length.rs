//! CI gate that bounds Rust source file length under `crates/` (hgl-compiler#1248).

use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf, Prefix, PrefixComponent};

use walkdir::WalkDir;

use crate::Result;

/// Longest non-test Rust source file under `crates/` when the limit was last set
/// (hgl-compiler#1658). It holds itself down: the workspace test fails when the limit
/// is more than `SLACK_LINES` (100) above the longest file, and names the number to write.
pub(crate) const MAX_SOURCE_LINES: usize = 5727;

/// Longest Rust test file (a path under a `tests` directory) under `crates/` when the
/// limit was last set (hgl-compiler#1658). It holds itself down like [`MAX_SOURCE_LINES`].
pub(crate) const MAX_TEST_LINES: usize = 7686;

/// How far a limit may sit above the longest file it measures before the workspace
/// test asks for it to be lowered. Only the workspace test applies it: a scan of a
/// subtree or with custom caps enforces its caps and nothing more.
#[cfg(test)]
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
    #[cfg(test)]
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
    #[cfg(test)]
    pub(crate) fn max_seen(&self, kind: Kind) -> usize {
        match kind {
            Kind::Source => self.max_source,
            Kind::Test => self.max_test,
        }
    }

    #[cfg(test)]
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

/// The `[workspace]` table of the `Cargo.toml` in `dir`, if it has one (a `workspace` key
/// that is a string names a package's workspace root and does not count).
fn workspace_table(dir: &Path) -> Option<toml::Table> {
    let text = fs::read_to_string(dir.join("Cargo.toml")).ok()?;
    match text.parse::<toml::Table>().ok()?.remove("workspace")? {
        toml::Value::Table(table) => Some(table),
        _ => None,
    }
}

/// `path` as plain components: a verbatim Windows prefix (`\\?\C:`, which
/// `canonicalize` returns) becomes its ordinary form (`C:`) and `.` is dropped. `..` is
/// kept: it may follow a symbolic link, so removing it with the component before it
/// could name another tree (Cargo compares the literal path). A verbatim path takes `/`
/// as an ordinary character and keeps `.`, so a joined `exclude` entry would never
/// match it until this is done (hgl-compiler#1875). A path that is already plain comes
/// back unchanged.
fn simplified(path: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in path.components() {
        match part {
            Component::Prefix(prefix) => plain.push(plain_prefix(prefix)),
            Component::CurDir => {}
            other => plain.push(other.as_os_str()),
        }
    }
    plain
}

/// The non-verbatim spelling of a Windows path prefix (a prefix of any other kind is
/// returned as written; none occurs on other platforms).
fn plain_prefix(prefix: PrefixComponent<'_>) -> OsString {
    match prefix.kind() {
        Prefix::VerbatimDisk(disk) => OsString::from(format!("{}:", char::from(disk))),
        Prefix::VerbatimUNC(server, share) => {
            let mut unc = OsString::from(r"\\");
            unc.push(server);
            unc.push(r"\");
            unc.push(share);
            unc
        }
        _ => prefix.as_os_str().to_owned(),
    }
}

/// Whether the workspace at `dir` excludes `root` or a directory above it. Each `exclude`
/// entry is joined to `dir` and compared as a literal path prefix, as Cargo does (so
/// `./tests/x` and an absolute path work, and nothing is expanded as a glob). Both sides
/// are [`simplified`] first, so a canonical Windows path compares as a plain one.
fn excludes(workspace: &toml::Table, dir: &Path, root: &Path) -> bool {
    let dir = simplified(dir);
    let root = simplified(root);
    workspace
        .get("exclude")
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .any(|entry| root.starts_with(simplified(&dir.join(entry))))
}

/// Paths whose presence marks a directory as a project root of its own: a Git checkout
/// (`.git`) or a source export of this repository (this tool's own manifest, which no
/// fixture or unrelated tree carries; a fixture may pin a `rust-toolchain.toml` and an
/// unrelated project may have an `AGENTS.md`, so neither counts).
///
/// Each marker is a list of path components, joined one by one so the separator is the
/// platform's (a verbatim `\\?\` Windows path treats `/` as an ordinary character).
const ROOT_MARKERS: [&[&str]; 2] = [&[".git"], &["crates", "hgl_build_tool", "Cargo.toml"]];

/// Whether the workspace at `dir` excludes a project root (see [`ROOT_MARKERS`]) that
/// holds `root`: a directory from `root` up to, not including, `dir` that has a marker
/// and is itself covered by an `exclude` entry. The exclusion and the marker must name
/// the same directory, so a nested package with its own `.git` (a submodule) does not
/// bound the search while its enclosing workspace excludes only a fixture below it.
fn excludes_project_root(workspace: &toml::Table, dir: &Path, root: &Path) -> bool {
    root.ancestors()
        .take_while(|between| *between != dir)
        .filter(|between| {
            ROOT_MARKERS
                .iter()
                .any(|marker| between.join(marker.iter().collect::<PathBuf>()).exists())
        })
        .any(|project| excludes(workspace, dir, project))
}

/// The directory names above `root` that count for classification. `root` must be
/// canonical. Inside a workspace this is `root`'s path below the outermost workspace
/// root (so a fixture with a `[workspace]` of its own, even one its enclosing manifest
/// excludes, is classified as the enclosing scan classifies it). The search stops below
/// a workspace that excludes a separate project (a checkout or source export) holding
/// `root`: an unrelated outer workspace does not own a checkout. Outside any workspace it is `root`'s own name, so
/// scanning `project/tests` treats its files as the scan of `project` does.
fn path_in_workspace(root: &Path) -> PathBuf {
    let mut outermost = None;
    for dir in root.ancestors() {
        let Some(workspace) = workspace_table(dir) else {
            continue;
        };
        if excludes_project_root(&workspace, dir, root) {
            break;
        }
        outermost = Some(dir);
    }
    match outermost {
        Some(workspace) => root.strip_prefix(workspace).unwrap_or(root).to_path_buf(),
        None => root.file_name().map(PathBuf::from).unwrap_or_default(),
    }
}

/// Classify a file as source or test by its workspace path: a file under any `tests`
/// directory is a test file, and the file's own name does not count (so `emit/tests.rs`
/// is source). `in_workspace` is from [`path_in_workspace`], so narrowing the scan to
/// `crates/hgl_cli/tests` keeps the `tests` directory in view, and directories above the
/// workspace root (a checkout under `tests/`) do not count.
fn kind_of(in_workspace: &Path, relative: &Path) -> Kind {
    let inside = relative.parent().unwrap_or(Path::new(""));
    if in_workspace
        .components()
        .chain(inside.components())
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
    // Resolve `.` and `..` so the root's own directory names are known.
    let in_workspace = path_in_workspace(&root.canonicalize()?);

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
        let kind = kind_of(&in_workspace, &relative);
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

/// Check every `.rs` file under `root` against `limits` and report what exceeds them.
pub(crate) fn check(root: &Path, limits: Limits) -> Result<bool> {
    let report = scan(root, limits)?;
    if report.violations.is_empty() {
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
    Ok(false)
}

#[cfg(test)]
mod tests;
