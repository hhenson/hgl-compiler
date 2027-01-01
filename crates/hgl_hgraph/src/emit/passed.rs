//! An input passed on (TIME-7): `return quote`, `out = rows[0]` or
//! `out.quote = quote`, where the place has the type of the endpoint named, or
//! the nullable of it. Part of the transpiler, the last stage.
//!
//! | HGL | C++ |
//! | --- | --- |
//! | `return quote`, `out = quote`, of an input, a child of one, or a name that a `let` or a `for` gives to either | `::hglrt::pass_on(out_, quote, where);` |
//! | `return prices` of a window, to a window (TYPE-11) | the same as of a part, with `arrival_.hold(given);` inside: the evaluation holds its one arrival |
//! | `out.quote = quote`, `out[key] = rows[0]` | `::hglrt::passed_on(quote, standing, [&](const auto& given) { ... });`, with the publication of the part inside |
//!
//! No value is read, so a struct with a field that has none yet passes on what it
//! has. Where the endpoint received nothing in the cycle neither writes: no
//! entry is added and no position is made.

use hgl_analyser::hir::{Expr, Hook};
use hgl_analyser::{Type, omission_removed};
use hgl_lower::endpoints::{named, passes_to};
use hgl_lower::nodes::child_root;

use super::Emitter;
use super::endpoints::declared_child;
use super::lists::fixed_list;
use super::nodes::{Kind, Role};
use super::nullables::with_parts;
use super::statements::Scope;
use super::windows::holds_window;
use crate::runtime;

/// An endpoint that a write passes on.
pub(super) struct Passed {
    /// Its hgraph view.
    pub(super) view: String,
    /// The reader's standing to the fixed list that it is, or is a part of, where
    /// the node observes that list (TIME-10).
    pub(super) taking: Option<String>,
}

impl Passed {
    /// The start of the statement that publishes the delta to a part of `out`, in
    /// which `given` names it. The caller closes it with `});`.
    pub(super) fn opened(&self, given: &str) -> String {
        let lib = runtime::NAMESPACE;
        let kept = format!("::{lib}::detail::taking::kept");
        let taking = self.taking.as_ref().unwrap_or(&kept);
        format!(
            "::{lib}::passed_on({}, {taking}, [&](const auto& {given}) {{",
            self.view
        )
    }
}

impl Emitter<'_> {
    /// The endpoint that `value` names, where a write of it to a place of type
    /// `place` passes it on. `None` where the write is of a value.
    pub(super) fn passed_on(
        &mut self,
        scope: &mut Scope,
        value: &Expr,
        place: &Type,
    ) -> Option<Passed> {
        let value = named(value);
        let place = omission_removed(self.program, place);
        // TIME-9a.3: the name that a loop binds to a child, or a part of one.
        let shown = value
            .place_root()
            .local_read()
            .is_some_and(|local| scope.shown.contains(&local));
        let from = if shown {
            value.ty.clone()
        } else {
            let bound = &self.temporal.as_ref()?.bound_roots;
            let root = child_root(value, bound)?;
            if self.role(root) != Role::Input || self.input_reader(root).is_some() {
                return None;
            }
            omission_removed(self.program, &declared_child(self, scope, value)?).clone()
        };
        if !passes_to(&from, place) || !self.takes_delta(&from, place) {
            return None;
        }
        let passes = match self.kind()? {
            Kind::Hook(Hook::When) => true,
            // FN-11: a lifted call takes its arguments whole. These have no whole
            // value to publish again, or one that would replace a window's samples.
            Kind::Lifted => {
                value.local_read().is_some()
                    && (fixed_list(&from)
                        || self.keeps_given(&from)
                        || holds_window(self.program, &from))
            }
            _ => false,
        };
        if !passes {
            return None;
        }
        let view = if shown {
            self.shown_view(scope, value)?
        } else {
            // TIME-9: a null on the way leaves the child with no delta.
            self.asked_endpoint_view(scope, value)?
        };
        scope.read = true;
        scope.acted = true;
        Some(Passed {
            view,
            taking: self
                .observation_of(value)
                .map(|observed| format!("::{}::fn_taking({observed})", runtime::NAMESPACE)),
        })
    }

    /// Whether the target writes both types, and an output of `place` as one that
    /// takes the delta of `from`. A nullable that it holds as one value takes that
    /// of the same nullable alone (TIME-9a).
    fn takes_delta(&mut self, from: &Type, place: &Type) -> bool {
        (from == place || with_parts(self, place))
            && self.temporal_schema_of(from).is_some()
            && self.temporal_schema_of(place).is_some()
    }
}
