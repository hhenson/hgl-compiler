//! Use the compiler's libtest descriptors to map changed lines and files to compiled
//! cases. The pack includes every selected name before the test clock starts.

use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{self, Read, Seek, Write};
use std::num::NonZeroU64;
use std::ops::RangeInclusive;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use syn::visit::{self, Visit};

use super::{
    HarnessResult, Pack, Program, Report, Result, children, execute_harness, relocate, step_jobs,
};

const LIMIT: Duration = Duration::from_secs(180);
const DISCOVERY_BUDGET: Duration = Duration::from_secs(120);
const DEFAULT_LIST_SECONDS: u64 = 20;
const CHANGED_PATHS: &str = "target/debug/changed-test-paths";
const PLAN: &str = "target/debug/changed-test-cases.json";

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
enum Plan {
    NoBase,
    Compared {
        cases: Vec<PlannedCase>,
        deferred_harnesses: Vec<String>,
        unexamined_harnesses: usize,
    },
}

impl Plan {
    fn write(&self, tree: &Path) -> Result<()> {
        fs::write(tree.join(PLAN), serde_json::to_vec(self)?)?;
        Ok(())
    }

    fn read(tree: &Path) -> Result<Self> {
        let bytes = fs::read(tree.join(PLAN))
            .map_err(|error| format!("cannot read changed-test plan: {error}"))?;
        Ok(serde_json::from_slice(&bytes)?)
    }
}

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
struct PlannedCase {
    program: usize,
    name: String,
    edited: bool,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    ignore: bool,
    source_path: PathBuf,
    start_line: usize,
}

fn cases(stdout: &[u8]) -> Result<Vec<Case>> {
    let mut cases = Vec::new();
    let mut complete = false;
    for line in std::str::from_utf8(stdout)?.lines() {
        let entry: Value = serde_json::from_str(line)?;
        if entry["type"] == "test" && entry["event"] == "discovered" {
            cases.push(serde_json::from_value(entry)?);
        } else if entry["type"] == "suite" && entry["event"] == "completed" {
            complete = true;
        }
    }
    if !complete {
        return Err("libtest did not complete discovery".into());
    }
    Ok(cases)
}

fn comparison_base() -> Result<Option<String>> {
    let base = env::var_os("HGL_AI_BASE_SHA");
    let Some(base) = base.filter(|base| !base.is_empty() && base != "none") else {
        return Ok(None);
    };
    let base = crate::output(Command::new("git").args(["merge-base", "HEAD"]).arg(base))?;
    Ok(Some(
        std::str::from_utf8(&base.stdout)?.trim_end().to_owned(),
    ))
}

#[derive(Default)]
struct ChangedFile {
    lines: Vec<RangeInclusive<usize>>,
    edited_functions: OnceCell<BTreeSet<usize>>,
}

impl ChangedFile {
    fn edits_function(&self, path: &Path, line: usize) -> Result<bool> {
        if self.lines.is_empty() {
            return Ok(false);
        }
        if let Some(starts) = self.edited_functions.get() {
            return Ok(starts.contains(&line));
        }
        let syntax = syn::parse_file(&fs::read_to_string(path)?).map_err(|error| {
            format!(
                "could not locate test functions in {}: {error}",
                path.display()
            )
        })?;
        let starts = self.edited_functions.get_or_init(|| {
            let mut starts = BTreeSet::new();
            EditedFunctions {
                lines: &self.lines,
                starts: &mut starts,
            }
            .visit_file(&syntax);
            starts
        });
        Ok(starts.contains(&line))
    }
}

type ChangedFiles = BTreeMap<PathBuf, ChangedFile>;

fn changed_files(
    paths: &[u8],
    source: &Path,
    mut patch: impl FnMut(&Path) -> Result<Vec<u8>>,
) -> Result<ChangedFiles> {
    let mut files = ChangedFiles::new();
    let paths = paths
        .split(|&byte| byte == 0)
        .map(|entry| Path::new(OsStr::from_bytes(entry)))
        .filter(|path| path.starts_with("crates") && path.extension() == Some(OsStr::new("rs")));
    for path in paths {
        let source_path = source.join(path);
        let Ok(file) = source_path.canonicalize() else {
            continue;
        };
        let changed = files.entry(file).or_default();
        // A symlink's patch describes the link text, not the target's lines.
        if source_path.is_symlink() {
            continue;
        }
        changed.lines.extend(added_lines(&patch(path)?)?);
    }
    Ok(files)
}

fn added_lines(patch: &[u8]) -> Result<Vec<RangeInclusive<usize>>> {
    let mut lines = Vec::new();
    // Zero-context hunks describe exactly the lines written on the HEAD side.
    for header in patch
        .split(|&byte| byte == b'\n')
        .filter(|line| line.starts_with(b"@@ "))
    {
        let range = header
            .split(|&byte| byte == b' ')
            .nth(2)
            .and_then(|range| range.strip_prefix(b"+"))
            .ok_or("missing new range in diff hunk")?;
        let range = std::str::from_utf8(range)?;
        let (start, count) = range.split_once(',').unwrap_or((range, "1"));
        let start = start.parse::<usize>()?;
        let count = count.parse::<usize>()?;
        if count != 0 {
            lines.push(start..=start + (count - 1));
        }
    }
    Ok(lines)
}

// Rust's libtest reports the span of the function name. Use that line to
// join its discovered tests to function bodies, including tests in nested modules.
struct EditedFunctions<'a> {
    lines: &'a [RangeInclusive<usize>],
    starts: &'a mut BTreeSet<usize>,
}

impl<'ast> Visit<'ast> for EditedFunctions<'_> {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let start = item
            .attrs
            .first()
            .map_or(item.sig.fn_token.span, |attr| attr.pound_token.span);
        let start = start.start().line;
        let end = item.block.brace_token.span.close().end().line;
        if self
            .lines
            .iter()
            .any(|range| *range.start() <= end && start <= *range.end())
        {
            self.starts.insert(item.sig.ident.span().start().line);
        }
        visit::visit_item_fn(self, item);
    }
}

impl Case {
    fn in_changed_file(
        &self,
        files: &ChangedFiles,
        source: &Path,
        krate: &Path,
    ) -> Result<Option<bool>> {
        if self.ignore {
            return Ok(None);
        }
        let mut matched = None;
        for root in [source, krate] {
            if let Ok(path) = root.join(&self.source_path).canonicalize()
                && let Some(file) = files.get(&path)
            {
                if file.edits_function(&path, self.start_line)? {
                    return Ok(Some(true));
                }
                matched = Some(false);
            }
        }
        Ok(matched)
    }
}

fn discover(
    tree: &Path,
    program: &Program,
    source: &Path,
    files: &ChangedFiles,
    index: usize,
    deadline: Instant,
) -> Result<Option<Vec<PlannedCase>>> {
    let krate = source.join(&program.crate_dir);
    let mut command = Command::new(tree.join(&program.path));
    command.current_dir(&krate).arg("--list");
    let ignored = discovery_output(command.args(["--ignored", "--format=terse"]), deadline)?;
    let Some(ignored) = ignored else {
        return Ok(None);
    };
    let ignored = std::str::from_utf8(&ignored)?.lines().filter_map(|line| {
        line.strip_suffix(": test")
            .or_else(|| line.strip_suffix(": benchmark"))
    });
    // Libtest's discovery JSON does not escape ignore reasons. Exclude
    // the ignored names before requesting source locations.
    let mut command = Command::new(tree.join(&program.path));
    // Only the compiled libtest executable sees the unstable-options
    // override. No compiler or test body runs during discovery.
    let output = discovery_output(
        command
            .current_dir(&krate)
            .env("RUSTC_BOOTSTRAP", "1")
            .args([
                "-Z",
                "unstable-options",
                "--list",
                "--format=json",
                "--exact",
            ])
            .args(ignored.flat_map(|name| ["--skip", name])),
        deadline,
    )?;
    let Some(output) = output else {
        return Ok(None);
    };
    let mut selected = Vec::new();
    for case in cases(&output)? {
        if let Some(edited) = case.in_changed_file(files, source, &krate)? {
            selected.push(PlannedCase {
                program: index,
                name: case.name,
                edited,
            });
        }
    }
    Ok(Some(selected))
}

/// The output of a listing command, or None where `deadline` stopped it.
pub(super) fn discovery_output(
    command: &mut Command,
    deadline: Instant,
) -> Result<Option<Vec<u8>>> {
    if Instant::now() >= deadline {
        return Ok(None);
    }
    let mut log = Report::capture(command)?;
    // The build's own listing is not watched, and `spawn` gives a group only
    // to a watched command. `wait_until` needs one in both.
    let child = children::spawn(command.process_group(0))?;
    let Some(status) = children::wait_until(child, deadline)? else {
        return Ok(None);
    };
    log.rewind()?;
    let mut output = Vec::new();
    log.read_to_end(&mut output)?;
    if !status.success() {
        return Err(format!(
            "could not list {} ({status}): {}",
            command.get_program().to_string_lossy(),
            String::from_utf8_lossy(&output)
        )
        .into());
    }
    Ok(Some(output))
}

fn filename_filter(
    tree: &Path,
    source: &Path,
    files: &ChangedFiles,
) -> Result<Option<regex::bytes::Regex>> {
    if files.is_empty() {
        return Ok(None);
    }
    let mut spellings: BTreeSet<_> = files.keys().cloned().collect();
    for entry in walkdir::WalkDir::new(tree) {
        let entry = entry?;
        if entry.file_type().is_symlink() {
            let alias = source.join(entry.path().strip_prefix(tree)?);
            if alias
                .canonicalize()
                .is_ok_and(|file| files.contains_key(&file))
            {
                spellings.insert(alias);
            }
        }
    }
    let mut names = BTreeSet::new();
    for spelling in &spellings {
        let Some(name) = spelling.file_name().and_then(OsStr::to_str) else {
            return Ok(None);
        };
        names.insert(regex::escape(name));
    }
    Ok(Some(regex::bytes::Regex::new(
        &names.into_iter().collect::<Vec<_>>().join("|"),
    )?))
}

/// The NUL-delimited paths of a raw diff, without those whose mode alone changed.
fn content_paths(raw: &[u8]) -> Result<Vec<u8>> {
    let mut paths = Vec::new();
    let mut fields = raw
        .split(|&byte| byte == 0)
        .filter(|field| !field.is_empty());
    while let Some(entry) = fields.next() {
        let path = fields.next().ok_or("raw diff entry has no path")?;
        let entry: Vec<_> = entry.split(|&byte| byte == b' ').collect();
        let &[_, _, old, new, status] = entry.as_slice() else {
            return Err("unread raw diff entry".into());
        };
        if old != new || status == b"T" {
            paths.extend_from_slice(path);
            paths.push(0);
        }
    }
    Ok(paths)
}

/// Pack the changed paths and corresponding cases while Git and the
/// unrelocated harnesses are available.
pub(super) fn pack_cases(tree: &Path, source: &Path, pack: &Pack) -> Result<()> {
    let Some(base) = comparison_base()? else {
        return Plan::NoBase.write(tree);
    };
    let diff = crate::output(Command::new("git").args([
        "diff",
        "--raw",
        "--no-abbrev",
        "-z",
        "--no-renames",
        "--diff-filter=AMT",
        &base,
        "HEAD",
    ]))?;
    let diff = content_paths(&diff.stdout)?;
    let files = changed_files(&diff, source, |path| {
        let patch = crate::output(
            Command::new("git")
                .args([
                    "--literal-pathspecs",
                    "diff",
                    "--no-renames",
                    "--no-ext-diff",
                    "--no-textconv",
                    "--no-color",
                    "--unified=0",
                    "--inter-hunk-context=0",
                    &base,
                    "HEAD",
                    "--",
                ])
                .arg(path),
        )?;
        Ok(patch.stdout)
    })?;
    pack_cases_for_diff(tree, source, pack, &diff, &files)
}

fn pack_cases_for_diff(
    tree: &Path,
    source: &Path,
    pack: &Pack,
    diff: &[u8],
    files: &ChangedFiles,
) -> Result<()> {
    let start = Instant::now();
    let filter = filename_filter(tree, source, files)?;
    let list_seconds = match env::var("HGL_CHANGED_TEST_LIST_SECONDS") {
        Ok(value) => value.parse::<NonZeroU64>()?.get(),
        Err(env::VarError::NotPresent) => DEFAULT_LIST_SECONDS,
        Err(error) => return Err(error.into()),
    };
    let list_limit = Duration::from_secs(list_seconds);
    let discovery_end = start + DISCOVERY_BUDGET;
    let mut plan = Vec::new();
    let mut deferred_harnesses = Vec::new();
    let mut unexamined_harnesses = 0;
    for (index, program) in pack.programs.iter().enumerate() {
        if files.is_empty() || program.kind == "doc" || !program.crate_dir.starts_with("crates") {
            continue;
        }
        if Instant::now() >= discovery_end {
            unexamined_harnesses += 1;
            continue;
        }
        // A source path in a compiled descriptor must contain the file name.
        // This prefilter avoids listing unrelated harnesses, even across crates.
        if let Some(filter) = &filter {
            let binary = fs::read(tree.join(&program.path))
                .map_err(|error| format!("could not read {}: {error}", program.id()))?;
            if !filter.is_match(&binary) {
                continue;
            }
        }
        // Each harness gets a fresh allowance within the packer's budget.
        // Both listing commands share that allowance.
        let deadline = listing_deadline(Instant::now(), list_limit, discovery_end);
        let listed = discover(tree, program, source, files, index, deadline)
            .map_err(|error| format!("could not discover tests in {}: {error}", program.id()))?;
        if let Some(cases) = listed {
            plan.extend(cases);
        } else {
            deferred_harnesses.push(program.id());
        }
    }
    // A stable sort keeps the discovery order within each group.
    plan.sort_by_key(|case| !case.edited);
    println!(
        "Packed {} changed Rust test cases in {:.2?}",
        plan.len(),
        start.elapsed()
    );
    fs::write(tree.join(CHANGED_PATHS), diff)?;
    Plan::Compared {
        cases: plan,
        deferred_harnesses,
        unexamined_harnesses,
    }
    .write(tree)
}

fn listing_deadline(now: Instant, limit: Duration, discovery_end: Instant) -> Instant {
    now + limit.min(discovery_end.saturating_duration_since(now))
}

/// Read the same comparison as Rust test discovery, including its no-base fallback.
pub(super) fn fixture_paths(tree: &Path) -> Result<Option<Vec<u8>>> {
    match Plan::read(tree)? {
        Plan::NoBase => Ok(None),
        Plan::Compared { .. } => Ok(Some(fs::read(tree.join(CHANGED_PATHS))?)),
    }
}

/// Run exact cases from the plan and report the cases deferred at the deadline.
pub(super) fn run(root: &Path, pack: &Pack) -> Result<u8> {
    let plan = match Plan::read(&root.join("tree"))? {
        Plan::NoBase => {
            println!("no base given: the change's own tests were not run");
            return Ok(0);
        }
        Plan::Compared {
            cases,
            deferred_harnesses,
            unexamined_harnesses,
        } => {
            for harness in &deferred_harnesses {
                println!("{harness}: its tests were not listed before the discovery deadline");
            }
            if unexamined_harnesses != 0 {
                println!(
                    "Discovery budget exhausted with {unexamined_harnesses} test programs unexamined"
                );
            }
            if cases.is_empty() {
                if deferred_harnesses.is_empty() && unexamined_harnesses == 0 {
                    println!("No changed Rust tests");
                }
                return Ok(0);
            }
            cases
        }
    };
    let jobs = step_jobs()?;
    let start = Instant::now();
    let deadline = start + LIMIT;
    let tree = relocate(root)?;
    children::watch()?;
    let report = Report::default();
    let execute = |program: &Program, name: &str, threads: usize, record: &mut Vec<u8>| {
        if Instant::now() >= deadline {
            return Ok(None);
        }
        let threads = threads.to_string();
        execute_harness(
            &tree,
            program,
            &report,
            Some(name),
            |command| {
                // A case can start threads or builds of its own.
                command
                    .env("RUST_TEST_THREADS", &threads)
                    .env("CARGO_BUILD_JOBS", &threads)
                    .args(["--exact", "--color=never", "--", name]);
            },
            |child| children::wait_until(child, deadline),
            || record,
        )
    };
    let (failed, deferred_edits) = run_cases(&plan, pack, jobs, io::stdout(), execute)?;
    println!("Changed Rust test check took {:.2?}", start.elapsed());
    for line in deferred_edits {
        println!("{line}");
    }
    Ok(u8::from(failed))
}

/// The deadline checks of the analyser count seconds, so no other case may
/// take the processor from them (#3220).
fn runs_alone(program: &Program, name: &str) -> bool {
    program.label == "tests/analyser/analyser_declarations.rs" && name.starts_with("total::")
}

/// The records of the cases, written in plan order whichever ends first.
struct Records<'a, W> {
    plan: &'a [PlannedCase],
    programs: &'a [&'a Program],
    /// The record and exit code of each case that waits for an earlier one.
    ended: Vec<Option<(Vec<u8>, Option<u8>)>>,
    written: usize,
    out: W,
    failed: bool,
    deferred_edits: Vec<String>,
    /// The first error of the runner itself. No case starts after it.
    error: Option<Box<dyn std::error::Error + Send + Sync>>,
}

impl<W: Write> Records<'_, W> {
    fn end(&mut self, index: usize, record: Vec<u8>, result: HarnessResult<Option<u8>>) {
        let written = match result {
            Ok(code) => {
                self.ended[index] = Some((record, code));
                self.write_ended()
            }
            Err(error) => {
                self.error.get_or_insert(error);
                self.out.write_all(&record)
            }
        };
        if let Err(error) = written {
            self.error.get_or_insert(error.into());
        }
    }

    /// Write each record that no longer waits for an earlier case.
    fn write_ended(&mut self) -> io::Result<()> {
        while let Some((record, code)) = self.ended.get_mut(self.written).and_then(Option::take) {
            let PlannedCase { name, edited, .. } = &self.plan[self.written];
            let label = &self.programs[self.written].label;
            self.written += 1;
            self.out.write_all(&record)?;
            if let Some(code) = code {
                self.failed |= code != 0;
            } else if *edited {
                self.deferred_edits
                    .push(format!("Deferred (edited test): {label} {name}"));
            } else {
                writeln!(self.out, "Deferred: {label} {name}")?;
            }
        }
        Ok(())
    }
}

/// Run the cases with up to `jobs` workers. `execute` gets the threads that
/// its case may use, and writes the case's record to the buffer.
fn run_cases<W: Write + Send>(
    plan: &[PlannedCase],
    pack: &Pack,
    jobs: usize,
    out: W,
    execute: impl Fn(&Program, &str, usize, &mut Vec<u8>) -> HarnessResult<Option<u8>> + Sync,
) -> Result<(bool, Vec<String>)> {
    let programs = plan
        .iter()
        .map(|case| pack.programs.get(case.program))
        .collect::<Option<Vec<_>>>()
        .ok_or("changed-test plan refers to a missing harness")?;
    let records = Mutex::new(Records {
        plan,
        programs: &programs,
        ended: plan.iter().map(|_| None).collect(),
        written: 0,
        out,
        failed: false,
        deferred_edits: Vec::new(),
        error: None,
    });
    // Edited cases start before the others, also where a case runs alone.
    let (alone, shared): (Vec<_>, Vec<_>) =
        (0..plan.len()).partition(|&index| runs_alone(programs[index], &plan[index].name));
    let (first, last): (Vec<_>, Vec<_>) = alone.into_iter().partition(|&index| plan[index].edited);
    for (cases, workers) in [(first, 1), (shared, jobs), (last, 1)] {
        let workers = workers.min(cases.len());
        let next = AtomicUsize::new(0);
        let work = || {
            // The counter only hands each worker a different case.
            while let Some(&index) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                if records.lock().unwrap().error.is_some() {
                    return;
                }
                let mut record = Vec::new();
                let name = &plan[index].name;
                let result = execute(programs[index], name, jobs / workers, &mut record);
                records.lock().unwrap().end(index, record, result);
            }
        };
        // The scope returns when each of its workers has ended.
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(work);
            }
        });
    }
    let mut records = records.into_inner().unwrap();
    if let Some(error) = records.error {
        // Cases that ended after the one with the error have a record too.
        for (record, _) in records.ended.iter().flatten() {
            records.out.write_all(record)?;
        }
        return Err(error);
    }
    records.out.flush()?;
    Ok((records.failed, records.deferred_edits))
}

#[cfg(test)]
mod fixture;
#[cfg(test)]
mod fixture_second;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_gets_at_most_the_remaining_discovery_budget() {
        let start = Instant::now();
        let limit = Duration::from_secs(20);
        let end = start + DISCOVERY_BUDGET;
        assert_eq!(listing_deadline(start, limit, end), start + limit);
        let last = end - Duration::from_secs(2);
        assert_eq!(listing_deadline(last, limit, end), end);
        assert_eq!(listing_deadline(last, Duration::MAX, end), end);
    }

    #[test]
    fn listing_a_stalled_program_does_not_consume_the_next_programs_time() -> Result<()> {
        let mut stalled = Command::new("sh");
        stalled.args(["-c", "exec sleep 60"]);
        let deadline = Instant::now() + Duration::from_millis(50);
        assert!(discovery_output(&mut stalled, deadline)?.is_none());

        let mut next = Command::new("sh");
        next.args(["-c", "printf listed"]);
        let deadline = Instant::now() + Duration::from_secs(5);
        assert_eq!(discovery_output(&mut next, deadline)?.unwrap(), b"listed");
        Ok(())
    }

    #[test]
    fn a_mode_change_is_no_changed_content() -> Result<()> {
        let raw = b":100644 100755 aa aa M\0crates/mode.hgl\0\
                    :100644 100755 aa bb M\0crates/both.hgl\0\
                    :000000 100644 00 cc A\0crates/a new.hgl\0\
                    :100644 120000 dd dd T\0crates/link.hgl\0";
        assert_eq!(
            content_paths(raw)?,
            b"crates/both.hgl\0crates/a new.hgl\0crates/link.hgl\0"
        );
        assert!(content_paths(b"")?.is_empty());
        assert!(content_paths(b":100644 100644 aa bb M\0").is_err());
        Ok(())
    }

    #[test]
    fn listing_errors_are_failures() {
        let mut command = Command::new("sh");
        command.args(["-c", "exit 7"]);
        let deadline = Instant::now() + Duration::from_secs(5);
        let error = discovery_output(&mut command, deadline).unwrap_err();
        assert!(error.to_string().contains("could not list sh"));
    }

    #[test]
    fn filename_filter_keeps_the_spelling_of_a_source_alias() -> Result<()> {
        let tree = tempfile::tempdir()?;
        let original = tree.path().join("original.rs");
        fs::write(&original, "")?;
        std::os::unix::fs::symlink("original.rs", tree.path().join("alias.rs"))?;
        let files = ChangedFiles::from([(original.canonicalize()?, ChangedFile::default())]);
        let filter = filename_filter(tree.path(), tree.path(), &files)?.unwrap();
        assert!(filter.is_match(b"crates/other/tests/alias.rs"));
        assert!(filter.is_match(b"crates/sample/tests/original.rs"));
        assert!(!filter.is_match(b"crates/sample/tests/unrelated.rs"));
        Ok(())
    }

    fn pack_without_harnesses() -> Pack {
        Pack {
            programs: Vec::new(),
        }
    }

    #[test]
    fn a_build_without_a_base_writes_a_skip_plan() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().join("tree");
        fs::create_dir_all(tree.join("target/debug"))?;
        let pack = pack_without_harnesses();
        Plan::NoBase.write(&tree)?;
        assert_eq!(Plan::read(&tree)?, Plan::NoBase);
        assert_eq!(super::super::fixtures::run(&tree)?, 0);
        assert_eq!(run(root.path(), &pack)?, 0);
        Ok(())
    }

    #[test]
    fn a_comparison_without_edited_tests_writes_an_empty_case_list() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().join("tree");
        fs::create_dir_all(tree.join("target/debug"))?;
        let pack = pack_without_harnesses();
        // HGL paths survive even when no Rust file needs hunk discovery.
        let paths = b"README.md\0crates/hgl_build_tool/tests/fixtures/changed/main.hgl\0";
        let files = changed_files(paths, root.path(), |_| unreachable!())?;
        pack_cases_for_diff(&tree, root.path(), &pack, paths, &files)?;
        assert_eq!(fixture_paths(&tree)?.as_deref(), Some(paths.as_slice()));
        assert_eq!(
            Plan::read(&tree)?,
            Plan::Compared {
                cases: Vec::new(),
                deferred_harnesses: Vec::new(),
                unexamined_harnesses: 0,
            }
        );
        assert_eq!(run(root.path(), &pack)?, 0);
        Ok(())
    }

    #[test]
    fn a_compared_pack_runs_edits_across_both_files_before_the_budget_expires() -> Result<()> {
        let root = tempfile::tempdir()?;
        let root = root.path().canonicalize()?;
        let tree = root.join("tree");
        let crate_dir = PathBuf::from("crates/hgl_build_tool");
        let work = tree.join(&crate_dir);
        fs::create_dir_all(&work)?;
        fs::create_dir_all(tree.join("target/debug"))?;
        fs::write(work.join("changed-test-fixture-input"), "")?;
        let binary = PathBuf::from("target/debug/fixture-harness");
        std::os::unix::fs::symlink(env::current_exe()?, tree.join(&binary))?;
        let pack = Pack {
            programs: vec![Program {
                crate_dir: crate_dir.clone(),
                kind: "bin".into(),
                label: "unittests src/main.rs".into(),
                path: binary,
            }],
        };
        let source = hgl_test_paths::path!("CARGO_MANIFEST_DIR")
            .join("../..")
            .canonicalize()?;
        let edited = concat!(
            "crates/hgl_build_tool/src/test_pack/changed/fixture.rs\0",
            "crates/hgl_build_tool/src/test_pack/changed/fixture_second.rs\0",
        )
        .as_bytes();
        let files = changed_files(edited, &source, |path| {
            Ok(if path.ends_with("fixture.rs") {
                // The body of selected, a deletion-only hunk, and a helper outside all tests.
                b"@@ -9 +9 @@\n@@ -22 +22,0 @@\n@@ -25 +25,2 @@\n".to_vec()
            } else {
                b"@@ -0,0 +1,6 @@\n".to_vec()
            })
        })?;
        pack_cases_for_diff(&tree, &source, &pack, edited, &files)?;
        let Plan::Compared { cases, .. } = Plan::read(&tree)? else {
            panic!("expected a compared plan");
        };
        let finished = Mutex::new(Vec::new());
        let (failed, deferred_edits) = run_cases(&cases, &pack, 1, io::sink(), |_, name, _, _| {
            // Model a deadline reached after two cases without depending on wall time.
            let mut finished = finished.lock().unwrap();
            if finished.len() == 2 {
                return Ok(None);
            }
            finished.push(name.to_owned());
            Ok(Some(0))
        })?;
        assert_eq!(
            finished.into_inner()?,
            [
                "test_pack::changed::fixture::selected",
                "test_pack::changed::fixture_second::new_case",
            ],
        );
        assert!(!failed);
        assert!(deferred_edits.is_empty());

        let Plan::Compared { cases, .. } = Plan::read(&tree)? else {
            panic!("expected a compared plan");
        };
        assert_eq!(cases.len(), 3);
        let (failed, deferred_edits) =
            run_cases(&cases, &pack, 1, io::sink(), |_, _, _, _| Ok(None))?;
        assert!(!failed);
        assert_eq!(
            deferred_edits,
            [
                "Deferred (edited test): unittests src/main.rs test_pack::changed::fixture::selected",
                "Deferred (edited test): unittests src/main.rs test_pack::changed::fixture_second::new_case",
            ],
        );
        assert_eq!(run(&root, &pack)?, 0);
        let relocated = fs::read_dir(&root)?
            .next()
            .transpose()?
            .ok_or("expected a relocated tree")?;
        let result = relocated
            .path()
            .join(crate_dir)
            .join("changed-test-fixture-output");
        assert_eq!(fs::read_to_string(result)?, "selected");
        Ok(())
    }

    /// A pack of an ordinary program and the one with the deadline checks.
    fn two_programs() -> Pack {
        let program = |label: &str| Program {
            crate_dir: PathBuf::from("crates/hgl_analyser"),
            kind: "test".into(),
            label: label.into(),
            path: PathBuf::new(),
        };
        Pack {
            programs: vec![
                program("calls"),
                program("tests/analyser/analyser_declarations.rs"),
            ],
        }
    }

    fn planned(program: usize, name: &str, edited: bool) -> PlannedCase {
        PlannedCase {
            program,
            name: name.into(),
            edited,
        }
    }

    /// #4635: the first case ends only once the second has run, so the two
    /// overlap. The log has them in plan order all the same.
    #[test]
    fn two_cases_overlap_and_print_in_plan_order() -> Result<()> {
        let plan = ["first", "second", "third"].map(|name| planned(0, name, name == "first"));
        let (ran, second) = std::sync::mpsc::channel();
        let second = Mutex::new(second);
        let mut log = Vec::new();
        let execute = |_: &Program, name: &str, threads, record: &mut Vec<u8>| {
            assert_eq!(threads, 1);
            writeln!(record, "ran {name}")?;
            Ok(match name {
                "first" => {
                    let second = second.lock().unwrap();
                    second.recv_timeout(Duration::from_secs(60))?;
                    Some(0)
                }
                "second" => {
                    ran.send(())?;
                    Some(101)
                }
                _ => None,
            })
        };
        let (failed, deferred_edits) = run_cases(&plan, &two_programs(), 2, &mut log, execute)?;
        assert!(failed);
        assert!(deferred_edits.is_empty());
        assert_eq!(
            String::from_utf8(log)?,
            "ran first\nran second\nran third\nDeferred: calls third\n"
        );
        Ok(())
    }

    /// #3220: a deadline check has the step to itself.
    #[test]
    fn deadline_checks_run_alone() -> Result<()> {
        let plan = [
            planned(0, "a", true),
            planned(1, "total::edited", true),
            planned(1, "total::kept", false),
            planned(1, "declared::b", false),
            planned(0, "c", false),
        ];
        let running = AtomicUsize::new(0);
        let started = Mutex::new(Vec::new());
        run_cases(
            &plan,
            &two_programs(),
            3,
            io::sink(),
            |_, name, threads, _| {
                let others = running.fetch_add(1, Ordering::SeqCst);
                if name.starts_with("total::") {
                    assert_eq!((others, threads), (0, 3));
                }
                started.lock().unwrap().push(name.to_owned());
                std::thread::sleep(Duration::from_millis(5));
                running.fetch_sub(1, Ordering::SeqCst);
                Ok(Some(0))
            },
        )?;
        let started = started.into_inner()?;
        assert_eq!(started.len(), plan.len());
        assert_eq!(started[0], "total::edited");
        assert_eq!(started[4], "total::kept");
        Ok(())
    }

    #[test]
    fn an_error_of_the_runner_starts_no_further_case() {
        let plan = ["kept", "stopped", "never"].map(|name| planned(0, name, false));
        let mut log = Vec::new();
        let result = run_cases(&plan, &two_programs(), 1, &mut log, |_, name, _, record| {
            writeln!(record, "{name}")?;
            match name {
                "stopped" => Err("tests interrupted".into()),
                _ => Ok(Some(0)),
            }
        });
        assert_eq!(result.unwrap_err().to_string(), "tests interrupted");
        assert_eq!(log, b"kept\nstopped\n");
    }

    #[test]
    fn a_compared_pack_with_a_missing_or_unreadable_plan_fails() -> Result<()> {
        let root = tempfile::tempdir()?;
        let tree = root.path().join("tree");
        fs::create_dir_all(tree.join("target/debug"))?;
        let pack = pack_without_harnesses();
        fs::write(
            tree.join(CHANGED_PATHS),
            b"crates/sample/tests/selected.rs\0",
        )?;
        assert!(run(root.path(), &pack).is_err());
        fs::write(tree.join(PLAN), b"invalid JSON")?;
        assert!(run(root.path(), &pack).is_err());
        Ok(())
    }
}
