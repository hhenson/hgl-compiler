//! Workspace version decoding and release-note checks for the repository gate.

use std::collections::BTreeSet;
use std::error::Error;
use std::fs;
use std::io;
use std::path::Path;
use std::process::Command;

use serde::Deserialize;

type Result<T> = std::result::Result<T, Box<dyn Error>>;

const MANIFEST: &str = "Cargo.toml";
const RELEASES: &str = "docs/releases/";
const CORRECTIONS: &str = "docs/release-note-corrections.txt";

/// Decode the workspace version from a Cargo manifest.
pub fn workspace_version(text: &str) -> Result<String> {
    #[derive(Deserialize)]
    struct Manifest {
        workspace: Workspace,
    }
    #[derive(Deserialize)]
    struct Workspace {
        package: Package,
    }
    #[derive(Deserialize)]
    struct Package {
        version: String,
    }

    let manifest: Manifest = toml::from_str(text)?;
    Ok(manifest.workspace.package.version)
}

fn git(root: &Path, args: &[&str]) -> Result<String> {
    let output = Command::new("git").current_dir(root).args(args).output()?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim_end()
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Each view has its own manifest and correction entries. In particular, a
/// worktree edit to either file cannot authorize an unrelated staged edit.
#[derive(Clone, Copy)]
enum Snapshot {
    Head,
    Index,
    Worktree,
}

impl Snapshot {
    fn paths(self, root: &Path, base: &str) -> Result<String> {
        let mut args = vec!["diff", "--no-renames", "--name-only", "-z"];
        match self {
            Self::Head => args.extend([base, "HEAD"]),
            Self::Index => args.extend(["--cached", base]),
            Self::Worktree => args.push(base),
        }
        args.extend(["--", RELEASES]);
        let mut paths = git(root, &args)?;
        if matches!(self, Self::Worktree) {
            paths.push_str(&git(
                root,
                &[
                    "ls-files",
                    "--others",
                    "--exclude-standard",
                    "-z",
                    "--",
                    RELEASES,
                ],
            )?);
        }
        Ok(paths)
    }

    fn corrections(self, root: &Path) -> Result<String> {
        let paths = match self {
            Self::Head => return committed_corrections(root, "HEAD"),
            Self::Index => git(root, &["ls-files", "--", CORRECTIONS])?,
            Self::Worktree => {
                return match fs::read_to_string(root.join(CORRECTIONS)) {
                    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
                    text => Ok(text?),
                };
            }
        };
        if paths.is_empty() {
            return Ok(String::new());
        }
        git(root, &["show", &format!(":{CORRECTIONS}")])
    }

    fn version(self, root: &Path) -> Result<String> {
        let text = match self {
            Self::Head => git(root, &["show", &format!("HEAD:{MANIFEST}")])?,
            Self::Index => git(root, &["show", &format!(":{MANIFEST}")])?,
            Self::Worktree => fs::read_to_string(root.join(MANIFEST))?,
        };
        workspace_version(&text)
    }
}

fn committed_corrections(root: &Path, commit: &str) -> Result<String> {
    if git(root, &["ls-tree", "--name-only", commit, "--", CORRECTIONS])?.is_empty() {
        return Ok(String::new());
    }
    git(root, &["show", &format!("{commit}:{CORRECTIONS}")])
}

fn release_of(path: &str) -> Option<&str> {
    let name = path.strip_prefix(RELEASES)?;
    if let Some((directory, _)) = name.split_once('/') {
        Some(directory)
    } else {
        name.strip_suffix(".md")
    }
}

fn numeric_release_version(version: &str) -> bool {
    version.split('.').count() == 3
        && version
            .split('.')
            .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Return the first release path that fails the policy against the merge base.
pub fn first_rejected_path(root: &Path, base: &str) -> Result<Option<String>> {
    let base = git(root, &["merge-base", "HEAD", base])?;
    let base = base.trim_end();
    let base_version = workspace_version(&git(root, &["show", &format!("{base}:{MANIFEST}")])?)?;
    let base_releases = git(
        root,
        &["ls-tree", "-rz", "--name-only", base, "--", RELEASES],
    )?;
    let base_paths: BTreeSet<_> = base_releases.split_terminator('\0').collect();
    let existing_versions: BTreeSet<_> = base_paths
        .iter()
        .filter_map(|path| release_of(path))
        .collect();
    let base_corrections = committed_corrections(root, base)?;
    for snapshot in [Snapshot::Head, Snapshot::Index, Snapshot::Worktree] {
        let paths = snapshot.paths(root, base)?;
        if paths.is_empty() {
            continue;
        }
        let version = snapshot.version(root)?;
        let corrections = snapshot.corrections(root)?;
        for path in paths.split_terminator('\0') {
            let allowed = release_of(path).is_some_and(|release| {
                let new_release = release == version
                    && release != base_version
                    && !existing_versions.contains(release);
                let correction = numeric_release_version(release)
                    && base_paths.contains(format!("{RELEASES}{release}.md").as_str())
                    && corrections.lines().any(|line| {
                        line.split_once(' ').is_some_and(|(listed, reason)| {
                            listed == release
                                && !reason.trim().is_empty()
                                && !base_corrections.lines().any(|old| old == line)
                        })
                    });
                new_release || correction
            });
            if !allowed {
                return Ok(Some(path.to_owned()));
            }
        }
    }
    Ok(None)
}

/// Report whether the repository's release files follow the merge-base policy.
pub fn check(root: &Path, base: &str) -> Result<bool> {
    if let Some(path) = first_rejected_path(root, base)? {
        eprintln!(
            "Put new release text in the next release’s notes or record a correction to an existing version in {CORRECTIONS} before editing {path}."
        );
        return Ok(false);
    }
    Ok(true)
}
