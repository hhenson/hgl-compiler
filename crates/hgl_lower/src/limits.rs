//! The limits of lowering: how much a program may ask it to write out.
//!
//! They are the compiler's and not the language's (FN-17, CTRL-5). The
//! caller of lowering gives them to [`Lowered::of`](crate::Lowered::of) or
//! [`check`], and a transpiler reads them from
//! [`Lowered::limits`](crate::Lowered::limits). [`Limits::default`] has the
//! values of a command that is given none.

use hgl_analyser::{CallableLimits, Program};
use hgl_diagnostics::Diagnostics;

/// How much lowering writes out for one program.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// FN-17: bounds the copies per request and across the pass, their
    /// nesting, and how many deeper requests a declaration can make along
    /// one request chain.
    pub callable: CallableLimits,
    /// CTRL-5: the passes of loops that return that one graph may hold. Each
    /// is a selection in the one before it, so a flat range in the source
    /// makes calls as deep as it is long. The same limit separately bounds
    /// extra copies of continuations per graph (CTRL-14).
    pub returning_passes: usize,
}

impl Limits {
    /// The values of a command that is given none. They are written here alone.
    pub const DEFAULT: Self = Self {
        callable: CallableLimits {
            size: 200_000,
            total: 2_000_000,
            depth: 512,
            growth: 64,
        },
        returning_passes: 128,
    };
}

impl Default for Limits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Checks graph call statements (ERR-10) and the meshes that each application
/// calls (MESH-10), and admits each run (SVC-11), for a tool that checks a
/// program and writes none.
pub fn check(program: &Program, limits: &Limits, diagnostics: &mut Diagnostics) {
    if program.application_views.is_empty() {
        crate::graph_plans(program, limits, diagnostics);
    } else {
        for view in &program.application_views {
            crate::in_view(diagnostics, |local| check(view, limits, local));
        }
    }
}
