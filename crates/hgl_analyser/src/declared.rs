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

use crate::body::terms::{Aggregate, Head, Primitive, Role};
use crate::body::{OwnerId, Slot, Term, WrittenForm, walk};
use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_source::FileId;
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use crate::constant::{Constants, Scope};
use crate::hir::{self, DefaultExpr, Expr, ExprKind, Stmt};
use crate::program::{Declaration, DeclarationKind, Program};
use crate::read::written_type;
use crate::types::{
    Argument, Constant, ConstantValue, Detail, EnumMember, EnumType, FieldRef, GenericKind, Member,
    Scalar, StructType, Type,
};
use crate::{codes, error};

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

/// Checks every struct of the program.
pub(crate) fn check(program: &mut Program, diagnostics: &mut Diagnostics) {
    let ids = populate_structs(program, diagnostics, true);
    // TYPE-18, GEN-13: now that every module's declaration details and
    // initial struct members are in place, resolve declaration-level
    // deferred `type(...)` arguments before field-conflict, recursion,
    // delta, and signature checks consume them.
    if crate::values::resolve_declared_type_queries(program, diagnostics) {
        let mut silent = Diagnostics::new();
        populate_structs(program, &mut silent, false);
    }
    let mut structs = build_structs(program, diagnostics, false);
    for &id in &ids {
        structs.fields(id);
    }
    structs.recursion(&ids);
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

/// The fields one struct has.
#[derive(Debug, Clone, Default)]
struct Fields {
    /// Those it has from its parents.
    inherited: Vec<Introduced>,
    /// Those, then its own.
    all: Vec<Introduced>,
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

/// True when `ty` names a generic parameter, itself or inside it.
pub(crate) fn names_parameter(ty: &Type) -> bool {
    ty.any_part(
        &|part| matches!(part, Type::Parameter { .. } | Type::PackMember { .. }),
        &|_| false,
    )
}

/// Resolve a bound query by checking it, or by reading its lowered identity.
pub(crate) type QueryResolver<'a> = dyn Fn(Location, &[(Location, Argument)]) -> Option<Type> + 'a;

type PackMember<'a> = dyn Fn(Location, &str, &Constant) -> Option<Type> + 'a;

/// Replace generic parameters with their bound arguments throughout a type.
fn substitute(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    applications: bool,
    resolve: Option<&QueryResolver<'_>>,
) -> Type {
    // `Box::new` puts the substituted part where a `Box<Type>` points.
    let part = |inner: &Type| Box::new(substitute(inner, map, member, pack, applications, resolve));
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
                    let expanded = if applications {
                        match argument {
                            Argument::Type(Type::Parameter { at, .. }) => pack(*at),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    let single = expanded.is_none().then(|| match argument {
                        Argument::Type(argument) => Argument::Type(substitute(
                            argument,
                            map,
                            member,
                            pack,
                            applications,
                            resolve,
                        )),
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
                        && let Some(types) = pack(*at)
                    {
                        return types;
                    }
                    vec![substitute(
                        element,
                        map,
                        member,
                        pack,
                        applications,
                        resolve,
                    )]
                })
                .collect(),
        ),
        Type::List { element, size } => Type::list(
            substitute(element, map, member, pack, applications, resolve),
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
                *ty = substitute(ty, map, member, pack, applications, resolve);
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
                .map(|ty| substitute(ty, map, member, pack, applications, resolve));
            Type::Function(Box::new(function))
        }
        // TYPE-16: "In a generic declaration it stays as written until
        // T is known", and is then what the table gives for that T.
        Type::Delta(inner) => {
            Type::delta(substitute(inner, map, member, pack, applications, resolve))
        }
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
                    Type::trace_cell(substitute(of, map, member, pack, applications, resolve))
                }
                own if names_parameter(own) => {
                    match substitute(own, map, member, pack, applications, resolve) {
                        of @ (Type::Tuple(_) | Type::Atomic(_) | Type::RollingWindow { .. }) => {
                            Type::trace_cell(of)
                        }
                        other => other,
                    }
                }
                other => substitute(other, map, member, pack, applications, resolve),
            };
            Type::Trace {
                cell: Box::new(cell),
                style: *style,
            }
        }
        // TYPE-14: "either a T or null". A `T?` whose T is given a
        // nullable type is that type.
        Type::Nullable(inner) => {
            match substitute(inner, map, member, pack, applications, resolve) {
                inner @ Type::Nullable(_) => inner,
                inner => Type::Nullable(Box::new(inner)),
            }
        }
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => ty.clone(),
    }
}

/// True when `ty` names one of the generic parameters declared at
/// `declared`, itself or inside it.
pub(crate) fn names_one_of(ty: &Type, declared: &[Location]) -> bool {
    if declared.is_empty() {
        return false;
    }
    ty.any_part(
        &|part| match part {
            Type::Parameter { at, .. } => declared.contains(at),
            Type::PackMember { pack, key, .. } => {
                declared.contains(pack) || key.value.names_one_of(declared)
            }
            _ => false,
        },
        &|_| false,
    )
}

/// True when a type, a size or a constant argument nested in it names a
/// parameter of the enclosing generic declaration (GEN-2, TYPE-18).
pub(crate) fn mentions(ty: &Type, own: &[Location]) -> bool {
    names_one_of(ty, own) || ty.any_part(&|_| false, &|constant| constant.value.names_one_of(own))
}

/// The most a type may weigh once arguments stand for its parameters.
/// A type weighs one for itself and for each type inside it.
const WEIGHT: usize = 10_000;

/// How much a type weighs: one for itself and for each type inside it.
pub(crate) fn weight(ty: &Type) -> usize {
    1 + match ty {
        Type::Named { arguments, .. } => arguments
            .iter()
            .map(|argument| match argument {
                Argument::Type(argument) => weight(argument),
                Argument::Constant(_) | Argument::NoResult => 1,
            })
            .sum(),
        Type::Tuple(elements) => elements.iter().map(weight).sum(),
        Type::List { element, .. } => weight(element),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::StripNull(inner) => weight(inner),
        Type::Dict { key, value } => weight(key) + weight(value),
        Type::RollingWindow { value, .. } => weight(value),
        Type::Result { value, error } => weight(value) + weight(error),
        Type::Function(function) => {
            function
                .parameters
                .iter()
                .map(|parameter| weight(parameter.ty()))
                .sum::<usize>()
                + function.result.as_ref().map_or(0, weight)
        }
        Type::TypeValue
        | Type::Scalar(_)
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::Signal
        | Type::Error
        | Type::ErrorContext
        | Type::Unknown => 0,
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
                argument => crate::instance::placed(argument, map),
            };
            (*declared, argument)
        })
        .collect();
    resolver
        .and_then(|resolve| resolve(at, &bindings))
        .map(|ty| ConstantValue::Type(Box::new(ty)))
        .unwrap_or(ConstantValue::InstanceTypeQuery { at, bindings })
}

impl Program {
    /// Specialize a declared type, including cold queries whose overload is
    /// chosen by a concrete generic application (TYPE-18).
    pub(crate) fn specialize_type(&self, ty: &Type, map: &[(Location, &Argument)]) -> Type {
        self.resolve_instance_type(substitute_within(ty, map))
    }

    pub(crate) fn resolve_instance_type(&self, ty: Type) -> Type {
        self.resolve_query_types(ty, &|at, args| self.instance_query_type(at, args))
    }

    pub(crate) fn resolve_query_types(&self, ty: Type, resolve: &QueryResolver<'_>) -> Type {
        if self.has_dependent_type_queries && crate::constant::type_has_instance_query(&ty) {
            substitute(&ty, &[], &|_, _, _| None, &|_| None, false, Some(resolve))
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

/// GEN-10 and GEN-17: specialize member types and expand type packs in
/// a tuple's element sequence. A scalar type parameter remains one element.
pub(crate) fn substitute_with_packs(
    ty: &Type,
    map: &[(Location, &Argument)],
    member: &PackMember<'_>,
    pack: &dyn Fn(Location) -> Option<Vec<Type>>,
    pack_weight: usize,
) -> Type {
    let heaviest = map
        .iter()
        .map(|(_, argument)| match argument {
            Argument::Type(argument) => weight(argument),
            Argument::Constant(_) | Argument::NoResult => 1,
        })
        .max()
        .unwrap_or(1);
    if weight(ty).saturating_mul(heaviest.max(pack_weight)) > WEIGHT {
        return Type::Unknown;
    }
    substitute(ty, map, member, pack, false, None)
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
    let heaviest = map
        .iter()
        .map(|(_, argument)| match argument {
            Argument::Type(ty) => weight(ty),
            _ => 1,
        })
        .max()
        .unwrap_or(1);
    (weight(ty).saturating_mul(heaviest.max(pack_weight)) <= WEIGHT)
        .then(|| substitute(ty, map, member, pack, true, None))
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
        for (via, parent) in self.parents[&id].iter().enumerate() {
            // A parent with no fields is part of a cycle of
            // inheritance, which has been reported.
            let Some(fields) = known.get(&parent.id) else {
                continue;
            };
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
        // A default this struct gives a field a parent has, by
        // `name = value` or by declaring the field again, is the one a
        // construction takes, for this struct and those below it.
        if let Some(read) = self.struct_type(id) {
            let written = read.fields.iter().enumerate();
            for (index, field) in written.filter(|(_, field)| field.has_default) {
                for inherited in all.iter_mut().filter(|parent| parent.name == field.name) {
                    inherited.has_default = true;
                    inherited.null_default = field.null_default;
                    inherited.empty_default = field.empty_default;
                    inherited.default_from = Some(field.at);
                    inherited.default_of = Some((id, index));
                }
            }
        }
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
        }
        Fields { inherited, all }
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
        let map = fixed_arguments(read, arguments);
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
            | Type::StripNull(inner) => {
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
        Type::Parameter { at, .. } => packs.get(at).copied(),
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
        | Type::StripNull(inner) => grown(inner, own, in_group),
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
    substitute(ty, &map, &|_, _, _| None, &|_| None, false, None)
}

#[derive(Clone, Copy)]
enum Agreement {
    Known,
    InputPattern,
    BraceInput,
    Possible,
    CandidateResult,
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
            || left.value.same(&right.value).unwrap_or(matches!(
                agreement,
                Agreement::Possible | Agreement::CandidateResult
            ))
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
        }
    }
}

// ---- Inherited defaults (UNIT-9) ----

/// UNIT-9: "Compare inherited defaults by bound expression and canonical
/// type after substitution, before folding. Declaration identity
/// matters; source location, alias spelling, and how a literal is
/// written do not (UNIT-13). ... Conflicting inherited defaults require
/// an explicit child override."
///
/// TYPE-4 keeps a field whose type or optionality differs on
/// `field.conflict`, so only a field whose type agrees on every parent
/// is read here. UNIT-16, proposed, names the rejection: one
/// `field.default_conflict`, in the category `type`, at the child
/// struct's name (#1642).
///
/// It runs once every declaration's defaults are typed: a parent's
/// default is read again in the child's generic environment, so the
/// comparison sees the canonical types and values after substitution.
/// A form the comparison does not read is no evidence that two defaults
/// differ; the rule's remaining gaps are listed in `docs/rules`.
pub(crate) fn check_default_conflicts(program: &Program, diagnostics: &mut Diagnostics) {
    for (module_index, module) in program.modules.iter().enumerate() {
        for (declaration_index, detail) in module.details.iter().enumerate() {
            let Detail::Struct(read) = detail else {
                continue;
            };
            let id = (module_index, declaration_index);
            for member in &read.members {
                // A default the struct writes itself is the explicit
                // override UNIT-9 asks for.
                if member
                    .default
                    .is_some_and(|default| (default.module, default.declaration) == id)
                {
                    continue;
                }
                // Every parent that has the field, its arguments and its
                // default, whether or not it gives one: the field's type
                // must agree on all of them (TYPE-4, UNIT-16).
                let mut defaults = Vec::new();
                let mut agrees = true;
                for (index, parent) in read.parents.iter().enumerate() {
                    let Type::Named {
                        module,
                        declaration,
                        arguments,
                        ..
                    } = parent
                    else {
                        continue;
                    };
                    let parent_id = (*module, *declaration);
                    let Some(Detail::Struct(parent_read)) =
                        program.modules[parent_id.0].details.get(parent_id.1)
                    else {
                        continue;
                    };
                    let Some(parent_member) = parent_read
                        .members
                        .iter()
                        .find(|other| other.name == member.name)
                    else {
                        continue;
                    };
                    if !field_type_agrees(
                        program,
                        parent_read,
                        arguments,
                        &parent_member.ty,
                        &member.ty,
                    ) {
                        agrees = false;
                    }
                    if let Some(default) = parent_member.default {
                        defaults.push((index, default));
                    }
                }
                // Defer the ancestry walk until defaults actually compete.
                if !agrees || defaults.len() < 2 {
                    continue;
                }
                let mut distinct = Vec::new();
                for (index, default) in defaults {
                    let Some(applied) = default_arguments(program, id, index, default) else {
                        continue;
                    };
                    // One field reached by two paths with the same
                    // applied arguments is one default; the same
                    // declaration by different arguments is not.
                    if distinct.iter().any(|(known, known_applied)| {
                        *known == default && *known_applied == applied
                    }) {
                        continue;
                    }
                    distinct.push((default, applied));
                }
                if distinct.len() < 2 {
                    continue;
                }
                let mut specialized: Vec<(DefaultExpr, FieldRef, Vec<Argument>)> = Vec::new();
                for (default, applied) in &distinct {
                    // A default this pass cannot read again is reported
                    // where it is declared; the others still compare.
                    if let Some(value) =
                        program.specialize_field_default(*default, applied, &member.ty)
                    {
                        specialized.push((value, *default, applied.clone()));
                    }
                }
                if specialized.len() < 2 {
                    continue;
                }
                let mut conflict = false;
                'compare: for (index, (left, left_field, left_arguments)) in
                    specialized.iter().enumerate()
                {
                    let left_map = applied_arguments(program, *left_field, left_arguments);
                    for (right, right_field, right_arguments) in &specialized[index + 1..] {
                        let right_map = applied_arguments(program, *right_field, right_arguments);
                        if same_default(left, &left_map, right, &right_map) == Same::No {
                            conflict = true;
                            break 'compare;
                        }
                    }
                }
                if conflict {
                    let declaration = &module.declarations[declaration_index];
                    diagnostics.emit(crate::local_error(
                        Category::Type,
                        codes::local::FIELD_DEFAULT_CONFLICT,
                        declaration.at,
                        format!(
                            "`{}` inherits `{}` with different defaults and writes no override",
                            declaration.name, member.name
                        ),
                        "UNIT-9",
                    ));
                }
            }
        }
    }
}

/// The generic parameters of the struct that declares `default`, each
/// with the argument at its place after substitution.
fn applied_arguments<'a>(
    program: &'a Program,
    default: FieldRef,
    arguments: &'a [Argument],
) -> Vec<(Location, &'a Argument)> {
    let Some(Detail::Struct(read)) = program.modules[default.module]
        .details
        .get(default.declaration)
    else {
        return Vec::new();
    };
    fixed_arguments(read, arguments)
}

/// GEN-2: only the parameters before a pack take one argument each.
/// The pack can consume any number of the remaining arguments.
pub(crate) fn fixed_arguments<'a>(
    read: &StructType,
    arguments: &'a [Argument],
) -> Vec<(Location, &'a Argument)> {
    read.generics
        .iter()
        .take_while(|generic| !matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|generic| generic.at)
        .zip(arguments)
        .collect()
}

/// True when the parent's member type, with the arguments the child
/// gives the parent in place, is `child_ty`. A field whose type names a
/// pack parameter is not determinate
/// and is not compared (TYPE-4, GEN-2).
fn field_type_agrees(
    program: &Program,
    parent: &StructType,
    arguments: &[Argument],
    parent_ty: &Type,
    child_ty: &Type,
) -> bool {
    let map = fixed_arguments(parent, arguments);
    let packs: Vec<Location> = parent
        .generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|generic| generic.at)
        .collect();
    if names_one_of(parent_ty, &packs) {
        return false;
    }
    let parent_ty = program.specialize_type(parent_ty, &map);
    // A type not known may be anything; it is no agreement (ERR-9).
    if matches!(parent_ty, Type::Unknown) || matches!(child_ty, Type::Unknown) {
        return false;
    }
    agree(&parent_ty, child_ty)
}

/// UNIT-9, TYPE-4: follow the effective default in inheritance order.
/// A path through an override no longer supplies the original field.
/// Like `fields_of`, take the first path for a repeated field.
fn default_arguments(
    program: &Program,
    mut current: Id,
    mut index: usize,
    default: FieldRef,
) -> Option<Vec<Argument>> {
    let mut applied = Vec::new();
    let mut visited = HashSet::new();
    loop {
        // TYPE-6: a cycle has already been reported.
        if !visited.insert(current) {
            return None;
        }
        let module = &program.modules[current.0];
        let Detail::Struct(read) = module.details.get(current.1)? else {
            return None;
        };
        let Type::Named {
            module: next,
            declaration,
            arguments,
            ..
        } = read.parents.get(index)?
        else {
            return None;
        };
        let next = (*next, *declaration);
        let Detail::Struct(parent) = program.modules[next.0].details.get(next.1)? else {
            return None;
        };
        applied = parent_arguments(
            program,
            (current, read),
            index,
            (next, parent),
            arguments,
            &applied,
        )?;
        current = next;
        if current == (default.module, default.declaration) {
            return Some(applied);
        }
        index = parent.parents.iter().position(|base| {
            let Type::Named {
                module,
                declaration,
                ..
            } = base
            else {
                return false;
            };
            matches!(program.modules[*module].details.get(*declaration), Some(Detail::Struct(base))
                if base.members.iter().any(|member| member.default == Some(default)))
        })?;
    }
}

/// UNIT-9: the canonical type has already folded constant subexpressions.
/// Read the original generic inputs on each edge with the preceding
/// substitutions, before deciding if two paths supply the same default.
fn parent_arguments(
    program: &Program,
    (current, read): (Id, &StructType),
    index: usize,
    (target, parent): (Id, &StructType),
    arguments: &[Argument],
    applied: &[Argument],
) -> Option<Vec<Argument>> {
    let map = fixed_arguments(read, applied);
    let mut placed: Vec<_> = arguments
        .iter()
        .map(|arg| crate::instance::placed(arg, &map))
        .collect();
    if !arguments
        .iter()
        .any(|arg| matches!(arg, Argument::Constant(_)))
    {
        return Some(placed);
    }
    let module = &program.modules[current.0];
    let declared = &module.declarations[current.1];
    let owner = declared.typing_owner();
    let body = program.body_tree.owner(owner);
    let base = body
        .roots
        .iter()
        .filter(|(slot, _)| matches!(slot, Slot::Base(_)))
        .filter_map(|(_, base)| written_type(body, Some(*base)))
        .nth(index)?;
    // GEN-2: a parent application either supplies all its arguments
    // in the child or takes all its defaults from the parent.
    let (file, owner, entries, supplied) = match body.term(base.term) {
        Term::Apply { inputs, .. } => (
            module.files[declared.file].file,
            owner,
            inputs
                .iter()
                .filter(|input| input.role == Role::Generic)
                .map(|input| input.value)
                .collect(),
            Some((read, map.as_slice())),
        ),
        Term::Ref(_) => {
            let (file, owner, defaults) =
                crate::read::bare_struct_generic_defaults(program, target.0, target.1)?;
            (file, owner, defaults, None)
        }
        _ => return Some(placed),
    };
    let constants = Constants::for_default_comparison();
    for (index, (generic, input)) in parent.generics.iter().zip(entries).enumerate() {
        let GenericKind::Value(ty) = &generic.kind else {
            continue;
        };
        let bound = fixed_arguments(parent, &placed);
        // GEN-8: contextualize literals using the applied parameter type.
        let expected = program.specialize_type(ty, &bound);
        // GEN-2, UNIT-9: mirror defaults_of for a bare parent. Only
        // earlier entries hold expressions read before folding.
        let (parameters, bindings) = match supplied {
            Some(child) => child,
            None => (parent, bound.get(..index)?),
        };
        let scope = Scope {
            program,
            file,
            parameter: &|at| value_parameter(parameters, at),
            arguments: bindings,
            type_packs: &[],
            constants: &constants,
        };
        if let Ok(expression) = crate::constant::typed((owner, input), Some(&expected), &scope)
            && let Some(Argument::Constant(given)) = placed.get_mut(index)
        {
            if !within_default_weight(&expression.value) {
                return None;
            }
            given.value = expression.value;
        }
    }
    Some(placed)
}

/// UNIT-9: a chain of parents each passing N + N doubles the number
/// of operands at every edge, even for a concrete initial argument.
/// Apply the existing substitution bound before copying a tree onward.
fn within_default_weight(value: &ConstantValue) -> bool {
    let mut pending = vec![value];
    for _ in 0..WEIGHT {
        match pending.pop() {
            None => return true,
            Some(
                ConstantValue::Unary(_, operand) | ConstantValue::Constructed { from: operand, .. },
            ) => pending.push(operand),
            Some(
                ConstantValue::Binary(_, left, right) | ConstantValue::RangeLength(left, right),
            ) => {
                pending.push(left);
                pending.push(right);
            }
            Some(ConstantValue::List(entries) | ConstantValue::Tuple(entries)) => {
                pending.extend(entries)
            }
            _ => {}
        }
    }
    pending.is_empty()
}

/// The declared type of a value parameter in a parent application (GEN-8).
fn value_parameter(read: &StructType, at: Location) -> Option<Type> {
    match &read.generics.iter().find(|generic| generic.at == at)?.kind {
        GenericKind::Value(ty) => Some(ty.clone()),
        _ => None,
    }
}

/// The answer of comparing two inherited defaults: one, not one, or a
/// form this check does not read. Only `No` is a conflict: a form left
/// unread is no evidence that two defaults differ.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Same {
    Yes,
    No,
    Unknown,
}

impl Same {
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::No, _) | (_, Self::No) => Self::No,
            (Self::Yes, Self::Yes) => Self::Yes,
            _ => Self::Unknown,
        }
    }
}

fn all_same(answers: impl IntoIterator<Item = Same>) -> Same {
    answers.into_iter().fold(Same::Yes, Same::and)
}

/// UNIT-9: whether two defaults, read in the child's generic environment
/// with the arguments each declaring struct is given, are one default.
fn same_default(
    left: &DefaultExpr,
    left_map: &[(Location, &Argument)],
    right: &DefaultExpr,
    right_map: &[(Location, &Argument)],
) -> Same {
    same_locals(&left.locals, &right.locals).and(same_expr(
        &left.value,
        left_map,
        &right.value,
        right_map,
    ))
}

/// Two local tables are one where each local has the local's type,
/// kind and value category.
fn same_locals(left: &[hir::Local], right: &[hir::Local]) -> Same {
    if left.len() != right.len() {
        return Same::No;
    }
    all_same(left.iter().zip(right).map(|(left, right)| {
        same_flag(left.ty == right.ty && left.kind == right.kind && left.category == right.category)
    }))
}

/// UNIT-9: two bound expressions are one where their forms, the
/// declarations their names bind and their canonical types after
/// substitution are one, before any folding. `left_map` and `right_map`
/// give each expression's generic parameters their applied arguments.
fn same_expr(
    left: &Expr,
    left_map: &[(Location, &Argument)],
    right: &Expr,
    right_map: &[(Location, &Argument)],
) -> Same {
    // EXPR-5 gives a literal its place's type: `= 1` and `= 1.0` of an
    // `f64` are the same number (UNIT-13). Both sides must have that
    // type: beside an `any`, `1` and `1.0` keep their own types (TYPE-8).
    if left.ty == Type::Scalar(Scalar::F64)
        && right.ty == Type::Scalar(Scalar::F64)
        && let (Some(left), Some(right)) = (numeric_value(left), numeric_value(right))
    {
        return if left.0 == right.0 && crate::constant::same_float(left.1, right.1) {
            Same::Yes
        } else {
            Same::No
        };
    }
    let types = match same_type(&left.ty, &right.ty) {
        Some(true) => Same::Yes,
        Some(false) => return Same::No,
        None => Same::Unknown,
    };
    // UNIT-9: a symbolic argument has no literal HIR representation.
    // Substitute it before distinguishing a parameter from an operation.
    if let Some(value) = symbolic_argument(left, left_map) {
        return types.and(same_symbolic(value, right, right_map));
    }
    if let Some(value) = symbolic_argument(right, right_map) {
        return types.and(same_symbolic(value, left, left_map));
    }
    if std::mem::discriminant(&left.kind) != std::mem::discriminant(&right.kind) {
        return Same::No;
    }
    let kinds = match (&left.kind, &right.kind) {
        (ExprKind::Literal(left), ExprKind::Literal(right)) => same_value(left, right),
        (
            ExprKind::Constant {
                module: left_module,
                declaration: left_declaration,
            },
            ExprKind::Constant {
                module: right_module,
                declaration: right_declaration,
            },
        ) => same_flag(left_module == right_module && left_declaration == right_declaration),
        (ExprKind::Local(left), ExprKind::Local(right)) => same_flag(left == right),
        (ExprKind::GenericValue { at: left, .. }, ExprKind::GenericValue { at: right, .. }) => {
            same_flag(left == right)
        }
        (ExprKind::Widen(left), ExprKind::Widen(right)) => {
            same_expr(left, left_map, right, right_map)
        }
        (
            ExprKind::Unary {
                operator: left_operator,
                operand: left_operand,
            },
            ExprKind::Unary {
                operator: right_operator,
                operand: right_operand,
            },
        ) => same_flag(left_operator == right_operator).and(same_expr(
            left_operand,
            left_map,
            right_operand,
            right_map,
        )),
        (
            ExprKind::Binary {
                operator: left_operator,
                left: left_left,
                right: left_right,
            },
            ExprKind::Binary {
                operator: right_operator,
                left: right_left,
                right: right_right,
            },
        ) => same_flag(left_operator == right_operator)
            .and(same_expr(left_left, left_map, right_left, right_map))
            .and(same_expr(left_right, left_map, right_right, right_map)),
        (
            ExprKind::Call {
                callee: left_callee,
                arguments: left_arguments,
                form: left_form,
                ..
            },
            ExprKind::Call {
                callee: right_callee,
                arguments: right_arguments,
                form: right_form,
                ..
            },
        ) => same_flag(left_form == right_form)
            .and(same_callee(left_callee, left_map, right_callee, right_map))
            .and(same_arguments(
                left_arguments,
                left_map,
                right_arguments,
                right_map,
            )),
        (
            ExprKind::Construct {
                module: left_module,
                declaration: left_declaration,
                arguments: left_arguments,
                ..
            },
            ExprKind::Construct {
                module: right_module,
                declaration: right_declaration,
                arguments: right_arguments,
                ..
            },
        ) => same_flag(left_module == right_module && left_declaration == right_declaration).and(
            same_arguments(left_arguments, left_map, right_arguments, right_map),
        ),
        (
            ExprKind::EnumMember {
                module: left_module,
                declaration: left_declaration,
                member: left_member,
            },
            ExprKind::EnumMember {
                module: right_module,
                declaration: right_declaration,
                member: right_member,
            },
        ) => same_flag(
            left_module == right_module
                && left_declaration == right_declaration
                && left_member == right_member,
        ),
        (
            ExprKind::EnumFrom {
                module: left_module,
                declaration: left_declaration,
                value: left_value,
            },
            ExprKind::EnumFrom {
                module: right_module,
                declaration: right_declaration,
                value: right_value,
            },
        ) => same_flag(left_module == right_module && left_declaration == right_declaration)
            .and(same_expr(left_value, left_map, right_value, right_map)),
        (ExprKind::DeferredEnumFrom(left), ExprKind::DeferredEnumFrom(right)) => {
            same_expr(left, left_map, right, right_map)
        }
        (
            ExprKind::Field {
                base: left_base,
                member: left_member,
            },
            ExprKind::Field {
                base: right_base,
                member: right_member,
            },
        ) => same_flag(left_member == right_member)
            .and(same_expr(left_base, left_map, right_base, right_map)),
        (
            ExprKind::DeferredMember {
                base: left_base,
                name: left_name,
                variant_proven: left_variant,
                ..
            },
            ExprKind::DeferredMember {
                base: right_base,
                name: right_name,
                variant_proven: right_variant,
                ..
            },
        ) => same_flag(left_name == right_name && left_variant == right_variant)
            .and(same_expr(left_base, left_map, right_base, right_map)),
        (
            ExprKind::Index {
                base: left_base,
                index: left_index,
            },
            ExprKind::Index {
                base: right_base,
                index: right_index,
            },
        ) => same_expr(left_base, left_map, right_base, right_map).and(same_expr(
            left_index,
            left_map,
            right_index,
            right_map,
        )),
        (
            ExprKind::Delta {
                arguments: left_arguments,
            },
            ExprKind::Delta {
                arguments: right_arguments,
            },
        ) => same_arguments(left_arguments, left_map, right_arguments, right_map),
        (
            ExprKind::Tagged {
                success: left_success,
                payload: left_payload,
            },
            ExprKind::Tagged {
                success: right_success,
                payload: right_payload,
            },
        ) => same_flag(left_success == right_success).and(same_expr(
            left_payload,
            left_map,
            right_payload,
            right_map,
        )),
        (
            ExprKind::TagTest {
                success: left_success,
                value: left_value,
            },
            ExprKind::TagTest {
                success: right_success,
                value: right_value,
            },
        ) => same_flag(left_success == right_success).and(same_expr(
            left_value,
            left_map,
            right_value,
            right_map,
        )),
        (
            ExprKind::Payload {
                success: left_success,
                result: left_result,
            },
            ExprKind::Payload {
                success: right_success,
                result: right_result,
            },
        ) => same_flag(left_success == right_success).and(same_expr(
            left_result,
            left_map,
            right_result,
            right_map,
        )),
        (
            ExprKind::Error {
                message: left_message,
                code: left_code,
            },
            ExprKind::Error {
                message: right_message,
                code: right_code,
            },
        ) => same_expr(left_message, left_map, right_message, right_map).and(same_option(
            left_code.as_deref(),
            right_code.as_deref(),
            |left, right| same_expr(left, left_map, right, right_map),
        )),
        (
            ExprKind::ErrorPart {
                base: left_base,
                part: left_part,
            },
            ExprKind::ErrorPart {
                base: right_base,
                part: right_part,
            },
        ) => same_flag(left_part == right_part)
            .and(same_expr(left_base, left_map, right_base, right_map)),
        (
            ExprKind::OrNull {
                result: left_result,
                reader: left_reader,
            },
            ExprKind::OrNull {
                result: right_result,
                reader: right_reader,
            },
        ) => same_flag(left_reader == right_reader).and(same_expr(
            left_result,
            left_map,
            right_result,
            right_map,
        )),
        (
            ExprKind::NullRead {
                value: left_value,
                raise: left_raise,
                code: left_code,
            },
            ExprKind::NullRead {
                value: right_value,
                raise: right_raise,
                code: right_code,
            },
        ) => same_flag(left_raise == right_raise && left_code == right_code).and(same_expr(
            left_value,
            left_map,
            right_value,
            right_map,
        )),
        (
            ExprKind::Raised {
                result: left_result,
                raise: left_raise,
            },
            ExprKind::Raised {
                result: right_result,
                raise: right_raise,
            },
        ) => same_flag(left_raise == right_raise).and(same_expr(
            left_result,
            left_map,
            right_result,
            right_map,
        )),
        (ExprKind::ParentList(left), ExprKind::ParentList(right)) => {
            same_expr(left, left_map, right, right_map)
        }
        (ExprKind::Publications(left), ExprKind::Publications(right)) => {
            same_expr(left, left_map, right, right_map)
        }
        (ExprKind::Capture(left), ExprKind::Capture(right)) => {
            same_expr(left, left_map, right, right_map)
        }
        (ExprKind::PresentChild(left), ExprKind::PresentChild(right)) => {
            same_expr(left, left_map, right, right_map)
        }
        (ExprKind::Tuple(left), ExprKind::Tuple(right))
        | (ExprKind::Sequence(left), ExprKind::Sequence(right)) => {
            same_exprs(left, left_map, right, right_map)
        }
        (ExprKind::Pairs(left), ExprKind::Pairs(right)) => {
            same_pairs(left, left_map, right, right_map)
        }
        (
            ExprKind::Block {
                statements: left_statements,
                value: left_value,
            },
            ExprKind::Block {
                statements: right_statements,
                value: right_value,
            },
        ) => same_statements(left_statements, left_map, right_statements, right_map).and(
            same_option(
                left_value.as_deref(),
                right_value.as_deref(),
                |left, right| same_expr(left, left_map, right, right_map),
            ),
        ),
        (
            ExprKind::If {
                condition: left_condition,
                then: left_then,
                otherwise: left_otherwise,
                inference: left_inference,
            },
            ExprKind::If {
                condition: right_condition,
                then: right_then,
                otherwise: right_otherwise,
                inference: right_inference,
            },
        ) => same_flag(left_inference == right_inference)
            .and(same_expr(
                left_condition,
                left_map,
                right_condition,
                right_map,
            ))
            .and(same_expr(left_then, left_map, right_then, right_map))
            .and(same_option(
                left_otherwise.as_deref(),
                right_otherwise.as_deref(),
                |left, right| same_expr(left, left_map, right, right_map),
            )),
        (ExprKind::StaticCallable(left), ExprKind::StaticCallable(right)) => {
            same_callee(left, left_map, right, right_map)
        }
        (
            ExprKind::Range {
                lower: left_lower,
                upper: left_upper,
            },
            ExprKind::Range {
                lower: right_lower,
                upper: right_upper,
            },
        ) => same_expr(left_lower, left_map, right_lower, right_map).and(same_expr(
            left_upper,
            left_map,
            right_upper,
            right_map,
        )),
        (
            ExprKind::ListComprehension {
                composition: left_composition,
                binding: left_binding,
                sequence: left_sequence,
                entry: left_entry,
                ordinary_size: left_size,
            },
            ExprKind::ListComprehension {
                composition: right_composition,
                binding: right_binding,
                sequence: right_sequence,
                entry: right_entry,
                ordinary_size: right_size,
            },
        ) => same_flag(
            left_composition == right_composition
                && left_binding == right_binding
                && left_size == right_size,
        )
        .and(same_expr(
            left_sequence,
            left_map,
            right_sequence,
            right_map,
        ))
        .and(same_expr(left_entry, left_map, right_entry, right_map)),
        _ => Same::Unknown,
    };
    types.and(kinds)
}

/// UNIT-9: an argument still expressed in the child's parameters.
fn symbolic_argument<'a>(
    expr: &Expr,
    map: &[(Location, &'a Argument)],
) -> Option<&'a ConstantValue> {
    let ExprKind::GenericValue { at, .. } = &expr.kind else {
        return None;
    };
    map.iter().find_map(|(own, given)| match given {
        Argument::Constant(constant) if own == at => Some(&constant.value),
        _ => None,
    })
}

/// Compare a substituted constant with a bound expression without evaluating
/// operators. Only plain core symbols can stand for a symbolic operation.
fn same_symbolic(value: &ConstantValue, expr: &Expr, map: &[(Location, &Argument)]) -> Same {
    if let Some(other) = symbolic_argument(expr, map) {
        return same_flag(value.same(other) == Some(true));
    }
    if let ConstantValue::Unary(operator, operand) = value
        && let Some((written, inner)) = expr.kind.unary()
        && crate::values::is_plain(&expr.kind, 1)
    {
        return same_flag(*operator == written).and(same_symbolic(operand, inner, map));
    }
    if let ConstantValue::Binary(operator, left, right) = value
        && let Some((written, first, second)) = expr.kind.binary()
        && crate::values::is_plain(&expr.kind, 2)
    {
        return same_flag(*operator == written)
            .and(same_symbolic(left, first, map))
            .and(same_symbolic(right, second, map));
    }
    match (value, &expr.kind) {
        (ConstantValue::Parameter { at, .. }, ExprKind::GenericValue { at: other, .. }) => {
            same_flag(at == other)
        }
        (
            ConstantValue::Named {
                module,
                declaration,
            },
            ExprKind::Constant {
                module: other,
                declaration: index,
            },
        ) => same_flag(module == other && declaration == index),
        (ConstantValue::List(values), ExprKind::Sequence(entries))
        | (ConstantValue::Tuple(values), ExprKind::Tuple(entries)) => {
            same_flag(values.len() == entries.len()).and(all_same(
                values
                    .iter()
                    .zip(entries)
                    .map(|(value, entry)| same_symbolic(value, entry, map)),
            ))
        }
        (_, ExprKind::Literal(literal)) => {
            same_flag(value.same(&ConstantValue::from(literal.clone())) == Some(true))
        }
        _ => Same::No,
    }
}

/// [`same_expr`] for two lists.
fn same_exprs(
    left: &[Expr],
    left_map: &[(Location, &Argument)],
    right: &[Expr],
    right_map: &[(Location, &Argument)],
) -> Same {
    if left.len() != right.len() {
        return Same::No;
    }
    all_same(
        left.iter()
            .zip(right)
            .map(|(left, right)| same_expr(left, left_map, right, right_map)),
    )
}

/// [`same_expr`] for two keyed sequences.
fn same_pairs(
    left: &[(Expr, Expr)],
    left_map: &[(Location, &Argument)],
    right: &[(Expr, Expr)],
    right_map: &[(Location, &Argument)],
) -> Same {
    if left.len() != right.len() {
        return Same::No;
    }
    all_same(
        left.iter()
            .zip(right)
            .map(|((left_key, left_value), (right_key, right_value))| {
                same_expr(left_key, left_map, right_key, right_map).and(same_expr(
                    left_value,
                    left_map,
                    right_value,
                    right_map,
                ))
            }),
    )
}

/// [`same_expr`] for two optional expressions, and two optional
/// anything with the comparison.
fn same_option<T>(left: Option<&T>, right: Option<&T>, same: impl Fn(&T, &T) -> Same) -> Same {
    match (left, right) {
        (Some(left), Some(right)) => same(left, right),
        (None, None) => Same::Yes,
        _ => Same::No,
    }
}

/// [`same_expr`] for two statement lists.
fn same_statements(
    left: &[Stmt],
    left_map: &[(Location, &Argument)],
    right: &[Stmt],
    right_map: &[(Location, &Argument)],
) -> Same {
    if left.len() != right.len() {
        return Same::No;
    }
    all_same(
        left.iter()
            .zip(right)
            .map(|(left, right)| same_statement(left, left_map, right, right_map)),
    )
}

/// [`same_expr`] for two statements of a default's block: control flow
/// is compared recursively.
fn same_statement(
    left: &Stmt,
    left_map: &[(Location, &Argument)],
    right: &Stmt,
    right_map: &[(Location, &Argument)],
) -> Same {
    if std::mem::discriminant(left) != std::mem::discriminant(right) {
        return Same::No;
    }
    match (left, right) {
        (
            Stmt::Declare {
                local: left_local,
                value: left_value,
            },
            Stmt::Declare {
                local: right_local,
                value: right_value,
            },
        ) => same_flag(left_local == right_local).and(same_option(
            left_value.as_ref(),
            right_value.as_ref(),
            |left, right| same_expr(left, left_map, right, right_map),
        )),
        (
            Stmt::Assign {
                local: left_local,
                operator: left_operator,
                value: left_value,
                ..
            },
            Stmt::Assign {
                local: right_local,
                operator: right_operator,
                value: right_value,
                ..
            },
        ) => same_flag(left_local == right_local && left_operator == right_operator)
            .and(same_expr(left_value, left_map, right_value, right_map)),
        (
            Stmt::AssignPlace {
                place: left_place,
                operator: left_operator,
                value: left_value,
                ..
            },
            Stmt::AssignPlace {
                place: right_place,
                operator: right_operator,
                value: right_value,
                ..
            },
        ) => same_flag(left_operator == right_operator)
            .and(same_expr(left_place, left_map, right_place, right_map))
            .and(same_expr(left_value, left_map, right_value, right_map)),
        (Stmt::Expr(left), Stmt::Expr(right)) => same_expr(left, left_map, right, right_map),
        (
            Stmt::Return {
                value: left_value, ..
            },
            Stmt::Return {
                value: right_value, ..
            },
        ) => same_option(left_value.as_ref(), right_value.as_ref(), |left, right| {
            same_expr(left, left_map, right, right_map)
        }),
        (
            Stmt::While {
                condition: left_condition,
                body: left_body,
                ..
            },
            Stmt::While {
                condition: right_condition,
                body: right_body,
                ..
            },
        ) => same_option(
            left_condition.as_ref(),
            right_condition.as_ref(),
            |left, right| same_expr(left, left_map, right, right_map),
        )
        .and(same_statements(left_body, left_map, right_body, right_map)),
        (
            Stmt::For {
                names: left_names,
                sequence: left_sequence,
                body: left_body,
                ..
            },
            Stmt::For {
                names: right_names,
                sequence: right_sequence,
                body: right_body,
                ..
            },
        ) => same_flag(left_names == right_names)
            .and(same_expr(
                left_sequence,
                left_map,
                right_sequence,
                right_map,
            ))
            .and(same_statements(left_body, left_map, right_body, right_map)),
        (
            Stmt::Switch {
                selector: left_selector,
                cases: left_cases,
                default: left_default,
                ..
            },
            Stmt::Switch {
                selector: right_selector,
                cases: right_cases,
                default: right_default,
                ..
            },
        ) => same_expr(left_selector, left_map, right_selector, right_map)
            .and(same_cases(left_cases, left_map, right_cases, right_map))
            .and(same_option(
                left_default.as_ref(),
                right_default.as_ref(),
                |left, right| same_statements(left, left_map, right, right_map),
            )),
        _ => Same::Unknown,
    }
}

/// [`same_expr`] for the cases of two switches.
fn same_cases(
    left: &[hir::Case],
    left_map: &[(Location, &Argument)],
    right: &[hir::Case],
    right_map: &[(Location, &Argument)],
) -> Same {
    if left.len() != right.len() {
        return Same::No;
    }
    all_same(left.iter().zip(right).map(|(left, right)| {
        same_flag(left.value == right.value)
            .and(same_expr(&left.label, left_map, &right.label, right_map))
            .and(same_statements(
                &left.body,
                left_map,
                &right.body,
                right_map,
            ))
    }))
}

/// [`same_expr`] for two calls' arguments.
fn same_arguments(
    left: &[hir::Argument],
    left_map: &[(Location, &Argument)],
    right: &[hir::Argument],
    right_map: &[(Location, &Argument)],
) -> Same {
    if left.len() != right.len() {
        return Same::No;
    }
    all_same(left.iter().zip(right).map(|(left, right)| {
        same_flag(left.parameter == right.parameter && left.pack == right.pack).and(same_expr(
            &left.value,
            left_map,
            &right.value,
            right_map,
        ))
    }))
}

/// [`same_expr`] for the callables two calls name: the declaration, its
/// generic arguments and its type packs are its identity.
fn same_callee(
    left: &hir::Callee,
    left_map: &[(Location, &Argument)],
    right: &hir::Callee,
    right_map: &[(Location, &Argument)],
) -> Same {
    if std::mem::discriminant(left) != std::mem::discriminant(right) {
        return Same::No;
    }
    match (left, right) {
        (
            hir::Callee::Function {
                module: left_module,
                declaration: left_declaration,
                generics: left_generics,
                type_packs: left_packs,
                ..
            },
            hir::Callee::Function {
                module: right_module,
                declaration: right_declaration,
                generics: right_generics,
                type_packs: right_packs,
                ..
            },
        ) => same_flag(
            left_module == right_module
                && left_declaration == right_declaration
                && left_generics == right_generics,
        )
        .and(same_type_packs(left_packs, right_packs)),
        (
            hir::Callee::Candidate {
                operator: left_operator,
                operator_generics: left_operator_generics,
                operator_type_packs: left_operator_packs,
                module: left_module,
                declaration: left_declaration,
                generics: left_generics,
                type_packs: left_packs,
                ..
            },
            hir::Callee::Candidate {
                operator: right_operator,
                operator_generics: right_operator_generics,
                operator_type_packs: right_operator_packs,
                module: right_module,
                declaration: right_declaration,
                generics: right_generics,
                type_packs: right_packs,
                ..
            },
        ) => same_flag(
            left_operator == right_operator
                && left_operator_generics == right_operator_generics
                && left_module == right_module
                && left_declaration == right_declaration
                && left_generics == right_generics,
        )
        .and(same_type_packs(left_operator_packs, right_operator_packs))
        .and(same_type_packs(left_packs, right_packs)),
        (
            hir::Callee::Required {
                operator: left_operator,
                operator_generics: left_operator_generics,
                operator_type_packs: left_operator_packs,
                requirement: left_requirement,
                ..
            },
            hir::Callee::Required {
                operator: right_operator,
                operator_generics: right_operator_generics,
                operator_type_packs: right_operator_packs,
                requirement: right_requirement,
                ..
            },
        ) => same_flag(
            left_operator == right_operator
                && left_operator_generics == right_operator_generics
                && left_requirement == right_requirement,
        )
        .and(same_type_packs(left_operator_packs, right_operator_packs)),
        (
            hir::Callee::Parameter {
                parameter: left_parameter,
                temporal: left_temporal,
            },
            hir::Callee::Parameter {
                parameter: right_parameter,
                temporal: right_temporal,
            },
        ) => same_flag(left_parameter == right_parameter && left_temporal == right_temporal),
        (hir::Callee::Anonymous(left), hir::Callee::Anonymous(right)) => {
            same_anonymous(left, left_map, right, right_map)
        }
        (hir::Callee::DeferredPackCall, hir::Callee::DeferredPackCall)
        | (hir::Callee::DeferredValue, hir::Callee::DeferredValue)
        | (hir::Callee::Unread, hir::Callee::Unread) => Same::Yes,
        _ => Same::Unknown,
    }
}

/// [`same_expr`] for the type packs a call binds (GEN-8, GEN-10).
fn same_type_packs(left: &[hir::TypePackArgument], right: &[hir::TypePackArgument]) -> Same {
    if left.len() != right.len() {
        return Same::No;
    }
    all_same(left.iter().zip(right).map(|(left, right)| {
        same_flag(
            left.parameter == right.parameter
                && left.infer_from_arguments == right.infer_from_arguments
                && left.types == right.types
                && left.keys == right.keys,
        )
    }))
}

/// [`same_expr`] for two anonymous functions given as static arguments:
/// their template, body and captures (FN-14, FN-17).
fn same_anonymous(
    left: &hir::AnonymousFunction,
    left_map: &[(Location, &Argument)],
    right: &hir::AnonymousFunction,
    right_map: &[(Location, &Argument)],
) -> Same {
    // UNIT-9: the specialized body and captures include the bindings
    // they use. The enclosing instance key also includes unused ones.
    same_flag(left.template == right.template)
        .and(same_body(&left.body, left_map, &right.body, right_map))
        .and(same_flag(
            left.captures == right.captures && left.pack_captures == right.pack_captures,
        ))
}

/// [`same_expr`] for two function bodies.
fn same_body(
    left: &hir::Body,
    left_map: &[(Location, &Argument)],
    right: &hir::Body,
    right_map: &[(Location, &Argument)],
) -> Same {
    same_locals(&left.locals, &right.locals).and(same_statements(
        &left.statements,
        left_map,
        &right.statements,
        right_map,
    ))
}

/// EXPR-5, UNIT-13: contextualize a numeric literal in an f64 place.
/// LEX-7, UNIT-9: keep each unary minus in the expression before folding.
fn numeric_value(mut expr: &Expr) -> Option<(usize, f64)> {
    let mut negations = 0;
    loop {
        match &expr.kind {
            ExprKind::Literal(hir::Value::Int(value)) => return Some((negations, *value as f64)),
            ExprKind::Literal(hir::Value::Float(value)) => return Some((negations, *value)),
            ExprKind::Widen(inner) => expr = inner,
            _ => {
                expr = crate::values::negated(expr)?;
                negations += 1;
            }
        }
    }
}

/// [`same_expr`] for two literals, by UNIT-13's sameness: a float by
/// [`crate::constant::same_float`], a temporal by its instant, a tenor by
/// its extent, and a string, duration or type by its value.
fn same_value(left: &hir::Value, right: &hir::Value) -> Same {
    let left = crate::ConstantValue::from(left.clone());
    let right = crate::ConstantValue::from(right.clone());
    same_flag(left.same(&right) == Some(true))
}

/// A comparison that is known, as [`Same`].
fn same_flag(holds: bool) -> Same {
    if holds { Same::Yes } else { Same::No }
}
