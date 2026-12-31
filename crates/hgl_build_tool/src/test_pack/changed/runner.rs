//! Run the planned cases of `test-changed` on several workers (#4635). One
//! lock covers each launch and each end, so cases start in the order of the
//! queue, and none starts after an error. Records print in plan order.

use std::error::Error;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::sync::Mutex;

use super::{Pack, PlannedCase, Program, Result};
use crate::test_pack::HarnessResult;

/// The deadline checks of the analyser count seconds, so no other case may
/// take the processor from them (#3220).
fn runs_alone(program: &Program, name: &str) -> bool {
    program.label == "tests/analyser/analyser_declarations.rs" && name.starts_with("total::")
}

/// A case that ended and waits for an earlier one before it is printed.
struct Ended {
    /// Where the spool file holds its record.
    record: Range<u64>,
    /// Its exit code, none if it was deferred, or that the runner failed.
    result: std::result::Result<Option<u8>, ()>,
}

/// What the workers share.
struct Step<'a, W, L> {
    plan: &'a [PlannedCase],
    programs: Vec<&'a Program>,
    launch: L,
    /// The cases still to start, and the threads that each may use.
    queue: std::vec::IntoIter<usize>,
    threads: usize,
    ended: Vec<Option<Ended>>,
    /// Records wait on disk, so a noisy case does not use the step's memory.
    spool: File,
    printed: usize,
    out: W,
    failed: bool,
    deferred_edits: Vec<String>,
    /// The first error of the runner itself. No case starts after it.
    error: Option<Box<dyn Error + Send + Sync>>,
}

impl<'a, W, L, R> Step<'a, W, L>
where
    W: Write,
    L: FnMut(&'a Program, &'a str, usize) -> HarnessResult<Option<R>>,
{
    /// Start the next case. The caller holds the lock until its process runs.
    fn launch_next(&mut self) -> Option<(usize, R)> {
        while self.error.is_none() {
            let index = self.queue.next()?;
            let name = &self.plan[index].name;
            match (self.launch)(self.programs[index], name, self.threads) {
                Ok(Some(running)) => return Some((index, running)),
                Ok(None) => self.end(index, |_| Ok(None)),
                Err(error) => self.end(index, |_| Err(error)),
            }
        }
        None
    }

    fn end(&mut self, index: usize, record: impl FnOnce(&mut File) -> HarnessResult<Option<u8>>) {
        let kept = self
            .keep(index, record)
            .and_then(|()| Ok(self.print(false)?));
        if let Err(error) = kept {
            self.error.get_or_insert(error);
        }
    }

    /// Add the record to the spool file. It counts even where it ends in an error.
    fn keep(
        &mut self,
        index: usize,
        record: impl FnOnce(&mut File) -> HarnessResult<Option<u8>>,
    ) -> HarnessResult<()> {
        let start = self.spool.seek(SeekFrom::End(0))?;
        let result = record(&mut self.spool).map_err(|error| {
            self.error.get_or_insert(error);
        });
        let record = start..self.spool.stream_position()?;
        self.ended[index] = Some(Ended { record, result });
        Ok(())
    }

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
            self.spool.seek(SeekFrom::Start(record.start))?;
            let mut record = (&self.spool).take(record.end - record.start);
            io::copy(&mut record, &mut self.out)?;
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
/// waits for the case, then gives what writes the record.
pub(super) fn run_cases<'a, W, L, R, E>(
    plan: &'a [PlannedCase],
    pack: &'a Pack,
    jobs: usize,
    out: W,
    launch: L,
) -> Result<(bool, Vec<String>)>
where
    W: Write + Send,
    L: FnMut(&'a Program, &'a str, usize) -> HarnessResult<Option<R>> + Send,
    R: FnOnce() -> E,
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
    let step = Mutex::new(Step {
        plan,
        programs,
        launch,
        queue: Vec::new().into_iter(),
        threads: jobs,
        ended: plan.iter().map(|_| None).collect(),
        spool: tempfile::tempfile()?,
        printed: 0,
        out,
        failed: false,
        deferred_edits: Vec::new(),
        error: None,
    });
    let work = || {
        loop {
            // The guard goes at the end of this statement, before the wait.
            let next = step.lock().unwrap().launch_next();
            let Some((index, running)) = next else {
                return;
            };
            let record = running();
            step.lock().unwrap().end(index, record);
        }
    };
    for (cases, workers) in [(first, 1), (shared, jobs), (last, 1)] {
        let workers = workers.min(cases.len());
        if workers == 0 {
            continue;
        }
        {
            let mut step = step.lock().unwrap();
            step.threads = jobs / workers;
            step.queue = cases.into_iter();
        }
        // The scope returns when each of its workers has ended.
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(work);
            }
        });
    }
    let mut step = step.into_inner().unwrap();
    if step.error.is_some() {
        step.print(true)?;
    }
    match step.error {
        Some(error) => Err(error),
        None => Ok((step.failed, step.deferred_edits)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::channel;
    use std::thread::sleep;
    use std::time::Duration;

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
        let plan = ["first", "second", "third"].map(|name| planned(0, name, name == "first"));
        let (ended, second) = channel();
        let second = Mutex::new(second);
        let (ended, second) = (&ended, &second);
        let mut log = Vec::new();
        let (failed, deferred_edits) = run_cases(&plan, &pack, 2, &mut log, |_, name, threads| {
            assert_eq!(threads, 1);
            Ok(Some(move || {
                if name == "first" {
                    second.lock().unwrap().recv_timeout(LIMIT).unwrap();
                }
                move |record: &mut File| {
                    writeln!(record, "ran {name}")?;
                    Ok(match name {
                        "first" => Some(0),
                        "second" => {
                            ended.send(())?;
                            Some(101)
                        }
                        _ => None,
                    })
                }
            }))
        })?;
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
        let plan = [planned(0, "edited", true), planned(0, "kept", false)];
        let mut started = Vec::new();
        run_cases(&plan, &pack, 2, io::sink(), |_, name, _| {
            if name == "edited" {
                sleep(PAUSE);
            }
            started.push(name);
            Ok(Some(|| |_: &mut File| Ok(Some(0))))
        })?;
        assert_eq!(started, ["edited", "kept"]);
        Ok(())
    }

    /// The case before the one with the error ends while the error is being
    /// recorded. It prints first, and its worker starts nothing more.
    #[test]
    fn an_error_of_the_runner_keeps_the_order_and_starts_no_further_case() {
        let pack = two_programs();
        let plan = ["slow", "stopped", "never"].map(|name| planned(0, name, false));
        let (recording, stopped) = channel();
        let stopped = Mutex::new(stopped);
        let (recording, stopped) = (&recording, &stopped);
        let mut log = Vec::new();
        let mut started = Vec::new();
        let result = run_cases(&plan, &pack, 2, &mut log, |_, name, _| {
            started.push(name);
            Ok(Some(move || {
                if name == "slow" {
                    stopped.lock().unwrap().recv_timeout(LIMIT).unwrap();
                }
                move |record: &mut File| {
                    writeln!(record, "{name}")?;
                    if name == "stopped" {
                        recording.send(())?;
                        sleep(PAUSE);
                        return Err("tests interrupted".into());
                    }
                    Ok(Some(0))
                }
            }))
        });
        assert_eq!(result.unwrap_err().to_string(), "tests interrupted");
        assert_eq!(started, ["slow", "stopped"]);
        assert_eq!(log, b"slow\nstopped\n");
    }

    /// #3220: a deadline check has the step to itself.
    #[test]
    fn deadline_checks_run_alone() -> Result<()> {
        let pack = two_programs();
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
        run_cases(&plan, &pack, 3, io::sink(), |_, name, threads| {
            let others = running.fetch_add(1, Ordering::SeqCst);
            if name.starts_with("total::") {
                assert_eq!((others, threads), (0, 3));
            }
            started.push(name);
            Ok(Some(move || {
                sleep(Duration::from_millis(5));
                running.fetch_sub(1, Ordering::SeqCst);
                |_: &mut File| Ok(Some(0))
            }))
        })?;
        assert_eq!(
            started,
            ["total::edited", "a", "declared::b", "c", "total::kept"]
        );
        Ok(())
    }
}
