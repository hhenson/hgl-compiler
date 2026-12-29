//! Identify written types, constant operands and generic defaults for
//! compile-time evaluation (layer 5). The declaration reader uses the same
//! body-tree queries when it reads those positions.

use hgl_diagnostics::Location;
use hgl_lexer::literal::{decode_integer, decode_temporal};
use hgl_source::FileId;

use crate::body::terms::{Binder, Head, Policy, Primitive, TypeConstructor};
use crate::body::walk::{own, reached, references};
use crate::body::{
    OriginId, OwnerBody, OwnerId, OwnerRole, Slot, Term, TokenSite, Use, WrittenForm,
};
use crate::hir::{CalendarDate, ClockTime, Temporal};
use crate::program::{Binding, DeclarationKind, LocalKind, Program};
use crate::resolve::type_position;
use crate::type_facts::temporal_type;
use crate::types::{Argument, Scalar};

/// ERR-9: true for a child the parser found missing: an empty gap at an
/// insertion site, where the parser's tree has no node. A missing child
/// is the parser's report and no term's meaning, so the reader tells it
/// by its origin.
pub(crate) fn missing(body: &OwnerBody, used: Use) -> bool {
    body.origin(used.at).form == WrittenForm::Missing
}

/// The parts written directly inside the type `used` is, in written
/// order: the operands of a type constructor. A function type's inputs
/// stand inside their own nodes, a pack member writes names, and a
/// named type's arguments stand in its argument list: none of those
/// has a part of its own.
pub(crate) fn type_parts(body: &OwnerBody, used: Use) -> Vec<Use> {
    let used = own(body, used);
    match body.term(used.term) {
        Term::Apply {
            head: Head::Primitive(Primitive::Type(constructor)),
            inputs,
        } if !matches!(
            constructor,
            TypeConstructor::Function(_) | TypeConstructor::PackMember
        ) =>
        {
            inputs
                .iter()
                .map(|input| input.value)
                .filter(|value| !missing(body, *value))
                .collect()
        }
        _ => Vec::new(),
    }
}

/// The first part of the type `used` that is a type ([`type_parts`]).
pub(crate) fn type_input(body: &OwnerBody, used: Use) -> Option<Use> {
    type_parts(body, used)
        .into_iter()
        .find(|part| type_position(body, *part))
}

/// `used`, where it is written and is a type.
pub(crate) fn written_type(body: &OwnerBody, used: Option<Use>) -> Option<Use> {
    used.filter(|used| !missing(body, *used) && type_position(body, *used))
}

/// The written type of a constant's declaration: of its type and its
/// value, in written order, the first that is a type.
pub(crate) fn constant_type(body: &OwnerBody) -> Option<Use> {
    [body.root(Slot::Type), body.root(Slot::Value)]
        .into_iter()
        .find_map(|root| written_type(body, root))
}

/// The expression of a constant's declaration: of its type and its
/// value, in written order, the first that is not its written type.
pub(crate) fn constant_expression(body: &OwnerBody) -> Option<Use> {
    let written = constant_type(body);
    [body.root(Slot::Type), body.root(Slot::Value)]
        .into_iter()
        .flatten()
        .filter(|root| !missing(body, *root))
        .find(|root| Some(*root) != written)
}

/// The written default of a binder, when one is written after its `=`.
pub(crate) fn default_of(body: &OwnerBody, binder: &Binder) -> Option<Use> {
    binder.default.filter(|default| !missing(body, *default))
}

/// Whether the typing pass checks the expression `used` of `owner` where it is
/// written, and reports each operand in it that its operator does not take: in
/// a constant's value (UNIT-13), and in the default of a generic value
/// parameter where no call decides a type in it: one that names no generic
/// parameter but a value parameter of a type that names none, `const flag:
/// bool`. Such a default that names one is checked there where it reads a
/// `zoned_datetime` with no offset, and otherwise at the call (GEN-2d, items 7
/// and 8).
pub(crate) fn checked_where_written(program: &Program, (owner, used): (OwnerId, Use)) -> bool {
    let body = program.body_tree.owner(owner);
    let holds = |root: Use| {
        reached(body, [root])
            .iter()
            .any(|part| part.term == used.term)
    };
    if body.declaration.role == OwnerRole::Constant {
        return constant_expression(body).is_some_and(holds);
    }
    let names_one = |root: Use| names_generic_parameter(program, (owner, root));
    let fixed = |at: Location| {
        (body.declaration.generics.iter())
            .find(|generic| (generic.name.as_ref()).is_some_and(|name| name.span == at.span))
            .is_some_and(|generic| {
                generic.policy == Policy::GenericValue && !generic.annotation.is_some_and(names_one)
            })
    };
    (body.declaration.generics.iter()).any(|generic| {
        default_of(body, generic).is_some_and(|default| {
            holds(default) && generic_parameters(program, (owner, default)).all(fixed)
        }) && !generic.annotation.is_some_and(names_one)
    })
}

/// Whether the expression or type `used` of `owner` names a generic parameter.
pub(crate) fn names_generic_parameter(program: &Program, (owner, used): (OwnerId, Use)) -> bool {
    generic_parameters(program, (owner, used)).next().is_some()
}

/// The generic parameters that `used` of `owner` names, by where each is
/// declared.
fn generic_parameters(
    program: &Program,
    (owner, used): (OwnerId, Use),
) -> impl Iterator<Item = Location> + '_ {
    references(program.body_tree.owner(owner), used).filter_map(move |used| {
        match program.binding_of(owner, used) {
            Some(Binding::Local {
                kind: LocalKind::GenericParameter,
                at,
            }) => Some(*at),
            _ => None,
        }
    })
}

/// GEN-2d: take defaults whose diagnostics are judged separately.
pub(crate) fn take_defaults(
    found: &mut [Option<Argument>],
    mut read: impl FnMut(usize, &[Option<Argument>]) -> Option<Argument>,
    bind: impl FnMut(&mut [Option<Argument>]),
) {
    let read =
        |index, state: &[Option<Argument>]| Ok::<_, std::convert::Infallible>(read(index, state));
    let _ = try_take_defaults(found, read, bind);
}

/// GEN-2d: fill all reachable defaults before rebinding requirements.
/// A pass can only fill empty slots, so even forward references and
/// cycles terminate. The caller decides which slots to reserve or reject.
pub(crate) fn try_take_defaults<E>(
    found: &mut [Option<Argument>],
    mut read: impl FnMut(usize, &[Option<Argument>]) -> Result<Option<Argument>, E>,
    mut bind: impl FnMut(&mut [Option<Argument>]),
) -> Result<(), E> {
    loop {
        let mut taken = false;
        loop {
            let mut changed = false;
            for index in 0..found.len() {
                if found[index].is_none()
                    && let Some(argument) = read(index, found)?
                {
                    found[index] = Some(argument);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
            taken = true;
        }
        if !taken {
            return Ok(());
        }
        bind(found);
    }
}

/// GEN-2: generic parameter defaults applied when a bare struct `NamedType`
/// omits `<...>`, if every generic parameter is a value parameter with a
/// default: the struct's file and owner, and each default's use there.
pub(crate) fn bare_struct_generic_defaults(
    program: &Program,
    module: usize,
    declaration: usize,
) -> Option<(FileId, OwnerId, Vec<Use>)> {
    let unit = program.modules.get(module)?;
    let declared = unit.declarations.get(declaration)?;
    if declared.kind != DeclarationKind::Struct {
        return None;
    }
    let owner = declared.owner?;
    let body = program.body_tree.owners.get(owner.index())?;
    let forms = generic_forms(body);
    if forms.is_empty() {
        return None;
    }
    let defaults = forms
        .into_iter()
        .map(|(parameter, _, form)| match form {
            Form::Value => default_of(body, parameter),
            Form::Plain | Form::Pack(..) => None,
        })
        .collect::<Option<Vec<_>>>()?;
    Some((unit.files[declared.file].file, owner, defaults))
}

/// What a generic parameter is written as.
pub(crate) enum Form {
    /// `T`
    Plain,
    /// `...Ts`, with the fewest and the most it holds.
    Pack(u64, Option<u64>),
    /// `const N: V`
    Value,
}

/// The name and form of a generic parameter: its last name before its
/// `:`, and its `...` or its `:`.
fn generic_form<'b>(body: &'b OwnerBody, parameter: &'b Binder) -> Option<(&'b TokenSite, Form)> {
    let name = parameter.parameter_name()?;
    let form = if parameter.policy == Policy::GenericPack {
        let (minimum, maximum) = cardinality(body, parameter.cardinality);
        Form::Pack(minimum, maximum)
    } else if parameter.policy == Policy::GenericValue {
        Form::Value
    } else {
        Form::Plain
    };
    Some((name, form))
}

/// The fewest and the most a pack holds (GEN-10): `{n}` is exactly n,
/// `{n:*}` n or more, `{n:m}` from n to m, and no cardinality any
/// number. `written` is the cardinality's node, when one is written.
pub(crate) fn cardinality(body: &OwnerBody, written: Option<OriginId>) -> (u64, Option<u64>) {
    let Some(written) = written else {
        return (0, None);
    };
    let tokens = &body.origin(written).tokens;
    let bounds: Vec<u64> = tokens
        .iter()
        .map(|(_, token)| token)
        .filter(|token| token.is_integer())
        .filter_map(|token| decode_integer(&token.text).ok())
        .collect();
    let colon = tokens.iter().any(|(_, token)| token.is_colon());
    // `as_slice` lets the `match` look at how many there are and what
    // they are in one step.
    match (bounds.as_slice(), colon) {
        ([exact], false) => (*exact, Some(*exact)),
        ([minimum], true) => (*minimum, None),
        ([minimum, maximum], _) => (*minimum, Some(*maximum)),
        _ => (0, None),
    }
}

/// The generic parameters of a declaration, as written: each binder,
/// its name and its form. One whose name recovery lost is left out.
pub(crate) fn generic_forms(body: &OwnerBody) -> Vec<(&Binder, &TokenSite, Form)> {
    body.declaration
        .generics
        .iter()
        .filter_map(|parameter| {
            let (name, form) = generic_form(body, parameter)?;
            Some((parameter, name, form))
        })
        .collect()
}

/// The parts of a temporal literal and its type, which goes by the
/// parts it writes (LEX-11: "Date/time with no offset and no zone is
/// civil, not an implicit UTC instant. A zoned datetime may leave out its
/// offset"). `None` for one the lexer has reported.
pub(crate) fn temporal(text: &str) -> Option<(Temporal, Scalar)> {
    let literal = decode_temporal(text).ok()?;
    let parts = Temporal {
        date: literal.date.map(|date| CalendarDate {
            year: date.year,
            month: date.month,
            day: date.day,
        }),
        time: literal.time.map(|time| ClockTime {
            hour: time.hour,
            minute: time.minute,
            second: time.second,
            microsecond: time.microsecond,
        }),
        offset: literal.offset.map(|offset| offset.minutes),
        zone: literal.zone.map(str::to_string),
    };
    let scalar = temporal_type(&parts);
    Some((parts, scalar))
}
