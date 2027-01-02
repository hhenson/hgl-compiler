//! Which compile-time function parameters a value body invokes (FN-17),
//! and which of the operators it requires it calls (GEN-16).
//!
//! A call checks the callee's `expect` lines before its body runs
//! (FN-20), so what a condition invokes counts as the body's. A directly
//! invoked anonymous function is read through its kept bodies (UNIT-8).
//!
//! Requirement summaries also keep the written call and its public bindings.
//! Passing a callable to a body that does not invoke it adds no use. A
//! recursive wrapper can repeat a use, but cannot enlarge the source
//! body's set by producing another runtime instance.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use hgl_diagnostics::Location;

use crate::expected_calls::instance_of;
use crate::hir::{Answer, Argument, Callee, Expr, ExprKind, Stmt, walk_statements};
use crate::instance_set::{GenericArg, Instance, InstanceKey};
use crate::program::{DeclarationKind, Program, Role};
use crate::types::{Argument as Generic, Detail, Type};

use super::{Declared, answer_slots, callback_slots};

/// One use of a callable parameter, or of a requirement, by its position,
/// and the argument slots it receives.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Invocation {
    slot: usize,
    supplied: Vec<usize>,
}

/// A body whose invocations are summarised.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Body {
    /// As it is declared.
    Written(Declared),
    /// That of one instance.
    Made(InstanceKey),
}

/// Walks each of `count` bodies in order, and again in the next round where a
/// summary it read has grown since: in this round when it comes after the one
/// that grew. `walk` says whether the summary of the body, which `body` names,
/// has grown, and which it read.
fn settle(
    count: usize,
    body: impl Fn(usize) -> Body,
    mut walk: impl FnMut(usize) -> (bool, HashSet<Body>),
) {
    let mut readers: HashMap<Body, BTreeSet<usize>> = HashMap::new();
    let mut pending: BTreeSet<usize> = (0..count).collect();
    let mut next: BTreeSet<usize> = BTreeSet::new();
    loop {
        while let Some(position) = pending.pop_first() {
            let (changed, consulted) = walk(position);
            for called in consulted {
                readers.entry(called).or_default().insert(position);
            }
            if changed && let Some(readers) = readers.get(&body(position)) {
                for &reader in readers {
                    if reader > position {
                        pending.insert(reader);
                    } else {
                        next.insert(reader);
                    }
                }
            }
        }
        if next.is_empty() {
            return;
        }
        std::mem::swap(&mut pending, &mut next);
    }
}

/// What one declaration's walk has found: the invocations, and the
/// directly invoked anonymous functions already expanded. Every kept
/// reading of one is expanded once, so nested readings, one for each
/// pass of a CTRL-12 field loop, are walked once each, not once for
/// each path to them.
#[derive(Default)]
struct Gathered {
    found: BTreeSet<Invocation>,
    required: Vec<Required>,
    expanded: HashSet<Location>,
    /// The bodies whose summaries were read: when one of them grows,
    /// this walk can find more.
    consulted: HashSet<Body>,
}

/// The invoking default parameter, if any, and the invocation (UNIT-8).
type RequirementUses = Vec<(Option<usize>, Required)>;

/// GEN-16: the public arguments belong to the invocation. A relay can
/// supply its own requirement as evidence for a different owner's default.
#[derive(Clone)]
pub(super) struct Required {
    at: Location,
    pub(super) slot: usize,
    pub(super) supplied: Vec<usize>,
    /// The summary node through which this use was reached, if forwarded.
    origin: Option<usize>,
    public: Vec<Generic>,
}

impl Required {
    fn new(at: Location, slot: usize, public: &[Generic], supplied: Vec<usize>) -> Self {
        Self {
            at,
            slot,
            public: public.to_vec(),
            supplied,
            origin: None,
        }
    }

    // GEN-16: fixed-point identity must be reflexive even for an
    // unevaluated constant, including one nested in a type. Keep the
    // original arguments for substitution when the use is forwarded.
    fn public_keys<'a>(&'a self, program: &'a Program) -> impl Iterator<Item = GenericArg> + 'a {
        self.public.iter().map(|arg| GenericArg::of(program, arg))
    }

    /// Place the operator's arguments in the calling instance (GEN-7).
    pub(super) fn placed(
        &self,
        program: &Program,
        called: Declared,
        arguments: &[Generic],
    ) -> Vec<Generic> {
        let Detail::Callable(signature) = &program.modules[called.0].details[called.1] else {
            return Vec::new();
        };
        let map: Vec<_> = signature
            .generics
            .iter()
            .map(|g| g.at)
            .zip(arguments)
            .collect();
        self.public
            .iter()
            .map(|arg| crate::substitution::placed(arg, &map))
            .collect()
    }
}

/// UNIT-8: one node per use in a body or initializer. Two defaults
/// forwarding the same requirement share the summaries below them.
struct Origin {
    initializer: Option<(Declared, usize)>,
    via: BTreeSet<usize>,
}

/// Calls of the function parameters of each value declaration.
#[derive(Default)]
pub(super) struct CallbackUses {
    bodies: HashMap<Body, BTreeSet<Invocation>>,
    /// Whether `bodies` has those of instances.
    instances: bool,
    /// GEN-16: a requirement invoked by the body (None) or by a
    /// parameter default (Some(slot)), which only an omission selects.
    required: HashMap<Declared, RequirementUses>,
    origins: Vec<Origin>,
    /// Where each directly invoked anonymous function's kept body is: the
    /// module, and its position in `Module::direct_anonymous`.
    direct: HashMap<Location, Vec<(usize, usize)>>,
    /// How many kept bodies have been handed out, for a test of the
    /// walk's bound.
    #[cfg(test)]
    pub(super) direct_walks: std::cell::Cell<usize>,
    /// How many times a body was walked, for a test of the bound.
    #[cfg(test)]
    pub(super) walks: usize,
    /// How many arguments calls were asked for a target, for a test of the
    /// bound.
    #[cfg(test)]
    arguments_read: std::cell::Cell<usize>,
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
        settle(
            declarations.len(),
            |position| Body::Written(declarations[position].0),
            |position| {
                let (declaration, statements, conditions) = declarations[position];
                let mut gathered = Gathered::default();
                calls.gather(program, statements, &mut gathered);
                for line in conditions {
                    line.condition.walk(&mut |expression| {
                        calls.gather_call(program, expression, &mut gathered)
                    });
                }
                let mut changed = calls.record_found(Body::Written(declaration), gathered.found);
                changed |= calls.record_required(program, declaration, None, gathered.required);
                let mut consulted = gathered.consulted;

                // UNIT-7: a default has no formal values in scope, but
                // its calls use the declaration's own requirements.
                let unit = &program.modules[declaration.0];
                let defaults = unit.defaults.get(declaration.1);
                for (slot, default) in defaults.into_iter().flatten().enumerate() {
                    let Some(default) = default else { continue };
                    if !unit.declarations[declaration.1].declares_default(default) {
                        continue;
                    }
                    let mut used = Gathered::default();
                    default
                        .value
                        .walk(&mut |expr| calls.gather_call(program, expr, &mut used));
                    changed |=
                        calls.record_required(program, declaration, Some(slot), used.required);
                    consulted.extend(used.consulted);
                }
                (changed, consulted)
            },
        );
        calls
    }

    /// These uses, and those of each of `instances`, read from its own body:
    /// a test's view selects other candidates than the written body does
    /// (TST-1), and each instance of a generic function its own (GEN-7).
    /// Requirements are left out, since an instance has its answers in place.
    pub(super) fn in_instances(&self, program: &Program, instances: &[Arc<Instance>]) -> Self {
        let mut calls = Self {
            bodies: self.bodies.clone(),
            instances: true,
            direct: self.direct.clone(),
            ..Self::default()
        };
        // One that is not among them is read as it is written, so each of
        // them is known from the start.
        let made = |instance: &Arc<Instance>| Body::Made(instance.key().clone());
        calls
            .bodies
            .extend(instances.iter().map(|one| (made(one), BTreeSet::new())));
        settle(
            instances.len(),
            |position| made(&instances[position]),
            |position| {
                let instance = &instances[position];
                let mut gathered = Gathered::default();
                calls.gather(program, &instance.body().statements, &mut gathered);
                if let Some(lines) = instance.expectations() {
                    calls.gather(program, &lines.as_body().statements, &mut gathered);
                }
                let changed = calls.record_found(made(instance), gathered.found);
                (changed, gathered.consulted)
            },
        );
        calls
    }

    /// Adds `found` to the invocations of `body`. True where one is new.
    fn record_found(&mut self, body: Body, found: BTreeSet<Invocation>) -> bool {
        #[cfg(test)]
        {
            self.walks += 1;
        }
        let known = self.bodies.entry(body).or_default();
        let before = known.len();
        known.extend(found);
        known.len() != before
    }

    fn record_required(
        &mut self,
        program: &Program,
        declaration: Declared,
        slot: Option<usize>,
        uses: Vec<Required>,
    ) -> bool {
        let known = self.required.entry(declaration).or_default();
        let before = known.len();
        for mut used in uses {
            let via = used.origin;
            let matching = known.iter().filter(|(local, old)| {
                *local == slot
                    && old.at == used.at
                    && old.slot == used.slot
                    && old.supplied == used.supplied
            });
            if let Some(node) = matching
                .clone()
                .find(|(_, old)| old.public_keys(program).eq(used.public_keys(program)))
                .and_then(|(_, old)| old.origin)
            {
                // Existing parents already refer to this node. A new edge
                // needs no further propagation through the fixed point.
                self.origins[node].via.extend(via);
                continue;
            }
            // A recursive relay can keep nesting its generic arguments.
            // Stop when we revisit this written use on the same path.
            if let Some(parent) = via
                && matching
                    .filter_map(|(_, old)| old.origin)
                    .any(|node| reachable(&self.origins, parent).contains(&node))
            {
                continue;
            }
            used.origin = Some(self.origins.len());
            self.origins.push(Origin {
                initializer: slot.map(|slot| (declaration, slot)),
                via: via.into_iter().collect(),
            });
            known.push((slot, used));
        }
        known.len() != before
    }

    /// All selected default sites on the way to this answer (UNIT-8).
    pub(super) fn initializers(&self, used: &Required) -> BTreeSet<(Declared, usize)> {
        let Some(root) = used.origin else {
            return BTreeSet::new();
        };
        reachable(&self.origins, root)
            .into_iter()
            .filter_map(|node| self.origins[node].initializer)
            .collect()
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
        self.of_body(&Body::Written(called), arguments)
            .map(|(target, _, supplied)| (target, supplied))
    }

    /// Those that `call`, of `called` with `arguments`, has invoked by the
    /// body of its own instance, where that is known. Each comes with the
    /// argument it is written as.
    pub(super) fn of_made_call<'a>(
        &'a self,
        program: &Program,
        call: &Expr,
        called: Declared,
        arguments: &'a [Argument],
    ) -> impl Iterator<Item = (&'a Callee, &'a Expr, &'a [usize])> + 'a {
        self.of_body(&self.body_of(program, call, called, arguments), arguments)
    }

    /// The body whose invocations count for `call`: that of the instance it
    /// makes in a tests' view, where [`Self::in_instances`] has it.
    fn body_of(
        &self,
        program: &Program,
        call: &Expr,
        called: Declared,
        arguments: &[Argument],
    ) -> Body {
        let given =
            |argument: &Argument| matches!(argument.value.kind, ExprKind::StaticCallable(_));
        let in_tests = matches!(&call.kind, ExprKind::Call { callee, .. }
            if callee.test_candidates().is_some());
        if in_tests
            && self.instances
            && arguments.iter().any(given)
            && let Some((key, _)) = instance_of(program, call)
        {
            let made = Body::Made(key);
            if self.bodies.contains_key(&made) {
                return made;
            }
        }
        Body::Written(called)
    }

    fn of_body<'a>(
        &'a self,
        body: &Body,
        arguments: &'a [Argument],
    ) -> impl Iterator<Item = (&'a Callee, &'a Expr, &'a [usize])> + use<'a> {
        let uses = self.bodies.get(body).filter(|uses| !uses.is_empty());
        let targets = match uses {
            Some(_) => {
                #[cfg(test)]
                self.arguments_read
                    .set(self.arguments_read.get() + arguments.len());
                supplied_targets(arguments)
            }
            None => HashMap::new(),
        };
        uses.into_iter().flatten().filter_map(move |used| {
            let &(target, value) = targets.get(&used.slot)?;
            Some((target, value, used.supplied.as_slice()))
        })
    }

    /// Answers invoked by the body or a selected default, with the slots supplied.
    pub(super) fn of_answers<'a>(
        &'a self,
        called: Declared,
        answers: &'a [Answer],
        supplied: &'a [usize],
    ) -> impl Iterator<Item = (&'a Answer, &'a Required)> + 'a {
        self.required
            .get(&called)
            .into_iter()
            .flatten()
            .filter(move |(slot, _)| slot.is_none_or(|slot| !supplied.contains(&slot)))
            .filter_map(move |(_, used)| Some((answers.get(used.slot)?, used)))
    }

    /// GEN-16: only requirements used by this public initializer need
    /// answers in the operator's own scope.
    pub(super) fn default_uses(
        &self,
        owner: Declared,
        slot: usize,
    ) -> impl Iterator<Item = &Required> {
        self.required
            .get(&owner)
            .into_iter()
            .flatten()
            .filter(move |(origin, _)| *origin == Some(slot))
            .map(|(_, used)| used)
    }

    /// The enclosing declaration's own requirements that `called` calls
    /// when they are passed on to it in `answers` (GEN-7).
    fn gather_answers(
        &self,
        program: &Program,
        called: Declared,
        arguments: &[Generic],
        answers: &[Answer],
        given: &[usize],
        gathered: &mut Gathered,
    ) {
        gathered.consulted.insert(Body::Written(called));
        for (answer, used) in self.of_answers(called, answers, given) {
            match answer {
                Answer::Stated(position) => {
                    gathered.required.push(Required {
                        slot: *position,
                        public: used.placed(program, called, arguments),
                        ..used.clone()
                    });
                }
                Answer::Candidate {
                    operator,
                    module,
                    declaration,
                    generics,
                    requirements,
                    ..
                } => {
                    let target = (*module, *declaration);
                    let slots = answer_slots(program, *operator, target, &used.supplied);
                    self.gather_answers(program, target, generics, requirements, &slots, gathered);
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
            Callee::Required {
                requirement,
                operator_generics,
                ..
            } => {
                gathered.required.push(Required::new(
                    expression.at,
                    *requirement,
                    operator_generics,
                    supplied_slots(arguments),
                ));
            }
            Callee::Anonymous(callback) => {
                self.gather(program, &callback.body.statements, gathered)
            }
            // UNIT-8: a directly invoked anonymous function, through its
            // kept bodies, as `reads_of` reads it; each location once.
            Callee::Unread
            | Callee::UnreadWithConnection
            | Callee::UnreadWithoutResult
            | Callee::DeferredPackCall => {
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
                        callee.generics(),
                        callee.requirements(),
                        &supplied_slots(arguments),
                        gathered,
                    );
                }
                // TST-1: in the ordinary pass, a module function called in a
                // view with test candidates selects among them; `in_instances`
                // reads its instance instead of its production body.
                if !self.instances
                    && callee
                        .test_candidates()
                        .is_some_and(|view| view.has_test_candidates(program))
                    && program.modules[called.0].declarations[called.1]
                        .test_owner
                        .is_none()
                {
                    return;
                }
                let body = self.body_of(program, expression, called, arguments);
                gathered.consulted.insert(body.clone());
                for (target, _, supplied) in self.of_body(&body, arguments) {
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
                        Callee::Required {
                            requirement,
                            operator_generics,
                            ..
                        } => {
                            gathered.required.push(Required::new(
                                expression.at,
                                *requirement,
                                operator_generics,
                                supplied.to_vec(),
                            ));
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
                                    target.generics(),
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

/// Walk shared branches and recursive links once per node.
fn reachable(graph: &[Origin], root: usize) -> BTreeSet<usize> {
    let mut seen = BTreeSet::new();
    let mut pending = vec![root];
    while let Some(node) = pending.pop() {
        if seen.insert(node) {
            pending.extend(&graph[node].via);
        }
    }
    seen
}

/// The parameters `arguments` give, in order and once each.
pub(super) fn supplied_slots(arguments: &[Argument]) -> Vec<usize> {
    let slots = arguments.iter().filter_map(|argument| argument.parameter);
    slots.collect::<BTreeSet<_>>().into_iter().collect()
}

/// The callable known where it is written that each parameter is given: the
/// first, where a pack is given several.
fn supplied_targets(arguments: &[Argument]) -> HashMap<usize, (&Callee, &Expr)> {
    let mut targets = HashMap::new();
    for argument in arguments {
        if let ExprKind::StaticCallable(target) = &argument.value.kind
            && let Some(slot) = argument.parameter
        {
            targets
                .entry(slot)
                .or_insert((target.as_ref(), &argument.value));
        }
    }
    targets
}

/// The typed program of `text`, module `m`, and the position of that module.
/// `text` has no errors; it can have warnings.
#[cfg(test)]
pub(super) fn typed(text: &str) -> (Program, usize) {
    use hgl_diagnostics::Diagnostics;
    use hgl_source::SourceMap;

    let mut sources = SourceMap::new();
    let mut diagnostics = Diagnostics::new();
    let mut files: Vec<_> = crate::CORE_FILES
        .iter()
        .map(|&(name, text)| sources.add(name, text).unwrap())
        .collect();
    files.push(sources.add("m.hgl", text).unwrap());
    let program = crate::tests::analyse_files(&sources, &files, &mut diagnostics);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
    let module = program
        .modules
        .iter()
        .position(|unit| unit.path == "m")
        .unwrap();
    (program, module)
}

/// UNIT-8, FN-17: along a chain of relays, a declaration is walked again only
/// where a summary it reads has grown, in either order of the chain.
#[test]
fn a_chain_of_relays_is_walked_a_fixed_number_of_times() {
    const FORM: &str = "(f: const fn(i64) -> i64) -> i64 =>";
    let walks = |relays: usize, callers_first: bool| {
        let mut lines: Vec<String> = (0..relays)
            .map(|relay| format!("const fn r{relay}{FORM} r{}(f)\n", relay + 1))
            .collect();
        lines.push(format!("const fn r{relays}{FORM} f(1)\n"));
        if !callers_first {
            lines.reverse();
        }
        let (program, module) = typed(&format!("module m\n{}", lines.concat()));
        let calls = CallbackUses::of(&program);
        for relay in 0..=relays {
            let declared = program.modules[module].scope[&format!("r{relay}")][0];
            assert_eq!(
                calls.bodies[&Body::Written((module, declared))].len(),
                1,
                "r{relay}"
            );
        }
        calls.walks
    };
    for callers_first in [false, true] {
        // Core's own declarations are walked the same number of times in
        // each program, so what more relays add is theirs alone.
        let (fewer, more) = (walks(16, callers_first), walks(32, callers_first));
        assert!(more - fewer <= 2 * 16, "{fewer} and {more} walks");
    }
}

/// FN-17, EXPR-2: a call with many callables is read once for all of them,
/// labelled in any order; one that is left out has no target. A parameter
/// has the first callable it is given, with the slots its use supplies.
#[test]
fn a_calls_targets_are_found_in_one_pass() {
    use std::fmt::Write;

    for slots in [16, 32] {
        let mut text = String::from("module m\n");
        let mut parameters = Vec::new();
        let mut uses = Vec::new();
        let mut arguments = Vec::new();
        for slot in 0..slots {
            // Every other callable takes, and is given, two arguments.
            let (taken, kind, given) = if slot % 2 == 0 {
                ("x: i64", "i64", "1")
            } else {
                ("x: i64, y: i64", "i64, i64", "1, 2")
            };
            writeln!(text, "const fn t{slot}({taken}) -> i64 => x + {slot}").unwrap();
            parameters.push(format!("f{slot}: const fn({kind}) -> i64"));
            uses.push(format!("f{slot}({given})"));
            arguments.push(format!("f{slot}: t{slot}"));
        }
        arguments.reverse();
        let body = uses.join(" + ");
        writeln!(
            text,
            "const fn all({}, last: i64 = 0) -> i64 => {body} + last",
            parameters.join(", ")
        )
        .unwrap();
        writeln!(
            text,
            "const fn call() -> i64 => all({})",
            arguments.join(", ")
        )
        .unwrap();
        let (program, module) = typed(&text);
        let calls = CallbackUses::of(&program);
        let unit = &program.modules[module];
        let position = |name: &str| unit.scope[name][0];
        let body = unit.bodies[position("call")].as_ref().unwrap();
        let all = (module, position("all"));
        let targets = |arguments: &[Argument]| -> Vec<(Declared, Vec<usize>)> {
            calls
                .of_call(all, arguments)
                .map(|(target, supplied)| (target.declaration().unwrap(), supplied.to_vec()))
                .collect()
        };
        let mut written = Vec::new();
        walk_statements(&body.statements, &mut |expression| {
            if let ExprKind::Call {
                callee, arguments, ..
            } = &expression.kind
                && callee.declaration() == Some(all)
            {
                written.push(arguments.clone());
            }
        });
        assert_eq!(written.len(), 1, "one call");
        let mut arguments = written.remove(0);
        let expected: Vec<(Declared, Vec<usize>)> = (0..slots)
            .map(|slot| {
                let target = (module, position(&format!("t{slot}")));
                (target, (0..=slot % 2).collect())
            })
            .collect();
        let before = calls.arguments_read.get();
        assert_eq!(targets(&arguments), expected);
        // The omitted `last` can be an argument too, filled by its default.
        let read = calls.arguments_read.get() - before;
        assert!(read <= slots + 1, "{read} arguments for {slots}");

        // Give each parameter the callable of another one too, after its own.
        let callables: Vec<Argument> = arguments
            .iter()
            .filter(|argument| matches!(argument.value.kind, ExprKind::StaticCallable(_)))
            .cloned()
            .collect();
        assert_eq!(callables.len(), slots);
        for (index, argument) in callables.iter().enumerate() {
            arguments.push(Argument {
                value: callables[(index + 1) % slots].value.clone(),
                ..argument.clone()
            });
        }
        assert_eq!(targets(&arguments), expected);
    }
}

/// UNIT-8, GEN-16: two omissions per level give exponentially many
/// paths, but only two new use sites. No entry call is needed.
#[test]
fn branching_defaults_share_forwarded_requirements() {
    use std::fmt::Write;

    const DEPTH: usize = 16;
    let mut text = String::from(
        "module m\noperator make<T>() -> T\n\
        const fn f0<T>(x: T = make<T>()) -> T requires make() -> T => x\n",
    );
    for level in 1..=DEPTH {
        let previous = level - 1;
        writeln!(text, "const fn f{level}<T>(a: T = f{previous}<T>(), b: T = f{previous}<T>()) -> T requires make() -> T => a").unwrap();
    }
    // GEN-16i permits requires.unused warnings for these pure relays.
    let (program, module) = typed(&text);
    let calls = CallbackUses::of(&program);
    let uses: Vec<_> = calls
        .required
        .iter()
        .filter(|((owner, _), _)| *owner == module)
        .flat_map(|(_, uses)| uses.iter().map(|(_, used)| used))
        .collect();
    assert_eq!(uses.len(), 1 + 2 * DEPTH);
    let links: usize = uses
        .iter()
        .map(|used| calls.origins[used.origin.unwrap()].via.len())
        .sum();
    assert_eq!(links, 2 + 4 * (DEPTH - 1));
    let last = program.modules[module].scope[&format!("f{DEPTH}")][0];
    let first = calls.default_uses((module, last), 0).next().unwrap();
    assert_eq!(calls.initializers(first).len(), 2 * DEPTH);
}

/// GEN-16, GEN-13: a direct use with an open public argument reaches
/// a fixed point even though its value cannot be proved equal to itself.
#[test]
fn open_required_arguments_stabilize_on_the_second_pass() {
    use crate::types::{Constant, ConstantValue};
    use hgl_source::{SourceMap, Span};

    let program = Program::default();
    let mut sources = SourceMap::new();
    let at = Location::new(sources.add("m.hgl", "pick").unwrap(), Span::new(0, 4));
    let mut calls = CallbackUses::default();
    for value in [ConstantValue::Unknown, ConstantValue::Unevaluated] {
        let public = [Generic::Constant(Constant {
            text: "two()".into(),
            value,
        })];
        let direct = || Required::new(at, 0, &public, vec![0]);
        assert!(calls.record_required(&program, (0, 0), None, vec![direct()]));
        assert!(!calls.record_required(&program, (0, 0), None, vec![direct()]));
    }
    assert_eq!(calls.origins.len(), 2);
}
