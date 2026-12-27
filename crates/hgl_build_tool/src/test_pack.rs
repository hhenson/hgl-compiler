//! Run Cargo's harnesses in place or pack them for a tester without Cargo.
//! Both use the same fixed groups and leave test scheduling to libtest.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Seek, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};

use clap::Subcommand;
use rustix::process::{Pid, Signal, kill_process_group};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::Result;

const MANIFEST: &str = "target/debug/programs.json";

/// The packed launcher stopped on a cancellation signal.
#[derive(Debug)]
pub(crate) struct Interrupted;

impl std::fmt::Display for Interrupted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("packed tests interrupted")
    }
}

impl std::error::Error for Interrupted {}

/// A command to run from an unpacked test archive.
#[derive(Subcommand)]
pub(crate) enum PackCommand {
    /// Run the test programs within the step's RUST_TEST_THREADS.
    All {
        /// One-based index of this shard.
        #[arg(long, default_value_t = 1)]
        shard: usize,
        /// The number of shards that will run this pack.
        #[arg(long, default_value_t = 1)]
        shards: usize,
    },
    /// Run the test programs for one crate.
    Crate { name: String },
    /// Run the gate or full suite of SDK cases.
    Sdk { suite: String },
    /// Run a command from the unpacked source tree.
    Run {
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<OsString>,
    },
}

#[derive(Deserialize, Serialize)]
struct Program {
    crate_dir: PathBuf,
    kind: String,
    label: String,
    path: PathBuf,
}

#[derive(Deserialize, Serialize)]
struct Pack {
    place: String,
    binaries: Vec<PathBuf>,
    programs: Vec<Program>,
}

fn checked(command: &mut Command) -> Result<()> {
    let status = command.status()?;
    if !status.success() {
        return Err(format!("{:?}: {status}", command.get_program()).into());
    }
    Ok(())
}

fn copy(src: &Path, dest: &Path) -> Result<()> {
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let metadata = fs::symlink_metadata(src)?;
    if metadata.is_symlink() {
        symlink(fs::read_link(src)?, dest)?;
    } else {
        fs::copy(src, dest)?;
    }
    Ok(())
}

fn cargo(stage: &tempfile::TempDir, source: &Path, place: &str, args: &[OsString]) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.args(["test", "--locked", "--workspace"])
        .args(args)
        .env("CARGO_PROFILE_DEV_STRIP", "symbols")
        .env(
            "RUSTC_WORKSPACE_WRAPPER",
            source.join("scripts/pack/packed-rustc"),
        )
        .env("HGL_PACK_PLACE", place)
        .env("HGL_PACK_SOURCE", source)
        .env("HGL_PACK_DOC_TESTS", stage.path().join("doc"));
    cmd
}

fn artifacts(command: &mut Command, source: &Path, tree: &Path, pack: &mut Pack) -> Result<()> {
    let mut child = command
        .args(["--no-run", "--message-format=json"])
        .stdout(Stdio::piped())
        .spawn()?;
    let stdout = child.stdout.take().expect("piped Cargo output");
    let mut output = std::io::stdout().lock();
    let result = (|| {
        for line in BufReader::new(stdout).lines() {
            let line = line?;
            let Ok(mut message) = serde_json::from_str::<Value>(&line) else {
                writeln!(output, "{line}")?;
                continue;
            };
            if message["reason"] == "compiler-artifact"
                && let Some(executable) = message["executable"].as_str()
            {
                let path = artifact(&message, source, pack)?;
                copy(Path::new(executable), &tree.join(&path))?;
                pack.binaries.push(path);
                // The builder collects the pack, not each binary in Cargo's output.
                message["executable"] = Value::Null;
            }
            writeln!(output, "{message}")?;
        }
        Ok::<_, Box<dyn std::error::Error>>(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    if !status.success() {
        return Err(format!("Cargo could not build the test pack: {status}").into());
    }
    Ok(())
}

fn field<'a>(item: &'a Value, description: &str) -> Result<&'a str> {
    item.as_str()
        .ok_or_else(|| format!("Cargo artifact missing {description}").into())
}

fn artifact(message: &Value, source: &Path, pack: &mut Pack) -> Result<PathBuf> {
    let name = field(&message["target"]["name"], "target name")?;
    if message["profile"]["test"] != true {
        return Ok(Path::new("target/debug").join(name));
    }
    let mut program = harness(message, source)?;
    let krate = program
        .crate_dir
        .file_name()
        .ok_or("test crate has no name")?
        .to_string_lossy();
    let path = Path::new("target/debug/tests").join(format!("{krate}-{}-{name}", program.kind));
    program.path = path.clone();
    pack.programs.push(program);
    Ok(path)
}

fn harness(message: &Value, source: &Path) -> Result<Program> {
    let target = &message["target"];
    let manifest = Path::new(field(&message["manifest_path"], "manifest path")?);
    let crate_dir = manifest.parent().ok_or("Cargo manifest has no parent")?;
    let dir = crate_dir.strip_prefix(source)?.to_owned();
    let kind = field(&target["kind"][0], "target kind")?;
    let shown = Path::new(field(&target["src_path"], "source path")?).strip_prefix(crate_dir)?;
    let label = if kind == "test" {
        shown.display().to_string()
    } else {
        format!("unittests {}", shown.display())
    };
    Ok(Program {
        crate_dir: dir,
        kind: kind.to_string(),
        label,
        path: field(&message["executable"], "executable")?.into(),
    })
}

fn docs(
    stage: &tempfile::TempDir,
    source: &Path,
    tree: &Path,
    pack: &mut Pack,
    args: &[OsString],
) -> Result<()> {
    let doc = stage.path().join("doc");
    fs::create_dir(&doc)?;
    let runner = source.join("scripts/pack/keep-doc-test");
    // Cargo's config-value syntax takes a quoted string.
    let setting = format!(
        "target.'cfg(all())'.runner={}",
        serde_json::to_string(&[runner])?
    );
    checked(cargo(stage, source, &pack.place, args).args([
        "--doc",
        "--no-fail-fast",
        "--config",
        &setting,
    ]))?;
    for file in fs::read_dir(doc)? {
        let file = file?;
        let name = file.file_name();
        let name = name.to_str().ok_or("non-UTF-8 doctest path")?;
        let (encoded, _) = name.rsplit_once("-doc-").ok_or("invalid doctest name")?;
        let crate_dir = PathBuf::from(encoded.replace('@', "/"));
        let label = format!(
            "Doc-tests {}",
            crate_dir
                .file_name()
                .ok_or("missing doctest crate")?
                .to_string_lossy()
        );
        let path = Path::new("target/debug/tests").join(name);
        copy(&file.path(), &tree.join(&path))?;
        pack.binaries.push(path.clone());
        pack.programs.push(Program {
            crate_dir,
            kind: "doc".into(),
            label,
            path,
        });
    }
    Ok(())
}

/// Build and archive the source, harnesses and programs invoked by those harnesses.
pub(crate) fn create(archive: &Path, cargo_options: &[OsString]) -> Result<()> {
    let source = env::current_dir()?;
    let archive = std::path::absolute(archive)?;
    let stage = tempfile::tempdir_in(archive.parent().ok_or("archive has no parent")?)?;
    // The nested Cargo build can replace the binary that launched this command.
    copy(&env::current_exe()?, &stage.path().join("hgl-tests"))?;
    let tree = stage.path().join("tree");
    let tracked =
        crate::output(Command::new("git").args(["ls-files", "-z", "--recurse-submodules"]))?;
    for path in tracked
        .stdout
        .split(|&byte| byte == 0)
        .filter(|path| !path.is_empty())
    {
        let path = Path::new(std::ffi::OsStr::from_bytes(path));
        copy(path, &tree.join(path))?;
    }
    let mut pack = Pack {
        place: format!("/hgl-compiler-pack/{:x<221}", ""),
        binaries: Vec::new(),
        programs: Vec::new(),
    };
    artifacts(
        &mut cargo(&stage, &source, &pack.place, cargo_options),
        &source,
        &tree,
        &mut pack,
    )?;
    if pack.programs.is_empty() {
        return Err("Cargo built no test programs".into());
    }
    docs(&stage, &source, &tree, &mut pack, cargo_options)?;
    pack.programs.sort_by(|a, b| {
        let key = |p: &Program| (p.kind == "doc", p.kind == "test");
        (key(a).0, &a.crate_dir, key(a).1, &a.label, &a.path).cmp(&(
            key(b).0,
            &b.crate_dir,
            key(b).1,
            &b.label,
            &b.path,
        ))
    });
    fs::write(tree.join(MANIFEST), serde_json::to_vec(&pack)?)?;
    let staged_archive = stage.path().join("programs.tar.xz");
    checked(
        Command::new("tar")
            .arg("-cJf")
            .arg(&staged_archive)
            .args(["hgl-tests", "tree"])
            .current_dir(stage.path()),
    )?;
    fs::rename(staged_archive, archive)?;
    Ok(())
}

fn relocate(root: &Path, pack: &Pack) -> Result<PathBuf> {
    let fill = pack
        .place
        .len()
        .checked_sub(root.as_os_str().len() + 1)
        .filter(|fill| (1..=255).contains(fill))
        .ok_or("pack location does not leave 1 to 255 bytes for the relocated source directory")?;
    let tree = root.join("x".repeat(fill));
    fs::rename(root.join("tree"), &tree)?;
    fs::create_dir_all(tree.join("target/tmp"))?;
    let before = pack.place.as_bytes();
    let after = tree.as_os_str().as_bytes();
    for path in &pack.binaries {
        let path = tree.join(path);
        let mut bytes = fs::read(&path)?;
        let mut offset = 0;
        let mut changed = false;
        while let Some(at) = bytes[offset..]
            .windows(before.len())
            .position(|window| window == before)
        {
            let start = offset + at;
            offset = start + before.len();
            bytes[start..offset].copy_from_slice(after);
            changed = true;
        }
        if changed {
            fs::write(&path, bytes)?;
            if cfg!(target_os = "macos") {
                checked(
                    Command::new("/usr/bin/codesign")
                        .args(["--force", "--sign", "-"])
                        .arg(path),
                )?;
            }
        }
    }
    Ok(tree)
}

// A group can return an error across a thread boundary. Keep its concrete type
// so main can still distinguish cancellation from a test failure.
type HarnessResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Track both groups. An interrupt also prevents the next harness from starting.
#[derive(Default)]
struct Harnesses {
    active: Vec<Pid>,
    stopped: bool,
}

impl Harnesses {
    fn watch() -> Result<Arc<Mutex<Self>>> {
        let harnesses = Arc::new(Mutex::new(Self::default()));
        let state = Arc::clone(&harnesses);
        ctrlc::set_handler(move || {
            let mut state = state.lock().expect("harness state");
            state.stopped = true;
            for &group in &state.active {
                // A harness may ignore TERM. The build step is already stopping.
                let _ = kill_process_group(group, Signal::KILL);
            }
        })?;
        Ok(harnesses)
    }

    fn run(state: &Mutex<Self>, command: &mut Command) -> HarnessResult<ExitStatus> {
        let mut child = {
            let mut state = state.lock().expect("harness state");
            if state.stopped {
                return Err(Interrupted.into());
            }
            let child = command.process_group(0).spawn()?;
            state.active.push(Pid::from_child(&child));
            child
        };
        let status = child.wait();
        let mut state = state.lock().expect("harness state");
        state.active.retain(|&pid| pid != Pid::from_child(&child));
        if state.stopped {
            return Err(Interrupted.into());
        }
        Ok(status?)
    }
}

fn test(
    tree: &Path,
    program: &Program,
    threads: usize,
    harnesses: &Mutex<Harnesses>,
) -> HarnessResult<bool> {
    let path = tree.join(&program.path);
    let mut command = Command::new(&path);
    command
        .current_dir(tree.join(&program.crate_dir))
        .env("RUST_TEST_THREADS", threads.to_string())
        .env("CARGO_BUILD_JOBS", threads.to_string());
    let header = if program.kind == "doc" {
        command.env("RUSTDOC_DOCTEST_BIN_PATH", &path);
        format!("   {}", program.label)
    } else {
        format!("     Running {} ({})", program.label, path.display())
    };
    // A file keeps both streams together without waiting for descendants
    // that inherited the harness's output pipe. Print one whole Cargo record.
    let mut log = tempfile::tempfile()?;
    command.stdout(log.try_clone()?).stderr(log.try_clone()?);
    let status = Harnesses::run(harnesses, &mut command)?;
    let mut output = io::stdout().lock();
    writeln!(output, "{header}")?;
    log.rewind()?;
    io::copy(&mut log, &mut output)?;
    if !status.success() {
        writeln!(
            output,
            "error: {} of {} failed ({status})",
            program.label,
            program.crate_dir.display()
        )?;
    }
    Ok(status.success())
}

fn tests(tree: &Path, programs: Vec<Program>, harnesses: &Mutex<Harnesses>) -> Result<bool> {
    if programs.is_empty() {
        return Err("no matching test programs".into());
    }
    let jobs = ["RUST_TEST_THREADS", "CARGO_BUILD_JOBS"]
        .into_iter()
        .filter_map(|key| env::var(key).ok())
        .map(|n| n.parse::<usize>())
        .collect::<std::result::Result<Vec<_>, _>>()?
        .into_iter()
        .min()
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
    if jobs == 0 {
        return Err("test thread count must be positive".into());
    }
    groups(programs, jobs, |program, threads| {
        test(tree, program, threads, harnesses)
    })
    .map_err(|error| error as Box<dyn std::error::Error>)
}

/// #3812: at six threads, the analyser and the rest of the workspace
/// took 170 and 167 seconds respectively. Keep the deadline checks in
/// analyser_declarations alone, with all the step's threads (#3220).
fn groups(
    programs: Vec<Program>,
    jobs: usize,
    run: impl Fn(&Program, usize) -> HarnessResult<bool> + Sync,
) -> HarnessResult<bool> {
    let group = |selected: &[Program], threads| -> HarnessResult<bool> {
        let mut passed = true;
        for program in selected {
            // Unlike &&, &= runs every test after a failure.
            passed &= run(program, threads)?;
        }
        Ok(passed)
    };
    let mut analyser = Vec::new();
    let mut rest = Vec::new();
    let mut exclusive = Vec::new();
    for program in programs {
        if program.label == "tests/analyser/analyser_declarations.rs" {
            exclusive.push(program);
        } else if program.crate_dir == Path::new("crates/hgl_analyser") {
            analyser.push(program);
        } else {
            rest.push(program);
        }
    }
    let passed = if jobs == 1 || analyser.is_empty() || rest.is_empty() {
        group(&analyser, jobs)? & group(&rest, jobs)?
    } else {
        // The scoped thread borrows the list only until both groups finish.
        std::thread::scope(|scope| -> HarnessResult<bool> {
            let other = scope.spawn(|| group(&rest, jobs / 2));
            let first = group(&analyser, jobs - jobs / 2)?;
            Ok(first & other.join().expect("workspace group panicked")?)
        })?
    };
    Ok(passed & group(&exclusive, jobs)?)
}

/// Run exactly the harnesses of the successful --no-run build, without
/// building the tool separately or rediscovering stale binaries on disk.
pub(crate) fn workspace(args: &[OsString]) -> Result<bool> {
    let source = env::current_dir()?;
    let mut programs = Vec::new();
    let mut complete = false;
    for line in io::stdin().lock().lines() {
        let message: Value = serde_json::from_str(&line?)?;
        if message["reason"] == "build-finished" {
            complete = message["success"] == true;
        } else if message["reason"] == "compiler-artifact"
            && message["profile"]["test"] == true
            && message["executable"].is_string()
        {
            programs.push(harness(&message, &source)?);
        }
    }
    if !complete {
        return Err("incomplete workspace test build".into());
    }
    let harnesses = Harnesses::watch()?;
    let passed = tests(&source, programs, &harnesses)?;
    let docs = Harnesses::run(
        &harnesses,
        Command::new("cargo")
            .args(["test", "--workspace", "--doc"])
            .args(args),
    )
    .map_err(|error| error as Box<dyn std::error::Error>)?;
    Ok(passed && docs.success())
}

/// Relocate the pack once, then run programs with libtest's fixed thread count.
pub(crate) fn run(mode: PackCommand) -> Result<bool> {
    let exe = env::current_exe()?;
    let root = exe.parent().ok_or("pack launcher has no directory")?;
    let pack: Pack = serde_json::from_slice(&fs::read(root.join("tree").join(MANIFEST))?)?;
    let tree = relocate(root, &pack)?;
    let programs = match mode {
        PackCommand::All { shard, shards } => {
            if shard == 0 || shard > shards {
                return Err("expected 1 <= shard <= shards".into());
            }
            pack.programs
                .into_iter()
                .skip(shard - 1)
                .step_by(shards)
                .collect::<Vec<_>>()
        }
        PackCommand::Crate { name } => {
            let dir = Path::new("crates").join(name);
            pack.programs
                .into_iter()
                .filter(|p| p.crate_dir == dir)
                .collect()
        }
        PackCommand::Sdk { suite } => {
            let mode = match suite.as_str() {
                "gate" => "--gate",
                "full" => "--full",
                _ => return Err("expected SDK suite gate or full".into()),
            };
            let jobs: usize = env::var("CMAKE_BUILD_PARALLEL_LEVEL")
                .unwrap_or_else(|_| "1".into())
                .parse()?;
            let cases = if cfg!(target_os = "macos") {
                jobs
            } else {
                jobs.min(8)
            };
            let program = pack
                .programs
                .iter()
                .find(|p| p.path.ends_with("hgl_cli-test-hgraph"))
                .ok_or("pack has no SDK harness")?;
            return Err(Command::new(tree.join("scripts/check-hgraph-sdk.sh"))
                .current_dir(&tree)
                .args([
                    jobs.to_string(),
                    cases.to_string(),
                    mode.into(),
                    "--packed".into(),
                ])
                .arg(&program.path)
                .exec()
                .into());
        }
        PackCommand::Run { command } => {
            // Resolve a program path against the relocated pack before exec searches PATH.
            let program = Path::new(&command[0]);
            let program = if program.components().count() > 1 {
                tree.join(program)
            } else {
                program.to_owned()
            };
            return Err(Command::new(program)
                .current_dir(&tree)
                .args(&command[1..])
                .exec()
                .into());
        }
    };
    let harnesses = Harnesses::watch()?;
    tests(&tree, programs, &harnesses)
}

/// #3812: every group runs even after a failure. A single job stays
/// serial and the deadline checks start only after both groups finish.
#[test]
fn fixed_groups_share_the_budget_and_keep_failures() {
    let program = |krate: &str, label: &str| Program {
        crate_dir: Path::new("crates").join(krate),
        label: label.into(),
        kind: "test".into(),
        path: PathBuf::new(),
    };
    let deadline = "tests/analyser/analyser_declarations.rs";
    for jobs in [1, 5] {
        let programs = vec![
            program("hgl_analyser", deadline),
            program("hgl_analyser", "calls"),
            program("hgl_cli", "emit"),
            program("hgl_cli", "check"),
        ];
        let calls = std::sync::Mutex::new(Vec::new());
        let passed = groups(programs, jobs, |p, threads| {
            calls.lock().unwrap().push((p.label.clone(), threads));
            Ok(p.label != "emit")
        })
        .unwrap();
        assert!(!passed);
        let mut calls = calls.into_inner().unwrap();
        assert_eq!(calls.pop(), Some((deadline.into(), jobs)));
        calls.sort();
        let rest = (jobs / 2).max(1);
        assert_eq!(
            calls,
            [
                ("calls".into(), jobs.div_ceil(2)),
                ("check".into(), rest),
                ("emit".into(), rest),
            ]
        );
    }
}
