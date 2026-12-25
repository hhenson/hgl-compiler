//! The hgraph driver for `hgl emit`, `hgl build`, `hgl test` and `hgl run`.
//! It prepares the SDK toolchain once, builds the emitted sources in a
//! locked workspace, and records the successful artifacts by their input
//! content. A matching build can launch its application or its selected
//! tests without the frontend or Ninja.

mod application;
mod build;
mod clean;
mod commands;
mod debug_tests;
mod plan;
mod prepare;
mod providers;
mod record;
mod results;
mod sdk;
mod stamp;

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::fs;
use std::io::Read as _;
use std::num::NonZeroUsize;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use hgl_analyser::Program;
use hgl_diagnostics::{Diagnostics, Location};
use hgl_hgraph::Output;
use hgl_hgraph::provider::ProviderFiles;
use hgl_runner::{CaseKind, CaseSelection, Selection};
use hgl_source::SourceMap;

use super::case_outcome::CaseOutcome;
use super::replace::Replacements;
use super::target::TargetDriver;
use super::{BuildArgs, LimitArgs, ProgramSources, RunArgs, TestArgs, count, report};
use build::{Interrupt, Workspace, write_if_changed};
use hgl_driver::progress::{self, Phase};
use hgl_driver::target::PrepareArgs;
use hgl_driver::tree::{SourcePath, SourceTrees};
use plan::{Action, NativeTest, TestCase};
use providers::{Files, Providers};
use record::{RecordFile, TestRecord};
use results::{Said, read_results};

use sdk::{Description, Toolchain};
use stamp::{PreviousBuild, Stamp};

/// Connects the CLI target interface to hgraph's emitter and build driver.
pub struct Hgraph;

impl TargetDriver for Hgraph {
    fn callable_limits(&self) -> hgl_analyser::CallableLimits {
        hgl_hgraph::CALLABLE_LIMITS
    }

    fn returning_passes(&self) -> usize {
        hgl_hgraph::RETURNING_PASSES
    }

    fn emit(
        &self,
        program: &Program,
        sources: &SourceMap,
        trees: &SourceTrees,
        mut diagnostics: Diagnostics,
        out: &Path,
    ) -> ExitCode {
        let file_name = |at: Location| sources.file(at.file).name().to_string();
        let lowered = hgl_lower::lower(
            program,
            self.callable_limits(),
            self.returning_passes(),
            &mut diagnostics,
        );
        let kept = ProviderFiles {
            root: &|at: Location| providers::root(trees, at),
            header: &providers::committed,
        };
        let files = hgl_hgraph::transpile(&lowered, &file_name, kept, &mut diagnostics).files;
        let name = hgl_hgraph::TARGET;
        progress::end();
        if diagnostics.has_errors() {
            println!("nothing written: the {name} target does not write all of the program yet");
            return report(sources, diagnostics);
        }
        match write(&files, out) {
            Ok(()) => println!(
                "wrote {} for {name} to {}",
                count(files.len(), "file"),
                out.display()
            ),
            Err(error) => {
                eprintln!("hgl: cannot write to {}: {error}", out.display());
                return ExitCode::from(super::EXIT_FAILED);
            }
        }
        report(sources, diagnostics)
    }

    fn prepare(
        &self,
        program: &Program,
        sources: &SourceMap,
        trees: &SourceTrees,
        project: &PrepareArgs,
        diagnostics: Diagnostics,
    ) -> ExitCode {
        prepare::run(program, sources, trees, project, diagnostics)
    }

    fn build(&self, arguments: &BuildArgs) -> ExitCode {
        commands::build(arguments, false)
    }

    fn clean(&self, arguments: &BuildArgs) -> ExitCode {
        commands::build(arguments, true)
    }

    fn run(&self, arguments: &RunArgs) -> ExitCode {
        commands::run(arguments)
    }

    fn test(
        &self,
        arguments: &TestArgs,
        selection: &Selection,
        paths: Option<&[SourcePath]>,
    ) -> ExitCode {
        test(arguments, selection, paths)
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    fn native_build_child(&self, parent: u32, program: &Path, arguments: &[OsString]) -> ExitCode {
        build::native_build_child(parent, program, arguments)
    }
}

/// Workspace directory for embedded sources named by debugger line tables.
const DEBUG_SOURCES: &str = "debug-sources";

/// Writes `files` under `directory`, each where it differs from what is
/// there: `hgl emit --target hgraph`.
fn write(files: &[hgl_hgraph::File], directory: &Path) -> Result<(), String> {
    for file in files {
        let path = file
            .path
            .split('/')
            .fold(directory.to_path_buf(), |path, part| path.join(part));
        write_if_changed(&path, &file.text)?;
    }
    Ok(())
}

/// The locked workspace and its selected native toolchain.
pub(super) struct BuildSession {
    workspace: Workspace,
    previous: Option<PreviousBuild>,
    toolchain: Toolchain,
    toolchain_key: String,
    cache: PathBuf,
    debug: bool,
    jobs: Option<String>,
    /// The files of the program's providers as its key was made.
    files: Files,
}

/// How many jobs a command runs at once, in its builds and its test
/// executables: `--jobs`, else the variable [`build::JOBS`] where it is
/// set and not empty, else `None`, which leaves it to each. It is no
/// part of the toolchain's key or the build's, so that another number
/// builds nothing again.
fn chosen_jobs(option: Option<NonZeroUsize>, variable: Option<String>) -> Option<String> {
    option
        .map(|jobs| jobs.to_string())
        .or_else(|| variable.filter(|jobs| !jobs.is_empty()))
}

/// What the target wrote for a program, with its providers.
pub(super) struct Written {
    output: Output,
    providers: Providers,
}

/// The run information belonging to a successful program build.
pub(super) struct BuiltProgram {
    program: plan::Program,
    description: Description,
    reused: bool,
}

impl BuildSession {
    fn open(
        roots: &[SourcePath],
        keep: Option<&Path>,
        debug: bool,
        clean: bool,
        jobs: Option<NonZeroUsize>,
        interrupt: &Interrupt,
    ) -> Result<Self, String> {
        let cache = build::cache()?;
        let workspace = Workspace::open(keep, roots, &cache, debug)?;
        let previous = PreviousBuild::read(&workspace);
        let previous = if clean {
            clean::workspace(&workspace, previous.as_ref())?;
            None
        } else {
            previous
        };
        let hgraph = match sdk::chosen(debug) {
            Ok(hgraph) => hgraph,
            Err(reason) => {
                PreviousBuild::invalidate(&workspace, previous.as_ref())?;
                return Err(reason);
            }
        };
        if let Some(warning) = &hgraph.tag_mismatch {
            // Said on standard error so JSON build/debug output and test
            // summaries on standard output stay clean.
            eprintln!("hgl: {warning}");
        }
        let found = Toolchain::from_hgraph(hgraph, debug, interrupt);
        interrupt.check()?;
        let toolchain = match found {
            Ok(toolchain) => toolchain,
            Err(reason) => {
                PreviousBuild::invalidate(&workspace, previous.as_ref())?;
                return Err(reason);
            }
        };
        if debug {
            // Said before the build, which may fail. Standard output is
            // left to what a debugger's integration reads.
            eprintln!("hgl: {}", toolchain.hgraph().said());
        }
        let toolchain_key = toolchain.key();
        let jobs = chosen_jobs(jobs, std::env::var(build::JOBS).ok());
        Ok(Self {
            workspace,
            previous,
            toolchain,
            toolchain_key,
            cache,
            debug,
            jobs,
            files: Files::default(),
        })
    }

    pub(super) fn key(
        &mut self,
        sources: &ProgramSources,
        limits: LimitArgs,
        replacements: &Replacements<'_>,
    ) -> Result<String, String> {
        let key = Files::of(&sources.trees).and_then(|files| {
            self.files = files;
            stamp::key(
                &sources.files,
                providers::roots(&sources.trees),
                &self.files,
                limits,
                &self.toolchain_key,
                &self.cache,
                self.debug,
                replacements,
            )
        });
        if key.is_err() {
            self.begin()?;
        }
        key
    }

    fn reused(&mut self, key: &str, tests: Option<bool>) -> Option<BuiltProgram> {
        if !self
            .previous
            .as_ref()?
            .reusable(&self.workspace, key, tests)
        {
            return None;
        }
        let description = self.toolchain.prepared(&self.cache, &self.toolchain_key)?;
        progress::build_reused();
        Some(BuiltProgram {
            program: self.previous.take()?.stamp.program,
            description,
            reused: true,
        })
    }

    /// Withdraws the runnable stamp before checking or writing a new build.
    pub(super) fn begin(&self) -> Result<(), String> {
        PreviousBuild::invalidate(&self.workspace, self.previous.as_ref())
    }

    /// Exports compile commands from the manifest of this locked workspace.
    fn compile_commands(&self) -> Result<PathBuf, String> {
        let path = self.workspace.compile_commands(self.toolchain.ninja()?)?;
        Stamp::record_optional(&self.workspace, &["compile_commands.json"])?;
        Ok(path)
    }

    /// Writes the program and publishes its stamp after Ninja succeeds.
    fn finish_build(
        &self,
        key: &str,
        written: &Written,
        program: &plan::Program,
        interrupt: &Interrupt,
    ) -> Result<Description, String> {
        self.finish_native(key, written, program, interrupt, None)
    }

    fn finish_native(
        &self,
        key: &str,
        written: &Written,
        program: &plan::Program,
        interrupt: &Interrupt,
        debug_tests: Option<&BTreeSet<&str>>,
    ) -> Result<Description, String> {
        interrupt.check()?;
        let Written { output, providers } = written;
        providers.check_headers()?;
        let ninja = self.toolchain.ninja()?;
        let description = self.toolchain.prepare(
            &self.cache,
            &self.toolchain_key,
            self.jobs.as_deref(),
            interrupt,
        );
        interrupt.check()?;
        let description = description?;
        self.workspace.write(
            output,
            providers,
            &self.files,
            &description,
            program.tests.is_some(),
        )?;
        let debug_sources: Vec<String> = output
            .files
            .iter()
            .filter(|file| Path::new(&file.path).starts_with(DEBUG_SOURCES))
            .map(|file| file.path.clone())
            .collect();
        if !debug_sources.is_empty() {
            Stamp::record_previous_optional(&self.workspace, &debug_sources)?;
        }
        let previous = self.previous.as_ref().map(|previous| &previous.stamp);
        let jobs = self.jobs.as_deref();
        let artifacts = match debug_tests {
            Some(stems) => self
                .workspace
                .build_debug_tests(ninja, output, providers, stems, jobs, previous, interrupt),
            None => self.workspace.build_program(
                ninja,
                output,
                providers,
                program.tests.is_some(),
                jobs,
                previous,
                interrupt,
            ),
        };
        interrupt.check()?;
        let mut artifacts = artifacts?;
        // A reusable debug launch needs the sources from its line tables
        // as well as the executable.
        artifacts.extend(debug_sources);
        if self.toolchain.key() != self.toolchain_key {
            return Err("the C++ toolchain changed during the build".to_string());
        }
        if !self.files.unchanged()? {
            return Err("a provider's files changed during the build: build again".to_string());
        }
        let retained = debug_tests.and(previous);
        // Re-read `.hgl-previous-build.json` so compiler side products and
        // debug copies recorded during this build carry into the saved stamp.
        let history = PreviousBuild::read(&self.workspace);
        let stamp = Stamp::describe(
            &self.workspace,
            key,
            artifacts,
            program,
            debug_tests.is_some(),
            retained,
            history.as_ref().or(self.previous.as_ref()),
        )?;
        interrupt.finish()?;
        Stamp::save(&self.workspace, &stamp)?;
        Ok(description)
    }
}

/// Builds the executable cases on a miss and runs the selected cases.
fn test(arguments: &TestArgs, selection: &Selection, paths: Option<&[SourcePath]>) -> ExitCode {
    if let Some(directory) = arguments.debug_build.as_deref() {
        return debug_tests::run(arguments, directory, selection, paths);
    }
    let record = match arguments.record.as_deref().map(RecordFile::create) {
        None => None,
        Some(Ok(record)) => Some(record),
        Some(Err(reason)) => {
            eprintln!("hgl: {reason}");
            return ExitCode::from(super::EXIT_FAILED);
        }
    };
    let interrupt = match Interrupt::watch(None) {
        Ok(interrupt) => interrupt,
        Err(reason) => return commands::build_error(reason),
    };
    let (inputs, session) = match commands::BuildRequest::tests(arguments).start(paths, &interrupt)
    {
        Ok(commands::BuildStart::Hit(session, built)) => {
            let cases = built.program.tests.as_deref().unwrap_or_default();
            let ready = interrupt.finish();
            let run = ready
                .as_ref()
                .map(|()| (&session, &built.description))
                .map_err(String::as_str);
            return show_tests(cases, selection, run, record);
        }
        Ok(commands::BuildStart::Miss(inputs, session)) => (inputs, session),
        Err(status) => return status,
    };
    let super::Parsed {
        sources,
        files,
        diagnostics,
        trees,
        ..
    } = match super::parse_sources(&inputs, arguments.limits.limits(), None, true) {
        Ok(parsed) => parsed,
        Err(status) => return status,
    };
    let prepared = hgl_runner::prepare_all(&sources, &files, &diagnostics, selection);
    let Some(program) = prepared.program else {
        return super::print_report(&sources, &prepared.report);
    };
    let mut unwritten = Diagnostics::new();
    let file_name = |at: Location| sources.file(at.file).name().to_string();
    progress::begin(Phase::Lowering);
    // The lowered program holds every specialised body; it is dropped once
    // transpiled, before the native build starts.
    let kept = ProviderFiles {
        root: &|at: Location| providers::root(&trees, at),
        header: &providers::committed,
    };
    let output = {
        let lowered = hgl_lower::lower(
            &program,
            hgl_hgraph::CALLABLE_LIMITS,
            hgl_hgraph::RETURNING_PASSES,
            &mut unwritten,
        );
        hgl_hgraph::transpile(&lowered, &file_name, kept, &mut unwritten)
    };
    let providers = Providers::new(&output, &sources, &trees);
    let written = Written { output, providers };
    let output = &written.output;
    let program = plan::Program::new(output, Some(&prepared.report), &sources);
    let cases = program.tests.as_deref().unwrap_or_default();
    let chosen = match select_tests(cases, selection) {
        Ok(chosen) => chosen,
        Err(problems) => return super::print_problems(&sources, &problems),
    };
    if chosen.is_empty() {
        let shown = super::print_empty_test_selection(selection.source_files.is_some());
        return write_record(record, &[], shown);
    }
    if !chosen
        .iter()
        .any(|case| matches!(case.action, Action::Run(_)))
    {
        if arguments.keep.is_some()
            && !selection.rejections_only
            && let Ok((session, _)) = &session
            && interrupt.check().is_ok()
        {
            let _ = write(&output.files, &session.workspace.directory);
        }
        return print_cases(&chosen, Err("the target gave it no outcome"), record);
    }
    match session {
        Ok((session, key)) => match session.finish_build(&key, &written, &program, &interrupt) {
            Ok(description) => print_cases(&chosen, Ok((&session, &description)), record),
            Err(reason) => print_cases(&chosen, Err(&reason), record),
        },
        Err(reason) => print_cases(&chosen, Err(&reason), record),
    }
}

fn select_tests<'a>(
    cases: &'a [TestCase],
    selection: &Selection,
) -> Result<Vec<&'a TestCase>, Vec<hgl_runner::Problem>> {
    let names: Vec<_> = cases
        .iter()
        .filter(|case| matches!(case.selection, CaseSelection::Named { .. }))
        .map(|case| case.identity.as_str())
        .collect();
    let problems = selection.unknown(&names);
    if problems.is_empty() {
        Ok(cases
            .iter()
            .filter(|case| case.selected(selection))
            .collect())
    } else {
        Err(problems)
    }
}

fn show_tests(
    cases: &[TestCase],
    selection: &Selection,
    run: Result<(&BuildSession, &Description), &str>,
    record: Option<RecordFile>,
) -> ExitCode {
    match select_tests(cases, selection) {
        Ok(chosen) if chosen.is_empty() => {
            let shown = super::print_empty_test_selection(selection.source_files.is_some());
            write_record(record, &[], shown)
        }
        Ok(chosen) => print_cases(&chosen, run, record),
        Err(problems) => super::print_problems(&SourceMap::new(), &problems),
    }
}

/// Writes `tests` to the record, where one is kept, and gives the status of
/// the command, which is otherwise `status`.
fn write_record(
    record: Option<RecordFile>,
    tests: &[(&str, TestRecord)],
    status: ExitCode,
) -> ExitCode {
    match record.map(|record| record.write(tests)) {
        Some(Err(reason)) => {
            eprintln!("hgl: {reason}");
            ExitCode::from(super::EXIT_FAILED)
        }
        _ => status,
    }
}

/// Reports checked or unsupported cases and runs the built ones by host. The
/// record, where one is kept, has the executable ones in the same order.
fn print_cases(
    cases: &[&TestCase],
    run: Result<(&BuildSession, &Description), &str>,
    record: Option<RecordFile>,
) -> ExitCode {
    let mut recorded = BTreeMap::new();
    let mut outcomes: Vec<_> = cases
        .iter()
        .map(|case| match &case.action {
            Action::Checked(outcome) => outcome.clone(),
            Action::Run(_) => CaseOutcome::NotRun(
                run.as_ref()
                    .err()
                    .copied()
                    .unwrap_or("the target gave it no outcome")
                    .to_string(),
            ),
        })
        .collect();
    if let Ok((session, description)) = run {
        let mut shared = BTreeMap::new();
        let mut launches = Vec::new();
        for (slot, case) in cases.iter().enumerate() {
            if let Action::Run(test) = &case.action {
                let wanted = (slot, case.identity.as_str(), test);
                match test.timeout {
                    Some(limit) => launches.push(Launch {
                        stem: &test.stem,
                        tests: vec![wanted],
                        limit: Some(limit),
                    }),
                    None => shared
                        .entry(test.stem.as_str())
                        .or_insert_with(Vec::new)
                        .push(wanted),
                }
            }
        }
        launches.extend(shared.into_iter().map(|(stem, tests)| Launch {
            stem,
            tests,
            limit: None,
        }));
        let libraries = sdk::library_path(description);
        let runs = launches.iter().map(|launch| launch.tests.len()).sum();
        // A run with no executable case to launch has no testing phase,
        // as a cold run of the same selection has none.
        if runs > 0 {
            progress::begin_counted(Phase::Testing, runs);
        }
        let launched = launch_all(
            &session.workspace,
            &launches,
            libraries.as_ref(),
            session.jobs.as_deref(),
            record.is_some(),
        );
        recorded.extend(launched.records);
        for (slot, outcome) in launched.outcomes {
            outcomes[slot] = outcome;
        }
        if !launched.written.is_empty() {
            let paths: Vec<&str> = launched.written.iter().map(String::as_str).collect();
            let _ = Stamp::record_optional(&session.workspace, &paths);
        }
    }
    let outcomes: Vec<_> = cases
        .iter()
        .zip(outcomes)
        .map(|(case, outcome)| (case.identity.as_str(), case.kind, outcome))
        .collect();
    let shown = super::print_outcomes(&outcomes);
    let tests: Vec<_> = cases
        .iter()
        .enumerate()
        .filter(|(_, case)| case.kind == CaseKind::Executable)
        .map(|(slot, case)| {
            let test = recorded.remove(&slot).unwrap_or_default();
            (case.identity.as_str(), test)
        })
        .collect();
    write_record(record, &tests, shown)
}

/// One host run and the cases supplied to it.
struct Launch<'o> {
    stem: &'o str,
    tests: Vec<(usize, &'o str, &'o NativeTest)>,
    /// A time-limited case runs by itself (TST-17).
    limit: Option<Duration>,
}

/// What became of the tests of a launch or of several, each by its position
/// among those asked to run, and the results files written.
#[derive(Default)]
struct LaunchBatch {
    outcomes: Vec<(usize, CaseOutcome)>,
    /// Of the tests whose results were read.
    records: Vec<(usize, TestRecord)>,
    written: Vec<String>,
}

/// Runs each of `launches` in `workspace`, as many at once as `jobs`
/// says or the machine has cores, each with `libraries`, a variable and
/// its value, in its environment where there is one
/// (`sdk::library_path`), and gives what became of each test, by its
/// position among those asked to run. Each records its runs where
/// `recording`.
fn launch_all(
    workspace: &Workspace,
    launches: &[Launch],
    libraries: Option<&(&'static str, OsString)>,
    jobs: Option<&str>,
    recording: bool,
) -> LaunchBatch {
    let threads = jobs
        .and_then(|jobs| jobs.parse::<usize>().ok())
        .or_else(|| std::thread::available_parallelism().ok().map(usize::from))
        .unwrap_or(1)
        .clamp(1, launches.len().max(1));
    let next = AtomicUsize::new(0);
    // Each thread takes the next launch until none is left; a scope's
    // threads are joined before it ends.
    let ran: Vec<LaunchBatch> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut batch = LaunchBatch::default();
                    loop {
                        let taken = next.fetch_add(1, Ordering::Relaxed);
                        let Some(launch) = launches.get(taken) else {
                            break;
                        };
                        let launched = launch_one(workspace, launch, taken, libraries, recording);
                        // Only the cases that ran are counted, whether or
                        // not the launch started or ran to its end.
                        let ran = launched
                            .outcomes
                            .iter()
                            .filter(|(_, outcome)| !matches!(outcome, CaseOutcome::NotRun(_)))
                            .count();
                        progress::advance_by(Phase::Testing, ran);
                        batch.extend(launched);
                    }
                    batch
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });
    let mut combined = LaunchBatch::default();
    for part in ran {
        combined.extend(part);
    }
    combined
}

impl LaunchBatch {
    fn extend(&mut self, other: Self) {
        self.outcomes.extend(other.outcomes);
        self.records.extend(other.records);
        self.written.extend(other.written);
    }
}

/// Runs one executable, the `position`th of the runs, on its tests, with
/// `libraries` in its environment where there is one, and reads what
/// became of each, and what its runs published where `recording`, from the
/// results it writes.
fn launch_one(
    workspace: &Workspace,
    launch: &Launch,
    position: usize,
    libraries: Option<&(&'static str, OsString)>,
    recording: bool,
) -> LaunchBatch {
    let stem = launch.stem;
    let all = |reason: String| LaunchBatch {
        outcomes: launch
            .tests
            .iter()
            .map(|(slot, _, _)| (*slot, CaseOutcome::NotRun(reason.clone())))
            .collect(),
        ..LaunchBatch::default()
    };
    // A results file for each run, by its position among them.
    let relative = format!("results/{stem}.{position}.txt");
    let results = workspace
        .directory
        .join("results")
        .join(format!("{stem}.{position}.txt"));
    // What an earlier run recorded is not this run's.
    let cleared = match fs::remove_file(&results) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(format!(
            "{} could not be removed: {error}",
            results.display()
        )),
        _ => fs::create_dir_all(workspace.directory.join("results"))
            .map_err(|error| format!("{} could not be made: {error}", results.display())),
    };
    if let Err(reason) = cleared {
        return all(reason);
    }
    // `EXECUTABLE [--record] RESULTS NAME...`: the runtime library's test host
    // (`hglrt/host.h`).
    let executable = workspace.test_executable(stem);
    let mut command = Command::new(&executable);
    if let Some((variable, value)) = libraries {
        command.env(variable, value);
    }
    command
        .args(recording.then_some("--record"))
        .arg(&results)
        .args(launch.tests.iter().map(|(_, identity, _)| identity));
    let (finished, timed_out) = match finish(&mut command, launch.limit) {
        Ok(finished) => finished,
        Err(error) => {
            return all(format!(
                "{} could not be run: {error}",
                executable.display()
            ));
        }
    };
    let recorded = read_results(
        &fs::read_to_string(&results).unwrap_or_default(),
        launch.tests.len(),
    );
    let records = recorded
        .iter()
        .zip(&launch.tests)
        .map(|(recorded, (slot, _, test))| (*slot, TestRecord::of(recorded, test)));
    // TST-17: a test still running at its limit has failed.
    if let (true, Some(limit)) = (timed_out, launch.limit) {
        let said = format!(
            "timed out: it was still running after its limit of {}",
            seconds(limit)
        );
        return LaunchBatch {
            outcomes: launch
                .tests
                .iter()
                .map(|(slot, _, _)| (*slot, CaseOutcome::Failed(said.clone())))
                .collect(),
            records: records
                .map(|(slot, record)| (slot, record.timed_out()))
                .collect(),
            written: vec![relative],
        };
    }
    let printed = String::from_utf8_lossy(&finished.stderr);
    let last = printed
        .lines()
        .rev()
        .find(|line| !line.trim().is_empty())
        .unwrap_or("it printed no error");
    let stopped = format!("the executable stopped ({}): {last}", finished.status);
    let records = records.collect();
    let outcomes = recorded
        .into_iter()
        .zip(&launch.tests)
        .map(|(recorded, (slot, _, test))| {
            let outcome = match recorded.said {
                Some(Said::Passed) => CaseOutcome::Passed,
                Some(Said::Failed { line, message }) => {
                    match line.and_then(|line| test.statement(line)) {
                        Some(at) => CaseOutcome::Failed(format!("{at}: {message}")),
                        None => CaseOutcome::Failed(message),
                    }
                }
                Some(Said::Unloaded(reason)) => {
                    CaseOutcome::NotRun(format!("its executable could not run it: {reason}"))
                }
                None => {
                    let when = if recorded.started {
                        "while running"
                    } else {
                        "before"
                    };
                    CaseOutcome::NotRun(format!("{stopped} {when} this test"))
                }
            };
            (*slot, outcome)
        })
        .collect();
    LaunchBatch {
        outcomes,
        records,
        written: vec![relative],
    }
}

/// Runs `command` to its end, and gives what it printed and how it
/// ended; or, where `limit` is given and the run is still going when it
/// passes, ends it and says so. Only this run's own process is ended.
fn finish(
    command: &mut Command,
    limit: Option<Duration>,
) -> std::io::Result<(std::process::Output, bool)> {
    let Some(limit) = limit else {
        return command.output().map(|output| (output, false));
    };
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    // What it prints is read as it runs, so that it never waits on a
    // full pipe.
    let mut stderr = child.stderr.take().expect("piped above");
    let reader = std::thread::spawn(move || {
        let mut printed = Vec::new();
        let _ = stderr.read_to_end(&mut printed);
        printed
    });
    let deadline = Instant::now() + limit;
    let (status, timed_out) = loop {
        if let Some(status) = child.try_wait()? {
            break (status, false);
        }
        if Instant::now() >= deadline {
            // It may have ended by itself since.
            let _ = child.kill();
            break (child.wait()?, true);
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stderr = reader.join().unwrap_or_default();
    let output = std::process::Output {
        status,
        stdout: Vec::new(),
        stderr,
    };
    Ok((output, timed_out))
}

/// A time limit as a person reads it: `1m`, `90s`, `0.5s`.
fn seconds(limit: Duration) -> String {
    let seconds = limit.as_secs_f64();
    if seconds >= 60.0 && seconds % 60.0 == 0.0 {
        format!("{}m", (seconds / 60.0) as u64)
    } else {
        format!("{seconds}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_option_comes_before_the_variable_and_then_neither() {
        let four = NonZeroUsize::new(4);
        let variable = || Some("7".to_string());
        assert_eq!(chosen_jobs(four, variable()).as_deref(), Some("4"));
        assert_eq!(chosen_jobs(four, None).as_deref(), Some("4"));
        assert_eq!(chosen_jobs(None, variable()).as_deref(), Some("7"));
        assert_eq!(chosen_jobs(None, Some(String::new())), None);
        assert_eq!(chosen_jobs(None, None), None);
    }
}
