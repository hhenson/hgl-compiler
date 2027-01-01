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

use crate::declared::names_parameter;
use crate::selections::{
    Argument, Basis, Call, Case, Kind, Origin, Outcome, Selected, Taken, Through,
};
use crate::{Program, Role};

/// A call that is not shown to be closed.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenCall {
    /// The call as it was observed.
    pub call: Call,
    /// What is known of it, with the reason.
    pub finding: Finding,
    /// The case the finding is of: the call itself, or the first of its
    /// cases that is not closed ([`Basis::Listed`]).
    pub case: Case,
}

impl OpenCall {
    /// The candidate the case selects now.
    pub fn selected(&self) -> Option<&Selected> {
        match &self.case.outcome {
            Outcome::Selected(selected) => Some(selected),
            Outcome::Rejected { .. } | Outcome::NotJudged { .. } => None,
        }
    }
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
/// Only what a library gives its users is asked: a test and an application,
/// its private functions among it, select for themselves (TST-1, UNIT-14).
/// An OPS-12 comparison is asked where the default that makes it is written.
pub(crate) fn open_calls(program: &Program, calls: Vec<Call>) -> Vec<OpenCall> {
    let applications: Vec<_> = program
        .modules
        .iter()
        .filter(|module| module.application)
        .map(|module| module.path.as_str())
        .collect();
    calls
        .into_iter()
        .filter(|call| {
            !matches!(call.enclosing.kind, Kind::Test | Kind::Application)
                && call.enclosing.identity.test.is_none()
                && !applications.contains(&call.enclosing.identity.module.as_str())
                && call.origin != Origin::Implied("OPS-12")
                // CORE-11, way 2: no other module names a private operator.
                && call.exported
        })
        .filter_map(|call| {
            let (finding, case) = finding(&call)?;
            Some(OpenCall {
                finding,
                case,
                call,
            })
        })
        .collect()
}

/// What keeps `call` from being closed, and the case it is of. `None` for a
/// closed call.
fn finding(call: &Call) -> Option<(Finding, Case)> {
    let whole = Case {
        basis: call.basis,
        requested: call.requested.clone(),
        outcome: call.outcome.clone(),
    };
    if call.members.is_empty() {
        return Some((decision(&whole)?, whole));
    }
    // GEN-7b: each case is a call of its own. An open one says more than an
    // undecided one.
    call.members
        .iter()
        .filter_map(|case| Some((decision(case)?, case.clone())))
        .min_by_key(|(finding, _)| matches!(finding, Finding::Undecided(_)))
}

/// [`finding`] for one decision of GEN-5.
fn decision(case: &Case) -> Option<Finding> {
    match case.basis {
        // CORE-11, way 4: the body asks for the candidate the instance
        // selects, a program's included.
        Some(Basis::Stated) => return None,
        // CTRL-16: worked out where the program is compiled.
        Some(Basis::Constant) => return None,
        Some(Basis::Listed) => {
            return Some(Finding::Undecided(
                "each instance selects its own candidate",
            ));
        }
        Some(Basis::Supposed) | None => {}
    }
    match &case.outcome {
        Outcome::Selected(selected) => match outranked(selected)? {
            Finding::Open(_) if case.basis == Some(Basis::Supposed) => Some(Finding::Undecided(
                "it is open in a case that no instance is shown to have",
            )),
            finding => Some(finding),
        },
        Outcome::Rejected { .. } => Some(Finding::Undecided("no one candidate takes this call")),
        Outcome::NotJudged { reason } => Some(Finding::Undecided(reason)),
    }
}

/// CORE-11, way 3: a concrete candidate of the call's setting that takes
/// each operand as the type it is ties with a program's equal one, and none
/// outranks it. Which step of GEN-5 would prefer another to `selected`?
fn outranked(selected: &Selected) -> Option<Finding> {
    // GEN-19f: the receiver rules out every candidate a client could add.
    if selected.core_slice {
        return None;
    }
    let options = || {
        selected
            .generics
            .iter()
            .filter_map(|one| one.given.as_ref())
    };
    if selected
        .parameters
        .iter()
        .any(|parameter| parameter.through != Through::Concrete)
        || options().any(|(declared, _)| names_parameter(declared))
    {
        return Some(Finding::Open(
            "the candidate is generic: one for these types alone outranks it (GEN-5n)",
        ));
    }
    let inputs = selected.parameters.iter().flat_map(|one| &one.arguments);
    let options = options().map(|(_, argument)| argument);
    if let Some(reason) = inputs.chain(options).find_map(refitted) {
        return Some(Finding::Open(reason));
    }
    // GEN-5o: where the candidates' types are the same, the one of the
    // preferred role is selected.
    match selected.preferred {
        None => Some(Finding::Undecided(
            "an instance settles whether an operand is a connection (FN-6)",
        )),
        Some(preferred) if preferred == selected.candidate.role => None,
        Some(Role::Temporal) => Some(Finding::Open(
            "the value candidate is lifted: a temporal one outranks it (GEN-5o)",
        )),
        Some(_) => Some(Finding::Open(
            "no operand is a connection: a value candidate outranks this one (GEN-5o)",
        )),
    }
}

/// Why a candidate that takes `given` as another type would outrank the one
/// selected. An operator that declares the parameter's type itself is no
/// exception yet, though only an `any` can then be another type (GEN-6b).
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
