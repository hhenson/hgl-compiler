//! Which implementations a call of an operator may select, by what is
//! written (part of the constant reader, layer 5).
//!
//! A constant is read before the typing pass selects a candidate (GEN-5),
//! and [`left_out`] still has to follow a call of an operator into what it
//! may run. This leaves out each candidate that the call cannot select: one
//! whose parameter is of another type than its argument, or whose result is
//! of another type than its constant, one with an option that the call has to
//! give and does not, and one that is less specific than a candidate of
//! exactly those types. A type that is not plain from the
//! source leaves nothing out.
//!
//! [`left_out`]: super::left_out

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use hgl_source::{FileId, Span};

use super::generic_reads;
use crate::TestCandidateScope;
use crate::body::operators::BinaryOperator;
use crate::body::terms::{
    Binder, CoreName, Head, Literal, Match, NameKey, Operand, Passing, Policy, Predicate,
    Primitive, Role, TypeConstructor,
};
use crate::body::walk;
use crate::body::{OwnerBody, OwnerId, Slot, Term, Use};
use crate::constant_terms::{
    cardinality, constant_expression, constant_type, default_of, temporal,
};
use crate::program::{
    Binding, DeclarationKind, LocalKind, OperatorRef, Program, Role as FunctionRole,
};
use crate::test_candidates::operator_candidates;
use crate::types::{NamedKind, Scalar, Type};

/// The module and the position in it of a declaration.
type Id = (usize, usize);

/// Reads the type written at a use of a body, in a file.
type ReadType<'r> = dyn Fn((OwnerId, &OwnerBody, Use), FileId) -> Option<Type> + 'r;

/// The value candidates of the operators followed so far that a reader of
/// one view sees, each operator's listed once.
#[derive(Default)]
pub(super) struct Candidates {
    view: Option<TestCandidateScope>,
    listed: RefCell<HashMap<Id, Rc<[Id]>>>,
}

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

/// A type: its shape, and whether that is all the source says. `Box<i64>`
/// and `i64?` say more than their shape.
#[derive(Clone, Copy)]
struct Written {
    shape: Shape,
    whole: bool,
}

/// The place of the operator that takes one argument of a call. A candidate
/// has the operator's parameters in the same order, under names of its own
/// (GEN-4), and its configuration by the same names (GEN-6a).
enum Place<'b> {
    Position(usize),
    Option(&'b str),
}

/// A candidate that may take a call.
struct Fitting {
    id: Id,
    result: Option<Shape>,
    /// Its parameters are of exactly the types given.
    exact: bool,
    /// And it takes the call wherever they are given.
    taken: bool,
}

/// The value candidates that the call `used` of the operator `operator` may
/// select. `used` is in the body of `owner`.
pub(super) fn selectable(
    program: &Program,
    (owner, used): (OwnerId, Use),
    operator: Id,
    candidates: &Candidates,
) -> Vec<Id> {
    let body = program.body_tree.owner(owner);
    let given = arguments(program, (owner, body), used, operator);
    let labels = labels(body, used);
    let positions = (given.iter())
        .filter(|(place, _)| matches!(place, Place::Position(_)))
        .count();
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
            if generic(*callee))
        || names_generic(program, operator, body, used);
    let mut fitting: Vec<Fitting> = Vec::new();
    for &id in candidates.of(program, operator).iter() {
        let declared = &program.modules[id.0].declarations[id.1];
        let Some(of) = declared.owner else {
            continue;
        };
        let candidate = program.body_tree.owner(of);
        let result = candidate
            .root(Slot::Result)
            .and_then(|result| written_type(program, (of, candidate), result));
        if let (Some(result), Some(expected)) = (result, expected)
            && !admits(program, expected.shape, result.shape)
        {
            continue;
        }
        // GEN-5k: a `T?` taken whole ranks before a candidate that reads its
        // T, so an argument that may be null is of no exact type here.
        let declaration = &candidate.declaration;
        let supplied = options_supplied(program, operator, (of, candidate), &labels);
        if supplied == Some(false) {
            continue;
        }
        let mut exact = !given.is_empty() && declaration.parameters.len() == positions;
        let fits = given.iter().all(|(place, value)| {
            let parameter = match place {
                Place::Position(index) => declaration.parameters.get(*index),
                Place::Option(name) => {
                    named(&declaration.configuration, name).map(|(_, option)| option)
                }
            };
            let taken = parameter
                .filter(|parameter| parameter.policy != Policy::Pack)
                .and_then(|parameter| {
                    written_type(program, (of, candidate), parameter.annotation?)
                });
            exact &= matches!((taken, value), (Some(taken), Some(value))
                if taken.whole && value.whole && taken.shape == settled(value.shape));
            match (taken, value) {
                (Some(taken), Some(value)) => admits(program, taken.shape, value.shape),
                _ => true,
            }
        });
        if fits {
            // A `requires`, a generic parameter or a default that does not
            // fit may still leave it out.
            let taken = exact
                && supplied == Some(true)
                && candidate.declaration.generics.is_empty()
                && candidate.root(Slot::Requires).is_none();
            fitting.push(Fitting {
                id,
                result: result.map(|result| result.shape),
                exact,
                taken,
            });
        }
    }
    // GEN-5: a candidate of exactly the types given is more specific than one
    // of other types and the same result. Written generic arguments may ask
    // for another.
    let best: Vec<Shape> = fitting
        .iter()
        .filter(|fitting| fitting.taken && !explicit)
        .filter_map(|fitting| fitting.result)
        .collect();
    fitting.retain(|fitting| {
        fitting.exact || !fitting.result.is_some_and(|result| best.contains(&result))
    });
    fitting.into_iter().map(|fitting| fitting.id).collect()
}

/// OPS-12: the type that the operation `used`, of the symbol `name` and with
/// operands of the types `operands`, gives by a candidate that a program
/// declares for just those two types. One of exactly those types and with no
/// `requires` is the one selected (GEN-5). Another that fits may be ruled out
/// by its `requires` or its generic parameters, which only the typing pass
/// checks, so it gives none. Core's own order and equality of two types ask
/// for the `compare_` that a program declares. `read` gives the type that is
/// written at a use.
pub(super) fn declared_result(
    program: &Program,
    (owner, used): (OwnerId, Use),
    name: BinaryOperator,
    operands: (&Type, &Type),
    candidates: &Candidates,
    read: &ReadType,
) -> Option<Type> {
    let core = program.core()?;
    let compares = matches!(
        name,
        BinaryOperator::Equal
            | BinaryOperator::NotEqual
            | BinaryOperator::Less
            | BinaryOperator::LessEqual
            | BinaryOperator::Greater
            | BinaryOperator::GreaterEqual
    );
    comparison_operators(program, name, compares)
        .find_map(|operator| {
            let mut results = selectable(program, (owner, used), operator, candidates)
                .into_iter()
                .filter(|id| id.0 != core)
                .filter_map(|id| result_for(program, id, operands, read));
            // GEN-6: two of the same types tie, and the call selects neither.
            results.next().filter(|_| results.next().is_none())
        })
        .map(|result| match compares {
            true => Type::Scalar(Scalar::Bool),
            false => result,
        })
}

/// GEN-5, OPS-12: whether `a <=> b` of two values of the types `operands` may
/// select a candidate that a program declares, in place of core. `equality`
/// asks it of `==` and `!=`, which an `eq_` or a `ne_` can decide too. One with a
/// parameter of another type that the source tells apart does not take them,
/// nor does one that needs more than the two operands ([`takes_with`]).
/// What its `requires` says is left to the typing pass.
pub(super) fn may_compare(
    program: &Program,
    equality: bool,
    operands: [&Type; 2],
    candidates: &Candidates,
) -> bool {
    may_compare_by(program, equality, operands, candidates, &|_, _| true)
}

/// TYPE-8, OPS-2, GEN-5l: whether `==` or `!=` of two required boxes, `any`,
/// may select a candidate that a program declares, where `operands` are the
/// types of the boxes or of what they hold. An `eq_` or a `ne_` of two `any?`
/// widens both boxes, and core's takes them as they are, so it is not selected.
/// A `compare_` of two `any?` counts: it may give `any` an order, which core's
/// `==` then reads (OPS-12).
pub(super) fn may_compare_required_boxes(
    program: &Program,
    operands: [&Type; 2],
    candidates: &Candidates,
) -> bool {
    let order = compare_operator(program);
    // A part that is an `any?` itself is taken as it is.
    let optional_part = |part: &Type| matches!(part, Type::Nullable(_)) && part.is_any_box();
    let holds_optional = (operands.iter()).any(|ty| ty.any_part(&optional_part, &|_| false));
    may_compare_by(program, true, operands, candidates, &|operator, body| {
        holds_optional || Some(operator) == order || !takes_optional_boxes(body)
    })
}

/// [`may_compare`] with the candidates that `counts` keeps, each given with the
/// operator it implements.
fn may_compare_by(
    program: &Program,
    equality: bool,
    operands: [&Type; 2],
    candidates: &Candidates,
    counts: &dyn Fn(Id, &OwnerBody) -> bool,
) -> bool {
    let name = match equality {
        // `ne_` and `eq_`, and `compare_` beside them.
        true => BinaryOperator::NotEqual,
        false => BinaryOperator::Compare,
    };
    comparison_operators(program, name, equality).any(|operator| {
        candidates
            .of(program, operator)
            .iter()
            .filter(|id| id.0 != operator.0)
            .any(|id| {
                let Some(of) = program.modules[id.0].declarations[id.1].owner else {
                    return true;
                };
                let body = program.body_tree.owner(of);
                let parameters = &body.declaration.parameters;
                let alone = takes_with(program, operator, (of, body), &[]);
                alone
                    && counts(operator, body)
                    && parameters.iter().zip(operands).all(|(parameter, ty)| {
                        let taken = parameter
                            .annotation
                            .and_then(|used| written_type(program, (of, body), used));
                        taken.is_none_or(|taken| may_take(taken.shape, ty))
                    })
            })
    })
}

/// GEN-6f: whether a call that gives the operands of `operator`, and beside them
/// no more than the names `given`, may call `candidate`: each further parameter
/// and each option has a value of its own. A plain `a == b` gives no name, so
/// `eq_(lhs: i64, rhs: i64, forced: bool)` is called only by
/// `a =={forced: true} b` or by its name.
pub(crate) fn takes_with(
    program: &Program,
    operator: Id,
    (of, candidate): (OwnerId, &OwnerBody),
    given: &[&str],
) -> bool {
    let Some(public) = program.modules[operator.0].declarations[operator.1].owner else {
        return true;
    };
    let operands = &program.body_tree.owner(public).declaration.parameters;
    // How many arguments a pack of the operator takes is not asked here.
    let packed = (operands.iter()).any(|operand| operand.policy == Policy::Pack);
    // The operator does not declare a further parameter, so it has no default of
    // the operator's (GEN-6g).
    let supplied = |parameter: &Binder| {
        names(given, parameter)
            || match parameter.policy {
                Policy::Pack => may_be_empty(program, (of, candidate), parameter),
                _ => {
                    default_of(candidate, parameter).is_some()
                        || null_of_its_own(candidate, parameter)
                }
            }
    };
    let declaration = &candidate.declaration;
    let mut further = declaration.parameters.iter().skip(operands.len());
    // GEN-2b: what the call gives, whose types may say what a generic is.
    let inputs: Vec<&Binder> = (declaration.parameters.iter().enumerate())
        .filter(|(slot, input)| packed || *slot < operands.len() || names(given, input))
        .map(|(_, input)| input)
        .chain((declaration.configuration.iter()).filter(|input| names(given, input)))
        .chain((declaration.generics.iter()).filter(|input| names(given, input)))
        .collect();
    (packed || further.all(supplied))
        && options_supplied(program, operator, (of, candidate), given) != Some(false)
        && may_resolve_all(program, (of, candidate), given, &inputs)
}

/// FN-19, GEN-10: whether the parameter pack `pack` of `candidate` may take no
/// entry: neither its own cardinality nor that of a type pack it takes its types
/// from, `...Ts{1:*}`, asks for one.
fn may_be_empty(program: &Program, (of, body): (OwnerId, &OwnerBody), pack: &Binder) -> bool {
    let needs = |written| cardinality(body, written).0 > 0;
    let mut types = (body.declaration.generics.iter())
        .filter(|generic| generic.policy == Policy::GenericPack && needs(generic.cardinality))
        .filter_map(|generic| generic.name.as_ref());
    !needs(pack.cardinality)
        && !types.any(|name| {
            pack.annotation.is_some_and(|used| {
                generic_reads(program, (of, used)).any(|at| at.span == name.span)
            })
        })
}

/// Whether `given` holds the name of `binder`, or recovery lost that name.
fn names(given: &[&str], binder: &Binder) -> bool {
    (binder.name.as_ref()).is_none_or(|name| given.contains(&&*name.text))
}

/// GEN-2b: whether each generic value parameter of a candidate may have a value in
/// a call that gives the names `given` and the `inputs`: by its name, from a default
/// or from a type ([`says`]), or by a plain conjunct of the `requires` that
/// equates it with a generic parameter that has one (GEN-3c).
///
/// So `requires forced == true` gives an omitted `forced` no value (GEN-6f.3), and
/// `requires a == b` none to two that are both omitted. Where `b` has a default, it
/// does give `a` one, as `a` has none of its own (GEN-3c.1, GEN-8d).
fn may_resolve_all(
    program: &Program,
    (of, body): (OwnerId, &OwnerBody),
    given: &[&str],
    inputs: &[&Binder],
) -> bool {
    let mut open: Vec<_> = (body.declaration.generics.iter())
        .filter(|generic| {
            generic.policy == Policy::GenericValue
                && !names(given, generic)
                && default_of(body, generic).is_none()
                && !says(program, (of, body), generic, inputs)
        })
        .filter_map(|generic| Some(generic.name.as_ref()?.span))
        .collect();
    if open.is_empty() {
        return true;
    }
    let conjuncts: Vec<Use> = binding_conjuncts(body).collect();
    // What one conjunct gives, another can read (GEN-3c.3).
    loop {
        let before = open.clone();
        open.retain(|own| {
            !(conjuncts.iter()).any(|used| may_bind(program, (of, body), *used, *own, &before))
        });
        if open.is_empty() || open.len() == before.len() {
            return open.is_empty();
        }
    }
}

/// GEN-3c: whether the conjunct `used` of a `requires` may give the generic value
/// parameter `own` its value while the ones of `open` have none. An equality binds
/// a parameter that is one side of it, or that a type there names, from the other
/// side: `(a, b) == (c, c)` binds neither `a` nor `b`. Any other conjunct may bind
/// what it names once it names a parameter that has a value.
fn may_bind(
    program: &Program,
    (of, body): (OwnerId, &OwnerBody),
    used: Use,
    own: Span,
    open: &[Span],
) -> bool {
    let reads = |used: Use| -> Vec<Span> {
        generic_reads(program, (of, used))
            .map(|at| at.span)
            .collect()
    };
    let relation = body.term(used.term);
    let sides = [Operand::Left, Operand::Right].map(|side| relation.operand(side));
    let (
        Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Equal)),
            ..
        },
        [Some(left), Some(right)],
    ) = (relation, sides)
    else {
        let read = reads(used);
        return read.contains(&own) && read.iter().any(|other| !open.contains(other));
    };
    let binds = |target: Use, source: Use| {
        let (named, given) = (reads(target), reads(source));
        let has_value = |other: &Span| !open.contains(other);
        if !named.contains(&own) || given.contains(&own) {
            return false;
        }
        match body.term(walk::ungrouped(body, target).term) {
            // GEN-6f.3: a constant alone is tested.
            Term::Ref(_) => {
                let known = |used: Use| reads(used).iter().all(has_value);
                !given.is_empty() && may_have_value(body, source, &known)
            }
            // GEN-3: a type is solved for one parameter.
            Term::Apply {
                head: Head::Primitive(Primitive::Type(_) | Primitive::Specialize),
                ..
            } => {
                named.iter().all(|other| *other == own || has_value(other))
                    && given.iter().all(has_value)
            }
            _ => false,
        }
    };
    binds(left.value, right.value) || binds(right.value, left.value)
}

/// Whether the value written at `used` may be told where `known` says which names
/// have one. Each name it needs has to: a call needs its arguments, as EXPR-2
/// evaluates all of them, and so does any operation but these:
///
/// - `&&` and `||` may skip the right operand (EXPR-6);
/// - a choice needs what it tests first and one of its arms (CTRL-10);
/// - a read of a part written in place may need that part alone.
fn may_have_value(body: &OwnerBody, used: Use, known: &dyn Fn(Use) -> bool) -> bool {
    let mut needed = vec![used];
    while let Some(used) = needed.pop() {
        let used = walk::ungrouped(body, used);
        let term = body.term(used.term);
        match term {
            Term::Ref(_) if !known(used) => return false,
            Term::Apply {
                head:
                    Head::Identity(CoreName::Binary(BinaryOperator::And | BinaryOperator::Or))
                    | Head::Primitive(Primitive::Predicate(Predicate::And | Predicate::Or)),
                inputs,
            } if !walk::configured(body, used) => {
                needed.extend(inputs.first().map(|left| left.value));
            }
            Term::Apply {
                head: Head::Identity(CoreName::GetItem | CoreName::GetAttr),
                inputs,
            } => {
                for input in inputs {
                    // The name of a member reads nothing.
                    let parts = match body.term(walk::ungrouped(body, input.value).term) {
                        Term::Apply {
                            head: Head::Primitive(Primitive::Aggregate(_)) | Head::Callable(_),
                            inputs,
                        } if !inputs.is_empty() => inputs,
                        _ => {
                            needed.push(input.value);
                            continue;
                        }
                    };
                    if !(parts.iter()).any(|part| may_have_value(body, part.value, known)) {
                        return false;
                    }
                }
            }
            Term::Select { subject, arms } => {
                let first = arms.first().and_then(|arm| match &arm.test {
                    Match::Boolean(test) | Match::Label(test) => Some(*test),
                    Match::Default | Match::Static(_) => None,
                });
                needed.extend(subject.iter().copied().chain(first));
                if !(arms.iter()).any(|arm| may_have_value(body, arm.body, known)) {
                    return false;
                }
            }
            _ => needed.extend(term.uses()),
        }
    }
    true
}

/// GEN-2b: whether the type of one of the `inputs` that a call gives, or of the
/// result, may say what the generic value parameter `generic` is. The type of a
/// parameter that the call leaves out says nothing.
fn says(
    program: &Program,
    (of, body): (OwnerId, &OwnerBody),
    generic: &Binder,
    inputs: &[&Binder],
) -> bool {
    // Whether the type written at `used` names the generic parameter `one`.
    let reads = |used: Use, one: &Binder| {
        (one.name.as_ref())
            .is_some_and(|name| generic_reads(program, (of, used)).any(|at| at.span == name.span))
    };
    let writes =
        |binder: &Binder, one: &Binder| binder.annotation.is_some_and(|used| reads(used, one));
    let given = |one: &Binder| inputs.iter().any(|input| writes(input, one));
    // `n` of `<const n: i64, const xs: list<i64, n>>` follows from an input
    // whose type says what `xs` is.
    given(generic)
        || (body.declaration.generics.iter()).any(|other| writes(other, generic) && given(other))
        || (body.root(Slot::Result)).is_some_and(|used| reads(used, generic))
}

/// GEN-3c.2: the conjuncts of the `requires` of `body` that may bind a generic
/// parameter: none under a negation or in a disjunction.
fn binding_conjuncts(body: &OwnerBody) -> impl Iterator<Item = Use> + '_ {
    let mut pending: Vec<Use> = body.root(Slot::Requires).into_iter().collect();
    std::iter::from_fn(move || {
        while let Some(used) = pending.pop() {
            let used = walk::ungrouped(body, used);
            match body.term(used.term) {
                Term::Apply {
                    head: Head::Primitive(Primitive::Predicate(Predicate::And)),
                    inputs,
                } => pending.extend(inputs.iter().map(|input| input.value)),
                Term::Apply {
                    head:
                        Head::Primitive(Primitive::Predicate(
                            Predicate::Not | Predicate::Or | Predicate::NotEqual,
                        )),
                    ..
                } => {}
                _ => return Some(used),
            }
        }
        None
    })
}

/// GEN-6g.4, UNIT-8: whether `binder` is written `T?`, which has the `null` of
/// its own where a call leaves it out. A `var` parameter is always given (FN-15.2).
fn null_of_its_own(body: &OwnerBody, binder: &Binder) -> bool {
    binder.passing != Passing::Var && nullable_payload(body, binder).is_some()
}

/// The `T` of a `binder` written `T?`.
fn nullable_payload(body: &OwnerBody, binder: &Binder) -> Option<Use> {
    match body.term(walk::own(body, binder.annotation?).term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Type(TypeConstructor::Nullable)),
            inputs,
        } => Some(inputs.first()?.value),
        _ => None,
    }
}

/// TYPE-8: whether both operands of `candidate` are written `any?`.
fn takes_optional_boxes(candidate: &OwnerBody) -> bool {
    let optional_box = |binder: &Binder| {
        nullable_payload(candidate, binder).is_some_and(|payload| {
            matches!(
                candidate.term(walk::own(candidate, payload).term),
                Term::Ref(NameKey::Builtin(word)) if Scalar::from_word(word) == Some(Scalar::Any)
            )
        })
    };
    matches!(candidate.declaration.parameters.as_slice(),
        [left, right, ..] if optional_box(left) && optional_box(right))
}

/// Whether a parameter written with the shape `taken` may take a value of `ty`.
/// A struct can be taken as its parent (TYPE-3).
fn may_take(taken: Shape, ty: &Type) -> bool {
    use TypeConstructor as Of;
    match ty {
        Type::Nullable(of) => may_take(taken, of),
        Type::Scalar(scalar) => taken == Shape::Scalar(*scalar),
        Type::List { .. } => taken == Shape::Collection(Of::List),
        Type::Tuple(_) => taken == Shape::Collection(Of::Tuple),
        Type::Set(_) => taken == Shape::Collection(Of::Set),
        Type::Dict { .. } => taken == Shape::Collection(Of::Dict),
        Type::Named {
            module,
            declaration,
            kind,
            ..
        } => match taken {
            Shape::Declared(id) => *kind == NamedKind::Struct || id == (*module, *declaration),
            _ => false,
        },
        _ => true,
    }
}

/// OPS-12: a comparison can also use core's compare_ fallback.
fn comparison_operators(
    program: &Program,
    name: BinaryOperator,
    compares: bool,
) -> impl Iterator<Item = Id> {
    let compare = compares.then(|| compare_operator(program)).flatten();
    of_symbol(program, CoreName::Binary(name))
        .into_iter()
        .chain(compare)
}

/// Core's `compare_`, which a program declares an order with (OPS-12).
fn compare_operator(program: &Program) -> Option<Id> {
    let core = program.core()?;
    let module = &program.modules[core];
    let mut found = module.scope.get("compare_")?.iter();
    found
        .find(|&&declaration| module.declarations[declaration].kind == DeclarationKind::Operator)
        .map(|&declaration| (core, declaration))
}

/// The shape of a scalar or an enum `ty`, whose values are compared whole, and
/// no shape where the type is not known. `None` for any other type.
fn compared_shape(ty: Option<&Type>) -> Option<Option<Shape>> {
    Some(match ty {
        None => None,
        Some(Type::Scalar(scalar)) if *scalar != Scalar::Any => Some(Shape::Scalar(*scalar)),
        Some(Type::Named {
            module,
            declaration,
            kind: NamedKind::Enum,
            ..
        }) => Some(Shape::Declared((*module, *declaration))),
        Some(_) => return None,
    })
}

/// Whether the candidate `id` of `operator` may take two operands of the shape
/// `compared` and nothing else ([`takes_with`]).
fn takes_two(program: &Program, operator: Id, id: Id, compared: Option<Shape>) -> bool {
    let declared = &program.modules[id.0].declarations[id.1];
    let Some(owner) = declared.owner else {
        return false;
    };
    let body = program.body_tree.owner(owner);
    let takes = |parameter: &&Binder| {
        let taken = parameter
            .annotation
            .and_then(|annotation| written_type(program, (owner, body), annotation));
        match (taken.map(|taken| taken.shape), compared) {
            (None, _) => true,
            (Some(taken), Some(compared)) => taken == compared,
            (Some(taken), None) => !matches!(taken, Shape::Collection(_)),
        }
    };
    let operands = body.declaration.parameters.iter().take(2);
    operands.filter(takes).count() == 2 && takes_with(program, operator, (owner, body), &[])
}

/// GEN-5, OPS-12: whether a `compare_` declared outside core, or for an
/// `equality` an `eq_` or a `ne_`, may be the one selected for two values of
/// `ty`, a scalar or an enum, or of a type not known yet. What the source does
/// not say of a parameter's type, a generic one's, leaves it possible. Any
/// other type is compared by parts. A candidate of any view counts: a body is
/// read once for the callers of every view, and its instance selects in its own
/// (TST-1, UNIT-14).
pub(super) fn may_select(program: &Program, equality: bool, ty: Option<&Type>) -> bool {
    let Some(compared) = compared_shape(ty) else {
        return false;
    };
    // OPS-12: core's own `==` of two numbers is more specific than the one
    // that reads `compare_`.
    let numbers = matches!(compared, Some(Shape::Scalar(Scalar::I64 | Scalar::F64)));
    let equalities = match equality {
        true => of_symbol(program, CoreName::Binary(BinaryOperator::NotEqual)),
        false => Vec::new(),
    };
    let order = compare_operator(program).filter(|_| !(equality && numbers));
    order.into_iter().chain(equalities).any(|operator| {
        let declared = outside_core(program, operator);
        (declared.iter()).any(|&id| takes_two(program, operator, id, compared))
    })
}

/// OPS-12: whether the program declares a `compare_`, an `eq_` or a `ne_`
/// outside core, in any view.
pub(super) fn declares_equality(program: &Program) -> bool {
    comparison_operators(program, BinaryOperator::NotEqual, true)
        .any(|operator| !outside_core(program, operator).is_empty())
}

/// The candidates of core's comparison `operator` that are declared outside
/// core, in every view.
fn outside_core(program: &Program, operator: Id) -> Arc<[Id]> {
    program.comparisons.outside_core(operator, || {
        let (module, declaration) = operator;
        let operator = OperatorRef {
            module,
            declaration,
        };
        operator_candidates(program, operator, false)
            .map(|(module, declaration, _)| (module, declaration))
            .filter(|id| id.0 != module)
            .collect()
    })
}

/// The type that the candidate `id` gives, where it takes two operands of
/// exactly the types `operands` and nothing can rule it out.
fn result_for(
    program: &Program,
    id: Id,
    operands: (&Type, &Type),
    read: &ReadType,
) -> Option<Type> {
    let module = &program.modules[id.0];
    let declared = &module.declarations[id.1];
    let of = declared.owner?;
    let body = program.body_tree.owner(of);
    let file = module.files[declared.file].file;
    let read = |used: Use| read((of, body, used), file);
    let [left, right] = body.declaration.parameters.as_slice() else {
        return None;
    };
    let takes = |parameter: &Binder, ty: &Type| {
        parameter.policy != Policy::Pack && parameter.annotation.and_then(read).as_ref() == Some(ty)
    };
    let open = !body.declaration.generics.is_empty() || body.root(Slot::Requires).is_some();
    (!open && takes(left, operands.0) && takes(right, operands.1))
        .then(|| read(body.root(Slot::Result)?))
        .flatten()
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
    /// None listed yet, for a reader that sees the candidates of `view`.
    pub(super) fn in_view(view: Option<TestCandidateScope>) -> Self {
        Self {
            view,
            ..Self::default()
        }
    }

    /// The view given to [`Candidates::in_view`].
    pub(super) fn view(&self) -> Option<TestCandidateScope> {
        self.view
    }

    /// OPS-12: before selection, only the absence of user candidates
    /// establishes that a comparison must use core.
    pub(super) fn has_user_comparison(&self, program: &Program, name: BinaryOperator) -> bool {
        program.comparisons.declared(self.view, name, || {
            comparison_operators(program, name, name == BinaryOperator::Equal).any(|operator| {
                self.of(program, operator)
                    .iter()
                    .any(|id| id.0 != operator.0)
            })
        })
    }

    /// GEN-5: a value call selects among the value candidates that it sees.
    fn of(&self, program: &Program, operator: Id) -> Rc<[Id]> {
        let list = || {
            let (module, declaration) = operator;
            let operator = OperatorRef {
                module,
                declaration,
            };
            operator_candidates(program, operator, false)
                .filter(|(module, _, candidate)| {
                    TestCandidateScope::sees(program, self.view, *module, candidate)
                })
                .map(|(module, declaration, _)| (module, declaration))
                .collect()
        };
        (self.listed.borrow_mut().entry(operator))
            .or_insert_with(list)
            .clone()
    }
}

/// GEN-8: whether a label or an option of the call `used` names a generic
/// parameter of the operator or of a candidate: `score(true, rate: 1)`. It
/// is any that names no parameter of the operator.
fn names_generic(program: &Program, operator: Id, body: &OwnerBody, used: Use) -> bool {
    (labels(body, used).iter()).any(|label| labelled(program, operator, label).is_none())
}

/// The name of each argument that the call `used` writes with one.
fn labels(body: &OwnerBody, used: Use) -> Vec<&str> {
    let Term::Apply { inputs, .. } = body.term(used.term) else {
        return Vec::new();
    };
    (inputs.iter())
        .filter_map(|input| match &input.role {
            Role::Labelled(label) | Role::Configuration(label) => Some(&*label.text),
            _ => None,
        })
        .collect()
}

/// GEN-6f.3, FN-18: whether each option of `candidate` that a call with the
/// names `labels` leaves out has a default: its own, the `null` of a `T?`, or
/// the operator's where its own type admits that (GEN-6g). `None` where the
/// source does not say.
fn options_supplied(
    program: &Program,
    operator: Id,
    (of, candidate): (OwnerId, &OwnerBody),
    labels: &[&str],
) -> Option<bool> {
    let public = program.modules[operator.0].declarations[operator.1].owner?;
    let body = program.body_tree.owner(public);
    let mut all = Some(true);
    for option in &candidate.declaration.configuration {
        let Some(name) = &option.name else { continue };
        if option.policy == Policy::Pack
            || labels.contains(&&*name.text)
            || default_of(candidate, option).is_some()
        {
            continue;
        }
        // GEN-6g.4: whatever the operator's default is.
        let nullable = null_of_its_own(candidate, option);
        let inherited = named(&body.declaration.configuration, &name.text)
            .and_then(|(_, option)| Some((option, default_of(body, option)?)));
        let admitted = match inherited {
            _ if nullable => Some(true),
            None => Some(false),
            Some((public_option, default)) => {
                let own =
                    (option.annotation).and_then(|ty| written_type(program, (of, candidate), ty));
                let declared = (public_option.annotation)
                    .and_then(|ty| written_type(program, (public, body), ty));
                match (own, declared, value_type(program, (public, body), default)) {
                    (Some(own), Some(declared), _)
                        if own.whole && declared.whole && own.shape == declared.shape =>
                    {
                        Some(true)
                    }
                    (Some(own), _, Some(value)) if own.shape == value.shape && !own.whole => {
                        named_default_fits(
                            program,
                            (of, candidate, option.annotation?),
                            (public, body, default),
                        )
                    }
                    (Some(own), _, Some(value)) => {
                        let fits = admits(program, own.shape, value.shape);
                        (!fits || own.whole && value.whole).then_some(fits)
                    }
                    _ => None,
                }
            }
        };
        match admitted {
            Some(false) => return Some(false),
            None => all = None,
            Some(true) => {}
        }
    }
    all
}

/// GEN-6g.3, TYPE-3: a named constant already has its declared type.
/// Where outer shapes agree, compare its elements or type arguments too.
/// A literal, in contrast, may take its type from the option.
fn named_default_fits(
    program: &Program,
    (owner, candidate, annotation): (OwnerId, &OwnerBody, Use),
    (public, body, default): (OwnerId, &OwnerBody, Use),
) -> Option<bool> {
    let default = walk::ungrouped(body, default);
    if !matches!(body.term(default.term), Term::Ref(_)) {
        return None;
    }
    let id = declared(program, (public, default), |kind| {
        kind == DeclarationKind::Constant
    })?;
    let of = program.modules[id.0].declarations[id.1].owner?;
    let constant = program.body_tree.owner(of);
    let place = closed_type(program, (owner, candidate), annotation)?;
    let value = closed_type(program, (of, constant), constant_type(constant)?)?;
    Some(place == value)
}

/// A closed type in traversal order. Recording each arity distinguishes
/// nested tuples with the same leaves. Leave sizes, packs, value arguments
/// and unresolved parameters to the typing pass.
fn closed_type(
    program: &Program,
    (owner, body): (OwnerId, &OwnerBody),
    root: Use,
) -> Option<Vec<(Shape, usize)>> {
    let mut pending = vec![root];
    let mut parts = Vec::new();
    while let Some(used) = pending.pop() {
        let used = walk::own(body, used);
        let written = written_type(program, (owner, body), used)?;
        let children = match body.term(used.term) {
            Term::Ref(_) if written.whole => &[][..],
            Term::Apply {
                head: Head::Primitive(Primitive::Type(constructor)),
                inputs,
            } if matches!(written.shape, Shape::Collection(kind) if kind == *constructor) => {
                inputs.as_slice()
            }
            Term::Apply {
                head: Head::Primitive(Primitive::Specialize),
                inputs,
            } => {
                let Shape::Declared(id) = written.shape else {
                    return None;
                };
                let of = program.modules[id.0].declarations[id.1].owner?;
                let generics = &program.body_tree.owner(of).declaration.generics;
                let arguments = inputs.get(1..)?;
                if generics.len() != arguments.len()
                    || generics
                        .iter()
                        .any(|binder| binder.policy != Policy::GenericType)
                {
                    return None;
                }
                arguments
            }
            _ => return None,
        };
        parts.push((written.shape, children.len()));
        pending.extend(children.iter().rev().map(|input| input.value));
    }
    Some(parts)
}

/// The one of `binders` that is named `name`, with its position.
pub(super) fn named<'b>(binders: &'b [Binder], name: &str) -> Option<(usize, &'b Binder)> {
    (binders.iter().enumerate())
        .find(|(_, binder)| (binder.name.as_ref()).is_some_and(|own| *own.text == *name))
}

/// The parameter or the option of the operator that `label` names; `None`
/// for a generic parameter.
fn labelled<'b>(program: &Program, operator: Id, label: &'b str) -> Option<Place<'b>> {
    let of = program.modules[operator.0].declarations[operator.1].owner?;
    let public = &program.body_tree.owner(of).declaration;
    (named(&public.parameters, label).map(|(index, _)| Place::Position(index)))
        .or_else(|| named(&public.configuration, label).map(|_| Place::Option(label)))
}

/// The type of each argument of the call `used` of `operator`, with its
/// place. A generic argument written with a label is none of them.
fn arguments<'b>(
    program: &Program,
    (owner, body): (OwnerId, &'b OwnerBody),
    used: Use,
    operator: Id,
) -> Vec<(Place<'b>, Option<Written>)> {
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
            // GEN-4: a call names the operator's parameters.
            Role::Labelled(label) | Role::Configuration(label) => {
                match labelled(program, operator, &label.text) {
                    Some(place) => place,
                    None => continue,
                }
            }
            Role::Operand(Operand::Left | Operand::Sole | Operand::Base) => Place::Position(0),
            Role::Operand(Operand::Right | Operand::Key) => Place::Position(1),
            // FN-19: how many arguments a spread gives is not written.
            Role::Spread => break,
            _ => continue,
        };
        given.push((place, value_type(program, (owner, body), input.value)));
    }
    given
}

/// The type of the expression `used`, where it is plain from the source.
/// CTRL-10: a block has the type of its last expression, and an `if` the one
/// type that its branches have.
///
/// An `if` with no `else`, one with a branch that is null or has no value,
/// and one of an integer literal and an `f64` give none here: a condition
/// that tests a type selects one branch, with the type that branch has by
/// itself (CTRL-16).
fn value_type(
    program: &Program,
    (owner, body): (OwnerId, &OwnerBody),
    used: Use,
) -> Option<Written> {
    let mut agreed: Option<Written> = None;
    // A list and no recursion: each `else if` of a chain is inside the one
    // before it.
    let mut pending = vec![used];
    while let Some(used) = pending.pop() {
        let used = walk::ungrouped(body, used);
        match body.term(used.term) {
            Term::Region { tail, .. } => pending.push((*tail)?),
            Term::Select {
                subject: None,
                arms,
            } => match arms.as_slice() {
                [then, otherwise]
                    if matches!(then.test, Match::Boolean(_))
                        && matches!(otherwise.test, Match::Default) =>
                {
                    pending.extend([then.body, otherwise.body]);
                }
                _ => return None,
            },
            _ => {
                let next = plain_type(program, (owner, body), used)?;
                agreed = Some(match agreed {
                    Some(other) => one_type(other, next)?,
                    None => next,
                });
            }
        }
    }
    agreed
}

/// The type of two branches, where they have the same one. An integer
/// literal beside an `i64` stays one: where it is the branch selected, an
/// `f64` may take it (EXPR-5).
fn one_type(one: Written, other: Written) -> Option<Written> {
    (settled(one.shape) == settled(other.shape)).then_some(Written {
        shape: match one.shape {
            Shape::Integer => Shape::Integer,
            _ => other.shape,
        },
        whole: one.whole && other.whole,
    })
}

/// The type of `used`, an expression with no parentheses around it that is
/// neither a block nor an `if`: see [`value_type`].
fn plain_type(
    program: &Program,
    (owner, body): (OwnerId, &OwnerBody),
    used: Use,
) -> Option<Written> {
    let whole = |shape| Written { shape, whole: true };
    match body.term(used.term) {
        Term::Atom(literal) => Some(whole(match literal {
            Literal::Integer(_) => Shape::Integer,
            Literal::Float(_) => Shape::Scalar(Scalar::F64),
            Literal::String(_) => Shape::Scalar(Scalar::Str),
            Literal::Bool(_) => Shape::Scalar(Scalar::Bool),
            Literal::Duration(_) => Shape::Scalar(Scalar::Duration),
            Literal::Tenor(_) => Shape::Scalar(Scalar::Tenor),
            Literal::Temporal(text) => Shape::Scalar(temporal(text)?.1),
            _ => return None,
        })),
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
                written_type(program, (owner, body), parameter.annotation?)
            }
            Binding::Local { .. } => None,
            Binding::Declarations { .. } => {
                let id = declared(program, (owner, used), |kind| {
                    kind == DeclarationKind::Constant
                })?;
                let of = program.modules[id.0].declarations[id.1].owner?;
                let constant = program.body_tree.owner(of);
                written_type(program, (of, constant), constant_type(constant)?)
            }
        },
        Term::Apply {
            head: Head::Callable(callee),
            ..
        } => {
            if let Some(built) = declared(program, (owner, *callee), |kind| {
                kind == DeclarationKind::Struct
            }) {
                return Some(Written {
                    shape: Shape::Declared(built),
                    whole: matches!(body.term(callee.term), Term::Ref(_))
                        && generics_of(program, built) == 0,
                });
            }
            let called = declared(program, (owner, *callee), |kind| {
                kind == DeclarationKind::Function(FunctionRole::Value)
            })?;
            let of = program.modules[called.0].declarations[called.1].owner?;
            let function = program.body_tree.owner(of);
            let result = function.root(Slot::Result)?;
            written_type(program, (of, function), result)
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
        whole: matches!(body.term(used.term), Term::Ref(_)) && generics_of(program, id) == 0,
    })
}

/// How many generic parameters the declaration `id` has.
fn generics_of(program: &Program, id: Id) -> usize {
    let owner = program.modules[id.0].declarations[id.1].owner;
    owner.map_or(0, |owner| {
        program.body_tree.owner(owner).declaration.generics.len()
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
