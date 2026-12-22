//! Checks the types a program declares: its structs and its enums.
//!
//! `read` says what each written type means. This pass reads the
//! declarations against one another:
//!
//! * a struct's parents are abstract structs (TYPE-3), and no struct
//!   inherits from itself (TYPE-6);
//! * the fields a struct has from its parents and its own agree in
//!   type, `name = value` overrides a field a parent declares, and only
//!   an optional field's default is null (TYPE-4);
//! * a struct that refers back to itself does so through an optional
//!   field, `T?` or `atomic<T?>` (TYPE-6);
//! * an enum's members are numbered, each number an `i64` no other
//!   member has (TYPE-7).
//!
//! A type that is not known, or a parent already reported, is left out
//! of what follows from it (ERR-9).

use std::collections::{HashMap, HashSet};

use crate::body::terms::{Aggregate, Head, Primitive};
use crate::body::{OwnerId, Slot, Term, WrittenForm, walk};
use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_source::FileId;
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use crate::constant::{Constants, Scope};
use crate::program::{Declaration, DeclarationKind, Program};
use crate::read::written_type;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, EnumMember, EnumType, FieldRef, GenericKind, Member,
    Scalar, StructType, Type,
};
use crate::{codes, error};

pub(crate) use crate::type_facts::{mentions, names_one_of, names_parameter};

/// A declaration, by the position of its module in `Program::modules`
/// and its own in that module's `declarations`.
type Id = (usize, usize);

/// Reads the members of every enum of the program, each with its
/// number, into [`Module::details`]: a [`Detail::Enum`] for each enum,
/// and [`Detail::Plain`] for every other declaration, which `read`
/// fills in. A constant a type writes may name a member, so this comes
/// before the types are read.
///
/// [`Module::details`]: crate::Module::details
pub(crate) fn number_enums(program: &mut Program, diagnostics: &mut Diagnostics) {
    let constants = Constants::default();
    let mut details = Vec::with_capacity(program.modules.len());
    for module in &program.modules {
        let numbered: Vec<Detail> = module
            .declarations
            .iter()
            .map(|declaration| {
                if declaration.kind != DeclarationKind::Enum {
                    return Detail::Plain;
                }
                let scope = Scope {
                    program,
                    file: module.files[declaration.file].file,
                    parameter: &|_| None,
                    arguments: &[],
                    type_packs: &[],
                    constants: &constants,
                };
                Detail::Enum(enum_members(
                    declaration.typing_owner(),
                    &scope,
                    diagnostics,
                ))
            })
            .collect();
        details.push(numbered);
    }
    for (module, details) in program.modules.iter_mut().zip(details) {
        module.details = details;
    }
}

/// Checks inheritance and prepares the initial members for declared type queries.
pub(crate) fn prepare_members(program: &mut Program, diagnostics: &mut Diagnostics) -> Vec<Id> {
    populate_structs(program, diagnostics, true)
}

/// Checks the prepared structs once declaration-level type queries have resolved.
pub(crate) fn check(program: &mut Program, ids: &[Id], diagnostics: &mut Diagnostics) {
    let mut structs = build_structs(program, diagnostics, false);
    for &id in ids {
        structs.fields(id);
    }
    structs.recursion(ids);
    crate::type_values::check_deltas(program, diagnostics);
    crate::key_types::check_declared(program, diagnostics);
}

/// Recomputes struct members after a fixed-point pass resolves a
/// declaration-level `type(...)` argument inside a struct parent or field.
pub(crate) fn refresh_members(program: &mut Program) {
    let mut silent = Diagnostics::new();
    populate_structs(program, &mut silent, false);
}

fn populate_structs(
    program: &mut Program,
    diagnostics: &mut Diagnostics,
    check_parents: bool,
) -> Vec<Id> {
    let mut structs = build_structs(program, diagnostics, check_parents);
    let ids = structs.ids();
    if check_parents {
        structs.inheritance_cycles(&ids);
    }
    // What each struct has, for the passes that read constructors and
    // member accesses.
    let members: Vec<(Id, Vec<Member>)> = ids.iter().map(|&id| (id, structs.members(id))).collect();
    for ((module, declaration), members) in members {
        if let Detail::Struct(read) = &mut program.modules[module].details[declaration] {
            read.members = members;
        }
    }
    ids
}

fn build_structs<'a>(
    program: &'a Program,
    diagnostics: &'a mut Diagnostics,
    emit_parent_errors: bool,
) -> Structs<'a> {
    let mut structs = Structs {
        program,
        diagnostics,
        parents: HashMap::new(),
        fields: HashMap::new(),
        children: HashMap::new(),
        packs: HashMap::new(),
    };
    let ids = structs.ids();
    for &id in &ids {
        let packs: Vec<(Location, Cardinality)> = structs
            .struct_type(id)
            .into_iter()
            .flat_map(|read| &read.generics)
            .filter_map(|generic| match generic.kind {
                GenericKind::Pack { minimum, maximum } => Some((generic.at, (minimum, maximum))),
                _ => None,
            })
            .collect();
        structs.packs.extend(packs);
    }
    let before = structs.diagnostics.len();
    for &id in &ids {
        let parents = structs.parents_of(id);
        for parent in &parents {
            structs
                .children
                .entry(parent.id)
                .or_default()
                .push((id, parent.arguments.clone()));
        }
        structs.parents.insert(id, parents);
    }
    if !emit_parent_errors {
        structs.diagnostics.truncate(before);
    }
    structs.fields = structs.collect_fields(&ids);
    structs
}

// ---- Enums (TYPE-7) ----

/// Numbers the members of an enum.
///
/// TYPE-7: "Unnumbered numbering starts at zero and increments the
/// previous member; explicit numbers reset the next value. Values fit
/// signed `i64`; duplicates and overflow reject."
fn enum_members(owner: OwnerId, scope: &Scope, diagnostics: &mut Diagnostics) -> EnumType {
    let file = scope.file;
    let mut members: Vec<EnumMember> = Vec::new();
    // The number of the member before: `None` when there is none yet,
    // `Some(None)` when it is not known.
    let mut previous: Option<Option<i64>> = None;
    let body = scope.program.body_tree.owner(owner);
    for member in &body.declaration.members {
        // A member's name is its first token. It may be a reserved word
        // (LEX-9).
        let Some(name) = &member.name else {
            continue;
        };
        let at = Location::new(file, name.span);
        if let Some(first) = members
            .iter()
            .find(|first| first.name == name.text.as_ref())
        {
            diagnostics.emit(
                error(
                    Category::Type,
                    codes::ENUM_DUPLICATE_MEMBER,
                    at,
                    format!("this enum has two members named `{}`", name.text.as_ref()),
                    "TYPE-7",
                )
                .with_related(first.at, "first declared here"),
            );
        }

        // ERR-9, TYPE-7: a missing expression after the equals sign
        // has no written number. Keep numbering the surviving members.
        let number = member
            .default
            .filter(|used| walk::form(body, *used) != WrittenForm::Missing);
        let value = match number {
            // `buy = 1`: the number written. LEX-7: "Enum numbering
            // admits the full signed minimum", which `fold` reads as a
            // minus before 2^63.
            // `buy = BASE + 1`: a constant expression (TYPE-7: `enum_member
            // = member_name, [ "=", const_expression ]`), read as an `i64`.
            Some(number) => {
                let integer = Type::Scalar(Scalar::I64);
                match crate::constant::typed((owner, number), Some(&integer), scope) {
                    Ok(read) => match (&read.value, read.ty()) {
                        // One of another type than `i64`, a `const A:
                        // i64? = 0` among them (TYPE-14: "It does not
                        // make null an admitted value of unqualified T").
                        (value, Some(ty)) if *ty != integer && *ty != Type::Unknown => {
                            let what = crate::constant::kind_of(value, ty);
                            not_an_integer(
                                Location::new(file, body.origin(number.at).span),
                                &what,
                                diagnostics,
                            );
                            None
                        }
                        (ConstantValue::Int(value), _) => Some(*value),
                        // A constant whose value is not worked out.
                        _ => None,
                    },
                    Err(_) => None,
                }
            }
            None => match previous {
                None => Some(0),
                Some(None) => None,
                // `checked_add` gives `None` when the sum does not fit.
                Some(Some(before)) => {
                    let next = before.checked_add(1);
                    if next.is_none() {
                        diagnostics.emit(error(
                            Category::Type,
                            codes::ENUM_OVERFLOW,
                            at,
                            format!(
                                "`{}` would be numbered one more than the largest i64",
                                name.text.as_ref()
                            ),
                            "TYPE-7",
                        ));
                    }
                    next
                }
            },
        };
        if let Some(number) = value
            && let Some(first) = members.iter().find(|first| first.value == Some(number))
        {
            diagnostics.emit(
                error(
                    Category::Type,
                    codes::ENUM_DUPLICATE_VALUE,
                    at,
                    format!(
                        "`{}` has the number {number}, which `{}` has",
                        name.text.as_ref(),
                        first.name
                    ),
                    "TYPE-7",
                )
                .with_related(first.at, "the member that has it"),
            );
        }
        previous = Some(value);
        members.push(EnumMember {
            name: name.text.as_ref().to_string(),
            at,
            value,
        });
    }
    EnumType { members }
}

fn not_an_integer(at: Location, what: &str, diagnostics: &mut Diagnostics) {
    diagnostics.emit(error(
        Category::Type,
        codes::ENUM_VALUE,
        at,
        format!("an enum member's number is an integer, and this is {what}"),
        "TYPE-7",
    ));
}

// ---- Structs ----

/// One parent of a struct that is an abstract struct.
#[derive(Debug, Clone)]
struct Parent {
    /// The parent.
    id: Id,
    /// The generic arguments it is given.
    arguments: Vec<Argument>,
    /// True when one of those arguments passes on a type pack of the
    /// struct that names the parent. How many arguments it stands for,
    /// and so which parameter each of the others is given to, is then
    /// not worked out.
    forwards_pack: bool,
    /// Where it is written, after the `:`.
    at: Location,
}

/// One field a struct has: its own, or one from a parent.
#[derive(Debug, Clone)]
struct Introduced {
    /// The field's name.
    name: String,
    /// Its type, with the generic arguments of the path it came by put
    /// in place of the parameters.
    ty: Type,
    /// True when a construction that omits it has a default to take:
    /// the one it is declared with, or one a struct on the way down
    /// gives it.
    has_default: bool,
    /// True when the default it is declared with is null.
    declared_null: bool,
    /// True when the default a construction takes is null: the one it
    /// is declared with, or the last a struct on the way down gives it
    /// (TYPE-4).
    null_default: bool,
    /// True when the default is an empty collection literal (TYPE-6, EXPR-9).
    empty_default: bool,
    /// Where the field that gives that default is written: the
    /// declaration, or the last `name = value` on the way down.
    default_from: Option<Location>,
    /// That field: the struct that writes it, and its position among
    /// that struct's own fields.
    default_of: Option<(Id, usize)>,
    /// The struct that declares it, and the field's position among that
    /// struct's members.
    origin: (Id, usize),
    /// Where it is declared.
    at: Location,
    /// The position, among the parents of the struct being checked, of
    /// the parent it came through.
    via: usize,
}

/// A field of a struct, its own or one from a parent, whose type names
/// structs.
struct FieldEdge {
    /// The struct that has the field.
    owner: Id,
    /// The field's name.
    name: String,
    /// The struct that declares the field, and the field's position
    /// among that struct's members.
    origin: (Id, usize),
    /// Where the field is declared.
    at: Location,
    /// The position, among the owner's parents, of the parent the field
    /// came through; meaningless for a field of the owner's own.
    via: usize,
    /// The field's type, with the arguments of the path it came by in
    /// place.
    ty: Type,
    /// True when the field is optional (TYPE-4), as TYPE-6 has a
    /// recursive one.
    in_form: bool,
    /// False when the field is declared with a null default and a
    /// struct on the way down has given it another.
    kept: bool,
    /// The structs a value of the field's type holds, each with whether
    /// it is reached through the elements of a collection.
    named: Vec<Held>,
}

/// The default one field takes: the last one its parents in list order
/// and its own body give (UNIT-9).
#[derive(Debug, Clone, Copy)]
struct SelectedDefault {
    /// True when the chosen default is null (TYPE-4).
    null_default: bool,
    /// True when it is an empty collection literal (TYPE-6, EXPR-9).
    empty_default: bool,
    /// Where the construct that writes it is.
    from: Location,
    /// The struct that writes it, and its position among that struct's
    /// own fields.
    of: (Id, usize),
}

/// The fields one struct has.
#[derive(Debug, Clone, Default)]
struct Fields {
    /// Those it has from its parents.
    inherited: Vec<Introduced>,
    /// Those, then its own.
    all: Vec<Introduced>,
    /// The default each field takes (UNIT-9), by name.
    defaults: HashMap<String, SelectedDefault>,
}

struct Structs<'a> {
    program: &'a Program,
    diagnostics: &'a mut Diagnostics,
    /// The abstract-struct parents of each struct.
    parents: HashMap<Id, Vec<Parent>>,
    /// The fields of each struct, worked out once for each.
    fields: HashMap<Id, Fields>,
    /// The structs that inherit from each abstract struct, each with
    /// the arguments it gives that parent.
    children: HashMap<Id, Vec<(Id, Vec<Argument>)>>,
    /// The type packs the structs declare.
    packs: Packs,
}

/// A struct a value of some type holds.
#[derive(Debug, Clone, Copy)]
struct Held {
    /// The struct.
    id: Id,
    /// True when it is reached through the elements of a collection
    /// outside an `atomic<...>`.
    in_collection: bool,
    /// True when it is reached through the elements of a collection
    /// that may be empty: an unsized list, a list of size zero, a set
    /// or a dictionary (TYPE-6).
    may_be_empty: bool,
    /// The struct the type names that leads to it: itself, or the
    /// abstract struct it inherits from.
    declared_in: Id,
}

/// How many fields of generic structs are followed for one field's
/// type. A type that needs more is not followed further, so that the
/// check ends whatever it is given.
const EXPANSIONS: u32 = 10_000;

/// How many generic structs, one inside another, are followed for one
/// field's type.
const DEPTH: usize = 64;

/// How many applications of one struct have their children looked at
/// when the descendants of an abstract struct are found.
const APPLICATIONS: usize = 16;

/// Resolve a bound query by checking it, or by reading its lowered identity.
pub(crate) type QueryResolver<'a> = dyn Fn(Location, &[(Location, Argument)]) -> Option<Type> + 'a;

type PackMember<'a> = dyn Fn(Location, &str, &Constant) -> Option<Type> + 'a;

/// Replace generic parameters with their bound arguments throughout a type.
///
/// `pack` gives the types of a type pack, which `...Ts` among a tuple's
/// elements or a struct's arguments spreads. `single` is the pack whose
/// pattern is being written for one of its types (GEN-30): its lone name
/// is that one type, which `map` gives, and only an expansion written
/// inside the pattern, `...Ts`, spreads it.
fn substitute(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    single: Option<Location>,
    resolve: Option<&QueryResolver<'_>>,
) -> Type {
    // `Box::new` puts the substituted part where a `Box<Type>` points.
    let part = |inner: &Type| Box::new(substitute(inner, map, member, pack, single, resolve));
    // The constant given for the generic value parameter declared at
    // `at`, where `map` gives one.
    let given = |at: Location| {
        map.iter().find_map(|(declared, argument)| match argument {
            Argument::Constant(given) if *declared == at => Some(given),
            _ => None,
        })
    };
    let constant = |constant: &Constant| {
        if let ConstantValue::Parameter { at, .. } = &constant.value {
            return given(*at).cloned().unwrap_or_else(|| constant.clone());
        }
        let descriptor = |value: &ConstantValue| match value {
            ConstantValue::Type(ty) => ConstantValue::Type(part(ty)),
            ConstantValue::InstanceTypeQuery { at, bindings } => {
                specialize_query_bindings(*at, bindings, map, &|inner| *part(inner), resolve)
            }
            _ => unreachable!("only a descriptor calls this projection"),
        };
        Constant {
            text: constant.text.clone(),
            value: constant.value.substituted_with_types(
                &|at| given(at).map(|given| given.value.clone()),
                &descriptor,
            ),
        }
    };
    match ty {
        Type::Parameter { at, .. } => map
            .iter()
            .find_map(|(declared, argument)| match argument {
                Argument::Type(given) if declared == at => Some(given.clone()),
                Argument::NoResult if declared == at => Some(Type::Unknown),
                _ => None,
            })
            .unwrap_or_else(|| ty.clone()),
        // GEN-3: the strip applies where the condition is read, so the
        // walk keeps the wrapper and substitutes inside it.
        Type::StripNull(inner) => Type::StripNull(part(inner)),
        // GEN-30: an expansion outside a list it can be spread into keeps
        // its pack; what else its pattern names takes its argument.
        Type::Expansion { pack: at, pattern } => Type::Expansion {
            pack: *at,
            pattern: Box::new(expanded(pattern, *at, None, map, member, pack, resolve)),
        },
        // GEN-17: a key can be supplied before the pack is known.
        Type::PackMember { pack, name, key } => {
            let key = constant(key);
            member(*pack, name, &key).unwrap_or_else(|| Type::PackMember {
                pack: *pack,
                name: name.clone(),
                key,
            })
        }
        Type::Named {
            name,
            module,
            declaration,
            arguments,
            kind,
        } => Type::Named {
            name: name.clone(),
            module: *module,
            declaration: *declaration,
            kind: *kind,
            arguments: arguments
                .iter()
                .flat_map(|argument| {
                    let expanded = match argument {
                        Argument::Type(Type::Parameter { at, .. }) if single != Some(*at) => {
                            pack(*at).map(spread)
                        }
                        // GEN-30: a pattern is written once for each type.
                        Argument::Type(Type::Expansion { pack: at, pattern }) => {
                            pack(*at).map(|types| {
                                types
                                    .iter()
                                    .map(|ty| {
                                        expanded_each(pattern, *at, ty, map, member, pack, resolve)
                                    })
                                    .collect()
                            })
                        }
                        _ => None,
                    };
                    let single = expanded.is_none().then(|| match argument {
                        Argument::Type(argument) => {
                            Argument::Type(substitute(argument, map, member, pack, single, resolve))
                        }
                        Argument::Constant(argument) => Argument::Constant(constant(argument)),
                        Argument::NoResult => Argument::NoResult,
                    });
                    // The ordinary single item needs no per-argument vector;
                    // only a supplied pack contributes an expanded sequence.
                    single
                        .into_iter()
                        .chain(expanded.into_iter().flatten().map(Argument::Type))
                })
                .collect(),
        },
        Type::Tuple(elements) => Type::Tuple(
            elements
                .iter()
                .flat_map(|element| {
                    if let Type::Parameter { at, .. } = element
                        && single != Some(*at)
                        && let Some(types) = pack(*at)
                    {
                        return spread(types);
                    }
                    // GEN-30: a pattern is written once for each type.
                    if let Type::Expansion { pack: at, pattern } = element
                        && let Some(types) = pack(*at)
                    {
                        return types
                            .iter()
                            .map(|ty| expanded_each(pattern, *at, ty, map, member, pack, resolve))
                            .collect();
                    }
                    vec![substitute(element, map, member, pack, single, resolve)]
                })
                .collect(),
        ),
        Type::List { element, size } => Type::list(
            substitute(element, map, member, pack, single, resolve),
            size.as_ref().map(constant),
        ),
        Type::Set(inner) => Type::Set(part(inner)),
        Type::Dict { key, value } => Type::Dict {
            key: part(key),
            value: part(value),
        },
        Type::RollingWindow {
            value,
            maximum,
            minimum,
        } => {
            let maximum = constant(maximum);
            // TYPE-11: "Omitted minimum equals maximum." A minimum that
            // an argument makes equal to the maximum is held as none,
            // as one written equal is.
            let minimum = minimum
                .as_ref()
                .map(constant)
                .filter(|minimum| *minimum != maximum);
            Type::RollingWindow {
                value: part(value),
                maximum,
                minimum,
            }
        }
        Type::Endpoint(inner) => Type::Endpoint(part(inner)),
        // TYPE-9: formed again with what its payload now is, so that
        // `atomic<T>` with `T` an `i64` is an `i64`.
        Type::Atomic(inner) => Type::atomic(*part(inner)),
        Type::Result { value, error } => Type::Result {
            value: part(value),
            error: part(error),
        },
        Type::Function(function) => {
            let mut function = function.as_ref().clone();
            for parameter in &mut function.parameters {
                let ty = parameter.ty_mut();
                *ty = substitute(ty, map, member, pack, single, resolve);
            }
            // GEN-1: only an unresolved result-only parameter can learn
            // the absence of a result. Another type parameter is a binding.
            function.result_admits_none &= match &function.result {
                Some(Type::Parameter { at, .. }) => !map.iter().any(|(parameter, argument)| {
                    parameter == at && !matches!(argument, Argument::Type(Type::Unknown))
                }),
                Some(Type::Unknown) => true,
                _ => false,
            };
            function.result = bind_result(function.result.as_ref(), map)
                .map(|ty| substitute(ty, map, member, pack, single, resolve));
            Type::Function(Box::new(function))
        }
        // TYPE-16: "In a generic declaration it stays as written until
        // T is known", and is then what the table gives for that T.
        Type::Delta(inner) => Type::delta(substitute(inner, map, member, pack, single, resolve)),
        // TST-5: a tuple's trace cell names its T (`Type::trace_cell`),
        // which the tuple's delta formed again would not. A generic
        // target's parameter that is a tuple naming a parameter,
        // `tuple<T, T>`, has its own type as its cell while its
        // arguments are found, and the tuple's cell once they are; so
        // has an atomic one, whose cell is then the value it holds,
        // which publishes whole (TYPE-9), and a window, whose cell is
        // its delta, a type of its own (TYPE-16). A cell that names none
        // is one already: an `atomic<tuple<A, B>>`'s is the tuple itself.
        Type::Trace { cell, style } => {
            let cell = match &**cell {
                Type::Delta(of) if matches!(**of, Type::Tuple(_)) => {
                    Type::trace_cell(substitute(of, map, member, pack, single, resolve))
                }
                own if names_parameter(own) => {
                    match substitute(own, map, member, pack, single, resolve) {
                        of @ (Type::Tuple(_) | Type::Atomic(_) | Type::RollingWindow { .. }) => {
                            Type::trace_cell(of)
                        }
                        other => other,
                    }
                }
                other => substitute(other, map, member, pack, single, resolve),
            };
            Type::Trace {
                cell: Box::new(cell),
                style: *style,
            }
        }
        // TYPE-14: "either a T or null". A `T?` whose T is given a
        // nullable type is that type.
        Type::Nullable(inner) => match substitute(inner, map, member, pack, single, resolve) {
            inner @ Type::Nullable(_) => inner,
            inner => Type::Nullable(Box::new(inner)),
        },
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => ty.clone(),
    }
}

/// GEN-30: an expansion's `pattern` with its pack's parameter, declared
/// at `at`, taken as `each`, one type the pack holds, and the rest of
/// `map` in place. With no `each` the pack's parameter stays as it is:
/// what `map` gives the pack is its sequence, and is no one type.
fn expanded(
    pattern: &Type,
    at: Location,
    each: Option<&Type>,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    resolve: Option<&QueryResolver<'_>>,
) -> Type {
    let each = each.map(|ty| Argument::Type(ty.clone()));
    let map: Vec<(Location, &Argument)> = each
        .iter()
        .map(|each| (at, each))
        .chain(map.iter().copied().filter(|(declared, _)| *declared != at))
        .collect();
    // The pack's lone name is one type inside the pattern; an expansion
    // written inside it, `...Ts`, is every type (GEN-30, condition 2).
    substitute(pattern, &map, member, pack, Some(at), resolve)
}

/// GEN-30: `pattern`, the pattern of an expansion of the pack at `at`,
/// written for `each`, one of its types: `list<Ts>` for `Ts[1]` is
/// `list<Ts[1]>`. An expansion written inside the pattern stays one.
pub(crate) fn expand_pattern(pattern: &Type, at: Location, each: &Type) -> Type {
    expanded(
        pattern,
        at,
        Some(each),
        &[],
        &|_, _, _| None,
        &|_| None,
        None,
    )
}

/// GEN-30, condition 2: `pattern`, the pattern of an expansion of the pack
/// at `at`, with each expansion of that pack written inside it, `...Ts`,
/// as `types`, every type of the pack. The lone `Ts` stays one type.
/// `None` where that is past the type-size bound, [`WEIGHT`]: it is
/// weighed before it is made (GEN-10).
pub(crate) fn with_inner_expansions(pattern: &Type, at: Location, types: &[Type]) -> Option<Type> {
    let pack = |pack: Location| (pack == at).then(|| types.to_vec());
    (substituted_weight(pattern, &[], &pack, Some((at, 1))) <= WEIGHT)
        .then(|| substitute(pattern, &[], &|_, _, _| None, &pack, Some(at), None))
}

/// GEN-10, GEN-10d and GEN-30: whether `part` spreads the pack declared
/// at `pack` among a tuple's elements or a struct's arguments, as `...Ts`
/// or as a pattern, `...list<Ts>`. Such a part is charged the weight of
/// the pack's whole sequence.
pub(crate) fn spreads(part: &Type, pack: Location) -> bool {
    let spread = |ty: &Type| matches!(ty, Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } if *at == pack);
    match part {
        Type::Tuple(elements) => elements.iter().any(spread),
        Type::Named { arguments, .. } => arguments
            .iter()
            .any(|argument| matches!(argument, Argument::Type(ty) if spread(ty))),
        _ => false,
    }
}

/// GEN-30 (proposed): `pattern`, the pattern of an expansion of the pack
/// at `at`, written for `each`, one of the types the pack holds. Where
/// that is itself an expansion of another pack, a pack the caller passes
/// on, the pattern is written for it and stays an expansion of that pack:
/// `...list<Ts>` for `Ts` given `...Us` is `...list<Us>`.
fn expanded_each(
    pattern: &Type,
    at: Location,
    each: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    resolve: Option<&QueryResolver<'_>>,
) -> Type {
    match each {
        Type::Expansion {
            pack: passed,
            pattern: one,
        } => Type::Expansion {
            pack: *passed,
            pattern: Box::new(expanded(pattern, at, Some(one), map, member, pack, resolve)),
        },
        _ => expanded(pattern, at, Some(each), map, member, pack, resolve),
    }
}

/// GEN-10: the types a pack holds as they stand among a tuple's elements
/// or a struct's arguments. The expansion of a passed-on pack's lone name
/// is held as that pack's parameter (see [`Type::Expansion`]).
fn spread(types: Vec<Type>) -> Vec<Type> {
    types
        .into_iter()
        .map(|ty| match ty {
            Type::Expansion { pack, pattern }
                if matches!(*pattern, Type::Parameter { at, .. } if at == pack) =>
            {
                *pattern
            }
            other => other,
        })
        .collect()
}

/// The most a type may weigh once arguments stand for its parameters.
/// A type weighs one for itself and for each type inside it.
pub(crate) const WEIGHT: usize = 10_000;

/// How much a type weighs: one for itself and for each type inside it.
/// A query's captured types are copies, and each is charged.
pub(crate) fn weight(ty: &Type) -> usize {
    let sum = |types: &mut dyn Iterator<Item = usize>| types.fold(1, usize::saturating_add);
    match ty {
        Type::Named { arguments, .. } => sum(&mut arguments.iter().map(argument_weight)),
        Type::Tuple(elements) => sum(&mut elements.iter().map(weight)),
        Type::List { element, .. } => sum(&mut std::iter::once(weight(element))),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. }
        | Type::RollingWindow { value: inner, .. } => sum(&mut std::iter::once(weight(inner))),
        Type::Dict {
            key: first,
            value: second,
        }
        | Type::Result {
            value: first,
            error: second,
        } => sum(&mut [weight(first), weight(second)].into_iter()),
        Type::Function(function) => sum(&mut function
            .parameters
            .iter()
            .map(|parameter| weight(parameter.ty()))
            .chain(function.result.as_ref().map(weight))),
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => 1,
    }
}

/// How much a generic argument weighs: a type as [`weight`] has it, and
/// a constant as [`constant_weight`] has it.
pub(crate) fn argument_weight(argument: &Argument) -> usize {
    match argument {
        Argument::Type(ty) => weight(ty),
        Argument::Constant(constant) => constant_weight(&constant.value),
        Argument::NoResult => 1,
    }
}

/// TYPE-18: a constant weighs one, and also each type it holds: a type
/// value, the types a deferred query captured, and those of its parts.
fn constant_weight(value: &ConstantValue) -> usize {
    let sum = |parts: &mut dyn Iterator<Item = usize>| parts.fold(1, usize::saturating_add);
    match value {
        ConstantValue::Type(ty) => sum(&mut std::iter::once(weight(ty))),
        ConstantValue::InstanceTypeQuery { bindings, .. } => sum(&mut bindings
            .iter()
            .map(|(_, argument)| argument_weight(argument))),
        ConstantValue::List(parts) | ConstantValue::Tuple(parts) => {
            sum(&mut parts.iter().map(constant_weight))
        }
        ConstantValue::Constructed { from: part, .. }
        | ConstantValue::Field(part, _)
        | ConstantValue::Unary(_, part) => sum(&mut std::iter::once(constant_weight(part))),
        ConstantValue::Binary(_, first, second)
        | ConstantValue::Entry(first, second)
        | ConstantValue::RangeLength(first, second) => {
            sum(&mut [constant_weight(first), constant_weight(second)].into_iter())
        }
        _ => 1,
    }
}

/// A generic argument with what `map` gives in place: a type with its
/// parameters replaced, a constant that is a generic value parameter
/// replaced by the constant given for it, and one that holds such a
/// parameter, `N + 1` or `[N]`, worked out with it.
pub(crate) fn placed(argument: &Argument, map: &[(Location, &Argument)]) -> Argument {
    let given = |at: Location| {
        map.iter().find_map(|(declared, given)| match given {
            Argument::Constant(given) if *declared == at => Some(given),
            _ => None,
        })
    };
    match argument {
        Argument::Type(ty) => Argument::Type(substitute_within(ty, map)),
        Argument::NoResult => Argument::NoResult,
        Argument::Constant(constant) => match &constant.value {
            ConstantValue::Type(ty) => Argument::Constant(Constant {
                text: constant.text.clone(),
                value: ConstantValue::Type(Box::new(substitute_within(ty, map))),
            }),
            ConstantValue::Parameter { at, .. } => given(*at)
                .map(|given| Argument::Constant(given.clone()))
                .unwrap_or_else(|| argument.clone()),
            value => Argument::Constant(Constant {
                text: constant.text.clone(),
                value: value.substituted(&|at| given(at).map(|given| given.value.clone())),
            }),
        },
    }
}

/// Replace generic parameters in `ty` with the arguments in `map`,
/// indexed by their declaration locations (GEN-2). An application that
/// could exceed the type-size bound gives `Type::Unknown`.
///
/// Each argument may stand in a type many times, and a chain of generic
/// parents that each give the next `tuple<T, T>` doubles a field's type
/// at every link. The weight is bounded before anything is built: no
/// more than the type's own, times the heaviest argument's.
pub fn substitute_within(ty: &Type, map: &[(Location, &Argument)]) -> Type {
    substitute_with_members(ty, map, &|_, _, _| None, 1)
}

/// Compose the lexical arguments of a delayed type query with this use's
/// arguments. An application can pass an expression of an outer generic.
fn specialize_query_bindings(
    at: Location,
    bindings: &[(Location, Argument)],
    map: &[(Location, &Argument)],
    project: &dyn Fn(&Type) -> Type,
    resolver: Option<&QueryResolver<'_>>,
) -> ConstantValue {
    let bindings: Vec<_> = bindings
        .iter()
        .map(|(declared, argument)| {
            let argument = match argument {
                Argument::Type(ty) => Argument::Type(project(ty)),
                argument => placed(argument, map),
            };
            (*declared, argument)
        })
        .collect();
    resolver
        .and_then(|resolve| resolve(at, &bindings))
        .map(|ty| ConstantValue::Type(Box::new(ty)))
        .unwrap_or(ConstantValue::InstanceTypeQuery { at, bindings })
}

/// A struct's generic arguments bound to its parameters, once, for the
/// projection of one member's type or all of them
/// ([`Program::specialized_member`]).
struct MemberBinding<'a> {
    /// Each parameter that takes an argument one for one, and the ones
    /// after a pack, with the argument they take.
    map: Vec<(Location, &'a Argument)>,
    /// The struct's type pack and the types it takes (GEN-10), where it
    /// has one.
    pack: Option<PackBinding>,
}

/// What a struct's type pack takes.
struct PackBinding {
    /// Where the pack parameter is declared.
    at: Location,
    /// The types it takes, in order.
    types: Vec<Type>,
    /// The weight of the heaviest of them (the type-size bound for one
    /// member looked up by key).
    heaviest: usize,
    /// Their combined weight: each tuple that names the pack holds all of
    /// them.
    sequence: usize,
    /// False where the types are not all known yet.
    settled: bool,
}

impl<'a> MemberBinding<'a> {
    /// Binds `arguments` to the parameters of `read`. A type pack takes the
    /// arguments its neighbours leave, in order; `None` where they are not
    /// all types, or are too few.
    fn of(read: &StructType, arguments: &'a [Argument]) -> Option<Self> {
        let generics = &read.generics;
        let Some(pack) = generics
            .iter()
            .position(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        else {
            return Some(Self {
                map: generics
                    .iter()
                    .map(|generic| generic.at)
                    .zip(arguments)
                    .collect(),
                pack: None,
            });
        };
        let after = generics.len() - pack - 1;
        let taken = arguments.len().checked_sub(pack + after)?;
        let types: Vec<Type> = arguments[pack..pack + taken]
            .iter()
            .map(|argument| match argument {
                Argument::Type(ty) => Some(ty.clone()),
                Argument::Constant(_) | Argument::NoResult => None,
            })
            .collect::<Option<_>>()?;
        let map = generics[..pack]
            .iter()
            .map(|generic| generic.at)
            .zip(&arguments[..pack])
            .chain(
                generics[pack + 1..]
                    .iter()
                    .map(|generic| generic.at)
                    .zip(&arguments[pack + taken..]),
            )
            .collect();
        // An argument the struct's construction has not settled stands
        // for a pack whose arity is not known: it is no one type, and a
        // member that names the pack is not known either
        // (`specialize_member`); the others are.
        let settled = !types.contains(&Type::Unknown);
        let heaviest = types.iter().map(weight).max().unwrap_or(1);
        let sequence = types.iter().map(weight).sum();
        Some(Self {
            map,
            pack: Some(PackBinding {
                at: generics[pack].at,
                types,
                heaviest,
                sequence,
                settled,
            }),
        })
    }
}

impl Program {
    /// The type of each member of the struct `read`, with the struct's
    /// generic `arguments` in place, in the members' order. See
    /// [`Program::specialized_member`]; `None` where a pack's arguments are
    /// not all types, or are too few. One projection for a construction, a
    /// delta's properties and a loop over the fields.
    pub(crate) fn specialized_members(
        &self,
        read: &StructType,
        arguments: &[Argument],
    ) -> Option<Vec<Type>> {
        let binding = MemberBinding::of(read, arguments)?;
        Some(
            read.members
                .iter()
                .map(|member| self.specialize_member(&binding, &member.ty))
                .collect(),
        )
    }

    /// The type of member `index` of the struct `read`, with the struct's
    /// generic `arguments` in place, and no other member specialized. A
    /// type pack takes the arguments its neighbours leave, in order
    /// (GEN-10): `Packed<i64, bool>` gives `Ts` both, and a tuple that
    /// names the pack expands it. `None` where a pack's arguments are not
    /// all types, or are too few.
    pub(crate) fn specialized_member(
        &self,
        read: &StructType,
        arguments: &[Argument],
        index: usize,
    ) -> Option<Type> {
        let binding = MemberBinding::of(read, arguments)?;
        Some(self.specialize_member(&binding, &read.members.get(index)?.ty))
    }

    /// `ty`, a member's type, with `binding`'s arguments in place.
    fn specialize_member(&self, binding: &MemberBinding<'_>, ty: &Type) -> Type {
        let Some(pack) = &binding.pack else {
            return self.specialize_type(ty, &binding.map);
        };
        if !pack.settled {
            // The pack's arity is not known: a member that names it has
            // no type yet, and the rest are the arguments' alone.
            let names_pack = ty.any_part(
                &|part| match part {
                    Type::Parameter { at, .. } => *at == pack.at,
                    Type::PackMember { pack: at, .. } => *at == pack.at,
                    _ => false,
                },
                &|_| false,
            );
            return if names_pack {
                Type::Unknown
            } else {
                self.specialize_type(ty, &binding.map)
            };
        }
        // `Ts[key]` (GEN-17): the member at the key the struct's
        // arguments give, as a read of the field finds it.
        let indexed = |parameter: Location, _: &str, key: &Constant| match key.value {
            ConstantValue::Int(position) if parameter == pack.at => usize::try_from(position)
                .ok()
                .and_then(|position| pack.types.get(position).cloned()),
            _ => None,
        };
        // Only a tuple expansion spends the sequence's combined weight;
        // a lookup of one member by key keeps the single-element bound
        // (as `dependent_packs` charges them).
        let expands = ty.any_part(&|part| spreads(part, pack.at), &|_| false);
        // GEN-13: a member that does not name the pack takes none of its
        // types, so is not charged their weight.
        let bound = if !mentions(ty, &[pack.at]) {
            1
        } else if expands {
            pack.heaviest.max(pack.sequence)
        } else {
            pack.heaviest
        };
        self.resolve_instance_type(substitute_with_packs(
            ty,
            &binding.map,
            &indexed,
            &|parameter| (parameter == pack.at).then(|| self.passed_on(&pack.types)),
            bound,
        ))
    }

    /// GEN-30 (proposed): the types a struct's pack takes, where a pack of
    /// another declaration passed on among them, `...Us`, stands as its own
    /// expansion, so that a pattern written for it stays an expansion of
    /// it: `Columns<...Us>`'s `tuple<...list<Ts>>` is `tuple<...list<Us>>`.
    fn passed_on(&self, types: &[Type]) -> Vec<Type> {
        types
            .iter()
            .map(|ty| match ty {
                Type::Parameter { at, .. } if self.is_type_pack(*at) => Type::Expansion {
                    pack: *at,
                    pattern: Box::new(ty.clone()),
                },
                other => other.clone(),
            })
            .collect()
    }

    /// Whether the generic parameter declared at `at` is a type pack.
    pub(crate) fn is_type_pack(&self, at: Location) -> bool {
        self.modules
            .iter()
            .flat_map(|module| &module.details)
            .find_map(|detail| {
                let generics = match detail {
                    Detail::Callable(signature) => &signature.generics,
                    Detail::Struct(structure) => &structure.generics,
                    _ => return None,
                };
                generics.iter().find(|generic| generic.at == at)
            })
            .is_some_and(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
    }

    /// Specialize a declared type, including cold queries whose overload is
    /// chosen by a concrete generic application (TYPE-18).
    pub(crate) fn specialize_type(&self, ty: &Type, map: &[(Location, &Argument)]) -> Type {
        self.resolve_instance_type(substitute_within(ty, map))
    }

    pub(crate) fn resolve_instance_type(&self, ty: Type) -> Type {
        self.resolve_query_types(ty, &|at, args| self.instance_query_type(at, args))
    }

    pub(crate) fn resolve_query_types(&self, ty: Type, resolve: &QueryResolver<'_>) -> Type {
        // TYPE-18: the first dependent query can occur in a body, after
        // the declaration pass has finished looking for layout queries.
        if crate::constant::type_has_instance_query(&ty) {
            substitute(&ty, &[], &|_, _, _| None, &|_| None, None, Some(resolve))
        } else {
            ty
        }
    }

    /// Place the call's arguments in an entire generic constant. Both value
    /// parameters and type descriptors can occur inside aggregate elements.
    pub(crate) fn specialize_constant(
        &self,
        value: &ConstantValue,
        map: &[(Location, &Argument)],
    ) -> ConstantValue {
        value.substituted_with_types(
            &|at| {
                map.iter().find_map(|(own, given)| match given {
                    Argument::Constant(given) if *own == at => Some(given.value.clone()),
                    _ => None,
                })
            },
            &|descriptor| self.specialize_query(descriptor, map),
        )
    }

    /// Specialize a type-valued generic argument in its lexical environment.
    pub(crate) fn specialize_query(
        &self,
        value: &ConstantValue,
        map: &[(Location, &Argument)],
    ) -> ConstantValue {
        self.project_query(value, map, &|at, args| self.instance_query_type(at, args))
    }

    pub(crate) fn project_query(
        &self,
        value: &ConstantValue,
        map: &[(Location, &Argument)],
        resolve: &QueryResolver<'_>,
    ) -> ConstantValue {
        let project = |ty: &Type| self.resolve_query_types(substitute_within(ty, map), resolve);
        match value {
            ConstantValue::Type(ty) => ConstantValue::Type(Box::new(project(ty))),
            ConstantValue::InstanceTypeQuery { at, bindings } => {
                specialize_query_bindings(*at, bindings, map, &project, Some(resolve))
            }
            _ => value.clone(),
        }
    }
}

/// Apply a result-only generic binding (GEN-1). A remaining result type
/// is still specialized by the caller, including any pack members.
pub(crate) fn bind_result<'a>(
    result: Option<&'a Type>,
    map: &[(Location, &Argument)],
) -> Option<&'a Type> {
    result.filter(|ty| match ty {
        Type::Parameter { at, .. } => !map
            .iter()
            .any(|(parameter, argument)| parameter == at && matches!(argument, Argument::NoResult)),
        _ => true,
    })
}

/// Specialize a type that can also name the member of a known pack (GEN-17).
/// `pack_weight` bounds the weight of any type supplied by the member lookup.
pub(crate) fn substitute_with_members(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack_weight: usize,
) -> Type {
    substitute_with_packs(ty, map, member, &|_| None, pack_weight)
}

/// GEN-13: the weight of the heaviest argument `ty` can take. An argument
/// for a parameter it does not name stands nowhere in it, so is not charged.
/// No result weighs the least any argument does, so is not looked for
/// (TYPE-18: a query's replay markers are such bindings, #1895).
fn heaviest_substituted(ty: &Type, map: &[(Location, &Argument)]) -> usize {
    map.iter()
        .filter(|(_, argument)| {
            // Every binding visited is counted, looked for or not, so a
            // test sees a map that carries more than the generics.
            #[cfg(test)]
            MENTION_SCANS.set(MENTION_SCANS.get() + 1);
            !matches!(argument, Argument::NoResult)
        })
        .filter(|(at, _)| mentions(ty, &[*at]))
        .map(|(_, argument)| argument_weight(argument))
        .max()
        .unwrap_or(1)
}

#[cfg(test)]
thread_local! {
    /// Bindings [`heaviest_substituted`] visits for a type.
    pub(crate) static MENTION_SCANS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// GEN-10 and GEN-17: specialize member types and expand type packs in
/// a tuple's element sequence. A scalar type parameter remains one element.
pub(crate) fn substitute_with_packs(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    pack_weight: usize,
) -> Type {
    let heaviest = heaviest_substituted(ty, map);
    if weight(ty).saturating_mul(heaviest.max(pack_weight)) > WEIGHT
        || substituted_weight(ty, map, pack, None) > WEIGHT
    {
        note_size_failure();
        return Type::Unknown;
    }
    // GEN-10d: a struct's arguments take a pack as a tuple's elements do.
    substitute(ty, map, member, pack, None, None)
}

/// TYPE-18: project stored field types, including forwarded generic type
/// arguments. Ordinary projection callers retain their existing mode.
/// None means the existing type-size bound would be exceeded.
pub(crate) fn substitute_storage(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    pack_weight: usize,
) -> Option<Type> {
    let heaviest = heaviest_substituted(ty, map);
    let within = weight(ty).saturating_mul(heaviest.max(pack_weight)) <= WEIGHT
        && substituted_weight(ty, map, pack, None) <= WEIGHT;
    if !within {
        note_size_failure();
    }
    within.then(|| substitute(ty, map, member, pack, None, None))
}

thread_local! {
    /// How many substitutions have been refused for weight on this thread
    /// ([`size_failures`]).
    static SIZE_FAILURES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Counts a substitution refused for weight: it gives an unknown type,
/// and what is told with it is not told (GEN-13d).
fn note_size_failure() {
    SIZE_FAILURES.with(|count| count.set(count.get().wrapping_add(1)));
}

/// How many substitutions have been refused for weight on this thread,
/// so far: a count taken before and after a piece of work says whether
/// it met the bound, and so did not tell what it was asked (GEN-13d).
pub(crate) fn size_failures() -> u64 {
    SIZE_FAILURES.with(std::cell::Cell::get)
}

/// GEN-10, GEN-30: how much `ty` weighs with `map` and `pack` in place, as
/// [`weight`] counts the type [`substitute`] would make, without making
/// it. An expansion is counted once for each type of its pack, so that
/// `tuple<...tuple<As, ...Bs>>` counts every `Bs` once for each `As`.
/// `single` is a pack written for one of its types, with that type's
/// weight. The count stops a little past [`WEIGHT`], so that a type far
/// past the bound costs no more to weigh than one at it.
fn substituted_weight(
    ty: &Type,
    map: &[(Location, &Argument)],
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    single: Option<(Location, usize)>,
) -> usize {
    let own = |ty: &Type| substituted_weight(ty, map, pack, single);
    // Each sum stops once it is past the bound.
    let sum = |parts: &mut dyn Iterator<Item = usize>| {
        let mut total = 1usize;
        for part in parts {
            total = total.saturating_add(part);
            if total > WEIGHT {
                break;
            }
        }
        total
    };
    // What an element of a tuple or an argument of a struct weighs: the
    // types a pack spreads there, or the one type.
    let spread = |element: &Type| -> usize {
        let spread_of = |at: Location, each: &dyn Fn(&Type) -> usize| {
            pack(at).map(|types| sum(&mut types.iter().map(each)).saturating_sub(1))
        };
        let spread = match element {
            Type::Parameter { at, .. } if single.is_none_or(|(one, _)| one != *at) => {
                spread_of(*at, &weight)
            }
            Type::Expansion { pack: at, pattern } => spread_of(*at, &|each: &Type| {
                substituted_weight(pattern, map, pack, Some((*at, weight(each))))
            }),
            _ => None,
        };
        spread.unwrap_or_else(|| own(element))
    };
    match ty {
        Type::Parameter { at, .. } => match single {
            Some((one, each)) if one == *at => each,
            _ => map
                .iter()
                .find(|(declared, _)| declared == at)
                .map_or(1, |(_, argument)| argument_weight(argument)),
        },
        Type::Named { arguments, .. } => {
            sum(&mut arguments.iter().map(|argument| match argument {
                Argument::Type(ty) => spread(ty),
                other => argument_weight(other),
            }))
        }
        Type::Tuple(elements) => sum(&mut elements.iter().map(spread)),
        Type::List { element, .. } => sum(&mut std::iter::once(own(element))),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. }
        | Type::RollingWindow { value: inner, .. } => sum(&mut std::iter::once(own(inner))),
        Type::Dict {
            key: first,
            value: second,
        }
        | Type::Result {
            value: first,
            error: second,
        } => sum(&mut [own(first), own(second)].into_iter()),
        Type::Function(function) => sum(&mut function
            .parameters
            .iter()
            .map(|parameter| own(parameter.ty()))
            .chain(function.result.as_ref().map(own))),
        // GEN-17: `Ts[key]` written in an expansion's pattern weighs as
        // the member it projects, at each type of the expansion. A key not
        // yet known is charged the heaviest member. Elsewhere the member is
        // charged by the caller's bound.
        Type::PackMember { pack: at, key, .. } if single.is_some() => {
            pack(*at).map_or(1, |types| {
                let position = match &key.value {
                    ConstantValue::Parameter { at, .. } => map
                        .iter()
                        .find(|(declared, _)| declared == at)
                        .and_then(|(_, argument)| match argument {
                            Argument::Constant(constant) => Some(&constant.value),
                            _ => None,
                        }),
                    value => Some(value),
                }
                .and_then(|value| match value {
                    ConstantValue::Int(position) => usize::try_from(*position).ok(),
                    _ => None,
                });
                match position {
                    Some(position) => types.get(position).map_or(1, weight),
                    None => types.iter().map(weight).max().unwrap_or(1),
                }
            })
        }
        Type::TypeValue
        | Type::Scalar(_)
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => 1,
    }
}

/// TYPE-4: "A field is optional when its type is nullable, `T?`, or an
/// `atomic<...>` of a nullable type, `atomic<T?>`."
///
/// `None` when the type, or what an `atomic<...>` holds, is not known.
pub(crate) fn is_optional(ty: &Type) -> Option<bool> {
    match ty {
        Type::Unknown => None,
        Type::Nullable(_) => Some(true),
        Type::Atomic(inner) => match inner.as_ref() {
            Type::Unknown => None,
            inner => Some(matches!(inner, Type::Nullable(_))),
        },
        _ => Some(false),
    }
}

impl Structs<'_> {
    // ---- Reading the program ----

    fn declaration(&self, id: Id) -> &Declaration {
        &self.program.modules[id.0].declarations[id.1]
    }

    /// TYPE-6: a recursive collection can start empty when the literal
    /// constructs the field's own kind, including an inherited default.
    fn has_empty_collection_default(&self, field: &Introduced) -> bool {
        if !field.empty_default {
            return false;
        }
        let Some((owner, index)) = field.default_of else {
            return false;
        };
        let body = self
            .program
            .body_tree
            .owner(self.declaration(owner).typing_owner());
        // TYPE-4: the field index counts named members, including overrides.
        let Some(initializer) = body
            .declaration
            .members
            .iter()
            .filter(|member| member.name.is_some())
            .nth(index)
            .and_then(|member| member.default)
        else {
            return false;
        };
        let mut payload = &field.ty;
        while let Type::Atomic(inner) | Type::Nullable(inner) = payload {
            payload = inner;
        }
        let value = walk::ungrouped(body, initializer);
        if let Term::Apply {
            head: Head::Primitive(Primitive::Aggregate(Aggregate::Braces)),
            ..
        } = body.term(value.term)
        {
            // EXPR-9, TYPE-5: keyed braces and an explicit set have different defaults.
            return if walk::form(body, value) == WrittenForm::Keyed {
                matches!(payload, Type::Dict { .. })
            } else {
                matches!(payload, Type::Set(_))
            };
        }
        true // Empty brackets take their kind from the field.
    }

    /// What was read of the struct `id`.
    fn struct_type(&self, id: Id) -> Option<&StructType> {
        match &self.program.modules[id.0].details[id.1] {
            Detail::Struct(read) => Some(read),
            _ => None,
        }
    }

    fn file(&self, id: Id) -> FileId {
        let module = &self.program.modules[id.0];
        module.files[module.declarations[id.1].file].file
    }

    /// Every struct of the program, in order of module and declaration.
    fn ids(&self) -> Vec<Id> {
        let mut ids = Vec::new();
        for (module, declared) in self.program.modules.iter().enumerate() {
            for (index, declaration) in declared.declarations.iter().enumerate() {
                if declaration.kind == DeclarationKind::Struct {
                    ids.push((module, index));
                }
            }
        }
        ids
    }

    // ---- Parents (TYPE-3) ----

    /// The parents of `id` that are abstract structs. Any other parent
    /// is reported.
    ///
    /// TYPE-3: "Only abstract structs may be parents ... Concrete
    /// structs are final."
    fn parents_of(&mut self, id: Id) -> Vec<Parent> {
        let Some(read) = self.struct_type(id) else {
            return Vec::new();
        };
        let file = self.file(id);
        // Where each parent is written, in the order `read.parents` has
        // them.
        let store = &self.program.body_tree;
        let body = store.owner(self.declaration(id).typing_owner());
        let written: Vec<Location> = body
            .roots
            .iter()
            .filter(|(slot, _)| matches!(slot, Slot::Base(_)))
            .filter_map(|(_, base)| written_type(body, Some(*base)))
            .map(|parent| Location::new(file, body.origin(parent.at).span))
            .collect();

        let mut parents = Vec::new();
        let mut problems = Vec::new();
        for (ty, &at) in read.parents.iter().zip(&written) {
            match ty {
                // Not known: left for the prelude, or reported.
                Type::Unknown => {}
                Type::Named {
                    name,
                    module,
                    declaration,
                    arguments,
                    ..
                } => {
                    let parent = (*module, *declaration);
                    let declared = self.declaration(parent);
                    let what = match declared.kind {
                        DeclarationKind::Struct
                            if store
                                .owner(declared.typing_owner())
                                .declaration
                                .abstract_struct =>
                        {
                            // TYPE-3: a parent is listed once.
                            let listed =
                                parents.iter().find(|listed: &&Parent| listed.id == parent);
                            if let Some(first) = listed {
                                problems.push((
                                    codes::STRUCT_DUPLICATE_PARENT,
                                    at,
                                    format!("`{name}` is listed twice among the parents"),
                                    Some((first.at, "first listed here")),
                                ));
                            } else {
                                let forwards_pack = arguments.iter().any(|argument| {
                                    matches!(argument, Argument::Type(Type::Parameter { at, .. })
                                    if read.generics.iter().any(|generic| {
                                        generic.at == *at
                                            && matches!(generic.kind, GenericKind::Pack { .. })
                                    }))
                                });
                                parents.push(Parent {
                                    id: parent,
                                    arguments: arguments.clone(),
                                    forwards_pack,
                                    at,
                                });
                            }
                            continue;
                        }
                        DeclarationKind::Struct => "a concrete struct".to_string(),
                        DeclarationKind::Enum => "an enum".to_string(),
                        kind => format!("a {}", kind.describe()),
                    };
                    problems.push((
                        codes::STRUCT_PARENT,
                        at,
                        format!(
                            "`{name}` is {what} and cannot be a parent: only an abstract \
                             struct may be"
                        ),
                        Some((declared.at, "declared here")),
                    ));
                }
                other => problems.push((
                    codes::STRUCT_PARENT,
                    at,
                    format!("`{other}` cannot be a parent: only an abstract struct may be"),
                    None,
                )),
            }
        }
        for (code, at, message, related) in problems {
            let mut diagnostic = error(Category::Type, code, at, message, "TYPE-3");
            if let Some((place, note)) = related {
                diagnostic = diagnostic.with_related(place, note);
            }
            self.diagnostics.emit(diagnostic);
        }
        parents
    }

    /// TYPE-6: "Cycles through inheritance ... are rejected."
    fn inheritance_cycles(&mut self, ids: &[Id]) {
        // A graph with a node for each struct and an edge from each to
        // its parents. Structs that inherit from one another are a
        // strongly connected group of it.
        let mut graph: DiGraph<Id, ()> = DiGraph::new();
        let nodes: HashMap<Id, NodeIndex> =
            ids.iter().map(|&id| (id, graph.add_node(id))).collect();
        for &id in ids {
            for parent in &self.parents[&id] {
                graph.add_edge(nodes[&id], nodes[&parent.id], ());
            }
        }
        for group in kosaraju_scc(&graph) {
            let mut members: Vec<Id> = group.iter().map(|&node| graph[node]).collect();
            members.sort_unstable();
            let first = members[0];
            // One struct is a cycle only when it is its own parent.
            let Some(parent) = self.parents[&first]
                .iter()
                .find(|parent| members.contains(&parent.id))
                .filter(|_| members.len() > 1 || self.is_own_parent(first))
            else {
                continue;
            };
            let names: Vec<String> = members
                .iter()
                .map(|&member| format!("`{}`", self.declaration(member).name))
                .collect();
            let message = if members.len() == 1 {
                format!("{} is its own parent", names[0])
            } else {
                format!("{} inherit from one another", names.join(" and "))
            };
            self.diagnostics.emit(error(
                Category::Type,
                codes::STRUCT_INHERITANCE_CYCLE,
                parent.at,
                message,
                "TYPE-6",
            ));
        }
    }

    fn is_own_parent(&self, id: Id) -> bool {
        self.parents[&id].iter().any(|parent| parent.id == id)
    }

    // ---- Fields (TYPE-4) ----

    /// Works out the fields of every struct: those of its parents, each
    /// with the parent's generic arguments in place of its parameters,
    /// then its own.
    ///
    /// Each struct's fields are worked out once and kept, and a field
    /// that reaches a struct by two paths is listed once. Otherwise a
    /// ladder of structs that each inherit from the two before would
    /// list the first one's field twice as often at every step.
    ///
    /// A struct's fields need its parents' first. The parents are
    /// reached with a list of structs still to do, kept here, and not
    /// by this function calling itself: a chain of parents is as long
    /// as the source makes it, and the call stack is not.
    fn collect_fields(&self, ids: &[Id]) -> HashMap<Id, Fields> {
        let mut known: HashMap<Id, Fields> = HashMap::new();
        // The structs whose parents are being worked out, so that a
        // cycle of inheritance ends.
        let mut waiting: HashSet<Id> = HashSet::new();
        for &start in ids {
            let mut to_do = vec![start];
            // `last` looks at the struct on top of the list without
            // taking it off.
            while let Some(&id) = to_do.last() {
                if known.contains_key(&id) {
                    to_do.pop();
                    continue;
                }
                waiting.insert(id);
                // A parent that is waiting is above this struct: a cycle
                // of inheritance, which has been reported.
                let parent = self.parents[&id]
                    .iter()
                    .map(|parent| parent.id)
                    .find(|parent| !known.contains_key(parent) && !waiting.contains(parent));
                match parent {
                    Some(parent) => to_do.push(parent),
                    None => {
                        let fields = self.fields_of(id, &known);
                        known.insert(id, fields);
                        waiting.remove(&id);
                        to_do.pop();
                    }
                }
            }
        }
        known
    }

    /// The fields of the struct `id`, from those of its parents in
    /// `known`.
    fn fields_of(&self, id: Id, known: &HashMap<Id, Fields>) -> Fields {
        let mut inherited: Vec<Introduced> = Vec::new();
        // UNIT-9: a field's default is the last one given, reading the
        // parents in the order of the struct's list and then its own
        // body. A parent gives the default it itself constructs with,
        // and one with no default for the field gives none and removes
        // none (TYPE-5).
        let mut defaults: HashMap<String, SelectedDefault> = HashMap::new();
        for (via, parent) in self.parents[&id].iter().enumerate() {
            // A parent with no fields is part of a cycle of
            // inheritance, which has been reported.
            let Some(fields) = known.get(&parent.id) else {
                continue;
            };
            // A parent read later takes the field's default from one
            // read earlier; a parent with none leaves it.
            defaults.extend(
                fields
                    .defaults
                    .iter()
                    .map(|(name, chosen)| (name.clone(), *chosen)),
            );
            // The parent's generic parameters, each with the argument
            // this struct gives it. `zip` stops at the shorter, so a
            // wrong count, which has been reported, leaves the rest as
            // they are.
            for field in &fields.all {
                // With a pack passed on among the arguments, which one
                // a parameter is given is not known: a field's type
                // that names a parameter is not known either.
                let ty = if parent.forwards_pack && names_parameter(&field.ty) {
                    Type::Unknown
                } else {
                    self.in_place(&field.ty, parent.id, &parent.arguments)
                };
                let field = Introduced {
                    ty,
                    via,
                    ..field.clone()
                };
                // The same field by another path is one field.
                let listed = inherited
                    .iter()
                    .any(|other| other.origin == field.origin && other.ty == field.ty);
                if !listed {
                    inherited.push(field);
                }
            }
        }
        let mut all = inherited.clone();
        if let Some(read) = self.struct_type(id) {
            for (index, field) in read.fields.iter().enumerate() {
                // `name = value` introduces no field.
                if let Some(ty) = &field.ty {
                    all.push(Introduced {
                        name: field.name.clone(),
                        ty: ty.clone(),
                        has_default: field.has_default,
                        declared_null: field.null_default,
                        null_default: field.null_default,
                        empty_default: field.empty_default,
                        default_from: field.has_default.then_some(field.at),
                        default_of: field.has_default.then_some((id, index)),
                        origin: (id, index),
                        at: field.at,
                        via: 0,
                    });
                }
            }
            // The struct's own body is read after its parents: the last
            // default it writes is the field's, and a declaration that
            // writes none gives none and removes none.
            for (index, field) in read.fields.iter().enumerate() {
                if field.has_default && all.iter().any(|known| known.name == field.name) {
                    defaults.insert(
                        field.name.clone(),
                        SelectedDefault {
                            null_default: field.null_default,
                            empty_default: field.empty_default,
                            from: field.at,
                            of: (id, index),
                        },
                    );
                }
            }
        }
        // The default is chosen independently of the declaration that
        // gives the field its slot and its type, so the first slot and
        // its provenance stay as they are (CTRL-12/15, TYPE-4).
        for field in &mut all {
            let chosen = defaults.get(&field.name);
            field.has_default = chosen.is_some();
            field.null_default = chosen.is_some_and(|chosen| chosen.null_default);
            field.empty_default = chosen.is_some_and(|chosen| chosen.empty_default);
            field.default_from = chosen.map(|chosen| chosen.from);
            field.default_of = chosen.map(|chosen| chosen.of);
        }
        Fields {
            inherited,
            all,
            defaults,
        }
    }

    /// A field's type `ty`, of the generic struct `id`, with `arguments`
    /// in place of that struct's parameters.
    ///
    /// Each parameter before a type pack takes the argument in its
    /// place. A pack takes a sequence of them (GEN-2), which this pass
    /// does not put in place: a type that names the pack is not known.
    /// A wrong count of arguments has been reported, and leaves the
    /// parameters past it as they are.
    fn in_place(&self, ty: &Type, id: Id, arguments: &[Argument]) -> Type {
        let Some(read) = self.struct_type(id) else {
            return ty.clone();
        };
        let fixed = read
            .generics
            .iter()
            .take_while(|generic| !matches!(generic.kind, GenericKind::Pack { .. }));
        let map: Vec<(Location, &Argument)> =
            fixed.map(|generic| generic.at).zip(arguments).collect();
        let packs: Vec<Location> = read
            .generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .map(|generic| generic.at)
            .collect();
        if names_one_of(ty, &packs) {
            return Type::Unknown;
        }
        self.program.specialize_type(ty, &map)
    }

    /// Every field the struct `id` has, its parents' first. A field
    /// the struct declares again is listed once, as the struct has it.
    fn members(&self, id: Id) -> Vec<Member> {
        let mut members: Vec<Member> = Vec::new();
        let Some(fields) = self.fields.get(&id) else {
            return members;
        };
        for field in &fields.all {
            let member = Member {
                name: field.name.clone(),
                at: field.at,
                ty: field.ty.clone(),
                has_default: field.has_default,
                default: field
                    .default_of
                    .map(|((module, declaration), field)| FieldRef {
                        module,
                        declaration,
                        field,
                    }),
            };
            match members.iter_mut().find(|known| known.name == member.name) {
                Some(known) => *known = member,
                None => members.push(member),
            }
        }
        members
    }

    /// The struct `id` and every struct it inherits from.
    fn line(&self, id: Id) -> HashSet<Id> {
        let mut line: HashSet<Id> = HashSet::new();
        let mut to_do = vec![id];
        // Each struct is added once, so a cycle of inheritance ends.
        while let Some(current) = to_do.pop() {
            if line.insert(current) {
                to_do.extend(self.parents[&current].iter().map(|parent| parent.id));
            }
        }
        line
    }

    /// The fields the struct `id` has from its parents.
    fn inherited(&self, id: Id) -> Vec<Introduced> {
        self.fields
            .get(&id)
            .map(|fields| fields.inherited.clone())
            .unwrap_or_default()
    }

    /// TYPE-4: "A typed field introduction fixes its type and
    /// optionality. A field is optional when its type is nullable ...
    /// and only an optional field's default may be null. An untyped
    /// inherited override changes only the construction default of a
    /// field a parent has ... a conflict is an error."
    ///
    /// Optionality follows from the type, so two fields that agree in
    /// type agree in it.
    fn fields(&mut self, id: Id) {
        let Some(read) = self.struct_type(id) else {
            return;
        };
        let name = &self.declaration(id).name;
        let inherited = self.inherited(id);
        let mut problems: Vec<(&'static str, Location, String, Location)> = Vec::new();

        // Two parents that give one name two meanings. The same field
        // by two paths is one field.
        for (index, later) in inherited.iter().enumerate() {
            let conflict = inherited[..index].iter().find(|earlier| {
                earlier.name == later.name
                    && earlier.via != later.via
                    && differs(earlier, &later.ty)
            });
            if let Some(earlier) = conflict {
                problems.push((
                    codes::FIELD_CONFLICT,
                    self.parents[&id][later.via].at,
                    format!(
                        "`{name}` has `{}` from two parents: `{}` and `{}`",
                        later.name, earlier.ty, later.ty
                    ),
                    earlier.at,
                ));
            }
        }

        for (index, field) in read.fields.iter().enumerate() {
            if let Some(first) = read.fields[..index]
                .iter()
                .find(|first| first.name == field.name)
            {
                problems.push((
                    codes::FIELD_DUPLICATE,
                    field.at,
                    format!("`{name}` has two members named `{}`", field.name),
                    first.at,
                ));
                continue;
            }
            // Every field of this name the struct has from a parent: two
            // parents may each give one.
            let mut from_parents = inherited
                .iter()
                .filter(|parent| parent.name == field.name)
                .peekable();
            let inherits = from_parents.peek().is_some();
            // "Only an optional field's default may be null." The type
            // is the member's own, or for `name = null` the one each
            // parent gives the field, this struct's arguments in place.
            if field.null_default {
                let required = match &field.ty {
                    Some(ty) => (is_optional(ty) == Some(false)).then(|| (ty.clone(), field.at)),
                    None => inherited
                        .iter()
                        .filter(|parent| parent.name == field.name)
                        .find(|parent| is_optional(&parent.ty) == Some(false))
                        .map(|parent| (parent.ty.clone(), parent.at)),
                };
                if let Some((ty, declared)) = required {
                    problems.push((
                        codes::FIELD_NULL_DEFAULT,
                        field.default_at.unwrap_or(field.at),
                        format!(
                            "`{}` is `{ty}`, which is not optional, and its default is \
                             null: an optional field's type is nullable, `T?`, or an \
                             `atomic<T?>`",
                            field.name
                        ),
                        declared,
                    ));
                }
            }
            match (&field.ty, inherits) {
                // A field of its own.
                (Some(_), false) => {}
                (Some(ty), true) => {
                    // The first of them this one is not. One whose type
                    // is not known is passed over: another may be.
                    let conflict = from_parents.find(|parent| differs(parent, ty));
                    if let Some(parent) = conflict {
                        problems.push((
                            codes::FIELD_CONFLICT,
                            field.at,
                            format!(
                                "`{}` is `{ty}` here and `{}` in `{}`",
                                field.name,
                                parent.ty,
                                self.declaration(parent.origin.0).name
                            ),
                            parent.at,
                        ));
                    }
                }
                (None, true) => {}
                (None, false) => problems.push((
                    codes::FIELD_NOT_INHERITED,
                    field.at,
                    format!(
                        "`{} = ...` overrides the default of a parent's field, and `{name}` \
                         has no field `{}` from a parent",
                        field.name, field.name
                    ),
                    self.declaration(id).at,
                )),
            }
        }

        for (code, at, message, related) in problems {
            let note = match code {
                codes::FIELD_NOT_INHERITED => "the struct",
                codes::FIELD_DUPLICATE => "first declared here",
                codes::FIELD_NULL_DEFAULT => "the field",
                _ => "the other declaration",
            };
            self.diagnostics.emit(
                error(Category::Type, code, at, message, "TYPE-4").with_related(related, note),
            );
        }
    }

    // ---- Recursion (TYPE-6) ----

    /// The structs a value of type `ty` holds, each with whether it is
    /// reached through the elements of a collection: a list, a set, a
    /// dictionary or a window.
    ///
    /// A generic struct holds what its fields hold once its arguments
    /// stand for its parameters: with `struct Boxed<T> { values: list<T> }`,
    /// a `Boxed<Node>` holds `Node`s as the elements of a list. So the
    /// fields of each generic struct named are followed, with its
    /// arguments in place.
    fn holds(&self, ty: &Type) -> Vec<Held> {
        let mut found = Vec::new();
        self.walk(ty, false, false, &mut found, &mut Vec::new(), &mut {
            EXPANSIONS
        });
        found
    }

    /// Adds to `found` the structs that inherit from the abstract struct
    /// `id` and may be the application of it that `arguments` write: a
    /// value of that type is a value of one of them.
    ///
    /// `struct Child : Base<i64>` is a `Base<i64>` and no `Base<str>`. A
    /// struct that gives its parent one of its own parameters,
    /// `struct Child<U> : Base<U>`, may be any application. What a
    /// struct's own parameters are is not worked out, so every struct
    /// that inherits from one found may be one too.
    fn descendants(
        &self,
        id: Id,
        arguments: &[Argument],
        in_collection: bool,
        may_be_empty: bool,
        found: &mut Vec<Held>,
    ) {
        // The structs found, each added once.
        let mut held: HashSet<Id> = HashSet::new();
        // What each struct was applied to when its children were looked
        // at. A struct reached by two lines of parents is a descendant
        // by either, each with what that line gives it: its children
        // are looked at again for an application not yet followed.
        let mut followed: HashMap<Id, Vec<Vec<Option<Argument>>>> = HashMap::new();
        // The structs whose children are still to look at, each with
        // what is known of the arguments it is applied to: one for each
        // of its generic parameters, or `None` where it is not known.
        let known: Vec<Option<Argument>> = arguments.iter().cloned().map(Some).collect();
        let mut to_do: Vec<(Id, Vec<Option<Argument>>)> = vec![(id, known)];
        while let Some((parent, given)) = to_do.pop() {
            let Some(children) = self.children.get(&parent) else {
                continue;
            };
            for (child, applied) in children {
                // The child is this application of its parent when each
                // argument it gives the parent may be the one known,
                // its own parameters standing for one thing throughout.
                // A wrong count has been reported; what is there is
                // compared.
                let mut matching = Matching {
                    bound: Vec::new(),
                    packs: &self.packs,
                    open: false,
                };
                // What is known of the parent's arguments is in the
                // places of what the child writes, but where the parent
                // has a type pack of its own: one entry then stands
                // for a run of arguments.
                let unplaced = given.iter().any(Option::is_none)
                    && self.struct_type(parent).is_some_and(|read| {
                        read.generics
                            .iter()
                            .any(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
                    });
                let packs = &self.packs;
                let pack_of = |argument: &Argument| match argument {
                    Argument::Type(ty) => pack_of(ty, packs),
                    Argument::Constant(_) | Argument::NoResult => None,
                };
                // An argument not known may be anything.
                let mut each = |given: &Option<Argument>, applied: &Argument| {
                    given
                        .as_ref()
                        .is_none_or(|given| may_be(given, applied, &mut matching))
                };
                let fits = if !unplaced {
                    in_sequence(
                        &given,
                        applied,
                        &|given| given.as_ref().is_some_and(|given| pack_of(given).is_some()),
                        &pack_of,
                        &mut each,
                    )
                } else if applied.iter().any(|applied| pack_of(applied).is_some()) {
                    // A pack passed on to a parent that has one: the
                    // places are not known.
                    true
                } else {
                    given
                        .iter()
                        .zip(applied)
                        .all(|(given, applied)| each(given, applied))
                };
                let bound = matching.bound;
                if !fits {
                    continue;
                }
                // `insert` is false for a struct already there.
                if held.insert(*child) {
                    found.push(Held {
                        id: *child,
                        in_collection,
                        may_be_empty,
                        declared_in: id,
                    });
                }
                // What the child is applied to, for its own children:
                // what was found for each of its parameters.
                let passed_on: Vec<Option<Argument>> = self
                    .struct_type(*child)
                    .map(|read| {
                        read.generics
                            .iter()
                            .map(|generic| {
                                bound
                                    .iter()
                                    .find(|(at, _)| *at == generic.at)
                                    .map(|(_, argument)| argument.clone())
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                // An application already followed finds nothing new,
                // and a struct is followed a bounded number of times,
                // so that structs that inherit from one another, which
                // have been reported, end.
                let applications = followed.entry(*child).or_default();
                if applications.contains(&passed_on) || applications.len() >= APPLICATIONS {
                    continue;
                }
                applications.push(passed_on.clone());
                to_do.push((*child, passed_on));
            }
        }
    }

    /// Adds to `found` what a value of type `ty` holds. `path` is the
    /// generic structs whose fields are being followed, none of which is
    /// followed again inside itself; `budget` is how many more fields
    /// may be followed.
    fn walk(
        &self,
        ty: &Type,
        in_collection: bool,
        may_be_empty: bool,
        found: &mut Vec<Held>,
        path: &mut Vec<Id>,
        budget: &mut u32,
    ) {
        match ty {
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            } => {
                let id = (*module, *declaration);
                found.push(Held {
                    id,
                    in_collection,
                    may_be_empty,
                    declared_in: id,
                });
                // TYPE-6: "A field whose type is an abstract struct
                // holds every struct that inherits from it."
                self.descendants(id, arguments, in_collection, may_be_empty, found);
                for argument in arguments {
                    if let Argument::Type(argument) = argument {
                        self.walk(argument, in_collection, may_be_empty, found, path, budget);
                    }
                }
                // Only a struct given arguments has fields that depend
                // on them.
                let (Some(fields), false) = (self.fields.get(&id), arguments.is_empty()) else {
                    return;
                };
                // One generic struct inside another is followed as deep
                // as `DEPTH`, so that this function, which calls itself
                // for each, keeps little on the call stack.
                if path.contains(&id) || path.len() >= DEPTH {
                    return;
                }
                path.push(id);
                for field in &fields.all {
                    // A field that names no parameter holds the same
                    // whatever the arguments, and is its struct's own
                    // edge in the graph.
                    if !names_parameter(&field.ty) {
                        continue;
                    }
                    if *budget == 0 {
                        break;
                    }
                    *budget -= 1;
                    let given = self.in_place(&field.ty, id, arguments);
                    self.walk(&given, in_collection, may_be_empty, found, path, budget);
                }
                path.pop();
            }
            Type::Tuple(elements) => {
                for element in elements {
                    self.walk(element, in_collection, may_be_empty, found, path, budget);
                }
            }
            // TYPE-6: "a collection that may be empty, an unsized list, a
            // list of size zero, a set, or a dictionary".
            Type::List { element, size } => {
                let empty = match size {
                    None => true,
                    Some(size) => {
                        matches!(size.value, ConstantValue::Int(0) | ConstantValue::Unbounded)
                    }
                };
                self.walk(element, true, may_be_empty || empty, found, path, budget);
            }
            Type::Set(element) => self.walk(element, true, true, found, path, budget),
            Type::Dict { key, value } => {
                self.walk(key, true, true, found, path, budget);
                self.walk(value, true, true, found, path, budget);
            }
            Type::RollingWindow { value, .. } => {
                self.walk(value, true, may_be_empty, found, path, budget);
            }
            // Inside an `atomic<...>` a collection is part of one
            // snapshot. Only a collection outside it is on the path.
            Type::Atomic(inner) => {
                let mut inside = Vec::new();
                self.walk(inner, false, may_be_empty, &mut inside, path, budget);
                found.extend(inside.into_iter().map(|held| Held {
                    in_collection,
                    ..held
                }));
            }
            Type::Endpoint(inner)
            | Type::Delta(inner)
            | Type::Trace { cell: inner, .. }
            | Type::Nullable(inner)
            | Type::StripNull(inner)
            | Type::Expansion { pattern: inner, .. } => {
                self.walk(inner, in_collection, may_be_empty, found, path, budget);
            }
            Type::Result { value, error } => {
                self.walk(value, in_collection, may_be_empty, found, path, budget);
                self.walk(error, in_collection, may_be_empty, found, path, budget);
            }
            Type::Function(_)
            | Type::TypeValue
            | Type::Scalar(_)
            | Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::Signal
            | Type::Error
            | Type::ErrorContext
            | Type::Unknown => {}
        }
    }

    /// TYPE-6: "Recursive fields stay within their defining module. So
    /// that the recursion can end, a recursive field has a value that
    /// holds no struct of its cycle. It is optional (TYPE-4) ... or,
    /// inside an `atomic<...>`, it holds the struct only as elements of
    /// a collection that may be empty ... A recursive field's default,
    /// its own or a descendant's, is such a value: `null`, or the empty
    /// collection `[]`. Descendants cannot remove a null default it has
    /// ... Cycles through ... collection elements outside an
    /// `atomic<...>`" are rejected.
    fn recursion(&mut self, ids: &[Id]) {
        // A graph with a node for each struct, and an edge from each to
        // every struct it holds: the structs its fields hold, those it
        // has from its parents included, with the parents' arguments in
        // place. A value of an abstract struct's type is a value of one
        // of the structs that inherit from it, so an abstract struct
        // has an edge to each of those. A struct that holds itself,
        // directly or through others, is in a strongly connected group.
        let mut graph: DiGraph<Id, ()> = DiGraph::new();
        let nodes: HashMap<Id, NodeIndex> =
            ids.iter().map(|&id| (id, graph.add_node(id))).collect();
        // Each field that names a struct.
        let mut edges: Vec<FieldEdge> = Vec::new();
        for &id in ids {
            let Some(fields) = self.fields.get(&id) else {
                continue;
            };
            for field in &fields.all {
                let mut named = self.holds(&field.ty);
                named.retain(|held| nodes.contains_key(&held.id));
                for held in &named {
                    graph.add_edge(nodes[&id], nodes[&held.id], ());
                }
                if !named.is_empty() {
                    edges.push(FieldEdge {
                        owner: id,
                        name: field.name.clone(),
                        origin: field.origin,
                        at: field.at,
                        via: field.via,
                        ty: field.ty.clone(),
                        // TYPE-6: optional, so that the recursion can
                        // end. The type is the one this struct has the
                        // field with, its parents' arguments in place.
                        in_form: is_optional(&field.ty) != Some(false),
                        kept: !field.declared_null || field.null_default,
                        named,
                    });
                }
            }
        }
        // The group each struct is in.
        let mut group_of: HashMap<Id, usize> = HashMap::new();
        for (group, members) in kosaraju_scc(&graph).into_iter().enumerate() {
            for node in members {
                group_of.insert(graph[node], group);
            }
        }

        // The fields that are recursive edges: they hold a struct of
        // the group their own struct is in. `recursive` has where each
        // is declared; `faulty` those that are not as TYPE-6 has them,
        // with what is wrong.
        let mut recursive: Vec<(Id, (Id, usize))> = Vec::new();
        let mut faulty: Vec<(&FieldEdge, String)> = Vec::new();
        for edge in &edges {
            let group = group_of[&edge.owner];
            let back: Vec<&Held> = edge
                .named
                .iter()
                .filter(|held| group_of[&held.id] == group)
                .collect();
            if back.is_empty() {
                continue;
            }
            // Recursive for the struct that has it: a parent's field of
            // type `atomic<T>` is one in `Node : Base<Node>` and not in
            // `Value : Base<i64>`.
            recursive.push((edge.owner, edge.origin));
            // "Recursive fields stay within their defining module." A
            // struct of another module is reached back through an
            // abstract struct declared there.
            let abroad = back.iter().find(|held| held.declared_in.0 != edge.owner.0);
            // "Cycles through ... collection elements outside the
            // `atomic<...>`" are rejected; inside it a collection is
            // part of one snapshot.
            let through_collection = back.iter().any(|held| held.in_collection);
            // Where the struct that has the field declares its generic
            // parameters: after the parents' arguments stand in place,
            // the only parameters its field's type names are these.
            let own: Vec<Location> = self
                .struct_type(edge.owner)
                .map(|read| read.generics.iter().map(|generic| generic.at).collect())
                .unwrap_or_default();
            // A struct that itself gives the field a default other than
            // null is reported for that, below, where it writes it.
            let removed_here = self.struct_type(edge.owner).is_some_and(|read| {
                read.fields.iter().any(|field| {
                    field.has_default && !field.null_default && field.name == edge.name
                })
            });
            if let Some(held) = abroad {
                faulty.push((
                    edge,
                    format!(
                        " through `{}` of module `{}`: a recursive field stays within its \
                         module",
                        self.declaration(held.declared_in).name,
                        self.program.modules[held.declared_in.0].path
                    ),
                ));
            } else if through_collection {
                faulty.push((
                    edge,
                    " through the elements of a collection outside an `atomic<...>`".to_string(),
                ));
            } else if !edge.in_form && !back.iter().all(|held| held.may_be_empty) {
                // Optional, and so able to be null; or holding the
                // struct only as elements of a collection that may be
                // empty.
                faulty.push((
                    edge,
                    ": a recursive field is optional, its type nullable or an `atomic<...>` \
                     of a nullable type, or holds its struct only as elements of a \
                     collection that may be empty"
                        .to_string(),
                ));
            } else if !edge.kept && !removed_here {
                // "Descendants cannot remove a null default it has."
                faulty.push((
                    edge,
                    ": a struct between has removed its null default".to_string(),
                ));
            } else if let Some(grown) =
                grown(&edge.ty, &own, &|id| group_of.get(&id) == Some(&group))
            {
                // "Such a field gives a struct of its cycle each
                // generic parameter whole ... and no type built from
                // one."
                faulty.push((
                    edge,
                    format!(
                        ": `{grown}` is given a type built from a generic parameter, a new \
                         type at every step"
                    ),
                ));
            }
        }

        let mut reports = Vec::new();
        for (edge, fault) in &faulty {
            let owner = &self.declaration(edge.owner).name;
            // A field from a parent is at fault where it is declared
            // when its type there holds this struct whatever the
            // arguments; otherwise the fault is in what this struct
            // gives the parent, and is reported where it names it.
            let declared_so = edge.origin.0 == edge.owner
                || self
                    .struct_type(edge.origin.0)
                    .and_then(|read| read.fields.get(edge.origin.1))
                    .and_then(|field| field.ty.as_ref())
                    .is_some_and(|ty| {
                        self.holds(ty)
                            .iter()
                            .any(|held| group_of.get(&held.id) == group_of.get(&edge.owner))
                    });
            if declared_so {
                reports.push((
                    edge.at,
                    format!("`{}` makes `{owner}` hold itself{fault}", edge.name),
                ));
                continue;
            }
            let Some(parent) = self.parents[&edge.owner].get(edge.via) else {
                continue;
            };
            reports.push((
                parent.at,
                format!(
                    "`{owner}` holds itself through `{}`, a field of `{}`{fault}",
                    edge.name,
                    self.declaration(edge.origin.0).name
                ),
            ));
        }

        // "A recursive field's default, its own or a descendant's, is
        // such a value: `null`, or the empty collection `[]`.
        // Descendants cannot remove a null default it has, not for an
        // empty collection either."
        let faulty_fields: HashSet<(Id, usize)> =
            faulty.iter().map(|(edge, _)| edge.origin).collect();
        for &id in ids {
            let Some(read) = self.struct_type(id) else {
                continue;
            };
            // Only a struct that gives a field a default other than
            // null has anything to check.
            if !read
                .fields
                .iter()
                .any(|field| field.has_default && !field.null_default)
            {
                continue;
            }
            let inherited = self.inherited(id);
            // The struct and every struct it inherits from: a field is
            // recursive here when it is in any of them.
            let line = self.line(id);
            let is_recursive = |origin: (Id, usize)| {
                recursive
                    .iter()
                    .any(|(owner, declared)| *declared == origin && line.contains(owner))
            };
            for field in &read.fields {
                if !field.has_default || field.null_default {
                    continue;
                }
                // The field as a parent declares it, when this struct
                // gives a parent's field its default.
                let from_parents: Vec<&Introduced> = inherited
                    .iter()
                    .filter(|parent| parent.name == field.name && is_recursive(parent.origin))
                    .collect();
                if from_parents.iter().any(|parent| parent.declared_null) {
                    // Only a field declared with a null default has one
                    // to keep.
                    reports.push((
                        field.at,
                        format!(
                            "`{}` is a recursive field, and its default stays null",
                            field.name
                        ),
                    ));
                }
            }
        }
        // The default each struct has for a field that is recursive in
        // it: the one the field is declared with, or the last a struct
        // on the way down gave it. A field may be recursive only in a
        // struct below the one that writes its default, so the default
        // is judged where the field is recursive and reported where it
        // is written. One reported above for its type is not reported
        // for its default as well.
        for (owner, origin) in &recursive {
            if faulty_fields.contains(origin) {
                continue;
            }
            let Some(fields) = self.fields.get(owner) else {
                continue;
            };
            for field in fields.all.iter().filter(|field| field.origin == *origin) {
                // A null default that a struct below has replaced is
                // reported as that.
                let ends = !field.has_default
                    || field.null_default
                    || self.has_empty_collection_default(field);
                if ends || field.declared_null {
                    continue;
                }
                // A place reported already, for a null default removed
                // there, is not reported again.
                if let Some(at) = field.default_from
                    && !reports.iter().any(|(reported, _)| *reported == at)
                {
                    reports.push((
                        at,
                        format!(
                            "`{}` is a recursive field, and its default is `null` or the \
                             empty collection `[]`",
                            field.name
                        ),
                    ));
                }
            }
        }
        // One report for one place: two parents' paths may find the
        // same fault.
        reports.sort_by_key(|(at, _)| (at.file.index(), at.span.start));
        reports.dedup();
        for (at, message) in reports {
            self.diagnostics.emit(error(
                Category::Type,
                codes::FIELD_RECURSIVE,
                at,
                message,
                "TYPE-6",
            ));
        }
    }
}

/// What a struct's generic parameters stand for when it is taken to be
/// one application of its parent: each parameter, by where it is
/// declared, with the argument found for it.
type Bindings = Vec<(Location, Argument)>;

/// The fewest and the most types a type pack holds (GEN-10); `None`
/// for no most.
type Cardinality = (u64, Option<u64>);

/// Every type pack the program's structs declare, by where it is
/// declared, with its cardinality.
type Packs = HashMap<Location, Cardinality>;

/// What matching a struct against one application of its parent has
/// found, and what it reads.
struct Matching<'a> {
    /// What has been found for the struct's parameters.
    bound: Bindings,
    /// The type packs of the program's structs.
    packs: &'a Packs,
    /// True when both sides are written by the struct that has the
    /// field: a parameter on either side may then be anything, and
    /// nothing is bound.
    open: bool,
}

/// True when the argument a struct gives its parent, `applied`, may be
/// the argument `given` that a type writes for that parent. `bound` is
/// what has been found for the struct's parameters, and gains what
/// this argument finds.
///
/// A parameter of the struct stands for whatever is given in its
/// place, and for one thing wherever it is written: with
/// `struct Child<U> : Base<U, U>`, a `Base<i64, str>` is no `Child`. One
/// inside a type is matched there: with `Base<list<U>>`, a `Base<str>`
/// is no `Child`. What is not known, and a parameter of the struct that
/// writes `given`, may be anything.
fn may_be(given: &Argument, applied: &Argument, found: &mut Matching<'_>) -> bool {
    match (given, applied) {
        (Argument::Type(given), Argument::Type(applied)) => type_may_be(given, applied, found),
        (Argument::Constant(given), Argument::Constant(applied)) => {
            constant_may_be(given, applied, found)
        }
        // A type against a constant has been reported as the wrong
        // kind of argument.
        _ => true,
    }
}

/// The cardinality of the type pack `ty` names, when it names one.
fn pack_of(ty: &Type, packs: &Packs) -> Option<Cardinality> {
    match ty {
        // GEN-30: a pattern stands for as many types as its pack holds.
        Type::Parameter { at, .. } | Type::Expansion { pack: at, .. } => packs.get(at).copied(),
        _ => None,
    }
}

/// [`may_be`], for the arguments one generic type is given.
fn arguments_may_be(given: &[Argument], applied: &[Argument], found: &mut Matching<'_>) -> bool {
    let packs = found.packs;
    let pack_of = |argument: &Argument| match argument {
        Argument::Type(ty) => pack_of(ty, packs),
        Argument::Constant(_) | Argument::NoResult => None,
    };
    in_sequence(
        given,
        applied,
        &|given| pack_of(given).is_some(),
        &pack_of,
        &mut |given, applied| may_be(given, applied, found),
    )
}

/// True when the sequence a struct writes, `applied`, may be the
/// sequence `given`: the arguments of a generic type, or the elements
/// of a tuple. `passes_on` says whether an item of `given` passes on a
/// type pack, `pack_of` gives the cardinality of one of `applied` that
/// does, and `each` matches one item with another.
///
/// A type pack passed on stands for a run of items (GEN-10), as many
/// as the items before and after it leave, which is a number the pack
/// admits. With `struct Child<...Us> : Base<Row<Us, i64>>`, a
/// `Base<Row<str, f64, i64>>` may be a `Child`, `Us` holding `str` and
/// `f64`; a `Base<Row<str, f64>>` is none. Which types a pack holds is
/// not recorded. Where `given` passes on a pack, or `applied` two, the
/// places are not known and the sequences may be one.
fn in_sequence<G, A>(
    given: &[G],
    applied: &[A],
    passes_on: &dyn Fn(&G) -> bool,
    pack_of: &dyn Fn(&A) -> Option<Cardinality>,
    each: &mut dyn FnMut(&G, &A) -> bool,
) -> bool {
    if given.iter().any(passes_on) {
        return true;
    }
    let mut passed_on = applied
        .iter()
        .enumerate()
        .filter_map(|(index, item)| pack_of(item).map(|cardinality| (index, cardinality)));
    let Some((index, (minimum, maximum))) = passed_on.next() else {
        // No pack: item for item.
        return given.len() == applied.len()
            && given
                .iter()
                .zip(applied)
                .all(|(given, applied)| each(given, applied));
    };
    if passed_on.next().is_some() {
        return true;
    }
    // The items after the pack are the last of `given`.
    let after = applied.len() - index - 1;
    let Some(held) = given.len().checked_sub(index + after) else {
        return false;
    };
    let held = held as u64;
    if held < minimum || maximum.is_some_and(|maximum| held > maximum) {
        return false;
    }
    let before = given[..index].iter().zip(&applied[..index]);
    let last = given[given.len() - after..]
        .iter()
        .zip(&applied[index + 1..]);
    before
        .chain(last)
        .all(|(given, applied)| each(given, applied))
}

/// [`may_be`], for a type.
fn type_may_be(given: &Type, applied: &Type, found: &mut Matching<'_>) -> bool {
    match (given, applied) {
        // In what a struct gives its parent, a parameter is the
        // struct's own.
        (_, Type::Parameter { at, .. }) => {
            found.open || bind(*at, Argument::Type(given.clone()), found)
        }
        (Type::Unknown | Type::Parameter { .. }, _) | (_, Type::Unknown) => true,
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                ..
            },
        ) => {
            module == other_module
                && declaration == other_declaration
                && arguments_may_be(arguments, other_arguments, found)
        }
        (Type::Tuple(given), Type::Tuple(applied)) => {
            let packs = found.packs;
            in_sequence(
                given,
                applied,
                &|ty| pack_of(ty, packs).is_some(),
                &|ty| pack_of(ty, packs),
                &mut |given, applied| type_may_be(given, applied, found),
            )
        }
        (
            Type::List { element, size },
            Type::List {
                element: other_element,
                size: other_size,
            },
        ) => {
            let sizes = match (size, other_size) {
                (Some(size), Some(other_size)) => constant_may_be(size, other_size, found),
                (size, other_size) => size.is_none() == other_size.is_none(),
            };
            sizes && type_may_be(element, other_element, found)
        }
        (Type::Set(given), Type::Set(applied))
        | (Type::Endpoint(given), Type::Endpoint(applied))
        | (Type::Atomic(given), Type::Atomic(applied))
        | (Type::Delta(given), Type::Delta(applied))
        | (Type::Nullable(given), Type::Nullable(applied)) => type_may_be(given, applied, found),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => type_may_be(key, other_key, found) && type_may_be(value, other_value, found),
        (
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            },
            Type::RollingWindow {
                value: other_value,
                maximum: other_maximum,
                minimum: other_minimum,
            },
        ) => {
            // TYPE-11: "Omitted minimum equals maximum." A window with
            // none written has its maximum for one.
            let minimum = minimum.as_ref().unwrap_or(maximum);
            let other_minimum = other_minimum.as_ref().unwrap_or(other_maximum);
            constant_may_be(maximum, other_maximum, found)
                && constant_may_be(minimum, other_minimum, found)
                && type_may_be(value, other_value, found)
        }
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => type_may_be(value, other_value, found) && type_may_be(error, other_error, found),
        // Two scalars, or two types of different forms.
        (given, applied) => given == applied,
    }
}

/// [`may_be`], for a constant.
fn constant_may_be(given: &Constant, applied: &Constant, found: &mut Matching<'_>) -> bool {
    match (&given.value, &applied.value) {
        (_, ConstantValue::Parameter { at, .. }) => {
            found.open || bind(*at, Argument::Constant(given.clone()), found)
        }
        // `[N, 1]` against `[2, 1]`: each element, a parameter among
        // them bound to what is given in its place.
        (ConstantValue::List(givens), ConstantValue::List(applieds))
        | (ConstantValue::Tuple(givens), ConstantValue::Tuple(applieds))
            if givens.len() == applieds.len() =>
        {
            givens.iter().zip(applieds).all(|(given, applied)| {
                let element = |value: &ConstantValue| Constant {
                    text: value.key().unwrap_or_default(),
                    value: value.clone(),
                };
                constant_may_be(&element(given), &element(applied), found)
            })
        }
        _ => may_be_one(given, applied),
    }
}

/// True when two constants may be one value: neither is known to be
/// another ([`ConstantValue::same`]). A generic parameter, an expression
/// of one, and a constant whose value is not known may be anything.
fn may_be_one(left: &Constant, right: &Constant) -> bool {
    left.value.same(&right.value) != Some(false)
}

/// Records that the parameter declared at `at` stands for `argument`.
/// False when it already stands for something that cannot be the same.
fn bind(at: Location, argument: Argument, found: &mut Matching<'_>) -> bool {
    let Some((_, earlier)) = found.bound.iter().find(|(known, _)| *known == at) else {
        found.bound.push((at, argument));
        return true;
    };
    // Both are written by the struct that has the field. They are
    // matched as an argument is, a parameter of that struct on either
    // side being anything.
    let mut both = Matching {
        bound: Vec::new(),
        packs: found.packs,
        open: true,
    };
    may_be(earlier, &argument, &mut both)
}

/// The first type inside `ty` that gives a struct of the group an
/// argument built from a generic parameter of the struct that has the
/// field, as HGL writes it: `Node<list<T>>`, `Link<N + 1>`. A parameter
/// passed on whole, `Node<T>` and `Link<N>`, and a type that names
/// none, `Node<i64>`, are not such arguments. `own` holds where the
/// struct that has the field declares its generic parameters: after the
/// parents' arguments stand in place, those are the only parameters the
/// field's type names.
fn grown(ty: &Type, own: &[Location], in_group: &dyn Fn(Id) -> bool) -> Option<String> {
    match ty {
        Type::Named {
            module,
            declaration,
            arguments,
            ..
        } => {
            let built = arguments.iter().any(|argument| match argument {
                Argument::Type(argument) => {
                    !matches!(argument, Type::Parameter { .. }) && names_parameter(argument)
                }
                // A constant argument must be the parameter itself,
                // passed on whole: `Link<N>`. One built from it names a
                // new type at every step: `Link<N + 1>`.
                Argument::Constant(argument) => {
                    !matches!(argument.value, ConstantValue::Parameter { .. })
                        && argument.value.names_one_of(own)
                }
                Argument::NoResult => false,
            });
            if built && in_group((*module, *declaration)) {
                return Some(ty.to_string());
            }
            arguments.iter().find_map(|argument| match argument {
                Argument::Type(argument) => grown(argument, own, in_group),
                Argument::Constant(_) | Argument::NoResult => None,
            })
        }
        Type::Tuple(elements) => elements
            .iter()
            .find_map(|element| grown(element, own, in_group)),
        Type::List { element, .. } => grown(element, own, in_group),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. } => grown(inner, own, in_group),
        Type::Dict { key, value } => {
            grown(key, own, in_group).or_else(|| grown(value, own, in_group))
        }
        Type::RollingWindow { value, .. } => grown(value, own, in_group),
        Type::Result { value, error } => {
            grown(value, own, in_group).or_else(|| grown(error, own, in_group))
        }
        Type::Function(_)
        | Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => None,
    }
}

/// True when a field of type `ty` is not the field `parent` introduces.
/// A type that is not known, or a part of one that is not, differs from
/// nothing: it has been reported, and what is known of the rest is
/// still compared (ERR-9).
fn differs(parent: &Introduced, ty: &Type) -> bool {
    if matches!(parent.ty, Type::Unknown) || matches!(ty, Type::Unknown) {
        return false;
    }
    // A constant whose value is not known differs from nothing here: a
    // field is in conflict only where its type is known to be another.
    !agree_as(&parent.ty, ty, Agreement::Possible)
}

/// True when two types are the same as far as each is known. A constant
/// in one whose value is not known is the same as nothing
/// ([`ConstantValue::same`]): a type that holds one is not known to be
/// any type.
pub(crate) fn agree(left: &Type, right: &Type) -> bool {
    agree_as(left, right, Agreement::Known)
}

/// True when two types are one but for what of either is not read: a
/// type not known, or a constant not valued, which is the same as
/// nothing, itself included ([`ConstantValue::same`]). A generic
/// parameter is read, and is the same as itself alone.
pub(crate) fn agree_as_read(left: &Type, right: &Type) -> bool {
    agree_as(left, right, Agreement::AsRead)
}

/// TYPE-10: an unsized list in an input pattern can match a fixed list
/// at the same position. This comparison keeps every supplied extent
/// and otherwise checks the known parts as type agreement does.
pub(crate) fn agree_with_input_pattern(given: &Type, pattern: &Type) -> bool {
    agree_as(given, pattern, Agreement::InputPattern)
}

/// TYPE-5, EXPR-9: keep the public parts of a braced operand's type,
/// while a public `any` within a collection leaves that position open.
pub(crate) fn agrees_with_brace_schema(candidate: &Type, public: &Type) -> bool {
    agree_as(candidate, public, Agreement::BraceInput)
}

/// Whether two types are one: `Some(true)` where they are known to be,
/// `Some(false)` where they are known to differ, and `None` where a
/// constant in either is not known, `FBox<X>` beside `FBox<2.0>` with `X`
/// still to be given. GEN-3: "under negation/disjunction it only tests
/// already-resolved data", so a type equality has the three answers a
/// constant's has ([`ConstantValue::same`]). A generic type parameter
/// not yet given is such data too: `U` may be any type, so `U` beside
/// `i64` is not known to be it or to differ from it, while `list<U>`
/// beside `set<i64>` is known to differ whatever `U` is.
pub(crate) fn same_type(left: &Type, right: &Type) -> Option<bool> {
    if agree_as(left, right, Agreement::Known) {
        Some(true)
    } else if !agree_as(&opened(left), &opened(right), Agreement::Possible) {
        Some(false)
    } else {
        None
    }
}

/// GEN-6: a declared result contradicts its operator if a known part
/// differs. An expected list extent that depends on an unresolved value
/// leaves that extent open, even when the candidate writes no extent.
pub(crate) fn result_types_differ(expected: &Type, actual: &Type) -> bool {
    !agree_as(
        &opened(expected),
        &opened(actual),
        Agreement::CandidateResult,
    )
}

/// These forms cannot be judged by outer shape alone. An atomic or a
/// delta can normalize when its payload is known (TYPE-9, TYPE-16), and
/// structural equality does not compare an open callback slot on its own.
fn open_result_form(ty: &Type) -> bool {
    matches!(ty, Type::Atomic(_) | Type::Delta(_) | Type::Function(_))
        && ty.any_part(
            &|part| {
                matches!(part, Type::Unknown)
                    || matches!(part, Type::Function(template) if template.named_pack.is_some())
            },
            &|constant| constant.value.key().is_none(),
        )
}

/// `ty` with each generic type parameter it names replaced by a type
/// that is not known, which agrees with any ([`agree_as`]).
fn opened(ty: &Type) -> Type {
    // `any_part` takes a closure that cannot change what it captures,
    // so the parameters found are kept in a `RefCell`, whose contents
    // may change behind a shared reference.
    let found = std::cell::RefCell::new(Vec::new());
    ty.any_part(
        &|part| {
            if let Type::Parameter { at, .. } = part {
                found.borrow_mut().push(*at);
            }
            false
        },
        &|_| false,
    );
    let unknown = Argument::Type(Type::Unknown);
    let map: Vec<(Location, &Argument)> = found
        .into_inner()
        .into_iter()
        .map(|at| (at, &unknown))
        .collect();
    if map.is_empty() {
        return ty.clone();
    }
    substitute(ty, &map, &|_, _, _| None, &|_| None, None, None)
}

#[derive(Clone, Copy)]
enum Agreement {
    Known,
    InputPattern,
    BraceInput,
    Possible,
    CandidateResult,
    AsRead,
}

/// True for a constant that is not valued: it is not even known to be
/// the same as itself.
fn unread(constant: &Constant) -> bool {
    constant.value.same(&constant.value) != Some(true)
}

/// Compare the known parts, deciding whether an unresolved constant
/// can agree according to the kind of comparison.
fn agree_as(left: &Type, right: &Type, agreement: Agreement) -> bool {
    let agree = |left: &Type, right: &Type| agree_as(left, right, agreement);
    // A constant not known agrees with any, as a type not known does:
    // what is wrong with it has been reported, or it is still to be
    // said (ERR-9).
    let constants_agree = |left: &Constant, right: &Constant| {
        matches!(left.value, ConstantValue::Unknown)
            || matches!(right.value, ConstantValue::Unknown)
            || left
                .value
                .same(&right.value)
                .unwrap_or_else(|| match agreement {
                    Agreement::Possible | Agreement::CandidateResult => true,
                    Agreement::AsRead => unread(left) || unread(right),
                    _ => false,
                })
    };
    // An atomic or a delta normalizes once its payload is known (TYPE-9,
    // TYPE-16): with a part not known it may be another form.
    let unread_form = |ty: &Type| {
        matches!(ty, Type::Atomic(_) | Type::Delta(_))
            && ty.any_part(&|part| *part == Type::Unknown, &|_| false)
    };
    // Two lists of types agree when they are as long as each other and
    // agree place by place.
    let all = |left: &[Type], right: &[Type]| {
        left.len() == right.len()
            && left
                .iter()
                .zip(right)
                .all(|(left, right)| agree(left, right))
    };
    match (left, right) {
        (Type::Unknown, _) | (_, Type::Unknown) => true,
        (_, Type::Scalar(Scalar::Any)) if matches!(agreement, Agreement::BraceInput) => true,
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                ..
            },
        ) => {
            module == other_module
                && declaration == other_declaration
                && arguments.len() == other_arguments.len()
                && arguments
                    .iter()
                    .zip(other_arguments)
                    .all(|pair| match pair {
                        (Argument::Type(left), Argument::Type(right)) => {
                            // A known nominal schema has invariant generic arguments.
                            if matches!(agreement, Agreement::BraceInput) {
                                agree_with_input_pattern(left, right)
                            } else {
                                agree(left, right)
                            }
                        }
                        (Argument::Constant(left), Argument::Constant(right)) => {
                            constants_agree(left, right)
                        }
                        (left, right) => left == right,
                    })
        }
        (Type::Tuple(left), Type::Tuple(right)) => all(left, right),
        (
            Type::List { element, size },
            Type::List {
                element: other_element,
                size: other_size,
            },
        ) => {
            let sizes = match (size, other_size) {
                (Some(size), Some(other_size)) => {
                    constants_agree(size, other_size)
                        || size.value.same_extent(&other_size.value)
                        || other_size.value.same_extent(&size.value)
                }
                (Some(size), None) if matches!(agreement, Agreement::CandidateResult) => {
                    size.value.key().is_none()
                }
                (Some(size), None) if matches!(agreement, Agreement::InputPattern | Agreement::BraceInput) => {
                    !matches!(size.value, ConstantValue::Unbounded)
                }
                (size, other_size) => size == other_size,
            };
            sizes && agree(element, other_element)
        }
        (Type::Set(left), Type::Set(right))
        | (Type::Endpoint(left), Type::Endpoint(right))
        | (Type::Atomic(left), Type::Atomic(right))
        | (Type::Delta(left), Type::Delta(right))
        | (Type::Nullable(left), Type::Nullable(right))
        // A trace's style is judged where two traces meet (TST-7), and
        // is no part of what the trace is of.
        | (Type::Trace { cell: left, .. }, Type::Trace { cell: right, .. }) => agree(left, right),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => agree(key, other_key) && agree(value, other_value),
        (
            Type::RollingWindow {
                value,
                maximum,
                minimum,
            },
            Type::RollingWindow {
                value: other_value,
                maximum: other_maximum,
                minimum: other_minimum,
            },
        ) => {
            // TYPE-11: "Omitted minimum equals maximum." A window with
            // none written has its maximum for one.
            let minimum = minimum.as_ref().unwrap_or(maximum);
            let other_minimum = other_minimum.as_ref().unwrap_or(other_maximum);
            constants_agree(maximum, other_maximum)
                && constants_agree(minimum, other_minimum)
                && agree(value, other_value)
        }
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => agree(value, other_value) && agree(error, other_error),
        (left, right) => {
            left == right
                || (matches!(agreement, Agreement::CandidateResult)
                    && (open_result_form(left) || open_result_form(right)))
                || (matches!(agreement, Agreement::AsRead)
                    && (unread_form(left) || unread_form(right)))
        }
    }
}
