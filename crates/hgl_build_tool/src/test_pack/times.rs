//! What each test program of a step used, and its slowest tests (#5286).
//!
//! The runner adds a program when it ends and prints the tables after the last
//! one. Nothing is kept for another run, and no time fails a run.
//!
//! The times of the tests come from the file that libtest writes with
//! `--logfile`. Only the program's own tests are in it. The transcript cannot
//! say whose a result is: with one thread libtest prints a test's name before
//! the test runs, and a harness that the test starts can print results in
//! between. But the file has the message of a failure as it is, with any lines
//! in it. So a test counts where both have its name and its time.
//!
//! libtest ends with an error where it cannot write that file. The transcript
//! is a file of the same temporary directory, and libtest ends in the same way
//! where it cannot write that one. The option is deprecated. Where a later Rust
//! has dropped it, each program ends with an error, as
//! `tests/program_times.rs` then shows.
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
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::ops::Range;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use regex::{Regex, bytes};
use tempfile::NamedTempFile;

use super::{Program, order, runs_alone};

/// The tests that the second table names.
const SLOWEST: usize = 30;

/// The end of an entry in libtest's file for a test that ran. The message of a
/// failure stands before it, and a line of a message can look the same.
static ENTRY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?m)(\S+) <([0-9]+\.[0-9]+)s>$").unwrap());

/// The end of a transcript's line that has a time.
static TIMED: LazyLock<bytes::Regex> =
    LazyLock::new(|| bytes::Regex::new(r"(?:ok|FAILED)( <([0-9]+\.[0-9]+)s>)$").unwrap());

/// The name of a test, with ` - should panic` or the like, as libtest prints it.
static NAME: LazyLock<bytes::Regex> =
    LazyLock::new(|| bytes::Regex::new(r"^test (\S+)(?: - [a-z ]+)? \.\.\. ").unwrap());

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
#[derive(Clone, Debug, PartialEq)]
struct Timed {
    name: String,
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
    let mut log = BufReader::new(log);
    let Some(results) = results else {
        let ran = total(log)?;
        let timed = Vec::new();
        return Ok((None, Tests { ran, timed }));
    };
    let entries = entries(&String::from_utf8_lossy(&fs::read(results.path())?));
    let Found { cuts, timed, .. } = find(&mut log, &entries)?;
    log.rewind()?;
    let mut plain = BufWriter::new(create()?);
    copy_without(&mut log, &cuts, &mut plain)?;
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

/// What can be a test in libtest's file, in the order in which they ended. An
/// ignored one has no time.
fn entries(file: &str) -> Vec<Timed> {
    ENTRY
        .captures_iter(file)
        .map(|entry| Timed {
            name: entry[1].to_owned(),
            time: entry[2].to_owned(),
        })
        .collect()
}

/// What a transcript has of the tests in libtest's file.
#[derive(Default)]
struct Found {
    /// The parts of the transcript that the options of [`options`] added.
    cuts: Vec<Range<u64>>,
    /// The tests whose results are in it.
    timed: Vec<Timed>,
    /// The first entry after those that were found.
    next: usize,
    open: Option<Open>,
}

/// A test whose name was printed.
struct Open {
    name: String,
    /// The last line since then that can be its result: the time's place and
    /// the entry.
    result: Option<(Range<u64>, usize)>,
}

impl Found {
    /// The open test has ended. libtest prints nothing between its result and
    /// the next name, so the last line that fits is the result. A harness
    /// inside the test can have printed one with the same time before.
    fn close(&mut self, entries: &[Timed]) {
        if let Some((cut, at)) = self.open.take().and_then(|open| open.result) {
            self.cuts.push(cut);
            self.timed.push(entries[at].clone());
            self.next = at + 1;
        }
    }
}

/// Look in a transcript for the results of `entries`, which are in its order.
fn find(mut log: impl BufRead, entries: &[Timed]) -> io::Result<Found> {
    let mut found = Found::default();
    let mut begin = 0;
    let mut line = Vec::new();
    while log.read_until(b'\n', &mut line)? != 0 {
        let text = line.strip_suffix(b"\n").unwrap_or(&line);
        if begin == 0 && text.starts_with(DEPRECATED) {
            found.cuts.push(0..DEPRECATED.len() as u64);
        }
        let time = TIMED.captures(text);
        let mut whole = false;
        if let Some(name) = NAME.captures(text) {
            let result = name[0].len();
            let name = String::from_utf8_lossy(&name[1]);
            // Another harness can print names too.
            if entries[found.next..].iter().any(|test| test.name == name)
                && found.open.as_ref().is_none_or(|open| open.name != name)
            {
                found.close(entries);
                found.open = Some(Open {
                    name: name.into_owned(),
                    result: None,
                });
                whole = time
                    .as_ref()
                    .is_some_and(|time| time[0].len() == text.len() - result);
            }
        }
        if let Some(time) = time {
            let cut = text.len() - time[1].len()..text.len();
            let cut = begin + cut.start as u64..begin + cut.end as u64;
            let at = |fits: &dyn Fn(&Timed) -> bool| {
                let mut left = entries.iter().enumerate().skip(found.next);
                left.find(|(_, test)| test.time.as_bytes() == &time[2] && fits(test))
                    .map(|(at, _)| at)
            };
            let open = found.open.as_ref().map(|open| &open.name);
            if let Some(at) = at(&|test| Some(&test.name) == open) {
                if let Some(open) = &mut found.open {
                    open.result = Some((cut, at));
                }
            } else if let Some(at) = at(&|test| is_named(text, &test.name)) {
                // What a child printed without an end of line stands before it.
                found.close(entries);
                found.open = Some(Open {
                    name: entries[at].name.clone(),
                    result: Some((cut, at)),
                });
                whole = true;
            }
        }
        if whole {
            found.close(entries);
        }
        begin += line.len() as u64;
        line.clear();
    }
    found.close(entries);
    Ok(found)
}

/// Whether libtest's name of the test is anywhere in the line.
fn is_named(line: &[u8], name: &str) -> bool {
    let line = String::from_utf8_lossy(line);
    let name = format!("test {name}");
    line.match_indices(&name).any(|(at, _)| {
        let rest = &line[at + name.len()..];
        rest.starts_with(" ... ") || rest.starts_with(" - ")
    })
}

/// Copy a transcript without the parts in `cuts`.
fn copy_without(log: &mut impl Read, cuts: &[Range<u64>], mut plain: impl Write) -> io::Result<()> {
    let mut at = 0;
    for cut in cuts {
        io::copy(&mut log.by_ref().take(cut.start - at), &mut plain)?;
        io::copy(&mut log.by_ref().take(cut.end - cut.start), &mut io::sink())?;
        at = cut.end;
    }
    io::copy(log, &mut plain)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list_checks::passed_name;

    /// The transcript that is printed for the one of a program whose libtest
    /// wrote `results`, and its tests.
    fn printed(log: &[u8], results: &str) -> (Vec<u8>, Vec<Timed>) {
        let found = find(log, &entries(results)).unwrap();
        let mut plain = Vec::new();
        copy_without(&mut &*log, &found.cuts, &mut plain).unwrap();
        (plain, found.timed)
    }

    fn named(tests: &[(&str, &str)]) -> Vec<Timed> {
        let test = |&(name, time): &(&str, &str)| Timed {
            name: name.into(),
            time: time.into(),
        };
        tests.iter().map(test).collect()
    }

    /// A message of several lines stands before the name of a failed test. Its
    /// lines can look like the end of an entry, also with a real test's name.
    #[test]
    fn a_line_of_a_failure_message_is_no_test() {
        let results = "ok a <0.001s>
failed: panic did not contain expected string
 details phantom <900.000s>
 details c <800.000s>
ok b <2.500s>
ignored: pending ok d
ok c <0.002s>
";
        let log = b"test a ... ok <0.001s>
test b - should panic ... FAILED <2.500s>
test d ... ignored, pending ok
test c ... ok <0.002s>

failures:

---- b stdout ----
note: panic did not contain expected string
 details phantom <900.000s>
 details c <800.000s>
ok
";
        let (plain, tests) = printed(log, results);
        assert_eq!(
            tests,
            named(&[("a", "0.001"), ("b", "2.500"), ("c", "0.002")])
        );
        let expected = str::from_utf8(log)
            .unwrap()
            .replace(" <0.001s>", "")
            .replace(" <2.500s>", "")
            .replace(" <0.002s>", "");
        assert_eq!(str::from_utf8(&plain).unwrap(), expected);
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
        let (plain, tests) = printed(log, results);
        assert_eq!(plain, expected);
        let expected = [
            ("fast", "0.001"),
            ("a::b", "1.250"),
            ("c", "0.002"),
            ("broken", "61.000"),
        ];
        assert_eq!(tests, named(&expected));
    }

    /// With one thread a harness that a test starts prints between the test's
    /// name and its result. It can split its own results, die without a
    /// summary, or leave the name of its test on the line. It can also have a
    /// test with the time of the outer one. The last test of the program was cut.
    #[test]
    fn a_nested_harness_keeps_its_lines() {
        let log = b"running 7 tests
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
test same ... running 2 tests
test inner ... ok <6.000s>
test other ... child output
ok <6.000s>
test result: ok. 2 passed; 0 failed; finished in 6.00s
ok <6.000s>
test last ... running 1 test
test inner ... ok <0.800s>
";
        let results = "ok outer <2.000s>
failed died <3.000s>
failed killed <4.000s>
ok next <5.000s>
ok same <6.000s>
";
        let mut expected = str::from_utf8(log).unwrap().to_owned();
        for seconds in 2..=5 {
            expected = expected.replace(&format!(" <{seconds}.000s>"), "");
        }
        let (begin, end) = expected.rsplit_once("\nok <6.000s>\n").unwrap();
        let (plain, tests) = printed(log, results);
        assert_eq!(
            str::from_utf8(&plain).unwrap(),
            format!("{begin}\nok\n{end}")
        );
        let expected = [
            ("outer", "2.000"),
            ("died", "3.000"),
            ("killed", "4.000"),
            ("next", "5.000"),
            ("same", "6.000"),
        ];
        assert_eq!(tests, named(&expected));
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
        let (plain, _) = printed(raw.as_bytes(), "ok a::b <1.250s>\n");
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
