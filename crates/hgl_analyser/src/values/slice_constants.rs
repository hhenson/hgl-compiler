//! The parts of a slice, `x[a:b:c]`, that are compile-time constants, since
//! they decide a type or the entries of a pack (EXPR-35, FN-19d). Part of the
//! typing pass ([`super`]). It reads and judges them: [`super::slices`] types
//! the slice of a value, and [`super::pack_slices`] has the entries of a pack's.

use hgl_diagnostics::{Category, Location};

use super::constants::INTEGER;
use super::slice_walks::{Closed, Walk};
use super::written::WrittenSlice;
use super::{Typer, Written};
use crate::body::terms::{CoreName, Role};
use crate::constant::Fault;
use crate::hir::Expr;
use crate::program_tables::Entry;
use crate::types::{ConstantValue, Detail, Signature, Type};
use crate::{codes, error};

/// What the constant parts of a slice decide the elements of, which says how
/// one that is no constant rejects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ConstantFor {
    /// A tuple, or a fixed-size list where one is expected: as a tuple's
    /// index does (EXPR-35's table).
    Elements,
    /// A pack: "as a key is" (FN-19d, condition 2).
    Pack,
}

/// What a constant part of a slice comes to.
pub(super) enum Part<T> {
    Known(T),
    /// A generic argument decides it: the instance judges it (GEN-7j).
    Later,
    /// It has been reported.
    Rejected,
}

impl<'a> Typer<'a> {
    /// An end, or with `step` the step, as the type its place takes.
    pub(super) fn read_part(&mut self, part: Written<'_>, step: bool) -> Expr {
        let nullable = Type::Nullable(Box::new(INTEGER.clone()));
        let (expected, what) = if step {
            (INTEGER, "the step of a slice")
        } else {
            (&nullable, "an end of a slice")
        };
        let value = self.read_source(&part.retain(), Some(expected));
        // GEN-21h, condition 4: a connection of an `i64?` is no step.
        if step
            && self.composes(&value)
            && matches!(value.ty.omission_removed(), Type::Nullable(payload)
                if self.admits(INTEGER, payload))
        {
            self.reject_null_step(value.at, &value.ty);
            return value;
        }
        self.fit(value, expected, what)
    }

    /// Reports the step at `at`, a connection of the nullable `given` (ERR-12).
    pub(super) fn reject_null_step(&mut self, at: Location, given: &Type) {
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::TYPE_MISMATCH,
            at,
            format!("the step of a slice is an `i64`, and this is a connection of `{given}`"),
            "ERR-12",
        ));
    }

    /// The ends, the step and the option of a slice whose type they decide,
    /// each a compile-time constant (EXPR-35's table).
    pub(super) fn constant_walk(
        &mut self,
        written: &WrittenSlice<'_>,
        of: ConstantFor,
    ) -> Part<Walk> {
        // Each is read, so that what is wrong with any of them is reported.
        let begin = written.begin.map(|end| self.typed_end(end, of));
        let end = written.end.map(|end| self.typed_end(end, of));
        let step = written.step.map(|step| self.typed_step(step, of));
        let closed = written.closed.map(|closed| self.constant_closed(closed));
        let mut later = false;
        let mut rejected = false;
        fn take<T>(part: Option<Part<T>>, later: &mut bool, rejected: &mut bool) -> Option<T> {
            match part? {
                Part::Known(value) => return Some(value),
                Part::Later => *later = true,
                Part::Rejected => *rejected = true,
            }
            None
        }
        let begin = take(begin, &mut later, &mut rejected).flatten();
        let end = take(end, &mut later, &mut rejected).flatten();
        let step = take(step, &mut later, &mut rejected).unwrap_or(1);
        let closed = take(closed, &mut later, &mut rejected).unwrap_or(Closed::BRACKETS);
        if rejected {
            Part::Rejected
        } else if later {
            Part::Later
        } else {
            Part::Known(Walk {
                begin,
                end,
                step,
                closed,
            })
        }
    }

    /// The written parts of a call of core's `slice`, given by position or
    /// by the operator's parameter names (EXPR-2). The operator reader
    /// binds spread entries and reports other argument shapes.
    pub(super) fn slice_inputs<'w>(
        &self,
        call: Written<'w>,
        public: &Signature,
    ) -> Option<WrittenSlice<'w>> {
        let mut closed = None;
        let captured = self.names_captured_call(call);
        for input in call.inputs() {
            match &input.role {
                Role::Configuration(label) if !captured => {
                    if label.text.as_ref() != "closed" || closed.is_some() {
                        return None;
                    }
                    closed = Some(call.child_use(input.value)?);
                }
                _ => {}
            }
        }
        let [base, begin, end, step] = self.ordinary_slots(call, public)?;
        Some(WrittenSlice {
            node: call,
            base: base?,
            begin,
            end,
            step,
            closed,
        })
    }

    /// Whether `written`, a slice of a fixed-size list that nothing gives a
    /// size, waits for its place ([`Typer::sliced_value`]), and its type
    /// till then. `element` is the type of its elements. What is wrong with
    /// one that does not wait is left to its reading.
    pub(super) fn waits_for_its_place(
        &mut self,
        written: &WrittenSlice<'_>,
        element: &Type,
    ) -> Option<Type> {
        let at = written.node.at();
        let typed = (self.placeless.as_ref())
            .filter(|placeless| placeless.slices.contains(&at))?
            .typed;
        let mark = self.mark();
        let walk = self.constant_walk(written, ConstantFor::Elements);
        self.take_back(mark, false);
        let waits = matches!(walk, Part::Known(_) | Part::Later);
        if let Some(placeless) = &mut self.placeless {
            placeless.met |= waits;
        }
        waits.then(|| match typed {
            true => Type::list(element.clone(), None),
            false => Type::Unknown,
        })
    }

    /// An end of a slice of a tuple or a fixed-size list, as a constant.
    fn typed_end(&mut self, part: Written<'_>, of: ConstantFor) -> Part<Option<i64>> {
        let value = self.read_part(part, false);
        let nullable = Type::Nullable(Box::new(INTEGER.clone()));
        if !self.admits(&nullable, &value.ty) {
            return Part::Rejected;
        }
        match self.constant_part(part, &nullable, &value, of) {
            Part::Known(ConstantValue::Null) => Part::Known(None),
            Part::Known(ConstantValue::Int(end)) => Part::Known(Some(end)),
            Part::Later => Part::Later,
            _ => Part::Rejected,
        }
    }

    /// The step of such a slice, as a constant other than 0.
    fn typed_step(&mut self, part: Written<'_>, of: ConstantFor) -> Part<i64> {
        let value = self.read_part(part, true);
        if !self.admits(INTEGER, &value.ty) {
            return Part::Rejected;
        }
        match self.constant_part(part, INTEGER, &value, of) {
            Part::Known(ConstantValue::Int(step)) => self.stepped(step, part.at()),
            Part::Later => Part::Later,
            _ => Part::Rejected,
        }
    }

    /// EXPR-35, condition 4: the step `part` of a slice that core computes
    /// when it runs, which need be no constant. One that is 0 rejects, and
    /// one that a generic argument decides is judged in the instance.
    pub(super) fn constant_step(&mut self, part: Written<'_>) -> Part<i64> {
        match self.read_present(part, INTEGER) {
            Ok(ConstantValue::Int(step)) => self.stepped(step, part.at()),
            Ok(value) => {
                self.defer_value_check(&value, part);
                Part::Later
            }
            Err(_) => Part::Later,
        }
    }

    /// A constant step, which is not 0.
    pub(super) fn stepped(&mut self, step: i64, at: Location) -> Part<i64> {
        if step != 0 {
            return Part::Known(step);
        }
        self.results.diagnostics.emit(error(
            Category::Type,
            codes::SLICE_STEP,
            at,
            "the step of a slice is 0, and a walk by 0 positions takes no end".to_string(),
            "EXPR-35",
        ));
        Part::Rejected
    }

    /// GEN-19f, condition 4: the option `closed`, "a compile-time constant,
    /// as the ends and the step are".
    fn constant_closed(&mut self, part: Written<'_>) -> Part<Closed> {
        let Some(value) = self.read_closed(part) else {
            return Part::Rejected;
        };
        let ty = value.ty.clone();
        match self.constant_part(part, &ty, &value, ConstantFor::Elements) {
            Part::Known(ConstantValue::Member(member)) => {
                Closed::member(&member.name).map_or(Part::Rejected, Part::Known)
            }
            Part::Later => Part::Later,
            _ => Part::Rejected,
        }
    }

    /// The option `closed`, as the type core declares for it. `None` where it
    /// is rejected.
    pub(super) fn read_closed(&mut self, part: Written<'_>) -> Option<Expr> {
        let program = self.env.program;
        let declared = self
            .selection
            .identity(program, CoreName::Slice.identity())
            .and_then(|operator| {
                match program.modules[operator.module]
                    .details
                    .get(operator.declaration)
                {
                    Some(Detail::Callable(public)) => (public.parameters.iter())
                        .find(|parameter| parameter.configuration && parameter.name == "closed"),
                    _ => None,
                }
            });
        let ty = declared.map(|parameter| &parameter.ty)?;
        let value = self.read_source(&part.retain(), Some(ty));
        let value = self.fit(value, ty, "the option `closed`");
        self.admits(ty, &value.ty).then_some(value)
    }

    /// The constant `part` comes to as a value of `ty`. What is none
    /// "rejects as such an index does": a connection, by the category of its
    /// `value`, with `connection.as_constant`, any other with `tuple.index`.
    fn constant_part(
        &mut self,
        part: Written<'_>,
        ty: &Type,
        value: &Expr,
        of: ConstantFor,
    ) -> Part<ConstantValue> {
        let read = self.read_present(part, ty);
        let reason = match read.map(|read| self.in_this_pass(&read)) {
            Ok(read) if self.defer_value_check(&read, part) => return Part::Later,
            // ERR-12, ERR-9: the read of a `T?` that holds no T fails.
            Ok(ConstantValue::Null) if !matches!(ty, Type::Nullable(_)) => {
                self.results.diagnostics.emit(error(
                    Category::Type,
                    codes::CONSTANT_FAILURE,
                    part.at(),
                    format!(
                        "evaluating this part of a slice fails: it is null, and takes a `{ty}`"
                    ),
                    "ERR-9",
                ));
                return Part::Rejected;
            }
            // A constant that a call computes is held by its name, and which
            // elements it takes is not known here.
            Ok(read @ (ConstantValue::Int(_) | ConstantValue::Null | ConstantValue::Member(_))) => {
                return Part::Known(read);
            }
            Ok(_) => {
                let reported = self.results.diagnostics.len();
                self.report_failed_computation(part, ty, part.at(), "this part of a slice");
                if self.results.diagnostics.len() != reported {
                    return Part::Rejected;
                }
                crate::constant::unknown_reason(
                    self.env.program,
                    (part.owner, part.used),
                    self.constants_at(part),
                )
            }
            Err(Fault::NotConstant) => "it is known only when the program runs",
            // Reported where the constant is declared, or by the fit.
            Err(_) => return Part::Rejected,
        };
        if of == ConstantFor::Pack {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                part.at(),
                format!(
                    "this part of a slice of a pack is a compile-time constant, as a pack's key \
                     is, and this is none: {reason}"
                ),
                "FN-19d",
            ));
        } else if self.composes(value) {
            self.results.diagnostics.emit(error(
                Category::Phase,
                codes::CONNECTION_AS_CONSTANT,
                part.at(),
                "this part of a slice is a constant, since it decides which elements are taken, \
                 and this is a connection"
                    .to_string(),
                "FN-3",
            ));
        } else {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TUPLE_INDEX,
                part.at(),
                format!(
                    "this part of a slice is a compile-time constant, since it decides which \
                     elements are taken, and this is none: {reason}"
                ),
                "EXPR-35",
            ));
        }
        Part::Rejected
    }

    /// GEN-7j, condition 5: leaves the elements of the slice `node`, its
    /// type and each use of it to the instance.
    pub(super) fn defer_slice(&self, node: Written<'_>) {
        self.env.program.defer_to_instances(
            self.env.declaration.typing_owner(),
            (node.owner, node.used),
            Entry::Pass,
            node.at(),
        );
    }

    /// FN-19d: judges `node`, a slice of a pack. False where it is none:
    /// that is reported, once for each time this is asked.
    pub(super) fn check_pack_slice(&mut self, node: Written<'_>) -> bool {
        let node = node.ungrouped();
        let Some(written) = WrittenSlice::brackets(node) else {
            return false;
        };
        let base = written.base.ungrouped();
        if base.slices() {
            if !self.check_pack_slice(base) {
                return false;
            }
        } else if self.sliced_pack(base).is_none() && self.whole_pack(base).is_none() {
            // Condition 5.
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                base.at(),
                format!(
                    "`{}` has no slice: only a pack declared by position, `xs: ...T`, has one",
                    base.text()
                ),
                "FN-19d",
            ));
            return false;
        }
        match self.constant_walk(&written, ConstantFor::Pack) {
            Part::Known(_) => true,
            // GEN-7j, condition 5.
            Part::Later => {
                self.defer_slice(node);
                true
            }
            Part::Rejected => false,
        }
    }

    /// Reports `node`, a slice of a pack, where a value stands. False where
    /// it slices no pack.
    pub(super) fn reject_pack_slice(&mut self, node: Written<'_>) -> bool {
        if !self.slices_a_pack(node) {
            return false;
        }
        if self.check_pack_slice(node) {
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                node.at(),
                format!(
                    "`{}` is a pack and cannot be read as an ordinary value: bind it with `let`, \
                     or give it to a call, `f(...{0})`",
                    node.ungrouped().text()
                ),
                "FN-19",
            ));
        }
        true
    }
}
