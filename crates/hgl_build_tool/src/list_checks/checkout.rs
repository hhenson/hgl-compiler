//! What Git says of the checkout that `check-lists` reads: whether a
//! submodule is at its pin, and what differs from where the change left its
//! base.
//!
//! It uses nothing else of the crate, so that `tests/check_lists.rs`, which
//! runs Git on scratch repositories, compiles this same file.

use std::path::Path;
use std::process::{Command, Stdio};

/// What selects the checks of the lists that follow the pins: the pins and
/// the hand-kept lists that those checks read (#2764). `tests.toml` names the
/// same paths. The compiler's sources are left out: the checks take minutes,
/// and most changes touch them. A change of them that leaves a pending entry
/// of the examples stale is found at night.
pub(crate) const PIN_PATHS: &[&str] = &[
    "spec",
    "crates/hgl_analyser/tests/analyser/corpus.rs",
    "crates/hgl_analyser/tests/conformance_warnings.toml",
    "crates/hgl_cli/tests/check.rs",
    "crates/hgl_hgraph/ci/unsupported_cases.toml",
];

/// What `git ARGUMENTS` prints in `root`, if it runs and succeeds.
fn git(root: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(arguments)
        .stderr(Stdio::inherit())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The commit where this change left `base`, if Git can tell.
pub(crate) fn merge_base(root: &Path, base: &str) -> Option<String> {
    git(root, &["merge-base", "HEAD", base]).map(|commit| commit.trim().to_string())
}

/// The file `path` as `commit` has it.
pub(crate) fn show(root: &Path, commit: &str, path: &str) -> Option<String> {
    git(root, &["show", &format!("{commit}:{path}")])
}

/// Whether a path of [`PIN_PATHS`] differs from `commit` in what is committed,
/// in what is staged or in the working tree. Each counts: a pin that is
/// committed and not checked out is no difference of the working tree. Where
/// Git cannot tell, it differs.
pub(crate) fn pins_differ(root: &Path, commit: &str) -> bool {
    let comparisons: [&[&str]; 3] = [&[commit, "HEAD"], &["--cached", commit], &[commit]];
    comparisons.iter().any(|compared| {
        // A submodule's uncommitted files are not a change of its pin.
        let mut arguments = vec!["diff", "--quiet", "--ignore-submodules=dirty"];
        arguments.extend_from_slice(compared);
        arguments.push("--");
        arguments.extend_from_slice(PIN_PATHS);
        // `--quiet` fails where there is a difference.
        git(root, &arguments).is_none()
    })
}

/// The submodules under `spec/` whose checkout is not the pin that the index
/// holds: not checked out, at another commit, or in a merge conflict. `None`
/// where Git cannot tell.
pub(crate) fn unpinned(root: &Path) -> Option<Vec<String>> {
    let status = git(root, &["submodule", "status", "--", "spec"])?;
    let paths = status
        .lines()
        // A line is a mark, the commit and the path; the mark of a submodule
        // at its pin is a space.
        .filter(|line| !line.starts_with(' '))
        .filter_map(|line| line.split_whitespace().nth(1))
        .map(str::to_string);
    Some(paths.collect())
}
