//! ERR-7: lower the ordinary and temporal inputs outside a capture,
//! then lower its call in a separate graph with its own temporary names.

use super::calls::Order;
use super::{
    Builder, Held, Operand, Unwritten, Wired, anonymous_arguments, anonymous_signature,
    reader_inner, reader_operand,
};
use crate::reasons;
use crate::selection::{Captures, Graph, Output, Step, bind_expression};
use crate::statement::Statement;
use hgl_analyser::hir::{Callee, Expr, ExprKind};
use hgl_analyser::{DeclarationKind, Detail, Role, Type};
use hgl_diagnostics::Location;
use std::rc::Rc;

/// ERR-7: the arguments in the enclosing graph, and the work inside.
#[derive(Debug, Clone)]
pub struct Capture {
    /// The called declaration, including a native candidate (NATIVE-7).
    /// An anonymous function has none (FN-17).
    pub origin: Option<(usize, usize)>,
    /// Inputs in source order, then what an anonymous function captures
    /// (FN-14).
    pub inputs: Vec<CaptureInput>,
    /// The one call with its reads and omitted inputs.
    pub child: Graph,
    /// Where the callable is named, which is where the call fails (ERR-17.3),
    /// distinct from the location of the boundary.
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
    /// `value` is the boundary, `call` the call it holds, and `named` where
    /// that call's callable is named.
    pub(super) fn capture(
        &mut self,
        value: &Expr,
        call: &Expr,
        named: Location,
    ) -> Result<Operand, Unwritten> {
        let unknown = || Unwritten::new(value.at, &reasons::CAPTURE_FORM);
        let ExprKind::Call {
            callee, arguments, ..
        } = &call.kind
        else {
            return Err(unknown());
        };
        let site = self.site;
        let origin = callee.declaration();
        let anonymous;
        let bound;
        // FN-14, FN-17: an anonymous function is its own signature, and what
        // it captures crosses the boundary after the written arguments.
        // `call` and `lift` bind the same ones at the same positions.
        let (declared, arguments, temporal) = if let Callee::Anonymous(function) = callee {
            anonymous = anonymous_signature(function);
            bound = anonymous_arguments(site.locals, function, arguments)
                .ok_or_else(|| Unwritten::new(function.at, &reasons::WIRE_CAPTURE))?;
            (&anonymous, &bound, !function.template.value)
        } else {
            let (module, declaration) = origin.ok_or_else(unknown)?;
            let unit = &site.program.modules[module];
            let Some(Detail::Callable(declared)) = unit.details.get(declaration) else {
                return Err(unknown());
            };
            let temporal = matches!(
                unit.declarations[declaration].kind,
                DeclarationKind::Function(Role::Temporal)
                    | DeclarationKind::Implementation(Role::Temporal, _)
                    | DeclarationKind::NativeCandidate(Role::Temporal, _)
            );
            (declared, arguments, temporal)
        };
        let concrete = if origin.is_some()
            && (callee.test_candidates().is_some()
                && site.instances.instanced_call(site.program, callee)
                || declared
                    .parameters
                    .iter()
                    .any(|p| p.pack.is_some() || matches!(p.ty, Type::Function(_))))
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
        if !lifted && !temporal {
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
        // ERR-17.3: a call is at the name it calls, and the typed call is
        // where the boundary is.
        let written = call.at;
        let call = &Expr {
            at: named,
            ..call.clone()
        };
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
                    widened: &[],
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
        if let Wired::Call { call } = &mut last.what {
            call.site = written;
        }
        last.gives = result.cloned().map(Output::Returned);
        let gives = last.gives.iter().cloned().collect();
        if matches!(last.what, Wired::Alias { of: Err(_), .. }) {
            return Err(Unwritten::new(value.at, &reasons::CAPTURE_CALL));
        }
        let child = Graph {
            captures: Rc::new(captures),
            body: vec![Statement {
                at: call.at,
                steps: child.steps,
                ends: false,
            }],
            gives,
            holds_sink: false,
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
