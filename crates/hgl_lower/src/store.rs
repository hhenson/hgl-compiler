//! Lowering of the run's store keys (CAP-6, TIME-8, TIME-12). The analyser checks
//! keys the source fixes. Here we project keys the node's configuration
//! fixes (FN-1) so targets can check them when the node attaches. Each
//! operation still checks its key as it is evaluated.

use hgl_analyser::StoreKeys;
use std::cell::Cell;

use hgl_analyser::hir::{
    Argument, Body, Callee, Expr, ExprKind, Form, Node, Raise, Value, ValueCategory,
    walk_statement_nodes, walk_statements,
};
use hgl_analyser::{DeclarationKind, Detail, Parameter, Program, Role, Signature, Type};
use hgl_diagnostics::Location;

use crate::calls::{LeftOut, left_out};
use crate::instances::Instances;

/// Whether a declaration is core's recorder, which writes the run's own key
/// (CRUN-8).
pub(crate) fn recorder(program: &Program, module: usize, declaration: usize) -> bool {
    program.core() == Some(module)
        && program.modules[module].declarations[declaration].name == "record"
}

/// Store keys checked when a node attaches (CAP-6, TIME-8).
pub struct Keys {
    /// Each key expressed in the node's configuration, with its check's
    /// source location in [`Expr::at`].
    pub values: Vec<Expr>,
    /// Whether this is core's recorder, which writes the run's key (CRUN-8).
    pub recorder: bool,
}

impl Keys {
    /// Find the attachment checks of a node or source. Use its instance's
    /// signature and body for a specialised declaration.
    pub fn of(
        program: &Program,
        instances: &Instances,
        module: usize,
        declaration: usize,
        signature: &Signature,
        body: &Body,
    ) -> Self {
        let recorder = recorder(program, module, declaration);
        let mut keys = Self {
            values: Vec::new(),
            recorder,
        };
        if recorder {
            return keys;
        }
        let Some(store) = program.capability_type("global_state") else {
            return keys;
        };
        let mut trace = ForwardedKeys {
            program,
            instances,
            store,
            path: Vec::new(),
            remaining: Cell::new(1 << 16),
        };
        let bindings = Bindings::Configuration(&signature.parameters);
        walk_statement_nodes(&body.statements, &mut |node| {
            let Node::Expression(Expr {
                kind: ExprKind::Call {
                    callee, arguments, ..
                },
                at,
                ..
            }) = node
            else {
                return;
            };
            if let Some(key) = program.store_key_argument(callee, arguments) {
                keys.read(program, key, bindings, &trace.remaining);
            } else {
                trace.call(callee, arguments, bindings, *at, &mut keys);
            }
        });
        keys
    }

    /// Record a key for attachment as its node's configuration fixes it.
    /// A key that differs between the calls of a cycle on this route is
    /// left to its operation (TIME-8), as is one the source check proved,
    /// and one that cannot be written with the configuration.
    fn read(
        &mut self,
        program: &Program,
        key: &Expr,
        bindings: Bindings<'_>,
        remaining: &Cell<usize>,
    ) {
        if (program.store_key_at_execution(key) && !bindings.proves_fixed(program, key))
            || bindings.changes(program, key)
            || source_safe(program, key)
        {
            return;
        }
        if let Some(projected) = project(program, key, bindings, remaining)
            && !source_safe(program, &projected)
        {
            self.values.push(projected);
        }
    }
}

/// Follow fixed arguments through value helpers that borrow the run's store.
struct ForwardedKeys<'a> {
    program: &'a Program,
    instances: &'a Instances,
    store: Type,
    path: Vec<((usize, usize), Option<String>)>,
    remaining: Cell<usize>,
}

/// What the locals of the code being followed stand for.
#[derive(Clone, Copy)]
enum Bindings<'a> {
    /// The node's own hooks: its `const` parameters are its configuration.
    Configuration(&'a [Parameter]),
    /// A helper's parameters, as the route followed gives them.
    Given(&'a [Parameter], &'a [Binding]),
}

/// One parameter of a helper on the route followed.
#[derive(Default)]
struct Binding {
    /// Its value in the node's configuration, where it can be written so.
    value: Option<Expr>,
    /// Whether it can differ between the calls of a cycle on this route
    /// (TIME-8): its key is then checked at the operation, not here.
    changing: bool,
}

impl Bindings<'_> {
    /// Whether `value` reads a parameter that varies on this route.
    fn changes(self, program: &Program, value: &Expr) -> bool {
        let Self::Given(parameters, bindings) = self else {
            return false;
        };
        program
            .store_input_slots(value, parameters)
            .iter()
            .any(|slot| bindings.get(*slot).is_some_and(|binding| binding.changing))
    }

    /// A reified literal still reads the parameter at its lexical location.
    fn proves_fixed(self, program: &Program, value: &Expr) -> bool {
        let Self::Given(parameters, bindings) = self else {
            return false;
        };
        let slots = program.store_input_slots(value, parameters);
        !slots.is_empty()
            && slots
                .iter()
                .all(|slot| bindings.get(*slot).is_some_and(|binding| !binding.changing))
    }
}

impl ForwardedKeys<'_> {
    fn call(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
        caller: Bindings<'_>,
        at: Location,
        keys: &mut Keys,
    ) {
        let Some((module, declaration)) = callee.declaration() else {
            return;
        };
        let program = self.program;
        let unit = &program.modules[module];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
            return;
        };
        let declared = &unit.declarations[declaration];
        if !matches!(
            declared.kind,
            DeclarationKind::Function(Role::Value)
                | DeclarationKind::Implementation(Role::Value, _)
        ) || !signature
            .parameters
            .iter()
            .any(|parameter| parameter.ty == self.store)
        {
            return;
        }
        let identity = (module, declaration);
        let instance = self.instances.find_call(program, callee, arguments);
        // Different specializations can revisit one declaration on a finite
        // route. The suffix identifies the lowered instance within its owner.
        let route = (identity, instance.map(|instance| instance.suffix.clone()));
        // The source classification already says which keys can change
        // on the way round. Follow the fixed ones once through the cycle;
        // a helper reached again by another route is followed again, with
        // that route's bindings.
        if self.path.contains(&route) {
            return;
        }
        // A route not followed leaves its keys to their operations.
        if spend(&self.remaining).is_none() || self.path.len() == 64 {
            return;
        }
        let (signature, body) = if let Some(instance) = instance {
            (&instance.signature, &instance.body)
        } else {
            let Some(body) = unit.bodies.get(declaration).and_then(Option::as_ref) else {
                return;
            };
            (signature, body)
        };
        // Project only fixed expressions before proving entry aliases. Two
        // ports supplied by one caller binding must remain one key here too.
        let route_arguments: Vec<_> = arguments
            .iter()
            .map(|argument| {
                let value = project(program, &argument.value, caller, &self.remaining)
                    .unwrap_or_else(|| argument.value.clone());
                Argument {
                    value,
                    ..argument.clone()
                }
            })
            .collect();
        let fixed: Vec<_> = signature
            .parameters
            .iter()
            .enumerate()
            .map(|(slot, parameter)| {
                if !parameter.constant {
                    return Binding::default();
                }
                let declared_slot =
                    instance.map_or(slot, |instance| instance.original_parameter(slot));
                let written = arguments.iter().find(|argument| {
                    instance.map_or(argument.parameter, |instance| instance.parameter(argument))
                        == Some(slot)
                });
                // TIME-8: a parameter its cycle changes varies on every
                // route, and one given a varying key varies on this one.
                if program.store_key_changes_in_call(callee, &route_arguments, declared_slot)
                    || written.is_some_and(|argument| {
                        caller.changes(program, &argument.value)
                            || (program.store_key_at_execution(&argument.value)
                                && !caller.proves_fixed(program, &argument.value))
                    })
                {
                    return Binding {
                        value: None,
                        changing: true,
                    };
                }
                let value = match written {
                    Some(written) => project(program, &written.value, caller, &self.remaining),
                    None => left_out(program, callee, declared_slot, parameter).and_then(|left| {
                        match left {
                            LeftOut::Default(default) => project(
                                program,
                                &default,
                                Bindings::Given(&[], &[]),
                                &self.remaining,
                            ),
                            LeftOut::Null => Some(Expr {
                                kind: ExprKind::Literal(Value::Null),
                                ty: parameter.ty.clone(),
                                at,
                                category: ValueCategory::Value,
                                widened: false,
                            }),
                        }
                    }),
                };
                Binding {
                    value,
                    changing: false,
                }
            })
            .collect();
        self.path.push(route);
        walk_statements(&body.statements, &mut |expression| {
            let ExprKind::Call {
                callee, arguments, ..
            } = &expression.kind
            else {
                return;
            };
            let bindings = Bindings::Given(&signature.parameters, &fixed);
            if let Some(key) = program.store_key_argument(callee, arguments) {
                keys.read(program, key, bindings, &self.remaining);
            } else {
                self.call(callee, arguments, bindings, expression.at, keys);
            }
        });
        self.path.pop();
    }
}

/// Express a helper's fixed value using its caller's bindings. Only fixed reads
/// and Core's primitive operators may be repeated without running helper code.
fn project(
    program: &Program,
    value: &Expr,
    bindings: Bindings<'_>,
    remaining: &Cell<usize>,
) -> Option<Expr> {
    spend(remaining)?;
    let read = |value: &Expr| project(program, value, bindings, remaining);
    let kind = match &value.kind {
        ExprKind::Local(slot) | ExprKind::Narrowed(slot) => {
            return match bindings {
                Bindings::Given(_, fixed) => {
                    let value = fixed.get(*slot)?.value.as_ref()?;
                    value.walk(&mut |_| {
                        let _ = spend(remaining);
                    });
                    (remaining.get() != 0).then(|| value.clone())
                }
                Bindings::Configuration(parameters) => parameters
                    .get(*slot)
                    .filter(|parameter| parameter.constant)
                    .map(|_| value.clone()),
            };
        }
        ExprKind::Literal(_)
        | ExprKind::Constant { .. }
        | ExprKind::EnumMember { .. }
        | ExprKind::GenericValue { .. } => return Some(value.clone()),
        ExprKind::Field { base, member } => ExprKind::Field {
            base: Box::new(read(base)?),
            member: *member,
        },
        ExprKind::Index { base, index } => ExprKind::Index {
            base: Box::new(read(base)?),
            index: Box::new(read(index)?),
        },
        ExprKind::Widen(inner) => ExprKind::Widen(Box::new(read(inner)?)),
        ExprKind::NullableValue(inner) => ExprKind::NullableValue(Box::new(read(inner)?)),
        ExprKind::Raised { result, .. } => ExprKind::Raised {
            result: Box::new(read(result)?),
            raise: Raise::Build,
        },
        ExprKind::OrNull { result, reader } => ExprKind::OrNull {
            result: Box::new(read(result)?),
            reader: *reader,
        },
        ExprKind::NullRead { value, code, .. } => ExprKind::NullRead {
            value: Box::new(read(value)?),
            raise: Raise::Build,
            code,
        },
        ExprKind::EnumFrom {
            module,
            declaration,
            value,
        } => ExprKind::EnumFrom {
            module: *module,
            declaration: *declaration,
            value: Box::new(read(value)?),
        },
        ExprKind::Unary { operator, operand } => ExprKind::Unary {
            operator: *operator,
            operand: Box::new(read(operand)?),
        },
        ExprKind::Binary {
            operator,
            left,
            right,
            test_candidates,
        } => ExprKind::Binary {
            operator: *operator,
            left: Box::new(read(left)?),
            right: Box::new(read(right)?),
            test_candidates: *test_candidates,
        },
        ExprKind::Call {
            callee,
            form: Form::Binary(_) | Form::Unary(_),
            ..
        } if callee.declaration().is_some_and(|(module, declaration)| {
            program.core() == Some(module)
                && matches!(
                    program.modules[module].declarations[declaration].kind,
                    DeclarationKind::NativeCandidate(Role::Value, _)
                )
        }) =>
        {
            let ExprKind::Call {
                mut arguments,
                callee,
                form,
                text,
                braced,
                lifted,
            } = value.kind.clone()
            else {
                unreachable!()
            };
            for argument in &mut arguments {
                argument.value = read(&argument.value)?;
            }
            ExprKind::Call {
                callee,
                arguments,
                form,
                text,
                braced,
                lifted,
            }
        }
        _ => return None,
    };
    Some(Expr {
        kind,
        ..value.clone()
    })
}

fn spend(remaining: &Cell<usize>) -> Option<()> {
    remaining.set(remaining.get().checked_sub(1)?);
    Some(())
}

fn source_safe(program: &Program, key: &Expr) -> bool {
    program
        .source_store_key(key)
        .is_some_and(|key| key != "run.output")
}
