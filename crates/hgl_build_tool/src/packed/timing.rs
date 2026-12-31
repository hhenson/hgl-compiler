//! Job CPU time and the SDK step's native build timing table.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const KINDS: [(&str, &str); 4] = [
    ("runtime", "Runtime library"),
    ("header", "Precompiled header"),
    ("unit", "Generated unit"),
    ("link", "Link"),
];

/// The start of a step, as [`report`] takes it.
pub(crate) fn now() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub(super) fn command(program: &Path, cpu: &Path) -> Command {
    // Time the launch and wait together so Bash accounts for the reaped job.
    // A group stop already reaches a launched job. If it raced the fork,
    // send TERM to the new child as soon as Bash has its PID.
    let mut bash = Command::new("/bin/bash");
    bash.args([
        "-c",
        r#"cpu=$0
stop=0
interrupted=0
child=
forward_stop() {
    stop=$1
    interrupted=1
    if [ -n "$child" ]; then kill -TERM "$child" 2>/dev/null || :; fi
}
trap 'forward_stop 143' TERM
trap 'forward_stop 130' INT
TIMEFORMAT='sdk-cpu %3U %3S'
run_job() {
    if [ "$stop" -ne 0 ]; then return "$stop"; fi
    "$@" 0<&4 4<&- 2>&3 3>&- &
    child=$!
    if [ "$stop" -ne 0 ]; then forward_stop "$stop"; fi
    while :; do
        interrupted=0
        wait "$child"
        status=$?
        if [ "$interrupted" -eq 0 ]; then child=; return "$status"; fi
    done
}
{ time run_job "$@"; } 4<&0 3>&2 2>"$cpu""#,
    ])
    .arg(cpu)
    .arg(program)
    .env_remove("BASH_ENV");
    bash
}

pub(super) fn job(id: &str, wall: Duration, cpu: &Path, mut out: impl Write) -> io::Result<()> {
    write!(out, "\nSDK job {id}: {:.3}s wall", wall.as_secs_f64())?;
    let cpu = fs::read_to_string(cpu).unwrap_or_default();
    if let Some((user, system)) = cpu
        .lines()
        .rev()
        .find_map(|line| line.strip_prefix("sdk-cpu ")?.split_once(' '))
    {
        // Bash uses the job's numeric locale. Keep the report in the
        // same decimal notation as the wall time without changing that locale.
        let user = user.replace(',', ".");
        let system = system.replace(',', ".");
        writeln!(out, ", {user}s user CPU, {system}s system CPU")
    } else {
        writeln!(out, ", CPU time unavailable")
    }
}

#[derive(Default)]
struct Totals {
    counts: [usize; 4],
    edge_ms: [u128; 4],
    events: Vec<(u128, usize, i32)>,
}

impl Totals {
    fn add(&mut self, kind: usize, begin: u128, end: u128) {
        self.counts[kind] += 1;
        self.edge_ms[kind] += end - begin;
        if begin != end {
            self.events.push((begin, kind, 1));
            self.events.push((end, kind, -1));
        }
    }

    /// Share overlapping wall intervals in proportion to the active edges.
    /// The fifth bucket is the wall time with no recorded edge running.
    fn wall(&mut self, start: u128, elapsed: u128) -> [f64; 5] {
        self.events.sort_unstable();
        let mut active = [0; 4];
        let mut previous = 0;
        let mut wall = [0.0; 5];
        for &(at, kind, delta) in &self.events {
            let at = at.saturating_sub(start).min(elapsed);
            distribute(at - previous, active, &mut wall);
            active[kind] += delta;
            previous = at;
        }
        distribute(elapsed - previous, active, &mut wall);
        wall
    }
}

fn distribute(ms: u128, active: [i32; 4], wall: &mut [f64; 5]) {
    let count: i32 = active.iter().sum();
    if count == 0 {
        wall[4] += ms as f64;
    } else {
        for (wall, active) in wall.iter_mut().zip(active) {
            *wall += ms as f64 * f64::from(active) / f64::from(count);
        }
    }
}

/// Print what the driver built and how long each kind of build took.
pub(crate) fn report(
    directory: &Path,
    start: u128,
    elapsed: Duration,
    mut out: impl Write,
) -> io::Result<()> {
    let mut totals = Totals::default();
    let mut hits = 0usize;
    let mut runtime_builds = 0;
    // The libraries made ready, built and taken, with their milliseconds.
    let mut libraries = [(0usize, 0u64); 2];
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let records = match fs::read_to_string(entry.path()) {
            Ok(records) => records,
            Err(error) => {
                writeln!(out, "SDK timing: {}: {error}", entry.path().display())?;
                continue;
            }
        };
        for line in records.lines() {
            if line == "hit" {
                hits += 1;
            } else if line == "runtime-build" {
                runtime_builds += 1;
            } else if let Some((taken, ms)) = library(line) {
                let (count, total) = &mut libraries[usize::from(taken)];
                *count += 1;
                *total += ms;
            } else if let Some(warning) = line.strip_prefix("warning\t") {
                writeln!(out, "SDK timing: {warning}")?;
            } else if let Some((kind, begin, end)) = record(line) {
                totals.add(kind, begin, end);
            } else {
                writeln!(
                    out,
                    "SDK timing: incomplete record in {}",
                    entry.path().display()
                )?;
            }
        }
    }
    writeln!(out, "\nDriver runtime library builds: {runtime_builds}")?;
    for ((count, ms), how) in libraries.into_iter().zip(["built", "taken ready-made"]) {
        let seconds = ms as f64 / 1000.0;
        writeln!(out, "Runtime libraries {how}: {count} in {seconds:.3}s")?;
    }
    // Ninja records an edge for a restored object too. Keep its time in
    // the table, and report the actual compile count separately.
    let units = totals.counts[2];
    if let Some(compiled) = units.checked_sub(hits) {
        writeln!(out, "SDK units compiled: {compiled}, restored: {hits}")?;
    } else {
        writeln!(out, "SDK timing: incomplete unit counts")?;
    }
    let wall = totals.wall(start, elapsed.as_millis());
    writeln!(
        out,
        "\nSDK step timing (wall seconds shared across overlapping edges)"
    )?;
    writeln!(
        out,
        "{:<22} {:>8} {:>10} {:>10}",
        "Kind", "Count", "Edge s", "Wall s"
    )?;
    for (i, (_, label)) in KINDS.iter().enumerate() {
        let edge = totals.edge_ms[i] as f64 / 1000.0;
        let wall = wall[i] / 1000.0;
        writeln!(
            out,
            "{label:<22} {:>8} {edge:>10.3} {wall:>10.3}",
            totals.counts[i]
        )?;
    }
    writeln!(
        out,
        "{:<22} {:>8} {:>10} {:>10.3}",
        "Other wall time",
        "-",
        "-",
        wall[4] / 1000.0
    )?;
    writeln!(
        out,
        "{:<22} {:>8} {:>10} {:>10.3}",
        "Step total",
        "-",
        "-",
        elapsed.as_secs_f64()
    )
}

/// A runtime library that the driver made ready: whether it took a kept
/// one, and the milliseconds from its key to its last copy.
fn library(line: &str) -> Option<(bool, u64)> {
    let (kind, ms) = line.split_once('\t')?;
    let taken = match kind {
        "runtime-built" => false,
        "runtime-taken" => true,
        _ => return None,
    };
    Some((taken, ms.parse().ok()?))
}

fn record(line: &str) -> Option<(usize, u128, u128)> {
    let (kind, times) = line.split_once('\t')?;
    let kind = KINDS.iter().position(|(key, _)| kind == *key)?;
    let (begin, end) = times.split_once('\t')?;
    let begin = begin.parse().ok()?;
    let end = end.parse().ok()?;
    (begin <= end).then_some((kind, begin, end))
}

/// #4138: a cold run and a warm one are told apart, each with its time.
#[test]
fn the_report_tells_built_libraries_from_taken_ones() {
    let records = tempfile::tempdir().unwrap();
    for (name, text) in [
        ("build", "runtime-build\n"),
        ("cold", "runtime-built\t61500\n"),
        ("warm", "runtime-taken\t250\n"),
        ("again", "runtime-taken\t150\n"),
    ] {
        fs::write(records.path().join(name), text).unwrap();
    }
    let mut out = Vec::new();
    report(records.path(), 0, Duration::from_secs(70), &mut out).unwrap();
    let out = String::from_utf8(out).unwrap();
    for line in [
        "Driver runtime library builds: 1",
        "Runtime libraries built: 1 in 61.500s",
        "Runtime libraries taken ready-made: 2 in 0.400s",
    ] {
        assert!(out.lines().any(|said| said == line), "{line}: {out}");
    }
    assert!(!out.contains("incomplete"), "{out}");
}

#[test]
fn wall_seconds_count_overlapping_edges_and_idle_time_once() {
    let mut totals = Totals::default();
    totals.add(0, 100, 120);
    totals.add(2, 110, 130);
    totals.add(3, 130, 140);
    assert_eq!(totals.wall(100, 50), [15.0, 0.0, 15.0, 10.0, 10.0]);
    assert_eq!(totals.edge_ms, [20, 0, 20, 10]);
}
