//! Which compile-time function parameters a value body invokes (FN-17).
//!
//! A call checks the callee's `expect` lines before its body runs
//! (FN-20), so what a condition invokes counts as the body's. A directly
//! invoked anonymous function is read through its kept bodies (UNIT-8).
//!
//! The summary holds only a slot and the slots given at its invocation.
//! Passing a callable to a body that does not invoke it adds no use. A
//! recursive wrapper can repeat a use, but cannot enlarge the source
//! body's set by producing another runtime instance.

use std::collections::{BTreeSet, HashMap};

use hgl_diagnostics::Location;

use crate::hir::{Argument, Callee, Expr, ExprKind, Stmt, walk_statements};
use crate::program::{Program, Role};
use crate::types::{Detail, Type};

use super::Declared;

/// One use of a callable parameter and the argument slots it receives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Invocation {
    slot: usize,
    supplied: Vec<usize>,
}

/// Calls of the function parameters of each value declaration.
#[derive(Default)]
pub(super) struct CallbackUses {
    bodies: HashMap<Declared, BTreeSet<Invocation>>,
    /// Where each directly invoked anonymous function's kept body is: the
    /// module, and its position in `Module::direct_anonymous`.
    direct: HashMap<Location, Vec<(usize, usize)>>,
}

impl CallbackUses {
    /// Propagate each invocation through the written calls that can reach it.
    pub(super) fn of(program: &Program) -> Self {
        let declarations: Vec<_> = program
            .modules
            .iter()
            .enumerate()
            .flat_map(|(module, unit)| {
                unit.bodies
                    .iter()
                    .enumerate()
                    .filter_map(move |(index, body)| {
                        // A native declaration has no body, but may
                        // still have `expect` lines.
                        let statements = body
                            .as_ref()
                            .map_or(&[][..], |body| body.statements.as_slice());
                        let Detail::Callable(signature) = unit.details.get(index)? else {
                            return None;
                        };
                        let conditions = unit
                            .expectations
                            .get(index)
                            .map_or(&[][..], |lines| lines.lines.as_slice());
                        (unit.declarations[index].kind.role() == Some(Role::Value)
                            && signature
                                .parameters
                                .iter()
                                .any(|parameter| matches!(parameter.ty, Type::Function(_))))
                        .then_some(((module, index), statements, conditions))
                    })
            })
            .collect();
        let mut calls = Self::default();
        for (module, unit) in program.modules.iter().enumerate() {
            for (index, kept) in unit.direct_anonymous.iter().enumerate() {
                calls
                    .direct
                    .entry(kept.at)
                    .or_default()
                    .push((module, index));
            }
        }
        loop {
            let mut changed = false;
            for &(declaration, statements, conditions) in &declarations {
                let mut found = BTreeSet::new();
                calls.gather(program, statements, &mut found);
                for line in conditions {
                    line.condition
                        .walk(&mut |expression| calls.gather_call(program, expression, &mut found));
                }
                let known = calls.bodies.entry(declaration).or_default();
                let before = known.len();
                known.extend(found);
                changed |= known.len() != before;
            }
            if !changed {
                return calls;
            }
        }
    }

    /// The checked bodies of the directly invoked anonymous function
    /// written at `at`; one for each time it was read.
    pub(super) fn direct_bodies<'a>(
        &'a self,
        program: &'a Program,
        at: Location,
    ) -> impl Iterator<Item = &'a [Stmt]> + 'a {
        self.direct
            .get(&at)
            .into_iter()
            .flatten()
            .map(|&(module, index)| {
                program.modules[module].direct_anonymous[index]
                    .statements
                    .as_slice()
            })
    }

    /// The concrete callable arguments that this call's body invokes.
    pub(super) fn of_call<'a>(
        &'a self,
        called: Declared,
        arguments: &'a [Argument],
    ) -> impl Iterator<Item = (&'a Callee, &'a [usize])> + 'a {
        self.bodies
            .get(&called)
            .into_iter()
            .flatten()
            .filter_map(move |used| {
                Some((
                    supplied_target(arguments, used.slot)?,
                    used.supplied.as_slice(),
                ))
            })
    }

    fn gather(&self, program: &Program, statements: &[Stmt], found: &mut BTreeSet<Invocation>) {
        walk_statements(statements, &mut |expression| {
            self.gather_call(program, expression, found)
        });
    }

    fn gather_call(&self, program: &Program, expression: &Expr, found: &mut BTreeSet<Invocation>) {
        let ExprKind::Call {
            callee, arguments, ..
        } = &expression.kind
        else {
            return;
        };
        match callee {
            Callee::Parameter {
                parameter,
                temporal: false,
            } => {
                let mut supplied: Vec<_> = arguments
                    .iter()
                    .filter_map(|argument| argument.parameter)
                    .collect();
                supplied.sort_unstable();
                supplied.dedup();
                found.insert(Invocation {
                    slot: *parameter,
                    supplied,
                });
            }
            Callee::Anonymous(callback) => self.gather(program, &callback.body.statements, found),
            // UNIT-8: a directly invoked anonymous function, through its
            // kept bodies, as `reads_of` reads it.
            Callee::Unread | Callee::UnreadWithConnection | Callee::DeferredPackCall => {
                for statements in self.direct_bodies(program, expression.at) {
                    self.gather(program, statements, found);
                }
            }
            _ => {
                let Some(called) = callee.declaration() else {
                    return;
                };
                for (target, supplied) in self.of_call(called, arguments) {
                    match target {
                        Callee::Parameter {
                            parameter,
                            temporal: false,
                        } => {
                            found.insert(Invocation {
                                slot: *parameter,
                                supplied: supplied.to_vec(),
                            });
                        }
                        Callee::Anonymous(callback) => {
                            self.gather(program, &callback.body.statements, found)
                        }
                        _ => {}
                    }
                }
            }
        }
    }
}

fn supplied_target(arguments: &[Argument], slot: usize) -> Option<&Callee> {
    arguments
        .iter()
        .find_map(|argument| match &argument.value.kind {
            ExprKind::StaticCallable(target) if argument.parameter == Some(slot) => {
                Some(target.as_ref())
            }
            _ => None,
        })
}
