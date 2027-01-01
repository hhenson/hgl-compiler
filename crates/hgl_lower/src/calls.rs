//! What a call gives what it does not write, as the language says it:
//! the default or the null a parameter left out takes, and a field's
//! default (UNIT-7, UNIT-8, TYPE-5). The analyser works these out
//! ([`hgl_analyser::call_inputs`]); a transpiler writes each call with
//! them. Values supplied in configuration braces keep their parameter
//! slots in the written order (FN-18, EXPR-10: `runtime_arguments`).
//! A keyed map's selected result carries the split dictionary's key type
//! (MAP-4: `keyed_map_call`). Whether a part runs statements of its own
//! (`changes`, EXPR-3) or writes a place through a call (`changes_in_scope`,
//! FN-15) is lowering's, beside the analyser's `may_fail`.

pub use hgl_analyser::call_inputs::*;

use crate::optimise::{constant_with_bytes, reads_no_parameter};
use crate::selection::Step;
use crate::wire::{Operand, Wire, Wired};
use hgl_analyser::hir::{Callee, Expr, ExprKind, Local, Stmt};
use hgl_analyser::{DeclarationKind, Detail, INTERFACE_PATH, Parameter, Program, Type};
use hgl_diagnostics::Location;
use std::collections::BTreeSet;

/// GEN-6d, FN-17: the first conversion wired immediately after a temporal
/// candidate. A lifted value call converts inside its evaluation instead.
pub(crate) fn first_result_step<'a>(program: &Program, expr: &'a Expr) -> Option<&'a Type> {
    let ExprKind::Call {
        callee,
        lifted: false,
        ..
    } = &expr.kind
    else {
        return None;
    };
    let (_, steps) = result_steps(program, callee, &expr.ty);
    steps.into_iter().next()
}

/// SVC-3, MESH-9: the path selects an instance during wiring and takes no run input.
pub(crate) fn names_instance(kind: Option<DeclarationKind>, parameter: &Parameter) -> bool {
    matches!(
        kind,
        Some(DeclarationKind::Interface(_) | DeclarationKind::Mesh)
    ) && parameter.configuration
        && parameter.name == INTERFACE_PATH
}

impl Wire {
    /// ERR-7, MAP-1, FN-1: positions the parent supplies to a callback's
    /// `const` parameters. Use the child input number, since a named
    /// argument or an injected key can change the parameter order.
    pub fn constant_inputs(&self, producers: &[Step]) -> BTreeSet<usize> {
        let inputs: Vec<_> = match &self.what {
            // GEN-6d: a view or success tag can follow the callback.
            Wired::View { of, .. } | Wired::Read { of, .. } => {
                if let Ok(Operand::Temp { name }) = of
                    && let Some(Step::Wire(source)) = producers.get(name.0 as usize)
                {
                    return source.constant_inputs(&producers[..name.0 as usize]);
                }
                return BTreeSet::new();
            }
            Wired::Call { call } => call.inputs.iter().collect(),
            Wired::Lifted { lifted } => lifted.call.inputs.iter().collect(),
            Wired::Ask { ask } => ask.inputs().collect(),
            _ => return BTreeSet::new(),
        };
        inputs
            .into_iter()
            .filter_map(|input| match input.from {
                Ok(Operand::Input { index }) if input.constant.is_some() => Some(index),
                _ => None,
            })
            .collect()
    }
}

impl Operand {
    /// FN-1, TYPE-24: the type and place of an argument to a `const`
    /// parameter that needs constant evaluation for its `bytes`. A run
    /// input has already been evaluated where it was held.
    pub fn constant_configuration(&self, program: &Program) -> Option<(&Type, Location)> {
        let expr = match self {
            Operand::Value { value } if reads_no_parameter(&value.value) => &value.value,
            // UNIT-7, UNIT-8: a checked default has its own scope. In
            // particular the iteration binding that converts a fixed list
            // to an unsized one (TYPE-10) reads no enclosing parameter.
            Operand::Default { value, .. } => {
                let mut generic = false;
                value.value.walk(&mut |part| {
                    generic |= matches!(part.kind, ExprKind::GenericValue { .. });
                });
                if generic {
                    return None;
                }
                &value.value
            }
            _ => return None,
        };
        configuration_with_bytes(program, expr).then_some((&expr.ty, expr.at))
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
            expression_with_bytes(program, result) || arguments.iter().any(|arg| needs(&arg.value))
        }
        _ => expression_with_bytes(program, value),
    }
}

/// FN-1, UNIT-8: an ordinary scalar native call can read bytes in an
/// omitted default. That expression is absent from the call's children.
/// Treat a computed default conservatively without expanding a recursive
/// chain of defaults.
fn expression_with_bytes(program: &Program, value: &Expr) -> bool {
    if constant_with_bytes(program, value) {
        return true;
    }
    let mut found = false;
    value.walk(&mut |part| {
        if !found
            && let ExprKind::Call {
                callee, arguments, ..
            } = &part.kind
            && let Some((module, index)) = callee.declaration()
            && let Detail::Callable(signature) = &program.modules[module].details[index]
        {
            for (slot, parameter) in signature.parameters.iter().enumerate() {
                if arguments.iter().any(|arg| arg.parameter == Some(slot)) {
                    continue;
                }
                if let Some(LeftOut::Default(default)) = left_out(program, callee, slot, parameter)
                    && !matches!(
                        default.kind,
                        ExprKind::Literal(_)
                            | ExprKind::EnumMember { .. }
                            | ExprKind::Constant { .. }
                    )
                {
                    found = true;
                    break;
                }
            }
        }
    });
    found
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
    changes_where(value, |_| false)
}

/// EXPR-2, FN-15: a nested call can write a place even without a block.
/// Use the locals of the body in which the expression is evaluated.
pub fn changes_in_scope(program: &Program, locals: &[Local], value: &Expr) -> bool {
    changes_where(value, |part| {
        crate::copies::call_assigns(program, locals, part, |_| true)
    })
}

fn changes_where(value: &Expr, assigns: impl Fn(&Expr) -> bool) -> bool {
    let mut found = false;
    value.walk(&mut |inner| {
        found |= matches!(&inner.kind, ExprKind::Block { statements, .. } if !statements.is_empty())
            || assigns(inner);
    });
    found
}
