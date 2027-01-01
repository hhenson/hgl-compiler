//! Writes an `if` or a `switch` over a connection that has more than one result (CTRL-4,
//! CTRL-14): each `var` that its branches assign, and the value of the expression. Part of
//! the hgl-rust transpiler.
//!
//! ```text
//! if on { a = x            let given_results = wiring.if_else(.., |wiring| { .. a, b .. }, ..);
//!     b = y }              a = given_results.first;
//!                          b = given_results.rest.first;
//! ```
//!
//! The selection gives all of them as one composite, whose parts tick apart (TYPE-5). So
//! the branch runs once, a result that it does not publish is no tick, and one that the
//! new branch gives no value loses the one it had (CTRL-13).

use std::fmt::Write as _;

use hgl_analyser::Type;
use hgl_diagnostics::Location;
use hgl_lower::selection::Selection;
use hgl_lower::wire::Operand;

use super::structs::struct_of;
use super::{Writer, indent};
use crate::composites::{member, together};

/// The name of what the selection gives.
const RESULTS: &str = "given_results";

impl Writer<'_> {
    /// The statements of `selection`, whose results are of the types `results`. None of
    /// them is what the graph returns: after that nothing is assigned.
    pub(super) fn several(
        &mut self,
        selection: &Selection,
        results: &[Type],
        depth: usize,
    ) -> String {
        let key = self.operand(&selection.key, selection.key_at);
        let mut text = self.noted(depth);
        let made = self.host(selection, results, None, &key, depth);
        let _ = writeln!(text, "{}let {RESULTS} = {made};", indent(depth));
        for (place, (gives, ty)) in selection.gives.iter().zip(results).enumerate() {
            let part = format!("{RESULTS}{}", member(place));
            let part = self.joined(&part, ty, selection.at);
            let part = self.housed(Some(gives), part);
            text.push_str(&self.placed(Some(gives), false, &part, depth, false));
        }
        text.push_str(&self.checked(depth));
        text
    }

    /// What a branch gives of its `sources`, one for each of `results`: a struct as the
    /// wires of its fields, where a null has fields that never tick (TIME-9).
    pub(super) fn parted(&mut self, sources: &[Operand], results: &[Type], at: Location) -> String {
        let mut parts = Vec::with_capacity(sources.len());
        for (source, ty) in sources.iter().zip(results) {
            let source = self.operand(source, at);
            parts.push(if struct_of(ty).is_some() {
                let silent = self.silent_struct(ty, at);
                let fields = self.apart("whole", ty);
                format!("{{ let whole = {source}.or_silent(|| {silent}); {fields} }}")
            } else {
                source
            });
        }
        together(parts.into_iter())
    }
}
