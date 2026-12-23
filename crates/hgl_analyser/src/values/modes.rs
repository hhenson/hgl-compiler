//! The switched modes, read positions and probes used by the typing pass.

use crate::body::Site;
use hgl_diagnostics::Location;

use super::Typer;
use crate::hir::Hook;

/// The declaration whose initializer is being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Initializer {
    /// A node or source `state` declaration (TIME-5).
    State,
    /// A node `cache` declaration (TIME-1).
    Cache,
}

/// A place that takes a capture whole (ERR-7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CapturePlace {
    /// The initializer of a `let` that writes no type, or a statement that
    /// drops the call: only the `capture(...)` itself stands here.
    Call(Location),
    /// What a field is read from: the call, or the name a `let` gave it.
    Projected(Location),
}

impl CapturePlace {
    pub(super) fn at(self) -> Location {
        match self {
            Self::Call(at) | Self::Projected(at) => at,
        }
    }
}

/// The modes a reader carries through a body and its nested readings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Modes {
    /// In composition, temporal parameters are connections (FN-3).
    pub(super) graph: bool,
    /// Value code selecting among all operator candidates (GEN-5, TST-3, UNIT-14).
    pub(super) value_code: bool,
    /// The statements of a source that can yield (SOURCE-1).
    pub(super) generating: bool,

    /// The current node hook or the start context of an application store.
    pub(super) hook: Option<Hook>,
    /// The current node or source initializer.
    pub(super) initializer: Option<Initializer>,
    /// The pending call of an `eval`. The call consumes this before reading its arguments (TST-5).
    pub(super) evaluating: bool,
    /// The cold operand of `type(...)` asks for declared types (TYPE-18).
    pub(super) type_query: bool,
    /// The root of a child endpoint being named, such as `parts` in `valid(parts[1])` (TIME-9).
    pub(super) naming: Option<Location>,
    /// The place read to diagnose a value given to a `ref` result (FN-16).
    pub(super) designating: Option<Location>,
    /// The inferred initializer holding a child without reading its payload (ERR-14).
    pub(super) binding_child: Option<Location>,
    /// Where an anonymous function stands that is not reported as a value:
    /// one a `let` or a `var` with no written type holds, or an operand
    /// whose place is not known (FN-7, FN-17).
    pub(super) holding_function: Option<Location>,
    /// Where a capture may stand whole (ERR-7).
    pub(super) holding_capture: Option<CapturePlace>,
    /// The argument of `capture` that names the callable, omitted from its argument list (ERR-7).
    pub(super) callable: Option<Site>,
    /// An `expect` line's condition, which is no hook (FN-20): a `ref`
    /// parameter of a node has no value to read there.
    pub(super) expecting: bool,
    /// Depth of blocks and conditionals whose results are used (SOURCE-4).
    pub(super) valued: u32,

    /// Suppresses nested scalar-flow retries during a Boolean category probe (EXPR-6).
    pub(super) probing_logic: bool,
    /// Reads a parameter or local as a member of its stated membership (GEN-3, GEN-7).
    pub(super) trying_member: bool,
    /// Reads dependencies from both arms of a parameter default (UNIT-8).
    pub(super) lexical_default_dependencies: bool,
    /// Reads the defaults of a declaration's parameters, which are no part
    /// of its body (GEN-7).
    pub(super) default: bool,
    /// Private selection read of a partially known generic default (GEN-7).
    pub(super) reporting_default_slots: bool,
    /// Reads a named callback whose structural part check waits (OPS-2):
    /// under a candidate's template to rank the candidates (GEN-5), where
    /// the selected candidate's callback is checked; or against a
    /// reflected template before the call's shared packs settle (GEN-17),
    /// where it is checked once they have, if the call reported nothing.
    pub(super) defer_parts: bool,
}

impl Modes {
    /// Takes the pending eval position so only the target call sees it (TST-5).
    pub(super) fn take_eval(&mut self) -> bool {
        std::mem::take(&mut self.evaluating)
    }

    /// Reads what follows as value code, outside a graph: what a `bind`
    /// writes (SVC-11 item 4).
    pub(super) fn enter_value_code(&mut self) {
        self.graph = false;
        self.value_code = true;
    }
}

/// Owns the mutable reader until the saved position has been restored.
struct PositionGuard<'read, 'a, T> {
    typer: &'read mut Typer<'a>,
    field: fn(&mut Modes) -> &mut T,
    saved: T,
}

impl<T> Drop for PositionGuard<'_, '_, T> {
    fn drop(&mut self) {
        std::mem::swap((self.field)(&mut self.typer.modes), &mut self.saved);
    }
}

impl Typer<'_> {
    /// Reads with one temporary position. The guard restores the previous
    /// position when it leaves scope, including during unwinding.
    #[inline]
    pub(super) fn with_position<T, R>(
        &mut self,
        field: fn(&mut Modes) -> &mut T,
        position: T,
        read: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let saved = std::mem::replace(field(&mut self.modes), position);
        let guard = PositionGuard {
            typer: self,
            field,
            saved,
        };
        // Reborrow the reader for the call so the guard still owns it on exit.
        read(&mut *guard.typer)
    }

    /// Reads a cold operand outside any hook or initializer (TYPE-18).
    pub(super) fn in_type_query<R>(&mut self, read: impl FnOnce(&mut Self) -> R) -> R {
        self.with_position(
            |modes| &mut modes.type_query,
            true,
            |typer| {
                typer.with_position(
                    |modes| &mut modes.hook,
                    None,
                    |typer| typer.with_position(|modes| &mut modes.initializer, None, read),
                )
            },
        )
    }
}
