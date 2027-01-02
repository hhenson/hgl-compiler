//! ERR-7: lower the ordinary and temporal inputs outside a capture,
//! then lower its call in a separate graph with its own temporary names.

use super::calls::{Order, Placed, core_collection};
use super::dispatch::Public;
use super::mapping::{asks, names_path, problem};
use super::{
    Builder, Held, Operand, Unwritten, Wired, anonymous_arguments, anonymous_signature,
    reader_inner, reader_operand,
};
use crate::calls::{KeyedMapInput, keyed_map_call};
use crate::reasons;
use crate::selection::{Captures, Graph, Output, Step, bind_expression};
use crate::statement::Statement;
use hgl_analyser::hir::{Callee, Expr, ExprKind};
use hgl_analyser::{
    DeclarationKind, Detail, Role, Type, dispatch_selector, interface_signature, native_signature,
};
use hgl_diagnostics::Location;
use std::rc::Rc;

/// ERR-7: the arguments in the enclosing graph, and the work inside.
#[derive(Debug, Clone)]
pub struct Capture {
    /// ERR-8: evaluated once in the parent. Omission enables restart.
    pub restart: Option<Operand>,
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
    /// ERR-8: a written argument of a non-`ref` parameter restarts on value ticks.
    pub restart_on_value: bool,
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
        restart: Option<&Expr>,
    ) -> Result<Operand, Unwritten> {
        let unknown = || Unwritten::ruled_out(value.at, "ERR-7");
        let ExprKind::Call {
            callee, arguments, ..
        } = &call.kind
        else {
            return Err(unknown());
        };
        let site = self.site;
        let origin = callee.declaration();
        let anonymous;
        let asked;
        let bound;
        // FN-14, FN-17: an anonymous function is its own signature, and what
        // it captures crosses the boundary after the written arguments.
        // `call` and `lift` bind the same ones at the same positions.
        let (declared, arguments, temporal) = if let Callee::Anonymous(function) = callee {
            anonymous = anonymous_signature(function);
            bound = anonymous_arguments(site.locals, function, arguments)
                .ok_or_else(|| Unwritten::ruled_out(function.at, "FN-17"))?;
            (&anonymous, &bound, !function.template.value)
        } else {
            // A call that the analyser still defers has no declaration.
            let (module, declaration) = origin.ok_or_else(|| {
                let reason = match core_collection(site.program, callee) {
                    Some(_) => &reasons::CAPTURE_COLLECTION,
                    None => &reasons::CAPTURE_CALL,
                };
                Unwritten::new(value.at, reason)
            })?;
            let unit = &site.program.modules[module];
            let Some(Detail::Callable(declared)) = unit.details.get(declaration) else {
                return Err(unknown());
            };
            // MESH-7, condition 3: a capture around an ask holds the asker.
            let kind = unit.declarations[declaration].kind;
            let temporal = matches!(
                kind,
                DeclarationKind::Function(Role::Temporal)
                    | DeclarationKind::Dispatch
                    | DeclarationKind::Mesh
                    | DeclarationKind::Implementation(Role::Temporal, _)
                    | DeclarationKind::NativeCandidate(Role::Temporal, _)
            );
            let declared = if kind == DeclarationKind::Mesh {
                asked = interface_signature(
                    site.program,
                    (module, declaration),
                    callee.generics(),
                    callee.type_packs(),
                )
                .ok_or_else(unknown)?;
                &asked
            } else if matches!(kind, DeclarationKind::NativeCandidate(..))
                && declared.parameters.iter().all(|item| item.pack.is_none())
            {
                // FN-3, SET-3: a constant is formed outside the child, of the
                // type the call gives the parameter.
                asked = native_signature(
                    site.program,
                    (module, declaration),
                    callee.generics(),
                    callee.type_packs(),
                )
                .ok_or_else(unknown)?;
                &asked
            } else {
                declared
            };
            (declared, arguments, temporal)
        };
        // ERR-8.6: map is wired by the mapping lowerer. Its callback is
        // static and the split collections are inputs of the whole part.
        let mapping = keyed_map_call(site.program, call)
            .transpose()
            .map_err(problem)?;
        // GEN-39e: a dispatch is no instance, and with no block has no body
        // to make one of. Its own signature says what crosses the boundary.
        let public = Public::of(site.program, callee, arguments);
        let ask = asks(site.program, callee);
        let concrete = if mapping.is_none()
            && public.is_none()
            && origin.is_some()
            && !ask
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
                        ..Unwritten::new(
                            value.at,
                            match core_collection(site.program, callee) {
                                Some(_) => &reasons::CAPTURE_COLLECTION,
                                None => &reasons::CAPTURE_INSTANCE,
                            },
                        )
                    })?,
            )
        } else {
            None
        };
        let signature = match &public {
            Some(public) => &public.signature,
            None => concrete.map_or(declared, |item| &item.signature),
        };
        // GEN-39e.4: the selector of a dispatch crosses as the struct that it
        // is known to be, by which the call inside chooses.
        let selector = dispatch_selector(site.program, callee, arguments)
            .and_then(|(slot, known)| Some((slot, Type::Atomic(Box::new(known?)))));
        let lifted = call.is_lifted();
        if !lifted && !temporal {
            let service = origin.is_some_and(|(module, declaration)| {
                let kind = site.program.modules[module].declarations[declaration].kind;
                kind.interface().is_some()
            });
            let reason = if service {
                &reasons::CAPTURE_SERVICE
            } else {
                &reasons::CAPTURE_CALL
            };
            return Err(Unwritten::new(value.at, reason));
        }
        let mut order = Order::default();
        // ERR-8, EXPR-2: restart runs once, before any written argument.
        let restart = restart.map(|option| {
            let changing = order.include(self.site, option);
            let operand = self.ordinary(option);
            if changing {
                bind_expression(&mut self.bound, option);
            }
            operand
        });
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
            let changing = order.include(self.site, arg);
            if matches!(arg.kind, ExprKind::StaticCallable(_)) {
                continue;
            }
            // MESH-9: a `path` says which instance is asked, and is no input.
            if ask && names_path(site.program, callee, argument) {
                continue;
            }
            let (input, ty, configuration, restart_on_value) = if let Some(map) = &mapping {
                let configured = map.join == Some(position)
                    || map.inputs.iter().any(
                        |input| matches!(input, KeyedMapInput::Configuration(i) if *i == position),
                    );
                let connection = map.keys == Some(position) || map.inputs.iter().any(|input|
                    matches!(input, KeyedMapInput::Split(i) | KeyedMapInput::Whole(i) if *i == position));
                if !configured && !connection {
                    continue;
                }
                (
                    arg,
                    arg.ty.clone(),
                    configured.then(|| format!("option_{position}")),
                    // ERR-8.3, TIME-10: a whole ref watches its designation.
                    !configured && !map.whole_refs.contains(&position),
                )
            } else {
                let placed = match &public {
                    Some(public) => public.placed(),
                    None => concrete.map_or(Placed::Declared, Placed::Instance),
                };
                let index = placed.parameter(argument);
                let parameter = index
                    .and_then(|i| signature.parameters.get(i))
                    .ok_or_else(|| Unwritten::ruled_out(arg.at, "GEN-10"))?;
                if !arg.is_connection() && (lifted || parameter.constant) {
                    (arg, arg.ty.clone(), Some(parameter.name.clone()), false)
                } else {
                    // FN-3, TYPE-14: form constants and widened connections
                    // outside the child. A reader, however, fails inside it.
                    let source = reader_operand(arg);
                    let widened;
                    let ty = if reader_inner(arg).is_some() {
                        raw.push(position);
                        &source.ty
                    } else if !lifted && !arg.is_connection() {
                        match &selector {
                            Some((slot, ty)) if argument.parameter == Some(*slot) => ty,
                            _ => &parameter.ty,
                        }
                    } else if !lifted && arg.widened {
                        // The signature's type may still hold a generic `T?`;
                        // the analyser's mark says the argument's own `T` is
                        // taken as the `T?` of this call.
                        widened = Type::Nullable(Box::new(arg.ty.clone()));
                        &widened
                    } else {
                        &arg.ty
                    };
                    (source, ty.clone(), None, !parameter.reference)
                }
            };
            let (from, source) = if let Some(name) = configuration {
                captures.configured.push(inputs.len());
                given.push((position, None));
                (Ok(self.ordinary(input)), CaptureSource::Configuration(name))
            } else {
                captures.inputs.push(inputs.len());
                given.push((position, Some(ty.clone())));
                let kind = if arg.is_connection() {
                    CaptureSource::Connection
                } else {
                    CaptureSource::Constant
                };
                (self.connection(input, &ty), kind)
            };
            if changing && from.is_ok() {
                bind_expression(&mut self.bound, arg);
            }
            inputs.push(CaptureInput {
                from,
                ty,
                at: input.at,
                source,
                restart_on_value,
            });
        }
        let mut child = Builder::new(site);
        let result = mapping
            .as_ref()
            .map_or_else(|| signature.result.is_some(), |map| map.has_result)
            .then_some(&call.ty);
        let target = if mapping.is_some() {
            let positions: Vec<_> = given.iter().map(|(pos, _)| *pos).collect();
            let mapped = child
                .mapping(
                    call,
                    &Held {
                        given: &positions,
                        named: Some(named),
                        ..Held::default()
                    },
                )
                .ok_or_else(unknown)??;
            // FN-14: a callback's free variables come from outside the
            // capture as well. Move their parent operands out one scope.
            if let Some(Step::KeyedMap(map)) = child.steps.last_mut() {
                for (slot, input) in map.inputs.iter_mut().enumerate() {
                    let super::MapSource::Captured(from) = &mut input.source else {
                        continue;
                    };
                    let index = inputs.len();
                    let source = if map.child.captures.configured.contains(&slot) {
                        captures.configured.push(index);
                        CaptureSource::Configuration(format!("captured_{index}"))
                    } else {
                        captures.inputs.push(index);
                        CaptureSource::Connection
                    };
                    inputs.push(CaptureInput {
                        from: std::mem::replace(from, Ok(Operand::Input { index })),
                        ty: input.ty.clone(),
                        at: input.at,
                        source,
                        // ERR-8.3, FN-14: the enclosing connection supplies
                        // a value even if the callback forwards it by ref.
                        restart_on_value: !map.child.captures.configured.contains(&slot),
                    });
                }
            }
            // The map produces the connection. The terminal alias makes it
            // the return of the capture graph, like any other child call.
            child.push(call.at, Wired::Alias { of: Ok(mapped) }, &call.ty, false)
        } else if lifted {
            child.lift(call, named, &given, &[], result, None)?
        } else {
            let positions: Vec<_> = given.iter().map(|(pos, _)| *pos).collect();
            child.call(
                call,
                Held {
                    given: &positions,
                    defaults: &[],
                    raw: &raw,
                    widened: &[],
                    named: Some(named),
                },
            )?
        };
        let Operand::Temp { name } = target else {
            return Err(unknown());
        };
        let [producers @ .., Step::Wire(last)] = child.steps.as_mut_slice() else {
            unreachable!("the child ends in a call")
        };
        debug_assert_eq!(name.0 as usize, producers.len());
        last.gives = result.cloned().map(Output::Returned);
        let gives = last.gives.iter().cloned().collect();
        // The boundary has the cause that its call has. A native with no wiring
        // is named as what is captured.
        if let Wired::Alias { of: Err(error) } = &last.what {
            return Err(if error.reason == &reasons::WIRE_NATIVE {
                Unwritten::new(value.at, &reasons::CAPTURE_CALL)
            } else {
                error.clone()
            });
        }
        let child = Graph {
            captures: Rc::new(captures),
            body: vec![Statement {
                at: named,
                steps: child.steps,
                ends: false,
                discarded_call: false,
            }],
            gives,
            holds_sink: false,
            holds_sink_in: Vec::new(),
        };
        let capture = Box::new(Capture {
            restart,
            origin,
            inputs,
            child,
            at: named,
        });
        Ok(self.push(
            value.at,
            Wired::Capture { capture },
            &value.ty,
            order.sequenced(),
        ))
    }
}
