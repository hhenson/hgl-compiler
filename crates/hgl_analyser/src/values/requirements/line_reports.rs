//! How the instance walk of the `requires` checks ([`super`]) tells a
//! report of an instance at the calls that make it (GEN-7p): each call
//! between the outside call and the instance named, and what a generic
//! graph's or node's `expect` lines report told as a value function's
//! is (FN-20).

use hgl_diagnostics::{Diagnostic, Diagnostics};

use super::MakingCall;

/// `report` with each call of `paths` that makes an instance related,
/// named, once (GEN-7p: "this call makes the instance").
pub(super) fn with_making_calls(mut report: Diagnostic, paths: &[Vec<MakingCall>]) -> Diagnostic {
    for call in paths.iter().flatten() {
        let label = format!("this call makes the instance `{}`", call.instance);
        if !report
            .related
            .iter()
            .any(|related| related.location == call.at && related.message == label)
        {
            report = report.with_related(call.at, label);
        }
    }
    report
}

/// FN-20, GEN-7p: what the `expect` lines of an instance of
/// `declaration`, a graph or a node, report among `reports` is told at
/// each call outside every instance that makes it, the calls between
/// them named (`paths`), as a value function's is: a line is no
/// destination of the graph and no read of a hook. The other reports
/// are given back.
pub(super) fn tell_line_reports(
    unit: &crate::program::Module,
    declaration: usize,
    reports: Diagnostics,
    paths: &dyn Fn() -> Vec<Vec<MakingCall>>,
    diagnostics: &mut Diagnostics,
) -> Diagnostics {
    let lines = unit
        .expectations
        .get(declaration)
        .map_or(&[][..], |lines| &lines.lines);
    let in_line = |report: &Diagnostic| {
        lines.iter().any(|line| {
            super::contains_location(line.condition.at, report.primary)
                || super::contains_location(line.at, report.primary)
        })
    };
    if !reports.as_slice().iter().any(in_line) {
        return reports;
    }
    let paths = paths();
    let mut rest = Diagnostics::new();
    for report in reports.as_slice() {
        if !in_line(report) {
            rest.emit(report.clone());
        } else if !diagnostics.as_slice().contains(report) {
            super::emit_instance_report(report.clone(), &paths, diagnostics);
        }
    }
    rest
}
