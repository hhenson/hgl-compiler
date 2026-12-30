//! Run Cargo's harnesses in place or pack them for a tester without Cargo.
//! Both use the same fixed groups and leave test scheduling to libtest.

use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Seek, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::OnceLock;

use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Result, list_checks,
    packed::{self, children, programs::Report},
};

const MANIFEST: &str = "target/debug/programs.json";

mod changed;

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
        /// Leave out the tests that `check-lists --no-pins` has passed on this pack.
        #[arg(long)]
        lists_passed: bool,
    },
    /// Run tests from the build's NUL-delimited list of changed paths.
    Changed,
    /// Run the test programs for one crate.
    Crate { name: String },
    /// Run the gate, integration or full suite of SDK cases.
    Sdk { suite: packed::Suite },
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

impl Program {
    fn id(&self) -> String {
        self.path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .replace('@', ":")
    }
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
    // keep-doc-test uses a PID for uniqueness. Number each crate's
    // doctests in the pack instead of publishing process IDs to the tester.
    let mut counts = std::collections::HashMap::new();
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
        let number = counts.entry(encoded.to_owned()).or_insert(0);
        *number += 1;
        let path = Path::new("target/debug/tests").join(format!("{encoded}-doc-{number}"));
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
    changed::pack_cases(&tree, &source, &pack)?;
    fs::write(tree.join(MANIFEST), serde_json::to_vec(&pack)?)?;
    let staged_archive = stage.path().join("programs.tar.gz");
    checked(
        Command::new("tar")
            .args(["--use-compress-program=gzip -1", "-cf"])
            .arg(&staged_archive)
            .args(["hgl-tests", "tree"])
            .current_dir(stage.path()),
    )?;
    fs::rename(staged_archive, archive)?;
    Ok(())
}

/// Move the unpacked `tree` to a directory whose path is as long as the one
/// compiled into the programs, and write that path into them.
fn relocate(root: &Path, pack: &Pack) -> Result<PathBuf> {
    let fill = pack
        .place
        .len()
        .checked_sub(root.as_os_str().len() + 1)
        .filter(|fill| (1..=255).contains(fill))
        .ok_or("pack location does not leave 1 to 255 bytes for the relocated source directory")?;
    // The tester gives a step the files of the step it needs, so the tree that
    // `check-lists` relocated can be here already (#3954). Only the length of
    // the name counts: take a free one and leave what is there.
    let tree = ('a'..='z')
        .rev()
        .map(|letter| root.join(letter.to_string().repeat(fill)))
        .find(|tree| fs::symlink_metadata(tree).is_err())
        .ok_or("no free name for the relocated source directory")?;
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
                // codesign can print a successful signature replacement
                // before the plan, which must be the first line.
                crate::output(
                    Command::new("/usr/bin/codesign")
                        .args(["--force", "--sign", "-"])
                        .arg(path),
                )?;
            }
        }
    }
    Ok(tree)
}

// The second group must be able to send its result back to the main thread.
type HarnessResult<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Unix shells report a signal as 128 plus its number.
pub(crate) fn exit_code(status: ExitStatus) -> u8 {
    let code = status
        .code()
        .unwrap_or_else(|| 128 + status.signal().unwrap());
    u8::try_from(code).expect("Unix exit status")
}

fn test(
    tree: &Path,
    program: &Program,
    threads: usize,
    lists_passed: bool,
    report: &Report,
) -> HarnessResult<u8> {
    let configure = |command: &mut Command| {
        command
            .env("RUST_TEST_THREADS", threads.to_string())
            .env("CARGO_BUILD_JOBS", threads.to_string());
        if lists_passed && let Some(name) = program.path.file_name().and_then(|n| n.to_str()) {
            let passed = list_checks::static_tests(name);
            if !passed.is_empty() {
                // `--exact` holds for what is skipped too.
                command.arg("--exact");
                command.args(passed.iter().flat_map(|test| ["--skip", *test]));
            }
        }
    };
    execute_harness(tree, program, report, None, configure, |child| {
        children::wait(child).map(Some)
    })?
    .ok_or_else(|| "workspace harness did not return a status".into())
}

fn execute_harness(
    tree: &Path,
    program: &Program,
    report: &Report,
    case: Option<&str>,
    configure: impl FnOnce(&mut Command),
    wait: impl FnOnce(Child) -> Result<Option<ExitStatus>>,
) -> HarnessResult<Option<u8>> {
    let path = tree.join(&program.path);
    let mut command = Command::new(&path);
    command.current_dir(tree.join(&program.crate_dir));
    configure(&mut command);
    let case = case.map_or_else(String::new, |name| format!("::{name}"));
    let header = if program.kind == "doc" {
        command.env("RUSTDOC_DOCTEST_BIN_PATH", &path);
        format!("   {}", program.label)
    } else {
        format!("     Running {}{case} ({})", program.label, path.display())
    };
    // Keep each Cargo record together.
    let mut log = Report::capture(&mut command)?;
    let child = match children::spawn(&mut command) {
        Ok(child) => child,
        Err(error) if children::stopped() => return Err(error.into()),
        Err(error) => {
            let mut output = io::stdout().lock();
            writeln!(
                output,
                "error: could not start {}{case}: {error}",
                path.display()
            )?;
            report.result(output, &program.id(), false)?;
            return Ok(Some(1));
        }
    };
    let status = wait(child);
    let mut output = io::stdout().lock();
    writeln!(output, "{header}")?;
    log.rewind()?;
    report.replay(BufReader::new(log), &mut output)?;
    if children::stopped() {
        writeln!(output, "\nerror: {} interrupted by SIGTERM", program.label)?;
        output.flush()?;
        return Err("tests interrupted".into());
    }
    let Some(status) = status.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    if !status.success() {
        writeln!(
            output,
            "error: {}{case} of {} failed ({status})",
            program.label,
            program.crate_dir.display()
        )?;
    }
    report.result(output, &program.id(), status.success())?;
    Ok(Some(exit_code(status)))
}

fn run_programs(
    tree: &Path,
    programs: Vec<&Program>,
    lists_passed: bool,
    report: Report,
) -> Result<u8> {
    if programs.is_empty() {
        return Err("no matching test programs".into());
    }
    children::watch()?;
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
    let run = |program: &Program, threads| test(tree, program, threads, lists_passed, &report);
    let error = |e| e as Box<dyn std::error::Error>;
    report.run(
        io::stdout(),
        &programs,
        Program::id,
        || groups(programs.clone(), jobs, run).map_err(error),
        |program| run(program, jobs).map_err(error),
    )
}

/// #3812: at six threads, the analyser and the rest of the workspace
/// took 170 and 167 seconds respectively. Keep the deadline checks in
/// analyser_declarations alone, with all the step's threads (#3220).
fn groups(
    programs: Vec<&Program>,
    jobs: usize,
    run: impl Fn(&Program, usize) -> HarnessResult<u8> + Sync,
) -> HarnessResult<u8> {
    // Keep the first failure reported by either thread while finishing the queue.
    let first = OnceLock::new();
    let group = |selected: &[&Program], threads| -> HarnessResult<()> {
        for program in selected {
            let code = run(program, threads)?;
            if code != 0 {
                let _ = first.set(code);
            }
        }
        Ok(())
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
    if jobs == 1 || analyser.is_empty() || rest.is_empty() {
        group(&analyser, jobs)?;
        group(&rest, jobs)?;
    } else {
        // The scoped thread borrows the list only until both groups finish.
        std::thread::scope(|scope| {
            let other = scope.spawn(|| group(&rest, jobs / 2));
            group(&analyser, jobs - jobs / 2)?;
            other.join().expect("workspace group panicked")
        })?;
    }
    group(&exclusive, jobs)?;
    Ok(first.into_inner().unwrap_or(0))
}

/// Run exactly the harnesses of the successful --no-run build, without
/// building the tool separately or rediscovering stale binaries on disk.
pub(crate) fn cargo_workspace(args: &[OsString]) -> Result<u8> {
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
    let code = run_programs(&source, programs.iter().collect(), false, Report::default())?;
    workspace_status(code, cargo_doctests(args))
}

// Setup and replay can fail even when Cargo itself returns no exit status.
// Only cancellation takes precedence over an earlier harness failure.
fn workspace_status(code: u8, doctests: Result<u8>) -> Result<u8> {
    let docs = match doctests {
        Ok(status) => status,
        Err(error) if children::stopped() => return Err(error),
        Err(error) => {
            eprintln!("error: cargo test --workspace --doc: {error}");
            1
        }
    };
    Ok(if code == 0 { docs } else { code })
}

#[test]
fn doctest_setup_failure_keeps_the_first_failure() {
    for (code, expected) in [(101, 101), (0, 1)] {
        let missing = io::Error::from(io::ErrorKind::NotFound);
        assert_eq!(
            workspace_status(code, Err(missing.into())).unwrap(),
            expected
        );
    }
}

fn cargo_doctests(args: &[OsString]) -> Result<u8> {
    // Cargo writes headers to stderr and test output to stdout. Keep their order.
    let log = tempfile::tempfile()?;
    let mut command = Command::new("cargo");
    command
        .args(["test", "--workspace", "--doc"])
        .args(args)
        .stdout(log.try_clone()?)
        .stderr(log.try_clone()?);
    let child = children::spawn(&mut command)?;
    let status = children::wait(child);
    replay_doctests(
        BufReader::new(log),
        io::stdout().lock(),
        children::stopped(),
    )?;
    Ok(exit_code(status?))
}

fn replay_doctests(
    mut log: impl BufRead + Seek,
    mut output: impl Write,
    stopped: bool,
) -> io::Result<()> {
    log.rewind()?;
    if stopped {
        // A stop before Cargo's first header still needs a separate test record.
        let mut has_header = false;
        for line in log.by_ref().split(b'\n') {
            if line?.trim_ascii_start().starts_with(b"Doc-tests ") {
                has_header = true;
                break;
            }
        }
        if !has_header {
            writeln!(output, "   Doc-tests workspace")?;
        }
        log.rewind()?;
    }
    io::copy(&mut log, &mut output)?;
    if stopped {
        writeln!(output, "\nerror: workspace doctests interrupted by SIGTERM")?;
    }
    output.flush()
}

#[test]
fn interrupted_doctests_keep_one_header_and_partial_output() {
    for header in ["", "   Doc-tests example\n"] {
        let log = io::Cursor::new(format!("{header}partial"));
        let mut output = Vec::new();
        replay_doctests(log, &mut output, true).unwrap();
        let expected = if header.is_empty() {
            "   Doc-tests workspace\n"
        } else {
            header
        };
        assert_eq!(
            output,
            format!("{expected}partial\nerror: workspace doctests interrupted by SIGTERM\n")
                .as_bytes()
        );
    }
}

fn read_pack(tree: &Path) -> Result<Pack> {
    Ok(serde_json::from_slice(&fs::read(tree.join(MANIFEST))?)?)
}

/// Relocate the pack once, then run programs with libtest's fixed thread count.
pub(crate) fn run(mode: PackCommand) -> Result<u8> {
    let exe = env::current_exe()?;
    let root = exe.parent().ok_or("pack launcher has no directory")?;
    let pack = read_pack(&root.join("tree"))?;
    if matches!(mode, PackCommand::Changed) {
        return changed::run(root, &pack);
    }
    let tree = relocate(root, &pack)?;
    let lists_passed = matches!(
        mode,
        PackCommand::All {
            lists_passed: true,
            ..
        }
    );
    let mut report = Report::default();
    let programs = match mode {
        PackCommand::Changed => unreachable!(),
        PackCommand::All { shard, shards, .. } => {
            report = Report::from_env()?;
            if shard == 0 || shard > shards {
                return Err("expected 1 <= shard <= shards".into());
            }
            pack.programs
                .iter()
                .skip(shard - 1)
                .step_by(shards)
                .collect::<Vec<_>>()
        }
        PackCommand::Crate { name } => {
            let dir = Path::new("crates").join(name);
            pack.programs
                .iter()
                .filter(|p| p.crate_dir == dir)
                .collect()
        }
        PackCommand::Sdk { suite } => {
            let program = pack
                .programs
                .iter()
                .find(|p| p.path.ends_with("hgl_cli-test-hgraph"))
                .ok_or("pack has no SDK harness")?;
            return packed::sdk(suite, &tree, Some(&program.path));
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
    run_programs(&tree, programs, lists_passed, report)
}

/// #3954: a step starts with what the step it needs left. Its own tree goes
/// beside that, under a path of the same length, and nothing is removed.
#[test]
fn a_tree_is_relocated_beside_that_of_an_earlier_step() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let pack = Pack {
        place: "p".repeat(root.as_os_str().len() + 1 + 8),
        binaries: Vec::new(),
        programs: Vec::new(),
    };
    // Rename would replace an empty directory.
    fs::create_dir(root.join("zzzzzzzz"))?;
    let mut trees = Vec::new();
    for step in ["first", "second"] {
        fs::create_dir(root.join("tree"))?;
        fs::write(root.join("tree").join(step), "")?;
        let tree = relocate(root, &pack)?;
        assert_eq!(tree.as_os_str().len(), pack.place.len());
        trees.push(tree.join(step));
    }
    assert!(trees.iter().all(|file| file.is_file()));
    assert_eq!(fs::read_dir(root.join("zzzzzzzz"))?.count(), 0);
    Ok(())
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
        let programs = [
            program("hgl_analyser", deadline),
            program("hgl_analyser", "calls"),
            program("hgl_cli", "emit"),
            program("hgl_cli", "check"),
        ];
        let calls = std::sync::Mutex::new(Vec::new());
        let code = groups(programs.iter().collect(), jobs, |p, threads| {
            calls.lock().unwrap().push((p.label.clone(), threads));
            Ok(match p.label.as_str() {
                "emit" => 101,
                "check" => 137,
                _ => 0,
            })
        })
        .unwrap();
        assert_eq!(code, 101);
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
