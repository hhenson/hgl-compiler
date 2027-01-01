//! The traces of a list that grows in a test, and what is recorded of one (TST-5, TYPE-16).
//! Part of the hgl-rust transpiler, beside `test_body`, which writes the other traces.
//!
//! ```text
//! [1, 2]                                         ListEdit::Whole(vec![1, 2])
//! delta<list<i64>>(updated: {1: 5}, size_modified: 2)
//!                                                ListEdit::Delta(ListDelta { .. })
//! ```

use hgl_analyser::hir::{Cell, Expr};
use hgl_lower::runs::{Replayed, Trace};
use hgl_lower::simple::{self, Positions};

use super::Writer;
use crate::collections::PATH;

/// The Rust type of what a test records of such a list, whose elements are `element`s.
pub(super) fn record(element: &str) -> String {
    format!("{PATH}::ListRecord<{element}>")
}

impl Writer<'_> {
    /// CEVAL-1. The source that publishes a trace of such a list.
    pub(super) fn list_replay(&mut self, replayed: &Replayed, element: &str, start: i64) -> String {
        let Trace::Cells(cells) = &replayed.trace else {
            self.decline(replayed.at, "a trace that is not written out");
            return String::new();
        };
        let cells = self.list_cells(cells, start);
        format!("wiring.replay_list::<{element}>(vec![{cells}])")
    }

    /// The cells of such a trace that publish, each with its time: to be published, or to
    /// be compared with what was.
    pub(super) fn list_cells(&mut self, cells: &[Cell], start: i64) -> String {
        let mut written = Vec::new();
        for (place, cell) in (0..).zip(cells) {
            let Some(published) = &cell.value else {
                continue;
            };
            let Some(time) = self.cell_time(cell, place, start) else {
                continue;
            };
            let Some(positions) = simple::positions(published) else {
                self.decline(published.at, "a cell of a trace that is no literal");
                continue;
            };
            let edit = self.list_edit(positions);
            written.push(format!("({time}, {edit})"));
        }
        written.join(", ")
    }

    fn list_edit(&mut self, positions: Positions<'_>) -> String {
        let (updated, removed, size) = match positions {
            Positions::Whole(elements) => {
                return format!("{PATH}::ListEdit::Whole({})", self.literals(elements));
            }
            Positions::Delta {
                updated,
                removed,
                size,
            } => (updated, removed, size),
        };
        let updated: Vec<_> = updated
            .into_iter()
            .map(|(at, element)| {
                let at = self.held_literal(at);
                format!("({at}, {})", self.held_literal(element))
            })
            .collect();
        let removed = self.literals(removed);
        let size = match size {
            Some(size) => format!("Some({})", self.held_literal(size)),
            None => "None".to_owned(),
        };
        format!(
            "{PATH}::ListEdit::Delta({PATH}::ListDelta {{ updated: vec![{}], removed: {removed}, \
             size_modified: {size} }})",
            updated.join(", ")
        )
    }

    fn literals(&mut self, values: Vec<&Expr>) -> String {
        let values = values.into_iter().map(|value| self.held_literal(value));
        format!("vec![{}]", values.collect::<Vec<_>>().join(", "))
    }
}
