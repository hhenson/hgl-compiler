//! Rust for what value code reads of the change of a struct, a tuple or a fixed list of
//! scalars (TYPE-16c, TYPE-16i), as the `updated` of a dictionary of them has one for each
//! key. The engine keeps what became of each part in the place of that part:
//!
//! ```text
//! change.bid              change.first.update()                    f64?
//! change.updated[1]       the same of a tuple, each position in its place
//! change.updated          of a list: each position that was given, with its value
//! change.removed          lost::<P>(&change): the names of the fields, or the positions
//! ```

use hgl_analyser::{NamedKind, Type};
use hgl_diagnostics::Location;
use hgl_lower::code::{Changes, Value};
use hgl_lower::types::fields_of;

use super::Writer;
use crate::composites::{PATH, Shape, member, together};
use crate::graphs::STR;

impl Writer<'_> {
    /// The value that the change `of` of a struct gives the field at `place`, null where
    /// it gives none.
    pub(super) fn moved_field(&mut self, of: &Value, place: usize, depth: usize) -> String {
        format!("{}{}.update()", self.held_value(of, depth), member(place))
    }

    /// The property `property` of `of`, the change of what has the shape `shape`.
    pub(super) fn moved_property(
        &mut self,
        of: &Value,
        (shape, property): (&Shape, Changes),
        at: Location,
        depth: usize,
    ) -> String {
        let held = self.held_value(of, depth);
        match (shape, property) {
            (Shape::Members(members), Changes::Given) => {
                let places = 0..members.len();
                let parts = places.map(|place| format!("temp3{}.update()", member(place)));
                format!("{{ let temp3 = &{held}; {} }}", together(parts))
            }
            (Shape::List(..), Changes::Given) => format!(
                "{held}.0.iter().enumerate().filter_map(|(temp5, temp6)| \
                 Some((temp5 as i64, temp6.update()?))).collect::<::hgl_engine::collections::Entries<_, _>>()"
            ),
            (_, Changes::Removed) => {
                let (ty, place) = match self.field_names(&of.ty) {
                    Some(names) => (STR, format!("{STR}::from({names:?}[temp5])")),
                    None => ("i64", "temp5 as i64".to_owned()),
                };
                format!(
                    "{PATH}::lost::<{}>(&{held}).into_iter().map(|temp5| {place})\
                     .collect::<::hgl_engine::collections::Members<{ty}>>()",
                    shape.places()
                )
            }
            // TYPE-16e. A fixed list never changes its size.
            (Shape::List(..), Changes::Size) => format!("{{ let _ = &{held}; None::<i64> }}"),
            (Shape::Leaf(_) | Shape::Nullable(_) | Shape::Rolling(..), _) | (_, Changes::Size) => {
                self.missing(at, "a property of the change of a scalar")
            }
        }
    }

    /// The names of the fields of the struct that `change` is a change of.
    fn field_names(&self, change: &Type) -> Option<Vec<String>> {
        let Type::Delta(of) = change else {
            return None;
        };
        let Type::Named {
            kind: NamedKind::Struct,
            ..
        } = &**of
        else {
            return None;
        };
        let fields = fields_of(self.lowered.program, of)?.into_iter();
        Some(fields.map(|(field, _)| field.name.clone()).collect())
    }
}
