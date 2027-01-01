//! The form a result takes from the place it is given to, and the read of
//! a `T?` given where a T is expected (ERR-5, ERR-12, ERR-15). Part of the
//! typing pass ([`super`]).
//!
//! ERR-15: "A function that can fail declares `result<T, error>` as its
//! result. That result takes its form from its place wherever it is
//! given". Where the place expects the result it is given itself; where
//! it expects T, a success's value, a failure's own error raised; where
//! it expects `T?`, a success's value, or null for a failure. ERR-12: "A
//! `T?` value given where a T is expected is read as its value: the place
//! tries it, and a null fails the read with the code `value.null`".
//!
//! Each is recorded as an expression of its own, [`ExprKind::Raised`],
//! [`ExprKind::OrNull`] or [`ExprKind::NullRead`], with where a failure
//! is raised ([`Raise`]), so that a target reads what the place takes and
//! decides none of it.
//!
//! In composition a connection is not read by its place (ERR-15). It is
//! taken as the table of that rule has it ([`Typer::connection_taken`]):
//! as it is, as a `T?`, or made a success, none of which can fail. Any
//! other place rejects it. One whose category only settles with the graph
//! is checked then: its place is fitted again in each instance where a
//! connection would take another form ([`Typer::waits_for_connection`]), and
//! a read left in the graph is rejected (`lifting::connection_reads`).

use hgl_diagnostics::{Category, Location};

use super::Typer;
use super::fit::{open, whole};
use crate::hir::{
    Callee, ConfigurationRead, Expr, ExprKind, Hook, NULL_READ_CODE, Raise, ValueCategory,
};
use crate::program::Role;
use crate::program_tables::InstanceResultRead;
use crate::types::{Scalar, Type};
use crate::{codes, error};

/// The type after the same result and nullable reads as `Typer::received`.
pub(super) fn received_type(ty: &Type, reads: impl Fn(&Type) -> bool) -> &Type {
    let received = match ty {
        Type::Result { value, .. } if whole(ty) && !open(value) => value,
        _ => ty,
    };
    match received {
        Type::Nullable(payload) if reads(payload) => payload,
        _ => received,
    }
}

/// The container at the base of an implicit payload read.
pub(super) fn read_source(value: &Expr) -> Option<&Expr> {
    let mut source = value;
    while let ExprKind::Raised { result: inner, .. } | ExprKind::NullRead { value: inner, .. } =
        &source.kind
    {
        source = inner;
    }
    (!std::ptr::eq(source, value)).then_some(source)
}

/// What a place that expects another type takes of a value given to it
/// (ERR-12, ERR-15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Taken {
    /// A result's T: a success's value, a failure raised.
    Value,
    /// A result's nullable success read as its value, raising the result's
    /// error or `value.null` where applicable.
    ValueRead,
    /// A result's `T?`: a success's value, or null for a failure.
    Nullable,
    /// A `T?`'s T: its value, a null failing the read.
    Read,
    /// A connection of T made the success that `ok` of it gives.
    Success,
}

impl<'a> Typer<'a> {
    /// What a place that expects `expected` takes of a value of type
    /// `ty`, where it does not take it as it is: `None` where the place
    /// takes the value itself, or where it takes no form of it.
    ///
    /// ERR-15: "Where the place expects `result<T, error>`, or
    /// `result<T, error>?` ... the result is given itself. Where it
    /// expects T, it gives a success's value, and a failure's own error
    /// is raised ... Where it expects `T?`, it gives a success's value,
    /// or null for a failure ... Where T is itself nullable, a place that
    /// expects T takes the T form: a null there is a success's value and
    /// never a failure." ERR-5: "In a value function that gives a
    /// `result<U,E>`, a `result<T,E>` of that same E raises its failure
    /// as the function's"; a result of another E given where its T is
    /// expected rejects there (`result.propagation_type`), and is taken
    /// as the T form for [`Typer::take`] to say so. A result of an E
    /// that is not `error` has no `T?` form. ERR-12: a `T?` where its T
    /// is expected is read. The owner confirmed in hhenson/hgl-compiler#345
    /// that a `result<U?, error>` given where a U is taken first takes the
    /// result's value and then reads the nullable success.
    pub(super) fn taken(&self, expected: &Type, ty: &Type) -> Option<Taken> {
        if self.admits(expected, ty) || !whole(ty) {
            return None;
        }
        match ty {
            Type::Result { value, error } => {
                let nullable_success = matches!(**value, Type::Nullable(_));
                let nullable_form = !nullable_success
                    && matches!(expected, Type::Nullable(inner) if self.admits(inner, value));
                if nullable_form {
                    // EXPR-5 lets another E raise where its T is expected.
                    // ERR-15 gives only result<T, error> the T? form.
                    (**error == Type::Error).then_some(Taken::Nullable)
                } else if self.admits(expected, value) {
                    Some(Taken::Value)
                } else if **error == Type::Error
                    && matches!(value.as_ref(), Type::Nullable(payload) if self.admits(expected, payload))
                {
                    Some(Taken::ValueRead)
                } else {
                    None
                }
            }
            Type::Nullable(payload) if self.admits(expected, payload) => Some(Taken::Read),
            _ => None,
        }
    }

    /// What a place that expects `expected` takes of `value`: of an
    /// ordinary value the form [`Typer::taken`] gives, and of a connection
    /// in composition the one [`Typer::connection_taken`] gives.
    pub(super) fn taken_of(&self, expected: &Type, value: &Expr) -> Option<Taken> {
        self.taken_as(expected, &value.ty, self.composes(value))
    }

    /// [`Typer::taken_of`] for a type alone, of a `connection` or of an
    /// ordinary value.
    pub(super) fn taken_as(&self, expected: &Type, ty: &Type, connection: bool) -> Option<Taken> {
        if connection && !self.omission_waits(ty) {
            self.connection_taken(expected, ty)
        } else {
            self.taken(expected, ty)
        }
    }

    /// GEN-7, ERR-15: whether what a place that expects `expected` takes of
    /// `value` waits for an instance. What an operation the graph requires
    /// gives is a connection in one instance and an ordinary value in
    /// another, and ERR-15 gives the two other forms here.
    pub(super) fn waits_for_connection(&self, expected: &Type, value: &Expr) -> bool {
        !self.omission_waits(&value.ty)
            && (self.connection_taken(expected, &value.ty))
                .is_some_and(|taken| self.taken(expected, &value.ty) != Some(taken))
            && self.category_waits(value)
    }

    /// What a candidate's parameter of type `expected` takes of `value`, seen
    /// as a `ty` (GEN-5d). GEN-7: where only an instance says if `value` is a
    /// connection, a success made of one counts too; the instance selects
    /// again ([`Typer::success_waits`]).
    pub(super) fn candidate_taken(
        &self,
        expected: &Type,
        ty: &Type,
        value: &Expr,
    ) -> Option<Taken> {
        self.taken_as(expected, ty, self.composes(value))
            .or_else(|| {
                self.success_waits(expected, ty, value)
                    .then_some(Taken::Success)
            })
    }

    /// GEN-7, ERR-15: whether a place that expects `expected` makes a success
    /// of `value`, a `ty`, in those instances alone that make it a connection.
    pub(super) fn success_waits(&self, expected: &Type, ty: &Type, value: &Expr) -> bool {
        !self.omission_waits(ty)
            && self.connection_taken(expected, ty) == Some(Taken::Success)
            && self.category_waits(value)
    }

    /// GEN-7: whether only an instance says if `value` is a connection.
    pub(super) fn category_waits(&self, value: &Expr) -> bool {
        self.in_composition()
            && !self.env.signature.generics.is_empty()
            && self.env.instance().is_empty()
            && self.category(value) == ValueCategory::Unsettled
    }

    /// TYPE-9, TYPE-14: whether only an instance says if the `?` of an
    /// `atomic<T>?` marks omission, which publishes no null, or is that of a
    /// T that is a scalar. The instance judges what its place takes of it
    /// (`lifting::connection_reads`).
    fn omission_waits(&self, ty: &Type) -> bool {
        matches!(super::held::omission_removed(self.env.program, ty),
            Type::Nullable(inner) if matches!(**inner, Type::Atomic(_)))
    }

    /// ERR-15's table of a connection of a T, a `T?`, a `result<T, error>`
    /// or a `result<T?, error>`, T not nullable. Either result is taken as
    /// a `T?`: "A success's value, a null included; null for a failure". A
    /// T is made a success where a `result<T, error>` is expected, and a
    /// `T?` where a `result<T?, error>` is: "A connection of T given where
    /// `result<T?, error>` is expected is not widened first and then made a
    /// success". So the payload is the type given itself, which may be a
    /// result (TYPE-13). `None` where the place takes the connection itself,
    /// or where it rejects it.
    fn connection_taken(&self, expected: &Type, ty: &Type) -> Option<Taken> {
        // TYPE-14: a `?` that marks omission is no part of what is published.
        let given = super::held::omission_removed(self.env.program, ty);
        if self.admits(expected, given) || !whole(given) {
            return None;
        }
        match (expected, given) {
            (Type::Nullable(inner), Type::Result { value, error }) if **error == Type::Error => {
                let success: &Type = match value.as_ref() {
                    Type::Nullable(payload) => payload,
                    value => value,
                };
                self.admits(inner, success).then_some(Taken::Nullable)
            }
            (Type::Result { value, error }, given)
                // Each admits the other where neither is widened: an i64 is
                // a `delta<i64?>` (TYPE-16), which is no i64.
                if **error == Type::Error
                    && self.admits(value, given)
                    && self.admits(given, value) =>
            {
                Some(Taken::Success)
            }
            _ => None,
        }
    }

    /// The part of a parameter's `pattern` that `value`, of type `actual`,
    /// says the generics of: of a `result<T, error>` its T, where `value` is
    /// a connection that the place makes a success (GEN-5d, ERR-15), or may
    /// be one in an instance (GEN-7). A result is one itself, unless the
    /// pattern holds a result in a result and it does not, or one of them
    /// has another error (TYPE-13).
    pub(super) fn success_pattern<'p>(
        &self,
        pattern: &'p Type,
        value: &Expr,
        actual: &Type,
    ) -> &'p Type {
        match pattern {
            Type::Result {
                value: success,
                error,
            } if **error == Type::Error
                && whole(actual)
                && !self.results_match(pattern, actual.omission_removed())
                && (self.composes(value) || self.category_waits(value)) =>
            {
                success
            }
            _ => pattern,
        }
    }

    /// TYPE-13: whether `actual` has each result that `pattern` writes, the
    /// success of the one around it, with the error written there.
    fn results_match(&self, pattern: &Type, actual: &Type) -> bool {
        match (pattern, actual) {
            (
                Type::Result { value, error },
                Type::Result {
                    value: given,
                    error: raised,
                },
            ) => {
                let generic = |ty: &Type| matches!(ty, Type::Parameter { .. });
                (error.any_part(&generic, &|_| false) || self.admits(error, raised))
                    && self.results_match(value, given)
            }
            (Type::Result { .. }, _) => false,
            _ => true,
        }
    }

    /// `value` in the form `taken` says its place takes ([`Typer::taken_of`]).
    /// A result raised where its error may not be is reported
    /// (`result.propagation_type`), and is taken all the same, so that
    /// nothing more is reported of it (ERR-9).
    pub(super) fn take(&mut self, value: Expr, taken: Taken) -> Expr {
        self.take_with(value, taken, None)
    }

    /// Takes a value's form either in the current scope or in the
    /// scope where a required operator's configuration was written.
    pub(super) fn take_with(
        &mut self,
        value: Expr,
        taken: Taken,
        context: Option<&ConfigurationRead>,
    ) -> Expr {
        if taken == Taken::ValueRead {
            let success = self.take_with(value, Taken::Value, context);
            return self.take_with(success, Taken::Read, context);
        }
        let ty = value.ty.clone();
        self.take_form(value, ty, taken, context)
    }

    /// Record the read of a value's ordinary form, preserving its input type.
    fn take_form(
        &mut self,
        value: Expr,
        ty: Type,
        taken: Taken,
        context: Option<&ConfigurationRead>,
    ) -> Expr {
        let at = value.at;
        let (kind, ty) = match (taken, ty) {
            (Taken::Value, Type::Result { value: success, .. }) => {
                let raise = context.map_or_else(|| self.raise_here(), |context| context.raise);
                self.raisable(&value, raise, context);
                let kind = ExprKind::Raised {
                    result: Box::new(value),
                    raise,
                };
                (kind, *success)
            }
            (Taken::Nullable, Type::Result { value: success, .. }) => {
                let kind = ExprKind::OrNull {
                    result: Box::new(value),
                    reader: false,
                };
                // TYPE-14: a nullable of a nullable is that nullable.
                let ty = match *success {
                    Type::Nullable(_) => *success,
                    _ => Type::Nullable(success),
                };
                (kind, ty)
            }
            (Taken::Read, Type::Nullable(payload)) => {
                let raise = context.map_or_else(|| self.raise_here(), |context| context.raise);
                let result = self.result_in(context);
                // An execution failure of a function with another E
                // is not returned as its failure (ERR-5, ERR-12).
                let raise = match (raise, result) {
                    (Raise::Return, Some(Type::Result { error, .. })) if **error != Type::Error => {
                        Raise::Execution
                    }
                    _ => raise,
                };
                let kind = ExprKind::NullRead {
                    value: Box::new(value),
                    raise,
                    code: NULL_READ_CODE,
                };
                (kind, *payload)
            }
            (Taken::Success, ty) => {
                let success = super::held::omission_removed(self.env.program, &ty).clone();
                let kind = ExprKind::Tagged {
                    success: true,
                    payload: Box::new(value),
                };
                let ty = Type::Result {
                    value: Box::new(success),
                    error: Box::new(Type::Error),
                };
                (kind, ty)
            }
            _ => return value,
        };
        if let Some(reports) = self.results.reports() {
            use crate::selections::Read;
            let read = match taken {
                Taken::Value => Read::ResultValue,
                Taken::Nullable => Read::ResultNullable,
                Taken::Read => Read::NullableValue,
                Taken::Success => Read::Success,
                Taken::ValueRead => unreachable!("handled above"),
            };
            reports.push(super::read_results::Event::Read(at, read));
        }
        Expr {
            kind,
            ty,
            at,
            category: ValueCategory::Unsettled,
            widened: false,
        }
    }

    /// `base`, what a member or an index is read from, as that place
    /// takes it (ERR-15: "What a member or an index is read from ...
    /// expect[s] the T too, but for `.value` and `.error` read from a
    /// result, which are the result's own (ERR-3)"; ERR-12): a result's
    /// T, the value of a `T?`. `reads` says whether a `T?`'s payload is
    /// one this place reads, a struct's for a member, a list's for an
    /// index; what is not is left as it is. TYPE-14: the `?` of a window
    /// "just means the value can be omitted": the window is never null, and
    /// is read as the window it is.
    pub(super) fn received(&mut self, base: Expr, reads: impl Fn(&Type) -> bool) -> Expr {
        let mut base = match &base.ty {
            Type::Result { value, .. } if whole(&base.ty) && !open(value) => {
                self.take(base, Taken::Value)
            }
            _ => base,
        };
        match &base.ty {
            Type::Nullable(payload)
                if matches!(**payload, Type::RollingWindow { .. }) && reads(payload) =>
            {
                base.ty = base.ty.omission_removed().clone();
                base
            }
            Type::Nullable(payload) if reads(payload) => self.take(base, Taken::Read),
            _ => base,
        }
    }

    /// ERR-12, ERR-15: a selector or enum conversion reads an ordinary
    /// payload if its type fits the receiving context.
    pub(super) fn ordinary_payload(
        &mut self,
        value: Expr,
        accepts: impl FnOnce(&Self, &Type) -> bool,
    ) -> Expr {
        if self.composes(&value) {
            return value;
        }
        let payload = received_type(&value.ty, |_| true);
        if accepts(self, payload)
            && let Some(taken) = self.taken(payload, &value.ty)
        {
            self.take(value, taken)
        } else {
            value
        }
    }

    /// A result compared with `null` (ERR-15: "Compared with `null`, where
    /// T is not nullable, it expects the `T?`: `checked(value) == null`
    /// tests for a failure. Where T is nullable that place expects T, and
    /// takes the T form: the comparison is of a success's value, and a
    /// failure is raised"). In composition a connection is not read: "A
    /// comparison with `null` takes the nullable", null for a failure too. A
    /// checked temporal read offers the same forms (ERR-14).
    pub(super) fn compared_with_null(
        &mut self,
        value: Expr,
        context: Option<&ConfigurationRead>,
    ) -> Expr {
        if context.is_none() {
            self.record_result_read(&value, None);
        }
        // A nullable child already represents the payload read. Keeping
        // it here also lets a null guard refine the original bound child.
        let value = if matches!(value.ty, Type::Nullable(_)) || !whole(&value.ty) || open(&value.ty)
        {
            value
        } else {
            // A window, a list or a dictionary read whole and a delta take
            // their form from the place as a child does. A child that is a
            // result is tested for its read and not for its own failure.
            let result = Type::Result {
                value: Box::new(value.ty.clone()),
                error: Box::new(Type::Error),
            };
            self.checked_read(value, result, true)
        };
        match &value.ty {
            Type::Result {
                value: success,
                error,
            } if whole(&value.ty) && !open(success) => {
                let raised = matches!(**success, Type::Nullable(_)) && !self.composes(&value);
                if raised || **error != Type::Error {
                    self.take_with(value, Taken::Value, context)
                } else {
                    self.take_with(value, Taken::Nullable, context)
                }
            }
            _ => value,
        }
    }

    /// Where a failure that the place a value stands in raises goes
    /// (ERR-5): out of a value function that gives a `result`, as an
    /// execution failure of one that gives no result, the node's in a
    /// `when`, the source's in its body, the phase's in a lifecycle hook,
    /// where a graph is built, and among a test's or an application's
    /// statements. In composition a connection's is settled once it is
    /// known to be one (`lifting::record`): it is written here as the
    /// graph's building's.
    pub(super) fn raise_here(&self) -> Raise {
        // ERR-5: failure propagation targets the function doing the
        // read, including one written inside a hook or a source.
        if let Some(scope) = &self.env.anonymous {
            return match &scope.result {
                Some(Type::Result { .. }) => Raise::Return,
                _ => Raise::Execution,
            };
        }
        if self.env.testing() {
            return Raise::Test;
        }
        if self.env.applying() || self.modes.value_code() && !self.modes.graph() {
            return Raise::Application;
        }
        if self.modes.graph() {
            return Raise::Build;
        }
        // TIME-5: a `state`'s and a `cache`'s initializer are evaluated
        // as the node starts.
        if self.modes.initializer().is_some() {
            return Raise::Lifecycle(Hook::Start);
        }
        match self.modes.hook() {
            Some(Hook::When) => return Raise::Node,
            Some(hook) => return Raise::Lifecycle(hook),
            None => {}
        }
        if self.modes.generating() {
            return Raise::Source;
        }
        let value_function = self.env.declaration.kind.role() == Some(Role::Value);
        match &self.env.signature.result {
            Some(Type::Result { .. }) if value_function => Raise::Return,
            _ => Raise::Execution,
        }
    }

    /// The function's result at the payload read.
    fn result_in<'r>(&'r self, context: Option<&'r ConfigurationRead>) -> Option<&'r Type> {
        context.map_or_else(|| self.result_type(), |context| context.result.as_ref())
    }

    /// Reports `result`, given where its T is expected and raised as
    /// `raise` says, where its error may not be raised there (ERR-5): "In
    /// a value function that gives a `result<U,E>`, a `result<T,E>` of
    /// that same E raises its failure as the function's ... Any other
    /// result given where its T is expected rejects
    /// (`result.propagation_type`): in a function that gives a
    /// `result<U,E>`, one of another E, and elsewhere one whose E is not
    /// `error`."
    fn raisable(&mut self, result: &Expr, raise: Raise, context: Option<&ConfigurationRead>) {
        let Type::Result { error: failure, .. } = &result.ty else {
            return;
        };
        let anonymous = context.map_or(self.env.anonymous.is_some(), |context| context.anonymous);
        let (allowed, place) = match (raise, self.result_in(context)) {
            (_, Some(result)) if anonymous && open(result) => return,
            (Raise::Return, Some(result @ Type::Result { error: own, .. })) => {
                if !whole(own) || open(own) {
                    return;
                }
                let who = if anonymous {
                    "the anonymous function".to_string()
                } else {
                    format!("`{}`", self.env.declaration.name)
                };
                (
                    (**own).clone(),
                    format!("{who} gives `{result}`, whose failure is `{own}`"),
                )
            }
            (raise, _) => (
                Type::Error,
                format!("{} raises an `error`", raise_place(raise)),
            ),
        };
        if **failure == allowed {
            return;
        }
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::RESULT_PROPAGATION_TYPE,
                result.at,
                format!(
                    "this is `{}`, given where its value is expected, and {place}: its failure \
                     of `{failure}` is not raised here",
                    result.ty
                ),
                "ERR-5",
            )
            .with_note(
                "hold the result and test it, `if is_err(outcome) { ... }`, or give it where \
                 a result is taken",
            ),
        );
    }
}

/// What raises a failure where `raise` says it goes, for a report.
fn raise_place(raise: Raise) -> &'static str {
    match raise {
        Raise::Return | Raise::Execution => "a value function",
        Raise::Node => "a `when`",
        Raise::Source => "a source",
        Raise::Lifecycle(Hook::Start) => "`start`",
        Raise::Lifecycle(_) => "`stop`",
        Raise::Build => "a graph",
        Raise::Test => "a test",
        Raise::Application => "an application",
        Raise::CallNode | Raise::Reader => "a node",
    }
}

/// CTRL-12 and CTRL-15: a `for` reads these collection types.
pub(super) fn iterates(ty: &Type) -> bool {
    matches!(ty, Type::List { .. } | Type::Set(_) | Type::Dict { .. })
}

/// GEN-19, condition 7: the types whose brackets are the language's own,
/// including through a `T?` (EXPR-7).
pub(super) fn index_collection(ty: &Type) -> bool {
    matches!(
        ty,
        Type::List { .. }
            | Type::Tuple(_)
            | Type::Dict { .. }
            | Type::RollingWindow { .. }
            | Type::Scalar(Scalar::Str | Scalar::Bytes)
    )
}

/// GEN-19f, condition 1: the types whose slices are core's, whatever
/// candidates are declared: those an index reads but a dictionary, whose
/// entries stand in no order.
pub(super) fn is_row(ty: &Type) -> bool {
    let ty = atomic_payload(ty);
    index_collection(ty) && !matches!(ty, Type::Dict { .. })
}

/// GEN-19f: wrappers do not change who owns a slice. The read itself
/// still depends on whether the wrapped value is available in this phase.
pub(super) fn owns_slice(ty: &Type) -> bool {
    is_row(super::places::owner_shape(ty))
}

/// EXPR-7: an element of a `str` is a `str` of one character.
const CHARACTER: &Type = &Type::Scalar(Scalar::Str);
/// EXPR-7: an element of a `bytes` is its octet, an `i64` from 0 to 255.
const OCTET: &Type = &Type::Scalar(Scalar::I64);

/// GEN-19e, ERR-12/15: an index can read through a nullable and
/// a result in either order. Each step removes exactly one wrapper.
fn index_read(ty: &Type) -> Option<(Taken, &Type)> {
    match ty {
        Type::Nullable(inner)
            if index_collection(inner) || matches!(**inner, Type::Result { .. }) =>
        {
            Some((Taken::Read, inner))
        }
        Type::Result { value, .. } if whole(ty) && !open(value) => Some((Taken::Value, value)),
        _ => None,
    }
}

/// The type settlement sees before inserting the implicit reads.
pub(super) fn indexed_payload(mut ty: &Type) -> &Type {
    while let Some((_, inner)) = index_read(ty) {
        ty = inner;
    }
    ty
}

impl Typer<'_> {
    /// GEN-21h and FN-12: the lifted slice receives an atomic's whole
    /// value, and reads a nullable inside it in the same node. A result
    /// is its own atomic (TYPE-13) and has no separate atomic boundary.
    pub(super) fn slice_payload(&mut self, base: Expr) -> Expr {
        if let Type::Atomic(payload) = base.ty.omission_removed()
            && let Some((Taken::Read, row)) = index_read(payload)
            && is_row(indexed_payload(row))
        {
            let payload = (**payload).clone();
            let base = self.take_form(base, payload, Taken::Read, None);
            return self.index_receiver(base);
        }
        base
    }

    /// Read a bracket base through the same wrappers as indexed_payload.
    pub(super) fn index_receiver(&mut self, mut base: Expr) -> Expr {
        while let Some((read, inner)) = index_read(&base.ty) {
            // TYPE-14: an optional window can be omitted. Its elements
            // are read from the window without a nullable payload read.
            if matches!(read, Taken::Read) && matches!(inner, Type::RollingWindow { .. }) {
                base.ty = inner.clone();
            } else {
                base = self.take(base, read);
            }
        }
        base
    }
}

/// TYPE-9: the collection that an `atomic` of one holds whole, whose index and
/// elements are those a bracket read of the atomic has, and any other type
/// itself. TYPE-14: an outer omission marker is no part of the atomic.
pub(super) fn atomic_payload(ty: &Type) -> &Type {
    match ty.omission_removed() {
        Type::Atomic(payload) if index_collection(payload) => payload,
        _ => ty,
    }
}

/// EXPR-7: the result of indexing an already selected collection type.
pub(super) fn index_result(ty: &Type, position: Option<i64>) -> Option<&Type> {
    match atomic_payload(ty) {
        Type::List { element, .. } => Some(element),
        Type::Dict { value, .. } => Some(value),
        // TYPE-11: a window's elements are those of its list.
        Type::RollingWindow { value, .. } => Some(value),
        Type::Scalar(Scalar::Str) => Some(CHARACTER),
        Type::Scalar(Scalar::Bytes) => Some(OCTET),
        Type::Tuple(elements) => {
            elements.get(crate::hir::resolve_index(position?, elements.len())?)
        }
        _ => None,
    }
}

impl<'a> Typer<'a> {
    /// ERR-12 and ERR-15: the nullable destination or null comparison
    /// that will read the eventually selected result.
    pub(super) fn record_result_read(&mut self, value: &Expr, expected: Option<(&Type, &str)>) {
        if !self.env.instance().is_empty()
            || !matches!(
                value.kind,
                ExprKind::Call {
                    callee: Callee::Unread | Callee::DeferredValue,
                    ..
                }
            )
        {
            return;
        }
        let index = self
            .results
            .selections()
            .iter()
            .enumerate()
            .rfind(|(_, call)| call.at == value.at)
            .filter(|(_, call)| call.result.is_some())
            .map(|(index, _)| index);
        if let Some(index) = index {
            let read = InstanceResultRead {
                expected: expected.map(|(ty, what)| (ty.clone(), what.to_owned())),
                scope: ConfigurationRead {
                    raise: self.raise_here(),
                    result: self.result_type().cloned(),
                    anonymous: self.env.anonymous.is_some(),
                },
            };
            self.results.record_result_read(index, read);
        }
    }
}

/// ERR-2: `ok` fits its value to the success type and `err` to the failure type.
pub(super) fn tagged_side<'a>(
    success: bool,
    value: &'a Type,
    failure: &'a Type,
) -> (&'a Type, &'static str) {
    if success {
        (value, "the type of a success")
    } else {
        (failure, "the type of a failure")
    }
}

impl<'a> Typer<'a> {
    /// ERR-3: report whether a tag test rejects before any implicit read.
    pub(super) fn check_tag_test(&mut self, success: bool, ty: &Type, at: Location) -> bool {
        let rejected = !matches!(ty, Type::Result { .. }) && whole(ty) && !open(ty);
        if rejected {
            let name = if success { "is_ok" } else { "is_err" };
            self.results.diagnostics.emit(error(
                Category::Type,
                codes::TYPE_MISMATCH,
                at,
                format!("`{name}` tests a `result<T, E>`, and this is `{ty}`"),
                "ERR-3",
            ));
        }
        rejected
    }
}
