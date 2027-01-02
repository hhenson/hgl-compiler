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
//! [`Check::instance_faults`] finds the faults of an instance once.
//!
//! A default that names a generic parameter is judged where a call leaves the
//! argument out (UNIT-8), with that call's generic arguments.
//!
//! A line with no value here is passed over, as the program runs it: it reads
//! what the call gives no constant, needs a provider (NATIVE-7) or fails
//! (ERR-9). A line whose value this compiler does not work out ends the
//! search ([`Line::Unsupported`]): it may be the first false one, and the code
//! of a later one would then be the wrong one.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location, Severity};

use crate::call_inputs::{DefaultValue, LeftOut, applied_field_default, fields_of, left_out};
use crate::codes;
use crate::const_inputs::ConstInputReads;
use crate::hir::{
    Answer, Argument, Body, Callee, Expectation, Expr, ExprKind, LocalId, Stmt, Value,
    needs_pack_inputs,
};
use crate::instance_set::{
    Instance, InstanceInputs, InstanceKey, InstanceState, bounded_instance_key,
    called_or_referenced, walk_body_calls, walk_nested_calls, whole_generics,
};
use crate::known_constants::{Outcome, Reader, ValueCalls, constant_argument, null_value};
use crate::program::{DeclarationKind, Home, LocalKind, Program, Role, Typed};
use crate::types::{ConstantValue, Detail, Parameter, Type};
use crate::values::is_ordinary;
use crate::values::{
    BranchTables, CallPackInputs, InstanceRequests, MakingCall, emit_labeled_instance_report,
    omitted_fields, used_function_parameters,
};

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
    let errors = |code: Option<&'static str>| {
        let all = diagnostics.as_slice().iter();
        all.filter(move |report| {
            report.severity == Severity::Error
                && code.is_none_or(|code| report.code == Code::Catalogued(code))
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
        follows: errors(Some(codes::INSTANCE_LIMIT)).next().is_none(),
        told: HashSet::new(),
        found: HashMap::new(),
        omitting: HashSet::new(),
    };
    let mut calls = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for index in 0..unit.declarations.len() {
            check.declaration((module, index), &mut calls);
        }
        for (home, typed) in unit.typed() {
            match typed {
                Typed::Body(body) if !matches!(home, Home::Declaration(_)) => {
                    walk_body_calls(body, &mut |call| calls.push(call.clone()));
                }
                Typed::Run(run) => walk_value(&run.call, &mut calls),
                // `Check::declaration` has read what a declaration holds.
                Typed::Body(_) | Typed::Value(_) | Typed::Expectations(_) => {}
            }
        }
        // GEN-7 I2: such a body has no declaration of its own to ask.
        let selected: HashSet<Location> = (0..unit.declarations.len())
            .flat_map(|index| selected_in_instances(unit, index))
            .collect();
        for direct in &unit.direct_anonymous {
            let body = Body {
                locals: Vec::new(),
                statements: direct.statements.clone(),
            };
            walk_body_calls(&body, &mut |call| {
                if !selected.contains(&call.at) {
                    calls.push(call.clone());
                }
            });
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
        for fault in faults {
            let mut path = fault.path;
            path.push(making.clone());
            emit_labeled_instance_report(
                fault.report,
                &[&path],
                diagnostics,
                "this call in the instance's body is the one rejected",
            );
        }
    }
}

/// GEN-7 I2: the calls `declaration` of `unit` writes whose candidate each
/// instance selects, in its body, its lines and its defaults.
fn selected_in_instances(
    unit: &crate::Module,
    declaration: usize,
) -> impl Iterator<Item = Location> + '_ {
    [
        &unit.selecting,
        &unit.expect_selecting,
        &unit.default_selecting,
    ]
    .into_iter()
    .filter_map(move |selecting| selecting.get(declaration))
    .flatten()
    .map(|call| call.at)
}

/// The calls in the value `value`, and in the functions written in it.
fn walk_value(value: &Expr, calls: &mut Vec<Expr>) {
    walk_body_calls(&value_body(value), &mut |call| calls.push(call.clone()));
}

/// `value` as the one statement of a body, for the walks that read one.
fn value_body(value: &Expr) -> Body {
    Body {
        locals: Vec::new(),
        statements: vec![Stmt::Expr(value.clone())],
    }
}

/// The declarations with a body or a default that a call no reading of the declaration
/// judges may stand in: one that states lines is called there, or in what it
/// calls. A call whose candidate an instance selects may be of any.
fn reaching(program: &Program) -> HashSet<Declaration> {
    let mut callers: HashMap<Declaration, Vec<Declaration>> = HashMap::new();
    let mut found = HashSet::new();
    let mut pending = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for index in 0..unit.declarations.len() {
            let selects = [
                &unit.selecting,
                &unit.expect_selecting,
                &unit.default_selecting,
            ];
            // GEN-7j, CTRL-12: an instance selects a branch and unrolls a
            // loop over fields; the declared body holds no call of either.
            let owner = unit.declarations[index].typing_owner();
            let mut reaches = program.generic_field_loops.contains(&(module, index))
                || !program.unjudged_branch_places(owner).is_empty()
                || selects.into_iter().any(|selecting| {
                    let calls = selecting.get(index);
                    calls.is_some_and(|calls| !calls.is_empty())
                });
            let mut visit = |part: &Expr| {
                // A part that only an instance has: a pass of a pack's keys,
                // or a call of an anonymous function where it is written,
                // whose body is kept apart.
                reaches |= matches!(part.kind, ExprKind::Unread) || needs_pack_inputs(part);
                let called = match &part.kind {
                    ExprKind::Construct {
                        module,
                        declaration,
                        ..
                    } => (*module, *declaration),
                    _ => match called_or_referenced(part) {
                        None | Some(Callee::Anonymous(_)) => return,
                        Some(callee) => match callee.declaration() {
                            Some(called) => called,
                            None => {
                                reaches = true;
                                return;
                            }
                        },
                    },
                };
                reaches |= !lines_of(program, called).is_empty();
                callers.entry(called).or_default().push((module, index));
            };
            let body = unit.bodies.get(index).and_then(Option::as_ref);
            if let Some(body) = body {
                walk_nested_calls(&body.statements, &mut visit);
            }
            if let Some(lines) = unit.expectations.get(index) {
                walk_nested_calls(&lines.as_body().statements, &mut visit);
            }
            // UNIT-8, TYPE-5: what a call or a constructor leaves out is
            // evaluated there.
            for default in unit.defaults.get(index).into_iter().flatten().flatten() {
                walk_nested_calls(&value_body(&default.value).statements, &mut visit);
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
#[derive(Clone)]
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
    /// The defaults being judged where a call leaves them out, by what is
    /// called and the slot: one that needs itself ends (`default.cycle`).
    omitting: HashSet<(Declaration, usize)>,
}

/// What one `expect` line says of a call where it is compiled.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Line {
    /// Its condition is true, or has no value there.
    Passes,
    /// Its condition is false.
    False,
    /// This compiler does not say, though the condition may have a value.
    Unsupported,
}

/// What a call gives a parameter where it is compiled.
enum Given {
    /// A compile-time constant, or a default that is one.
    Constant(Rc<Expr>),
    /// No constant.
    Open,
    /// A constant that this compiler does not work out.
    Unsupported,
}

/// Whether evaluating an expression asks a provider (NATIVE-7).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Provider {
    None,
    Asked,
    /// A callee in it is not settled here.
    Unknown,
}

/// UNIT-13: evaluate a constant argument with the selected value functions
/// and their defaults for FN-20 conditions, CAP-9 pool settings and TST-7 keys.
pub(crate) fn evaluated_argument(program: &Program, value: &Expr) -> Outcome {
    constant_argument(program, &Calls(program), value, None)
}

/// GEN-2d, UNIT-13: evaluate a generic default with the same resolver for
/// every call the reader reaches, including those in value function bodies.
pub(crate) fn evaluated_default(
    program: &Program,
    value: &Expr,
    resolve: &crate::known_constants::ResolveDefaults<'_>,
) -> Outcome {
    constant_argument(program, &Calls(program), value, Some(resolve))
}

/// GEN-8c: the `i64` that the typed `expression` comes to once every body of
/// `program` is typed (EXPR-16). Uses the same [`Calls`] as analysis without
/// copying the program.
pub(crate) fn evaluated_bound(program: &Program, expression: &Expr) -> Option<ConstantValue> {
    let Outcome::Value(value) = evaluated_default(program, expression, &|_: &Callee| None) else {
        return None;
    };
    match value.kind {
        ExprKind::Literal(Value::Int(value)) => Some(ConstantValue::Int(value)),
        _ => None,
    }
}

/// What the program says of the calls a constant makes.
struct Calls<'a>(&'a Program);

impl ValueCalls for Calls<'_> {
    fn stable_key(&self, ty: &Type) -> Option<bool> {
        use crate::key_types::UnstableFloats;

        self.0.holds_unstable_float(ty).ok().map(|holds| !holds)
    }

    fn key_fields(&self, ty: &Type) -> Option<Vec<Type>> {
        use crate::layout_queries::LayoutChecks;

        self.0.field_types(ty)
    }

    fn instance(&self, call: &Expr) -> Option<Arc<Instance>> {
        let callee = called_or_referenced(call)?;
        let varies = !callee.generics().is_empty()
            || !callee.type_packs().is_empty()
            || callee.test_candidates().is_some();
        varies
            .then(|| instance_of(self.0, call))
            .flatten()
            .map(|(_, instance)| instance)
    }

    fn omitted(&self, callee: &Callee, slot: usize, parameter: &Parameter) -> Option<Expr> {
        match left_out(self.0, callee, slot, parameter)? {
            LeftOut::Default(default) => {
                let open = !whole_generics(self.0, callee);
                (!open || !selects_in(self.0, callee, &default)).then(|| (*default).clone())
            }
            LeftOut::Null => Some(null_value(parameter.ty.clone(), parameter.at)),
        }
    }
}

/// GEN-7 I2: whether `default`, which `callee` or its operator writes, holds
/// a call whose candidate each instance selects.
fn selects_in(program: &Program, callee: &Callee, default: &Expr) -> bool {
    let operator = match callee {
        Callee::Candidate { operator, .. } => Some(*operator),
        _ => None,
    };
    callee
        .declaration()
        .into_iter()
        .chain(operator)
        .any(|(module, declaration)| {
            selected_in_instances(&program.modules[module], declaration)
                .any(|at| within(at, default.at))
        })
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
        let selecting: HashSet<Location> = selected_in_instances(unit, index).collect();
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
        let calls = Calls(self.program);
        let instance = calls.instance(call);
        let unit = &self.program.modules[called.0];
        let stated = match &instance {
            Some(instance) => instance.expectations()?,
            None => &unit.expectations[called.1],
        };
        let Some(Detail::Callable(signature)) = unit.details.get(called.1) else {
            return None;
        };
        // The types as this call has them, where the instance says.
        let parameters = match &instance {
            Some(instance) => &instance.signature().parameters,
            None => &signature.parameters,
        };
        let role = unit.declarations[called.1].kind.role();
        // The instance can have more, after the declared ones: captures, and
        // the entries of a pack.
        let own = signature.parameters.len();
        let given: Vec<Given> = parameters
            .iter()
            .enumerate()
            .take(own)
            .map(|(slot, parameter)| {
                // FN-18, FN-20. Braces name inputs too, unless marked const.
                let input = role == Some(Role::Temporal) && !parameter.constant;
                self.given((callee, arguments), slot, parameter, input)
            })
            .collect();
        // Whether an entry of a pack may be a constant. Which entry a line
        // reads is not followed.
        let packed = arguments
            .iter()
            .filter(|given| given.pack.is_some())
            .any(|given| !matches!(self.constant(&given.value), Given::Open));
        let generics: Vec<_> = signature
            .generics
            .iter()
            .map(|generic| generic.at)
            .zip(callee.generics())
            .collect();
        let judge = |line: &Expectation| {
            // A code that is missing or not accepted is reported there; and
            // a line that calls what each instance selects is theirs.
            let provisional = || {
                let selecting = unit.expect_selecting.get(called.1);
                let mut selecting = selecting.into_iter().flatten();
                instance.is_none() && selecting.any(|call| within(call.at, line.condition.at))
            };
            let parameter = |local: LocalId| {
                local < parameters.len()
                    || stated
                        .locals
                        .get(local)
                        .is_some_and(|local| local.kind == LocalKind::Parameter)
            };
            // What leaves the line without a value here passes it over,
            // whatever else is not worked out: a parameter given no
            // constant, and a provider that is asked.
            let read = self.reads(&line.condition, &given, packed, parameter);
            if matches!(read, Given::Open) {
                return Line::Passes;
            }
            let asked = self.provider(&line.condition, &given);
            if asked == Provider::Asked {
                return Line::Passes;
            }
            if matches!(read, Given::Unsupported)
                || asked == Provider::Unknown
                || !unit.accepts_code(&line.code)
                || provisional()
            {
                return Line::Unsupported;
            }
            let values = given
                .iter()
                .enumerate()
                .filter_map(|(slot, given)| match given {
                    Given::Constant(value) => Some((slot, Rc::clone(value))),
                    _ => None,
                });
            let values = values.collect();
            match Reader::new(self.program)
                .among(&stated.locals)
                .condition_value(&calls, &line.condition, &generics, values)
            {
                Ok(false) => Line::False,
                Ok(true)
                | Err(Outcome::RuntimeInput(_) | Outcome::Provider(_) | Outcome::Failed(_)) => {
                    Line::Passes
                }
                Err(_) => Line::Unsupported,
            }
        };
        let (broken, _) = stated
            .lines
            .iter()
            .map(|line| (line, judge(line)))
            .find(|(_, outcome)| *outcome != Line::Passes)
            .filter(|(_, outcome)| *outcome == Line::False)?;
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

    /// What the parameters that `condition` reads come to together, wherever
    /// it reads them: one that an `&&` skips is read all the same (FN-20:
    /// "for every parameter a condition reads"). `parameter` tells a local
    /// that is one, and `packed` whether a pack's entry may be a constant.
    fn reads(
        &self,
        condition: &Expr,
        given: &[Given],
        packed: bool,
        parameter: impl Fn(LocalId) -> bool,
    ) -> Given {
        let (mut open, mut unsupported) = (false, false);
        let mut entry = || match packed {
            true => unsupported = true,
            false => open = true,
        };
        let mut read = Vec::new();
        condition.walk(&mut |part| match &part.kind {
            ExprKind::Local(local) | ExprKind::Narrowed(local) if parameter(*local) => {
                match given.get(*local) {
                    Some(_) => read.push(*local),
                    None => entry(),
                }
            }
            // FN-20: a closure reads its outer bindings by capture, and
            // a call of a function parameter reads that slot as its callee.
            ExprKind::Call { .. } | ExprKind::StaticCallable(_) => match called_or_referenced(part)
            {
                Some(Callee::Anonymous(function)) => {
                    used_function_parameters(&function.body, &mut read);
                    read.extend(
                        function
                            .captures
                            .iter()
                            .copied()
                            .filter(|id| parameter(*id)),
                    );
                }
                Some(Callee::Parameter { parameter, .. }) => read.push(*parameter),
                _ => {}
            },
            ExprKind::PackEntry { .. } | ExprKind::BoundChild(_) => entry(),
            _ => {}
        });
        for local in read {
            match given.get(local) {
                Some(Given::Open) => open = true,
                Some(Given::Unsupported) | None => unsupported = true,
                Some(Given::Constant(_)) => {}
            }
        }
        match (open, unsupported) {
            (true, _) => Given::Open,
            (false, true) => Given::Unsupported,
            (false, false) => Given::Constant(Rc::new(condition.clone())),
        }
    }

    /// What the call gives the parameter at `slot`, or leaves it to: a
    /// default that is a value counts as given (UNIT-8). `input` is true for
    /// a temporal input: one left out with no value to take, or given a
    /// `null` that leaves it out, "has no such value: it is never valid".
    fn given(
        &self,
        (callee, arguments): (&Callee, &[Argument]),
        slot: usize,
        parameter: &Parameter,
        input: bool,
    ) -> Given {
        if parameter.reference || parameter.var {
            return Given::Open;
        }
        if parameter.pack.is_some() {
            // A pack read whole: its entries are not gathered here.
            let mut entries = arguments
                .iter()
                .filter(|given| given.parameter == Some(slot));
            let open = entries.any(|given| matches!(self.constant(&given.value), Given::Open));
            return if open {
                Given::Open
            } else {
                Given::Unsupported
            };
        }
        let written = arguments.iter().find(|given| given.parameter == Some(slot));
        let value = match written {
            Some(written) => self.constant(&written.value),
            None => match Calls(self.program).omitted(callee, slot, parameter) {
                Some(default) => self.constant(&default),
                // A parameter with no default that is left out has been
                // reported; a default not read here may be a constant.
                None => return Given::Unsupported,
            },
        };
        match value {
            Given::Constant(value)
                if input
                    && matches!(value.kind, ExprKind::Literal(Value::Null))
                    && (written.is_none() || !self.takes_null(&parameter.ty)) =>
            {
                Given::Open
            }
            value => value,
        }
    }

    /// UNIT-8: whether a `null` written for a temporal input of type `ty`
    /// is a constant: "one whose type is a `V?` of a V that is no ordinary
    /// value type" (TYPE-12) is left out by it. False where a type is not
    /// known yet, as a call in a generic body can leave it.
    fn takes_null(&self, ty: &Type) -> bool {
        let open = ty.any_part_within(
            &|part| {
                matches!(
                    part,
                    Type::Parameter { .. } | Type::PackMember { .. } | Type::Unknown | Type::Hole
                )
            },
            &|_| false,
            // "the argument of `delta` is any type"
            &|part| !matches!(part, Type::Delta(_)),
        );
        !open && is_ordinary(self.program, ty)
    }

    /// `value`, what a call gives or leaves a parameter to, as a compile-time
    /// constant whose value needs no provider (NATIVE-7).
    fn constant(&self, value: &Expr) -> Given {
        match evaluated_argument(self.program, value) {
            Outcome::RuntimeInput(_) | Outcome::Provider(_) | Outcome::Failed(_) => Given::Open,
            // Asked of what is written: a call that the evaluation skips
            // needs one all the same.
            evaluated => match (self.provider(value, &[]), evaluated) {
                (Provider::Asked, _) => Given::Open,
                (Provider::None, Outcome::Value(value)) => Given::Constant(value),
                _ => Given::Unsupported,
            },
        }
    }

    /// NATIVE-7: whether the value of `written` needs a provider: it calls a
    /// native value function or a native candidate, "itself or through a
    /// function it calls", or reads a constant that does. Core's own are no
    /// such call.
    fn provider(&self, written: &Expr, given: &[Given]) -> Provider {
        let mut scan = Scan {
            program: self.program,
            seen: HashSet::new(),
            applied: HashSet::new(),
            instances: HashSet::new(),
            // GEN-13: none where the program's instances may never end.
            left: if self.follows { crate::INSTANCES } else { 0 },
            pending: vec![(value_body(written), Slots::Given(given))],
            called: HashSet::new(),
            waiting: HashMap::new(),
            released: Vec::new(),
            found: Provider::None,
        };
        while scan.found != Provider::Asked {
            if let Some(handed) = scan.released.pop() {
                if let ExprKind::StaticCallable(target) = &handed.value.kind {
                    scan.call(&handed.value, target, &[], &handed.slots, handed.fixed);
                }
            } else if let Some((body, slots)) = scan.pending.pop() {
                crate::hir::walk_statements(&body.statements, &mut |part| scan.part(part, &slots));
            } else {
                break;
            }
        }
        scan.found
    }

    /// The faults that `call` makes and no declaration tells: those of its
    /// instance and of the defaults it leaves arguments to. With them, the
    /// call as their maker. `None` where there is none.
    fn followed(&mut self, call: &Expr) -> Option<(MakingCall, Vec<Fault>)> {
        let (called, generics, packs, varies) = match &call.kind {
            ExprKind::Construct {
                module,
                declaration,
                ..
            } => {
                let Type::Named { arguments, .. } = &call.ty else {
                    return None;
                };
                let called = (*module, *declaration);
                (called, &arguments[..], &[][..], !arguments.is_empty())
            }
            _ => {
                let callee = called_or_referenced(call)?;
                let varies = !callee.generics().is_empty()
                    || callee.test_candidates().is_some()
                    || matches!(callee, Callee::Candidate { operator_generics, .. }
                        if !operator_generics.is_empty());
                (
                    callee.declaration()?,
                    callee.generics(),
                    callee.type_packs(),
                    varies,
                )
            }
        };
        if !self.follows
            || !varies
            || !self.reaching.contains(&called)
            || self.rejected.iter().any(|&at| within(at, call.at))
        {
            return None;
        }
        let mut faults = match instance_of(self.program, call) {
            Some((key, instance)) => self.instance_faults(key, &instance).to_vec(),
            None => Vec::new(),
        };
        faults.extend(self.omitted_faults(called, call));
        if faults.is_empty() {
            return None;
        }
        let making = MakingCall::new(self.program, called, generics, packs, call.at);
        Some((making, faults))
    }

    /// UNIT-8, TYPE-5, GEN-7 I8: the faults of the defaults that `call`, a
    /// call or a constructor of `called`, leaves arguments to, as its generic
    /// arguments make them. One that names none is judged where it is written.
    fn omitted_faults(&mut self, called: Declaration, call: &Expr) -> Vec<Fault> {
        let program = self.program;
        let unit = &program.modules[called.0];
        let given = |arguments: &[Argument], slot| {
            let mut arguments = arguments.iter();
            arguments.any(|argument| argument.parameter == Some(slot))
        };
        let mut defaults = Vec::new();
        match (&call.kind, unit.details.get(called.1)) {
            (
                ExprKind::Call {
                    callee, arguments, ..
                },
                Some(Detail::Callable(signature)),
            ) if whole_generics(program, callee) => {
                for (slot, parameter) in signature.parameters.iter().enumerate() {
                    if parameter.pack.is_none()
                        && !given(arguments, slot)
                        && let Some(LeftOut::Default(DefaultValue::Specialized(default))) =
                            left_out(program, callee, slot, parameter)
                    {
                        defaults.push((slot, default.value));
                    }
                }
            }
            (ExprKind::Construct { .. }, _) => {
                for (slot, default) in left_to_defaults(program, call) {
                    if let DefaultValue::Specialized(default) = default {
                        defaults.push((slot, default.value));
                    }
                }
            }
            _ => {}
        }
        let mut faults = Vec::new();
        for (slot, default) in defaults {
            if self.omitting.insert((called, slot)) {
                let mut calls = Vec::new();
                walk_value(&default, &mut calls);
                faults.extend(self.faults_of(&calls));
                self.omitting.remove(&(called, slot));
            }
        }
        faults
    }

    /// The faults of `instance`: of the calls its body and its lines make,
    /// and of the instances those make.
    fn instance_faults(&mut self, key: InstanceKey, instance: &Instance) -> Rc<Vec<Fault>> {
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
        let faults = Rc::new(self.faults_of(&calls));
        self.found.insert(key, Rc::clone(&faults));
        faults
    }

    /// The faults of `calls` and of what they make, but for those told where
    /// they are written. A call reached on two paths is kept with the first.
    fn faults_of(&mut self, calls: &[Expr]) -> Vec<Fault> {
        let mut faults: Vec<Fault> = Vec::new();
        for call in calls {
            if self.told.contains(&call.at) {
                continue;
            }
            let own = self.judged(call).map(|report| Fault {
                report,
                path: Vec::new(),
            });
            let inner = stacker::maybe_grow(RED_ZONE, STACK_GROWTH, || self.followed(call));
            let inner = inner.into_iter().flat_map(|(making, mut inner)| {
                for fault in &mut inner {
                    fault.path.push(making.clone());
                }
                inner
            });
            for fault in own.into_iter().chain(inner) {
                if !faults.iter().any(|told| told.report == fault.report) {
                    faults.push(fault);
                }
            }
        }
        faults
    }
}

/// The instance that `call`, a call or a function given, makes where it
/// gives every generic argument.
pub(crate) fn instance_of(program: &Program, call: &Expr) -> Option<(InstanceKey, Arc<Instance>)> {
    let (callee, constants) = program.made_const_inputs(call)?;
    let called = callee.declaration()?;
    let (generics, answers) = (callee.generics(), callee.requirements());
    if !whole_generics(program, callee)
        || constants.outgrown
        || bounded_instance_key(
            &program.limits,
            called,
            generics,
            callee.type_packs(),
            answers,
        )
        .is_none()
    {
        return None;
    }
    // FN-19, GEN-7j: a body that waits for what a pack holds, or for a
    // branch that a type selects, is read only with the call's entries,
    // none among them. A function given says none of its packs'.
    let Some(Detail::Callable(signature)) = program.modules[called.0].details.get(called.1) else {
        return None;
    };
    let entries = match &call.kind {
        ExprKind::Call { arguments, .. } => {
            let inputs = program.call_pack_inputs(callee, generics, signature, arguments);
            Some(inputs)
        }
        _ => {
            let packs = signature
                .parameters
                .iter()
                .any(|given| given.pack.is_some());
            (!packs).then(Vec::new)
        }
    };
    let inputs = InstanceInputs {
        pack_inputs: entries.as_deref(),
        type_packs: callee.type_packs(),
        constants: &constants.values,
        test_candidates: callee.test_candidates(),
        ..InstanceInputs::default()
    };
    let made = program.make_instance(called, generics, answers, inputs)?;
    let instance = program.instance(made);
    // ERR-9: one that is rejected is told so already.
    (instance.state() == InstanceState::Checked).then(|| (instance.key().clone(), instance))
}

/// True when `inner` lies inside `outer`, in the same file.
fn within(inner: Location, outer: Location) -> bool {
    inner.file == outer.file
        && outer.span.start <= inner.span.start
        && inner.span.end <= outer.span.end
}

/// TYPE-5: the default of each field that the constructor `made` leaves out,
/// as the struct it applies has it, with the field's position.
fn left_to_defaults<'p>(program: &'p Program, made: &Expr) -> Vec<(usize, DefaultValue<'p>)> {
    let fields = fields_of(program, &made.ty).unwrap_or_default();
    omitted_fields(program, made)
        .filter_map(|(slot, field)| {
            let (_, ty) = fields.get(slot)?;
            Some((slot, applied_field_default(program, field, &made.ty, ty)?))
        })
        .collect()
}

/// A function whose body the walk of [`Check::provider`] reads: its
/// declaration, and the instance where one is read (GEN-7).
type Reached = (Declaration, Option<InstanceKey>);

/// Whose parameters a function parameter named in a body is one of (FN-17).
#[derive(Clone)]
enum Slots<'a> {
    /// The callee's whose line is judged, with what the call gives each.
    /// Only the condition and its nested functions share them.
    Given(&'a [Given]),
    /// Those of a function reached from there. What each is given is
    /// followed once a body of that function calls it. `Rc` shares the key.
    Of(Rc<Reached>),
    /// No function's: a constant's value or a default.
    None,
}

/// A function given for a parameter, until that parameter is called.
struct Handed<'a> {
    /// The [`ExprKind::StaticCallable`] written as the argument.
    value: Expr,
    /// Whose parameters it names.
    slots: Slots<'a>,
    /// How many ordinary inputs the parameter's template supplies.
    fixed: usize,
}

/// The walk of [`Check::provider`]: over what an evaluation can reach by what is
/// written, a part it skips among them, and no default that a call gives an
/// argument for nor a function that is named and not called.
struct Scan<'a> {
    program: &'a Program,
    /// What has been walked: a declaration, or the default at a slot of one.
    seen: HashSet<(Declaration, Option<usize>)>,
    /// The defaults walked as a generic argument selects them, written out:
    /// two applications can have two (GEN-7).
    applied: HashSet<String>,
    instances: HashSet<InstanceKey>,
    /// How many more instances and such defaults are followed (GEN-13). Past
    /// them the walk does not say.
    left: usize,
    /// The bodies still to walk.
    pending: Vec<(Body, Slots<'a>)>,
    /// FN-17: the function parameters that a body walked calls. One that a
    /// body only hands on is called where its receiver calls it.
    called: HashSet<(Rc<Reached>, usize)>,
    /// What is given for each parameter that no body walked calls yet.
    waiting: HashMap<(Rc<Reached>, usize), Vec<Handed<'a>>>,
    /// The functions given that are called, still to follow.
    released: Vec<Handed<'a>>,
    found: Provider,
}

impl<'a> Scan<'a> {
    fn part(&mut self, part: &Expr, slots: &Slots<'a>) {
        match &part.kind {
            ExprKind::Constant {
                module,
                declaration,
            } => {
                let value = self.program.modules[*module].constants.get(*declaration);
                if let Some(Some(value)) = value
                    && self.seen.insert(((*module, *declaration), None))
                {
                    self.pending.push((value_body(&value.value), Slots::None));
                }
            }
            ExprKind::Call {
                callee, arguments, ..
            } => self.call(part, callee, arguments, slots, 0),
            // TYPE-5: a field left out is given its default.
            ExprKind::Construct {
                module,
                declaration,
                ..
            } => {
                for (slot, default) in left_to_defaults(self.program, part) {
                    self.default(((*module, *declaration), slot), default);
                }
            }
            _ => {}
        }
    }

    /// The default that `slot` of a declaration is left to, once.
    fn default(&mut self, (called, slot): (Declaration, usize), default: DefaultValue<'_>) {
        let new = match &default {
            DefaultValue::Declared(_) => self.seen.insert((called, Some(slot))),
            DefaultValue::Specialized(applied) => {
                self.applied.insert(format!("{:?}", applied.value)) && self.allowed()
            }
        };
        if new {
            self.pending.push((value_body(&default), Slots::None));
        }
    }

    /// Takes one from what is left to follow.
    fn allowed(&mut self) -> bool {
        match self.left.checked_sub(1) {
            Some(left) => {
                self.left = left;
                true
            }
            None => {
                self.unknown();
                false
            }
        }
    }

    /// A callee whose body is not known here.
    fn unknown(&mut self) {
        if self.found == Provider::None {
            self.found = Provider::Unknown;
        }
    }

    /// FN-17: a body calls the function parameter at `slot` of `owner`, so
    /// what is given for it is called.
    fn calls_parameter(&mut self, owner: &Rc<Reached>, slot: usize) {
        let place = (Rc::clone(owner), slot);
        if let Some(given) = self.waiting.remove(&place) {
            self.released.extend(given);
        }
        self.called.insert(place);
    }

    /// The function parameters that `arguments` hand to a callee whose use
    /// of them is not followed: it is taken to call each.
    fn handed_on(&mut self, arguments: &[Argument], slots: &Slots<'a>) {
        let Slots::Of(owner) = slots else { return };
        let mut used = Vec::new();
        for argument in arguments {
            if matches!(argument.value.kind, ExprKind::StaticCallable(_)) {
                used_function_parameters(&value_body(&argument.value), &mut used);
            }
        }
        for slot in used {
            self.calls_parameter(owner, slot);
        }
    }

    /// `call`, a call of `callee`, or that function where what it is given
    /// to calls it. In the latter case `fixed` counts the ordinary inputs
    /// that the receiving template guarantees, with no expressions here.
    fn call(
        &mut self,
        call: &Expr,
        callee: &Callee,
        arguments: &[Argument],
        slots: &Slots<'a>,
        fixed: usize,
    ) {
        let program = self.program;
        if let Callee::Anonymous(function) = callee {
            self.handed_on(arguments, slots);
            self.pending.push((function.body.clone(), slots.clone()));
            return;
        }
        let Some(called) = callee.declaration() else {
            self.handed_on(arguments, slots);
            match (callee, slots) {
                (Callee::Parameter { parameter, .. }, Slots::Given(bindings)) => {
                    if let Some(Given::Constant(value)) = bindings.get(*parameter)
                        && let ExprKind::StaticCallable(target) = &value.kind
                    {
                        // FN-17, UNIT-8: only omitted arguments use defaults.
                        // Forwarded callbacks still refer to the caller's slots.
                        let placed =
                            crate::known_constants::callback_arguments(program, target, arguments);
                        self.call(value, target, &placed, slots, fixed);
                    }
                }
                (Callee::Parameter { parameter, .. }, Slots::Of(owner)) => {
                    self.calls_parameter(owner, *parameter);
                }
                (Callee::Parameter { .. }, Slots::None) => {}
                _ => self.unknown(),
            }
            return;
        };
        let unit = &program.modules[called.0];
        let native = matches!(
            unit.declarations[called.1].kind,
            DeclarationKind::NativeFunction(_)
                | DeclarationKind::NativeImplementation(_)
                | DeclarationKind::NativeCandidate(..)
                | DeclarationKind::NativeCandidateImplementation(_)
        );
        let core = program.core() == Some(called.0);
        if native && !core {
            self.found = Provider::Asked;
            return;
        }
        // The callee whose body says which functions given it calls. What
        // core does with one is not read: it is taken to call it.
        let mut receiver = None;
        if core {
            // What core's own calls of a program's is, the requirement that
            // a candidate answers says.
            self.answers(callee.requirements());
        } else {
            // One more application is made only while any is left.
            let generic = !callee.generics().is_empty() || callee.test_candidates().is_some();
            if generic && !self.allowed() {
                return;
            }
            let instance = Calls(program).instance(call);
            let declared = unit.bodies.get(called.1).and_then(Option::as_ref);
            let lines = match &instance {
                Some(instance) => instance.expectations(),
                None => unit.expectations.get(called.1),
            };
            let lines = lines.map(crate::hir::Expectations::as_body);
            let body = instance.as_deref().map(Instance::body).or(declared);
            let new = match &instance {
                Some(instance) => self.instances.insert(instance.key().clone()),
                None => self.seen.insert((called, None)),
            };
            let key = instance.as_deref().map(|instance| instance.key().clone());
            let reached: Rc<Reached> = Rc::new((called, key));
            if new {
                let mut selects = selected_in_instances(unit, called.1);
                if instance.is_none() && selects.next().is_some() {
                    self.unknown();
                }
                for body in body.cloned().into_iter().chain(lines) {
                    self.pending.push((body, Slots::Of(Rc::clone(&reached))));
                }
            }
            receiver = Some(reached);
        }
        for argument in arguments {
            if matches!(argument.value.kind, ExprKind::StaticCallable(_))
                && let Some(slot) = argument.parameter
            {
                // FN-17b: the helper supplies every fixed input of the
                // template. Reflected inputs may still have defaults.
                let inputs = unit.details.get(called.1).and_then(|detail| {
                    let Detail::Callable(signature) = detail else {
                        return None;
                    };
                    let Type::Function(template) = &signature.parameters.get(slot)?.ty else {
                        return None;
                    };
                    Some(template.ordinary_parameters().count())
                });
                let handed = Handed {
                    value: argument.value.clone(),
                    slots: slots.clone(),
                    fixed: inputs.unwrap_or(0),
                };
                match receiver.as_ref().map(|owner| (Rc::clone(owner), slot)) {
                    Some(place) if !self.called.contains(&place) => {
                        self.waiting.entry(place).or_default().push(handed);
                    }
                    _ => self.released.push(handed),
                }
            }
        }
        self.omitted(called, callee, arguments, fixed);
    }

    /// The defaults that a call of `callee` leaves arguments to (UNIT-8).
    fn omitted(
        &mut self,
        called: Declaration,
        callee: &Callee,
        arguments: &[Argument],
        mut fixed: usize,
    ) {
        let unit = &self.program.modules[called.0];
        let Some(Detail::Callable(signature)) = unit.details.get(called.1) else {
            return;
        };
        for (slot, parameter) in signature.parameters.iter().enumerate() {
            // FN-18: configuration never consumes a template input.
            if !parameter.configuration && fixed > 0 {
                fixed -= 1;
                continue;
            }
            let given = arguments.iter().any(|given| given.parameter == Some(slot));
            let left = parameter.has_default || parameter.configuration;
            if !given
                && left
                && parameter.pack.is_none()
                && let Some(LeftOut::Default(default)) =
                    left_out(self.program, callee, slot, parameter)
            {
                self.default((called, slot), default);
            }
        }
    }

    /// The candidates that answer a call's requirements (GEN-16), at any
    /// depth: what the function called calls for them.
    fn answers(&mut self, answers: &[Answer]) {
        for answer in answers {
            let Answer::Candidate {
                module,
                declaration,
                requirements,
                ..
            } = answer
            else {
                continue;
            };
            self.answers(requirements);
            let unit = &self.program.modules[*module];
            let body = unit.bodies.get(*declaration).and_then(Option::as_ref);
            if self.program.core() == Some(*module) {
                continue;
            }
            match body {
                Some(body) if self.seen.insert(((*module, *declaration), None)) => {
                    let slots = Slots::Of(Rc::new(((*module, *declaration), None)));
                    self.pending.push((body.clone(), slots.clone()));
                    let lines = unit.expectations.get(*declaration);
                    if let Some(lines) = lines {
                        self.pending.push((lines.as_body(), slots));
                    }
                }
                Some(_) => {}
                None => self.found = Provider::Asked,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::known_constants::{Counter, INPUT_DEPTH, Limits};
    use crate::tests::analyse_files;
    use hgl_source::{FileId, SourceMap};

    /// Analyse the module and keep the source of the typed FLAG initializer.
    fn flag_initializer(source: &str) -> (Program, Expr, SourceMap, FileId) {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", source).unwrap();
        let mut diagnostics = Diagnostics::new();
        let program = analyse_files(&sources, &[file], &mut diagnostics);
        assert!(!diagnostics.has_errors(), "{diagnostics:?}");
        let unit = &program.modules[0];
        let flag = unit.constants[unit.scope["FLAG"][0]]
            .as_ref()
            .unwrap()
            .value
            .clone();
        (program, flag, sources, file)
    }

    /// FN-20, UNIT-13: a local read spends a step on its bound value too.
    #[test]
    fn condition_exhaustion_is_distinct_from_an_unsupported_expression() {
        let (program, flag, _, _) = flag_initializer("module m\nconst FLAG: bool = false\n");
        let local = Expr::unsettled(ExprKind::Local(0), flag.ty.clone(), flag.at);
        let read = |steps| {
            let limits = Limits {
                steps,
                ..Limits::default()
            };
            Reader::with_limits(&program, limits).condition_value(
                &Calls(&program),
                &local,
                &[],
                vec![(0, Rc::new(flag.clone()))],
            )
        };
        let spent = Outcome::Limit {
            counter: Counter::Steps,
            bound: 1,
            root: local.at,
            at: flag.at,
        };
        assert_eq!(read(1), Err(spent));
        assert_eq!(read(2), Ok(false));
        assert_eq!(
            Reader::new(&program).condition_value(&Calls(&program), &local, &[], vec![]),
            Err(Outcome::Unsupported(local.at))
        );
    }

    /// UNIT-13, ERR-9, LEX-12: each reason for no value is told apart, with
    /// the part of the expression that gives it.
    #[test]
    fn an_outcome_names_its_reason_and_its_place() {
        let (program, flag, sources, file) = flag_initializer(concat!(
            "module m\n",
            "const fn pick(n: i64) -> bool => [true][n]\n",
            "const fn deep(n: i64) -> bool => deep(n)\n",
            "const fn takes(text: str) -> bool => true\n",
            "const fn outside() -> bool => pick(1)\n",
            "const fn nested() -> bool => deep(1)\n",
            "const fn copied() -> bool => takes(\"abcd\")\n",
            "const ENTRIES: dict<i64, bool> = {1: true}\n",
            "const fn entry(k: i64) -> bool => ENTRIES[k]\n",
            "const fn missing() -> bool => entry(2)\n",
            "const WHEN: zoned_datetime = @2026-09-03T09:30+01:00[Europe/London]\n",
            "const FLAG: bool = pick(0)\n",
        ));
        let unit = &program.modules[0];
        let returned = |name: &str| {
            let body = unit.bodies[unit.scope[name][0]].as_ref().unwrap();
            let [
                Stmt::Return {
                    value: Some(value), ..
                },
            ] = body.statements.as_slice()
            else {
                panic!("{name} returns one value");
            };
            value.clone()
        };
        let written = |at: Location| sources.file(file).slice(at.span).to_string();

        assert!(matches!(
            evaluated_argument(&program, &flag),
            Outcome::Value(_)
        ));
        let Outcome::Failed(at) = evaluated_argument(&program, &returned("outside")) else {
            panic!("an entry past the end fails");
        };
        assert_eq!(written(at), "[true][n]");
        let Outcome::Failed(at) = evaluated_argument(&program, &returned("missing")) else {
            panic!("a key that is not held fails");
        };
        assert_eq!(written(at), "ENTRIES[k]");

        let when = unit.constants[unit.scope["WHEN"][0]].as_ref().unwrap();
        let Outcome::Provider(at) = evaluated_argument(&program, &when.value) else {
            panic!("the run's provider checks a zone");
        };
        assert_eq!(written(at), "@2026-09-03T09:30+01:00[Europe/London]");

        let parameter = returned("pick");
        let Outcome::RuntimeInput(at) = evaluated_argument(&program, &parameter) else {
            panic!("a parameter is no constant");
        };
        assert_eq!(written(at), "n");

        let nested = returned("nested");
        let Outcome::Limit {
            counter,
            bound,
            root,
            ..
        } = evaluated_argument(&program, &nested)
        else {
            panic!("a call that never ends is too deep");
        };
        assert_eq!(
            (counter, bound, root),
            (Counter::Depth, INPUT_DEPTH, nested.at)
        );

        let copied = returned("copied");
        let limits = Limits {
            copied: 3,
            ..Limits::default()
        };
        let Err(Outcome::Limit {
            counter,
            bound,
            root,
            at,
        }) = Reader::with_limits(&program, limits).condition_value(
            &Calls(&program),
            &copied,
            &[],
            vec![],
        )
        else {
            panic!("the text is not copied");
        };
        assert_eq!((counter, bound, root), (Counter::Copied, 3, copied.at));
        assert_eq!(written(at), "\"abcd\"");
    }

    /// UNIT-13: a declaration in a block read as an operand is placed at the
    /// name it declares, in a body that is called and in a root of its own.
    #[test]
    fn a_limit_names_a_declaration_in_an_operand() {
        let (program, flag, _, _) = flag_initializer(concat!(
            "module m\n",
            "const fn pick(n: i64) -> bool => [true][n]\n",
            "const fn held() -> bool {\n",
            "    return pick({\n",
            "        let first = 0\n",
            "        first\n",
            "    })\n",
            "}\n",
            "const FLAG: bool = held()\n",
        ));
        let unit = &program.modules[0];
        let body = unit.bodies[unit.scope["held"][0]].as_ref().unwrap();
        let first = body.locals.iter().find(|local| local.name == "first");
        let first = first.expect("the block's own local").at;
        let [
            Stmt::Return {
                value: Some(operand),
                ..
            },
        ] = body.statements.as_slice()
        else {
            panic!("`held` returns one value");
        };
        for (root, locals) in [(&flag, &[][..]), (operand, body.locals.as_slice())] {
            // Either root takes fewer steps than this.
            let mut stops = Vec::new();
            let read = (0..64).find_map(|steps| {
                let limits = Limits {
                    steps,
                    ..Limits::default()
                };
                let reader = Reader::with_limits(&program, limits).among(locals);
                match reader.condition_value(&Calls(&program), root, &[], vec![]) {
                    Err(Outcome::Limit {
                        counter: Counter::Steps,
                        at,
                        ..
                    }) => {
                        stops.push(at);
                        None
                    }
                    read => Some(read),
                }
            });
            assert_eq!(read, Some(Ok(true)), "{stops:?}");
            assert!(stops.contains(&first), "{stops:?}");
        }
    }

    /// UNIT-8, UNIT-13, FN-20: compare the former direct read with the
    /// shared root, including the returned expression's source location.
    #[test]
    fn a_default_keeps_its_value_and_place() {
        let (program, expression, sources, file) = flag_initializer(concat!(
            "module m\n",
            "const fn flag(value: bool = false) -> bool => value\n",
            "const FLAG: bool = flag()\n",
        ));
        let previous = Reader::new(&program)
            .direct_argument(&Calls(&program), &expression)
            .unwrap();
        let Outcome::Value(current) = evaluated_argument(&program, &expression) else {
            panic!("the default is constant");
        };
        assert_eq!(*current, previous);
        assert_eq!(sources.file(file).slice(current.at.span), "false");
        assert!(matches!(
            current.kind,
            ExprKind::Literal(Value::Bool(false))
        ));
    }
}
