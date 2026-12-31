//! Analyser tests for generic declarations and instances. GEN-7 checks
//! declarations first and defers only what needs concrete arguments.

mod admitted_uses;
mod declaration_checks;
mod generic_arguments;
mod graph_settlement;
mod judged_bodies;
mod late_arguments;
mod member_queries;
mod pack_replay;
mod pass_selection;
mod result_projections;
mod settled_packs;
mod struct_widening;
mod unstated_laws;
mod value_checks;
mod value_equalities;

use crate::common::{self, Checked, body, module};
use hgl_analyser::hir::{Body, Callee, Expr, ExprKind, Stmt, ValueCategory, walk_statements};
use hgl_analyser::{Argument, ConstantValue, Detail};
use settled_packs::{
    LATE_PREAMBLE, late, late_graph_body, late_pack_call, late_pack_source, late_written_call,
};

/// No findings.
const NONE: [&str; 0] = [];

/// What each call in `body` calls, in the order the calls are met: the
/// function or the candidate by its name and its parameters' types,
/// `kind_of(i64)`, then its generic arguments in angle brackets where it
/// has any. A call with no candidate selected is `none`.
fn called(checked: &Checked, body: &Body) -> Vec<String> {
    let mut found = Vec::new();
    walk_statements(&body.statements, &mut |value: &Expr| {
        let ExprKind::Call { callee, .. } = &value.kind else {
            return;
        };
        let (module, declaration, generics) = match callee {
            Callee::Function {
                module,
                declaration,
                generics,
                ..
            }
            | Callee::Candidate {
                module,
                declaration,
                generics,
                ..
            } => (*module, *declaration, generics),
            Callee::Required { .. } => {
                found.push("required".to_string());
                return;
            }
            Callee::Parameter { .. }
            | Callee::Anonymous(_)
            | Callee::DeferredOperator(_)
            | Callee::DeferredPackCall
            | Callee::DeferredValue
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::Unread => {
                found.push("none".to_string());
                return;
            }
        };
        let within = &checked.program.modules[module];
        // Core's own candidates, `add_(i64, i64)`, are named as any.
        let Some(Detail::Callable(read)) = within.details.get(declaration) else {
            panic!("a callable");
        };
        let types: Vec<String> = read
            .parameters
            .iter()
            .map(|parameter| parameter.ty.to_string())
            .collect();
        let mut name = format!(
            "{}({})",
            within.declarations[declaration].name,
            types.join(", ")
        );
        if !generics.is_empty() {
            let given: Vec<String> = generics
                .iter()
                .map(|argument| match argument {
                    Argument::Type(ty) => ty.to_string(),
                    Argument::Constant(constant) => constant.text.clone(),
                    Argument::NoResult => "none".to_string(),
                })
                .collect();
            name = format!("{name} <{}>", given.join(", "));
        }
        found.push(name);
    });
    found
}

/// The value a field gives: the tail of any blocks around it (CTRL-10).
fn block_tail(mut value: &Expr) -> &Expr {
    while let ExprKind::Block {
        value: Some(tail), ..
    } = &value.kind
    {
        value = tail;
    }
    value
}

/// The first call of a function in the body of `caller`: what it calls,
/// with what it gives that function's generic parameters and what
/// answers its requirements there.
fn first_call(body: &Body) -> (usize, usize, Vec<Argument>, Vec<hgl_analyser::hir::Answer>) {
    let mut found = None;
    walk_statements(&body.statements, &mut |value: &Expr| {
        if found.is_some() {
            return;
        }
        if let ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    generics,
                    requirements,
                    ..
                },
            ..
        } = &value.kind
        {
            found = Some((
                *module,
                *declaration,
                generics.clone(),
                requirements.clone(),
            ));
        }
    });
    found.expect("a call of a function")
}

/// The body of the instance the first call of a function in the body of
/// `caller` asks for.
fn instance_called_by(checked: &Checked, caller: &Body) -> Body {
    let (module, declaration, generics, requirements) = first_call(caller);
    crate::common::instance(
        &checked.program,
        (module, declaration),
        &generics,
        &requirements,
        hgl_analyser::InstanceInputs::default(),
    )
    .expect("the callee has a body")
    .1
}
