//! A field of a constant and an entry at a constant index of one, read
//! as the constant it is: `settings.width`, `TABLE[1]`, `limits["a"]`
//! (part of the constant reader, layer 5).
//!
//! FN-1 admits "a field of, or an entry at a constant index of, a
//! constant, a generic value parameter" in a constant expression, and
//! GEN-19a has such a read stand in one.
//!
//! A named struct may have no computed value here, as may a
//! dictionary with an entry that has none: the constant is held by its name. A read of one is
//! worked out from what the constant's declaration writes. It goes from
//! the constant the read names to its expression, takes the argument, the
//! default or the entry the read selects, and so on through each name and
//! read it meets there. What it comes to is then read as a value of the
//! type its field or entry is declared with (EXPR-5).
//!
//! A part of a generic value parameter is held as the read it is
//! ([`ConstantValue::Field`], [`ConstantValue::Entry`]) until the
//! parameter is given a value, and so is one of a constant that a call
//! computes, which has no value here. The octets of a `bytes` are worked
//! out where it is core's `convert` of a constant `str`, or such joined
//! with `+` ([`octets`]).
//!
//! An operand of a `requires` may also read an entry of a list or a tuple
//! written in place ([`entry_of_literal`]).

use crate::constant::ConstantSubstitution;
use easy_ext::ext;
use std::cell::{LazyCell, OnceCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use hgl_diagnostics::Location;
use hgl_source::FileId;

use super::computed::{Chosen, chosen, failure};
use super::{
    At, Comparison, ConstantValue, Constants, DeclarationKind, Fault, Keyed, Repeated, Scope,
    Typed, bound, fit, fits, module_constant, name, names_constant_of, operand, value,
    written_inputs, written_type,
};
use crate::body::terms::{
    Aggregate, Binder, CoreName, Head, Input, Literal, Match, NameKey, Operand, Policy, Primitive,
    Role, TypeConstructor,
};
use crate::body::walk::{self, own};
use crate::body::{OwnerId, Slot, Term, Use, WrittenForm};
use crate::constant_terms::{
    Form, constant_expression, constant_type, default_of, generic_forms, type_input, type_parts,
};
use crate::hir::BinaryOperator;
use crate::octets::Octets;
use crate::program::{Binding, LocalKind, Program};
use crate::substitution::{same_type, substitute_within};
use crate::type_facts::{
    StructArguments, held_value, held_value_as, plain_value_type, symbolic, temporal_type,
};
use crate::types::{
    Argument, Constant, Detail, NamedKind, ProjectionType, Scalar, ScalarProperty, Type,
};

/// How deep one part's reading may lead to another's through the
/// defaults of structs. The parts a constant's own expression reads are
/// worked out with it, before a constant that names it, so a chain of
/// constants does not count.
const DEPTH: usize = 64;

/// One step from a constant to a part of it.
#[derive(Debug, Clone)]
enum Step {
    /// `.width`
    Field(String),
    /// `[1]`, `["a"]`: the index or key, fitted when its place is known.
    Entry(Box<Typed>),
}

impl Step {
    fn project(&self, base: &ConstantValue, projection: ProjectionType) -> ConstantValue {
        match self {
            Self::Field(name) => ConstantValue::field_of(base, name, projection),
            Self::Entry(key) => ConstantValue::entry_of(base, &key.value, projection),
        }
    }

    /// True where the evaluation of its index or key fails, and so the
    /// read that takes it (ERR-9).
    fn fails(&self) -> bool {
        matches!(self, Step::Entry(key) if key.failed)
    }
}

/// EXPR-7, TYPE-14: what a read of a part of the type `ty` is known to be
/// while it is held.
fn projection_of(ty: &Type) -> ProjectionType {
    ProjectionType {
        nullable: matches!(ty, Type::Nullable(_)),
        boxed: ty.is_any_box(),
        dictionary: None,
    }
}

/// LEX-12: `read`, a part of a base, with whether its evaluation needs the
/// offset that an index (`keys`) or the base needs. A known part can settle
/// independently. An unresolved projection still needs its base's offset.
fn projected(mut read: Typed, (keys, base): (bool, bool)) -> Typed {
    read.needs_offset |= keys || base && !super::worked_out(&read.value);
    read
}

/// The read `held` of a part of the type `ty`, which is no constant where it
/// has no value.
fn held_read(held: ConstantValue, ty: Type, offsets: (bool, bool)) -> Result<Typed, Fault> {
    match held {
        ConstantValue::Unevaluated => Err(Fault::NotConstant),
        held => Ok(projected(Typed::of(held, Some(ty)), offsets)),
    }
}

/// An expression a declaration or a constructor writes, and its file.
type Placed<'b> = (At<'b>, FileId);

/// What a type or a constructor gives the generic parameters of the struct
/// it names.
type Given<'b> = Rc<Vec<Supplied<'b>>>;

/// What one generic parameter of a struct is given.
struct Supplied<'b> {
    /// Where the parameter is declared.
    at: Location,
    /// What is written for it.
    source: Place<'b>,
    /// The type a generic value parameter is declared with.
    annotation: Option<Place<'b>>,
    /// The type and the value of a generic value parameter, worked out the
    /// first time an expression asks for them. `None` where they are not
    /// known.
    value: OnceCell<Option<(Type, Argument)>>,
}

impl<'b> Supplied<'b> {
    /// What the parameter is given: a type or a value, where it is known.
    fn argument(&self, scope: &Scope<'b>) -> Option<Argument> {
        match self.annotation {
            Some(_) => Some(self.written_constant(scope)?.1.clone()),
            None => place_type(&self.source, scope).map(Argument::Type),
        }
    }

    /// The value given to a generic value parameter, of the type it is
    /// declared with (GEN-8).
    fn constant(&self, scope: &Scope<'b>) -> Option<&(Type, Argument)> {
        let held = self.written_constant(scope)?;
        match &held.1 {
            Argument::Constant(given) if symbolic(&given.value) => None,
            _ => Some(held),
        }
    }

    /// GEN-8: keep a parameter such as C in list<Amount<C>> until
    /// substitution. Only a projection needs its value immediately.
    fn written_constant(&self, scope: &Scope<'b>) -> Option<&(Type, Argument)> {
        self.value
            .get_or_init(|| {
                let ty = place_type(self.annotation.as_ref()?, scope)?;
                if names_parameter(&ty) {
                    return None;
                }
                let plain = plain_scope(scope.program, self.source.file, scope.constants);
                let read = with_supplied(&self.source.given, &plain, |values| {
                    value(self.source.at, Some(&ty), values)
                        .and_then(|read| fit(read, Some(&ty), scope.program))
                })
                .ok()?;
                if matches!(read, ConstantValue::Unevaluated) {
                    return None;
                }
                let given = Argument::Constant(Constant {
                    text: String::new(),
                    value: read,
                });
                Some((ty, given))
            })
            .as_ref()
    }
}

/// The scope of an expression that names no generic parameter that is given.
pub(super) fn plain_scope<'s>(
    program: &'s Program,
    file: FileId,
    constants: &'s Constants,
) -> Scope<'s> {
    fn none(_: Location) -> Option<Type> {
        None
    }
    Scope {
        program,
        file,
        parameter: &none,
        arguments: &[],
        type_packs: &[],
        present: &[],
        constants,
    }
}

/// Runs `read` in `scope`, a [`plain_scope`], with each generic value
/// parameter that `given` gives a known value in place.
fn with_supplied<'s, R>(
    given: &Given<'s>,
    scope: &Scope<'s>,
    read: impl FnOnce(&Scope<'_>) -> R,
) -> R {
    let known: Vec<(Location, &(Type, Argument))> = given
        .iter()
        .filter_map(|one| Some((one.at, one.constant(scope)?)))
        .collect();
    if known.is_empty() {
        return read(scope);
    }
    let arguments: Vec<(Location, &Argument)> =
        known.iter().map(|(at, (_, value))| (*at, value)).collect();
    let parameter = |at: Location| {
        known
            .iter()
            .find(|(declared, _)| *declared == at)
            .map(|(_, (ty, _))| ty.clone())
    };
    read(&Scope {
        parameter: &parameter,
        arguments: &arguments,
        ..*scope
    })
}

/// The written type of a constant, a field or an entry.
#[derive(Clone)]
struct Place<'b> {
    /// The type.
    at: At<'b>,
    /// The file it is written in.
    file: FileId,
    /// What the type it was reached through gives the generic parameters
    /// of the struct it is written in, each by its declaration: the
    /// `f64` of `Box<f64>` for the `T` of `struct Box<T> { value: T }`.
    given: Given<'b>,
}

impl<'b> Place<'b> {
    fn new(at: At<'b>, file: FileId) -> Self {
        Place {
            at,
            file,
            given: Rc::default(),
        }
    }

    /// Another type written beside it.
    fn to(&self, used: Use) -> Self {
        Place {
            at: self.at.to(used),
            ..self.clone()
        }
    }

    /// The type itself, where it is a generic parameter given one.
    fn resolved(mut self, scope: &Scope<'b>) -> Self {
        self.at = self.at.own();
        while let Some(Binding::Local { at: declared, .. }) =
            scope.program.binding_of(self.at.owner, self.at.used)
            && let Some(given) = self.given.iter().find(|given| given.at == *declared)
        {
            self = given.source.clone();
            self.at = self.at.own();
        }
        self
    }

    /// TYPE-9: the type of the value read from a place of this type: of an
    /// `atomic<T>`, its T.
    fn held(self, scope: &Scope<'b>) -> Self {
        let mut place = self.resolved(scope);
        while place.at.form() == WrittenForm::AtomicType
            && let Some(payload) = type_input(place.at.body, place.at.used)
        {
            place = place.to(payload).resolved(scope);
        }
        place
    }

    /// The struct this type names, and what it gives the struct's generic
    /// parameters. Nothing is told of those where one is a pack, or where
    /// the type leaves them out.
    fn structure(&self, program: &'b Program) -> Option<((usize, usize), Given<'b>)> {
        let of = struct_of(self.at, program)?;
        Some((of, self.supplied(of, program)))
    }

    /// What the generic arguments written here, in a type or before a
    /// constructor's arguments, give the parameters of the struct `of`.
    /// Empty where one is a pack, or where they are left out.
    fn supplied(&self, of: (usize, usize), program: &'b Program) -> Given<'b> {
        let Term::Apply { inputs, .. } = self.at.term() else {
            return Rc::default();
        };
        let written: Vec<Use> = inputs
            .iter()
            .filter(|input| input.role == Role::Generic)
            .map(|input| input.value)
            .collect();
        let Some((body, file)) = body_of_declaration(program, of) else {
            return Rc::default();
        };
        let forms = generic_forms(body.body);
        if forms.len() != written.len()
            || forms
                .iter()
                .any(|(_, _, form)| matches!(form, Form::Pack(..)))
        {
            return Rc::default();
        }
        let given = forms
            .into_iter()
            .zip(written)
            .map(|((binder, name, _), written)| Supplied {
                at: Location::new(file, name.span),
                source: self.to(written),
                annotation: crate::constant_terms::written_type(body.body, binder.annotation)
                    .map(|annotation| Place::new(body.to(annotation), file)),
                value: OnceCell::new(),
            })
            .collect();
        Rc::new(given)
    }
}

/// True for `base.member` and `base[key]`.
fn reads_a_part(at: At) -> bool {
    matches!(
        at.term(),
        Term::Apply {
            head: Head::Identity(CoreName::GetAttr | CoreName::GetItem),
            ..
        }
    )
}

/// The parts the expression `root` reads, worked out before a constant
/// that names its constant is.
pub(super) fn work_out(root: At, scope: &Scope) {
    for written in walk::written(root.body, [root.used]) {
        let at = root.to(Use {
            term: written.term,
            at: written.site,
        });
        if !written.in_lambda && reads_a_part(at) {
            // What is wrong with it is reported by what reads it.
            let _ = part(at, scope);
        }
    }
}

/// What the read `at` of a field or an entry comes to. It is
/// [`Fault::NotConstant`] where it reads no constant and no generic
/// value parameter, or a part whose type is not known here.
///
/// A read outside any instance is the same wherever it is asked for, and
/// is kept, so that a constant read twice by each of a chain of
/// constants is worked out once. So is one in an instance that names
/// nothing the instance gives.
pub(super) fn part(at: At, scope: &Scope) -> Result<Typed, Fault> {
    // Its type is that of the values it is given, and not a declared one, so
    // it is not kept.
    if let Some(path) = required_literal(at) {
        return entry_of_literal(path, scope, &mut None);
    }
    let constants = scope.constants;
    let key = (at.owner, at.used);
    if (!scope.arguments.is_empty() || !scope.type_packs.is_empty())
        && names_a_local(at, scope.program)
    {
        // A default that reads itself, which is reported (UNIT-8), ends
        // here.
        if constants.open_parts.borrow().contains(&key) {
            return Err(Fault::NotConstant);
        }
        constants.open_parts.borrow_mut().push(key);
        let read = read_part(at, scope);
        constants.open_parts.borrow_mut().pop();
        return read;
    }
    let worked = constants.worked();
    if let Some(known) = worked.parts.borrow().get(&key) {
        return known.clone();
    }
    // A default that reads itself is reported as that (UNIT-8), and ends
    // here.
    worked.parts.borrow_mut().insert(key, Err(Fault::Reported));
    let read = read_part(at, scope);
    worked.parts.borrow_mut().insert(key, read.clone());
    read
}

/// A list or a tuple written in place, and the reads taken of it, the
/// outermost first: the last is the first to take.
type LiteralPath<'b> = (At<'b>, Vec<At<'b>>);

/// The literal that `at` reads an entry of, in a `requires`:
/// `k == [low, high][m]`. GEN-3 compares constants there, and EXPR-7 reads
/// the entry. FN-1 admits no such base in the argument of a `const`
/// parameter, so it stays no constant anywhere else.
fn required_literal(at: At<'_>) -> Option<LiteralPath<'_>> {
    let mut reads = Vec::new();
    let mut base = at;
    while reads_a_part(base) {
        reads.push(base);
        base = base_of(base)?;
    }
    (matches!(
        base.form(),
        WrittenForm::Sequence | WrittenForm::Tuple | WrittenForm::SequencePair
    ) && at.body.parents.root(at.used.term) == Some(Slot::Requires))
    .then_some((base, reads))
}

/// What the read `at` of a part is taken of, without its parentheses.
fn base_of(at: At<'_>) -> Option<At<'_>> {
    let input = operand(at, Operand::Base)?;
    Some(at.to(walk::ungrouped(at.body, input.value)))
}

/// EXPR-7: a known index that is outside the tuple written before it.
pub(crate) struct OutsideTuple {
    /// Where the index is written.
    pub(crate) at: Location,
    /// What it comes to.
    pub(crate) index: i64,
    /// How many elements the tuple has.
    pub(crate) length: u64,
}

/// What the reads of a [`required_literal`] come to. Each is taken once, the
/// innermost first. An index or an element that names a generic parameter
/// with no argument yet keeps the read (GEN-3c). An index of a tuple that is
/// not known yet selects no type, and is [`Fault::NotConstant`]; one outside
/// the tuple fails, and is given to `outside`.
fn entry_of_literal(
    (literal, reads): LiteralPath,
    scope: &Scope,
    outside: &mut Option<OutsideTuple>,
) -> Result<Typed, Fault> {
    apply_literal_reads(literal, reads.into_iter().rev(), scope, outside)
}

/// Applies the innermost-first `reads` to `base`, setting `outside` when a
/// known index falls outside its tuple.
fn apply_literal_reads<'b>(
    base: At<'b>,
    reads: impl Iterator<Item = At<'b>>,
    scope: &Scope,
    outside: &mut Option<OutsideTuple>,
) -> Result<Typed, Fault> {
    let mut of = value(base, None, scope)?;
    for at in reads {
        let Some((_, Step::Entry(key))) = step(at, scope)? else {
            return Err(Fault::NotConstant);
        };
        if !index(&key) {
            return Err(Fault::NotConstant);
        }
        let selected = match (of.ty(), &key.value) {
            // ERR-9: a read fails where its index or its base does, also
            // where no type is selected.
            (Some(Type::Tuple(_)), _) if key.failed => None,
            (None, _) if of.failed => None,
            (Some(Type::List { element, .. }), _) => Some((**element).clone()),
            // EXPR-7: a tuple's index selects the element's type.
            (Some(Type::Tuple(types)), ConstantValue::Int(index)) => {
                let selected = position(*index, types.len());
                if selected.is_none() {
                    *outside = operand(at, Operand::Key).map(|key| OutsideTuple {
                        at: at.to(key.value).location(scope.file),
                        index: *index,
                        length: types.len() as u64,
                    });
                }
                selected.map(|index| types[index].clone())
            }
            _ => return Err(Fault::NotConstant),
        };
        let Some(ty) = selected else {
            of = failure(None);
            continue;
        };
        if super::partly_unknown(&ty) {
            return Err(Fault::NotConstant);
        }
        // ERR-9: the list and the index are evaluated before the read, which
        // fails outside the list.
        if of.failed || key.failed || matches!(of.value.entry(&key.value), Selected::Outside) {
            of = failure(Some(&ty));
            continue;
        }
        let offsets = (key.needs_offset, of.needs_offset);
        let held = Step::Entry(key).project(&of.value, projection_of(&ty));
        of = held_read(held, ty, offsets)?;
    }
    Ok(of)
}

/// EXPR-7: each read in the `requires` written at `used` that can take an
/// element of a tuple written in place, or held in a list written in place.
fn literal_paths(root: At<'_>) -> impl Iterator<Item = (At<'_>, LiteralPath<'_>)> {
    let reads: Vec<_> = walk::written(root.body, [root.used])
        .into_iter()
        .map(|written| {
            root.to(Use {
                term: written.term,
                at: written.site,
            })
        })
        .filter(|at| reads_a_part(*at))
        .collect();
    // A path is evaluated from its outermost read alone, which takes each
    // read inside it.
    let inner: HashSet<_> = reads
        .iter()
        .filter_map(|at| Some(root.body.term_site(base_of(*at)?.used.term)))
        .collect();
    reads
        .into_iter()
        .filter(move |at| !inner.contains(&at.used.at))
        .filter_map(|at| Some((at, required_literal(at)?)))
        // The one read of a list takes no element of a tuple.
        .filter(|(_, (literal, reads))| is_tuple(*literal) || reads.len() > 1)
}

/// True where `literal` constructs a tuple, and not a list.
fn is_tuple(literal: At<'_>) -> bool {
    constructs(literal, Aggregate::Product)
}

/// True where `literal` constructs an `aggregate`.
fn constructs(literal: At<'_>, aggregate: Aggregate) -> bool {
    matches!(
        literal.term(),
        Term::Apply {
            head: Head::Primitive(Primitive::Aggregate(written)),
            ..
        } if *written == aggregate
    )
}

/// The reads that [`outside_literal_tuple`] judges in the `requires` written
/// at `used`.
pub(crate) fn literal_tuple_reads(program: &Program, used: (OwnerId, Use)) -> Vec<Use> {
    let Ok(root) = super::at(program, used) else {
        return Vec::new();
    };
    literal_paths(root).map(|(at, _)| at.used).collect()
}

/// EXPR-7: whether the literal read `path` puts a known index outside its
/// tuple.
fn outside_of_path(path: LiteralPath<'_>, scope: &Scope) -> Option<OutsideTuple> {
    let mut outside = None;
    // A read that is no constant may hold one that is outside.
    let _ = entry_of_literal(path, scope, &mut outside);
    outside
}

/// EXPR-7: the first index in the `requires` written at `used` that is known
/// and outside the tuple written before it.
pub(crate) fn outside_literal_tuple(used: (OwnerId, Use), scope: &Scope) -> Option<OutsideTuple> {
    let root = super::at(scope.program, used).ok()?;
    literal_paths(root).find_map(|(_, path)| outside_of_path(path, scope))
}

/// EXPR-7: whether the single literal read at `used` puts a known index
/// outside its tuple under some choice of `keys` for quantifier variables it
/// names. Follows each selected element step by step so independent keys in
/// unselected elements do not multiply.
pub(crate) fn outside_literal_read<'k>(
    used: (OwnerId, Use),
    scope: &Scope,
    keys: &'k dyn Fn(Location) -> Option<&'k [Argument]>,
) -> Option<OutsideTuple> {
    let root = super::at(scope.program, used).ok()?;
    let (literal, mut reads) = required_literal(root)?;
    reads.reverse();
    outside_of_node(literal, &reads, scope, keys)
}

/// Unbound quantifier keys referenced by `expr` that `keys` provides values
/// for, in first-occurrence order.
fn unbound_keys<'k>(
    expr: At<'_>,
    scope: &Scope,
    keys: &'k dyn Fn(Location) -> Option<&'k [Argument]>,
) -> Vec<(Location, &'k [Argument])> {
    let mut found = Vec::new();
    for name in walk::references(expr.body, expr.used) {
        if let Some(Binding::Local { at, .. }) = scope.program.binding_of(expr.owner, name)
            && !scope.arguments.iter().any(|(bound, _)| bound == at)
            && !found.iter().any(|(seen, _)| seen == at)
            && let Some(values) = keys(*at)
        {
            found.push((*at, values));
        }
    }
    found
}

/// Runs `check` with each combination of values for `choices` added to
/// `scope`, stopping at the first [`OutsideTuple`] found.
fn with_bound_keys(
    scope: &Scope,
    choices: &[(Location, &[Argument])],
    check: &mut impl FnMut(&Scope) -> Option<OutsideTuple>,
) -> Option<OutsideTuple> {
    let Some(((at, values), rest)) = choices.split_first() else {
        return check(scope);
    };
    values.iter().find_map(|value| {
        let mut arguments = scope.arguments.to_vec();
        arguments.push((*at, value));
        let next = Scope {
            parameter: &|query| {
                if query == *at
                    && let Argument::Constant(constant) = value
                {
                    return super::given_type(scope.program, &constant.value);
                }
                (scope.parameter)(query)
            },
            arguments: &arguments,
            ..*scope
        };
        with_bound_keys(&next, rest, check)
    })
}

/// True where `expr` or any key expression in `reads` references a key in
/// `choices`.
fn mentions_any_choice(
    program: &Program,
    expr: At<'_>,
    reads: &[At<'_>],
    choices: &[(Location, &[Argument])],
) -> bool {
    if choices.is_empty() {
        return false;
    }
    let mentioned = |at: At<'_>| {
        walk::references(at.body, at.used).into_iter().any(|name| {
            matches!(
                program.binding_of(at.owner, name),
                Some(Binding::Local { at, .. }) if choices.iter().any(|(chosen, _)| chosen == at)
            )
        })
    };
    mentioned(expr)
        || reads
            .iter()
            .filter_map(|&read| operand(read, Operand::Key).map(|key| read.to(key.value)))
            .any(mentioned)
}

/// Outcome of indexing an aggregate literal at one read step.
enum AggregateStep {
    /// No element can be selected for this key value.
    Skip,
    /// The index falls outside a tuple literal.
    Outside(OutsideTuple),
    /// Descend into the input at this position when further reads follow.
    Select(usize),
}

/// Evaluates one indexing step `at` against an aggregate literal `node`,
/// binding only the unbound keys of `at`'s index and deduplicating repeated
/// selections whose keys do not appear in the chosen element or `rest`.
fn outside_of_aggregate<'k>(
    node: At<'_>,
    at: At<'_>,
    rest: &[At<'_>],
    scope: &Scope,
    keys: &'k dyn Fn(Location) -> Option<&'k [Argument]>,
    choose: impl Fn(&Typed, Location) -> AggregateStep,
) -> Option<OutsideTuple> {
    let key_at = at.to(operand(at, Operand::Key)?.value);
    let inputs = written_inputs(node);
    let choices = unbound_keys(key_at, scope, keys);
    // When `choices` do not appear in the selected element or later reads,
    // checking that element once covers every value landing on it.
    let mut checked_independent = HashSet::new();
    with_bound_keys(scope, &choices, &mut |scope| {
        let Ok(Some((_, Step::Entry(key)))) = step(at, scope) else {
            return None;
        };
        let selected = match choose(&key, key_at.location(scope.file)) {
            AggregateStep::Skip => return None,
            AggregateStep::Outside(found) => return Some(found),
            AggregateStep::Select(selected) => selected,
        };
        if rest.is_empty() {
            return None;
        }
        let element = node.to(inputs[selected].value);
        if !mentions_any_choice(scope.program, element, rest, &choices)
            && !checked_independent.insert(selected)
        {
            return None;
        }
        outside_of_node(element, rest, scope, keys)
    })
}

/// Follows `reads` (innermost first) from `node`, binding only the quantifier
/// keys needed at each step and descending only into the selected element.
fn outside_of_node<'k>(
    node: At<'_>,
    reads: &[At<'_>],
    scope: &Scope,
    keys: &'k dyn Fn(Location) -> Option<&'k [Argument]>,
) -> Option<OutsideTuple> {
    let (&at, rest) = reads.split_first()?;
    let node = node.own();
    if let Some((literal, mut inner_reads)) = required_literal(node)
        && !inner_reads.is_empty()
    {
        inner_reads.reverse();
        inner_reads.extend_from_slice(reads);
        return outside_of_node(literal, &inner_reads, scope, keys);
    }
    if constructs(node, Aggregate::Product) {
        let count = written_inputs(node).len();
        return outside_of_aggregate(node, at, rest, scope, keys, |key, key_loc| {
            if !index(key) || key.failed {
                return AggregateStep::Skip;
            }
            let ConstantValue::Int(chosen) = key.value else {
                return AggregateStep::Skip;
            };
            match position(chosen, count) {
                Some(selected) => AggregateStep::Select(selected),
                None => AggregateStep::Outside(OutsideTuple {
                    at: key_loc,
                    index: chosen,
                    length: count as u64,
                }),
            }
        });
    }
    if constructs(node, Aggregate::Sequence) {
        if rest.is_empty() {
            return None;
        }
        let inputs = written_inputs(node);
        if inputs.is_empty()
            || inputs
                .iter()
                .any(|input| matches!(node.to(input.value).own().term(), Term::Atom(Literal::Null)))
        {
            return None;
        }
        let fallback = inputs.iter().position(|input| {
            let elem = node.to(input.value).own();
            !(constructs(elem, Aggregate::Sequence) && written_inputs(elem).is_empty())
        })?;
        let count = inputs.len();
        return outside_of_aggregate(node, at, rest, scope, keys, |key, _| {
            if !index(key) {
                return AggregateStep::Skip;
            }
            let selected = match key.value {
                ConstantValue::Int(chosen) if !key.failed => {
                    position(chosen, count).unwrap_or(fallback)
                }
                _ => fallback,
            };
            AggregateStep::Select(selected)
        });
    }
    // Any other base (constant, conditional, call, field read) evaluates whole
    // with the unbound keys of this branch and its remaining reads alone.
    let mut choices = unbound_keys(node, scope, keys);
    for &read in reads {
        if let Some(key) = operand(read, Operand::Key) {
            for choice in unbound_keys(read.to(key.value), scope, keys) {
                if !choices.iter().any(|(seen, _)| *seen == choice.0) {
                    choices.push(choice);
                }
            }
        }
    }
    with_bound_keys(scope, &choices, &mut |scope| {
        let mut outside = None;
        let _ = apply_literal_reads(node, reads.iter().copied(), scope, &mut outside);
        outside
    })
}

/// True where the expression `at` names a parameter or another local.
fn names_a_local(at: At, program: &Program) -> bool {
    walk::written(at.body, [at.used]).iter().any(|written| {
        let used = Use {
            term: written.term,
            at: written.site,
        };
        matches!(
            program.binding_of(at.owner, used),
            Some(Binding::Local { .. })
        )
    })
}

fn read_part(at: At, scope: &Scope) -> Result<Typed, Fault> {
    let (base, mut steps) = read_steps(at, scope)?;
    if !matches!(base.form(), WrittenForm::Name | WrittenForm::NamedType) {
        return Err(Fault::NotConstant);
    }
    // A local, a parameter and a function are no constant.
    let root = name(base, scope)?;
    // UNIT-13, TST-1: the type a constant is declared with is the module's too.
    let declaring = Scope {
        constants: names_constant_of(base, scope)
            .and_then(|key| scope.constants.released(scope.program, key))
            .unwrap_or(scope.constants),
        ..*scope
    };
    // ERR-9: an index whose evaluation fails, `XS[XS[9]]`, fails the read.
    if steps.iter().any(Step::fails) {
        let ty = type_of_steps(base, &mut steps, &declaring).map(|(ty, _)| ty);
        return Ok(failure(ty.as_ref()));
    }
    // EXPR-7, LEX-12: every index is evaluated. Keep its dependency
    // before fitting dictionary keys or consuming the steps in followed.
    let key_needs_offset = steps
        .iter()
        .any(|step| matches!(step, Step::Entry(key) if key.needs_offset));
    // A part whose type is not known here cannot be held to its place's.
    let (ty, place) = type_of_steps(base, &mut steps, &declaring).ok_or(Fault::NotConstant)?;
    // GEN-8: a followed call has given the `T` of `xs: list<T>` its type.
    let ty = super::computed::with_given(ty, scope.arguments, scope).ok_or(Fault::NotConstant)?;
    if place.is_some_and(|place| place.at.owner != at.owner) && names_parameter(&ty) {
        return Err(Fault::NotConstant);
    }

    // EXPR-7, TYPE-14: only the final step can be nullable or boxed.
    // Selecting a stored projection keeps its own type facts, even when the
    // containing list or tuple gave it a nullable place.
    let mut held = root.value.clone();
    for (index, step) in steps.iter().enumerate().rev() {
        let projection = match index {
            0 => projection_of(&ty),
            _ => ProjectionType::default(),
        };
        let mut selected = step.project(&held, projection);
        // GEN-8, EXPR-7: keep the entries for folding once a generic key
        // is known. Only an unresolved read needs the declaration's types.
        if matches!(held, ConstantValue::Dict(..))
            && let ConstantValue::Entry(of, _, source) = &mut selected
            && matches!(**of, ConstantValue::Dict(..))
            && source.dictionary.is_none()
            && super::worked_out(&held)
            && let Some((module, declaration)) = names_constant_of(base, scope)
        {
            let mut path = ConstantValue::Named {
                module,
                declaration,
                offset_left_out: false,
                shape: None,
                nullable: false,
                alias: None,
            };
            for prior in steps[index + 1..].iter().rev() {
                path = prior.project(&path, ProjectionType::default());
            }
            source.dictionary = Some(Box::new(path));
        }
        held = selected;
    }
    let offsets = (key_needs_offset, root.needs_offset);
    let depth = scope.constants.depth.get();
    if depth < DEPTH {
        scope.constants.depth.set(depth + 1);
        let read = followed(root.value, steps, (&ty, &held), scope);
        scope.constants.depth.set(depth);
        if let Some(read) = read? {
            return Ok(projected(read, offsets));
        }
    }
    let held = match held {
        // GEN-8c: a generic argument says which entry this takes. What it is
        // taken from is known now, and an instance has only this value to
        // judge it by.
        ConstantValue::Entry(of, key, projection) => {
            let of = known_base(at, scope).unwrap_or(*of);
            ConstantValue::entry_of(&of, &key, projection)
        }
        held => held,
    };
    held_read(held, ty, offsets)
}

/// The type of what `steps`, the last first, take of a value whose place has
/// the written type `place` (TYPE-4, EXPR-7), and that type as it is written
/// where it is. `None` where it is not told here.
fn type_of_read<'s>(
    place: Option<Place<'s>>,
    steps: &mut [Step],
    scope: &Scope<'s>,
) -> Option<(Type, Option<Place<'s>>)> {
    let (last, before) = steps.split_first_mut()?;
    let place = (before.iter_mut().rev())
        .try_fold(place?, |place, step| place_of_part(place, step, scope))?;
    if reads_an_octet(&place, last, scope) {
        return Some((Type::Scalar(Scalar::I64), None));
    }
    if let Step::Field(name) = last
        && let Some(property) = property(&place, name, scope)
    {
        return Some((property.ty(), None));
    }
    // TYPE-9: what is read of an `atomic<i64>` field is an `i64`.
    let place = place_of_part(place, last, scope)?.held(scope);
    Some((value_type(&place, scope)?, Some(place)))
}

/// The type of the field or the entry that `at` reads, without its value
/// (TYPE-4, EXPR-7). `None` where `at` reads none of a constant or of a
/// generic value parameter, and where the type is not told here.
pub(super) fn type_of_part(at: At, scope: &Scope) -> Option<Type> {
    let (base, mut steps) = read_steps(at, scope).ok()?;
    if steps.is_empty() || !matches!(base.form(), WrittenForm::Name | WrittenForm::NamedType) {
        return None;
    }
    let (ty, _) = type_of_steps(base, &mut steps, scope)?;
    (!names_parameter(&ty)).then_some(ty)
}

/// What the read `at` takes its part from, and the steps it takes, the
/// outermost first: the last is the first to take. No step where `at` reads no
/// part.
fn read_steps<'b>(at: At<'b>, scope: &Scope) -> Result<(At<'b>, Vec<Step>), Fault> {
    let mut steps = Vec::new();
    let mut base = at;
    while let Some((inner, step)) = step(base, scope)? {
        steps.push(step);
        base = inner;
    }
    Ok((base, steps))
}

/// [`type_of_read`] from the type that `base`, a constant or a generic value
/// parameter, is declared with.
fn type_of_steps<'s>(
    base: At<'s>,
    steps: &mut [Step],
    scope: &Scope<'s>,
) -> Option<(Type, Option<Place<'s>>)> {
    type_of_read(declared(base, scope), steps, scope)
}

/// TYPE-9: the type that a constant's field of the type `ty` is compared as.
fn ordinary(program: &Program, ty: &Type) -> Type {
    held_value(program, ty, true, &Type::clone)
}

/// `value` with each part it reads of a constant that is held by its name
/// worked out where that is known now: an instance has given what it reads,
/// `H.data[2]`, or which part, `BLOCKS[I][2]` (GEN-8c). A read that fails
/// (EXPR-7) is one of an empty list, which has no value and fails wherever it
/// is evaluated. So are braces that repeat a member or a key (EXPR-9).
pub(super) fn read_out(
    value: &ConstantValue,
    program: &Program,
    constants: &Constants,
    select: Option<super::CompareConstants>,
) -> ConstantValue {
    let part = |value: &ConstantValue| read_out(value, program, constants, select);
    let boxed = |value: &ConstantValue| Box::new(part(value));
    // EXPR-9: two that are the same once they are read fail too, and are told
    // before a set of strings would hold them as one.
    let braces = |kind: Keyed, parts: Vec<ConstantValue>, written: &[super::EntryOrigin]| {
        if kind.repeated(&parts, written).is_some() {
            return super::computed::failing();
        }
        kind.collection(parts, written.to_vec(), None)
    };
    let value = match value {
        ConstantValue::Field(of, name, projection) => {
            ConstantValue::Field(boxed(of), name.clone(), projection.clone())
        }
        ConstantValue::Entry(of, key, projection) => {
            // `BLOCKS[H.data[0] - 65]`: the entry is found by what its key
            // comes to. A key that fails is kept, and fails the read (ERR-9).
            let key = part(key);
            let key = match super::fails_when_given(&key, &|_| None) {
                true => key,
                false => key.substituted(&|_| None),
            };
            ConstantValue::Entry(boxed(of), Box::new(key), projection.clone())
        }
        ConstantValue::BoxRead(required, of) => return super::box_read(*required, part(of)),
        ConstantValue::Compared(of, tests) => return part(of).compared_operand(*tests),
        ConstantValue::Boxed(ty, of, lifted) => {
            return super::box_value(ty.clone(), part(of), *lifted);
        }
        ConstantValue::Unary(operator, of) => return ConstantValue::Unary(*operator, boxed(of)),
        ConstantValue::Binary(operator, left, right) => {
            let (left, right) = (boxed(left), boxed(right));
            if let Some(value) = compare(*operator, [&left, &right], program, constants, select) {
                return value;
            }
            let read = ConstantValue::Binary(*operator, left, right);
            if let Some(value) = compare_scalars(&read, program, constants, select) {
                return value;
            }
            // TYPE-8, OPS-2: reading an operand drops its mark.
            return match value.required_boxes() {
                Some(_) => read.with_required_boxes(),
                None => read,
            };
        }
        ConstantValue::Choice(parts) => {
            let [guard, then, otherwise] = &**parts;
            return ConstantValue::Choice(Box::new([part(guard), part(then), part(otherwise)]));
        }
        ConstantValue::RangeLength(lower, upper) => {
            return ConstantValue::RangeLength(boxed(lower), boxed(upper));
        }
        ConstantValue::Constructed { of, members, from } => {
            return ConstantValue::Constructed {
                of: of.clone(),
                members: members.clone(),
                from: boxed(from),
            };
        }
        ConstantValue::Struct(ty, fields) => {
            return ConstantValue::Struct(
                ty.clone(),
                fields
                    .iter()
                    .map(|(name, value)| (name.clone(), part(value)))
                    .collect(),
            );
        }
        ConstantValue::List(values) => {
            return ConstantValue::List(values.iter().map(part).collect());
        }
        ConstantValue::Tuple(values) => {
            return ConstantValue::Tuple(values.iter().map(part).collect());
        }
        ConstantValue::Set(values, written) => {
            return braces(Keyed::Member, values.iter().map(part).collect(), written);
        }
        ConstantValue::Dict(values, written) => {
            return braces(Keyed::Key, values.iter().map(part).collect(), written);
        }
        value => return value.clone(),
    };
    match read_from_its_name(&value, program, constants) {
        Some(read) if read.failed => ConstantValue::Entry(
            Box::new(ConstantValue::List(Vec::new())),
            Box::new(ConstantValue::Int(0)),
            ProjectionType::default(),
        ),
        Some(read) => read.value,
        None => value,
    }
}

/// Whether `value` is a collection or a tuple, which is compared by its parts
/// (OPS-2).
fn collection(value: &ConstantValue) -> bool {
    matches!(
        value,
        ConstantValue::List(_)
            | ConstantValue::Tuple(_)
            | ConstantValue::StringSet(_)
            | ConstantValue::Set(..)
            | ConstantValue::Dict(..)
    )
}

/// OPS-2, OPS-12, GEN-7l: named and inline operands use the same
/// scoped comparison. Core structural equality can read the fields here.
fn compare(
    operator: BinaryOperator,
    operands: [&ConstantValue; 2],
    program: &Program,
    constants: &Constants,
    select: Option<super::CompareConstants>,
) -> Option<ConstantValue> {
    let equality = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
    let written = operands;
    // TST-1: the module whose test wrote the comparison, where the mark says it.
    let marked = match operands {
        [
            ConstantValue::Compared(_, tests),
            ConstantValue::Compared(..),
        ] => Some(*tests),
        _ => None,
    };
    // GEN-7, OPS-2: an instance can give two operands that were held as scalars
    // ([`ConstantValue::compared_operand`]), with no type of their own, a
    // collection, which has parts.
    let operands = match operands {
        [
            ConstantValue::Compared(left, _),
            ConstantValue::Compared(right, _),
        ] if equality && collection(left) && collection(right) => {
            if constants.defer_comparisons || symbolic(left) || symbolic(right) {
                return None;
            }
            [&**left, &**right]
        }
        _ if operator != BinaryOperator::Compare
            && !operands.into_iter().any(super::has_comparison_operand) =>
        {
            return None;
        }
        operands => operands,
    };
    if constants.defer_comparisons
        || !operator.is_comparison()
        || operator == BinaryOperator::Membership
    {
        return None;
    }
    // TYPE-3, OPS-14: the types the operands are declared with select.
    let typed = operands.map(super::typed_operand);
    let plain = operands;
    let operands = [0, 1].map(|side| typed[side].map_or(plain[side], |(_, value)| value));
    let [left, right] = operands;
    // GEN-7: a collection that names a parameter waits for an instance, in an
    // argument as in a written type, so that the two stay one type.
    if typed.iter().any(Option::is_some) && operands.into_iter().any(symbolic) {
        return None;
    }
    // TST-1: in a type, the declaration that wrote the comparison selects.
    let origin = marked.or_else(|| super::held_operand(plain[0]).map(|(_, _, of, _)| of));
    if let Some(tests) = origin
        && let Some(apart) = of_writer(tests, program, constants)
    {
        return compare(operator, written, program, &apart, select);
    }
    let origin = origin.flatten();
    // TYPE-14, OPS-2: a test against `null` selects no candidate.
    if let (ConstantValue::Null, tested) | (tested, ConstantValue::Null) = (left, right) {
        let absent = equality.then(|| opened(tested, program, constants))??;
        return Some(ConstantValue::Bool(
            matches!(absent, ConstantValue::Null) == (operator == BinaryOperator::Equal),
        ));
    }
    // GEN-7: a reader can give two operands of a type parameter before it gives
    // the type. Their values then say it, where they can.
    if let [Some((of_left, _)), Some((of_right, _))] = typed
        && super::of_parameter(of_left)
        && super::of_parameter(of_right)
    {
        return compare_parameter_operands(
            (operator, origin),
            operands,
            (program, constants),
            select,
        );
    }
    let types = [0, 1].map(|side| match typed[side] {
        Some((ty, _)) => Some(ty.clone()),
        None => super::given_type(program, operands[side]),
    });
    let [Some(left_type), Some(right_type)] = types else {
        return None;
    };
    // GEN-7: so does one whose type an instance has still to give.
    if names_parameter(&left_type) || names_parameter(&right_type) {
        return None;
    }
    let shapes =
        plain.map(|operand| super::held_operand(operand).and_then(|(_, _, _, shape)| shape));
    // OPS-2, OPS-12: an open collection keeps its known position types while
    // another position waits on `null` or `[]`.
    let open = left_type.any_part(&Type::is_untold, &|_| false)
        || right_type.any_part(&Type::is_untold, &|_| false);
    if open {
        return equal_open_collection(
            (operator, origin),
            [left, right],
            ([&left_type, &right_type], shapes),
            (program, constants),
            select,
        );
    }
    let view = constants.left_out.borrow();
    let candidates = view.candidates();
    let ty = compared_type(
        program,
        operator,
        [left, right],
        [left_type, right_type],
        shapes,
        candidates,
    )?;
    program.core()?;
    let selections = super::ComparisonSelections::default();
    let selected = if equality
        && !candidates.has_user_comparison(program, BinaryOperator::Equal)
        && !candidates.has_user_comparison(program, operator)
    {
        Comparison::Structural
    } else {
        select?(program, &ty, view.view(), operator, operands, &selections)
    };
    let field_selection = if candidates.has_user_comparison(program, BinaryOperator::Equal) {
        select.map(|select| (select, view.view(), &selections))
    } else {
        None
    };
    drop(view);
    apply_selected_comparison(
        selected,
        operator,
        (program, constants, field_selection),
        &ty,
        [left, right],
    )
}

/// Applies the selected comparison outcome for `operator` on two operands of
/// type `ty`.
fn apply_selected_comparison(
    selected: Comparison,
    operator: BinaryOperator,
    known: (&Program, &Constants, Option<FieldSelection<'_>>),
    ty: &Type,
    operands: [&ConstantValue; 2],
) -> Option<ConstantValue> {
    let equality = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
    match selected {
        Comparison::Value(value) => Some(value),
        Comparison::Failed => Some(super::computed::failing()),
        Comparison::Deferred | Comparison::NoOrder => None,
        Comparison::Ordered
            if !equality
                || matches!(
                    ty,
                    Type::Scalar(_)
                        | Type::Named {
                            kind: NamedKind::Enum,
                            ..
                        }
                ) =>
        {
            None
        }
        Comparison::Structural | Comparison::Ordered => {
            let ordered = matches!(selected, Comparison::Ordered);
            equal_by_parts(operator, known, (ty, ordered), operands)
        }
    }
}

/// GEN-7: compares two operands whose declared types are still generic type
/// parameters by falling back to their value types when known.
fn compare_parameter_operands(
    (operator, origin): (BinaryOperator, Option<usize>),
    operands: [&ConstantValue; 2],
    (program, constants): (&Program, &Constants),
    select: Option<super::CompareConstants>,
) -> Option<ConstantValue> {
    let marked = operands.map(|operand| operand.clone().compared_operand(origin));
    let whole = compare(
        operator,
        [&marked[0], &marked[1]],
        program,
        constants,
        select,
    );
    whole.or_else(|| {
        let [left, right] = marked.map(Box::new);
        let held = ConstantValue::Binary(operator, left, right);
        compare_scalars(&held, program, constants, select)
    })
}

/// OPS-2, OPS-12: compare two collections whose types still have an open
/// position (`null` or `[]`) by their known positions when no whole-collection
/// candidate may take them.
fn equal_open_collection(
    (operator, origin): (BinaryOperator, Option<usize>),
    operands: [&ConstantValue; 2],
    (types, shapes): ([&Type; 2], [Option<&ConstantValue>; 2]),
    (program, constants): (&Program, &Constants),
    select: Option<super::CompareConstants>,
) -> Option<ConstantValue> {
    let equality = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
    if !equality {
        return None;
    }
    let positional = matches!(
        operands,
        [ConstantValue::List(_), ConstantValue::List(_)]
            | [ConstantValue::Tuple(_), ConstantValue::Tuple(_)]
            | [ConstantValue::Dict(..), ConstantValue::Dict(..)]
    );
    if !positional {
        return None;
    }
    let whole = {
        let seen = constants.left_out.borrow();
        super::operator_calls::may_take_whole(
            program,
            operator,
            operands,
            types.map(Some),
            shapes,
            seen.candidates(),
        )
    };
    if whole {
        return None;
    }
    equal_positions(
        (operator, true, origin),
        operands,
        (Some(types), shapes),
        program,
        constants,
        select,
    )
}

/// The one type that operands of the types `left` and `right` are compared as.
/// `None` where they have none, or where one of `candidates` may take the two
/// types as they are.
fn compared_type(
    program: &Program,
    operator: BinaryOperator,
    operands: [&ConstantValue; 2],
    [left, right]: [Type; 2],
    shapes: [Option<&ConstantValue>; 2],
    candidates: &super::operator_calls::Candidates,
) -> Option<Type> {
    let equality = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
    // TYPE-14: a `T` beside a `T?` is compared as one.
    let lifts = |ty: &Type, payload: &Type| {
        equality && matches!(ty, Type::Nullable(inner) if **inner == *payload)
    };
    if left == right || lifts(&left, &right) {
        return Some(left);
    }
    if lifts(&right, &left) {
        return Some(right);
    }
    match (&left, &right) {
        // OPS-2: core compares two lists of one element type, whatever their
        // sizes. The caller asks for one type, so where a program declares a
        // candidate that may take the two sizes there is no answer (GEN-5).
        (Type::List { element, .. }, Type::List { element: other, .. })
            if element == other
                && !match operands {
                    [ConstantValue::List(_), ConstantValue::List(_)] => {
                        super::operator_calls::may_take_whole(
                            program,
                            operator,
                            operands,
                            [Some(&left), Some(&right)],
                            shapes,
                            candidates,
                        )
                    }
                    _ => super::may_compare(program, operator, [&left, &right], Some(candidates)),
                } =>
        {
            Some(Type::List {
                element: element.clone(),
                size: None,
            })
        }
        _ => None,
    }
}

/// What `==` or `!=`, the `operator`, gives for two values of the type `ty` by
/// their parts ([`equal_fields`]).
fn equal_by_parts(
    operator: BinaryOperator,
    known: (&Program, &Constants, Option<FieldSelection<'_>>),
    of: (&Type, bool),
    operands: [&ConstantValue; 2],
) -> Option<ConstantValue> {
    let mut steps = super::computed::STEPS;
    equal_fields(known, of, operands, DEPTH, &mut steps).map(|equal| answer(operator, equal))
}

/// What `==` or `!=`, the `operator`, gives where the `==` of its operands gives
/// `equal`. One that fails does so for both (ERR-9).
fn answer(operator: BinaryOperator, equal: ConstantValue) -> ConstantValue {
    match equal {
        ConstantValue::Bool(equal) => {
            ConstantValue::Bool(equal == (operator == BinaryOperator::Equal))
        }
        failure => failure,
    }
}

/// TST-1: what selects for a comparison in a type, which the declaration that
/// wrote it decides: a test of the module at `tests`, or else a module. `None`
/// where `constants` does so itself, and where no type is settled.
fn of_writer(tests: Option<usize>, program: &Program, constants: &Constants) -> Option<Constants> {
    if !constants.by_origin {
        return None;
    }
    let view = tests
        .and_then(|module| program.modules.get(module))
        .and_then(|module| crate::TestCandidateScope::of(program, module, true));
    constants.apart_in(view)
}

/// GEN-5, OPS-12: what the comparison `held` of two scalars, of two members
/// of an enum, or of two collections (OPS-2) comes to by the candidate
/// selected in the view of `constants`. `None` for any other value, and where
/// an operand or the selection is not known.
fn compare_scalars(
    held: &ConstantValue,
    program: &Program,
    constants: &Constants,
    select: Option<super::CompareConstants>,
) -> Option<ConstantValue> {
    let (operator, left, right) = held.scoped_comparison()?;
    if constants.defer_comparisons || [left, right].into_iter().any(super::needs_evaluation) {
        return None;
    }
    let origin = held.compared_in_tests();
    if let Some(apart) = of_writer(origin, program, constants) {
        return compare_scalars(held, program, &apart, select);
    }
    let equality = matches!(operator, BinaryOperator::Equal | BinaryOperator::NotEqual);
    let positional = equality
        && matches!(
            (left, right),
            (ConstantValue::List(_), ConstantValue::List(_))
                | (ConstantValue::Tuple(_), ConstantValue::Tuple(_))
                | (ConstantValue::Dict(..), ConstantValue::Dict(..))
        )
        && super::one_type(left, right);
    let core = |open| match positional {
        true => equal_positions(
            (operator, open, origin),
            [left, right],
            (None, [None, None]),
            program,
            constants,
            select,
        ),
        false => Some(super::combined(operator, left, right)),
    };
    // A `null` or an empty list leaves the type of the two open, and so
    // whether a candidate that this view sees is selected for the whole of
    // them. What is known of their positions rules the others out.
    let untyped = || {
        let open = positional && {
            let seen = constants.left_out.borrow();
            super::operator_calls::may_take_whole(
                program,
                operator,
                [left, right],
                [None, None],
                [None, None],
                seen.candidates(),
            )
        };
        if open { None } else { core(true) }
    };
    // A null beside a `T`, and an `i64` beside an `f64`, whose candidates of
    // core are exact: no candidate of the one type takes the two.
    let (Some(ty), Some(other)) = (
        super::given_type(program, left),
        super::given_type(program, right),
    ) else {
        // GEN-5: two other empty collections, such as sets, do not say of what
        // they are one, nor then which candidate takes them.
        if !positional && collection(left) && collection(right) {
            return None;
        }
        return untyped();
    };
    if ty != other {
        return untyped();
    }
    let select = select?;
    let view = constants.left_out.borrow().view();
    let selections = super::ComparisonSelections::default();
    let selected = program.comparisons.compare_once(&ty, || {
        select(program, &ty, view, operator, [left, right], &selections)
    })?;
    match selected {
        Comparison::Value(value) => Some(value),
        Comparison::Failed => Some(super::computed::failing()),
        // OPS-14: core's `compare_` of two collections asks that of each part.
        Comparison::Ordered if equality && !matches!(ty, Type::Scalar(_) | Type::Named { .. }) => {
            let known = (program, constants, Some((select, view, &selections)));
            equal_by_parts(operator, known, (&ty, true), [left, right])
        }
        // A scalar and an enum have no parts to order (OPS-14).
        Comparison::Deferred | Comparison::Ordered | Comparison::NoOrder => None,
        Comparison::Structural => core(false),
    }
}

/// OPS-2: `==` or `!=` of two lists or two tuples with no `compare_` of their
/// own: "equal when they are of one length and each position is equal", each
/// "as `==` of its own type has it, at every depth". Two dictionaries have the
/// same keys, and so compare the values ([`equal_entries`]). `None` where a
/// position is not told, and where the type of the two is `open` and core's
/// `compare_` of the whole would have another answer for a number (OPS-14).
fn equal_positions(
    (operator, open, origin): (BinaryOperator, bool, Option<usize>),
    operands: [&ConstantValue; 2],
    (types, shapes): (Option<[&Type; 2]>, [Option<&ConstantValue>; 2]),
    program: &Program,
    constants: &Constants,
    select: Option<super::CompareConstants>,
) -> Option<ConstantValue> {
    use ConstantValue as V;
    let equality = BinaryOperator::Equal;
    // OPS-12, TST-1, GEN-6f: core's own `==` of two numbers is the one
    // selected unless a visible `eq_` taking just the two operands exists.
    let has_user_eq = |pair: [&V; 2]| {
        let (Some(left), Some(right)) = (
            super::ordinary_type(program, pair[0]),
            super::ordinary_type(program, pair[1]),
        ) else {
            return true;
        };
        let seen = constants.left_out.borrow();
        super::operator_calls::may_equate_directly(program, [&left, &right], seen.candidates())
    };
    let is_number = |value: &V, ty: Option<&Type>| {
        matches!(value, V::Int(_) | V::Float(_)) && !matches!(ty, Some(Type::Nullable(_)))
    };
    // Core's `compare_` of two dictionaries asks the `==` of their values, and
    // a number's `compare_` is not its `==`.
    let may_order = LazyCell::new(|| {
        [0, 1].into_iter().all(|side| {
            matches!(operands[side], V::List(_) | V::Tuple(_))
                && may_order(
                    operands[side],
                    types.map(|types| types[side]),
                    program,
                    constants,
                    select,
                )
        })
    });
    // TST-1: by a candidate that this view sees.
    let ordered_apart = |value: &V| {
        super::ordinary_type(program, value).is_some_and(|ty| {
            let seen = constants.left_out.borrow();
            super::may_compare(
                program,
                BinaryOperator::Compare,
                [&ty, &ty],
                Some(seen.candidates()),
            )
        })
    };
    let child_type = |side: usize, index: Option<usize>| -> Option<&Type> {
        let ty = super::non_null(types?[side]);
        match (ty, index) {
            (Type::Tuple(parts), Some(index)) => parts.get(index),
            (Type::List { element, .. }, _) => Some(&**element),
            (Type::Dict { value, .. }, None) => Some(&**value),
            _ => None,
        }
        .filter(|ty| !super::non_null(ty).is_untold())
    };
    let position = |pair: [&V; 2], index: Option<usize>| {
        let pair_types = [child_type(0, index), child_type(1, index)];
        if is_number(pair[0], pair_types[0]) && is_number(pair[1], pair_types[1]) {
            // OPS-14: check whether an open ordered collection would use the
            // number's `compare_` before any `eq_` check so a conservative
            // `eq_` match cannot bypass it.
            if open && pair.into_iter().any(ordered_apart) && *may_order {
                return None;
            }
            if !has_user_eq(pair) {
                return Some(super::combined(equality, pair[0], pair[1]));
            }
        }
        let typed_pair = position_types(pair, pair_types);
        let part = match typed_pair {
            Some([left_ty, right_ty]) => {
                let left_shape = left_ty
                    .any_part(&Type::is_untold, &|_| false)
                    .then(|| position_child_shape(operands[0], shapes[0], pair[0], index))
                    .flatten();
                let right_shape = right_ty
                    .any_part(&Type::is_untold, &|_| false)
                    .then(|| position_child_shape(operands[1], shapes[1], pair[1], index))
                    .flatten();
                let left = super::with_type(left_ty, pair[0].clone(), origin, left_shape);
                let right = super::with_type(right_ty, pair[1].clone(), origin, right_shape);
                compare(equality, [&left, &right], program, constants, select)
            }
            None => compare(equality, pair, program, constants, select).or_else(|| {
                let [left, right] =
                    pair.map(|value| Box::new(value.clone().compared_operand(origin)));
                let held = V::Binary(equality, left, right);
                compare_scalars(&held, program, constants, select)
            }),
        }?;
        // ERR-9: an entry is the comparison of a position that fails.
        matches!(part, V::Bool(_) | V::Entry(..)).then_some(part)
    };
    let equal = match operands {
        [V::List(left), V::List(right)] | [V::Tuple(left), V::Tuple(right)] => {
            let mut equal = V::Bool(left.len() == right.len());
            if left.len() == right.len() {
                for (index, (left, right)) in left.iter().zip(right).enumerate() {
                    if let Some(answer) = decided(position([left, right], Some(index))?) {
                        equal = answer;
                        break;
                    }
                }
            }
            equal
        }
        [V::Dict(..), V::Dict(..)] => {
            equal_entries(operands[0], operands[1], &mut |pair| position(pair, None))?
        }
        _ => return None,
    };
    Some(answer(operator, equal))
}

/// OPS-2, TYPE-10: preserves each position's known declared type when present
/// so a `null` or `[]` elsewhere cannot replace it with a value-inferred one.
/// A bare `[]` beside a typed list takes only its element type, not its fixed size.
fn position_types(pair: [&ConstantValue; 2], pair_types: [Option<&Type>; 2]) -> Option<[Type; 2]> {
    let bare_list =
        |ty: &Type| matches!(ty, Type::List { element, size: None } if element.is_untold());
    let inferred_list = |other: &Type| match super::non_null(other) {
        Type::List { element, .. } => Type::List {
            element: element.clone(),
            size: None,
        },
        _ => other.clone(),
    };
    match pair_types {
        [Some(left_ty), Some(right_ty)]
            if bare_list(right_ty)
                && matches!(super::non_null(left_ty), Type::List { .. })
                && !left_ty.any_part(&Type::is_untold, &|_| false) =>
        {
            Some([left_ty.clone(), inferred_list(left_ty)])
        }
        [Some(left_ty), Some(right_ty)]
            if bare_list(left_ty)
                && matches!(super::non_null(right_ty), Type::List { .. })
                && !right_ty.any_part(&Type::is_untold, &|_| false) =>
        {
            Some([inferred_list(right_ty), right_ty.clone()])
        }
        [Some(left_ty), Some(right_ty)] => Some([left_ty.clone(), right_ty.clone()]),
        [Some(ty), None] | [None, Some(ty)]
            if !ty.any_part(&Type::is_untold, &|_| false)
                && !matches!(pair[0], ConstantValue::Null)
                && !matches!(pair[1], ConstantValue::Null) =>
        {
            Some([ty.clone(), ty.clone()])
        }
        _ => None,
    }
}

/// Extracts the nested collection shape for one position of `operand`, when
/// `shape` records it.
fn position_child_shape(
    operand: &ConstantValue,
    shape: Option<&ConstantValue>,
    child: &ConstantValue,
    index: Option<usize>,
) -> Option<ConstantValue> {
    use ConstantValue as V;
    let shape = shape?;
    match (operand, shape, index) {
        (V::List(_), V::List(parts), Some(index)) => parts.get(index).cloned(),
        (V::Tuple(_), V::Tuple(parts), Some(index))
            if !matches!(parts.first(), Some(V::Int(_))) =>
        {
            parts.get(index).cloned()
        }
        (V::Dict(..), _, None) => {
            if let Some(entries) = super::dict_shape_entries(Some(shape)) {
                let (at, (key, _)) = operand
                    .entries()
                    .enumerate()
                    .find(|(_, (_, value))| std::ptr::eq(*value, child))?;
                super::dict_entry_shapes(entries, at, key).1.cloned()
            } else {
                matches!(shape, V::Bool(false)).then_some(V::Bool(false))
            }
        }
        (_, V::Bool(false), _) => Some(V::Bool(false)),
        _ => None,
    }
}

/// OPS-14: whether two values of the type of `value` may have a `compare_` in
/// the view of `constants`. A list or a tuple has one only where each part has,
/// so one known part without an order rules it out, whatever a `null` or an
/// empty list leaves open beside it. A `T?` has none.
fn may_order(
    value: &ConstantValue,
    ty: Option<&Type>,
    program: &Program,
    constants: &Constants,
    select: Option<super::CompareConstants>,
) -> bool {
    let known = ty
        .filter(|ty| !ty.any_part(&Type::is_untold, &|_| false))
        .cloned()
        .or_else(|| super::given_type(program, value));
    if let Some(ty) = known {
        let view = constants.left_out.borrow().view();
        let selections = super::ComparisonSelections::default();
        let compare = BinaryOperator::Compare;
        return select.is_none_or(|select| {
            let selected = select(program, &ty, view, compare, [value, value], &selections);
            !matches!(selected, Comparison::NoOrder)
        });
    }
    match value {
        ConstantValue::Null => false,
        ConstantValue::List(parts) => {
            let element = ty.and_then(|ty| match super::non_null(ty) {
                Type::List { element, .. } => Some(&**element),
                _ => None,
            });
            parts
                .iter()
                .all(|part| may_order(part, element, program, constants, select))
        }
        ConstantValue::Tuple(parts) => {
            let elements = ty.and_then(|ty| match super::non_null(ty) {
                Type::Tuple(elements) => Some(elements.as_slice()),
                _ => None,
            });
            parts.iter().enumerate().all(|(index, part)| {
                let part_ty = elements.and_then(|elements| elements.get(index));
                may_order(part, part_ty, program, constants, select)
            })
        }
        _ => true,
    }
}

/// Shared step and materialization budget across one struct-argument fold.
struct Room {
    left: usize,
    exhausted: bool,
}

impl Room {
    fn new() -> Self {
        Self {
            left: super::computed::STEPS,
            exhausted: false,
        }
    }

    fn spent(&self) -> usize {
        super::computed::STEPS - self.left
    }

    fn take(&mut self, steps: usize) -> Option<()> {
        match self.left.checked_sub(steps) {
            Some(left) => {
                self.left = left;
                Some(())
            }
            None => {
                self.exhausted = true;
                None
            }
        }
    }
}

/// The result of folding struct constants inside one constant argument: its
/// folded value (when any name changed within the step budget), the total step
/// cost spent, and any EXPR-9 duplicate members or keys revealed by folding.
pub(crate) struct FoldedArgument {
    /// Folded value, or `None` when nothing changed or the step budget ran out.
    pub(crate) value: Option<ConstantValue>,
    /// Total materialization step cost spent across the argument.
    pub(crate) cost: usize,
    /// Duplicate set members or dictionary keys revealed before folding stopped.
    pub(crate) repeats: Vec<Repeated>,
}

/// State carried across one [`give_fields`] or [`read_struct`] walk.
struct FieldFold {
    room: Room,
    repeats: Vec<Repeated>,
    read_bodies: bool,
}

impl FieldFold {
    fn new(read_bodies: bool) -> Self {
        Self {
            room: Room::new(),
            repeats: Vec::new(),
            read_bodies,
        }
    }
}

/// UNIT-13, GEN-13: a named struct whose fields can all be read has the same
/// generic value as the equivalent constructor, in a written type as at a
/// call. `slot` is the type its parameter is declared with. TYPE-3: one in
/// the place of an abstract struct is the concrete struct it holds. TYPE-14:
/// one in the place of a nullable is its fields too, or `null`. So is each
/// name that `value` holds in a field, a list, a tuple, a set or a dictionary.
/// Returns the folded value (`None` where every name is kept because the fields
/// are not known, `slot` takes no such struct, or expanding the whole argument
/// exceeds the per-argument step budget), the total step cost spent, and any
/// EXPR-9 duplicate members or keys revealed by folding (even when a later
/// sibling exhausts the materialization budget).
pub(crate) fn fold_struct_argument(
    value: &ConstantValue,
    slot: &Type,
    program: &Program,
    constants: &Constants,
) -> FoldedArgument {
    fold_with_known(value, slot, program, constants, None)
}

/// Pre-read struct constants keyed by `(module, declaration)`, each with its
/// materialization step cost ([`Program::struct_constants`]).
type KnownStructs = HashMap<(usize, usize), (ConstantValue, usize)>;

/// Cached outcome of decoding one named struct constant: its value and step
/// cost when readable, together with any EXPR-9 repeats discovered inside it.
type DecodedNamed = (Option<(ConstantValue, usize)>, Vec<Repeated>);

/// Core implementation of [`fold_struct_argument`] and [`known_struct_argument`]:
/// decodes each distinct struct constant at most once (reusing `known` where
/// given), charges every occurrence against one shared per-argument [`Room`],
/// and retains any EXPR-9 repeats found even when a later sibling exhausts the
/// budget.
fn fold_with_known(
    value: &ConstantValue,
    slot: &Type,
    program: &Program,
    constants: &Constants,
    known: Option<&KnownStructs>,
) -> FoldedArgument {
    let mut fold = FieldFold::new(true);
    let mut cache: HashMap<(usize, usize), DecodedNamed> = HashMap::new();
    let given = give_fields(
        value,
        slot,
        program,
        DEPTH,
        &mut fold,
        &mut |of, named, own, room, repeats| {
            if let Some((decoded, cost)) = known.and_then(|known| known.get(&of)) {
                room.take(*cost)?;
                return Some(decoded.clone());
            }
            let (entry, found) = cache
                .entry(of)
                .or_insert_with(|| read_named_cost((of, named, own), program, constants));
            repeats.extend(found.iter().copied());
            let (decoded, cost) = entry.as_ref()?;
            room.take(*cost)?;
            Some(decoded.clone())
        },
    );
    FoldedArgument {
        value: (!fold.room.exhausted).then_some(given).flatten(),
        cost: fold.room.spent(),
        repeats: fold.repeats,
    }
}

/// The fields of the constant `named`, which is held by its name, together with
/// the step cost spent reading it and any EXPR-9 duplicates discovered inside
/// it: `of` is its module and declaration, and `own` its declared type. Each
/// declaration is decoded once against the step budget; callers charge its cost
/// against a shared per-argument [`Room`].
fn read_named_cost(
    (of, named, own): ((usize, usize), &ConstantValue, &Type),
    program: &Program,
    constants: &Constants,
) -> DecodedNamed {
    let Some((_, file)) = body_of_declaration(program, of) else {
        return (None, Vec::new());
    };
    let scope = plain_scope(program, file, constants);
    let mut fold = FieldFold::new(true);
    let decoded = read_struct(named, own, &scope, DEPTH, &mut fold);
    let result = decoded.map(|value| (value, fold.room.spent()));
    (result, fold.repeats)
}

/// The constants that are or hold a struct and whose fields can all be read,
/// each by its module and its declaration together with its materialization
/// step cost: [`Program::read_struct_constants`].
pub(crate) fn read_struct_constants(program: &Program) -> HashMap<(usize, usize), usize> {
    let constants = Constants::default();
    let mut found = HashMap::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, detail) in unit.details.iter().enumerate() {
            let Detail::Constant(own) = detail else {
                continue;
            };
            if !holds_struct(own) {
                continue;
            }
            let named = ConstantValue::Named {
                module,
                declaration,
                offset_left_out: false,
                shape: None,
                nullable: matches!(own, Type::Nullable(_)),
                alias: None,
            };
            let of = (module, declaration);
            if let (Some((_, cost)), _) = read_named_cost((of, &named, own), program, &constants) {
                found.insert(of, cost);
            }
        }
    }
    found
}

/// Whether `value`, given to a parameter of the type `slot`, holds by its name
/// a constant of [`Program::read_struct_constants`] where
/// [`fold_struct_argument`] gives a name its fields within the per-argument
/// step budget. It asks the finished program and reads no declaration's
/// expression.
pub(crate) fn keeps_read_name(value: &ConstantValue, slot: &Type, program: &Program) -> bool {
    let mut fold = FieldFold::new(false);
    give_fields(
        value,
        slot,
        program,
        DEPTH,
        &mut fold,
        &mut |of, named, _, room, _| {
            let &cost = program.read_struct_constants.get(&of)?;
            room.take(cost)?;
            Some(named.clone())
        },
    )
    .is_some()
        && !fold.room.exhausted
}

/// [`fold_struct_argument`] where the fields and step costs of some constants
/// are `known`, by the module and the declaration of each. Any other is read.
pub(crate) fn known_struct_argument(
    value: &ConstantValue,
    slot: &Type,
    program: &Program,
    known: &KnownStructs,
) -> FoldedArgument {
    fold_with_known(value, slot, program, &Constants::default(), Some(known))
}

/// What a constant held by its name comes to, for [`give_fields`]: it is given
/// the constant's module and declaration, its value, its declared type, the
/// shared per-argument [`Room`], and the repeat collector.
type FieldsOf<'r> = dyn FnMut(
        (usize, usize),
        &ConstantValue,
        &Type,
        &mut Room,
        &mut Vec<Repeated>,
    ) -> Option<ConstantValue>
    + 'r;

/// [`fold_struct_argument`] with the fields that `read` has for a constant held
/// by its name. It is asked only of one that its place takes. `fold.read_bodies`
/// is false when asking a finished program, which reads no declaration's body.
fn give_fields(
    value: &ConstantValue,
    slot: &Type,
    program: &Program,
    depth: usize,
    fold: &mut FieldFold,
    read: &mut FieldsOf<'_>,
) -> Option<ConstantValue> {
    let depth = depth.checked_sub(1)?;
    if fold.room.exhausted || !holds_name(value) {
        return None;
    }
    // Each part in its place: `None` where no part has changed or the shared
    // materialization budget ran out.
    let mut each = |parts: &[ConstantValue], places: &[&Type], fold: &mut FieldFold| {
        if parts.len() != places.len() {
            return None;
        }
        let mut changed = false;
        let mut given = Vec::with_capacity(parts.len());
        for (part, place) in parts.iter().zip(places) {
            let fields = give_fields(part, place, program, depth, fold, read);
            if fold.room.exhausted {
                return None;
            }
            changed |= fields.is_some();
            given.push(fields.unwrap_or_else(|| part.clone()));
        }
        changed.then_some(given)
    };
    match (value, held_in(slot)) {
        (
            ConstantValue::Named {
                module,
                declaration,
                ..
            },
            _,
        ) => read(
            (*module, *declaration),
            value,
            taken_struct(value, slot, program, fold.read_bodies)?,
            &mut fold.room,
            &mut fold.repeats,
        ),
        // CTRL-10: an instance selects one of the two values.
        (ConstantValue::Choice(parts), _) => {
            let mut given = each(&parts[1..], &[slot, slot], fold)?;
            given.insert(0, parts[0].clone());
            let parts = <[ConstantValue; 3]>::try_from(given).ok()?;
            Some(ConstantValue::Choice(Box::new(parts)))
        }
        // The constructor says its own type, which can be a child's (TYPE-3).
        (ConstantValue::Struct(ty, fields), _) => {
            let Type::Named {
                module,
                declaration,
                arguments,
                kind: NamedKind::Struct,
                ..
            } = &**ty
            else {
                return None;
            };
            let places = (fields.iter())
                .map(|(name, _)| member_type(program, (*module, *declaration), arguments, name))
                .collect::<Option<Vec<_>>>()?;
            let (names, values): (Vec<_>, Vec<_>) = fields.iter().cloned().unzip();
            let given = each(&values, &places.iter().collect::<Vec<_>>(), fold)?;
            let fields = names.into_iter().zip(given).collect();
            Some(ConstantValue::Struct(ty.clone(), fields))
        }
        (ConstantValue::List(values), Type::List { element, .. }) => {
            each(values, &vec![&**element; values.len()], fold).map(ConstantValue::List)
        }
        (ConstantValue::Tuple(values), Type::Tuple(places)) => {
            each(values, &places.iter().collect::<Vec<_>>(), fold).map(ConstantValue::Tuple)
        }
        // The members are put in order again: it is by the text of each.
        // EXPR-9: two that are then one constant preserve their origins for
        // reporting and leave the set no value.
        (ConstantValue::Set(members, origins), Type::Set(element)) => {
            let given = each(members, &vec![&**element; members.len()], fold)?;
            let found = super::repeats_in(Keyed::Member, &given, origins);
            if !found.is_empty() {
                fold.repeats.extend(found);
                return Some(ConstantValue::Unevaluated);
            }
            Some(super::distinct(Keyed::Member, given, origins))
        }
        (ConstantValue::Dict(entries, origins), Type::Dict { key, value }) => {
            let entry = Type::Tuple(vec![(**key).clone(), (**value).clone()]);
            let given = each(entries, &vec![&entry; entries.len()], fold)?;
            let found = super::repeats_in(Keyed::Key, &given, origins);
            if !found.is_empty() {
                fold.repeats.extend(found);
                return Some(ConstantValue::Unevaluated);
            }
            Some(super::distinct(Keyed::Key, given, origins))
        }
        _ => None,
    }
}

/// What a place of the type `ty` holds: `ty` under any `?` (TYPE-14), under an
/// `atomic`, which holds the value itself (TYPE-9), and without the parts of a
/// key (TYPE-25), in whatever order they stand.
fn held_in(ty: &Type) -> &Type {
    match ty {
        Type::Nullable(inner) | Type::Atomic(inner) | Type::Keyed(inner, _) => held_in(inner),
        ty => ty,
    }
}

/// Whether `value` is a constant held by its name, or a constructor or a
/// choice that holds one. A part read of one, `H.width`, is none.
pub(crate) fn holds_name(value: &ConstantValue) -> bool {
    any_held_name(value, &mut |_| true)
}

/// Adds to `found` each constant held by its name that [`holds_name`] sees in
/// `value`.
pub(crate) fn held_names<'v>(value: &'v ConstantValue, found: &mut Vec<&'v ConstantValue>) {
    any_held_name(value, &mut |name| {
        found.push(name);
        false
    });
}

/// Whether `holds` is true of a constant held by its name in `value`, at each
/// place where [`fold_struct_argument`] can give one its fields. It stops at the
/// first.
fn any_held_name<'v>(
    value: &'v ConstantValue,
    holds: &mut dyn FnMut(&'v ConstantValue) -> bool,
) -> bool {
    let mut part = |value: &'v ConstantValue| any_held_name(value, holds);
    match value {
        ConstantValue::Named { .. } => holds(value),
        ConstantValue::Choice(parts) => parts[1..].iter().any(part),
        ConstantValue::Struct(_, fields) => fields.iter().any(|(_, value)| part(value)),
        ConstantValue::List(values)
        | ConstantValue::Tuple(values)
        | ConstantValue::Set(values, _)
        | ConstantValue::Dict(values, _) => values.iter().any(part),
        _ => false,
    }
}

/// Whether a value of the type `ty` is a struct, or can hold one in a place
/// where [`fold_struct_argument`] gives a name its fields.
pub(crate) fn holds_struct(ty: &Type) -> bool {
    match ty {
        Type::Named { kind, .. } => *kind == NamedKind::Struct,
        Type::Nullable(inner)
        | Type::Atomic(inner)
        | Type::Keyed(inner, _)
        | Type::Set(inner)
        | Type::List { element: inner, .. } => holds_struct(inner),
        Type::Tuple(places) => places.iter().any(holds_struct),
        Type::Dict { key, value } => holds_struct(key) || holds_struct(value),
        _ => false,
    }
}

/// The type that the constant `value`, held by its name, is declared with,
/// where it is or holds a struct that a place of the type `slot` takes.
fn taken_struct<'p>(
    value: &ConstantValue,
    slot: &Type,
    program: &'p Program,
    read_bodies: bool,
) -> Option<&'p Type> {
    let ConstantValue::Named {
        module,
        declaration,
        offset_left_out: false,
        alias,
        ..
    } = value
    else {
        return None;
    };
    let declared = |(module, declaration): (usize, usize)| match program.modules[module]
        .details
        .get(declaration)?
    {
        Detail::Constant(ty) => Some(ty),
        _ => None,
    };
    let own = declared((*module, *declaration))?;
    // TYPE-3, TYPE-14: the root can be a child even when the name written
    // declares a parent or a nullable type.
    let written = match alias {
        Some(alias) => declared(**alias)?,
        None => own,
    };
    if !(holds_struct(own) && holds_struct(written) && holds_struct(slot)) {
        return None;
    }
    // TYPE-9: a field of `atomic<S>?` is given what one of `S?` is.
    let slot = &field_value(program, slot);
    // ERR-9: a root that is no value of the type written for the name has been
    // reported at that declaration, so the name keeps the type written for it.
    let admits = |given: &Type, place: &Type| {
        // TYPE-14: a `T` stands for a `T?`, and a `T?` for no `T`.
        if matches!(given, Type::Nullable(_)) && !matches!(place, Type::Nullable(_)) {
            return false;
        }
        let (given, place) = (held_in(given), held_in(place));
        // TYPE-3: a collection is invariant, so only a whole struct can be a
        // child. TYPE-10: a fixed-size list stands for an unsized one, and an
        // unsized one can prove the size that its place asks for.
        same_type(given, place) != Some(false)
            || inherits(given, place, program)
            || super::refines_list_size(place, given)
            || if read_bodies {
                super::sized_name(program, value, given, place)
            } else {
                super::refines_list_size(given, place)
            }
    };
    (admits(written, slot) && admits(own, written)).then_some(own)
}

/// Decodes every item with `decode`, stopping only if `fold.room.exhausted`.
/// Continues across siblings when an earlier child fails (such as a set with a
/// duplicate member) so sibling EXPR-9 repeats are also collected, while
/// returning `None` for the enclosing aggregate whenever any child failed.
fn read_all<T, U, I>(
    items: I,
    fold: &mut FieldFold,
    mut decode: impl FnMut(T, &mut FieldFold) -> Option<U>,
) -> Option<Vec<U>>
where
    I: IntoIterator<Item = T>,
{
    let mut values = Vec::new();
    let mut ok = true;
    for item in items {
        if fold.room.exhausted {
            return None;
        }
        match decode(item, fold) {
            Some(value) if ok => values.push(value),
            Some(_) => {}
            None => ok = false,
        }
    }
    ok.then_some(values)
}

/// Read nested and inherited fields in their constructor slot order.
/// The shared budget prevents duplicating large trees of named values.
fn read_struct(
    value: &ConstantValue,
    ty: &Type,
    scope: &Scope,
    depth: usize,
    fold: &mut FieldFold,
) -> Option<ConstantValue> {
    let depth = depth.checked_sub(1)?;
    fold.room.take(1)?;
    if !crate::substitution::plain_struct(ty) && holds_struct(ty) {
        return read_holder(value, ty, scope, depth, fold);
    }
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        arguments,
        ..
    } = ty
    else {
        let read = if super::needs_evaluation(value) {
            let read = read_from_its_name(value, scope.program, scope.constants)?;
            if read.failed || read.needs_offset {
                return None;
            }
            read.value
        } else {
            value.clone()
        };
        if !super::worked_out(&read) || super::needs_evaluation(&read) {
            return None;
        }
        for part in super::computed::copied_parts(&read) {
            let size = match part {
                ConstantValue::Str(text) => 1 + text.len(),
                _ => 1,
            };
            fold.room.take(size)?;
        }
        return Some(read);
    };
    let of = (*module, *declaration);
    let Detail::Struct(structure) = scope.program.modules[*module].details.get(*declaration)?
    else {
        return None;
    };
    if abstract_struct(scope.program, of)? {
        // TYPE-3: the value is one of a concrete struct, which has the fields.
        let held = opened(value, scope.program, scope.constants)?;
        let ConstantValue::Struct(concrete, _) = &held else {
            return None;
        };
        return read_struct(&held, concrete, scope, depth, fold);
    }
    let fields = read_all(&structure.members, fold, |member, fold| {
        let field = ConstantValue::field_of(value, &member.name, ProjectionType::default());
        let ty = member_type(scope.program, of, arguments, &member.name)?;
        Some((
            member.name.clone(),
            read_struct(&field, &ty, scope, depth, fold)?,
        ))
    })?;
    Some(ConstantValue::Struct(Box::new(ty.clone()), fields))
}

/// [`read_struct`] for a type that holds a struct and is none itself: a
/// nullable, an atomic, a list, a tuple, a set or a dictionary.
fn read_holder(
    value: &ConstantValue,
    ty: &Type,
    scope: &Scope,
    depth: usize,
    fold: &mut FieldFold,
) -> Option<ConstantValue> {
    // TYPE-9: an atomic field holds the value itself. TYPE-25: so does a key.
    if let Type::Atomic(inner) | Type::Keyed(inner, _) = ty {
        return read_struct(value, inner, scope, depth, fold);
    }
    let held = opened(value, scope.program, scope.constants)?;
    // EXPR-9: braces in which two entries are then one have no value.
    let apart =
        |braces: ConstantValue| (!matches!(braces, ConstantValue::Unevaluated)).then_some(braces);
    match (&held, ty) {
        (ConstantValue::Null, Type::Nullable(_)) => Some(ConstantValue::Null),
        (_, Type::Nullable(inner)) => read_struct(&held, inner, scope, depth, fold),
        (ConstantValue::List(values), Type::List { element, .. }) => {
            read_all(values, fold, |value, fold| {
                read_struct(value, element, scope, depth, fold)
            })
            .map(ConstantValue::List)
        }
        (ConstantValue::Tuple(values), Type::Tuple(types)) if values.len() == types.len() => {
            read_all(values.iter().zip(types), fold, |(value, ty), fold| {
                read_struct(value, ty, scope, depth, fold)
            })
            .map(ConstantValue::Tuple)
        }
        (ConstantValue::Set(members, origins), Type::Set(element)) => {
            let mut decoded = Vec::new();
            let mut decoded_origins = Vec::new();
            let members = read_all(members.iter().enumerate(), fold, |(index, member), fold| {
                let read = read_struct(member, element, scope, depth, fold)?;
                if let Some(&origin) = origins.get(index) {
                    decoded.push(read.clone());
                    decoded_origins.push(origin);
                }
                Some(read)
            });
            let found = super::repeats_in(Keyed::Member, &decoded, &decoded_origins);
            if !found.is_empty() {
                fold.repeats.extend(found);
                return None;
            }
            apart(super::distinct(Keyed::Member, members?, origins))
        }
        (ConstantValue::Dict(_, origins), Type::Dict { key, value: of }) => {
            let mut decoded_keys = Vec::new();
            let mut key_origins = Vec::new();
            let entries = read_all(
                held.entries().enumerate(),
                fold,
                |(index, (name, value)), fold| {
                    let k = read_struct(name, key, scope, depth, fold);
                    if let (Some(k), Some(&origin)) = (&k, origins.get(index)) {
                        decoded_keys.push(ConstantValue::Tuple(vec![k.clone()]));
                        key_origins.push(origin);
                    }
                    let v = if fold.room.exhausted {
                        None
                    } else {
                        read_struct(value, of, scope, depth, fold)
                    };
                    Some(ConstantValue::Tuple(vec![k?, v?]))
                },
            );
            let found = super::repeats_in(Keyed::Key, &decoded_keys, &key_origins);
            if !found.is_empty() {
                fold.repeats.extend(found);
                return None;
            }
            apart(super::distinct(Keyed::Key, entries?, origins))
        }
        _ => None,
    }
}

/// Whether [`compare`] tells how `==` has two constants of the type `ty`
/// (OPS-2), at every depth. What a struct with an abstract struct, an `any` or
/// a `T?` of a struct holds is known only of the value, so its type does not
/// tell, and the comparison is kept as it is written. TYPE-6: nor is one told
/// whose fields apply it to ever more arguments, `Grow<n + 1>` in `Grow<n>`,
/// which is only rejected later.
pub(super) fn compares_every_part(program: &Program, ty: &Type) -> bool {
    let mut steps = super::computed::STEPS;
    compares_parts(program, ty, &mut Vec::new(), DEPTH, &mut steps)
}

/// [`compares_every_part`] within the bounds of [`equal_fields`]: `depth`
/// limits how far the parts nest, and `steps` how many there are in all. The
/// struct types in `seen` are asked of already.
fn compares_parts(
    program: &Program,
    ty: &Type,
    seen: &mut Vec<Type>,
    depth: usize,
    steps: &mut usize,
) -> bool {
    let (Some(depth), Some(left)) = (depth.checked_sub(1), steps.checked_sub(1)) else {
        return false;
    };
    *steps = left;
    match ty {
        Type::Nullable(payload) | Type::Set(payload) => plain_value_type(payload),
        // COLL-11: a key is found by its own equality, and a value compared.
        Type::Dict { key, value } => {
            plain_value_type(key) && compares_parts(program, value, seen, depth, steps)
        }
        Type::List { element, .. } => compares_parts(program, element, seen, depth, steps),
        Type::Tuple(entries) => entries
            .iter()
            .all(|entry| compares_parts(program, entry, seen, depth, steps)),
        Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } => {
            // TYPE-4: a struct can hold a list of itself.
            if seen.contains(ty) {
                return true;
            }
            seen.push(ty.clone());
            let of = (*module, *declaration);
            let Detail::Struct(structure) = &program.modules[of.0].details[of.1] else {
                return false;
            };
            abstract_struct(program, of) == Some(false)
                && structure.members.iter().all(|member| {
                    member_type(program, of, arguments, &member.name).is_some_and(|ty| {
                        compares_parts(program, &ordinary(program, &ty), seen, depth, steps)
                    })
                })
        }
        ty => plain_value_type(ty),
    }
}

/// Candidate selection inherited from the comparison's caller.
type FieldSelection<'a> = (
    super::CompareConstants,
    Option<crate::TestCandidateScope>,
    &'a super::ComparisonSelections,
);

/// Whether the struct `of` is abstract (TYPE-3).
pub(super) fn abstract_struct(program: &Program, of: (usize, usize)) -> Option<bool> {
    let owner = program.modules[of.0].declarations[of.1].owner?;
    Some(super::body_of(program, owner)?.declaration.abstract_struct)
}

/// TYPE-3: whether the struct type `ty` inherits from `expected`, through any
/// number of parents. What is not known of a generic argument leaves it so, as
/// in [`fits`]. Before the declarations are read the parents are taken as they
/// are written, by declaration alone, and the typing pass compares arguments.
pub(crate) fn inherits(ty: &Type, expected: &Type, program: &Program) -> bool {
    let named = |ty: &Type| match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        } => Some(((*module, *declaration), arguments.clone())),
        _ => None,
    };
    let (Some((of, arguments)), Some((wanted, _))) = (named(ty), named(expected)) else {
        return false;
    };
    // Structs that inherit from one another have been reported (TYPE-6), and
    // the count ends the walk for them.
    let mut pending = vec![(of, arguments)];
    let mut next = 0;
    while next < pending.len() && next < super::computed::STEPS {
        let (of, arguments) = pending[next].clone();
        next += 1;
        let above = match program.modules[of.0].details.get(of.1) {
            Some(Detail::Struct(read)) => {
                let given: Vec<_> = if read.generics.len() == arguments.len() {
                    (read.generics.iter().map(|generic| generic.at))
                        .zip(&arguments)
                        .collect()
                } else {
                    Vec::new()
                };
                let mut above = Vec::new();
                for parent in &read.parents {
                    let parent = substitute_within(parent, &given);
                    if same_type(&parent, expected) != Some(false) {
                        return true;
                    }
                    above.extend(named(&parent));
                }
                above
            }
            _ => {
                let Some((body, file)) = body_of_declaration(program, of) else {
                    continue;
                };
                let written = parents(&Place::new(body, file), program);
                if written.iter().any(|(parent, _)| *parent == wanted) {
                    return true;
                }
                (written.into_iter())
                    .map(|(parent, _)| (parent, Vec::new()))
                    .collect()
            }
        };
        for parent in above {
            if !pending.contains(&parent) {
                pending.push(parent);
            }
        }
    }
    false
}

/// What `value` comes to at its top: the constructor, the collection, the
/// scalar or the `null` that a constant held by its name, or a part of one,
/// is given (UNIT-13). Its own parts stay as they are held. `None` where that
/// is not worked out.
fn opened(
    value: &ConstantValue,
    program: &Program,
    constants: &Constants,
) -> Option<ConstantValue> {
    let mut value = value.clone();
    for _ in 0..DEPTH {
        let read = match &value {
            ConstantValue::Named {
                module,
                declaration,
                ..
            } => {
                let key = (*module, *declaration);
                let constants = constants.released(program, key).unwrap_or(constants);
                let place = type_of_constant(program, key)?;
                let scope = plain_scope(program, place.file, constants);
                let ty = place_type(&place, &scope)?;
                let (body, _) = body_of_declaration(program, key)?;
                whole(body.to(constant_expression(body.body)?), &ty, &scope).ok()??
            }
            ConstantValue::Field(..) | ConstantValue::Entry(..) => {
                read_from_its_name(&value, program, constants)?
            }
            _ => break,
        };
        if read.failed || read.needs_offset {
            return None;
        }
        value = read.value;
    }
    let constructed = matches!(
        value,
        ConstantValue::Struct(..)
            | ConstantValue::List(_)
            | ConstantValue::Tuple(_)
            | ConstantValue::Set(..)
            | ConstantValue::Dict(..)
    );
    (constructed || !super::needs_evaluation(&value) && super::worked_out(&value)).then_some(value)
}

/// OPS-2: whether two dictionaries have the same keys, each with equal values
/// as `compare` has the equality of their type. A dictionary has no order
/// (CTRL-12), so where one entry differs and the comparison of another fails,
/// which of the two a run meets first is not known, and there is no answer.
fn equal_entries(
    left: &ConstantValue,
    right: &ConstantValue,
    compare: &mut dyn FnMut([&ConstantValue; 2]) -> Option<ConstantValue>,
) -> Option<ConstantValue> {
    if left.entries().count() != right.entries().count() {
        return Some(ConstantValue::Bool(false));
    }
    let mut equal = true;
    let mut failed = None;
    for (key, value) in left.entries() {
        let mut other = None;
        for (found, value) in right.entries() {
            if key.equals(found)? {
                other = Some(value);
            }
        }
        match other.map(|other| compare([value, other])) {
            None => equal = false,
            Some(answer) => match answer? {
                ConstantValue::Bool(value) => equal &= value,
                failure => failed = Some(failure),
            },
        }
    }
    match failed {
        Some(_) if !equal => None,
        Some(failure) => Some(failure),
        None => Some(ConstantValue::Bool(equal)),
    }
}

/// OPS-2: what the parts of two values come to, in their order. As when the
/// program runs, the first that differs decides, and none after it is
/// compared. `None` where all are equal.
fn decided(part: ConstantValue) -> Option<ConstantValue> {
    (!matches!(part, ConstantValue::Bool(true))).then_some(part)
}

/// GEN-7l, NUM-5: project through nested structs before reading the leaves.
/// Two values of `ty` compare by the order of their parts where `ordered`,
/// and else by the `==` of each.
fn equal_fields(
    known: (&Program, &Constants, Option<FieldSelection<'_>>),
    (ty, ordered): (&Type, bool),
    pair: [&ConstantValue; 2],
    depth: usize,
    steps: &mut usize,
) -> Option<ConstantValue> {
    let (program, constants, selection) = known;
    let depth = depth.checked_sub(1)?;
    let whole = ty;
    let open = |operand: &ConstantValue| opened(operand, program, constants);
    let mut compare_part = |ty: &Type, operands: [&ConstantValue; 2]| {
        *steps = steps.checked_sub(1)?;
        // TYPE-9: a field compares as the value it holds.
        let ty = match ty {
            Type::Atomic(held) => held,
            _ => ty,
        };
        let by = |operator, operands: [&ConstantValue; 2]| {
            selection.map_or(Comparison::Structural, |(select, view, selections)| {
                select(program, ty, view, operator, operands, selections)
            })
        };
        // OPS-14: a part counts by its order, and by its `==` where it has
        // none. A dictionary's order asks for the `==` of its values.
        if ordered && selection.is_some() && !matches!(whole, Type::Dict { .. }) {
            let read = operands.map(|operand| open(operand).unwrap_or_else(|| operand.clone()));
            match by(BinaryOperator::Compare, [&read[0], &read[1]]) {
                Comparison::Value(ConstantValue::Member(outcome)) => {
                    return Some(ConstantValue::Bool(outcome.name == "equivalent"));
                }
                Comparison::Failed => return Some(super::computed::failing()),
                Comparison::Ordered => {
                    return equal_fields(known, (ty, true), operands, depth, steps);
                }
                Comparison::NoOrder => {}
                Comparison::Value(_) | Comparison::Structural | Comparison::Deferred => {
                    return None;
                }
            }
        }
        match by(BinaryOperator::Equal, operands) {
            Comparison::Value(value) => Some(value),
            Comparison::Failed => Some(super::computed::failing()),
            Comparison::Deferred | Comparison::NoOrder => None,
            Comparison::Structural => equal_fields(known, (ty, false), operands, depth, steps),
            Comparison::Ordered => equal_fields(known, (ty, true), operands, depth, steps),
        }
    };
    // OPS-2, TYPE-14: two nulls are equal, one is unequal to a payload, and
    // two payloads have the equality of their own type.
    if let Type::Nullable(inner) = ty {
        let [left, right] = pair.map(open);
        return match (left?, right?) {
            (ConstantValue::Null, ConstantValue::Null) => Some(ConstantValue::Bool(true)),
            (ConstantValue::Null, _) | (_, ConstantValue::Null) => Some(ConstantValue::Bool(false)),
            (left, right) => compare_part(inner, [&left, &right]),
        };
    }
    if let Type::Dict { value: of, .. } = ty {
        let [left, right] = pair.map(open);
        return equal_entries(&left?, &right?, &mut |pair| compare_part(of, pair));
    }
    // OPS-2, OPS-14: select separately for each corresponding position.
    if matches!(ty, Type::Tuple(_) | Type::List { .. }) {
        let [left, right] = pair.map(open);
        let (left, right) = match (ty, left?, right?) {
            (Type::Tuple(_), ConstantValue::Tuple(left), ConstantValue::Tuple(right))
            | (Type::List { .. }, ConstantValue::List(left), ConstantValue::List(right)) => {
                (left, right)
            }
            _ => return None,
        };
        if left.len() != right.len() {
            return Some(ConstantValue::Bool(false));
        }
        for (index, (left, right)) in left.iter().zip(&right).enumerate() {
            let ty = match ty {
                Type::Tuple(types) => types.get(index)?,
                Type::List { element, .. } => element,
                _ => return None,
            };
            if let Some(answer) = decided(compare_part(ty, [left, right])?) {
                return Some(answer);
            }
        }
        return Some(ConstantValue::Bool(true));
    }
    let Type::Named {
        module,
        declaration,
        arguments,
        kind: NamedKind::Struct,
        ..
    } = ty
    else {
        // OPS-2: a struct in a box, a result or a set is compared by the
        // program's own comparison, where it has one, which is not asked here.
        let declares = |part: &Type| {
            matches!(
                part,
                Type::Scalar(Scalar::Any)
                    | Type::Result { .. }
                    | Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
            )
        };
        if selection.is_some() && ty.any_part(&declares, &|_| false) {
            return None;
        }
        let read = |field: &ConstantValue| {
            opened(field, program, constants).filter(|part| !super::needs_evaluation(part))
        };
        let (left, right) = (read(pair[0])?, read(pair[1])?);
        return Some(ConstantValue::Bool(left.equals(&right)?));
    };
    let of = (*module, *declaration);
    // OPS-14: two of different concrete structs are not equal, and two of one
    // compare field by field, those the parent does not declare included.
    if abstract_struct(program, of)? {
        let [left, right] = pair.map(open);
        let (left, right) = (left?, right?);
        let (ConstantValue::Struct(one, _), ConstantValue::Struct(other, _)) = (&left, &right)
        else {
            return None;
        };
        return match same_type(one, other)? {
            true => equal_fields(known, (one, ordered), [&left, &right], depth, steps),
            false => Some(ConstantValue::Bool(false)),
        };
    }
    let Detail::Struct(structure) = &program.modules[*module].details[*declaration] else {
        return None;
    };
    for member in &structure.members {
        let fields = pair
            .map(|value| ConstantValue::field_of(value, &member.name, ProjectionType::default()));
        let ty = member_type(program, of, arguments, &member.name)?;
        let ty = ordinary(program, &ty);
        if let Some(answer) = decided(compare_part(&ty, [&fields[0], &fields[1]])?) {
            return Some(answer);
        }
    }
    Some(ConstantValue::Bool(true))
}

/// The constant held by its name that `value` reads a part of, its
/// declaration, and the steps to the part, the last one first. `None` where
/// it is another read.
fn steps_from_its_name<'v>(
    value: &'v ConstantValue,
    program: &Program,
) -> Option<(&'v ConstantValue, (usize, usize), Vec<Step>)> {
    let mut steps = Vec::new();
    let mut root = value;
    let declared = loop {
        root = match root {
            ConstantValue::Field(of, name, _) => {
                steps.push(Step::Field(name.clone()));
                of
            }
            ConstantValue::Entry(of, key, _) => {
                let ty = super::given_type(program, key);
                steps.push(Step::Entry(Box::new(Typed::of((**key).clone(), ty))));
                of
            }
            ConstantValue::Named {
                module,
                declaration,
                ..
            } => break (*module, *declaration),
            _ => return None,
        };
    };
    Some((root, declared, steps))
}

/// The declared type of what `value` reads: a constant held by its name, or a
/// part of one. `None` where it is another read, or its type is not known.
pub(super) fn type_from_its_name(
    value: &ConstantValue,
    program: &Program,
    constants: &Constants,
) -> Option<Type> {
    let (root, declared, mut steps) = steps_from_its_name(value, program)?;
    if steps.is_empty() {
        return super::given_type(program, root);
    }
    let constants = constants.released(program, declared).unwrap_or(constants);
    let place = type_of_constant(program, declared)?;
    let scope = plain_scope(program, place.file, constants);
    let (ty, _) = type_of_read(Some(place), &mut steps, &scope)?;
    Some(ty)
}

/// What the read `value` of a part of a constant held by its name comes to.
/// `None` where it is another read, or is not worked out.
fn read_from_its_name(
    value: &ConstantValue,
    program: &Program,
    constants: &Constants,
) -> Option<Typed> {
    let (root, declared, mut steps) = steps_from_its_name(value, program)?;
    let constants = constants.released(program, declared).unwrap_or(constants);
    let place = type_of_constant(program, declared)?;
    let scope = Scope {
        program,
        file: place.file,
        parameter: &|_| None,
        arguments: &[],
        type_packs: &[],
        present: &[],
        constants,
    };
    let (ty, _) = type_of_read(Some(place), &mut steps, &scope)?;
    if names_parameter(&ty) {
        return None;
    }
    followed(root.clone(), steps, (&ty, value), &scope).ok()?
}

/// What the read `at` of an entry takes it from, a part of a constant itself,
/// where its entries are worked out.
fn known_base(at: At, scope: &Scope) -> Option<ConstantValue> {
    let (base, _) = step(at, scope).ok()??;
    let base = reads_a_part(base).then(|| part(base, scope))?.ok()?.value;
    let entries = matches!(
        base,
        ConstantValue::Str(_) | ConstantValue::List(_) | ConstantValue::Octets { .. }
    );
    (entries && super::worked_out(&base)).then_some(base)
}

/// The base of the read `at` and the step it takes, or `None` where `at`
/// is no read of a part.
fn step<'b>(at: At<'b>, scope: &Scope) -> Result<Option<(At<'b>, Step)>, Fault> {
    let at = at.to(walk::ungrouped(at.body, at.used));
    if at.missing() {
        return Err(Fault::Reported);
    }
    if !reads_a_part(at) {
        return Ok(None);
    }
    let input = |slot| {
        operand(at, slot)
            .map(|input| at.to(input.value))
            .filter(|input| !input.missing())
            .ok_or(Fault::Reported)
    };
    let base = input(Operand::Base)?;
    let key = input(Operand::Key)?;
    let step = if at.form() == WrittenForm::Member {
        // The member's name is the last token: any word (LEX-9).
        let member = walk::tokens(at.body, at.used)
            .last()
            .ok_or(Fault::Reported)?;
        Step::Field(member.text.to_string())
    } else {
        // GEN-2d, GEN-8c: a default is also read from the caller's
        // scope. Its index still has the type declared by the callee,
        // so I + 2 can be retained until the call supplies I.
        let parameter = |location| {
            (scope.parameter)(location).or_else(|| {
                let (binder, _, _) = generic_forms(at.body)
                    .into_iter()
                    .find(|(_, name, _)| Location::new(scope.file, name.span) == location)?;
                let ty = crate::constant_terms::written_type(at.body, binder.annotation)?;
                scalar(at.to(ty)).map(Type::Scalar)
            })
        };
        let key = value(
            key,
            None,
            &Scope {
                parameter: &parameter,
                ..*scope
            },
        )?;
        Step::Entry(Box::new(key))
    };
    Ok(Some((base.to(walk::ungrouped(base.body, base.used)), step)))
}

// ---- The type a part is declared with ----

/// The written type of the constant or the generic value parameter that
/// `at` names.
fn declared<'s>(at: At<'s>, scope: &Scope<'s>) -> Option<Place<'s>> {
    match bound(at, scope)?.1 {
        Binding::Local {
            at: declared,
            kind: LocalKind::GenericParameter,
        } => {
            let (binder, _, _) = generic_forms(at.body)
                .into_iter()
                .find(|(_, name, _)| Location::new(scope.file, name.span) == *declared)?;
            let written = crate::constant_terms::written_type(at.body, binder.annotation)?;
            Some(Place::new(at.to(written), scope.file))
        }
        Binding::Local {
            at: declared,
            kind: LocalKind::Parameter,
        } if scope.arguments.iter().any(|(at, _)| at == declared) => {
            // FN-1, UNIT-13: a followed constant call has supplied this
            // parameter's value. Its annotation types the projections.
            let binder = at.body.declaration.parameters.iter().find(|binder| {
                binder
                    .parameter_name()
                    .is_some_and(|name| Location::new(scope.file, name.span) == *declared)
            })?;
            let written = crate::constant_terms::written_type(at.body, binder.annotation)?;
            Some(Place::new(at.to(written), scope.file))
        }
        Binding::Local { .. } => None,
        Binding::Declarations { .. } => {
            let key = names_constant_of(at, scope)?;
            type_of_constant(scope.program, key)
        }
    }
}

/// The written type of the constant `key` of a module.
fn type_of_constant(program: &Program, key: (usize, usize)) -> Option<Place<'_>> {
    let (body, file) = body_of_declaration(program, key)?;
    Some(Place::new(body.to(constant_type(body.body)?), file))
}

/// The body of a declaration, at its first root, and its file.
fn body_of_declaration(
    program: &Program,
    (module, declaration): (usize, usize),
) -> Option<Placed<'_>> {
    let unit = &program.modules[module];
    let declared = &unit.declarations[declaration];
    let owner = declared.owner?;
    let body = super::body_of(program, owner)?;
    let used = walk::roots(body).next().or_else(|| {
        // A struct with no parent has no root but its fields' types.
        body.declaration
            .members
            .iter()
            .find_map(|member| member.annotation.or(member.default))
    })?;
    Some((At { owner, body, used }, unit.files[declared.file].file))
}

/// GEN-8, GEN-6g: keep the type arguments of a named constant before
/// signatures are available. Packs and omitted defaults still
/// need the full type reader.
pub(super) fn named_type(
    at: At,
    program: &Program,
    file: FileId,
    constants: &Constants,
) -> Option<Type> {
    let inputs = match at.term() {
        Term::Ref(_) => &[][..],
        Term::Apply {
            head: Head::Primitive(Primitive::Specialize),
            inputs,
        } => inputs.get(1..)?,
        _ => return None,
    };
    let path = walk::written_path(at.body, at.used)?;
    let name = walk::path_name(path)?;
    // TYPE-18: the unqualified descriptor type is intrinsic.
    if inputs.is_empty()
        && !path.iter().any(crate::body::TokenSite::is_qualifier)
        && &*name.text == "Type"
    {
        return Some(Type::TypeValue);
    }
    match program.binding_of(at.owner, at.used)? {
        Binding::Local {
            at,
            kind: LocalKind::GenericParameter,
        } if inputs.is_empty() => Some(Type::Parameter {
            name: name.text.to_string(),
            at: *at,
        }),
        Binding::Declarations {
            module,
            declarations,
        } => declarations.iter().find_map(|&declaration| {
            let declared = &program.modules[*module].declarations[declaration];
            match declared.kind {
                DeclarationKind::Enum if inputs.is_empty() => {
                    Some(super::enum_type(program, (*module, declaration)))
                }
                DeclarationKind::Struct => {
                    let body = super::body_of(program, declared.owner?)?;
                    let parameters = &body.declaration.generics;
                    if inputs.len() != parameters.len() {
                        return None;
                    }
                    // GEN-8: use the constructor's bindings for value arguments,
                    // including those that still name an enclosing parameter.
                    if parameters.iter().any(|p| p.policy != Policy::GenericType) {
                        return applied_struct(at, &plain_scope(program, file, constants));
                    }
                    let arguments = inputs
                        .iter()
                        .map(|input| {
                            written_type((at.owner, at.body, input.value), program, file, constants)
                                .map(Argument::Type)
                        })
                        .collect::<Option<_>>()?;
                    Some(Type::Named {
                        widths: None,
                        name: declared.name.clone(),
                        module: *module,
                        declaration,
                        arguments,
                        kind: NamedKind::Struct,
                    })
                }
                _ => None,
            }
        }),
        Binding::Local { .. } => None,
    }
}

/// The struct the written type `place` names.
fn struct_of(place: At, program: &Program) -> Option<(usize, usize)> {
    match program.binding_of(place.owner, place.used)? {
        Binding::Declarations {
            module,
            declarations,
        } => declarations.iter().copied().find_map(|declaration| {
            (program.modules[*module].declarations[declaration].kind == DeclarationKind::Struct)
                .then_some((*module, declaration))
        }),
        Binding::Local { .. } => None,
    }
}

/// True for an `i64`. EXPR-7: brackets read an element of each type whose
/// elements stand in an order by such an index.
fn index(key: &Typed) -> bool {
    key.ty()
        .is_some_and(|ty| fits(ty, &Type::Scalar(Scalar::I64)))
}

/// True where `step` takes an element of a `bytes`. EXPR-7: it is the
/// octet there, an `i64`: a type that is written nowhere, and that has no
/// part of its own, so such a step is the last one a read takes.
fn reads_an_octet<'s>(place: &Place<'s>, step: &Step, scope: &Scope<'s>) -> bool {
    matches!(step, Step::Entry(key) if index(key))
        && scalar(place.clone().held(scope).at) == Some(Scalar::Bytes)
}

/// The property `name` of a scalar (TYPE-2, TYPE-24). As an octet's, its
/// type is written nowhere and has no part of its own.
fn property<'s>(place: &Place<'s>, name: &str, scope: &Scope<'s>) -> Option<ScalarProperty> {
    let scalar = scalar(place.clone().held(scope).at)?;
    Some(scalar.property(name)?.1)
}

/// The written type of the part of a value of type `place` that `step`
/// takes (TYPE-4, EXPR-7). `None` where such a value has no such part, or
/// where its type is not told by what is written there, as that of an
/// octet is not ([`reads_an_octet`]).
fn place_of_part<'s>(place: Place<'s>, step: &mut Step, scope: &Scope<'s>) -> Option<Place<'s>> {
    let place = place.held(scope);
    let at = place.at;
    match (at.form(), step) {
        (WrittenForm::NamedType, Step::Field(name)) => {
            let (of, given) = place.structure(scope.program)?;
            field_annotation(of, given, name, scope.program)
        }
        (WrittenForm::ListType, Step::Entry(key)) if index(key) => {
            Some(place.to(type_input(at.body, at.used)?))
        }
        // EXPR-7: an element of a `str` is a `str` itself.
        (_, Step::Entry(key)) if index(key) && scalar(at) == Some(Scalar::Str) => Some(place),
        (WrittenForm::TupleType, Step::Entry(key)) if index(key) => {
            // EXPR-7: a tuple's index selects the element's type, and a
            // position below zero counts from the end.
            let ConstantValue::Int(index) = key.value else {
                return None;
            };
            let parts = type_parts(at.body, at.used);
            let at_index = position(index, parts.len())?;
            let part = parts.into_iter().nth(at_index)?;
            Some(place.to(part))
        }
        (WrittenForm::DictType, Step::Entry(key)) => {
            let [of_key, of_value] = type_parts(at.body, at.used)[..] else {
                return None;
            };
            let expected = place_type(&place.to(of_key), scope)?;
            // TYPE-8, GEN-5k: a deferred entry must carry the same key as
            // a literal lookup, including the type inside an any key.
            let fitted = fit((**key).clone(), Some(&expected), scope.program).ok()?;
            **key = Typed::of(fitted, Some(expected));
            Some(place.to(of_value))
        }
        _ => None,
    }
}

/// The scalar type that the written type `at` is, where it is one.
fn scalar(at: At) -> Option<Scalar> {
    match at.term() {
        Term::Ref(NameKey::Builtin(word)) => Scalar::from_word(word),
        _ => None,
    }
}

/// Resolve a field's parameter bindings before reading its written type.
fn place_type<'s>(place: &Place<'s>, scope: &Scope<'s>) -> Option<Type> {
    let Place {
        at: place, file, ..
    } = place.clone().resolved(scope);
    written_type(
        (place.owner, place.body, place.used),
        scope.program,
        file,
        scope.constants,
    )
}

/// TYPE-9, TYPE-14: the type of the value that a field or an entry written at
/// `place` holds: of an `atomic<T>` its T, and of an `atomic<T>?` a `T?`.
fn value_type<'s>(place: &Place<'s>, scope: &Scope<'s>) -> Option<Type> {
    let place = place.clone().held(scope);
    if matches!(
        place.at.term(),
        Term::Apply {
            head: Head::Primitive(Primitive::Type(TypeConstructor::Nullable)),
            ..
        }
    ) && let Some(inner) = type_input(place.at.body, place.at.used)
    {
        let inner = place.to(inner).resolved(scope);
        if matches!(
            inner.at.term(),
            Term::Apply {
                head: Head::Primitive(Primitive::Type(TypeConstructor::Atomic)),
                ..
            }
        ) {
            let inner = place_type(&inner.held(scope), scope)?;
            return Some(field_value(scope.program, &Type::Nullable(Box::new(inner))));
        }
    }
    place_type(&place, scope)
}

/// TYPE-9: `ty`, the type of a field, as its value is given: with no `atomic`
/// around it, under its `?` or around an entry. A struct's own type arguments
/// are kept, as they are part of which struct it is (TYPE-3).
fn field_value(program: &Program, ty: &Type) -> Type {
    held_value_as(program, ty, StructArguments::KeepAll, &Type::clone)
}

/// True where `ty` names a generic parameter.
pub(super) fn names_parameter(ty: &Type) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
        &|constant| symbolic(&constant.value),
    )
}

/// What a struct and its parents write of one field (TYPE-4).
struct Field<'s> {
    /// The field's type, where the struct nearest below declares it.
    annotation: Place<'s>,
    /// The default it takes, and what the parameters it may name are given.
    default: Option<(Placed<'s>, Given<'s>)>,
}

/// The field `name` of the struct `of`, whose generic parameters are
/// given `given`. `None` where it has none.
fn field<'s>(
    of: (usize, usize),
    given: Given<'s>,
    name: &str,
    scope: &Scope<'s>,
) -> Option<Field<'s>> {
    let program = scope.program;
    let annotation = field_annotation(of, given.clone(), name, program)?;
    Some(Field {
        annotation,
        default: field_default(of, given, name, program),
    })
}

/// The type of the field `name`, where the struct nearest below declares it.
fn field_annotation<'s>(
    of: (usize, usize),
    given: Given<'s>,
    name: &str,
    program: &'s Program,
) -> Option<Place<'s>> {
    let mut seen = HashSet::from([of]);
    let mut pending = VecDeque::from([(of, given)]);
    while let Some((of, given)) = pending.pop_front() {
        let Some((body, file)) = body_of_declaration(program, of) else {
            continue;
        };
        let here = Place {
            at: body,
            file,
            given,
        };
        if let Some(member) = written_member(body, name)
            && member.policy == Policy::Field
            && let Some(written) = crate::constant_terms::written_type(body.body, member.annotation)
        {
            return Some(here.to(written));
        }
        for (parent, given) in parents(&here, program) {
            if seen.insert(parent) {
                pending.push_back((parent, given));
            }
        }
    }
    None
}

/// The default the field `name` takes, and what the generic parameters it
/// may name are given. UNIT-9: a struct's own default is the field's, and
/// otherwise the last of its parents, in list order, that has one gives it.
fn field_default<'s>(
    of: (usize, usize),
    given: Given<'s>,
    name: &str,
    program: &'s Program,
) -> Option<(Placed<'s>, Given<'s>)> {
    // A struct already read gave none, nor did its parents.
    let mut seen = HashSet::new();
    let mut pending = vec![(of, given)];
    while let Some((of, given)) = pending.pop() {
        if !seen.insert(of) {
            continue;
        }
        let Some((body, file)) = body_of_declaration(program, of) else {
            continue;
        };
        if let Some(default) =
            written_member(body, name).and_then(|member| default_of(body.body, member))
        {
            return Some(((body.to(default), file), given));
        }
        let here = Place {
            at: body,
            file,
            given,
        };
        // The last parent is the next one read.
        pending.extend(parents(&here, program));
    }
    None
}

/// What the struct declared in `body` itself writes of the field `name`.
fn written_member<'s>(body: At<'s>, name: &str) -> Option<&'s Binder> {
    body.body.declaration.members.iter().find(|member| {
        matches!(member.policy, Policy::Field | Policy::Override)
            && member
                .name
                .as_ref()
                .is_some_and(|written| &*written.text == name)
    })
}

/// The parents the struct declared at `here` lists, in order, each with
/// what it gives the parent's generic parameters.
fn parents<'s>(here: &Place<'s>, program: &'s Program) -> Vec<((usize, usize), Given<'s>)> {
    let body = here.at.body;
    body.roots
        .iter()
        .filter(|(slot, _)| matches!(slot, Slot::Base(_)))
        .filter_map(|(_, parent)| here.to(own(body, *parent)).structure(program))
        .collect()
}

// ---- The value of a part ----

/// Where a part is looked for.
enum Source<'s> {
    /// In a value already worked out.
    Value(ConstantValue),
    /// In an expression as it is written, with the written type of its
    /// place where that is known, and what the generic parameters it may
    /// name are given.
    Written(Placed<'s>, Option<Place<'s>>, Given<'s>),
}

/// What taking `steps`, the last first, from the constant `root` comes
/// to, as a value of `ty`. `held` is the read as it is held where that is
/// no value of its own. `None` where it is not worked out.
fn followed(
    root: ConstantValue,
    mut steps: Vec<Step>,
    (ty, held): (&Type, &ConstantValue),
    scope: &Scope,
) -> Result<Option<Typed>, Fault> {
    let program = scope.program;
    let mut constants = scope.constants;
    let failed = failure(Some(ty));
    let mut source = Source::Value(root);
    // An expression that is reached again reads itself, through a constant
    // (UNIT-13) or a default (UNIT-8), which is reported there. Any other
    // chain ends, however long it is.
    let mut followed = HashSet::new();
    loop {
        source = match source {
            Source::Value(ConstantValue::Named {
                module,
                declaration,
                ..
            }) if !steps.is_empty() => {
                let key = (module, declaration);
                // UNIT-13, TST-1: all that its expression reaches is read as
                // the module is released.
                constants = constants.released(program, key).unwrap_or(constants);
                let Some((body, file)) = body_of_declaration(program, key) else {
                    return Ok(None);
                };
                let Some(expression) = constant_expression(body.body) else {
                    return Ok(None);
                };
                let place = type_of_constant(program, key);
                Source::Written((body.to(expression), file), place, Rc::default())
            }
            Source::Value(value) => match steps.pop() {
                None => return Ok(Some(Typed::of(value, Some(ty.clone())))),
                Some(Step::Entry(key)) => match value.entry(&key.value) {
                    Selected::Value(value) => Source::Value(value),
                    Selected::Outside => return Ok(Some(failed)),
                    Selected::Untold => return Ok(None),
                },
                Some(Step::Field(name)) => match property_of(&value, &name) {
                    Some(value) => Source::Value(value),
                    None => return Ok(None),
                },
            },
            Source::Written((at, file), place, given) => {
                let inner = plain_scope(program, file, constants);
                let at = at.to(walk::ungrouped(at.body, at.used));
                if at.missing() {
                    return Err(Fault::Reported);
                }
                if !followed.insert((at.owner, at.used)) {
                    return Err(Fault::Reported);
                }
                // A read of a part of the same type is followed on, and not
                // from inside this one, so that a chain of defaults is of
                // any length.
                let whole_part = steps.is_empty() && reads_a_part_of(at, ty, &inner);
                let Some(taken) = steps.last_mut() else {
                    if whole_part
                        && let Some((base, step)) =
                            with_supplied(&given, &inner, |values| step(at, values))?
                    {
                        if step.fails() {
                            return Ok(Some(failed));
                        }
                        steps.push(step);
                        source = Source::Written((base, file), None, given);
                        continue;
                    }
                    let read = with_supplied(&given, &inner, |values| whole(at, ty, values))?;
                    // A `bytes` made here is no constant that has a name,
                    // and is held as the part it is.
                    if read.is_none()
                        && *ty == Type::Scalar(Scalar::Bytes)
                        && let Some(octets) =
                            with_supplied(&given, &inner, |values| made_octets(at, values))
                    {
                        let read = with_octets(held.clone(), octets);
                        return Ok(Some(Typed::of(read, Some(ty.clone()))));
                    }
                    return Ok(read);
                };
                if let Some(key) = names_constant_of(at, &inner) {
                    // Its failure, or its cycle, is reported where it is
                    // declared.
                    Source::Value(module_constant(&inner, key)?.value)
                } else if let Some((base, step)) =
                    with_supplied(&given, &inner, |values| step(at, values))?
                {
                    if step.fails() {
                        return Ok(Some(failed));
                    }
                    steps.push(step);
                    Source::Written((base, file), None, given)
                } else if let Some(value) = supplied_value(at, &given, &inner) {
                    Source::Value(value)
                } else {
                    let next = place
                        .clone()
                        .and_then(|place| place_of_part(place, taken, &inner));
                    let selected = match taken {
                        Step::Field(name) => {
                            match written_property(at, name, &place, &given, &inner)? {
                                Some(selected) => selected,
                                None => argument(at, name, place, &given, &inner),
                            }
                        }
                        Step::Entry(key) => with_supplied(&given, &inner, |values| {
                            entry(at, key, place, &given, (&inner, values))
                        })?,
                    };
                    steps.pop();
                    match selected {
                        Selected::Value(Source::Written(written, None, given)) => {
                            Source::Written(written, next, given)
                        }
                        Selected::Value(selected) => selected,
                        Selected::Outside => return Ok(Some(failed)),
                        Selected::Untold => return Ok(None),
                    }
                }
            }
        };
    }
}

/// Whether the expression `at` is a read of a part of a constant that is
/// declared with the type `ty`.
fn reads_a_part_of<'s>(at: At<'s>, ty: &Type, scope: &Scope<'s>) -> bool {
    let Ok((base, mut steps)) = read_steps(at, scope) else {
        return false;
    };
    names_constant_of(base, scope).is_some()
        && type_of_steps(base, &mut steps, scope).is_some_and(|(read, _)| read == *ty)
}

/// The value `given` gives the generic value parameter that `at` names.
fn supplied_value<'s>(at: At<'s>, given: &Given<'s>, scope: &Scope<'s>) -> Option<ConstantValue> {
    if given.is_empty() || !matches!(at.term(), Term::Ref(_)) {
        return None;
    }
    let Binding::Local { at: declared, .. } = bound(at, scope)?.1 else {
        return None;
    };
    match given
        .iter()
        .find(|one| one.at == *declared)?
        .constant(scope)?
    {
        (_, Argument::Constant(given)) => Some(given.value.clone()),
        _ => None,
    }
}

/// The expression `at` a part is written with, as a value of the type
/// `ty` its field or entry is declared with (EXPR-5).
fn whole(at: At, ty: &Type, scope: &Scope) -> Result<Option<Typed>, Fault> {
    let read = match value(at, Some(ty), scope) {
        Ok(read) => read,
        // UNIT-13: a part that a value function computes has its value.
        Err(Fault::NotConstant) if scope.constants.followed.is_none() => {
            match super::computed((at.owner, at.used), Some(ty), scope) {
                Ok(read) if read.failed => read,
                Ok(read) => match super::computed::settled(read, ty, scope) {
                    Some(read) => read,
                    None => return Ok(None),
                },
                Err(_) => return Ok(None),
            }
        }
        Err(Fault::NotConstant) => return Ok(None),
        // What is wrong with it is reported where it is written.
        Err(Fault::Failed) => return Err(Fault::Failed),
        Err(_) => return Err(Fault::Reported),
    };
    let read = super::settle_in_scope(read, scope);
    if read.failed {
        return Ok(Some(failure(Some(ty))));
    }
    let read = super::computed::placed(read, ty, scope).map_err(|_| Fault::Reported)?;
    // The default of a generic struct's field may name the struct's own
    // parameter, which is given no value here.
    if symbolic(&read.value) || matches!(read.value, ConstantValue::Unevaluated) {
        return Ok(None);
    }
    Ok(Some(read))
}

/// What a step selects.
pub(crate) enum Selected<T> {
    /// This.
    Value(T),
    /// Nothing: the read, or what it reads, fails where it is evaluated
    /// (EXPR-7).
    Outside,
    /// It is not told here.
    Untold,
}

/// The application the expression `at` is. GEN-14: `S<1>()` is written as two
/// comparisons are, and resolution has left the constructor alone among its
/// readings.
pub(super) fn constructor(mut at: At<'_>) -> At<'_> {
    while let Term::Select {
        subject: None,
        arms,
    } = at.term()
        && let [arm] = arms.as_slice()
        && matches!(arm.test, Match::Static(_))
    {
        at = at.to(arm.body);
    }
    at
}

/// The fields `{width: 3}` writes, each with its value. `None` where `at` is
/// no such.
fn keyed_fields<'s>(at: At<'s>) -> Option<Vec<(&'s str, Use)>> {
    let fields = |entry: &Input| {
        let entry = at.to(entry.value);
        let label = walk::field_name(at.body, operand(entry, Operand::Key)?.value)?;
        Some((&*label.text, operand(entry, Operand::Value)?.value))
    };
    (at.form() == WrittenForm::Keyed)
        .then(|| written_inputs(at).into_iter().filter_map(fields).collect())
}

/// GEN-2, GEN-8: an explicitly applied struct keeps its arguments, in a
/// type annotation as well as in a constructor. Defaults need the full reader.
pub(super) fn applied_struct<'s>(at: At<'s>, scope: &Scope<'s>) -> Option<Type> {
    let program = scope.program;
    let of = struct_of(at, program).or_else(|| match at.term() {
        Term::Apply {
            head: Head::Callable(callee),
            ..
        } => struct_of(at.to(*callee), program),
        _ => None,
    })?;
    let declared = &program.modules[of.0].declarations[of.1];
    let body = super::body_of(program, declared.owner?)?;
    let supplied = Place::new(at, scope.file).supplied(of, program);
    if supplied.len() != body.declaration.generics.len() {
        return None;
    }
    let arguments = supplied
        .iter()
        .map(|one| one.argument(scope))
        .collect::<Option<_>>()?;
    Some(Type::Named {
        name: declared.name.clone(),
        module: of.0,
        declaration: of.1,
        kind: NamedKind::Struct,
        arguments,
        widths: None,
    })
}

/// TYPE-5, EXPR-5: read the fields in declaration order so two spellings
/// of the same complete constructor give one generic argument (UNIT-13).
pub(super) fn inline_struct<'s>(
    at: At<'s>,
    expected: Option<&Type>,
    scope: &Scope<'s>,
) -> Option<Result<Typed, Fault>> {
    let (ty, mut inputs) = match at.term() {
        Term::Apply {
            head: Head::Callable(_),
            inputs,
        } => {
            // GEN-8: in a function a call gives T, `Box<T>(value: x)` is of
            // the type it gives.
            let ty = applied_struct(at, scope)?;
            let ty = super::computed::with_given(ty, scope.arguments, scope)?;
            let mut fields = Vec::new();
            for input in inputs {
                match &input.role {
                    Role::Generic => {}
                    Role::Labelled(label) => fields.push((&*label.text, input.value)),
                    _ => return None,
                }
            }
            (ty, fields)
        }
        _ if at.form() == WrittenForm::Keyed => {
            let fields = keyed_fields(at)?;
            if fields.len() != written_inputs(at).len() {
                return None;
            }
            (expected?.clone(), fields)
        }
        _ => return None,
    };
    let Type::Named {
        module,
        declaration,
        kind: NamedKind::Struct,
        arguments,
        ..
    } = &ty
    else {
        return None;
    };
    let unit = &scope.program.modules[*module];
    let declared = &unit.declarations[*declaration];
    let body = super::body_of(scope.program, declared.owner?)?;
    if body.declaration.abstract_struct {
        return None;
    }
    let of = (*module, *declaration);
    let file = unit.files[declared.file].file;
    let field_types = if body
        .roots
        .iter()
        .any(|(slot, _)| matches!(slot, Slot::Base(_)))
    {
        let structure = match unit.details.get(*declaration) {
            Some(Detail::Struct(structure))
                if !structure.parents.is_empty() && !structure.members.is_empty() =>
            {
                structure
            }
            _ if scope.constants.defer_type_queries => {
                // GEN-8c: the typing pass has the inherited member slots.
                return Some(Ok(Typed::of(
                    ConstantValue::DeferredTypeQuery(at.location(scope.file)),
                    Some(ty.clone()),
                )));
            }
            _ => return None,
        };
        structure
            .members
            .iter()
            .map(|member| {
                Some((
                    member.name.as_str(),
                    member_type(scope.program, of, arguments, &member.name)?,
                ))
            })
            .collect::<Option<Vec<_>>>()?
    } else {
        let bindings: Vec<_> = generic_forms(body)
            .into_iter()
            .zip(arguments)
            .map(|((_, name, _), arg)| (Location::new(file, name.span), arg))
            .collect();
        body.declaration
            .members
            .iter()
            .filter(|member| member.policy == Policy::Field)
            .map(|member| {
                let name = &*member.name.as_ref()?.text;
                let annotation = crate::constant_terms::written_type(body, member.annotation)?;
                let annotation = At {
                    owner: declared.owner?,
                    body,
                    used: annotation,
                };
                let plain = plain_scope(scope.program, file, scope.constants);
                let written = value_type(&Place::new(annotation, file), &plain)?;
                Some((name, substitute_within(&written, &bindings)))
            })
            .collect::<Option<Vec<_>>>()?
    };
    let mut fields = Vec::new();
    let mut failed = false;
    let mut needs_offset = false;
    for (name, place) in field_types {
        let index = inputs.iter().position(|(key, _)| *key == name)?;
        let (_, used) = inputs.swap_remove(index);
        // TYPE-9: an atomic field is given the value itself.
        let place = field_value(scope.program, &substitute_within(&place, scope.arguments));
        let read = super::placed_value(at.to(used), Some(&place), scope).and_then(|read| {
            // ERR-9: fitting the field consumes its evaluation status.
            failed |= read.failed;
            // LEX-12: preserve the offset requirement of evaluated fields.
            needs_offset |= read.needs_offset;
            fit(read, Some(&place), scope.program)
        });
        match read {
            Ok(value) => fields.push((name.to_string(), value)),
            Err(error) => return Some(Err(error)),
        }
    }
    if !inputs.is_empty() {
        return None;
    }
    if at.form() == WrittenForm::Keyed && scope.constants.defer_type_queries {
        // UNIT-13: match the site used by cycles::keyed_literal even
        // where the enclosing expression groups the braces.
        let span = at.body.origin(at.body.term_site(at.used.term)).span;
        scope
            .constants
            .folded_structs
            .borrow_mut()
            .insert(Location::new(scope.file, span));
    }
    Some(Ok(Typed {
        failed,
        needs_offset,
        ..Typed::of(
            ConstantValue::Struct(Box::new(ty.clone()), fields),
            Some(ty),
        )
    }))
}

/// What is written inside a value, with the type of its place where that is
/// known here.
pub(super) type Inside<'s> = Vec<(At<'s>, Option<Type>)>;

/// What a constructor of a struct writes.
pub(super) struct Constructed<'s> {
    /// Each field, with the type it is declared with.
    pub(super) fields: Inside<'s>,
    /// Whether the type of its place decides them all: it is of that struct,
    /// and writes no generic argument.
    placed: bool,
}

/// Each field the constructor `at` of a struct writes, with the type it is
/// declared with where that is known here: `{width: 3}` constructs what
/// `expected`, the type of its place, is. A generic parameter of the struct
/// is what that type gives it, or what the constructor writes for it
/// (GEN-2), and stays in the type where neither does.
/// `None` where `at` constructs none.
pub(super) fn constructed_fields<'s>(
    at: At<'s>,
    expected: Option<&Type>,
    scope: &Scope<'s>,
) -> Option<Constructed<'s>> {
    let program = scope.program;
    let Term::Apply { head, inputs } = at.term() else {
        return None;
    };
    // TYPE-14: what is written for a `T?` constructs a T.
    let place = match expected.map(super::non_null) {
        Some(Type::Named {
            module,
            declaration,
            arguments,
            kind: NamedKind::Struct,
            ..
        }) => Some(((*module, *declaration), arguments)),
        _ => None,
    };
    let (of, written): (_, Vec<(&str, Use)>) = match head {
        Head::Callable(callee) => {
            let of = struct_of(at, program).or_else(|| struct_of(at.to(*callee), program))?;
            let labelled = inputs.iter().filter_map(|input| match &input.role {
                Role::Labelled(label) => Some((&*label.text, input.value)),
                _ => None,
            });
            (of, labelled.collect())
        }
        _ => {
            let entries = keyed_fields(at)?;
            (place?.0, entries)
        }
    };
    let given = place.filter(|(named, _)| *named == of);
    let constructor = Place::new(at, scope.file);
    let supplied = constructor.supplied(of, program);
    let (body, file) = body_of_declaration(program, of)?;
    let own: Vec<Location> = (generic_forms(body.body).iter())
        .map(|(_, name, _)| Location::new(file, name.span))
        .collect();
    let declared = |name: &str| {
        let ty = match given {
            Some((_, arguments)) => member_type(program, of, arguments, name)?,
            None => {
                let written = field_annotation(of, supplied.clone(), name, program)?;
                applied_type(&written, scope)?
            }
        };
        let ty = substitute_within(&ty, scope.arguments);
        // What a parameter of another declaration gives is not told.
        let of_another = |part: &Type| match part {
            Type::Parameter { at, .. } => !own.contains(at),
            _ => false,
        };
        (given.is_some() || !ty.any_part(&of_another, &|_| false)).then_some(ty)
    };
    let fields: Inside = written
        .into_iter()
        .map(|(name, used)| (at.to(used), declared(name)))
        .collect();
    Some(Constructed {
        placed: given.is_some()
            && inputs.iter().all(|input| input.role != Role::Generic)
            && fields.iter().all(|(_, ty)| ty.is_some()),
        fields,
    })
}

/// The type written at `place`, with what is given for the generic parameters
/// in it. A parent's are what the struct below writes for them (TYPE-4). Only
/// those that the type names are read: each may name all of the next struct's,
/// so that reading every one would double the work at each parent.
fn applied_type<'s>(place: &Place<'s>, scope: &Scope<'s>) -> Option<Type> {
    let place = place.clone().resolved(scope);
    let ty = place_type(&place, scope)?;
    let sized = ty.any_part(&|_| false, &|constant| symbolic(&constant.value));
    let named = |one: &Supplied| match one.annotation {
        Some(_) => sized,
        None => ty.any_part(
            &|part| matches!(part, Type::Parameter { at, .. } if *at == one.at),
            &|_| false,
        ),
    };
    let given: Vec<(Location, Argument)> = (place.given.iter())
        .filter(|one| named(one))
        .filter_map(|one| {
            let given = match one.annotation {
                Some(_) => one.argument(scope)?,
                None => Argument::Type(applied_type(&one.source, scope)?),
            };
            Some((one.at, given))
        })
        .collect();
    let given: Vec<_> = given.iter().map(|(at, given)| (*at, given)).collect();
    Some(substitute_within(&ty, &given))
}

/// Adds to `places` the expression `at`, given to a place of the type `ty`.
/// Where a generic parameter leaves a part of that type open, and `at` writes
/// the parts, itself or in the arm of an `if` that is taken, each is added with
/// its own type instead. Returns whether a guard of such an `if` fails: to
/// evaluate it again could pass the limits, and lose that (CTRL-10, ERR-9).
pub(super) fn typed_parts<'s>(
    at: At<'s>,
    ty: Type,
    scope: &Scope<'s>,
    places: &mut Vec<(At<'s>, Type)>,
) -> bool {
    let at = constructor(at.to(walk::ungrouped(at.body, at.used)));
    let whole = super::unknown(super::non_null(&ty)) || !names_a_type(&ty);
    if !whole {
        // A guard that waits for an instance is met again where `at` is judged.
        match chosen(at, scope, &mut Vec::new()) {
            Some(Chosen::Fails) => return true,
            Some(Chosen::Arm(taken)) => return typed_parts(taken, ty, scope, places),
            Some(Chosen::Open) | None => {}
        }
    }
    let inside = (!whole)
        .then(|| {
            elements(at, Some(&ty)).or_else(|| {
                constructed_fields(at, Some(&ty), scope)
                    .filter(|written| written.placed)
                    .map(|written| written.fields)
            })
        })
        .flatten();
    let Some(inside) = inside else {
        places.push((at, ty));
        return false;
    };
    let mut fails = false;
    for (part, ty) in inside {
        if let Some(ty) = ty {
            fails |= typed_parts(part, ty, scope, places);
        }
    }
    fails
}

/// Whether a generic parameter decides a type in `ty`, and not a size alone.
pub(super) fn names_a_type(ty: &Type) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
        &|_| false,
    )
}

/// Whether one generic parameter decides a type in both. A member of a pack
/// may be any.
pub(super) fn share_a_type(one: &Type, other: &Type) -> bool {
    let member = |part: &Type| matches!(part, Type::PackMember { .. });
    one.any_part(&member, &|_| false)
        || other.any_part(&member, &|_| false)
        || one.any_part(
            &|part| {
                let Type::Parameter { at, .. } = part else {
                    return false;
                };
                other.any_part(
                    &|part| matches!(part, Type::Parameter { at: given, .. } if given == at),
                    &|_| false,
                )
            },
            &|_| false,
        )
}

/// The type of the field `name` of the struct `of`, a parent's among them,
/// applied to `arguments`.
fn member_type(
    program: &Program,
    of: (usize, usize),
    arguments: &[Argument],
    name: &str,
) -> Option<Type> {
    let Detail::Struct(read) = &program.modules[of.0].details[of.1] else {
        return None;
    };
    let member = read.members.iter().find(|member| member.name == name)?;
    let given: Vec<_> = (read.generics.iter().map(|generic| generic.at))
        .zip(arguments)
        .collect();
    (read.generics.len() == arguments.len()).then(|| substitute_within(&member.ty, &given))
}

/// Each element, key and value the collection or the tuple written at `at`
/// holds, whose place has the type `expected`. `None` for anything else.
pub(super) fn elements<'s>(at: At<'s>, expected: Option<&Type>) -> Option<Inside<'s>> {
    let Term::Apply {
        head: Head::Primitive(Primitive::Aggregate(_)),
        inputs,
    } = at.term()
    else {
        return None;
    };
    let expected = super::non_null(expected?);
    let written = (inputs.iter())
        .filter(|input| input.role == Role::Positional)
        .map(|input| at.to(input.value));
    match expected {
        Type::List { element, .. } | Type::Set(element) => Some(
            written
                .map(|used| (used, Some((**element).clone())))
                .collect(),
        ),
        Type::Tuple(types) => Some(written.zip(types.iter().cloned().map(Some)).collect()),
        Type::Dict { key, value, .. } => Some(
            written
                .flat_map(|entry| {
                    [(Operand::Key, key), (Operand::Value, value)]
                        .into_iter()
                        .filter_map(move |(part, ty)| {
                            let used = operand(entry, part)?.value;
                            Some((entry.to(used), Some((**ty).clone())))
                        })
                })
                .collect(),
        ),
        _ => None,
    }
}

/// Each entry that the collection or the tuple written at `at` holds, a key
/// and a value apart, where its place gives them no type. `None` for anything
/// else.
pub(super) fn entries(at: At<'_>) -> Option<Inside<'_>> {
    let Term::Apply {
        head: Head::Primitive(Primitive::Aggregate(_)),
        ..
    } = at.term()
    else {
        return None;
    };
    let mut inside = Vec::new();
    for input in written_inputs(at) {
        let entry = at.to(input.value);
        match (operand(entry, Operand::Key), operand(entry, Operand::Value)) {
            (Some(key), Some(given)) => {
                inside.extend([key, given].map(|side| (entry.to(side.value), None)));
            }
            _ => inside.push((entry, None)),
        }
    }
    Some(inside)
}

/// The date or clock property `name` of `value`, an `i64` (TYPE-2). `None`
/// for any other member, and of a value that is not known.
fn property_of(value: &ConstantValue, name: &str) -> Option<ConstantValue> {
    let ConstantValue::Temporal(parts) = value else {
        return None;
    };
    let (_, property) = temporal_type(parts).property(name)?;
    parts.property(property).map(ConstantValue::Int)
}

/// The property `name` of the scalar written at `at`, whose place has the
/// written type `place`: the scalar is worked out first, as a `str` is for
/// its character. `None` where the place is no scalar with that property.
fn written_property<'s>(
    at: At<'s>,
    name: &str,
    place: &Option<Place<'s>>,
    given: &Given<'s>,
    scope: &Scope<'s>,
) -> Result<Option<Selected<Source<'s>>>, Fault> {
    let Some(place) = place else {
        return Ok(None);
    };
    if property(place, name, scope).is_none() {
        return Ok(None);
    }
    let Some(of) = scalar(place.clone().held(scope).at) else {
        return Ok(None);
    };
    let read = with_supplied(given, scope, |values| whole(at, &Type::Scalar(of), values))?;
    Ok(Some(match read {
        Some(read) if read.failed => Selected::Outside,
        Some(read) => match property_of(&read.value, name) {
            Some(value) => Selected::Value(Source::Value(value)),
            None => Selected::Untold,
        },
        None => Selected::Untold,
    }))
}

/// What the constructor `at` gives the field `name`: its argument, or the
/// field's default, or null (TYPE-5). `within` is what the generic
/// parameters that the constructor's own arguments may name are given.
fn argument<'s>(
    at: At<'s>,
    name: &str,
    place: Option<Place<'s>>,
    within: &Given<'s>,
    scope: &Scope<'s>,
) -> Selected<Source<'s>> {
    let program = scope.program;
    let at = constructor(at);
    let Term::Apply { head, inputs } = at.term() else {
        return Selected::Untold;
    };
    let place = place.map(|place| place.held(scope));
    let mut given = None;
    let of = match head {
        // `Settings(width: 3)`, `Box<i64>(value: 3)`.
        Head::Callable(callee) => {
            for input in inputs {
                match &input.role {
                    Role::Labelled(label) if &*label.text == name => {
                        given = given.or(Some(input.value));
                    }
                    Role::Labelled(_) | Role::Generic => {}
                    // A constructor takes no other argument.
                    _ => return Selected::Untold,
                }
            }
            struct_of(at, program).or_else(|| struct_of(at.to(*callee), program))
        }
        // `{width: 3}`, a struct where its place expects one.
        _ => keyed_fields(at).and_then(|fields| {
            let mut labelled = fields.into_iter().filter(|(label, _)| *label == name);
            given = labelled.next().map(|(_, value)| value);
            place
                .as_ref()
                .and_then(|place| struct_of(place.at, program))
        }),
    };
    let Some(of) = of else {
        return Selected::Untold;
    };
    if let Some(given) = given {
        let given = (at.to(given), scope.file);
        return Selected::Value(Source::Written(given, None, within.clone()));
    }
    // GEN-2: the constructor writes the struct's generic arguments, or
    // takes those of the type its place has.
    let constructor = Place {
        at,
        file: scope.file,
        given: within.clone(),
    };
    let mut supplied = constructor.supplied(of, program);
    if supplied.is_empty()
        && let Some((expected, given)) = place.and_then(|place| place.structure(program))
        && expected == of
    {
        supplied = given;
    }
    match field(of, supplied, name, scope) {
        Some(Field {
            default: Some((default, supplied)),
            ..
        }) => Selected::Value(Source::Written(default, None, supplied)),
        // "An optional field with no default may be left out too, and is
        // then null."
        Some(Field { annotation, .. })
            if annotation.clone().held(scope).at.form() == WrittenForm::NullableType =>
        {
            Selected::Value(Source::Value(ConstantValue::Null))
        }
        _ => Selected::Untold,
    }
}

/// The entry `key` of the `str`, the list, the tuple or the dictionary
/// written at `at`, whose place has the written type `place`. Its values are
/// read in `values`, the scope with what `within` gives the generic
/// parameters they may name in place.
fn entry<'s>(
    at: At<'s>,
    key: &Typed,
    place: Option<Place<'s>>,
    within: &Given<'s>,
    (scope, values): (&Scope<'s>, &Scope<'_>),
) -> Result<Selected<Source<'s>>, Fault> {
    let Some(place) = place.map(|place| place.held(scope)) else {
        return Ok(Selected::Untold);
    };
    // EXPR-7: a character of a `str` is no expression of its own, so the
    // `str` is worked out first.
    if scalar(place.at) == Some(Scalar::Str) {
        return Ok(match whole(at, &Type::Scalar(Scalar::Str), values)? {
            Some(text) if text.failed => Selected::Outside,
            Some(text) => match text.value.entry(&key.value) {
                Selected::Value(character) => Selected::Value(Source::Value(character)),
                Selected::Outside => Selected::Outside,
                Selected::Untold => Selected::Untold,
            },
            None => Selected::Untold,
        });
    }
    // An octet of a `bytes` is none either.
    if scalar(place.at) == Some(Scalar::Bytes) {
        return Ok(match (octets(at, values), &key.value) {
            (Some(octets), ConstantValue::Int(index)) => match octets.at(*index) {
                Some(octet) => Selected::Value(Source::Value(ConstantValue::Int(octet.into()))),
                None => Selected::Outside,
            },
            _ => Selected::Untold,
        });
    }
    let entries = written_inputs(at);
    let written = |used: Use| {
        let entry = (at.to(used), scope.file);
        Selected::Value(Source::Written(entry, None, within.clone()))
    };
    Ok(match (place.at.form(), at.form()) {
        (WrittenForm::ListType, WrittenForm::Sequence)
        | (WrittenForm::TupleType, WrittenForm::Tuple | WrittenForm::SequencePair) => {
            if entries
                .iter()
                .any(|entry| matches!(entry.role, Role::Spread))
            {
                return Ok(Selected::Untold);
            }
            let ConstantValue::Int(index) = key.value else {
                return Ok(Selected::Untold);
            };
            match position(index, entries.len()) {
                Some(position) => written(entries[position].value),
                None => Selected::Outside,
            }
        }
        (WrittenForm::DictType, WrittenForm::Sequence | WrittenForm::Keyed) => {
            let Some(of_key) = type_input(place.at.body, place.at.used)
                .and_then(|of_key| place_type(&place.to(of_key), scope))
            else {
                return Ok(Selected::Untold);
            };
            let Ok(wanted) = fit(key.clone(), Some(&of_key), scope.program) else {
                return Ok(Selected::Untold);
            };
            // The last entry of a key is the one a dictionary holds.
            for entry in entries.iter().rev() {
                let entry = at.to(entry.value);
                let (Some(of), Some(given)) =
                    (operand(entry, Operand::Key), operand(entry, Operand::Value))
                else {
                    return Ok(Selected::Untold);
                };
                let read = value(at.to(of.value), Some(&of_key), values)
                    .and_then(|read| fit(read, Some(&of_key), scope.program));
                match read {
                    Ok(read) => match read.equals(&wanted) {
                        Some(true) => return Ok(written(given.value)),
                        Some(false) => {}
                        None => return Ok(Selected::Untold),
                    },
                    Err(Fault::NotConstant) => return Ok(Selected::Untold),
                    Err(_) => return Err(Fault::Reported),
                }
            }
            Selected::Outside
        }
        _ => Selected::Untold,
    })
}

/// The octets the expression `at`, of a `bytes`, comes to: those of a
/// constant or of a part of one, or [`made_octets`]. `None` where they are
/// not worked out here.
fn octets(at: At, scope: &Scope) -> Option<Octets> {
    let at = at.to(walk::ungrouped(at.body, at.used));
    if at.missing() {
        return None;
    }
    if !matches!(at.term(), Term::Ref(_)) && !reads_a_part(at) {
        return made_octets(at, scope);
    }
    match value(at, Some(&Type::Scalar(Scalar::Bytes)), scope)
        .ok()?
        .value
    {
        ConstantValue::Octets { octets, .. } => Some(octets),
        _ => None,
    }
}

/// The octets of a `bytes` that `at` makes: of core's `convert` of a
/// constant `str`, its UTF-8, and of two joined by `+` (OPS-1).
pub(super) fn made_octets(at: At, scope: &Scope) -> Option<Octets> {
    let at = at.to(walk::ungrouped(at.body, at.used));
    if let Term::Apply {
        head: Head::Identity(CoreName::Binary(BinaryOperator::Add)),
        ..
    } = at.term()
    {
        if walk::configured(at.body, at.used) {
            return None;
        }
        let (left, right, _) = super::operands(at).ok()?;
        return Some(Octets::joined(octets(left, scope)?, octets(right, scope)?));
    }
    let text = converted(at, scope)?;
    let of = |read: Result<Typed, Fault>| match read.ok()?.value {
        ConstantValue::Str(text) => Some(Octets::of(&text)),
        _ => None,
    };
    // UNIT-13: a constant "has that one value wherever it is read", so its
    // octets are made once, for whichever name of it is converted.
    let Some(key) = first_name(text, scope) else {
        return of(value(text, Some(&Type::Scalar(Scalar::Str)), scope));
    };
    if let Some(octets) = scope.constants.texts.borrow().get(&key) {
        return Some(octets.clone());
    }
    let octets = of(module_constant(scope, key))?;
    (scope.constants.texts.borrow_mut()).insert(key, octets.clone());
    Some(octets)
}

/// The constant that `at` names, or the one that names no other where each
/// names the next (UNIT-13). `None` where `at` names none.
fn first_name(at: At, scope: &Scope) -> Option<(usize, usize)> {
    let key = names_constant_of(at.to(walk::ungrouped(at.body, at.used)), scope)?;
    // The reader that works it out is the one that keeps its names.
    let constants = (scope.constants.released(scope.program, key)).unwrap_or(scope.constants);
    if !constants.worked().known.borrow().contains_key(&key) {
        // Working it out finds what it names.
        module_constant(scope, key).ok()?;
    }
    let first = constants.first_names.borrow().get(&key).copied();
    Some(first.unwrap_or(key))
}

/// Keeps which constant `key` is one more name of, where its expression `at`
/// names one, which has been worked out.
pub(super) fn keep_name(key: (usize, usize), at: At, scope: &Scope) {
    if let Some(first) = first_name(at, scope) {
        (scope.constants.first_names.borrow_mut()).insert(key, first);
    }
}

/// What core's `convert` is given in the call `at`, by position or by its
/// parameter's name (EXPR-2), where that is all the call says but for the
/// types of a `bytes` made of a `str`.
fn converted<'b>(at: At<'b>, scope: &Scope) -> Option<At<'b>> {
    let Term::Apply {
        head: Head::Callable(callee),
        inputs,
    } = at.term()
    else {
        return None;
    };
    let Binding::Declarations {
        module,
        declarations,
    } = bound(at.to(*callee), scope)?.1
    else {
        return None;
    };
    let of = &scope.program.modules[*module].declarations;
    if Some(*module) != scope.program.core()
        || !(declarations.iter()).all(|&declaration| of[declaration].name == "convert")
    {
        return None;
    }
    let operator = (declarations.iter().map(|&declaration| &of[declaration]))
        .find(|declared| declared.kind == DeclarationKind::Operator)?;
    let public = scope.program.body_tree.owner(operator.typing_owner());
    let taken = public.declaration.parameters.first()?.name.as_ref()?;
    let mut given = None;
    // GEN-8: the types written are `convert<T, V, O>`'s, in that order.
    let mut types = [Scalar::Bytes, Scalar::Str, Scalar::Bytes].into_iter();
    for input in inputs {
        let value = at.to(input.value);
        match &input.role {
            Role::Generic if scalar(value.own()) == Some(types.next()?) => {}
            Role::Positional if given.is_none() => given = Some(value),
            Role::Labelled(label) if given.is_none() && label.text == taken.text => {
                given = Some(value);
            }
            _ => return None,
        }
    }
    given
}

/// `read`, a `bytes` held as what names it, with its octets.
pub(super) fn with_octets(read: ConstantValue, octets: Octets) -> ConstantValue {
    match read {
        // Its own octets are the ones it has.
        read @ ConstantValue::Octets { .. } => read,
        read => ConstantValue::Octets {
            read: Box::new(read),
            octets,
        },
    }
}

/// True where a key is a boolean, or holds one or a lookup by one.
fn boolean_key(key: &ConstantValue) -> bool {
    match key {
        ConstantValue::Bool(_) => true,
        ConstantValue::Boxed(_, inner, _) => boolean_key(inner),
        ConstantValue::Tuple(parts) => parts.iter().any(boolean_key),
        key => has_boolean_index(key),
    }
}

/// GEN-17: whether a projection uses a boolean dictionary key.
pub(super) fn has_boolean_index(value: &ConstantValue) -> bool {
    match value {
        ConstantValue::Entry(base, key, _) => boolean_key(key) || has_boolean_index(base),
        ConstantValue::Field(base, _, _)
        | ConstantValue::Boxed(_, base, _)
        | ConstantValue::BoxRead(_, base)
        | ConstantValue::Compared(base, _)
        | ConstantValue::Unary(_, base)
        | ConstantValue::Constructed { from: base, .. } => has_boolean_index(base),
        ConstantValue::Binary(_, left, right) | ConstantValue::RangeLength(left, right) => {
            has_boolean_index(left) || has_boolean_index(right)
        }
        _ => false,
    }
}

/// The position the index `index` reads in a list of `length`: one below
/// zero counts from the end (EXPR-7).
pub(crate) fn position(index: i64, length: usize) -> Option<usize> {
    let length = i64::try_from(length).ok()?;
    let index = if index < 0 { index + length } else { index };
    usize::try_from(index).ok().filter(|_| index < length)
}

/// The entries and fields of a constant.
#[ext(ConstantParts)]
impl ConstantValue {
    /// What `self[key]` selects of a `str`, of a `bytes` whose octets are
    /// known, or of a list or a tuple whose
    /// elements are worked out, or of a dictionary. The type of a tuple's read has held its
    /// index within its length.
    pub(crate) fn entry(&self, key: &ConstantValue) -> Selected<ConstantValue> {
        match (self, key) {
            (
                ConstantValue::List(values) | ConstantValue::Tuple(values),
                ConstantValue::Int(index),
            ) => match position(*index, values.len()) {
                Some(position) => Selected::Value(values[position].clone()),
                None => Selected::Outside,
            },
            (ConstantValue::Octets { octets, .. }, ConstantValue::Int(index)) => {
                match octets.at(*index) {
                    Some(octet) => Selected::Value(ConstantValue::Int(octet.into())),
                    None => Selected::Outside,
                }
            }
            (ConstantValue::Str(text), ConstantValue::Int(index)) => {
                match crate::hir::character_at(text, *index) {
                    Some(character) => Selected::Value(ConstantValue::Str(character)),
                    None => Selected::Outside,
                }
            }
            (ConstantValue::Dict(..), key) => {
                // EXPR-9, GEN-7l: a later local key can still replace a
                // known entry. Keep the whole read until its inputs settle.
                if self.pending_local_entries() {
                    return Selected::Untold;
                }
                let mut told = true;
                for (name, value) in self.entries() {
                    match name.equals(key) {
                        Some(true) => return Selected::Value(value.clone()),
                        Some(false) => {}
                        None => told = false,
                    }
                }
                if told {
                    Selected::Outside
                } else {
                    Selected::Untold
                }
            }
            _ => Selected::Untold,
        }
    }

    /// `of[key]`: the element, or the read held as it is where `of` or
    /// `key` is not known yet.
    pub(crate) fn entry_of(
        of: &ConstantValue,
        key: &ConstantValue,
        projection: ProjectionType,
    ) -> ConstantValue {
        match of.entry(key) {
            Selected::Value(value) => return value,
            Selected::Outside => return ConstantValue::Unevaluated,
            Selected::Untold => {}
        }
        let read = || ConstantValue::Entry(Box::new(of.clone()), Box::new(key.clone()), projection);
        match (of, key) {
            (ConstantValue::Unknown, _) | (_, ConstantValue::Unknown) => ConstantValue::Unknown,
            (_, ConstantValue::Unevaluated) => ConstantValue::Unevaluated,
            // TYPE-8, EXPR-7: an unresolved comparison can depend on a
            // boxed payload in the dictionary or in the supplied key.
            (ConstantValue::Dict(..), _) => read(),
            (ConstantValue::Str(_) | ConstantValue::List(_) | ConstantValue::Tuple(_), _)
                if key.unsettled() || of.unsettled() =>
            {
                read()
            }
            (of, _) if of.unsettled() => read(),
            _ => ConstantValue::Unevaluated,
        }
    }

    /// Evaluate a known date or clock property (TYPE-2). A deferred field
    /// read keeps its declared box and nullability facts (EXPR-7, TYPE-14).
    pub(crate) fn field_of(
        of: &ConstantValue,
        name: &str,
        projection: ProjectionType,
    ) -> ConstantValue {
        if let ConstantValue::Struct(_, fields) = of
            && let Some((_, field)) = fields.iter().find(|(key, _)| key == name)
        {
            return field.clone();
        }
        if let Some(value) = property_of(of, name) {
            return value;
        }
        match of {
            ConstantValue::Unknown => ConstantValue::Unknown,
            of if of.unsettled() => {
                ConstantValue::Field(Box::new(of.clone()), name.to_string(), projection)
            }
            _ => ConstantValue::Unevaluated,
        }
    }

    /// True for a generic value parameter, a constant held by its name,
    /// and an expression of one.
    pub(crate) fn unsettled(&self) -> bool {
        matches!(
            self,
            ConstantValue::Parameter { .. }
                | ConstantValue::Named { .. }
                | ConstantValue::Constructed { .. }
                | ConstantValue::PackKeyMembership { .. }
                | ConstantValue::Unary(..)
                | ConstantValue::Binary(..)
                | ConstantValue::Choice(..)
                | ConstantValue::Field(..)
                | ConstantValue::Entry(..)
                | ConstantValue::Octets { .. }
        )
    }
}

#[cfg(test)]
mod tests {
    use hgl_source::{SourceMap, Span};

    use super::*;
    use crate::constant::fails_when_given;

    /// EXPR-7: `S[I]` with `S` given alone is held as the read of that
    /// text, and is a character, or a failure, once `I` is given too.
    #[test]
    fn a_text_given_before_its_index_holds_the_read() {
        let file = SourceMap::new()
            .add("m.hgl", "S I")
            .expect("a short source is taken");
        let (text_at, index_at) = (
            Location::new(file, Span::new(0, 1)),
            Location::new(file, Span::new(2, 3)),
        );
        let parameter = |name: &str, at| ConstantValue::Parameter {
            name: name.to_string(),
            at,
        };
        let read = ConstantValue::entry_of(
            &parameter("S", text_at),
            &parameter("I", index_at),
            ProjectionType::default(),
        );
        let text = |at| (at == text_at).then(|| ConstantValue::Str("né".to_string()));
        let held = read.substituted(&text);
        assert!(!fails_when_given(&read, &text));
        assert!(matches!(&held, ConstantValue::Entry(of, _, _)
            if matches!(&**of, ConstantValue::Str(text) if text == "né")));

        for (index, character) in [(1, Some("é")), (-2, Some("n")), (2, None), (-3, None)] {
            let given = |at| (at == index_at).then_some(ConstantValue::Int(index));
            assert_eq!(
                fails_when_given(&held, &given),
                character.is_none(),
                "{index}"
            );
            let settled = held.substituted(&given);
            assert!(
                match character {
                    Some(character) =>
                        matches!(&settled, ConstantValue::Str(text) if text == character),
                    None => matches!(settled, ConstantValue::Unevaluated),
                },
                "{index}"
            );
        }
    }
}
