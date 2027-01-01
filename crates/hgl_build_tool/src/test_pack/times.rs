//! What each test program of a step used, and its slowest tests (#5286).
//!
//! The runner adds a program when it ends and prints the tables after the last
//! one. Nothing is kept for another run, and no time fails a run.
//!
//! The names, results and times of the tests come from the file that libtest
//! writes with `--logfile`. Nothing but the program's own results is in it. The
//! transcript cannot say that: with one thread libtest prints a test's name
//! before the test runs, and a harness that the test starts can print results
//! in between. The option is deprecated. Where a later Rust has dropped it,
//! each program ends with an error, as `tests/program_times.rs` then shows.
//!
//! `--report-time` also adds the time to the transcript: `test NAME ... ok
//! <1.234s>`. The readers of such a line in this repository want `ok` at its
//! end: `passed_name` in `list_checks.rs` and, with several threads,
//! `scripts/check-hgraph-sdk.sh`. So does the parser of the farm's tester. So
//! the step prints its log without the times. Only where that copy of the log
//! cannot be made does it print the first one, with the times: the tester then
//! misses that program's tests, and the exit code still decides the step.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Seek, Write};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use regex::{Regex, bytes};
use tempfile::NamedTempFile;

use super::{Program, order, runs_alone};

/// The tests that the second table names.
const SLOWEST: usize = 30;

/// An entry of libtest's file for a test that ran. The reason of a failure
/// stands before the name and can have several lines.
static ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?m)^(?:ok (?<passed>\S+)|.*?(?<failed>\S+)) <(?<time>[0-9]+\.[0-9]+)s>$").unwrap()
});

/// The end of a transcript's line that has a time.
static TIMED: LazyLock<bytes::Regex> =
    LazyLock::new(|| bytes::Regex::new(r"(ok|FAILED)( <([0-9]+\.[0-9]+)s>)$").unwrap());

/// The line with which a harness ends.
static SUMMARY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^test result: (?:ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed;").unwrap()
});

/// What libtest writes to standard error, with no end of line, before all else.
const DEPRECATED: &[u8] = b"warning: `--logfile` is deprecated";

/// The file for the results of a program, or none where it has no libtest that
/// reads options: a documentation test, or a bench with its own `main`.
pub(super) fn results_file(program: &Program) -> Option<NamedTempFile> {
    if matches!(program.kind.as_str(), "doc" | "bench") {
        return None;
    }
    NamedTempFile::new()
        .inspect_err(|error| eprintln!("{}: no test times: {error}", program.label))
        .ok()
}

/// The options that have libtest write its results with their times to `file`.
/// They need `RUSTC_BOOTSTRAP=1`, with which a stable libtest takes `-Z`.
pub(super) fn options(file: &NamedTempFile) -> [OsString; 5] {
    [
        "-Z".into(),
        "unstable-options".into(),
        "--report-time".into(),
        "--logfile".into(),
        file.path().into(),
    ]
}

/// The programs that have ended, from all lanes.
#[derive(Default)]
pub(super) struct Times(Mutex<Vec<Ended>>);

/// One program that has ended.
struct Ended {
    /// The crate's folder and the label that Cargo prints, as the order list has them.
    name: String,
    /// Whether the order list names it, or none where the list says nothing
    /// of it: a program that runs alone has no place in the queue.
    listed: Option<bool>,
    cpu: Duration,
    wall: Duration,
    threads: usize,
    tests: Tests,
}

/// The tests of a program that ran.
#[derive(Default)]
struct Tests {
    /// How many passed or failed, or none where nothing says it.
    ran: Option<usize>,
    /// Each that has a time.
    timed: Vec<Timed>,
}

/// A test that ran, from libtest's file.
#[derive(Debug, PartialEq)]
struct Timed {
    name: String,
    passed: bool,
    /// The wall seconds as libtest writes them.
    time: String,
}

impl Times {
    /// Add a program that has ended. Gives its transcript without the times,
    /// or as it was where that fails: measuring may not cost a result.
    pub(super) fn add(
        &self,
        program: &Program,
        threads: usize,
        cpu: Duration,
        wall: Duration,
        mut log: File,
        results: Option<NamedTempFile>,
    ) -> File {
        let tests = match read(&mut log, results, tempfile::tempfile) {
            Ok((plain, tests)) => {
                log = plain.unwrap_or(log);
                tests
            }
            Err(error) => {
                eprintln!("{}: no test times: {error}", program.label);
                Tests::default()
            }
        };
        self.0.lock().unwrap().push(Ended {
            name: format!("{} {}", program.crate_dir.display(), program.label),
            listed: (!runs_alone(program)).then(|| order::is_listed(program)),
            cpu,
            wall,
            threads,
            tests,
        });
        log
    }

    /// Print the programs by processor time and the slowest tests. With
    /// `whole`, name the programs in the wrong place of the order list too.
    pub(super) fn print(self, whole: bool, mut out: impl Write) -> io::Result<()> {
        let mut programs = self.0.into_inner().unwrap();
        programs.sort_by_key(|program| std::cmp::Reverse(program.cpu));
        let total: Duration = programs.iter().map(|program| program.cpu).sum();
        writeln!(
            out,
            "\nTest programs by processor time ({} programs, {:.3}s)",
            programs.len(),
            total.as_secs_f64()
        )?;
        writeln!(
            out,
            "{:>10} {:>10} {:>7} {:>6}  Program",
            "CPU s", "Wall s", "Threads", "Tests"
        )?;
        for program in &programs {
            writeln!(
                out,
                "{:>10.3} {:>10.3} {:>7} {:>6}  {}",
                program.cpu.as_secs_f64(),
                program.wall.as_secs_f64(),
                program.threads,
                program
                    .tests
                    .ran
                    .map_or_else(|| "-".to_owned(), |ran| ran.to_string()),
                program.name
            )?;
        }
        if whole {
            let queued = programs
                .iter()
                .filter_map(|p| Some((p.name.as_str(), p.listed?, p.cpu)));
            for note in order::misplaced(queued, total) {
                writeln!(out, "{note}")?;
            }
        }
        let mut tests: Vec<_> = programs
            .iter()
            .flat_map(|p| {
                p.tests.timed.iter().map(move |test| {
                    let wall: f64 = test.time.parse().expect("a decimal number");
                    (wall, &test.name, p)
                })
            })
            .collect();
        tests.sort_by(|a, b| b.0.total_cmp(&a.0));
        tests.truncate(SLOWEST);
        writeln!(
            out,
            "\nSlowest tests, at most {SLOWEST} (wall time on a shared host, not processor time)"
        )?;
        writeln!(out, "{:>10}  Test", "Wall s")?;
        for (wall, test, program) in tests {
            writeln!(out, "{wall:>10.3}  {test} ({})", program.name)?;
        }
        out.flush()
    }
}

/// The tests of a program, and its transcript without their times in the file
/// that `create` gives. A program without a file of results has no times in
/// its transcript, and its own summary counts its tests.
fn read(
    log: &mut File,
    results: Option<NamedTempFile>,
    create: impl FnOnce() -> io::Result<File>,
) -> io::Result<(Option<File>, Tests)> {
    log.rewind()?;
    let log = BufReader::new(log);
    let Some(results) = results else {
        let ran = total(log)?;
        let timed = Vec::new();
        return Ok((None, Tests { ran, timed }));
    };
    let timed = entries(&String::from_utf8_lossy(&fs::read(results.path())?));
    let mut plain = BufWriter::new(create()?);
    take_times(log, &mut plain, &timed)?;
    let ran = Some(timed.len());
    Ok((Some(plain.into_inner()?), Tests { ran, timed }))
}

/// The tests that passed or failed, by the last summary of a transcript. A
/// program that was cut has none.
fn total(log: impl BufRead) -> io::Result<Option<usize>> {
    let mut total = None;
    for line in log.split(b'\n') {
        if let Some(found) = SUMMARY.captures(&String::from_utf8_lossy(&line?)) {
            let count = |group: usize| found[group].parse::<usize>().ok();
            total = count(1)
                .zip(count(2))
                .map(|(passed, failed)| passed + failed);
        }
    }
    Ok(total)
}

/// The tests in libtest's file, in the order in which they ended. An ignored
/// one has no time.
fn entries(file: &str) -> Vec<Timed> {
    ENTRY
        .captures_iter(file)
        .filter_map(|entry| {
            let passed = entry.name("passed");
            Some(Timed {
                name: passed.or(entry.name("failed"))?.as_str().to_owned(),
                passed: passed.is_some(),
                time: entry["time"].to_owned(),
            })
        })
        .collect()
}

impl Timed {
    /// Whether this is the result, with its time, at the end of a line.
    fn has(&self, result: &[u8], time: &[u8]) -> bool {
        self.passed == (result == b"ok") && self.time.as_bytes() == time
    }

    /// Whether the line has the test's name as libtest prints it. What a child
    /// printed can stand before it, and ` - should panic` after it.
    fn is_named(&self, line: &[u8]) -> bool {
        let line = String::from_utf8_lossy(line);
        let name = format!("test {}", self.name);
        line.match_indices(&name).any(|(at, _)| {
            let rest = &line[at + name.len()..];
            rest.starts_with(" ... ") || rest.starts_with(" - ")
        })
    }
}

/// Copy a transcript without what the options of [`options`] add to it.
/// `timed` are the tests in the order in which their results are printed.
fn take_times(mut log: impl BufRead, mut plain: impl Write, mut timed: &[Timed]) -> io::Result<()> {
    let mut first = true;
    // Whether the next test to end has its name on a line before its result.
    let mut open = false;
    let mut line = Vec::new();
    while log.read_until(b'\n', &mut line)? != 0 {
        let end = line.strip_suffix(b"\n").unwrap_or(&line).len();
        let mut text = &line[..end];
        if first {
            text = text.strip_prefix(DEPRECATED).unwrap_or(text);
            first = false;
        }
        open =
            open || (text.starts_with(b"test ") && timed.first().is_some_and(|t| t.is_named(text)));
        if let Some(found) = TIMED.captures(text) {
            // A line of another harness has the name or the time of no test here.
            let ended = timed.iter().enumerate().position(|(at, test)| {
                test.has(&found[1], &found[3]) && ((at == 0 && open) || test.is_named(text))
            });
            if let Some(at) = ended {
                text = &text[..text.len() - found[2].len()];
                timed = &timed[at + 1..];
                open = false;
            }
        }
        plain.write_all(text)?;
        plain.write_all(&line[end..])?;
        line.clear();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list_checks::passed_name;
    use std::io::Read;

    fn test(name: &str, passed: bool, time: &str) -> Timed {
        Timed {
            name: name.into(),
            passed,
            time: time.into(),
        }
    }

    /// The transcript that is printed for the one of a program whose libtest
    /// wrote `results`.
    fn printed(log: &[u8], results: &str) -> Vec<u8> {
        let mut plain = Vec::new();
        take_times(log, &mut plain, &entries(results)).unwrap();
        plain
    }

    #[test]
    fn libtests_file_gives_each_test_that_ran() {
        let file = "ok a::b <0.001s>
ignored: pending ok c
ignored d
failed e <61.000s>
failed: panic did not contain expected string
      panic message: \"ok x\"
 expected substring: \"y\" f <2.500s>
";
        let expected = [
            test("a::b", true, "0.001"),
            test("e", false, "61.000"),
            test("f", false, "2.500"),
        ];
        assert_eq!(entries(file), expected);
    }

    /// The log that is printed has every other byte as it was.
    #[test]
    fn the_times_are_taken_out_of_the_transcript() {
        let log = b"warning: `--logfile` is deprecated
running 6 tests
test fast ... ok <0.001s>
test a::b - should panic ... ok <1.250s>
test slow has been running for over 60 seconds
test left ... ignored, pending ok <1.000s>
\xff ok <3.000s>
a child without an end of linetest c ... ok <0.002s>
test of a child ... ok <0.003s>
test broken ... FAILED <61.000s>

test result: FAILED. 3 passed; 1 failed; 1 ignored; finished in 61.00s
cut";
        let results = "ok fast <0.001s>
ok a::b <1.250s>
ignored: pending ok <1.000s> left
ok c <0.002s>
failed broken <61.000s>
";
        let expected = b"
running 6 tests
test fast ... ok
test a::b - should panic ... ok
test slow has been running for over 60 seconds
test left ... ignored, pending ok <1.000s>
\xff ok <3.000s>
a child without an end of linetest c ... ok
test of a child ... ok <0.003s>
test broken ... FAILED

test result: FAILED. 3 passed; 1 failed; 1 ignored; finished in 61.00s
cut";
        assert_eq!(printed(log, results), expected);
    }

    /// With one thread a harness that a test starts prints between the test's
    /// name and its result. It can split its own results, die without a
    /// summary, or leave the name of its test on the line. The last test of the
    /// program was cut.
    #[test]
    fn a_nested_harness_keeps_its_lines() {
        let log = b"running 6 tests
test outer ... running 2 tests
test inner ... child output
ok <0.500s>
test other ... ok <0.600s>
test result: ok. 2 passed; 0 failed; finished in 1.10s
ok <2.000s>
test died ... running 2 tests
test inner ... ok <0.700s>
FAILED <3.000s>
test killed ... running 1 test
test inner ... FAILED <4.000s>
test next ... ok <5.000s>
test last ... running 1 test
test inner ... ok <0.800s>
";
        let results = "ok outer <2.000s>
failed died <3.000s>
failed killed <4.000s>
ok next <5.000s>
";
        let mut expected = str::from_utf8(log).unwrap().to_owned();
        for seconds in 2..=5 {
            expected = expected.replace(&format!(" <{seconds}.000s>"), "");
        }
        assert_eq!(str::from_utf8(&printed(log, results)).unwrap(), expected);
    }

    /// Documentation tests have no file of results.
    #[test]
    fn a_program_without_times_is_counted_by_its_summary() {
        let log = b"test src/lib.rs - example (line 3) ... ok
test result: FAILED. 7 passed; 2 failed; 1 ignored; 0 measured
";
        assert_eq!(total(&log[..]).unwrap(), Some(9));
        assert_eq!(total(&log[..40]).unwrap(), None);
    }

    /// The parser of `check-lists` refuses a line with a time. It and any other
    /// reader of Cargo's output get the line without.
    #[test]
    fn a_reader_of_cargos_output_accepts_the_printed_line() {
        let raw = "test a::b ... ok <1.250s>";
        assert_eq!(passed_name(raw), None);
        let plain = printed(raw.as_bytes(), "ok a::b <1.250s>\n");
        assert_eq!(passed_name(str::from_utf8(&plain).unwrap()), Some("a::b"));
    }

    /// No file, or one that takes no byte: the first transcript is still whole.
    #[test]
    fn a_failed_copy_leaves_the_transcript() {
        let text = b"test a ... ok <1.250s>\n";
        let mut log = tempfile::tempfile().unwrap();
        log.write_all(text).unwrap();
        let source = NamedTempFile::new().unwrap();
        let results = || Some(NamedTempFile::new().unwrap());
        let none = || Err(io::Error::other("no space"));
        assert!(read(&mut log, results(), none).is_err());
        let read_only = || File::open(source.path());
        assert!(read(&mut log, results(), read_only).is_err());
        log.rewind().unwrap();
        let mut kept = Vec::new();
        log.read_to_end(&mut kept).unwrap();
        assert_eq!(kept, text);
    }
}
