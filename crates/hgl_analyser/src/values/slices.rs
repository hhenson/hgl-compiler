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
use crate::values::operands::SourceOperands;
use hgl_diagnostics::{Category, Location};

use super::constants::INTEGER;
use super::fit::{not_null, open};
use super::forms::{atomic_payload, indexed_payload, is_row};
use super::pack_lengths::{exact_tuple_length, tuple_element};
use super::slice_constants::{ConstantFor, Part};
use super::slice_walks::Taken;
use super::written::WrittenSlice;
use super::{SourceUse, Typer, Written};
use crate::body::TokenSite;
use crate::body::terms::CoreName;
use crate::declared::WEIGHT;
use crate::hir::{
    BinaryOperator, Expr, ExprKind, FIELD_LOOP_LOCAL_PREFIX, Local, Value, ValueCategory,
};
use crate::program::LocalKind;
use crate::program_tables::{Given, Key};
use crate::types::{CallArguments, Constant, ConstantValue, Type};
use crate::{codes, local_error};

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
        if open(&base.ty) && !is_row(indexed_payload(&base.ty)) {
            self.read_parts(&written);
            return unread;
        }
        if !is_row(indexed_payload(&base.ty)) {
            // GEN-19f, condition 3: a program's own type.
            if !self.slices_stand(&base, node.at()) {
                return unread;
            }
            let given = self.slice_operands(&written, base);
            // GEN-21h, condition 4: a lifted call would put a null or a step
            // of 1 for one that has no value yet, where brackets wait.
            if self.slices_connection(written.node, given.iter().map(|part| &part.value)) {
                return unread;
            }
            return self.call_of_slice(node.at(), given, Type::Unknown, expected);
        }
        let base = self.index_receiver(base);
        if self.slices_connection(written.node, [&base]) {
            return unread;
        }
        if matches!(atomic_payload(&base.ty), Type::Tuple(_)) {
            return self.tuple_slice(base, &written);
        }
        if let Some(taken) = self.fixed_slice(&base, &written, expected) {
            return taken;
        }
        let ty = row_slice(&base.ty);
        let sized = matches!(atomic_payload(&base.ty), Type::List { size: Some(_), .. });
        let stands = self.slices_stand(&base, node.at());
        let Some(given) = self.row_operands(&written, base) else {
            return unread;
        };
        if sized && given.iter().any(|part| part.value.ty == Type::Unknown) {
            // Which elements it takes, and so whether it is fixed, is not known.
            return unread;
        }
        if !stands {
            return (ExprKind::Unread, ty);
        }
        self.call_of_slice(node.at(), given, ty, None)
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
        let mark = self.mark();
        let Some([sequence, result]) = self.written_types(call, callee, public, generics) else {
            return unread;
        };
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
        if !is_row(sliced) {
            self.take_back(mark, false);
            return None;
        }
        // GEN-8: a value of another type than S, a tuple for a `str` among
        // them, is fitted to S by the operator, and S has the slices.
        // ERR-7: a capture needs a call to place inside the boundary.
        // Check the step, then let ordinary candidate selection read it.
        let children = !self.names_captured_call(call)
            && matches!(
                atomic_payload(sliced),
                Type::Tuple(_) | Type::List { size: Some(_), .. }
            );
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
        // GEN-21h: the children of a connection of either are put together,
        // by the call as by the brackets.
        if children && self.composes(&base) {
            self.unsupported_connection(call.at());
            return unread;
        }
        let taken = if !children {
            None
        } else if matches!(atomic_payload(&base.ty), Type::Tuple(_)) {
            Some(self.tuple_slice(base.clone(), &written))
        } else {
            self.fixed_slice(&base, &written, result.as_ref().or(expected))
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
        self.take_back(mark, false);
        match written.step.map(|step| self.constant_step(step)) {
            Some(Part::Rejected) => Some((ExprKind::Unread, ty)),
            _ => None,
        }
    }

    /// The operands of a slice of a program's own type, each read as an
    /// operand of the call it is (GEN-19f, condition 3).
    fn slice_operands(&mut self, written: &WrittenSlice<'_>, base: Expr) -> Vec<Given> {
        let mut given = vec![Given::read(0, written.base.retain(), base)];
        for (key, part) in keys(written) {
            let mut operand = self.operand(0, part.retain());
            operand.key = key;
            given.push(operand);
        }
        given
    }

    /// EXPR-35, conditions 1 and 4: the operands of core's `slice`, the ends
    /// each an `i64` or an `i64?` and the step an `i64`. An end written
    /// `null` "is as one left out". `None` where one of them is rejected.
    fn row_operands(&mut self, written: &WrittenSlice<'_>, base: Expr) -> Option<Vec<Given>> {
        let written = &WrittenSlice {
            begin: written.begin.filter(|end| !end.null()),
            end: written.end.filter(|end| !end.null()),
            ..*written
        };
        let nullable = Type::Nullable(Box::new(INTEGER.clone()));
        let mut given = vec![Given::read(0, written.base.retain(), base)];
        let mut fits = true;
        for (key, part) in keys(written) {
            let step = written.is_step(part);
            let value = self.read_part(part, step);
            fits &= self.admits(if step { INTEGER } else { &nullable }, &value.ty);
            let mut operand = Given::read(0, part.retain(), value);
            operand.key = key;
            given.push(operand);
        }
        if self.slices_connection(written.node, given.iter().map(|part| &part.value)) {
            return None;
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

    /// Reads the parts of a slice whose base says nothing of it, so that
    /// what is wrong in them is reported.
    fn read_parts(&mut self, written: &WrittenSlice<'_>) {
        for (_, part) in keys(written) {
            self.read_part(part, written.is_step(part));
        }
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
                return waits.map(|ty| (ExprKind::Block { statements, value }, ty));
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
        let index = self.flow.locals().len();
        self.flow.declare_unnamed(Local {
            name: format!("{FIELD_LOOP_LOCAL_PREFIX}{index}"),
            at,
            kind: LocalKind::Iteration,
            ty: INTEGER.clone(),
            category: ValueCategory::Value,
        });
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
        ExprKind::ListComprehension {
            composition: self.modes.graph(),
            names: vec![index],
            sequence: Box::new(made(range, Type::list(INTEGER.clone(), None), at)),
            entry: Box::new(element_at(row, position, element.clone())),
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
    /// is more than a name is held first.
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
        let category = if self.modes.graph() {
            self.category(&base)
        } else {
            ValueCategory::Value
        };
        let row = self.flow.hold(base, category, &mut statements);
        let kind = shape(self, &row);
        ExprKind::Block {
            statements,
            value: Some(Box::new(made(kind, ty.clone(), at))),
        }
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
            Type::Unknown => !self.env.generic_locations().is_empty(),
            _ => false,
        }
    }

    /// Whether this compiler can call core's `slice` of `base` at `at`. It
    /// is reported where core declares none, which an older core that a
    /// program holds itself may not, and where a connection is sliced.
    fn slices_stand(&mut self, base: &Expr, at: Location) -> bool {
        if self.composes(base) {
            self.unsupported_connection(at);
            return false;
        }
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

    /// Whether one of `parts` of the slice `node`, written in brackets in a
    /// graph, is a connection, which is reported. Where only an instance says
    /// whether one is, the slice is read again there (GEN-7j, condition 5).
    fn slices_connection<'e>(
        &mut self,
        node: Written<'_>,
        parts: impl IntoIterator<Item = &'e Expr>,
    ) -> bool {
        let mut connected = false;
        let mut open = false;
        for part in parts {
            connected |= self.composes(part);
            open |= self.in_composition() && self.category(part) == ValueCategory::Unsettled;
        }
        if connected {
            self.unsupported_connection(node.at());
        } else if open && !self.env.generic_locations().is_empty() {
            self.defer_slice(node);
        }
        connected
    }

    /// GEN-21h, which this compiler does not implement yet (#2936).
    fn unsupported_connection(&mut self, at: Location) {
        self.results.diagnostics.emit(local_error(
            Category::Type,
            codes::local::SLICE_UNSUPPORTED,
            at,
            "a slice of a connection, or by one, is not supported yet: take it in a node"
                .to_string(),
            "GEN-21",
        ));
    }
}

/// An expression of the slice at `at`, which the pass makes.
fn made(kind: ExprKind, ty: Type, at: Location) -> Expr {
    Expr::unsettled(kind, ty, at)
}

/// `value`, written out.
fn integer(value: i64, at: Location) -> Expr {
    made(ExprKind::Literal(Value::Int(value)), INTEGER.clone(), at)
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

/// How the call names each written end and the step: by position while none
/// before it is left out, and by name after (GEN-19f).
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
    keys
}

/// EXPR-35's table: the type of the slice of a `ty` that is no tuple.
fn row_slice(ty: &Type) -> Type {
    match atomic_payload(ty) {
        Type::List { element, .. } => Type::list(element.as_ref().clone(), None),
        // TYPE-11: a window's value is read as its list.
        Type::RollingWindow { value, .. } => Type::list(value.as_ref().clone(), None),
        other => other.clone(),
    }
}
