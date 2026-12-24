//! ERR-7: lower the ordinary and temporal inputs outside a capture,
//! then lower its call in a separate graph with its own temporary names.

use super::calls::Order;
use super::{Builder, Held, Operand, Unwritten, Wired, reader_inner, reader_operand};
use crate::calls::may_fail;
use crate::graphs::{composes_store, computed_while_built};
use crate::reasons;
use crate::selection::{Built, Captures, Graph, Output, Step, bind_expression};
use crate::statement::Statement;
use hgl_analyser::hir::{Expr, ExprKind};
use hgl_analyser::{DeclarationKind, Detail, Phase, Role, Type};
use hgl_diagnostics::Location;
use std::rc::Rc;

/// ERR-7: the arguments in the enclosing graph, and the work inside.
#[derive(Debug, Clone)]
pub struct Capture {
    /// The called declaration, including a native candidate (NATIVE-7).
    pub origin: (usize, usize),
    /// Inputs in source order.
    pub inputs: Vec<CaptureInput>,
    /// The one call with its reads and omitted inputs.
    pub child: Graph,
    /// The call's location, distinct from that of the boundary.
    pub at: Location,
}

/// What crosses the error boundary, before the child reads it (ERR-7).
#[derive(Debug, Clone)]
pub struct CaptureInput {
    /// The outer operand or its lowering refusal.
    pub from: Result<Operand, Unwritten>,
    /// The input's ordinary or temporal type.
    pub ty: Type,
    /// Where the argument is written.
    pub at: Location,
    /// How the enclosing graph supplies the child.
    pub source: CaptureSource,
}

/// What supplies a capture input (FN-3, ERR-7).
#[derive(Debug, Clone)]
pub enum CaptureSource {
    /// A value held under the parameter name.
    Configuration(String),
    /// An ordinary value wired as a constant before entering the child.
    Constant,
    /// An existing connection.
    Connection,
}

impl Builder<'_, '_> {
    pub(super) fn capture(&mut self, value: &Expr, call: &Expr) -> Result<Operand, Unwritten> {
        let unknown = || Unwritten::new(value.at, &reasons::CAPTURE_FORM);
        let ExprKind::Call {
            callee, arguments, ..
        } = &call.kind
        else {
            return Err(unknown());
        };
        let origin = callee.declaration().ok_or_else(unknown)?;
        let site = self.site;
        let unit = &site.program.modules[origin.0];
        let Some(Detail::Callable(declared)) = unit.details.get(origin.1) else {
            return Err(unknown());
        };
        let concrete = if callee.test_candidates().is_some()
            && site.instances.instanced_call(site.program, callee)
            || declared
                .parameters
                .iter()
                .any(|p| p.pack.is_some() || matches!(p.ty, Type::Function(_)))
        {
            Some(
                site.instances
                    .find_call(site.program, callee, arguments)
                    .ok_or_else(|| Unwritten {
                        instance: Some(Box::new((callee.clone(), arguments.clone()))),
                        ..Unwritten::new(value.at, &reasons::CAPTURE_INSTANCE)
                    })?,
            )
        } else {
            None
        };
        let signature = concrete.map_or(declared, |item| &item.signature);
        let lifted = call.is_lifted();
        if !lifted
            && !matches!(
                unit.declarations[origin.1].kind,
                DeclarationKind::Function(Role::Temporal)
                    | DeclarationKind::Implementation(Role::Temporal, _)
                    | DeclarationKind::NativeCandidate(Role::Temporal, _)
            )
        {
            return Err(Unwritten::new(value.at, &reasons::CAPTURE_CALL));
        }
        let mut order = Order::default();
        let mut inputs = Vec::new();
        let mut given = Vec::new();
        let mut raw = Vec::new();
        let mut captures = Captures {
            inputs: Vec::new(),
            configured: Vec::new(),
            stores: Vec::new(),
        };
        for (position, argument) in arguments.iter().enumerate() {
            let arg = &argument.value;
            // EXPR-2, ERR-7: a callback counts for argument order even
            // though it does not cross the boundary as a runtime input.
            let changing = order.include(arg);
            if matches!(arg.kind, ExprKind::StaticCallable(_)) {
                continue;
            }
            let index = concrete.map_or_else(
                || argument.parameter.filter(|_| argument.pack.is_none()),
                |item| item.parameter(argument),
            );
            let parameter = index
                .and_then(|i| signature.parameters.get(i))
                .ok_or_else(|| Unwritten::new(arg.at, &reasons::WIRE_PACK))?;
            let (from, ty, at, source) = if !arg.is_connection() && (lifted || parameter.constant) {
                captures.configured.push(inputs.len());
                given.push((position, None));
                (
                    Ok(self.ordinary(arg)),
                    arg.ty.clone(),
                    arg.at,
                    CaptureSource::Configuration(parameter.name.clone()),
                )
            } else {
                // FN-3, TYPE-14: form constants and widened connections
                // outside the child. A reader, however, fails inside it.
                let source = reader_operand(arg);
                let widened;
                let ty = if reader_inner(arg).is_some() {
                    raw.push(position);
                    &source.ty
                } else if !lifted && !arg.is_connection() {
                    &parameter.ty
                } else if !lifted && arg.widened {
                    // The signature's type may still hold a generic `T?`;
                    // the analyser's mark says the argument's own `T` is
                    // taken as the `T?` of this call.
                    widened = Type::Nullable(Box::new(arg.ty.clone()));
                    &widened
                } else {
                    &arg.ty
                };
                captures.inputs.push(inputs.len());
                given.push((position, Some(ty.clone())));
                let kind = if arg.is_connection() {
                    CaptureSource::Connection
                } else {
                    CaptureSource::Constant
                };
                (self.connection(source, ty), ty.clone(), source.at, kind)
            };
            if changing && from.is_ok() {
                bind_expression(&mut self.bound, arg);
            }
            inputs.push(CaptureInput {
                from,
                ty,
                at,
                source,
            });
        }
        let mut child = Builder::new(site);
        let result = signature.result.as_ref().map(|_| &call.ty);
        let target = if lifted {
            child.lift(call, &given, &[], result, None)?
        } else {
            let positions: Vec<_> = given.iter().map(|(pos, _)| *pos).collect();
            child.call(
                call,
                Held {
                    given: &positions,
                    defaults: &[],
                    raw: &raw,
                },
            )?
        };
        let Operand::Temp { name } = target else {
            return Err(Unwritten::new(value.at, &reasons::CAPTURE_CALL));
        };
        let [producers @ .., Step::Wire(last)] = child.steps.as_mut_slice() else {
            unreachable!("the child ends in a call")
        };
        debug_assert_eq!(name.0 as usize, producers.len());
        last.gives = result.cloned().map(Output::Returned);
        let gives = last.gives.iter().cloned().collect();
        // FN-9, ERR-5: only omitted arguments and a composed graph's
        // body run here. Supplied arguments belong to the parent.
        let target = match &last.what {
            Wired::Call { call } => call.as_ref(),
            Wired::Lifted { lifted } => &lifted.call,
            Wired::Alias { of: Err(_), .. } => {
                return Err(Unwritten::new(value.at, &reasons::CAPTURE_CALL));
            }
            _ => unreachable!("capture ends in a call"),
        };
        let defaults = target
            .inputs
            .iter()
            .filter_map(|input| input.from.as_ref().ok());
        let constants = producers.iter().filter_map(|step| match step {
            Step::Wire(super::Wire {
                what: Wired::Constant { value, .. },
                ..
            }) => Some(value),
            _ => None,
        });
        let can_fail = defaults.chain(constants).any(
            |operand| matches!(operand, Operand::Default { value, .. } if may_fail(&value.value)),
        );
        let mut built = Built {
            live_store: false,
            fallible: can_fail.then_some(call.at),
        };
        if unit.phases[origin.1] == Some(Phase::Graph)
            && let Some(body) = target
                .instance
                .and_then(|i| site.instances.at(i))
                .map(|item| &item.body)
                .or_else(|| unit.bodies[origin.1].as_ref())
        {
            built.live_store = composes_store(
                site.program,
                site.instances,
                &body.locals,
                &body.statements,
                &[],
            );
            built.fallible = built.fallible.or_else(|| {
                computed_while_built(site.program, site.instances, &body.statements, &[])
            });
        }
        let child = Graph {
            captures: Rc::new(captures),
            built,
            body: vec![Statement {
                at: call.at,
                steps: child.steps,
                ends: false,
            }],
            gives,
        };
        let capture = Box::new(Capture {
            origin,
            inputs,
            child,
            at: call.at,
        });
        Ok(self.push(
            value.at,
            Wired::Capture { capture },
            &value.ty,
            order.sequenced(),
        ))
    }
}
