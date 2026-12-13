//! Resolve graph calls in lowering. Visit arguments in written order,
//! then omitted parameters in declaration order (EXPR-2, UNIT-8).

use hgl_analyser::hir::{Argument, Callee, DefaultExpr, Expr, ExprKind, Value};
use hgl_analyser::{DeclarationKind, Detail, Parameter, Type};
use hgl_diagnostics::Location;

use super::{
    Builder, Call, Held, Input, Operand, Unwritten, Wired, anonymous_arguments,
    anonymous_signature, hir, reader_operand,
};
use crate::calls::{DefaultValue, LeftOut, left_out, may_fail, runtime_arguments};
use crate::reasons;

/// EXPR-2: sequence even one argument that runs statements (EXPR-3).
#[derive(Default)]
struct Order {
    failing: usize,
    changing: bool,
}

impl Order {
    fn include(&mut self, value: &Expr) {
        self.failing += usize::from(may_fail(value));
        value.walk(&mut |inner| {
            self.changing |= matches!(&inner.kind, ExprKind::Block { statements, .. } if !statements.is_empty());
        });
    }
}

impl Builder<'_, '_> {
    pub(super) fn call(&mut self, expr: &Expr, held: Held) -> Result<Operand, Unwritten> {
        let site = self.site;
        let program = site.program;
        let unknown = || Unwritten::new(expr.at, &reasons::WIRE_CALL);
        let ExprKind::Call {
            callee, arguments, ..
        } = &expr.kind
        else {
            return Err(unknown());
        };
        let signature;
        let captured;
        let (parameters, arguments, instance) = match callee {
            Callee::Anonymous(function) if !function.template.value => {
                signature = anonymous_signature(function);
                captured = anonymous_arguments(site.locals, function, arguments)
                    .ok_or_else(|| Unwritten::new(function.at, &reasons::WIRE_CAPTURE))?;
                (&signature.parameters, &captured, None)
            }
            _ => {
                let (module, declaration) = callee.declaration().ok_or_else(unknown)?;
                let Some(Detail::Callable(declared)) =
                    program.modules[module].details.get(declaration)
                else {
                    return Err(unknown());
                };
                // NATIVE-7: only a candidate with fixed, supplied inputs can
                // be wired here. Leave other natives (including MAP-6 packs)
                // to the target to diagnose at the call, before binding slots.
                let kind = &program.modules[module].declarations[declaration].kind;
                if matches!(kind, DeclarationKind::NativeFunction(_))
                    || matches!(kind, DeclarationKind::NativeCandidate(..))
                        && (declared.parameters.iter().any(|p| p.pack.is_some())
                            || arguments.len() != declared.parameters.len()
                            || arguments.iter().any(|arg| {
                                arg.pack.is_some()
                                    || arg.parameter.is_none_or(|i| i >= declared.parameters.len())
                            }))
                {
                    return Ok(hir(expr));
                }
                let instance = if site.instances.instanced_call(program, callee) {
                    Some(
                        site.instances
                            .find_call(program, callee, arguments)
                            .ok_or_else(|| Unwritten {
                                instance: Some(Box::new((callee.clone(), arguments.clone()))),
                                ..Unwritten::new(expr.at, &reasons::WIRE_INSTANCE)
                            })?,
                    )
                } else {
                    None
                };
                let signature = instance.map_or(declared, |item| &item.signature);
                (&signature.parameters, arguments, instance)
            }
        };
        let parameter_for = |arg: &Argument| {
            instance.map_or_else(
                || arg.parameter.filter(|_| arg.pack.is_none()),
                |item| item.parameter(arg),
            )
        };
        // ERR-12, ERR-15: a boundary that already read an input supplies
        // the ordinary variant of the consumer, without another read.
        let mut reads = (site.reads)(expr);
        if arguments.iter().enumerate().any(|(pos, arg)| {
            held.given.contains(&pos)
                && !held.raw.contains(&pos)
                && reads
                    .iter()
                    .any(|read| Some(read.parameter) == parameter_for(arg))
        }) {
            reads = &[];
        }
        let mut inputs = vec![None; parameters.len()];
        let mut order = Order::default();
        for (position, argument) in runtime_arguments(arguments) {
            let value = &argument.value;
            let index = parameter_for(argument)
                .filter(|&i| i < parameters.len())
                .ok_or_else(|| Unwritten::new(value.at, &reasons::WIRE_PACK))?;
            let parameter = &parameters[index];
            let signal = matches!(parameter.ty.omission_removed(), Type::Signal);
            let mut from = if let Some(index) = held.given.iter().position(|&p| p == position) {
                Operand::Input { index }
            } else if parameter.constant {
                Operand::Value {
                    value: Box::new(value.clone()),
                }
            } else if reads.iter().any(|read| read.parameter == index) {
                self.port(reader_operand(value))?
            } else {
                self.connection(value, if signal { &value.ty } else { &parameter.ty })?
            };
            // TYPE-12: this also applies to a replay supplied by the harness.
            if signal {
                from = self.push(
                    value.at,
                    Wired::View {
                        of: from,
                        ty: Type::Signal,
                    },
                    &Type::Signal,
                    false,
                );
            }
            let mut input = Input::new(index, parameter, from, Some(position));
            // TYPE-10: fixed entries taken as an unsized list, including held captures.
            if parameter.constant
                && let (
                    Type::List { size: None, .. },
                    Type::List {
                        element,
                        size: Some(_),
                    },
                ) = (&parameter.ty, &value.ty)
            {
                input.entries = Some((
                    Type::List {
                        element: element.clone(),
                        size: None,
                    },
                    value.at,
                ));
            }
            inputs[index] = Some(input);
            order.include(value);
        }
        for (index, parameter) in parameters.iter().enumerate() {
            if matches!(parameter.ty, Type::Function(_)) || inputs[index].is_some() {
                continue;
            }
            let declared = instance.map_or(index, |item| item.original_parameter(index));
            let from = if parameter.constant
                && let Some(slot) = held.defaults.iter().position(|&p| p == declared)
            {
                Operand::Input {
                    index: held.given.len() + slot,
                }
            } else {
                self.omitted(expr.at, callee, declared, parameter, &mut order)?
            };
            inputs[index] = Some(Input::new(index, parameter, from, None));
        }
        let call = Call {
            callee: callee.clone(),
            instance: instance.map(|item| item.position),
            inputs: inputs.into_iter().flatten().collect(),
            reads: reads.to_vec(),
        };
        Ok(self.push(
            expr.at,
            Wired::Call {
                call: Box::new(call),
            },
            &expr.ty,
            order.failing > 1 || order.changing,
        ))
    }

    fn omitted(
        &mut self,
        at: Location,
        callee: &Callee,
        index: usize,
        parameter: &Parameter,
        order: &mut Order,
    ) -> Result<Operand, Unwritten> {
        let omitted = left_out(self.site.program, callee, index, parameter);
        if parameter.constant {
            return match omitted {
                Some(LeftOut::Default(default)) => {
                    order.failing += usize::from(may_fail(&default));
                    Ok(default_operand(index, default))
                }
                Some(LeftOut::Null) => Ok(Operand::Null {}),
                None => Err(Unwritten {
                    parameter: Some(parameter.name.clone()),
                    ..Unwritten::new(at, &reasons::WIRE_ARGUMENT)
                }),
            };
        }
        let ty = &parameter.ty;
        match omitted {
            Some(LeftOut::Default(default))
                if !matches!(ty.omission_removed(), Type::Signal)
                    && !matches!(default.kind, ExprKind::Literal(Value::Null)) =>
            {
                order.include(&default);
                let at = default.at;
                let value = default_operand(index, default);
                Ok(self.push(
                    at,
                    Wired::Constant {
                        value,
                        ty: ty.clone(),
                    },
                    ty,
                    false,
                ))
            }
            // UNIT-8: omitted temporal null means silence, never a null tick.
            Some(_) => Ok(self.push(at, Wired::Silent { ty: ty.clone() }, ty, false)),
            None => Err(Unwritten::new(at, &reasons::WIRE_TEMPORAL)),
        }
    }
}

impl Input {
    fn new(index: usize, parameter: &Parameter, from: Operand, written: Option<usize>) -> Self {
        Self {
            parameter: index,
            from,
            written,
            entries: None,
            constant: parameter
                .constant
                .then(|| (parameter.ty.clone(), parameter.at)),
        }
    }
}

fn default_operand(parameter: usize, default: DefaultValue) -> Operand {
    let value: Box<DefaultExpr> = match default {
        DefaultValue::Declared(expr) => Box::new(expr.clone()),
        DefaultValue::Specialized(expr) => expr,
    };
    Operand::Default { parameter, value }
}
