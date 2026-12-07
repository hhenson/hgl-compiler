//! The body kind, read positions and probes used by the typing pass.

use hgl_diagnostics::Location;
use hgl_parser::SyntaxNode;

use super::Typer;
use crate::hir::Hook;

/// The body kind chosen when a reader starts a test or an application store.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum BodyKind {
    /// A reader outside a test block or application store.
    #[default]
    Ordinary,
    /// A named simulation test (TST-3).
    Test,
    /// A named test that may also use `run` and inject `run_config` (TST-17).
    IntegrationTest,
    /// The statements before an application's run (UNIT-14).
    ApplicationStore,
}

/// The declaration whose initializer is being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Initializer {
    /// A node or source `state` declaration (TIME-5).
    State,
    /// A node `cache` declaration (TIME-1).
    Cache,
}

/// The modes a reader carries through a body and its nested readings.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Modes {
    /// The body kind, which is fixed even while reading a nested expression.
    pub(super) body: BodyKind,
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
    /// The argument of `capture` that names the callable, omitted from its argument list (ERR-7).
    pub(super) callable: Option<SyntaxNode>,
    /// Depth of blocks and conditionals whose results are used (SOURCE-4).
    pub(super) valued: u32,

    /// Suppresses nested scalar-flow retries during a Boolean category probe (EXPR-6).
    pub(super) probing_logic: bool,
    /// Reads a parameter or local as a member of its stated membership (GEN-3, GEN-7).
    pub(super) trying_member: bool,
    /// Reads dependencies from both arms of a parameter default (UNIT-8).
    pub(super) lexical_default_dependencies: bool,
}

impl Modes {
    /// Whether the reader is in a named test of either kind (TST-3).
    pub(super) fn testing(&self) -> bool {
        matches!(self.body, BodyKind::Test | BodyKind::IntegrationTest)
    }

    /// Whether the reader is in an integration test (TST-17).
    pub(super) fn integration(&self) -> bool {
        self.body == BodyKind::IntegrationTest
    }

    /// Whether the reader is in the application store (UNIT-14).
    pub(super) fn applying(&self) -> bool {
        self.body == BodyKind::ApplicationStore
    }

    /// Takes the pending eval position so only the target call sees it (TST-5).
    pub(super) fn take_eval(&mut self) -> bool {
        std::mem::take(&mut self.evaluating)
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
