//! How `hgl check`, `test`, `build` and `run` show their progress on
//! standard error (hgl-compiler#1941).
//!
//! The stages and the target driver mark each phase through
//! [`hgl_driver::progress`]; this module chooses where that goes and
//! draws it. There are three forms:
//!
//! - **live**: one line, drawn again in place as the phase advances, on
//!   a terminal. A finished phase's line stays.
//! - **plain**: a line when each phase ends, and one every ten seconds
//!   while a long phase goes on, for an IDE's console or a CI log.
//! - **json**: one JSON object per line for each step of each phase and
//!   one for the summary, for a program reading the stream.
//!
//! Every form ends with a summary. `--quiet` shows none of it; what the
//! command prints of its diagnostics and results does not change.
//! `docs/architecture/cli.md` documents the forms and the JSON fields.

use std::io::{IsTerminal as _, Write as _};
use std::time::{Duration, Instant};

use clap::ValueEnum;
use hgl_driver::progress::{self, Phase, Sink, Status, Step, Summary};
use hgl_driver::report::count;
use serde_json::json;

/// The version of the JSON events. A field added keeps it; a field
/// removed or changed in meaning raises it.
const EVENTS_VERSION: u32 = 1;

/// How often a plain line is printed for a phase still going on.
const PLAIN_EVERY: Duration = Duration::from_secs(10);

/// How often a live line is drawn again as its counts change.
const LIVE_EVERY: Duration = Duration::from_millis(100);

/// How long a phase goes on before its live line is drawn.
const LIVE_AFTER: Duration = Duration::from_millis(200);

/// The form of the progress, as `--progress` and `HGL_PROGRESS` give it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Mode {
    /// Live on a terminal, plain otherwise; JSON where the command's
    /// own output is JSON.
    #[default]
    Auto,
    /// One line drawn again in place.
    Live,
    /// A line when each phase ends.
    Plain,
    /// JSON events, one per line.
    Json,
    /// No progress.
    Off,
}

impl Mode {
    /// The form `self` comes to, for a command whose own output is JSON
    /// when `json` is true.
    fn resolved(self, json: bool) -> Mode {
        match self {
            Mode::Auto if json => Mode::Json,
            Mode::Auto => {
                let dumb = std::env::var_os("TERM").is_some_and(|term| term == "dumb");
                if std::io::stderr().is_terminal() && !dumb {
                    Mode::Live
                } else {
                    Mode::Plain
                }
            }
            chosen => chosen,
        }
    }
}

/// The variable that gives the form where `--progress` does not.
pub const VARIABLE: &str = "HGL_PROGRESS";

/// The form the option gave, `given`, or else the one [`VARIABLE`]
/// gives, or else [`Mode::Auto`]. The variable is read only for a
/// command that shows progress, and only where the option gave none,
/// so a value the option replaces is never an error.
pub fn chosen(given: Option<Mode>) -> Result<Mode, String> {
    chosen_from(given, std::env::var_os(VARIABLE))
}

/// [`chosen`], with `variable` the value of [`VARIABLE`].
fn chosen_from(given: Option<Mode>, variable: Option<std::ffi::OsString>) -> Result<Mode, String> {
    match (given, variable) {
        (Some(mode), _) => Ok(mode),
        (None, None) => Ok(Mode::Auto),
        (None, Some(value)) => {
            let value = value.to_string_lossy();
            Mode::from_str(&value, false).map_err(|_| {
                format!(
                    "invalid value '{value}' for {VARIABLE}: it is one of auto, live, plain, json, off"
                )
            })
        }
    }
}

/// Installs the reporter for a command, in the form `mode` comes to;
/// none where `quiet` is set or the form is off. `json` says whether
/// the command's own output is JSON.
pub fn install(mode: Mode, quiet: bool, json: bool) {
    if quiet {
        return;
    }
    let tick = match mode.resolved(json) {
        Mode::Live => {
            progress::install(Box::new(Live::default()));
            Some(LIVE_EVERY)
        }
        Mode::Plain => {
            progress::install(Box::new(Plain::default()));
            Some(Duration::from_secs(1))
        }
        Mode::Json => {
            progress::install(Box::new(Json));
            None
        }
        Mode::Auto | Mode::Off => None,
    };
    // A long phase that counts nothing still shows its time passing.
    // The thread ends with the process.
    if let Some(every) = tick {
        std::thread::spawn(move || {
            while progress::tick() {
                std::thread::sleep(every);
            }
        });
    }
}

/// Writes `text` to standard error at once. A failure to write progress
/// is not the command's failure.
fn say(text: &str) {
    let mut stderr = std::io::stderr().lock();
    let _ = stderr.write_all(text.as_bytes());
    let _ = stderr.flush();
}

/// What a person reads a phase as.
fn label(phase: Phase) -> &'static str {
    match phase {
        Phase::Runtime => "preparing the runtime library",
        _ => phase.name(),
    }
}

/// A time as a person reads it: `0.42s`, `12.30s`, `3m05s`.
fn seconds(time: Duration) -> String {
    let whole = time.as_secs();
    if whole >= 60 {
        format!("{}m{:02}s", whole / 60, whole % 60)
    } else {
        format!("{:.2}s", time.as_secs_f64())
    }
}

/// What a phase has counted: `3 files, 2 modules`, `4 of 9 units`.
/// `running` adds the items in progress, for a phase still going on.
fn counted(status: &Status, running: bool) -> Option<String> {
    let total = status.total?;
    let noun = match status.phase {
        Phase::Reading => {
            let files = count(total, "file");
            return Some(match status.modules {
                Some(modules) => format!("{files}, {}", count(modules, "module")),
                None => files,
            });
        }
        Phase::Generating => return Some(count(total, "unit")),
        Phase::Compiling => "unit",
        Phase::Linking => "executable",
        Phase::Testing => "case",
        Phase::Checking | Phase::Lowering | Phase::Runtime | Phase::Running => return None,
    };
    let mut text = format!("{} of {}", status.done, count(total, noun));
    if let (true, Some(now)) = (running, status.running.filter(|&now| now > 0)) {
        text.push_str(&format!(", {now} running"));
    }
    Some(text)
}

/// The line of a phase: `hgl: compiling: 4 of 9 units (3.20s)` once it
/// has ended, and `hgl: compiling... 4 of 9 units, 2 running (3.20s)`
/// while it goes on.
fn line(status: &Status) -> String {
    let going = status.step != Step::End;
    let label = label(status.phase);
    let time = seconds(status.elapsed);
    match (counted(status, going), going) {
        (Some(counts), false) => format!("hgl: {label}: {counts} ({time})"),
        (Some(counts), true) => format!("hgl: {label}... {counts} ({time})"),
        (None, false) => format!("hgl: {label} ({time})"),
        (None, true) => format!("hgl: {label}... ({time})"),
    }
}

/// The line that says a phase has begun, for one that is not drawn in
/// place: `hgl: running...`.
fn started(status: &Status) -> String {
    format!("hgl: {}...\n", label(status.phase))
}

/// The summary's line: what was read, reported and built, then the time
/// of each phase and of the whole.
fn summary_line(summary: &Summary) -> String {
    let mut parts = Vec::new();
    if let Some(files) = summary.files {
        parts.push(count(files, "file"));
    }
    if let Some(modules) = summary.modules {
        parts.push(count(modules, "module"));
    }
    parts.push(count(summary.diagnostics, "diagnostic"));
    if summary.build_reused {
        parts.push("the build reused from the cache".to_string());
    }
    if let Some(compiled) = summary.compiled {
        parts.push(format!("{} compiled", count(compiled, "unit")));
    }
    if let Some(reused) = summary.reused {
        parts.push(format!("{reused} reused"));
    }
    let times: Vec<String> = summary
        .phases
        .iter()
        .map(|(phase, time)| format!("{} {}", phase.name(), seconds(*time)))
        .collect();
    format!(
        "hgl: done: {}; {}; {} in all",
        parts.join(", "),
        times.join(", "),
        seconds(summary.elapsed)
    )
}

/// Goes back to the start of the terminal's line (`\r`) and clears it
/// (`ESC [2K`), so that new text replaces the old.
const REDRAW: &str = "\r\x1b[2K";

/// Lines drawn in place on a terminal.
#[derive(Default)]
struct Live {
    /// When the live line was last drawn.
    drawn: Option<Instant>,
}

impl Live {
    /// What to write to the terminal for `status`, if anything.
    fn text(&mut self, status: &Status) -> Option<String> {
        // An application writes to the same terminal while it runs, so
        // its phase has a line of its own and is not drawn in place.
        let in_place = status.phase != Phase::Running;
        match status.step {
            // Only a line drawn in place is cleared: what else is on the
            // terminal's line, such as an application's last output, is
            // kept.
            Step::End => {
                let clear = if self.drawn.take().is_some() {
                    REDRAW
                } else {
                    ""
                };
                Some(format!("{clear}{}\n", line(status)))
            }
            Step::Begin if !in_place => Some(started(status)),
            Step::Advance if !in_place => None,
            // A phase shorter than this is not drawn in place: an error
            // printed as a command starts stays on a line of its own.
            Step::Begin | Step::Advance if status.elapsed < LIVE_AFTER => None,
            Step::Advance if self.drawn.is_some_and(|drawn| drawn.elapsed() < LIVE_EVERY) => None,
            Step::Begin | Step::Advance => {
                self.drawn = Some(Instant::now());
                Some(format!("{REDRAW}{}", line(status)))
            }
        }
    }
}

impl Sink for Live {
    /// A notice takes the place of the live line, which has no line end. The
    /// next tick draws that again below it.
    fn line_start(&self) -> &'static str {
        REDRAW
    }

    fn update(&mut self, status: &Status) {
        if let Some(text) = self.text(status) {
            say(&text);
        }
    }

    fn summary(&mut self, summary: &Summary) {
        say(&format!("{}\n", summary_line(summary)));
    }
}

/// Plain lines, for a reader that is not a terminal.
#[derive(Default)]
struct Plain {
    /// When the open phase began, or last had a line printed.
    printed: Option<Instant>,
}

impl Sink for Plain {
    fn update(&mut self, status: &Status) {
        match status.step {
            // A running application prints to the same stream, and may
            // run without end: its start has a line, and no tick does.
            Step::Begin if status.phase == Phase::Running => say(&started(status)),
            Step::Begin => self.printed = Some(Instant::now()),
            Step::Advance if status.phase == Phase::Running => {}
            Step::Advance => {
                if self
                    .printed
                    .is_some_and(|printed| printed.elapsed() >= PLAIN_EVERY)
                {
                    say(&format!("{}\n", line(status)));
                    self.printed = Some(Instant::now());
                }
            }
            Step::End => {
                say(&format!("{}\n", line(status)));
                self.printed = None;
            }
        }
    }

    fn summary(&mut self, summary: &Summary) {
        say(&format!("{}\n", summary_line(summary)));
    }
}

/// JSON events, one object per line.
struct Json;

impl Sink for Json {
    fn update(&mut self, status: &Status) {
        let event = json!({
            "version": EVENTS_VERSION,
            "event": "phase",
            "phase": status.phase.name(),
            "step": status.step.name(),
            "done": status.done,
            "total": status.total,
            "running": status.running,
            "modules": status.modules,
            "elapsed": status.elapsed.as_secs_f64(),
        });
        // The application inherits stderr and may leave a partial line.
        let boundary = if status.phase == Phase::Running && status.step == Step::End {
            "\n"
        } else {
            ""
        };
        say(&format!("{boundary}{event}\n"));
    }

    fn summary(&mut self, summary: &Summary) {
        let phases: Vec<_> = summary
            .phases
            .iter()
            .map(|(phase, time)| json!({ "phase": phase.name(), "elapsed": time.as_secs_f64() }))
            .collect();
        let event = json!({
            "version": EVENTS_VERSION,
            "event": "summary",
            "files": summary.files,
            "modules": summary.modules,
            "diagnostics": summary.diagnostics,
            "compiled": summary.compiled,
            "reused": summary.reused,
            "buildReused": summary.build_reused,
            "phases": phases,
            "elapsed": summary.elapsed.as_secs_f64(),
        });
        say(&format!("{event}\n"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(phase: Phase, step: Step, done: usize, total: Option<usize>) -> Status {
        Status {
            phase,
            step,
            done,
            total,
            running: Some(2),
            modules: None,
            elapsed: Duration::from_millis(3_204),
        }
    }

    #[test]
    fn a_phase_line_ends_with_its_time() {
        let mut reading = status(Phase::Reading, Step::End, 3, Some(3));
        reading.modules = Some(2);
        assert_eq!(line(&reading), "hgl: reading: 3 files, 2 modules (3.20s)");
        assert_eq!(
            line(&status(Phase::Checking, Step::End, 0, None)),
            "hgl: checking (3.20s)"
        );
        assert_eq!(
            line(&status(Phase::Runtime, Step::End, 0, None)),
            "hgl: preparing the runtime library (3.20s)"
        );
        assert_eq!(
            line(&status(Phase::Compiling, Step::Advance, 4, Some(9))),
            "hgl: compiling... 4 of 9 units, 2 running (3.20s)"
        );
        assert_eq!(
            line(&status(Phase::Compiling, Step::End, 9, Some(9))),
            "hgl: compiling: 9 of 9 units (3.20s)"
        );
        assert_eq!(
            line(&status(Phase::Testing, Step::End, 1, Some(1))),
            "hgl: testing: 1 of 1 case (3.20s)"
        );
    }

    /// The end of a phase clears the line only where one was drawn in
    /// place: an application's last output on that line is kept.
    #[test]
    fn a_live_end_clears_only_a_line_it_drew() {
        let mut live = Live::default();
        let ran = status(Phase::Running, Step::End, 0, None);
        assert_eq!(live.text(&ran).as_deref(), Some("hgl: running (3.20s)\n"));
        let compiling = status(Phase::Compiling, Step::Advance, 4, Some(9));
        assert_eq!(
            live.text(&compiling).as_deref(),
            Some("\r\x1b[2Khgl: compiling... 4 of 9 units, 2 running (3.20s)")
        );
        let ended = status(Phase::Compiling, Step::End, 9, Some(9));
        assert_eq!(
            live.text(&ended).as_deref(),
            Some("\r\x1b[2Khgl: compiling: 9 of 9 units (3.20s)\n")
        );
        assert_eq!(
            live.text(&ended).as_deref(),
            Some("hgl: compiling: 9 of 9 units (3.20s)\n")
        );
    }

    #[test]
    fn the_option_is_taken_over_the_variable_which_is_then_not_read() {
        let unknown = Some("unknown".into());
        assert_eq!(chosen_from(Some(Mode::Off), unknown.clone()), Ok(Mode::Off));
        assert_eq!(chosen_from(None, Some("plain".into())), Ok(Mode::Plain));
        assert_eq!(chosen_from(None, None), Ok(Mode::Auto));
        let error = chosen_from(None, unknown).unwrap_err();
        assert!(
            error.starts_with("invalid value 'unknown' for HGL_PROGRESS"),
            "{error}"
        );
    }

    #[test]
    fn a_time_past_a_minute_is_in_minutes_and_seconds() {
        assert_eq!(seconds(Duration::from_millis(420)), "0.42s");
        assert_eq!(seconds(Duration::from_secs(185)), "3m05s");
    }

    #[test]
    fn the_summary_says_what_was_read_built_and_timed() {
        let summary = Summary {
            files: Some(3),
            modules: Some(2),
            diagnostics: 1,
            compiled: Some(4),
            reused: Some(1),
            build_reused: false,
            phases: vec![
                (Phase::Reading, Duration::from_millis(10)),
                (Phase::Runtime, Duration::from_millis(20)),
                (Phase::Compiling, Duration::from_secs(2)),
            ],
            elapsed: Duration::from_millis(2_030),
        };
        assert_eq!(
            summary_line(&summary),
            "hgl: done: 3 files, 2 modules, 1 diagnostic, 4 units compiled, 1 reused; \
             reading 0.01s, runtime 0.02s, compiling 2.00s; 2.03s in all"
        );
    }

    #[test]
    fn auto_is_json_where_the_output_is_json() {
        assert_eq!(Mode::Auto.resolved(true), Mode::Json);
        assert_eq!(Mode::Plain.resolved(true), Mode::Plain);
        assert_eq!(Mode::Off.resolved(false), Mode::Off);
    }
}
