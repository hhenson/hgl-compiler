//! What Git says of the checkout that `check-lists` reads: whether a
//! submodule is at its pin, and what differs from where the change left its
//! base.

use std::path::Path;
use std::process::{Command, Stdio};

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
fn merge_base(root: &Path, base: &str) -> Option<String> {
    git(root, &["merge-base", "HEAD", base]).map(|commit| commit.trim().to_string())
}

/// The file `path` as `commit` has it.
fn show(root: &Path, commit: &str, path: &str) -> Option<String> {
    git(root, &["show", &format!("{commit}:{path}")])
}

/// The commit where this change left `base`, and the file `path` as it has it.
/// Without them nothing can be compared: the error says what to do.
pub(super) fn base_file(root: &Path, base: &str, path: &str) -> Result<(String, String), String> {
    // Git walks into parent repositories. A packed tree must never
    // compare its lists with a checkout surrounding the extraction.
    if !root.join(".git").exists() {
        return Err(format!(
            "{path} of the base `{base}` cannot be read: this is no Git checkout, so give --pins or --no-pins"
        ));
    }
    let found = merge_base(root, base).and_then(|commit| {
        let text = show(root, &commit, path)?;
        Some((commit, text))
    });
    found.ok_or_else(|| {
        format!(
            "{path} of the base `{base}` cannot be read: fetch the base, or name it with --base"
        )
    })
}

/// Inputs of the pin checks, shared by local checks and pack selection.
pub(crate) fn pin_paths() -> crate::Result<Vec<String>> {
    #[derive(serde::Deserialize)]
    struct Recipe {
        step: Vec<Step>,
    }
    #[derive(serde::Deserialize)]
    struct Step {
        name: String,
        paths: Option<Vec<String>>,
    }
    let recipe: Recipe = toml::from_str(include_str!("../../../../tests.toml"))?;
    recipe
        .step
        .into_iter()
        .find(|step| step.name == "check-lists-pins")
        .and_then(|step| step.paths)
        .filter(|paths| !paths.is_empty())
        .ok_or_else(|| "missing check-lists-pins paths in tests.toml".into())
}

/// Whether a path of the `check-lists-pins` step differs from `commit` in what is committed,
/// in what is staged or in the working tree. Each counts: a pin that is
/// committed and not checked out is no difference of the working tree. Where
/// Git cannot tell, it differs.
pub(super) fn pins_differ(root: &Path, commit: &str) -> crate::Result<bool> {
    let paths = pin_paths()?;
    let comparisons: [&[&str]; 3] = [&[commit, "HEAD"], &["--cached", commit], &[commit]];
    Ok(comparisons.iter().any(|compared| {
        // A submodule's uncommitted files are not a change of its pin.
        let mut arguments = vec!["diff", "--quiet", "--ignore-submodules=dirty"];
        arguments.extend_from_slice(compared);
        arguments.push("--");
        // Git takes a directory as a prefix, including submodule entries.
        arguments.extend(paths.iter().map(|path| path.trim_end_matches("/**")));
        // `--quiet` fails where there is a difference.
        git(root, &arguments).is_none()
    }))
}

/// The submodules under `spec/` whose checkout is not the pin that the index
/// holds: not checked out, at another commit, or in a merge conflict. `None`
/// where Git cannot tell.
pub(super) fn unpinned(root: &Path) -> Option<Vec<String>> {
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
