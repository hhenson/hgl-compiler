//! Use the compiler's libtest descriptors to map changed files to compiled
//! cases. The pack includes every selected name before the test clock starts.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsStr;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

use super::{Pack, Program, Report, Result, children, execute_harness, relocate};

const LIMIT: Duration = Duration::from_secs(180);
const CHANGED_PATHS: &str = "target/debug/changed-test-paths";
const PLAN: &str = "target/debug/changed-test-cases.json";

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
        println!("No comparison base supplied for changed-test selection");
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
) -> Result<Vec<String>> {
    let krate = source.join(&program.crate_dir);
    // Only the compiled libtest executable sees the unstable-options
    // override. No compiler or test body runs during discovery.
    let output = crate::output(
        Command::new(tree.join(&program.path))
            .current_dir(&krate)
            .env("RUSTC_BOOTSTRAP", "1")
            .args(["-Z", "unstable-options", "--list", "--format=json"]),
    )?;
    Ok(cases(&output.stdout)?
        .into_iter()
        .filter(|case| from_changed_file(case, files, source, &krate))
        .map(|case| case.name)
        .collect())
}

/// Pack the changed paths and corresponding cases while Git and the
/// unrelocated harnesses are available. Local packs can omit the plan.
pub(super) fn pack_cases(tree: &Path, source: &Path, pack: &Pack) -> Result<()> {
    let start = Instant::now();
    let Some(diff) = changed_paths()? else {
        return Ok(());
    };
    let files = rust_files(&diff, source);
    let mut plan = Vec::new();
    for (index, program) in pack.programs.iter().enumerate() {
        if program.kind != "doc"
            && program.crate_dir.starts_with("crates")
            && files
                .iter()
                .any(|file| file.starts_with(source.join(&program.crate_dir)))
        {
            plan.extend(
                discover(tree, program, source, &files)?
                    .into_iter()
                    .map(|name| (index, name)),
            );
        }
    }
    println!(
        "Packed {} changed Rust test cases in {:.2?}",
        plan.len(),
        start.elapsed()
    );
    fs::write(tree.join(CHANGED_PATHS), diff)?;
    fs::write(tree.join(PLAN), serde_json::to_vec(&plan)?)?;
    Ok(())
}

/// Run exact cases from the plan and report the cases deferred at the deadline.
pub(super) fn run(root: &Path, pack: &Pack) -> Result<u8> {
    let plan = root.join("tree").join(PLAN);
    if !plan.is_file() {
        return Err("test pack has no changed-test plan: PR comparison base unavailable".into());
    }
    let plan: Vec<(usize, String)> = serde_json::from_slice(&fs::read(plan)?)?;
    if plan.is_empty() {
        println!("No changed Rust tests");
        return Ok(0);
    }
    let start = Instant::now();
    let deadline = start + LIMIT;
    let tree = relocate(root, pack)?;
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

#[test]
fn selects_only_compiled_non_ignored_cases_from_changed_files() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let source = temp.path().canonicalize()?;
    let krate = source.join("crates/sample");
    fs::create_dir_all(krate.join("tests"))?;
    fs::write(krate.join("tests/selected.rs"), "")?;
    fs::write(krate.join("tests/inactive.rs"), "")?;
    let listed = br#"{"type":"test","event":"discovered","name":"alias::case","ignore":false,"source_path":"crates/sample/tests/selected.rs"}
{"type":"test","event":"discovered","name":"alias::ignored","ignore":true,"source_path":"tests/selected.rs"}
{"type":"suite","event":"completed","tests":2,"benchmarks":0,"total":2,"ignored":1}
"#;
    let changed = |file| rust_files(file, &source);
    let files = changed(b"crates/sample/tests/selected.rs\0");
    let cases = cases(listed)?;
    assert_eq!(cases[0].name, "alias::case");
    assert!(from_changed_file(&cases[0], &files, &source, &krate));
    assert!(!from_changed_file(&cases[1], &files, &source, &krate));
    assert!(!from_changed_file(
        &cases[0],
        &changed(b"crates/sample/tests/inactive.rs\0"),
        &source,
        &krate,
    ));
    Ok(())
}
