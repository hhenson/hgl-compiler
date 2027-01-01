//! Rust for `error` and `result<T, error>` in value code and in nodes (ERR-2 to ERR-5,
//! ERR-15): made, tested, taken apart and raised. Part of the writer of value code.
//!
//! ```text
//! error(message: m)          CapturedError::made(m, None)
//! ok(x), err(e)              Outcome::<i64>::Ok(x), Outcome::<i64>::Err(e)
//! is_ok(r), r.error          r.is_ok(), r.proved_error()
//! r where a T is expected    r.taken(AT)?
//! ```
//!
//! Lowering says which reads end a value function with its own failure, as it gives a
//! `result` (ERR-5, `Function::propagates`). Anywhere else a failure is a `Fault`, which
//! ends what evaluates it.

use hgl_analyser::Type;
use hgl_analyser::hir::ErrorPart;
use hgl_diagnostics::Location;
use hgl_lower::code::{Part, ResultOp, Step, Taken, Value};

use super::Writer;
use super::repr::Repr;
use crate::composites::{ERROR, OUTCOME};
use crate::graphs::STR;
use crate::program::place;

/// ERR-4. The method of the engine that reads `part`.
pub(crate) fn part_method(part: ErrorPart) -> &'static str {
    match part {
        ErrorPart::Message => "message",
        ErrorPart::Code => "code",
        ErrorPart::Context => "context",
        ErrorPart::Node => "node",
        ErrorPart::Phase => "phase",
        ErrorPart::EvaluationTime => "evaluation_time",
    }
}

/// ERR-3. The method that asks for a success, or for a failure.
pub(crate) fn test_method(success: bool) -> &'static str {
    if success { "is_ok" } else { "is_err" }
}

impl Writer<'_> {
    /// What `value` does with a result or an error, or the change of a window.
    pub(super) fn result_op(&mut self, op: &ResultOp, value: &Value, depth: usize) -> String {
        match op {
            // ERR-3. Inspect the tag without raising a stored failure.
            ResultOp::Test(success, of) => {
                format!("({}).{}()", self.value(of, depth), test_method(*success))
            }
            ResultOp::Made(success, payload) => {
                let Some(Repr::Checked(held)) = self.repr(&value.ty) else {
                    return self.missing(value.at, format!("a value of the type `{}`", value.ty));
                };
                let (tag, expected) = if *success {
                    ("Ok", Repr::Scalar(held))
                } else {
                    ("Err", Repr::Error)
                };
                let payload = self.fitted(payload, Some(&expected), depth);
                format!("{OUTCOME}::<{held}>::{tag}({payload})")
            }
            ResultOp::Error {
                message,
                code,
                code_first,
            } => {
                let text = Repr::Scalar(STR);
                let message = self.fitted(message, Some(&text), depth);
                let Some(code) = code else {
                    return format!("{ERROR}::made({message}, None)");
                };
                let optional = Repr::Optional(Box::new(text));
                let code = self.fitted(code, Some(&optional), depth);
                let message = format!("let temp3: {STR} = {message}; ");
                let code = format!("let temp4: {} = {code}; ", optional.text());
                // EXPR-2, ERR-17.1. They are evaluated in the order written.
                let (first, second) = if *code_first {
                    (code, message)
                } else {
                    (message, code)
                };
                format!("{{ {first}{second}{ERROR}::made(temp3, temp4) }}")
            }
            ResultOp::Part(part, of) => {
                format!("({}).{}()", self.value(of, depth), part_method(*part))
            }
            ResultOp::Child(of) => self.checked_part(of, value, depth),
            // END-3, END-9, ERR-14. Only the plain form propagates a
            // missing change. A result place keeps it for the caller.
            ResultOp::Arrival(local) | ResultOp::Departure(local) => {
                let method = if matches!(op, ResultOp::Arrival(_)) {
                    "delta_value"
                } else {
                    "removed_value"
                };
                let checked = matches!(value.ty, Type::Result { .. });
                let at = place(self.lowered, self.module, value.at);
                let read = format!("{}.{method}({at}).cloned()", self.view(*local));
                if checked {
                    format!("{OUTCOME}::from({read})")
                } else {
                    format!("{read}?")
                }
            }
        }
    }

    /// TIME-1, ERR-14. The part `of`, whose read gives its failure as data: no value, or a
    /// position that the list does not have. A failure of an index or a key itself is none of
    /// the read, so one that can fail is not written.
    fn checked_part(&mut self, of: &Part, value: &Value, depth: usize) -> String {
        let safe = |step: &Step| match step {
            Step::Position(place) | Step::Key(place) => !place.fails && !place.changes,
            Step::Member(_) | Step::Property(_) => true,
        };
        if !of.path.iter().all(safe) {
            return self.missing(value.at, "a checked read at an index that can fail");
        }
        let Some(Repr::Checked(held)) = self.repr(&value.ty) else {
            return self.missing(value.at, format!("a value of the type `{}`", value.ty));
        };
        let read = self.part(of, value, false, depth);
        // The closure takes what `?` in the read leaves with.
        format!(
            "{OUTCOME}::<{held}>::from((|| -> ::std::result::Result<{held}, \
             ::hgl_engine::Fault> {{ Ok({read}) }})())"
        )
    }

    /// ERR-3, ERR-5, ERR-15. A payload of the result `of`, read at `at`.
    pub(super) fn take_result(
        &mut self,
        taken: Taken,
        of: &Value,
        at: Location,
        depth: usize,
    ) -> String {
        let result = self.value(of, depth);
        match taken {
            Taken::Success => format!("({result}).proved_value()"),
            Taken::Error => format!("({result}).proved_error()"),
            Taken::Result if self.propagates.result => format!(
                "(match {result} {{ {OUTCOME}::Ok(temp3) => temp3, \
                 {OUTCOME}::Err(temp3) => return Ok({OUTCOME}::Err(temp3)) }})"
            ),
            Taken::Result => {
                let at = place(self.lowered, self.module, at);
                format!("({result}).taken({at})?")
            }
            Taken::Nullable | Taken::PresentChild => self.missing(at, "a result or child payload"),
        }
    }

    /// ERR-5, ERR-12. The value that `read`, an `Option`, holds. A null is the failure
    /// of the function's own result, where it gives one.
    pub(super) fn take_present(&mut self, read: String, at: Location) -> String {
        if !self.propagates.nullable {
            return self.take(read, "value.null", at);
        }
        let at = place(self.lowered, self.module, at);
        format!(
            "(match {read} {{ Some(temp3) => temp3, None => return \
             Ok({OUTCOME}::Err(::hgl_engine::Fault::new(\"value.null\", {at}).into())) }})"
        )
    }
}
