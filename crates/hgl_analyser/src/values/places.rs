//! A place inside a value, `order.lines[0]`: what it is a part of, and
//! what takes no assignment through it (EXPR-3, GEN-20, NATIVE-6). Part of
//! the typing pass ([`super`]). A statement assigns one, and a call gives
//! one to a `var` parameter (FN-15).

use super::Typer;
use crate::body::terms::CoreName;
use crate::hir::{Callee, ErrorPart, Expr, ExprKind, Value};
use crate::types::{NamedKind, Scalar, Type};
use crate::{codes, error};
use hgl_diagnostics::{Category, Diagnostic, Location};

impl Typer<'_> {
    /// ERR-15, GEN-19: once no candidate takes the whole result, check
    /// propagation at its operand before diagnosing the missing member.
    pub(super) fn missing_read(
        &mut self,
        base: &Expr,
        name: &str,
        at: Location,
    ) -> Option<Diagnostic> {
        let report = missing_member(&base.ty, name, at)?;
        if matches!(base.ty, Type::Result { .. }) {
            let read = self.received(base.clone(), |_| false);
            return missing_member(&read.ty, name, at);
        }
        Some(report)
    }

    /// GEN-20e: a candidate returns a value. Core has no `setattr_`
    /// candidate that could write it back to a place.
    pub(super) fn candidate_member_place(&self, place: &Expr) -> Option<Diagnostic> {
        let ExprKind::Call {
            callee:
                Callee::Candidate {
                    operator: (module, declaration),
                    ..
                },
            arguments,
            ..
        } = &Self::root_through_parts(place).kind
        else {
            return None;
        };
        let program = self.env.program;
        let name = &program.modules[*module].declarations[*declaration].name;
        if Some(*module) != program.core() || name != CoreName::GetAttr.identity() {
            return None;
        }
        let [base, name] = arguments.as_slice() else {
            return None;
        };
        let ExprKind::Literal(Value::Str(field)) = &name.value.kind else {
            return None;
        };
        missing_member(&base.value.ty, field, name.value.at)
    }

    /// What a place reaches into that takes no assignment, and the rule
    /// that says so: a native value, whose properties are read-only
    /// (NATIVE-6), or a delta that is a type of its own (TYPE-16). The
    /// place is a property of one or something inside one, however the
    /// value is reached: `items[0].size`, with `items` a list of a
    /// native type, is one. ERR-4: "`.context` is a read-only nullable
    /// record": an error's context and its parts are read-only too.
    /// IDX-5: an `error`'s fields are read-only (GEN-20).
    pub(super) fn read_only_inside(&self, place: &Expr) -> Option<(String, &'static str)> {
        self.read_only_within(place, usize::MAX)
    }

    /// The same, for what `place` reaches of the value `base` alone: what
    /// `base` is itself a part of is not looked at.
    pub(super) fn read_only_below(
        &self,
        place: &Expr,
        base: &Expr,
    ) -> Option<(String, &'static str)> {
        let depth = |of: &Expr| std::iter::successors(Some(of), |&at| Self::place_base(at)).count();
        self.read_only_within(place, depth(place).saturating_sub(depth(base)))
    }

    /// [`Typer::read_only_inside`] for the outer `steps` parts of `place`.
    fn read_only_within(&self, place: &Expr, steps: usize) -> Option<(String, &'static str)> {
        let mut at = place;
        for _ in 0..steps {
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
                ExprKind::Field { base, .. }
                | ExprKind::DeferredMember { base, .. }
                | ExprKind::Index { base, .. } => {
                    // GEN-7 D1: a singleton bound can already establish
                    // that this member or element is read-only.
                    let recovered;
                    let ty = if matches!(base.ty, Type::Parameter { .. } | Type::Unknown) {
                        recovered = self.declaration_child_type(base);
                        &recovered
                    } else {
                        &base.ty
                    };
                    // GEN-20b: an element of a `str` or a `bytes`, and in
                    // composition one of a window, is read-only. A hook has
                    // a window as the list it holds (TYPE-11).
                    if matches!(at.kind, ExprKind::Index { .. })
                        && matches!(
                            ty,
                            Type::Scalar(Scalar::Str | Scalar::Bytes) | Type::RollingWindow { .. }
                        )
                    {
                        let what = format!("`{}`, whose elements are read-only", ty);
                        return Some((what, "GEN-20"));
                    }
                    match ty {
                        Type::Named {
                            kind: NamedKind::Native,
                            ..
                        } => return Some((format!("`{}`, a native type", ty), "NATIVE-6")),
                        // GEN-20b: a date or clock property (TYPE-2), and
                        // `is_contiguous` (TYPE-24).
                        Type::Scalar(scalar) if !scalar.properties().is_empty() => {
                            let what = format!("a `{}`", scalar.as_str());
                            return Some((what, scalar.properties()[0].rule()));
                        }
                        Type::Delta(_) => {
                            return Some((format!("`{}`, a delta", ty), "TYPE-16"));
                        }
                        _ => {}
                    }
                    at = base;
                }
                // GEN-20g: an implicit result read is as read-only as .value.
                ExprKind::Raised { .. } | ExprKind::OrNull { .. } if !std::ptr::eq(at, place) => {
                    return Some(("a `result`".to_string(), "GEN-20g"));
                }
                ExprKind::NullRead { .. }
                | ExprKind::Raised { .. }
                | ExprKind::OrNull { .. }
                | ExprKind::ProvedStruct(_) => at = Self::place_base(at)?,
                _ => return None,
            }
        }
        None
    }

    /// The expression a place is a part of, one step toward its root:
    /// the base of a field, an index or a part of an error, the result
    /// or capture a payload is read of, or what an implicit read reads.
    /// A struct proof preserves this path (EXPR-34, GEN-20).
    /// `None` at the root.
    pub(super) fn place_base(place: &Expr) -> Option<&Expr> {
        match &place.kind {
            ExprKind::Field { base, .. }
            | ExprKind::DeferredMember { base, .. }
            | ExprKind::Index { base, .. }
            | ExprKind::ErrorPart { base, .. }
            | ExprKind::Payload { result: base, .. }
            | ExprKind::Captured { capture: base, .. }
            | ExprKind::ProvedStruct(base) => Some(base),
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
    /// is taken back, as is a propagation report for an implicit result
    /// read (GEN-20g). A read in an index expression of the place is not
    /// along it and keeps its report. The place was read after the first
    /// `from` diagnostics, and none of those is looked at.
    pub(super) fn retract_unproven_reads(&mut self, from: usize, place: &Expr) {
        let mut payloads = Vec::new();
        let mut raised = Vec::new();
        let mut along = place;
        loop {
            match &along.kind {
                ExprKind::Payload { .. } => payloads.push(along.at),
                ExprKind::Raised { result, .. } => raised.push(result.at),
                _ => {}
            }
            match Self::place_base(along) {
                Some(base) => along = base,
                None => break,
            }
        }
        if payloads.is_empty() && raised.is_empty() {
            return;
        }
        self.results.retract_diagnostics(from, |report, _| {
            (report.code == hgl_diagnostics::Code::Catalogued(codes::RESULT_REQUIRED_VARIANT)
                && payloads.iter().any(|payload| {
                    report.primary.file == payload.file
                        && report.primary.span.start >= payload.span.start
                        && report.primary.span.end == payload.span.end
                }))
                || (report.code
                    == hgl_diagnostics::Code::Catalogued(codes::RESULT_PROPAGATION_TYPE)
                    && raised.contains(&report.primary))
        });
    }
}

/// GEN-19e: what a member or an element of a value of `ty` is read of,
/// through a `T?`, a result and an `atomic<S>`.
pub(super) fn owner_shape(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) | Type::Result { value: inner, .. } => {
            owner_shape(inner)
        }
        ty => ty,
    }
}

/// GEN-19 and GEN-20: a missing member of a language type uses EXPR-7.
/// A memberless enum value uses the candidate diagnostic.
pub(super) fn missing_member(ty: &Type, name: &str, at: Location) -> Option<Diagnostic> {
    let shape = owner_shape(ty.omission_removed());
    let report = match shape {
        Type::Named {
            kind: NamedKind::Enum,
            ..
        } => error(
            Category::Operator,
            codes::OPERATOR_NO_CANDIDATE,
            at,
            format!("no candidate takes member `{name}` of `{ty}`"),
            "GEN-19",
        ),
        Type::Scalar(scalar) if scalar.properties().is_empty() => language_missing(ty, name, at),
        Type::TypeValue
        | Type::Trace { .. }
        | Type::Tuple(_)
        | Type::List { .. }
        | Type::Dict { .. }
        | Type::Set(_)
        | Type::RollingWindow { .. }
        | Type::Signal => language_missing(ty, name, at),
        _ => return None,
    };
    Some(report)
}

fn language_missing(ty: &Type, name: &str, at: Location) -> Diagnostic {
    error(
        Category::Name,
        codes::MEMBER_UNKNOWN,
        at,
        format!("`{ty}` has no member `{name}`"),
        "EXPR-7",
    )
}
