//! The traces of a list that grows in a test (TST-5, TYPE-16).
//! Part of the hgl-rust transpiler, beside `test_body`, which writes the other traces.
//!
//! ```text
//! [1, 2]                                         ListEdit::Whole(vec![1, 2])
//! delta<list<i64>>(updated: {1: 5}, size_modified: 2)
//!                                                ListEdit::Delta(ListDelta { .. })
//! ```

use hgl_analyser::hir::{Cell, Expr};
use hgl_analyser::{Scalar, Type};
use hgl_lower::runs::{Replayed, Trace};
use hgl_lower::simple::{self, Positions};

use super::Writer;
use super::test_body::timed;
use crate::collections::PATH;

impl Writer<'_> {
    /// CEVAL-1. The source that publishes a trace of such a list.
    pub(super) fn list_replay(&mut self, replayed: &Replayed, element: &str, start: i64) -> String {
        let Trace::Cells(cells) = &replayed.trace else {
            self.decline(replayed.at, "a trace that is not written out");
            return String::new();
        };
        let cells = self.list_cells(cells, &replayed.ty, start);
        format!("wiring.replay_list::<{element}>(vec![{cells}])")
    }

    /// The cells of such a trace that publish, each with its time: to be published, or to
    /// be compared with what was. `ty` is the type of the list.
    pub(super) fn list_cells(&mut self, cells: &[Cell], ty: &Type, start: i64) -> String {
        let plain = crate::nodes::ordinary_type(self.lowered.program, ty);
        let cells = self.each_cell(
            (cells, plain.as_deref()),
            start,
            simple::positions,
            |writer, positions, _| writer.list_edit(positions),
            |_, whole| Some(format!("{PATH}::ListEdit::Whole({whole})")),
        );
        timed(&cells)
    }

    /// What one cell publishes that is written out.
    pub(super) fn list_edit(&mut self, positions: Positions<'_>) -> String {
        let (updated, removed, size, order) = match positions {
            Positions::Whole(elements) => {
                return format!("{PATH}::ListEdit::Whole({})", self.literals(&elements));
            }
            Positions::Delta {
                updated,
                removed,
                size,
                order,
            } => (updated, removed, size, order),
        };
        // EXPR-2. Each property is worked out where it is written.
        let [mut came, mut left] = ["vec![]", "vec![]"].map(str::to_owned);
        let mut resized = "None".to_owned();
        for property in order {
            match property {
                0 => {
                    let entries = updated.iter().map(|(at, element)| {
                        let at = self.held_literal(at);
                        format!("({at}, {})", self.held_literal(element))
                    });
                    came = format!("vec![{}]", entries.collect::<Vec<_>>().join(", "));
                }
                1 => left = self.literals(&removed),
                _ => {
                    if let Some(size) = &size {
                        // TYPE-14, TYPE-16c. `size_modified` takes `i64?`, so a
                        // nullable local or computed expression already has its `Option`.
                        let ty = Type::Nullable(Box::new(Type::Scalar(Scalar::I64)));
                        resized = match simple::nullable_payload(size) {
                            Some(plain) => self.nullable_of(&plain, &ty),
                            None => "None".to_owned(),
                        };
                    }
                }
            }
        }
        format!(
            "{PATH}::ListEdit::Delta({PATH}::ListDelta {{ updated: {came}, removed: {left}, \
             size_modified: {resized} }})"
        )
    }

    fn literals(&mut self, values: &[&Expr]) -> String {
        let values = values.iter().map(|value| self.held_literal(value));
        format!("vec![{}]", values.collect::<Vec<_>>().join(", "))
    }
}
