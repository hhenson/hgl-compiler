//! The compile and link phases of a build, read from Ninja as it runs
//! (hgl-compiler#1941).
//!
//! Ninja prints a status line as each step of the build finishes, in the
//! form its `NINJA_STATUS` variable gives. The build sets that form to
//! [`FORMAT`], which this module reads back: the steps finished, the
//! steps in the build, the steps running, then the step's description,
//! `compile ...` or `link ...` as `build.ninja` names them. A dry run
//! first, which builds nothing, says how many steps of each kind the
//! build will run, so that each phase has its total from the start.
//!
//! Only a command that reports progress reads Ninja this way, and only
//! where the caller has not set `NINJA_STATUS`: a form of the caller's
//! own is kept, and the build is then one phase that counts nothing. A
//! line is given back to the build's own output as Ninja's default form
//! would have printed it, so what a failed build says does not change.

use std::io;
use std::path::Path;
use std::process::{Command, Output};

use hgl_driver::progress::{self, Phase};

/// The variable that gives Ninja the form of its status line.
pub(super) const STATUS: &str = "NINJA_STATUS";

/// The status line's form: finished, total and running steps.
pub(super) const FORMAT: &str = "[hgl %f/%t %r] ";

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
    /// Reads a line Ninja printed in [`FORMAT`]; `None` for any other.
    fn read(line: &'a str) -> Option<Self> {
        let rest = line.strip_prefix("[hgl ")?;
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

/// The build's steps of each kind, and how many of each have finished.
pub(super) struct Steps {
    /// What the dry run found, or `None` where it failed: the totals are
    /// then unknown, which is not the same as none.
    planned: Option<Planned>,
    compiled: usize,
    failed: usize,
    linked: usize,
    /// Whether the linking phase has begun.
    linking: bool,
    objects: usize,
    /// The step whose status line was read last, with the steps running
    /// then. Ninja prints a failed step's status line too, with `FAILED:`
    /// on the next line, so a step is counted only when the next line
    /// is not that.
    pending: Option<(Kind, usize)>,
}

/// Adds the arguments of a dry run to `command`, a launch of Ninja: it
/// says which steps building `targets` in `directory` would run, in
/// [`FORMAT`], and builds nothing.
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
        .env(STATUS, FORMAT)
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
                    match Line::read(line).and_then(|line| line.kind()) {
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
        let mut steps = Self {
            planned,
            compiled: 0,
            failed: 0,
            linked: 0,
            linking: false,
            objects,
            pending: None,
        };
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

    /// Reads one line of the build's output, and gives it back as
    /// Ninja's default status form would have printed it.
    pub(super) fn line(&mut self, text: &str) -> String {
        if text.starts_with("FAILED:") {
            if let Some((Kind::Compile, _)) = self.pending.take() {
                self.failed += 1;
            }
            return text.to_string();
        }
        let Some(line) = Line::read(text) else {
            return text.to_string();
        };
        self.commit();
        self.pending = line.kind().map(|kind| (kind, line.running));
        format!("[{}/{}] {}", line.finished, line.total, line.description)
    }

    /// Counts the pending step as done: no `FAILED:` followed it.
    fn commit(&mut self) {
        let Some((kind, running)) = self.pending.take() else {
            return;
        };
        match kind {
            Kind::Compile => self.compiled += 1,
            Kind::Link => self.linked += 1,
        }
        let Some(planned) = self.planned else {
            progress::advance(Phase::Compiling, self.compiled, Some(running));
            return;
        };
        if !self.linking {
            progress::advance(Phase::Compiling, self.compiled, Some(running));
            // Linking begins when every compile has ended: at once where
            // all succeeded, or with the first link Ninja still runs
            // after one failed. A link that ended while units still
            // compiled is counted when linking begins.
            let compiles_ended = self.compiled + self.failed >= planned.compiles;
            if planned.links > 0 && compiles_ended && (self.failed == 0 || self.linked > 0) {
                progress::begin_counted(Phase::Linking, planned.links);
                self.linking = true;
            }
        }
        if self.linking {
            progress::advance(Phase::Linking, self.linked, Some(running));
        }
    }

    /// Ends the build's phase and counts its units.
    pub(super) fn finish(mut self) {
        self.commit();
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
        Steps {
            planned: Some(Planned { compiles, links }),
            compiled: 0,
            failed: 0,
            linked: 0,
            linking: false,
            objects: 3,
            pending: None,
        }
    }

    #[test]
    fn a_status_line_is_read_back_and_other_lines_are_not() {
        assert_eq!(
            Line::read("[hgl 3/7 2] compile modules/mod-demo.cpp"),
            Some(Line {
                finished: 3,
                total: 7,
                running: 2,
                description: "compile modules/mod-demo.cpp",
            })
        );
        assert_eq!(Line::read("[3/7] compile modules/mod-demo.cpp"), None);
        assert_eq!(Line::read("modules/mod-demo.cpp:3:1: error: oops"), None);
        assert_eq!(Line::read("[hgl 3/x 2] link bin/demo"), None);
    }

    #[test]
    fn a_line_is_given_back_in_ninjas_default_form() {
        let mut steps = steps(1, 1);
        assert_eq!(
            steps.line("[hgl 1/2 1] compile modules/a.cpp"),
            "[1/2] compile modules/a.cpp"
        );
        assert_eq!(steps.line("[hgl 2/2 0] link bin/a"), "[2/2] link bin/a");
        assert_eq!(steps.line("warning: kept"), "warning: kept");
        steps.commit();
        assert_eq!((steps.compiled, steps.linked, steps.linking), (1, 1, true));
    }

    /// Ninja prints a failed step's status line, then `FAILED:`.
    #[test]
    fn a_failed_compile_is_not_counted_and_does_not_begin_linking() {
        let mut steps = steps(3, 1);
        for line in [
            "[hgl 1/4 3] compile modules/a.cpp",
            "[hgl 2/4 2] compile modules/b.cpp",
            "FAILED: [code=1] obj/modules/b.o",
            "g++ -c modules/b.cpp",
            "modules/b.cpp:1:1: error: oops",
            "[hgl 3/4 1] compile modules/c.cpp",
            "ninja: build stopped: subcommand failed.",
        ] {
            steps.line(line);
        }
        steps.commit();
        assert_eq!((steps.compiled, steps.failed, steps.linking), (2, 1, false));
    }

    /// With two jobs, a link can end before the last compile.
    #[test]
    fn a_link_that_ends_while_units_compile_is_counted_when_linking_begins() {
        let mut steps = steps(2, 2);
        for line in [
            "[hgl 1/4 2] compile entries/a.cpp",
            "[hgl 2/4 2] link bin/a",
            "[hgl 3/4 1] compile entries/b.cpp",
        ] {
            steps.line(line);
        }
        assert_eq!((steps.linked, steps.linking), (1, false));
        steps.line("[hgl 4/4 1] link bin/b");
        assert_eq!((steps.compiled, steps.linked, steps.linking), (2, 1, true));
        steps.commit();
        assert_eq!(steps.linked, 2);
    }

    #[test]
    fn a_failed_dry_run_leaves_the_totals_unknown() {
        let failed = Command::new("false").output();
        let Ok(output) = &failed else {
            return;
        };
        assert!(!output.status.success());
        let steps = Steps::planned(&failed, 3);
        assert_eq!(steps.planned, None);
        let not_started = Steps::planned(&Err(io::Error::other("no ninja")), 3);
        assert_eq!(not_started.planned, None);
    }
}
