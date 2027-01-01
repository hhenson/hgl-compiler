//! Run the planned cases of `test-changed` on several workers (#4635). One
//! lock orders planned launches and records runner errors. A worker writes
//! each batch transcript to a file, and the calling thread prints records
//! in plan order.

use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread;

use tempfile::{NamedTempFile, TempPath};

use super::{Group, Pack, PlannedCase, Program, Result};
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
    queue: std::vec::IntoIter<Vec<usize>>,
    threads: usize,
    /// The first error of the runner itself. No case starts after it.
    error: Option<Box<dyn Error + Send + Sync>>,
}

impl<'a, L, R> Schedule<'a, L>
where
    L: FnMut(&'a Program, Vec<&'a str>, usize, Group) -> HarnessResult<Option<R>>,
{
    /// Start the next case, or give none for it once the deadline has passed.
    /// The caller holds the lock until the process runs.
    fn launch_next(&mut self) -> Option<(Vec<usize>, Option<R>)> {
        if self.error.is_some() {
            return None;
        }
        let indices = self.queue.next()?;
        let running = self.start(&indices).ok()?;
        Some((indices, running))
    }

    /// Start planned work or a retry under the same stop-on-error lock.
    fn start(&mut self, indices: &[usize]) -> std::result::Result<Option<R>, ()> {
        let names = indices
            .iter()
            .map(|&index| self.plan[index].name.as_str())
            .collect();
        let first = indices[0];
        let group = self.plan[first].group;
        match (self.launch)(self.programs[first], names, self.threads, group) {
            Ok(running) => Ok(running),
            Err(error) => {
                self.fail(error);
                Err(())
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
    /// Its batch lost results before the deadline, and not every case of the
    /// batch then passed alone. Set on the first case of the batch.
    crashed: bool,
}

/// Write a record to a file of its own.
fn keep<T>(
    scratch: &Path,
    record: impl FnOnce(&mut File) -> HarnessResult<T>,
) -> (Option<TempPath>, HarnessResult<T>) {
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
    /// How many cases have no result, as the limit came first.
    without_result: usize,
    /// How many of them are of the third group, by crate.
    not_run: BTreeMap<&'a Path, usize>,
}

impl<W: Write> Printer<'_, W> {
    /// Print each record that no longer waits for an earlier case. With
    /// `rest`, pass over the cases that never started.
    fn print(&mut self, rest: bool) -> io::Result<()> {
        while let Some(ended) = self.ended.get_mut(self.printed) {
            let Some(Ended {
                record,
                result,
                crashed,
            }) = ended.take()
            else {
                if rest {
                    self.printed += 1;
                    continue;
                }
                break;
            };
            let PlannedCase { name, group, .. } = &self.plan[self.printed];
            let Program {
                label, crate_dir, ..
            } = self.programs[self.printed];
            self.printed += 1;
            if let Some(record) = record {
                io::copy(&mut File::open(&record)?, &mut self.out)?;
            }
            self.failed |= crashed;
            match result {
                Ok(Some(code)) => self.failed |= code != 0,
                Ok(None) => {
                    self.without_result += 1;
                    match group {
                        Group::Edited => self
                            .deferred_edits
                            .push(format!("Deferred (edited test): {label} {name}")),
                        Group::File => writeln!(self.out, "Deferred: {label} {name}")?,
                        Group::Crate(_) => *self.not_run.entry(crate_dir).or_default() += 1,
                    }
                }
                Err(()) => {}
            }
        }
        self.out.flush()
    }

    /// Count the cases with a result, and those of the third group that the
    /// limit left over. Give whether the step fails, and the deferred edits. A
    /// planned case without a result fails it (#5598). The `not_run` cases
    /// failed without running, so they do not count as run.
    fn finish(mut self, not_run: usize) -> io::Result<(bool, Vec<String>)> {
        for (krate, count) in self.not_run {
            let krate = krate.file_name().unwrap_or_default().display();
            writeln!(
                self.out,
                "Not run before the step limit: {count} tests of {krate}"
            )?;
        }
        let planned = self.plan.len();
        let missing = self.without_result;
        writeln!(
            self.out,
            "Ran {} of {planned} planned Rust tests",
            planned - missing - not_run
        )?;
        if not_run != 0 {
            writeln!(
                self.out,
                "error: planned tests whose program did not start or did not report them: {not_run}"
            )?;
        }
        if missing != 0 {
            writeln!(
                self.out,
                "error: planned tests without a result at the step limit: {missing}"
            )?;
        }
        Ok((self.failed || missing != 0, self.deferred_edits))
    }
}

/// Keep launch order and the boundaries of the groups, and of the distances
/// in the third one, as libtest orders the cases of a process by name. Bound each process's share
/// of the deadline and leave multiple batches available to the workers.
fn batches(
    indices: Vec<usize>,
    plan: &[PlannedCase],
    programs: &[&Program],
    jobs: usize,
) -> Vec<Vec<usize>> {
    // Cases of the analyser can take seconds each, its unit tests too. Slow
    // ones are neighbours by name, so a large batch holds many (#5901).
    const MAX_ANALYSER_CASES: usize = 8;
    // The unit tests of any other crate are short and many (#5287).
    const MAX_CRATE_CASES: usize = 64;
    let groups = indices.chunk_by(|&left, &right| {
        plan[left].program == plan[right].program && plan[left].group == plan[right].group
    });
    let mut batches = Vec::new();
    for group in groups {
        let size = if programs[group[0]].crate_dir == Path::new("crates/hgl_analyser") {
            group.len().div_ceil(jobs).clamp(2, MAX_ANALYSER_CASES)
        } else if matches!(plan[group[0]].group, Group::Crate(_)) {
            group.len().div_ceil(jobs).clamp(2, MAX_CRATE_CASES)
        } else {
            1
        };
        batches.extend(group.chunks(size).map(<[usize]>::to_vec));
    }
    batches
}

/// Per-name results, and whether the process finished with all of them.
pub(super) struct BatchResult {
    pub(super) codes: Vec<Option<u8>>,
    /// The process did not finish with every result. A batch then needs
    /// individual retries, and a single case has not passed, also where it
    /// reported `ok` before the deadline stopped it.
    pub(super) retry: bool,
    /// How the process ended where it lost results by itself, and not because
    /// the deadline stopped it. The step then fails unless each case passes
    /// alone (#5484).
    pub(super) crash: Option<String>,
    /// False where a single case failed without running: its program did not
    /// start, or ended well without a result for it.
    pub(super) ran: bool,
}

impl From<Vec<Option<u8>>> for BatchResult {
    fn from(codes: Vec<Option<u8>>) -> Self {
        Self {
            codes,
            retry: false,
            crash: None,
            ran: true,
        }
    }
}

/// Run the cases with up to `jobs` workers. `launch` gets the threads that its
/// case may use, and gives none once the deadline has passed. What it starts
/// waits for the case, then gives any error of the wait and what writes the
/// record. Records wait in `scratch` until they are printed.
pub(super) fn run_batches<'a, W, L, R, E>(
    plan: &'a [PlannedCase],
    pack: &'a Pack,
    jobs: usize,
    scratch: &Path,
    out: W,
    launch: L,
) -> Result<(bool, Vec<String>)>
where
    W: Write,
    L: FnMut(&'a Program, Vec<&'a str>, usize, Group) -> HarnessResult<Option<R>> + Send,
    R: FnOnce() -> (HarnessResult<()>, E),
    E: FnOnce(&mut File) -> HarnessResult<BatchResult>,
{
    let programs = plan
        .iter()
        .map(|case| pack.programs.get(case.program))
        .collect::<Option<Vec<_>>>()
        .ok_or("changed-test plan refers to a missing harness")?;
    // Edited cases start before the others, also where a case runs alone.
    let (alone, shared): (Vec<_>, Vec<_>) =
        (0..plan.len()).partition(|&index| runs_alone(programs[index], &plan[index].name));
    let (first, last): (Vec<_>, Vec<_>) = alone
        .into_iter()
        .partition(|&index| plan[index].group == Group::Edited);
    // The third group waits until every case of the others has ended.
    let (shared, of_crates): (Vec<_>, Vec<_>) = shared
        .into_iter()
        .partition(|&index| plan[index].group <= Group::File);
    let mut printer = Printer {
        plan,
        programs: &programs,
        ended: plan.iter().map(|_| None).collect(),
        printed: 0,
        out,
        failed: false,
        deferred_edits: Vec::new(),
        without_result: 0,
        not_run: BTreeMap::new(),
    };
    let schedule = Mutex::new(Schedule {
        plan,
        programs: programs.clone(),
        launch,
        queue: Vec::new().into_iter(),
        threads: jobs,
        error: None,
    });
    // Cases that failed without running.
    let not_run = AtomicUsize::new(0);
    let fail = |error| schedule.lock().unwrap().fail(error);
    let (sender, receiver) = channel();
    let wait = |running: R| {
        let (waited, record) = running();
        if let Err(error) = waited {
            fail(error);
        }
        record
    };
    let work = |sender: &Sender<(usize, Ended)>| {
        loop {
            // Release the launch lock before waiting.
            let next = schedule.lock().unwrap().launch_next();
            let Some((indices, running)) = next else {
                return;
            };
            let (record, result) = match running {
                None => (None, Ok((vec![None; indices.len()], false))),
                Some(running) => {
                    // Reap the child even if opening the transcript fails.
                    let record = wait(running);
                    keep(scratch, |out| {
                        let BatchResult {
                            mut codes,
                            retry,
                            crash,
                            ran,
                        } = record(out)?;
                        if !ran {
                            not_run.fetch_add(1, Ordering::Relaxed);
                        }
                        if codes.len() != indices.len() {
                            return Err("changed-test batch has the wrong number of results".into());
                        }
                        let mut unproven: Vec<_> = indices
                            .iter()
                            .map(|&index| plan[index].name.as_str())
                            .collect();
                        if retry && indices.len() > 1 {
                            for (&index, code) in indices.iter().zip(&mut codes) {
                                let running = {
                                    let mut schedule = schedule.lock().unwrap();
                                    if schedule.error.is_some() {
                                        break;
                                    }
                                    schedule.start(&[index])
                                };
                                match running {
                                    Ok(Some(running)) => {
                                        let single = wait(running)(out)?;
                                        let [retried] = single.codes.as_slice() else {
                                            return Err("changed-test retry has the wrong number of results".into());
                                        };
                                        if *retried == Some(0) && !single.retry {
                                            unproven.retain(|&name| name != plan[index].name);
                                        }
                                        // A case with a result of the batch has run.
                                        if code.is_none() && !single.ran {
                                            not_run.fetch_add(1, Ordering::Relaxed);
                                        }
                                        // A deferred retry keeps the first result. An observed
                                        // failure remains a failure even if its retry passes.
                                        if !matches!(*code, Some(value) if value != 0) {
                                            *code = retried.or(*code);
                                        }
                                    }
                                    Ok(None) | Err(()) => break,
                                }
                            }
                        }
                        let crash = crash.filter(|_| !unproven.is_empty());
                        if let Some(crash) = &crash {
                            writeln!(
                                out,
                                "error: {}: a batch ended without all its results ({crash}), \
                                 and these cases did not pass alone: {}",
                                programs[indices[0]].label,
                                unproven.join(", ")
                            )?;
                        }
                        Ok((codes, crash.is_some()))
                    })
                }
            };
            let mut record = record;
            let (codes, mut crashed) = result.map_err(fail).unwrap_or_default();
            let mut results = codes.into_iter();
            for index in indices {
                // Keep the shared transcript with the first case in plan order.
                let ended = Ended {
                    record: record.take(),
                    result: results.next().ok_or(()),
                    crashed: std::mem::take(&mut crashed),
                };
                let _ = sender.send((index, ended));
            }
        }
    };
    // It owns the sender, so the records end when the last case has.
    let run = || {
        let sender = sender;
        let singles = |cases: Vec<_>| cases.into_iter().map(|index| vec![index]).collect();
        let mut shared = batches(shared, plan, &programs, jobs);
        // An edited batch can still have retries after its process ends.
        // Finish that phase before allowing an unedited case to start.
        let edited = if shared
            .iter()
            .any(|batch| batch.len() > 1 && plan[batch[0]].group == Group::Edited)
        {
            let boundary = shared.partition_point(|batch| plan[batch[0]].group == Group::Edited);
            shared.drain(..boundary).collect()
        } else {
            Vec::new()
        };
        for (cases, workers) in [
            (singles(first), 1),
            (edited, jobs),
            (shared, jobs),
            (singles(last), 1),
            (batches(of_crates, plan, &programs, jobs), jobs),
        ] {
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
    Ok(printer.finish(not_run.into_inner())?)
}

/// Adapt the single-case scheduler fixtures to the batch interface.
#[cfg(test)]
pub(super) fn run_cases<'a, W, L, R, E>(
    plan: &'a [PlannedCase],
    pack: &'a Pack,
    jobs: usize,
    scratch: &Path,
    out: W,
    mut launch: L,
) -> Result<(bool, Vec<String>)>
where
    W: Write,
    L: FnMut(&'a Program, &'a str, usize) -> HarnessResult<Option<R>> + Send,
    R: FnOnce() -> (HarnessResult<()>, E),
    E: FnOnce(&mut File) -> HarnessResult<Option<u8>>,
{
    run_batches(
        plan,
        pack,
        jobs,
        scratch,
        out,
        |program, names, threads, _| {
            assert_eq!(names.len(), 1);
            Ok(launch(program, names[0], threads)?.map(|running| {
                move || {
                    let (waited, record) = running();
                    (waited, move |out: &mut File| Ok(vec![record(out)?].into()))
                }
            }))
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::sync::mpsc::Receiver;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    const PAUSE: Duration = Duration::from_millis(100);
    const LIMIT: Duration = Duration::from_secs(60);

    /// A pack of an ordinary program and the one with the deadline checks.
    fn two_programs() -> Pack {
        let program = |label: &str| Program {
            crate_dir: PathBuf::from("crates/example"),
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
            group: if edited { Group::Edited } else { Group::File },
        }
    }

    #[test]
    fn analyser_batches_keep_edit_priority_and_deadline_checks_stay_alone() -> Result<()> {
        let mut pack = two_programs();
        for program in &mut pack.programs {
            program.crate_dir = "crates/hgl_analyser".into();
        }
        let plan = [
            planned(1, "total::edited", true),
            planned(0, "a", true),
            planned(0, "b", true),
            planned(0, "c", true),
            planned(0, "d", true),
            planned(0, "kept_a", false),
            planned(0, "kept_b", false),
            planned(1, "total::kept", false),
        ];
        let scratch = tempfile::tempdir()?;
        let mut launched = Vec::new();
        let (failed, deferred) = run_batches(
            &plan,
            &pack,
            2,
            scratch.path(),
            io::sink(),
            |_, names, threads, _| {
                if names[0].starts_with("total::") {
                    assert_eq!(threads, 2);
                    assert_eq!(names.len(), 1);
                }
                let count = names.len();
                launched.push(names);
                Ok(Some(move || {
                    (Ok(()), move |_: &mut File| Ok(vec![Some(0); count].into()))
                }))
            },
        )?;
        assert!(!failed);
        assert!(deferred.is_empty());
        assert_eq!(
            launched,
            [
                vec!["total::edited"],
                vec!["a", "b"],
                vec!["c", "d"],
                vec!["kept_a", "kept_b"],
                vec!["total::kept"],
            ]
        );
        Ok(())
    }

    fn of_crate(name: &str, distance: usize) -> PlannedCase {
        PlannedCase {
            program: 0,
            name: name.into(),
            group: Group::Crate(distance),
        }
    }

    /// #5287: the cases of the third group start once the others have ended,
    /// many to a process. Those that the limit leaves over are only counted.
    #[test]
    fn crate_cases_come_last_and_are_counted_at_the_limit() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let mut plan = vec![
            planned(0, "edited", true),
            planned(0, "kept", false),
            planned(1, "total::kept", false),
        ];
        plan.extend((0..150).map(|index| of_crate(&format!("near_{index}"), 0)));
        let ended = AtomicUsize::new(0);
        let ended = &ended;
        // Whether the limit comes, what each near case gives, and whether the
        // step fails.
        for (limited, code, fails) in [(true, 0, true), (false, 0, false), (false, 101, true)] {
            ended.store(0, Ordering::SeqCst);
            let mut sizes = Vec::new();
            let mut log = Vec::new();
            let (failed, deferred) = run_batches(
                &plan,
                &pack,
                2,
                scratch.path(),
                &mut log,
                |_, names, _, _| {
                    let near = names[0].starts_with("near_");
                    if near {
                        assert_eq!(ended.load(Ordering::SeqCst), 3);
                        sizes.push(names.len());
                        // The limit ends before the second batch.
                        if limited && sizes.len() > 1 {
                            return Ok(None);
                        }
                    }
                    let count = names.len();
                    Ok(Some(move || {
                        if !near {
                            sleep(Duration::from_millis(5));
                            ended.fetch_add(1, Ordering::SeqCst);
                        }
                        let code = if near { code } else { 0 };
                        (Ok(()), move |_: &mut File| {
                            Ok(vec![Some(code); count].into())
                        })
                    }))
                },
            )?;
            assert_eq!(failed, fails);
            assert_eq!(sizes, [64, 64, 22]);
            assert!(deferred.is_empty());
            let expected = if limited {
                "Not run before the step limit: 86 tests of example\n\
                 Ran 67 of 153 planned Rust tests\n\
                 error: planned tests without a result at the step limit: 86\n"
            } else {
                "Ran 153 of 153 planned Rust tests\n"
            };
            assert_eq!(String::from_utf8(log)?, expected);
        }
        Ok(())
    }

    /// #5901: slow unit tests of the analyser are neighbours by name. No batch
    /// takes more than eight, each planned case starts once, and the edited
    /// ones start first.
    #[test]
    fn adjacent_analyser_unit_cases_are_spread_over_small_batches() -> Result<()> {
        let mut pack = two_programs();
        pack.programs[0].crate_dir = "crates/hgl_analyser".into();
        let scratch = tempfile::tempdir()?;
        let mut plan = vec![
            planned(0, "edited_a", true),
            planned(0, "edited_b", true),
            planned(0, "kept", false),
        ];
        plan.extend((0..130).map(|index| of_crate(&format!("slow_{index:03}"), 0)));
        plan.extend((0..5).map(|index| of_crate(&format!("far_{index}"), usize::MAX)));
        for jobs in [4, 6] {
            let mut launched = Vec::new();
            let mut log = Vec::new();
            let (failed, deferred) = run_batches(
                &plan,
                &pack,
                jobs,
                scratch.path(),
                &mut log,
                |_, names, _, _| {
                    let count = names.len();
                    launched.push(names);
                    Ok(Some(move || {
                        (Ok(()), move |_: &mut File| Ok(vec![Some(0); count].into()))
                    }))
                },
            )?;
            assert!(!failed);
            assert!(deferred.is_empty());
            let sizes: Vec<_> = launched.iter().map(Vec::len).collect();
            let mut expected = vec![2, 1];
            expected.extend([8; 16]);
            expected.extend([2, 2, 2, 1]);
            assert_eq!(sizes, expected, "{jobs} jobs");
            // The launches follow the plan, so the edited cases are the first.
            let planned: Vec<_> = plan.iter().map(|case| case.name.as_str()).collect();
            assert_eq!(launched.concat(), planned, "{jobs} jobs");
            assert_eq!(
                String::from_utf8(log)?,
                "Ran 138 of 138 planned Rust tests\n"
            );
        }
        Ok(())
    }

    /// #5598: a program that did not start has run none of its cases. One with
    /// a result of its batch has run, also where its retry does not start.
    #[test]
    fn a_case_whose_program_did_not_start_is_not_counted_as_run() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let plan = [
            planned(0, "alone", true),
            of_crate("near::a", 0),
            of_crate("near::b", 0),
        ];
        let mut log = Vec::new();
        let (failed, _) = run_batches(
            &plan,
            &pack,
            1,
            scratch.path(),
            &mut log,
            |_, names, _, _| {
                let batch = names.len() > 1;
                Ok(Some(move || {
                    (Ok(()), move |_: &mut File| {
                        Ok(if batch {
                            BatchResult {
                                codes: vec![Some(0), None],
                                retry: true,
                                crash: None,
                                ran: true,
                            }
                        } else {
                            BatchResult {
                                codes: vec![Some(1)],
                                retry: true,
                                crash: None,
                                ran: false,
                            }
                        })
                    })
                }))
            },
        )?;
        assert!(failed);
        assert_eq!(
            String::from_utf8(log)?,
            "Ran 1 of 3 planned Rust tests\n\
             error: planned tests whose program did not start or did not report them: 2\n"
        );
        Ok(())
    }

    /// A batch of the third group that did not finish is retried one by one.
    #[test]
    fn an_incomplete_crate_batch_is_retried_case_by_case() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        // The far case is first by name, and has a process of its own.
        let plan = [
            of_crate("z::a", 0),
            of_crate("z::b", 0),
            of_crate("a::far", usize::MAX),
        ];
        let mut launched = Vec::new();
        let (failed, deferred) = run_batches(
            &plan,
            &pack,
            1,
            scratch.path(),
            io::sink(),
            |_, names, _, _| {
                let batch = names.len() > 1;
                launched.push(names);
                Ok(Some(move || {
                    (Ok(()), move |_: &mut File| {
                        Ok(if batch {
                            BatchResult {
                                codes: vec![None, None],
                                retry: true,
                                crash: None,
                                ran: true,
                            }
                        } else {
                            vec![Some(0)].into()
                        })
                    })
                }))
            },
        )?;
        assert!(!failed);
        assert!(deferred.is_empty());
        assert_eq!(
            launched,
            [
                vec!["z::a", "z::b"],
                vec!["z::a"],
                vec!["z::b"],
                vec!["a::far"]
            ]
        );
        Ok(())
    }

    #[test]
    fn edited_retries_precede_unedited_work_and_keep_a_failure_at_the_limit() -> Result<()> {
        let mut pack = two_programs();
        pack.programs[0].crate_dir = "crates/hgl_analyser".into();
        let plan = [
            planned(0, "failed", true),
            planned(0, "pending", true),
            planned(0, "kept", false),
        ];
        let scratch = tempfile::tempdir()?;
        let mut launched = Vec::new();
        let (failed, deferred) = run_batches(
            &plan,
            &pack,
            2,
            scratch.path(),
            io::sink(),
            |_, names, _, _| {
                launched.push(names.clone());
                if names == ["pending"] {
                    return Ok(None);
                }
                let batch = names.len() > 1;
                Ok(Some(move || {
                    (Ok(()), move |_: &mut File| {
                        Ok(if batch {
                            BatchResult {
                                codes: vec![Some(101), None],
                                retry: true,
                                crash: None,
                                ran: true,
                            }
                        } else {
                            vec![Some(0)].into()
                        })
                    })
                }))
            },
        )?;
        assert!(failed);
        assert_eq!(deferred, ["Deferred (edited test): calls pending"]);
        assert_eq!(
            launched,
            [
                vec!["failed", "pending"],
                vec!["failed"],
                vec!["pending"],
                vec!["kept"]
            ]
        );
        Ok(())
    }

    /// #5484: the retry of a crashed batch can meet the deadline before its
    /// start or while it runs. The crash then still fails the step.
    #[test]
    fn a_crashed_batch_fails_unless_each_case_passes_alone() -> Result<()> {
        let mut pack = two_programs();
        pack.programs[0].crate_dir = "crates/hgl_analyser".into();
        let scratch = tempfile::tempdir()?;
        let signal = Some("signal: 6");
        // What each retry gives, and whether its process finished.
        let unstarted = None;
        let passed = Some((Some(0), true));
        let crashed = Some((Some(134), false));
        let stopped = Some((None, false));
        let stopped_after_ok = Some((Some(0), false));
        // What the batch gave, how it ended and its retries. Then whether the
        // crash fails the step, and how many cases are deferred, which
        // fails it too.
        let lost = [None, None];
        let rows = [
            (lost, signal, [unstarted, unstarted], true, 2),
            (lost, signal, [stopped, unstarted], true, 2),
            (lost, signal, [passed, unstarted], true, 1),
            (lost, signal, [passed, stopped_after_ok], true, 0),
            (lost, signal, [passed, passed], false, 0),
            (lost, signal, [passed, crashed], true, 0),
            // Each case had passed when the process crashed at its end.
            ([Some(0), Some(0)], signal, [unstarted, unstarted], true, 0),
            // No crash: the deadline alone.
            (lost, None, [unstarted, unstarted], false, 2),
            (lost, None, [stopped, unstarted], false, 2),
            (lost, None, [passed, stopped_after_ok], false, 0),
        ];
        for group in [Group::Edited, Group::File, Group::Crate(0)] {
            let plan = ["a", "b"].map(|name| PlannedCase {
                program: 0,
                name: name.into(),
                group,
            });
            for (row, (codes, crash, retries, crashes, deferred)) in rows.into_iter().enumerate() {
                let mut log = Vec::new();
                let (failed, deferred_edits) = run_batches(
                    &plan,
                    &pack,
                    1,
                    scratch.path(),
                    &mut log,
                    |_, names, _, _| {
                        let result = if names.len() > 1 {
                            BatchResult {
                                codes: codes.to_vec(),
                                retry: true,
                                crash: crash.map(String::from),
                                ran: true,
                            }
                        } else {
                            match retries[usize::from(names[0] == "b")] {
                                Some((code, finished)) => BatchResult {
                                    codes: vec![code],
                                    retry: !finished,
                                    crash: None,
                                    ran: true,
                                },
                                None => return Ok(None),
                            }
                        };
                        Ok(Some(move || (Ok(()), move |_: &mut File| Ok(result))))
                    },
                )?;
                let log = String::from_utf8(log)?;
                assert_eq!(failed, crashes || deferred != 0, "row {row}: {log}");
                let named = log.matches("Deferred: calls ").count();
                let counted = log
                    .split_once("Not run before the step limit: ")
                    .and_then(|(_, line)| line.split(' ').next())
                    .map_or(Ok(0), str::parse::<usize>)?;
                let expected = match group {
                    Group::Edited => (deferred, 0, 0),
                    Group::File => (0, deferred, 0),
                    Group::Crate(_) => (0, 0, deferred),
                };
                assert_eq!(
                    (deferred_edits.len(), named, counted),
                    expected,
                    "row {row}: {log}"
                );
                assert_eq!(
                    log.contains("error: calls: a batch ended without all its results (signal: 6)"),
                    crashes,
                    "row {row}: {log}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn an_unfinished_single_case_is_not_started_again() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let plan = [planned(0, "only", true)];
        let mut starts = 0;
        let (failed, _) =
            run_batches(&plan, &pack, 1, scratch.path(), io::sink(), |_, _, _, _| {
                starts += 1;
                Ok(Some(|| {
                    (Ok(()), |_: &mut File| {
                        Ok(BatchResult {
                            codes: vec![Some(134)],
                            retry: true,
                            crash: None,
                            ran: true,
                        })
                    })
                }))
            })?;
        assert!(failed);
        assert_eq!(starts, 1);
        Ok(())
    }

    #[test]
    fn a_launched_case_is_waited_for_when_its_record_cannot_be_opened() -> Result<()> {
        let pack = two_programs();
        let scratch = tempfile::tempdir()?;
        let absent = scratch.path().join("absent");
        let plan = [planned(0, "first", true)];
        let waited = AtomicUsize::new(0);
        let result = run_cases(&plan, &pack, 1, &absent, io::sink(), |_, _, _| {
            Ok(Some(|| {
                waited.fetch_add(1, Ordering::SeqCst);
                (Ok(()), |_: &mut File| Ok(Some(0)))
            }))
        });
        assert!(result.is_err());
        assert_eq!(waited.load(Ordering::SeqCst), 1);
        Ok(())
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
            "ran first\nran second\nran third\nDeferred: calls third\n\
             Ran 2 of 3 planned Rust tests\n\
             error: planned tests without a result at the step limit: 1\n"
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
        assert_eq!(
            String::from_utf8(out.1)?,
            "noisy\nshort\nnext\nlast\nRan 4 of 4 planned Rust tests\n"
        );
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
