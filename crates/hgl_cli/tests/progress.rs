//! Tests of the progress `hgl` shows on standard error (hgl-compiler#1941):
//! plain lines when standard error is not a terminal, nothing with
//! `--quiet`, and JSON events, apart from the diagnostics document, with
//! `check --json`. The tests that build on the target are in
//! `hgraph/progress.rs`.

mod common;
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[path = "common/stub_tools.rs"]
mod stub_tools;

use common::{PROGRESS, hgl_with, scratch, text, write};

/// A module and one that uses it: two files, two modules.
const CALC: &str = concat!(
    "module demo.calc\n",
    "\n",
    "export const fn total(a: i64, b: i64) -> i64 => a + b\n",
    "\n",
    "test sums {\n",
    "    assert total(2, 3) == 5\n",
    "}\n",
);

const USES: &str = concat!(
    "module demo.uses\n",
    "\n",
    "use demo.calc::{total}\n",
    "\n",
    "const fn twice(a: i64) -> i64 => total(a, a)\n",
);

/// A module with an error in it.
const WRONG: &str = concat!(
    "module demo.wrong\n",
    "\n",
    "const fn total(a: i64) -> i64 => a + missing\n",
);

/// The progress the plain form shows when standard error is not a
/// terminal, as `HGL_PROGRESS=auto`, the default, chooses it.
const AUTO: (&str, &str) = (PROGRESS, "auto");

/// `line` with each time in it written `T`: `0.42s` and `3m05s` are.
fn timeless(line: &str) -> String {
    let time = |word: &str| {
        let Some(number) = word.strip_suffix('s') else {
            return false;
        };
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        match (number.split_once('.'), number.split_once('m')) {
            (Some((whole, part)), _) => digits(whole) && part.len() == 2 && digits(part),
            (None, Some((minutes, seconds))) => {
                digits(minutes) && seconds.len() == 2 && digits(seconds)
            }
            (None, None) => false,
        }
    };
    line.split(' ')
        .map(|word| {
            let core = word
                .trim_start_matches('(')
                .trim_end_matches([')', ';', ',']);
            if time(core) {
                word.replacen(core, "T", 1)
            } else {
                word.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The progress lines of `stderr`, timeless, without those printed while
/// a phase goes on, which a slow machine may add.
fn progress(stderr: &str) -> Vec<String> {
    stderr
        .lines()
        .filter(|line| line.starts_with("hgl: ") && !line.contains("... "))
        .map(timeless)
        .collect()
}

#[test]
fn a_time_is_written_t() {
    assert_eq!(
        timeless("hgl: done: 2 files; reading 0.00s, checking 3m05s; 12.34s in all"),
        "hgl: done: 2 files; reading T, checking T; T in all"
    );
    assert_eq!(timeless("hgl: checking (0.46s)"), "hgl: checking (T)");
    assert_eq!(timeless("2 files"), "2 files");
}

/// Off a terminal, each phase has a line when it ends, with its time,
/// and the run ends with a summary; the result on standard output is
/// what it is without them.
#[test]
fn check_prints_a_line_for_each_phase_and_a_summary_off_a_terminal() {
    let root = scratch("check_plain");
    write(&root, "calc.hgl", CALC);
    write(&root, "uses.hgl", USES);
    let directory = root.display().to_string();
    let output = hgl_with(&["check", &directory], &[AUTO]);
    let stderr = text(&output.stderr);
    assert_eq!(output.status.code(), Some(0), "{stderr}");
    assert_eq!(
        progress(&stderr),
        [
            "hgl: reading: 2 files, 2 modules (T)",
            "hgl: checking (T)",
            "hgl: done: 2 files, 2 modules, 0 diagnostics; reading T, checking T; T in all",
        ],
        "{stderr}"
    );
    let quiet = hgl_with(&["check", &directory, "--quiet"], &[AUTO]);
    assert_eq!(text(&quiet.stdout), text(&output.stdout));
}

/// `hgl test` with no target checks the cases: its phases are reading
/// and checking, and the outcomes come after them.
#[test]
fn test_prints_its_phases_before_the_outcomes() {
    let root = scratch("test_plain");
    let file = write(&root, "calc.hgl", CALC);
    let output = hgl_with(&["test", &file], &[AUTO]);
    let stderr = text(&output.stderr);
    assert_eq!(
        progress(&stderr),
        [
            "hgl: reading: 1 file, 1 module (T)",
            "hgl: checking (T)",
            "hgl: done: 1 file, 1 module, 0 diagnostics; reading T, checking T; T in all",
        ],
        "{stderr}"
    );
    assert!(
        text(&output.stdout).contains("not run  executable  demo.calc::sums"),
        "{}",
        text(&output.stdout)
    );
}

/// `--quiet` shows no progress: the diagnostics, the result and the exit
/// status are those of a run that shows it, without its lines.
#[test]
fn quiet_shows_no_progress_and_changes_nothing_else() {
    let root = scratch("quiet");
    let file = write(&root, "wrong.hgl", WRONG);
    let shown = hgl_with(&["check", &file], &[AUTO]);
    let quiet = hgl_with(&["check", "--quiet", &file], &[AUTO]);
    let (shown_stderr, quiet_stderr) = (text(&shown.stderr), text(&quiet.stderr));
    assert_eq!(quiet.status.code(), Some(1), "{quiet_stderr}");
    assert_eq!(quiet.status.code(), shown.status.code());
    assert_eq!(text(&quiet.stdout), text(&shown.stdout));
    assert!(quiet_stderr.contains("error["), "{quiet_stderr}");
    let without: String = shown_stderr
        .lines()
        .filter(|line| !line.starts_with("hgl: "))
        .map(|line| format!("{line}\n"))
        .collect();
    assert_eq!(quiet_stderr, without, "{shown_stderr}");
    assert_eq!(
        progress(&shown_stderr).last().map(String::as_str),
        Some("hgl: done: 1 file, 1 module, 1 diagnostic; reading T, checking T; T in all"),
        "{shown_stderr}"
    );
    // `-q` is the same, before the command or after it.
    let short = hgl_with(&["-q", "check", &file], &[AUTO]);
    assert_eq!(text(&short.stderr), quiet_stderr);
}

/// With `check --json`, the diagnostics document is standard output's,
/// as it is with no progress, and the progress is JSON events on
/// standard error, one object a line.
#[test]
fn json_progress_is_kept_apart_from_the_diagnostics_document() {
    let root = scratch("json");
    write(&root, "calc.hgl", CALC);
    write(&root, "wrong.hgl", WRONG);
    let directory = root.display().to_string();
    let shown = hgl_with(&["check", "--json", &directory], &[AUTO]);
    let quiet = hgl_with(&["check", "--json", "--quiet", &directory], &[AUTO]);
    assert_eq!(shown.status.code(), Some(1));
    assert_eq!(text(&shown.stdout), text(&quiet.stdout));
    assert_eq!(text(&quiet.stderr), "");
    let document: serde_json::Value = serde_json::from_slice(&shown.stdout).unwrap();
    let reported = document["diagnostics"].as_array().unwrap().len();
    assert!(reported > 0, "{document}");

    let events: Vec<serde_json::Value> = text(&shown.stderr)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap_or_else(|_| panic!("not JSON: {line}")))
        .collect();
    for event in &events {
        assert_eq!(event["version"], 1, "{event}");
    }
    let steps: Vec<(&str, &str)> = events
        .iter()
        .filter(|event| event["event"] == "phase")
        .map(|event| {
            (
                event["phase"].as_str().unwrap(),
                event["step"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        steps,
        [
            ("reading", "begin"),
            ("reading", "end"),
            ("checking", "begin"),
            ("checking", "end"),
        ]
    );
    let read = &events[1];
    assert_eq!(
        (&read["done"], &read["total"], &read["modules"]),
        (&2.into(), &2.into(), &2.into()),
        "{read}"
    );
    assert!(read["elapsed"].is_f64(), "{read}");
    let summary = events.last().unwrap();
    assert_eq!(summary["event"], "summary", "{summary}");
    assert_eq!(summary["files"], 2);
    assert_eq!(summary["modules"], 2);
    assert_eq!(summary["diagnostics"], reported);
    assert_eq!(summary["buildReused"], false);
    let phases: Vec<&str> = summary["phases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|phase| phase["phase"].as_str().unwrap())
        .collect();
    assert_eq!(phases, ["reading", "checking"]);
}

/// `--progress` chooses the form over `HGL_PROGRESS`.
#[test]
fn the_option_chooses_the_form_over_the_variable() {
    let root = scratch("option");
    let file = write(&root, "calc.hgl", CALC);
    let output = hgl_with(
        &["check", "--progress", "json", &file],
        &[(PROGRESS, "plain")],
    );
    let stderr = text(&output.stderr);
    assert!(stderr.lines().all(|line| line.starts_with('{')), "{stderr}");
    let off = hgl_with(&["check", "--progress", "off", &file], &[AUTO]);
    assert_eq!(text(&off.stderr), "");
}

/// A module whose errors its annotations expect (TST-13): `check --json`
/// writes each of them, flagged, and none rejects it.
const EXPECTED: &str = concat!(
    "module demo.cases\n",
    "\n",
    "# expect-error(parse, \"string.unknown_escape\")\n",
    "const fn bad_escape() -> str => \"a\\q\"\n",
    "\n",
    "# expect-error(type, \"type.mismatch\")\n",
    "const fn mixed() -> i64 => \"text\"\n",
);

/// The summary counts every entry of the diagnostics document, the
/// expected errors among them.
#[test]
fn the_json_summary_counts_the_expected_errors_the_document_holds() {
    let root = scratch("json_expected");
    let file = write(&root, "cases.hgl", EXPECTED);
    let output = hgl_with(&["check", "--json", &file], &[AUTO]);
    assert_eq!(output.status.code(), Some(0), "{}", text(&output.stderr));
    let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    let entries = document["diagnostics"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{document}");
    assert!(
        entries.iter().all(|entry| entry["expected"] == true),
        "{document}"
    );
    let stderr = text(&output.stderr);
    let summary: serde_json::Value = serde_json::from_str(stderr.lines().last().unwrap()).unwrap();
    assert_eq!(summary["event"], "summary", "{stderr}");
    assert_eq!(summary["diagnostics"], 2, "{stderr}");
}

/// A form the option gives is taken, and `HGL_PROGRESS` is then not
/// read; nor is it by a command that shows no progress, such as the
/// build's helper. A command that reads it says when it is unknown.
#[test]
fn a_form_the_option_gives_is_taken_whatever_the_variable_holds() {
    let root = scratch("variable");
    let file = write(&root, "calc.hgl", CALC);
    let unknown = [(PROGRESS, "unknown")];
    let given = hgl_with(&["check", "--progress", "off", &file], &unknown);
    assert_eq!(given.status.code(), Some(0), "{}", text(&given.stderr));
    assert_eq!(text(&given.stderr), "");
    let read = hgl_with(&["check", &file], &unknown);
    assert_eq!(read.status.code(), Some(2), "{}", text(&read.stderr));
    assert!(
        text(&read.stderr).starts_with("hgl: invalid value 'unknown' for HGL_PROGRESS"),
        "{}",
        text(&read.stderr)
    );
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let parent = std::process::id().to_string();
        let helper = hgl_with(&["native-build-child", &parent, "true", "--"], &unknown);
        assert_eq!(helper.status.code(), Some(0), "{}", text(&helper.stderr));
    }
}

/// A message a command prints as it ends comes after the line of the
/// phase it ended in, not before it: `run` of a program with no
/// application.
#[test]
fn an_error_follows_the_line_of_the_phase_it_ended() {
    let root = scratch("error_order");
    let file = write(&root, "calc.hgl", CALC);
    let output = hgl_with(&["run", &file], &[(PROGRESS, "plain")]);
    assert_eq!(output.status.code(), Some(2));
    let stderr = text(&output.stderr);
    assert!(no_application_error_is_ordered(&stderr), "{stderr}");
}

fn no_application_error_is_ordered(stderr: &str) -> bool {
    let lines: Vec<String> = stderr.lines().map(timeless).collect();
    let after_updates = |lines: &[String], prefix: &str| {
        lines
            .iter()
            .take_while(|line| {
                line.strip_prefix(prefix).is_some_and(|body| {
                    if prefix == "hgl: checking... " {
                        body == "(T)"
                    } else {
                        body == "(T)" || body.ends_with(" (T)")
                    }
                })
            })
            .count()
    };
    let lines = &lines[after_updates(&lines, "hgl: reading... ")..];
    let [reading, rest @ ..] = lines else {
        return false;
    };
    let rest = &rest[after_updates(rest, "hgl: checking... ")..];
    let [checking, error, done] = rest else {
        return false;
    };
    reading.starts_with("hgl: reading: 1 file")
        && reading.ends_with("(T)")
        && checking == "hgl: checking (T)"
        && error == "hgl: the program has no application to run"
        && done.starts_with("hgl: done: ")
}

#[test]
fn the_no_application_assertion_allows_only_updates_inside_their_phase() {
    let reading = "hgl: reading: 1 file, 1 module (0.01s)";
    let checking = "hgl: checking (21.00s)";
    let update = "hgl: checking... (10.00s)";
    let second = "hgl: checking... (20.00s)";
    let error = "hgl: the program has no application to run";
    let done = "hgl: done: 1 file; 21.01s in all";
    for lines in [
        &[reading, checking, error, done][..],
        &[reading, update, checking, error, done],
        &[reading, update, second, checking, error, done],
    ] {
        assert!(no_application_error_is_ordered(&lines.join("\n")));
    }
    for lines in [
        &[reading, update, error, checking, done][..],
        &[reading, update, error, done],
        &[
            reading,
            checking,
            "hgl: unexpected... diagnostic",
            error,
            done,
        ],
    ] {
        assert!(!no_application_error_is_ordered(&lines.join("\n")));
    }
}

/// The first stop of a build takes the place of the live line, which has no line
/// end, and does not go on from it (#5733). Ninja is a stub, held until the stop is
/// counted.
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
fn a_first_stop_takes_the_place_of_the_live_line() {
    use common::heard::wait_until;
    use std::fs::{self, File};
    use std::process::Command;

    const REDRAW: &str = "\r\x1b[2K";
    const STOPPING: &str = "hgl: stopping when the native tool has ended";

    let root = scratch("live_stop");
    stub_tools::tools(&root);
    write(&root, "src/a.hgl", "module a\ntest holds { assert true }\n");
    let (held, stderr) = (root.join("ninja"), root.join("stderr"));
    let stdout = root.join("stdout");
    let mut hgl = stub_tools::command(&root)
        .env(PROGRESS, "live")
        .env("NINJA_HELD", &held)
        .env_remove("NINJA_STATUS")
        .stdout(File::create(&stdout).unwrap())
        .stderr(File::create(&stderr).unwrap())
        .spawn()
        .unwrap();
    let said = || fs::read_to_string(&stderr).unwrap();
    // A line drawn in place ends with its time, and has no line end yet.
    let drawn = |said: &str| {
        let last = said.rsplit('\n').next().unwrap();
        last.contains(&format!("{REDRAW}hgl: ")) && last.ends_with("s)")
    };
    let started = wait_until(|| held.is_file() || hgl.try_wait().unwrap().is_some());
    let live = started && held.is_file() && wait_until(|| drawn(&said()));
    let sent = live
        && Command::new("kill")
            .args(["-INT", &hgl.id().to_string()])
            .status()
            .unwrap()
            .success();
    let counted = sent && wait_until(|| said().contains(STOPPING));
    // Before the checks, so that a failure leaves nothing held.
    fs::write(held.with_extension("release"), "").unwrap();
    let ended = wait_until(|| hgl.try_wait().unwrap().is_some());
    if !ended {
        let _ = hgl.kill();
    }
    let status = hgl.wait().unwrap();
    let said = said();
    // Why a build did not get as far as Ninja is in the results.
    let results = fs::read_to_string(&stdout).unwrap();
    assert!(
        live,
        "a live line is drawn while Ninja runs: {said:?}\n{results}"
    );
    assert!(counted, "hgl counted the stop: {said:?}");
    assert!(ended && !status.success(), "{status}: {said:?}");
    let (before, _) = said.split_once(STOPPING).unwrap();
    let before = before.strip_suffix(REDRAW);
    assert!(before.is_some_and(drawn), "{said:?}");
}
