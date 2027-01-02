//! Why a constant is refused, and the report of each reason (part of the
//! constant reader, layer 5).
//!
//! GEN-8 admits only a compile-time constant where a generic value
//! parameter is given one. The reader finds that a value is none, that
//! evaluating it fails (ERR-9), or that a set or a dictionary in it
//! repeats a member or a key (EXPR-9). The types here hold that reason
//! until the place that needs the constant reports it.

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use super::{Constants, Fault, Keyed, LEFT_OUT};
use crate::body::{OwnerId, Use};
use crate::codes;
use crate::program::Program;

/// Why the constant written at `used` of `owner`, which is not
/// [`worked_out`](super::worked_out), is no compile-time constant, for a report.
pub(crate) fn unknown_reason(
    program: &Program,
    used: (OwnerId, Use),
    constants: &Constants,
) -> &'static str {
    if constants.reads_left_out(program, used) {
        LEFT_OUT
    } else {
        "this compiler does not work out its value"
    }
}

/// Why what a call gives a generic value parameter is refused (GEN-8:
/// "a compile-time constant ... Any other rejects").
#[derive(Clone, Copy)]
pub(crate) enum Refused {
    /// It is no compile-time constant, for this reason.
    NoConstant(&'static str),
    /// It is one, and evaluating it fails (ERR-9).
    Fails,
}

impl Refused {
    /// Why the constant read at `used`, which is not [`worked_out`](super::worked_out), is
    /// refused. `failed` says whether evaluating it fails.
    pub(crate) fn unvalued(
        program: &Program,
        used: (OwnerId, Use),
        failed: bool,
        constants: &Constants,
    ) -> Self {
        if failed {
            Refused::Fails
        } else {
            Refused::NoConstant(unknown_reason(program, used, constants))
        }
    }

    /// The report of the argument at `at`, given to `place`: `` `n` ``.
    pub(crate) fn report(self, at: Location, place: &str) -> Diagnostic {
        let (code, why) = match self {
            Refused::NoConstant(why) => (
                codes::GENERIC_ARGUMENT_CONSTANT,
                format!("this is no compile-time constant: {why}"),
            ),
            Refused::Fails => (
                codes::CONSTANT_FAILURE,
                format!("evaluating this fails: {FAILURES}"),
            ),
        };
        let message = format!("{place} is a generic value parameter, and {why}");
        crate::error(Category::Type, code, at, message, "GEN-8")
    }
}

/// Why an argument has no value for the call that gives its parameters
/// theirs ([`unvalued_when_given`](super::unvalued_when_given)).
#[derive(Clone)]
pub(crate) enum Unvalued {
    /// Its evaluation fails (ERR-9).
    Fails,
    /// A set or a dictionary in it repeats a member or a key.
    Repeats(Repeated),
    /// This compiler does not work it out.
    Unworked,
}

impl Unvalued {
    /// The code of the report, and why, after what is given.
    pub(crate) fn for_a_call(&self) -> (&'static str, String) {
        match self {
            Self::Fails => (
                codes::CONSTANT_FAILURE,
                format!("evaluated for this call, fails: {FAILURES}"),
            ),
            Self::Repeats(repeated) => repeated.given_to("call"),
            Self::Unworked => (
                codes::GENERIC_ARGUMENT_CONSTANT,
                "is no compile-time constant for this call: this compiler does not work out its \
                 value"
                    .to_string(),
            ),
        }
    }

    /// `report`, with the places of a repeated member or key.
    pub(crate) fn placed_in(&self, report: Diagnostic) -> Diagnostic {
        match self {
            Self::Repeats(repeated) => repeated.placed_in(report),
            Self::Fails | Self::Unworked => report,
        }
    }
}

/// EXPR-9, GEN-7l: a member or a key which is the same constant as one
/// before it with what a call gives a generic value parameter.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Repeated {
    pub(super) kind: Keyed,
    /// Where the first and the second are written.
    pub(super) places: (Location, Location),
}

impl Repeated {
    /// What `fault` says is repeated, where it says so: of a default whose
    /// type the call decides, `1` and `1.0` as two `f64` (EXPR-5).
    pub(crate) fn of(fault: &Fault) -> Option<Self> {
        let &Fault::Duplicate { kind, first, again } = fault else {
            return None;
        };
        Some(Self {
            kind,
            places: (first, again),
        })
    }

    /// ERR-9: whether `reports` has one of this very pair, for the argument
    /// at `at`. It names the second as its primary place ([`Keyed::report`])
    /// or, where it is placed at the call, both as related ones
    /// ([`Self::placed_in`]). A place can be written with its grouping or
    /// without (EXPR-1). One that holds both is that of an outer entry, whose
    /// report says nothing of this pair.
    pub(crate) fn reported_in(&self, reports: &[Diagnostic], at: Location) -> bool {
        let (code, _) = self.given_to("call");
        let (first, again) = self.places;
        let names_first = |place| nested(place, first) && !nested(place, again);
        let names_again = |place| nested(place, again) && !nested(place, first);
        reports.iter().any(|report| {
            let mut related = report.related.iter().map(|related| related.location);
            report.code.as_str() == code
                && nested(report.primary, at)
                && related.clone().any(names_first)
                && (names_again(report.primary) || related.any(names_again))
        })
    }

    /// Where the repeated member or key is written.
    pub(crate) fn again(&self) -> Location {
        self.places.1
    }

    /// The direct EXPR-9 diagnostic at the repeated member or key, with the
    /// first occurrence as its related location ([`Keyed::report`]).
    pub(crate) fn report_direct(&self) -> Diagnostic {
        self.kind.report(self.places.0, self.places.1)
    }

    /// The code of the report, and why, after what is given to `taker`: a
    /// `call`, or a `type` ([`NoDefault::report`]).
    fn given_to(&self, taker: &str) -> (&'static str, String) {
        let (code, what) = match self.kind {
            Keyed::Member => (codes::SET_DUPLICATE_MEMBER, "a member of the set"),
            Keyed::Key => (codes::DICT_DUPLICATE_KEY, "a key of the dictionary"),
        };
        let why = format!("for this {taker} repeats {what}, which EXPR-9 rejects");
        (code, why)
    }

    /// The rejection at `at` of what leaves the generic value parameter
    /// `name` to its default, `text`, which repeats one so for `taker` (GEN-2d).
    fn default_report(&self, (name, text): (&str, &str), taker: &str, at: Location) -> Diagnostic {
        let (code, why) = self.given_to(taker);
        let message = format!("this leaves `{name}` to its default, and `{text}` {why}");
        self.placed_in(crate::error(Category::Type, code, at, message, "GEN-8"))
    }

    /// `report`, with both places.
    pub(crate) fn placed_in(&self, report: Diagnostic) -> Diagnostic {
        let (first, again) = self.places;
        report
            .with_related(again, REPEATED_HERE)
            .with_related(first, "first written here")
    }
}

/// What the report of a repeat says of the second place ([`Repeated::placed_in`]).
const REPEATED_HERE: &str = "this is the same constant as an earlier one";

/// The two places that [`Repeated::placed_in`] put in `report`, the repeated
/// one first. `None` for a report of anything else.
pub(crate) fn repeated_places(report: &Diagnostic) -> Option<(Location, Location)> {
    let labels = &report.related;
    let again = labels
        .iter()
        .position(|label| label.message == REPEATED_HERE)?;
    Some((labels[again].location, labels.get(again + 1)?.location))
}

/// ERR-9: which of `diagnostics` tells at `at` the repeated member or key that
/// `report` tells. The call that makes an instance and the instance's own
/// body can both find it, each with its own words: it is the same one where
/// both places are the same. One member can repeat another one in each of two
/// instances, and those are two faults.
pub(crate) fn repeat_told(
    diagnostics: &Diagnostics,
    report: &Diagnostic,
    at: Location,
) -> Option<usize> {
    let places = repeated_places(report)?;
    diagnostics.as_slice().iter().position(|earlier| {
        earlier.code == report.code
            && earlier.primary == at
            && repeated_places(earlier) == Some(places)
    })
}

/// Whether one of two places holds the other.
fn nested(one: Location, other: Location) -> bool {
    let holds = |outer: Location, inner: Location| {
        outer.span.start <= inner.span.start && inner.span.end <= outer.span.end
    };
    one.file == other.file && (holds(one, other) || holds(other, one))
}

/// Why the default of a generic value parameter gives what takes it no
/// compile-time constant (GEN-2d, item 7).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum NoDefault {
    /// Evaluating it fails (NUM-2, NUM-12).
    Fails,
    /// A set or a dictionary in it repeats a member or a key (EXPR-9).
    Repeats(Repeated),
    /// It reads a zoned datetime with no offset (LEX-12).
    LeftOut,
    /// This compiler does not work it out.
    Unknown,
}

impl NoDefault {
    /// The report at `at`, the name of what leaves the parameter `name` to
    /// its default, written `text`. `taker` is what takes it: `call`, or
    /// `type` for a struct written without its arguments.
    pub(crate) fn report(
        self,
        (name, text): (&str, &str),
        taker: &str,
        at: Location,
    ) -> Diagnostic {
        let why = match self {
            Self::Fails => {
                format!("fails when it is evaluated for this {taker}: {FAILURES}")
            }
            Self::Repeats(repeated) => return repeated.default_report((name, text), taker, at),
            Self::LeftOut => {
                format!("gives no compile-time constant for this {taker}: {LEFT_OUT}")
            }
            Self::Unknown => format!("gives no compile-time constant for this {taker}"),
        };
        crate::error(
            Category::Type,
            codes::GENERIC_ARGUMENT_CONSTANT,
            at,
            format!("this leaves `{name}` to its default, `{text}`, which {why}"),
            "GEN-8",
        )
    }
}

/// How evaluating a constant can fail, for each report of it here and that of
/// a constant its place requires (`values::constants`).
pub(crate) const FAILURES: &str = "an operation in it is out of its type's range, divides by zero, names no \
                        member of its enum, reads what a list, a text, a `bytes` or a \
                        dictionary does not hold, or repeats a member of a set or a key of a \
                        dictionary";
