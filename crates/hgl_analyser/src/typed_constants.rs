//! The value of a module constant that only its typed expression tells
//! (UNIT-13, `docs/architecture/constant-evaluation.md`).
//!
//! ```text
//! const D: i64 = len([1, 2, 3, 4]) --[type, run]--> 4
//! ```
//!
//! [`crate::constant`] reads a constant from source, before any type is
//! known, and follows no loop, generic function or native one. A type that
//! names such a constant would hold its name, and be another type than the
//! one with its value. So the pipeline asks here once the signatures are
//! read: the constant's expression is typed, with the bodies, defaults and
//! instances that its calls reach, and run by [`crate::known_constants`],
//! which bounds the work. The pipeline then reads the signatures again with
//! the values in [`Program::constant_values`], where every reader finds them.
//!
//! All of it is typed in a copy of the program. The ordinary pass types each
//! body once more, with the values in place, and makes its reports.

use std::collections::{HashMap, HashSet};

use crate::constant::{Typed, fit, open_constants, worked_out};
use crate::expected_calls::{evaluated_default, instance_of};
use crate::hir::{Answer, Body, Callee, Expr, ExprKind, Stmt, Value, walk_statements};
use crate::instance_set::{InstanceKey, called_or_referenced, walk_body_calls};
use crate::known_constants::{Outcome, builtin_operation, is_written_constant};
use crate::monomorphise::default_value;
use crate::types::{ConstantValue, Detail, Scalar, Type};
use crate::{INSTANCES, Program, values};

/// A declaration: its module and its place there.
type Id = (usize, usize);

/// The value of each module constant that the constant reader leaves open and
/// its typed expression tells. One whose value is not worked out, or is past
/// the bounds of a read, is left out, and keeps its name.
pub(crate) fn of_open_constants(program: &Program) -> Vec<(Id, ConstantValue)> {
    let open = open_constants(program);
    if open.is_empty() {
        return Vec::new();
    }
    let mut demand = Demand::new(program);
    for &id in &open {
        demand.read(vec![id], Vec::new());
    }
    open.into_iter()
        .filter(|&id| demand.is_sound(&[id]))
        .filter_map(|id| Some((id, demand.constant(id)?)))
        .collect()
}

/// GEN-8c: the `i64` that the typed `expression` comes to, which names
/// nothing but constants: a bound of a range (EXPR-16). `None` for any other
/// expression, and where the value is not worked out.
pub(crate) fn of_bound(program: &Program, expression: &Expr) -> Option<ConstantValue> {
    if !is_written_constant(program, expression) {
        return None;
    }
    let mut demand = Demand::new(program);
    let body = Body {
        locals: Vec::new(),
        statements: vec![Stmt::Expr(expression.clone())],
    };
    let mut found = Found::default();
    found.body(&demand.program, &body);
    let Found {
        reads,
        instance_calls,
    } = found;
    demand.read(
        reads.clone(),
        instance_calls
            .into_iter()
            .map(|call| (None, call))
            .collect(),
    );
    if !demand.is_sound(&reads) {
        return None;
    }
    demand.value(expression, &Type::Scalar(Scalar::I64))
}

/// What a typed body reads that has to be typed before it can run.
#[derive(Default)]
struct Found {
    /// The constants, the functions, and the structs and operators whose
    /// defaults a call may leave out.
    reads: Vec<Id>,
    /// The calls that an instance answers (GEN-7).
    instance_calls: Vec<Expr>,
}

impl Found {
    /// Adds what `body` reads.
    fn body(&mut self, program: &Program, body: &Body) {
        walk_statements(&body.statements, &mut |value| {
            if let ExprKind::Constant {
                module,
                declaration,
            } = value.kind
            {
                self.reads.push((module, declaration));
            }
        });
        walk_body_calls(body, &mut |value| self.call(program, value));
    }

    /// Adds what the call, the reference or the construction `value` reads.
    fn call(&mut self, program: &Program, value: &Expr) {
        // TYPE-5: a field left out has the default of the struct that
        // writes it, a parent among them.
        if let ExprKind::Construct {
            module,
            declaration,
            ..
        } = &value.kind
            && let Some(Detail::Struct(made)) = program.modules[*module].details.get(*declaration)
        {
            let defaults = made.members.iter().filter_map(|member| member.default);
            self.reads
                .extend(defaults.map(|default| (default.module, default.declaration)));
        }
        let Some(callee) = called_or_referenced(value) else {
            return;
        };
        // Core's own operations run no body.
        if builtin_operation(program, value) {
            return;
        }
        self.reads.extend(callee.declaration());
        if let Callee::Candidate { operator, .. } = callee {
            // UNIT-7: a candidate can leave a default to its operator.
            self.reads.push(*operator);
        }
        self.answers(callee.requirements());
        if !callee.generics().is_empty() || !callee.type_packs().is_empty() {
            self.instance_calls.push(value.clone());
        }
    }

    /// Adds the candidates of `answers`, and those that answer theirs.
    fn answers(&mut self, answers: &[Answer]) {
        for answer in answers {
            if let Answer::Candidate {
                operator,
                module,
                declaration,
                requirements,
                ..
            } = answer
            {
                self.reads.extend([(*module, *declaration), *operator]);
                self.answers(requirements);
            }
        }
    }
}

/// A declaration typed on demand.
struct Read {
    /// Whether typing it found an error. The ordinary pass reports that, and
    /// what reads the declaration has no value here (ERR-9).
    rejected: bool,
    /// What it reads itself.
    reads: Vec<Id>,
}

/// A copy of the program in which the declarations asked for are typed, each
/// once.
struct Demand {
    program: Program,
    read: HashMap<Id, Read>,
    /// The instances walked, at most as many as one call may make.
    instances: HashSet<InstanceKey>,
}

impl Demand {
    fn new(program: &Program) -> Self {
        let mut program = program.clone();
        values::start_demanded(&mut program);
        Self {
            program,
            read: HashMap::new(),
            instances: HashSet::new(),
        }
    }

    /// Types `waiting` and all that running them reads. Each of `calls` makes
    /// an instance, whose body can select what the declared one does not name
    /// (GEN-7 I2), for the declaration beside it.
    fn read(&mut self, mut waiting: Vec<Id>, mut calls: Vec<(Option<Id>, Expr)>) {
        loop {
            while let Some(id) = waiting.pop() {
                if self.read.contains_key(&id) {
                    continue;
                }
                let rejected = values::type_demanded(&mut self.program, id);
                let found = self.declared(id);
                waiting.extend(&found.reads);
                calls.extend(
                    found
                        .instance_calls
                        .into_iter()
                        .map(|call| (Some(id), call)),
                );
                let reads = found.reads;
                self.read.insert(id, Read { rejected, reads });
            }
            // The declared bodies an instance is made from are typed by now.
            let Some((by, call)) = calls.pop() else {
                return;
            };
            let Some((key, instance)) = instance_of(&self.program, &call) else {
                continue;
            };
            if self.instances.len() >= INSTANCES || !self.instances.insert(key) {
                continue;
            }
            let mut found = Found::default();
            found.body(&self.program, instance.body());
            if let Some(lines) = instance.expectations() {
                found.body(&self.program, &lines.as_body());
            }
            waiting.extend(&found.reads);
            calls.extend(found.instance_calls.into_iter().map(|call| (by, call)));
            if let Some(read) = by.and_then(|by| self.read.get_mut(&by)) {
                read.reads.extend(found.reads);
            }
        }
    }

    /// What the typed declaration reads: its expression, its body, its
    /// `expect` lines and its defaults.
    fn declared(&self, (module, declaration): Id) -> Found {
        let program = &self.program;
        let unit = &program.modules[module];
        let mut found = Found::default();
        if let Some(Some(constant)) = unit.constants.get(declaration) {
            found.body(program, &constant.clone().into_body());
        }
        if let Some(Some(body)) = unit.bodies.get(declaration) {
            found.body(program, body);
        }
        if let Some(lines) = unit.expectations.get(declaration) {
            found.body(program, &lines.as_body());
        }
        for default in unit
            .defaults
            .get(declaration)
            .into_iter()
            .flatten()
            .flatten()
        {
            found.body(program, &default.clone().into_body());
        }
        found
    }

    /// Whether neither `roots` nor anything they read was rejected.
    fn is_sound(&self, roots: &[Id]) -> bool {
        let mut seen = HashSet::new();
        let mut waiting = roots.to_vec();
        while let Some(id) = waiting.pop() {
            if !seen.insert(id) {
                continue;
            }
            match self.read.get(&id) {
                Some(read) if !read.rejected => waiting.extend(&read.reads),
                _ => return false,
            }
        }
        true
    }

    /// The value of the module constant `id`, of its declared type.
    fn constant(&self, (module, declaration): Id) -> Option<ConstantValue> {
        let unit = &self.program.modules[module];
        let Detail::Constant(ty) = unit.details.get(declaration)? else {
            return None;
        };
        let written = unit.constants.get(declaration)?.as_ref()?;
        self.value(&written.value, ty)
    }

    /// What `expression` comes to, as a value of `ty`.
    fn value(&self, expression: &Expr, ty: &Type) -> Option<ConstantValue> {
        let program = &self.program;
        let Outcome::Value(value) = evaluated_default(program, expression, &|_: &Callee| None)
        else {
            return None;
        };
        // NUM-5: a NaN is equal to nothing, so it names no one type.
        let mut nan = false;
        value.walk(&mut |part| {
            nan |= matches!(part.kind, ExprKind::Literal(Value::Float(part)) if part.is_nan());
        });
        if nan {
            return None;
        }
        let held = default_value(program, &value, ty)?;
        let held = fit(Typed::of(held, Some(ty.clone())), Some(ty), program).ok()?;
        (worked_out(&held) && is_distinct(&held)).then_some(held)
    }
}

/// Whether no set and no dictionary in `value` holds one member or one key
/// twice. The run merges two that a call gives, which a constant written out
/// has none of (EXPR-9).
fn is_distinct(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Set(members, _) => {
            told_apart(members.iter().map(ConstantValue::key)) && members.iter().all(is_distinct)
        }
        ConstantValue::Dict(entries, _) => {
            let key = |entry: &ConstantValue| match entry {
                ConstantValue::Tuple(sides) => sides.first().and_then(ConstantValue::key),
                _ => None,
            };
            told_apart(entries.iter().map(key)) && entries.iter().all(is_distinct)
        }
        ConstantValue::List(parts) | ConstantValue::Tuple(parts) => parts.iter().all(is_distinct),
        _ => true,
    }
}

/// Whether each of `keys` is known and no two are one.
fn told_apart(mut keys: impl Iterator<Item = Option<String>>) -> bool {
    let mut seen = HashSet::new();
    keys.all(|key| key.is_some_and(|key| seen.insert(key)))
}
