//! A slice, `x[a:b:c]` (EXPR-35), and core's `slice` called by its name
//! (GEN-19f). Part of the typing pass ([`super`]).
//!
//! A slice is the call `slice(x, a, b, c)`, what is left out in the
//! brackets left out in the call. So a slice of a `str`, a `bytes` or a
//! list is the call of core's candidate, and one of a program's own type
//! the call of the program's.
//!
//! A tuple's positions have types of their own, so its slice is the tuple
//! of the positions taken, and calls nothing when it runs. Nor does the slice
//! of a fixed-size list where its place expects one: it is the loop form that
//! reads the positions taken.
//! [`super::pack_slices`] reads a slice of a pack, which is no value.

use crate::values::call_terms::GivenTerms;
use crate::values::candidates::GivenOperands;
use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Location};

use super::constants::INTEGER;
use super::fit::{not_null, open};
use super::forms::{atomic_payload, indexed_payload, is_row, owns_slice};
use super::members::Projection;
use super::pack_lengths::{exact_tuple_length, tuple_element};
use super::slice_constants::{ConstantFor, Part};
use super::slice_walks::Taken;
use super::written::WrittenSlice;
use super::{SourceUse, Typer, Written};
use crate::body::TokenSite;
use crate::body::terms::CoreName;
use crate::declared::WEIGHT;
use crate::hir::{
    AnonymousFunction, AnonymousSpecialization, Argument, BinaryOperator, Body, Callee, Expr,
    ExprKind, FIELD_LOOP_LOCAL_PREFIX, Form, Local, LocalId, Stmt, Value, ValueCategory,
};
use crate::program::LocalKind;
use crate::program_tables::{Given, Key};
use crate::types::{CallArguments, Constant, ConstantValue, FunctionParameter, FunctionType, Type};
use crate::{codes, error, local_error};

impl<'a> Typer<'a> {
    /// `x[a:b:c]` (EXPR-35).
    pub(super) fn slice(&mut self, node: &SourceUse, expected: Option<&Type>) -> (ExprKind, Type) {
        let unread = (ExprKind::Unread, Type::Unknown);
        let Some(written) = WrittenSlice::brackets(node.view()) else {
            return unread;
        };
        if self.reject_pack_slice(node.view()) {
            return unread;
        }
        let base = self.projection_base(written.base);
        if self.awaits_instance(&base.ty) {
            // GEN-7j, condition 5: the instance says what is sliced.
            if self.results.reports().is_some()
                && let Some(operator) = self
                    .selection
                    .identity(self.env.program, CoreName::Slice.identity())
            {
                let at = node.at();
                self.report_site(operator, at, at, crate::selections::Form::Named, expected);
                self.report_per_instance(at);
            }
            self.read_parts(&written);
            self.defer_slice(written.node);
            return (ExprKind::Unread, expected.cloned().unwrap_or(Type::Unknown));
        }
        let core_row = owns_slice(&base.ty);
        if open(&base.ty) && !core_row {
            self.read_parts(&written);
            return unread;
        }
        if !core_row {
            // GEN-19f, condition 3: a program's own type.
            if !self.slices_stand(&base, node.at()) {
                return unread;
            }
            let Some(given) = self.slice_operands(&written, base) else {
                return unread;
            };
            return self.call_of_slice(node.at(), given, Type::Unknown, expected);
        }
        let base = self.index_receiver(base);
        if !self.slice_receiver(&base, written.node) {
            self.read_parts(&written);
            return unread;
        }
        if matches!(atomic_payload(&base.ty), Type::Tuple(_)) {
            return self.tuple_slice(base, &written);
        }
        if let Some(taken) = self.composed_slice(&base, &written, Vec::new(), expected) {
            return taken;
        }
        if let Some(taken) = self.fixed_slice(&base, &written, expected) {
            return taken;
        }
        let ty = row_slice(&base.ty);
        let sized = matches!(atomic_payload(&base.ty), Type::List { size: Some(_), .. });
        let stands = self.slices_stand(&base, node.at());
        let Some(mut given) = self.row_operands(&written, base) else {
            return unread;
        };
        if sized && given.iter().any(|part| part.value.ty == Type::Unknown) {
            // Which elements it takes, and so whether it is fixed, is not known.
            return unread;
        }
        if !stands
            || !self.check_connection_read(&given[0].value, Projection::Slice)
            || self.rejected_part(&given)
        {
            return (ExprKind::Unread, ty);
        }
        // GEN-21h: the row's value is what is sliced, and the table above
        // says its type, which binds the call as a written place does.
        let place = matches!(given[0].value.ty, Type::Atomic(_)).then(|| ty.clone());
        let receiver = &mut given[0].value;
        let unread = Expr::unsettled(ExprKind::Unread, Type::Unknown, receiver.at);
        *receiver = self.slice_payload(std::mem::replace(receiver, unread));
        self.call_of_slice(node.at(), given, ty, place.as_ref())
    }

    /// GEN-19f: core's `slice` called by its name, of a type whose slices
    /// are core's. `None` leaves the call to the operator's candidates
    /// (GEN-5): a value of another type, and a slice that core's own
    /// candidate computes when it runs. `generics` is the S and the R of
    /// `slice<S, R>` that the call writes, when it writes them (GEN-8).
    pub(super) fn written_slice_read(
        &mut self,
        call: Written<'a>,
        callee: &TokenSite,
        named: (usize, &[usize]),
        expected: Option<&Type>,
        generics: Option<&CallArguments>,
    ) -> Option<(ExprKind, Type)> {
        let unread = Some((ExprKind::Unread, Type::Unknown));
        let public = self.projection_operator(CoreName::Slice, named)?;
        let written = self.slice_inputs(call, public)?;
        let spreads = call.retain().spreads().next().is_some();
        if spreads
            && !self
                .supplied(call)
                .any(|(label, _)| label.is_some_and(|label| label.text.as_ref() == "step"))
        {
            return None;
        }
        let mark = self.mark();
        let Some([sequence, result]) = self.written_types(call, callee, public, generics) else {
            return unread;
        };
        // EXPR-2: what is written before the row, `closed` among it, is
        // evaluated before it, and is read there.
        let reported = self.results.diagnostics.len();
        let early = self.read_where(&written, |part| before_row(&written, part));
        let clean = self.results.diagnostics.len() == reported;
        let base = match &sequence {
            Some(sequence) => self.read_source(&written.base.retain(), Some(sequence)),
            None => self.projection_base(written.base),
        };
        // GEN-8: what is sliced is the S written for it.
        let sliced = sequence.as_ref().unwrap_or(&base.ty);
        if self.awaits_instance(sliced) {
            // GEN-7e: there the type can be one whose slices are core's.
            self.defer_slice(call);
        }
        let sliced = indexed_payload(sliced);
        if !owns_slice(sliced) {
            self.take_back(mark, false);
            return None;
        }
        // GEN-8: a value of another type than S, a tuple for a `str` among
        // them, is fitted to S by the operator, and S has the slices.
        // ERR-7 and FN-19: captures and spreads need ordinary candidate
        // selection. Their explicitly named step can already be checked.
        let children = !spreads
            && !self.names_captured_call(call)
            && matches!(
                atomic_payload(sliced),
                Type::Tuple(_) | Type::List { size: Some(_), .. }
            );
        if children && !clean {
            // EXPR-3: a later reading of such a part comes after what the row
            // assigns, so the reports of this one stand.
            self.read_where(&written, |part| !before_row(&written, part));
            return unread;
        }
        let base = match sequence.filter(|_| children) {
            Some(sequence) => {
                // GEN-19e: an S that is a row is the type of what the wrappers
                // hold. One written with them takes the value whole.
                let held = is_row(&sequence) && is_row(indexed_payload(&base.ty));
                let base = if held {
                    self.index_receiver(base)
                } else {
                    base
                };
                let reported = self.results.diagnostics.len();
                let base = self.fit(base, &sequence, "the value of this slice");
                if self.results.diagnostics.len() != reported {
                    return unread;
                }
                base
            }
            None => base,
        };
        let base = self.index_receiver(base);
        if !self.slice_receiver(&base, call) {
            self.read_where(&written, |part| !before_row(&written, part));
            return unread;
        }
        // GEN-21h: the children of a connection of either are put together,
        // by the call as by the brackets.
        let taken = if !children {
            None
        } else if matches!(atomic_payload(&base.ty), Type::Tuple(_)) {
            Some(self.tuple_slice(base.clone(), &written))
        } else {
            let place = result.as_ref().or(expected);
            self.composed_slice(&base, &written, early, place)
                .or_else(|| self.fixed_slice(&base, &written, place))
        };
        if let Some((kind, ty)) = taken {
            // GEN-8: R is the type of the slice.
            return Some(match result {
                Some(result) if ty == Type::Unknown => (kind, result),
                Some(result) if !self.is_written(&result, &ty) => {
                    self.written_mismatch(&result, &ty, call.at());
                    (ExprKind::Unread, Type::Unknown)
                }
                _ => (kind, ty),
            });
        }
        let ty = row_slice(&base.ty);
        if !self.check_connection_read(&base, Projection::Slice) {
            self.read_where(&written, |part| !before_row(&written, part));
            return unread;
        }
        self.take_back(mark, false);
        match written.step.map(|step| self.constant_step(step)) {
            Some(Part::Rejected) => Some((ExprKind::Unread, ty)),
            _ => None,
        }
    }

    /// The operands of a slice of a program's own type, each read as an
    /// operand of the call it is (GEN-19f, condition 3). `None` where one of
    /// them is rejected.
    fn slice_operands(&mut self, written: &WrittenSlice<'_>, base: Expr) -> Option<Vec<Given>> {
        let mut given = vec![Given::read(0, written.base.retain(), base)];
        for (key, part) in keys(written) {
            let mut operand = self.operand(0, part.retain());
            operand.key = key;
            if written.is_step(part) && !self.steps(&operand.value, written.node) {
                return None;
            }
            given.push(operand);
        }
        (!self.rejected_part(&given)).then_some(given)
    }

    /// ERR-9: whether an end, the step or the option of the slice that gives
    /// `given` has no type because it is rejected itself, as a name that
    /// nothing binds is. It then says nothing of the candidates (GEN-5). One
    /// whose type an instance or a later argument settles is not rejected.
    fn rejected_part(&self, given: &[Given]) -> bool {
        // What is sliced is judged before its parts are.
        given.iter().skip(1).any(|part| {
            let source = part.source().ungrouped();
            part.value.ty == Type::Unknown
                && (self.reported_within(&source)
                    || source.is_name() && self.binding(&source).is_none())
        })
    }

    /// EXPR-35, conditions 1 and 4: the operands of core's `slice`, the ends
    /// each an `i64` or an `i64?` and the step an `i64`. An end written
    /// `null` "is as one left out". `None` where one of them is rejected.
    fn row_operands(&mut self, written: &WrittenSlice<'_>, base: Expr) -> Option<Vec<Given>> {
        let written = &without_nulls(written);
        let parts = self.read_where(written, |_| true);
        self.operands_read(written, base, parts)
    }

    /// The operands of [`Typer::row_operands`], of `parts` that have been read.
    fn operands_read(
        &mut self,
        written: &WrittenSlice<'_>,
        base: Expr,
        mut parts: Vec<PartRead<'_>>,
    ) -> Option<Vec<Given>> {
        let written = &without_nulls(written);
        let nullable = Type::Nullable(Box::new(INTEGER.clone()));
        let mut given = vec![Given::read(0, written.base.retain(), base)];
        let mut fits = true;
        for (key, part) in keys(written) {
            let read = parts
                .iter()
                .position(|read| read.part.site() == part.site());
            let Some(value) = read.and_then(|read| parts.swap_remove(read).value) else {
                fits = false;
                continue;
            };
            if matches!(key, Key::Configuration(_)) {
                let mut option = Given::read(0, part.retain(), value);
                option.key = key;
                given.push(option);
                continue;
            }
            let step = written.is_step(part);
            fits &= self.admits(if step { INTEGER } else { &nullable }, &value.ty);
            if step && fits {
                fits = self.steps(&value, written.node);
            }
            let mut operand = Given::read(0, part.retain(), value);
            operand.key = key;
            given.push(operand);
        }
        if !fits {
            return None;
        }
        if let Some(step) = written.step
            && matches!(self.constant_step(step), Part::Rejected)
        {
            return None;
        }
        Some(given)
    }

    /// GEN-21h, condition 4: a connected step is an `i64`. One of `i64?` is
    /// reported, as a null has no step to be (ERR-12).
    fn steps(&mut self, step: &Expr, node: Written<'_>) -> bool {
        let from = match &step.kind {
            ExprKind::NullRead { value, .. } => value.as_ref(),
            _ => step,
        };
        if !matches!(from.ty.omission_removed(), Type::Nullable(_)) {
            return true;
        }
        self.defer_category(from, node);
        if !self.composes(from) {
            return true;
        }
        self.reject_null_step(step.at, &from.ty);
        false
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

    /// Reads the parts of a slice whose base says nothing of it, so that
    /// what is wrong in them is reported.
    fn read_parts(&mut self, written: &WrittenSlice<'_>) {
        self.read_where(written, |_| true);
    }

    /// Reads the parts of `written` that `chosen` takes, in the order they are
    /// written (EXPR-2).
    fn read_where<'w>(
        &mut self,
        written: &WrittenSlice<'w>,
        chosen: impl Fn(Written<'w>) -> bool,
    ) -> Vec<PartRead<'w>> {
        let mut parts = Vec::new();
        for (key, part) in keys(written) {
            if !chosen(part) {
                continue;
            }
            let value = match key {
                Key::Configuration(_) => self.read_closed(part),
                _ => Some(self.read_part(part, written.is_step(part))),
            };
            // A block's own locals, and a `var` as it is here, say what it is.
            let category = (value.as_ref()).map_or(ValueCategory::Value, |it| self.category(it));
            parts.push(PartRead {
                part,
                value,
                category,
            });
        }
        parts
    }

    /// EXPR-35: the slice of the tuple `base`, the tuple "of the types at
    /// the positions taken, in the order of the walk".
    fn tuple_slice(&mut self, base: Expr, written: &WrittenSlice<'_>) -> (ExprKind, Type) {
        let unread = (ExprKind::Unread, Type::Unknown);
        let walk = self.constant_walk(written, ConstantFor::Elements);
        let Type::Tuple(elements) = atomic_payload(&base.ty).clone() else {
            return unread;
        };
        let length = exact_tuple_length(self.env.program, &elements);
        let (walk, length) = match (walk, length.and_then(|length| i64::try_from(length).ok())) {
            (Part::Rejected, _) => return unread,
            (Part::Known(walk), Some(length)) => (walk, length),
            // GEN-7j, condition 5: a generic argument says which elements
            // there are, or which are taken.
            _ => {
                self.defer_slice(written.node);
                return unread;
            }
        };
        let positions = walk.taken(length);
        // GEN-10: the type names each element, and a type has a bound. A pack
        // has any number of them, so they are counted before one is made.
        let mut taken = Vec::new();
        if positions.count < WEIGHT as i64 {
            let mut weight = 1_usize;
            for position in positions.positions() {
                let Some(ty) = tuple_element(self.env.program, &elements, position) else {
                    self.defer_slice(written.node);
                    return unread;
                };
                weight = weight.saturating_add(crate::declared::weight(&ty));
                if weight > WEIGHT {
                    break;
                }
                taken.push((position, ty));
            }
        }
        if taken.len() as i64 != positions.count {
            self.results.diagnostics.emit(local_error(
                Category::Type,
                codes::local::SLICE_UNSUPPORTED,
                written.node.at(),
                format!(
                    "the type of this slice names {} elements, and is past the {WEIGHT} types \
                     that this compiler lets one type name",
                    positions.count
                ),
                "GEN-10",
            ));
            return unread;
        }
        let ty = Type::Tuple(taken.iter().map(|(_, ty)| ty.clone()).collect());
        let at = written.node.at();
        if taken.is_empty()
            && self.in_composition()
            && matches!(base.ty.omission_removed(), Type::Atomic(_))
        {
            match self.category(&base) {
                // GEN-21h: an atomic is waited for whole, and no child of it
                // is wired that would wait.
                ValueCategory::Connection => return (nothing_of(base, at), ty),
                ValueCategory::Unsettled if !self.env.generic_locations().is_empty() => {
                    self.defer_slice(written.node);
                    return (ExprKind::Unread, ty);
                }
                _ => {}
            }
        }
        let kind = self.of_row(base, at, &ty, |_, row| {
            ExprKind::Tuple(
                (taken.into_iter())
                    .map(|(position, ty)| element_at(row, integer(position, at), ty))
                    .collect(),
            )
        });
        (kind, ty)
    }

    /// EXPR-35: the slice of a `list<T, N>` where its place expects a
    /// `list<T, M>` and its constant ends take M elements. `None` where it
    /// is a `list<T>`, as the slice of any other list is.
    fn fixed_slice(
        &mut self,
        base: &Expr,
        written: &WrittenSlice<'_>,
        expected: Option<&Type>,
    ) -> Option<(ExprKind, Type)> {
        let Type::List {
            element,
            size: Some(size),
        } = atomic_payload(&base.ty)
        else {
            return None;
        };
        if self.composes(base) {
            // GEN-21h: the call that is lifted gives a `list<T>`.
            return None;
        }
        let wanted = match not_null(expected) {
            Some(Type::List {
                size: Some(wanted), ..
            }) => wanted,
            _ => {
                // What it slices has been read, and says what is assigned
                // after it (CTRL-11), as an unread form does not.
                let waits = self.waits_for_its_place(written, element);
                let statements = Vec::new();
                let value = Some(Box::new(base.clone()));
                return waits.map(|ty| {
                    (
                        ExprKind::Block {
                            statements,
                            value,
                            returns: false,
                        },
                        ty,
                    )
                });
            }
        };
        // What is no constant is no fault here, so nothing is reported.
        let mark = self.mark();
        let walk = self.constant_walk(written, ConstantFor::Elements);
        let decided = matches!(walk, Part::Known(_) | Part::Later);
        let length = match size.value {
            ConstantValue::Int(length) if length >= 0 => Some(length),
            _ => None,
        };
        let generic = |value: &ConstantValue| self.left_to_instances(value);
        if decided
            && (matches!(walk, Part::Later) || generic(&size.value) || generic(&wanted.value))
        {
            self.defer_slice(written.node);
            return Some((
                ExprKind::Unread,
                Type::list(element.as_ref().clone(), Some(wanted.clone())),
            ));
        }
        let (Part::Known(walk), Some(length)) = (walk, length) else {
            self.take_back(mark, false);
            return None;
        };
        let taken = walk.taken(length);
        if wanted.value.same(&ConstantValue::Int(taken.count)) != Some(true) {
            self.take_back(mark, false);
            return None;
        }
        let size = Constant {
            text: taken.count.to_string(),
            value: ConstantValue::Int(taken.count),
        };
        let ty = Type::list(element.as_ref().clone(), Some(size));
        let at = written.node.at();
        let kind = self.of_row(base.clone(), at, &ty, |typer, row| {
            typer.elements(row, taken, element.as_ref(), written)
        });
        Some((kind, ty))
    }

    /// The elements `taken` of the list `row`, as the loop form that makes
    /// them, `[for i in range(..): row[..]]` (EXPR-17): an extent is a number,
    /// so a short program can take any count, and this is the same for each.
    fn elements(
        &mut self,
        row: &Expr,
        taken: Taken,
        element: &Type,
        written: &WrittenSlice<'_>,
    ) -> ExprKind {
        let at = written.node.at();
        let index = self.position_local(at);
        let entry = made(ExprKind::Local(index), INTEGER.clone(), at);
        // Every position is in the row, so neither the end of the range nor
        // the arithmetic overflows.
        let (lower, upper, position) = match written.step {
            Some(step) if taken.step != 1 => {
                let by = integer(taken.step, at);
                let along = self.computed(BinaryOperator::Multiply, (entry, by), step, step.at());
                let first = integer(taken.first, at);
                let position = self.computed(BinaryOperator::Add, (first, along), step, at);
                (0, taken.count, position)
            }
            _ => (taken.first, taken.first + taken.count, entry),
        };
        let range = ExprKind::Range {
            lower: Box::new(integer(lower, at)),
            upper: Box::new(integer(upper, at)),
        };
        let range = made(range, Type::list(INTEGER.clone(), None), at);
        self.loop_of(row, index, range, Some(position), element)
    }

    /// The local that a loop form over positions binds, at `at`.
    fn position_local(&mut self, at: Location) -> LocalId {
        let index = self.flow.locals().len();
        self.flow.declare_unnamed(Local {
            name: format!("{FIELD_LOOP_LOCAL_PREFIX}{index}"),
            at,
            kind: LocalKind::Iteration,
            ty: INTEGER.clone(),
            category: ValueCategory::Value,
            holds: None,
        });
        index
    }

    /// `[for index in over: row[position]]`, the position `index` itself
    /// where none is given.
    fn loop_of(
        &self,
        row: &Expr,
        index: LocalId,
        over: Expr,
        position: Option<Expr>,
        element: &Type,
    ) -> ExprKind {
        let at = over.at;
        let position =
            position.unwrap_or_else(|| made(ExprKind::Local(index), INTEGER.clone(), at));
        self.each_position(index, over, element_at(row, position, element.clone()))
    }

    /// `[for index in over: entry]`.
    fn each_position(&self, index: LocalId, over: Expr, entry: Expr) -> ExprKind {
        ExprKind::ListComprehension {
            composition: self.modes.graph(),
            names: vec![index],
            sequence: Box::new(over),
            entry: Box::new(entry),
            ordinary_size: None,
            collection_size: None,
        }
    }

    /// The `i64` that `operator` gives of two, the call a symbol is (OPS-1).
    /// `step` is the written step they come from, an `i64` too.
    fn computed(
        &mut self,
        operator: BinaryOperator,
        (left, right): (Expr, Expr),
        step: Written<'_>,
        at: Location,
    ) -> Expr {
        let identity = self.symbol_operator(operator.identity(), at);
        let operands = (
            Given::read(0, step.retain(), left),
            Given::read(1, step.retain(), right),
        );
        let written = (Vec::new(), false, false);
        let (kind, ty) = self.symbol((operator, at), identity, operands, written, Some(INTEGER));
        made(kind, ty, at)
    }

    /// What `shape` makes of the elements of `base`, a tuple or a list, as a
    /// value of `ty`. `x` is evaluated once (EXPR-35, condition 1): one that
    /// is more than a name is held first. In composition each child is
    /// selected through a `T?` as an index selects it (GEN-21h, condition 3),
    /// so the connection is held, and not what a read of it gives.
    fn of_row(
        &mut self,
        base: Expr,
        at: Location,
        ty: &Type,
        shape: impl FnOnce(&mut Self, &Expr) -> ExprKind,
    ) -> ExprKind {
        if self.is_plain(&base) {
            return shape(self, &base);
        }
        let mut statements = Vec::new();
        let row = self.held_row(base, &mut statements);
        let kind = shape(self, &row);
        ExprKind::Block {
            statements,
            value: Some(Box::new(made(kind, ty.clone(), at))),
            returns: false,
        }
    }

    /// `base` under a name that `statements` binds.
    fn held_row(&mut self, base: Expr, statements: &mut Vec<Stmt>) -> Expr {
        let category = if self.modes.graph() {
            self.category(&base)
        } else {
            ValueCategory::Value
        };
        if self.in_composition()
            && category == ValueCategory::Connection
            && let ExprKind::NullRead { value, raise, code } = base.kind
        {
            let value = self.held_row(*value, statements);
            let kind = ExprKind::NullRead {
                value: Box::new(value),
                raise,
                code,
            };
            return Expr { kind, ..base };
        }
        self.flow.hold(base, category, statements)
    }

    /// Whether reading `value` again gives the same value and does nothing
    /// else: a constant, or a local that is no input of a node. A hook
    /// would take an element of an input for that child's endpoint (TIME-1).
    fn is_plain(&self, value: &Expr) -> bool {
        match value.kind {
            ExprKind::Constant { .. } | ExprKind::GenericValue { .. } => true,
            ExprKind::Local(local) => {
                self.modes.hook().is_none() && !self.node_condition()
                    || !self.is_temporal_input(local)
            }
            _ => false,
        }
    }

    /// True where only an instance says what a value of `ty` is.
    fn awaits_instance(&self, ty: &Type) -> bool {
        match ty {
            Type::Nullable(inner) | Type::Atomic(inner) | Type::Result { value: inner, .. } => {
                self.awaits_instance(inner)
            }
            Type::Parameter { .. } | Type::PackMember { .. } => true,
            Type::Unknown | Type::Hole => !self.env.generic_locations().is_empty(),
            _ => false,
        }
    }

    /// Whether this compiler can call core's `slice` of `base` at `at`. It
    /// is reported where core declares none, which an older core that a
    /// program holds itself may not.
    fn slices_stand(&mut self, base: &Expr, at: Location) -> bool {
        let program = self.env.program;
        let stands = self
            .selection
            .identity(program, CoreName::Slice.identity())
            .is_some();
        if !stands {
            self.results.diagnostics.emit(local_error(
                Category::Type,
                codes::local::SLICE_UNSUPPORTED,
                at,
                format!(
                    "a slice of a `{}` calls core's `slice`, which the core of this program does \
                     not declare",
                    base.ty
                ),
                "GEN-19",
            ));
        }
        stands
    }

    /// GEN-21h, condition 3: even an empty structural slice cannot
    /// select through a result. Only the lifted call also rejects a T?.
    /// Neither form can read a tuple that an atomic holds as a T?.
    fn slice_receiver(&mut self, base: &Expr, node: Written<'_>) -> bool {
        if matches!(
            base.kind,
            ExprKind::NullRead { .. } | ExprKind::Raised { .. }
        ) {
            self.defer_category(base, node);
        }
        // TYPE-9: an atomic of a nullable tuple publishes the null itself,
        // so no child can be selected, and core's `slice` takes no tuple.
        if let Type::Atomic(payload) = base.ty.omission_removed()
            && matches!(&**payload, Type::Nullable(_))
            && let row @ Type::Tuple(_) = super::places::owner_shape(payload)
        {
            if self.composes(base) {
                self.reject_connection_read(base.at, &base.ty, row, Projection::Slice);
                return false;
            }
            self.defer_category(base, node);
        }
        self.check_connection_read(base, Projection::Children)
    }

    /// GEN-7e, GEN-7g: the type may already be known while the operator giving
    /// this row or part can still select a value or a temporal candidate. The
    /// instance reads the brackets again (GEN-21h, condition 4).
    fn defer_category(&self, value: &Expr, node: Written<'_>) {
        if self.in_composition()
            && self.category(value) == ValueCategory::Unsettled
            && !self.env.generic_locations().is_empty()
        {
            self.defer_slice(node);
        }
    }

    /// GEN-21h, the first two rows: the slice of a connection of a
    /// `list<T, N>` whose ends, step and `closed` are known when the graph is
    /// built. It is the children taken, put together. `None` where it is
    /// another slice. `parts` are those written before what is sliced, which
    /// have been read.
    fn composed_slice<'w>(
        &mut self,
        base: &Expr,
        written: &WrittenSlice<'w>,
        mut parts: Vec<PartRead<'w>>,
        expected: Option<&Type>,
    ) -> Option<(ExprKind, Type)> {
        let Type::List {
            element,
            size: Some(size),
        } = atomic_payload(&base.ty)
        else {
            return None;
        };
        if matches!(base.ty.omission_removed(), Type::Atomic(_)) || !self.in_composition() {
            return None;
        }
        let at = written.node.at();
        let mark = self.mark();
        let row = self.category(base);
        let early = |part: Written<'_>| parts.iter().any(|read| read.part.site() == part.site());
        let rest = self.read_where(written, |part| !early(part));
        parts.extend(rest);
        let any = |category| parts.iter().any(|read| read.category == category);
        if (row == ValueCategory::Unsettled || any(ValueCategory::Unsettled))
            && !self.env.generic_locations().is_empty()
        {
            // GEN-7e: the instance says which slice it is.
            self.defer_slice(written.node);
            let ty = expected.cloned().unwrap_or(Type::Unknown);
            return Some((ExprKind::Unread, ty));
        }
        if row != ValueCategory::Connection || any(ValueCategory::Connection) {
            // EXPR-14: a connected `closed` is reported by the call, too.
            self.take_back(mark, false);
            return None;
        }
        // A constant changes nothing, so a second reading of one adds nothing.
        let mark = self.mark();
        let walk = self.constant_walk(written, ConstantFor::Elements);
        let later = self.left_to_instances(&size.value);
        if matches!(walk, Part::Later) || later && matches!(walk, Part::Known(_)) {
            self.defer_slice(written.node);
            let ty = expected.cloned().unwrap_or(Type::Unknown);
            return Some((ExprKind::Unread, ty));
        }
        let length = match size.value {
            ConstantValue::Int(length) => length,
            // Nothing is made of it here: the instance has the size.
            _ if later => 0,
            _ => return None,
        };
        if let Part::Known(walk) = walk {
            let taken = walk.taken(length);
            let size = Constant {
                text: taken.count.to_string(),
                value: ConstantValue::Int(taken.count),
            };
            let ty = Type::list(element.as_ref().clone(), Some(size));
            let kind = self.of_row(base.clone(), at, &ty, |typer, row| {
                typer.elements(row, taken, element.as_ref(), written)
            });
            return Some((kind, ty));
        }
        // What is no constant is no fault here, so nothing of it stands.
        self.take_back(mark, false);
        let made = self.built_slice(base, written, parts, (element, length));
        if later && !matches!(made, Some((_, Type::Unknown))) {
            // GEN-7: the parts have been read and judged, and the instance has
            // the size.
            self.defer_slice(written.node);
            return Some((ExprKind::Unread, Type::list(element.as_ref().clone(), None)));
        }
        made
    }

    /// GEN-21h, the second row: the children of `base`, a list of `length`
    /// of `element`, at the positions that core's `slice` takes of all of them
    /// by `parts`. It fails for a step of 0 (condition 6) as the graph is
    /// built.
    fn built_slice(
        &mut self,
        base: &Expr,
        written: &WrittenSlice<'_>,
        mut parts: Vec<PartRead<'_>>,
        (element, length): (&Type, i64),
    ) -> Option<(ExprKind, Type)> {
        let at = written.node.at();
        let ty = Type::list(element.clone(), None);
        let every = Type::list(INTEGER.clone(), None);
        // `[for i in 0..<length: i]`: a type can name any length, so none of
        // the positions is written out here.
        let index = self.position_local(at);
        let position = made(ExprKind::Local(index), INTEGER.clone(), at);
        let range = ExprKind::Range {
            lower: Box::new(integer(0, at)),
            upper: Box::new(integer(length, at)),
        };
        let positions = self.each_position(index, made(range, every.clone(), at), position);
        let positions = made(positions, every.clone(), at);
        let stands = self.slices_stand(base, at);
        // EXPR-2: the row and each part are evaluated once, in the order they
        // are written, so what is written before the row is held before it.
        let mut statements = Vec::new();
        for read in &mut parts {
            if let Some(value) = &mut read.value
                && before_row(written, read.part)
                && !self.is_literal(value)
            {
                *value = (self.flow).hold(value.clone(), read.category, &mut statements);
            }
        }
        let Some(given) = self.operands_read(written, positions, parts) else {
            return Some((ExprKind::Unread, Type::Unknown));
        };
        if !stands || self.rejected_part(&given) {
            return Some((ExprKind::Unread, ty));
        }
        // A part can assign a `var`, and the row is what it was before that.
        let row = match base.kind {
            ExprKind::Local(local) if self.flow.locals()[local].kind != LocalKind::Var => {
                base.clone()
            }
            _ => self.held_row(base.clone(), &mut statements),
        };
        let (kind, _) = self.call_of_slice(at, given, every.clone(), None);
        let taken = made(kind, every, at);
        let index = self.position_local(at);
        let kind = self.loop_of(&row, index, taken, None, element);
        if statements.is_empty() {
            return Some((kind, ty));
        }
        let value = Some(Box::new(made(kind, ty.clone(), at)));
        Some((
            ExprKind::Block {
                statements,
                value,
                returns: false,
            },
            ty,
        ))
    }

    /// Whether `value` is written out, and so is the same wherever it stands.
    fn is_literal(&self, value: &Expr) -> bool {
        matches!(
            value.kind,
            ExprKind::Literal(_) | ExprKind::Constant { .. } | ExprKind::GenericValue { .. }
        )
    }
}

/// An expression of the slice at `at`, which the pass makes.
fn made(kind: ExprKind, ty: Type, at: Location) -> Expr {
    Expr::unsettled(kind, ty, at)
}

/// `value`, written out. It is an ordinary value wherever it stands: an
/// instance that looks for the parts still to settle, by their place (GEN-7),
/// must not take the slice at the same place for one.
fn integer(value: i64, at: Location) -> Expr {
    Expr {
        category: ValueCategory::Value,
        ..made(ExprKind::Literal(Value::Int(value)), INTEGER.clone(), at)
    }
}

/// `(const fn(row) => ())(base)`: the empty tuple, given when `base` is. It is
/// lifted as any call of a value function with a connection is (FN-6).
fn nothing_of(base: Expr, at: Location) -> ExprKind {
    let row = atomic_payload(&base.ty).clone();
    let nothing = Type::Tuple(Vec::new());
    let function = AnonymousFunction {
        at,
        template: FunctionType {
            value: true,
            parameters: vec![FunctionParameter::Fixed {
                name: None,
                ty: row.clone(),
            }],
            named_pack: None,
            result: Some(nothing.clone()),
            result_admits_none: false,
            reference: false,
        },
        body: Body {
            locals: vec![Local {
                name: "row".to_owned(),
                at,
                kind: LocalKind::Parameter,
                ty: row,
                category: ValueCategory::Value,
                holds: None,
            }],
            statements: vec![Stmt::Return {
                at,
                value: Some(made(ExprKind::Tuple(Vec::new()), nothing, at)),
            }],
        },
        captures: Vec::new(),
        pack_captures: Vec::new(),
        specialization: AnonymousSpecialization::default(),
        given: false,
    };
    ExprKind::Call {
        callee: Callee::Anonymous(Box::new(function)),
        arguments: vec![Argument {
            parameter: Some(0),
            pack: None,
            value: base,
        }],
        form: Form::Named,
        text: None,
        braced: Vec::new(),
        lifted: false,
    }
}

/// `row[index]`, of type `ty`.
fn element_at(row: &Expr, index: Expr, ty: Type) -> Expr {
    let at = index.at;
    let kind = ExprKind::Index {
        base: Box::new(row.clone()),
        index: Box::new(index),
    };
    made(kind, ty, at)
}

/// A written part of a slice, as it is where it is written.
struct PartRead<'w> {
    part: Written<'w>,
    /// `None` where it is the option `closed`, and is rejected.
    value: Option<Expr>,
    category: ValueCategory,
}

/// `written`, with an end written `null` left out (EXPR-35, condition 1).
fn without_nulls<'w>(written: &WrittenSlice<'w>) -> WrittenSlice<'w> {
    WrittenSlice {
        begin: written.begin.filter(|end| !end.null()),
        end: written.end.filter(|end| !end.null()),
        ..*written
    }
}

/// How the call names each written end, the step and the option `closed`, in
/// the order they are written and evaluated (EXPR-2): an end and the step by
/// position while none before it is left out, and by name after (GEN-19f).
fn keys<'w>(written: &WrittenSlice<'w>) -> Vec<(Key, Written<'w>)> {
    let mut positional = true;
    let mut keys = Vec::new();
    for (index, (name, part)) in [
        ("begin", written.begin),
        ("end", written.end),
        ("step", written.step),
    ]
    .into_iter()
    .enumerate()
    {
        let Some(part) = part else {
            positional = false;
            continue;
        };
        let key = if positional {
            Key::Position(index + 1)
        } else {
            Key::Name(name.to_owned())
        };
        keys.push((key, part));
    }
    if let Some(closed) = written.closed {
        keys.push((Key::Configuration("closed".to_owned()), closed));
    }
    keys.sort_by_key(|(_, part)| part.at().span.start);
    keys
}

/// Whether `part` is written, and so evaluated, before what is sliced. A call
/// by name can write either first (EXPR-2).
fn before_row(written: &WrittenSlice<'_>, part: Written<'_>) -> bool {
    part.at().span.start < written.base.at().span.start
}

/// EXPR-35's table: the type of the slice of a `ty` that is no tuple.
fn row_slice(ty: &Type) -> Type {
    match super::places::owner_shape(ty) {
        Type::List { element, .. } => Type::list(element.as_ref().clone(), None),
        // TYPE-11: a window's value is read as its list.
        Type::RollingWindow { value, .. } => Type::list(value.as_ref().clone(), None),
        other => other.clone(),
    }
}
