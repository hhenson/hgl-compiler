//! The dispatch point of the temporal forms: where the emitter looks up
//! how a form is written, and the one list of the families that write
//! them. Part of the transpiler, the last stage.
//!
//! A *family* is a part of the target that writes some forms: the
//! scalars' temporal form (`scalars`), the endpoints' reads and natives
//! (`endpoints`), a node's hooks (`nodes`), a source's body (`sources`),
//! a graph's wiring (`graphs`), a test's evals (`tests`). Each is a
//! [`Family`], whose methods each answer one lookup, and say nothing
//! (`None`, `false`) of a form that is not the family's:
//!
//! | Lookup | What it answers |
//! | --- | --- |
//! | a type's temporal form | [`Family::schema`], hgraph's schema of a temporal value of the type; [`Family::read`], a hook's read of its payload; [`Family::publish`], a publication of a value of it; [`Family::delta`], its `delta_value`; [`Family::constant`], a value of it wired as a connection (FN-3); [`Family::payload`], the C++ type a publication of it takes and a trace of it holds; [`Family::read_type`], the type a read of it gives; [`Family::untraced`], whether a trace of it is not written yet; [`Family::evaluation`], a node's `eval` that holds what it publishes until it ends |
//! | a type's trace cell | [`Family::cell`], one cell of a trace written out (TST-5) |
//! | a run of statements | [`Family::statements`], a run of them, each with what follows it |
//! | a statement | [`Family::statement`], a statement of a hook, a source's body or a graph |
//! | an expression | [`Family::expression`], an expression of a hook, a source's body, a test or value code |
//! | a wiring form | [`Family::wiring`], an expression of a graph that is a connection, as the `hgraph::Port` it gives |
//!
//! `docs/architecture/hgraph.md`, "Temporal forms: what a construct lane
//! reads", says each method's contract, the context a family reads
//! (`nodes::Context`), and how a family is added.
//!
//! [`FAMILIES`] lists them, and each lookup asks them in that order: the
//! first that answers writes the form. A construct lane adds a family by
//! adding its file under `emit/` (its `mod` line in `emit.rs`) and one
//! entry in [`FAMILIES`], ahead of the spine's, so that it answers for
//! its forms first. A form no family answers for is reported, `the hgraph
//! target does not write ... yet`, and is never written wrongly: a type
//! lookup reports it here, and a statement or an expression of a hook
//! falls to the value code's writer (`statements`, `expressions`), which
//! reports each form it does not write.

use hgl_analyser::Type;
use hgl_analyser::hir::{Expr, Stmt};
use hgl_diagnostics::Location;
use hgl_lower::nodes::Handler;

use super::Emitter;
use super::reasons;
use super::statements::Scope;

/// A part of the target that writes some forms. Each method answers one
/// lookup of the dispatch point, and gives `None` (or `false`) for a
/// form that is not the family's; one that is the family's and that it
/// cannot write is reported by the family and given a stand-in, as
/// `Emitter::missing` gives one.
pub(super) trait Family: Sync {
    /// hgraph's schema of a temporal value of `ty`, qualified from the
    /// global namespace: `::hgraph::TS<::hgraph::Int>` for an `i64`.
    fn schema(&self, _emitter: &mut Emitter<'_>, _ty: &Type) -> Option<String> {
        None
    }

    /// The read of the payload of the endpoint `view`, a temporal value of
    /// `ty`, in a hook (TIME-1): checked when it runs.
    fn read(&self, _emitter: &mut Emitter<'_>, _ty: &Type, _view: &str) -> Option<String> {
        None
    }

    /// The statement that publishes `value`, the C++ of a value of `ty`
    /// or of a `delta<T>` of it, to the output view `view` (TIME-7).
    fn publish(
        &self,
        _emitter: &mut Emitter<'_>,
        _ty: &Type,
        _view: &str,
        _value: &str,
    ) -> Option<String> {
        None
    }

    /// `delta_value` of the endpoint `view`, a temporal value of `ty`
    /// (END-3): where `checked`, the read whose place takes a `result`,
    /// and otherwise the plain read (ERR-14).
    fn delta(
        &self,
        _emitter: &mut Emitter<'_>,
        _ty: &Type,
        _view: &str,
        _checked: bool,
    ) -> Option<String> {
        None
    }

    /// `value`, the C++ of an ordinary value of `ty`, wired as a constant
    /// connection on the wiring `wiring_` (FN-3).
    fn constant(&self, _emitter: &mut Emitter<'_>, _ty: &Type, _value: &str) -> Option<String> {
        None
    }

    /// The C++ type of what a publication to a temporal value of `ty`
    /// takes, a source's `yield` among them, and of what a trace of it
    /// holds, where that is not `ty`'s own C++ type: a window takes a V
    /// (TIME-7: "A result of `rolling_window<V, Max, Min>` takes a V"),
    /// and a trace of one holds its arrivals (TST-16).
    fn payload(&self, _emitter: &mut Emitter<'_>, _ty: &Type) -> Option<String> {
        None
    }

    /// True where `ty` is the family's and a trace of it (TST-5), an
    /// eval's recording of it or one written out, is a form the family
    /// does not write yet: a trace is of `ty`'s C++ type, and its cell's
    /// delta that type's library delta (`hglrt::delta_t`), which may not
    /// be the form's. The dispatch point reports one
    /// ([`Emitter::trace_payload_type`]).
    fn untraced(&self, _emitter: &mut Emitter<'_>, _ty: &Type) -> bool {
        false
    }

    /// The HGL type that a read of the payload of a temporal value of
    /// `ty` gives, in a hook and to a lifted helper, where it is not `ty`
    /// itself: a window's is a `list<V>` (TYPE-11). A lifted call's node
    /// gives its helper an argument of that type.
    fn read_type(&self, _emitter: &mut Emitter<'_>, _ty: &Type) -> Option<Type> {
        None
    }

    /// The body of the `eval` of a node whose result is of `ty`, given
    /// `selected`, each of its handlers as `hgl_lower` reads its header
    /// with where it is written, and `handlers`, the C++ of them in
    /// source order, where the
    /// result's form holds what the evaluation publishes and publishes it
    /// once the evaluation ends (END-5: "Further writes to the already
    /// modified endpoint in the same evaluation update its publication"):
    /// a window, which takes at most one value a cycle (TYPE-11). `None`
    /// where each write publishes as it is made.
    fn evaluation(
        &self,
        _emitter: &mut Emitter<'_>,
        _ty: &Type,
        _selected: &[(&Handler<'_>, Location)],
        _handlers: &str,
    ) -> Option<String> {
        None
    }

    /// One cell of a trace of `ty` written out, whose value is `value`
    /// (TST-5: "written as a `return` is").
    fn cell(
        &self,
        _emitter: &mut Emitter<'_>,
        _scope: &mut Scope<'_>,
        _ty: &Type,
        _value: &Expr,
    ) -> Option<String> {
        None
    }

    /// Writes `statements`, a run of statements `depth` levels in (a
    /// body's, a branch's, a loop's), into `text`, where the run is the
    /// family's: true where it did. A family that writes a run sees what
    /// follows each statement, which a `return` in a branch selected at
    /// runtime needs (CTRL-14: "the continuation's otherwise"); it
    /// writes each statement that is not its own with
    /// `Emitter::statement`.
    fn statements(
        &self,
        _emitter: &mut Emitter<'_>,
        _scope: &mut Scope<'_>,
        _statements: &[Stmt],
        _depth: usize,
        _text: &mut String,
    ) -> bool {
        false
    }

    /// Writes `statement`, `depth` levels in, into `text`, where it is
    /// the family's: true where it did.
    fn statement(
        &self,
        _emitter: &mut Emitter<'_>,
        _scope: &mut Scope<'_>,
        _statement: &Stmt,
        _depth: usize,
        _text: &mut String,
    ) -> bool {
        false
    }

    /// `value` as a C++ expression, where it is the family's.
    fn expression(
        &self,
        _emitter: &mut Emitter<'_>,
        _scope: &mut Scope<'_>,
        _value: &Expr,
    ) -> Option<String> {
        None
    }

    /// `value`, an expression of a graph that is a connection, as the
    /// C++ of the `hgraph::Port` it gives, where it is the family's.
    fn wiring(
        &self,
        _emitter: &mut Emitter<'_>,
        _scope: &mut Scope<'_>,
        _value: &Expr,
    ) -> Option<String> {
        None
    }
}

/// Every family, in the order each lookup asks them. A construct lane
/// puts its own ahead of the spine's.
static FAMILIES: &[&dyn Family] = &[
    &super::nullables::Nullables,
    &super::structs::Structs,
    &super::keyed::Keyed,
    &super::windows::Windows,
    &super::references::References,
    &super::apps::Apps,
    &super::scheduling::Scheduling,
    &super::activity::Activity,
    &super::lifting::Lifting,
    &super::control::Control,
    &super::lists::Lists,
    &super::scalars::Scalars,
    &super::tests::Tests,
    &super::sources::Sources,
    &super::nodes::Nodes,
    &super::graphs::Graphs,
    &super::endpoints::Endpoints,
];

impl Emitter<'_> {
    /// hgraph's schema of a temporal value of `ty` ([`Family::schema`]);
    /// one no family writes is reported at `at`.
    pub(super) fn temporal_schema(&mut self, ty: &Type, at: Location) -> Option<String> {
        let found = self.temporal_schema_of(ty);
        if found.is_none() {
            self.refuse(at, reasons::with(&reasons::TEMPORAL_SCHEMA, &[&ty]));
        }
        found
    }

    /// hgraph's schema of a temporal value of `ty` ([`Family::schema`]),
    /// or `None`, reported nowhere, where no family writes one: for a
    /// family that asks what the form of a part of its own is.
    pub(super) fn temporal_schema_of(&mut self, ty: &Type) -> Option<String> {
        if self.program.holds_type_value(ty).ok()? {
            return None;
        }
        FAMILIES.iter().find_map(|family| family.schema(self, ty))
    }

    /// The read of the payload of `view`, of `ty`, in a hook
    /// ([`Family::read`]); one no family writes is reported at `at`.
    pub(super) fn temporal_read(&mut self, ty: &Type, view: &str, at: Location) -> String {
        match FAMILIES
            .iter()
            .find_map(|family| family.read(self, ty, view))
        {
            Some(read) => read,
            None => self.missing_reason(at, reasons::with(&reasons::TEMPORAL_READ, &[&ty])),
        }
    }

    /// The publication of `value` to `view`, of `ty` ([`Family::publish`]);
    /// one no family writes is reported at `at`.
    pub(super) fn temporal_publish(
        &mut self,
        ty: &Type,
        view: &str,
        value: &str,
        at: Location,
    ) -> String {
        match FAMILIES
            .iter()
            .find_map(|family| family.publish(self, ty, view, value))
        {
            Some(publish) => publish,
            None => {
                self.refuse(at, reasons::with(&reasons::TEMPORAL_PUBLICATION, &[&ty]));
                String::new()
            }
        }
    }

    /// `delta_value` of `view`, of `ty` ([`Family::delta`]); one no
    /// family writes is reported at `at`.
    pub(super) fn temporal_delta(
        &mut self,
        ty: &Type,
        view: &str,
        checked: bool,
        at: Location,
    ) -> String {
        match FAMILIES
            .iter()
            .find_map(|family| family.delta(self, ty, view, checked))
        {
            Some(delta) => delta,
            None => self.missing_reason(at, reasons::with(&reasons::TEMPORAL_DELTA, &[&ty])),
        }
    }

    /// `value` of `ty` wired as a constant connection
    /// ([`Family::constant`]); one no family writes is reported at `at`.
    pub(super) fn temporal_constant(&mut self, ty: &Type, value: &str, at: Location) -> String {
        match FAMILIES
            .iter()
            .find_map(|family| family.constant(self, ty, value))
        {
            Some(constant) => constant,
            None => self.missing_reason(at, reasons::with(&reasons::CONSTANT_CONNECTION, &[&ty])),
        }
    }

    /// The C++ type of what a publication to a temporal value of `ty`
    /// takes, and a trace of it holds ([`Family::payload`]): `ty`'s own
    /// where no family says otherwise, and one not written is reported
    /// at `at`.
    pub(super) fn payload_type(&mut self, ty: &Type, at: Location) -> Option<String> {
        match FAMILIES.iter().find_map(|family| family.payload(self, ty)) {
            Some(payload) => Some(payload),
            // TYPE-11, TST-16: the value type writes the window's held
            // samples for composite storage. A window publication or
            // trace cell needs its arrival type from the window family.
            None if matches!(ty, Type::RollingWindow { .. }) => {
                self.refuse(at, reasons::with(&reasons::VALUE_TYPE, &[&ty]));
                None
            }
            None => self.written_type(ty, at),
        }
    }

    /// The C++ type a trace of `ty` holds (TST-5), as [`Self::payload_type`]
    /// gives it; one no family traces ([`Family::untraced`]) is reported
    /// at `at`.
    pub(super) fn trace_payload_type(&mut self, ty: &Type, at: Location) -> Option<String> {
        if !self.traced(ty, at) {
            return None;
        }
        self.payload_type(ty, at)
    }

    /// True where a trace of `ty` (TST-5), core's `record` of it among
    /// them (CEVAL-4, CRUN-8), is written; one no family traces
    /// ([`Family::untraced`]) is reported at `at`.
    pub(super) fn traced(&mut self, ty: &Type, at: Location) -> bool {
        if FAMILIES.iter().any(|family| family.untraced(self, ty)) {
            self.refuse(at, reasons::with(&reasons::TRACE_CELL, &[&ty]));
            return false;
        }
        true
    }

    /// The HGL type a read of the payload of a temporal value of `ty`
    /// gives ([`Family::read_type`]): `ty` where no family says otherwise.
    pub(super) fn read_type(&mut self, ty: &Type) -> Type {
        FAMILIES
            .iter()
            .find_map(|family| family.read_type(self, ty))
            .unwrap_or_else(|| ty.clone())
    }

    /// The body of the `eval` of a node whose result is of `ty`, given
    /// the C++ of its handlers ([`Family::evaluation`]): the handlers as
    /// they are where no family holds what the evaluation publishes.
    pub(super) fn evaluation(
        &mut self,
        ty: &Type,
        selected: &[(&Handler<'_>, Location)],
        handlers: &str,
    ) -> String {
        match FAMILIES
            .iter()
            .find_map(|family| family.evaluation(self, ty, selected, handlers))
        {
            Some(body) => body,
            None => handlers.to_string(),
        }
    }

    /// One cell of a trace of `ty` ([`Family::cell`]); one no family
    /// writes is reported at `value`.
    pub(super) fn trace_cell(&mut self, scope: &mut Scope, ty: &Type, value: &Expr) -> String {
        match FAMILIES
            .iter()
            .find_map(|family| family.cell(self, scope, ty, value))
        {
            Some(cell) => cell,
            None => self.missing_reason(value.at, reasons::with(&reasons::TRACE_CELL, &[&ty])),
        }
    }

    /// Writes the run `statements` where a family writes it
    /// ([`Family::statements`]): true where one did. The value code's
    /// writer writes the rest, a statement at a time.
    pub(super) fn form_statements(
        &mut self,
        scope: &mut Scope,
        statements: &[Stmt],
        depth: usize,
        text: &mut String,
    ) -> bool {
        FAMILIES
            .iter()
            .any(|family| family.statements(self, scope, statements, depth, text))
    }

    /// Writes `statement` where a family writes it ([`Family::statement`]):
    /// true where one did. The value code's writer writes the rest.
    pub(super) fn form_statement(
        &mut self,
        scope: &mut Scope,
        statement: &Stmt,
        depth: usize,
        text: &mut String,
    ) -> bool {
        FAMILIES
            .iter()
            .any(|family| family.statement(self, scope, statement, depth, text))
    }

    /// `value` where a family writes it ([`Family::expression`]). The
    /// value code's writer writes the rest.
    pub(super) fn form_expression(&mut self, scope: &mut Scope, value: &Expr) -> Option<String> {
        FAMILIES
            .iter()
            .find_map(|family| family.expression(self, scope, value))
    }

    /// `value`, a connection of a graph, as the port it gives
    /// ([`Family::wiring`]); one no family writes is reported.
    pub(super) fn remaining_wiring(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        local: Option<usize>,
    ) -> String {
        match FAMILIES
            .iter()
            .find_map(|family| family.wiring(self, scope, value))
        {
            Some(port) => port,
            None if let Some(local) = local => scope.local(local),
            None => self.missing(value.at, unwired(value)),
        }
    }
}

/// What a connection no family wires is reported as: its form, so that
/// the case list says which lane's it is.
fn unwired(value: &Expr) -> &'static str {
    use hgl_analyser::hir::ExprKind;
    match &value.kind {
        ExprKind::Capture(_) => "a `capture`",
        ExprKind::Captured { .. } => "a read of a capture",
        ExprKind::If { .. } => "an `if` that gives a connection",
        ExprKind::Block { .. } => "a block that gives a connection",
        ExprKind::Field { .. } => "a field of a connection",
        ExprKind::Index { .. } => "a child of a connection",
        ExprKind::Widen(_) => "a connection of `i64` taken as `f64`",
        ExprKind::Call { .. } => "this call of connections",
        // ERR-15, ERR-12: the forms a place in composition takes of a
        // connection.
        ExprKind::Raised { raise, .. } => super::expressions::raised_where(*raise),
        ExprKind::OrNull { .. } => "a result connection taken as its `T?`",
        ExprKind::NullRead { .. } => "a `T?` connection read where a T is taken",
        ExprKind::Construct { .. } | ExprKind::Tuple(_) | ExprKind::Sequence(_) => {
            "a value made of connections"
        }
        _ => "this connection",
    }
}
