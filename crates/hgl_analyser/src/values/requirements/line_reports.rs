//! How the instance walk of the `requires` checks ([`super`]) tells a
//! report of an instance at the calls that make it (GEN-7p): each call
//! between the outside call and the instance named, and what a generic
//! graph's or node's `expect` lines report told as a value function's
//! is (FN-20). One application that several paths reach is told once.

use hgl_diagnostics::{Code, Diagnostic, Diagnostics, Location};

use super::MakingCall;
use crate::codes;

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

/// Tells `report`, which rejects a struct applied at `made` in an instance,
/// at its outside call. `path` is the calls from that instance out, which
/// the report names from the outside in, and `applied` says what is applied.
///
/// ERR-9: one application of one instance is one fault. Where the outside
/// call is told of it already, by this walk or by the reading of a graph's
/// body, the calls of this path that it does not name are added to that
/// report (GEN-7p). Another application, or the same one in another
/// instance, is a fault of its own. So is one at the same place whose index
/// has another value, or another tuple's bounds (EXPR-7). A type and the construction that writes
/// it start together, and are one application.
pub(super) fn tell_application(
    report: Diagnostic,
    (made, applied): (Location, String),
    mut path: Vec<MakingCall>,
    diagnostics: &mut Diagnostics,
) {
    let start = |at: Location| (at.file, at.span.start);
    let names = |told: &Diagnostic, call: &MakingCall| {
        let label = format!("this call makes the instance `{}`", call.instance);
        // The outside call's own instance can be told as a note.
        start(call.at) == start(told.primary) && told.notes.contains(&label)
            || (told.related.iter())
                .any(|part| part.message == label && start(part.location) == start(call.at))
    };
    let condition = report.related.first().map(|part| part.location);
    // EXPR-7: the message gives the bounds, and the first related part the
    // index and its value.
    let one_index = |told: &Diagnostic| {
        report.code != Code::Catalogued(codes::TUPLE_INDEX)
            || told.message == report.message
                && (report.related.first()).is_none_or(|index| told.related.contains(index))
    };
    let told = diagnostics.as_slice().iter().position(|told| {
        let places = || told.related.iter().map(|part| part.location);
        told.code == report.code
            && start(told.primary) == start(report.primary)
            && places().any(|at| start(at) == start(made))
            && condition.is_none_or(|condition| places().any(|at| at == condition))
            && one_index(told)
            && path.first().is_none_or(|call| names(told, call))
    });
    path.reverse();
    let Some(index) = told else {
        let report = with_making_calls(report, &[path]);
        diagnostics.emit(report.with_related(made, applied));
        return;
    };
    path.retain(|call| !names(&diagnostics.as_slice()[index], call));
    if path.is_empty() {
        diagnostics.note(index);
    } else {
        diagnostics.amend(index, |told| with_making_calls(told, &[path]));
    }
}

/// FN-20, GEN-7p: what the `expect` lines of an instance of
/// `declaration`, a graph or a node, report among `reports` is told at
/// each call outside every instance that makes it, the calls between
/// them named (`paths`), as a value function's is: a line is no
/// destination of the graph and no read of a hook. The other reports
/// are given back.
pub(in crate::values) fn tell_line_reports(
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
