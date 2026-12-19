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
//! Only a command that reports progress reads Ninja this way. A line is
//! given back to the build's own output as Ninja's default form would
//! have printed it, so what a failed build says does not change.

use std::path::Path;
use std::process::Stdio;

use hgl_driver::progress::{self, Phase};

use super::native_tool_command;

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

/// The build's steps of each kind, and how many of each have finished.
pub(super) struct Steps {
    compiles: usize,
    links: usize,
    compiled: usize,
    linked: usize,
    objects: usize,
}

impl Steps {
    /// Asks Ninja, in `directory`, which steps building `targets` would
    /// run, without running them, and begins the first phase. `objects`
    /// is how many objects the targets need, compiled or not.
    pub(super) fn planned(
        ninja: &Path,
        directory: &Path,
        targets: &[String],
        objects: usize,
    ) -> Self {
        let dry = native_tool_command(ninja)
            .arg("-n")
            .arg("-C")
            .arg(directory)
            .args(["-k", "0"])
            .args(targets)
            .env(STATUS, FORMAT)
            .stdin(Stdio::null())
            .output();
        let mut steps = Self {
            compiles: 0,
            links: 0,
            compiled: 0,
            linked: 0,
            objects,
        };
        // A dry run that fails leaves the totals unknown; the build
        // itself says why it fails.
        if let Ok(dry) = dry {
            for line in String::from_utf8_lossy(&dry.stdout).lines() {
                match Line::read(line).and_then(|line| line.kind()) {
                    Some(Kind::Compile) => steps.compiles += 1,
                    Some(Kind::Link) => steps.links += 1,
                    None => {}
                }
            }
        }
        if steps.compiles > 0 {
            progress::begin_counted(Phase::Compiling, steps.compiles);
        } else if steps.links > 0 {
            progress::begin_counted(Phase::Linking, steps.links);
        }
        steps
    }

    /// Reads one line of the build's output, and gives it back as
    /// Ninja's default status form would have printed it.
    pub(super) fn line(&mut self, text: &str) -> String {
        let Some(line) = Line::read(text) else {
            return text.to_string();
        };
        let running = Some(line.running);
        match line.kind() {
            Some(Kind::Compile) => {
                self.compiled += 1;
                progress::advance(Phase::Compiling, self.compiled, running);
                if self.compiled == self.compiles && self.links > 0 {
                    progress::begin_counted(Phase::Linking, self.links);
                    progress::advance(Phase::Linking, self.linked, running);
                }
            }
            Some(Kind::Link) => {
                self.linked += 1;
                progress::advance(Phase::Linking, self.linked, running);
            }
            None => {}
        }
        format!("[{}/{}] {}", line.finished, line.total, line.description)
    }

    /// Ends the build's phase and counts its units.
    pub(super) fn finish(self) {
        progress::end();
        progress::units(
            self.compiled,
            self.objects
                .saturating_sub(self.compiles.max(self.compiled)),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let mut steps = Steps {
            compiles: 1,
            links: 1,
            compiled: 0,
            linked: 0,
            objects: 3,
        };
        assert_eq!(
            steps.line("[hgl 1/2 1] compile modules/a.cpp"),
            "[1/2] compile modules/a.cpp"
        );
        assert_eq!(steps.line("[hgl 2/2 0] link bin/a"), "[2/2] link bin/a");
        assert_eq!(steps.line("FAILED: obj/a.o"), "FAILED: obj/a.o");
        assert_eq!((steps.compiled, steps.linked), (1, 1));
    }
}
