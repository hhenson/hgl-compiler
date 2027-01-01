//! An argument that has a type alone and takes another from its place: a
//! constructor that writes no generic arguments (GEN-2e) and a call whose
//! result names a generic parameter of its function (GEN-2b). Part of
//! [`super`], which asks it when candidates are tried and ranked, as the
//! symbols do beside a nullable operand.
//!
//! Such an argument keeps the type it has alone where a candidate takes
//! that, and is read again as the candidate's parameter where it does not
//! (GEN-5d), as a tuple written out is (GEN-5h, GEN-5l).

use super::exact::widening_order;
use super::{GivenOperands, Place, Specific, constructor_field_places, typed_by_place};
use crate::body::terms::{Role, Term};
use crate::declared::{agree, mentions, same_type};
use crate::hir::{self, Callee, Expr, ExprKind, Stmt};
use crate::program::Program;
use crate::program_tables::Given;
use crate::type_facts::mentions_where;
use crate::types::{
    Argument, Constant, Detail, FunctionType, GenericParameter, Scalar, Signature, Type,
};
use crate::values::fit::{arithmetic, negated, not_null, open, whole, written_place};
use crate::values::inference::given_slots;
use crate::values::operands::SourceOperands;
use crate::values::shared_packs::{is_pack, waiting_beside_place, with_written_packs};
use crate::values::unification::{bare_parameter, infer};
use crate::values::{SourceUse, Typer};
use hgl_diagnostics::Location;
use std::cell::OnceCell;

impl Typer<'_> {
    /// The type of `value`, the reading of `node` with nothing expected of
    /// it, where another place could give it another one. A block with
    /// statements is read once, for what it declares and assigns; one that
    /// holds a value alone passes its place on, as an arm of an `if` does
    /// (CTRL-10).
    pub(in crate::values) fn alone(&self, node: &SourceUse, value: &Expr) -> Option<Type> {
        (adapts(self.env.program, value) && !node.stateful_block()).then(|| value.ty.clone())
    }

    /// GEN-2e, GEN-7: [`Self::alone`] of an argument that a graph instance
    /// settled after its first reading. `None` where its place alone gives it
    /// a type, so that it is read again there.
    pub(in crate::values) fn settled_alone(
        &self,
        node: &SourceUse,
        settled: &Expr,
    ) -> Option<Type> {
        if typed_by_place(node) {
            return None;
        }
        self.alone(node, settled).filter(|ty| !open(ty))
    }

    /// GEN-7: whether a constructor or a call that takes its type from its
    /// place still has a part that the graph instance can settle. A `.member`,
    /// a `null` or an operator's call with an open result in it is none: that
    /// waits for the candidate.
    pub(in crate::values) fn still_settles(&self, value: &Expr) -> bool {
        adapts(self.env.program, value) && waiting_beside_place(self, value)
    }

    /// Whether `given` is read again to be the `ty` of its `place`: it takes
    /// its type from there, and what was read of it is no value of `ty`. A
    /// result or a `T?` it gives is read by the forms of GEN-5e instead.
    pub(in crate::values) fn read_for_place(
        &self,
        given: &Given,
        (place, ty): (Place, &Type),
        value_candidate: bool,
        constant: bool,
    ) -> bool {
        given
            .alone
            .as_ref()
            .is_some_and(|alone| same_outer(alone, ty))
            && (undecided(given)
                || !self.typed_argument_admits(
                    given,
                    place,
                    ty,
                    (false, true),
                    value_candidate,
                    constant,
                ))
    }

    /// GEN-5d, GEN-5h: whether `given` is a value of `ty`, read there. Every
    /// integer literal it holds stays an `i64` unless `widening`.
    pub(super) fn adapted_argument_admits(
        &mut self,
        given: &Given,
        ty: &Type,
        widening: bool,
        lifted: bool,
    ) -> bool {
        let Some(alone) = &given.alone else {
            return false;
        };
        same_outer(alone, ty)
            // One that can never be is not read: along a chain of calls
            // each reading would read all those inside it again.
            && !(settled(self.env.program, &given.value) && apart(alone, ty))
            && !(whole(alone) && self.awaits_probed_call(given, alone, ty))
            && self.fits_candidate_place(given, ty, widening, lifted)
    }

    /// FN-4, FN-17: whether `given`, of type `alone`, differs from `ty` where
    /// that names what a call whose role is being probed has yet to decide,
    /// and is not to be read again there. The probe reads a callback under the
    /// template as it is declared, so the `n` of `ap(fn(n) => n + ap(..., 1), 1)`
    /// is of the `T` of `ap` there.
    ///
    /// A [`settled`] value is none of that `T` in any place. One that holds an
    /// anonymous function is not read again either, as the inner `ap(..., 1)`:
    /// each level of nested callbacks would read all those inside it again
    /// (#4508). Any other is read there, as it is where the callback writes its
    /// type: the call of an operator in it can select another candidate, so the
    /// `Box<i64>` of `Box(value: pick(n))` can be a `Box<T>` (GEN-5, #4579).
    /// A parameter of the declaration being read is left to the ordinary
    /// reading (GEN-7).
    fn awaits_probed_call(&self, given: &Given, alone: &Type, ty: &Type) -> bool {
        let own = &self.env.signature.generics;
        self.selection.probing_pair_role > 0
            && differs_where(alone, ty, &|at| own.iter().all(|generic| generic.at != at))
            && (settled(self.env.program, &given.value)
                || given.node.as_ref().is_none_or(holds_callback))
    }

    /// `operand` of an `==` beside one of type `other`. TYPE-14, OPS-2: beside
    /// a `T?` it is read as the T, as a tuple written out is, where it is one
    /// when read so: `Box(value: 1)` beside a `Box<f64>?` is a `Box<f64>`.
    pub(in crate::values) fn operand_beside(&mut self, operand: Given, other: &Type) -> Given {
        let Type::Nullable(payload) = other else {
            return operand;
        };
        if operand.alone.is_none()
            || !whole(payload)
            || open(payload)
            || self.admits(other, operand.ty())
            || !self.adapted_argument_admits(&operand, payload, true, false)
        {
            return operand;
        }
        let value = self.read_source(operand.source(), Some(payload));
        Given { value, ..operand }
    }
}

/// GEN-2e, TYPE-7: whether `given` has a type alone that its parts do not say
/// all of, as the `Order<_>` of `Order(side: .buy)`. Only a reading in its place
/// tells whether it is a value of that.
pub(in crate::values) fn undecided(given: &Given) -> bool {
    given.alone.as_ref().is_some_and(|alone| !whole(alone))
}

/// GEN-5h (R3): whether `given` is a value of `ty` only with an integer literal
/// taken as an `f64`: alone it has an `i64` where `ty` has an `f64`, and that is
/// not the answer of an operator's call ([`floats_literal`]).
pub(super) fn widened(program: &Program, given: &Given, ty: &Type) -> bool {
    (given.alone.as_ref()).is_some_and(|alone| floats_literal(program, &given.value, alone, ty))
}

/// GEN-5h.2: whether an `i64` of `value`, of type `alone`, that is an `f64` in
/// `place` counts as an integer literal there. The types tell, whatever a
/// generic body's own candidate read the value as (GEN-7). One that an
/// operator's call gives does not count: in `Box(value: pick(n, 0))` the
/// operator can select a candidate that gives an `f64` there, and what is
/// written in that call is the call's own, as in
/// [`widens_an_entry`](super::literals::widens_an_entry) (#4579). Where nothing
/// tells what gives it, a literal of a callback's body say, it counts.
fn floats_literal(program: &Program, value: &Expr, alone: &Type, place: &Type) -> bool {
    if !floats(alone, place) {
        return false;
    }
    if let Some(values) = value.kind.branch_values() {
        let mut values = values.into_iter();
        return values.any(|value| floats_literal(program, value, alone, place));
    }
    // The parts of the value, each with its type alone and its place.
    let mut parts: Vec<(&Expr, Type, Type)> = Vec::new();
    let mut add = |value, alone: Option<&Type>, place: Option<&Type>| {
        if let (Some(alone), Some(place)) = (alone, place) {
            parts.push((value, alone.clone(), place.clone()));
        }
    };
    let payloads = (not_null(Some(alone)), not_null(Some(place)));
    match &value.kind {
        // EXPR-9: a dictionary written out is read as pairs or as a sequence.
        ExprKind::Pairs(_) | ExprKind::Sequence(_)
            if matches!(payloads, (Some(Type::Dict { .. }), Some(Type::Dict { .. }))) =>
        {
            if let (
                Some(Type::Dict { key, value: item }),
                Some(Type::Dict {
                    key: place_key,
                    value: place_item,
                }),
            ) = payloads
            {
                for (entry_key, entry_item) in hir::dictionary_entries(value) {
                    add(entry_key, Some(&**key), Some(&**place_key));
                    add(entry_item, Some(&**item), Some(&**place_item));
                }
            }
        }
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => {
            let fields = |ty| constructor_field_places(program, (*module, *declaration), ty);
            if let (Some(alone), Some(place)) = (fields(alone), fields(place)) {
                for argument in arguments {
                    let field = argument.parameter.unwrap_or(usize::MAX);
                    add(&argument.value, alone.get(field), place.get(field));
                }
            }
        }
        ExprKind::Call {
            callee: Callee::Function { .. },
            arguments,
            ..
        } => {
            let callback =
                |given: &hir::Argument| matches!(given.value.kind, ExprKind::StaticCallable(_));
            if arguments.iter().any(callback) {
                return true;
            }
            let places = |ty| call_places(program, value, ty).into_iter();
            for (argument, (alone, place)) in arguments.iter().zip(places(alone).zip(places(place)))
            {
                add(&argument.value, alone.as_ref(), place.as_ref());
            }
        }
        ExprKind::Tuple(entries) => {
            if let (Some(Type::Tuple(alone)), Some(Type::Tuple(place))) = payloads {
                for (index, entry) in entries.iter().enumerate() {
                    add(entry, alone.get(index), place.get(index));
                }
            }
        }
        ExprKind::Sequence(entries) => {
            if let (
                Some(Type::List { element: alone, .. } | Type::Set(alone)),
                Some(Type::List { element: place, .. } | Type::Set(place)),
            ) = payloads
            {
                for entry in entries {
                    add(entry, Some(&**alone), Some(&**place));
                }
            }
        }
        _ => {
            // Core's own arithmetic is read in the place of the whole.
            if let Some(operand) = negated(value) {
                add(operand, Some(alone), Some(place));
            } else if let Some((_, left, right)) = arithmetic(value) {
                add(left, Some(alone), Some(place));
                add(right, Some(alone), Some(place));
            } else {
                return !matches!(
                    value.kind,
                    ExprKind::Call {
                        callee: Callee::Candidate { .. }
                            | Callee::Required { .. }
                            | Callee::DeferredOperator(_)
                            | Callee::DeferredValue,
                        ..
                    }
                );
            }
        }
    }
    let mut told = false;
    let literal = parts.iter().any(|(value, alone, place)| {
        told |= floats(alone, place);
        floats_literal(program, value, alone, place)
    });
    literal || !told
}

/// Whether `alone` has an `i64` where `place` has an `f64`, at any depth.
pub(super) fn floats(alone: &Type, place: &Type) -> bool {
    match (alone, place) {
        (Type::Scalar(Scalar::I64), Type::Scalar(Scalar::F64)) => true,
        (Type::Nullable(alone), place) => floats(alone, place),
        (alone, Type::Nullable(place)) => floats(alone, place),
        _ => parts_alike(alone, place)
            .is_some_and(|parts| parts.into_iter().any(|(alone, place)| floats(alone, place))),
    }
}

/// GEN-2b, EXPR-5: whether each `i64` of `alone` that is an `f64` in `place` is
/// one in `declared` too, the type the call makes of the public parameter. A
/// part of `declared` that is not known yet, or that an instance settles
/// (GEN-7), rules nothing out.
pub(super) fn floats_as_declared(alone: &Type, place: &Type, declared: &Type) -> bool {
    let declared = not_null(Some(declared)).unwrap_or(declared);
    if matches!(
        declared,
        Type::Unknown | Type::Hole | Type::Parameter { .. } | Type::PackMember { .. }
    ) {
        return true;
    }
    match (alone, place) {
        (Type::Scalar(Scalar::I64), Type::Scalar(Scalar::F64)) => {
            *declared == Type::Scalar(Scalar::F64)
        }
        (Type::Nullable(alone), place) => floats_as_declared(alone, place, declared),
        (alone, Type::Nullable(place)) => floats_as_declared(alone, place, declared),
        _ => {
            let Some(parts) = parts_alike(alone, place) else {
                return true;
            };
            match parts_alike(place, declared) {
                Some(public) if public.len() == parts.len() => {
                    (parts.into_iter().zip(public)).all(|((alone, place), (_, declared))| {
                        floats_as_declared(alone, place, declared)
                    })
                }
                _ => !floats(alone, place),
            }
        }
    }
}

/// What the calls and callbacks of a node write of their types, which no place
/// changes. Each is told by where it stands.
pub(super) struct WrittenTypes<'n> {
    node: &'n SourceUse,
    found: OnceCell<Written>,
}

#[derive(Default)]
struct Written {
    /// The calls and constructions that write generic arguments, each with
    /// how many it writes.
    generics: Vec<(Location, usize)>,
    /// The anonymous functions: which inputs, and whether the result, have a
    /// written type.
    callbacks: Vec<(Location, Vec<bool>, bool)>,
}

impl<'n> WrittenTypes<'n> {
    pub(super) fn new(node: &'n SourceUse) -> Self {
        Self {
            node,
            found: OnceCell::new(),
        }
    }

    fn read(&self) -> &Written {
        self.found.get_or_init(|| {
            let mut found = Written::default();
            self.node.visit(|part| {
                let inputs = part.view().inputs().iter();
                let count = inputs.filter(|input| input.role == Role::Generic).count();
                if count > 0 {
                    found.generics.push((part.at(), count));
                }
                if let Term::Lambda { params, result, .. } = part.term() {
                    let inputs = params.iter().map(|input| input.annotation.is_some());
                    let callback = (part.at(), inputs.collect(), result.is_some());
                    found.callbacks.push(callback);
                }
                true
            });
            found
        })
    }

    /// How many generic arguments the call or construction at `at` writes.
    fn generics(&self, at: Location) -> usize {
        let mut generics = self.read().generics.iter();
        generics.find(|own| own.0 == at).map_or(0, |own| own.1)
    }

    /// The types of `template`, a callback's parameter, that `callback` decides
    /// in every place (FN-17): of the inputs it writes a type for, and of its
    /// result where that is written or is one of those inputs.
    fn decided_by<'t>(
        &self,
        program: &Program,
        template: &'t FunctionType,
        callback: &Callee,
    ) -> Vec<&'t Type> {
        let (inputs, result) = match callback {
            Callee::Anonymous(function) => {
                let callbacks = &self.read().callbacks;
                let Some((_, inputs, result)) = callbacks.iter().find(|own| own.0 == function.at)
                else {
                    return Vec::new();
                };
                let given = match function.body.statements.as_slice() {
                    [Stmt::Return { value, .. }] => value.as_ref(),
                    [Stmt::Expr(value)] => Some(value),
                    _ => None,
                };
                let given = given.is_some_and(|value| match value.kind {
                    ExprKind::Local(local) => inputs.get(local).copied().unwrap_or(false),
                    _ => false,
                });
                (inputs.clone(), *result || given)
            }
            Callee::Function {
                module,
                declaration,
                ..
            } => match program.modules[*module].details.get(*declaration) {
                Some(Detail::Callable(own)) => {
                    let generics: Vec<_> = own.generics.iter().map(|own| own.at).collect();
                    let inputs = own.parameters.iter().filter(|input| !input.configuration);
                    let result = own.result.as_ref();
                    (
                        inputs.map(|own| !mentions(&own.ty, &generics)).collect(),
                        result.is_some_and(|result| !mentions(result, &generics)),
                    )
                }
                _ => return Vec::new(),
            },
            _ => return Vec::new(),
        };
        (template.ordinary_parameters().zip(inputs))
            .filter_map(|(place, written)| written.then_some(place.ty()))
            .chain(template.result.as_ref().filter(|_| result))
            .collect()
    }
}

/// The arguments of `value`, a construction or a function's call, whose
/// literals its place can widen (GEN-5h.2): the type declared for each names a
/// generic parameter that the place reaches. The literal of `scale: f64` is an
/// `f64` in every place, and those of a call that gives a `bool` whatever its
/// arguments are widened by that call alone: both are left out. So is one whose
/// generic parameters the call writes (GEN-8): the `1` of `make_pair<i64>(1, 2)`,
/// and not the `2`. Each comes with its index.
pub(super) fn placed_arguments<'e>(
    program: &Program,
    written: &WrittenTypes<'_>,
    value: &'e Expr,
) -> impl Iterator<Item = (usize, &'e Expr)> {
    let parts = generic_parts(program, value);
    parts.into_iter().flat_map(|parts| {
        let own = parts.reached(program, written, written.generics(value.at));
        parts
            .arguments
            .iter()
            .enumerate()
            .filter(move |(_, argument)| {
                parts
                    .place(argument)
                    .is_some_and(|place| mentions(place, &own))
            })
            .map(|(index, argument)| (index, &argument.value))
    })
}

/// A construction or a function's call, beside what its callee declares.
struct GenericParts<'p, 'e> {
    generics: &'p [GenericParameter],
    /// The callee's signature; `None` for a construction, which writes all of
    /// its generic arguments or none (GEN-8).
    signature: Option<&'p Signature>,
    /// What a call gives; `None` for a construction.
    result: Option<&'p Type>,
    /// The declared type of each parameter or field.
    places: Vec<&'p Type>,
    arguments: &'e [hir::Argument],
}

impl<'p> GenericParts<'p, '_> {
    /// The generic parameters that the type of the whole names.
    fn decided(&self) -> Vec<Location> {
        self.generics
            .iter()
            .map(|own| own.at)
            .filter(|at| self.result.is_none_or(|result| mentions(result, &[*at])))
            .collect()
    }

    /// The generic parameters that `count` written arguments give (GEN-8): those
    /// of [`given_slots`] for a call, and every one of a construction's.
    fn given(&self, count: usize) -> Vec<Location> {
        if count == 0 {
            return Vec::new();
        }
        let Some(signature) = self.signature else {
            return self.generics.iter().map(|own| own.at).collect();
        };
        let slots = given_slots(signature, count).into_iter();
        slots.map(|slot| self.generics[slot].at).collect()
    }

    /// The generic parameters that the type of the whole can decide: those it
    /// names, and those a callback leads to from them, the `A` of
    /// `apply<A, B>(f: const fn(A) -> B, a: A) -> B`. One that a callback given
    /// here decides by what it writes is none: the `A` of `fn(x: f64) => x`. Nor
    /// is one that the `count` generic arguments written here give.
    fn reached(
        &self,
        program: &Program,
        written: &WrittenTypes<'_>,
        count: usize,
    ) -> Vec<Location> {
        let given = self.given(count);
        let decided: Vec<_> = (self.arguments.iter())
            .filter_map(
                |argument| match (self.place(argument)?, &argument.value.kind) {
                    (Type::Function(template), ExprKind::StaticCallable(callback)) => {
                        Some(written.decided_by(program, template, callback))
                    }
                    _ => None,
                },
            )
            .flatten()
            .collect();
        let open =
            |at: &Location| !given.contains(at) && !decided.iter().any(|ty| mentions(ty, &[*at]));
        let mut reached: Vec<_> = self.decided().into_iter().filter(open).collect();
        loop {
            let led = (self.places.iter())
                .filter(|place| matches!(place, Type::Function(_)) && mentions(place, &reached));
            let more: Vec<_> = (self.generics.iter().map(|own| own.at))
                .filter(|at| !reached.contains(at) && open(at))
                .filter(|at| led.clone().any(|place| mentions(place, &[*at])))
                .collect();
            if more.is_empty() {
                return reached;
            }
            reached.extend(more);
        }
    }

    fn place(&self, argument: &hir::Argument) -> Option<&'p Type> {
        self.places.get(argument.parameter?).copied()
    }
}

fn generic_parts<'p, 'e>(program: &'p Program, value: &'e Expr) -> Option<GenericParts<'p, 'e>> {
    let declared =
        |module: usize, declaration: usize| program.modules[module].details.get(declaration);
    match &value.kind {
        ExprKind::Construct {
            module,
            declaration,
            arguments,
            ..
        } => match declared(*module, *declaration) {
            Some(Detail::Struct(own)) => Some(GenericParts {
                generics: &own.generics,
                signature: None,
                result: None,
                places: own.members.iter().map(|member| &member.ty).collect(),
                arguments,
            }),
            _ => None,
        },
        ExprKind::Call {
            callee:
                Callee::Function {
                    module,
                    declaration,
                    ..
                },
            arguments,
            ..
        } => match declared(*module, *declaration) {
            Some(Detail::Callable(own)) => Some(GenericParts {
                generics: &own.generics,
                signature: Some(own),
                result: Some(own.result.as_ref()?),
                places: own.parameters.iter().map(|own| &own.ty).collect(),
                arguments,
            }),
            _ => None,
        },
        _ => None,
    }
}

/// GEN-2b: the type that the place `ty` of `value`, a function's call, gives
/// each of its arguments through the function's result. `None` for one whose
/// type the result does not say.
pub(super) fn call_places(program: &Program, value: &Expr, ty: &Type) -> Vec<Option<Type>> {
    let Some(parts) = generic_parts(program, value) else {
        return Vec::new();
    };
    parts
        .result_bindings(ty)
        .map_or_else(Vec::new, |found| parts.written_places(&found))
}

/// GEN-5h.4: the result places may differ only through written arguments.
/// A result-only generic and every omitted parameter must agree throughout.
pub(super) fn literal_call_places(
    program: &Program,
    value: &Expr,
    types: &[&Type],
) -> Option<Vec<Vec<Option<Type>>>> {
    let parts = generic_parts(program, value)?;
    let readings: Option<Vec<_>> = types.iter().map(|ty| parts.result_bindings(ty)).collect();
    let readings = readings?;
    for (index, generic) in parts.generics.iter().enumerate() {
        if readings
            .iter()
            .all(|found| found[index] == readings[0][index])
        {
            continue;
        }
        let mut written = false;
        for (slot, place) in parts.places.iter().enumerate() {
            if mentions(place, &[generic.at]) {
                if !parts
                    .arguments
                    .iter()
                    .any(|arg| arg.parameter == Some(slot))
                {
                    return None;
                }
                written = true;
            }
        }
        if !written {
            return None;
        }
    }
    Some(
        readings
            .iter()
            .map(|found| parts.written_places(found))
            .collect(),
    )
}

impl GenericParts<'_, '_> {
    /// GEN-2b: infer the function's generic arguments from the expected result.
    fn result_bindings(&self, ty: &Type) -> Option<Vec<Option<Argument>>> {
        result_bindings(self.result?, ty, self.generics)
    }

    /// Apply the inferred bindings in the order the arguments were written.
    fn written_places(&self, found: &[Option<Argument>]) -> Vec<Option<Type>> {
        let (generics, arguments, places) = (self.generics, self.arguments, &self.places);
        let Bound { map, packs, open } = Bound::new(generics, found);
        (arguments.iter().enumerate())
            .map(|(index, argument)| {
                let slot = argument.parameter?;
                let place = *places.get(slot)?;
                if mentions(place, &open) {
                    return None;
                }
                let Some(pack) =
                    bare_parameter(place, generics).filter(|at| is_pack(&generics[*at]))
                else {
                    return Some(with_written_packs(place, &map, &packs));
                };
                // FN-8: each entry of a pack has the type at its position.
                let before = arguments[..index].iter();
                let position = before.filter(|other| other.parameter == Some(slot)).count();
                let (_, types) = packs.iter().find(|(at, _)| *at == generics[pack].at)?;
                types.get(position).cloned()
            })
            .collect()
    }
}

/// Generic arguments that were inferred, as a substitution takes them.
struct Bound<'f> {
    map: Vec<(Location, &'f Argument)>,
    /// The types of each pack.
    packs: Vec<(Location, Vec<Type>)>,
    /// The parameters that nothing gave an argument.
    open: Vec<Location>,
}

impl<'f> Bound<'f> {
    fn new(generics: &[GenericParameter], found: &'f [Option<Argument>]) -> Self {
        let (mut map, mut packs, mut open) = (Vec::new(), Vec::new(), Vec::new());
        for (generic, found) in generics.iter().zip(found) {
            match found {
                Some(Argument::Type(Type::Tuple(types))) if is_pack(generic) => {
                    packs.push((generic.at, types.clone()));
                }
                Some(found) if !is_pack(generic) => map.push((generic.at, found)),
                _ => open.push(generic.at),
            }
        }
        Self { map, packs, open }
    }
}

/// GEN-2b: the generic arguments that the place `ty` gives a function declared
/// to give `result`. TYPE-16: a delta, or whatever its place asks for, is what
/// `ty` is, and anything else the value that a delta there takes.
///
/// ERR-15: a result is given whole where the place is one, or is a delta that
/// takes this one. Otherwise its value is read there.
fn result_bindings(
    result: &Type,
    ty: &Type,
    generics: &[GenericParameter],
) -> Option<Vec<Option<Argument>>> {
    let own = not_null(Some(ty))?;
    let taken = written_place(own);
    // What `given` binds at `place`, and whether it can then be of that type.
    let at = |given: &Type, place: &Type| {
        let mut found = vec![None; generics.len()];
        infer(given, place, generics, &mut found);
        let bound = Bound::new(generics, &found);
        let given = with_written_packs(given, &bound.map, &bound.packs);
        let fits = same_type(&given, place) != Some(false);
        (found, fits)
    };
    let value = |given: &Type| match given {
        Type::Delta(_) | Type::Parameter { .. } => at(given, own),
        _ => at(given, &taken),
    };
    let result = not_null(Some(result))?;
    let Type::Result { value: success, .. } = result else {
        return Some(value(result).0);
    };
    let read = value(not_null(Some(success))?);
    if !matches!(taken, Type::Result { .. }) {
        return Some(read.0);
    }
    let whole = at(result, &taken);
    let reads = !matches!(own, Type::Result { .. }) && !whole.1 && read.1;
    Some(if reads { read.0 } else { whole.0 })
}

/// Whether `value`, read with nothing expected of it, takes generic
/// arguments from its place. A block does, when its value does; an `if`,
/// when a branch does (CTRL-10).
pub(super) fn adapts(program: &Program, value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Construct { infer_types, .. } => *infer_types,
        ExprKind::Call { .. } => {
            generic_parts(program, value).is_some_and(|parts| !parts.decided().is_empty())
        }
        kind => kind
            .branch_values()
            .is_some_and(|values| values.into_iter().any(|value| adapts(program, value))),
    }
}

/// Whether no place changes what decides the type of `value`, but for an
/// integer literal taken as an `f64`: a local, a constant, a field, a
/// number, or a construction or a call that such values decide. False where
/// that is not known: an operator's call or a default can answer otherwise
/// in another place.
fn settled(program: &Program, value: &Expr) -> bool {
    if matches!(
        value.kind,
        ExprKind::Local(_)
            | ExprKind::Narrowed(_)
            | ExprKind::Constant { .. }
            | ExprKind::Field { .. }
            | ExprKind::Literal(hir::Value::Int(_) | hir::Value::Float(_) | hir::Value::Bool(_))
    ) {
        return true;
    }
    let Some(parts) = generic_parts(program, value) else {
        return false;
    };
    let given = |at| {
        (parts.arguments.iter()).any(|argument| {
            parts
                .place(argument)
                .is_some_and(|place| mentions(place, &[at]))
        })
    };
    parts.decided().into_iter().all(given)
        && (parts.arguments.iter()).all(|argument| settled(program, &argument.value))
}

/// Whether an anonymous function is written anywhere in `node` (FN-14).
fn holds_callback(node: &SourceUse) -> bool {
    let mut found = false;
    node.visit(|part| {
        found |= part.lambda();
        !found
    });
    found
}

/// Whether both are a result, both a `T?`, or neither is either.
fn same_outer(alone: &Type, place: &Type) -> bool {
    let read = |ty: &Type| matches!(ty, Type::Nullable(_) | Type::Result { .. });
    !read(alone) || std::mem::discriminant(alone) == std::mem::discriminant(place)
}

/// The parts of two types written alike, in order. `None` where they are not
/// alike, or have no parts.
fn parts_alike<'t>(alone: &'t Type, place: &'t Type) -> Option<Vec<(&'t Type, &'t Type)>> {
    match (alone, place) {
        (Type::Tuple(alone), Type::Tuple(place)) if alone.len() == place.len() => {
            Some(alone.iter().zip(place).collect())
        }
        // EXPR-9: a sequence written out is a `list` alone and a `set` where one
        // is expected.
        (
            Type::List { element: alone, .. } | Type::Set(alone),
            Type::List { element: place, .. } | Type::Set(place),
        )
        | (Type::Nullable(alone), Type::Nullable(place)) => Some(vec![(alone, place)]),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: place_key,
                value: place_value,
            },
        ) => Some(vec![(key, place_key), (value, place_value)]),
        (
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            },
            Type::Named {
                module: place_module,
                declaration: place_declaration,
                arguments: place_arguments,
                widths: place_widths,
                ..
            },
        ) if (module, declaration) == (place_module, place_declaration)
            // GEN-10d: with another split, an argument is another pack's.
            && widths == place_widths
            && arguments.len() == place_arguments.len() =>
        {
            let mut parts = Vec::new();
            for pair in arguments.iter().zip(place_arguments) {
                match pair {
                    (Argument::Type(alone), Argument::Type(place)) => parts.push((alone, place)),
                    (alone, place) if alone == place => {}
                    _ => return None,
                }
            }
            Some(parts)
        }
        _ => None,
    }
}

/// Whether a [`settled`] value of type `alone` is none of `place` however it
/// is read: somewhere one has a `bool`, an `i64`, an `f64` or a `str` where
/// the other has another of them. An `i64` may be a literal, an `f64` there.
fn apart(alone: &Type, place: &Type) -> bool {
    let plain = |scalar: &Scalar| {
        matches!(
            scalar,
            Scalar::Bool | Scalar::I64 | Scalar::F64 | Scalar::Str
        )
    };
    match (alone, place) {
        (Type::Nullable(alone), place) => apart(alone, place),
        (alone, Type::Nullable(place)) => apart(alone, place),
        (Type::Scalar(alone), Type::Scalar(place)) => {
            alone != place
                && plain(alone)
                && plain(place)
                && (alone, place) != (&Scalar::I64, &Scalar::F64)
        }
        _ => parts_alike(alone, place)
            .is_some_and(|parts| parts.into_iter().any(|(alone, place)| apart(alone, place))),
    }
}

/// Whether a part of `place` that is not the same in `alone` names a parameter
/// that `named` holds of. The `T` that a `Pair<T, i64>` and a `Pair<T, f64>`
/// share is no such part: only the literal beside it is read otherwise there.
fn differs_where(alone: &Type, place: &Type, named: &dyn Fn(Location) -> bool) -> bool {
    if agree(alone, place) {
        return false;
    }
    let part = |alone: &Type, place: &Type| differs_where(alone, place, named);
    let constant =
        |alone: &Constant, place: &Constant| alone != place && place.value.names_where(named);
    match (alone, place) {
        (Type::Nullable(alone), Type::Nullable(place))
        | (Type::Atomic(alone), Type::Atomic(place))
        | (Type::Delta(alone), Type::Delta(place)) => part(alone, place),
        (
            Type::Result { value, error },
            Type::Result {
                value: place_value,
                error: place_error,
            },
        ) => part(value, place_value) || part(error, place_error),
        (Type::Nullable(alone), place) => part(alone, place),
        // A plain value stands in each of these as what it holds.
        (alone, Type::Nullable(place) | Type::Atomic(place) | Type::Delta(place))
        | (alone, Type::Result { value: place, .. }) => part(alone, place),
        (
            Type::List { element, size },
            Type::List {
                element: place_element,
                size: Some(place_size),
            },
        ) => {
            let sizes = match size {
                Some(size) => constant(size, place_size),
                None => place_size.value.names_where(named),
            };
            sizes || part(element, place_element)
        }
        (
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            },
            Type::Named {
                module: place_module,
                declaration: place_declaration,
                arguments: place_arguments,
                widths: place_widths,
                ..
            },
        ) => {
            if (module, declaration, widths) == (place_module, place_declaration, place_widths)
                && arguments.len() == place_arguments.len()
            {
                let mut pairs = arguments.iter().zip(place_arguments);
                return pairs.any(|pair| match pair {
                    (Argument::Type(alone), Argument::Type(place)) => part(alone, place),
                    (Argument::Constant(alone), Argument::Constant(place)) => {
                        constant(alone, place)
                    }
                    _ => false,
                });
            }
            // A parent orders its arguments in its own way, so only a
            // parameter that `alone` does not name is known to differ.
            mentions_where(place, &|at| named(at) && !mentions(alone, &[at]))
        }
        _ => match parts_alike(alone, place) {
            Some(parts) => parts.into_iter().any(|(alone, place)| part(alone, place)),
            None => mentions_where(place, named),
        },
    }
}

/// GEN-5l (R5): whether an argument of type `alone`, read again as `place`,
/// is widened there. Its integer literals taken as `f64` are no widening:
/// R3 has settled those. `None` where `alone` is not known.
pub(super) fn adapted_widening(alone: &Type, place: &Type) -> Option<bool> {
    (whole(alone) && same_outer(alone, place)).then(|| !literals_alone(alone, place))
}

/// GEN-5l.2, GEN-5e.3: which of two places takes each part of a value of type
/// `alone` as it is where the other widens it. Two that each widen another
/// part are not ordered.
pub(super) fn alone_match<'t>(alone: &'t Type, left: &'t Type, right: &'t Type) -> Specific {
    let payload = |ty: &'t Type| not_null(Some(ty)).unwrap_or(ty);
    let parts = |place: &'t Type| parts_alike(payload(alone), payload(place));
    let (Some(lefts), Some(rights)) = (parts(left), parts(right)) else {
        return Specific::Same;
    };
    (lefts.into_iter().zip(rights)).fold(Specific::Same, |order, ((alone, left), (_, right))| {
        let widens = |place| adapted_widening(alone, place);
        order
            .and(widening_order(widens(left), widens(right)))
            .and(alone_match(alone, left, right))
    })
}

/// Whether a value of type `alone` is one of `place` by its integer literals
/// taken as `f64`, and in no other way.
fn literals_alone(alone: &Type, place: &Type) -> bool {
    agree(alone, place)
        || matches!(
            (alone, place),
            (Type::Scalar(Scalar::I64), Type::Scalar(Scalar::F64))
        )
        || parts_alike(alone, place).is_some_and(|parts| {
            (parts.into_iter()).all(|(alone, place)| literals_alone(alone, place))
        })
}

#[cfg(test)]
mod tests {
    use hgl_source::{SourceMap, Span};

    use super::*;
    use crate::types::{ConstantValue, GenericKind, NamedKind};

    /// FN-4, GEN-5h: only a part that differs keeps an argument from being read
    /// again while a role is probed, whether a type or a constant is awaited.
    #[test]
    fn an_awaited_parameter_counts_where_the_types_differ() {
        let file = SourceMap::new()
            .add("m.hgl", "T N")
            .expect("a short source is taken");
        let at = |start| Location::new(file, Span::new(start, start + 1));
        let (integer, float) = (|| Type::Scalar(Scalar::I64), || Type::Scalar(Scalar::F64));
        let awaited = || Type::Parameter {
            name: "T".to_string(),
            at: at(0),
        };
        let named = |declaration, arguments: [Type; 2]| Type::Named {
            widths: None,
            name: "Pair".to_string(),
            module: 0,
            declaration,
            arguments: arguments.map(Argument::Type).into(),
            kind: NamedKind::Struct,
        };
        let pair = |first, second| named(0, [first, second]);
        let list = |value| Type::List {
            element: Box::new(integer()),
            size: Some(Constant {
                text: String::new(),
                value,
            }),
        };
        let size = || ConstantValue::Parameter {
            name: "N".to_string(),
            at: at(2),
        };
        for (alone, place, expected) in [
            (integer(), awaited(), true),
            (integer(), Type::Nullable(Box::new(awaited())), true),
            (pair(awaited(), integer()), pair(awaited(), float()), false),
            (
                pair(awaited(), integer()),
                Type::Atomic(Box::new(pair(awaited(), float()))),
                false,
            ),
            (pair(awaited(), integer()), pair(awaited(), awaited()), true),
            (
                pair(awaited(), integer()),
                named(1, [float(), awaited()]),
                false,
            ),
            (
                pair(integer(), integer()),
                named(1, [float(), awaited()]),
                true,
            ),
            (list(ConstantValue::Int(2)), list(size()), true),
            (list(size()), list(size()), false),
        ] {
            assert_eq!(
                differs_where(&alone, &place, &|_| true),
                expected,
                "{alone} at {place}"
            );
            assert!(!differs_where(&alone, &place, &|_| false));
        }
    }

    /// ERR-15, TYPE-16: a result is given whole to a delta that takes it, and
    /// is read for its value where only that fits.
    #[test]
    fn a_result_at_a_delta_is_whole_or_read_for_its_value() {
        let file = SourceMap::new()
            .add("m.hgl", "A B")
            .expect("a short source is taken");
        let at = |start| Location::new(file, Span::new(start, start + 1));
        let generics = [("A", 0), ("B", 2)].map(|(name, start)| GenericParameter {
            name: name.to_string(),
            at: at(start),
            kind: GenericKind::Type,
            inferred_list_size: false,
            stated_types: None,
            result_only: false,
            keyed_by_name: false,
        });
        let [a, b] = [0, 1].map(|index: usize| Type::Parameter {
            name: generics[index].name.clone(),
            at: generics[index].at,
        });
        let (float, integer) = (Type::Scalar(Scalar::F64), Type::Scalar(Scalar::I64));
        let (error, text) = (Type::Error, Type::Scalar(Scalar::Str));
        let open = Type::Tuple(vec![a.clone(), b]);
        let pair = Type::Tuple(vec![float.clone(), integer.clone()]);
        let result = |value: &Type, error: &Type| Type::Result {
            value: Box::new(value.clone()),
            error: Box::new(error.clone()),
        };
        let delta = |of: &Type| Type::Delta(Box::new(of.clone()));
        let change = |of: &Type| delta(&Type::Nullable(Box::new(of.clone())));
        // The delta of a result, whose value is a delta too.
        let nested = |tuple: &Type| change(&result(&delta(tuple), &error));
        let place = change(&result(&pair, &error));
        let both = [Some(&float), Some(&integer)];
        for (given, place, expected) in [
            // The whole result is what the delta takes.
            (result(&a, &error), &place, [Some(&pair), None]),
            (result(&open, &error), &place, both),
            (
                result(&delta(&open), &error),
                &change(&result(&delta(&pair), &error)),
                both,
            ),
            // Another error leaves only the value, which is the delta.
            (result(&a, &text), &place, [Some(&place), None]),
            // The value is the delta itself, though the errors are the same.
            (
                result(&change(&result(&open, &error)), &error),
                &place,
                both,
            ),
            (result(&nested(&open), &error), &nested(&pair), both),
            // A delta of no result takes only the value.
            (
                result(&a, &error),
                &change(&pair),
                [Some(&change(&pair)), None],
            ),
            (
                result(&a, &error),
                &result(&pair, &error),
                [Some(&pair), None],
            ),
        ] {
            let found = result_bindings(&given, place, &generics);
            let expected = expected.map(|ty| ty.cloned().map(Argument::Type));
            assert_eq!(found, Some(expected.to_vec()), "{given} at {place}");
        }
    }
}
