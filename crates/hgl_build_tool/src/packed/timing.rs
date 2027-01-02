//! Job CPU time and the SDK step's native build timing table.

use std::fs;
use std::io::{self, Write};
use std::path::Path;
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

/// Cumulative user and system time of reaped children, in microseconds.
pub(super) struct Cpu {
    user: i64,
    system: i64,
}

#[cfg(unix)]
pub(super) fn child_cpu() -> Option<Cpu> {
    use nix::sys::resource::{UsageWho, getrusage};
    use nix::sys::time::TimeValLike;

    let usage = getrusage(UsageWho::RUSAGE_CHILDREN).ok()?;
    Some(Cpu {
        user: usage.user_time().num_microseconds(),
        system: usage.system_time().num_microseconds(),
    })
}

#[cfg(not(unix))]
pub(super) fn child_cpu() -> Option<Cpu> {
    None
}

pub(super) fn job(
    id: &str,
    wall: Duration,
    cpu: Option<(Cpu, Cpu)>,
    mut out: impl Write,
) -> io::Result<()> {
    write!(out, "\nSDK job {id}: {:.3}s wall", wall.as_secs_f64())?;
    if let Some((before, after)) = cpu {
        let user = (after.user - before.user) as f64 / 1_000_000.0;
        let system = (after.system - before.system) as f64 / 1_000_000.0;
        writeln!(out, ", {user:.3}s user CPU, {system:.3}s system CPU")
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
    // Hits whose object an earlier run made, and objects that are not kept
    // for a later run because they name a folder of this step (#5595).
    let (mut earlier, mut step_paths) = (0usize, 0usize);
    // Those not kept because the unit read a file that no key covers (#5860),
    // or because a dependency can probe for an optional header (#6047).
    let (mut outside, mut optional) = (0usize, 0usize);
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
            } else if line == "earlier" {
                earlier += 1;
            } else if line == "step-path" {
                step_paths += 1;
            } else if line == "outside-file" {
                outside += 1;
            } else if line == "optional-header" {
                optional += 1;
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
    writeln!(
        out,
        "SDK units restored from earlier runs: {earlier}, not kept for a path of this step: {step_paths}"
    )?;
    if outside > 0 {
        writeln!(
            out,
            "SDK units not kept for a file outside the searched folders: {outside}"
        )?;
    }
    if optional > 0 {
        writeln!(
            out,
            "SDK units not kept for an optional header probe: {optional}"
        )?;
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

/// Each job reports only the time added at its reap, with the same
/// decimal notation as wall time.
#[test]
fn job_reports_the_delta_of_reaped_child_times() {
    let before = Cpu {
        user: 1_000_000,
        system: 2_000_000,
    };
    let after = Cpu {
        user: 1_123_000,
        system: 2_045_000,
    };
    let mut out = Vec::new();
    job(
        "sdk",
        Duration::from_secs(1),
        Some((before, after)),
        &mut out,
    )
    .unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\nSDK job sdk: 1.000s wall, 0.123s user CPU, 0.045s system CPU\n"
    );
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
