//! A place inside a value, `order.lines[0]`: what it is a part of, and
//! what takes no assignment through it (EXPR-3, GEN-20, NATIVE-6). Part of
//! the typing pass ([`super`]). A statement assigns one, and a call gives
//! one to a `var` parameter (FN-15).

use hgl_diagnostics::{Category, Diagnostic, Diagnostics, Location};

use super::Typer;
use crate::hir::{ErrorPart, Expr, ExprKind, Local};
use crate::types::{NamedKind, Type};
use crate::{codes, local_error};

impl Typer<'_> {
    /// What a place reaches into that takes no assignment, and the rule
    /// that says so: a native value, whose properties are read-only
    /// (NATIVE-6), or a delta that is a type of its own (TYPE-16). The
    /// place is a property of one or something inside one, however the
    /// value is reached: `items[0].size`, with `items` a list of a
    /// native type, is one. ERR-4: "`.context` is a read-only nullable
    /// record": an error's context and its parts are read-only too.
    /// IDX-5: an `error`'s fields are read-only (GEN-20).
    pub(super) fn read_only_inside(place: &Expr) -> Option<(String, &'static str)> {
        let mut at = place;
        loop {
            match &at.kind {
                // GEN-20: `.value` and `.error` of a result or a capture
                // are read-only whatever holds the result.
                ExprKind::Payload { .. } | ExprKind::Captured { .. } => {
                    return Some(("a `result` or a capture".to_string(), "GEN-20"));
                }
                ExprKind::ErrorPart { part, .. } => {
                    return match part {
                        ErrorPart::Context => Some(("`error`".to_string(), "ERR-4")),
                        ErrorPart::Node | ErrorPart::Phase | ErrorPart::EvaluationTime => {
                            Some(("an error's context".to_string(), "ERR-4"))
                        }
                        ErrorPart::Message | ErrorPart::Code => {
                            Some(("an `error`".to_string(), "ERR-4"))
                        }
                    };
                }
                ExprKind::Field { base, .. } | ExprKind::Index { base, .. } => {
                    match &base.ty {
                        Type::Named {
                            kind: NamedKind::Native,
                            ..
                        } => return Some((format!("`{}`, a native type", base.ty), "NATIVE-6")),
                        Type::Delta(_) => {
                            return Some((format!("`{}`, a delta", base.ty), "TYPE-16"));
                        }
                        _ => {}
                    }
                    at = base;
                }
                // The implicit read of a nullable base is no new place.
                ExprKind::NullRead { value, .. } => at = value,
                _ => return None,
            }
        }
    }

    /// The expression a place is a part of, one step toward its root:
    /// the base of a field, an index or a part of an error, the result
    /// or capture a payload is read of, or what an implicit read reads.
    /// `None` at the root.
    pub(super) fn place_base(place: &Expr) -> Option<&Expr> {
        match &place.kind {
            ExprKind::Field { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::ErrorPart { base, .. }
            | ExprKind::Payload { result: base, .. }
            | ExprKind::Captured { capture: base, .. } => Some(base),
            ExprKind::NullRead { value, .. } => Some(value),
            // ERR-15: a result read where its T is expected is no new
            // place either, whether it is raised or becomes a null.
            ExprKind::Raised { result, .. } | ExprKind::OrNull { result, .. } => Some(result),
            _ => None,
        }
    }

    /// The root of a place, read through the parts of an error, the
    /// payload of a result or a capture and a nullable read as well as
    /// fields and indices: `f` of `f.message`, `s` of `s.error.message`
    /// (ERR-4, GEN-20). A call is its own root: what it gives is no
    /// place.
    pub(super) fn root_through_parts(place: &Expr) -> &Expr {
        let mut root = place;
        while let Some(base) = Self::place_base(root) {
            root = base;
        }
        root
    }

    /// GEN-20: a place through `.value` or `.error` of a result is
    /// read-only and reads nothing, so it is reported once, as
    /// `binding.immutable`, and the guard's report
    /// (`result.required_variant`) for each such payload along the place
    /// is taken back. A read in an index expression of the place is not
    /// along it and keeps its report.
    pub(super) fn retract_unproven_reads(&mut self, place: &Expr) {
        let mut payloads = Vec::new();
        let mut along = place;
        loop {
            if matches!(along.kind, ExprKind::Payload { .. }) {
                payloads.push(along.at);
            }
            match Self::place_base(along) {
                Some(base) => along = base,
                None => break,
            }
        }
        if payloads.is_empty() {
            return;
        }
        retract(self.results.diagnostics, &payloads);
    }
}

/// Takes back each report of an unproven payload that ends where one of
/// `payloads` does.
fn retract(diagnostics: &mut Diagnostics, payloads: &[Location]) {
    let mut index = diagnostics.len();
    while index > 0 {
        index -= 1;
        let report = &diagnostics.as_slice()[index];
        let along_the_place = payloads.iter().any(|payload| {
            report.primary.file == payload.file
                && report.primary.span.start >= payload.span.start
                && report.primary.span.end == payload.span.end
        });
        if along_the_place
            && report.code == hgl_diagnostics::Code::Catalogued(codes::RESULT_REQUIRED_VARIANT)
        {
            diagnostics.remove(index);
        }
    }
}

/// The existing CTRL-15 restriction on writing an outer binding from a child.
pub(super) fn child_loop_write(binding: &Local, at: Location) -> Diagnostic {
    local_error(
        Category::Phase,
        codes::local::LOOP_CARRIED,
        at,
        format!(
            "`{}` is declared outside this loop, which makes one child for each member: \
             nothing is carried from one child to the next",
            binding.name
        ),
        "CTRL-15",
    )
    .with_related(binding.at, "declared here")
}
