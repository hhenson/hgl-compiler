//! What each test program of a step used, and its slowest tests (#5286).
//!
//! The runner adds a program when it ends and prints the tables after the last
//! one. Nothing is kept for another run, and no time fails a run.

use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Seek, Write};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use regex::bytes::Regex;

use super::{Program, order, runs_alone};

/// The tests that the second table names.
const SLOWEST: usize = 30;

/// The end of a test's line, with the time that `--report-time` adds to it.
static RESULT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:ok|FAILED)( <([0-9]+\.[0-9]+)s>)?$").unwrap());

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
    /// so that whoever reads the step's log finds the lines that Cargo prints.
    pub(super) fn add(
        &self,
        program: &Program,
        threads: usize,
        cpu: Duration,
        wall: Duration,
        mut log: File,
    ) -> io::Result<File> {
        log.rewind()?;
        let mut plain = BufWriter::new(tempfile::tempfile()?);
        let tests = take_times(BufReader::new(log), &mut plain)?;
        self.0.lock().unwrap().push(Ended {
            name: format!("{} {}", program.crate_dir.display(), program.label),
            listed: (!runs_alone(program)).then(|| order::is_listed(program)),
            cpu,
            wall,
            threads,
            tests,
        });
        Ok(plain.into_inner()?)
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
            "\nSlowest tests, at most {SLOWEST} (wall time on a shared host, not processor time)"
        )?;
        writeln!(out, "{:>10}  Test", "Wall s")?;
        for (wall, test, program) in tests {
            writeln!(out, "{wall:>10.3}  {test} ({})", program.name)?;
        }
        out.flush()
    }
}

/// Copy a transcript without the times of its tests, and give them.
fn take_times(mut log: impl BufRead, mut plain: impl Write) -> io::Result<Tests> {
    let mut tests = Tests::default();
    // With one thread libtest prints the name before the test runs, so what a
    // child of the test prints can push the result to a later line.
    let mut open: Option<String> = None;
    let mut line = Vec::new();
    while log.read_until(b'\n', &mut line)? != 0 {
        let end = line.strip_suffix(b"\n").unwrap_or(&line).len();
        let named = test_name(&line[..end]);
        let starts = named.is_some();
        if starts {
            open = named;
        }
        let found = RESULT.captures(&line[..end]);
        // A result without a time counts only on the test's own line.
        if let Some(found) = found.filter(|found| starts || found.get(1).is_some())
            && let Some(name) = open.take()
        {
            tests.ran += 1;
            if let (Some(suffix), Some(seconds)) = (found.get(1), found.get(2)) {
                let seconds = str::from_utf8(seconds.as_bytes()).expect("ASCII digits");
                tests
                    .timed
                    .push((name, seconds.parse().expect("a decimal number")));
                plain.write_all(&line[..suffix.start()])?;
                plain.write_all(&line[end..])?;
                line.clear();
                continue;
            }
        }
        plain.write_all(&line)?;
        line.clear();
    }
    Ok(tests)
}

/// The test that a line of libtest begins with.
fn test_name(line: &[u8]) -> Option<String> {
    let rest = line.strip_prefix(b"test ")?;
    let end = rest.windows(5).position(|part| part == b" ... ")?;
    Some(String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// The log that is printed has every other byte as it was.
#[test]
fn the_times_are_taken_out_of_the_transcript() {
    let log = b"running 6 tests
test fast ... ok <0.001s>
test a::b - should panic ... ok <1.250s>
test slow has been running for over 60 seconds
test left ... ignored, nightly
test broken ... FAILED <61.000s>
test split ... \xff from a child
ok <2.000s>
ok <3.000s>
test src/lib.rs - example (line 3) ... ok

test result: FAILED. 4 passed; 1 failed; 1 ignored; finished in 61.00s
cut";
    let mut plain = Vec::new();
    let tests = take_times(&log[..], &mut plain).unwrap();
    assert_eq!(tests.ran, 5);
    let timed = [
        ("fast", 0.001),
        ("a::b - should panic", 1.25),
        ("broken", 61.0),
        ("split", 2.0),
    ];
    assert_eq!(tests.timed, timed.map(|(name, s)| (name.to_owned(), s)));
    let expected = b"running 6 tests
test fast ... ok
test a::b - should panic ... ok
test slow has been running for over 60 seconds
test left ... ignored, nightly
test broken ... FAILED
test split ... \xff from a child
ok
ok <3.000s>
test src/lib.rs - example (line 3) ... ok

test result: FAILED. 4 passed; 1 failed; 1 ignored; finished in 61.00s
cut";
    assert_eq!(plain, expected);
}
