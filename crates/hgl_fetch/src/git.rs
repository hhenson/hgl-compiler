//! The `git` program: the commit of a tag, and one commit's tree (LIB-8).
//!
//! Each function runs `git` on a repository it is given by path, never on
//! one found from the current directory, and gives, on failure, git's own
//! last line. Nothing here knows the cache or the lock.

use std::path::Path;
use std::process::{Command, Stdio};

/// What to fetch: a release's tag, or one commit.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Want<'a> {
    /// The tag of this name (a release, LIB-8).
    Tag(&'a str),
    /// This whole commit id (a `rev`, LIB-7, or a locked commit, LIB-11).
    Commit(&'a str),
}

/// The variables by which a calling git, or the user's shell, names a
/// repository, a work tree, an index or an object store. Each is cleared,
/// so git uses only the repository named on its command line.
pub(crate) const REPOSITORY_VARIABLES: [&str; 8] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
];

/// Runs `git` with `arguments` in `directory`, and gives its standard
/// output, or git's last line on standard error.
fn run(directory: &Path, arguments: &[&str]) -> Result<String, String> {
    let mut command = Command::new("git");
    command
        .current_dir(directory)
        // Bytes as they are in the commit, whatever the user's settings.
        .args(["-c", "core.autocrlf=false"])
        .args(arguments)
        // A repository that asks for a password fails instead of waiting.
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::null());
    for variable in REPOSITORY_VARIABLES {
        command.env_remove(variable);
    }
    let output = command
        .output()
        .map_err(|error| format!("git cannot be run: {error}"))?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    Err(
        last_line(&String::from_utf8_lossy(&output.stderr)).map_or_else(
            || format!("git ended with {}", output.status),
            str::to_owned,
        ),
    )
}

/// The last line of git's standard error that is not blank (#1924, item 8).
fn last_line(stderr: &str) -> Option<&str> {
    stderr.lines().map(str::trim).rfind(|line| !line.is_empty())
}

/// The path `path` as text, for git's command line.
fn text(path: &Path) -> Result<&str, String> {
    path.to_str()
        .ok_or_else(|| format!("{} is not UTF-8", path.display()))
}

/// Makes a new bare repository at `git_dir`, whose object ids are as long
/// as `commit`: SHA-256 for 64 digits, SHA-1 otherwise. A fetch needs the
/// format of the repository it fetches from.
pub(crate) fn init(git_dir: &Path, commit: &str) -> Result<(), String> {
    let format = if commit.len() == 64 { "sha256" } else { "sha1" };
    let directory = git_dir.parent().unwrap_or(git_dir);
    run(
        directory,
        &[
            "init",
            "--quiet",
            "--bare",
            &format!("--object-format={format}"),
            "--",
            text(git_dir)?,
        ],
    )?;
    Ok(())
}

/// The commit that the tag `tag` at `address` names, peeled through an
/// annotated tag; `None` where there is no such tag. `probe` is a new bare
/// repository made for this, so that no remote of a repository around it is
/// taken for the address.
pub(crate) fn tag_commit(probe: &Path, address: &str, tag: &str) -> Result<Option<String>, String> {
    let direct = format!("refs/tags/{tag}");
    let peeled = format!("{direct}^{{}}");
    let directory = probe.parent().unwrap_or(probe);
    let listed = run(
        directory,
        &[
            "--git-dir",
            text(probe)?,
            "ls-remote",
            "--",
            address,
            &direct,
            &peeled,
        ],
    )?;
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

/// Fetches `want` from `address` alone, with no history, into the bare
/// repository `git_dir` that [`init`] made, and writes the commit's tree
/// into `tree`, which gets no `.git`. Gives the commit, peeled through a
/// tag.
pub(crate) fn fetch_tree(
    git_dir: &Path,
    tree: &Path,
    address: &str,
    want: Want,
) -> Result<String, String> {
    let directory = git_dir.parent().unwrap_or(git_dir);
    let git_dir = text(git_dir)?;
    let tree = text(tree)?;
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
    use super::last_line;

    #[test]
    fn the_last_line_that_is_not_blank_is_given() {
        let stderr = "fatal: '/x' does not appear to be a git repository\n\
                      fatal: Could not read from remote repository.\n\n\
                      Please make sure you have the correct access rights\n\
                      and the repository exists.\n\n";
        assert_eq!(last_line(stderr), Some("and the repository exists."));
        assert_eq!(last_line("\n"), None);
    }
}
