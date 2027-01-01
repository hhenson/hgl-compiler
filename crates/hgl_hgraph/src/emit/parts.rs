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

use hgl_analyser::{Program, Type};
use hgl_lower::nodes::When;
use hgl_lower::types::{fixed_list_size, nullable_children};

use super::Emitter;
use super::forms::Family;
use super::nullables::holds_part;
use super::structs::has_parts;

/// The family of the evaluations of results with parts. It writes nothing else of
/// them: their forms are the `structs`, `lists` and `nullables` families'.
pub(super) struct Parts;

/// True where one evaluation can hold its writes of a result of `ty` and give
/// hgraph their net change (TIME-7). A growing list, a window, and what has one
/// in it at any depth, still publish each write as it is made (#2026, A4). Any
/// other part is one endpoint, a distinct delta among them (TYPE-16b), or has
/// parts or keys of its own.
pub(super) fn holds_writes(program: &Program, ty: &Type) -> bool {
    !holds_part(
        program,
        ty,
        &|part| match part {
            Type::RollingWindow { .. } => true,
            Type::List { size, .. } => fixed_list_size(size.as_ref()).is_none(),
            _ => false,
        },
        &mut Vec::new(),
    )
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
