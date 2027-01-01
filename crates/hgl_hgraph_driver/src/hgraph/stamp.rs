//! The content key and the successful build it vouches for. The workspace
//! lock covers reading, clearing and publishing the stamp.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind, Read as _};
use std::path::{Component, Path};

use hgl_analyser::denied::Denied;
use hgl_driver::cases::Action;
use hgl_driver::tree::SourcePath;
use hgl_runner::{CaseKind, Selection};
use serde::{Deserialize, Serialize};

use super::build::{
    CORE_WRAPPER, Workspace, application_target, test_target_stem, write_if_changed,
};
use super::plan::Program;
use super::providers::{Files, Names, Root};
use crate::LimitArgs;
use crate::replace::Replacements;

const FILE: &str = ".hgl-built.json";
const PREVIOUS: &str = ".hgl-previous-build.json";
/// Both stamp paths can be changed when a build starts.
pub(super) const STAMP_FILES: [&str; 2] = [FILE, PREVIOUS];
const VERSION: u32 = 2;

/// Which launches a successful build covers. The full case inventory
/// alone cannot say which tests an entry registered (#3790).
#[derive(Debug, Default, Deserialize, Serialize)]
pub(super) enum Coverage {
    /// All units, providers and entries of this inventory.
    #[default]
    Full,
    /// One or more production applications, identified by their artifacts.
    Applications,
    /// Qualified identities registered in the stamped test executables.
    Named(BTreeSet<String>),
    /// Whole modules selected for the debugger.
    DebugTests,
}

/// The inventory or launch a cache hit has to satisfy.
#[derive(Clone, Copy)]
pub(super) enum Request<'a> {
    /// All artifacts, with or without tests.
    Build(bool),
    /// The application named by the caller, or the only application.
    Run(Option<&'a str>),
    /// A named selection, including its source and kind filters.
    Named(&'a Selection),
}

/// A successful build for one input key, with its recorded artifacts.
#[derive(Deserialize, Serialize)]
pub(super) struct Stamp {
    version: u32,
    key: String,
    artifacts: Vec<Artifact>,
    /// Earlier or optional compiler-written files, including debug copies,
    /// exported compilation databases and results. The fixed Core wrapper
    /// keeps its original digest even after edits. These records alone
    /// never authorize reuse.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    retained_artifacts: Vec<Artifact>,
    /// The manifest and generated files verified before a warm export.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    export_inputs: Vec<Artifact>,
    /// NATIVE-7: a build without PCH observed the wrapper missing. An
    /// older stamp cannot claim a file later created at that path.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    core_wrapper_removed: bool,
    /// Older stamps can still supply artifact digests. The compiler
    /// executable is part of the key, so they cannot give a cache hit.
    #[serde(default)]
    coverage: Coverage,
    /// The program's built applications and, where built, its tests.
    pub(super) program: Program,
}

#[derive(Serialize)]
struct StampRef<'a> {
    version: u32,
    key: &'a str,
    artifacts: &'a [Artifact],
    #[serde(skip_serializing_if = "<[Artifact]>::is_empty")]
    retained_artifacts: &'a [Artifact],
    #[serde(skip_serializing_if = "<[Artifact]>::is_empty")]
    export_inputs: &'a [Artifact],
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    core_wrapper_removed: bool,
    coverage: &'a Coverage,
    program: &'a Program,
}

/// The last successful build's digests. An invalidated stamp is kept
/// only to verify incremental inputs and never permits direct reuse.
pub(super) struct PreviousBuild {
    /// The artifact inventory from the last successful build.
    pub(super) stamp: Stamp,
    /// The build before `stamp`, still present in `.hgl-previous-build.json`
    /// after a replacement build succeeds.
    earlier: Option<Stamp>,
    active: bool,
}

impl PreviousBuild {
    /// Was the outer inventory built with tests? A first failed build
    /// can leave only optional output digests with no program key.
    pub(super) fn includes_tests(&self) -> Option<bool> {
        (!self.stamp.key.is_empty()).then_some(self.stamp.program.tests.is_some())
    }

    /// Finds the current stamp, or the previous one after a failed build.
    pub(super) fn read(workspace: &Workspace) -> Option<Self> {
        Self::read_dir(&workspace.directory)
    }

    /// Reads the stamps of `directory` directly, without holding its lock
    /// handle (used by `providers` when walking a workspace reached through a
    /// symlink).
    pub(super) fn read_dir(directory: &Path) -> Option<Self> {
        Self::read_checked(directory).ok().flatten()
    }

    /// Report I/O failures before a build or clean can discard ownership.
    pub(super) fn read_checked(directory: &Path) -> io::Result<Option<Self>> {
        let earlier = Stamp::read_checked(directory, PREVIOUS)?;
        if let Some(stamp) = Stamp::read_checked(directory, FILE)? {
            return Ok(Some(Self {
                stamp,
                earlier,
                active: true,
            }));
        }
        Ok(earlier.map(|stamp| Self {
            stamp,
            earlier: None,
            active: false,
        }))
    }

    /// All regular-file stamps present in the workspace, newest first.
    pub(super) fn stamps(&self) -> impl Iterator<Item = &Stamp> {
        std::iter::once(&self.stamp).chain(self.earlier.as_ref())
    }

    /// Checks an independently discovered workspace file against the newest
    /// stamp entry recorded for `relative` across the workspace's stamps.
    pub(super) fn matches_artifact(&self, directory: &Path, relative: &str) -> bool {
        self.check_artifact(directory, relative).unwrap_or(false)
    }

    /// Check recorded ownership, reporting read failures to clean.
    pub(super) fn check_artifact(&self, directory: &Path, relative: &str) -> io::Result<bool> {
        match self
            .stamps()
            .find_map(|stamp| stamp.recorded_artifact(relative))
        {
            Some(artifact) => artifact.check(directory),
            None => Ok(false),
        }
    }

    /// A recorded build wrote the fixed Core wrapper. An edit invalidates
    /// export reuse but does not turn this output into a provider input.
    pub(super) fn wrote_core_wrapper(&self) -> bool {
        self.stamp.core_wrapper().is_some()
            || !self.stamp.core_wrapper_removed
                && self
                    .earlier
                    .as_ref()
                    .is_some_and(|stamp| stamp.core_wrapper().is_some())
    }

    /// A warm export needs the stamped manifest and its generated inputs.
    pub(super) fn can_export(&self, workspace: &Workspace) -> bool {
        self.active
            && !self.stamp.export_inputs.is_empty()
            && self
                .stamp
                .export_inputs
                .iter()
                .all(|input| input.matches(&workspace.directory))
    }

    /// Only a current stamp vouches for an executable that can run now.
    pub(super) fn reusable(&self, workspace: &Workspace, key: &str, request: Request<'_>) -> bool {
        self.active && self.stamp.reusable(workspace, key, request)
    }

    /// Growing a module's entry must keep its previous registrations.
    /// A changed snapshot starts over, even if the module name survives.
    pub(super) fn registrations(&self, key: &str) -> Option<&BTreeSet<String>> {
        match &self.stamp.coverage {
            Coverage::Named(names) if self.stamp.key == key => Some(names),
            _ => None,
        }
    }

    /// The complete case inventory for an active snapshot, even if only
    /// some of its test executables were built.
    pub(super) fn test_inventory(&self, key: &str) -> Option<&Program> {
        if self.active
            && self.stamp.key == key
            && self.stamp.has_case_sites()
            && self.stamp.program.rejection_owners.is_some()
        {
            self.stamp
                .program
                .tests
                .as_ref()
                .map(|_| &self.stamp.program)
        } else {
            None
        }
    }

    /// Whether all selected test executables belong to this active build.
    pub(super) fn tests_reusable(
        &self,
        workspace: &Workspace,
        key: &str,
        stems: &BTreeSet<&str>,
    ) -> bool {
        self.test_inventory(key).is_some()
            && matches!(self.stamp.coverage, Coverage::Full | Coverage::DebugTests)
            && self.stamp.covers_tests(workspace, stems)
    }

    /// A failed discovery or an editor's save can leave the index incomplete
    /// or stale. Check both stamps against the current roots under lock (#3476).
    pub(super) fn withdraw_if_safe(workspace: &Workspace) -> Result<(), String> {
        let Some(build) = Self::read(workspace).filter(|build| build.active) else {
            return Ok(());
        };
        let mut paths = Vec::new();
        for root in &workspace.roots {
            match fs::metadata(&root.path) {
                Ok(metadata) if metadata.is_dir() => {
                    hgl_driver::source::walk_sources(&root.path, |path| {
                        paths.push(SourcePath::given(path))
                    })
                    .map_err(|error| format!("{}: {error}", root.path.display()))?;
                }
                Ok(_) => paths.push(root.clone()),
                Err(error) if error.kind() == ErrorKind::NotFound => continue,
                Err(error) => return Err(format!("{}: {error}", root.path.display())),
            }
        }
        let check = |path: &Path| super::inputs::check_output(path, &paths, "build stamp");
        let active = workspace.directory.join(FILE);
        check(&active)?;
        let previous = workspace.directory.join(PREVIOUS);
        // Never move a stamp over an input or unrecognized contents on
        // failure. In that case withdraw only the active stamp.
        if check(&previous).is_err()
            || (build.earlier.is_none()
                && !matches!(fs::symlink_metadata(&previous), Err(e) if e.kind() == ErrorKind::NotFound))
        {
            return remove(&active);
        }
        Self::withdraw(workspace, Some(&build))
    }

    /// A changed identity still fails the build, even if a fresh check
    /// allows us to withdraw permission to reuse the previous executable.
    pub(super) fn invalidate(workspace: &Workspace, previous: Option<&Self>) -> Result<(), String> {
        // A failed production open leaves only a mixed hit to check. SDK,
        // input and key failures must leave its test stamp active.
        if workspace.production_error.is_some() {
            return Ok(());
        }
        if let Err(reason) = workspace.inputs.validate() {
            Self::withdraw_if_safe(workspace).map_err(|error| format!("{reason} ({error})"))?;
            return Err(reason);
        }
        Self::withdraw(workspace, previous)
    }

    /// Atomically withdraws permission to run and keeps the digests. A
    /// later failure with no active stamp leaves those digests alone.
    /// When an older `.hgl-previous-build.json` holds still-verified entries
    /// absent from the active stamp (for example, a 0.2.9 debug build followed
    /// by a 0.2.9 release build), persist them into the replacement previous
    /// stamp with last-write precedence before withdrawing `.hgl-built.json`.
    fn withdraw(workspace: &Workspace, previous: Option<&Self>) -> Result<(), String> {
        let path = workspace.directory.join(FILE);
        let Some(build) = previous.filter(|build| build.active) else {
            return remove(&path);
        };
        if let Some(earlier) = &build.earlier {
            // Renaming hard links to the same file leaves both names in
            // place. The previous name already retains these digests.
            if super::build::same_file(&path, &workspace.directory.join(PREVIOUS))? {
                return remove(&path);
            }
            let mut merged_retained = build.stamp.retained_artifacts.clone();
            let mut seen: HashSet<&str> = build
                .stamp
                .retained_artifacts
                .iter()
                .chain(&build.stamp.artifacts)
                .map(|artifact| artifact.path.as_str())
                .collect();
            // Keep the original digest through withdrawal, even if an edit
            // is what prompted the rebuild. Provider discovery runs again
            // before generation, when only the previous stamp remains.
            let mut carried = false;
            if !build.stamp.core_wrapper_removed
                && build.stamp.core_wrapper().is_none()
                && let Some(wrapper) = earlier.retained_core_wrapper(workspace)
            {
                merged_retained.push(wrapper);
                carried = true;
            }
            seen.insert(CORE_WRAPPER);
            for artifact in earlier.retained_artifacts.iter().chain(&earlier.artifacts) {
                if seen.insert(artifact.path.as_str()) && artifact.matches(&workspace.directory) {
                    merged_retained.push(artifact.clone());
                    carried = true;
                }
            }
            if carried {
                let json = serde_json::to_string(&StampRef {
                    version: VERSION,
                    key: &build.stamp.key,
                    artifacts: &build.stamp.artifacts,
                    retained_artifacts: &merged_retained,
                    export_inputs: &build.stamp.export_inputs,
                    core_wrapper_removed: build.stamp.core_wrapper_removed,
                    coverage: &build.stamp.coverage,
                    program: &build.stamp.program,
                })
                .map_err(|error| error.to_string())?;
                write_if_changed(&workspace.directory.join(PREVIOUS), &json)?;
                return remove(&path);
            }
        }
        match fs::rename(&path, workspace.directory.join(PREVIOUS)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(format!(
                "{} could not be invalidated: {error}",
                path.display()
            )),
        }
    }
}

/// The relative path and BLAKE3 digest of a generated build artifact.
#[derive(Clone, Deserialize, Serialize)]
struct Artifact {
    path: String,
    digest: String,
}

impl Artifact {
    fn snapshot(directory: &Path, path: &str) -> Option<Self> {
        Some(Self {
            path: path.to_string(),
            digest: Self::digest(directory, path)?.to_string(),
        })
    }

    fn digest(directory: &Path, name: &str) -> Option<blake3::Hash> {
        Self::read_digest(directory, name).ok().flatten()
    }

    fn read_digest(directory: &Path, name: &str) -> io::Result<Option<blake3::Hash>> {
        let path = Path::new(name);
        if !path
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
        {
            return Ok(None);
        }
        read_regular(&directory.join(path), file_digest)
    }

    fn check(&self, directory: &Path) -> io::Result<bool> {
        Ok(Self::read_digest(directory, &self.path)?
            .is_some_and(|hash| hash.to_hex().as_str() == self.digest))
    }

    fn matches(&self, directory: &Path) -> bool {
        self.check(directory).unwrap_or(false)
    }

    fn matches_build(&self, directory: &Path) -> bool {
        self.matches(directory) && runnable(directory, &self.path)
    }
}

fn read_regular<T>(
    path: &Path,
    read: impl FnOnce(&Path) -> io::Result<T>,
) -> io::Result<Option<T>> {
    let result = match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => read(path).map(Some),
        Ok(_) => return Ok(None),
        Err(error) => Err(error),
    };
    match result {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(io::Error::new(
            error.kind(),
            format!("{}: {error}", path.display()),
        )),
        Ok(value) => Ok(value),
    }
}

#[cfg(unix)]
fn runnable(directory: &Path, name: &str) -> bool {
    if !name.starts_with("bin/") && !name.starts_with("run/") {
        return true;
    }
    let path = directory.join(name);
    fs::symlink_metadata(&path).is_ok_and(|metadata| metadata.is_file()) && executable(&path)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn executable(path: &Path) -> bool {
    use nix::unistd::{AccessFlags, access};

    access(path, AccessFlags::X_OK).is_ok()
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
fn executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt as _;

    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn runnable(_: &Path, _: &str) -> bool {
    true
}

impl Stamp {
    /// Only the fixed generated text at the wrapper path proves ownership.
    fn core_wrapper(&self) -> Option<&Artifact> {
        let digest = blake3::hash(super::build::core_wrapper_text().as_bytes()).to_hex();
        self.export_inputs
            .iter()
            .chain(&self.retained_artifacts)
            .find(|input| input.path == CORE_WRAPPER && input.digest == digest.as_str())
    }

    /// Carry ownership separately from the files needed for a warm export.
    fn retained_core_wrapper(&self, workspace: &Workspace) -> Option<Artifact> {
        let wrapper = self.core_wrapper()?;
        fs::symlink_metadata(workspace.directory.join(CORE_WRAPPER))
            .is_ok_and(|entry| entry.is_file())
            .then(|| wrapper.clone())
    }

    fn read(workspace: &Workspace, name: &str) -> Option<Self> {
        Self::read_checked(&workspace.directory, name)
            .ok()
            .flatten()
    }

    fn read_checked(directory: &Path, name: &str) -> io::Result<Option<Self>> {
        let bytes = read_regular(&directory.join(name), |path| fs::read(path))?;
        Ok(bytes
            .and_then(|bytes| serde_json::from_slice::<Stamp>(&bytes).ok())
            .filter(|stamp| stamp.version == VERSION))
    }

    fn recorded_artifact(&self, relative: &str) -> Option<&Artifact> {
        // `retained_artifacts` records later writes onto an existing stamp
        // (such as debug copies written during a failed upgrade), so it takes
        // precedence over the older successful build's `artifacts`.
        self.retained_artifacts
            .iter()
            .chain(&self.artifacts)
            .find(|artifact| artifact.path == relative)
    }

    /// Older stamps can supply digests but lack the case locations.
    fn has_case_sites(&self) -> bool {
        self.program
            .tests
            .iter()
            .flatten()
            .all(|case| case.site.place.line != 0)
    }

    fn reusable(&self, workspace: &Workspace, key: &str, request: Request<'_>) -> bool {
        if self.key != key || !self.has_case_sites() {
            return false;
        }
        let tests = self.program.tests.as_deref();
        let cases = tests.unwrap_or_default();
        // TST-13, TST-14: ordinary commands must check rejection owners
        // omitted by a test build, whatever their recorded outcome.
        if match request {
            Request::Build(want_tests) => {
                want_tests != tests.is_some()
                    || want_tests && self.program.rejection_owners.is_none()
            }
            Request::Named(_) => tests.is_none() || self.program.rejection_owners.is_none(),
            Request::Run(_) => self.program.rejection_owners.as_ref().map_or_else(
                || cases.iter().any(|case| case.kind == CaseKind::Rejection),
                |owners| !owners.is_empty(),
            ),
        } {
            return false;
        }
        match (&self.coverage, request) {
            (Coverage::Full, _) => {}
            (Coverage::Named(names), Request::Named(selection)) => {
                let mut stems = BTreeSet::new();
                for case in cases.iter().filter(|case| case.selected(selection)) {
                    if let Action::Run(test) = &case.action {
                        if !names.contains(&case.identity) {
                            return false;
                        }
                        stems.insert(test.stem.as_str());
                    }
                }
                return self.covers_tests(workspace, &stems);
            }
            (Coverage::Applications, Request::Run(named)) => {
                let path = match (named, self.program.applications.as_slice()) {
                    (Some(path), _) => path,
                    (None, [only]) => &only.path,
                    _ => return false,
                };
                return self
                    .verified_paths(workspace)
                    .is_some_and(|paths| paths.contains(application_target(path).as_str()));
            }
            _ => return false,
        }
        let Some(artifacts) = self.verified_paths(workspace) else {
            return false;
        };
        let listed = |name: String| artifacts.contains(name.as_str());
        self.program
            .applications
            .iter()
            .filter(|app| app.blocked.is_none())
            .all(|app| listed(application_target(&app.path)))
            && self
                .program
                .tests
                .iter()
                .flatten()
                .all(|case| match &case.action {
                    Action::Checked(_) => true,
                    Action::Run(test) => listed(test_target_stem(&test.stem)),
                })
    }

    fn covers_tests(&self, workspace: &Workspace, stems: &BTreeSet<&str>) -> bool {
        self.verified_paths(workspace).is_some_and(|paths| {
            stems
                .iter()
                .all(|stem| paths.contains(test_target_stem(stem).as_str()))
        })
    }

    fn verified_paths(&self, workspace: &Workspace) -> Option<HashSet<&str>> {
        self.artifacts
            .iter()
            .map(|artifact| {
                artifact
                    .matches_build(&workspace.directory)
                    .then_some(artifact.path.as_str())
            })
            .collect()
    }

    /// Unverified outputs cannot serve as Ninja's incremental inputs. Only
    /// remove paths named by the current build plan, never paths from the stamp.
    pub(super) fn remove_unverified(
        previous: Option<&Self>,
        workspace: &Workspace,
        paths: &[String],
    ) -> Result<(), String> {
        let known: HashMap<_, _> = previous
            .into_iter()
            .flat_map(|stamp| &stamp.artifacts)
            .map(|artifact| (artifact.path.as_str(), artifact))
            .collect();
        for path in paths {
            if !known
                .get(path.as_str())
                .is_some_and(|a| a.matches_build(&workspace.directory))
            {
                remove(&workspace.directory.join(path))?;
            }
        }
        Ok(())
    }

    /// Reads the artifacts Ninja built or checked before publishing them.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn describe(
        workspace: &Workspace,
        key: &str,
        artifacts: Vec<String>,
        program: &Program,
        coverage: &Coverage,
        previous: Option<&Self>,
        history: Option<&PreviousBuild>,
        output: &hgl_hgraph::Output,
        core_wrapper: Option<&str>,
    ) -> Result<String, String> {
        // A partial build keeps earlier, still verified artifacts of the
        // same source snapshot. A different key gets a fresh inventory.
        let new: HashSet<_> = artifacts.iter().map(String::as_str).collect();
        let mut retained: Vec<_> = previous
            .filter(|previous| previous.key == key && !matches!(coverage, Coverage::Full))
            .into_iter()
            .flat_map(|previous| &previous.artifacts)
            .filter(|artifact| {
                !new.contains(artifact.path.as_str())
                    && artifact.matches_build(&workspace.directory)
            })
            .cloned()
            .collect();
        let artifacts = artifacts
            .into_iter()
            .map(|path| {
                let digest = Artifact::digest(&workspace.directory, &path)
                    .ok_or_else(|| format!("the build did not produce {path}"))?
                    .to_hex()
                    .to_string();
                if !runnable(&workspace.directory, &path) {
                    return Err(format!("the build did not produce a runnable {path}"));
                }
                Ok(Artifact { path, digest })
            })
            .collect::<Result<Vec<_>, String>>()?;
        retained.extend(artifacts);

        // Carry forward recorded provenance for still-unmodified artifacts and
        // optional workspace files (retired objects, executables, debug copies,
        // exported compilation databases, and recorded test or run results).
        // Within each stamp, `retained_artifacts` holds later writes than
        // `artifacts` and takes precedence for the same path.
        let mut seen: HashSet<&str> = retained.iter().map(|a| a.path.as_str()).collect();
        let mut retained_artifacts = Vec::new();
        // The wrapper's original digest survives edits. Handle it separately
        // from artifacts whose current bytes must still match.
        seen.insert(CORE_WRAPPER);
        for stamp in history.into_iter().flat_map(PreviousBuild::stamps) {
            for artifact in stamp.retained_artifacts.iter().chain(&stamp.artifacts) {
                if seen.insert(artifact.path.as_str()) && artifact.matches(&workspace.directory) {
                    retained_artifacts.push(artifact.clone());
                }
            }
        }

        let mut export_inputs = Vec::new();
        if matches!(coverage, Coverage::Full) {
            export_inputs = std::iter::once(super::build::MANIFEST)
                .chain(core_wrapper)
                .chain(output.files.iter().map(|file| file.path.as_str()))
                .map(|path| Artifact::snapshot(&workspace.directory, path))
                .collect::<Option<Vec<_>>>()
                .unwrap_or_default();
        }
        let mut core_wrapper_removed = false;
        if let Some(path) = core_wrapper {
            if export_inputs.is_empty() {
                retained_artifacts.extend(Artifact::snapshot(&workspace.directory, path));
            }
        } else if let Some(history) = history {
            if history.wrote_core_wrapper()
                && let Some(wrapper) = history
                    .stamps()
                    .find_map(|stamp| stamp.retained_core_wrapper(workspace))
            {
                retained_artifacts.push(wrapper);
            } else {
                core_wrapper_removed =
                    history.wrote_core_wrapper() || history.stamp.core_wrapper_removed;
            }
        }
        serde_json::to_string(&StampRef {
            version: VERSION,
            key,
            artifacts: &retained,
            retained_artifacts: &retained_artifacts,
            export_inputs: &export_inputs,
            core_wrapper_removed,
            coverage,
            program,
        })
        .map_err(|error| error.to_string())
    }

    /// Records or updates optional files written by `hgl` in the active stamp.
    /// Leaves `.hgl-built.json` untouched when every recorded digest matches.
    pub(super) fn record_optional(workspace: &Workspace, paths: &[&str]) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let Some(mut stamp) = Self::read(workspace, FILE) else {
            return Ok(());
        };
        if !stamp.update_retained(workspace, paths) {
            return Ok(());
        }
        let json = serde_json::to_string(&stamp).map_err(|error| error.to_string())?;
        Self::save(workspace, &json)
    }

    /// Records optional files written before Ninja finishes (such as bundled
    /// debug copies) in `.hgl-previous-build.json`, preserving any existing
    /// incremental artifact inventory without authorising build reuse.
    pub(super) fn record_previous_optional(
        workspace: &Workspace,
        paths: &[String],
    ) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let mut stamp = Self::read(workspace, PREVIOUS).unwrap_or(Stamp {
            version: VERSION,
            key: String::new(),
            artifacts: Vec::new(),
            retained_artifacts: Vec::new(),
            export_inputs: Vec::new(),
            core_wrapper_removed: false,
            coverage: Coverage::Full,
            program: Program {
                units: Vec::new(),
                applications: Vec::new(),
                tests: None,
                rejection_owners: None,
                rejections: Vec::new(),
                warnings: Default::default(),
                build_owner_warnings: None,
            },
        });
        let names: Vec<&str> = paths.iter().map(String::as_str).collect();
        let previous_path = workspace.directory.join(PREVIOUS);
        if !stamp.update_retained(workspace, &names)
            && fs::symlink_metadata(&previous_path).is_ok_and(|metadata| metadata.is_file())
        {
            return Ok(());
        }
        let json = serde_json::to_string(&stamp).map_err(|error| error.to_string())?;
        write_if_changed(&previous_path, &json)
    }

    fn update_retained(&mut self, workspace: &Workspace, paths: &[&str]) -> bool {
        let mut changed = false;
        for &relative in paths {
            let Some(digest) = Artifact::digest(&workspace.directory, relative) else {
                continue;
            };
            let digest = digest.to_hex().to_string();
            if self
                .retained_artifacts
                .iter()
                .any(|artifact| artifact.path == relative && artifact.digest == digest)
            {
                continue;
            }
            self.retained_artifacts
                .retain(|artifact| artifact.path != relative);
            self.retained_artifacts.push(Artifact {
                path: relative.to_string(),
                digest,
            });
            changed = true;
        }
        changed
    }

    /// Publishes only a finished build, as one atomic rename.
    pub(super) fn save(workspace: &Workspace, json: &str) -> Result<(), String> {
        write_if_changed(&workspace.directory.join(FILE), json)
    }
}

fn remove(path: &Path) -> Result<(), String> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("{} could not be removed: {error}", path.display())),
    }
}

/// The build key, over source and compiler content in a framed sequence.
/// Named selectors and other run-only controls are independent of it.
/// `sources` holds each file's name and bytes, and `roots` each file's root.
/// `names` has the library names of each file's manifest.
#[allow(clippy::too_many_arguments)]
pub(super) fn key<'a>(
    sources: &[(String, Vec<u8>)],
    roots: impl Iterator<Item = Root>,
    names: impl Iterator<Item = Names<'a>>,
    providers: &Files,
    limits: LimitArgs,
    denied: &[Denied],
    toolchain: &str,
    cache: &Path,
    debug: bool,
    optimisation: hgl_driver::target::Optimisation,
    replacements: &Replacements<'_>,
) -> Result<String, String> {
    let mut hash = blake3::Hasher::new();
    let mut add = |bytes: &[u8]| {
        hash.update(&(bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    // Older builds have no saved warnings. Keep their artifact inventory.
    add(b"hgl program build v2");
    add(env!("CARGO_PKG_VERSION").as_bytes());
    add(compiler()?.as_bytes());
    add(toolchain.as_bytes());
    add(cache.as_os_str().as_encoded_bytes());
    add(&[u8::from(debug)]);
    add(optimisation.name().as_bytes());
    add(&(limits.nesting_limit as u64).to_le_bytes());
    add(&(limits.tree_depth_limit as u64).to_le_bytes());
    // FN-17, CTRL-5: they decide which instances and graphs are written.
    let callable = limits.lowering.callable;
    for limit in [
        callable.size,
        callable.total,
        callable.depth,
        callable.growth,
        limits.lowering.returning_passes,
    ] {
        add(&(limit as u64).to_le_bytes());
    }
    // A build made without a check says nothing of what the check denies, so
    // a command that asks for it reads the program again.
    let denied = Denied::ALL.iter().filter(|check| denied.contains(check));
    add(&(denied.clone().count() as u64).to_le_bytes());
    for check in denied {
        add(check.option_name().as_bytes());
    }
    add(&(sources.len() as u64).to_le_bytes());
    for (name, bytes) in sources {
        add(name.as_bytes());
        if debug {
            add(debug_source_path(name).as_bytes());
        }
        add(bytes);
    }
    // LIB-12: the manifest decides whether a file's natives have a provider,
    // and where, and is itself no source.
    for root in roots {
        let (kept, root) = match &root {
            Ok(root) => (1, root.as_str()),
            Err(reason) => (0, *reason),
        };
        add(&[kept]);
        add(root.as_bytes());
    }
    // LIB-16: a hit skips the source loader's ownership check.
    for scope in names {
        add(scope.library.unwrap_or_default().as_bytes());
        for names in scope.sets {
            add(&(names.len() as u64).to_le_bytes());
            for name in names {
                add(name.as_bytes());
            }
        }
    }
    // NATIVE-7: what a provider is compiled from. Which modules have one is
    // not known before the program is read, so every tree's files count.
    for (path, digest) in providers.digests() {
        add(b"provider");
        add(path.as_os_str().as_encoded_bytes());
        add(digest.as_bytes());
    }
    for (name, text) in hgl_analyser::CORE_FILES {
        add(name.as_bytes());
        add(text.as_bytes());
    }
    if !replacements.arguments.is_empty() || !replacements.configuration.is_empty() {
        add(replacements.application.unwrap_or_default().as_bytes());
    }
    for group in [replacements.arguments, replacements.configuration] {
        add(&(group.len() as u64).to_le_bytes());
        for replacement in group {
            add(replacement.name.as_bytes());
            add(replacement.value.as_bytes());
        }
    }
    Ok(hash.finalize().to_hex().to_string())
}

/// The source name written into the generated debug line mappings.
pub(super) fn debug_source_path(name: &str) -> String {
    if hgl_analyser::CORE_FILES
        .iter()
        .any(|(file, _)| *file == name)
    {
        return name.to_string();
    }
    std::path::absolute(name).map_or_else(|_| name.to_string(), |path| path.display().to_string())
}

fn compiler() -> Result<blake3::Hash, String> {
    let path = std::env::current_exe()
        .map_err(|error| format!("cannot find the compiler executable: {error}"))?;
    file_digest(&path).map_err(|error| format!("cannot read the compiler executable: {error}"))
}

pub(super) fn file_digest(path: &Path) -> io::Result<blake3::Hash> {
    let mut file = fs::File::open(path)?;
    let mut hash = blake3::Hasher::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let length = file.read(&mut buffer)?;
        if length == 0 {
            return Ok(hash.finalize());
        }
        hash.update(&buffer[..length]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// NATIVE-7, #4210: a partial build owns its wrapper without granting
    /// a warm export. A later build can leave that wrapper in place.
    #[test]
    fn partial_builds_retain_the_core_wrapper_across_edits() {
        let directory = tempfile::tempdir().unwrap();
        let root = &directory.path().join("build");
        #[cfg(unix)]
        let scan = {
            let providers = directory.path().join("native/hgraph");
            fs::create_dir_all(&providers).unwrap();
            std::os::unix::fs::symlink("../../build", providers.join("up")).unwrap();
            move || Files::read(BTreeSet::from([providers.clone()])).unwrap()
        };
        let workspace = Workspace::open(
            Some(root),
            &[],
            root,
            false,
            hgl_driver::target::Optimisation::None,
        )
        .unwrap();
        let output = hgl_hgraph::Output {
            files: vec![],
            units: vec![],
            executables: vec![],
            tests: vec![],
            applications: vec![],
            providers: vec![],
        };
        let program = Program {
            units: vec![],
            applications: vec![],
            tests: None,
            rejection_owners: None,
            rejections: Vec::new(),
            warnings: Default::default(),
            build_owner_warnings: None,
        };
        let save = |wrapper: Option<&str>| {
            let history = PreviousBuild::read(&workspace);
            let json = Stamp::describe(
                &workspace,
                "key",
                vec![],
                &program,
                &Coverage::Applications,
                None,
                history.as_ref(),
                &output,
                wrapper,
            )
            .unwrap();
            Stamp::save(&workspace, &json).unwrap();
            let build = PreviousBuild::read(&workspace).unwrap();
            assert!(!build.can_export(&workspace));
            build
        };
        fs::create_dir(root.join("modules")).unwrap();
        let path = root.join(CORE_WRAPPER);
        fs::write(&path, super::super::build::core_wrapper_text()).unwrap();
        let first = save(Some(CORE_WRAPPER));
        assert!(first.wrote_core_wrapper());
        #[cfg(unix)]
        assert_eq!(scan().input_paths().count(), 0);
        fs::write(&path, "// edited\n").unwrap();
        PreviousBuild::invalidate(&workspace, Some(&first)).unwrap();
        let second = save(None);
        assert!(second.stamp.core_wrapper().is_some());
        fs::remove_file(&path).unwrap();
        PreviousBuild::invalidate(&workspace, Some(&second)).unwrap();
        let without_pch = save(None);
        assert!(without_pch.stamp.core_wrapper().is_none());
        // NATIVE-7: a provider link back to this workspace now exposes a
        // handwritten input. The scan consults both stamps before generation.
        fs::write(&path, "// handwritten\n").unwrap();
        assert!(!without_pch.wrote_core_wrapper());
        #[cfg(unix)]
        assert_eq!(scan().input_paths().count(), 1);
        PreviousBuild::invalidate(&workspace, Some(&without_pch)).unwrap();
        assert!(
            !PreviousBuild::read(&workspace)
                .unwrap()
                .wrote_core_wrapper()
        );
        #[cfg(unix)]
        assert_eq!(scan().input_paths().count(), 1);
    }

    /// #3476: a replacement input may now name either valid stamp. Only
    /// withdraw the active name when that name is safe to change.
    #[test]
    fn changed_inputs_protect_both_stamp_names() {
        for (name, directory_root) in [
            (FILE, false),
            (FILE, true),
            (PREVIOUS, false),
            (PREVIOUS, true),
        ] {
            let directory = tempfile::tempdir().unwrap();
            let root = directory.path();
            let source = root.join("app.hgl");
            fs::write(&source, "application demo").unwrap();
            for key in STAMP_FILES {
                let stamp = serde_json::json!({
                    "version": VERSION, "key": key, "artifacts": [],
                    "program": {"units": [], "applications": [], "tests": null}
                });
                fs::write(root.join(key), stamp.to_string()).unwrap();
            }
            let input = SourcePath::given(source.clone());
            let path = if directory_root {
                root
            } else {
                source.as_path()
            };
            let roots = [SourcePath::given(path.to_owned())];
            let workspace = Workspace::open(
                Some(root),
                &roots,
                root,
                false,
                hgl_driver::target::Optimisation::None,
            )
            .unwrap()
            .protect(&[input])
            .unwrap();
            let build = PreviousBuild::read(&workspace).unwrap();
            let protected = root.join(name);
            let expected = fs::read(&protected).unwrap();
            fs::remove_file(&source).unwrap();
            fs::hard_link(&protected, &source).unwrap();
            let error = PreviousBuild::invalidate(&workspace, Some(&build)).unwrap_err();
            assert!(error.contains("changed during the build"), "{error}");
            assert_eq!(fs::read(protected).unwrap(), expected);
            assert_eq!(fs::read(source).unwrap(), expected);
            assert_eq!(root.join(FILE).exists(), name == FILE);
        }
    }

    /// LIB-12, NATIVE-7: a source whose provider is kept elsewhere, or that
    /// has none, or none for another reason, has another key, though its own
    /// text is as it was.
    #[test]
    fn a_source_is_keyed_with_its_providers_root() {
        let sources = [("m.hgl".to_string(), b"module m\n".to_vec())];
        let limited_key = |root: &Root, scope: Names<'_>, denied: &[Denied], lowering| {
            let limits = LimitArgs {
                nesting_limit: 1,
                tree_depth_limit: 1,
                lowering,
            };
            let replacements = Replacements {
                application: None,
                arguments: &[],
                configuration: &[],
            };
            super::key(
                &sources,
                std::iter::once(root.clone()),
                std::iter::once(scope),
                &Files::default(),
                limits,
                denied,
                "",
                Path::new("cache"),
                false,
                hgl_driver::target::Optimisation::None,
                &replacements,
            )
            .unwrap()
        };
        let scoped_key = |root: &Root, scope: Names<'_>, denied: &[Denied]| {
            limited_key(root, scope, denied, hgl_lower::Limits::default())
        };
        let none = BTreeSet::new();
        let named_key = |root: &Root, names: &BTreeSet<String>, denied: &[Denied]| {
            scoped_key(
                root,
                Names {
                    library: None,
                    sets: [names, &none, &none],
                },
                denied,
            )
        };
        let denied_key = |root: &Root, denied: &[Denied]| named_key(root, &none, denied);
        let key = |root: &Root| denied_key(root, &[]);
        let roots = [
            Ok("a".to_string()),
            Ok("b".to_string()),
            Err("a"),
            Err("tests"),
        ];
        let keys: BTreeSet<_> = roots.iter().map(key).collect();
        assert_eq!(keys.len(), roots.len());
        assert_eq!(key(&roots[0]), key(&roots[0]));

        // LIB-12: nor is one made while the manifest named another library.
        let named = BTreeSet::from(["std".to_string()]);
        assert_ne!(named_key(&roots[0], &named, &[]), key(&roots[0]));

        // LIB-16: a new owner or even a source-less transitive library
        // can reject an unchanged module.
        for scope in [
            Names {
                library: Some("pricing"),
                sets: [&none; 3],
            },
            Names {
                library: None,
                sets: [&none, &none, &named],
            },
        ] {
            assert_ne!(scoped_key(&roots[0], scope, &[]), key(&roots[0]));
        }

        // FN-17, CTRL-5: nor is one made under another limit of lowering.
        let changes: [fn(&mut hgl_lower::Limits); 5] = [
            |limits| limits.callable.size += 1,
            |limits| limits.callable.total += 1,
            |limits| limits.callable.depth += 1,
            |limits| limits.callable.growth += 1,
            |limits| limits.returning_passes += 1,
        ];
        for change in changes {
            let mut lowering = hgl_lower::Limits::default();
            change(&mut lowering);
            let scope = Names {
                library: None,
                sets: [&none; 3],
            };
            let limited = limited_key(&roots[0], scope, &[], lowering);
            assert_ne!(limited, key(&roots[0]));
        }

        // A build made without `--deny` is not reused for one with it.
        let denied = denied_key(&roots[0], &[Denied::DebugPrint]);
        assert_ne!(denied, key(&roots[0]));
        assert_eq!(denied, denied_key(&roots[0], &[Denied::DebugPrint; 2]));
        // Nor is one made with another check.
        let documented = denied_key(&roots[0], &[Denied::MissingDocs]);
        assert_ne!(documented, key(&roots[0]));
        assert_ne!(documented, denied);
        let both = denied_key(&roots[0], &Denied::ALL);
        assert!(both != denied && both != documented);
    }
}
