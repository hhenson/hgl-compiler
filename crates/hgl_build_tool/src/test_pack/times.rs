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

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufWriter, Read, Seek, Write};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use regex::bytes::Regex;

use super::{Program, order, runs_alone};

/// The tests that the second table names.
const SLOWEST: usize = 30;

/// The result of a test that ran, with the time that `--report-time` adds.
static TIMED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:ok|FAILED)( <([0-9]+\.[0-9]+)s>)$").unwrap());

/// The line with which a harness begins, also behind the name of the test
/// that started it.
static BEGINS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:^|[^a-z])running [0-9]+ tests?$").unwrap());

/// How a program writes the result of a test.
#[derive(Clone, Copy, PartialEq)]
enum Form {
    /// Without a time: documentation tests.
    Untimed,
    /// With a time, the name and the result in one line.
    Line,
    /// With a time and one thread. libtest then writes the name before the
    /// test runs, so what a child of the test prints comes before the result.
    Split,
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
        let form = match program.kind.as_str() {
            "doc" | "bench" => Form::Untimed,
            _ if threads == 1 => Form::Split,
            _ => Form::Line,
        };
        let tests = match without_times(&mut log, form, tempfile::tempfile) {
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
            "\nSlowest tests, at most {SLOWEST} (wall time on a shared host, not processor time)"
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
    form: Form,
    create: impl FnOnce() -> io::Result<File>,
) -> io::Result<(File, Tests)> {
    log.rewind()?;
    let mut plain = BufWriter::new(create()?);
    let mut text = Vec::new();
    log.read_to_end(&mut text)?;
    let tests = take_times(&text, &mut plain, form)?;
    Ok((plain.into_inner()?, tests))
}

/// Copy a transcript without the times of its tests, and give them.
fn take_times(log: &[u8], mut plain: impl Write, form: Form) -> io::Result<Tests> {
    let mut tests = Tests::default();
    // The test that runs, where its name stands alone ([`Form::Split`]).
    let mut open = None;
    let lines: Vec<_> = log.split_inclusive(|&byte| byte == b'\n').collect();
    let nested = nested(&lines);
    let mut next = 0;
    while let Some(line) = lines.get(next) {
        let end = line.strip_suffix(b"\n").unwrap_or(line).len();
        let time = time_of(&line[..end], form, &mut open, &mut tests);
        plain.write_all(&line[..time.unwrap_or(end)])?;
        plain.write_all(&line[end..])?;
        next += 1;
        // The results in a harness that the open test started are not its own.
        if open.is_some()
            && let Some(&summary) = nested.get(&(next - 1))
        {
            for line in &lines[next..=summary] {
                plain.write_all(line)?;
            }
            next = summary + 1;
        }
    }
    Ok(tests)
}

/// The harnesses that tests started, from the line of each one's beginning to
/// that of its summary. One that died has no summary and is left out: what
/// follows it is read as if it were not there.
fn nested(lines: &[&[u8]]) -> HashMap<usize, usize> {
    let mut pairs = HashMap::new();
    // The first beginning is that of the program itself.
    let mut own = true;
    let mut begun = Vec::new();
    let mut last = None;
    for (at, line) in lines.iter().enumerate() {
        if BEGINS.is_match(line.strip_suffix(b"\n").unwrap_or(line)) {
            if !own {
                begun.push(at);
            }
            own = false;
        } else if line.starts_with(b"test result: ") {
            last = begun.pop();
            if let Some(begin) = last {
                pairs.insert(begin, at);
            }
        }
    }
    // The last summary is the program's too. It found a harness that died.
    if let Some(begin) = last {
        pairs.remove(&begin);
    }
    pairs
}

/// Read one line. Gives where the time begins that ends it, if it is the
/// result of a test of this program.
fn time_of(line: &[u8], form: Form, open: &mut Option<String>, tests: &mut Tests) -> Option<usize> {
    let timed = TIMED.captures(line);
    // While a test is open the next time is its own, whatever stands before it:
    // a harness that died can leave the name of its test on the line.
    if open.is_none()
        && let Some((name, status)) = test_line(line)
    {
        // Nothing but the result after the name.
        let whole = match &timed {
            Some(timed) => timed.get(0)?.len() == status.len(),
            None => matches!(status, b"ok" | b"FAILED"),
        };
        if form == Form::Untimed {
            tests.ran += usize::from(whole);
            return None;
        }
        if status == b"ignored"
            || status.starts_with(b"ignored, ")
            // This program had the option, so such a line is a child's.
            || (whole && timed.is_none())
            || (!whole && form == Form::Line)
        {
            return None;
        }
        *open = Some(name);
    }
    let timed = timed?;
    let name = open.take()?;
    let seconds = str::from_utf8(timed.get(2)?.as_bytes()).ok()?;
    tests.ran += 1;
    tests.timed.push((name, seconds.parse().ok()?));
    Some(timed.get(1)?.start())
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

    /// Read `log`. Gives the log that is printed, and the tests.
    fn read(log: &[u8], form: Form) -> (Vec<u8>, usize, Vec<(String, f64)>) {
        let mut plain = Vec::new();
        let tests = take_times(log, &mut plain, form).unwrap();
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
        let (plain, ran, timed) = read(log, Form::Line);
        assert_eq!(plain, expected);
        assert_eq!(ran, 3);
        let expected = [
            ("fast", 0.001),
            ("a::b - should panic", 1.25),
            ("broken", 61.0),
        ];
        assert_eq!(timed, named(&expected));
    }

    /// With one thread a harness that a test starts writes between the test's
    /// name and its result. Its lines stay, and the outer test has its time.
    #[test]
    fn a_nested_harness_does_not_take_the_place_of_its_test() {
        let log = b"running 4 tests
test left ... ignored, nightly
test outer ... running 3 tests
test inner ... ok
test timed ... FAILED <0.500s>
test idle ... ignored
test result: FAILED. 1 passed; 1 failed; 1 ignored
ok <2.000s>
test joined ... no end of lineFAILED <3.000s>
test last ... ok <4.000s>

test result: ok. 3 passed; 0 failed; finished in 9.00s
";
        let expected = b"running 4 tests
test left ... ignored, nightly
test outer ... running 3 tests
test inner ... ok
test timed ... FAILED <0.500s>
test idle ... ignored
test result: FAILED. 1 passed; 1 failed; 1 ignored
ok
test joined ... no end of lineFAILED
test last ... ok

test result: ok. 3 passed; 0 failed; finished in 9.00s
";
        let (plain, ran, timed) = read(log, Form::Split);
        assert_eq!(plain, expected);
        assert_eq!(ran, 3);
        assert_eq!(
            timed,
            named(&[("outer", 2.0), ("joined", 3.0), ("last", 4.0)])
        );
    }

    /// The results of the nested harnesses are split as well.
    #[test]
    fn a_split_result_of_a_nested_harness_is_not_that_of_its_test() {
        let log = b"running 3 tests
test outer ... running 1 test
test inner ... child output
ok <0.500s>

test result: ok. 1 passed; 0 failed; finished in 0.50s
ok <2.000s>
test deep ... a child first

running 2 tests
test one ... running 1 test
test two ... more output
ok <0.100s>
test result: ok. 1 passed; 0 failed; finished in 0.10s
ok <0.200s>
test three ... ok <0.300s>
test result: ok. 2 passed; 0 failed; finished in 0.50s
FAILED <3.000s>
test last ... ok <4.000s>

test result: ok. 3 passed; 0 failed; finished in 9.00s
";
        let (plain, ran, timed) = read(log, Form::Split);
        let expected = str::from_utf8(log)
            .unwrap()
            .replace("ok <2.000s>", "ok")
            .replace("FAILED <3.000s>", "FAILED")
            .replace("ok <4.000s>", "ok");
        assert_eq!(str::from_utf8(&plain).unwrap(), expected);
        assert_eq!(ran, 3);
        assert_eq!(
            timed,
            named(&[("outer", 2.0), ("deep", 3.0), ("last", 4.0)])
        );
    }

    /// A harness that aborts or is killed prints no summary. Its test and those
    /// after it keep their times, also where a later harness ends well.
    #[test]
    fn a_nested_harness_that_died_hides_no_result() {
        let log = b"running 5 tests
test outer ... running 1 test
FAILED <2.000s>
test next ... ok <4.000s>
test cut ... running 2 tests
test one ... ok
test two ... FAILED <1.000s>
test well ... running 1 test
test inner ... child output
ok <0.500s>
test result: ok. 1 passed; 0 failed; finished in 0.50s
ok <3.000s>
test again ... running 1 test
test inner ... Aborted
FAILED <5.000s>

test result: FAILED. 2 passed; 3 failed; finished in 15.00s
";
        let (plain, ran, timed) = read(log, Form::Split);
        // Only the times of its own tests are whole seconds here.
        let mut expected = str::from_utf8(log).unwrap().to_owned();
        for seconds in 1..=5 {
            expected = expected.replace(&format!(" <{seconds}.000s>"), "");
        }
        assert_eq!(str::from_utf8(&plain).unwrap(), expected);
        assert_eq!(ran, 5);
        let expected = [
            ("outer", 2.0),
            ("next", 4.0),
            ("cut", 1.0),
            ("well", 3.0),
            ("again", 5.0),
        ];
        assert_eq!(timed, named(&expected));
    }

    #[test]
    fn documentation_tests_are_counted_without_a_time() {
        let log = b"test src/lib.rs - example (line 3) ... ok
test src/lib.rs - other (line 9) ... FAILED
test src/lib.rs - left (line 12) ... ignored
";
        assert_eq!(read(log, Form::Untimed), (log.to_vec(), 2, Vec::new()));
    }

    /// The parser of `check-lists` refuses a line with a time. It and any other
    /// reader of Cargo's output get the line without.
    #[test]
    fn a_reader_of_cargos_output_accepts_the_printed_line() {
        let raw = "test a::b ... ok <1.250s>";
        assert_eq!(passed_name(raw), None);
        let (plain, ..) = read(raw.as_bytes(), Form::Line);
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
        assert!(without_times(&mut log, Form::Line, none).is_err());
        let read_only = || File::open(source.path());
        assert!(without_times(&mut log, Form::Line, read_only).is_err());
        log.rewind().unwrap();
        let mut kept = Vec::new();
        log.read_to_end(&mut kept).unwrap();
        assert_eq!(kept, text);
    }
}
