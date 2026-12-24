//! What Git says of the checkout that `check-lists` reads: whether a
//! submodule is at its pin, and what differs from where the change left its
//! base.
//!
//! It uses nothing else of the crate, so that `tests/check_lists.rs`, which
//! runs Git on scratch repositories, compiles this same file.

use std::path::Path;
use std::process::{Command, Stdio};

/// What selects the checks of the lists that follow the pins: the pins, the
/// hand-kept lists that those checks read (#2764), and the test helpers that
/// count their cases and read their annotations. `tests.toml` names the same
/// paths.
///
/// The compiler's sources are left out, `hgl_runner` and `hgl_cli` among
/// them: the checks take minutes, and most changes touch them. So what such a
/// change does to the examples is found at night unless another test sees it:
/// a pending entry that it leaves stale, and also a regression, a valid
/// example that is refused or a stated rejection that is missed.
pub(crate) const PIN_PATHS: &[&str] = &[
    "spec",
    "crates/hgl_analyser/tests/analyser/common/mod.rs",
    "crates/hgl_analyser/tests/analyser/corpus.rs",
    "crates/hgl_analyser/tests/conformance_warnings.toml",
    "crates/hgl_cli/tests/check.rs",
    "crates/hgl_cli/tests/common/cases.rs",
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

/// The commit where this change left `base`, and the file `path` as it has it.
/// Without them nothing can be compared: the error says what to do.
pub(crate) fn base_file(root: &Path, base: &str, path: &str) -> Result<(String, String), String> {
    let found = merge_base(root, base).and_then(|commit| {
        let text = show(root, &commit, path)?;
        Some((commit, text))
    });
    found.ok_or_else(|| {
        let advice = if root.join(".git").exists() {
            "fetch the base, or name it with --base"
        } else {
            "this is no Git checkout, so give --pins or --no-pins, which compare nothing with it"
        };
        format!("{path} of the base `{base}` cannot be read: {advice}")
    })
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
