//! What a node asks of its run, its own hooks and the value functions that it hands a
//! capability to (TIME-8, CAP-3, CAP-4). Part of lowering: a target marks a node by it, so
//! that one which asks nothing pays nothing.
//!
//! ```text
//! hooks of a node --[Reach]--> each call and property read --> Uses { dated, clocked }
//! ```
//!
//! A graph that injects the run's store uses it as it is built (FN-9). [`Evaluate::stored`]
//! and [`Ordinary::stored`] lower that value code, for a target that reads no typed tree.

use std::collections::HashSet;

use hgl_analyser::hir::{
    Body, Callee, Expectations, Expr, ExprKind, Local as HirLocal, LocalId, Stmt, walk_statements,
};
use hgl_analyser::{DeclarationKind, Detail, LocalKind, Program, Role, Scalar, Type};

use crate::Lowered;
use crate::code::{Pending, Value, Values};
use crate::copies::Copies;
use crate::instances::Instances;
use crate::nodes::Local;
use crate::statement::{Evaluate, Ordinary};

/// What a node may ask of its run as it is evaluated, started or stopped.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Uses {
    /// A wake at a `datetime`, which is dropped where that has passed (CAP-4).
    pub dated: bool,
    /// The clock's `now` or `cycle_time`, which a clock outside the run tells (CAP-8).
    pub clocked: bool,
}

impl Uses {
    /// Those of the node, or the instance of one, whose body is `body`.
    pub fn of(program: &Program, instances: &Instances, body: &Body) -> Self {
        let found = |test| {
            let mut reach = Reach::new(program, instances, test).with_checks();
            reach.statements(&body.statements);
            reach.found()
        };
        Self {
            dated: found(asks_at_a_datetime),
            clocked: found(reads_a_clock),
        }
    }
}

/// Whether an expression is the one looked for.
type Test = fn(&Program, &Expr) -> bool;

/// TIME-8. Whether `expr` asks a scheduler or an alarm for a wake at a `datetime`. One
/// asked for with a `duration` is never dropped.
pub fn asks_at_a_datetime(program: &Program, expr: &Expr) -> bool {
    let ExprKind::Call { callee, .. } = &expr.kind else {
        return false;
    };
    let Some((unit, index)) = callee.declaration() else {
        return false;
    };
    let module = &program.modules[unit];
    let declaration = &module.declarations[index];
    matches!(
        declaration.kind,
        DeclarationKind::NativeCandidate(Role::Value, _)
    ) && program.core() == Some(unit)
        && declaration.name == "schedule"
        && matches!(module.details.get(index), Some(Detail::Callable(signature))
            if signature
                .parameters
                .get(1)
                .is_some_and(|time| time.ty == Type::Scalar(Scalar::Datetime)))
}

/// CAP-8. Whether `expr` reads a property of a clock that is no time of the run.
fn reads_a_clock(program: &Program, expr: &Expr) -> bool {
    let ExprKind::Field { base, member } = &expr.kind else {
        return false;
    };
    program.capability_type("clock").as_ref() == Some(&base.ty)
        && matches!(
            property(program, &base.ty, *member),
            Some("now" | "cycle_time")
        )
}

/// The name of the property at `place` of the native type `ty` (NATIVE-6).
pub fn property<'p>(program: &'p Program, ty: &Type, place: usize) -> Option<&'p str> {
    let Type::Named {
        module,
        declaration,
        ..
    } = ty
    else {
        return None;
    };
    let Detail::Native(native) = program.modules[*module].details.get(*declaration)? else {
        return None;
    };
    Some(&native.properties.get(place)?.name)
}

/// A walk of the concrete bodies that a hook reaches, until one holds what is looked for.
/// It follows the analysed callees, the specialized value helpers among them.
pub struct Reach<'a> {
    program: &'a Program,
    instances: &'a Instances,
    test: Test,
    /// Whether it looks in the `expect` lines of a function that it reaches.
    checks: bool,
    seen: HashSet<*const Body>,
    /// Each with the `expect` lines that run before it (FN-20).
    pending: Vec<(&'a Body, Option<&'a Expectations>)>,
    found: bool,
}

impl<'a> Reach<'a> {
    /// A walk that looks for what `test` holds of in the bodies alone.
    pub fn new(program: &'a Program, instances: &'a Instances, test: Test) -> Self {
        Self {
            program,
            instances,
            test,
            checks: false,
            seen: HashSet::new(),
            pending: Vec::new(),
            found: false,
        }
    }

    /// The same, and in the `expect` lines of each function that it reaches, which run
    /// before its body (FN-20). The hgraph target does not look there for a dated wake.
    pub fn with_checks(mut self) -> Self {
        self.checks = true;
        self
    }

    /// Looks in `statements`, and notes the functions that they call.
    pub fn statements(&mut self, statements: &[Stmt]) {
        walk_statements(statements, &mut |expr| self.expression(expr));
    }

    /// The same for one expression, without those inside it.
    pub fn expression(&mut self, expr: &Expr) {
        if self.found {
            return;
        }
        self.found = (self.test)(self.program, expr);
        let ExprKind::Call {
            callee, arguments, ..
        } = &expr.kind
        else {
            return;
        };
        if let Callee::Anonymous(function) = callee {
            self.statements(&function.body.statements);
            return;
        }
        let Some((unit, index)) = callee.declaration() else {
            return;
        };
        let module = &self.program.modules[unit];
        if !matches!(
            module.declarations[index].kind,
            DeclarationKind::Function(Role::Value)
                | DeclarationKind::Implementation(Role::Value, _)
        ) {
            return;
        }
        let called = if self.instances.instanced_call(self.program, callee) {
            self.instances
                .find_call(self.program, callee, arguments)
                .map(|instance| (&instance.body, instance.expectations.as_ref()))
        } else {
            let body = module.bodies.get(index).and_then(Option::as_ref);
            body.map(|body| (body, module.expectations.get(index)))
        };
        if let Some(called) = called
            && self.seen.insert(std::ptr::from_ref(called.0))
        {
            self.pending.push(called);
        }
    }

    /// Whether it is in what was given, or in a function that this reaches.
    pub fn found(mut self) -> bool {
        while !self.found {
            let Some((body, checks)) = self.pending.pop() else {
                break;
            };
            let checks = checks.filter(|_| self.checks);
            for check in checks.into_iter().flat_map(|checks| &checks.lines) {
                check.condition.walk(&mut |expr| self.expression(expr));
            }
            self.statements(&body.statements);
        }
        self.found
    }
}

/// FN-9. What an ordinary statement of a graph does with the run's store.
#[derive(Debug, Clone)]
pub enum Stored {
    /// `inject global_state`, which does nothing by itself.
    Injected,
    /// A call for its effect, such as a `put`.
    Effect(Vec<Local>, Value),
    /// A `let` of this local, whose value reads the store.
    Bound(LocalId, Vec<Local>, Value),
}

impl Evaluate {
    /// What the statement does with the store, in a graph whose locals are `locals`.
    /// `None` for one that uses no store, that wires, or that is of another form.
    pub fn stored(&self, lowered: &Lowered, locals: &[HirLocal]) -> Option<Stored> {
        if !self.inside.is_empty() {
            return None;
        }
        match &self.statement {
            Stmt::Inject { .. } => Some(Stored::Injected),
            Stmt::Expr(value) => {
                let (locals, value) = stored(lowered, locals, value)?;
                Some(Stored::Effect(locals, value))
            }
            Stmt::Declare {
                local,
                value: Some(value),
            } if locals[*local].kind == LocalKind::Let => {
                let (locals, value) = stored(lowered, locals, value)?;
                Some(Stored::Bound(*local, locals, value))
            }
            _ => None,
        }
    }
}

impl Ordinary {
    /// The value, lowered with the locals that it reads, where it uses the store of the
    /// graph whose locals are `locals`. `None` for any other value.
    pub fn stored(&self, lowered: &Lowered, locals: &[HirLocal]) -> Option<(Vec<Local>, Value)> {
        let alone = self.inside.is_empty();
        alone.then(|| stored(lowered, locals, &self.value))?
    }

    /// The value, lowered as ordinary code of a body whose locals are `locals`, such as
    /// that of a test. `None` where a part of it wires.
    pub fn lowered(&self, lowered: &Lowered, locals: &[HirLocal]) -> Option<(Vec<Local>, Value)> {
        let alone = self.inside.is_empty();
        alone.then(|| ordinary(lowered, locals, &self.value))
    }
}

/// `value`, where a part of it is the store or uses it.
fn stored(lowered: &Lowered, locals: &[HirLocal], value: &Expr) -> Option<(Vec<Local>, Value)> {
    let store = lowered.program.capability_type("global_state")?;
    let mut uses = false;
    value.walk(&mut |part| uses |= part.ty == store);
    uses.then(|| ordinary(lowered, locals, value))
}

fn ordinary(lowered: &Lowered, locals: &[HirLocal], value: &Expr) -> (Vec<Local>, Value) {
    let program = lowered.program;
    let body = Body {
        locals: locals.to_vec(),
        statements: Vec::new(),
    };
    let copies = Copies::of(program, &body);
    let pending = Pending::default();
    let (instances, operations) = (&lowered.instances, &lowered.operations);
    let values = Values::settled(program, &body, instances, operations, &copies, &pending);
    let value = values.value(value);
    (crate::code::locals(&body), value)
}
