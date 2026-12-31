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
//! | a type's temporal form | [`Family::schema`], hgraph's schema of a temporal value of the type; [`Family::delta`], its `delta_value`; [`Family::constant`], a value of it wired as a connection (FN-3); [`Family::payload`], the C++ type a publication of it takes and a trace of it holds; [`Family::evaluation`], a node's `eval` that holds what it publishes until it ends |
//! | a type's trace cell | [`Family::cell`], one cell of a trace written out (TST-5) |
//! | a statement | [`Family::statement`], a statement of a hook, a source's body or a graph |
//! | an expression | [`Family::expression`], an expression of a hook, a source's body, a test or value code |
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

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::runtime;
use hgl_analyser::TypeValues;
use hgl_analyser::hir::{Expr, Publication, Stmt};
use hgl_analyser::{NamedKind, Type, omission_removed};
use hgl_diagnostics::Location;
use hgl_lower::nodes::When;
use hgl_lower::pieces::Used;
use hgl_lower::types::has_key_parts;

use super::graphs::WIRING;
use super::names;
use super::reasons;
use super::statements::Scope;
use super::{Emitter, Piece};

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

    /// The body of the `eval` of a node whose result is of `ty`, given
    /// `selected`, each of its handlers as `hgl_lower` reads its header
    /// with where it is written, and `handlers`, the C++ of them in
    /// source order, where the
    /// result's form holds what the evaluation publishes and publishes it
    /// once the evaluation ends (END-5: "Further writes to the already
    /// modified endpoint in the same evaluation update its publication"):
    /// a whole or keyed result with repeated writes (TIME-7), or a
    /// window, which takes at most one value a cycle (TYPE-11). `None`
    /// where each write publishes as it is made.
    fn evaluation(
        &self,
        _emitter: &mut Emitter<'_>,
        _ty: &Type,
        _selected: &[When<'_>],
        _handlers: &str,
    ) -> Option<String> {
        None
    }

    /// One cell of a trace of `ty` written out, whose value is `value`,
    /// published `publication` (TST-5: "written as a `return` is").
    fn cell(
        &self,
        _emitter: &mut Emitter<'_>,
        _scope: &mut Scope<'_>,
        _ty: &Type,
        _value: &Expr,
        _publication: Publication,
    ) -> Option<String> {
        None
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
}

/// Every family, in the order each lookup asks them. A construct lane
/// puts its own ahead of the spine's.
static FAMILIES: &[&dyn Family] = &[
    &super::nullables::Nullables,
    &super::structs::Structs,
    &super::wholes::Wholes,
    &super::keyed::Keyed,
    &super::windows::Windows,
    &super::references::References,
    &super::apps::Apps,
    &super::scheduling::Scheduling,
    &super::activity::Activity,
    &super::lifting::Lifting,
    &super::lists::Lists,
    &super::scalars::Scalars,
    &super::tests::Tests,
    &super::sources::Sources,
    &super::nodes::Nodes,
    &super::graphs::Graphs,
    &super::endpoints::Endpoints,
];

/// TYPE-9: the spelling and all dependencies of a completed struct schema.
/// Assembly can discard the declaration that first asked for it.
pub(super) struct StructSchema {
    // A held projection and the ordinary schema can name the same parent.
    held_parent: bool,
    text: Option<String>,
    notes: SchemaNotes,
}

/// The records made by naming a schema's types, including those of
/// substituted fields and held parents (TYPE-3, TYPE-9, TYPE-14).
#[derive(Default)]
pub(super) struct SchemaNotes {
    uses: BTreeSet<Used>,
    types: BTreeSet<(usize, usize)>,
    applied_parents: BTreeMap<String, Type>,
    // Share the definition itself across all ancestors that name the alias.
    aliases: BTreeMap<usize, Arc<str>>,
}

impl SchemaNotes {
    /// Start with empty records so a dependency already noted by the caller
    /// is still captured. Nested schemas contribute to the enclosing one.
    pub(super) fn replace(piece: &mut Piece, previous: Self) -> Self {
        Self {
            uses: std::mem::replace(&mut piece.reach.uses, previous.uses),
            types: std::mem::replace(&mut piece.types, previous.types),
            applied_parents: std::mem::replace(
                &mut piece.applied_parents,
                previous.applied_parents,
            ),
            aliases: std::mem::replace(&mut piece.schema_aliases, previous.aliases),
        }
    }

    /// Record the same dependencies on each piece that uses the schema.
    pub(super) fn replay(&self, piece: &mut Piece) {
        piece.reach.uses.extend(self.uses.iter().cloned());
        piece.types.extend(self.types.iter().copied());
        piece.applied_parents.extend(self.applied_parents.clone());
        piece.schema_aliases.extend(self.aliases.clone());
    }
}

impl Emitter<'_> {
    /// hgraph's schema of a temporal value of `ty` ([`Family::schema`]);
    /// one no family writes is reported at `at`.
    pub(super) fn temporal_schema(&mut self, ty: &Type, at: Location) -> Option<String> {
        if self.refuses_native(ty, at) {
            return None;
        }
        // TYPE-12, TYPE-14: a window in a named element's fields can make
        // the outer `?` mark omission. Dispatch on the published type.
        let found = self.temporal_schema_of(omission_removed(self.program, ty));
        if found.is_none() {
            self.refuse(at, reasons::with(&reasons::TEMPORAL_SCHEMA, &[&ty]));
        }
        found
    }

    /// hgraph's schema of a temporal value of `ty` ([`Family::schema`]),
    /// or `None`, reported nowhere, where no family writes one: for a
    /// family that asks what the form of a part of its own is.
    pub(super) fn temporal_schema_of(&mut self, ty: &Type) -> Option<String> {
        let is_struct = matches!(
            ty,
            Type::Named {
                kind: NamedKind::Struct,
                ..
            }
        );
        if is_struct {
            return self.cached_schema(ty, false, |emitter| emitter.family_schema(ty));
        }
        self.family_schema(ty)
    }

    fn family_schema(&mut self, ty: &Type) -> Option<String> {
        if self.program.holds_type_value(ty).ok()? {
            return None;
        }
        // TYPE-25: a key with parts is one endpoint, whatever its value has.
        if has_key_parts(ty) {
            return Some(format!("::hgraph::TS<{}>", self.named_type(ty)?));
        }
        FAMILIES.iter().find_map(|family| family.schema(self, ty))
    }

    /// TYPE-9: cache each applied parent before a sibling can visit it again.
    pub(super) fn cached_schema(
        &mut self,
        ty: &Type,
        held_parent: bool,
        build: impl FnOnce(&mut Self) -> Option<String>,
    ) -> Option<String> {
        if let Some((_, schema)) = self
            .struct_schemas
            .iter()
            .find(|(known, schema)| schema.held_parent == held_parent && known == ty)
        {
            schema.notes.replay(&mut self.piece);
            return schema.text.clone();
        }
        let outer = SchemaNotes::replace(&mut self.piece, SchemaNotes::default());
        let mut text = build(self);
        // TYPE-9: keep short names inline. Bound the size of a child that
        // a nominal parent may repeat, even through many shared levels.
        if let Some(schema) = &mut text
            && (held_parent || schema.len() > 2048)
            && schema.starts_with("::hgraph::NominalTSB<")
        {
            // Children finish first, so their aliases have smaller indices.
            let index = self.struct_schemas.len();
            let namespace = names::module_namespace(&self.program.modules[self.module].path);
            let definition = std::mem::replace(schema, format!("{namespace}::schema_{index}_"));
            self.piece.schema_aliases.insert(index, definition.into());
        }
        let notes = SchemaNotes::replace(&mut self.piece, outer);
        notes.replay(&mut self.piece);
        self.struct_schemas.push((
            ty.clone(),
            StructSchema {
                held_parent,
                text: text.clone(),
                notes,
            },
        ));
        text
    }

    /// TIME-1: the runtime checks the read using the view's schema.
    pub(super) fn temporal_read(&mut self, ty: &Type, view: &str, at: Location) -> String {
        if self
            .temporal_schema_of(omission_removed(self.program, ty))
            .is_none()
        {
            return self.missing_reason(at, reasons::with(&reasons::TEMPORAL_READ, &[&ty]));
        }
        format!("::{}::checked_whole({view})", runtime::NAMESPACE)
    }

    /// TIME-7: the runtime publishes a whole value or a delta according
    /// to the view's schema. A pending window arrival is held until commit.
    pub(super) fn temporal_publish(
        &mut self,
        ty: &Type,
        view: &str,
        value: &str,
        at: Location,
    ) -> String {
        if self.temporal_schema_of(ty).is_none() {
            self.refuse(at, reasons::with(&reasons::TEMPORAL_PUBLICATION, &[&ty]));
            return String::new();
        }
        if let Some(held) = super::windows::pending_arrival(self, ty, view, value) {
            return held;
        }
        format!("::{}::publish({view}, {value});", runtime::NAMESPACE)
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
        let published = omission_removed(self.program, ty);
        match FAMILIES
            .iter()
            .find_map(|family| family.delta(self, published, view, checked))
        {
            Some(delta) => delta,
            None => self.missing_reason(at, reasons::with(&reasons::TEMPORAL_DELTA, &[&ty])),
        }
    }

    /// `value` of `ty` wired as a constant connection
    /// ([`Family::constant`]); one no family writes is reported at `at`.
    pub(super) fn temporal_constant(&mut self, ty: &Type, value: &str, at: Location) -> String {
        let published = omission_removed(self.program, ty);
        if self.keeps_given(published)
            && !self.plain_abstract(published)
            && !matches!(published, Type::Nullable(_))
            && let Some(port) = self.composite_constant(published, value)
        {
            return port;
        }
        match FAMILIES
            .iter()
            .find_map(|family| family.constant(self, published, value))
        {
            Some(constant) => constant,
            None => self.missing_reason(at, reasons::with(&reasons::CONSTANT_CONNECTION, &[&ty])),
        }
    }

    /// The connection of an optional input or field left out (UNIT-8, TYPE-5):
    /// `value`, the default, of the nullable type `held`, as a constant of
    /// `ty`. A default of null that no literal shows, a function's result among
    /// them, is known when the graph is built, and gives a connection that is
    /// never valid.
    pub(super) fn default_constant(
        &mut self,
        ty: &Type,
        held: &Type,
        value: &str,
        at: Location,
    ) -> String {
        let (Some(schema), Some(written)) =
            (self.temporal_schema(ty, at), self.written_type(held, at))
        else {
            return "0".into();
        };
        let known = names::temporary("default", self.temporary());
        // TYPE-14: that of an `atomic<V>?` is held to the V, and that of an
        // `atomic<V?>` to the `V?`.
        let nullable = match ty {
            Type::Atomic(payload) => payload,
            _ => ty,
        };
        let given = if matches!(nullable, Type::Nullable(_)) {
            known.clone()
        } else {
            format!("*{known}")
        };
        let constant = self.temporal_constant(ty, &given, at);
        format!(
            "::{}::left_out<{schema}, {written}>({WIRING}, {value}, [&](const {written}& {known}) {{ return {constant}; }})",
            runtime::NAMESPACE
        )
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

    /// The body of the `eval` of a node whose result is of `ty`, given
    /// the C++ of its handlers ([`Family::evaluation`]): the handlers as
    /// they are where no family holds what the evaluation publishes.
    pub(super) fn evaluation(
        &mut self,
        ty: &Type,
        selected: &[When<'_>],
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
    pub(super) fn trace_cell(
        &mut self,
        scope: &mut Scope,
        ty: &Type,
        value: &Expr,
        publication: Publication,
    ) -> String {
        // TYPE-16: a nullable tuple, alone or inside another value, takes a
        // whole value or a null alone (`nullables::tuple_delta`); a null
        // cell is the null it publishes.
        if super::nullables::published_tuple_delta(self.program, ty, publication) {
            return self.missing_reason(
                value.at,
                reasons::with(&reasons::NULLABLE_TUPLE_DELTA, &[&ty]),
            );
        }
        if super::losses::refuses_lost_field(self, ty, value) {
            return "0".to_string();
        }
        match FAMILIES
            .iter()
            .find_map(|family| family.cell(self, scope, ty, value, publication))
        {
            Some(cell) => cell,
            None => self.missing_reason(value.at, reasons::with(&reasons::TRACE_CELL, &[&ty])),
        }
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
}
