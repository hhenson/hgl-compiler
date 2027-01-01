//! Resolve graph calls in lowering. Visit arguments in written order,
//! then omitted parameters in declaration order (EXPR-2, UNIT-8).

use std::collections::HashMap;
use std::rc::Rc;

use hgl_analyser::hir::{Argument, Callee, DefaultExpr, Expr, ExprKind, ReceivingForm, Value};
use hgl_analyser::{
    DeclarationKind, Detail, InterfaceKind, LocalKind, Parameter, Program, REQUEST_TIMEOUT, Type,
    interface_signature, omission_removed,
};
use hgl_diagnostics::Location;

use super::{
    Ask, Builder, Call, Held, Input, Operand, Output, Step, Unwritten, Wire, Wired,
    anonymous_arguments, anonymous_signature, reader_operand,
};
use crate::body::{GraphBody, Lowering};
use crate::calls::{
    DefaultValue, LeftOut, changes, changes_in_scope, left_out, may_fail, runtime_arguments,
};
use crate::instances::Instance;
use crate::packs::Slot;
use crate::reasons;
use crate::selection::{Site, bind_expression};
use crate::services::ChannelInput;
use crate::types::{fixed_list_size, unwidened};
use crate::work::{Work, note};

/// EXPR-2, FN-15: sequence even one argument that can write a place.
#[derive(Default)]
pub(super) struct Order {
    pub(super) failing: usize,
    changing: bool,
}

impl Order {
    pub(super) fn sequenced(&self) -> bool {
        self.failing > 1 || self.changing
    }

    pub(super) fn include(&mut self, site: &Site, value: &Expr) -> bool {
        self.failing += usize::from(may_fail(value));
        let changing = changes_in_scope(site.program, site.locals, value);
        self.changing |= changing;
        changing
    }

    /// UNIT-7: defaults have their own locals. Only a block can introduce
    /// a mutable place there, and it cannot change a caller's local.
    pub(super) fn include_default(&mut self, value: &DefaultValue<'_>) {
        self.failing += usize::from(may_fail(value));
        self.changing |= changes(value);
    }
}

/// Where a call's arguments stand among the parameters it is lowered with.
#[derive(Clone, Copy)]
pub(super) enum Placed<'a> {
    /// At the parameters declared.
    Declared,
    /// At those of an instance (GEN-2, FN-8).
    Instance(&'a Instance),
    /// At those of a signature whose packs are expanded, of no instance.
    Expanded(&'a [Slot]),
}

impl Placed<'_> {
    /// The parameter that takes `argument`.
    pub(super) fn parameter(self, argument: &Argument) -> Option<usize> {
        match self {
            Self::Declared => argument.parameter.filter(|_| argument.pack.is_none()),
            Self::Instance(instance) => instance.parameter(argument),
            Self::Expanded(slots) => slots.iter().position(|slot| slot.takes(argument)),
        }
    }

    /// The declared parameter that `index` is of, which owns its default.
    fn original(self, index: usize) -> usize {
        match self {
            Self::Declared => index,
            Self::Instance(instance) => instance.original_parameter(index),
            Self::Expanded(slots) => slots[index].parameter,
        }
    }

    fn instance(self) -> Option<usize> {
        match self {
            Self::Instance(instance) => Some(instance.position),
            Self::Declared | Self::Expanded(_) => None,
        }
    }
}

impl Builder<'_, '_> {
    pub(super) fn call(&mut self, expr: &Expr, held: Held) -> Result<Operand, Unwritten> {
        let at = held.named.unwrap_or(expr.at);
        let site = self.site;
        let program = site.program;
        let unknown = || Unwritten::ruled_out(at, "FN-3");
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
                    .ok_or_else(|| Unwritten::ruled_out(function.at, "FN-17"))?;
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
                // MESH-1: an ask names the mesh and no body of it, not even its
                // default block. What it chooses from is with the ask.
                if *kind == DeclarationKind::Mesh {
                    signature = interface_signature(
                        program,
                        (module, declaration),
                        callee.generics(),
                        callee.type_packs(),
                    )
                    .ok_or_else(unknown)?;
                    return self.call_with(
                        expr,
                        held,
                        callee,
                        &signature.parameters,
                        arguments,
                        Placed::Declared,
                    );
                }
                // SVC-2: an interface has no body and no instance of one.
                // Admission says what serves it (`crate::services`), and a
                // target makes a client of what a run opens for it.
                if let Some(kind) = kind.interface() {
                    let mut taken = interface_signature(
                        program,
                        (module, declaration),
                        callee.generics(),
                        callee.type_packs(),
                    )
                    .ok_or_else(unknown)?;
                    if kind == InterfaceKind::Channel {
                        // SVC-12: an adaptor's body gives its call the
                        // instance. Only such a body calls one (SVC-13).
                        let inputs = ChannelInput::ALL.map(|input| input.parameter(at));
                        taken.parameters.extend(inputs);
                    }
                    signature = taken;
                    return self.call_with(
                        expr,
                        held,
                        callee,
                        &signature.parameters,
                        arguments,
                        Placed::Declared,
                    );
                }
                // GEN-39e: a dispatch has no code of its own to call.
                if *kind == DeclarationKind::Dispatch {
                    return self.dispatch(expr, held, callee, arguments);
                }
                if matches!(kind, DeclarationKind::NativeFunction(_))
                    || matches!(kind, DeclarationKind::NativeCandidate(..))
                        && (declared.parameters.iter().any(|p| p.pack.is_some())
                            || arguments.len() != declared.parameters.len()
                            || arguments.iter().any(|arg| {
                                arg.pack.is_some()
                                    || arg.parameter.is_none_or(|i| i >= declared.parameters.len())
                            }))
                {
                    let refusal = match core_collection(program, callee) {
                        Some(name) => Unwritten {
                            parameter: Some(name.to_string()),
                            ..Unwritten::new(at, &reasons::COLLECTION_CALL)
                        },
                        None => Unwritten::new(at, &reasons::WIRE_NATIVE),
                    };
                    return Ok(self.refused(expr, refusal));
                }
                let instance = if site.instances.instanced_call(program, callee) {
                    Some(
                        site.instances
                            .find_call(program, callee, arguments)
                            .ok_or_else(|| Unwritten {
                                instance: Some(Box::new((callee.clone(), arguments.clone()))),
                                ..Unwritten::new(at, &reasons::WIRE_INSTANCE)
                            })?,
                    )
                } else {
                    None
                };
                let signature = instance.map_or(declared, |item| &item.signature);
                (&signature.parameters, arguments, instance)
            }
        };
        let placed = instance.map_or(Placed::Declared, Placed::Instance);
        self.call_with(expr, held, callee, parameters, arguments, placed)
    }

    /// Lowers `call`, a channel call received in `form` (SVC-16), as the
    /// whole expression `expr`.
    pub(super) fn receive(
        &mut self,
        expr: &Expr,
        form: ReceivingForm,
        call: &Expr,
    ) -> Result<Operand, Unwritten> {
        let received = self.call(call, Held::default())?;
        if let Some(Step::Wire(Wire {
            what: Wired::Call { call },
            gives: Some(Output::Value { ty, .. }),
            ..
        })) = self.steps.last_mut()
        {
            call.received = Some(form);
            ty.clone_from(&expr.ty);
        }
        Ok(received)
    }

    /// Lowers the call `expr` of `callee`, whose signature has
    /// `parameters`, given `arguments`: those of an instance where it is a
    /// generic declaration's (`placed`).
    pub(super) fn call_with(
        &mut self,
        expr: &Expr,
        held: Held,
        callee: &Callee,
        parameters: &[Parameter],
        arguments: &[Argument],
        placed: Placed,
    ) -> Result<Operand, Unwritten> {
        let at = held.named.unwrap_or(expr.at);
        let site = self.site;
        let program = site.program;
        let kind = callee
            .declaration()
            .map(|(module, declaration)| program.modules[module].declarations[declaration].kind);
        let interface = kind.and_then(DeclarationKind::interface);
        let names_instance = |parameter| crate::calls::names_instance(kind, parameter);
        let parameter_for = |arg: &Argument| placed.parameter(arg);
        // ERR-12, ERR-15: a boundary that already read an input supplies
        // the ordinary variant of the consumer, without another read.
        let variant =
            super::readers::node_reads(program, site.instances, expr).filter(|(_, variant)| {
                !arguments.iter().enumerate().any(|(pos, arg)| {
                    held.given.contains(&pos)
                        && !held.raw.contains(&pos)
                        && variant
                            .reads
                            .iter()
                            .any(|read| Some(read.parameter) == parameter_for(arg))
                })
            });
        let reads = variant
            .as_ref()
            .map_or(&[][..], |(_, variant)| variant.reads.as_slice());
        let mut inputs = vec![None; parameters.len()];
        let mut order = Order::default();
        let mut path = None;
        let last_change = runtime_arguments(arguments)
            .filter(|(position, arg)| {
                !held.given.contains(position) && changes_in_scope(program, site.locals, &arg.value)
            })
            .map(|(position, _)| position)
            .last();
        for (position, argument) in runtime_arguments(arguments) {
            let value = &argument.value;
            let index = parameter_for(argument)
                .filter(|&i| i < parameters.len())
                .ok_or_else(|| Unwritten::ruled_out(value.at, "GEN-10"))?;
            let parameter = &parameters[index];
            if names_instance(parameter) {
                path = Some(Box::new(value.clone()));
                continue;
            }
            let signal = matches!(parameter.ty.omission_removed(), Type::Signal);
            let reading = reads.iter().find(|read| read.parameter == index);
            let given = held.given.iter().position(|&p| p == position);
            // TYPE-10: taken as the fixed-size list that it is, and then grown.
            let grows = !parameter.constant && grows_list(&parameter.ty, &value.ty);
            // Keep a refusal on the input so the target can visit siblings
            // in order and check a native provider before visiting any input.
            let mut from = if let Some(index) = given {
                let mut of = Operand::Input { index };
                // ERR-7: reads without a consuming node belong inside the boundary.
                if held.raw.contains(&position) && reading.is_none() {
                    for read in super::reads::reader_chain(value) {
                        of = self.push(
                            read.at,
                            Wired::Read {
                                of: Ok(of),
                                reads: vec![read.clone()],
                                other: None,
                            },
                            &read.ty,
                            false,
                        );
                    }
                }
                if held.widened.contains(&position) && !grows {
                    of = self.push(
                        value.at,
                        Wired::View {
                            of: Ok(of),
                            ty: parameter.ty.clone(),
                        },
                        &parameter.ty,
                        false,
                    );
                }
                Ok(of)
            } else if parameter.constant {
                Ok(self.ordinary(value))
            } else if leaves_out(program, &parameter.ty, value) {
                // UNIT-8, TYPE-14: the caller's instance has settled the
                // omission mark. Leave the slot for the ordinary default
                // pass, in declaration order, just as if it were absent.
                continue;
            } else if reading.is_some() {
                self.port(reader_operand(value))
            } else {
                let own = signal || grows;
                self.connection(value, if own { &value.ty } else { &parameter.ty })
            };
            // EXPR-2: take the current connection before a later argument
            // can rebind the local. The call then reads the temporary.
            if last_change.is_some_and(|later| position < later)
                && let Ok(Operand::Local { local }) = from
                && site.locals[local].kind == LocalKind::Var
            {
                from = Ok(self.push(
                    value.at,
                    Wired::Alias { of: from },
                    &site.locals[local].ty,
                    false,
                ));
            }
            if grows && let Ok(of) = from {
                from = Ok(self.grown(value.at, of, &value.ty, &parameter.ty));
            }
            // TYPE-12: this also applies to a replay supplied by the harness.
            if signal && let Ok(of) = from {
                from = Ok(self.push(
                    value.at,
                    Wired::View {
                        of: Ok(of),
                        ty: Type::Signal,
                    },
                    &Type::Signal,
                    false,
                ));
            }
            // TYPE-3, TYPE-9: a held input of `atomic<Child>` (as in `map` or
            // `capture`) given to an `atomic<Parent>` parameter converts each
            // whole publication to the parent struct.
            if given.is_some()
                && !parameter.constant
                && reading.is_none()
                && Self::widens_atomic_struct(&value.ty, &parameter.ty)
                && let Ok(of) = from
            {
                let target = parameter.ty.omission_removed();
                from = Ok(self.push(
                    value.at,
                    Wired::View {
                        of: Ok(of),
                        ty: target.clone(),
                    },
                    target,
                    false,
                ));
            }
            let changing = order.include(self.site, value);
            if changing && given.is_none() && from.is_ok() {
                bind_expression(&mut self.bound, value);
            }
            let mut input = Input::new(index, parameter, from, Some(position));
            input.note_held(value);
            if let Some(reading) = reading {
                input.reads = reading.reads.clone();
            }
            // TYPE-10: fixed entries taken as an unsized list, including held captures.
            if parameter.constant
                && fixed_for_unsized(self.site.program, &parameter.ty, &value.ty)
                && let Type::List { element, .. } = &value.ty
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
        }
        let defaults = held_defaults(held.defaults);
        for (index, parameter) in parameters.iter().enumerate() {
            // What a channel call leaves out it does not have: a `reset`
            // (SVC-47).
            if interface == Some(InterfaceKind::Channel) {
                break;
            }
            if matches!(parameter.ty, Type::Function(_))
                || inputs[index].is_some()
                || names_instance(parameter)
            {
                continue;
            }
            let declared = placed.original(index);
            let from = if parameter.constant
                && let Some(&slot) = defaults.get(&declared)
            {
                Ok(Operand::Input {
                    index: held.given.len() + slot,
                })
            } else if let Some(timeout) = callee
                .service_options()
                .and_then(|options| options.timeout.as_ref())
                .filter(|_| parameter.configuration && parameter.name == REQUEST_TIMEOUT)
            {
                // SVC-3a: a `request` given as a function has its options
                // with it.
                order.include(self.site, timeout);
                Ok(self.ordinary(timeout))
            } else {
                self.omitted(at, callee, declared, parameter, &mut order)
            };
            let mut input = Input::new(index, parameter, from, None);
            if matches!(input.from, Ok(Operand::Input { .. }))
                && let Some(LeftOut::Default(default)) =
                    left_out(program, callee, declared, parameter)
            {
                input.note_held(&default);
            }
            inputs[index] = Some(input);
        }
        if kind == Some(DeclarationKind::Mesh) {
            // MESH-1, condition 1: the key is the one parameter in parentheses.
            let mut inputs: Vec<_> = inputs.into_iter().flatten().collect();
            let key = inputs
                .iter()
                .position(|input| !parameters[input.parameter].configuration)
                .ok_or_else(|| Unwritten::ruled_out(at, "MESH-1"))?;
            let ask = Ask {
                callee: callee.clone(),
                site: expr.at,
                key: inputs.remove(key),
                options: inputs,
                path,
                chosen: site.instances.chosen(program, callee, arguments),
            };
            let ask = Box::new(ask);
            return Ok(self.push(at, Wired::Ask { ask }, &expr.ty, order.sequenced()));
        }
        let call = Call {
            callee: callee.clone(),
            site: expr.at,
            operation: held
                .named
                .or_else(|| super::binary_symbol(program, expr))
                .unwrap_or(at),
            instance: placed.instance(),
            inputs: inputs.into_iter().flatten().collect(),
            variant: variant.map(|(key, variant)| site.readers.register(key, variant)),
            publishes: Vec::new(),
            path,
            received: None,
            graph: self.anonymous(callee),
            dispatch: None,
            fold: self.fixed_fold(expr),
            positions: self.fixed_map(expr),
        };
        // GEN-6d, FN-17: convert the producer inside its graph, including
        // the child of a map, reduction or capture (MAP-1, RED-5, ERR-7).
        let (mut input, steps) = crate::calls::result_steps(program, callee, &expr.ty);
        let mut output = self.push(
            at,
            Wired::Call {
                call: Box::new(call),
            },
            input,
            order.sequenced(),
        );
        for ty in steps {
            let of = Ok(output);
            let what = match ty {
                Type::Nullable(_) => Wired::View { of, ty: ty.clone() },
                _ => Wired::Read {
                    of,
                    reads: vec![super::Read {
                        kind: super::ReadKind::Tagged,
                        input: input.clone(),
                        input_at: at,
                        ty: ty.clone(),
                        at,
                        test_candidates: None,
                    }],
                    other: None,
                },
            };
            output = self.push(at, what, ty, false);
            input = ty;
        }
        Ok(output)
    }

    /// FN-17: the graph of an anonymous function, which this call alone calls.
    fn anonymous(&self, callee: &Callee) -> Option<Rc<Lowering>> {
        let Callee::Anonymous(function) = callee else {
            return None;
        };
        let site = self.site;
        let typed = (&anonymous_signature(function), &function.body);
        Some(Rc::new(GraphBody::of(
            site.program,
            site.instances,
            site.readers,
            typed,
            site.passes,
        )))
    }

    /// TYPE-10, GEN-5d: `of`, a fixed-size list's connection of the type
    /// `from`, as the unsized list that a parameter of `ty` takes.
    fn grown(&mut self, at: Location, of: Operand, from: &Type, ty: &Type) -> Operand {
        let what = Wired::Unsized {
            of: Ok(of),
            from: omission_removed(self.site.program, from).clone(),
            ty: ty.clone(),
        };
        self.push(at, what, ty, false)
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
                    Ok(default_operand(index, default, self.steps.len()))
                }
                Some(LeftOut::Null) => Ok(Operand::Null {}),
                None => Err(Unwritten::ruled_out(at, "UNIT-8")),
            };
        }
        let ty = &parameter.ty;
        match omitted {
            Some(LeftOut::Default(default))
                if !matches!(ty.omission_removed(), Type::Signal)
                    && !matches!(default.kind, ExprKind::Literal(Value::Null)) =>
            {
                order.include_default(&default);
                let at = default.at;
                // UNIT-8: a null makes only an input "whose type is written
                // `T?`" never valid. That of an `atomic<V?>` is its constant.
                let silent_null = matches!(default.ty, Type::Nullable(_))
                    && written_optional(self.site.program, callee, index, parameter);
                let value = default_operand(index, default, self.steps.len());
                // TYPE-14: a `?` that marks omission is no part of what the
                // constant publishes.
                let published = omission_removed(self.site.program, ty);
                Ok(self.push(
                    at,
                    Wired::Constant {
                        value,
                        ty: published.clone(),
                        silent_null,
                    },
                    ty,
                    false,
                ))
            }
            // UNIT-8: omitted temporal null means silence, never a null tick.
            Some(_) => Ok(self.push(at, Wired::Silent { ty: ty.clone() }, ty, false)),
            None => Err(Unwritten::ruled_out(at, "UNIT-8")),
        }
    }
}

/// UNIT-8, TYPE-14: whether parameter `index` of `callee` is written `T?`. A
/// parameter written `T` is not, "whatever a call binds that parameter to".
fn written_optional(
    program: &Program,
    callee: &Callee,
    index: usize,
    parameter: &Parameter,
) -> bool {
    let declared = callee.declaration().and_then(|(module, declaration)| {
        match program.modules[module].details.get(declaration) {
            Some(Detail::Callable(signature)) => signature.parameters.get(index),
            _ => None,
        }
    });
    matches!(declared.unwrap_or(parameter).ty, Type::Nullable(_))
}

/// True where `value`, written for a temporal parameter of `ty`, is the
/// argument left out (UNIT-8): a `null` where the type is a `V?` of a V that
/// is no ordinary value, whose `?` says only that (TYPE-14).
fn leaves_out(program: &Program, ty: &Type, value: &Expr) -> bool {
    omission_removed(program, ty) != ty && matches!(value.kind, ExprKind::Literal(Value::Null))
}

impl Input {
    /// TYPE-8, EXPR-2: the source type, null-only status and location
    /// before conversion to the configuration parameter's type.
    pub fn configuration_source(&self) -> Option<(&Type, bool, Location)> {
        let value = match self.from.as_ref().ok()? {
            Operand::Value { value } => &value.value,
            Operand::Default { value, .. } => &value.value,
            _ => {
                let (ty, null, at) = self.held_value.as_deref()?;
                return Some((ty, *null, *at));
            }
        };
        Some((&value.ty, crate::code::null_only(value), value.at))
    }

    /// EXPR-2: an input already evaluated by the caller is held before
    /// the conversion to the selected parameter type.
    pub(super) fn note_held(&mut self, value: &Expr) {
        if self.constant.is_some() && matches!(self.from, Ok(Operand::Input { .. })) {
            self.held_value = Some(Box::new((
                value.ty.clone(),
                crate::code::null_only(value),
                value.at,
            )));
        }
    }

    pub(super) fn new(
        index: usize,
        parameter: &Parameter,
        from: Result<Operand, Unwritten>,
        written: Option<usize>,
    ) -> Self {
        Self {
            parameter: index,
            from,
            written,
            reads: Vec::new(),
            entries: None,
            held_value: None,
            constant: parameter
                .constant
                .then(|| (parameter.ty.clone(), parameter.at)),
        }
    }
}

/// The name of core's `map` or `reduce`, where `callee` is a candidate of one,
/// or the operator itself that the analyser still defers.
pub(super) fn core_collection<'p>(program: &'p Program, callee: &Callee) -> Option<&'p str> {
    let (module, declaration) = match callee {
        Callee::DeferredOperator(call) => (call.identity.module, call.identity.declaration),
        _ => callee.declaration()?,
    };
    let name = &*program.modules[module].declarations[declaration].name;
    (Some(module) == program.core() && matches!(name, "map" | "reduce")).then_some(name)
}

/// The place of each held default among `defaults`, by the declared parameter
/// it is of.
pub(super) fn held_defaults(defaults: &[usize]) -> HashMap<usize, usize> {
    let slots = defaults.iter().enumerate();
    slots
        .map(|(slot, &parameter)| {
            note(Work::DefaultSlot);
            (parameter, slot)
        })
        .collect()
}

/// TYPE-10: whether a list of a fixed size is given to an unsized parameter.
fn fixed_for_unsized(program: &Program, parameter: &Type, given: &Type) -> bool {
    matches!(
        (unwidened(parameter), omission_removed(program, given)),
        (
            Type::List { size: None, .. },
            Type::List { size: Some(_), .. }
        )
    )
}

/// TYPE-10, TYPE-14: whether a connection of the type `given` is a fixed-size
/// list, null or not, and a temporal parameter takes it as a growing one. A
/// `list<T, unbounded>` grows already.
fn grows_list(parameter: &Type, given: &Type) -> bool {
    matches!(
        (unwidened(parameter), unwidened(given)),
        (Type::List { size: None, .. }, Type::List { size, .. })
            if fixed_list_size(size.as_ref()).is_some()
    )
}

pub(crate) fn default_operand(parameter: usize, default: DefaultValue, after: usize) -> Operand {
    let value: Box<DefaultExpr> = match default {
        DefaultValue::Declared(expr) => Box::new(expr.clone()),
        DefaultValue::Specialized(expr) => expr,
    };
    Operand::Default {
        parameter,
        value,
        after,
    }
}
