//! Which implementations a call of an operator may select, by what is
//! written (part of the constant reader, layer 5).
//!
//! A constant is read before the typing pass selects a candidate (GEN-5),
//! and [`left_out`] still has to follow a call of an operator into what it
//! may run. This leaves out each candidate that the call cannot select: one
//! whose parameter is of another type than its argument, or whose result is
//! of another type than its constant, and one that is less specific than a
//! candidate of exactly those types. A type that is not plain from the
//! source leaves nothing out.
//!
//! [`left_out`]: super::left_out

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};

use crate::body::operators::BinaryOperator;
use crate::body::terms::{
    CoreName, Head, Literal, NameKey, Operand, Policy, Primitive, Role, TypeConstructor,
};
use crate::body::walk;
use crate::body::{OwnerBody, OwnerId, Slot, Term, Use};
use crate::constant_terms::{constant_expression, constant_type, temporal};
use crate::program::{Binding, DeclarationKind, LocalKind, Program, Role as FunctionRole};
use crate::types::Scalar;

/// The module and the position in it of a declaration.
type Id = (usize, usize);

/// The value candidates of each operator of the program, listed once.
#[derive(Default)]
pub(super) struct Candidates(OnceCell<HashMap<Id, Vec<Id>>>);

/// What the source says of a type: enough to tell two types apart.
#[derive(Clone, Copy, PartialEq)]
enum Shape {
    /// An integer literal, an `f64` where one is expected (EXPR-5).
    Integer,
    Scalar(Scalar),
    /// A struct, an enum or a native type.
    Declared(Id),
    /// A list, a set, a dictionary or a tuple, of any elements.
    Collection(TypeConstructor),
}

/// A written type: its shape, and whether that is all it says. `Box<i64>`
/// and `i64?` say more than their shape.
#[derive(Clone, Copy)]
struct Written {
    shape: Shape,
    whole: bool,
}

/// One argument of a call and the parameter that takes it.
enum Place<'b> {
    Position(usize),
    Name(&'b str),
}

/// The value candidates that the call `used` of the operator `operator` may
/// select. `used` is in the body of `owner`.
pub(super) fn selectable(
    program: &Program,
    (owner, used): (OwnerId, Use),
    operator: Id,
    candidates: &Candidates,
) -> Vec<Id> {
    let Some(all) = candidates.of(program).get(&operator) else {
        return Vec::new();
    };
    let body = program.body_tree.owner(owner);
    let given = arguments(program, (owner, body), used);
    // GEN-8: the type of the constant is the output its call is asked for.
    let expected = constant_expression(body)
        .filter(|root| walk::ungrouped(body, *root).term == used.term)
        .and_then(|_| written_type(program, (owner, body), constant_type(body)?));
    let generic = |used: Use| {
        matches!(body.term(used.term), Term::Apply { inputs, .. }
            if inputs.iter().any(|input| input.role == Role::Generic))
    };
    let explicit = generic(used)
        || matches!(body.term(used.term), Term::Apply { head: Head::Callable(callee), .. }
            if generic(*callee));
    let file = body.key.file;
    // Each candidate that fits, its result, and whether it is of exactly
    // the types given.
    let mut fitting: Vec<(Id, Option<Shape>, bool)> = Vec::new();
    for &id in all {
        let declared = &program.modules[id.0].declarations[id.1];
        let Some(of) = declared.owner else {
            continue;
        };
        let candidate = program.body_tree.owner(of);
        // TST-1, UNIT-14: another module does not see a test's candidate,
        // nor an application's.
        if (declared.test_only || program.modules[id.0].application) && candidate.key.file != file {
            continue;
        }
        let result = candidate
            .root(Slot::Result)
            .and_then(|result| written_type(program, (of, candidate), result));
        if let (Some(result), Some(expected)) = (result, expected)
            && !admits(program, expected.shape, result.shape)
        {
            continue;
        }
        let mut exact = !given.is_empty()
            && candidate.declaration.generics.is_empty()
            && candidate.root(Slot::Requires).is_none();
        let fits = given.iter().all(|(place, shape)| {
            let parameters = &candidate.declaration.parameters;
            let parameter = match place {
                Place::Position(index) => parameters.get(*index),
                Place::Name(name) => parameters.iter().find(|parameter| {
                    (parameter.name.as_ref()).is_some_and(|own| *own.text == **name)
                }),
            };
            let taken = parameter
                .filter(|parameter| parameter.policy != Policy::Pack)
                .and_then(|parameter| {
                    written_type(program, (of, candidate), parameter.annotation?)
                });
            exact &= matches!((taken, shape), (Some(taken), Some(shape))
                if taken.whole && taken.shape == settled(*shape));
            match (taken, shape) {
                (Some(taken), Some(shape)) => admits(program, taken.shape, *shape),
                _ => true,
            }
        });
        if fits {
            fitting.push((id, result.map(|result| result.shape), exact));
        }
    }
    // GEN-5: a candidate of exactly the types given is more specific than
    // any other of its result. Written generic arguments may ask for another.
    let best: Vec<Shape> = fitting
        .iter()
        .filter(|(_, _, exact)| *exact && !explicit)
        .filter_map(|(_, result, _)| *result)
        .collect();
    fitting.retain(|(_, result, exact)| {
        *exact || !result.is_some_and(|result| best.contains(&result))
    });
    fitting.into_iter().map(|(id, ..)| id).collect()
}

/// The operators of core that the symbol `name` may call (GEN-4). `a != b`
/// is also the negation of `a == b`.
pub(super) fn of_symbol(program: &Program, name: CoreName) -> Vec<Id> {
    let Some(core) = program.core() else {
        return Vec::new();
    };
    let module = &program.modules[core];
    let equality = (name == CoreName::Binary(BinaryOperator::NotEqual))
        .then_some(CoreName::Binary(BinaryOperator::Equal));
    [Some(name), equality]
        .into_iter()
        .flatten()
        .filter_map(|name| module.scope.get(name.identity()))
        .flatten()
        .filter(|&&declaration| module.declarations[declaration].kind == DeclarationKind::Operator)
        .map(|&declaration| (core, declaration))
        .collect()
}

impl Candidates {
    fn of(&self, program: &Program) -> &HashMap<Id, Vec<Id>> {
        self.0.get_or_init(|| {
            let mut found: HashMap<Id, Vec<Id>> = HashMap::new();
            for (module, unit) in program.modules.iter().enumerate() {
                for (declaration, declared) in unit.declarations.iter().enumerate() {
                    // GEN-5: a value call selects among the value candidates.
                    if let Some((FunctionRole::Value, Some(of))) = declared.kind.candidate() {
                        let key = (of.module, of.declaration);
                        found.entry(key).or_default().push((module, declaration));
                    }
                }
            }
            found
        })
    }
}

/// The shape of each argument of the call `used`, with its place.
fn arguments<'b>(
    program: &Program,
    (owner, body): (OwnerId, &'b OwnerBody),
    used: Use,
) -> Vec<(Place<'b>, Option<Shape>)> {
    let Term::Apply { inputs, .. } = body.term(used.term) else {
        return Vec::new();
    };
    let mut given = Vec::new();
    let mut next = 0;
    for input in inputs {
        let place = match &input.role {
            Role::Positional => {
                next += 1;
                Place::Position(next - 1)
            }
            Role::Labelled(label) => Place::Name(&label.text),
            Role::Operand(Operand::Left | Operand::Sole | Operand::Base) => Place::Position(0),
            Role::Operand(Operand::Right | Operand::Key) => Place::Position(1),
            // FN-19: how many arguments a spread gives is not written.
            Role::Spread => break,
            _ => continue,
        };
        given.push((place, value_shape(program, (owner, body), input.value)));
    }
    given
}

/// The type of the expression `used`, where it is plain from the source.
fn value_shape(
    program: &Program,
    (owner, body): (OwnerId, &OwnerBody),
    used: Use,
) -> Option<Shape> {
    let used = walk::ungrouped(body, used);
    let shape_of = |annotation| Some(written_type(program, (owner, body), annotation)?.shape);
    match body.term(used.term) {
        Term::Atom(literal) => Some(match literal {
            Literal::Integer(_) => Shape::Integer,
            Literal::Float(_) => Shape::Scalar(Scalar::F64),
            Literal::String(_) => Shape::Scalar(Scalar::Str),
            Literal::Bool(_) => Shape::Scalar(Scalar::Bool),
            Literal::Duration(_) => Shape::Scalar(Scalar::Duration),
            Literal::Tenor(_) => Shape::Scalar(Scalar::Tenor),
            Literal::Temporal(text) => Shape::Scalar(temporal(text)?.1),
            _ => return None,
        }),
        Term::Ref(_) => match program.binding_of(owner, used)? {
            Binding::Local {
                at,
                kind: LocalKind::Parameter,
            } => {
                let declaration = &body.declaration;
                let parameter = (declaration.parameters.iter())
                    .chain(&declaration.configuration)
                    .filter(|parameter| parameter.policy != Policy::Pack)
                    .find(|own| (own.name.as_ref()).is_some_and(|name| name.span == at.span))?;
                shape_of(parameter.annotation?)
            }
            Binding::Local { .. } => None,
            Binding::Declarations { .. } => {
                let id = declared(program, (owner, used), |kind| {
                    kind == DeclarationKind::Constant
                })?;
                let of = program.modules[id.0].declarations[id.1].owner?;
                let constant = program.body_tree.owner(of);
                Some(written_type(program, (of, constant), constant_type(constant)?)?.shape)
            }
        },
        Term::Apply {
            head: Head::Callable(callee),
            ..
        } => {
            if let Some(built) = declared(program, (owner, *callee), |kind| {
                kind == DeclarationKind::Struct
            }) {
                return Some(Shape::Declared(built));
            }
            let called = declared(program, (owner, *callee), |kind| {
                kind == DeclarationKind::Function(FunctionRole::Value)
            })?;
            let of = program.modules[called.0].declarations[called.1].owner?;
            let function = program.body_tree.owner(of);
            let result = function.root(Slot::Result)?;
            Some(written_type(program, (of, function), result)?.shape)
        }
        _ => None,
    }
}

/// What the written type `used` says; `None` for a generic parameter, for
/// `any`, and for a type that is not told apart here.
fn written_type(
    program: &Program,
    (owner, body): (OwnerId, &OwnerBody),
    used: Use,
) -> Option<Written> {
    let used = walk::own(body, used);
    let whole = |shape| Some(Written { shape, whole: true });
    match body.term(used.term) {
        Term::Ref(NameKey::Builtin(word)) => {
            let scalar = Scalar::from_word(word).filter(|scalar| *scalar != Scalar::Any)?;
            return whole(Shape::Scalar(scalar));
        }
        Term::Apply {
            head: Head::Primitive(Primitive::Type(constructor)),
            inputs,
        } => {
            return match constructor {
                TypeConstructor::Nullable => {
                    let inner = written_type(program, (owner, body), inputs.first()?.value)?;
                    Some(Written {
                        whole: false,
                        ..inner
                    })
                }
                TypeConstructor::List
                | TypeConstructor::Set
                | TypeConstructor::Dict
                | TypeConstructor::Tuple => Some(Written {
                    shape: Shape::Collection(*constructor),
                    whole: false,
                }),
                _ => None,
            };
        }
        _ => {}
    }
    let id = declared(program, (owner, used), |kind| {
        matches!(
            kind,
            DeclarationKind::Struct | DeclarationKind::Enum | DeclarationKind::NativeType
        )
    })?;
    Some(Written {
        shape: Shape::Declared(id),
        whole: matches!(body.term(used.term), Term::Ref(_)),
    })
}

/// The declaration of a kind that `is` accepts that `used` names.
fn declared(
    program: &Program,
    (owner, used): (OwnerId, Use),
    is: impl Fn(DeclarationKind) -> bool,
) -> Option<Id> {
    let Binding::Declarations {
        module,
        declarations,
    } = program.binding_of(owner, used)?
    else {
        return None;
    };
    declarations
        .iter()
        .map(|&declaration| (*module, declaration))
        .find(|id| is(program.modules[id.0].declarations[id.1].kind))
}

/// The type a value of `shape` has with no other expected.
fn settled(shape: Shape) -> Shape {
    match shape {
        Shape::Integer => Shape::Scalar(Scalar::I64),
        other => other,
    }
}

/// Whether a place of type `place` may take a value of type `value`.
fn admits(program: &Program, place: Shape, value: Shape) -> bool {
    match (place, value) {
        (Shape::Scalar(place), Shape::Integer) => matches!(place, Scalar::I64 | Scalar::F64),
        (Shape::Declared(place), Shape::Declared(value)) => descends(program, value, place),
        _ => place == value,
    }
}

/// TYPE-6: whether the struct `id` is `parent` or has it above it.
fn descends(program: &Program, id: Id, parent: Id) -> bool {
    let mut seen = HashSet::from([id]);
    let mut pending = vec![id];
    while let Some(id) = pending.pop() {
        if id == parent {
            return true;
        }
        let Some(owner) = program.modules[id.0].declarations[id.1].owner else {
            continue;
        };
        let body = program.body_tree.owner(owner);
        for (slot, base) in &body.roots {
            if matches!(slot, Slot::Base(_)) {
                let above = walk::references(body, *base).find_map(|used| {
                    declared(program, (owner, used), |kind| {
                        kind == DeclarationKind::Struct
                    })
                });
                pending.extend(above.filter(|above| seen.insert(*above)));
            }
        }
    }
    false
}
