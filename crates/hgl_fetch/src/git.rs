//! The `git` program: the commit of a tag, and one commit's tree (LIB-8).
//!
//! Each function runs `git` on a repository it is given by path, never on
//! one found from the current directory, and gives, on failure, git's own
//! last line. Nothing here knows the cache or the lock.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

use hgl_manifest::Release;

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
    run_bytes(directory, arguments).map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// Keep the original bytes when reading a candidate's manifest.
fn run_bytes(directory: &Path, arguments: &[&str]) -> Result<Vec<u8>, String> {
    let mut command = Command::new("git");
    command
        .current_dir(directory)
        // Bytes as they are in the commit, whatever the user's settings.
        .args(["-c", "core.autocrlf=false"])
        .args(arguments)
        // A repository that asks for a password fails instead of waiting.
        .env("GIT_TERMINAL_PROMPT", "0")
        // LIB-7: restrict the transports even if git's configuration allows others.
        .env("GIT_ALLOW_PROTOCOL", "https:ssh:file")
        .stdin(Stdio::null());
    for variable in REPOSITORY_VARIABLES {
        command.env_remove(variable);
    }
    let output = command
        .output()
        .map_err(|error| format!("git cannot be run: {error}"))?;
    if output.status.success() {
        return Ok(output.stdout);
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

/// LIB-10, LIB-12: give git ordinary paths for cache and temporary directories.
fn text(path: &Path) -> Result<Cow<'_, str>, String> {
    let path = path
        .to_str()
        .ok_or_else(|| format!("{} is not UTF-8", path.display()))?;
    crate::plain_path(path)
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
            &text(git_dir)?,
        ],
    )?;
    Ok(())
}

/// Lists release tags in numeric order (LIB-8). Plain fetch asks only for
/// its declared tag, while add and update ask for all tags (LIB-12).
pub(crate) fn releases(
    probe: &Path,
    address: &str,
    only: Option<Release>,
) -> Result<BTreeMap<Release, String>, String> {
    let mut args = vec!["--git-dir", ".", "ls-remote", "--tags", "--", address];
    let (direct, peeled);
    if let Some(release) = only {
        direct = format!("refs/tags/{release}");
        peeled = format!("{direct}^{{}}");
        args.extend([direct.as_str(), peeled.as_str()]);
    }
    Ok(release_tags(&run(probe, &args)?))
}

/// An annotated tag has two rows. Prefer its peeled commit in either order.
fn release_tags(listed: &str) -> BTreeMap<Release, String> {
    let mut tags = BTreeMap::new();
    for line in listed.lines() {
        let Some((object, reference)) = line.split_once('\t') else {
            continue;
        };
        let Some(tag) = reference.strip_prefix("refs/tags/") else {
            continue;
        };
        let peeled = tag.strip_suffix("^{}");
        let Ok(release) = Release::parse(peeled.unwrap_or(tag)) else {
            continue;
        };
        if peeled.is_some() {
            tags.insert(release, object.to_ascii_lowercase());
        } else {
            tags.entry(release)
                .or_insert_with(|| object.to_ascii_lowercase());
        }
    }
    tags
}

/// Reads a verified commit's root manifest, or returns `None` if the tree
/// has no blob there (LIB-2, LIB-8). Git failures remain errors.
pub(crate) fn manifest_blob(git_dir: &Path, commit: &str) -> Result<Option<Vec<u8>>, String> {
    let result = run_bytes(
        git_dir,
        &[
            "--git-dir",
            ".",
            "cat-file",
            "blob",
            &format!("{commit}:hgl.toml"),
        ],
    );
    match result {
        Ok(bytes) => Ok(Some(bytes)),
        Err(error) => {
            // Inspect the tree only on failure. Git's error text is localized.
            let entry = run(
                git_dir,
                &["--git-dir", ".", "ls-tree", commit, "--", "hgl.toml"],
            )?;
            if entry.split_whitespace().nth(1) == Some("blob") {
                Err(error)
            } else {
                Ok(None)
            }
        }
    }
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
    let commit = fetch_object(git_dir, address, want)?;
    let directory = git_dir.parent().unwrap_or(git_dir);
    let git_dir = text(git_dir)?;
    let tree = text(tree)?;
    let in_repository = |arguments: &[&str]| {
        let mut all = vec!["--git-dir", &git_dir, "--work-tree", &tree];
        all.extend_from_slice(arguments);
        run(directory, &all)
    };
    // `read-tree` fills the index from the commit and `checkout-index`
    // writes it out; neither runs a hook.
    in_repository(&["read-tree", &commit])?;
    in_repository(&["checkout-index", "--all", "--force"])?;
    Ok(commit)
}

/// Fetches a single tag or commit into the bare repository, without history.
pub(crate) fn fetch_object(git_dir: &Path, address: &str, want: Want) -> Result<String, String> {
    let (refspec, object) = match want {
        Want::Tag(tag) => (
            format!("+refs/tags/{tag}:refs/tags/{tag}"),
            format!("refs/tags/{tag}^{{commit}}"),
        ),
        Want::Commit(commit) => (commit.to_owned(), format!("{commit}^{{commit}}")),
    };
    run(
        git_dir,
        &[
            "--git-dir",
            ".",
            "fetch",
            "--quiet",
            "--depth",
            "1",
            "--no-tags",
            "--",
            address,
            &refspec,
        ],
    )?;
    let commit = run(
        git_dir,
        &[
            "--git-dir",
            ".",
            "rev-parse",
            "--verify",
            "--quiet",
            &object,
        ],
    )
    .map_err(|_| format!("{object} is not a commit"))?;
    Ok(commit.trim().to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use super::{last_line, release_tags, text};
    use std::path::Path;

    /// LIB-10, LIB-12: git receives the cache and work tree as command arguments.
    #[test]
    fn git_paths_keep_their_spelling_except_for_windows_verbatim_prefixes() {
        for (path, windows) in [
            (r"\\?\C:\cache\.fetch-\git", r"C:\cache\.fetch-\git"),
            (r"\\?\UNC\server\share\tmp\tree", r"\\server\share\tmp\tree"),
            (r"\\?\D:/tmp/./probe/", "D:/tmp/./probe/"),
            ("cache/./tree/", "cache/./tree/"),
        ] {
            let expected = if cfg!(windows) { windows } else { path };
            assert_eq!(text(Path::new(path)).unwrap(), expected);
        }
    }

    /// LIB-12: converting command arguments still rejects invalid UTF-8.
    #[cfg(unix)]
    #[test]
    fn git_paths_must_be_utf8() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;

        assert!(text(Path::new(OsStr::from_bytes(b"cache/\xff"))).is_err());
    }

    /// LIB-8: the release order is numeric. A branch or a prefixed tag is no release.
    #[test]
    fn only_release_tags_are_candidates() {
        let tags = release_tags(
            "a\trefs/tags/2026.1.9\nb\trefs/heads/2026.2.1\nc\trefs/tags/v2026.2.1\nd\trefs/tags/2026.1.10^{}\ne\trefs/tags/2026.1.10\n",
        );
        assert_eq!(tags.into_values().rev().collect::<Vec<_>>(), ["d", "a"]);
    }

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
