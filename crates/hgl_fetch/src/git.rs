//! The `git` program: the commit of a tag, and one commit's tree (LIB-8).
//!
//! Each function runs `git` and gives, on failure, git's own last line.
//! Nothing here knows the cache or the lock.

use std::path::Path;
use std::process::{Command, Stdio};

/// What to fetch: a release's tag, or one commit.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Want<'a> {
    /// The tag of this name (a release, LIB-8).
    Tag(&'a str),
    /// This whole commit id (a `rev`, LIB-7).
    Commit(&'a str),
}

/// Runs `git` with `arguments` in `directory`, and gives its standard
/// output, or git's last line on standard error.
fn run(directory: &Path, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .current_dir(directory)
        // Bytes as they are in the commit, whatever the user's settings.
        .args(["-c", "core.autocrlf=false"])
        .args(arguments)
        // A repository that asks for a password fails instead of waiting.
        .env("GIT_TERMINAL_PROMPT", "0")
        // The repository and index are the ones named here, not one that
        // the environment of a calling git names.
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .env_remove("GIT_OBJECT_DIRECTORY")
        .stdin(Stdio::null())
        .output()
        .map_err(|error| format!("git cannot be run: {error}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(
        failure_line(&String::from_utf8_lossy(&output.stderr)).map_or_else(
            || format!("git ended with {}", output.status),
            str::to_owned,
        ),
    )
}

/// The line of git's standard error that says what failed: its first
/// `fatal:` or `error:` line, or else its last line. Where a repository is
/// missing, git ends with a hint ("and the repository exists."), and the
/// `fatal:` line before it is the one that names the cause.
fn failure_line(stderr: &str) -> Option<&str> {
    let mut lines = stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    lines
        .clone()
        .find(|line| line.starts_with("fatal:") || line.starts_with("error:"))
        .or_else(|| lines.next_back())
}

/// The commit that the tag `tag` at `address` names, peeled through an
/// annotated tag; `None` where there is no such tag. `directory` is the
/// one a relative address is taken from.
pub(crate) fn tag_commit(
    directory: &Path,
    address: &str,
    tag: &str,
) -> Result<Option<String>, String> {
    let direct = format!("refs/tags/{tag}");
    let peeled = format!("{direct}^{{}}");
    let listed = run(directory, &["ls-remote", "--", address, &direct, &peeled])?;
    let mut found = None;
    for line in listed.lines() {
        let Some((object, name)) = line.split_once('\t') else {
            continue;
        };
        // An annotated tag is listed twice: as itself, and peeled to the
        // commit, which is the one a lock holds.
        if name == peeled {
            return Ok(Some(object.to_ascii_lowercase()));
        }
        if name == direct {
            found = Some(object.to_ascii_lowercase());
        }
    }
    Ok(found)
}

/// Fetches `want` from `address` alone, with no history, into a new
/// repository at `git_dir`, and writes the commit's tree into `tree`, which
/// gets no `.git`. Gives the commit.
pub(crate) fn fetch_tree(
    directory: &Path,
    address: &str,
    want: Want,
    git_dir: &Path,
    tree: &Path,
) -> Result<String, String> {
    let git_dir = git_dir
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", git_dir.display()))?;
    let tree = tree
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", tree.display()))?;
    run(directory, &["init", "--quiet", "--bare", "--", git_dir])?;
    let in_repository = |arguments: &[&str]| {
        let mut all = vec!["--git-dir", git_dir, "--work-tree", tree];
        all.extend_from_slice(arguments);
        run(directory, &all)
    };
    let (refspec, object) = match want {
        Want::Tag(tag) => (
            format!("+refs/tags/{tag}:refs/tags/{tag}"),
            format!("refs/tags/{tag}^{{commit}}"),
        ),
        Want::Commit(commit) => (commit.to_owned(), format!("{commit}^{{commit}}")),
    };
    in_repository(&[
        "fetch",
        "--quiet",
        "--depth",
        "1",
        "--no-tags",
        "--",
        address,
        &refspec,
    ])?;
    let commit = in_repository(&["rev-parse", "--verify", "--quiet", &object])
        .map_err(|_| format!("{object} is not a commit"))?
        .trim()
        .to_ascii_lowercase();
    // `read-tree` fills the index from the commit and `checkout-index`
    // writes it out; neither runs a hook.
    in_repository(&["read-tree", &commit])?;
    in_repository(&["checkout-index", "--all", "--force"])?;
    Ok(commit)
}

#[cfg(test)]
mod tests {
    use super::failure_line;

    #[test]
    fn the_fatal_line_is_chosen_before_a_closing_hint() {
        let stderr = "fatal: '/x' does not appear to be a git repository\n\
                      fatal: Could not read from remote repository.\n\n\
                      Please make sure you have the correct access rights\n\
                      and the repository exists.\n";
        assert_eq!(
            failure_line(stderr),
            Some("fatal: '/x' does not appear to be a git repository")
        );
    }

    #[test]
    fn the_last_line_is_chosen_where_none_is_fatal() {
        assert_eq!(failure_line("one\ntwo\n\n"), Some("two"));
        assert_eq!(failure_line("\n"), None);
    }
}
