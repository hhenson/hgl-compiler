//! Which compile-time function parameters a value body invokes (FN-17),
//! and which of the operators it requires it calls (GEN-16).
//!
//! A call checks the callee's `expect` lines before its body runs
//! (FN-20), so what a condition invokes counts as the body's. A directly
//! invoked anonymous function is read through its kept bodies (UNIT-8).
//!
//! The summary holds only a slot and the slots given at its invocation.
//! Passing a callable to a body that does not invoke it adds no use. A
//! recursive wrapper can repeat a use, but cannot enlarge the source
//! body's set by producing another runtime instance.

use std::collections::{BTreeSet, HashMap, HashSet};

use hgl_diagnostics::Location;

use crate::hir::{Answer, Argument, Callee, Expr, ExprKind, Stmt, walk_statements};
use crate::program::{DeclarationKind, Program, Role};
use crate::types::{Detail, Type};

use super::{Declared, answer_slots, callback_slots};

/// One use of a callable parameter, or of a requirement, by its position,
/// and the argument slots it receives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Invocation {
    slot: usize,
    supplied: Vec<usize>,
}

/// What one declaration's walk has found: the invocations, and the
/// directly invoked anonymous functions already expanded. Every kept
/// reading of one is expanded once, so nested readings, one for each
/// pass of a CTRL-12 field loop, are walked once each, not once for
/// each path to them.
#[derive(Default)]
struct Gathered {
    found: BTreeSet<Invocation>,
    required: BTreeSet<Invocation>,
    expanded: HashSet<Location>,
}

/// The invoking default parameter, if any, and the invocation (UNIT-8).
type RequirementUses = BTreeSet<(Option<usize>, Invocation)>;

/// Calls of the function parameters of each value declaration.
#[derive(Default)]
pub(super) struct CallbackUses {
    bodies: HashMap<Declared, BTreeSet<Invocation>>,
    /// GEN-16: a requirement invoked by the body (None) or by a
    /// parameter default (Some(slot)), which only an omission selects.
    required: HashMap<Declared, RequirementUses>,
    /// Where each directly invoked anonymous function's kept body is: the
    /// module, and its position in `Module::direct_anonymous`.
    direct: HashMap<Location, Vec<(usize, usize)>>,
    /// How many kept bodies have been handed out, for a test of the
    /// walk's bound.
    #[cfg(test)]
    pub(super) direct_walks: std::cell::Cell<usize>,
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
                        // UNIT-8: even a native declaration with no
                        // statements can have parameter defaults.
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
                        (unit.declarations[index].kind == DeclarationKind::Operator
                            || unit.declarations[index].kind.role() == Some(Role::Value)
                                && (!signature.generics.is_empty()
                                    || signature.parameters.iter().any(|parameter| {
                                        matches!(parameter.ty, Type::Function(_))
                                    })))
                        .then_some((
                            (module, index),
                            statements,
                            conditions,
                        ))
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
                let mut gathered = Gathered::default();
                calls.gather(program, statements, &mut gathered);
                for line in conditions {
                    line.condition.walk(&mut |expression| {
                        calls.gather_call(program, expression, &mut gathered)
                    });
                }
                let known = calls.bodies.entry(declaration).or_default();
                let before = known.len();
                known.extend(gathered.found);
                changed |= known.len() != before;
                changed |= calls.record_required(declaration, None, gathered.required);

                // UNIT-7: a default has no formal values in scope, but
                // its calls use the declaration's own requirements.
                let unit = &program.modules[declaration.0];
                let Some(defaults) = unit.defaults.get(declaration.1) else {
                    continue;
                };
                for (slot, default) in defaults.iter().enumerate() {
                    let Some(default) = default else { continue };
                    if !unit.declarations[declaration.1].declares_default(default) {
                        continue;
                    }
                    let mut used = Gathered::default();
                    default
                        .value
                        .walk(&mut |expr| calls.gather_call(program, expr, &mut used));
                    changed |= calls.record_required(declaration, Some(slot), used.required);
                }
            }
            if !changed {
                return calls;
            }
        }
    }

    fn record_required(
        &mut self,
        declaration: Declared,
        slot: Option<usize>,
        uses: BTreeSet<Invocation>,
    ) -> bool {
        let known = self.required.entry(declaration).or_default();
        let before = known.len();
        known.extend(uses.into_iter().map(|used| (slot, used)));
        known.len() != before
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
                #[cfg(test)]
                self.direct_walks.set(self.direct_walks.get() + 1);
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

    /// Answers invoked by the body or a selected default, with the slots supplied.
    pub(super) fn of_answers<'a>(
        &'a self,
        called: Declared,
        answers: &'a [Answer],
        supplied: &'a [usize],
    ) -> impl Iterator<Item = (Option<usize>, &'a Answer, &'a [usize])> + 'a {
        self.required
            .get(&called)
            .into_iter()
            .flatten()
            .filter(move |(slot, _)| slot.is_none_or(|slot| !supplied.contains(&slot)))
            .filter_map(move |(origin, used)| {
                Some((*origin, answers.get(used.slot)?, used.supplied.as_slice()))
            })
    }

    /// GEN-16: only requirements used by this public initializer need
    /// answers in the operator's own scope.
    pub(super) fn default_uses(
        &self,
        owner: Declared,
        slot: usize,
    ) -> impl Iterator<Item = (usize, &[usize])> {
        self.required
            .get(&owner)
            .into_iter()
            .flatten()
            .filter(move |(origin, _)| *origin == Some(slot))
            .map(|(_, used)| (used.slot, used.supplied.as_slice()))
    }

    /// The enclosing declaration's own requirements that `called` calls
    /// when they are passed on to it in `answers` (GEN-7).
    fn gather_answers(
        &self,
        program: &Program,
        called: Declared,
        answers: &[Answer],
        given: &[usize],
        gathered: &mut Gathered,
    ) {
        for (_, answer, supplied) in self.of_answers(called, answers, given) {
            match answer {
                Answer::Stated(position) => {
                    gathered.required.insert(Invocation {
                        slot: *position,
                        supplied: supplied.to_vec(),
                    });
                }
                Answer::Candidate {
                    operator,
                    module,
                    declaration,
                    requirements,
                    ..
                } => {
                    let target = (*module, *declaration);
                    let slots = answer_slots(program, *operator, target, supplied);
                    self.gather_answers(program, target, requirements, &slots, gathered);
                }
                Answer::Unread => {}
            }
        }
    }

    fn gather(&self, program: &Program, statements: &[Stmt], gathered: &mut Gathered) {
        walk_statements(statements, &mut |expression| {
            self.gather_call(program, expression, gathered)
        });
    }

    fn gather_call(&self, program: &Program, expression: &Expr, gathered: &mut Gathered) {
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
                gathered.found.insert(Invocation {
                    slot: *parameter,
                    supplied: supplied_slots(arguments),
                });
            }
            Callee::Required { requirement, .. } => {
                gathered.required.insert(Invocation {
                    slot: *requirement,
                    supplied: supplied_slots(arguments),
                });
            }
            Callee::Anonymous(callback) => {
                self.gather(program, &callback.body.statements, gathered)
            }
            // UNIT-8: a directly invoked anonymous function, through its
            // kept bodies, as `reads_of` reads it; each location once.
            Callee::Unread | Callee::UnreadWithConnection | Callee::DeferredPackCall => {
                if gathered.expanded.insert(expression.at) {
                    for statements in self.direct_bodies(program, expression.at) {
                        self.gather(program, statements, gathered);
                    }
                }
            }
            _ => {
                let Some(called) = callee.declaration() else {
                    return;
                };
                if !callee.requirements().is_empty() {
                    self.gather_answers(
                        program,
                        called,
                        callee.requirements(),
                        &supplied_slots(arguments),
                        gathered,
                    );
                }
                for (target, supplied) in self.of_call(called, arguments) {
                    match target {
                        Callee::Parameter {
                            parameter,
                            temporal: false,
                        } => {
                            gathered.found.insert(Invocation {
                                slot: *parameter,
                                supplied: supplied.to_vec(),
                            });
                        }
                        Callee::Required { requirement, .. } => {
                            gathered.required.insert(Invocation {
                                slot: *requirement,
                                supplied: supplied.to_vec(),
                            });
                        }
                        Callee::Anonymous(callback) => {
                            self.gather(program, &callback.body.statements, gathered)
                        }
                        _ => {
                            if let Some(called) = target.declaration() {
                                let slots = callback_slots(program, called, supplied);
                                self.gather_answers(
                                    program,
                                    called,
                                    target.requirements(),
                                    &slots,
                                    gathered,
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

/// The parameters `arguments` give, in order and once each.
pub(super) fn supplied_slots(arguments: &[Argument]) -> Vec<usize> {
    let slots = arguments.iter().filter_map(|argument| argument.parameter);
    slots.collect::<BTreeSet<_>>().into_iter().collect()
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
