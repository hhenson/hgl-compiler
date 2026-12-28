//! What a call of a value function, or an `if`, comes to in a constant
//! expression (part of the constant reader, layer 5).
//!
//! UNIT-13 lets a constant be computed by a value function, and the owner's
//! ruling on hgl-compiler#2233 (answer O1) lets the same expression stand
//! where a call's generic value argument needs a constant, `sized<f64,
//! double(K)>(1.0)`, "so long as it can be computed using a const function".
//! [`computed`] is asked for such an argument alone: a size, a `switch` label
//! and a struct's application are read as before.
//!
//! It follows a function that is not generic and has neither configuration,
//! `requires` nor `expect`, through its `let`s, its `if`s and its `return`s.
//! What it does not follow, a loop or a native function among them, is a
//! constant whose value this compiler does not work out.

use std::cell::Cell;

use hgl_diagnostics::Location;

use super::{
    At, Constants, Fault, Scope, Typed, body_of, bound, fails_to_evaluate, fit, names_constant_of,
    value, written_type,
};
use crate::body::terms::{Arm, Head, Match, Passing, Policy, ReturnScope, Role};
use crate::body::{OwnerId, Slot, Term, Use, walk};
use crate::constant_terms::default_of;
use crate::program::{Binding, DeclarationKind, LocalKind, Role as FunctionRole};
use crate::types::{Argument, Constant, ConstantValue, Scalar, Type};

/// How many calls one argument is followed through.
const CALLS: usize = 4096;

/// How many written nodes the functions being followed inside one another
/// have together. The reader calls itself for what is nested, and the
/// analyser's stack allows a tree of this depth beside the argument's own.
const NODES: usize = 400;

/// What the calls followed for one argument have used.
#[derive(Default)]
pub(super) struct Calls {
    made: Cell<usize>,
    nodes: Cell<usize>,
}

/// What the generic value argument `used` of a call comes to, as
/// [`super::typed`] reads it, with the value functions it calls evaluated.
/// [`Fault::NotConstant`] where it reads what is known only when the program
/// runs.
pub(crate) fn computed(
    used: (OwnerId, Use),
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    // What the calls of a constant come to is not what an ordinary reading
    // holds it as, so this reading keeps its own.
    let constants = Constants {
        defer_type_queries: scope.constants.defer_type_queries,
        calls: Some(Calls::default()),
        ..Constants::default()
    };
    let calling = Scope {
        constants: &constants,
        ..*scope
    };
    let at = super::at(scope.program, used)?;
    match super::typed(used, expected, &calling) {
        Err(Fault::NotConstant) if !names(at, |at| runtime_name(at, scope)) => {
            Ok(Typed::unevaluated(expected.cloned()))
        }
        // A constant that fails only by what its calls come to is reported
        // nowhere else. ERR-9: one that is says nothing more here.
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

/// Whether `test` holds of a name written in the expression `at`.
fn names(at: At, test: impl Fn(At) -> bool) -> bool {
    walk::references(at.body, at.used).any(|used| test(at.to(used)))
}

/// Whether `at` names a parameter or a local, whose value is known only when
/// the program runs.
fn runtime_name(at: At, scope: &Scope) -> bool {
    matches!(
        bound(at, scope),
        Some((_, Binding::Local { kind, .. })) if *kind != LocalKind::GenericParameter
    )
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
}

/// What the call `at` of a value function comes to, where `scope` follows
/// calls. [`Fault::NotConstant`] for any other.
pub(super) fn call(at: At, scope: &Scope) -> Result<Typed, Fault> {
    let program = scope.program;
    let (
        Some(calls),
        Term::Apply {
            head: Head::Callable(callee),
            inputs,
        },
    ) = (&scope.constants.calls, at.term())
    else {
        return Err(Fault::NotConstant);
    };
    let Some((
        _,
        Binding::Declarations {
            module,
            declarations,
        },
    )) = bound(at.to(*callee).own(), scope)
    else {
        return Err(Fault::NotConstant);
    };
    let unit = &program.modules[*module];
    let [declaration] = declarations.as_slice() else {
        return Err(Fault::NotConstant);
    };
    let declared = &unit.declarations[*declaration];
    if declared.kind != DeclarationKind::Function(FunctionRole::Value) {
        return Err(Fault::NotConstant);
    }
    let owner = declared.owner.ok_or(Fault::NotConstant)?;
    let body = body_of(program, owner).ok_or(Fault::NotConstant)?;
    let file = unit.files[declared.file].file;
    let header = &body.declaration;
    let conditional = |(slot, _): &(Slot, Use)| matches!(slot, Slot::Requires | Slot::Expect(_));
    if !header.generics.is_empty()
        || !header.configuration.is_empty()
        || body.roots.iter().any(conditional)
    {
        return Err(Fault::NotConstant);
    }
    let type_of = |written: Option<Use>| {
        written_type((owner, body, written?), program, file, scope.constants)
    };
    let result = type_of(body.root(Slot::Result)).ok_or(Fault::NotConstant)?;
    let root = At {
        owner,
        body,
        used: body.root(Slot::Body).ok_or(Fault::NotConstant)?,
    };

    // EXPR-2: by position, or by the parameter's name.
    let mut given: Vec<Option<Use>> = vec![None; header.parameters.len()];
    let mut positional = 0;
    for input in inputs {
        let slot = match &input.role {
            Role::Positional => {
                positional += 1;
                positional - 1
            }
            Role::Labelled(label) => header
                .parameters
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
    let inside = Scope {
        file,
        parameter: &|_| None,
        arguments: &[],
        type_packs: &[],
        ..*scope
    };
    let mut locals = Vec::with_capacity(given.len());
    for (parameter, given) in header.parameters.iter().zip(given) {
        if parameter.policy != Policy::Parameter
            || !matches!(parameter.passing, Passing::Ordinary | Passing::Const)
        {
            return Err(Fault::NotConstant);
        }
        let name = parameter.parameter_name().ok_or(Fault::NotConstant)?;
        let ty = type_of(parameter.annotation).ok_or(Fault::NotConstant)?;
        let read = match given {
            Some(used) => held(at.to(used), Some(&ty), scope)?,
            // UNIT-8: a default is read where the function is declared.
            None => {
                let default = default_of(body, parameter).ok_or(Fault::NotConstant)?;
                held(root.to(default), Some(&ty), &inside)?
            }
        };
        if read.failed || matches!(read.value, ConstantValue::Unevaluated) {
            return Ok(Typed {
                failed: read.failed,
                ..Typed::unevaluated(Some(result))
            });
        }
        locals.push((Location::new(file, name.span), ty, constant(read.value)));
    }

    let nodes = body.origin(root.used.at).written_node_count as usize;
    let outer = calls.nodes.get();
    if calls.made.get() >= CALLS || outer.saturating_add(nodes) > NODES {
        return Err(Fault::NotConstant);
    }
    calls.made.set(calls.made.get() + 1);
    calls.nodes.set(outer + nodes);
    let arguments: Vec<(Location, &Argument)> =
        locals.iter().map(|(at, _, value)| (*at, value)).collect();
    let parameter = |at: Location| {
        locals
            .iter()
            .find(|(declared, ..)| *declared == at)
            .map(|(_, ty, _)| ty.clone())
    };
    let end = region(
        root,
        Some(&result),
        Some(&result),
        &Scope {
            parameter: &parameter,
            arguments: &arguments,
            ..inside
        },
    );
    calls.nodes.set(outer);
    match end? {
        End::Return(read) | End::Tail(Some(read)) => fitted(read, Some(&result), scope),
        End::Tail(None) => Err(Fault::NotConstant),
    }
}

/// What an `if` read for its value, whose `arms` are at `at`, comes to where
/// `scope` follows calls: the one its guards select (CTRL-10).
pub(super) fn conditional(
    at: At,
    arms: &[Arm],
    expected: Option<&Type>,
    scope: &Scope,
) -> Result<Typed, Fault> {
    if scope.constants.calls.is_none() {
        return Err(Fault::NotConstant);
    }
    match selected(at, arms, scope)? {
        Selected::Arm(body) => match region(at.to(body), expected, None, scope)? {
            End::Tail(Some(read)) => Ok(read),
            End::Tail(None) | End::Return(_) => Err(Fault::NotConstant),
        },
        Selected::Fails => Ok(failure(expected)),
        Selected::None => Err(Fault::NotConstant),
    }
}

/// Which arm of an `if` is taken.
enum Selected {
    Arm(Use),
    /// A guard fails as it is evaluated.
    Fails,
    None,
}

fn selected(at: At, arms: &[Arm], scope: &Scope) -> Result<Selected, Fault> {
    let boolean = Type::Scalar(Scalar::Bool);
    for arm in arms {
        match &arm.test {
            Match::Boolean(guard) => {
                let guard = held(at.to(*guard), Some(&boolean), scope)?;
                match guard.value {
                    _ if guard.failed => return Ok(Selected::Fails),
                    ConstantValue::Bool(true) => return Ok(Selected::Arm(arm.body)),
                    ConstantValue::Bool(false) => {}
                    _ => return Err(Fault::NotConstant),
                }
            }
            Match::Default => return Ok(Selected::Arm(arm.body)),
            _ => return Err(Fault::NotConstant),
        }
    }
    Ok(Selected::None)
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
    let mut steps = steps.iter();
    while let Some(step) = steps.next() {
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
                    return Ok(End::Return(failure(result)));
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
                return statements(at, steps.as_slice(), tail, (expected, result), &inner);
            }
            Term::Leave { .. } => return last(step, None, result, scope),
            Term::Select {
                subject: None,
                arms,
            } => match selected(step, arms, scope)? {
                Selected::Arm(body) => {
                    if let End::Return(read) = region(at.to(body), None, result, scope)? {
                        return Ok(End::Return(read));
                    }
                }
                Selected::Fails => return Ok(End::Return(failure(result))),
                Selected::None => {}
            },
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
        } if result.is_some() => match selected(at, arms, scope)? {
            Selected::Arm(body) => region(at.to(body), expected, result, scope),
            Selected::Fails => Ok(End::Return(failure(result))),
            Selected::None => Ok(End::Tail(None)),
        },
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
