//! The evaluation of a node whose result has parts: a struct, a tuple, a list, or a
//! nullable of one of these or of a collection (TIME-7, END-5). Part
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
//! A dictionary whose entries have parts is the `keyed` family's, and a window that is
//! the whole result the `windows` family's.

use hgl_analyser::Type;
use hgl_lower::nodes::When;
use hgl_lower::types::has_members;

use super::Emitter;
use super::forms::Family;
use super::structs::has_parts;

/// The family of the evaluations of results with parts. It writes nothing else of
/// them: their forms are the `structs`, `lists` and `nullables` families'.
pub(super) struct Parts;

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
            Type::Nullable(inner) => has_members(inner),
            Type::List { .. } => true,
            _ => has_parts(emitter, ty),
        };
        parted.then_some(())?;
        emitter
            .temporal
            .as_ref()?
            .staged_handlers("Parts", "parts", handlers)
    }
}
