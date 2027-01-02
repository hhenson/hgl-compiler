//! The generated test's assertions. Keep an execution failure distinct
//! from a failed assertion all the way out of nested blocks (TST-11).

use std::fmt;

use hgl_engine::{Failure, Failures, Fault, Place, Time, Tolerance};
use hgl_value_rules::temporal::Duration;
use hgl_value_rules::text::duration_text;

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
    /// The options of the comparison, where it has any.
    pub within: Option<Within>,
}

/// The options of a comparison, `=={abs: 0.01, rel: 0.1}` (TST-4, NUM-4), which the test
/// evaluated between the two traces (EXPR-13). One that is left out is zero.
#[derive(Clone, Copy, Debug)]
pub struct Within {
    /// The absolute tolerance.
    pub abs: f64,
    /// The relative one.
    pub rel: f64,
    /// The comparison.
    pub at: Place,
}

impl Within {
    /// What each number is compared with, exactly where there are no options.
    pub(super) fn tolerance(within: Option<&Self>) -> Tolerance {
        within.map_or_else(Tolerance::default, |of| Tolerance::new(of.abs, of.rel))
    }

    /// NUM-4: a bad option fails even where there is nothing to compare.
    pub(super) fn check(within: Option<&Self>) -> Result<(), Fault> {
        let Some(Self { at, .. }) = within else {
            return Ok(());
        };
        let checked = Self::tolerance(within).check();
        checked.map_err(|bad| Fault::new(bad.code(), *at))
    }
}

/// What the message of a mismatch adds where it is one of two numbers: these and the
/// tolerance. `reversed` says that the second is of the left operand.
pub(super) fn apart(tolerance: &mut Tolerance, reversed: bool) -> String {
    let Some((mut left, mut right)) = tolerance.take_apart() else {
        return String::new();
    };
    if reversed {
        std::mem::swap(&mut left, &mut right);
    }
    format!(": {left} and {right} are not within {}", tolerance.text())
}

/// Whether a comparison holds whose traces have this first `difference`.
pub(super) fn settle(negated: bool, difference: Option<String>) -> TestResult {
    match (negated, difference) {
        (false, Some(message)) => Err(TestFailure::Difference(message)),
        (true, None) => Err(TestFailure::Assertion("the two traces are the same".into())),
        _ => Ok(()),
    }
}

/// TST-4. Whether a comparison that is a value holds: what `compared` says of it as an
/// assertion. A failure to compare, as by a bad option, stays one.
pub fn holds(compared: TestResult) -> Result<bool, TestFailure> {
    match compared {
        Ok(()) => Ok(true),
        Err(TestFailure::Assertion(_) | TestFailure::Difference(_)) => Ok(false),
        Err(failure) => Err(failure),
    }
}

/// The same in what a run is given, where a bad option is a failure of that run (RUN-4). It
/// compares what other runs recorded, so nothing but a value operation fails in it.
pub fn holds_in_run(compared: TestResult) -> Result<bool, Fault> {
    holds(compared).map_err(|failure| match failure {
        TestFailure::Value(fault) => fault,
        failure => unreachable!("a comparison of recordings makes no run: {failure}"),
    })
}

impl<C: Cell> Expected<'_, C> {
    /// What each number is compared with.
    pub(super) fn tolerance(&self) -> Tolerance {
        Within::tolerance(self.within.as_ref())
    }

    /// The first mismatch wins, but the eval must still run to completion.
    pub(super) fn compare(
        &mut self,
        time: Time,
        value: &C::Of,
        tolerance: &mut Tolerance,
    ) -> Option<String> {
        match self.cells.split_first() {
            Some(((at, expected), _)) if *at < time => {
                Some(self.difference(*at, None, Some(expected)))
            }
            Some(((at, expected), rest)) if *at == time => {
                self.cells = rest;
                if expected.met_by(value, tolerance) {
                    return None;
                }
                let mut said = self.difference(time, Some(value), Some(expected));
                if self.within.is_some() {
                    said.push_str(&apart(tolerance, self.left));
                }
                Some(said)
            }
            _ => Some(self.difference(time, Some(value), None)),
        }
    }

    /// The result, once the run has ended. The caller has checked the options.
    pub(super) fn finish(self, mismatch: Option<String>) -> TestResult {
        let difference = mismatch.or_else(|| {
            let (time, value) = self.cells.first()?;
            Some(self.difference(*time, None, Some(value)))
        });
        settle(self.negated, difference)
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
