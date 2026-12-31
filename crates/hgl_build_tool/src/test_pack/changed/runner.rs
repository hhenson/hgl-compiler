//! Run the planned cases of `test-changed` on several workers (#4635). One
//! lock covers each launch and each error, so cases start in the order of the
//! queue, and none starts after an error. No output is written under it: a
//! worker writes the record of its case to a file, and the calling thread
//! prints the records in plan order.

use std::error::Error;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::mpsc::{Sender, channel};
use std::thread;

use tempfile::{NamedTempFile, TempPath};

use super::{Pack, PlannedCase, Program, Result};
use crate::test_pack::HarnessResult;

/// The deadline checks of the analyser count seconds, so no other case may
/// take the processor from them (#3220).
fn runs_alone(program: &Program, name: &str) -> bool {
    program.label == "tests/analyser/analyser_declarations.rs" && name.starts_with("total::")
}

/// What the workers share.
struct Schedule<'a, L> {
    plan: &'a [PlannedCase],
    programs: Vec<&'a Program>,
    launch: L,
    /// The cases still to start, and the threads that each may use.
    queue: std::vec::IntoIter<usize>,
    threads: usize,
    /// The first error of the runner itself. No case starts after it.
    error: Option<Box<dyn Error + Send + Sync>>,
}

impl<'a, L, R> Schedule<'a, L>
where
    L: FnMut(&'a Program, &'a str, usize) -> HarnessResult<Option<R>>,
{
    /// Start the next case, or give none for it once the deadline has passed.
    /// The caller holds the lock until the process runs.
    fn launch_next(&mut self) -> Option<(usize, Option<R>)> {
        if self.error.is_some() {
            return None;
        }
        let index = self.queue.next()?;
        let name = &self.plan[index].name;
        match (self.launch)(self.programs[index], name, self.threads) {
            Ok(running) => Some((index, running)),
            Err(error) => {
                self.fail(error);
                None
            }
        }
    }

    fn fail(&mut self, error: Box<dyn Error + Send + Sync>) {
        self.error.get_or_insert(error);
    }
}

/// A case that ended.
struct Ended {
    /// The file of its record. It has no open handle, as many can wait for one
    /// slow case. Dropping the path removes the file.
    record: Option<TempPath>,
    /// Its exit code, none if it was deferred, or that the runner failed.
    result: std::result::Result<Option<u8>, ()>,
}

/// Write a record to a file of its own.
fn keep(
    scratch: &Path,
    record: impl FnOnce(&mut File) -> HarnessResult<Option<u8>>,
) -> (Option<TempPath>, HarnessResult<Option<u8>>) {
    match NamedTempFile::new_in(scratch) {
        Ok(mut file) => {
            let result = record(file.as_file_mut());
            (Some(file.into_temp_path()), result)
        }
        Err(error) => (None, Err(error.into())),
    }
}

/// Prints the records in plan order, whichever case ends first.
struct Printer<'a, W> {
    plan: &'a [PlannedCase],
    programs: &'a [&'a Program],
    ended: Vec<Option<Ended>>,
    printed: usize,
    out: W,
    failed: bool,
    deferred_edits: Vec<String>,
}

impl<W: Write> Printer<'_, W> {
    /// Print each record that no longer waits for an earlier case. With
    /// `rest`, pass over the cases that never started.
    fn print(&mut self, rest: bool) -> io::Result<()> {
        while let Some(ended) = self.ended.get_mut(self.printed) {
            let Some(Ended { record, result }) = ended.take() else {
                if rest {
                    self.printed += 1;
                    continue;
                }
                break;
            };
            let PlannedCase { name, edited, .. } = &self.plan[self.printed];
            let label = &self.programs[self.printed].label;
            self.printed += 1;
            if let Some(record) = record {
                io::copy(&mut File::open(&record)?, &mut self.out)?;
            }
            match result {
                Ok(Some(code)) => self.failed |= code != 0,
                Ok(None) if *edited => self
                    .deferred_edits
                    .push(format!("Deferred (edited test): {label} {name}")),
                Ok(None) => writeln!(self.out, "Deferred: {label} {name}")?,
                Err(()) => {}
            }
        }
        self.out.flush()
    }
}

/// Run the cases with up to `jobs` workers. `launch` gets the threads that its
/// case may use, and gives none once the deadline has passed. What it starts
/// waits for the case, then gives any error of the wait and what writes the
/// record. Records wait in `scratch` until they are printed.
pub(super) fn run_cases<'a, W, L, R, E>(
    plan: &'a [PlannedCase],
    pack: &'a Pack,
    jobs: usize,
    scratch: &Path,
    out: W,
    launch: L,
) -> Result<(bool, Vec<String>)>
where
    W: Write,
    L: FnMut(&'a Program, &'a str, usize) -> HarnessResult<Option<R>> + Send,
    R: FnOnce() -> (HarnessResult<()>, E),
    E: FnOnce(&mut File) -> HarnessResult<Option<u8>>,
{
    let programs = plan
        .iter()
        .map(|case| pack.programs.get(case.program))
        .collect::<Option<Vec<_>>>()
        .ok_or("changed-test plan refers to a missing harness")?;
    // Edited cases start before the others, also where a case runs alone.
    let (alone, shared): (Vec<_>, Vec<_>) =
        (0..plan.len()).partition(|&index| runs_alone(programs[index], &plan[index].name));
    let (first, last): (Vec<_>, Vec<_>) = alone.into_iter().partition(|&index| plan[index].edited);
    let mut printer = Printer {
        plan,
        programs: &programs,
        ended: plan.iter().map(|_| None).collect(),
        printed: 0,
        out,
        failed: false,
        deferred_edits: Vec::new(),
    };
    let schedule = Mutex::new(Schedule {
        plan,
        programs: programs.clone(),
        launch,
        queue: Vec::new().into_iter(),
        threads: jobs,
        error: None,
    });
    let fail = |error| schedule.lock().unwrap().fail(error);
    let (sender, receiver) = channel();
    let work = |sender: &Sender<(usize, Ended)>| {
        loop {
            // The guard goes at the end of this statement, before the wait.
            let next = schedule.lock().unwrap().launch_next();
            let Some((index, running)) = next else {
                return;
            };
            let (record, result) = match running {
                None => (None, Ok(None)),
                Some(running) => {
                    let (waited, record) = running();
                    // Before the record, so that no case starts while it is written.
                    if let Err(error) = waited {
                        fail(error);
                    }
                    keep(scratch, record)
                }
            };
            let result = result.map_err(fail);
            // This fails only where the calling thread has panicked.
            let _ = sender.send((index, Ended { record, result }));
        }
    };
    // It owns the sender, so the records end when the last case has.
    let run = || {
        let sender = sender;
        for (cases, workers) in [(first, 1), (shared, jobs), (last, 1)] {
            let workers = workers.min(cases.len());
            if workers == 0 {
                continue;
            }
            {
                let mut schedule = schedule.lock().unwrap();
                schedule.threads = jobs / workers;
                schedule.queue = cases.into_iter();
            }
            // The scope returns when each of its workers has ended.
            thread::scope(|scope| {
                for _ in 0..workers {
                    scope.spawn(|| work(&sender));
                }
            });
        }
    };
    let mut printed = true;
    thread::scope(|scope| {
        scope.spawn(run);
        for (index, ended) in receiver {
            printer.ended[index] = Some(ended);
            if printed && let Err(error) = printer.print(false) {
                fail(error.into());
                printed = false;
            }
        }
    });
    if let Some(error) = schedule.into_inner().unwrap().error {
        if printed {
            printer.print(true)?;
        }
        return Err(error);
    }
    Ok((printer.failed, printer.deferred_edits))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::Receiver;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    const PAUSE: Duration = Duration::from_millis(100);
    const LIMIT: Duration = Duration::from_secs(60);

    /// A pack of an ordinary program and the one with the deadline checks.
    fn two_programs() -> Pack {
        let program = |label: &str| Program {
            crate_dir: PathBuf::from("crates/hgl_analyser"),
            kind: "test".into(),
            label: label.into(),
            path: PathBuf::new(),
        };
        Pack {
            kind: crate::test_pack::Kind::Full,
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

    /// The first case ends only once the second has, so the two overlap. The
    /// log has them in plan order all the same.
    #[test]
    fn two_cases_overlap_and_print_in_plan_order() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let plan = ["first", "second", "third"].map(|name| planned(0, name, name == "first"));
        let (ended, second) = channel();
        let second = Mutex::new(second);
        let (ended, second) = (&ended, &second);
        let mut log = Vec::new();
        let (failed, deferred_edits) = run_cases(
            &plan,
            &pack,
            2,
            scratch.path(),
            &mut log,
            |_, name, threads| {
                assert_eq!(threads, 1);
                Ok(Some(move || {
                    if name == "first" {
                        second.lock().unwrap().recv_timeout(LIMIT).unwrap();
                    }
                    (Ok(()), move |record: &mut File| {
                        writeln!(record, "ran {name}")?;
                        Ok(match name {
                            "first" => Some(0),
                            "second" => {
                                ended.send(())?;
                                Some(101)
                            }
                            _ => None,
                        })
                    })
                }))
            },
        )?;
        assert!(failed);
        assert!(deferred_edits.is_empty());
        assert_eq!(
            String::from_utf8(log)?,
            "ran first\nran second\nran third\nDeferred: calls third\n"
        );
        Ok(())
    }

    /// A slow start of the last edited case holds back the other worker.
    #[test]
    fn an_edited_case_has_started_before_an_unedited_one() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let plan = [planned(0, "edited", true), planned(0, "kept", false)];
        let mut started = Vec::new();
        run_cases(&plan, &pack, 2, scratch.path(), io::sink(), |_, name, _| {
            if name == "edited" {
                sleep(PAUSE);
            }
            started.push(name);
            Ok(Some(|| (Ok(()), |_: &mut File| Ok(Some(0)))))
        })?;
        assert_eq!(started, ["edited", "kept"]);
        Ok(())
    }

    /// The wait of `stopped` fails. While its record is still being written,
    /// the worker of `slow` becomes free, and starts nothing more.
    #[test]
    fn an_error_of_the_wait_keeps_the_order_and_starts_no_further_case() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let plan = ["slow", "stopped", "never"].map(|name| planned(0, name, false));
        let (recording, stopped) = channel();
        let stopped = Mutex::new(stopped);
        let (recording, stopped) = (&recording, &stopped);
        let mut log = Vec::new();
        let mut started = Vec::new();
        let result = run_cases(&plan, &pack, 2, scratch.path(), &mut log, |_, name, _| {
            started.push(name);
            Ok(Some(move || {
                let waited = if name == "slow" {
                    stopped.lock().unwrap().recv_timeout(LIMIT).unwrap();
                    Ok(())
                } else {
                    Err("the group did not exit".into())
                };
                (waited, move |record: &mut File| {
                    if name == "stopped" {
                        recording.send(())?;
                        sleep(PAUSE);
                    }
                    writeln!(record, "{name}")?;
                    Ok(Some(0))
                })
            }))
        });
        assert_eq!(result.unwrap_err().to_string(), "the group did not exit");
        assert_eq!(started, ["slow", "stopped"]);
        assert_eq!(log, b"slow\nstopped\n");
        Ok(())
    }

    /// Standard output that takes nothing until the case `last` has started.
    struct Blocked(Receiver<()>, Vec<u8>);

    impl Write for Blocked {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.1.is_empty() {
                self.0.recv_timeout(LIMIT).map_err(io::Error::other)?;
            }
            self.1.write(bytes)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// The record of `noisy` is written only once `next` has started, and
    /// printed only once `last` has.
    #[test]
    fn slow_output_holds_back_no_start() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let plan = ["noisy", "short", "next", "last"].map(|name| planned(0, name, false));
        let (next_started, next) = channel();
        let (last_started, last) = channel();
        let next = Mutex::new(next);
        let next = &next;
        let mut out = Blocked(last, Vec::new());
        run_cases(&plan, &pack, 2, scratch.path(), &mut out, |_, name, _| {
            match name {
                "next" => next_started.send(())?,
                "last" => last_started.send(())?,
                _ => {}
            }
            Ok(Some(move || {
                (Ok(()), move |record: &mut File| {
                    if name == "noisy" {
                        next.lock().unwrap().recv_timeout(LIMIT)?;
                    }
                    writeln!(record, "{name}")?;
                    Ok(Some(0))
                })
            }))
        })?;
        assert_eq!(String::from_utf8(out.1)?, "noisy\nshort\nnext\nlast\n");
        Ok(())
    }

    /// The file of the first record goes while the second case still runs.
    #[test]
    fn a_printed_record_leaves_no_file() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let files = || std::fs::read_dir(scratch.path()).unwrap().count();
        let files = &files;
        let plan = ["first", "second"].map(|name| planned(0, name, false));
        run_cases(&plan, &pack, 1, scratch.path(), io::sink(), |_, name, _| {
            Ok(Some(move || {
                let start = Instant::now();
                while name == "second" && files() != 0 {
                    assert!(start.elapsed() < LIMIT, "the first record is still there");
                    sleep(Duration::from_millis(5));
                }
                (Ok(()), move |record: &mut File| {
                    writeln!(record, "{name}")?;
                    assert_eq!(files(), 1);
                    Ok(Some(0))
                })
            }))
        })?;
        assert_eq!(files(), 0);
        Ok(())
    }

    /// #3220: a deadline check has the step to itself.
    #[test]
    fn deadline_checks_run_alone() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let plan = [
            planned(0, "a", true),
            planned(1, "total::edited", true),
            planned(1, "total::kept", false),
            planned(1, "declared::b", false),
            planned(0, "c", false),
        ];
        let running = AtomicUsize::new(0);
        let running = &running;
        let mut started = Vec::new();
        run_cases(
            &plan,
            &pack,
            3,
            scratch.path(),
            io::sink(),
            |_, name, threads| {
                let others = running.fetch_add(1, Ordering::SeqCst);
                if name.starts_with("total::") {
                    assert_eq!((others, threads), (0, 3));
                }
                started.push(name);
                Ok(Some(move || {
                    sleep(Duration::from_millis(5));
                    running.fetch_sub(1, Ordering::SeqCst);
                    (Ok(()), |_: &mut File| Ok(Some(0)))
                }))
            },
        )?;
        assert_eq!(
            started,
            ["total::edited", "a", "declared::b", "c", "total::kept"]
        );
        Ok(())
    }
}
