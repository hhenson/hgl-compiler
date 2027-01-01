//! Temporary measurement for #5216, removed before Ready.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod common;

/// Checks the whole cheat sheet for at most `limit` seconds, and tells each
/// phase of the analysis that is slow or has not ended.
#[test]
fn where_the_sheet_waits() {
    let limit = 120;
    let mut all = String::new();
    let probes = common::scratch("sheet");
    let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
    command
        .arg("check")
        .current_dir(common::workspace().join("docs/cheat-sheet"))
        .env(common::PROGRESS, "off")
        .env("HGL_PROBE", probes.join("p"))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let start = Instant::now();
    let mut child = command.spawn().unwrap();
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break format!("{status}");
        }
        if start.elapsed() > Duration::from_secs(limit) {
            child.kill().unwrap();
            child.wait().unwrap();
            break "stopped".to_owned();
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = writeln!(all, "==== {status} after {:?}", start.elapsed());

    let mut spent = BTreeMap::<String, (usize, u64)>::new();
    let mut slow = Vec::new();
    let mut stacks = Vec::new();
    for file in std::fs::read_dir(&probes).unwrap() {
        let path = file.unwrap().path();
        let name = path.file_name().unwrap().display().to_string();
        let text = std::fs::read_to_string(&path).unwrap();
        if !name.ends_with(".phases") {
            stacks.push((name, text));
            continue;
        }
        let marks: Vec<(u64, &str)> = text
            .lines()
            .filter_map(|line| line.split_once(' '))
            .filter_map(|(at, phase)| Some((at.parse().ok()?, phase)))
            .collect();
        let mut case = "the program";
        for pair in marks.windows(2) {
            let [(from, phase), (to, _)] = pair else {
                continue;
            };
            if phase.starts_with("CASE") {
                case = phase;
            }
            let entry = spent.entry((*phase).split(' ').next().unwrap().into());
            let entry = entry.or_default();
            entry.0 += 1;
            entry.1 += to - from;
            slow.push((to - from, format!("{phase} of {case}")));
        }
        let (at, phase) = marks.last().unwrap();
        let _ = writeln!(all, "{name}: last at {at} ms: {phase} of {case}");
    }
    for (phase, (count, ms)) in spent {
        let _ = writeln!(all, "{ms:>8} ms in {count} of {phase}");
    }
    slow.sort_by(|a, b| b.cmp(a));
    for (ms, what) in slow.iter().take(25) {
        let _ = writeln!(all, "{ms:>8} ms {what}");
    }
    stacks.sort_by_key(|(_, text)| std::cmp::Reverse(text.len()));
    for (name, text) in stacks.iter().take(3) {
        let _ = writeln!(all, "-- {name}\n{text}");
    }
    panic!("{all}");
}
