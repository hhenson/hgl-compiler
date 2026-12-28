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

/// The directories whose change makes a run a release run, each ending in `/`.
/// `[release]` in `tests.toml` names them, and that selects the full suites
/// (#4046). `include_str!` reads the file when this crate is compiled.
fn release_directories() -> Result<Vec<String>> {
    #[derive(Deserialize)]
    struct Tests {
        release: Release,
    }
    #[derive(Deserialize)]
    struct Release {
        paths: Vec<String>,
    }

    let tests: Tests = toml::from_str(include_str!("../../../tests.toml"))?;
    let paths = tests.release.paths;
    if paths.is_empty() {
        // Without a path Git would compare the whole tree.
        return Err("tests.toml names no [release] paths".into());
    }
    let directory =
        |path: &String| format!("{}/", path.trim_end_matches("/**").trim_end_matches('/'));
    Ok(paths.iter().map(directory).collect())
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
    fn paths(self, root: &Path, base: &str, directories: &[String]) -> Result<String> {
        let mut args = vec!["diff", "--no-renames", "--name-only", "-z"];
        match self {
            Self::Head => args.extend([base, "HEAD"]),
            Self::Index => args.extend(["--cached", base]),
            Self::Worktree => args.push(base),
        }
        args.push("--");
        args.extend(directories.iter().map(String::as_str));
        let mut paths = git(root, &args)?;
        if matches!(self, Self::Worktree) {
            let mut args = vec!["ls-files", "--others", "--exclude-standard", "-z", "--"];
            args.extend(directories.iter().map(String::as_str));
            paths.push_str(&git(root, &args)?);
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

/// The release directory that holds `path`, and the version it belongs to.
fn release_of<'a>(directories: &'a [String], path: &'a str) -> Option<(&'a str, &'a str)> {
    directories.iter().find_map(|directory| {
        let name = path.strip_prefix(directory.as_str())?;
        let version = match name.split_once('/') {
            Some((version, _)) => version,
            None => name.strip_suffix(".md")?,
        };
        Some((directory.as_str(), version))
    })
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
    let directories = release_directories()?;
    let mut args = vec!["ls-tree", "-rz", "--name-only", base, "--"];
    args.extend(directories.iter().map(String::as_str));
    let base_releases = git(root, &args)?;
    let base_paths: BTreeSet<_> = base_releases.split_terminator('\0').collect();
    let existing_versions: BTreeSet<_> = base_paths
        .iter()
        .filter_map(|path| release_of(&directories, path))
        .map(|(_, version)| version)
        .collect();
    let base_corrections = committed_corrections(root, base)?;
    for snapshot in [Snapshot::Head, Snapshot::Index, Snapshot::Worktree] {
        let paths = snapshot.paths(root, base, &directories)?;
        if paths.is_empty() {
            continue;
        }
        let version = snapshot.version(root)?;
        let corrections = snapshot.corrections(root)?;
        for path in paths.split_terminator('\0') {
            let allowed = release_of(&directories, path).is_some_and(|(directory, release)| {
                let new_release = release == version
                    && release != base_version
                    && !existing_versions.contains(release);
                let correction = numeric_release_version(release)
                    && base_paths.contains(format!("{directory}{release}.md").as_str())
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

/// What an author does about the rejected `path`.
pub fn advice(path: &str) -> String {
    format!(
        "{path}: only a release cut, which sets a new workspace version in {MANIFEST}, writes release notes. Put this text in the page of the rule or guide it belongs to; the release cut collects its notes from the landed changes. To correct a published note, add its version and the reason to {CORRECTIONS}."
    )
}

/// Report whether the repository's release files follow the merge-base policy.
pub fn check(root: &Path, base: &str) -> Result<bool> {
    if let Some(path) = first_rejected_path(root, base)? {
        eprintln!("{}", advice(&path));
        return Ok(false);
    }
    Ok(true)
}
