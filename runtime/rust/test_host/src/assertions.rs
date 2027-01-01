//! The generated test's assertions. Keep an execution failure distinct
//! from a failed assertion all the way out of nested blocks (TST-11).

use std::fmt;

use hgl_engine::{Failure, Failures, Fault, Time};
use hgl_value_rules::{temporal::Duration, text::duration_text};

use super::{Cell, Recorded, Running};

/// A test or a block of one stops at its first failure (TST-3).
pub type TestResult = Result<(), TestFailure>;

/// What stopped a test or a block.
#[derive(Debug)]
pub enum TestFailure {
    /// An execution failure, possibly followed by a failed stop (ERR-17.6).
    Run(Failures),
    /// ERR-17.3. A value operation outside a running graph.
    Value(Fault),
    /// A failed assertion, which no enclosing block can catch.
    Assertion(String),
    /// Unequal traces in an equality assertion (TST-4).
    Difference(String),
}

impl fmt::Display for TestFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Value(fault) => {
                let code = fault.reported_code().unwrap_or("an error with no code");
                write!(f, "{}:{}: {code}", fault.at.file, fault.at.line)?;
                if let Some(message) = fault.message {
                    write!(f, ": {message}")?;
                }
                if let Some(at) = fault.expected {
                    write!(f, ", at {}:{}", at.file, at.line)?;
                }
                if let Some(error) = &fault.raised {
                    write!(f, ": {}", error.message().as_str())?;
                    if let Some(at) = error.expected_at().filter(|at| *at != fault.at) {
                        write!(f, ", at {}:{}", at.file, at.line)?;
                    }
                }
                Ok(())
            }
            Self::Run(failures) => failures.fmt(f),
            Self::Assertion(message) | Self::Difference(message) => f.write_str(message),
        }
    }
}

/// What `?` makes of a failed operation in an ordinary statement of a test (TST-3).
impl From<Fault> for TestFailure {
    fn from(fault: Fault) -> Self {
        Self::Value(fault)
    }
}

impl Running<'_> {
    /// TST-3. The test is at the ordinary statement numbered `statement`, where a
    /// failure in it is reported.
    pub fn reach(&mut self, statement: usize) {
        self.statement = statement;
    }

    /// TST-4. An execution failure may escape the assertion into a raises block.
    pub fn check(
        &mut self,
        statement: usize,
        holds: impl FnOnce() -> Result<bool, Fault>,
    ) -> TestResult {
        self.statement = statement;
        if holds().map_err(TestFailure::Value)? {
            Ok(())
        } else {
            Err(TestFailure::Assertion("the assertion is false".into()))
        }
    }

    /// TST-10, TST-11, ERR-17.6: run the block once. Only its escaping
    /// execution failure can match, and only after successful cleanup. A `stop` that
    /// fails where nothing failed before is the run's own failure (CRUN-6, CEVAL-6), and
    /// can match. One that fails after another failure cannot.
    pub fn raises(
        &mut self,
        statement: usize,
        code: &str,
        block: impl FnOnce(&mut Self) -> TestResult,
    ) -> TestResult {
        self.statement = statement;
        let message = match block(self) {
            Ok(()) => format!("the block raised nothing, and `{code}` was expected"),
            Err(error @ (TestFailure::Assertion(_) | TestFailure::Difference(_))) => {
                return Err(error);
            }
            Err(TestFailure::Value(fault)) if fault.reported_code() == Some(code) => return Ok(()),
            Err(TestFailure::Value(fault)) => format!(
                "the block raised {}, and `{code}` was expected",
                TestFailure::Value(fault)
            ),
            Err(TestFailure::Run(failures)) => {
                let first = &failures.first;
                if failures.stop.is_some() {
                    return Err(TestFailure::Assertion(failures.to_string()));
                }
                if first.reported_code() == Some(code) && first.code != Failure::PANIC {
                    return Ok(());
                }
                format!("the block raised {first}, and `{code}` was expected")
            }
        };
        Err(TestFailure::Assertion(message))
    }
}

/// A literal trace compared with one eval (TST-4, TST-6, TST-7).
/// Keep only the unconsumed publications, so a long silence costs no space.
pub struct Expected<'a, C> {
    /// Each publication's offset in microseconds and what is expected of it.
    pub cells: &'a [(Time, C)],
    /// Whether the comparison is `!=`.
    pub negated: bool,
    /// Whether the trace was written to the left of the eval.
    pub left: bool,
}

impl<C: Cell> Expected<'_, C> {
    /// The first mismatch wins, but the eval must still run to completion.
    pub(super) fn compare(&mut self, time: Time, value: &C::Of) -> Option<String> {
        match self.cells.split_first() {
            Some(((at, expected), _)) if *at < time => {
                Some(self.difference(*at, None, Some(expected)))
            }
            Some(((at, expected), rest)) if *at == time => {
                self.cells = rest;
                (!expected.met_by(value))
                    .then(|| self.difference(time, Some(value), Some(expected)))
            }
            _ => Some(self.difference(time, Some(value), None)),
        }
    }

    pub(super) fn finish(self, mismatch: Option<String>) -> TestResult {
        let difference = mismatch.or_else(|| {
            let (time, value) = self.cells.first()?;
            Some(self.difference(*time, None, Some(value)))
        });
        match (self.negated, difference) {
            (false, Some(message)) => Err(TestFailure::Difference(message)),
            (true, None) => Err(TestFailure::Assertion("the two traces are the same".into())),
            _ => Ok(()),
        }
    }

    fn difference(&self, time: Time, actual: Option<&C::Of>, expected: Option<&C>) -> String {
        let nothing = || "nothing".to_owned();
        let actual = actual.map_or_else(nothing, <C::Of as Recorded>::text);
        let expected = expected.map_or_else(nothing, C::cell_text);
        let mut at = String::new();
        duration_text(&mut at, Duration::from_micros(time));
        let eval = format!("the eval has {actual}");
        let written = format!("the trace written out has {expected}");
        let (left, right) = if self.left {
            (written, eval)
        } else {
            (eval, written)
        };
        format!("the traces differ at {at} from the start: {left}, and {right}")
    }
}
