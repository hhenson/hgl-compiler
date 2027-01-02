//! `error` and `result<T, error>` of HGL as values (ERR-2 to ERR-5).
//!
//! ```text
//! error(message: ..)  --[raised_at]-->  Fault  --[the walk]-->  Failure
//!         ^                                                        |
//!         |                                                        v
//!   .error of a capture  <--------------[caught]------------  the capture
//! ```
//!
//! A [`Fault`](crate::Fault) ends the operation that gives it. What is here is data: a
//! node can hold it, publish it and read its parts, and nothing fails until the program
//! asks for the value of a failure.

use std::fmt;

use hgl_value_rules::temporal::DateTime;

use crate::failure::{Detail, Failure, Phase};
use crate::piece::{Fault, NodeDesc, Place};
use crate::stored::registered;
use crate::types::Str;
use crate::views::{NEVER, Time};

/// The node and the place of an `error` that has not failed anywhere.
const NOWHERE: &NodeDesc = &NodeDesc {
    name: "",
    at: Place { file: "", line: 0 },
};

/// What the program wrote in an `error(..)`.
#[derive(Clone)]
struct Said {
    message: Str,
    code: Option<Str>,
}

// By hand: `Str` has no `Debug`.
impl fmt::Debug for Said {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Said")
            .field("message", &self.message.as_str())
            .field("code", &self.code.as_deref())
            .finish()
    }
}

/// An `error` (ERR-4): one that a `capture` caught, with its original site, member path
/// and time, or one that the program made.
#[derive(Clone, Debug)]
pub struct CapturedError {
    /// The node and operation that failed. For one that the program made it names none.
    pub failure: Box<Failure>,
    /// The cycle of the failure, even when sampled by a later part, or [`NEVER`].
    pub evaluation_time: Time,
    /// The message and the code, where the program gave them.
    said: Option<Box<Said>>,
}

registered! {
    [] CapturedError { Self { failure, evaluation_time, said } }
}

impl Default for CapturedError {
    fn default() -> Self {
        Self::from(Fault::new("", NOWHERE.at))
    }
}

/// ERR-4. The message and the code are compared, and where it failed is not.
impl PartialEq for CapturedError {
    fn eq(&self, other: &Self) -> bool {
        self.code_text() == other.code_text() && self.message() == other.message()
    }
}

impl Eq for CapturedError {}

/// What a read that can fail gives as data (ERR-14). Nothing failed yet, so it has no
/// context.
impl From<Fault> for CapturedError {
    fn from(mut fault: Fault) -> Self {
        if let Some(error) = fault.raised.take() {
            return *error;
        }
        CapturedError {
            failure: Box::new(Failure::new(fault, NOWHERE, Phase::Run)),
            evaluation_time: NEVER,
            said: None,
        }
    }
}

impl CapturedError {
    /// `error(message: .., code: ..)` (ERR-4).
    pub fn made(message: Str, code: Option<Str>) -> Self {
        CapturedError {
            said: Some(Box::new(Said { message, code })),
            ..Self::default()
        }
    }

    /// ERR-7. What a `capture` gives for `failure`, in the cycle at `now`. An `error`
    /// that failed before keeps where that was (ERR-8).
    pub(crate) fn caught(mut failure: Box<Failure>, now: Time) -> Self {
        let mut said = None;
        if let Some(Detail::Raised(error)) = failure.detail.as_deref() {
            if error.failed() {
                return error.clone();
            }
            said = error.said.clone();
            // FN-20. A false `expect` that was data until now keeps its text.
            failure.detail = error.failure.detail.clone();
        }
        CapturedError {
            failure,
            evaluation_time: now,
            said,
        }
    }

    /// Whether it failed somewhere already.
    fn failed(&self) -> bool {
        self.evaluation_time != NEVER
    }

    /// `.code` as a text.
    pub(crate) fn code_text(&self) -> Option<&str> {
        match &self.said {
            Some(said) => said.code.as_deref(),
            None => Some(self.failure.code),
        }
    }

    /// `.code`, null where the program gave none.
    pub fn code(&self) -> Option<Str> {
        self.code_text().map(Str::from)
    }

    /// `.message`. Of a failed operation the language fixes the code alone.
    pub fn message(&self) -> Str {
        if let Some(said) = &self.said {
            return said.message.clone();
        }
        if let Some(Detail::Expected { written, .. }) = self.failure.detail.as_deref() {
            return Str::from(*written);
        }
        Str::from(match self.failure.code {
            "numeric.division_by_zero" => "a division by zero",
            "value.null" => "a null value was read",
            "value.missing_key" => "the dictionary has no member of the key read",
            code => code,
        })
    }

    /// FN-20, ERR-17.3. The line of the `expect` that was false, where that is what failed.
    pub fn expected_at(&self) -> Option<Place> {
        match self.failure.detail.as_deref() {
            Some(Detail::Expected { at, .. }) => Some(*at),
            _ => None,
        }
    }

    /// `.context`, null for one that did not fail yet. The context has the node, the
    /// phase and the time of the error, and so is the error itself.
    pub fn context(&self) -> Option<Self> {
        self.failed().then(|| self.clone())
    }

    /// `.node` of a context.
    pub fn node(&self) -> Str {
        Str::from(self.failure.node.name)
    }

    /// `.phase` of a context.
    pub fn phase(&self) -> Str {
        Str::from(match self.failure.phase {
            Phase::Build => "build",
            Phase::Init | Phase::Start => "start",
            Phase::Run => "evaluate",
            Phase::Stop => "stop",
        })
    }

    /// `.evaluation_time` of a context.
    pub fn evaluation_time(&self) -> DateTime {
        DateTime::from_micros(self.evaluation_time).expect("a cycle has an instant of HGL")
    }

    /// ERR-5. Raises it at `at`. One that failed before is reported where it did first
    /// (ERR-17.7).
    pub fn raised_at(self, at: Place) -> Fault {
        let at = if self.failed() { self.failure.at } else { at };
        let code = match &self.said {
            Some(_) => "",
            None => self.failure.code,
        };
        let whole = self.failed() || self.said.is_some() || self.failure.detail.is_some();
        Fault {
            raised: whole.then(|| Box::new(self)),
            ..Fault::new(code, at)
        }
    }
}

impl Fault {
    /// The code that is reported (ERR-4): `None` for an `error` that was given none.
    pub fn reported_code(&self) -> Option<&str> {
        match &self.raised {
            Some(error) => error.code_text(),
            None => Some(self.code),
        }
    }
}

/// A `result<T, error>` (ERR-2). Rust's own `Result` cannot lie in a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome<T> {
    /// A success.
    Ok(T),
    /// A failure, as data.
    Err(CapturedError),
}

registered! {
    [T: crate::Stored] Outcome<T> { Self::Ok(value), Self::Err(error) }
}

/// It only fills the memory until the first value.
impl<T> Default for Outcome<T> {
    fn default() -> Self {
        Self::Err(CapturedError::default())
    }
}

/// ERR-14. A checked read, whose failure is data.
impl<T> From<Result<T, Fault>> for Outcome<T> {
    fn from(read: Result<T, Fault>) -> Self {
        match read {
            Ok(value) => Self::Ok(value),
            Err(fault) => Self::Err(fault.into()),
        }
    }
}

impl<T> Outcome<T> {
    /// TYPE-7, OPS-7. What a number converts to: its member. One that no member of
    /// the enum has gives a failure, in hgraph's words.
    pub fn numbered(member: Option<T>) -> Self {
        let none = || {
            let message = Str::from("no enum member has that number");
            CapturedError::made(message, Some(Str::from("convert.invalid")))
        };
        member.map_or_else(|| Self::Err(none()), Self::Ok)
    }

    /// `is_ok(..)` (ERR-3).
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok(_))
    }

    /// `is_err(..)` (ERR-3).
    pub fn is_err(&self) -> bool {
        !self.is_ok()
    }

    /// ERR-15. The value where a `T?` is expected: null for a failure.
    pub fn or_null(self) -> Option<T> {
        match self {
            Self::Ok(value) => Some(value),
            Self::Err(_) => None,
        }
    }

    /// ERR-5, ERR-15. The value where a `T` is expected: a failure is raised at `at`.
    pub fn taken(self, at: Place) -> Result<T, Fault> {
        match self {
            Self::Ok(value) => Ok(value),
            Self::Err(error) => Err(error.raised_at(at)),
        }
    }

    /// `.value` of a binding that a guard proved a success (ERR-3).
    pub fn proved_value(self) -> T {
        match self {
            Self::Ok(value) => value,
            Self::Err(_) => unreachable!("a guard proved a success"),
        }
    }

    /// `.error` of a binding that a guard proved a failure (ERR-3).
    pub fn proved_error(self) -> CapturedError {
        match self {
            Self::Ok(_) => unreachable!("a guard proved a failure"),
            Self::Err(error) => error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Place = Place {
        file: "error.hgl",
        line: 7,
    };
    const NODE: &NodeDesc = &NodeDesc {
        name: "fails",
        at: Place {
            file: "error.hgl",
            line: 3,
        },
    };

    fn made(code: Option<&str>) -> CapturedError {
        CapturedError::made("no price".into(), code.map(Str::from))
    }

    fn fails(fault: Fault, now: Time) -> CapturedError {
        CapturedError::caught(Box::new(Failure::new(fault, NODE, Phase::Run)), now)
    }

    /// ERR-4, ERR-5, ERR-17.3: an error that is raised has the place of that, and then
    /// the node and the time.
    #[test]
    fn a_made_error_fails_where_it_is_raised() {
        let error = made(Some("demo.price"));
        assert_eq!(error.context(), None);
        let fault = error.clone().raised_at(AT);
        assert_eq!((fault.reported_code(), fault.at), (Some("demo.price"), AT));
        let caught = fails(fault, 5);
        assert_eq!(caught, error);
        assert_eq!(caught.failure.at, AT);
        let context = caught.context().unwrap();
        assert_eq!(context.node().as_str(), "fails");
        assert_eq!(context.phase().as_str(), "evaluate");
        assert_eq!(context.evaluation_time().micros(), 5);
    }

    /// ERR-8, ERR-17.7: raised again it keeps its first place, node and time.
    #[test]
    fn an_error_raised_again_keeps_where_it_failed_first() {
        let first = fails(Fault::new("numeric.division_by_zero", AT), 5);
        let elsewhere = Place { line: 9, ..AT };
        let fault = first.raised_at(elsewhere);
        assert_eq!(fault.reported_code(), Some("numeric.division_by_zero"));
        let again = fails(fault, 8);
        assert_eq!((again.failure.at, again.evaluation_time), (AT, 5));
        assert_eq!(again.message().as_str(), "a division by zero");
    }

    /// FN-20, ERR-5: a false `expect` of a function that gives a `result` is data, and
    /// has its text when it is raised.
    #[test]
    fn a_false_expect_keeps_its_text() {
        let fault = Fault::new("demo.positive", AT).with_message(&"expect x > 0");
        let error = CapturedError::from(fault);
        assert_eq!(error.message().as_str(), "expect x > 0");
        let caught = fails(error.raised_at(AT), 5);
        assert_eq!(caught.failure.code, "demo.positive");
        assert_eq!(caught.message().as_str(), "expect x > 0");
    }

    /// ERR-17.3: a false `expect` fails at the nearest call, and the report names the line
    /// of the `expect` too.
    #[test]
    fn a_false_expect_fails_at_its_call() {
        let (call, outer) = (Place { line: 20, ..AT }, Place { line: 30, ..AT });
        let fault = Fault::new("demo.positive", AT).with_message(&"expect x > 0");
        let fault = fault.called_at(call).called_at(outer);
        let caught = fails(fault, 5);
        assert_eq!(caught.failure.at, call);
        let said = "error.hgl:20: demo.positive, in run of `fails`: expect x > 0, at error.hgl:7";
        assert_eq!(caught.failure.to_string(), said);
        // ERR-17.7. Raised again it keeps both lines.
        let again = Failure::new(caught.raised_at(outer), NODE, Phase::Run);
        assert_eq!(again.to_string(), said);
        let other = Fault::new("demo.other", AT).called_at(call);
        assert_eq!(other.at, AT);
    }

    /// ERR-4: a code is optional, and the report says so.
    #[test]
    fn an_error_needs_no_code() {
        let fault = made(None).raised_at(AT);
        assert_eq!(fault.reported_code(), None);
        let failure = Failure::new(fault, NODE, Phase::Run);
        assert_eq!(failure.reported_code(), None);
        let said = "error.hgl:7: an error with no code, in run of `fails`: no price";
        assert_eq!(failure.to_string(), said);
    }

    /// OPS-7: a number of no member is data, and has its code where it is raised.
    #[test]
    fn a_number_of_no_member_is_a_failed_conversion() {
        assert_eq!(Outcome::numbered(Some(4)), Outcome::Ok(4));
        let failure = Outcome::<i64>::numbered(None);
        let fault = failure.clone().taken(AT).unwrap_err();
        assert_eq!(
            (fault.reported_code(), fault.at),
            (Some("convert.invalid"), AT)
        );
        let said = failure.proved_error().message();
        assert_eq!(said.as_str(), "no enum member has that number");
    }

    /// ERR-2, ERR-15: the forms that a place takes of a result.
    #[test]
    fn a_result_gives_what_its_place_expects() {
        let success = Outcome::Ok(4_i64);
        let failure = Outcome::<i64>::Err(made(Some("demo.price")));
        assert!(success.is_ok() && failure.is_err());
        assert_eq!(success.clone().or_null(), Some(4));
        assert_eq!(failure.clone().or_null(), None);
        assert_eq!(success.clone().taken(AT), Ok(4));
        assert_eq!(failure.clone().taken(AT).unwrap_err().at, AT);
        assert_eq!(success.proved_value(), 4);
        assert_eq!(failure.proved_error(), made(Some("demo.price")));
    }
}
