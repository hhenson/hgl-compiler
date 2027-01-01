//! The evaluation of a node whose result has parts: a struct, a tuple, a fixed
//! list, or a nullable of one of these or of a collection (TIME-7, END-5). Part
//! of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | Handlers that can write such an `out`, or parts of it, more than once in one evaluation | `::hglrt::PartsEvaluation`, whose place stands for `out_` in them: it holds the writes of each part, gives a read of `out` or of a part what they have made, and gives hgraph each part once when they have ended |
//!
//! No statement is written differently for it: the library's places take what
//! hgraph's views take (`hglrt/part_writes.h`). A node that writes once has none
//! and publishes at the write. The design is in `docs/design/delta-builder.md`.
//!
//! [`holds_writes`] says which results an evaluation can hold, a dictionary whose
//! entries have parts among them, whose evaluation is the `keyed` family's.

use hgl_analyser::{NamedKind, Program, Type};
use hgl_lower::nodes::When;
use hgl_lower::types::{fields_of, fixed_list_size, nullable_children};

use super::Emitter;
use super::forms::Family;
use super::keyed::id;
use super::structs::has_parts;

/// The family of the evaluations of results with parts. It writes nothing else of
/// them: their forms are the `structs`, `lists` and `nullables` families'.
pub(super) struct Parts;

/// True where one evaluation can hold its writes of a result of `ty` and give
/// hgraph their net change (TIME-7). A growing list, a window, and what has one
/// in it at any depth, still publish each write as it is made (#2026, A4).
pub(super) fn holds_writes(program: &Program, ty: &Type) -> bool {
    fn within(program: &Program, ty: &Type, seen: &mut Vec<Type>) -> bool {
        match ty.omission_removed() {
            Type::Scalar(_)
            | Type::Atomic(_)
            | Type::Set(_)
            | Type::Error
            | Type::Result { .. }
            | Type::Named {
                kind: NamedKind::Enum | NamedKind::Native,
                ..
            } => true,
            Type::Dict { value, .. } => within(program, value, seen),
            // TYPE-9: one whose V has no children is one endpoint.
            Type::Nullable(inner) => {
                !nullable_children(program, inner) || within(program, inner, seen)
            }
            Type::Tuple(positions) => positions.iter().all(|part| within(program, part, seen)),
            Type::List { element, size } => {
                fixed_list_size(size.as_ref()).is_some() && within(program, element, seen)
            }
            ty if id(program, ty) => true,
            ty @ Type::Named {
                kind: NamedKind::Struct,
                ..
            } if !seen.contains(ty) => {
                seen.push(ty.clone());
                let held = fields_of(program, ty).is_some_and(|fields| {
                    fields.iter().all(|(_, part)| within(program, part, seen))
                });
                seen.pop();
                held
            }
            _ => false,
        }
    }
    within(program, ty, &mut Vec::new())
}

impl Family for Parts {
    // TIME-7, END-5: one net change, given when the handlers have ended, before a
    // failure is passed on (ERR-8).
    fn evaluation(
        &self,
        emitter: &mut Emitter<'_>,
        ty: &Type,
        _selected: &[When<'_>],
        handlers: &str,
    ) -> Option<String> {
        let parted = match ty {
            Type::Nullable(inner) => nullable_children(emitter.program, inner),
            Type::List { size, .. } => fixed_list_size(size.as_ref()).is_some(),
            _ => has_parts(emitter, ty),
        };
        (parted && holds_writes(emitter.program, ty)).then_some(())?;
        emitter
            .temporal
            .as_ref()?
            .staged_handlers("Parts", "parts", handlers)
    }
}
