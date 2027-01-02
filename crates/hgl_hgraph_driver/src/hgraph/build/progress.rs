//! The compile and link phases of a build, read from Ninja as it runs
//! (hgl-compiler#1941).
//!
//! Ninja prints a status line as each step of the build finishes, in the
//! form its `NINJA_STATUS` variable gives. The build sets that form to a
//! fresh per-build [`Steps::format`], which this module reads back: the
//! steps finished, the steps in the build, the steps running, then the
//! step's description, `compile ...` or `link ...` as `build.ninja` names
//! them. A dry run first, which builds nothing, says how many steps of each
//! kind the build will run, so that each phase has its total from the start.
//!
//! A step's status line is when it ended, and so moves the phases on at
//! once: linking begins as the last compile ends, not when the next line
//! comes, which for a single link is only once it has linked. Whether a
//! compile succeeded is known once the lines right after its status line are
//! not Ninja's `FAILED:` line and the step's command (`super::is_failed_step`),
//! and only that is counted as a unit compiled.
//!
//! Only a command that reports progress reads Ninja this way, and only
//! where the caller has not set `NINJA_STATUS`: a form of the caller's
//! own is kept, and the build is then one phase that counts nothing. A
//! line is given back to the build's own output as Ninja's default form
//! would have printed it, so what a failed build says does not change.

use std::collections::BTreeSet;
use std::collections::hash_map::RandomState;
use std::hash::BuildHasher as _;
use std::io;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

use hgl_driver::progress::{self, Phase};

/// The variable that gives Ninja the form of its status line.
pub(super) const STATUS: &str = "NINJA_STATUS";

/// The prefix used for Ninja's dry run, which runs no tools.
const DRY_PREFIX: &str = "[hgl ";

/// The status line's form for a dry run: finished, total and running steps.
const DRY_FORMAT: &str = "[hgl %f/%t %r] ";

/// The form Ninja has where the variable is not set, in which [`Steps::line`]
/// gives a line back.
pub(super) const DEFAULT: &str = "[%f/%t] ";

/// A fresh status prefix for one build, so lines echoed from an earlier build
/// cannot be mistaken for this build's Ninja status lines (#6064).
fn unique_prefix() -> String {
    static RUNS: AtomicU64 = AtomicU64::new(0);
    let run = RUNS.fetch_add(1, Ordering::Relaxed);
    let tag = RandomState::new().hash_one((std::process::id(), run));
    format!("[hgl-{run:x}-{tag:016x} ")
}

/// Whether `line` is Ninja's status line of a step, in the form `form` of
/// its variable: the form's text, with a value at each `%` letter, and then a
/// description as `build.ninja` writes them. A tool can print a line that
/// begins as the form does, so the whole form and the description count.
pub(super) fn is_status(line: &str, form: &str) -> bool {
    // Where a part of the form can end in the line: a value has no fixed
    // length, and two can stand side by side. Each place is kept once, so the
    // work is bounded by the lengths of the form and the line.
    let mut ends = BTreeSet::from([0]);
    let mut signs = form.chars();
    while let Some(sign) = signs.next() {
        let value = sign == '%' && signs.next() != Some('%');
        ends = ends
            .into_iter()
            .flat_map(|start| {
                let rest = &line[start..];
                let (least, most) = if value {
                    // A count, a rate, a share or a time, which is a few signs
                    // long. `%p` pads its share with spaces.
                    let signs = rest.bytes().take(16);
                    let widest = signs
                        .take_while(|sign| sign.is_ascii_digit() || b" .:%?".contains(sign))
                        .count();
                    (1, widest)
                } else {
                    let length = sign.len_utf8();
                    (length, if rest.starts_with(sign) { length } else { 0 })
                };
                (least..=most).map(move |length| start + length)
            })
            .collect();
    }
    ends.into_iter().any(|end| {
        ["compile ", "precompile ", "link "]
            .iter()
            .any(|step| line[end..].starts_with(step))
    })
}

/// The kind of a build step, from its description in `build.ninja`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Compile,
    Link,
}

/// One status line read back.
#[derive(PartialEq, Eq, Debug)]
struct Line<'a> {
    finished: usize,
    total: usize,
    running: usize,
    description: &'a str,
}

impl<'a> Line<'a> {
    /// Reads a line Ninja printed with `prefix` (`<prefix>%f/%t %r] `); `None` for any other.
    fn read(line: &'a str, prefix: &str) -> Option<Self> {
        let rest = line.strip_prefix(prefix)?;
        let (counts, description) = rest.split_once("] ")?;
        let (finished, rest) = counts.split_once('/')?;
        let (total, running) = rest.split_once(' ')?;
        Some(Self {
            finished: finished.parse().ok()?,
            total: total.parse().ok()?,
            running: running.parse().ok()?,
            description,
        })
    }

    fn kind(&self) -> Option<Kind> {
        if self.description.starts_with("compile ") {
            Some(Kind::Compile)
        } else if self.description.starts_with("link ") {
            Some(Kind::Link)
        } else {
            None
        }
    }
}

/// The compile and link steps a dry run found the build has to run.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Planned {
    compiles: usize,
    links: usize,
}

/// State of the compile whose status line was read last.
#[derive(Default)]
enum Pending {
    /// No compile is waiting to be confirmed.
    #[default]
    None,
    /// Its status line was just read: Ninja prints `FAILED: ` on the next line
    /// if it failed.
    Status,
    /// A `FAILED: ` line followed its status line: Ninja prints the step's
    /// command on the next line if it failed.
    Failed(String),
}

/// The build's steps of each kind, and how many of each have finished.
pub(super) struct Steps {
    /// The per-build prefix that Ninja prints on each status line.
    prefix: String,
    /// What the dry run found, or `None` where it failed: the totals are
    /// then unknown, which is not the same as none.
    planned: Option<Planned>,
    /// The latest completion ordinal Ninja reported, across both kinds.
    last_finished: usize,
    /// Compiles that have ended, failed or not: the phase's count.
    ended: usize,
    /// Compiles known to have succeeded: the units compiled.
    compiled: usize,
    failed: usize,
    /// Links that have ended.
    linked: usize,
    /// Whether the linking phase has begun.
    linking: bool,
    objects: usize,
    /// Whether the compile whose status line was read last is still to
    /// be confirmed, matching `first_failure` in `build.rs`.
    pending: Pending,
    /// The steps shown running last, in the phase shown.
    running: usize,
}

/// Adds the arguments of a dry run to `command`, a launch of Ninja: it
/// says which steps building `targets` in `directory` would run, in
/// [`DRY_FORMAT`], and builds nothing.
pub(super) fn dry_run<'c>(
    command: &'c mut Command,
    directory: &Path,
    targets: &[String],
) -> &'c mut Command {
    command
        .arg("-n")
        .arg("-C")
        .arg(directory)
        .args(["-k", "0"])
        .args(targets)
        .env(STATUS, DRY_FORMAT)
}

impl Steps {
    /// Reads the steps the build will run from what its dry run, `dry`,
    /// printed, and begins the first phase. `objects` is how many
    /// objects the targets need, compiled or not.
    pub(super) fn planned(dry: &io::Result<Output>, objects: usize) -> Self {
        let planned = match dry {
            Ok(dry) if dry.status.success() => {
                let mut planned = Planned {
                    compiles: 0,
                    links: 0,
                };
                for line in String::from_utf8_lossy(&dry.stdout).lines() {
                    match Line::read(line, DRY_PREFIX).and_then(|line| line.kind()) {
                        Some(Kind::Compile) => planned.compiles += 1,
                        Some(Kind::Link) => planned.links += 1,
                        None => {}
                    }
                }
                Some(planned)
            }
            // The build itself says why its dry run failed.
            _ => None,
        };
        let mut steps = Self::new(planned, objects);
        match planned {
            Some(planned) if planned.compiles > 0 => {
                progress::begin_counted(Phase::Compiling, planned.compiles);
            }
            Some(planned) if planned.links > 0 => {
                progress::begin_counted(Phase::Linking, planned.links);
                steps.linking = true;
            }
            Some(_) => {}
            None => progress::begin(Phase::Compiling),
        }
        steps
    }

    fn new(planned: Option<Planned>, objects: usize) -> Self {
        Self {
            prefix: unique_prefix(),
            planned,
            last_finished: 0,
            ended: 0,
            compiled: 0,
            failed: 0,
            linked: 0,
            linking: false,
            objects,
            pending: Pending::None,
            running: 0,
        }
    }

    /// The `NINJA_STATUS` format for this build.
    pub(super) fn format(&self) -> String {
        format!("{}%f/%t %r] ", self.prefix)
    }

    /// Reads one line of the build's output, and gives it back as
    /// Ninja's default status form would have printed it.
    pub(super) fn line(&mut self, text: &str) -> String {
        match std::mem::take(&mut self.pending) {
            Pending::Status if text.starts_with("FAILED: ") => {
                self.pending = Pending::Failed(text.to_string());
                return text.to_string();
            }
            Pending::Failed(header) if super::is_failed_step(&header, text) => {
                self.failed += 1;
                return text.to_string();
            }
            Pending::Status | Pending::Failed(_) => {
                self.compiled += 1;
            }
            Pending::None => {}
        }
        let Some(line) = Line::read(text, &self.prefix) else {
            return text.to_string();
        };
        // Ninja's completion ordinal increases across compiles and links.
        // Echoed status text is tool output, not a Ninja status line: leave it
        // untouched so neither progress nor `first_failure` treats it as one.
        if line.finished <= self.last_finished {
            return text.to_string();
        }
        let printed = format!("[{}/{}] {}", line.finished, line.total, line.description);
        self.last_finished = line.finished;
        match line.kind() {
            Some(Kind::Compile) => {
                self.ended += 1;
                self.pending = Pending::Status;
            }
            Some(Kind::Link) => self.linked += 1,
            None => {}
        }
        // Ninja prints a step's status line before it stops counting the
        // step as running.
        self.show(line.running.saturating_sub(1));
        printed
    }

    /// Counts the compile still to be confirmed as compiled: no
    /// `FAILED:` line and command followed its status line.
    fn confirm(&mut self) {
        if !matches!(std::mem::take(&mut self.pending), Pending::None) {
            self.compiled += 1;
        }
    }

    /// Moves the phases on to the steps that have ended, with `running`
    /// steps still running. A phase shows no more running than it has
    /// steps left: those beyond are of the next phase.
    fn show(&mut self, running: usize) {
        let Some(planned) = self.planned else {
            self.running = running;
            progress::advance(Phase::Compiling, self.ended, Some(running));
            return;
        };
        if !self.linking {
            self.running = running.min(planned.compiles.saturating_sub(self.ended));
            progress::advance(Phase::Compiling, self.ended, Some(self.running));
            // Linking begins when every compile has ended, failed or not:
            // with `-k 0` Ninja then runs each link that does not need a
            // failed unit, maybe none. A link that ended while units
            // still compiled is counted when linking begins.
            if planned.links > 0 && self.ended >= planned.compiles {
                progress::begin_counted(Phase::Linking, planned.links);
                self.linking = true;
            }
        }
        if self.linking {
            self.running = running.min(planned.links.saturating_sub(self.linked));
            progress::advance(Phase::Linking, self.linked, Some(self.running));
        }
    }

    /// Ends the build's phase and counts its units.
    pub(super) fn finish(mut self) {
        self.confirm();
        if let Some(planned) = self.planned
            && !self.linking
            && self.linked > 0
        {
            progress::begin_counted(Phase::Linking, planned.links);
            progress::advance(Phase::Linking, self.linked, None);
        }
        progress::end();
        let reused = self
            .planned
            .map(|planned| self.objects.saturating_sub(planned.compiles));
        progress::units(self.compiled, reused);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn steps(compiles: usize, links: usize) -> Steps {
        Steps::new(Some(Planned { compiles, links }), 3)
    }

    fn status(steps: &Steps, rest: &str) -> String {
        format!("{}{rest}", steps.prefix)
    }

    #[test]
    fn a_status_line_is_read_back_and_other_lines_are_not() {
        assert_eq!(
            Line::read("[hgl 3/7 2] compile modules/mod-demo.cpp", DRY_PREFIX),
            Some(Line {
                finished: 3,
                total: 7,
                running: 2,
                description: "compile modules/mod-demo.cpp",
            })
        );
        assert_eq!(
            Line::read("[3/7] compile modules/mod-demo.cpp", DRY_PREFIX),
            None
        );
        assert_eq!(
            Line::read("modules/mod-demo.cpp:3:1: error: oops", DRY_PREFIX),
            None
        );
        assert_eq!(Line::read("[hgl 3/x 2] link bin/demo", DRY_PREFIX), None);
    }

    #[test]
    fn a_status_line_is_told_by_its_whole_form() {
        for (line, form) in [
            ("[3/7] compile modules/a.cpp", DEFAULT),
            ("[3/7] precompile modules/core.h", DEFAULT),
            (" 42% 1.250s> link bin/demo", "%p %es> "),
            ("100%: link bin/demo", "%f%%: "),
            ("compile modules/a.cpp", ""),
            ("371.20042% link bin/demo", "%f%r%o%p "),
        ] {
            assert!(is_status(line, form), "{line}");
        }
        for (line, form) in [
            ("[compiler] error: oops", DEFAULT),
            ("[3/7] error: oops", DEFAULT),
            ("[x/7] compile modules/a.cpp", DEFAULT),
            ("[3/7] compile modules/a.cpp", "%p %es> "),
            ("", DEFAULT),
        ] {
            assert!(!is_status(line, form), "{line}");
        }
        // Values side by side can share out a long number in very many ways.
        // This ends at once only where each place in the line is read once.
        let digits = "1".repeat(400);
        assert!(!is_status(&digits, &"%f".repeat(100)));
        assert!(!is_status(&digits, "%e%f%r%u%t%o%c%p%w%W%P%E "));
    }

    #[test]
    fn a_line_is_given_back_in_ninjas_default_form() {
        let mut steps = steps(1, 1);
        assert_eq!(
            steps.line(&status(&steps, "1/2 1] compile modules/a.cpp")),
            "[1/2] compile modules/a.cpp"
        );
        assert_eq!(
            steps.line(&status(&steps, "2/2 0] link bin/a")),
            "[2/2] link bin/a"
        );
        assert_eq!(steps.line("warning: kept"), "warning: kept");
        assert_eq!((steps.compiled, steps.linked, steps.linking), (1, 1, true));
    }

    /// #5943, #6022, #6064: the failed step is looked for in the lines as given
    /// back, so in the default form also where Ninja printed them in
    /// [`Steps::format`], and the progress counter agrees with the summary on
    /// `FAILED:` output or an earlier build's status lines from a compile that
    /// succeeded.
    #[test]
    fn the_failed_step_is_found_in_the_lines_given_back() {
        let earlier = steps(2, 0);
        for warning in [
            "a.cpp:1: note: try again\nFAILED: obj/a.o\ng++ -c a.cpp -o obj/a.o".to_string(),
            "[hgl 1/2 1] compile a.cpp\nFAILED: obj/a.o\ng++ -c a.cpp -o obj/a.o".to_string(),
            "[hgl 2/2 1] compile b.cpp".to_string(),
            status(&earlier, "2/2 1] compile b.cpp"),
            "FAILED: optional check".to_string(),
            "FAILED: optional check\na.cpp:1: note: of the check".to_string(),
        ] {
            let mut steps = steps(2, 0);
            assert_ne!(earlier.format(), steps.format());
            let first = status(&steps, "1/2 1] compile a.cpp");
            let second = status(&steps, "2/2 1] compile b.cpp");
            let printed = format!(
                "{first}\n{warning}\n\
                 {second}\nFAILED: [code=1] obj/b.o\n\
                 g++ -c b.cpp -o obj/b.o\nb.cpp:1:1: error: oops\n\
                 ninja: build stopped: subcommand failed.\n"
            );
            let given: Vec<String> = printed.lines().map(|line| steps.line(line)).collect();
            steps.confirm();
            assert_eq!(
                (steps.ended, steps.compiled, steps.failed),
                (2, 1, 1),
                "{warning}"
            );
            assert_eq!(
                super::super::first_failure(&given.join("\n"), DEFAULT),
                "FAILED: [code=1] obj/b.o\nb.cpp:1:1: error: oops",
                "{warning}"
            );
        }
        // Replaying the current build's already-seen status line also leaves the
        // real failure intact.
        let mut replayed = steps(2, 0);
        let first = status(&replayed, "1/2 1] compile a.cpp");
        let second = status(&replayed, "2/2 1] compile b.cpp");
        let printed = format!(
            "{first}\n{first}\nFAILED: obj/a.o\ng++ -c a.cpp -o obj/a.o\n\
             {second}\nFAILED: [code=1] obj/b.o\n\
             g++ -c b.cpp -o obj/b.o\nb.cpp:1:1: error: oops\n\
             ninja: build stopped: subcommand failed.\n"
        );
        let given: Vec<String> = printed.lines().map(|line| replayed.line(line)).collect();
        replayed.confirm();
        assert_eq!(
            (replayed.ended, replayed.compiled, replayed.failed),
            (2, 1, 1)
        );
        assert_eq!(
            super::super::first_failure(&given.join("\n"), DEFAULT),
            "FAILED: [code=1] obj/b.o\nb.cpp:1:1: error: oops"
        );
        // A `FAILED:` warning on the last line of the build is no failure either.
        let mut last = steps(1, 0);
        let only = status(&last, "1/1 1] compile a.cpp");
        last.line(&only);
        last.line("FAILED: optional check");
        last.confirm();
        assert_eq!((last.ended, last.compiled, last.failed), (1, 1, 0));
    }

    /// Ninja prints the last compile's status line as it ends, and the
    /// link's only once it has linked: linking is under way in between.
    #[test]
    fn linking_begins_as_the_last_compile_ends_before_the_link_does() {
        let mut steps = steps(2, 1);
        let first = status(&steps, "1/3 1] compile modules/a.cpp");
        steps.line(&first);
        assert_eq!((steps.ended, steps.compiled, steps.linking), (1, 0, false));
        // An echoed status line right after the real one is not `FAILED:`, so
        // the compile succeeded, while the replay itself is kept untouched and
        // moves nothing on.
        assert_eq!(steps.line(&first), first);
        assert_eq!((steps.ended, steps.compiled, steps.linking), (1, 1, false));
        let second = status(&steps, "2/3 1] compile entries/main.cpp");
        steps.line(&second);
        assert_eq!((steps.ended, steps.linking, steps.linked), (2, true, 0));
        // Its success is known once the next line is not `FAILED:`.
        assert_eq!(steps.compiled, 1);
        let last = status(&steps, "3/3 0] link bin/main");
        steps.line(&last);
        steps.line(&last);
        steps.line(&first);
        steps.confirm();
        assert_eq!((steps.ended, steps.compiled, steps.linked), (2, 2, 1));
    }

    /// Where the last compile fails, linking has begun as it ended; Ninja
    /// then runs only the links that do not need it, maybe none.
    #[test]
    fn a_last_compile_that_fails_is_not_counted_as_compiled() {
        let mut steps = steps(2, 1);
        let first = status(&steps, "1/3 1] compile modules/a.cpp");
        let second = status(&steps, "2/3 0] compile entries/main.cpp");
        steps.line(&first);
        steps.line(&second);
        steps.line("FAILED: [code=1] obj/entries/main.o");
        steps.line("g++ -c entries/main.cpp -o obj/entries/main.o");
        steps.line("ninja: build stopped: subcommand failed.");
        steps.confirm();
        assert_eq!(
            (steps.ended, steps.compiled, steps.failed, steps.linked),
            (2, 1, 1, 0)
        );
    }

    #[test]
    fn a_replayed_status_does_not_turn_a_failed_compile_into_a_success() {
        let mut steps = steps(1, 0);
        let compile = status(&steps, "1/1 1] compile modules/a.cpp");
        steps.line(&compile);
        steps.line("FAILED: [code=1] obj/modules/a.o");
        steps.line("g++ -c modules/a.cpp -o obj/modules/a.o");
        steps.line(&compile);
        steps.confirm();
        assert_eq!((steps.ended, steps.compiled, steps.failed), (1, 0, 1));
    }

    /// Ninja counts the step a status line reports among those running.
    /// Running steps beyond a phase's last are not shown in it.
    #[test]
    fn the_step_a_line_reports_is_not_shown_running() {
        let mut two = steps(2, 1);
        let first = status(&two, "1/3 2] compile modules/a.cpp");
        two.line(&first);
        assert_eq!(two.running, 1);
        // The last compile, failed: linking begins with nothing running.
        let second = status(&two, "2/3 1] compile entries/main.cpp");
        two.line(&second);
        two.line("FAILED: [code=1] obj/entries/main.o");
        two.line("g++ -c entries/main.cpp -o obj/entries/main.o");
        assert_eq!((two.linking, two.running), (true, 0));
        let mut one = steps(1, 1);
        let only = status(&one, "1/2 3] compile modules/a.cpp");
        one.line(&only);
        assert_eq!((one.linking, one.running), (true, 1));
    }

    /// Ninja prints a failed step's status line, then `FAILED:` and its command.
    #[test]
    fn a_failed_compile_is_not_counted_and_linking_begins_as_the_compiles_end() {
        let mut steps = steps(3, 1);
        for line in [
            status(&steps, "1/4 3] compile modules/a.cpp"),
            status(&steps, "2/4 2] compile modules/b.cpp"),
            "FAILED: [code=1] obj/modules/b.o".to_string(),
            "g++ -c modules/b.cpp -o obj/modules/b.o".to_string(),
            "modules/b.cpp:1:1: error: oops".to_string(),
            status(&steps, "3/4 1] compile modules/c.cpp"),
            "ninja: build stopped: subcommand failed.".to_string(),
        ] {
            steps.line(&line);
        }
        steps.confirm();
        assert_eq!((steps.compiled, steps.failed, steps.linking), (2, 1, true));
    }

    /// With two independent targets and `-k 0`, the link that does not
    /// need the failed unit still runs, and is timed as linking.
    #[test]
    fn a_link_that_survives_a_failed_compile_is_timed_as_linking() {
        let mut steps = steps(2, 2);
        for line in [
            status(&steps, "1/4 1] compile entries/a.cpp"),
            "FAILED: [code=1] obj/entries/a.o".to_string(),
            "g++ -c entries/a.cpp -o obj/entries/a.o".to_string(),
            status(&steps, "2/4 1] compile entries/b.cpp"),
        ] {
            steps.line(&line);
        }
        // Before link B ends.
        assert_eq!(
            (steps.ended, steps.failed, steps.linked, steps.linking),
            (2, 1, 0, true)
        );
        let link = status(&steps, "3/4 0] link bin/b");
        steps.line(&link);
        assert_eq!((steps.compiled, steps.linked), (1, 1));
    }

    /// With two jobs, a link can end before the last compile.
    #[test]
    fn a_link_that_ends_while_units_compile_is_counted_when_linking_begins() {
        let mut steps = steps(2, 2);
        for line in [
            status(&steps, "1/4 2] compile entries/a.cpp"),
            status(&steps, "2/4 2] link bin/a"),
            status(&steps, "3/4 1] compile entries/b.cpp"),
        ] {
            steps.line(&line);
        }
        // The last compile has ended, so linking has begun, with the link
        // that ended before it counted.
        assert_eq!((steps.linked, steps.linking), (1, true));
        let link = status(&steps, "4/4 1] link bin/b");
        steps.line(&link);
        assert_eq!((steps.compiled, steps.linked), (2, 2));
    }

    #[test]
    fn a_failed_dry_run_leaves_the_totals_unknown() {
        #[cfg(unix)]
        let status = {
            use std::os::unix::process::ExitStatusExt as _;
            // Unix wait status stores the exit code in bits 8..16.
            std::process::ExitStatus::from_raw(1 << 8)
        };
        #[cfg(windows)]
        let status = {
            use std::os::windows::process::ExitStatusExt as _;
            std::process::ExitStatus::from_raw(1)
        };
        assert_eq!(status.code(), Some(1));
        assert!(!status.success());
        let failed = Ok(Output {
            status,
            stdout: Vec::new(),
            stderr: Vec::new(),
        });
        let steps = Steps::planned(&failed, 3);
        assert_eq!(steps.planned, None);
        let not_started = Steps::planned(&Err(io::Error::other("no ninja")), 3);
        assert_eq!(not_started.planned, None);
    }
}
