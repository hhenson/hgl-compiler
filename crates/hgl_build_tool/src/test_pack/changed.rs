//! Use the compiler's libtest descriptors to map changed files to compiled
//! cases. The pack includes every selected name before the test clock starts.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::io::{Read, Seek};
use std::num::NonZeroU64;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{Pack, Program, Report, Result, children, execute_harness, relocate};

const LIMIT: Duration = Duration::from_secs(180);
const DISCOVERY_BUDGET: Duration = Duration::from_secs(120);
const DEFAULT_LIST_SECONDS: u64 = 20;
const CHANGED_PATHS: &str = "target/debug/changed-test-paths";
const PLAN: &str = "target/debug/changed-test-cases.json";

#[derive(Debug, Deserialize, PartialEq, Eq, Serialize)]
enum Plan {
    NoBase,
    Compared {
        cases: Vec<(usize, String)>,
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

#[derive(Deserialize)]
struct Case {
    name: String,
    ignore: bool,
    source_path: PathBuf,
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

fn changed_paths() -> Result<Option<Vec<u8>>> {
    let base = env::var_os("HGL_AI_BASE_SHA");
    let Some(base) = base.filter(|base| !base.is_empty() && base != "none") else {
        return Ok(None);
    };
    let base = crate::output(Command::new("git").args(["merge-base", "HEAD"]).arg(base))?;
    let base = std::str::from_utf8(&base.stdout)?.trim_end();
    let diff = crate::output(Command::new("git").args([
        "diff",
        "--name-only",
        "-z",
        "--no-renames",
        "--diff-filter=AMT",
        base,
        "HEAD",
    ]))?;
    Ok(Some(diff.stdout))
}

fn rust_files(diff: &[u8], source: &Path) -> BTreeSet<PathBuf> {
    diff.split(|&byte| byte == 0)
        .map(|entry| Path::new(OsStr::from_bytes(entry)))
        .filter(|path| path.starts_with("crates") && path.extension() == Some(OsStr::new("rs")))
        .filter_map(|path| source.join(path).canonicalize().ok())
        .collect()
}

fn from_changed_file(case: &Case, files: &BTreeSet<PathBuf>, source: &Path, krate: &Path) -> bool {
    !case.ignore
        && [source, krate].iter().any(|root| {
            root.join(&case.source_path)
                .canonicalize()
                .is_ok_and(|file| files.contains(&file))
        })
}

fn discover(
    tree: &Path,
    program: &Program,
    source: &Path,
    files: &BTreeSet<PathBuf>,
    deadline: Instant,
) -> Result<Option<Vec<String>>> {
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
    let selected = cases(&output)?
        .into_iter()
        .filter(|case| from_changed_file(case, files, source, &krate))
        .map(|case| case.name)
        .collect();
    Ok(Some(selected))
}

fn discovery_output(command: &mut Command, deadline: Instant) -> Result<Option<Vec<u8>>> {
    if Instant::now() >= deadline {
        return Ok(None);
    }
    let mut log = Report::capture(command)?;
    let child = command.process_group(0).spawn()?;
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
    files: &BTreeSet<PathBuf>,
) -> Result<Option<regex::bytes::Regex>> {
    if files.is_empty() {
        return Ok(None);
    }
    let mut spellings = files.clone();
    for entry in walkdir::WalkDir::new(tree) {
        let entry = entry?;
        if entry.file_type().is_symlink() {
            let alias = source.join(entry.path().strip_prefix(tree)?);
            if alias.canonicalize().is_ok_and(|file| files.contains(&file)) {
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

/// Pack the changed paths and corresponding cases while Git and the
/// unrelocated harnesses are available.
pub(super) fn pack_cases(tree: &Path, source: &Path, pack: &Pack) -> Result<()> {
    pack_cases_for_diff(tree, source, pack, changed_paths()?)
}

fn pack_cases_for_diff(
    tree: &Path,
    source: &Path,
    pack: &Pack,
    diff: Option<Vec<u8>>,
) -> Result<()> {
    let start = Instant::now();
    let Some(diff) = diff else {
        return Plan::NoBase.write(tree);
    };
    let files = rust_files(&diff, source);
    let filter = filename_filter(tree, source, &files)?;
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
        let listed = discover(tree, program, source, &files, deadline)
            .map_err(|error| format!("could not discover tests in {}: {error}", program.id()))?;
        if let Some(cases) = listed {
            plan.extend(cases.into_iter().map(|name| (index, name)));
        } else {
            deferred_harnesses.push(program.id());
        }
    }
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
    let start = Instant::now();
    let deadline = start + LIMIT;
    let tree = relocate(root)?;
    children::watch()?;
    let report = Report::default();
    let mut failed = false;
    for (index, name) in plan {
        let program = pack
            .programs
            .get(index)
            .ok_or("changed-test plan refers to a missing harness")?;
        let status = if Instant::now() < deadline {
            execute_harness(
                &tree,
                program,
                &report,
                Some(&name),
                |command| {
                    command.args(["--exact", "--color=never", "--", &name]);
                },
                |child| children::wait_until(child, deadline),
            )
            .map_err(|error| error.to_string())?
        } else {
            None
        };
        if let Some(code) = status {
            failed |= code != 0;
        } else {
            println!("Deferred: {} {name}", program.label);
        }
    }
    println!("Changed Rust test check took {:.2?}", start.elapsed());
    Ok(u8::from(failed))
}

#[cfg(test)]
mod fixture;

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
        let files = BTreeSet::from([original.canonicalize()?]);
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
        pack_cases_for_diff(&tree, root.path(), &pack, None)?;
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
        pack_cases_for_diff(&tree, root.path(), &pack, Some(b"README.md\0".to_vec()))?;
        assert_eq!(
            fixture_paths(&tree)?.as_deref(),
            Some(b"README.md\0".as_slice())
        );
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
    fn a_compared_pack_runs_the_case_from_the_edited_source() -> Result<()> {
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
        let edited = b"crates/hgl_build_tool/src/test_pack/changed/fixture.rs\0";
        pack_cases_for_diff(&tree, &source, &pack, Some(edited.to_vec()))?;
        assert_eq!(
            Plan::read(&tree)?,
            Plan::Compared {
                cases: vec![(0, "test_pack::changed::fixture::selected".into())],
                deferred_harnesses: Vec::new(),
                unexamined_harnesses: 0,
            }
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
