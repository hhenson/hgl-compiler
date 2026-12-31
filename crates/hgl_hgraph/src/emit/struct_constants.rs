//! An ordinary value of an abstract struct wired as a connection has the
//! value's own struct (TIME-9a.1, FN-3). The module that wires it cannot name
//! every struct that a caller gives it (UNIT-14, TST-1), so the code that makes
//! a struct registers how one is wired as a constant.
//!
//! | HGL | C++ |
//! |---|---|
//! | `shape`, an ordinary `Shape`, where a connection is expected | `::hglrt::given_constant<F>(wiring_, shape)` |
//! | `Round(...)`, in any module, where some `Shape` is wired so | `::hglrt::register_constant<G>()` in the unit that makes it |

use std::collections::{BTreeMap, BTreeSet};

use hgl_analyser::{Detail, NamedKind, Program, Type};

use super::forms::SchemaNotes;
use super::{Emitter, Piece, Written};

/// What a piece makes and wires of structs that inherit.
#[derive(Default)]
pub(crate) struct Constants {
    /// The abstract structs a value of which it wires as a constant.
    parents: BTreeMap<String, Type>,
    /// The structs with a parent that it makes a value of, by identity.
    made: BTreeMap<String, Type>,
    /// The temporal form of each of them that has one.
    forms: Vec<Form>,
    /// The schemas its unit registers.
    schemas: BTreeSet<String>,
}

impl Constants {
    /// The schema of each struct that the piece's unit registers.
    pub(crate) fn schemas(&self) -> impl Iterator<Item = &str> {
        self.schemas.iter().map(String::as_str)
    }
}

/// The schema of a struct, and what a piece that names it needs.
struct Form {
    ty: Type,
    schema: String,
    notes: SchemaNotes,
}

impl Emitter<'_> {
    /// TIME-9a.1: the piece wires a value of the abstract struct `ty`.
    pub(super) fn note_constant_parent(&mut self, ty: &Type) {
        let ty = ty.omission_removed();
        if let Some(key) = ty.identity() {
            self.piece
                .constants
                .parents
                .entry(key)
                .or_insert_with(|| ty.clone());
        }
    }

    /// TYPE-3, UNIT-8: the piece makes a value of the struct `ty`, itself or in
    /// a default written there.
    pub(super) fn note_struct_value(&mut self, ty: &Type) {
        if let Type::Named {
            module,
            declaration,
            kind: NamedKind::Struct,
            ..
        } = ty
            && let Some(Detail::Struct(read)) =
                self.program.modules[*module].details.get(*declaration)
            && !read.parents.is_empty()
            && let Some(key) = ty.identity()
        {
            self.piece
                .constants
                .made
                .entry(key)
                .or_insert_with(|| ty.clone());
        }
    }

    /// Finds the form of each struct that `piece` makes. It is kept apart from
    /// the piece, which names it only where [`register`] finds a use.
    pub(super) fn struct_constant_forms(&mut self, piece: &mut Piece) {
        for ty in std::mem::take(&mut piece.constants.made).into_values() {
            // A struct with an abstract field has the struct of that field's
            // value too, which its own constant does not carry.
            if self.keeps_given(&ty) {
                continue;
            }
            let outer = std::mem::take(&mut self.piece);
            let schema = self.temporal_schema_of(&ty);
            let notes = SchemaNotes::replace(&mut self.piece, SchemaNotes::default());
            self.piece = outer;
            if let Some(schema) = schema {
                piece.constants.forms.push(Form { ty, schema, notes });
            }
        }
    }
}

/// Has each piece register the structs it makes that inherit from an abstract
/// struct that the program wires as a constant.
pub(crate) fn register(program: &Program, written: &mut [Written]) {
    let mut parents = BTreeMap::new();
    for piece in written.iter_mut().flat_map(pieces) {
        parents.append(&mut piece.constants.parents);
    }
    for piece in written.iter_mut().flat_map(pieces) {
        for form in std::mem::take(&mut piece.constants.forms) {
            if parents
                .values()
                .any(|parent| hgl_lower::types::inherits(program, &form.ty, parent))
            {
                form.notes.replay(piece);
                piece.constants.schemas.insert(form.schema);
            }
        }
    }
}

/// Each piece of a module that has a definition.
fn pieces(written: &mut Written) -> impl Iterator<Item = &mut Piece> {
    written
        .declarations
        .iter_mut()
        .chain(&mut written.tests)
        .chain(&mut written.application)
        .chain(written.instances.iter_mut().map(|(_, _, piece)| piece))
}
