//! What a candidate's selection asks of a slice (EXPR-35, GEN-19f): whether
//! the call is core's `slice` of a type of the language, and whether an
//! operand is a slice that its place may make a list of a fixed size.
//! [`super::super::slice_constants`] reads the operand.

use crate::body::terms::CoreName;
use crate::hir::{Expr, ExprKind};
use crate::program::OperatorRef;
use crate::program_tables::Given;
use crate::types::{Argument, Signature, Type};
use crate::values::Typer;
use crate::values::call_terms::CallKeys;
use crate::values::call_terms::CallKeys;
use crate::values::candidates::GivenOperands;
use crate::values::fit::{not_null, unsized_list};
use crate::values::forms::{indexed_payload, is_row};
use crate::values::slice_constants::Part;
use crate::values::operands::SourceOperands;
use easy_ext::ext;

/// Whether `ty` is a list of a fixed size, or a `T?` of one.
pub(super) fn fixed_list(ty: &Type) -> bool {
    matches!(not_null(Some(ty)), Some(Type::List { size: Some(_), .. }))
}

/// What a slice gives a parameter.
#[ext(GivenSlices)]
impl Given {
    /// Whether this is a slice of a fixed-size list by constants, or an `if`
    /// or a block that ends in one, not read yet but for its type
    /// (`Typer::sliced_operand`).
    pub(super) fn sliced(&self) -> bool {
        self.by_place
            && matches!(self.value.kind, ExprKind::Unread)
            && unsized_list(&self.value.ty)
            && self.node.as_ref().is_some_and(|node| {
                let node = node.ungrouped();
                node.view().slices()
                    || node.callee().is_some()
                    || node.conditional()
                    || node.tail().is_some()
            })
    }
}

impl Typer<'_> {
    /// GEN-19f, conditions 1 and 2: whether this calls core's `slice` of a
    /// value whose slices are core's. Only core's candidates are admitted.
    pub(super) fn slices_a_row(
        &self,
        operator: OperatorRef,
        public: &Signature,
        given: &[Given],
    ) -> bool {
        self.projection_operator(CoreName::Slice, (operator.module, &[operator.declaration]))
            .is_some()
            && (given.iter()).any(|given| {
                given.key.public_parameter(public) == sequence(public)
                    && is_row(indexed_payload(given.ty()))
            })
    }

    /// EXPR-35 and FN-19: once a spread is expanded, check the operand
    /// bound to step. The written-slice reader handles calls without spreads.
    pub(in crate::values) fn reject_expanded_slice_step(
        &mut self,
        operator: OperatorRef,
        public: &Signature,
        given: &[Given],
    ) -> bool {
        if !self.slices_a_row(operator, public, given) {
            return false;
        }
        let Some(step) = public
            .parameters
            .iter()
            .position(|parameter| parameter.name == "step")
        else {
            return false;
        };
        given
            .iter()
            .find(|argument| argument.key.public_parameter(public) == Some(step))
            .and_then(|argument| argument.node.as_ref())
            .is_some_and(|source| matches!(self.constant_step(source.view()), Part::Rejected))
    }

    /// GEN-19f, condition 1: what core's `slice` called by its name is given
    /// is read as the brackets read it (GEN-19e), before a candidate is
    /// chosen. An argument's own reading (GEN-5) takes a result and then a
    /// nullable, and both only of a `result<T, error>`. `explicit` is the S
    /// that the call writes, if any: one that is no row itself takes the value
    /// whole (GEN-8).
    pub(in crate::values) fn read_sliced_row(
        &mut self,
        operator: OperatorRef,
        public: &Signature,
        explicit: Option<&Argument>,
        given: &mut [Given],
    ) {
        if explicit.is_some_and(|written| !matches!(written, Argument::Type(ty) if is_row(ty)))
            || !self.slices_a_row(operator, public, given)
        {
            return;
        }
        for given in given {
            if given.key.public_parameter(public) == sequence(public)
                && !given.by_place
                && !self.composes(&given.value)
            {
                let unread = Expr::unsettled(ExprKind::Unread, Type::Unknown, given.value.at);
                let value = std::mem::replace(&mut given.value, unread);
                given.value = self.index_receiver(value);
            }
        }
    }
}

/// The parameter of core's `slice` that is what is sliced. The option
/// `closed` stands before it.
fn sequence(public: &Signature) -> Option<usize> {
    (public.parameters.iter()).position(|parameter| !parameter.configuration)
}
