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

use crate::optimise::{constant_with_bytes, reads_no_parameter};
use crate::wire::Operand;
use hgl_analyser::hir::{Callee, Expr, ExprKind, Stmt};
use hgl_analyser::{Detail, Program, Type};
use hgl_diagnostics::Location;

impl Operand {
    /// FN-1, TYPE-24: the type and place of an argument to a `const`
    /// parameter that needs constant evaluation for its `bytes`. A run
    /// input has already been evaluated where it was held.
    pub fn constant_configuration(&self, program: &Program) -> Option<(&Type, Location)> {
        let expr = match self {
            Operand::Value { value } => &value.value,
            Operand::Default { value, .. } => &value.value,
            _ => return None,
        };
        (configuration_with_bytes(program, expr) && reads_no_parameter(expr))
            .then_some((&expr.ty, expr.at))
    }
}

/// A literal collection or struct only makes what its entries and defaults
/// make. Keep plain configurations out of the constant evaluation scope.
fn configuration_with_bytes(program: &Program, value: &Expr) -> bool {
    let needs = |part: &Expr| configuration_with_bytes(program, part);
    match &value.kind {
        ExprKind::Tuple(items) | ExprKind::Sequence(items) => items.iter().any(needs),
        ExprKind::Pairs(items) => items.iter().any(|(key, value)| needs(key) || needs(value)),
        ExprKind::Error { message, code } => needs(message) || code.as_deref().is_some_and(needs),
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => {
            let Detail::Struct(read) = &program.modules[*module].details[*declaration] else {
                return true;
            };
            // TYPE-5: a field default can call a function that reads bytes.
            (arguments.len() < read.members.len()
                && read.members.iter().any(|field| field.has_default))
                || arguments.iter().any(|arg| needs(&arg.value))
        }
        ExprKind::Call {
            callee, arguments, ..
        } if let Some(result) = simple_result(program, callee) => {
            // Look through one body only, even if the helper calls itself.
            constant_with_bytes(program, result) || arguments.iter().any(|arg| needs(&arg.value))
        }
        _ => constant_with_bytes(program, value),
    }
}

/// A helper that evaluates just its return expression. Defaults and guards
/// have expressions of their own, and an instance can select different calls
/// (UNIT-8, FN-20, GEN-2).
fn simple_result<'a>(program: &'a Program, callee: &Callee) -> Option<&'a Expr> {
    let (module, index) = callee.declaration()?;
    let unit = &program.modules[module];
    let Detail::Callable(signature) = unit.details.get(index)? else {
        return None;
    };
    if !signature.generics.is_empty()
        || signature.parameters.iter().any(|p| p.has_default)
        || !unit.expectations.get(index)?.lines.is_empty()
    {
        return None;
    }
    let body = unit.bodies.get(index)?.as_ref()?;
    match body.statements.as_slice() {
        [Stmt::Return { value, .. }] => value.as_ref(),
        _ => None,
    }
}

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
