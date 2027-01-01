//! Rust for the `state` and the `cache` cells of a node (TIME-5, TIME-6): fields of its
//! piece, which the engine makes at every start of the node. Part of the writer of nodes.
//!
//! ```text
//! state seen: list<i64> = []      a field `seen: Vec<i64>`, and in `init`:
//!                                 let seen: Vec<i64> = Vec::new();
//! seen                            self.seen.clone()
//! ```
//!
//! A cell holds an ordinary value in the form that a local of its type has (`repr`), so a
//! hook reads and writes it as it does a `var`. That of a nullable which has no first value
//! starts as null.

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_analyser::hir::LocalId;
use hgl_lower::nodes::{Cell, Kept, Role};

use super::Writer;
use super::repr::Repr;

/// The Rust of a node's cells, the fields of its piece.
#[derive(Default)]
pub(super) struct Cells {
    /// Each with its type.
    pub(super) fields: String,
    /// The statements that bind the first value of each, in written order.
    pub(super) first: String,
    /// The names that these bind.
    pub(super) names: String,
}

impl Writer<'_> {
    /// What is expected of the first value of `cell`, and the Rust type of its field.
    /// `None` for a cell that is not written: one of a type with no form, one that holds a
    /// change, and one with no first value, which only a null can stand for.
    fn cell_form(&self, cell: &Cell) -> Option<(Option<Repr>, String)> {
        let form = self.local_form(&cell.ty)?;
        let first = cell.initial.is_some() || matches!(cell.ty, Type::Nullable(_));
        let held = !matches!(form.0, Some(Repr::Delta(_) | Repr::Checked(_)));
        (first && held).then_some(form)
    }

    /// Declines each cell that is not written.
    pub(super) fn refuse_cells(&mut self) {
        for cell in &self.node.expect("node context").cells {
            if self.cell_form(cell).is_some() {
                continue;
            }
            let kind = match cell.kept {
                Kept::State => "state",
                Kept::Cache => "cache",
            };
            self.decline(
                cell.at,
                format_args!("the `{kind}` cell `{}`", self.bindings[cell.local].name),
            );
        }
    }

    /// TIME-5, TIME-6. A first value can read the cells before it.
    pub(super) fn cells(&mut self) -> Cells {
        let mut cells = Cells::default();
        self.starting = true;
        for cell in &self.node.expect("node context").cells {
            let Some((repr, ty)) = self.cell_form(cell) else {
                continue;
            };
            let from = match &cell.initial {
                Some(first) => self.fitted(first, repr.as_ref(), 3),
                None => "None".to_owned(),
            };
            let name = &self.locals[cell.local];
            let _ = write!(cells.fields, " {name}: {ty},");
            let _ = write!(cells.names, " {name},");
            let _ = writeln!(cells.first, "            let {name}: {ty} = {from};");
        }
        self.starting = false;
        for text in [&mut cells.fields, &mut cells.names] {
            if !text.is_empty() {
                text.push(' ');
            }
        }
        cells
    }

    /// Whether `local` holds an ordinary value that the node can change: a local of a hook
    /// or a cell.
    pub(super) fn plain(&self, local: LocalId) -> bool {
        matches!(self.bindings[local].role, Role::Plain | Role::Cell)
    }

    /// What names the ordinary value `local`: a cell is a field of the piece.
    pub(super) fn name(&self, local: LocalId) -> String {
        let name = &self.locals[local];
        if self.bindings[local].role == Role::Cell && !self.starting {
            format!("self.{name}")
        } else {
            name.clone()
        }
    }
}
