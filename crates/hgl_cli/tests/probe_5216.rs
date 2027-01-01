//! Temporary measurement for #5216, removed before Ready.

use std::fmt::Write as _;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

mod common;

/// Checks the named files of the cheat sheet, or all, for at most `limit`.
fn measured(name: &str, files: &[&str], limit: u64, all: &mut String) {
    let sheet = common::workspace().join("docs/cheat-sheet");
    let probes = common::scratch(name);
    let mut command = Command::new(hgl_test_paths::path!("CARGO_BIN_EXE_hgl"));
    command
        .arg("check")
        .args(files.iter().map(|file| format!("{file}.hgl")))
        .current_dir(&sheet)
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
    let _ = writeln!(all, "==== {name}: {status} after {:?}", start.elapsed());
    for file in std::fs::read_dir(&probes).unwrap() {
        let path = file.unwrap().path();
        let _ = writeln!(all, "-- {}", path.file_name().unwrap().display());
        all.push_str(&std::fs::read_to_string(path).unwrap());
    }
}

#[test]
fn where_the_time_goes() {
    let mut all = String::new();
    let rest = [
        "link",
        "live",
        "loops",
        "market",
        "market_replay",
        "nodes",
        "not_yet_checked",
        "not_yet_member",
        "requests",
        "reserved_codes",
        "reserved_operator",
        "second",
        "services",
        "test_imports",
        "tests",
    ];
    measured("values", &["values"], 20, &mut all);
    measured("rest", &rest, 35, &mut all);
    measured("sheet", &[], 60, &mut all);
    panic!("{all}");
}
