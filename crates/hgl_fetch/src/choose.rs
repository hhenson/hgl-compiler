//! Release selection for add and update only (LIB-12, LIB-13).
//! The caller holds the project's fetch lock throughout the edit and fetch.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use hgl_manifest::{
    Edit, Lock, MANIFEST_FILE, Manifest, Parsed, Release, Requirement, STD_ADDRESS, Source,
    compiler_release, edit_project,
};

use crate::{Cache, Failure, Options, STD, git, git_failure, locate, write_atomically};

/// Which release entries to write before fetching (LIB-12).
pub enum Change {
    /// Add a library by name. Only std has a built-in address (LIB-4).
    Add(String),
    /// Add a library by git address, taking its name from its manifest (LIB-7).
    AddGit(String),
    /// Raise the entries for one library, or all of them.
    Update(Option<String>),
}

/// Each selected release and the commit whose manifest passed the check.
pub(super) type Selections = BTreeMap<String, (Release, String)>;

/// Chooses every release before writing, so a failed lookup leaves no partial edit.
pub(super) fn apply(
    options: &Options,
    file: &Path,
    change: Change,
    old: Option<&Lock>,
) -> Result<(Parsed, Selections), Failure> {
    let text = fs::read_to_string(file)
        .map_err(|e| Failure::CannotRun(format!("{} cannot be read: {e}", file.display())))?;
    let project = Manifest::parse_project(file, &text)
        .map_err(|e| Failure::Refused(e.to_string()))?
        .manifest;
    let mut selected = Selections::new();
    let edit = match change {
        Change::Update(only) => {
            for (name, requirement) in project
                .dependencies
                .iter()
                .chain(&project.test_dependencies)
            {
                if only.as_ref().is_some_and(|wanted| wanted != name) || selected.contains_key(name)
                {
                    continue;
                }
                let Requirement::Release { .. } = requirement else {
                    continue;
                };
                let address = requirement
                    .address(name)
                    .expect("a parsed release has an address");
                let from = locate(
                    project.directory(),
                    options.source_address(name, requirement, address),
                )?;
                let (_, release, commit) = newest(&from, Some(name), address, old)?;
                selected.insert(name.clone(), (release, commit));
            }
            if let Some(name) = only
                && selected.is_empty()
            {
                return Err(Failure::Refused(format!(
                    "{} has no release entry for `{name}`",
                    file.display()
                )));
            }
            Edit::Update(
                selected
                    .iter()
                    .map(|(name, (release, _))| (name.clone(), *release))
                    .collect(),
            )
        }
        Change::Add(name) => {
            if name != STD {
                return Err(Failure::Refused(format!(
                    "only `std` is found by name, use `hgl add --git ADDRESS` for `{name}`"
                )));
            }
            let from = locate(
                project.directory(),
                options.std_address.as_deref().unwrap_or(STD_ADDRESS),
            )?;
            let (_, release, commit) = newest(&from, Some(STD), STD_ADDRESS, old)?;
            selected.insert(name.clone(), (release, commit));
            Edit::Add {
                name,
                git: None,
                release,
            }
        }
        Change::AddGit(address) => {
            if address.is_empty() || address.starts_with('-') {
                return Err(Failure::Refused(
                    "a git address cannot be empty or begin with `-`".to_owned(),
                ));
            }
            let from = locate(project.directory(), &address)?;
            let (name, release, commit) = newest(&from, None, &address, old)?;
            selected.insert(name.clone(), (release, commit));
            Edit::Add {
                name,
                git: Some(address),
                release,
            }
        }
    };
    let edited = edit_project(file, &text, edit).map_err(|e| Failure::Refused(e.to_string()))?;
    if edited != text {
        // An editor need not take the fetch lock. Keep edits made while git ran.
        check_unchanged(file, &text)?;
        write_atomically(file, &edited).map_err(|e| {
            Failure::CannotRun(format!("{} cannot be written: {e}", file.display()))
        })?;
    }
    // LIB-10: resolve only the verified snapshot. A reread could pair another
    // address with a commit selected here, even when the release is unchanged.
    Ok((selected_project(file, &edited)?, selected))
}

fn selected_project(file: &Path, edited: &str) -> Result<Parsed, Failure> {
    check_unchanged(file, edited)?;
    Manifest::parse_project(file, edited).map_err(|e| Failure::Refused(e.to_string()))
}

fn check_unchanged(file: &Path, expected: &str) -> Result<(), Failure> {
    let bytes = fs::read(file)
        .map_err(|e| Failure::CannotRun(format!("{} cannot be read: {e}", file.display())))?;
    if bytes != expected.as_bytes() {
        return Err(Failure::CannotRun(format!(
            "{} changed while choosing releases, retry",
            file.display()
        )));
    }
    Ok(())
}

/// LIB-8, LIB-13: read tags in descending numeric order and stop as soon as
/// a manifest permits this compiler. The tag's own number is not a compiler bound.
fn newest(
    from: &str,
    expected: Option<&str>,
    address: &str,
    old: Option<&Lock>,
) -> Result<(String, Release, String), Failure> {
    let stage = tempfile::tempdir()
        .map_err(|error| Failure::CannotRun(format!("cannot stage a tag lookup: {error}")))?;
    let probe = stage.path().join("probe");
    let failed = |line: String| match expected {
        Some(name) => git_failure(name, from, &line),
        None => Failure::CannotRun(format!("cannot read releases from {from}: {line}")),
    };
    let releases = git::init(&probe, "")
        .and_then(|()| git::releases(&probe, from, None))
        .map_err(failed)?;
    // LIB-10: the listing can reveal a moved tag even if an update
    // would replace the locked release with a newer one.
    if let Some(lock) = old {
        for library in &lock.libraries {
            if let Source::Release {
                release,
                git,
                commit,
            } = &library.source
                && git == address
                && let Some(seen) = releases.get(release)
                && seen != commit
            {
                return Err(crate::moved(
                    &library.name,
                    &release.to_string(),
                    from,
                    commit,
                    seen,
                ));
            }
        }
    }
    let compiler = compiler_release();
    let repo = stage.path().join("candidates");
    if let Some(object) = releases.values().next() {
        git::init(&repo, object).map_err(failed)?;
    }
    for (release, listed) in releases.into_iter().rev() {
        let tag = release.to_string();
        let git_error = |line| failed(format!("{release}: {line}"));
        let commit = git::fetch_object(&repo, from, git::Want::Tag(&tag)).map_err(git_error)?;
        // LIB-10: report both commits even if the new one has no manifest.
        if commit != listed {
            return Err(crate::moved(
                expected.unwrap_or(from),
                &tag,
                from,
                &listed,
                &commit,
            ));
        }
        let refuse = |message: String| Failure::Refused(format!("{from} at {release}: {message}"));
        let bytes = git::manifest_blob(&repo, &commit)
            .map_err(git_error)?
            .ok_or_else(|| {
                refuse(format!(
                    "expected a {MANIFEST_FILE} file at the repository root"
                ))
            })?;
        let text = std::str::from_utf8(&bytes)
            .map_err(|_| refuse(format!("{MANIFEST_FILE} is not UTF-8")))?;
        let manifest = Manifest::parse(Path::new(MANIFEST_FILE), text)
            .map_err(|e| refuse(e.to_string()))?
            .manifest;
        if manifest.needs_later_compiler(&compiler) {
            continue;
        }
        let library = manifest
            .library
            .as_ref()
            .ok_or_else(|| refuse(format!("{MANIFEST_FILE} has no `[library]` table")))?;
        // LIB-12: a release the resolver cannot use must not enter hgl.toml.
        manifest
            .check_library(expected.unwrap_or(&library.name))
            .map_err(|e| refuse(e.to_string()))?;
        Cache::check_name(&library.name).map_err(Failure::Refused)?;
        return Ok((library.name.clone(), release, commit));
    }
    Err(Failure::Refused(format!(
        "{from} has no release compatible with compiler {compiler}"
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// LIB-10: simulate an editor changing the address after publication.
    /// Reject before resolution can reuse a cached commit of the same release.
    #[test]
    fn an_address_change_after_publication_invalidates_the_selection() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(MANIFEST_FILE);
        let edited = "[dependencies]\nrates = { git = '../a', release = '2026.1.1' }\n";
        fs::write(&file, edited).unwrap();
        selected_project(&file, edited).unwrap();
        fs::write(&file, edited.replace("../a", "../b")).unwrap();
        let error = selected_project(&file, edited).unwrap_err();
        assert!(error.message().contains("changed while choosing releases"));
    }
}
