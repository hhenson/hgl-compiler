//! How the instance walk of the `requires` checks ([`super`]) tells a
//! report of an instance at the calls that make it (GEN-7p): each call
//! between the outside call and the instance named, and what a generic
//! graph's or node's `expect` lines report told as a value function's
//! is (FN-20).

use hgl_diagnostics::{Diagnostic, Diagnostics};

use super::MakingCall;

/// ERR-9, GEN-7p: a body reread and the instance walk can report the same
/// rejection. Identify it by its condition and concrete path or source.
pub(super) fn application_reported(
    diagnostics: &Diagnostics,
    report: &Diagnostic,
    path: &[MakingCall],
) -> bool {
    let Some((application, callers)) = path.split_first() else {
        return false;
    };
    let same_start = |left: hgl_diagnostics::Location, right: hgl_diagnostics::Location| {
        left.file == right.file && left.span.start == right.span.start
    };
    let names = |earlier: &Diagnostic, call: &MakingCall| {
        let label = making_label(call);
        earlier
            .related
            .iter()
            .any(|related| related.message == label && same_start(related.location, call.at))
            || same_start(earlier.primary, call.at) && earlier.notes.contains(&label)
    };
    let application_label = making_label(application);
    diagnostics.as_slice().iter().any(|earlier| {
        let related = &earlier.related;
        if earlier.code != report.code
            || earlier.message != report.message
            || !same_start(earlier.primary, report.primary)
            || !report.related.iter().all(|label| related.contains(label))
        {
            return false;
        }
        // A result annotation and a construction can record the same
        // concrete application at different spans in the same caller.
        let names_application = earlier.notes.contains(&application_label)
            || related.iter().any(|label| label.message == application_label);
        if names_application && callers.iter().all(|call| names(earlier, call)) {
            return true;
        }
        // The graph check can report the site before it has a named path.
        related.iter().any(|label| {
            label.message == "this destination in the generic graph is checked for this instance"
                && same_start(label.location, application.at)
        })
    })
}

fn making_label(call: &MakingCall) -> String {
    format!("this call makes the instance `{}`", call.instance)
}

/// `report` with each call of `paths` that makes an instance related,
/// named, once (GEN-7p: "this call makes the instance").
pub(super) fn with_making_calls(mut report: Diagnostic, paths: &[Vec<MakingCall>]) -> Diagnostic {
    for call in paths.iter().flatten() {
        let label = making_label(call);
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
