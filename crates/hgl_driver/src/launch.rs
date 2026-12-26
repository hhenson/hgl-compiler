//! Runs the built executables of tests, and reports what became of each
//! case: the end of `hgl test --target`, the same for every target.
//!
//! A driver builds the executables and says where they are ([`Host`]). Each is
//! started as `hglrt/host.h` has it, `EXECUTABLE [--record] RESULTS TEST...`,
//! once for all of its tests with no time limit, and once for each test with
//! one (TST-17). What it writes to `RESULTS` is read by [`crate::results`].

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::io::{ErrorKind, Read as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use hgl_runner::{CaseKind, CaseSelection, Selection};

use crate::EXIT_REJECTED;
use crate::case_outcome::CaseOutcome;
use crate::cases::{Action, NativeTest, TestCase};
use crate::progress::{self, Phase};
use crate::record::{RecordFile, TestRecord};
use crate::report::print_outcomes;
use crate::results::{Said, read_results_bytes};

/// A built program, as its tests are launched.
pub struct Host<'a> {
    /// The workspace. The results files go into its directory `results`.
    pub directory: &'a Path,
    /// The executable of the tests that were built under a stem
    /// ([`NativeTest::stem`]).
    pub executable: &'a (dyn Fn(&str) -> PathBuf + Sync),
    /// A variable of the executables' environment and its value, where they
    /// need one to find their libraries.
    pub libraries: Option<(&'static str, OsString)>,
    /// How many are run at once: as many as the machine has cores where it is
    /// not given.
    pub jobs: Option<&'a str>,
    /// Is told the results files that were written, relative to the workspace,
    /// where there are any.
    pub written: &'a (dyn Fn(&[&str]) + Sync),
}

/// The cases that `selection` takes, or its names that no case has (TST-15).
pub fn select_tests<'a>(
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

/// Writes `tests` to the record, where one is kept, and gives the status of
/// the command. A final record write error gives status 1, as documented
/// in `docs/architecture/runner.md`; otherwise the command keeps `status`.
pub fn write_record(
    record: Option<RecordFile>,
    tests: &[(&str, TestRecord)],
    status: ExitCode,
) -> ExitCode {
    match record.map(|record| record.write(tests)) {
        Some(Err(reason)) => {
            eprintln!("hgl: {reason}");
            ExitCode::from(EXIT_REJECTED)
        }
        _ => status,
    }
}

/// Reports checked or unsupported cases and runs the built ones by host. The
/// record, where one is kept, has the executable ones in the same order.
pub fn print_cases(
    cases: &[&TestCase],
    run: Result<&Host, &str>,
    record: Option<RecordFile>,
) -> ExitCode {
    print_cases_with_stop(cases, run, record, None)
}

/// Like [`print_cases`], with the command's interrupt handler able to stop
/// all the executables it launches.
pub fn print_cases_with_stop(
    cases: &[&TestCase],
    run: Result<&Host, &str>,
    record: Option<RecordFile>,
    stop: Option<&TestRuns>,
) -> ExitCode {
    let ran = collect_cases(cases, run, record.is_some(), record.as_ref(), stop);
    let (outcomes, records): (Vec<_>, Vec<_>) = cases
        .iter()
        .zip(ran)
        .map(|(case, (outcome, record))| {
            let name = case.identity.as_str();
            ((name, case.kind, outcome), (case.kind, (name, record)))
        })
        .unzip();
    let shown = print_outcomes(&outcomes);
    let tests: Vec<_> = records
        .into_iter()
        .filter(|(kind, _)| *kind == CaseKind::Executable)
        .map(|(_, test)| test)
        .collect();
    write_record(record, &tests, shown)
}

/// Runs the built ones of `cases`, or gives the reason in place of a host as
/// theirs, and gives the outcome of every case in the same order. The record of
/// each has its runs where `recording`.
pub fn run_cases(
    cases: &[&TestCase],
    run: Result<&Host, &str>,
    recording: bool,
) -> Vec<(CaseOutcome, TestRecord)> {
    collect_cases(cases, run, recording, None, None)
}

/// Runs the selected cases while protecting the caller's open record.
fn collect_cases(
    cases: &[&TestCase],
    run: Result<&Host, &str>,
    recording: bool,
    record: Option<&RecordFile>,
    stop: Option<&TestRuns>,
) -> Vec<(CaseOutcome, TestRecord)> {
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
    if let Ok(host) = run {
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
        let runs = launches.iter().map(|launch| launch.tests.len()).sum();
        // A run with no executable case to launch has no testing phase,
        // as a cold run of the same selection has none.
        if runs > 0 {
            progress::begin_counted(Phase::Testing, runs);
        }
        let launched = launch_all(host, &launches, recording, record, stop);
        recorded.extend(launched.records);
        for (slot, outcome) in launched.outcomes {
            outcomes[slot] = outcome;
        }
        if !launched.written.is_empty() {
            let paths: Vec<&str> = launched.written.iter().map(String::as_str).collect();
            (host.written)(&paths);
        }
    }
    outcomes
        .into_iter()
        .enumerate()
        .map(|(slot, outcome)| (outcome, recorded.remove(&slot).unwrap_or_default()))
        .collect()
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

/// Runs each of `launches` of `host`, as many at once as it says, and gives
/// what became of each test, by its position among those asked to run. Each
/// records its runs where `recording`.
fn launch_all(
    host: &Host,
    launches: &[Launch],
    recording: bool,
    record: Option<&RecordFile>,
    stop: Option<&TestRuns>,
) -> LaunchBatch {
    let threads = host
        .jobs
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
                        let launched = launch_one(host, launch, taken, recording, record, stop);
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
/// the host's libraries in its environment, and reads what became of each, and what its runs published where `recording`, from the
/// results it writes.
fn launch_one(
    host: &Host,
    launch: &Launch,
    position: usize,
    recording: bool,
    record: Option<&RecordFile>,
    stop: Option<&TestRuns>,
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
    let results = host
        .directory
        .join("results")
        .join(format!("{stem}.{position}.txt"));
    if let Some(record) = record {
        match record.shares_file_with(&results) {
            Ok(true) => {
                return all(format!(
                    "its results file {} is also the requested record",
                    results.display()
                ));
            }
            Err(error) if error.kind() != ErrorKind::NotFound => {
                return all(format!(
                    "its results file {} could not be checked against the requested record: {error}",
                    results.display()
                ));
            }
            _ => {}
        }
    }
    // What an earlier run recorded is not this run's.
    let cleared = match fs::remove_file(&results) {
        Err(error) if error.kind() != ErrorKind::NotFound => Err(format!(
            "{} could not be removed: {error}",
            results.display()
        )),
        _ => fs::create_dir_all(host.directory.join("results"))
            .map_err(|error| format!("{} could not be made: {error}", results.display())),
    };
    if let Err(reason) = cleared {
        return all(reason);
    }
    // `EXECUTABLE [--record] RESULTS NAME...`: the runtime library's test host
    // (`hglrt/host.h`).
    let executable = (host.executable)(stem);
    let mut command = Command::new(&executable);
    if let Some((variable, value)) = &host.libraries {
        command.env(variable, value);
    }
    command
        .args(recording.then_some("--record"))
        .arg(&results)
        .args(launch.tests.iter().map(|(_, identity, _)| identity));
    let (finished, timed_out) = match finish(&mut command, launch.limit, stop) {
        Ok(finished) => finished,
        Err(error) => {
            return all(format!(
                "{} could not be run: {error}",
                executable.display()
            ));
        }
    };
    let bytes = fs::read(&results);
    // A loader can exit before opening the file. An unreadable file can
    // still have been written.
    let written = (bytes.is_ok() || results.is_file())
        .then_some(relative)
        .into_iter()
        .collect();
    let recorded = read_results_bytes(&bytes.unwrap_or_default(), launch.tests.len());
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
            written,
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
        written,
    }
}

/// One command's test executables, shared with its interrupt handler.
/// A child enters under the same lock that guards a stop, and leaves
/// only once reaped.
#[derive(Clone, Default)]
pub struct TestRuns(Arc<Mutex<BTreeMap<u32, Child>>>);

impl TestRuns {
    fn lock(&self) -> MutexGuard<'_, BTreeMap<u32, Child>> {
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Stop every test and exit the interrupted command. Keep the lock
    /// through exit so workers can neither start another executable nor
    /// report a killed test and release the workspace early.
    pub fn stop(&self) -> ! {
        let mut running = self.lock();
        for child in running.values_mut() {
            let _ = child.kill();
        }
        for child in running.values_mut() {
            let _ = child.wait();
        }
        std::process::exit(130)
    }
}

/// Runs `command` to its end, and gives what it printed and how it
/// ended; or, where `limit` is given and the run is still going when it
/// passes, ends it and says so. Only this run's own process is ended.
fn finish(
    command: &mut Command,
    limit: Option<Duration>,
    stop: Option<&TestRuns>,
) -> std::io::Result<(std::process::Output, bool)> {
    if limit.is_none() && stop.is_none() {
        return command.output().map(|output| (output, false));
    }
    let runs = stop.cloned().unwrap_or_default();
    let mut running = runs.lock();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()?;
    let mut stderr = child.stderr.take().expect("piped above");
    let id = child.id();
    running.insert(id, child);
    drop(running);

    // Drain the pipe as it runs. With no deadline this worker can read
    // until EOF itself, so even a short test needn't wait a polling period.
    let mut read = move || {
        let mut printed = Vec::new();
        let _ = stderr.read_to_end(&mut printed);
        printed
    };
    let (reader, stderr) = if limit.is_some() {
        (Some(std::thread::spawn(read)), Vec::new())
    } else {
        (None, read())
    };
    // TST-17: start the clock after spawn and reader setup.
    let deadline = limit.map(|limit| Instant::now() + limit);
    let (status, timed_out) = loop {
        let mut running = runs.lock();
        let child = running.get_mut(&id).expect("registered until reaped");
        let ended = match child.try_wait() {
            Ok(Some(status)) => Ok((status, false)),
            Ok(None) if deadline.is_some_and(|deadline| Instant::now() >= deadline) => {
                // It may have ended by itself since.
                let _ = child.kill();
                child.wait().map(|status| (status, true))
            }
            Ok(None) => {
                drop(running);
                std::thread::sleep(Duration::from_millis(20));
                continue;
            }
            Err(error) => {
                // A failed poll must not leave a child behind at unlock.
                let _ = child.kill();
                let _ = child.wait();
                Err(error)
            }
        };
        running.remove(&id);
        break ended?;
    };
    let stderr = reader.map_or(stderr, |reader| reader.join().unwrap_or_default());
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
