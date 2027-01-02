//! Hold what a target published to the expected records of the conformance
//! pack, which belong to no target (`docs/architecture/runner.md`, "The
//! judge").
//!
//! This file is pure: it starts no process and reads no file or clock. Its
//! caller gives it the text of each file, so its tests are of strings.
//! [`command`] runs `hgl test` and reads the files.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Component, Path, PathBuf};

use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::{CaseResult, Cause};
use hgl_runner::CaseKind;
use serde::Deserialize;

use crate::core_target::CoreTarget;
use crate::records::{self, Test};

pub(crate) mod command;
mod publish;

/// The target whose records are the expected ones (#5556).
const REFERENCE: CoreTarget = CoreTarget::Hgraph;

/// What reading and judging give: the text says what is wrong with the input.
type Read<T> = std::result::Result<T, String>;

/// The first line of an expected record, where a run's names its target.
const EXPECTED: &str = "expected";

/// `conformance/pack.toml`: where the pack's files are, from the workspace's
/// root.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    folder: Vec<Folder>,
    /// The pending list of each target, by the word `hgl test --target` takes.
    pending: BTreeMap<String, PathBuf>,
}

/// One source root of the pack, which one `hgl test` runs.
#[derive(Debug, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Folder {
    /// What `--folder` takes.
    name: String,
    root: PathBuf,
    /// The file of its expected record.
    expected: PathBuf,
}

impl Layout {
    /// Reads the text of `pack.toml`.
    pub(crate) fn read(text: &str) -> Read<Self> {
        let layout: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        if layout.folder.is_empty() {
            return Err("it has no folder".into());
        }
        let mut names = BTreeSet::new();
        for folder in &layout.folder {
            if !names.insert(&folder.name) {
                return Err(format!("the folder {} is there twice", folder.name));
            }
        }
        let roots = layout.folder.iter().map(|folder| (&folder.root, true));
        for (file, root) in layout.files().map(|file| (file, false)).chain(roots) {
            // With a `..`, a path could name a file that is written for
            // another folder before the directories on the way are there. An
            // absolute one would name the same place for every `--root`. The
            // sources can be those of the whole workspace, `.`.
            let plain = |part| match part {
                Component::Normal(_) => true,
                Component::CurDir => root,
                _ => false,
            };
            if file.as_os_str().is_empty() || !file.components().all(plain) {
                return Err(format!(
                    "{} is not a plain path from the workspace's root",
                    file.display()
                ));
            }
        }
        Ok(layout)
    }

    /// The expected records and the pending lists.
    pub(crate) fn files(&self) -> impl Iterator<Item = &PathBuf> {
        let expected = self.folder.iter().map(|folder| &folder.expected);
        expected.chain(self.pending.values())
    }

    /// The folder `name`, or every folder.
    pub(crate) fn selected(&self, name: Option<&str>) -> Read<Vec<&Folder>> {
        let found: Vec<_> = self
            .folder
            .iter()
            .filter(|folder| name.is_none_or(|name| folder.name == name))
            .collect();
        match name {
            Some(name) if found.is_empty() => Err(format!("the pack has no folder {name}")),
            _ => Ok(found),
        }
    }
}

/// The pack: what every target is held to.
#[derive(Debug)]
pub(crate) struct Pack {
    /// The text of each folder's expected record, which has been read once.
    expected: BTreeMap<String, String>,
    /// The pending cases of each target, each with its reason.
    pending: BTreeMap<String, BTreeMap<String, String>>,
}

impl Pack {
    /// Reads the files that `layout` names, whose text `file` gives.
    pub(crate) fn read(layout: &Layout, file: impl Fn(&Path) -> Read<String>) -> Read<Self> {
        let at = |path: &Path, error: String| format!("{}: {error}", path.display());
        let mut expected = BTreeMap::new();
        let mut names = Vec::new();
        for folder in &layout.folder {
            let text = file(&folder.expected)?;
            names.push((folder, case_names(folder, &text)?));
            expected.insert(folder.name.clone(), text);
        }
        let known = known_cases(names)?;
        let mut pending = BTreeMap::new();
        for (target, path) in &layout.pending {
            let cases = pending_of(&file(path)?, &known).map_err(|error| at(path, error))?;
            pending.insert(target.clone(), cases);
        }
        Ok(Self { expected, pending })
    }
}

/// The names of the cases in `text`, the expected record of `folder`.
fn case_names(folder: &Folder, text: &str) -> Read<BTreeSet<String>> {
    let tests =
        expected_tests(text).map_err(|error| format!("{}: {error}", folder.expected.display()))?;
    Ok(owned_names(&tests))
}

/// The names of `tests`, which outlive the text of the record.
fn owned_names(tests: &BTreeMap<&str, Test<'_>>) -> BTreeSet<String> {
    tests.keys().map(|name| (*name).to_owned()).collect()
}

/// The cases of several folders, from the names in the expected record of
/// each. No two have a case of one name: a pending list names a case without
/// its folder.
fn known_cases<'a>(
    records: impl IntoIterator<Item = (&'a Folder, BTreeSet<String>)>,
) -> Read<BTreeSet<String>> {
    let mut known = BTreeSet::new();
    for (folder, names) in records {
        if let Some(name) = names.iter().find(|name| known.contains(*name)) {
            return Err(format!(
                "{}: another folder has the case {name} too",
                folder.expected.display()
            ));
        }
        known.extend(names);
    }
    Ok(known)
}

/// Reads an expected record: the cases by name, each of which passed.
fn expected_tests(text: &str) -> Read<BTreeMap<&str, Test<'_>>> {
    if text.lines().next() != Some(EXPECTED) {
        return Err(format!("its first line is not `{EXPECTED}`"));
    }
    let tests = records::tests(text)?;
    all_passed(&tests)?;
    Ok(tests)
}

/// Refuses a test that did not run to its end: none is expected.
fn all_passed(tests: &BTreeMap<&str, Test<'_>>) -> Read<()> {
    match tests.iter().find(|(_, test)| !has_passed(test)) {
        Some((name, _)) => Err(format!("{name} does not end with `passed`")),
        None => Ok(()),
    }
}

/// Reads a pending list, `REASON = [CASES]`: the reason of each case. A table
/// is refused. `check-core` has two in its lists, `rejections` and
/// `differences`, of cases that run and fail, which no pending list excuses.
fn pending_cases(text: &str) -> Read<BTreeMap<String, String>> {
    let list: toml::Table = toml::from_str(text).map_err(|error| error.to_string())?;
    let mut cases = BTreeMap::new();
    for (reason, names) in list {
        if names.is_table() {
            return Err(format!(
                "`{reason}` is a table, and no reason: a case that fails is not pending"
            ));
        }
        let names: Vec<String> = names
            .try_into()
            .map_err(|error| format!("`{reason}`: {error}"))?;
        for name in names {
            if cases.contains_key(&name) {
                return Err(format!("{name} is listed twice"));
            }
            cases.insert(name, reason.clone());
        }
    }
    Ok(cases)
}

/// Reads a pending list of a pack whose expected records have the cases
/// `known`: each listed case is one of them.
fn pending_of(text: &str, known: &BTreeSet<String>) -> Read<BTreeMap<String, String>> {
    let cases = pending_cases(text)?;
    match cases.keys().find(|name| !known.contains(*name)) {
        Some(name) => Err(format!("{name} has no expected record")),
        None => Ok(cases),
    }
}

/// What one `hgl test --results-json --record` of a folder gave.
pub(crate) struct Ran {
    /// The name of the folder.
    pub(crate) folder: String,
    /// The rows of its results.
    pub(crate) results: Vec<CaseResult>,
    /// The text of its record.
    pub(crate) record: String,
}

/// What the judge found in one run.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Verdict {
    /// Cases that passed, and published what is expected.
    pub(crate) passed: usize,
    /// Cases that did not run, for the reason that the list gives.
    pub(crate) pending: usize,
    /// What is wrong, in the order of the results.
    pub(crate) faults: Vec<Fault>,
}

/// Why a target does not conform, each with the name of the case.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// It failed.
    Failed(String),
    /// It passed, and published something else.
    Differs {
        /// The name of the case.
        case: String,
        /// The line of the HGL source.
        line: usize,
        /// The line of the expected record.
        expected: String,
        /// The line of the run's record.
        got: String,
    },
    /// It is listed as pending, and passes.
    PendingPasses(String),
    /// It did not run, and the list does not give this reason for it.
    NotListed {
        /// The name of the case.
        case: String,
        /// The form that the target does not support, or what the run said.
        reason: String,
    },
    /// It is expected, and the run has no result or no record of it.
    Missing(String),
    /// It passed or is listed as pending, and its folder has no expected
    /// record of it.
    NoRecord(String),
    /// The run's results and its record do not say the same of it.
    Disagree(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Failed(case) => write!(formatter, "{case}: failed"),
            Self::Differs {
                case,
                line,
                expected,
                got,
            } => write!(
                formatter,
                "{case}: line {line}\n    expected: {expected}\n    got:      {got}"
            ),
            Self::PendingPasses(case) => {
                write!(
                    formatter,
                    "{case}: listed as pending, and passes: take it off the list"
                )
            }
            Self::NotListed { case, reason } => write!(
                formatter,
                "{case}: did not run, and is not listed for this reason: {reason}"
            ),
            Self::Missing(case) => {
                write!(formatter, "{case}: expected, and missing from the run")
            }
            Self::NoRecord(case) => write!(formatter, "{case}: has no expected record"),
            Self::Disagree(case) => write!(
                formatter,
                "{case}: the run's results and its record do not agree on it"
            ),
        }
    }
}

/// The name of a case (TST-15): a test's full name, or the place of a
/// rejection, which no record has.
fn name(case: &CaseResult) -> String {
    let site = &case.site;
    match case.kind {
        CaseKind::Executable => format!("{}::{}", site.module, site.name),
        CaseKind::Rejection => {
            format!("{}:{} {}", site.place.file, site.place.line, site.name)
        }
    }
}

/// A run's record, which has been read once. It borrows from its text.
pub(crate) struct Recorded<'a> {
    /// The target that its first line names.
    target: &'a str,
    /// The cases by name.
    tests: BTreeMap<&'a str, Test<'a>>,
}

/// Reads the text of a run's record.
fn recorded(text: &str) -> Read<Recorded<'_>> {
    let target = text
        .lines()
        .next()
        .and_then(|first| first.strip_prefix("target "))
        .ok_or("the run's record: its first line names no target")?;
    let tests = records::tests(text).map_err(|error| format!("the run's record: {error}"))?;
    Ok(Recorded { target, tests })
}

/// Whether the record says that the test ran to its end.
fn has_passed(test: &Test<'_>) -> bool {
    test.steps.last().is_some_and(|step| step.text == "passed")
}

/// Holds what `target` gave for one folder to the pack. `record` is what
/// [`recorded`] read of the run's. An error says what cannot be judged: a
/// folder or target that the pack has not.
pub(crate) fn judge(pack: &Pack, target: &str, ran: &Ran, record: &Recorded<'_>) -> Read<Verdict> {
    let expected = pack
        .expected
        .get(&ran.folder)
        .ok_or_else(|| format!("the pack has no folder {}", ran.folder))?;
    let expected = expected_tests(expected)?;
    let pending = pack
        .pending
        .get(target)
        .ok_or_else(|| format!("the pack has no pending list for {target}"))?;
    // The first line names the target, which is no part of what is expected.
    let got = &record.tests;
    let mut missing: BTreeSet<&str> = expected.keys().copied().collect();
    // The executable cases of the results.
    let mut reported = BTreeSet::new();
    let mut verdict = Verdict::default();
    for result in &ran.results {
        let case = name(result);
        // The front end alone decides a rejection (TST-13): no list or record
        // has it.
        let executable = result.kind == CaseKind::Executable;
        if executable {
            missing.remove(case.as_str());
            if !reported.insert(case.clone()) {
                verdict.faults.push(Fault::Disagree(case));
                continue;
            }
        }
        let reason = pending.get(&case).filter(|_| executable);
        // A list names a case without its folder, and excuses the case of the
        // folder that has its expected record, and no other.
        let elsewhere = reason.is_some() && !expected.contains_key(case.as_str());
        let fault = match result.outcome {
            Status::Failed => Fault::Failed(case),
            _ if elsewhere => Fault::NoRecord(case),
            Status::NotRun => match &result.cause {
                Some(Cause::Unsupported(form)) if reason == Some(form) => {
                    match got.get(case.as_str()) {
                        Some(test) if !test.ran => {
                            verdict.pending += 1;
                            continue;
                        }
                        Some(_) => Fault::Disagree(case),
                        None => Fault::Missing(case),
                    }
                }
                Some(Cause::Unsupported(form)) => Fault::NotListed {
                    case,
                    reason: form.clone(),
                },
                // Such as a build that failed: no list excuses it.
                _ => Fault::NotListed {
                    case,
                    reason: result.reason.clone().unwrap_or_default(),
                },
            },
            Status::Passed if reason.is_some() => Fault::PendingPasses(case),
            Status::Passed if !executable => {
                verdict.passed += 1;
                continue;
            }
            Status::Passed => match (expected.get(case.as_str()), got.get(case.as_str())) {
                (None, _) => Fault::NoRecord(case),
                (_, None) => Fault::Missing(case),
                (_, Some(got)) if !has_passed(got) => Fault::Disagree(case),
                (Some(expected), Some(got)) => match records::parting(expected, got) {
                    None => {
                        verdict.passed += 1;
                        continue;
                    }
                    Some((line, expected, got)) => Fault::Differs {
                        case,
                        line,
                        expected: expected.text.to_owned(),
                        got: got.text.to_owned(),
                    },
                },
            },
        };
        verdict.faults.push(fault);
    }
    let missing = missing.into_iter().map(str::to_owned).map(Fault::Missing);
    verdict.faults.extend(missing);
    let unreported = got.keys().filter(|name| !reported.contains(**name));
    let unreported = unreported.map(|name| Fault::Disagree((*name).to_owned()));
    verdict.faults.extend(unreported);
    Ok(verdict)
}

/// The expected record that a run gives, and the names of its cases. The run
/// is one of hgraph, and each of its cases passed. `record` is what
/// [`recorded`] read of the run's.
pub(crate) fn expected_of(ran: &Ran, record: &Recorded<'_>) -> Read<(String, BTreeSet<String>)> {
    let passed = |case: &&CaseResult| case.outcome == Status::Passed;
    if let Some(case) = ran.results.iter().find(|case| !passed(case)) {
        return Err(format!("{} did not pass", name(case)));
    }
    let Recorded { target, tests } = record;
    if *target != REFERENCE.word() {
        return Err(format!("the run's record is one of {target}"));
    }
    let executable = |case: &&CaseResult| case.kind == CaseKind::Executable;
    let mut reported = BTreeSet::new();
    for case in ran.results.iter().filter(executable) {
        let name = name(case);
        if !tests.contains_key(name.as_str()) || !reported.insert(name.clone()) {
            return Err(Fault::Disagree(name).to_string());
        }
    }
    if let Some(name) = tests.keys().find(|name| !reported.contains(**name)) {
        return Err(Fault::Disagree((*name).to_owned()).to_string());
    }
    let text = ran
        .record
        .replacen(&format!("target {target}"), EXPECTED, 1);
    all_passed(tests)?;
    Ok((text, owned_names(tests)))
}

#[cfg(test)]
mod tests;
