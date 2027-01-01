//! The bodies of value functions: the type of each expression, what a
//! place expects of it, and the bindings of a body. Each test cites its
//! rule.
//!
//! A finding is written `file:line:column category/code rule`; a code
//! local to this compiler has `local:` before it.

mod anonymous_results;
mod assignment;
mod collections;
mod configuration;
mod function_arguments;
mod generic_calls;
mod literals;
mod nullables;
mod pack_guards;

use crate::common::Checked;
use hgl_analyser::Detail;
use hgl_analyser::hir::{Callee, Expr, ExprKind, Form};

/// No findings.
const NONE: [&str; 0] = [];

/// The message of each finding, in order.
fn messages(checked: &Checked) -> Vec<&str> {
    checked
        .findings
        .iter()
        .map(|finding| finding.message.as_str())
        .collect()
}

/// The call an expression is, as `operator(candidate's signature)`:
/// `add_(lhs: i64, rhs: f64) -> f64`. With it, how the call is written.
fn call_of(checked: &Checked, value: &Expr) -> (String, Form) {
    let ExprKind::Call {
        callee:
            Callee::Candidate {
                operator,
                module,
                declaration,
                ..
            },
        form,
        ..
    } = &value.kind
    else {
        panic!("a call of a candidate: {:?}", value.kind);
    };
    let modules = &checked.program.modules;
    let Detail::Callable(signature) = &modules[*module].details[*declaration] else {
        panic!("a candidate has a signature");
    };
    let name = &modules[operator.0].declarations[operator.1].name;
    (format!("{name}{signature}"), *form)
}
