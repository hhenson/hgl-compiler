//! What a hook may do with a temporal input that is not read as a plain
//! value: whether a local is one, whether it is an endpoint marked `ref`,
//! and the reports of a read neither takes (FN-16, TIME-5). Part of the
//! typing pass ([`super`]); the readers of children, members, endpoints and
//! hooks ask here.

use hgl_diagnostics::{Category, Location};

use super::Typer;
use crate::hir::{Hook, LocalId};
use crate::types::Type;
use crate::{codes, error};

/// What a read of an endpoint whose value is not read reads (FN-16):
/// its value, its `delta_value`, or a window's `removed_value`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum RefRead {
    /// Its value.
    Value,
    /// Its `delta_value`.
    Delta,
    /// A window's `removed_value`.
    Removed,
}

impl<'a> Typer<'a> {
    /// FN-12, FN-20: hooks and node conditions read a temporal input or
    /// output as its payload. A deferred query must capture that same read.
    pub(super) fn reads_payload(&self, local: LocalId) -> bool {
        (self.modes.hook().is_some() || self.modes.query_payload() || self.node_condition())
            && (self.is_temporal_input(local) || Some(local) == self.flow.out())
    }

    /// True when `local` is a temporal input of a temporal function. A `let`
    /// that holds an entry of a pack of them is that input (ERR-14, FN-19).
    pub(super) fn is_temporal_input(&self, local: LocalId) -> bool {
        self.env
            .signature
            .parameters
            .get(self.entry_pack(local).unwrap_or(local))
            .is_some_and(|parameter| {
                !parameter.constant && !matches!(parameter.ty, Type::Function(_))
            })
    }

    /// True when `local` is a temporal parameter of the node marked `ref`
    /// (FN-16): an endpoint, "not a value".
    pub(super) fn is_reference(&self, local: LocalId) -> bool {
        self.env
            .signature
            .parameters
            .get(self.entry_pack(local).unwrap_or(local))
            .is_some_and(|parameter| !parameter.constant && parameter.reference)
    }

    /// True when `local` is an endpoint whose value is not read: a `ref`
    /// parameter, or `out` of a `ref` result. FN-16, proposed:
    /// "otherwise `out` of a `ref` result is as a `ref` parameter is".
    pub(super) fn designates(&self, local: LocalId) -> bool {
        self.is_reference(local) || (Some(local) == self.flow.out() && self.env.signature.reference)
    }

    /// Reports, at `at`, a read in a hook of `local`, an endpoint whose
    /// value is not read (`designates`): of its value, its
    /// `delta_value` or its `removed_value`, as `read` says; `child` is
    /// the child of it read, as written, where one is. FN-16: "A read of
    /// the value or of the `delta_value` of one rejects when the program
    /// is compiled ... That read rejects with the code `ref.read`", and
    /// "`removed_value` (TYPE-11) of a window that is a child of a `ref`
    /// parameter ... is set aside as `delta_value` is: a read of it there
    /// rejects with `ref.read`". A read of the cycle in `start` has been
    /// reported as one of the lifecycle (TIME-5, TIME-7), and is not again.
    pub(super) fn ref_read(
        &mut self,
        local: LocalId,
        child: Option<&str>,
        read: RefRead,
        at: Location,
    ) {
        if read != RefRead::Value && self.modes.hook() == Some(Hook::Start) {
            return;
        }
        let name = &self.flow.locals()[local].name;
        let what = if self.is_reference(local) {
            format!("the `ref` parameter `{name}`")
        } else {
            "`out` of a `ref` result".to_string()
        };
        let read = match read {
            RefRead::Value => "value",
            RefRead::Delta => "`delta_value`",
            RefRead::Removed => "`removed_value`",
        };
        let message = match child {
            Some(child) => {
                format!("`{child}` is a child of {what}, an endpoint whose {read} is not read")
            }
            None if self.is_reference(local) => {
                format!("`{name}` is a `ref` parameter, an endpoint whose {read} is not read")
            }
            None => format!("`out` is a `ref` result, an endpoint whose {read} is not read"),
        };
        self.results.diagnostics.emit(
            error(Category::Phase, codes::REF_READ, at, message, "FN-16").with_note(format!(
                "the endpoint operations take it, `valid({name})`, and a `return` to a `ref` \
                 result designates it"
            )),
        );
    }

    /// Reports a use of the node's output where TIME-7 has none: "`out`
    /// is read in a `when` and in `stop`, and written only in a `when`:
    /// `start` neither reads nor writes it".
    pub(super) fn out_lifecycle(&mut self, at: Location, message: String) {
        self.results.diagnostics.emit(
            error(Category::Phase, codes::OUT_LIFECYCLE, at, message, "TIME-7").with_note(
                "a node that publishes when the graph starts schedules itself in `start` and \
                 writes in its first scheduled evaluation",
            ),
        );
    }

    /// Reports a temporal input used in `start` (TIME-5): "`start`
    /// reads no temporal input and gives none to an endpoint operation:
    /// it runs before any has a value."
    pub(super) fn input_lifecycle(&mut self, at: Location, name: &str) {
        self.results.diagnostics.emit(
            error(
                Category::Phase,
                codes::INPUT_LIFECYCLE,
                at,
                format!("`{name}` is a temporal input, and `start` runs before any has a value"),
                "TIME-5",
            )
            .with_note("a `when` reads it, and `stop` under a guard: `if valid(input) { ... }`"),
        );
    }
}

impl<'a> Typer<'a> {
    /// Reports each connection of `signal` at its place that would have
    /// decided the type parameter of the field named with it (TYPE-5).
    #[inline(never)]
    pub(super) fn signal_fields(&mut self, fields: Vec<(Location, &str)>) {
        for (at, field) in fields {
            let what = format!("the type of the field `{field}`");
            self.signal_position(at, &what, "TYPE-5");
        }
    }

    /// TYPE-12: "a signal is part of no other type". Reports the
    /// connection of `signal` at `at`, which would be `what`, where
    /// nothing else says what type that is (EXPR-8, EXPR-9, TYPE-5).
    #[inline(never)]
    pub(super) fn signal_position(&mut self, at: Location, what: &str, rule: &'static str) {
        self.results.diagnostics.emit(
            error(
                Category::Type,
                codes::SIGNAL_POSITION,
                at,
                format!("this is a `signal`, and would be {what}"),
                rule,
            )
            .with_note("a `signal` is the whole type of an input, and part of no other type"),
        );
    }
}
