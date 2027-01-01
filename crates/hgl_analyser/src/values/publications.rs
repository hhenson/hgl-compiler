//! Reads whether a value is published whole or as a change (TIME-7,
//! TYPE-16) during the expression typing pass ([`super::expressions`]).

use super::expressions::ExpressionFit;
use super::fit::{accepts_float, as_tuple_delta, is_integer_literal, open};
use super::held::ordinary_place;
use super::lifting::fixed_list_extent;
use super::modes::Modes;
use super::operands::{SourceOperands, ungrouped};
use super::symbols::symbol_span;
use super::{SourceUse, Typer};
use crate::body::{
    Term,
    terms::{CoreName, Head},
};
use crate::codes;
use crate::hir::{Expr, ExprKind, Publication};
use crate::program::Program;
use crate::types::Type;

impl Typer<'_> {
    /// A value a node publishes to its result: by a `return` in a
    /// hook, an assignment to `out`, or a source's `yield`.
    ///
    /// TIME-7: "A runtime return publishes to its result." What is
    /// published is a complete value of the result, or what the result
    /// publishes in one cycle, its `delta<T>` (TYPE-16): core's cases
    /// relay a set with `return delta_value(input)`. A result of
    /// `atomic<V>` is published whole, as a V (TYPE-9: "`atomic<V>`
    /// stops expansion at a complete ordinary V"). TIME-7: "A result of
    /// `rolling_window<V, Max, Min>` takes a V, which arrives, or an input
    /// passed on (above), and nothing else (TYPE-11)", and a nullable V's delta.
    ///
    /// A value written out takes its type from its place (EXPR-5), and
    /// the place here is one or the other: `(1.0, null)` is no
    /// `tuple<f64, f64>` and is its delta. So what does not read as a
    /// complete value is read again as the delta, and stands as that
    /// where it reads clean; otherwise the complete value's reading
    /// stands, with what it reports.
    ///
    /// It gives the value and which of the two it is ([`Publication`]),
    /// so that no stage after the analyser compares types to find out.
    pub(super) fn published(
        &mut self,
        node: &SourceUse,
        result: &Type,
        what: &str,
    ) -> (Expr, Publication) {
        if let Type::RollingWindow {
            value: arriving, ..
        } = result
        {
            let value = self.expression(node, Some(arriving));
            // TIME-7: an input of the window's type, or a child of one, is
            // passed on as what arrived in it. No list is read.
            if self.names_window(&value, result) {
                let ty = result.clone();
                return (Expr { ty, ..value }, Publication::Whole);
            }
            // TIME-9a.3: an arrival is a whole value.
            if self.reject_abstract_read(&value) {
                return (value, Publication::Whole);
            }
            // TIME-7: "One of a nullable V takes its delta as well,
            // `delta<f64?>(value: 1.0)` or `delta<f64?>()`, as the arrival
            // it holds"; a generic `rolling_window<T, ...>` takes its
            // symbolic `delta<atomic<T>>` as well until `T` is known.
            let delta = Type::delta(result.clone());
            if delta != **arriving
                && !self.admits(arriving, &value.ty)
                && self.admits(&delta, &value.ty)
            {
                return (value, Publication::Delta);
            }
            let value = self.fit(value, arriving, &format!("what arrives at {what}"));
            return (value, Publication::Whole);
        }
        let whole = ordinary_place(self.env.program, result).into_owned();
        let delta = Type::delta(result.clone());
        let mark = self.mark();
        let value = self.read_publication(node, result, &whole);
        // TIME-9a.3, TYPE-12: atomic publication requires the whole value.
        if self.results.diagnostics.len() == mark.results.diagnostics
            && (self.reject_window_publication(&value, result)
                || matches!(result.omission_removed(), Type::Atomic(_))
                    && self.reject_abstract_read(&value))
        {
            return (value, Publication::Whole);
        }
        let clean = self.results.diagnostics.len() == mark.results.diagnostics;
        if !clean
            && matches!(whole, Type::Nullable(_))
            && self.unresolved_publication_result(node, &value, mark.results.diagnostics)
        {
            return (value, Publication::Whole);
        }
        // A delta, read as one whatever was expected of it:
        // `delta_value(input)`, `delta<set<i64>>(added: {1,})`.
        let given_whole = self.admits(&whole, &value.ty);
        let given_delta = delta != whole && !given_whole && self.admits(&delta, &value.ty);
        if clean {
            if open(&value.ty) || given_whole {
                // ERR-12 and ERR-15: the publication still supplies a
                // nullable place when the provisional whole value fits.
                if matches!(whole, Type::Nullable(_)) {
                    self.record_result_read(&value, Some((&whole, what)));
                }
                return (value, Publication::Whole);
            }
            if given_delta {
                // TYPE-16d: a held tuple of the type of `updated` is no
                // tuple of the result, and is taken as its delta.
                let value = as_tuple_delta(value, &delta);
                let form = change(result, &value.ty);
                return (value, form);
            }
        }
        let value = self.relayed(value, &whole);
        // Not a complete value as it reads: as the delta, where the
        // result has one that is another type.
        let fitted = clean && self.fits_whole(&value, &whole);
        if !fitted && delta != whole && self.may_reread() {
            self.take_back(mark, false);
            let mark = self.mark();
            let as_delta = self.expression(node, Some(&delta));
            let as_delta = self.fit(as_delta, &delta, what);
            // A delta that is malformed has said so itself (TYPE-16:
            // `delta.overlap`), and is a delta all the same: no complete
            // value is asked of it.
            if self.results.diagnostics.len() == mark.results.diagnostics || given_delta {
                let form = change(result, &as_delta.ty);
                return (as_delta, form);
            }
            self.take_back(mark, false);
            let value = self.read_publication(node, result, &whole);
            let value = self.relayed(value, &whole);
            return (self.fit(value, &whole, what), Publication::Whole);
        }
        (self.fit(value, &whole, what), Publication::Whole)
    }

    /// TIME-7: the initial read and any retry use the same admission.
    /// The declared output type decides forwarding, while its ordinary
    /// value type supplies the expression context (TYPE-9).
    pub(super) fn read_publication(
        &mut self,
        node: &SourceUse,
        result: &Type,
        whole: &Type,
    ) -> Expr {
        // TIME-7, TIME-9a.3: forwarding a plain endpoint publishes
        // the declared children. It does not read a whole abstract value.
        let source = node.ungrouped();
        // TIME-7 applies to the endpoint named by the publication itself.
        // A list inside an atomic result or a larger expression is a value.
        let fit = if whole == result
            && fixed_list_extent(result).is_some()
            && matches!(
                source.term(),
                Term::Apply {
                    head: Head::Identity(CoreName::GetItem),
                    ..
                }
            ) {
            ExpressionFit::FixedListPublication
        } else {
            ExpressionFit::Publication
        };
        if self.reads_children()
            && let Some(local) = self.source_local(&source)
            && self.is_temporal_input(local)
            && !self.is_reference(local)
            && self.flow.locals()[local].ty == *result
            && super::held::has_abstract_child(self.env.program, result)
        {
            self.input_read(local, source.at(), false);
            self.with_position(Modes::NAMING, Some(source.at()), |typer| {
                typer.read_source_with_fit(node, Some(whole), fit)
            })
        } else if self.reads_children() && self.requires_whole_admission(result) {
            // TIME-1, TIME-7: a matching endpoint supplies its delta. A
            // conversion or a nested operand still reads the whole value.
            let relay = Some(std::rc::Rc::new((source.at(), result.clone())));
            self.with_position(Modes::RELAY, relay, |typer| {
                typer.read_source_with_fit(node, Some(whole), fit)
            })
        } else {
            self.read_source_with_fit(node, Some(whole), fit)
        }
    }

    /// GEN-2 and TIME-7: keep a nullable publication's unresolved bare
    /// call result. A delta retry still supplies context to a call whose
    /// own result has a delta shape.
    fn unresolved_publication_result(
        &self,
        node: &SourceUse,
        value: &Expr,
        reported: usize,
    ) -> bool {
        let node = ungrouped(node.clone());
        match &value.kind {
            ExprKind::Block {
                value: Some(tail), ..
            } => {
                return node.tail().is_some_and(|source| {
                    self.unresolved_publication_result(&source, tail, reported)
                });
            }
            ExprKind::If {
                then, otherwise, ..
            } => {
                return [true, false]
                    .into_iter()
                    .filter_map(|yes| node.branch(yes))
                    .zip(std::iter::once(then.as_ref()).chain(otherwise.as_deref()))
                    .any(|(source, value)| {
                        self.unresolved_publication_result(&source, value, reported)
                    });
            }
            _ => {}
        }
        let bare = match &value.ty {
            Type::Result { value, error } if **error == Type::Error => value.as_ref(),
            other => other,
        };
        if *bare != Type::Unknown {
            return false;
        }
        let Some(span) = node
            .callee()
            .map(|callee| callee.span())
            .or_else(|| symbol_span(&node))
        else {
            return false;
        };
        self.results.diagnostics.as_slice()[reported..]
            .iter()
            .any(|report| {
                report.code.as_str() == codes::GENERIC_UNRESOLVED
                    && report.primary.file == self.env.file
                    && span.start <= report.primary.span.start
                    && report.primary.span.end <= span.end
            })
    }

    /// True when `value` is one the place of type `whole` takes: of that
    /// type, an integer literal where an `f64` is expected (EXPR-5), or a
    /// result or a `T?` whose form the place takes (ERR-12, ERR-15).
    fn fits_whole(&self, value: &Expr, whole: &Type) -> bool {
        self.admits(whole, &value.ty)
            || (is_integer_literal(value) && accepts_float(whole))
            || self.taken(whole, &value.ty).is_some()
    }
}

/// Which publication a `yield` of `value` is, where the source's result
/// `result` and the value's type are known in full: what
/// [`Typer::published`] decides where it reads the value, decided again
/// for a specialised body, whose yields keep what the generic reading
/// said while their types came from `T` (GEN-5, TIME-7, TYPE-16). A
/// `delta<T>` the generic body wrote is the whole of `T` at an instance
/// where the two are one type, as `delta<atomic<Quote>>` is a `Quote`.
pub(crate) fn republished(program: &Program, result: &Type, value: &Type) -> Publication {
    let delta = Type::delta(result.clone());
    if let Type::RollingWindow {
        value: arriving, ..
    } = result
    {
        return if delta != **arriving && !fits(arriving, value) && fits(&delta, value) {
            Publication::Delta
        } else {
            Publication::Whole
        };
    }
    let whole = ordinary_place(program, result).into_owned();
    if delta != whole && !fits(&whole, value) && fits(&delta, value) {
        change(result, value)
    } else {
        Publication::Whole
    }
}

/// True where a value of the fully known type `ty` is one of `expected`:
/// the same type, a `T` where a `T?` is expected (TYPE-14), or the
/// delta forms TYPE-16 admits. The reading of `Typer::admits` for types
/// with no open part, which has no struct inheritance: a struct that
/// inherits is no delta, so it reads as the whole either way.
fn fits(expected: &Type, ty: &Type) -> bool {
    if expected == ty {
        return true;
    }
    match expected {
        Type::Nullable(inner) => fits(inner, ty),
        Type::Delta(of) => match &**of {
            Type::Nullable(payload) => fits(&Type::delta((**payload).clone()), ty),
            Type::Atomic(inner) => match &**inner {
                Type::Nullable(payload) => fits(payload, ty),
                _ => false,
            },
            _ => false,
        },
        _ => false,
    }
}

/// Which change `given` is, where a value of the result `result` is
/// published as one: the `delta<V>` of the payload of a nullable result
/// `V?` and no payload whole or the nullable's own delta, which a source
/// may yield where `delta<V?>` is expected (TYPE-16), or the result's
/// own.
fn change(result: &Type, given: &Type) -> Publication {
    match result {
        Type::Nullable(inner)
            if *given == Type::delta((**inner).clone())
                && given != &**inner
                && *given != Type::delta(result.clone()) =>
        {
            Publication::PayloadDelta
        }
        _ => Publication::Delta,
    }
}
