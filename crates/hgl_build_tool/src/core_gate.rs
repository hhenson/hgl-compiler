//! Account for every case reported by the C++ core conformance runs (TST-14, TST-15).

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ffi::OsString;
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;

use crate::Result;
use crate::core_target::CoreTarget;

/// One suite root of the pinned core, run alone (TST-14).
struct Suite {
    /// The conformance pack it belongs to; packs are reported apart, never added.
    pack: &'static str,
    /// The root under core's `tests/`.
    root: &'static str,
    /// The module its executable case names start with.
    module: &'static str,
    /// Whether the root must list at least one rejection case.
    rejections: bool,
    /// Whether the root must list at least one executable case.
    executables: bool,
}

/// The language pack's two roots, the runtime pack and `core_conformance`.
/// The real-time tier under `conformance/runtime/realtime` is integration
/// only, so a normal run of the runtime root selects none of it.
const SUITES: [Suite; 4] = [
    Suite {
        pack: "language",
        root: "conformance/language/rejected",
        module: "conformance.language.rejected",
        rejections: true,
        executables: false,
    },
    Suite {
        pack: "language",
        root: "conformance/language/accepted",
        module: "conformance.language.accepted",
        rejections: false,
        executables: true,
    },
    Suite {
        pack: "runtime",
        root: "conformance/runtime",
        module: "conformance.runtime",
        rejections: false,
        executables: true,
    },
    Suite {
        pack: "core_conformance",
        root: "core_conformance",
        module: "core_conformance",
        rejections: false,
        executables: true,
    },
];

/// What the names of the runtime pack's real-time cases start with, each of
/// which carries the integration marker: an executable case's, by its module,
/// and the listed name of a rejection, by its file.
const REALTIME: [&str; 2] = [
    "conformance.runtime.realtime::",
    "conformance.runtime::realtime/",
];

static CASE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?m)^(passed|FAILED|not run) +(rejection|executable) +([^\n]+)(?:\n    ([^\n]+))?$",
    )
    .expect("case row regex")
});
static REJECTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.+?):\d+ (?:\S+ )+(\S+)$").expect("rejection identity regex"));
static NOT_REJECTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^expected \S+ on line \d+ of .+: not reported$").expect("rejection failure regex")
});
static OTHER_TRACE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^.+\.hgl:\d+:\d+: the traces differ at .+$").expect("trace difference regex")
});

#[derive(Deserialize)]
struct KnownGaps {
    #[serde(default)]
    rejections: BTreeMap<String, Vec<String>>,
    /// Executable cases whose written trace is not yet the one the pinned
    /// specification gives, under the issue that corrects them in core.
    #[serde(default)]
    differences: BTreeMap<String, Vec<String>>,
    #[serde(flatten)]
    executable: BTreeMap<String, Vec<String>>,
}

type Gaps<'a> = BTreeMap<&'a str, &'a str>;

struct Run {
    status: i32,
    stdout: String,
}

#[derive(Clone, Copy)]
struct Case<'a> {
    status: &'a str,
    kind: &'a str,
    name: &'a str,
    detail: &'a str,
}

impl Case<'_> {
    fn key(&self) -> (&str, &str) {
        (self.kind, self.name)
    }
}

fn case_rows(output: &str) -> Result<Vec<Case<'_>>> {
    let mut rows = Vec::new();
    let mut names = HashSet::new();
    for captured in CASE.captures_iter(output) {
        let row = Case {
            status: captured.get(1).expect("status").as_str(),
            kind: captured.get(2).expect("kind").as_str(),
            name: captured.get(3).expect("name").as_str(),
            detail: captured.get(4).map_or("", |detail| detail.as_str()),
        };
        if !names.insert((row.kind, row.name)) {
            return Err(format!("duplicate case in runner output: {}", row.name).into());
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Every listed case with its reason, and those of them that are to fail.
fn listed_cases(list: &KnownGaps) -> Result<(Gaps<'_>, BTreeSet<&str>)> {
    let mut gaps = BTreeMap::new();
    let failing = || list.rejections.iter().chain(&list.differences);
    for (reason, names) in list.executable.iter().chain(failing()) {
        for name in names {
            let suite = name
                .split_once("::")
                .map_or(name.as_str(), |(suite, _)| suite);
            if !SUITES.iter().any(|known| known.module == suite)
                || gaps.insert(name.as_str(), reason.as_str()).is_some()
            {
                return Err(
                    format!("duplicate or unknown case in unsupported_cases.toml: {name}").into(),
                );
            }
        }
    }
    let failing = failing().flat_map(|(_, names)| names).map(String::as_str);
    Ok((gaps, failing.collect()))
}

/// The directory of a suite root in the checkout `core`, as the runner is
/// given it.
fn suite_directory(core: &Path, suite: &Suite) -> PathBuf {
    suite
        .root
        .split('/')
        .fold(core.join("tests"), |path, part| path.join(part))
}

/// The listed name of a rejection case: the suite's module, the file's path
/// under the suite root (nested directories kept) and the function's name.
/// The runner writes a file's path from the root it was given, `directory`.
fn rejection_key(suite: &Suite, directory: &Path, name: &str) -> Option<String> {
    let found = REJECTION.captures(name)?;
    let path: Vec<_> = Path::new(&found[1])
        .strip_prefix(directory)
        .ok()?
        .components()
        .map(Component::as_os_str)
        .map(|part| part.to_string_lossy())
        .collect();
    Some(format!(
        "{}::{}::{}",
        suite.module,
        path.join("/"),
        &found[2]
    ))
}

/// Whether `case` is of the real-time tier, which only an integration run
/// selects.
fn is_realtime(suite: &Suite, directory: &Path, case: &Case<'_>) -> bool {
    let listed = rejection_key(suite, directory, case.name);
    let name = listed.as_deref().unwrap_or(case.name);
    REALTIME.iter().any(|prefix| name.starts_with(prefix))
}

/// Require the same cases in discovery and execution. A listed rejection
/// must fail by missing its expected diagnostic, and a listed difference by
/// its trace, never for another reason.
fn verify(
    target: CoreTarget,
    suite: &Suite,
    directory: &Path,
    discovered: &Run,
    result: &Run,
    expected: &Gaps<'_>,
    failing: &BTreeSet<&str>,
) -> Result<Vec<String>> {
    let mut problems = Vec::new();
    let inventory = case_rows(&discovered.stdout)?;
    let actual = case_rows(&result.stdout)?;
    let failed_rejection = inventory
        .iter()
        .any(|case| case.kind == "rejection" && case.status == "FAILED");
    let lists = |kind| inventory.iter().any(|case| case.kind == kind);
    let listing = if failed_rejection {
        1
    } else if lists("executable") {
        2
    } else {
        0
    };
    if discovered.status != listing
        || inventory.is_empty()
        || (suite.executables && !lists("executable"))
        || (suite.rejections && !lists("rejection"))
    {
        problems.push(format!(
            "the runner could not list the cases of {}",
            suite.root
        ));
    }

    let before: BTreeSet<_> = inventory.iter().map(Case::key).collect();
    let after: BTreeSet<_> = actual.iter().map(Case::key).collect();
    for (kind, name) in before.symmetric_difference(&after) {
        problems.push(format!("discovery and execution disagree on {kind} {name}"));
    }
    // A real-time case that lost its integration marker is in both.
    let realtime: BTreeSet<_> = inventory
        .iter()
        .chain(&actual)
        .filter(|case| is_realtime(suite, directory, case))
        .map(Case::key)
        .collect();
    for (kind, name) in realtime {
        problems.push(format!(
            "a real-time case is in the normal run, without its integration marker: {kind} {name}"
        ));
    }

    let mut counts = BTreeMap::<_, usize>::new();
    let mut blocked = BTreeSet::new();
    for Case {
        kind,
        name,
        status,
        detail,
    } in actual.iter().copied()
    {
        *counts.entry((kind, status)).or_default() += 1;
        if kind == "rejection"
            && let Some(listed) = rejection_key(suite, directory, name)
            && failing.contains(listed.as_str())
        {
            if status != "FAILED" || !NOT_REJECTED.is_match(detail) {
                problems.push(format!("listed rejection case is now {status}: {name}"));
            }
            blocked.insert(listed);
            continue;
        }
        if kind == "executable" && failing.contains(name) {
            if status != "FAILED" || !OTHER_TRACE.is_match(detail) {
                problems.push(format!("listed difference is now {status}: {name}"));
            }
            blocked.insert(name.to_string());
            continue;
        }
        if status == "FAILED" {
            problems.push(format!("{kind} failed: {name}"));
        }
        if status == "not run" {
            if kind != "executable"
                || target.gap(detail).is_none()
                || expected.get(name).copied() != target.gap(detail)
            {
                problems.push(format!(
                    "unexpected reason or case not run: {name}: {detail}"
                ));
            }
            blocked.insert(name.to_string());
        }
    }

    for &name in expected.keys().filter(|&&name| !blocked.contains(name)) {
        if failing.contains(name) {
            problems.push(format!("listed failing case is now missing: {name}"));
        } else {
            let status = actual
                .iter()
                .find(|case| case.kind == "executable" && case.name == name)
                .map_or("missing", |case| case.status);
            problems.push(format!("listed target gap is now {status}: {name}"));
        }
    }

    let count = |kind, status| counts.get(&(kind, status)).copied().unwrap_or(0);
    let passed = count("executable", "passed");
    let failed = count("executable", "FAILED");
    let waiting = count("executable", "not run");
    let rejected = count("rejection", "passed");
    let unrejected = count("rejection", "FAILED");
    let executables = if passed + failed + waiting == 0 {
        "executable cases: none selected".to_owned()
    } else {
        format!("executable cases: {passed} passed, {failed} failed, {waiting} not run")
    };
    let summaries = [
        executables,
        format!("rejection cases: {rejected} passed, {unrejected} failed"),
    ];
    if !result
        .stdout
        .lines()
        .rev()
        .take(2)
        .eq(summaries.iter().map(String::as_str))
        || result.stdout.ends_with("\n\n")
    {
        problems.push("the runner's final counts do not match its case rows".into());
    }
    // Discovery and execution have different nonzero statuses; verify both.
    let status = if unrejected > 0 || failed > 0 {
        1
    } else if waiting > 0 {
        2
    } else {
        0
    };
    if result.status != status {
        problems.push(format!("unexpected runner exit status {}", result.status));
    }
    Ok(problems)
}

fn gaps_of(target: CoreTarget, result: &Run) -> Result<Gaps<'_>> {
    Ok(case_rows(&result.stdout)?
        .into_iter()
        .filter_map(|case| {
            (case.kind == "executable" && case.status == "not run")
                .then(|| Some((case.name, target.gap(case.detail)?)))
                .flatten()
        })
        .collect())
}

fn toml_string(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn write_list(path: &Path, text: &str, gaps: &Gaps<'_>) -> Result<()> {
    let lines: Vec<_> = text.lines().collect();
    let header = lines
        .iter()
        .take_while(|line| line.starts_with('#'))
        .count();
    // The tables of failing cases are kept as they are, with their comments.
    let table = lines
        .iter()
        .position(|line| line.starts_with('['))
        .unwrap_or(lines.len());
    let above = lines[header..table]
        .iter()
        .rev()
        .take_while(|line| line.starts_with('#'))
        .count();

    let mut by_reason = BTreeMap::<_, Vec<_>>::new();
    for (&name, &reason) in gaps {
        by_reason.entry(reason).or_default().push(name);
    }
    let mut written: Vec<_> = lines[..header].iter().map(ToString::to_string).collect();
    written.push(String::new());
    for (reason, names) in by_reason {
        written.push(format!("{} = [", toml_string(reason)));
        written.extend(
            names
                .into_iter()
                .map(|name| format!("    {},", toml_string(name))),
        );
        written.push("]".into());
    }
    written.push(String::new());
    written.extend(lines[table - above..].iter().map(ToString::to_string));
    fs::write(path, written.join("\n") + "\n")?;
    Ok(())
}

/// The arguments of the run that lists the cases of a suite root. No
/// `--integration`: the real-time tier runs only when asked for, never in the
/// normal check.
fn discovery_args(core: &Path, suite: &Suite) -> Vec<OsString> {
    vec!["test".into(), suite_directory(core, suite).into_os_string()]
}

/// The arguments of the run of the same cases on `target`, which writes its
/// record to a file of the suite's own in `records` where that is given.
fn execution_args(
    core: &Path,
    suite: &Suite,
    target: CoreTarget,
    records: Option<&Path>,
) -> Vec<OsString> {
    let mut args = discovery_args(core, suite);
    args.extend(["--target".into(), target.word().into()]);
    if let Some(records) = records {
        let file = records.join(format!("{}.txt", suite.module));
        args.extend(["--record".into(), file.into_os_string()]);
    }
    args
}

/// Status for a process that ended without an exit code: the negated
/// terminating signal on Unix.
#[cfg(unix)]
fn signal_status(status: &std::process::ExitStatus) -> i32 {
    use std::os::unix::process::ExitStatusExt;
    -status.signal().unwrap_or(1)
}

/// Status for a process that ended without an exit code: `-1`, as there are
/// no signals off Unix.
#[cfg(not(unix))]
fn signal_status(_status: &std::process::ExitStatus) -> i32 {
    -1
}

fn run(hgl: &Path, args: &[OsString], jobs: Option<usize>) -> io::Result<Run> {
    let mut command = Command::new(hgl);
    if let Some(jobs) = jobs {
        command.env("CMAKE_BUILD_PARALLEL_LEVEL", jobs.to_string());
    }
    let result = command.args(args).stderr(Stdio::inherit()).output()?;
    let status = result
        .status
        .code()
        .unwrap_or_else(|| signal_status(&result.status));
    let stdout = String::from_utf8(result.stdout)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    Ok(Run { status, stdout })
}

/// TST-13: both passes independently check every rejection. Reserve one
/// job for discovery only on that root. The others spend their budget on
/// native compilation and have comparatively little discovery work.
fn split_jobs(suite: &Suite, budget: Option<&str>) -> Option<usize> {
    let jobs = budget?.parse::<usize>().ok()?;
    (suite.rejections && jobs > 1).then(|| jobs - 1)
}

/// Keep both inventories for the TST-14 comparison, in the same order
/// regardless of which process finishes first.
fn run_suite(
    hgl: &Path,
    core: &Path,
    suite: &Suite,
    target: CoreTarget,
    records: Option<&Path>,
) -> io::Result<(Run, Run)> {
    let discovery = discovery_args(core, suite);
    let execution = execution_args(core, suite, target, records);
    let budget = std::env::var("CMAKE_BUILD_PARALLEL_LEVEL").ok();
    let Some(jobs) = split_jobs(suite, budget.as_deref()) else {
        return Ok((run(hgl, &discovery, None)?, run(hgl, &execution, None)?));
    };
    // A scoped thread borrows the paths and always joins, even on error.
    std::thread::scope(|scope| {
        let listing = scope.spawn(|| run(hgl, &discovery, Some(1)));
        let target = run(hgl, &execution, Some(jobs));
        Ok((listing.join().expect("discovery worker panicked")?, target?))
    })
}

/// The executable cases that `target` is not to run yet, by its list.
pub(crate) fn pending_cases(target: CoreTarget) -> Result<BTreeSet<String>> {
    let list: KnownGaps = toml::from_str(&fs::read_to_string(target.unsupported_cases())?)?;
    Ok(list.executable.into_values().flatten().collect())
}

/// Run and check the pinned core suites on `target` without making core a
/// source root. Each suite's record is kept in `records` where that is given.
pub(crate) fn check(
    hgl: &Path,
    core: &Path,
    target: CoreTarget,
    regenerate_list: bool,
    records: Option<&Path>,
) -> Result<bool> {
    let hgl = hgl.canonicalize().or_else(|_| std::path::absolute(hgl))?;
    let path = target.unsupported_cases();
    let list_text = fs::read_to_string(&path)?;
    let list: KnownGaps = toml::from_str(&list_text)?;
    let (gaps, failing) = listed_cases(&list)?;
    if let Some(records) = records {
        fs::create_dir_all(records)?;
    }
    let mut problems = Vec::new();
    let mut found = BTreeMap::new();
    for suite in &SUITES {
        println!("Running the {} pack: {}", suite.pack, suite.root);
        io::stdout().flush()?;
        let (discovery, result) = run_suite(&hgl, core, suite, target, records)?;
        print!("{}", result.stdout);
        found.extend(
            gaps_of(target, &result)?
                .into_iter()
                .map(|(name, reason)| (name.to_string(), reason.to_string())),
        );
        let expected = gaps
            .iter()
            .filter(|(name, _)| name.starts_with(&format!("{}::", suite.module)))
            .map(|(&name, &reason)| (name, reason))
            .collect();
        let directory = suite_directory(core, suite);
        problems.extend(verify(
            target, suite, &directory, &discovery, &result, &expected, &failing,
        )?);
    }
    if regenerate_list {
        let references = found
            .iter()
            .map(|(name, reason)| (name.as_str(), reason.as_str()))
            .collect();
        write_list(&path, &list_text, &references)?;
        println!("wrote {} cases to {}", found.len(), path.display());
        return Ok(true);
    }
    for problem in &problems {
        eprintln!("{problem}");
    }
    Ok(problems.is_empty())
}

#[cfg(test)]
mod tests;
