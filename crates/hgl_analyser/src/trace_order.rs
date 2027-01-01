//! Compare timed keys in typed test bodies after generic calls have selected
//! their instances (GEN-7, TST-7). The typing pass checks the key types.

use hgl_diagnostics::{Category, Diagnostics};

use crate::expected_calls::evaluated_argument;
use crate::hir::{Expr, ExprKind, Value, walk_statements};
use crate::known_constants::Evaluated;
use crate::types::{Scalar, TraceStyle, Type};
use crate::{Program, codes, error};

/// TST-7, CEVAL-2: inputs and expectations both require increasing keys.
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    // Instances made only to evaluate a key stay out of the program (CORE-11).
    let mut apart = None;
    for module in &program.modules {
        for body in module.test_bodies.iter().flatten() {
            walk_statements(&body.statements, &mut |value| {
                let ExprKind::Trace(cells) = &value.kind else {
                    return;
                };
                let Type::Trace {
                    style: Some(TraceStyle::Timed(key)),
                    ..
                } = &value.ty
                else {
                    return;
                };
                if cells.len() < 2 {
                    return;
                }
                apart.get_or_insert_with(|| program.read_apart());
                let mut last = None;
                for time in cells.iter().filter_map(|cell| cell.time.as_ref()) {
                    let Some(now) = instant(program, time, *key) else {
                        continue;
                    };
                    if last.is_some_and(|before| now <= before) {
                        diagnostics.emit(error(
                            Category::Type,
                            codes::TRACE_KEY_ORDER,
                            time.at,
                            "this key is not after the one before it: a timed trace's keys \
                             strictly increase"
                                .to_string(),
                            "TST-7",
                        ));
                    }
                    last = Some(now);
                }
            });
        }
    }
}

/// TYPE-2, TST-7: compare absolute keys in UTC. A key of another kind
/// already has a type error. A local stays unknown until execution.
fn instant(program: &Program, time: &Expr, key: Scalar) -> Option<i128> {
    if time.ty != Type::Scalar(key) {
        return None;
    }
    let Evaluated::Value(value) = evaluated_argument(program, time) else {
        return None;
    };
    match value.kind {
        ExprKind::Literal(Value::Duration(now)) => Some(i128::from(now)),
        ExprKind::Literal(Value::Temporal(parts)) => crate::constant::instant(&parts),
        _ => None,
    }
}
