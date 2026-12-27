//! The operator calls of a program's bodies that another program could
//! redirect: core's CORE-11 (closed calls), answered from the decisions
//! [`crate::selections`] records.
//!
//! A program may declare candidates for an exported operator (GEN-4). A
//! call is closed where none it could declare is selected in place of the
//! one selected now. It is *open* where one could be, and *undecided* where
//! this pass cannot tell. The answer changes nothing: it is no diagnostic,
//! and no call selects otherwise for it.
//!
//! ```text
//! values (GEN-5, GEN-7) --[selections::Call]--> open_calls --[OpenCall]--> hgl check --open-calls
//! ```

use crate::Role;
use crate::selections::{
    Argument, Basis, Call, Form, Kind, Origin, Outcome, Selected, Setting, Taken, Through,
};

/// A call that is not shown to be closed.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenCall {
    /// The call as it was observed.
    pub call: Call,
    /// What is known of it, with the reason.
    pub finding: Finding,
    /// The candidate the finding is of: the one the call selects, or the
    /// one it selects in the case that is not closed ([`Basis::Listed`]).
    pub selected: Option<Box<Selected>>,
}

/// Why a call is not shown to be closed, in a sentence for the reader.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Finding {
    /// A program's candidate could be selected in place of this one.
    Open(&'static str),
    /// This pass cannot tell.
    Undecided(&'static str),
}

/// The calls of `calls` that are not closed, in their order.
///
/// Only what a library gives its users is asked: a test and an
/// application select for themselves (TST-1, UNIT-14). An OPS-12 comparison
/// is asked where the default that makes it is written.
pub(crate) fn open_calls(calls: Vec<Call>) -> Vec<OpenCall> {
    calls
        .into_iter()
        .filter(|call| {
            !matches!(call.enclosing.kind, Kind::Test | Kind::Application)
                && call.enclosing.identity.test.is_none()
                && call.origin == Origin::Written
                // CORE-11, way 2: no other module names a private operator.
                && call.exported
        })
        .filter_map(|call| {
            let (finding, selected) = finding(&call)?;
            Some(OpenCall {
                finding,
                selected: selected.cloned().map(Box::new),
                call,
            })
        })
        .collect()
}

/// What keeps `call` from being closed, and the selection it is of. `None`
/// for a closed call.
fn finding(call: &Call) -> Option<(Finding, Option<&Selected>)> {
    match call.basis {
        // CORE-11, way 4: the body asks for the candidate the instance
        // selects, a program's included.
        Some(Basis::Stated) => None,
        // CTRL-16: worked out where the program is compiled.
        Some(Basis::Constant) => None,
        Some(Basis::Listed) if call.members.is_empty() => Some((
            Finding::Undecided("each instance selects its own candidate"),
            None,
        )),
        // GEN-7b: each case is a call of its own. An open one says more
        // than an undecided one.
        Some(Basis::Listed) => call
            .members
            .iter()
            .filter_map(|member| decision(call, member))
            .min_by_key(|(finding, _)| matches!(finding, Finding::Undecided(_))),
        None => decision(call, &call.outcome),
    }
}

/// [`finding`] for one decision of GEN-5.
fn decision<'c>(call: &Call, outcome: &'c Outcome) -> Option<(Finding, Option<&'c Selected>)> {
    let selected = match outcome {
        Outcome::Selected(selected) => selected.as_ref(),
        Outcome::Rejected { .. } => {
            let reason = "no one candidate takes this call";
            return Some((Finding::Undecided(reason), None));
        }
        Outcome::NotJudged { reason } => return Some((Finding::Undecided(reason), None)),
    };
    outranked(call, selected).map(|finding| (finding, Some(selected)))
}

/// CORE-11, way 3: a concrete candidate of the call's setting that takes
/// each operand as the type it is ties with a program's equal one, and none
/// outranks it. Which step of GEN-5 would prefer another to `selected`?
fn outranked(call: &Call, selected: &Selected) -> Option<Finding> {
    let arguments = || {
        selected
            .parameters
            .iter()
            .flat_map(|parameter| &parameter.arguments)
    };
    if selected
        .parameters
        .iter()
        .any(|parameter| parameter.through != Through::Concrete)
    {
        return Some(Finding::Open(
            "the candidate is generic: one for these types alone outranks it (GEN-5n)",
        ));
    }
    if let Some(reason) = arguments().find_map(refitted) {
        return Some(Finding::Open(reason));
    }
    if arguments().any(|given| !given.settled) {
        return Some(Finding::Undecided(
            "an instance settles whether an operand is a connection (FN-6)",
        ));
    }
    // GEN-5o: in composition a temporal candidate is preferred where an
    // operand is a connection, and a value candidate anywhere else. A
    // function given to a parameter has the operands of its template.
    let connected = match call.form {
        Form::Bare => true,
        Form::Named | Form::Binary | Form::Unary => arguments().any(|given| given.connection),
    };
    let preferred = if call.setting == Setting::Composition && connected {
        Role::Temporal
    } else {
        Role::Value
    };
    (selected.candidate.role != preferred).then_some(Finding::Open(match preferred {
        Role::Temporal => "the value candidate is lifted: a temporal one outranks it (GEN-5o)",
        _ => "no operand is a connection: a value candidate outranks this one (GEN-5o)",
    }))
}

/// Why a candidate that takes `given` as another type would outrank the one
/// selected. An operator that declares the parameter's type itself is no
/// exception while a candidate's other type is not rejected (GEN-6b).
fn refitted(given: &Argument) -> Option<&'static str> {
    if !given.reads.is_empty() {
        return Some(
            "an operand is read: a candidate that takes it whole outranks this one (GEN-5f, GEN-5k)",
        );
    }
    if given.taken != Taken::Exact {
        return Some(
            "an operand is widened: a candidate that takes it as it is outranks this one (GEN-5h, GEN-5l)",
        );
    }
    (!given.as_it_is).then_some(
        "an operand has another type of its own: a candidate for that type outranks this one (GEN-5g, GEN-5l, GEN-5n)",
    )
}
