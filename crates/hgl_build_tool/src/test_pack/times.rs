//! What each test program of a step used, and its slowest tests (#5286).
//!
//! The runner adds a program when it ends and prints the tables after the last
//! one. Nothing is kept for another run, and no time fails a run.
//!
//! libtest writes `test NAME ... ok <1.234s>` with `--report-time`. The readers
//! of such a line in this repository want `ok` at its end: `passed_name` in
//! `list_checks.rs` and, with several threads, `scripts/check-hgraph-sdk.sh`.
//! So does the parser of the farm's tester. So the step prints its log without
//! the times. Only where that copy of the log cannot be made does it print the
//! first one, with the times: the tester then misses that program's tests, and
//! the exit code still decides the step.
//!
//! A program with one thread is not asked for times ([`reports`]). libtest then
//! writes a test's name before the test runs, and the log does not say which of
//! the lines that follow are the test's and which its children's. The steps of
//! `tests.toml` give each program two threads or more.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Seek, Write};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use regex::bytes::Regex;

use super::{Program, order, runs_alone};

/// The tests that the second table names.
const SLOWEST: usize = 30;

/// What follows the name of a test that ran, with the time of `--report-time`.
static RESULT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:ok|FAILED)( <([0-9]+\.[0-9]+)s>)?$").unwrap());

/// Whether the program is asked for the time of each test. A documentation
/// test and a bench with its own `main` have no libtest that reads options.
pub(super) fn reports(program: &Program, threads: usize) -> bool {
    threads > 1 && !matches!(program.kind.as_str(), "doc" | "bench")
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

/// The tests that a transcript reports.
#[derive(Debug, Default, PartialEq)]
struct Tests {
    /// Those that passed or failed. An ignored one did not run.
    ran: usize,
    /// The name and the wall seconds of each that has a time.
    timed: Vec<(String, f64)>,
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
    ) -> File {
        let timed = reports(program, threads);
        let tests = match without_times(&mut log, timed, tempfile::tempfile) {
            Ok((plain, tests)) => {
                log = plain;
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
                program.tests.ran,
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
                p.tests
                    .timed
                    .iter()
                    .map(move |(test, wall)| (*wall, test, p))
            })
            .collect();
        tests.sort_by(|a, b| b.0.total_cmp(&a.0));
        tests.truncate(SLOWEST);
        writeln!(
            out,
            "\nSlowest tests, at most {SLOWEST} (wall time on a shared host, not processor time; \
             none for a program with one thread)"
        )?;
        writeln!(out, "{:>10}  Test", "Wall s")?;
        for (wall, test, program) in tests {
            writeln!(out, "{wall:>10.3}  {test} ({})", program.name)?;
        }
        out.flush()
    }
}

/// The transcript without the times, in the file that `create` gives.
fn without_times(
    log: &mut File,
    timed: bool,
    create: impl FnOnce() -> io::Result<File>,
) -> io::Result<(File, Tests)> {
    log.rewind()?;
    let mut plain = BufWriter::new(create()?);
    let tests = take_times(BufReader::new(log), &mut plain, timed)?;
    Ok((plain.into_inner()?, tests))
}

/// Copy a transcript without the times of its tests, and give them. `timed`
/// says that the program was asked for them: a line without one is then from
/// a harness that a test started.
fn take_times(mut log: impl BufRead, mut plain: impl Write, timed: bool) -> io::Result<Tests> {
    let mut tests = Tests::default();
    let mut line = Vec::new();
    while log.read_until(b'\n', &mut line)? != 0 {
        let end = line.strip_suffix(b"\n").unwrap_or(&line).len();
        let mut kept = end;
        if let Some((name, status)) = test_line(&line[..end])
            && let Some(result) = RESULT.captures(status)
            && result.get(1).is_some() == timed
        {
            tests.ran += 1;
            if let (Some(time), Some(seconds)) = (result.get(1), result.get(2)) {
                let seconds = str::from_utf8(seconds.as_bytes()).expect("ASCII digits");
                let seconds = seconds.parse().expect("a decimal number");
                tests.timed.push((name, seconds));
                kept -= time.len();
            }
        }
        plain.write_all(&line[..kept])?;
        plain.write_all(&line[end..])?;
        line.clear();
    }
    Ok(tests)
}

/// The test that a line of libtest begins with, and what follows its name.
fn test_line(line: &[u8]) -> Option<(String, &[u8])> {
    let rest = line.strip_prefix(b"test ")?;
    let end = rest.windows(5).position(|part| part == b" ... ")?;
    let name = String::from_utf8_lossy(&rest[..end]).into_owned();
    Some((name, &rest[end + 5..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list_checks::passed_name;
    use std::io::Read;

    /// Read `log`. Gives the log that is printed, and the tests.
    fn read(log: &[u8], timed: bool) -> (Vec<u8>, usize, Vec<(String, f64)>) {
        let mut plain = Vec::new();
        let tests = take_times(log, &mut plain, timed).unwrap();
        (plain, tests.ran, tests.timed)
    }

    fn named(timed: &[(&str, f64)]) -> Vec<(String, f64)> {
        timed
            .iter()
            .map(|&(name, s)| (name.to_owned(), s))
            .collect()
    }

    /// The log that is printed has every other byte as it was.
    #[test]
    fn the_times_are_taken_out_of_the_transcript() {
        let log = b"running 4 tests
test fast ... ok <0.001s>
test a::b - should panic ... ok <1.250s>
test slow has been running for over 60 seconds
test left ... ignored, pending ok
test other ... ignored, pending ok <1.000s>
\xff ok <3.000s>
test of a child ... ok
test broken ... FAILED <61.000s>

test result: FAILED. 2 passed; 1 failed; 2 ignored; finished in 61.00s
cut";
        let expected = b"running 4 tests
test fast ... ok
test a::b - should panic ... ok
test slow has been running for over 60 seconds
test left ... ignored, pending ok
test other ... ignored, pending ok <1.000s>
\xff ok <3.000s>
test of a child ... ok
test broken ... FAILED

test result: FAILED. 2 passed; 1 failed; 2 ignored; finished in 61.00s
cut";
        let (plain, ran, timed) = read(log, true);
        assert_eq!(plain, expected);
        assert_eq!(ran, 3);
        let expected = [
            ("fast", 0.001),
            ("a::b - should panic", 1.25),
            ("broken", 61.0),
        ];
        assert_eq!(timed, named(&expected));
    }

    #[test]
    fn tests_are_counted_where_no_time_was_asked_for() {
        let log = b"test src/lib.rs - example (line 3) ... ok
test src/lib.rs - other (line 9) ... FAILED
test src/lib.rs - left (line 12) ... ignored
";
        assert_eq!(read(log, false), (log.to_vec(), 2, Vec::new()));
    }

    /// The parser of `check-lists` refuses a line with a time. It and any other
    /// reader of Cargo's output get the line without.
    #[test]
    fn a_reader_of_cargos_output_accepts_the_printed_line() {
        let raw = "test a::b ... ok <1.250s>";
        assert_eq!(passed_name(raw), None);
        let (plain, ..) = read(raw.as_bytes(), true);
        assert_eq!(passed_name(str::from_utf8(&plain).unwrap()), Some("a::b"));
    }

    /// No file, or one that takes no byte: the first transcript is still whole.
    #[test]
    fn a_failed_copy_leaves_the_transcript() {
        let text = b"test a ... ok <1.250s>\n";
        let mut log = tempfile::tempfile().unwrap();
        log.write_all(text).unwrap();
        let source = tempfile::NamedTempFile::new().unwrap();
        let none = || Err(io::Error::other("no space"));
        assert!(without_times(&mut log, true, none).is_err());
        let read_only = || File::open(source.path());
        assert!(without_times(&mut log, true, read_only).is_err());
        log.rewind().unwrap();
        let mut kept = Vec::new();
        log.read_to_end(&mut kept).unwrap();
        assert_eq!(kept, text);
    }
}
