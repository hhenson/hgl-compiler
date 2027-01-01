//! What is reported when a node fails, and how a panic becomes a report.

use std::any::Any;
use std::error::Error;
use std::fmt;
use std::panic::{AssertUnwindSafe, catch_unwind};

use crate::error::CapturedError;
use crate::piece::{Fault, NodeDesc, Place};

// The walk of a graph ends a run that panics in an orderly way, so the panic
// must come back to it.
#[cfg(panic = "abort")]
compile_error!("the engine needs `panic = \"unwind\"`: it stops every node after a panic");

/// What a node was doing when it failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Building its graph, before there is a node (TIME-9a).
    Build,
    /// Making its state.
    Init,
    /// Its `start`.
    Start,
    /// An evaluation.
    Run,
    /// Its `stop`.
    Stop,
}

/// Which instance of a graph a node is in, from the root of the run. It is
/// empty for a node of the root itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Path {
    /// The way there, the outermost graph first.
    pub steps: Vec<Step>,
}

/// One graph in another: the node that holds it, and which of its graphs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    /// The node: a `map`.
    pub node: &'static NodeDesc,
    /// The key of the member, as text (FMT-5).
    pub key: Box<str>,
}

impl fmt::Display for Path {
    /// As `` `outer`[1] `inner`[20] ``.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (nth, Step { node, key }) in self.steps.iter().enumerate() {
            let space = if nth > 0 { " " } else { "" };
            write!(f, "{space}`{}`[{key}]", node.name)?;
        }
        Ok(())
    }
}

/// What a [`Failure`] says beside its code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Detail {
    /// FN-20, ERR-17.3. The failed expectation.
    Expected {
        /// The condition as written.
        written: &'static str,
        /// The line of the `expect`.
        at: Place,
    },
    /// ERR-5. The `error` that the program raised.
    Raised(CapturedError),
}

/// The failure of a node (ERR-4, ERR-17).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    /// The execution code, or [`PANIC`](Self::PANIC). It is empty for an `error` that
    /// the program made, whose code is that of [`reported_code`](Self::reported_code).
    pub code: &'static str,
    /// What there is to say beside the code. In a box, so that a failure stays small.
    pub detail: Option<Box<Detail>>,
    /// The operation that failed. After a panic it is the node's own place.
    pub at: Place,
    /// The node. Where the clock of the run panicked outside any, it is named `clock`.
    pub node: &'static NodeDesc,
    /// What it was doing.
    pub phase: Phase,
    /// The instance that the node is in.
    pub path: Path,
    /// What a panic said.
    pub panic: Option<String>,
}

impl Failure {
    /// The code of a panic, which is a fault of the engine or of native code. It
    /// is no failure of HGL, so no `capture` takes it. The code is the engine's
    /// own.
    pub const PANIC: &'static str = "engine.panic";

    /// The code that a run reports (ERR-4): `None` for an `error` that was given none.
    pub fn reported_code(&self) -> Option<&str> {
        match self.detail.as_deref() {
            Some(Detail::Raised(error)) => error.code_text(),
            _ => Some(self.code),
        }
    }

    pub(crate) fn new(fault: Fault, node: &'static NodeDesc, phase: Phase) -> Self {
        let detail = match (fault.raised, fault.message) {
            (Some(error), _) => Some(Detail::Raised(*error)),
            (None, Some(written)) => Some(Detail::Expected {
                written,
                at: fault.expected.unwrap_or(fault.at),
            }),
            (None, None) => None,
        };
        Failure {
            code: fault.code,
            at: fault.at,
            detail: detail.map(Box::new),
            node,
            phase,
            path: Path::default(),
            panic: None,
        }
    }

    /// The report of a panic, from what it was thrown with.
    pub(crate) fn panicked(
        said: Box<dyn Any + Send>,
        node: &'static NodeDesc,
        phase: Phase,
    ) -> Self {
        let said = match said.downcast::<String>() {
            Ok(said) => *said,
            Err(said) => (*said.downcast::<&str>().unwrap_or_default()).to_owned(),
        };
        Failure {
            panic: Some(said),
            ..Failure::new(Fault::new(Self::PANIC, node.at), node, phase)
        }
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let phase = match self.phase {
            Phase::Build => "build",
            Phase::Init => "init",
            Phase::Start => "start",
            Phase::Run => "run",
            Phase::Stop => "stop",
        };
        let Place { file, line } = self.at;
        write!(
            f,
            "{file}:{line}: {}, in {phase} of `{}`",
            self.reported_code().unwrap_or("an error with no code"),
            self.node.name
        )?;
        if !self.path.steps.is_empty() {
            write!(f, " in {}", self.path)?;
        }
        match self.detail.as_deref() {
            Some(Detail::Expected { written, at }) => {
                write!(f, ": {written}")?;
                if *at != self.at {
                    write!(f, ", at {}:{}", at.file, at.line)?;
                }
            }
            Some(Detail::Raised(error)) => {
                write!(f, ": {}", error.message().as_str())?;
                if let Some(at) = error.expected_at().filter(|at| *at != self.at) {
                    write!(f, ", at {}:{}", at.file, at.line)?;
                }
            }
            None => {}
        }
        self.panic.iter().try_for_each(|said| write!(f, ": {said}"))
    }
}

impl Error for Failure {}

/// Why a graph ended early.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failures {
    /// The first failure: the one to report (ERR-17).
    pub first: Failure,
    /// The first failure of a `stop` after it. It replaces nothing.
    pub stop: Option<Box<Failure>>,
}

impl Failures {
    /// `first`, and what the end of the instance after it gave.
    pub(crate) fn new(first: Failure, end: Result<(), Failure>) -> Self {
        let stop = end.err().map(Box::new);
        Failures { first, stop }
    }
}

impl fmt::Display for Failures {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.first.fmt(f)?;
        self.stop.iter().try_for_each(|stop| write!(f, "\n{stop}"))
    }
}

impl Error for Failures {}

/// Runs `body`, and gives the panic text, empty for a non-text payload.
///
/// What the body borrowed may be left in the middle of a step. That is safe:
/// generated code is safe Rust, so each value is still a whole one, and after
/// a panic an instance only stops.
pub(crate) fn caught<R>(body: impl FnOnce() -> R) -> Result<R, Box<dyn Any + Send>> {
    catch_unwind(AssertUnwindSafe(body)).map_err(reportable)
}

/// CRUN-6. A native panic payload can itself panic on drop. Dispose of
/// it here so even a discarded failure cannot interrupt the remaining stops.
fn reportable(payload: Box<dyn Any + Send>) -> Box<dyn Any + Send> {
    let text = |p: &dyn Any| p.is::<String>() || p.is::<&str>();
    if text(&*payload) {
        return payload;
    }
    if let Err(again) = catch_unwind(AssertUnwindSafe(|| drop(payload)))
        && !text(&*again)
    {
        // A second opaque destructor could repeat this indefinitely.
        std::mem::forget(again);
    }
    Box::new("")
}
