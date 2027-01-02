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

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use hgl_source::{FileId, Span};

use super::generic_reads;
use super::parts::position;
use crate::TestCandidateScope;
use crate::body::operators::{BinaryOperator, UnaryOperator};
use crate::body::terms::{
    Aggregate, Arm, Binder, CoreName, Head, Input, Literal, Match, NameKey, Operand, Passing,
    Policy, Predicate, Primitive, Role, TypeConstructor,
};
use crate::body::walk;
use crate::body::{OwnerBody, OwnerId, Slot, Term, Use};
use crate::constant_terms::{constant_expression, constant_type, default_of, temporal};
use crate::program::{
    Binding, DeclarationKind, LocalKind, OperatorRef, Program, Role as FunctionRole,
};
use crate::test_candidates::operator_candidates;
use crate::types::{Constant, ConstantValue, NamedKind, Scalar, Type};

/// The module and the position in it of a declaration.
type Id = (usize, usize);

/// Reads the type written at a use of a body, in a file.
type ReadType<'r> = dyn Fn((OwnerId, &OwnerBody, Use), FileId) -> Option<Type> + 'r;

/// Whether the operand of a side, 0 or 1, can go to a parameter of a candidate
/// whose type is written at a use of the candidate's body.
type TakesOperand<'t> = dyn Fn(usize, (OwnerId, &OwnerBody), Use) -> bool + 't;

/// Whether a candidate counts, by the operator it implements and its body.
type Counts<'c> = dyn Fn(Id, &OwnerBody) -> bool + 'c;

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

/// GEN-5, OPS-12: whether `operator` over two values of the types `operands`
/// may select a candidate that a program declares, in place of core. One with a
/// parameter of another type that the source tells apart does not take them,
/// nor does one that needs more than the two operands ([`takes_with`]).
/// What its `requires` says is left to the typing pass. With no `candidates`,
/// one of any view counts, as in [`may_select`].
pub(super) fn may_compare(
    program: &Program,
    operator: BinaryOperator,
    operands: [&Type; 2],
    candidates: Option<&Candidates>,
) -> bool {
    may_compare_by(program, operator, operands, candidates, &|_, _| true)
}

/// OPS-12, TST-1, GEN-6f: whether `==` of two operands of types `operands` may
/// select a declared `eq_` visible in `candidates` (not `ne_` and not
/// `compare_`, which core's `==` of two numbers does not read).
pub(super) fn may_equate_directly(
    program: &Program,
    operands: [&Type; 2],
    candidates: &Candidates,
) -> bool {
    let order = compare_operator(program);
    may_compare_by(
        program,
        BinaryOperator::Equal,
        operands,
        Some(candidates),
        &|operator, _| Some(operator) != order,
    )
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
    may_compare_by(
        program,
        BinaryOperator::NotEqual,
        operands,
        Some(candidates),
        &|operator, body| holds_optional || Some(operator) == order || !takes_optional_boxes(body),
    )
}

/// [`may_compare`] with the candidates that `counts` keeps.
fn may_compare_by(
    program: &Program,
    operator: BinaryOperator,
    operands: [&Type; 2],
    candidates: Option<&Candidates>,
    counts: &Counts<'_>,
) -> bool {
    candidate_takes(program, operator, candidates, counts, &|side, of, used| {
        written_type(program, of, used).is_none_or(|taken| may_take(taken.shape, operands[side]))
    })
}

/// Whether one of the `candidates` declared outside core that a plain `a op b`
/// may call takes the two operands. With no `candidates`, one of any view
/// counts. `counts` keeps some of them, each given with the operator it
/// implements. `takes` says it of one operand, by its side and the type written
/// for it.
fn candidate_takes(
    program: &Program,
    name: BinaryOperator,
    candidates: Option<&Candidates>,
    counts: &Counts<'_>,
    takes: &TakesOperand<'_>,
) -> bool {
    comparison_operators(program, name, name != BinaryOperator::Compare).any(|operator| {
        let listed = match candidates {
            Some(seen) => seen.of(program, operator),
            None => outside_core(program, operator)[..].into(),
        };
        (listed.iter()).filter(|id| id.0 != operator.0).any(|id| {
            let Some(of) = program.modules[id.0].declarations[id.1].owner else {
                return true;
            };
            let body = program.body_tree.owner(of);
            let parameters = body.declaration.parameters.iter().take(2);
            takes_with(program, operator, (of, body), &[])
                && counts(operator, body)
                && parameters.enumerate().all(|(side, parameter)| {
                    (parameter.annotation).is_none_or(|used| takes(side, (of, body), used))
                })
        })
    })
}

/// OPS-12, TST-1: whether one of the `candidates` that a view sees may be the
/// one selected for `operator` (`==` or `!=`) of the collections `operands`,
/// whose type a `null` or an empty list in them leaves open.
pub(super) fn may_take_whole(
    program: &Program,
    operator: BinaryOperator,
    operands: [&ConstantValue; 2],
    types: [Option<&Type>; 2],
    shapes: [Option<&ConstantValue>; 2],
    candidates: &Candidates,
) -> bool {
    candidate_takes(
        program,
        operator,
        Some(candidates),
        &|_, _| true,
        &|side, of, used| {
            let resolved = program.written_of(of.0, used).map(|written| &written.ty);
            may_hold(
                program,
                of,
                (used, resolved),
                (operands[side], types[side], shapes[side]),
            )
        },
    )
}

/// What a parameter slot resolves to for [`may_hold`] and [`may_hold_type`]:
/// a type constructor with its inputs and `atomic`-unwrapped resolved type, a
/// leaf shape, or an unconstrained slot (`T`, `any`, or an untold type).
enum SlotKind<'b, 't> {
    Constructor(TypeConstructor, &'b [Input], Option<&'t Type>),
    Leaf(Shape),
    Any,
}

/// Normalize a written parameter slot `used` and its optional resolved `Type`
/// once for both value and known-type checks.
fn written_slot<'b, 't>(
    program: &Program,
    of: (OwnerId, &'b OwnerBody),
    (used, resolved): (Use, Option<&'t Type>),
) -> SlotKind<'b, 't> {
    let (_, body) = of;
    let used = walk::own(body, used);
    let resolved = resolved.map(|ty| match ty {
        Type::Atomic(inner) => &**inner,
        ty => ty,
    });
    if let Term::Apply {
        head: Head::Primitive(Primitive::Type(constructor)),
        inputs,
    } = body.term(used.term)
    {
        return SlotKind::Constructor(*constructor, inputs, resolved);
    }
    match written_type(program, of, used) {
        Some(taken) => SlotKind::Leaf(taken.shape),
        None => SlotKind::Any,
    }
}

/// Whether a parameter of the written type `used` (and its resolved `Type`,
/// where already read) may take the constant `value` (with its known type
/// `value_ty` and per-node literal shape `shape`, where present), by what is
/// known of its parts. A type not told apart here may.
fn may_hold(
    program: &Program,
    of: (OwnerId, &OwnerBody),
    (used, resolved): (Use, Option<&Type>),
    (value, value_ty, shape): (&ConstantValue, Option<&Type>, Option<&ConstantValue>),
) -> bool {
    use ConstantValue as V;
    use TypeConstructor as Of;
    let (_, body) = of;
    let (constructor, inputs, resolved) = match written_slot(program, of, (used, resolved)) {
        SlotKind::Constructor(constructor, inputs, resolved) => (constructor, inputs, resolved),
        SlotKind::Any => return true,
        SlotKind::Leaf(leaf) => {
            // TYPE-14: a nullable value cannot fit a non-nullable slot.
            if matches!(value_ty, Some(Type::Nullable(_))) {
                return false;
            }
            // EXPR-5: only an open integer expression (`Open::Integer`, or
            // absent shape in untyped mode) may widen to `f64`.
            return match (leaf, value) {
                (Shape::Scalar(Scalar::F64), V::Int(_)) => {
                    shape.is_none_or(|shape| matches!(shape, V::Bool(true)))
                }
                (_, V::Null) => false,
                (
                    leaf,
                    V::List(_)
                    | V::Tuple(_)
                    | V::Set(..)
                    | V::StringSet(_)
                    | V::Dict(..)
                    | V::Named { shape: Some(_), .. },
                ) => {
                    matches!(leaf, Shape::Collection(_))
                }
                (Shape::Declared(expected), value) => value_ty
                    .filter(|ty| !ty.is_untold())
                    .cloned()
                    .or_else(|| super::given_type(program, value))
                    .is_none_or(|ty| match ty {
                        Type::Named {
                            module,
                            declaration,
                            kind: NamedKind::Struct,
                            ..
                        } => descends(program, (module, declaration), expected),
                        ty => may_take(Shape::Declared(expected), &ty),
                    }),
                (leaf, value) => value_ty
                    .filter(|ty| !ty.is_untold())
                    .cloned()
                    .or_else(|| super::given_type(program, value))
                    .is_none_or(|ty| may_take(leaf, &ty)),
            };
        }
    };
    let holds = |input: usize,
                 resolved: Option<&Type>,
                 value: &V,
                 value_ty: Option<&Type>,
                 shape: Option<&V>| {
        (inputs.get(input)).is_none_or(|input| {
            may_hold(
                program,
                of,
                (input.value, resolved),
                (value, value_ty, shape),
            )
        })
    };
    // OPS-2, TYPE-10, TYPE-14, EXPR-5: for an already-typed aggregate (not a
    // literal aggregate in `shape`), check its known entry type strictly
    // against the parameter slot even when the collection is empty.
    let holds_type = |input: usize, resolved: Option<&Type>, value_ty: Option<&Type>| {
        value_ty
            .filter(|ty| !ty.any_part(&Type::is_untold, &|_| false))
            .is_none_or(|ty| {
                inputs
                    .get(input)
                    .is_none_or(|input| may_hold_type(program, of, (input.value, resolved), ty))
            })
    };
    match constructor {
        Of::Atomic => return holds(0, resolved, value, value_ty, shape),
        Of::Nullable => {
            return match value {
                V::Null => true,
                value => {
                    let inner = match resolved {
                        Some(Type::Nullable(inner)) => Some(&**inner),
                        _ => None,
                    };
                    holds(0, inner, value, value_ty.map(super::non_null), shape)
                }
            };
        }
        // TYPE-14: a nullable value cannot fit a non-nullable constructor slot.
        _ if matches!(value_ty, Some(Type::Nullable(_))) => return false,
        _ => {}
    }
    // UNIT-13, OPS-2, TYPE-10: a declared aggregate held by name (or a field /
    // entry read) checks its declared type strictly plus any retained
    // collection nesting and list lengths.
    if let V::Named {
        shape: named_shape, ..
    } = value
    {
        if let Some(ty) = value_ty
            && !may_hold_type(program, of, (used, resolved), ty)
        {
            return false;
        }
        if let Some(expected) = resolved
            && value_ty.is_some_and(|ty| !super::non_null(ty).is_untold())
        {
            return !matches!(
                super::sizes_hold(value, expected, program),
                Err(super::Fault::Mismatch(_))
            );
        }
        return named_shape.is_none()
            || named_shape_fits(program, of, (used, resolved), value, &mut HashSet::new());
    }
    if matches!(value, V::Field(..) | V::Entry(..)) {
        return value_ty.is_none_or(|ty| may_hold_type(program, of, (used, resolved), ty));
    }
    match (constructor, value) {
        (Of::Tuple, V::Tuple(values)) => {
            let value_parts = match value_ty {
                Some(Type::Tuple(parts)) => Some(parts.as_slice()),
                _ => None,
            };
            let shape_parts = match shape {
                Some(V::Tuple(parts)) if !matches!(parts.first(), Some(V::Int(_))) => {
                    Some(parts.as_slice())
                }
                _ => None,
            };
            // A literal tuple (`shape_parts.is_some()`) fits its positions
            // individually (EXPR-5, TYPE-14); an existing typed tuple checks
            // its position types strictly (`fits_part`).
            tuple_slots_fit(inputs, resolved, values, |at, resolved_part, value| {
                let part_ty = value_parts
                    .and_then(|parts| parts.get(at))
                    .filter(|ty| !super::non_null(ty).is_untold());
                if let Some(parts) = shape_parts {
                    holds(at, resolved_part, value, part_ty, parts.get(at))
                } else {
                    holds_type(at, resolved_part, part_ty)
                        && holds(at, resolved_part, value, part_ty, shape)
                }
            })
        }
        (Of::List, V::List(values)) => {
            if !list_size_fits(body, inputs, resolved, values.len()) {
                return false;
            }
            let resolved_element = match resolved {
                Some(Type::List { element, .. }) => Some(&**element),
                _ => None,
            };
            let value_element = match value_ty {
                Some(Type::List { element, .. }) if !super::non_null(element).is_untold() => {
                    Some(&**element)
                }
                _ => None,
            };
            let shape_parts = match shape {
                Some(V::List(parts)) => Some(parts.as_slice()),
                _ => None,
            };
            // A literal list (`shape_parts.is_some()`) fits its elements
            // individually (EXPR-5, TYPE-14); an existing typed list checks its
            // element type strictly (`fits_part`).
            if let Some(parts) = shape_parts {
                return values.iter().enumerate().all(|(at, value)| {
                    holds(0, resolved_element, value, value_element, parts.get(at))
                });
            }
            holds_type(0, resolved_element, value_element)
                && values
                    .iter()
                    .all(|value| holds(0, resolved_element, value, value_element, shape))
        }
        (Of::Dict, V::Dict(..)) => {
            let (resolved_key, resolved_value) = match resolved {
                Some(Type::Dict { key, value }) => (Some(&**key), Some(&**value)),
                _ => (None, None),
            };
            let (value_key, value_val) = match value_ty {
                Some(Type::Dict { key, value }) => (
                    (!super::non_null(key).is_untold()).then_some(&**key),
                    (!super::non_null(value).is_untold()).then_some(&**value),
                ),
                _ => (None, None),
            };
            if let Some(entries) = super::dict_shape_entries(shape) {
                return value.entries().enumerate().all(|(at, (key, value))| {
                    let (key_shape, val_shape) = super::dict_entry_shapes(entries, at, key);
                    holds(0, resolved_key, key, value_key, key_shape)
                        && holds(1, resolved_value, value, value_val, val_shape)
                });
            }
            holds_type(0, resolved_key, value_key)
                && holds_type(1, resolved_value, value_val)
                && (value.entries()).all(|(key, value)| {
                    holds(0, resolved_key, key, value_key, shape)
                        && holds(1, resolved_value, value, value_val, shape)
                })
        }
        (Of::Set, V::Set(..) | V::StringSet(_)) => true,
        (Of::Tuple | Of::List | Of::Dict | Of::Set, _) => false,
        _ => true,
    }
}

/// GEN-10: check tuple arity (admitting pack expansions) and each element
/// against its written input slot and optional resolved part type.
fn tuple_slots_fit<T>(
    inputs: &[Input],
    resolved: Option<&Type>,
    items: &[T],
    mut fits: impl FnMut(usize, Option<&Type>, &T) -> bool,
) -> bool {
    if inputs.iter().any(Input::is_expansion) {
        return true;
    }
    if inputs.len() != items.len() {
        return false;
    }
    let resolved_parts = match resolved {
        Some(Type::Tuple(parts)) => Some(parts.as_slice()),
        _ => None,
    };
    items
        .iter()
        .enumerate()
        .all(|(at, item)| fits(at, resolved_parts.and_then(|parts| parts.get(at)), item))
}

/// UNIT-13, TYPE-10: written-slot fallback checking whether the collection
/// nesting and lengths retained on a [`ConstantValue::Named`] fit a written
/// parameter slot `used`, memoized by shared `Arc` shape and slot.
fn named_shape_fits(
    program: &Program,
    of: (OwnerId, &OwnerBody),
    (used, resolved): (Use, Option<&Type>),
    shape: &ConstantValue,
    checked: &mut HashSet<(*const ConstantValue, Use)>,
) -> bool {
    use ConstantValue as V;
    use TypeConstructor as Of;
    if let V::Named { shape, .. } = shape {
        let Some(arc) = shape else {
            return true;
        };
        if !checked.insert((std::sync::Arc::as_ptr(arc), used)) {
            return true;
        }
        return named_shape_fits(program, of, (used, resolved), arc, checked);
    }
    if matches!(shape, V::Null) {
        return true;
    }
    let (_, body) = of;
    let (constructor, inputs, resolved) = match written_slot(program, of, (used, resolved)) {
        SlotKind::Constructor(constructor, inputs, resolved) => (constructor, inputs, resolved),
        SlotKind::Any => return true,
        SlotKind::Leaf(leaf) => return matches!(leaf, Shape::Collection(_)),
    };
    let mut fits = |input: usize, resolved: Option<&Type>, part: &V| {
        inputs.get(input).is_none_or(|input| {
            named_shape_fits(program, of, (input.value, resolved), part, checked)
        })
    };
    match (constructor, shape) {
        (Of::Atomic, shape) => fits(0, resolved, shape),
        (Of::Nullable, shape) => {
            let inner = match resolved {
                Some(Type::Nullable(inner)) => Some(&**inner),
                _ => None,
            };
            fits(0, inner, shape)
        }
        (Of::List, V::List(values)) => {
            let resolved_element = match resolved {
                Some(Type::List { element, .. }) => Some(&**element),
                _ => None,
            };
            list_size_fits(body, inputs, resolved, values.len())
                && values.iter().all(|part| fits(0, resolved_element, part))
        }
        (Of::Tuple, V::Tuple(values)) => tuple_slots_fit(inputs, resolved, values, fits),
        (Of::Dict, V::Dict(..)) => {
            let (resolved_key, resolved_value) = match resolved {
                Some(Type::Dict { key, value }) => (Some(&**key), Some(&**value)),
                _ => (None, None),
            };
            shape
                .entries()
                .all(|(key, value)| fits(0, resolved_key, key) && fits(1, resolved_value, value))
        }
        (Of::Set, V::Set(..) | V::StringSet(_)) => true,
        (Of::Tuple | Of::List | Of::Dict | Of::Set, _) => false,
        _ => true,
    }
}

/// OPS-2, TYPE-3, TYPE-10, TYPE-14, EXPR-5: whether a parameter slot written as
/// `used` (with optional resolved `Type`) matches an already-typed aggregate's
/// known element or entry type `value_ty`. Existing aggregates cannot convert
/// their elements in place (neither gaining `?`, widening `i64` to `f64`, nor
/// substituting an unrelated or parent struct).
fn may_hold_type(
    program: &Program,
    of: (OwnerId, &OwnerBody),
    (used, resolved): (Use, Option<&Type>),
    value_ty: &Type,
) -> bool {
    use TypeConstructor as Of;
    if super::non_null(value_ty).is_untold() {
        return true;
    }
    let (_, body) = of;
    let (constructor, inputs, resolved) = match written_slot(program, of, (used, resolved)) {
        SlotKind::Constructor(constructor, inputs, resolved) => (constructor, inputs, resolved),
        SlotKind::Any => return true,
        SlotKind::Leaf(shape) => {
            if let Some(expected) = resolved {
                return super::fits_part(value_ty, expected);
            }
            return !matches!(value_ty, Type::Nullable(_))
                && match (shape, value_ty) {
                    (
                        Shape::Declared(expected),
                        Type::Named {
                            module,
                            declaration,
                            ..
                        },
                    ) => expected == (*module, *declaration),
                    _ => may_take(shape, value_ty),
                };
        }
    };
    let holds = |input: usize, resolved: Option<&Type>, ty: &Type| {
        (inputs.get(input))
            .is_none_or(|input| may_hold_type(program, of, (input.value, resolved), ty))
    };
    match constructor {
        Of::Atomic => holds(0, resolved, value_ty),
        Of::Nullable => match value_ty {
            Type::Nullable(inner_value) => {
                let inner = match resolved {
                    Some(Type::Nullable(inner)) => Some(&**inner),
                    _ => None,
                };
                holds(0, inner, inner_value)
            }
            _ => false,
        },
        Of::Tuple => match value_ty {
            Type::Tuple(parts) => tuple_slots_fit(inputs, resolved, parts, holds),
            _ => false,
        },
        Of::List => match value_ty {
            Type::List { element, size } => {
                if let Some(Constant {
                    value: ConstantValue::Int(len),
                    ..
                }) = size
                    && let Ok(len) = usize::try_from(*len)
                    && !list_size_fits(body, inputs, resolved, len)
                {
                    return false;
                }
                let resolved_element = match resolved {
                    Some(Type::List { element, .. }) => Some(&**element),
                    _ => None,
                };
                holds(0, resolved_element, element)
            }
            _ => false,
        },
        Of::Dict => match value_ty {
            Type::Dict { key, value } => {
                let (resolved_key, resolved_value) = match resolved {
                    Some(Type::Dict { key, value }) => (Some(&**key), Some(&**value)),
                    _ => (None, None),
                };
                holds(0, resolved_key, key) && holds(1, resolved_value, value)
            }
            _ => false,
        },
        Of::Set => match value_ty {
            Type::Set(element) => {
                let resolved_element = match resolved {
                    Some(Type::Set(element)) => Some(&**element),
                    _ => None,
                };
                holds(0, resolved_element, element)
            }
            _ => false,
        },
        _ => !matches!(value_ty, Type::Nullable(_)),
    }
}

/// TYPE-10: whether a list of `len` elements fits a written `list<T, N>`
/// parameter. Unbounded lists and generic sizes admit any length.
fn list_size_fits(body: &OwnerBody, inputs: &[Input], resolved: Option<&Type>, len: usize) -> bool {
    if let Some(Type::List { size, .. }) = resolved {
        return match size {
            Some(size) => match &size.value {
                ConstantValue::Int(expected) => usize::try_from(*expected) == Ok(len),
                _ => true,
            },
            None => true,
        };
    }
    let Some(size) = inputs.get(1) else {
        return true;
    };
    match body.term(walk::own(body, size.value).term) {
        Term::Atom(atom) => {
            walk::integer(atom).is_none_or(|expected| usize::try_from(expected) == Ok(len))
        }
        _ => true,
    }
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
    let needs = |written| walk::cardinality(body, written).0 > 0;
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
    let mut open = Vec::new();
    let mut defaults = Vec::new();
    for generic in &body.declaration.generics {
        if generic.policy != Policy::GenericValue
            || names(given, generic)
            || says(program, (of, body), generic, inputs)
        {
            continue;
        }
        let Some(name) = &generic.name else { continue };
        match default_of(body, generic) {
            Some(default) => defaults.push((name.span, default)),
            None => open.push(name.span),
        }
    }
    if open.is_empty() {
        return true;
    }
    let mut offers = Offers {
        program,
        of,
        body,
        conjuncts: binding_conjuncts(body).collect(),
        open,
        told: HashMap::new(),
        given: HashMap::new(),
        steps: Cell::new(OFFER_STEPS),
    };
    offers.take_defaults(defaults);
    offers.settle()
}

/// A value that decides what an expression reads: which side of `&&` and `||`,
/// which arm, and which part.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Told {
    Bool(bool),
    Integer(i64),
}

/// How many places [`Offers`] reads for one candidate. Values passed from one
/// parameter to the next can share parts, so the text alone does not bound this.
const OFFER_STEPS: usize = 1 << 16;
/// How much stack is left when [`Offers`] asks for more.
const RED_ZONE: usize = 128 * 1024;
/// How much it asks for.
const STACK_GROWTH: usize = 4 * 1024 * 1024;

/// GEN-3c: what the equalities of a candidate's `requires` offer its generic value
/// parameters, each known by where its name is declared.
struct Offers<'p> {
    program: &'p Program,
    of: OwnerId,
    body: &'p OwnerBody,
    /// The conjuncts that may bind a parameter.
    conjuncts: Vec<Use>,
    /// The parameters with no value yet.
    open: Vec<Span>,
    /// The values of the others, where they are told here. One that an operand's
    /// type gives is not.
    told: HashMap<Span, Told>,
    /// Where the value of one of the others is written, such as a tuple whose
    /// parts are read: no name, `if` or projection that could be followed.
    given: HashMap<Span, Use>,
    /// How many places may still be read. With none left nothing more is known, and
    /// [`Offers::settle`] counts the candidate: the comparison then has no value
    /// here, and never a wrong one.
    steps: Cell<usize>,
}

impl Offers<'_> {
    /// Takes one step from the budget, or gives `false` where none is left.
    fn charge(&self) -> bool {
        let Some(left) = self.steps.get().checked_sub(1) else {
            return false;
        };
        self.steps.set(left);
        true
    }

    /// Reads one more place with `read`, or gives `None` where no step is left.
    fn step<T>(&self, read: impl FnOnce() -> Option<T>) -> Option<T> {
        if !self.charge() {
            return None;
        }
        // `stacker` gives the thread more stack where it runs low.
        stacker::maybe_grow(RED_ZONE, STACK_GROWTH, read)
    }

    /// Whether no step is left, so that an answer may rest on a place not read.
    fn spent(&self) -> bool {
        self.steps.get() == 0
    }

    /// The generic parameters that the expression or type at `used` names.
    fn reads(&self, used: Use) -> Vec<Span> {
        (generic_reads(self.program, (self.of, used)).map(|at| at.span)).collect()
    }

    fn term(&self, used: Use) -> &Term {
        self.body.term(walk::ungrouped(self.body, used).term)
    }

    /// Both sides of the conjunct `used`, where it is an equality.
    fn equated(&self, used: Use) -> Option<[Use; 2]> {
        let relation = self.term(used);
        let Term::Apply {
            head: Head::Primitive(Primitive::Predicate(Predicate::Equal)),
            ..
        } = relation
        else {
            return None;
        };
        let side = |side| Some(relation.operand(side)?.value);
        Some([side(Operand::Left)?, side(Operand::Right)?])
    }

    /// Notes the values of `defaults`, each after those that it reads. One that a
    /// conjunct may bind is not noted: the typing pass can take that value (#5805).
    fn take_defaults(&mut self, mut defaults: Vec<(Span, Use)>) {
        let mut waiting = self.open.clone();
        waiting.extend(defaults.iter().map(|(own, _)| *own));
        defaults.retain(|(own, _)| !self.conjuncts.iter().any(|used| self.ties(*used, *own)));
        while let Some(next) = defaults.iter().position(|(_, default)| {
            let read = self.reads(*default);
            !read.iter().any(|name| waiting.contains(name))
        }) {
            let (own, default) = defaults.swap_remove(next);
            waiting.retain(|name| *name != own);
            self.note(own, default);
        }
    }

    /// Notes what is told of the value of `own`, which the expression at `source`
    /// gives (GEN-3c.3).
    fn note(&mut self, own: Span, source: Use) {
        if let Some(value) = self.tell(source) {
            self.told.insert(own, value);
        }
        if let Some([written]) = self.sources(source, &mut Vec::new()).as_deref() {
            self.given.insert(own, *written);
        }
    }

    /// Whether the conjunct `used` may give `own`, which has a default, another
    /// value: not where it only tests it (GEN-6f.3) or reads it in an operand.
    fn ties(&self, used: Use, own: Span) -> bool {
        if matches!(self.term(used), Term::Ref(_)) {
            return false;
        }
        let Some([left, right]) = self.equated(used) else {
            return self.reads(used).contains(&own);
        };
        [(left, right), (right, left)]
            .into_iter()
            .any(|(target, source)| {
                self.reads(target).contains(&own)
                    && match self.term(target) {
                        Term::Ref(_) => !self.reads(source).is_empty(),
                        target => forms_type(target),
                    }
            })
    }

    /// Whether every parameter gets a value, or may where no step is left to say.
    /// What one conjunct gives, another can read (GEN-3c.3).
    fn settle(mut self) -> bool {
        while !self.open.is_empty() {
            let offered: Vec<(Span, Option<Use>)> = (self.open.iter())
                .filter_map(|own| {
                    let offer = (self.conjuncts.iter()).find_map(|used| self.offer(*used, *own));
                    Some((*own, offer?))
                })
                .collect();
            if self.spent() {
                return true;
            }
            if offered.is_empty() {
                return false;
            }
            for (own, source) in offered {
                self.open.retain(|open| *open != own);
                if let Some(source) = source {
                    self.note(own, source);
                }
            }
        }
        true
    }

    /// Whether the conjunct `used` may give `own` a value, and the expression that
    /// is this value, where there is one.
    /// An equality binds a parameter that is one side of it, or that a type there
    /// names, from the other side: `(a, b) == (c, c)` binds neither `a` nor `b`.
    /// Any other conjunct may bind what it names once it names a parameter that
    /// has a value.
    fn offer(&self, used: Use, own: Span) -> Option<Option<Use>> {
        let has_value = |other: &Span| !self.open.contains(other);
        let Some([left, right]) = self.equated(used) else {
            let read = self.reads(used);
            return (read.contains(&own) && read.iter().any(has_value)).then_some(None);
        };
        let from = |target: Use, source: Use| {
            let (named, given) = (self.reads(target), self.reads(source));
            if !named.contains(&own) || given.contains(&own) {
                return None;
            }
            match self.term(target) {
                // GEN-6f.3: a constant alone is tested.
                Term::Ref(_) => {
                    (!given.is_empty() && self.may_have_value(source)).then_some(Some(source))
                }
                // GEN-3: a type is solved for one parameter.
                target if forms_type(target) => {
                    let alone = (named.iter()).all(|other| *other == own || has_value(other));
                    (alone && given.iter().all(has_value)).then_some(None)
                }
                _ => None,
            }
        };
        from(left, right).or_else(|| from(right, left))
    }

    /// Whether the value written at `used` may be known while the parameters of
    /// `open` have none. It needs each name in it, but for these:
    ///
    /// - the right operand of `&&` and `||`, where the left one skips it (EXPR-6);
    /// - the arms that the guards do not choose (CTRL-10);
    /// - the parts of a literal that a read of another part leaves.
    ///
    /// Where a left operand, a guard or an index has a value that is not told here,
    /// any of what it decides between may do.
    fn may_have_value(&self, used: Use) -> bool {
        self.step(|| Some(self.may_have_value_of(used)))
            .unwrap_or(true)
    }

    /// [`Offers::may_have_value`], in a step of its own.
    fn may_have_value_of(&self, used: Use) -> bool {
        let mut needed = vec![used];
        while let Some(used) = needed.pop() {
            let term = self.term(used);
            if let Term::Ref(_) = term {
                if self.reads(used).iter().any(|name| self.open.contains(name)) {
                    return false;
                }
            } else if let Some((left, right, skips)) = self.connective(used) {
                needed.push(left);
                if self.tell(left) == Some(Told::Bool(!skips)) {
                    needed.push(right);
                }
            } else if chooses(term) {
                match self.sources(used, &mut needed).as_deref() {
                    None => {}
                    Some([source]) if *source != used => needed.push(*source),
                    Some([_]) => needed.extend(term.uses()),
                    Some(sources) if !sources.iter().any(|source| self.may_have_value(*source)) => {
                        return false;
                    }
                    Some(_) => {}
                }
            } else {
                needed.extend(term.uses());
            }
            if !needed.is_empty() && !self.charge() {
                return true;
            }
        }
        true
    }

    /// The operands of `used`, where it is an `&&` or `||` that may skip the right
    /// one (EXPR-6, EXPR-20), and the left value with which it does.
    fn connective(&self, used: Use) -> Option<(Use, Use, bool)> {
        let used = walk::ungrouped(self.body, used);
        let Term::Apply { head, inputs } = self.body.term(used.term) else {
            return None;
        };
        let skips = match head {
            Head::Identity(CoreName::Binary(BinaryOperator::And))
            | Head::Primitive(Primitive::Predicate(Predicate::And)) => false,
            Head::Identity(CoreName::Binary(BinaryOperator::Or))
            | Head::Primitive(Primitive::Predicate(Predicate::Or)) => true,
            _ => return None,
        };
        let [left, right] = inputs.as_slice() else {
            return None;
        };
        (!walk::configured(self.body, used)).then_some((left.value, right.value, skips))
    }

    /// Where the value of `used` may be written: `used` itself, or for an `if`, a
    /// `switch`, a projection or a name what it comes to, each place once. None at
    /// all for an index outside the parts. `None` where it may be a null or a
    /// default that is not written here. What has to be read to choose is added to
    /// `needed`.
    fn sources(&self, used: Use, needed: &mut Vec<Use>) -> Option<Vec<Use>> {
        self.step(|| self.sources_of(used, needed))
    }

    /// [`Offers::sources`], in a step of its own.
    fn sources_of(&self, used: Use, needed: &mut Vec<Use>) -> Option<Vec<Use>> {
        let used = walk::ungrouped(self.body, used);
        let term = self.body.term(used.term);
        let chosen = match term {
            Term::Ref(_) => {
                let given = (self.reads(used).first()).and_then(|name| self.given.get(name));
                return Some(vec![given.copied().unwrap_or(used)]);
            }
            Term::Region {
                steps,
                tail: Some(tail),
            } if steps.is_empty() => vec![*tail],
            Term::Select { subject, arms } => {
                needed.extend(*subject);
                self.arms_reached(arms, needed)?
            }
            _ if chooses(term) => {
                let (Some(base), Some(key)) =
                    (term.operand(Operand::Base), term.operand(Operand::Key))
                else {
                    return Some(vec![used]);
                };
                // The name of a member reads nothing.
                needed.push(key.value);
                let bases = self.sources(base.value, needed)?;
                let mut parts = Vec::new();
                for base in bases {
                    match self.parts_read(base, key.value) {
                        Some(read) => parts.extend(read?),
                        // The parts of this one are not written here.
                        None => {
                            needed.push(base);
                            return Some(vec![used]);
                        }
                    }
                }
                parts
            }
            _ => return Some(vec![used]),
        };
        // Only what the one chosen place reads is needed for certain.
        let [one] = chosen.as_slice() else {
            let mut found = Vec::new();
            for place in chosen {
                for source in self.sources(place, &mut Vec::new())? {
                    if !found.contains(&source) {
                        found.push(source);
                    }
                }
            }
            return Some(found);
        };
        self.sources(*one, needed)
    }

    /// The bodies of the arms that may be chosen. The guards tested for that are
    /// added to `needed`. `None` where it may be no arm.
    fn arms_reached(&self, arms: &[Arm], needed: &mut Vec<Use>) -> Option<Vec<Use>> {
        for (index, arm) in arms.iter().enumerate() {
            let guard = match &arm.test {
                Match::Boolean(guard) => Some(*guard),
                Match::Default => return Some(vec![arm.body]),
                // A candidate may decide which label matches, so any arm may do.
                Match::Label(_) | Match::Static(_) => None,
            };
            needed.extend(guard);
            match guard.and_then(|guard| self.tell(guard)) {
                Some(Told::Bool(true)) => return Some(vec![arm.body]),
                Some(Told::Bool(false)) => {}
                _ => {
                    let rest = &arms[index..];
                    let may_miss = (rest.iter()).all(|arm| matches!(arm.test, Match::Boolean(_)));
                    return (!may_miss).then(|| rest.iter().map(|arm| arm.body).collect());
                }
            }
        }
        // CTRL-10: with no `else` the value is null.
        None
    }

    /// The parts that a read by `key` may take of `base`, where `base` is a struct,
    /// tuple or list written in place: one where the key tells which, and
    /// `Some(None)` for a field that is left out. `None` for any other `base`.
    fn parts_read(&self, base: Use, key: Use) -> Option<Option<Vec<Use>>> {
        let Term::Apply { head, inputs } = self.term(base) else {
            return None;
        };
        match (head, self.term(key)) {
            // TYPE-5: a struct gives its fields by name.
            (Head::Callable(_), Term::Atom(Literal::Member(name))) => Some(
                (inputs.iter())
                    .find(
                        |input| matches!(&input.role, Role::Labelled(label) if label.text == *name),
                    )
                    .map(|field| vec![field.value]),
            ),
            (Head::Primitive(Primitive::Aggregate(aggregate)), _) => {
                // An entry may stand for more than one part, or be a pair.
                let one_each = inputs.iter().all(|input| {
                    input.role == Role::Positional
                        && match self.term(input.value) {
                            Term::Iterate { .. } => false,
                            Term::Apply { head, .. } => match head {
                                Head::Primitive(Primitive::Entries) => false,
                                Head::Primitive(Primitive::Aggregate(Aggregate::Product)) => {
                                    *aggregate == Aggregate::Product
                                }
                                _ => true,
                            },
                            _ => true,
                        }
                });
                let parts = match self.tell(key) {
                    Some(Told::Integer(index)) if one_each && *aggregate != Aggregate::Braces => {
                        // EXPR-7: an index outside the parts gives no value.
                        (position(index, inputs.len()).into_iter())
                            .map(|index| inputs[index].value)
                            .collect()
                    }
                    _ => inputs.iter().map(|input| input.value).collect(),
                };
                Some(Some(parts))
            }
            _ => None,
        }
    }

    /// The value of the expression `used`, where literals, parameters with a told
    /// value, `-`, `!`, `&&` and `||` give it, or where each place that it may be
    /// taken from gives the same. A comparison is not told: a declared candidate may
    /// decide it (OPS-12).
    fn tell(&self, used: Use) -> Option<Told> {
        self.step(|| self.told_of(used))
    }

    /// [`Offers::tell`], in a step of its own.
    fn told_of(&self, used: Use) -> Option<Told> {
        if let Some((left, right, skips)) = self.connective(used) {
            return match self.tell(left)? {
                Told::Bool(left) if left == skips => Some(Told::Bool(left)),
                Told::Bool(_) => self.tell(right),
                Told::Integer(_) => None,
            };
        }
        if let Some(operand) = walk::negated(self.body, used) {
            return match self.tell(operand)? {
                Told::Integer(value) => value.checked_neg().map(Told::Integer),
                Told::Bool(_) => None,
            };
        }
        match self.term(used) {
            Term::Atom(Literal::Bool(value)) => Some(Told::Bool(*value)),
            Term::Atom(literal) => walk::integer(literal).map(Told::Integer),
            Term::Ref(_) => self.told.get(self.reads(used).first()?).copied(),
            Term::Apply {
                head:
                    Head::Identity(CoreName::Unary(UnaryOperator::Not))
                    | Head::Primitive(Primitive::Predicate(Predicate::Not)),
                inputs,
            } if !walk::configured(self.body, walk::ungrouped(self.body, used)) => {
                match self.tell(inputs.first()?.value)? {
                    Told::Bool(value) => Some(Told::Bool(!value)),
                    Told::Integer(_) => None,
                }
            }
            term if chooses(term) => {
                let sources = self.sources(used, &mut Vec::new())?;
                // The value of a part that is not written here is not told.
                if sources.iter().any(|source| chooses(self.term(*source))) {
                    return None;
                }
                let (first, others) = sources.split_first()?;
                let value = self.tell(*first)?;
                (others.iter())
                    .all(|other| self.tell(*other) == Some(value))
                    .then_some(value)
            }
            _ => None,
        }
    }
}

/// Whether the value of `term` is that of one of its parts: an `if`, a `switch`, a
/// block that is one expression, an index or a member read.
fn chooses(term: &Term) -> bool {
    match term {
        Term::Select { .. } => true,
        Term::Region { steps, tail } => steps.is_empty() && tail.is_some(),
        Term::Apply { head, .. } => {
            matches!(head, Head::Identity(CoreName::GetItem | CoreName::GetAttr))
        }
        _ => false,
    }
}

/// Whether `term` forms a type from others, such as `list<i64, n>` or `Tag<n>`.
fn forms_type(term: &Term) -> bool {
    matches!(
        term,
        Term::Apply {
            head: Head::Primitive(Primitive::Type(_) | Primitive::Specialize),
            ..
        }
    )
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
/// `compared` with no extra required parameters or options (GEN-6f, [`takes_with`]).
fn takes_two(program: &Program, operator: Id, id: Id, compared: Option<Shape>) -> bool {
    let declared = &program.modules[id.0].declarations[id.1];
    let Some(owner) = declared.owner else {
        return false;
    };
    let body = program.body_tree.owner(owner);
    if !takes_with(program, operator, (owner, body), &[]) {
        return false;
    }
    let takes = |parameter: &Binder| {
        let taken = parameter
            .annotation
            .and_then(|annotation| written_type(program, (owner, body), annotation));
        match (taken.map(|taken| taken.shape), compared) {
            (None, _) => true,
            (Some(taken), Some(compared)) => taken == compared,
            // GEN-7: an instance may give a collection, as it may a scalar.
            (Some(_), None) => true,
        }
    };
    let parameters = &body.declaration.parameters;
    (parameters.len() >= 2 || parameters.iter().any(|p| p.policy == Policy::Pack))
        && parameters.iter().take(2).all(takes)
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

/// OPS-12: whether a comparison declared outside core, in any view, may take
/// the collection `value` whole, and so decide without its positions.
fn may_compare_whole(program: &Program, value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Tuple(_) => collection_may_compare(program, TypeConstructor::Tuple),
        ConstantValue::List(_) => collection_may_compare(program, TypeConstructor::List),
        ConstantValue::Dict(..) => collection_may_compare(program, TypeConstructor::Dict),
        ConstantValue::Set(..) | ConstantValue::StringSet(_) => {
            collection_may_compare(program, TypeConstructor::Set)
        }
        _ => false,
    }
}

/// [`may_compare_whole`] of the collections that `constructor` makes.
fn collection_may_compare(program: &Program, constructor: TypeConstructor) -> bool {
    let compared = Some(Shape::Collection(constructor));
    comparison_operators(program, BinaryOperator::NotEqual, true).any(|operator| {
        (outside_core(program, operator).iter())
            .any(|&id| takes_two(program, operator, id, compared))
    })
}

/// OPS-2, OPS-14: whether two positions of the type `ty` may ask a comparison
/// declared outside core: by their `==`, or by the `compare_` that core's own
/// of the whole asks, also of two numbers.
fn position_may_compare(program: &Program, ty: Option<&Type>) -> bool {
    may_select(program, true, ty) || may_select(program, false, ty)
}

/// OPS-2, OPS-12: whether `==` of two lists or two tuples, one of which is
/// `value`, may ask a comparison declared outside core: one of the two whole,
/// or of a scalar or an enum member at a position, at any depth. A candidate of
/// any view counts, as for [`may_select`].
pub(super) fn positions_may_compare(program: &Program, value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Tuple(values) | ConstantValue::List(values) => {
            may_compare_whole(program, value)
                || (values.iter()).any(|value| positions_may_compare(program, value))
        }
        ConstantValue::Dict(..) => {
            may_compare_whole(program, value)
                || (value.entries()).any(|(_, value)| positions_may_compare(program, value))
        }
        ConstantValue::Set(..) | ConstantValue::StringSet(_) => may_compare_whole(program, value),
        value => match super::ordinary_type(program, value) {
            Some(ty) => position_may_compare(program, Some(&ty)),
            // An instance gives this one.
            None => super::needs_evaluation(value) && position_may_compare(program, None),
        },
    }
}

/// [`positions_may_compare`] of the type `ty`, for an operand that an
/// instance gives: its positions are not known yet.
pub(super) fn type_may_compare(program: &Program, ty: &Type) -> bool {
    match ty {
        Type::Nullable(inner) => type_may_compare(program, inner),
        Type::Tuple(types) => {
            collection_may_compare(program, TypeConstructor::Tuple)
                || types.iter().any(|ty| type_may_compare(program, ty))
        }
        Type::List { element, .. } => {
            collection_may_compare(program, TypeConstructor::List)
                || type_may_compare(program, element)
        }
        Type::Dict { value, .. } => {
            collection_may_compare(program, TypeConstructor::Dict)
                || type_may_compare(program, value)
        }
        Type::Set(_) => collection_may_compare(program, TypeConstructor::Set),
        ty => position_may_compare(program, Some(ty).filter(|ty| !super::unknown(ty))),
    }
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
