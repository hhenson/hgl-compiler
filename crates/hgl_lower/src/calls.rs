//! What a call gives what it does not write, as the language says it:
//! the default or the null a parameter left out takes, and a field's
//! default (UNIT-7, UNIT-8, TYPE-5). The analyser works these out
//! ([`hgl_analyser::call_inputs`]); a transpiler writes each call with
//! them. Values supplied in configuration braces keep their parameter
//! slots in the written order (FN-18, EXPR-10: `runtime_arguments`).
//! A keyed map's selected result carries the split dictionary's key type
//! (MAP-4: `keyed_map_call`). Whether a part runs statements of its own
//! (`changes`, EXPR-3) is lowering's, beside the analyser's `may_fail`.

pub use hgl_analyser::call_inputs::*;

use hgl_analyser::hir::{Expr, ExprKind};

/// True where evaluating `value` runs statements of its own, a block's
/// or a branch's, which may assign a local (EXPR-3). Such a value is
/// held first among the parts of a call or a run (EXPR-2).
pub fn changes(value: &Expr) -> bool {
    let mut found = false;
    value.walk(&mut |inner| {
        found |=
            matches!(&inner.kind, ExprKind::Block { statements, .. } if !statements.is_empty());
    });
    found
}
