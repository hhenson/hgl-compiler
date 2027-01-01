//! Hold what a target published to the expected records of the conformance
//! pack, which belong to no target (`docs/architecture/runner.md`, "The
//! judge").
//!
//! This file is pure: it starts no process and reads no file or clock. Its
//! caller gives it the text of each file, so its tests are of strings.
//! [`command`] runs `hgl test` and reads the files.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use hgl_driver::case_outcome::Status;
use hgl_driver::case_results::{CaseResult, Cause};
use hgl_runner::CaseKind;
use serde::Deserialize;

use crate::records::{self, Test};

pub(crate) mod command;

/// What reading and judging give: the text says what is wrong with the input.
type Read<T> = std::result::Result<T, String>;

/// The first line of an expected record, where a run's names its target.
const EXPECTED: &str = "expected";

/// `conformance/pack.toml`: where the pack's files are, from the workspace's
/// root.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Layout {
    folder: Vec<Folder>,
    /// The pending list of each target, by the word `hgl test --target` takes.
    pending: BTreeMap<String, PathBuf>,
}

/// One source root of the pack, which one `hgl test` runs.
#[derive(Debug, Deserialize)]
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
        let mut files = BTreeSet::new();
        for folder in &layout.folder {
            if !names.insert(&folder.name) {
                return Err(format!("the folder {} is there twice", folder.name));
            }
            // `--write-expected` would write one record over the other.
            if !files.insert(&folder.expected) {
                return Err(format!(
                    "two folders have the expected record {}",
                    folder.expected.display()
                ));
            }
        }
        Ok(layout)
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
        let mut known = BTreeSet::new();
        for folder in &layout.folder {
            let path = &folder.expected;
            let text = file(path)?;
            for name in expected_tests(&text)
                .map_err(|error| at(path, error))?
                .keys()
            {
                // A pending list names a case without its folder.
                if !known.insert((*name).to_owned()) {
                    return Err(at(path, format!("another folder has the case {name} too")));
                }
            }
            expected.insert(folder.name.clone(), text);
        }
        let mut pending = BTreeMap::new();
        for (target, path) in &layout.pending {
            let cases = pending_cases(&file(path)?).map_err(|error| at(path, error))?;
            if let Some(name) = cases.keys().find(|name| !known.contains(*name)) {
                return Err(at(path, format!("{name} has no expected record")));
            }
            pending.insert(target.clone(), cases);
        }
        Ok(Self { expected, pending })
    }
}

/// Reads an expected record: the cases by name, each of which passed.
fn expected_tests(text: &str) -> Read<BTreeMap<&str, Test<'_>>> {
    if text.lines().next() != Some(EXPECTED) {
        return Err(format!("its first line is not `{EXPECTED}`"));
    }
    let tests = records::tests(text)?;
    for (name, test) in &tests {
        if test.steps.last().map(|step| step.text) != Some("passed") {
            return Err(format!("{name} does not end with `passed`"));
        }
    }
    Ok(tests)
}

/// Reads a pending list, `REASON = [CASES]`: the reason of each case.
fn pending_cases(text: &str) -> Read<BTreeMap<String, String>> {
    let list: BTreeMap<String, Vec<String>> =
        toml::from_str(text).map_err(|error| error.to_string())?;
    let mut cases = BTreeMap::new();
    for (reason, names) in list {
        for name in names {
            if cases.contains_key(&name) {
                return Err(format!("{name} is listed twice"));
            }
            cases.insert(name, reason.clone());
        }
    }
    Ok(cases)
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
    pub(crate) faults: Vec<Fault>,
}

/// Why a target does not conform, each with the name of the case.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// It failed.
    Failed(String),
    /// It passed, and published something else.
    Differs {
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
    NotListed { case: String, reason: String },
    /// It is expected, and the run has no result or no record of it.
    Missing(String),
    /// It passed, and the pack has no expected record of it.
    NoRecord(String),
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

/// Holds what `target` gave for one folder to the pack. An error says what
/// cannot be judged: a folder or target that the pack has not, or a record
/// that is none.
pub(crate) fn judge(pack: &Pack, target: &str, ran: &Ran) -> Read<Verdict> {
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
    let got = records::tests(&ran.record).map_err(|error| format!("the run's record: {error}"))?;
    let mut missing: BTreeSet<&str> = expected.keys().copied().collect();
    let mut verdict = Verdict::default();
    for result in &ran.results {
        let case = name(result);
        // The front end alone decides a rejection (TST-13): no list or record
        // has it.
        let executable = result.kind == CaseKind::Executable;
        if executable {
            missing.remove(case.as_str());
        }
        let reason = pending.get(&case).filter(|_| executable);
        let fault = match result.outcome {
            Status::Failed => Fault::Failed(case),
            Status::NotRun => match &result.cause {
                Some(Cause::Unsupported(form)) if reason == Some(form) => {
                    verdict.pending += 1;
                    continue;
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
    Ok(verdict)
}

/// The expected record that a run gives, each of whose cases has to pass.
pub(crate) fn expected_of(ran: &Ran) -> Read<String> {
    let passed = |case: &&CaseResult| case.outcome == Status::Passed;
    if let Some(case) = ran.results.iter().find(|case| !passed(case)) {
        return Err(format!("{} did not pass", name(case)));
    }
    let (_, tests) = ran
        .record
        .split_once('\n')
        .ok_or("the run wrote no record")?;
    let text = format!("{EXPECTED}\n{tests}");
    let recorded = expected_tests(&text)?;
    for case in &ran.results {
        let name = name(case);
        if case.kind == CaseKind::Executable && !recorded.contains_key(name.as_str()) {
            return Err(format!("the run's record lacks {name}"));
        }
    }
    Ok(text)
}

#[cfg(test)]
mod tests;
