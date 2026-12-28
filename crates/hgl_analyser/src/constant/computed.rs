//! What a call of a value function, or an `if`, comes to in a constant
//! expression (part of the constant reader, layer 5).
//!
//! UNIT-13 lets a constant be computed by a value function, and the owner's
//! ruling on hgl-compiler#2233 (answer O1) lets the same expression stand
//! where a call needs a constant, `sized<f64, double(K)>(1.0)`, "so long as
//! it can be computed using a const function". [`computed`] reads such an
//! argument, and [`of_constant`] the expression a constant is declared with,
//! so a constant and what it is computed by are one value. A size, a `switch`
//! label and a struct's application written so are read as before.
//!
//! It follows a function that is not generic and has neither configuration,
//! `requires` nor `expect`, through its `let`s, its `if`s and its `return`s.
//! What it does not follow, a loop or a native function among them, is a
//! constant whose value this compiler does not work out. An `if` whose guard
//! waits for a generic value parameter is held with both its values
//! ([`ConstantValue::Choice`]) until an instance gives that (GEN-7).

use std::cell::{Cell, RefCell};

use hgl_diagnostics::Location;

use super::{
    At, Constants, Fault, Scope, Typed, body_of, bound, fails_to_evaluate, fit, names_constant_of,
    parts, value, worked_out, written_type,
};
use crate::body::terms::{Arm, Head, Input, Match, Passing, Policy, ReturnScope, Role};
use crate::body::{OwnerBody, OwnerId, Slot, Term, Use, walk};
use crate::constant_terms::default_of;
use crate::program::{Binding, DeclarationKind, LocalKind, Role as FunctionRole};
use crate::type_facts::{contains_query, symbolic};
use crate::types::{Argument, Constant, ConstantValue, Scalar, Type};
use hgl_source::FileId;

/// How many calls, and choices an instance makes, one expression is
/// followed through.
const STEPS: usize = 4096;

/// How many written nodes the functions being followed inside one another
/// have together. The reader calls itself for what is nested, and the
/// analyser's stack allows a tree of this depth beside the argument's own.
const NODES: usize = 400;

/// How many values, and octets of text, reading names may copy in all. What
/// waits for a generic value parameter is held as an expression, which each
/// read of a name copies: `x + x` of one of n parts has 2n.
const COPIED: usize = 1 << 16;

/// What following calls for one expression has used.
#[derive(Default)]
pub(super) struct Calls {
    steps: Cell<usize>,
    nodes: Cell<usize>,
    copied: Cell<usize>,
    /// The defaults being evaluated, so that one that leads back to itself,
    /// which is reported as that (UNIT-8), ends here.
    defaults: RefCell<Vec<(OwnerId, Use)>>,
}

impl Calls {
    /// Adds `count` to `used`, or ends the reading past `limit`.
    fn spend(used: &Cell<usize>, count: usize, limit: usize) -> Result<(), Fault> {
        let total = used.get().saturating_add(count);
        if total > limit {
            return Err(Fault::NotConstant);
        }
        used.set(total);
        Ok(())
    }
}

/// Counts a copy of `value`, which a name stands for, where `scope` follows
/// calls. It is asked before the copy is made.
pub(super) fn copies(value: &ConstantValue, scope: &Scope) -> Result<(), Fault> {
    let Some(calls) = &scope.constants.followed else {
        return Ok(());
    };
    let mut waiting = vec![value];
    while let Some(value) = waiting.pop() {
        let own = match value {
            ConstantValue::Str(text) => 1 + text.len(),
            _ => 1,
        };
        Calls::spend(&calls.copied, own, COPIED)?;
        match value {
            ConstantValue::Unary(_, of)
            | ConstantValue::Field(of, _)
            | ConstantValue::Octets { read: of, .. }
            | ConstantValue::Constructed { from: of, .. } => waiting.push(of),
            ConstantValue::Binary(_, left, right)
            | ConstantValue::Entry(left, right)
            | ConstantValue::RangeLength(left, right) => waiting.extend([&**left, &**right]),
            ConstantValue::Choice(parts) => waiting.extend(parts.iter()),
            ConstantValue::List(values) | ConstantValue::Tuple(values) => {
                waiting.extend(values);
            }
            _ => {}
        }
    }
    Ok(())
}

/// What the constant expression `used` comes to, as [`super::typed`] reads
/// it, with the value functions it calls evaluated. [`Fault::NotConstant`]
/// where it names what is known only when the program runs, in a part that is
/// not evaluated too (GEN-8c).
pub(crate) fn computed(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    let at = super::at(scope.program, used)?;
    if names(at, |at| runtime_name(at, scope)) {
        return Err(Fault::NotConstant);
    }
    // What a part comes to with calls followed is not what an ordinary
    // reading holds it as, so this reading keeps its own.
    let constants = Constants {
        defer_type_queries: scope.constants.defer_type_queries,
        followed: Some(Calls::default()),
        settled: scope.constants.settled.clone(),
        ..Constants::default()
    };
    let calling = Scope {
        constants: &constants,
        ..*scope
    };
    match super::typed(used, expected, &calling) {
        Err(Fault::NotConstant) => Ok(Typed::unevaluated(expected.cloned())),
        // A constant that fails is reported where it is declared, and says
        // nothing more here (ERR-9).
        Err(Fault::Failed)
            if !names(at, |at| {
                names_constant_of(at, scope).is_some_and(|key| fails_to_evaluate(scope, key))
            }) =>
        {
            Ok(failure(expected))
        }
        read => read,
    }
}

/// The value of the constant `key` of a module, where value functions compute
/// the expression `at` it is declared with, as a value of its type `ty`
/// (UNIT-13). `None` where that is not worked out, and the constant is held
/// by its name.
pub(super) fn of_constant(
    key: (usize, usize),
    at: At,
    ty: Option<&Type>,
    scope: &Scope,
) -> Option<Result<Typed, Fault>> {
    let ty = ty.filter(|_| scope.constants.followed.is_none())?;
    let read = computed((at.owner, at.used), Some(ty), scope).ok()?;
    if read.failed {
        return Some(Err(Fault::Failed));
    }
    let value = settled(read, ty, scope)?;
    let read = Typed::of(value, Some(ty.clone()));
    let mut kept = scope.constants.settled.borrow_mut();
    kept.insert(key, read.clone());
    Some(Ok(read))
}

/// `read` as a value of `ty` that nothing is left to say of, a constant held
/// by its name included. `None` for any other.
pub(super) fn settled(read: Typed, ty: &Type, scope: &Scope) -> Option<ConstantValue> {
    let value = fit(read, Some(ty), scope.program).ok()?;
    let named = |value: &ConstantValue| {
        matches!(
            value,
            ConstantValue::Named { .. } | ConstantValue::Unknown | ConstantValue::Parameter { .. }
        )
    };
    (worked_out(&value) && !contains_query(&value, &named)).then_some(value)
}

/// Whether evaluating `used`, given to a place of the type `expected`, fails
/// whatever the names in it that a run gives come to (ERR-9). It looks into
/// what a call or a constructor evaluates, `Settings(width: 4 // 0)`, though
/// the whole is no value this reader holds.
pub(crate) fn fails_in_part(used: (OwnerId, Use), expected: Option<&Type>, scope: &Scope) -> bool {
    let Ok(at) = super::at(scope.program, used) else {
        return false;
    };
    match computed(used, expected, scope) {
        Ok(read) if read.failed => return true,
        Ok(read) if !matches!(read.value, ConstantValue::Unevaluated) => return false,
        _ => {}
    }
    let at = parts::constructor(at.own());
    let within = |(part, ty): (At, Option<Type>)| {
        // One whose type is not known here is not judged: a literal's value
        // follows from it (EXPR-5).
        ty.is_some_and(|ty| fails_in_part((part.owner, part.used), Some(&ty), scope))
    };
    if let Term::Select {
        subject: None,
        arms,
    } = at.term()
    {
        let boolean = Type::Scalar(Scalar::Bool);
        for arm in arms {
            let guard = match &arm.test {
                Match::Boolean(guard) => {
                    let read = computed((at.owner, *guard), Some(&boolean), scope);
                    let Ok(read) = read else { return false };
                    if read.failed {
                        return true;
                    }
                    read.value
                }
                _ => ConstantValue::Bool(true),
            };
            match guard {
                ConstantValue::Bool(true) => {
                    let taken = at.to(arm.body).own();
                    let Term::Region {
                        steps,
                        tail: Some(tail),
                    } = taken.term()
                    else {
                        return false;
                    };
                    return steps.is_empty() && fails_in_part((at.owner, *tail), expected, scope);
                }
                ConstantValue::Bool(false) => {}
                _ => return false,
            }
        }
        return false;
    }
    if let Some(fields) = parts::constructed_fields(at, expected, scope) {
        return fields.into_iter().any(within);
    }
    let Some((function, inputs)) = Function::called(at, scope) else {
        return false;
    };
    let Ok(given) = function.given(inputs) else {
        return false;
    };
    (function.body.declaration.parameters.iter().zip(given))
        .filter_map(|(parameter, given)| {
            Some((at.to(given?), function.type_of(parameter.annotation, scope)))
        })
        .any(within)
}

/// Whether `test` holds of a name written in the expression `at`.
fn names(at: At, test: impl Fn(At) -> bool) -> bool {
    walk::references(at.body, at.used).any(|used| test(at.to(used)))
}

/// Whether `at` names a parameter or a local whose value is known only when
/// the program runs. A generic parameter's is an instance's, and `scope`
/// knows that of a pass over fields or pack keys (CTRL-12, CTRL-16).
fn runtime_name(at: At, scope: &Scope) -> bool {
    match bound(at, scope) {
        Some((_, Binding::Local { at, kind })) => {
            *kind != LocalKind::GenericParameter
                && !scope.arguments.iter().any(|(given, _)| given == at)
                && (scope.parameter)(*at).is_none()
        }
        _ => false,
    }
}

/// A constant of the type `expected` whose evaluation fails (ERR-9).
fn failure(expected: Option<&Type>) -> Typed {
    Typed {
        failed: true,
        ..Typed::unevaluated(expected.cloned())
    }
}

/// Where the statements of a region end.
enum End {
    /// With a `return`, and the value it gives.
    Return(Typed),
    /// After the last, with the value of the region where it has one.
    Tail(Option<Typed>),
    /// With an evaluation that fails.
    Fails,
}

/// The value function a call names, where it is one that is followed.
struct Function<'b> {
    owner: OwnerId,
    body: &'b OwnerBody,
    file: FileId,
}

impl<'b> Function<'b> {
    /// The function the call `at` names, and what the call gives it.
    fn called(at: At<'b>, scope: &Scope<'b>) -> Option<(Self, &'b [Input])> {
        let program = scope.program;
        let Term::Apply {
            head: Head::Callable(callee),
            inputs,
        } = at.term()
        else {
            return None;
        };
        let (
            _,
            Binding::Declarations {
                module,
                declarations,
            },
        ) = bound(at.to(*callee).own(), scope)?
        else {
            return None;
        };
        let unit = &program.modules[*module];
        let [declaration] = declarations.as_slice() else {
            return None;
        };
        let declared = &unit.declarations[*declaration];
        if declared.kind != DeclarationKind::Function(FunctionRole::Value) {
            return None;
        }
        let owner = declared.owner?;
        let body = body_of(program, owner)?;
        let conditional =
            |(slot, _): &(Slot, Use)| matches!(slot, Slot::Requires | Slot::Expect(_));
        let followed = body.declaration.generics.is_empty()
            && body.declaration.configuration.is_empty()
            && !body.roots.iter().any(conditional);
        followed.then(|| {
            let file = unit.files[declared.file].file;
            (Self { owner, body, file }, inputs.as_slice())
        })
    }

    /// The type written at `written` of the declaration.
    fn type_of(&self, written: Option<Use>, scope: &Scope) -> Option<Type> {
        written_type(
            (self.owner, self.body, written?),
            scope.program,
            self.file,
            scope.constants,
        )
    }

    /// EXPR-2: which of `inputs` each parameter is given, by position or by
    /// its name. `None` for one the call leaves to its default.
    fn given(&self, inputs: &[Input]) -> Result<Vec<Option<Use>>, Fault> {
        let parameters = &self.body.declaration.parameters;
        let mut given: Vec<Option<Use>> = vec![None; parameters.len()];
        let mut positional = 0;
        for input in inputs {
            let slot = match &input.role {
                Role::Positional => {
                    positional += 1;
                    positional - 1
                }
                Role::Labelled(label) => parameters
                    .iter()
                    .position(|parameter| {
                        (parameter.name.as_ref()).is_some_and(|name| name.text == label.text)
                    })
                    .ok_or(Fault::NotConstant)?,
                _ => return Err(Fault::NotConstant),
            };
            let Some(place) = given.get_mut(slot).filter(|place| place.is_none()) else {
                return Err(Fault::NotConstant);
            };
            *place = Some(input.value);
        }
        Ok(given)
    }
}

/// A parameter's value, or a `let`'s, by where it is declared.
type Local = (Location, Type, Argument);

/// What the call `at` of a value function comes to, where `scope` follows
/// calls. [`Fault::NotConstant`] for any other.
pub(super) fn call(at: At, scope: &Scope) -> Result<Typed, Fault> {
    let Some(calls) = &scope.constants.followed else {
        return Err(Fault::NotConstant);
    };
    let (function, inputs) = Function::called(at, scope).ok_or(Fault::NotConstant)?;
    Calls::spend(&calls.steps, 1, STEPS)?;
    let body = function.body;
    let result = (function.type_of(body.root(Slot::Result), scope)).ok_or(Fault::NotConstant)?;
    let root = At {
        owner: function.owner,
        body,
        used: body.root(Slot::Body).ok_or(Fault::NotConstant)?,
    };

    let mut locals: Vec<Local> = Vec::new();
    let mut left_out = Vec::new();
    for (parameter, given) in (body.declaration.parameters.iter()).zip(function.given(inputs)?) {
        if parameter.policy != Policy::Parameter
            || !matches!(parameter.passing, Passing::Ordinary | Passing::Const)
        {
            return Err(Fault::NotConstant);
        }
        let name = parameter.parameter_name().ok_or(Fault::NotConstant)?;
        let ty = (function.type_of(parameter.annotation, scope)).ok_or(Fault::NotConstant)?;
        let declared = Location::new(function.file, name.span);
        match given {
            Some(used) => {
                let read = held(at.to(used), Some(&ty), scope)?;
                if read.failed || matches!(read.value, ConstantValue::Unevaluated) {
                    return Ok(passed_on(&read, &result));
                }
                locals.push((declared, ty, constant(read.value)));
            }
            None => {
                let default = default_of(body, parameter).ok_or(Fault::NotConstant)?;
                left_out.push((declared, ty, default));
            }
        }
    }

    // What is read of the function itself, its defaults among it, is read
    // inside the call, and is counted before it is.
    let nodes = left_out
        .iter()
        .map(|(_, _, default)| default.at)
        .chain([root.used.at])
        .map(|written| body.origin(written).written_node_count as usize)
        .sum();
    let outer = calls.nodes.get();
    Calls::spend(&calls.nodes, nodes, NODES)?;
    let read = evaluated(root, function.file, (locals, left_out), &result, scope);
    calls.nodes.set(outer);
    read
}

/// What a call gives where an argument of it, `read`, fails or has no value.
fn passed_on(read: &Typed, result: &Type) -> Typed {
    Typed {
        failed: read.failed,
        ..Typed::unevaluated(Some(result.clone()))
    }
}

/// Evaluates the body at `root` of a function that gives `result`, with the
/// parameters the call gives and the defaults of those it leaves out.
fn evaluated(
    root: At,
    file: FileId,
    (mut locals, left_out): (Vec<Local>, Vec<(Location, Type, Use)>),
    result: &Type,
    scope: &Scope,
) -> Result<Typed, Fault> {
    let inside = Scope {
        file,
        parameter: &|_| None,
        arguments: &[],
        type_packs: &[],
        ..*scope
    };
    // UNIT-8: a default is read where the function is declared.
    for (declared, ty, default) in left_out {
        let read = defaulted(root.to(default), &ty, &inside)?;
        if read.failed || matches!(read.value, ConstantValue::Unevaluated) {
            return Ok(passed_on(&read, result));
        }
        locals.push((declared, ty, constant(read.value)));
    }
    let arguments: Vec<(Location, &Argument)> =
        locals.iter().map(|(at, _, value)| (*at, value)).collect();
    let parameter = |at: Location| {
        locals
            .iter()
            .find(|(declared, ..)| *declared == at)
            .map(|(_, ty, _)| ty.clone())
    };
    let scope = Scope {
        parameter: &parameter,
        arguments: &arguments,
        ..inside
    };
    match region(root, Some(result), Some(result), &scope)? {
        End::Return(read) | End::Tail(Some(read)) => fitted(read, Some(result), &scope),
        End::Tail(None) => Err(Fault::NotConstant),
        End::Fails => Ok(failure(Some(result))),
    }
}

/// The default `at` of a parameter of the type `ty`.
fn defaulted(at: At, ty: &Type, scope: &Scope) -> Result<Typed, Fault> {
    let Some(calls) = &scope.constants.followed else {
        return Err(Fault::NotConstant);
    };
    let key = (at.owner, at.used);
    if calls.defaults.borrow().contains(&key) {
        return Err(Fault::Reported);
    }
    calls.defaults.borrow_mut().push(key);
    let read = held(at, Some(ty), scope);
    calls.defaults.borrow_mut().pop();
    read
}

/// What an `if` read for its value, whose `arms` are at `at`, comes to where
/// `scope` follows calls: the one its guards select (CTRL-10).
pub(super) fn conditional(
    at: At,
    arms: &[Arm],
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    if scope.constants.followed.is_none() {
        return Err(Fault::NotConstant);
    }
    let end = decided(at, arms, (expected, None), scope, &mut |arm| match arm {
        Some(body) => region(at.to(body), expected, None, scope),
        None => Err(Fault::NotConstant),
    })?;
    match end {
        End::Tail(Some(read)) => Ok(read),
        End::Fails => Ok(failure(expected)),
        End::Tail(None) | End::Return(_) => Err(Fault::NotConstant),
    }
}

/// Follows an `if` whose `arms` are at `at`: `follow` is given the arm its
/// guards select, or `None` where they select none. Where a guard waits for
/// a generic value parameter it is asked for each way that may go, and what
/// they come to is held as a choice between them.
fn decided(
    at: At,
    arms: &[Arm],
    types: (Option<&Type>, Option<&Type>),
    scope: &Scope,
    follow: &mut dyn FnMut(Option<Use>) -> Result<End, Fault>,
) -> Result<End, Fault> {
    let boolean = Type::Scalar(Scalar::Bool);
    let mut arms = arms.iter();
    while let Some(arm) = arms.next() {
        let guard = match &arm.test {
            Match::Boolean(guard) => held(at.to(*guard), Some(&boolean), scope)?,
            Match::Default => return follow(Some(arm.body)),
            _ => return Err(Fault::NotConstant),
        };
        if guard.failed {
            return Ok(End::Fails);
        }
        match guard.value {
            ConstantValue::Bool(true) => return follow(Some(arm.body)),
            ConstantValue::Bool(false) => {}
            guard if symbolic(&guard) && worked_out(&guard) => {
                if let Some(calls) = &scope.constants.followed {
                    Calls::spend(&calls.steps, 1, STEPS)?;
                }
                let then = follow(Some(arm.body))?;
                let otherwise = decided(at, arms.as_slice(), types, scope, follow)?;
                return joined(guard, (then, otherwise), types, scope);
            }
            _ => return Err(Fault::NotConstant),
        }
    }
    follow(None)
}

/// The two ways an `if` whose `guard` waits for an instance may end, as one.
/// `expected` is the type of the region's own value, and `result` what the
/// function gives, both known where a value the region ends with is the
/// function's.
fn joined(
    guard: ConstantValue,
    ends: (End, End),
    (expected, result): (Option<&Type>, Option<&Type>),
    scope: &Scope,
) -> Result<End, Fault> {
    let returned = expected.is_some() && result.is_some()
        || !matches!(ends, (End::Tail(_), _) | (_, End::Tail(_)));
    if matches!(ends, (End::Fails, End::Fails)) {
        // The guard may fail too, and nothing else it says is read.
        return Ok(End::Fails);
    }
    if !returned && matches!(ends, (End::Return(_), _) | (_, End::Return(_))) {
        return Err(Fault::NotConstant);
    }
    if expected.is_none() && result.is_some() && !returned {
        // A statement's own value is dropped.
        return Ok(End::Tail(None));
    }
    let ty = if returned { result } else { expected };
    let read = |end: End| match end {
        End::Return(read) | End::Tail(Some(read)) => fitted(read, ty, scope).map(Some),
        End::Tail(None) => Err(Fault::NotConstant),
        End::Fails => Ok(None),
    };
    let (then, otherwise) = (read(ends.0)?, read(ends.1)?);
    let own = |read: &Option<Typed>| read.as_ref().and_then(|read| read.ty.clone());
    let (left, right) = (own(&then), own(&otherwise));
    let ty = match (left, right) {
        (Some(left), Some(right)) if left == right => left,
        (Some(ty), None) if otherwise.is_none() => ty,
        (None, Some(ty)) if then.is_none() => ty,
        _ => return Err(Fault::NotConstant),
    };
    let kept = |read: Option<Typed>| match read {
        Some(read) if !read.failed => match read.value {
            ConstantValue::Unevaluated => Err(Fault::NotConstant),
            value => copies(&value, scope).map(|()| value),
        },
        // What fails where it is evaluated, as an entry of an empty list
        // does, and only there (`parts::read_out`).
        _ => Ok(ConstantValue::Entry(
            Box::new(ConstantValue::List(Vec::new())),
            Box::new(ConstantValue::Int(0)),
        )),
    };
    let choice = ConstantValue::Choice(Box::new([guard, kept(then)?, kept(otherwise)?]));
    let read = Typed::of(choice, Some(ty));
    Ok(if returned {
        End::Return(read)
    } else {
        End::Tail(Some(read))
    })
}

/// Follows the region at `at`, whose own value has the type `expected`.
/// `result` is the type the enclosing function gives, and `None` where a
/// `return` leaves no function that is followed.
fn region(
    at: At,
    expected: Option<&Type>,
    result: Option<&Type>,
    scope: &Scope,
) -> Result<End, Fault> {
    let at = at.own();
    match at.term() {
        Term::Region { steps, tail } => statements(at, steps, *tail, (expected, result), scope),
        _ => last(at, expected, result, scope),
    }
}

/// Follows `steps` of the region `at` in order, and then its `tail`.
fn statements(
    at: At,
    steps: &[Use],
    tail: Option<Use>,
    (expected, result): (Option<&Type>, Option<&Type>),
    scope: &Scope,
) -> Result<End, Fault> {
    if let [step, rest @ ..] = steps {
        let step = at.to(*step).own();
        match step.term() {
            Term::Bind { binder } if binder.policy == Policy::Let => {
                let name = binder.parameter_name().ok_or(Fault::NotConstant)?;
                let initial = default_of(at.body, binder).ok_or(Fault::NotConstant)?;
                let written = match binder.annotation {
                    Some(written) => Some(
                        written_type(
                            (at.owner, at.body, written),
                            scope.program,
                            scope.file,
                            scope.constants,
                        )
                        .ok_or(Fault::NotConstant)?,
                    ),
                    None => None,
                };
                let read = held(at.to(initial), written.as_ref(), scope)?;
                if read.failed {
                    return Ok(End::Fails);
                }
                if matches!(read.value, ConstantValue::Unevaluated) {
                    return Err(Fault::NotConstant);
                }
                let declared = Location::new(scope.file, name.span);
                let ty = read.ty;
                let local = constant(read.value);
                let mut arguments = scope.arguments.to_vec();
                arguments.push((declared, &local));
                let parameter = |at: Location| {
                    if at == declared {
                        ty.clone()
                    } else {
                        (scope.parameter)(at)
                    }
                };
                let inner = Scope {
                    parameter: &parameter,
                    arguments: &arguments,
                    ..*scope
                };
                return statements(at, rest, tail, (expected, result), &inner);
            }
            Term::Leave { .. } => return last(step, None, result, scope),
            Term::Select {
                subject: None,
                arms,
            } => {
                return decided(step, arms, (expected, result), scope, &mut |arm| {
                    if let Some(body) = arm {
                        match region(at.to(body), None, result, scope)? {
                            End::Tail(_) => {}
                            end => return Ok(end),
                        }
                    }
                    statements(at, rest, tail, (expected, result), scope)
                });
            }
            _ => return Err(Fault::NotConstant),
        }
    }
    match tail {
        // A block's last expression is written as a statement: read the
        // expression itself.
        Some(tail) => {
            let expression = Use {
                at: at.body.term_site(tail.term),
                ..tail
            };
            last(at.to(expression), expected, result, scope)
        }
        None => Ok(End::Tail(None)),
    }
}

/// Follows the last part of a region: a `return`, an `if` that may hold one,
/// or the region's value.
fn last(
    at: At,
    expected: Option<&Type>,
    result: Option<&Type>,
    scope: &Scope,
) -> Result<End, Fault> {
    match at.own().term() {
        Term::Leave {
            target: ReturnScope::Owner,
            value: Some(given),
        } if result.is_some() => Ok(End::Return(value(at.to(*given), result, scope)?)),
        Term::Leave { .. } => Err(Fault::NotConstant),
        Term::Select {
            subject: None,
            arms,
        } if result.is_some() => {
            decided(at, arms, (expected, result), scope, &mut |arm| match arm {
                Some(body) => region(at.to(body), expected, result, scope),
                None => Ok(End::Tail(None)),
            })
        }
        _ => Ok(End::Tail(Some(value(at, expected, scope)?))),
    }
}

/// The expression `at` as a value of `expected`, its place's type.
fn held(at: At, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    let read = value(at, expected, scope).map_err(unfit)?;
    fitted(read, expected, scope)
}

/// `read` as a value of `expected`, which it keeps as its type (EXPR-5).
fn fitted(read: Typed, expected: Option<&Type>, scope: &Scope) -> Result<Typed, Fault> {
    if read.failed {
        return Ok(failure(expected));
    }
    let Some(expected) = expected else {
        return Ok(read);
    };
    let value = fit(read, Some(expected), scope.program).map_err(unfit)?;
    Ok(Typed::of(value, Some(expected.clone())))
}

/// A value of another type than its place's makes this no constant that is
/// followed. What the program reports itself stays that.
fn unfit(fault: Fault) -> Fault {
    match fault {
        Fault::Reported | Fault::Failed => fault,
        _ => Fault::NotConstant,
    }
}

/// `value` as the generic argument a scope gives a name.
fn constant(value: ConstantValue) -> Argument {
    Argument::Constant(Constant {
        text: String::new(),
        value,
    })
}
