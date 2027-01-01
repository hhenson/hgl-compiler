//! Compare two records of what each run of a test published, as `hgl test
//! --record` writes them (`docs/architecture/runner.md`, "The record of a
//! run"), so that two targets are compared cell by cell.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use crate::Result;
use crate::core_gate::pending_cases;
use crate::core_target::CoreTarget;

/// A file that cannot be read, or is not what it should be: exit status 2.
#[derive(Debug)]
pub(crate) struct Unreadable(pub(crate) String);

impl fmt::Display for Unreadable {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for Unreadable {}

/// One line of a test in a record, with the line of the source it is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Step<'a> {
    /// The line of the statement of its run, or of the one that failed.
    line: usize,
    /// A `cell`'s microseconds from the start of its run.
    time: Option<i64>,
    /// The line as it is written.
    pub(crate) text: &'a str,
}

/// What a record says of one test.
#[derive(Debug, Default)]
pub(crate) struct Test<'a> {
    /// Its runs' lines, then its outcome.
    pub(crate) steps: Vec<Step<'a>>,
    /// False where the target did not run it.
    pub(crate) ran: bool,
}

/// A record: the target that wrote it, and its tests.
#[derive(Debug)]
struct Record<'a> {
    target: CoreTarget,
    tests: BTreeMap<&'a str, Test<'a>>,
}

/// Reads the text of a record, which starts with the target that wrote it.
fn parse(text: &str) -> std::result::Result<Record<'_>, String> {
    let target = text
        .lines()
        .next()
        .and_then(|first| CoreTarget::of(first.strip_prefix("target ")?))
        .ok_or("its first line names no target")?;
    let tests = tests(text)?;
    if tests.is_empty() {
        return Err("it contains no tests".into());
    }
    Ok(Record { target, tests })
}

/// Reads the tests of a record, below its first line, which the caller reads.
/// Every line must be one the form has: a file cut short, or one a command
/// left empty, is no record. A record of no tests is for the caller to judge:
/// `hgl test` writes one for sources with rejection cases alone.
pub(crate) fn tests(text: &str) -> std::result::Result<BTreeMap<&str, Test<'_>>, String> {
    let lines = text.lines().enumerate().skip(1);
    let mut tests = BTreeMap::new();
    // The test whose outcome is still to come.
    let mut open: Option<(&str, Test<'_>)> = None;
    // The line of the source of the run whose `ended` is still to come.
    let mut run = None;
    for (number, text) in lines {
        let wrong = || format!("line {} is out of place: {text}", number + 1);
        let (word, rest) = text.split_once(' ').unwrap_or((text, ""));
        let Some((_, test)) = &mut open else {
            if word != "test" || rest.is_empty() {
                return Err(wrong());
            }
            if tests.contains_key(rest) {
                return Err(format!("line {} repeats a test: {rest}", number + 1));
            }
            open = Some((rest, Test::default()));
            continue;
        };
        let (line, time) = match (word, run) {
            ("eval", None) => {
                let line = rest.parse().map_err(|_| wrong())?;
                run = Some(line);
                (line, None)
            }
            ("cell", Some(line)) => {
                let (time, _) = rest.split_once(' ').ok_or_else(wrong)?;
                (line, Some(time.parse().map_err(|_| wrong())?))
            }
            ("ended", Some(line)) if text == word => {
                run = None;
                (line, None)
            }
            ("broke", Some(line)) if !rest.trim().is_empty() => {
                run = None;
                (line, None)
            }
            // The last three may leave a run open: the test's process stopped,
            // or was stopped at its limit.
            ("passed", None) if text == word => (0, None),
            ("failed", _) => (rest.parse().map_err(|_| wrong())?, None),
            ("stopped", at) if text == word => (at.unwrap_or(0), None),
            ("not", None) if rest == "run" && test.steps.is_empty() => (0, None),
            _ => return Err(wrong()),
        };
        test.steps.push(Step { line, time, text });
        if matches!(word, "passed" | "failed" | "stopped" | "not") {
            test.ran = word != "not";
            run = None;
            tests.extend(open.take());
        }
    }
    match open {
        Some((name, _)) => Err(format!("it ends within the test {name}")),
        None => Ok(tests),
    }
}

/// Why a difference is right.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    /// No rule orders the two failures (ERR-17).
    FailureOrder,
    /// hgraph is wrong by a rule.
    HgraphWrong,
}

/// A difference that is right.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Accepted {
    test: String,
    // Read so that a list without one, or with another, is refused.
    #[allow(dead_code)]
    kind: Kind,
    reason: String,
    issue: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AcceptedList {
    #[serde(default)]
    difference: Vec<Accepted>,
}

static ISSUE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_.-]+#\d+$").expect("issue regex"));

/// Reads the text of a list of accepted differences.
fn parse_accepted(text: &str) -> std::result::Result<Vec<Accepted>, String> {
    let list: AcceptedList = toml::from_str(text).map_err(|error| error.to_string())?;
    let mut names = BTreeSet::new();
    for entry in &list.difference {
        if entry.reason.trim().is_empty() || !ISSUE.is_match(&entry.issue) {
            return Err(format!(
                "{} needs a reason and an issue, `repository#number`",
                entry.test
            ));
        }
        if !names.insert(&entry.test) {
            return Err(format!("{} is listed twice", entry.test));
        }
    }
    Ok(list.difference)
}

/// What a comparison found.
#[derive(Debug, Default, PartialEq, Eq)]
struct Comparison {
    /// A paragraph for each difference and each entry that is not needed.
    problems: Vec<String>,
    /// Tests that ran on both sides.
    compared: usize,
    /// Those of them that differ, the accepted ones among them.
    different: usize,
    only_left: usize,
    only_right: usize,
    /// Tests that every side which skipped them lists as pending.
    pending: usize,
    accepted: usize,
}

impl Comparison {
    fn counts(&self) -> String {
        format!(
            "tests: {} compared, {} different, {} only on the left, {} only on the right, \
             {} accepted, {} pending",
            self.compared,
            self.different,
            self.only_left,
            self.only_right,
            self.accepted,
            self.pending
        )
    }
}

/// Where two records of a test part: the source line, and the step of each.
pub(crate) fn parting<'a>(
    left: &Test<'a>,
    right: &Test<'a>,
) -> Option<(usize, Step<'a>, Step<'a>)> {
    // Each ends with its outcome, which nothing follows: where one is the
    // start of the other, the two differ at that outcome.
    let (&left, &right) = left
        .steps
        .iter()
        .zip(&right.steps)
        .find(|(left, right)| left != right)?;
    let line = if left.line == 0 { right } else { left }.line;
    Some((line, left, right))
}

/// The first difference of a test that ran on both sides: the source line and
/// the time, where a cell is part of it, and both texts.
fn first_difference(left: &Test<'_>, right: &Test<'_>) -> Option<String> {
    let (line, left, right) = parting(left, right)?;
    let time = match (left.time, right.time) {
        (Some(left), Some(right)) => Some(left.min(right)),
        (one, other) => one.or(other),
    };
    let at = time.map_or(String::new(), |time| format!(", at {time}us"));
    Some(format!(
        "line {line}{at}\n    left:  {}\n    right: {}",
        left.text, right.text
    ))
}

/// The module of a test's full name, `module.path::name`.
fn module(test: &str) -> &str {
    test.split_once("::").map_or(test, |(module, _)| module)
}

/// Compares two records. `pending` gives the cases a target does not run yet,
/// which are no difference where that target's side lacks them, and are one
/// where it ran them: so its list only gets shorter.
fn compare(
    left: &Record<'_>,
    right: &Record<'_>,
    accepted: &[Accepted],
    pending: impl Fn(CoreTarget) -> Result<BTreeSet<String>>,
) -> Result<Comparison> {
    let ran = |record: &Record<'_>, name: &str| record.tests.get(name).is_some_and(|test| test.ran);
    let pending_left = pending(left.target)?;
    let pending_right = pending(right.target)?;
    let names: BTreeSet<&str> = left
        .tests
        .keys()
        .chain(right.tests.keys())
        .copied()
        .collect();
    let mut unused: BTreeSet<&str> = accepted.iter().map(|entry| entry.test.as_str()).collect();
    let mut found = Comparison::default();
    for &name in &names {
        let (ran_left, ran_right) = (ran(left, name), ran(right, name));
        let (listed_left, listed_right) =
            (pending_left.contains(name), pending_right.contains(name));
        for (side, target, ran_here, listed) in [
            ("left", left.target, ran_left, listed_left),
            ("right", right.target, ran_right, listed_right),
        ] {
            if ran_here && listed {
                found.problems.push(format!(
                    "{name}: ran on the {side}, and {} lists it as not run yet: \
                     take it off the list",
                    target.word()
                ));
            } else if !ran_left && !ran_right && !listed {
                found.problems.push(format!(
                    "{name}: did not run on the {side}, and {} does not list it as not run yet",
                    target.word()
                ));
            }
        }
        match (ran_left, ran_right) {
            (true, true) => {
                found.compared += 1;
                if let Some(difference) = first_difference(&left.tests[name], &right.tests[name]) {
                    found.different += 1;
                    if unused.remove(name) {
                        found.accepted += 1;
                    } else {
                        found.problems.push(format!("{name}: {difference}"));
                    }
                }
            }
            (true, false) if !listed_right => {
                found.only_left += 1;
                found.problems.push(format!("{name}: only on the left"));
            }
            (false, true) if !listed_left => {
                found.only_right += 1;
                found.problems.push(format!("{name}: only on the right"));
            }
            (false, false) if !listed_left || !listed_right => {
                // The unlisted skips were reported above.
            }
            _ => found.pending += 1,
        }
    }
    // A record of one suite says nothing of an entry for another's test.
    let modules: BTreeSet<&str> = names.iter().map(|name| module(name)).collect();
    for name in unused.iter().filter(|name| modules.contains(module(name))) {
        found.problems.push(format!(
            "{name}: accepted as a difference, and is none: take it off the list"
        ));
    }
    if found.compared == 0 && found.problems.is_empty() {
        found.problems.push("no tests ran on both sides".into());
    }
    Ok(found)
}

fn read(path: &Path) -> Result<String> {
    Ok(fs::read_to_string(path)
        .map_err(|error| Unreadable(format!("{}: {error}", path.display())))?)
}

/// Compares the records `left` and `right`, prints each test that differs and
/// the counts, and gives whether any tests were compared with no unaccepted
/// problems.
pub(crate) fn check(left: &Path, right: &Path, accepted: Option<&Path>) -> Result<bool> {
    let unreadable =
        |path: &Path, reason: String| Unreadable(format!("{}: {reason}", path.display()));
    let (left_text, right_text) = (read(left)?, read(right)?);
    let accepted = match accepted {
        Some(path) => parse_accepted(&read(path)?).map_err(|reason| unreadable(path, reason))?,
        None => Vec::new(),
    };
    let left = parse(&left_text).map_err(|reason| unreadable(left, reason))?;
    let right = parse(&right_text).map_err(|reason| unreadable(right, reason))?;
    let found = compare(&left, &right, &accepted, |target| {
        pending_cases(target)
            .map_err(|error| unreadable(&target.unsupported_cases(), error.to_string()).into())
    })?;
    for problem in &found.problems {
        println!("{problem}");
    }
    println!("{}", found.counts());
    Ok(found.problems.is_empty())
}

#[cfg(test)]
mod tests;
