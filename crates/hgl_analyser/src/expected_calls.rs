//! The calls that constants make false (FN-20).
//!
//! ```text
//! typed bodies, constants, defaults and tests --[check]--> each call whose
//!                                                          `expect` line is false
//! ```
//!
//! FN-20: "Where a call by name or by symbol gives a compile-time constant
//! (GEN-8) for every parameter a condition reads, or leaves it to a default
//! that is a value (UNIT-8), the condition is evaluated where the call is
//! compiled", and "the first line, in the order written, whose condition is
//! false there rejects the call with its own code". This pass asks that of
//! the typed program, once each call has the definition it selected and each
//! condition is read.
//!
//! A call in a generic body is judged there where it can be (GEN-7, D1), and
//! else in each instance a call outside it makes (I2, I8), and is then
//! reported at that outside call, as every fault of an instance is (GEN-7p).
//! [`Check::faults`] finds the faults of an instance once.
//!
//! A line with no value here is left to the program as it runs, where every
//! line is a guard: it reads what the call gives no constant, needs a
//! provider (NATIVE-7), fails (ERR-9), or holds a form that
//! [`crate::known_constants`] does not run.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location, Severity};

use crate::call_inputs::{LeftOut, fields_of, left_out};
use crate::codes;
use crate::const_inputs::ConstInputReads;
use crate::hir::{
    Answer, Argument, Body, Callee, Expectation, Expr, ExprKind, LocalId, Stmt, Value,
};
use crate::instance_set::{
    InstanceInputs, InstanceKey, InstanceState, bounded_instance_key, called_or_referenced,
    walk_body_calls, whole_generics,
};
use crate::known_constants::{condition_value, constant_argument, null_value};
use crate::program::{DeclarationKind, LocalKind, Program, Role};
use crate::types::{Detail, Parameter, Type};
use crate::values::{BranchTables, InstanceRequests, MakingCall, emit_labeled_instance_report};

/// A declaration: its module and its place there.
type Declaration = (usize, usize);

/// How much stack is left when the walk of nested instances asks for more.
const RED_ZONE: usize = 256 * 1024;
/// How much it asks for.
const STACK_GROWTH: usize = 4 * 1024 * 1024;

/// Reports each call that compile-time constants make false. Nothing is
/// asked of a program that states no `expect` line.
pub(crate) fn check(program: &Program, diagnostics: &mut Diagnostics) {
    let states_lines = |module: &crate::Module| {
        let mut declared = module.expectations.iter();
        declared.any(|declared| !declared.lines.is_empty())
    };
    if !program.modules.iter().any(states_lines) {
        return;
    }
    let errors = |code: Option<Code>| {
        let all = diagnostics.as_slice().iter();
        all.filter(move |report| {
            report.severity == Severity::Error && code.is_none_or(|code| report.code == code)
        })
    };
    // GEN-2: an instance made here is only observed. One in the program's
    // table would be taken for one whose own faults the checks have told.
    let _apart = program.read_apart();
    let mut check = Check {
        program,
        reaching: reaching(program),
        rejected: errors(None).map(|report| report.primary).collect(),
        // GEN-13: the instances of this program may never end.
        follows: errors(Some(Code::Catalogued(codes::INSTANCE_LIMIT)))
            .next()
            .is_none(),
        told: HashSet::new(),
        found: HashMap::new(),
    };
    let mut calls = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for index in 0..unit.declarations.len() {
            check.declaration((module, index), &mut calls);
        }
        for body in unit.statement_bodies() {
            walk_body_calls(body, &mut |call| calls.push(call.clone()));
        }
        if let Some(run) = &unit.run_body {
            walk_value(&run.call, &mut calls);
        }
        for direct in &unit.direct_anonymous {
            let body = Body {
                locals: Vec::new(),
                statements: direct.statements.clone(),
            };
            walk_body_calls(&body, &mut |call| calls.push(call.clone()));
        }
    }
    // Each call is judged where it is written, before any is followed into
    // the instance it makes: one told there is told nowhere else (ERR-9).
    for call in &calls {
        if !check.told.contains(&call.at)
            && let Some(report) = check.judged(call)
        {
            check.told.insert(call.at);
            diagnostics.emit(report);
        }
    }
    for call in &calls {
        let Some((making, faults)) = check.followed(call) else {
            continue;
        };
        for fault in faults.iter() {
            let mut path = fault.path.clone();
            path.push(making.clone());
            emit_labeled_instance_report(
                fault.report.clone(),
                &[&path],
                diagnostics,
                "this call in the instance's body is the one rejected",
            );
        }
    }
}

/// The calls in the value `value`, and in the functions written in it.
fn walk_value(value: &Expr, calls: &mut Vec<Expr>) {
    let body = Body {
        locals: Vec::new(),
        statements: vec![Stmt::Expr(value.clone())],
    };
    walk_body_calls(&body, &mut |call| calls.push(call.clone()));
}

/// The declarations with a body that a call no reading of the declaration
/// judges may stand in: one that states lines is called there, or in what it
/// calls. A call whose candidate an instance selects may be of any.
fn reaching(program: &Program) -> HashSet<Declaration> {
    let mut callers: HashMap<Declaration, Vec<Declaration>> = HashMap::new();
    let mut found = HashSet::new();
    let mut pending = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (index, body) in unit.bodies.iter().enumerate() {
            let Some(body) = body else { continue };
            let mut reaches = unit.selects_per_instance(index);
            let mut visit = |call: &Expr| {
                let Some(callee) = called_or_referenced(call) else {
                    return;
                };
                match callee.declaration() {
                    Some(called) => {
                        reaches |= !lines_of(program, called).is_empty();
                        callers.entry(called).or_default().push((module, index));
                    }
                    None => reaches |= !matches!(callee, Callee::Anonymous(_)),
                }
            };
            walk_body_calls(body, &mut visit);
            if let Some(lines) = unit.expectations.get(index) {
                walk_body_calls(&lines.as_body(), &mut visit);
            }
            if reaches && found.insert((module, index)) {
                pending.push((module, index));
            }
        }
    }
    while let Some(called) = pending.pop() {
        for &caller in callers.get(&called).into_iter().flatten() {
            if found.insert(caller) {
                pending.push(caller);
            }
        }
    }
    found
}

/// The `expect` lines `declaration` states, as its own reading has them.
fn lines_of(program: &Program, (module, declaration): Declaration) -> &[Expectation] {
    program.modules[module]
        .expectations
        .get(declaration)
        .map_or(&[], |declared| &declared.lines)
}

/// A call that an instance's body makes and constants make false: its
/// report, at the call itself, and the calls between that instance and the
/// one whose body holds it, the innermost first.
struct Fault {
    report: Diagnostic,
    path: Vec<MakingCall>,
}

struct Check<'a> {
    program: &'a Program,
    /// What [`reaching`] found.
    reaching: HashSet<Declaration>,
    /// Where each error reported before this pass is: a call one is in is
    /// not judged further (ERR-9).
    rejected: Vec<Location>,
    /// Whether instances are followed.
    follows: bool,
    /// The calls told where they are written.
    told: HashSet<Location>,
    /// The faults of each instance read, once. One being read has none yet,
    /// so a recursion ends.
    found: HashMap<InstanceKey, Rc<Vec<Fault>>>,
}

impl Check<'_> {
    /// Collects the calls that the reading of `declaration` itself settles.
    fn declaration(&self, (module, index): Declaration, calls: &mut Vec<Expr>) {
        let unit = &self.program.modules[module];
        let mut own = Vec::new();
        if let Some(Some(body)) = unit.bodies.get(index) {
            walk_body_calls(body, &mut |call| own.push(call.clone()));
        }
        if let Some(lines) = unit.expectations.get(index) {
            walk_body_calls(&lines.as_body(), &mut |call| own.push(call.clone()));
        }
        if let Some(Some(constant)) = unit.constants.get(index) {
            walk_value(&constant.value, &mut own);
        }
        for default in unit.defaults.get(index).into_iter().flatten().flatten() {
            // GEN-6: a candidate can hold the default its operator writes,
            // whose calls are the operator's.
            if unit.declarations[index].declares_default(default) {
                walk_value(&default.value, &mut own);
            }
        }
        // GEN-7 I2: the candidate is the one each instance selects.
        let selecting = [
            &unit.selecting,
            &unit.expect_selecting,
            &unit.default_selecting,
        ]
        .into_iter()
        .filter_map(|selecting| selecting.get(index))
        .flatten()
        .map(|call| call.at);
        let selecting: HashSet<Location> = selecting.collect();
        // GEN-7j: a branch that a test of a type selects is judged where an
        // instance selects it.
        let generic = matches!(
            unit.details.get(index),
            Some(Detail::Callable(signature)) if !signature.generics.is_empty()
        );
        let left = if generic {
            self.program
                .unjudged_branch_places(unit.declarations[index].typing_owner())
        } else {
            Vec::new()
        };
        calls.extend(own.into_iter().filter(|call| {
            !selecting.contains(&call.at) && !left.iter().any(|&branch| within(call.at, branch))
        }));
    }

    /// The rejection of `call`, at the call, where a line of what it calls is
    /// false for the constants it gives. A function given and not called, and
    /// a call of a function a parameter holds (FN-17), are checked as the
    /// program runs only.
    fn judged(&self, call: &Expr) -> Option<Diagnostic> {
        let ExprKind::Call {
            callee, arguments, ..
        } = &call.kind
        else {
            return None;
        };
        let called = callee.declaration()?;
        let declared = lines_of(self.program, called);
        if declared.is_empty() || self.rejected.iter().any(|&at| within(at, call.at)) {
            return None;
        }
        // The lines as the instance of a generic callee reads them, with the
        // candidates it selects; as declared where the call does not say all
        // of its arguments, which is enough for a line that names none.
        let instance = (!callee.generics().is_empty())
            .then(|| self.instance(call))
            .flatten();
        let instance = instance.map(|(_, instance)| instance);
        let lines = match &instance {
            Some(instance) => &instance.expectations()?.lines[..],
            None => declared,
        };
        let unit = &self.program.modules[called.0];
        let locals = match &instance {
            Some(instance) => &instance.expectations()?.locals,
            None => &unit.expectations[called.1].locals,
        };
        let Some(Detail::Callable(signature)) = unit.details.get(called.1) else {
            return None;
        };
        let role = unit.declarations[called.1].kind.role();
        let mut values: Vec<(LocalId, Rc<Expr>)> = Vec::new();
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            let input =
                role == Some(Role::Temporal) && !parameter.constant && !parameter.configuration;
            let value = self.argument(callee, arguments, slot, parameter, input);
            values.extend(value.map(|value| (slot, Rc::new(value))));
        }
        let generics: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(callee.generics())
            .collect();
        let unselected = |line: &Expectation| {
            instance.is_none()
                && unit
                    .expect_selecting
                    .get(called.1)
                    .into_iter()
                    .flatten()
                    .any(|call| within(call.at, line.condition.at))
        };
        let broken = lines.iter().find(|line| {
            !unselected(line)
                && reads_only(&line.condition, &values, |local| {
                    local < signature.parameters.len()
                        || locals
                            .get(local)
                            .is_some_and(|local| local.kind == LocalKind::Parameter)
                })
                && !needs_provider(self.program, &line.condition)
                && condition_value(self.program, &line.condition, &generics, values.clone())
                    == Some(false)
        })?;
        let name = &unit.declarations[called.1].name;
        Some(
            Diagnostic::error(
                Category::Constraint,
                Code::listed(&broken.code),
                call.at,
                format!(
                    "`{name}` expects `{}`, which is false for the constants this call gives",
                    broken.written
                ),
            )
            .with_rule("FN-20")
            .with_related(
                broken.condition.at,
                format!("`{name}` states it here, and lists `{}`", broken.code),
            ),
        )
    }

    /// The compile-time constant the call gives the parameter at `slot`, or
    /// leaves it to a default that is one (UNIT-8). `input` is true for a
    /// temporal input: one left out with no value to take, or given a `null`
    /// that leaves it out, "has no such value: it is never valid".
    fn argument(
        &self,
        callee: &Callee,
        arguments: &[Argument],
        slot: usize,
        parameter: &Parameter,
        input: bool,
    ) -> Option<Expr> {
        if parameter.pack.is_some() || parameter.reference || parameter.var {
            return None;
        }
        let given = arguments.iter().find(|given| given.parameter == Some(slot));
        let null = |value: &Expr| matches!(value.kind, ExprKind::Literal(Value::Null));
        match given {
            Some(given) => constant_argument(self.program, &given.value)
                .filter(|value| !(input && null(value) && !self.is_ordinary(&parameter.ty))),
            None => match left_out(self.program, callee, slot, parameter)? {
                LeftOut::Default(default) => constant_argument(self.program, &default)
                    .filter(|value| !(input && null(value))),
                LeftOut::Null => (!input).then(|| null_value(parameter.ty.clone(), parameter.at)),
            },
        }
    }

    /// Whether `ty`, a parameter's, is an ordinary value type (TYPE-12), its
    /// structs' fields read too. One not known is taken not to be.
    fn is_ordinary(&self, ty: &Type) -> bool {
        let mut pending = vec![ty.clone()];
        let mut seen = HashSet::new();
        while let Some(ty) = pending.pop() {
            let temporal = |part: &Type| {
                matches!(
                    part,
                    Type::Signal
                        | Type::RollingWindow { .. }
                        | Type::Atomic(_)
                        | Type::Parameter { .. }
                        | Type::PackMember { .. }
                        | Type::Unknown
                )
            };
            if ty.any_part(&temporal, &|_| false) {
                return false;
            }
            let structs = std::cell::RefCell::new(Vec::new());
            ty.any_part(
                &|part| {
                    if matches!(part, Type::Named { .. }) {
                        structs.borrow_mut().push(part.clone());
                    }
                    false
                },
                &|_| false,
            );
            for named in structs.into_inner() {
                // A type's own text tells one application from another.
                if seen.insert(named.to_string())
                    && let Some(fields) = fields_of(self.program, &named)
                {
                    pending.extend(fields.into_iter().map(|(_, ty)| ty));
                }
            }
        }
        true
    }

    /// The instance that `call`, a call or a function given, makes where it
    /// gives every generic argument.
    fn instance(
        &self,
        call: &Expr,
    ) -> Option<(InstanceKey, std::sync::Arc<crate::instance_set::Instance>)> {
        let (callee, constants) = self.program.made_const_inputs(call)?;
        let called = callee.declaration()?;
        let (generics, answers) = (callee.generics(), callee.requirements());
        if !whole_generics(self.program, callee)
            || constants.outgrown
            || bounded_instance_key(called, generics, callee.type_packs(), answers).is_none()
        {
            return None;
        }
        let inputs = InstanceInputs {
            type_packs: callee.type_packs(),
            constants: &constants.values,
            test_candidates: callee.test_candidates(),
            ..InstanceInputs::default()
        };
        let made = self
            .program
            .make_instance(called, generics, answers, inputs)?;
        let instance = self.program.instance(made);
        // ERR-9: one that is rejected is told so already.
        (instance.state() == InstanceState::Checked).then(|| (instance.key().clone(), instance))
    }

    /// The faults of the instance `call` makes, and the call as the maker of
    /// it. `None` where no fault can be in it that is not told where its
    /// declaration is.
    fn followed(&mut self, call: &Expr) -> Option<(MakingCall, Rc<Vec<Fault>>)> {
        let callee = called_or_referenced(call)?;
        let called = callee.declaration()?;
        if !self.follows
            || callee.generics().is_empty() && callee.test_candidates().is_none()
            || !self.reaching.contains(&called)
            || self.rejected.iter().any(|&at| within(at, call.at))
        {
            return None;
        }
        let (key, instance) = self.instance(call)?;
        let faults = self.faults(key, &instance);
        let making = MakingCall::new(
            self.program,
            called,
            callee.generics(),
            callee.type_packs(),
            call.at,
        );
        (!faults.is_empty()).then_some((making, faults))
    }

    /// The faults of `instance`: of the calls its body and its lines make,
    /// and of the instances those make. A call reached on two paths is kept
    /// with the first.
    fn faults(
        &mut self,
        key: InstanceKey,
        instance: &crate::instance_set::Instance,
    ) -> Rc<Vec<Fault>> {
        if let Some(found) = self.found.get(&key) {
            return Rc::clone(found);
        }
        if self.found.len() >= crate::INSTANCES {
            return Rc::default();
        }
        self.found.insert(key.clone(), Rc::default());
        let mut calls = Vec::new();
        instance
            .checked
            .walk_calls_with_lines(&mut |call| calls.push(call.clone()));
        let mut faults: Vec<Fault> = Vec::new();
        for call in &calls {
            if self.told.contains(&call.at) {
                continue;
            }
            let own = self.judged(call).map(|report| Fault {
                report,
                path: Vec::new(),
            });
            let inner = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || self.followed(call));
            let inner = inner.into_iter().flat_map(|(making, inner)| {
                let carried = inner.iter().map(|fault| {
                    let mut path = fault.path.clone();
                    path.push(making.clone());
                    Fault {
                        report: fault.report.clone(),
                        path,
                    }
                });
                carried.collect::<Vec<_>>()
            });
            for fault in own.into_iter().chain(inner) {
                if !faults.iter().any(|told| told.report == fault.report) {
                    faults.push(fault);
                }
            }
        }
        let faults = Rc::new(faults);
        self.found.insert(key, Rc::clone(&faults));
        faults
    }
}

/// True when `inner` lies inside `outer`, in the same file.
fn within(inner: Location, outer: Location) -> bool {
    inner.file == outer.file
        && outer.span.start <= inner.span.start
        && inner.span.end <= outer.span.end
}

/// Whether each parameter `condition` reads, wherever it reads it, is in
/// `values`: one that an `&&` skips is read all the same (FN-20: "for every
/// parameter a condition reads"). `parameter` tells a local that is one.
fn reads_only(
    condition: &Expr,
    values: &[(LocalId, Rc<Expr>)],
    parameter: impl Fn(LocalId) -> bool,
) -> bool {
    let mut only = true;
    condition.walk(&mut |part| match &part.kind {
        ExprKind::Local(local) | ExprKind::Narrowed(local) => {
            only &= !parameter(*local) || values.iter().any(|(given, _)| given == local);
        }
        // An entry of a pack, and what an instance has still to say.
        ExprKind::PackEntry { .. }
        | ExprKind::DeferredPackRead
        | ExprKind::DeferredPackKeyLoop
        | ExprKind::DeferredPackCondition
        | ExprKind::DeferredPresent(_)
        | ExprKind::BoundChild(_)
        | ExprKind::Unread => only = false,
        _ => {}
    });
    only
}

/// NATIVE-7: whether the value of `condition` needs a provider: it calls a
/// native value function or a native candidate, "itself or through a function
/// it calls", or reads a constant that does. Core's own are no such call. One
/// whose callee is not settled is taken to.
fn needs_provider(program: &Program, condition: &Expr) -> bool {
    let mut seen: HashSet<Declaration> = HashSet::new();
    let mut pending: Vec<Declaration> = Vec::new();
    let mut needs = false;
    let mut visit = |part: &Expr, pending: &mut Vec<Declaration>| {
        if let ExprKind::Constant {
            module,
            declaration,
        } = &part.kind
        {
            pending.push((*module, *declaration));
        }
        match called_or_referenced(part) {
            None | Some(Callee::Anonymous(_)) => {}
            Some(callee) => {
                match callee.declaration() {
                    Some(called) => pending.push(called),
                    None => needs = true,
                }
                answering(callee.requirements(), pending);
            }
        }
    };
    let mut walk = |body: &Body, pending: &mut Vec<Declaration>| {
        crate::instance_set::walk_nested_calls(&body.statements, &mut |part| visit(part, pending));
    };
    let written = Body {
        locals: Vec::new(),
        statements: vec![Stmt::Expr(condition.clone())],
    };
    walk(&written, &mut pending);
    while let Some((module, declaration)) = pending.pop() {
        if !seen.insert((module, declaration)) {
            continue;
        }
        let unit = &program.modules[module];
        let native = matches!(
            unit.declarations[declaration].kind,
            DeclarationKind::NativeFunction(_)
                | DeclarationKind::NativeImplementation(_)
                | DeclarationKind::NativeCandidate(..)
                | DeclarationKind::NativeCandidateImplementation(_)
        );
        // What core's own call of a program's is, the requirement that a
        // candidate answers says ([`answering`]).
        if program.core() == Some(module) {
            continue;
        }
        if native {
            return true;
        }
        if let Some(Some(body)) = unit.bodies.get(declaration) {
            walk(body, &mut pending);
        }
        if let Some(lines) = unit.expectations.get(declaration) {
            walk(&lines.as_body(), &mut pending);
        }
        let constant = unit.constants.get(declaration).and_then(Option::as_ref);
        let defaults = unit.defaults.get(declaration).into_iter().flatten();
        for value in constant.into_iter().chain(defaults.flatten()) {
            walk(&value.clone().into_body(), &mut pending);
        }
    }
    needs
}

/// The candidates that answer a call's requirements (GEN-16), at any depth:
/// what the function called calls for them.
fn answering(answers: &[Answer], found: &mut Vec<Declaration>) {
    for answer in answers {
        if let Answer::Candidate {
            module,
            declaration,
            requirements,
            ..
        } = answer
        {
            found.push((*module, *declaration));
            answering(requirements, found);
        }
    }
}
