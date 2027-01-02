//! Run Cargo's harnesses in place or pack them for a tester without Cargo.
//! Both use the same queue of programs and leave test scheduling to libtest.

use std::collections::BTreeSet;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Seek, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::symlink;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use clap::Subcommand;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    Result, list_checks,
    packed::{self, children, programs::Report},
    workspace::Workspace,
};

const MANIFEST: &str = "target/debug/programs.json";

pub(crate) mod changed;
mod doc_tests;
mod documents;
mod fixtures;
mod kept;
mod order;
mod sdk_fixtures;
pub(crate) mod selection;
mod times;
use times::{Results, Times, Used};

#[cfg(test)]
pub(crate) use sdk_fixtures::DOCUMENTS;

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
    /// Check changed HGL fixture programs with the packed compiler.
    CheckFixtures,
    /// Run each changed SDK fixture through the harness of the SDK gate.
    SdkFixtures {
        /// Unpack this SDK archive and start again with it, if the change
        /// leaves a file for this step.
        #[arg(long)]
        sdk: Option<PathBuf>,
        /// Run the changed fixtures that the landing gate's lists leave out.
        /// Every one has to run.
        #[arg(long)]
        landing: bool,
    },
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

#[derive(Clone, Copy, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Full,
    /// It lacks programs or documentation tests, so only a pull request's
    /// checks take it.
    PullRequest,
}

impl Kind {
    fn check(self, mode: &PackCommand, pull_request: bool) -> Result<()> {
        let allowed = match mode {
            PackCommand::Changed
            | PackCommand::CheckFixtures
            | PackCommand::SdkFixtures { landing: false, .. } => true,
            PackCommand::Run { command } => {
                let word = |index: usize| command.get(index).and_then(|word| word.to_str());
                matches!(
                    (word(0), word(1)),
                    (
                        Some("target/debug/hgl_build_tool"),
                        Some("check-lists" | "check-analyser-layers")
                    ) | (Some("target/debug/hgl"), Some("format"))
                )
            }
            _ => false,
        };
        if self == Self::PullRequest && (!pull_request || !allowed) {
            return Err("this step requires a full test pack".into());
        }
        Ok(())
    }
}

#[derive(Deserialize, Serialize)]
struct Pack {
    kind: Kind,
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

fn cargo(stage: &tempfile::TempDir, source: &Path, args: &[OsString]) -> Command {
    let mut cmd = Command::new("cargo");
    cmd.args(["test", "--locked"])
        .args(args)
        .env("CARGO_PROFILE_DEV_STRIP", "symbols")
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

/// Pack the documentation tests of `packages`, or of the whole workspace.
fn docs(
    stage: &tempfile::TempDir,
    source: &Path,
    tree: &Path,
    pack: &mut Pack,
    args: &[OsString],
    packages: Option<&[String]>,
) -> Result<()> {
    let scope: Vec<&str> = match packages {
        Some([]) => return Ok(()),
        Some(names) => names
            .iter()
            .flat_map(|name| ["-p", name.as_str()])
            .collect(),
        None => vec!["--workspace"],
    };
    let doc = stage.path().join("doc");
    fs::create_dir(&doc)?;
    let runner = source.join("scripts/pack/keep-doc-test");
    // Cargo's config-value syntax takes a quoted string.
    let setting = format!(
        "target.'cfg(all())'.runner={}",
        serde_json::to_string(&[runner])?
    );
    checked(cargo(stage, source, args).args(scope).args([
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
pub(crate) fn create(archive: &Path, cargo_options: &[OsString], pull_request: bool) -> Result<()> {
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
    let base = changed::comparison_base(pull_request)?;
    let mut pack = Pack {
        kind: Kind::Full,
        programs: Vec::new(),
    };
    let command = || cargo(&stage, &source, cargo_options);
    // A full pack needs this as much as a small one: the tester's list checks read
    // it and have no Cargo to ask. So its failure ends the step here, and not there.
    let workspace = Workspace::of_cargo(&source)
        .and_then(|workspace| workspace.pack(&source, &tree).map(|()| workspace))
        .map_err(|error| one_line(&format!("no test pack without Cargo's metadata: {error}")))?;
    // Why a pull request gets the programs of the whole workspace.
    let mut reason = None;
    let mut documented = None;
    if pull_request {
        let choice = match base.as_deref() {
            None => selection::Choice::whole("no comparison base"),
            Some(base) => selection::choose(&source, base, &workspace),
        };
        if choice.docs.is_some() {
            pack.kind = Kind::PullRequest;
        }
        documented = choice.docs;
        match choice.programs {
            Ok(plan) => {
                for args in plan.commands {
                    artifacts(command().args(args), &source, &tree, &mut pack)?;
                }
                reason = difference(&plan.expected, &pack, &tree);
            }
            Err(error) => reason = Some(error.to_string()),
        }
    }
    // The step's last line, by which the full packs are counted (#5379).
    let reason = reason.map(|reason| one_line(&format!("Full test pack: {reason}")));
    if !pull_request || reason.is_some() {
        pack.programs.clear();
        artifacts(command().arg("--workspace"), &source, &tree, &mut pack)?;
        if pack.programs.is_empty() {
            return Err("Cargo built no test programs".into());
        }
    }
    docs(
        &stage,
        &source,
        &tree,
        &mut pack,
        cargo_options,
        documented.as_deref(),
    )?;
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
    // The changed tests are found with the same Git. Where that fails too, a pack
    // would pass without them, so the step fails and still ends with the first cause.
    changed::pack_cases(&tree, &source, &pack, base.as_deref()).map_err(|error| match &reason {
        None => error,
        Some(reason) => format!("{error}\n{reason}").into(),
    })?;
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
    if let Some(reason) = reason {
        eprintln!("{reason}");
    }
    Ok(())
}

/// A message without its line ends, such as one that has what Git wrote.
fn one_line(message: &str) -> String {
    message.lines().collect::<Vec<_>>().join(" ")
}

/// How what Cargo built differs from the programs selected, if it does.
fn difference(expected: &BTreeSet<String>, pack: &Pack, tree: &Path) -> Option<String> {
    let actual: BTreeSet<_> = pack.programs.iter().map(Program::id).collect();
    let mut wrong: Vec<_> = expected.symmetric_difference(&actual).cloned().collect();
    for program in ["target/debug/hgl", "target/debug/hgl_build_tool"] {
        if !tree.join(program).is_file() {
            wrong.push(program.to_owned());
        }
    }
    (!wrong.is_empty()).then(|| {
        format!(
            "Cargo's programs differ from the selection: {}",
            wrong.join(", ")
        )
    })
}

/// A later step may unpack another tree beside this one (#3954).
/// Reserve a fresh sibling so neither extraction overwrites earlier work.
fn relocate(root: &Path) -> Result<PathBuf> {
    let directory = tempfile::Builder::new().prefix("tree-").tempdir_in(root)?;
    fs::rename(root.join("tree"), directory.path())?;
    let tree = directory.keep();
    fs::create_dir_all(tree.join("target/tmp"))?;
    Ok(tree)
}

// A lane must be able to send its result back to the main thread.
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
    times: &Times,
) -> HarnessResult<u8> {
    let results = Results::of(program);
    let configure = |command: &mut Command| {
        command
            .env("RUST_TEST_THREADS", threads.to_string())
            .env("CARGO_BUILD_JOBS", threads.to_string());
        if let Some(results) = &results {
            command.env("RUSTC_BOOTSTRAP", "1").args(results.options());
        }
        if lists_passed && let Some(name) = program.path.file_name().and_then(|n| n.to_str()) {
            let passed = list_checks::static_tests(name);
            if !passed.is_empty() {
                // `--exact` holds for what is skipped too.
                command.arg("--exact");
                command.args(passed.iter().flat_map(|test| ["--skip", *test]));
            }
        }
    };
    let started = Instant::now();
    let mut cpu = None;
    let mut ended = Harness::start(tree, program, None, configure)?.wait(|child| {
        let (status, used) = children::wait_timed(child);
        cpu = used;
        status.map(Some)
    });
    // Also for a program that a stop ended: its time is then of most interest.
    if let Some(cpu) = cpu {
        let wall = started.elapsed();
        let used = Used { threads, cpu, wall };
        let code = match &ended.state {
            Ok(Ok(Some(status))) => status.code(),
            _ => None,
        };
        ended.log = times.add(program, used, code, ended.log, results);
    }
    // Take the lock only once the child has ended.
    ended
        .record(report, io::stdout().lock())?
        .ok_or_else(|| "workspace harness did not return a status".into())
}

/// One harness and its transcript. `S` is the child while it runs, then its
/// status, or none where the deadline stopped it.
struct Harness<'a, S> {
    program: &'a Program,
    path: PathBuf,
    /// `::NAME` where one case runs, or nothing.
    case: String,
    header: String,
    log: fs::File,
    /// The error where the child could not start.
    state: io::Result<S>,
}

impl<'a> Harness<'a, Child> {
    fn start(
        tree: &Path,
        program: &'a Program,
        case: Option<&str>,
        configure: impl FnOnce(&mut Command),
    ) -> HarnessResult<Self> {
        let path = tree.join(&program.path);
        let mut command = Command::new(&path);
        command.current_dir(tree.join(&program.crate_dir));
        // Cargo gives local harnesses absolute paths. The packed manifest
        // records paths relative to the extracted tree.
        if program.path.is_relative() {
            command.env("HGL_TEST_ROOT", tree);
        } else {
            // cargo run may have supplied the launcher's own crate directory.
            command.env_remove("CARGO_MANIFEST_DIR");
        }
        configure(&mut command);
        let case = case.map_or_else(String::new, |name| format!("::{name}"));
        let header = if program.kind == "doc" {
            command.env("RUSTDOC_DOCTEST_BIN_PATH", &path);
            format!("   {}", program.label)
        } else {
            format!("     Running {}{case} ({})", program.label, path.display())
        };
        // Keep each Cargo record together.
        let log = Report::capture(&mut command)?;
        let state = children::spawn(&mut command);
        if children::stopped()
            && let Err(error) = state
        {
            return Err(error.into());
        }
        Ok(Self {
            program,
            path,
            case,
            header,
            log,
            state,
        })
    }
}

impl<'a, S> Harness<'a, S> {
    fn wait<T>(self, wait: impl FnOnce(S) -> T) -> Harness<'a, T> {
        Harness {
            program: self.program,
            path: self.path,
            case: self.case,
            header: self.header,
            log: self.log,
            state: self.state.map(wait),
        }
    }
}

impl Harness<'_, Result<Option<ExitStatus>>> {
    /// Write the transcript and the result, and give the exit code.
    fn record(self, report: &Report, output: impl Write) -> HarnessResult<Option<u8>> {
        self.record_with(report, children::stopped(), output)
    }

    /// [`Self::record`], with whether the run was `stopped` as a value.
    fn record_with(
        self,
        report: &Report,
        stopped: bool,
        mut output: impl Write,
    ) -> HarnessResult<Option<u8>> {
        let Self {
            program,
            path,
            case,
            header,
            mut log,
            state,
        } = self;
        let status = match state {
            Ok(status) => status,
            Err(error) => {
                writeln!(
                    output,
                    "error: could not start {}{case}: {error}",
                    path.display()
                )?;
                if stopped {
                    writeln!(output, "\nerror: {} interrupted by SIGTERM", program.label)?;
                    output.flush()?;
                    return Err("the run was stopped: tests interrupted".into());
                }
                report.result(output, &program.id(), false)?;
                return Ok(Some(1));
            }
        };
        writeln!(output, "{header}")?;
        log.rewind()?;
        report.replay(BufReader::new(log), &mut output)?;
        if stopped {
            writeln!(output, "\nerror: {} interrupted by SIGTERM", program.label)?;
            output.flush()?;
            return Err("the run was stopped: tests interrupted".into());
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
}

/// The jobs that the step may use: the smaller of the two limits in its environment.
fn step_jobs() -> Result<usize> {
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
    Ok(jobs)
}

/// Run the programs, then print what each took. `whole` says that these are
/// all the programs of the workspace, so that their shares mean something. They
/// do not where one of them has no time.
fn run_programs(
    tree: &Path,
    programs: Vec<&Program>,
    lists_passed: bool,
    report: Report,
    whole: bool,
) -> Result<u8> {
    if programs.is_empty() {
        return Err("no matching test programs".into());
    }
    children::watch()?;
    let jobs = step_jobs()?;
    let times = Times::default();
    let run =
        |program: &Program, threads| test(tree, program, threads, lists_passed, &report, &times);
    let error = |e| e as Box<dyn std::error::Error>;
    let result = report.run(
        io::stdout(),
        &programs,
        Program::id,
        || queue(programs.clone(), jobs, run).map_err(error),
        |program| run(program, jobs).map_err(error),
    );
    let measured = times.count() == programs.len();
    let whole = whole && measured && result.is_ok() && !report.is_retry();
    times.print(whole, io::stdout().lock())?;
    result
}

/// The most programs that run at the same time.
const LANES: usize = 4;

/// The threads of each lane, in all the step's jobs. A lane has two or more
/// where the step has: with one, a long program would hold up the step.
fn lanes(jobs: usize) -> impl Iterator<Item = usize> {
    let count = (jobs / 2).clamp(1, LANES);
    (0..count).map(move |lane| jobs / count + usize::from(lane < jobs % count))
}

/// #4677: a lane that is done takes the next program, the longest first, so
/// that no thread stands idle while programs wait.
fn queue(
    mut programs: Vec<&Program>,
    jobs: usize,
    run: impl Fn(&Program, usize) -> HarnessResult<u8> + Sync,
) -> HarnessResult<u8> {
    // The sort is stable: programs without a place keep the pack's order.
    programs.sort_by_key(|program| order::place(program));
    // Keep the first failure reported by any lane while finishing the queue.
    let first = OnceLock::new();
    let waiting = Mutex::new(programs.into_iter());
    let lane = |threads| -> HarnessResult<()> {
        loop {
            // The lock ends with this statement, before the program runs.
            let next = waiting.lock().unwrap().next();
            let Some(program) = next else { return Ok(()) };
            let code = run(program, threads)?;
            if code != 0 {
                let _ = first.set(code);
            }
        }
    };
    std::thread::scope(|scope| {
        let lane = &lane;
        // Collecting starts every lane before the first one is waited for.
        let running: Vec<_> = lanes(jobs)
            .map(|threads| scope.spawn(move || lane(threads)))
            .collect();
        running
            .into_iter()
            .try_for_each(|lane| lane.join().expect("test lane panicked"))
    })?;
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
    let code = run_programs(
        &source,
        programs.iter().collect(),
        false,
        Report::default(),
        true,
    )?;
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

fn sdk_harness(pack: &Pack) -> Result<&Program> {
    pack.programs
        .iter()
        .find(|p| p.path.ends_with("hgl_cli-test-hgraph"))
        .ok_or_else(|| "Test pack is missing program hgl_cli-test-hgraph.".into())
}

/// Relocate the pack once, then run programs with libtest's fixed thread count.
pub(crate) fn run(mode: PackCommand, pull_request: bool) -> Result<u8> {
    let exe = env::current_exe()?;
    let root = exe.parent().ok_or("pack launcher has no directory")?;
    let pack = read_pack(&root.join("tree"))?;
    pack.kind.check(&mode, pull_request)?;
    if pack.kind == Kind::PullRequest && matches!(mode, PackCommand::SdkFixtures { .. }) {
        sdk_harness(&pack)?;
    }
    kept::start(root)?;
    if matches!(mode, PackCommand::Changed) {
        return changed::run(root, &pack);
    }
    if let PackCommand::SdkFixtures {
        sdk: Some(sdk),
        landing,
    } = &mode
    {
        return sdk_fixtures::start(root, sdk, *landing, pull_request);
    }
    let tree = relocate(root)?;
    let lists_passed = matches!(
        mode,
        PackCommand::All {
            lists_passed: true,
            ..
        }
    );
    let mut report = Report::default();
    let whole = matches!(mode, PackCommand::All { shards: 1, .. });
    let programs = match mode {
        PackCommand::Changed => unreachable!(),
        PackCommand::CheckFixtures => return fixtures::run(&tree),
        PackCommand::SdkFixtures { landing, .. } => {
            return sdk_fixtures::run(&tree, &pack, landing);
        }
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
            return packed::sdk(suite, &tree, Some(&sdk_harness(&pack)?.path));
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
                .env("HGL_TEST_ROOT", &tree)
                .args(&command[1..])
                .exec()
                .into());
        }
    };
    run_programs(&tree, programs, lists_passed, report, whole)
}

/// #3954: a step starts with what the step it needs left. Its own tree goes
/// beside that, and nothing is removed.
#[test]
fn a_tree_is_relocated_beside_that_of_an_earlier_step() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let root = dir.path();
    let mut trees = Vec::new();
    for step in ["first", "second"] {
        fs::create_dir(root.join("tree"))?;
        fs::write(root.join("tree").join(step), "")?;
        let tree = relocate(root)?;
        assert!(tree.join("target/tmp").is_dir());
        trees.push(tree.join(step));
    }
    assert!(trees.iter().all(|file| file.is_file()));
    Ok(())
}

#[cfg(test)]
fn named(krate: &str, label: &str) -> Program {
    Program {
        crate_dir: Path::new("crates").join(krate),
        label: label.into(),
        kind: "test".into(),
        path: PathBuf::new(),
    }
}

/// #4677: every program runs even after a failure, the longest first. The
/// lanes share all the step's threads, and no program waits for all the others.
#[test]
fn the_queue_shares_the_budget_and_keeps_failures() {
    let declarations = "tests/analyser/analyser_declarations.rs";
    let programs = [
        named("hgl_analyser", declarations),
        named("hgl_cli", "short"),
        named("hgl_cli", "shorter"),
        named("hgl_hgraph", "tests/emit.rs"),
    ];
    for jobs in [1, 2, 3, 5, 8, 12] {
        let calls = Mutex::new(Vec::new());
        let code = queue(programs.iter().collect(), jobs, |p, threads| {
            calls.lock().unwrap().push((p.label.clone(), threads));
            Ok(if p.label == "short" { 101 } else { 0 })
        })
        .unwrap();
        assert_eq!(code, 101);
        let calls = calls.into_inner().unwrap();
        assert_eq!(calls.len(), 4);
        assert_eq!(lanes(jobs).sum::<usize>(), jobs);
        assert!(
            calls
                .iter()
                .all(|(_, n)| lanes(jobs).any(|lane| lane == *n))
        );
        if lanes(jobs).count() == 1 {
            let names: Vec<_> = calls.iter().map(|(name, _)| name.as_str()).collect();
            assert_eq!(names, [declarations, "tests/emit.rs", "short", "shorter"]);
        }
    }
    assert_eq!(lanes(5).collect::<Vec<_>>(), [3, 2]);
    assert_eq!(lanes(8).collect::<Vec<_>>(), [2; 4]);
}

/// The long program ends only once the other lane has run all the rest.
#[test]
fn a_free_lane_takes_the_next_program() {
    let programs = ["tests/emit.rs", "a", "b", "c"].map(|label| named("hgl_hgraph", label));
    let (done, rest) = std::sync::mpsc::channel();
    let rest = Mutex::new(rest);
    let code = queue(programs.iter().collect(), 4, |program, _| {
        if program.label == "tests/emit.rs" {
            let rest = rest.lock().unwrap();
            for _ in 0..3 {
                rest.recv_timeout(std::time::Duration::from_secs(60))?;
            }
        } else {
            done.send(())?;
        }
        Ok(0)
    });
    assert_eq!(code.unwrap(), 0);
}
