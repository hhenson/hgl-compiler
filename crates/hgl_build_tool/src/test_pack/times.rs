//! What each test program of a step used, and its slowest tests (#5286).
//!
//! The runner adds a program when it ends and prints the tables after the last
//! one. Nothing is kept for another run, and no time fails a run.
//!
//! The times of the tests come from what libtest writes with `--logfile`. Only
//! the program's own tests are in it. The transcript cannot say whose a result
//! is: with one thread libtest prints a test's name before the test runs, and a
//! harness that the test starts can print results in between. But the file has
//! the message of a failure as it is, with any lines in it. So a test counts
//! where both have its name and its time.
//!
//! libtest ends with an error where it cannot write that file. So it is a named
//! pipe that the runner reads all the time: no full disk can end a program that
//! would have passed without the times. The option is deprecated. Where a later
//! Rust has dropped it, each program ends with an error, as
//! `tests/program_times.rs` then shows.
//!
//! `--report-time` also adds the time to the transcript: `test NAME ... ok
//! <1.234s>`. The readers of such a line in this repository want `ok` at its
//! end: `passed_name` in `list_checks.rs` and, with several threads,
//! `scripts/check-hgraph-sdk.sh`. So does the parser of the farm's tester. So
//! the step prints its log without the times. Only where that copy of the log
//! cannot be made does it print the first one, with the times: the tester then
//! misses that program's tests, and the exit code still decides the step.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Seek, Write};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::{LazyLock, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use nix::sys::stat::Mode;
use regex::{Regex, bytes};
use tempfile::TempDir;

use super::{Program, order};

/// The tests that the second table names.
const SLOWEST: usize = 30;

/// The end of an entry in libtest's file for a test that ran. The message of a
/// failure stands before it, and a line of a message can look the same.
static ENTRY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\S+) <([0-9]+\.[0-9]+)s>$").unwrap());

/// The end of a transcript's line that has a time.
static TIMED: LazyLock<bytes::Regex> =
    LazyLock::new(|| bytes::Regex::new(r"(ok|FAILED)( <([0-9]+\.[0-9]+)s>)$").unwrap());

/// The name of a test, with ` - should panic` or the like, as libtest prints it.
/// What a child printed without an end of line can stand before it.
static NAME: LazyLock<bytes::Regex> =
    LazyLock::new(|| bytes::Regex::new(r"test (\S+)(?: - [a-z ]+)? \.\.\. ").unwrap());

/// The line with which a harness ends.
static SUMMARY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^test result: (?:ok|FAILED)\. ([0-9]+) passed; ([0-9]+) failed; ([0-9]+) ignored;")
        .unwrap()
});

/// The line with which a harness begins.
static BANNER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^running ([0-9]+) tests?$").unwrap());

/// The same for a harness inside a test, which can begin behind other output.
static INNER_BANNER: LazyLock<bytes::Regex> =
    LazyLock::new(|| bytes::Regex::new(r"running ([0-9]+) tests?$").unwrap());

/// What libtest writes to standard error, with no end of line, before all else.
pub(super) const DEPRECATED: &[u8] = b"warning: `--logfile` is deprecated";

/// The named pipe that libtest takes for its file, and its reader.
pub(super) struct Results {
    directory: TempDir,
    /// Keeps the pipe open while the program runs, also where the program never
    /// opens it, and ends the reading.
    open: File,
    reader: JoinHandle<io::Result<Written>>,
}

impl Results {
    /// The pipe for a program, or none where it has no libtest that reads
    /// options: a documentation test, or a bench with its own `main`.
    pub(super) fn of(program: &Program) -> Option<Self> {
        if matches!(program.kind.as_str(), "doc" | "bench") {
            return None;
        }
        tempfile::tempdir()
            .and_then(Self::within)
            .inspect_err(|error| eprintln!("{}: no test times: {error}", program.label))
            .ok()
    }

    /// A pipe in a directory of its own.
    fn within(directory: TempDir) -> io::Result<Self> {
        let path = Self::path(&directory);
        let end = Self::last_line(&directory)?;
        nix::unistd::mkfifo(&path, Mode::S_IRUSR | Mode::S_IWUSR)?;
        // To open one end alone waits for the other one.
        let open = File::options().read(true).write(true).open(&path)?;
        let pipe = BufReader::new(File::open(&path)?);
        let lines = pipe
            .split(b'\n')
            .take_while(move |line| !line.as_ref().is_ok_and(|line| *line == end));
        let reader = thread::Builder::new().spawn(move || entries(lines))?;
        Ok(Self {
            directory,
            open,
            reader,
        })
    }

    fn path(directory: &TempDir) -> PathBuf {
        directory.path().join("results")
    }

    /// The line that ends the reading: the random name of the directory. Its
    /// whole path could have an end of line in it.
    fn last_line(directory: &TempDir) -> io::Result<Vec<u8>> {
        let name = directory.path().file_name();
        let name = name.ok_or_else(|| io::Error::other("a directory without a name"))?;
        Ok(name.as_encoded_bytes().to_vec())
    }

    /// The options that have libtest write its results with their times to the
    /// pipe. They need `RUSTC_BOOTSTRAP=1`, with which a stable libtest takes `-Z`.
    pub(super) fn options(&self) -> [OsString; 5] {
        [
            "-Z".into(),
            "unstable-options".into(),
            "--report-time".into(),
            "--logfile".into(),
            Self::path(&self.directory).into(),
        ]
    }

    /// What the program wrote. It has ended, so all of it is in the pipe before
    /// the line that ends the reading. The end of the pipe itself can be late: a
    /// process that the program left behind can still have it open.
    fn end(mut self) -> io::Result<Written> {
        let end = Self::last_line(&self.directory)?;
        self.open
            .write_all(&[b"\n".as_slice(), &end, b"\n"].concat())?;
        self.reader
            .join()
            .unwrap_or_else(|_| Err(io::Error::other("the reader of the results failed")))
    }
}

/// The programs that have ended, from all lanes.
#[derive(Default)]
pub(super) struct Times(Mutex<Vec<Ended>>);

/// One program that has ended.
struct Ended {
    /// The crate's folder and the label that Cargo prints, as the order list has them.
    name: String,
    /// Whether the order list names it.
    listed: bool,
    cpu: Duration,
    wall: Duration,
    threads: usize,
    tests: Tests,
}

/// What a program had and used.
pub(super) struct Used {
    pub(super) threads: usize,
    pub(super) cpu: Duration,
    pub(super) wall: Duration,
}

/// The tests of a program that ran.
#[derive(Default)]
struct Tests {
    /// How many passed or failed, or none where nothing says it.
    ran: Option<usize>,
    /// Each that has a time.
    timed: Vec<Timed>,
}

/// What libtest wrote to its file.
#[derive(Default)]
struct Written {
    /// What can be a test that ran, in the order in which they ended.
    tests: Vec<Timed>,
    /// The most tests that can have passed, failed and been ignored. A line of a
    /// message can look like an entry, so there can have been fewer.
    counts: [usize; 3],
    /// Whether libtest wrote any failure message whose lines can look like
    /// entries of their own.
    any_message: bool,
}

/// A test that ran, from libtest's file.
#[derive(Clone)]
struct Timed {
    name: String,
    /// The wall seconds as libtest writes them.
    time: String,
    outcome: Outcome,
}

/// What libtest's file says of the result of a test that ran.
#[derive(Clone, Copy)]
enum Outcome {
    Passed,
    Failed,
    /// It says `ok`, but after the message of a failure. The last line of such a
    /// message can begin with that too. [`Places::failed`] can tell.
    Unknown,
}

impl Times {
    /// Add a program that has ended, with its exit code if it has one. Gives its transcript without the times,
    /// or as it was where that fails: measuring may not cost a result.
    pub(super) fn add(
        &self,
        program: &Program,
        used: Used,
        code: Option<i32>,
        mut log: File,
        results: Option<Results>,
    ) -> File {
        let written = results.map(Results::end).transpose();
        // libtest's own codes, for no failed test and for some.
        let exited = matches!(code, Some(0 | 101));
        let found = written.and_then(|written| read(&mut log, written, exited, tempfile::tempfile));
        let tests = match found {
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
            listed: order::is_listed(program),
            cpu: used.cpu,
            wall: used.wall,
            threads: used.threads,
            tests,
        });
        log
    }

    /// How many programs have ended. One that could not start is not among them.
    pub(super) fn count(&self) -> usize {
        self.0.lock().unwrap().len()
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
            let queued = programs.iter().map(|p| (p.name.as_str(), p.listed, p.cpu));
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
/// that `create` gives. A program of which libtest has `written` nothing has no
/// times in its transcript, and its own summary counts its tests.
fn read(
    log: &mut File,
    written: Option<Written>,
    exited: bool,
    create: impl FnOnce() -> io::Result<File>,
) -> io::Result<(Option<File>, Tests)> {
    log.rewind()?;
    let mut log = BufReader::new(log);
    let Some(written) = written else {
        let ran = total(log)?;
        let timed = Vec::new();
        return Ok((None, Tests { ran, timed }));
    };
    let Found { cuts, timed, ran } = find(&mut log, &written, exited)?;
    log.rewind()?;
    let mut plain = BufWriter::new(create()?);
    copy_without(&mut log, &cuts, &mut plain)?;
    let ran = Some(ran);
    Ok((Some(plain.into_inner()?), Tests { ran, timed }))
}

/// The tests that passed or failed, by the last summary of a transcript. A
/// program that was cut has none.
fn total(log: impl BufRead) -> io::Result<Option<usize>> {
    let mut total = None;
    for line in log.split(b'\n') {
        if let Some([passed, failed, _]) = summary(&line?) {
            total = Some(passed + failed);
        }
    }
    Ok(total)
}

/// How many tests passed, failed and were ignored, where the line is a harness's
/// summary. Any child can print such a line, so one whose sum is no number is none.
fn summary(line: &[u8]) -> Option<[usize; 3]> {
    let line = String::from_utf8_lossy(line);
    let found = SUMMARY.captures(&line)?;
    let count = |group: usize| found[group].parse::<usize>().ok();
    let counts = [count(1)?, count(2)?, count(3)?];
    counts
        .iter()
        .try_fold(0_usize, |sum, n| sum.checked_add(*n))?;
    Some(counts)
}

/// How many tests a harness runs, where the line is its first.
fn banner(line: &[u8]) -> Option<usize> {
    let line = str::from_utf8(line).ok()?;
    BANNER.captures(line)?[1].parse().ok()
}

/// Read libtest's file. An ignored test has no time.
fn entries(lines: impl Iterator<Item = io::Result<Vec<u8>>>) -> io::Result<Written> {
    let mut written = Written::default();
    // Whether the lines are of a failure's message, which goes on at least to a
    // line that can end the entry.
    let mut message = false;
    for line in lines {
        let line = line?;
        if !message {
            for (count, begin) in written.counts.iter_mut().zip(["ok ", "failed", "ignored"]) {
                *count += usize::from(line.starts_with(begin.as_bytes()));
            }
            message = line.starts_with(b"failed: ");
            written.any_message |= message;
        }
        if let Some(entry) = ENTRY.captures(&String::from_utf8_lossy(&line)) {
            let outcome = match line.starts_with(b"ok ") {
                true if message => Outcome::Failed,
                true if written.any_message => Outcome::Unknown,
                true => Outcome::Passed,
                false => Outcome::Failed,
            };
            written.tests.push(Timed {
                name: entry[1].to_owned(),
                time: entry[2].to_owned(),
                outcome,
            });
            message = false;
        }
    }
    Ok(written)
}

/// What a transcript has of the tests in libtest's file.
struct Found {
    /// The parts of the transcript that the options of [`Results::options`] added.
    cuts: Vec<Range<u64>>,
    /// The tests whose results are in it.
    timed: Vec<Timed>,
    /// How many passed or failed: by the summary of a whole program, as other
    /// output can have split a result, and else those in `timed`.
    ran: usize,
}

/// Where a transcript has what can belong to the tests in libtest's file. All
/// places are in ascending order.
struct Places<'a> {
    /// Of each test's name.
    names: HashMap<&'a str, Vec<u64>>,
    /// Of each time, where it ends the line of a result that fits the [`Outcome`]
    /// at this place.
    times: [HashMap<&'a str, Vec<u64>>; 3],
    /// Each heading of the output of tests that a harness prints at its end.
    outputs: Vec<Heading<'a>>,
    /// The tests that are listed right under the last heading.
    listed: Vec<&'a str>,
    /// Of the name of a test that a cut program did not end.
    unfinished: Option<u64>,
    /// How many tests the first harness in it runs: the program's own.
    running: Option<usize>,
    /// The counts of its last line with text, where that is a harness's summary.
    summary: Option<[usize; 3]>,
    /// Whether it begins with [`DEPRECATED`].
    warned: bool,
    /// The tests that failed, where the program is whole and lists them. A harness
    /// has that list under its last heading.
    failed: Option<Vec<&'a str>>,
    /// Byte spans of harnesses inside a test that ran to their summary, sorted
    /// and disjoint, by [`InnerHarnesses`].
    inner: Vec<Range<u64>>,
}

/// The line `failures:` or `successes:` of a harness.
struct Heading<'a> {
    at: u64,
    /// The test whose output is the first under it, if libtest's file has it.
    first: Option<&'a str>,
    /// Whether a harness inside a test printed it, by [`InnerHarnesses`].
    inner: bool,
}

/// One harness that began and has no summary yet.
struct StartedHarness {
    /// How many tests its banner says it runs.
    tests: usize,
    /// How many headings came before it.
    headings: usize,
    /// Where its `running N tests` banner starts in the transcript.
    start: u64,
}

/// The harnesses that began and have no summary yet. The first is the program's
/// own.
#[derive(Default)]
struct InnerHarnesses(Vec<StartedHarness>);

impl InnerHarnesses {
    /// A line with text starting at `begin`, after `headings`. `before` has the
    /// counts and start offset of the line with text before it, if that is a
    /// summary. The last summary of a whole program is its own, and no such line
    /// follows it.
    fn line(
        &mut self,
        text: &[u8],
        begin: u64,
        before: Option<([usize; 3], u64)>,
        headings: &mut [Heading],
        spans: &mut Vec<Range<u64>>,
    ) {
        // A harness that died has no summary. So the one that ended is the last
        // with as many tests, and those that began after it died. One with a
        // failed test has printed two headings: of the output and of the list.
        // A harness that died inside that output began after the first of them.
        if let Some((counts @ [_, failed, _], end)) = before
            && let ran = counts.iter().sum::<usize>()
            && let own = if failed == 0 { 0 } else { 2 }
            && let Some(at) = self
                .0
                .iter()
                .rposition(|h| h.tests == ran && headings.len() >= h.headings + own)
            && at > 0
        {
            let started = &self.0[at];
            for heading in &mut headings[started.headings..] {
                heading.inner = true;
            }
            // Nested inner harnesses began at or after `started.start`, so
            // dropping them keeps `spans` sorted and disjoint.
            let start = started.start;
            while spans.last().is_some_and(|span| span.start >= start) {
                spans.pop();
            }
            spans.push(start..end);
            self.0.truncate(at);
        }
        if let Some(found) = INNER_BANNER.captures(text)
            && let Some(tests) = str::from_utf8(&found[1]).ok().and_then(|n| n.parse().ok())
        {
            let start = begin + found.get(0).unwrap().start() as u64;
            self.0.push(StartedHarness {
                tests,
                headings: headings.len(),
                start,
            });
        }
    }
}

impl<'a> Places<'a> {
    fn of(mut log: impl BufRead, entries: &'a [Timed]) -> io::Result<Self> {
        let keys = |key: fn(&Timed) -> &str| entries.iter().map(move |t| (key(t), Vec::new()));
        let mut places = Self {
            names: keys(|test| &test.name).collect(),
            times: [(); 3].map(|()| keys(|test| &test.time).collect()),
            outputs: Vec::new(),
            listed: Vec::new(),
            unfinished: None,
            running: None,
            summary: None,
            warned: false,
            failed: None,
            inner: Vec::new(),
        };
        let mut own = OwnTests::default();
        for test in entries {
            own.left.entry(&test.name).or_default().push(&test.time);
        }
        let mut inner = InnerHarnesses::default();
        let mut begin = 0;
        let mut summary_at = 0;
        let mut after_empty = false;
        // The lines since the last heading.
        let mut under = 0;
        let mut line = Vec::new();
        while log.read_until(b'\n', &mut line)? != 0 {
            let text = line.strip_suffix(b"\n").unwrap_or(&line);
            places.warned |= begin == 0 && text.starts_with(DEPRECATED);
            if !text.is_empty() {
                let before = places.summary.map(|counts| (counts, summary_at));
                inner.line(text, begin, before, &mut places.outputs, &mut places.inner);
            }
            if after_empty && matches!(text, b"failures:" | b"successes:") {
                places.outputs.push(Heading {
                    at: begin,
                    first: None,
                    inner: false,
                });
                places.listed.clear();
                under = 0;
            } else {
                under += 1;
                places.read_under_heading(under, text);
            }
            after_empty = text.is_empty();
            if !text.is_empty() {
                places.summary = summary(text);
                if places.summary.is_some() {
                    summary_at = begin;
                }
            }
            places.running = places.running.or_else(|| banner(text));
            for name in NAME.captures_iter(text) {
                let rest = &text[name.get(0).unwrap().end()..];
                let at = begin + name.get(0).unwrap().start() as u64;
                if !(rest == b"ignored" || rest.starts_with(b"ignored, "))
                    && let Some(names) = known(&mut places.names, &name[1])
                {
                    names.push(at);
                }
                own.name(&name[1], at, rest);
            }
            if let Some(result) = TIMED.captures(text) {
                let at = begin + result.get(2).unwrap().start() as u64;
                let outcome = match &result[1] {
                    b"ok" => Outcome::Passed,
                    _ => Outcome::Failed,
                };
                for fits in [outcome, Outcome::Unknown] {
                    if let Some(times) = known(&mut places.times[fits as usize], &result[3]) {
                        times.push(at);
                    }
                }
                own.time(&result[3]);
            } else if is_result(text) {
                own.inner = false;
            }
            begin += line.len() as u64;
            line.clear();
        }
        places.unfinished = own.open.and_then(|(name, at)| {
            let ended = places.names.contains_key(name.as_str());
            if ended { own.after } else { Some(at) }
        });
        Ok(places)
    }

    /// Take the line that is `under` lines below the last heading, if there is one.
    /// A harness lists tests from the first line on, or has an empty line and then
    /// the output of a test. That output can have any size and any lines, so
    /// nothing is kept but names that are in libtest's file, each list no longer
    /// than that.
    fn read_under_heading(&mut self, under: usize, line: &[u8]) {
        let Some(heading) = self.outputs.last_mut() else {
            return;
        };
        let known = |name: &[u8]| {
            let (name, _) = self.names.get_key_value(str::from_utf8(name).ok()?)?;
            Some(*name)
        };
        if let Some(name) = line.strip_prefix(b"    ") {
            let goes_on = under == self.listed.len() + 1 && under <= self.names.len();
            self.listed.extend(known(name).filter(|_| goes_on));
        } else if under == 2
            && let Some(rest) = line.strip_prefix(b"---- ")
        {
            heading.first = rest.strip_suffix(b" stdout ----").and_then(known);
        }
    }

    /// Of each result that can be the test's own one, by its outcome and time.
    fn results(&self, test: &Timed) -> &[u64] {
        let outcome = match (test.outcome, &self.failed) {
            (Outcome::Unknown, Some(failed)) if failed.contains(&test.name.as_str()) => {
                Outcome::Failed
            }
            (Outcome::Unknown, Some(_)) => Outcome::Passed,
            (outcome, _) => outcome,
        };
        &self.times[outcome as usize][test.time.as_str()]
    }

    /// Whether the program ran all its tests to the end, where its file has at
    /// most `counts`. Its summary then has as many tests as it runs, and the file
    /// has them all. A harness in a cut test can print the last summary, also
    /// with that number. But then the file has fewer.
    fn whole(&self, counts: [usize; 3]) -> bool {
        self.summary.is_some_and(|summary| {
            self.running == Some(summary.iter().sum::<usize>())
                && summary.iter().zip(counts).all(|(ran, most)| *ran <= most)
        })
    }

    /// Where the output of tests at the end of the transcript begins, if it has
    /// any. A failed test can have printed the log of another harness. So it is
    /// the first heading after a place for each test in turn. A harness inside a
    /// test can print a heading before the result of that test. Where it has its
    /// summary too, the heading is known as an inner one. Where it died and the
    /// failed tests are known, the heading has the output of one of them, or else
    /// is the last one, with their list.
    fn output(&self, entries: &[Timed], any_message: bool) -> Option<u64> {
        let at = if any_message {
            self.earliest_end(entries)
        } else {
            let mut at = 0;
            for test in entries {
                if let Some(name) = first_from(&self.names[test.name.as_str()], at)
                    && let Some(time) = first_from(self.results(test), name)
                {
                    at = time;
                }
            }
            at
        };
        let outer = self.outputs.iter().filter(|heading| !heading.inner);
        let mut later = outer.filter(|heading| heading.at >= at);
        let Some(failed) = &self.failed else {
            return later.next().map(|heading| heading.at);
        };
        let own = |heading: &&Heading| heading.first.is_some_and(|test| failed.contains(&test));
        let last = self.outputs.last();
        later.find(own).or(last).map(|heading| heading.at)
    }

    /// The earliest end of the longest forward chain of distinct tests in
    /// `entries` (#5849). A quoted line in a failure message cannot jump `at`
    /// past the real results into the `failures:` section when the real entries
    /// form a longer or earlier chain.
    fn earliest_end(&self, entries: &[Timed]) -> u64 {
        let repeated = repeated_names(entries);
        // Each slot `k` holds the smallest `time` offset for a chain of `k`
        // distinct entries.
        let mut frontier = Frontier::new(0);
        for (index, test) in entries.iter().enumerate() {
            let names = &self.names[test.name.as_str()];
            let results = self.results(test);
            let Some(&first_name) = names.first() else {
                continue;
            };
            let Some(min_time) = first_from(results, first_name) else {
                continue;
            };
            let check_dup = repeated.contains(test.name.as_str());
            for count in (0..frontier.len()).rev() {
                // The frontier is non-decreasing, so no shorter chain can beat
                // slot `count + 1` once it already ends at or before `min_time`.
                if count + 1 < frontier.len() && frontier.key(count + 1) <= min_time {
                    break;
                }
                let (from, prev) = frontier.slot(count);
                if check_dup && frontier.has(prev, entries, &test.name) {
                    continue;
                }
                let Some(name) = first_from(names, from) else {
                    continue;
                };
                let Some(time) = first_from(results, name) else {
                    continue;
                };
                let link = Link {
                    entry: index,
                    time,
                    next: prev,
                };
                frontier.update(count, time, link, |new, old| new < old);
            }
        }
        frontier.best.last().map_or(0, |&(at, _)| at)
    }

    /// Match the longest valid subsequence of `entries` before `limit` in
    /// reverse order, using each test name at most once (#5849).
    ///
    /// A failure message in libtest's file can quote any earlier or later test's
    /// name and time, and even an entry header right after it. Keeping the
    /// largest starting offset for each matched count lets the real entries
    /// displace a quoted one whose match spans over them, while still pairing
    /// each chosen entry at its latest valid position before the next one.
    fn match_entries(
        &self,
        entries: &[Timed],
        limit: u64,
        cuts: &mut Vec<Range<u64>>,
    ) -> Vec<Timed> {
        let repeated = repeated_names(entries);
        // Each slot `k` holds `(end, time)` for the best suffix chain of `k`
        // distinct entries: largest `end` first so earlier entries keep the most
        // room, then largest `time` so a test's own result beats earlier
        // result-like child output.
        let mut frontier = Frontier::new((limit, limit));
        for (index, test) in entries.iter().enumerate().rev() {
            let Some(max_name) = last_before(&self.names[test.name.as_str()], limit) else {
                continue;
            };
            let check_dup = repeated.contains(test.name.as_str());
            for count in (0..frontier.len()).rev() {
                // The frontier is non-increasing in `end`, so no shorter chain
                // can beat slot `count + 1` once its `end` exceeds `max_name`.
                if count + 1 < frontier.len() && frontier.key(count + 1).0 > max_name {
                    break;
                }
                let ((prev_end, _), prev) = frontier.slot(count);
                if check_dup && frontier.has(prev, entries, &test.name) {
                    continue;
                }
                let Some((name, time)) = self.pair(test, prev_end) else {
                    continue;
                };
                let link = Link {
                    entry: index,
                    time,
                    next: prev,
                };
                frontier.update(count, (name, time), link, |new, old| new > old);
            }
        }
        // Walking `next` goes from the earliest matched entry to the latest, so
        // `cuts` and `timed` are already in ascending order.
        let mut timed = Vec::with_capacity(frontier.len().saturating_sub(1));
        let mut cursor = frontier.best.last().and_then(|&(_, node)| node);
        while let Some(id) = cursor {
            let link = &frontier.links[id];
            let test = &entries[link.entry];
            cuts.push(link.time..link.time + format!(" <{}s>", test.time).len() as u64);
            timed.push(test.clone());
            cursor = link.next;
        }
        timed
    }

    /// Whether `at` lies inside a harness that a test ran to its summary.
    fn is_inner(&self, at: u64) -> bool {
        let next = self.inner.partition_point(|span| span.start <= at);
        next > 0 && at < self.inner[next - 1].end
    }

    /// The last name and result of `test` before `end`, preferring places
    /// outside finished inner harnesses so a child test of the same name does
    /// not pair with the outer result. Falls back to any place before `end` for
    /// a multi-threaded run where another test's line landed inside a child's
    /// output.
    fn pair(&self, test: &Timed, end: u64) -> Option<(u64, u64)> {
        let outer = |places: &[u64], limit| {
            let before = &places[..places.partition_point(|place| *place < limit)];
            before.iter().copied().rfind(|&at| !self.is_inner(at))
        };
        let names = &self.names[test.name.as_str()];
        let results = self.results(test);
        if let Some(time) = outer(results, end)
            && let Some(name) = outer(names, time)
        {
            return Some((name, time));
        }
        let time = last_before(results, end)?;
        let name = last_before(names, time)?;
        Some((name, time))
    }
}

/// Follows which of the program's own tests runs, to find one that it did not
/// end. All tests in libtest's file ended before that one began.
#[derive(Default)]
struct OwnTests<'a> {
    /// The times in libtest's file by test, without the tests that have ended.
    left: HashMap<&'a str, Vec<&'a str>>,
    /// The test whose name was printed and the name's place, until its result.
    /// What another harness prints before that is of a test inside it.
    open: Option<(String, u64)>,
    /// Whether a test inside the open one waits for its result.
    inner: bool,
    /// Whether the open test can have ended with a result that looked like one
    /// of a test inside it: the harness there died after a name.
    doubtful: bool,
    /// The place of the first name after such a result. Where no other result
    /// of the open test follows, that is the test that did not end.
    after: Option<u64>,
}

impl OwnTests<'_> {
    /// A name at the place `at`, with `rest` after it on its line.
    fn name(&mut self, name: &[u8], at: u64, rest: &[u8]) {
        if rest.starts_with(b"ignored") {
            return;
        }
        let name = String::from_utf8_lossy(name);
        let goes_on = self.open.as_ref().is_some_and(|(open, _)| {
            // No test of the file can come after one that did not end.
            let ended = self.doubtful || !self.left.contains_key(open.as_str());
            !(ended && self.left.contains_key(&*name))
        });
        if goes_on {
            self.inner = !is_result(rest);
            if self.doubtful {
                self.after = self.after.or(Some(at));
            }
        } else {
            self.end();
            self.open = Some((name.into_owned(), at));
        }
    }

    /// A result with a time at the end of a line.
    fn time(&mut self, time: &[u8]) {
        let fits = self.open.as_ref().is_some_and(|(name, _)| {
            let times = self.left.get(name.as_str());
            times.is_some_and(|times| times.iter().any(|t| t.as_bytes() == time))
        });
        if self.inner {
            self.inner = false;
            self.doubtful |= fits;
        } else if fits {
            self.end();
        }
    }

    fn end(&mut self) {
        if let Some((name, _)) = self.open.take() {
            self.left.remove(name.as_str());
        }
        self.inner = false;
        self.doubtful = false;
        self.after = None;
    }
}

/// Whether the text is a result with no time, as of a harness inside a test.
fn is_result(text: &[u8]) -> bool {
    matches!(text, b"ok" | b"FAILED")
}

fn known<'p>(places: &'p mut HashMap<&str, Vec<u64>>, key: &[u8]) -> Option<&'p mut Vec<u64>> {
    places.get_mut(str::from_utf8(key).ok()?)
}

fn first_from(places: &[u64], from: u64) -> Option<u64> {
    let at = places.partition_point(|place| *place < from);
    places.get(at).copied()
}

fn last_before(places: &[u64], end: u64) -> Option<u64> {
    let at = places.partition_point(|place| *place < end);
    places[..at].last().copied()
}

/// One link in a chain of matched entries held by [`Frontier`].
struct Link {
    entry: usize,
    time: u64,
    next: Option<usize>,
}

/// Frontier of the best distinct-name chains of each length, shared by
/// [`Places::earliest_end`] and [`Places::match_entries`] (#5849).
struct Frontier<K> {
    best: Vec<(K, Option<usize>)>,
    links: Vec<Link>,
}

impl<K: Copy> Frontier<K> {
    fn new(initial: K) -> Self {
        Self {
            best: vec![(initial, None)],
            links: Vec::new(),
        }
    }

    fn len(&self) -> usize {
        self.best.len()
    }

    fn slot(&self, count: usize) -> (K, Option<usize>) {
        self.best[count]
    }

    fn key(&self, count: usize) -> K {
        self.best[count].0
    }

    /// Whether the chain starting at `cursor` already includes an entry for `name`.
    fn has(&self, mut cursor: Option<usize>, entries: &[Timed], name: &str) -> bool {
        while let Some(id) = cursor {
            let link = &self.links[id];
            if entries[link.entry].name == name {
                return true;
            }
            cursor = link.next;
        }
        false
    }

    /// Allocate `link` and store it at slot `count + 1` when that slot is empty
    /// or `beats(key, existing)` holds.
    fn update(&mut self, count: usize, key: K, link: Link, beats: impl FnOnce(K, K) -> bool) {
        let better = self
            .best
            .get(count + 1)
            .is_none_or(|&(existing, _)| beats(key, existing));
        if !better {
            return;
        }
        let id = self.links.len();
        self.links.push(link);
        let slot = (key, Some(id));
        if count + 1 == self.best.len() {
            self.best.push(slot);
        } else {
            self.best[count + 1] = slot;
        }
    }
}

/// The test names that appear more than once in `entries`. Only those can be
/// matched twice when a failure message quotes a real test's name.
fn repeated_names(entries: &[Timed]) -> HashSet<&str> {
    let mut seen = HashSet::new();
    let mut repeated = HashSet::new();
    for test in entries {
        if !seen.insert(test.name.as_str()) {
            repeated.insert(test.name.as_str());
        }
    }
    repeated
}

/// Look in a transcript for the results of the tests in libtest's file, which
/// are in its order.
///
/// libtest prints nothing between a result and the next test's name. A harness
/// inside a test prints before the result of that test, and its lines can look
/// the same. So go from the last test to the first: the result of each is the
/// last line with its outcome and time before the name of the one after it. A
/// test that the program did not end is after all of them, and has no entry.
/// There is none where the program `exited` as libtest does and is
/// [`Places::whole`]. If then none of its tests failed, each heading of output
/// is of a harness inside one.
fn find(log: impl BufRead, written: &Written, exited: bool) -> io::Result<Found> {
    let entries = &written.tests;
    let mut places = Places::of(log, entries)?;
    let whole = exited && places.whole(written.counts);
    let summary = places.summary.filter(|_| whole);
    if let Some([_, failed, _]) = summary
        && places.listed.len() == failed
    {
        places.failed = Some(std::mem::take(&mut places.listed));
    }
    let output = match summary {
        Some([_, 0, _]) => None,
        _ => places.output(entries, written.any_message),
    };
    let unfinished = places.unfinished.filter(|_| !whole);
    let ends = [output, unfinished];
    let mut end = ends.into_iter().flatten().min().unwrap_or(u64::MAX);
    let (cuts, timed) = if written.any_message {
        let mut cuts = Vec::new();
        if places.warned {
            cuts.push(0..DEPRECATED.len() as u64);
        }
        let timed = places.match_entries(entries, end, &mut cuts);
        (cuts, timed)
    } else {
        let mut cuts = Vec::new();
        let mut timed = Vec::new();
        for test in entries.iter().rev() {
            // Other output can have split a result: then there is none, and `end` stays.
            if let Some((name, time)) = places.pair(test, end) {
                cuts.push(time..time + format!(" <{}s>", test.time).len() as u64);
                timed.push(test.clone());
                end = name;
            }
        }
        if places.warned {
            cuts.push(0..DEPRECATED.len() as u64);
        }
        cuts.reverse();
        timed.reverse();
        (cuts, timed)
    };
    let ran = summary.map_or(timed.len(), |[passed, failed, _]| passed + failed);
    Ok(Found { cuts, timed, ran })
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

    /// The name and the time of a test.
    type Named = (String, String);

    /// The transcript that is printed for the one of a program whose libtest
    /// wrote `results`, and its tests. Nothing says that the program was not cut.
    fn printed(log: &[u8], results: &str) -> (Vec<u8>, Vec<Named>) {
        printed_after(false, log, results)
    }

    fn found(exited: bool, log: &[u8], results: &str) -> Found {
        let written = entries(BufRead::split(results.as_bytes(), b'\n')).unwrap();
        find(log, &written, exited).unwrap()
    }

    fn printed_after(exited: bool, log: &[u8], results: &str) -> (Vec<u8>, Vec<Named>) {
        let found = found(exited, log, results);
        let mut plain = Vec::new();
        copy_without(&mut &*log, &found.cuts, &mut plain).unwrap();
        (plain, names(found.timed))
    }

    fn names(tests: Vec<Timed>) -> Vec<Named> {
        tests.into_iter().map(|t| (t.name, t.time)).collect()
    }

    fn named(tests: &[(&str, &str)]) -> Vec<Named> {
        let test = |&(name, time): &(&str, &str)| (name.into(), time.into());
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

    /// #5849: `x` fails with a message, `a0` and `a1` pass, `z` has the result
    /// `between`, and a line in the message of `b` ends in the name `quoted` and
    /// the time that all but `x` and `b` have. Each test keeps its own time.
    fn check_a_quoted_time(quoted: &str, between: &str) {
        let begin = if between == "ok" { "ok" } else { "failed" };
        let messages = [
            format!(" details {quoted} <0.000s>\nlast line"),
            format!(" details {quoted} <0.000s>\n\nlast line"),
            format!(" details {quoted} <0.000s>\nok then"),
            format!(" details {quoted} <0.000s>\nok"),
            format!(" details {quoted} <0.000s>\nfailed: quoted header\nlast line"),
            format!(" details phantom <900.000s>\n{begin} {quoted} <0.000s>\nlast line"),
        ];
        for message in messages {
            let results = format!(
                "failed: first line\nlast line x <0.002s>\nok a0 <0.000s>\nok a1 <0.000s>\n\
                 {begin} z <0.000s>\n\
                 failed: first line\n{message} b <0.001s>\n"
            );
            let log = |x: &str, zero: &str, b: &str| {
                format!(
                    "test x ... FAILED{x}\ntest a0 ... ok{zero}\ntest a1 ... ok{zero}\n\
                     test z ... {between}{zero}\ntest b ... FAILED{b}\n"
                )
            };
            let timed = log(" <0.002s>", " <0.000s>", " <0.001s>");
            let (plain, tests) = printed(timed.as_bytes(), &results);
            let expected = [
                ("x", "0.002"),
                ("a0", "0.000"),
                ("a1", "0.000"),
                ("z", "0.000"),
                ("b", "0.001"),
            ];
            assert_eq!(tests, named(&expected), "{results}");
            assert_eq!(str::from_utf8(&plain).unwrap(), log("", "", ""));
        }
    }

    /// The tests between the quoted one and the failure passed.
    #[test]
    fn a_time_in_a_failure_message_hides_no_passed_test() {
        check_a_quoted_time("a0", "ok");
        check_a_quoted_time("x", "ok");
    }

    /// One between them failed, as the quoted line seems to say of its test.
    #[test]
    fn a_passed_test_in_a_failure_message_hides_no_failed_test() {
        check_a_quoted_time("a0", "FAILED");
    }

    /// The quoted test failed too, with a message of its own.
    #[test]
    fn a_failed_test_in_a_failure_message_hides_no_failed_test() {
        check_a_quoted_time("x", "FAILED");
    }

    /// The quoted test ends later, with a message of its own. To quote it, even
    /// with a quoted entry header right after it, does not end it or drop its
    /// real result.
    #[test]
    fn a_later_test_in_a_failure_message_keeps_its_time() {
        for tail in [
            "last line",
            "ok then",
            "ok",
            "failed: quoted header\nlast line",
            "ok phantom <900.000s>\nlast line",
            "ignored: quoted\nlast line",
        ] {
            let results = format!(
                "failed: first line\n details c <0.000s>\n{tail} b <0.001s>\n\
                 failed: first line\nlast line c <0.002s>\nok d <0.003s>\n"
            );
            let log = b"test b ... FAILED <0.001s>
test c ... FAILED <0.002s>
test d ... ok <0.003s>
";
            let (plain, tests) = printed(log, &results);
            let expected = [("b", "0.001"), ("c", "0.002"), ("d", "0.003")];
            assert_eq!(tests, named(&expected), "{results}");
            assert_eq!(
                plain,
                b"test b ... FAILED\ntest c ... FAILED\ntest d ... ok\n"
            );
        }
    }

    /// #5849: a quoted time for an earlier test that matches result-like child
    /// output does not beat the test's own later result.
    #[test]
    fn a_quoted_time_does_not_beat_a_tests_own_later_result() {
        for first in [
            "failed x <0.002s>",
            "failed: x message\nlast line x <0.002s>",
        ] {
            let results =
                format!("{first}\nfailed: first line\n details x <0.001s>\nlast line b <0.003s>\n");
            let log = |x_time: &str, b_time: &str| {
                format!(
                    "test x ... child FAILED <0.001s>\nFAILED{x_time}\ntest b ... FAILED{b_time}\n"
                )
            };
            let timed = log(" <0.002s>", " <0.003s>");
            let (plain, tests) = printed(timed.as_bytes(), &results);
            assert_eq!(tests, named(&[("x", "0.002"), ("b", "0.003")]), "{results}");
            assert_eq!(str::from_utf8(&plain).unwrap(), log("", ""));
        }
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

    /// A harness inside a test can have a test with the name of a later one of
    /// the program, also with its time. The outer test is open until its result.
    #[test]
    fn a_nested_test_with_the_name_of_a_later_one_ends_nothing() {
        for inner in [
            "test next ... ok <0.500s>",
            "test next ... ok <3.000s>",
            "test next ... child output\nok <3.000s>",
            "child outputtest next ... ok <3.000s>",
            "test inner ... ok <2.000s>\ntest next ... ok <3.000s>",
            "test inner ... ok <2.000s>\ntest next ... child output\nok <3.000s>",
        ] {
            let outer = format!("test outer ... running 1 test\n{inner}\n");
            let summary = "test result: ok. 1 passed; 0 failed; finished in 0.50s\n";
            let log = format!("{outer}{summary}ok <2.000s>\ntest next ... ok <3.000s>\n");
            let (plain, tests) = printed(log.as_bytes(), "ok outer <2.000s>\nok next <3.000s>\n");
            assert_eq!(tests, named(&[("outer", "2.000"), ("next", "3.000")]));
            assert_eq!(
                str::from_utf8(&plain).unwrap(),
                format!("{outer}{summary}ok\ntest next ... ok\n")
            );
        }
    }

    /// A cut program has no entry for its last test. A harness inside that test
    /// can have a result with the time of the test before. The test can also end
    /// the program with libtest's code, behind that harness's summary.
    #[test]
    fn a_cut_test_gives_no_result_to_the_one_before() {
        let inner = "test inner ... ok <0.001s>\n";
        let summary = "test result: ok. 1 passed; 0 failed; 0 ignored; finished in 0.00s\n";
        let died = format!("running 2 tests\n{inner}");
        let ended = format!("running 1 test\n{inner}{summary}");
        // As many tests as the program itself runs.
        let as_many = ended.replace("1 passed", "3 passed");
        // A line that only looks like a summary: its sum is no number.
        let too_many = ended.replace(
            "1 passed; 0 failed; 0",
            &format!("{} passed; 0 failed; 1", usize::MAX),
        );
        // A part of the log of a harness, without its first line.
        let part = format!("child output\n{inner}");
        let split = format!("{inner}test other ... child output\nok <0.001s>\n");
        let untimed = format!("test other ... ok\n{inner}");
        let inside = [&died, &ended, &as_many, &too_many, &part, &split, &untimed];
        // A harness that died after the name of a test, so the result of `a`
        // stands behind that name.
        let named_last = "running 1 test\ntest inner ... ";
        for before in ["", "child output\n", named_last]
            .into_iter()
            .chain(inside.map(String::as_str))
        {
            for last in inside {
                let log = |time: &str| {
                    format!("running 3 tests\ntest a ... {before}ok{time}\ntest b ... {last}")
                };
                for exited in [false, true] {
                    let timed = log(" <0.001s>");
                    let (plain, tests) = printed_after(exited, timed.as_bytes(), "ok a <0.001s>\n");
                    assert_eq!(tests, named(&[("a", "0.001")]));
                    assert_eq!(str::from_utf8(&plain).unwrap(), log(""));
                }
            }
        }
    }

    /// The last test of a whole program has no cut test after it, also where its
    /// result stands behind the name of a test inside it. A test that ends the
    /// program with libtest's code leaves no summary. Lines of a failure message
    /// that look like entries do not make the program a cut one.
    #[test]
    fn a_whole_program_has_no_cut_test() {
        let first = |time: &str| format!("running 3 tests\ntest x ... FAILED{time}\n");
        let begin = "test y ... ignored\ntest a ... running 2 tests\ntest inner ... ok";
        let middle = "\ntest other ... ok";
        let time = " <0.001s>";
        let summary =
            "\n\ntest result: FAILED. 1 passed; 1 failed; 1 ignored; finished in 0.00s\n\n";
        for failed in [
            "failed x <0.002s>",
            "failed: first line\nignored by the fixture\nlast line x <0.002s>",
            "failed: first line x <0.002s>\nignored by the fixture\nlast line x <0.002s>",
        ] {
            let results = format!("{failed}\nignored y\nok a <0.001s>\n");
            for (end, expected) in [
                (summary, format!("{begin}{time}{middle}{summary}")),
                ("\n", format!("{begin}{middle}{time}\n")),
            ] {
                let first_timed = first(" <0.002s>");
                let log = format!("{first_timed}{begin}{time}{middle}{time}{end}");
                let (plain, tests) = printed_after(true, log.as_bytes(), &results);
                assert_eq!(tests, named(&[("x", "0.002"), ("a", "0.001")]));
                let expected = first("") + &expected;
                assert_eq!(str::from_utf8(&plain).unwrap(), expected);
            }
        }
    }

    /// The lines of a failure's message are no entries of their own.
    #[test]
    fn a_failure_message_counts_once() {
        let results = b"failed: first line\nok b <soon>\nignored\nlast x <0.002s>\nok a <0.001s>\n";
        let written = entries(BufRead::split(&results[..], b'\n')).unwrap();
        assert_eq!(written.counts, [1, 1, 0]);
    }

    /// With several threads a child prints at any place. A test of its harness
    /// that has no result is no cut test, as results of the program follow.
    #[test]
    fn a_name_that_a_child_printed_ends_nothing() {
        let log = b"test a ... ok <0.001s>\ntest inner ... hangs\ntest c ... ok <0.002s>\n";
        let (_, tests) = printed(log, "ok a <0.001s>\nok c <0.002s>\n");
        assert_eq!(tests, named(&[("a", "0.001"), ("c", "0.002")]));
    }

    /// What a failed test printed comes after all results, and can be the log of
    /// another harness with the same tests and times.
    #[test]
    fn the_output_of_a_failed_test_keeps_its_lines() {
        let results = "ok a <1.000s>\nfailed b <2.000s>\n";
        let output = "
failures:

---- b stdout ----
test a ... ok <1.000s>
test b ... FAILED <2.000s>
FAILED <2.000s>

failures:
    b

test result: FAILED. 1 passed; 1 failed; finished in 3.00s
";
        for child in ["", "child output\n"] {
            let log = |a: &str, b: &str| {
                format!("test a ... ok{a}\ntest b ... {child}FAILED{b}\n{output}")
            };
            let (plain, tests) = printed(log(" <1.000s>", " <2.000s>").as_bytes(), results);
            assert_eq!(tests, named(&[("a", "1.000"), ("b", "2.000")]));
            assert_eq!(str::from_utf8(&plain).unwrap(), log("", ""));
        }
    }

    /// A test can begin its output with what looks like a result.
    #[test]
    fn a_test_stays_open_until_its_own_result() {
        let log = b"test a ... ok <0.500s>\nok <2.000s>\ntest b ... ok <3.000s>\n";
        let (plain, tests) = printed(log, "ok a <2.000s>\nok b <3.000s>\n");
        assert_eq!(tests, named(&[("a", "2.000"), ("b", "3.000")]));
        assert_eq!(plain, b"test a ... ok <0.500s>\nok\ntest b ... ok\n");
    }

    /// A harness inside a test can have a failed test with the time of the outer
    /// one, and then prints the heading of its output. The outer result is the
    /// one after that, by its status, or as no test of a whole program failed.
    #[test]
    fn a_failed_nested_test_does_not_hide_the_outer_result() {
        let failed = "test inner ... FAILED <6.000s>\n";
        let output = "\nfailures:\n\n---- inner stdout ----\nsaid\n\nfailures:\n    inner\n\n\
                      test result: FAILED. 0 passed; 1 failed; 0 ignored; finished in 6.00s\n\n";
        let passed = "test other ... ok <6.000s>\n";
        for (exited, inside) in [
            (false, format!("{failed}{output}")),
            (true, format!("{failed}{output}")),
            (true, format!("{passed}{failed}{output}")),
        ] {
            let log = |time: &str| {
                format!(
                    "running 1 test\ntest same ... running 2 tests\n{inside}ok{time}\n\n\
                     test result: ok. 1 passed; 0 failed; 0 ignored; finished in 6.00s\n\n"
                )
            };
            let timed = log(" <6.000s>");
            let (plain, tests) = printed_after(exited, timed.as_bytes(), "ok same <6.000s>\n");
            assert_eq!(tests, named(&[("same", "6.000")]));
            assert_eq!(str::from_utf8(&plain).unwrap(), log(""));
        }
    }

    /// The same after a test that failed with a message. The program then has an
    /// output of its own, and lists its failed tests. A line of the message can
    /// look like an entry, and the last one can begin with `ok`.
    #[test]
    fn a_failure_message_does_not_hide_a_later_outer_result() {
        let log = |[inner, inside, said]: [&str; 3], x: &str, same: &str| {
            let passed = inside.matches("test ").count();
            let tests = passed + 1;
            format!(
                "running 2 tests
test x - should panic ... FAILED{x}
test same ... running {tests} tests
{inside}test {inner} ... FAILED <6.000s>

failures:

---- {inner} stdout ----
{said}

failures:
    {inner}

test result: FAILED. {passed} passed; 1 failed; 0 ignored; finished in 6.00s

ok{same}

failures:

---- x stdout ----
note: panic did not contain expected string

failures:
    x

test result: FAILED. 1 passed; 1 failed; 0 ignored; finished in 6.00s

"
            )
        };
        for message in [
            "      panic message: \"other\"",
            " details phantom <900.000s>\nok",
        ] {
            let results = format!(
                "failed: panic did not contain expected string\n{message} x <0.002s>\n\
                 ok same <6.000s>\n"
            );
            let other = "test other ... ok <6.000s>\n";
            // A harness of its own in the inner one, that died with no summary.
            let died = "test other ... running 7 tests\nok <6.000s>\n";
            // The inner failed test can have the name of the outer one (#5943).
            // Its output can have the first line of a harness with as many tests.
            let said = ["said", "running 1 test", "running 2 tests"];
            for (inner, said) in ["inner", "x"]
                .into_iter()
                .flat_map(|n| said.map(|s| (n, s)))
            {
                for inside in ["", other, died] {
                    let inside = [inner, inside, said];
                    let timed = log(inside, " <0.002s>", " <6.000s>");
                    let (plain, tests) = printed_after(true, timed.as_bytes(), &results);
                    assert_eq!(tests, named(&[("x", "0.002"), ("same", "6.000")]));
                    assert_eq!(str::from_utf8(&plain).unwrap(), log(inside, "", ""));
                }
            }
        }
    }

    /// #6022: a child harness inside a test can run tests with the same names
    /// as the outer ones, including the test that runs it. Its own lines keep
    /// their times, and the outer lines lose theirs.
    #[test]
    fn a_child_harness_with_outer_test_names_does_not_take_the_parents_timing() {
        let log = |outer_a: &str, outer_b: &str, child_b: &str| {
            format!(
                "running 2 tests
test a ... ok{outer_a}
test b ... running 2 tests
test a ... ok <0.001s>
test b ... FAILED <{child_b}s>

failures:

---- b stdout ----
child failed

failures:
    b

test result: FAILED. 1 passed; 1 failed; 0 ignored; finished in 0.01s

FAILED{outer_b}

failures:

---- b stdout ----
outer failed

failures:
    b

test result: FAILED. 1 passed; 1 failed; 0 ignored; finished in 0.02s

"
            )
        };
        let results = "ok a <0.001s>\nfailed b <0.010s>\n";
        for child_b in ["0.005", "0.010"] {
            let timed = log(" <0.001s>", " <0.010s>", child_b);
            let (plain, tests) = printed_after(true, timed.as_bytes(), results);
            let plain = str::from_utf8(&plain).unwrap();
            assert_eq!(tests, named(&[("a", "0.001"), ("b", "0.010")]));
            assert_eq!(plain, log("", "", child_b));
            assert_eq!(
                plain.lines().filter_map(passed_name).collect::<Vec<_>>(),
                ["a"]
            );
        }
        // The same where the child harness passes all its tests.
        let passed = |outer_a: &str, outer_b: &str| {
            format!(
                "running 2 tests
test a ... ok{outer_a}
test b ... running 2 tests
test a ... ok <0.001s>
test b ... ok <0.005s>

test result: ok. 2 passed; 0 failed; 0 ignored; finished in 0.01s

ok{outer_b}

test result: ok. 2 passed; 0 failed; 0 ignored; finished in 0.02s

"
            )
        };
        let (plain, tests) = printed_after(
            true,
            passed(" <0.001s>", " <0.010s>").as_bytes(),
            "ok a <0.001s>\nok b <0.010s>\n",
        );
        assert_eq!(tests, named(&[("a", "0.001"), ("b", "0.010")]));
        assert_eq!(str::from_utf8(&plain).unwrap(), passed("", ""));
        // With several threads libtest prints each outer line whole when that
        // test ends, so outer `a` can land inside `b`'s child output while
        // outer `b` follows the child summary.
        let interleaved = |outer_a: &str, outer_b: &str| {
            format!(
                "running 2 tests
running 1 test
test a ... ok{outer_a}
test b ... FAILED <0.005s>

failures:

---- b stdout ----
child failed

failures:
    b

test result: FAILED. 0 passed; 1 failed; 0 ignored; finished in 0.01s

test b ... FAILED{outer_b}

failures:

---- b stdout ----
outer failed

failures:
    b

test result: FAILED. 1 passed; 1 failed; 0 ignored; finished in 0.02s

"
            )
        };
        let (plain, tests) = printed_after(
            true,
            interleaved(" <0.001s>", " <0.010s>").as_bytes(),
            results,
        );
        let plain = str::from_utf8(&plain).unwrap();
        assert_eq!(tests, named(&[("a", "0.001"), ("b", "0.010")]));
        assert_eq!(plain, interleaved("", ""));
        assert_eq!(
            plain.lines().filter_map(passed_name).collect::<Vec<_>>(),
            ["a"]
        );
    }

    /// What a failed test printed can have any size. Only names of the program's
    /// own tests are kept of it.
    #[test]
    fn the_output_of_a_failed_test_is_not_kept() {
        let results = b"failed a <1.000s>\nfailed b <2.000s>\n";
        let written = entries(BufRead::split(&results[..], b'\n')).unwrap();
        let dump = "    a line\n    a\n".repeat(50);
        let same = "    a\n".repeat(50);
        let output = format!("\nfailures:\n\n---- b stdout ----\n{dump}\nfailures:\n{same}");
        let places = Places::of(output.as_bytes(), &written.tests).unwrap();
        let first: Vec<_> = places.outputs.iter().map(|heading| heading.first).collect();
        assert_eq!(first, [Some("b"), None]);
        assert_eq!(places.listed, ["a", "a"]);
        let output = format!("{output}\nfailures:\n    a\n    b\n\n{dump}");
        let places = Places::of(output.as_bytes(), &written.tests).unwrap();
        assert_eq!(places.listed, ["a", "b"]);
    }

    /// A process that a test left behind can print into the result of the test.
    #[test]
    fn a_split_result_costs_only_its_own_test() {
        let log = b"test split ... okleft behind
 <2.000s>
test next ... ok <3.000s>
";
        let (plain, tests) = printed(log, "ok split <2.000s>\nok next <3.000s>\n");
        assert_eq!(tests, named(&[("next", "3.000")]));
        let plain = str::from_utf8(&plain).unwrap();
        assert!(plain.ends_with("\ntest next ... ok\n"), "{plain}");
    }

    /// The summary of a whole program counts a test whose result was split. That
    /// of a program that was cut can be another harness's.
    #[test]
    fn a_split_result_is_counted_in_a_whole_program() {
        let log = b"running 2 tests
test split ... okleft behind
 <2.000s>
test next ... ok <3.000s>

test result: ok. 2 passed; 0 failed; 0 ignored; finished in 5.00s

";
        for (exited, ran) in [(true, 2), (false, 1)] {
            let found = found(exited, log, "ok split <2.000s>\nok next <3.000s>\n");
            assert_eq!(found.ran, ran);
            assert_eq!(names(found.timed), named(&[("next", "3.000")]));
        }
    }

    /// libtest writes to a pipe, which no full disk stops. More than a pipe
    /// holds goes through. A program need not open it, and a process that it
    /// left behind can keep it open.
    #[test]
    fn the_results_take_no_space_on_a_disk() {
        use std::os::unix::fs::FileTypeExt;

        let new = || Results::within(tempfile::tempdir().unwrap()).unwrap();
        let results = new();
        let [.., path] = results.options();
        assert!(std::fs::metadata(&path).unwrap().file_type().is_fifo());
        let mut file = File::create(path).unwrap();
        for _ in 0..20_000 {
            file.write_all(b"ok a::b <1.250s>\n").unwrap();
        }
        let entries = names(results.end().unwrap().tests);
        drop(file);
        assert_eq!(entries.len(), 20_000);
        assert_eq!(entries[..1], named(&[("a::b", "1.250")]));
        assert!(new().end().unwrap().tests.is_empty());
    }

    /// The path of a temporary directory can have any byte but a zero.
    #[test]
    fn a_line_end_in_the_path_does_not_stop_the_end_of_the_results() {
        let parent = tempfile::Builder::new().prefix("a\nb").tempdir().unwrap();
        let results = Results::within(tempfile::tempdir_in(&parent).unwrap()).unwrap();
        let [.., path] = results.options();
        std::fs::write(path, "ok a <1.250s>\n").unwrap();
        let tests = names(results.end().unwrap().tests);
        assert_eq!(tests, named(&[("a", "1.250")]));
    }

    /// Documentation tests have no file of results.
    #[test]
    fn a_program_without_times_is_counted_by_its_summary() {
        let log = b"test src/lib.rs - example (line 3) ... ok
test result: FAILED. 7 passed; 2 failed; 1 ignored; 0 measured
";
        assert_eq!(total(&log[..]).unwrap(), Some(9));
        assert_eq!(total(&log[..40]).unwrap(), None);
        let too_many = format!(
            "test result: ok. {} passed; 1 failed; 0 ignored;",
            usize::MAX
        );
        assert_eq!(total(too_many.as_bytes()).unwrap(), None);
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
        let source = tempfile::NamedTempFile::new().unwrap();
        let none = || Err(io::Error::other("no space"));
        assert!(read(&mut log, Some(Written::default()), true, none).is_err());
        let read_only = || File::open(source.path());
        assert!(read(&mut log, Some(Written::default()), true, read_only).is_err());
        log.rewind().unwrap();
        let mut kept = Vec::new();
        log.read_to_end(&mut kept).unwrap();
        assert_eq!(kept, text);
    }
}
