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

use hgl_analyser::{Program, Type};

use super::forms::SchemaNotes;
use super::{Emitter, Piece, Written};

/// What a piece makes and wires of structs that inherit.
#[derive(Default)]
pub(crate) struct Constants {
    /// The abstract structs a value of which it wires as a constant, by
    /// identity.
    parents: BTreeSet<String>,
    /// The structs with a parent that it makes a value of, by identity.
    made: BTreeMap<String, Type>,
    /// The temporal form of each of them that has one.
    forms: Vec<Form>,
    /// The schemas its unit registers.
    schemas: BTreeSet<String>,
}

impl Constants {
    /// TYPE-3, UNIT-8: the piece makes a value of the struct `ty`, whose
    /// identity is `key`, itself or in a default written there.
    pub(super) fn made(&mut self, key: &str, ty: &Type) {
        if !self.made.contains_key(key) {
            self.made.insert(key.to_string(), ty.clone());
        }
    }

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
    children: BTreeSet<String>,
}

impl Emitter<'_> {
    /// TIME-9a.1: the piece wires a value of the abstract struct `ty`.
    pub(super) fn note_constant_parent(&mut self, ty: &Type) {
        self.piece
            .constants
            .parents
            .extend(ty.omission_removed().identity());
    }

    /// FN-3, TIME-9a.1: the constant needs registrations for the
    /// abstract leaves, which may have been made in other modules.
    pub(super) fn composite_constant(&mut self, ty: &Type, value: &str) -> Option<String> {
        let schema = self.temporal_schema_of(ty)?;
        let parents = self.constant_parents(ty)?;
        self.piece.constants.parents.extend(parents);
        let wiring = super::graphs::WIRING;
        Some(format!(
            "::{}::composite_constant<{schema}>({wiring}, {value})",
            crate::runtime::NAMESPACE
        ))
    }

    /// The parent types reachable through fields, positions and entries.
    fn constant_parents(&self, ty: &Type) -> Option<BTreeSet<String>> {
        let mut parents = BTreeSet::new();
        let mut pending = vec![ty.clone()];
        let mut visited = BTreeSet::new();
        while let Some(part) = pending.pop() {
            if !self.keeps_given(&part) {
                continue;
            }
            if self.plain_abstract(&part) {
                parents.insert(part.identity()?);
                continue;
            }
            match part {
                Type::List { element, .. }
                | Type::Dict { value: element, .. }
                | Type::Nullable(element) => pending.push(*element),
                Type::Tuple(parts) => pending.extend(parts),
                Type::Named { .. } if visited.insert(part.identity()?) => {
                    pending.extend(
                        hgl_lower::types::fields_of(self.program, &part)?
                            .into_iter()
                            .map(|(_, ty)| ty),
                    );
                }
                _ => {}
            }
        }
        Some(parents)
    }

    /// Finds the form of each struct that `piece` makes. It is kept apart from
    /// the piece, which names it only where [`register`] finds a use.
    pub(super) fn struct_constant_forms(&mut self, piece: &mut Piece) {
        for ty in std::mem::take(&mut piece.constants.made).into_values() {
            let outer = std::mem::take(&mut self.piece);
            let schema = self.temporal_schema_of(&ty);
            let notes = SchemaNotes::replace(&mut self.piece, SchemaNotes::default());
            self.piece = outer;
            if let Some(schema) = schema {
                let children = self.constant_parents(&ty).unwrap_or_default();
                piece.constants.forms.push(Form {
                    ty,
                    schema,
                    notes,
                    children,
                });
            }
        }
    }
}

/// Has each piece register the structs it makes that inherit from an abstract
/// struct that the program wires as a constant.
pub(crate) fn register(program: &Program, written: &mut [Written]) {
    let mut parents = BTreeSet::new();
    for piece in written.iter_mut().flat_map(pieces) {
        parents.append(&mut piece.constants.parents);
    }
    if parents.is_empty() {
        return;
    }
    // A selected descendant may itself contain abstract fields. Follow
    // only registrations reached from a constant that is actually wired.
    loop {
        let before = parents.len();
        for piece in written.iter_mut().flat_map(pieces) {
            for form in &piece.constants.forms {
                if !form.children.is_empty()
                    && hgl_lower::types::applied_ancestors(program, &form.ty)
                        .filter_map(|parent| parent.identity())
                        .any(|parent| parents.contains(&parent))
                {
                    parents.extend(form.children.iter().cloned());
                }
            }
        }
        if parents.len() == before {
            break;
        }
    }
    for piece in written.iter_mut().flat_map(pieces) {
        for form in std::mem::take(&mut piece.constants.forms) {
            if hgl_lower::types::applied_ancestors(program, &form.ty)
                .filter_map(|parent| parent.identity())
                .any(|parent| parents.contains(&parent))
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
