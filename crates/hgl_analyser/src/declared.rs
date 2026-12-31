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
//! * a struct that refers back to itself does so through a field that can
//!   end the recursion, and by way of another module's struct only inside
//!   an `atomic<...>` (TYPE-6);
//! * an enum's members are numbered, each number an `i64` no other
//!   member has (TYPE-7).
//!
//! A type that is not known, or a parent already reported, is left out
//! of what follows from it (ERR-9).

use crate::constant::ConstantSubstitution;
use crate::substitution::Specialization;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::body::terms::{Aggregate, CoreName, Head, Primitive};
use crate::body::{OwnerId, Slot, Term, Use, WrittenForm, walk};
use hgl_diagnostics::{Category, Diagnostics, Location};
use hgl_source::FileId;
use petgraph::algo::kosaraju_scc;
use petgraph::graph::{DiGraph, NodeIndex};

use crate::constant::{Constants, Fault, Scope};
use crate::program::{Declaration, DeclarationKind, Program};
use crate::read::written_type;
use crate::substitution::{
    TypePart, fixed_pack_position, for_each_part, place_pack_keys, project_pack_member, substitute,
    tests_a_pack_key,
};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, EnumMember, EnumType, FieldAgreement, FieldRef,
    FieldVersion, GenericKind, GenericParameter, Member, NamedKind, PackPositions, Scalar,
    StructType, StructWidths, Type,
};
use crate::{codes, error};

#[cfg(test)]
pub(crate) use crate::substitution::MENTION_SCANS;
pub(crate) use crate::substitution::{
    WEIGHT, argument_weight, bind_result, expand_pattern, placed, size_failures, spreads,
    substitute_storage, substitute_storage_members, substitute_with_members, substitute_with_packs,
    substitute_within, weight,
};
use crate::type_facts::mentions_any;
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
    // TYPE-7, NUM-12: a module constant used as a division policy needs
    // Core's enum members while numbering, including for implicit successors.
    let core = program.core();
    // Keep other modules independent of their order in the program.
    let mut pending = Vec::new();
    let others = (0..program.modules.len()).filter(|&index| Some(index) != core);
    for index in core.into_iter().chain(others) {
        let module = &program.modules[index];
        let numbered: Vec<Detail> = module
            .declarations
            .iter()
            .map(|declaration| {
                if declaration.kind != DeclarationKind::Enum {
                    return Detail::Plain;
                }
                constants.see(crate::TestCandidateScope::of(
                    program,
                    module,
                    declaration.test_only,
                ));
                let scope = Scope {
                    program,
                    file: module.files[declaration.file].file,
                    parameter: &|_| None,
                    arguments: &[],
                    type_packs: &[],
                    present: &[],
                    constants: &constants,
                };
                Detail::Enum(enum_members(
                    declaration.typing_owner(),
                    &scope,
                    diagnostics,
                ))
            })
            .collect();
        if Some(index) == core {
            program.modules[index].details = numbered;
        } else {
            pending.push((index, numbered));
        }
    }
    for (index, numbered) in pending {
        program.modules[index].details = numbered;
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
    let rejected_recursive_fields = structs.recursion(ids);
    program.rejected_recursive_fields = rejected_recursive_fields;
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
    let members: Vec<_> = ids
        .iter()
        .map(|&id| {
            let members = structs.members(id);
            let versions = structs.versions(id, &members);
            (id, members, versions, structs.field_agreements(id))
        })
        .collect();
    for ((module, declaration), members, versions, agreements) in members {
        if let Detail::Struct(read) = &mut program.modules[module].details[declaration] {
            read.members = members;
            read.versions = versions;
            read.field_agreements = agreements;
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
            Some(number) => written_enum_number(owner, number, &name.text, scope, diagnostics),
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

/// TYPE-7, LEX-7: read the written constant as an i64, including the
/// signed minimum. ERR-9: a rejected number leaves its successors unknown.
fn written_enum_number(
    owner: OwnerId,
    number: Use,
    name: &str,
    scope: &Scope,
    diagnostics: &mut Diagnostics,
) -> Option<i64> {
    let body = scope.program.body_tree.owner(owner);
    let integer = Type::Scalar(Scalar::I64);
    let at = Location::new(scope.file, body.origin(number.at).span);
    match crate::constant::typed((owner, number), Some(&integer), scope) {
        // ERR-9: evaluation can fail even when the type is right.
        Ok(read) if read.evaluation_failed() => {
            diagnostics.emit(error(
                Category::Type,
                codes::CONSTANT_FAILURE,
                at,
                format!("evaluating the number of `{name}` fails"),
                "TYPE-7",
            ));
            None
        }
        Ok(read) if read.invalid_operands => {
            not_an_integer(at, "an operation with invalid operands", diagnostics);
            None
        }
        Ok(read) => match (&read.value, read.ty()) {
            // One of another type than `i64`, a `const A:
            // i64? = 0` among them (TYPE-14: "It does not
            // make null an admitted value of unqualified T").
            (value, Some(ty)) if *ty != integer && *ty != Type::Unknown => {
                let what = crate::constant::kind_of(value, ty);
                not_an_integer(at, &what, diagnostics);
                None
            }
            (ConstantValue::Int(value), _) => Some(*value),
            (ConstantValue::Null, _) => {
                not_an_integer(at, "`null`", diagnostics);
                None
            }
            // Only an operator can await operator selection.
            // A set literal also has no type in an integer place.
            (_, None) => {
                let operator = matches!(
                    body.term(number.term),
                    Term::Apply {
                        head: Head::Identity(CoreName::Unary(_) | CoreName::Binary(_)),
                        ..
                    }
                );
                if !operator || !read.defers_to_expected_operator(Some(&integer)) {
                    not_an_integer(at, "an invalid expression", diagnostics);
                }
                None
            }
            // LEX-12: a constant computed from a zoned datetime with no
            // offset is known only when the program runs.
            _ => {
                if !crate::constant::worked_out(&read.value) {
                    left_out_number((owner, number), at, scope, diagnostics);
                }
                None
            }
        },
        // ERR-9: a failed module constant is reported at its
        // declaration. Calls can still await evaluation.
        Err(Fault::Reported | Fault::Failed) => None,
        Err(Fault::NotConstant) => {
            left_out_number((owner, number), at, scope, diagnostics);
            None
        }
        Err(fault @ Fault::IntegerZeroPolicy(_)) => {
            if let Some(report) = fault.report(at, "an enum number", &integer) {
                diagnostics.emit(report);
            }
            None
        }
        Err(Fault::NoEnum) => {
            not_an_integer(at, "a bare enum member", diagnostics);
            None
        }
        Err(_) => {
            not_an_integer(at, "an invalid constant expression", diagnostics);
            None
        }
    }
}

/// Report the number written at `used` where it has no value because it
/// reads a zoned datetime with no offset (LEX-12, TYPE-7).
fn left_out_number(
    used: (OwnerId, Use),
    at: Location,
    scope: &Scope,
    diagnostics: &mut Diagnostics,
) {
    if scope.constants.reads_left_out(scope.program, used) {
        let what = format!("no compile-time constant: {}", crate::constant::LEFT_OUT);
        not_an_integer(at, &what, diagnostics);
    }
}

/// TYPE-7: reject a non-integer during numbering or after call selection.
pub(crate) fn not_an_integer(at: Location, what: &str, diagnostics: &mut Diagnostics) {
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

impl FieldEdge {
    /// TYPE-6: true when the field holds `held` by a struct of another
    /// module that it names inside an `atomic<...>`. "A cycle through such
    /// a field counts for the fields of its own module alone".
    fn crosses(&self, held: &Held) -> bool {
        held.in_atomic && held.declared_in.0 != self.owner.0
    }
}

/// TYPE-6: the group of structs that hold one another that each struct is
/// in, as the fields of one module are judged.
struct Groups {
    /// For a module with no field that [`FieldEdge::crosses`]: all such
    /// fields are left out.
    common: HashMap<Id, usize>,
    /// For each module that has one, with its own such fields and no
    /// other module's.
    apart: HashMap<usize, HashMap<Id, usize>>,
}

impl Groups {
    fn new(ids: &[Id], edges: &[FieldEdge]) -> Self {
        let crossing: HashSet<usize> = edges
            .iter()
            .filter(|edge| edge.named.iter().any(|held| edge.crosses(held)))
            .map(|edge| edge.owner.0)
            .collect();
        Self {
            common: Self::judged_from(None, ids, edges),
            apart: crossing
                .into_iter()
                .map(|module| (module, Self::judged_from(Some(module), ids, edges)))
                .collect(),
        }
    }

    /// The strongly connected groups of the graph with a node for each
    /// struct and an edge from each to every struct it holds, without the
    /// edges that cross from a module other than `module`.
    fn judged_from(module: Option<usize>, ids: &[Id], edges: &[FieldEdge]) -> HashMap<Id, usize> {
        let mut graph: DiGraph<Id, ()> = DiGraph::new();
        let nodes: HashMap<Id, NodeIndex> =
            ids.iter().map(|&id| (id, graph.add_node(id))).collect();
        for edge in edges {
            for held in &edge.named {
                if module == Some(edge.owner.0) || !edge.crosses(held) {
                    graph.add_edge(nodes[&edge.owner], nodes[&held.id], ());
                }
            }
        }
        let mut group_of = HashMap::new();
        for (group, members) in kosaraju_scc(&graph).into_iter().enumerate() {
            for node in members {
                group_of.insert(graph[node], group);
            }
        }
        group_of
    }

    /// The group of each struct, as the fields of `module` are judged.
    fn of(&self, module: usize) -> &HashMap<Id, usize> {
        self.apart.get(&module).unwrap_or(&self.common)
    }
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
    /// True when it is reached, outside an `atomic<...>`, through a
    /// dictionary's keys or the elements of a collection, other than an
    /// unsized list or a dictionary whose elements are each an
    /// `atomic<...>` (TYPE-6).
    in_collection: bool,
    /// True when the type names it, or the abstract struct it inherits
    /// from, inside an `atomic<...>`.
    in_atomic: bool,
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

/// A struct's generic arguments bound to its parameters, once, for the
/// projection of one member's type or all of them
/// ([`Program::specialized_member`]).
pub(crate) struct MemberBinding<'a> {
    /// Ordinary type and value parameters.
    map: Vec<(Location, &'a Argument)>,
    /// GEN-10d: each pack has its own sequence, possibly empty.
    packs: Vec<PackBinding>,
    /// The struct applied.
    read: &'a StructType,
    /// What it is applied to.
    arguments: &'a [Argument],
    /// True where no widths say which argument each parameter takes.
    flat: bool,
}

/// True where a type pack passed on among `arguments`, `...Us` or
/// `...list<Us>`, can give an argument to a parameter of `read` that is no
/// pack: how many it stands for, and so which argument that parameter
/// takes, is not known. One that falls wholly inside the pack of `read` is
/// part of what that pack takes (GEN-10, GEN-30). `is_pack` says whether
/// the parameter declared at a place is a type pack.
pub(crate) fn splits_pack(
    read: &StructType,
    arguments: &[Argument],
    is_pack: &dyn Fn(Location) -> bool,
) -> bool {
    outside_pack(read, arguments).any(|argument| match argument {
        Argument::Type(Type::Expansion { .. }) => true,
        Argument::Type(Type::Parameter { at, .. }) => is_pack(*at),
        _ => false,
    })
}

/// Those of `arguments` that a parameter of `read` other than its pack takes,
/// where each of them stands for one.
fn outside_pack<'a>(
    read: &StructType,
    arguments: &'a [Argument],
) -> impl Iterator<Item = &'a Argument> + use<'a> {
    let count = read.generics.len();
    let pack =
        (read.generics.iter()).position(|generic| matches!(generic.kind, GenericKind::Pack { .. }));
    arguments
        .iter()
        .enumerate()
        .filter(move |(position, _)| {
            pack.is_none_or(|pack| {
                let after = count - pack - 1;
                *position < pack || *position + after >= arguments.len()
            })
        })
        .map(|(_, argument)| argument)
}

/// True where `ty`, or a part of it, is not known.
pub(crate) fn holds_unknown(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::Unknown), &|_| false)
}

/// Where each type pack among `generics` is declared.
pub(crate) fn packs_of(generics: &[GenericParameter]) -> Vec<Location> {
    generics
        .iter()
        .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
        .map(|generic| generic.at)
        .collect()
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

impl PackBinding {
    fn new(at: Location, types: Vec<Type>) -> Self {
        Self {
            at,
            settled: !types.contains(&Type::Unknown),
            heaviest: types.iter().map(weight).max().unwrap_or(1),
            sequence: types.iter().map(weight).sum(),
            types,
        }
    }
}

impl<'a> MemberBinding<'a> {
    /// The ordinary type and value parameters, each with its argument.
    pub(crate) fn singles(&self) -> &[(Location, &'a Argument)] {
        &self.map
    }

    /// Where each type pack is declared.
    pub(crate) fn pack_places(&self) -> Vec<Location> {
        self.packs.iter().map(|pack| pack.at).collect()
    }

    /// GEN-10: the types a pack takes between its neighbours.
    fn pack_types(arguments: &[Argument]) -> Option<Vec<Type>> {
        arguments
            .iter()
            .map(|argument| match argument {
                Argument::Type(ty) => Some(ty.clone()),
                Argument::Constant(_) | Argument::NoResult => None,
            })
            .collect()
    }

    /// GEN-10d, TYPE-4: inferred widths partition the arguments in
    /// declaration order. Written applications retain their usual split.
    pub(crate) fn of(
        read: &'a StructType,
        arguments: &'a [Argument],
        widths: Option<&[usize]>,
    ) -> Option<Self> {
        if let Some(widths) = widths
            && (widths.len() != read.generics.len()
                || widths.iter().sum::<usize>() != arguments.len())
        {
            return None;
        }
        let map = read.single_arguments_in(arguments, widths);
        let mut packs = Vec::new();
        for (slot, generic) in read.generics.iter().enumerate() {
            if !matches!(generic.kind, GenericKind::Pack { .. }) {
                continue;
            }
            if widths.is_none() && arguments.len() + 1 < read.generics.len() {
                return None;
            }
            let types = Self::pack_types(read.taken_in(slot, arguments, widths))?;
            packs.push(PackBinding::new(generic.at, types));
        }
        Some(Self {
            map,
            packs,
            read,
            arguments,
            flat: widths.is_none(),
        })
    }

    /// True where a [`Self::split`] application tells what `ty` asks of the
    /// struct's parameters: how many types its one pack takes, and the
    /// parameters that no spread fills or may fill ([`Settled`]).
    fn tells(&self, program: &Program, ty: &Type) -> bool {
        let [pack] = &self.packs[..] else {
            return false;
        };
        let settled = Settled::of(program, self.read, self.arguments);
        let open: Vec<Location> = (self.read.generics.iter().zip(&settled.fixed))
            .filter(|(generic, given)| generic.at != pack.at && given.is_none())
            .map(|(generic, _)| generic.at)
            .collect();
        !names_one_of(ty, &[pack.at]) && !mentions(ty, &open)
    }

    /// True where a pack passed on can give an argument to a parameter that is
    /// no pack ([`splits_pack`]), so what each takes is not known.
    pub(crate) fn split(&self, program: &Program) -> bool {
        self.flat && splits_pack(self.read, self.arguments, &|at| program.is_type_pack(at))
    }

    /// True where a [`Self::split`] application does not tell what `ty`, a type
    /// written in the struct, is with its arguments. A size that asks for a
    /// key of the pack is told where [`Self::tells`] says so.
    pub(crate) fn leaves_open(&self, program: &Program, ty: &Type) -> bool {
        self.split(program) && !(tests_a_pack_key(ty) && self.tells(program, ty))
    }

    /// True where each parameter takes the argument that stands at its place: a
    /// spread among those of the parameters that are no pack holds one type.
    fn in_step(&self, program: &Program) -> bool {
        !self.flat
            || outside_pack(self.read, self.arguments)
                .filter_map(|argument| spread_pack(program, argument))
                .all(|pack| type_pack_bounds(program, pack) == Some((1, Some(1))))
    }

    /// GEN-10d: what a [`Self::split`] application tells of its parameters, the
    /// pack among them, past the spreads of an exact width ([`Settled`]), and
    /// where the parameters are declared that it leaves open.
    fn settled(&self, program: &Program) -> (Self, Vec<Location>) {
        let Settled { fixed, packed } = Settled::of(program, self.read, self.arguments);
        let (mut map, mut packs, mut open) = (Vec::new(), Vec::new(), Vec::new());
        for (generic, given) in self.read.generics.iter().zip(fixed) {
            let types = packed
                .filter(|_| matches!(generic.kind, GenericKind::Pack { .. }))
                .and_then(Self::pack_types);
            match (given, types) {
                (Some(given), _) => map.push((generic.at, given)),
                (None, Some(types)) => packs.push(PackBinding::new(generic.at, types)),
                (None, None) => open.push(generic.at),
            }
        }
        let told = Self {
            map,
            packs,
            read: self.read,
            arguments: self.arguments,
            // Each argument has its parameter here.
            flat: false,
        };
        (told, open)
    }

    /// GEN-10d: [`Self::singles`] of a [`Self::split`] application, each with
    /// the argument it takes past the spreads of an exact width ([`Settled`]).
    /// One that a spread fills keeps the spread, and one that is not told is
    /// left out.
    pub(crate) fn told_singles(&self, program: &Program) -> Vec<(Location, &'a Argument)> {
        let settled = Settled::of(program, self.read, self.arguments);
        let given = |at: Location| {
            let slot = (self.read.generics.iter()).position(|generic| generic.at == at)?;
            settled.fixed[slot]
        };
        (self.map.iter())
            .filter_map(|&(at, counted)| {
                let spread = Some(counted).filter(|given| spread_pack(program, given).is_some());
                Some((at, given(at).or(spread)?))
            })
            .collect()
    }
}

/// How many applications of parents [`Program::deferred_fields`] follows for
/// one field. Structs that each inherit from two before them, with other
/// arguments, double the applications at each step.
pub(crate) const PATHS: usize = 512;

/// The types a parent has for a field that the struct below it leaves unknown
/// ([`Program::deferred_fields`]).
pub(crate) struct DeferredField<'a> {
    /// The parent with the arguments of the child's application.
    applied: Type,
    /// The parent as the child's declaration applies it.
    declared: Type,
    parent: &'a StructType,
    /// The types, in the parent's own parameters.
    pub(crate) types: Vec<&'a Type>,
}

impl DeferredField<'_> {
    /// The parent's parameters with the arguments of the child's application.
    pub(crate) fn applied(&self) -> Option<MemberBinding<'_>> {
        binding_in(self.parent, &self.applied)
    }

    /// The parent's parameters as the child's declaration gives them.
    pub(crate) fn declared(&self) -> Option<MemberBinding<'_>> {
        binding_in(self.parent, &self.declared)
    }
}

/// [`MemberBinding::of`] the struct `read` as `application` applies it.
fn binding_in<'a>(read: &'a StructType, application: &'a Type) -> Option<MemberBinding<'a>> {
    let Type::Named {
        arguments, widths, ..
    } = application
    else {
        return None;
    };
    MemberBinding::of(read, arguments, widths.as_deref())
}

/// The struct that `application` applies.
fn struct_of<'a>(program: &'a Program, application: &Type) -> Option<(Id, &'a StructType)> {
    let Type::Named {
        module,
        declaration,
        ..
    } = application
    else {
        return None;
    };
    match program.modules[*module].details.get(*declaration)? {
        Detail::Struct(read) => Some(((*module, *declaration), read)),
        _ => None,
    }
}

/// Each type that the paths of inheritance give the field `name` of the
/// struct `read`, the one it has first.
pub(crate) fn field_types<'a>(
    read: &'a StructType,
    name: &'a str,
) -> impl Iterator<Item = &'a Type> {
    let members = read.members.iter().filter(move |each| each.name == name);
    let versions = read.versions.iter().filter(move |each| each.name == name);
    (members.map(|each| &each.ty)).chain(versions.map(|each| &each.ty))
}

/// A parent that leaves a field unknown in the struct below it, or has it
/// unknown itself ([`deferring`]).
struct Deferring<'a> {
    id: Id,
    /// The parent as the struct below writes it.
    application: &'a Type,
    parent: &'a StructType,
    /// The types it has for the field that the struct below does not tell and
    /// that hold a size to judge.
    types: Vec<&'a Type>,
}

/// The parents above the struct `read` that leave its field `name` unknown, by
/// the struct below them, `None` for `read` itself. Only those that hold a
/// size to judge, or have a parent above them that does, are given. Each
/// struct is looked at once, as it is declared.
fn deferring<'a>(
    program: &'a Program,
    read: &'a StructType,
    name: &'a str,
) -> HashMap<Option<Id>, Vec<Deferring<'a>>> {
    let mut found: HashMap<Option<Id>, Vec<Deferring<'a>>> = HashMap::new();
    // The structs below each parent that has the field unknown.
    let mut below: HashMap<Id, Vec<Option<Id>>> = HashMap::new();
    // The structs with a parent that holds a size to judge.
    let mut ready: Vec<Option<Id>> = Vec::new();
    let mut to_do = vec![(None, read)];
    while let Some((child, read)) = to_do.pop() {
        let mut above = Vec::new();
        for application in &read.parents {
            let Some((id, parent)) = struct_of(program, application) else {
                continue;
            };
            // As [`Structs::in_place`] tells it.
            let binding = binding_in(parent, application);
            let open = |ty: &Type| {
                (binding.as_ref()).is_none_or(|binding| binding.leaves_open(program, ty))
            };
            let types: Vec<&Type> = field_types(parent, name)
                .filter(|ty| !holds_unknown(ty) && open(ty) && reaches_size(program, ty))
                .collect();
            if !types.is_empty() {
                ready.push(child);
            }
            if field_types(parent, name).any(holds_unknown) {
                let children = below.entry(id).or_default();
                if children.is_empty() {
                    to_do.push((Some(id), parent));
                }
                children.push(child);
            }
            above.push(Deferring {
                id,
                application,
                parent,
                types,
            });
        }
        found.insert(child, above);
    }
    let mut leads: HashSet<Option<Id>> = HashSet::new();
    while let Some(child) = ready.pop() {
        if leads.insert(child)
            && let Some(children) = child.and_then(|id| below.get(&id))
        {
            ready.extend(children);
        }
    }
    for above in found.values_mut() {
        above.retain(|each| !each.types.is_empty() || leads.contains(&Some(each.id)));
    }
    found
}

/// True where `ty` has a list or a window whose size a generic parameter gives,
/// itself or in the fields of a struct that it applies to one. Each struct
/// is looked at once, whatever it is applied to.
fn reaches_size<'a>(program: &'a Program, ty: &'a Type) -> bool {
    let given = |size: &Constant| size.value.names_where(&|_| true);
    let mut passed: HashSet<Id> = HashSet::new();
    let mut to_do = vec![ty];
    while let Some(ty) = to_do.pop() {
        let applied = RefCell::new(Vec::new());
        let sized = ty.any_part(
            &|part| match part {
                Type::List {
                    size: Some(size), ..
                } => given(size),
                Type::RollingWindow {
                    maximum, minimum, ..
                } => given(maximum) || minimum.as_ref().is_some_and(given),
                Type::Named { .. } if mentions_any(part) => {
                    applied.borrow_mut().extend(struct_of(program, part));
                    false
                }
                _ => false,
            },
            &|_| false,
        );
        if sized {
            return true;
        }
        for (id, read) in applied.into_inner() {
            if passed.insert(id) {
                to_do.extend(read.members.iter().map(|member| &member.ty));
                to_do.extend(read.versions.iter().map(|version| &version.ty));
                to_do.extend(&read.parents);
            }
        }
    }
    false
}

/// The first parent of the struct `read` that has its `member` itself, and not
/// another field of that name, as `read` applies it, with the member there.
fn first_with<'a>(
    program: &'a Program,
    read: &'a StructType,
    member: &Member,
) -> Option<(&'a Type, Id, &'a StructType, &'a Member)> {
    read.parents.iter().find_map(|application| {
        let (id, parent) = struct_of(program, application)?;
        let same = |each: &&Member| each.at == member.at && each.name == member.name;
        Some((application, id, parent, parent.members.iter().find(same)?))
    })
}

/// The type pack that `ty`, one of a struct's arguments, spreads, held as the
/// pack's own parameter or as an expansion (GEN-10d, GEN-30).
pub(crate) fn spread_source(program: &Program, ty: &Type) -> Option<Location> {
    match ty {
        Type::Expansion { pack, .. } => Some(*pack),
        Type::Parameter { at, .. } => type_pack_bounds(program, *at).map(|_| *at),
        _ => None,
    }
}

/// [`spread_source`] of a generic argument.
pub(crate) fn spread_pack(program: &Program, argument: &Argument) -> Option<Location> {
    match argument {
        Argument::Type(ty) => spread_source(program, ty),
        Argument::Constant(_) | Argument::NoResult => None,
    }
}

/// What an application gives each parameter of a struct with a type pack, as
/// far as it is told before the lengths of the packs spread in it are. The
/// parameters before the struct's pack are counted from the front and those
/// after it from the back, past a spread of an exact width: `T` is the `B` of
/// `<A, B, ...Ps>` for `S<...Us, T>` where `Us` holds one type (GEN-10d).
pub(crate) struct Settled<'g> {
    /// The argument each parameter takes. `None` for a pack, and for one that a
    /// spread fills or may fill.
    pub(crate) fixed: Vec<Option<&'g Argument>>,
    /// The arguments the struct's pack takes: those between what the parameters
    /// on its two sides take. `None` where a spread may fill the pack and
    /// another parameter, and for two packs, which divide the arguments
    /// between them no one way.
    pub(crate) packed: Option<&'g [Argument]>,
}

impl<'g> Settled<'g> {
    pub(crate) fn of(program: &Program, read: &StructType, arguments: &'g [Argument]) -> Self {
        let packed = |generic: &GenericParameter| matches!(generic.kind, GenericKind::Pack { .. });
        let count = read.generics.len();
        let first = read.generics.iter().position(packed).unwrap_or(count);
        let last = read.generics.iter().rposition(packed).unwrap_or(count);
        let front: Vec<usize> = (0..first).collect();
        let back: Vec<usize> = (last + 1..count).rev().collect();
        let mut fixed = vec![None; count];
        let before = fill(program, &front, arguments.iter(), &mut fixed);
        let after = fill(program, &back, arguments.iter().rev(), &mut fixed);
        let packed = match (before, after) {
            (Some(before), Some(after)) if first == last => {
                arguments.get(before..arguments.len().saturating_sub(after))
            }
            _ => None,
        };
        Self { fixed, packed }
    }
}

/// Gives the parameters `slots` of `fixed`, in their order, the `arguments` in
/// theirs, as far as the widths of the packs spread among those are exact.
/// How many arguments they take, a spread as one, where the last of them ends
/// with the last of `slots`. `None` where it does not, or that is not told.
fn fill<'g>(
    program: &Program,
    slots: &[usize],
    arguments: impl Iterator<Item = &'g Argument>,
    fixed: &mut [Option<&'g Argument>],
) -> Option<usize> {
    let mut at = 0usize;
    let mut taken = 0usize;
    for argument in arguments {
        let Some(&slot) = slots.get(at) else {
            break;
        };
        let width = match spread_pack(program, argument) {
            None => {
                fixed[slot] = Some(argument);
                1
            }
            Some(pack) => match type_pack_bounds(program, pack) {
                Some((least, Some(most))) if least == most => {
                    usize::try_from(least).unwrap_or(usize::MAX)
                }
                _ => return None,
            },
        };
        taken += 1;
        at = at.saturating_add(width);
    }
    (at == slots.len()).then_some(taken)
}

/// GEN-10: explicit bounds guarantee lengths; fixed tuple items do not.
/// A `tuple<Us>` parameter admits the empty pack (EXPR-8), so it proves
/// no lower bound of its own.
pub(crate) fn type_pack_bounds(program: &Program, at: Location) -> Option<(u64, Option<u64>)> {
    for detail in program.modules.iter().flat_map(|module| &module.details) {
        let (generics, parameters) = match detail {
            Detail::Callable(signature) => (&signature.generics, &signature.parameters[..]),
            Detail::Struct(structure) => (&structure.generics, &[][..]),
            _ => continue,
        };
        let Some(generic) = generics.iter().find(|generic| generic.at == at) else {
            continue;
        };
        let GenericKind::Pack {
            mut minimum,
            mut maximum,
        } = generic.kind
        else {
            return None;
        };
        for parameter in parameters {
            if parameter.pack.is_some()
                && matches!(parameter.ty, Type::Parameter { at: declared, .. } if declared == at)
            {
                minimum = minimum.max(parameter.pack_bounds.0);
                maximum = maximum.into_iter().chain(parameter.pack_bounds.1).min();
            }
        }
        return Some((minimum, maximum));
    }
    None
}

/// Gives `visit` each struct that `ty` inherits from until it answers
/// `false`, and `None` for parents that are not known.
pub(crate) fn parents_above(
    program: &Program,
    ty: &Type,
    visit: &mut dyn FnMut(Option<&Type>) -> bool,
) {
    /// A step of the walk, which is kept in a list: a chain of parents is as
    /// long as the source makes it, and the call stack is not.
    enum Step {
        Enter(Type),
        Leave((usize, usize)),
    }
    // The applications whose parents have been looked at. One reached by two
    // lines is looked at once, so a ladder of diamonds is walked in step with
    // its length.
    let mut followed: HashMap<(usize, usize), Vec<Type>> = HashMap::new();
    // The structs between `ty` and the one looked at. One met again inherits
    // from itself, which has been reported (TYPE-6), and its arguments may
    // grow at each turn.
    let mut below: HashSet<(usize, usize)> = HashSet::new();
    let mut to_do = vec![Step::Enter(ty.clone())];
    while let Some(step) = to_do.pop() {
        let current = match step {
            Step::Enter(current) => current,
            Step::Leave(id) => {
                below.remove(&id);
                continue;
            }
        };
        let Type::Named {
            module,
            declaration,
            widths,
            arguments,
            kind: crate::NamedKind::Struct,
            ..
        } = &current
        else {
            continue;
        };
        let id = (*module, *declaration);
        if below.contains(&id) {
            if !visit(None) {
                return;
            }
            continue;
        }
        let applications = followed.entry(id).or_default();
        if applications.contains(&current) {
            continue;
        }
        applications.push(current.clone());
        let Some(Detail::Struct(read)) = program.modules[*module].details.get(*declaration) else {
            continue;
        };
        let Some(parents) = program.specialized_parents(read, arguments, widths.as_deref()) else {
            if !visit(None) {
                return;
            }
            continue;
        };
        below.insert(id);
        to_do.push(Step::Leave(id));
        for above in parents {
            if !visit(Some(&above)) {
                return;
            }
            to_do.push(Step::Enter(above));
        }
    }
}

/// The members and parents of a struct for its arguments.
#[ext(MemberTypes)]
impl Program {
    /// GEN-10d: a flat list gives every pack after the first one argument.
    /// The widths of the inferred `packs` of `read`, each with its parameter,
    /// where that would change the split, including an empty later pack.
    pub(crate) fn inferred_widths(
        &self,
        read: &StructType,
        packs: &[(usize, &[Type])],
    ) -> Option<StructWidths> {
        let is_pack = |generic: &GenericParameter| matches!(generic.kind, GenericKind::Pack { .. });
        let first = read.generics.iter().position(is_pack)?;
        let split = packs.iter().any(|(slot, types)| {
            *slot > first
                && match types {
                    [Type::Parameter { at, .. }] => self.is_type_pack(*at),
                    [ty] => matches!(ty, Type::Expansion { .. }),
                    _ => true,
                }
        });
        if !split {
            return None;
        }
        let mut counts = vec![1; read.generics.len()];
        for (slot, types) in packs {
            *counts.get_mut(*slot)? = types.len();
        }
        Some(StructWidths::inferred(first, counts.into_boxed_slice()))
    }

    /// The type of each member of the struct `read`, with the struct's
    /// generic `arguments` in place, in the members' order. See
    /// [`Program::specialized_member`]; `None` where a pack's arguments are
    /// not all types, or are too few. One projection for a construction, a
    /// delta's properties and a loop over the fields.
    pub(crate) fn specialized_members(
        &self,
        read: &StructType,
        arguments: &[Argument],
        widths: Option<&[usize]>,
    ) -> Option<Vec<Type>> {
        let binding = MemberBinding::of(read, arguments, widths)?;
        Some(
            read.members
                .iter()
                .map(|member| self.member_type(&binding, member))
                .collect(),
        )
    }

    /// The parents of the struct `read`, with the struct's generic
    /// `arguments` in place, a type pack's among them (GEN-3e, TYPE-3).
    /// `None` where [`Self::specialized_members`] has none.
    pub(crate) fn specialized_parents(
        &self,
        read: &StructType,
        arguments: &[Argument],
        widths: Option<&[usize]>,
    ) -> Option<Vec<Type>> {
        let binding = MemberBinding::of(read, arguments, widths)?;
        let parents = read.parents.iter();
        Some(
            parents
                .map(|parent| self.specialize_member(&binding, parent))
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
        widths: Option<&[usize]>,
        index: usize,
    ) -> Option<Type> {
        let binding = MemberBinding::of(read, arguments, widths)?;
        Some(self.member_type(&binding, read.members.get(index)?))
    }

    /// The type of `member` of the struct that `binding` applies.
    pub(crate) fn member_type(&self, binding: &MemberBinding<'_>, member: &Member) -> Type {
        let inherited = if holds_unknown(&member.ty) {
            self.inherited_type(binding, member)
        } else {
            None
        };
        let mut ty = inherited.unwrap_or_else(|| self.specialize_member(binding, &member.ty));
        // GEN-10: a pack of one width says how many of its types are left to
        // the struct's own pack.
        if tests_a_pack_key(&ty) && binding.split(self) {
            let width = |at: Location| {
                if self.generic_at(at)?.keyed_by_name {
                    return None;
                }
                match type_pack_bounds(self, at)? {
                    (least, Some(most)) if least == most => {
                        Some(PackPositions::known(usize::try_from(least).ok()?))
                    }
                    _ => None,
                }
            };
            place_pack_keys(
                &mut ty,
                &|at, key| width(at)?.has(key).map(ConstantValue::Bool),
                &width,
            );
            self.fold_entries(&mut ty);
        }
        ty
    }

    /// TYPE-4, GEN-10d: the type of an inherited `member` that its struct leaves
    /// unknown, as the first parent that has its type gives it with the arguments
    /// of `binding`.
    /// `None` where they do not tell it either.
    pub(crate) fn inherited_type(
        &self,
        binding: &MemberBinding<'_>,
        member: &Member,
    ) -> Option<Type> {
        let (application, mut id, mut parent, mut held) = first_with(self, binding.read, member)?;
        let mut applied = self.parent_applied(binding, application);
        // A struct that inherits from itself has been reported (TYPE-6).
        let mut passed: HashSet<Id> = HashSet::new();
        while passed.insert(id) {
            let (next, above) = {
                let given = binding_in(parent, &applied)?;
                if !holds_unknown(&held.ty) {
                    return (!given.leaves_open(self, &held.ty))
                        .then(|| self.specialize_member(&given, &held.ty));
                }
                let above = first_with(self, parent, held)?;
                (self.parent_applied(&given, above.0), above)
            };
            applied = next;
            (_, id, parent, held) = above;
        }
        None
    }

    /// The parent `application` that the struct `binding` applies writes, with
    /// its arguments in place. Not known where it names a parameter and what
    /// that takes is open, as with a pack of two types passed on over a fixed
    /// parameter and the struct's own pack (GEN-10d).
    pub(crate) fn parent_applied(&self, binding: &MemberBinding<'_>, application: &Type) -> Type {
        if binding.in_step(self) || !binding.leaves_open(self, application) {
            return self.specialize_member(binding, application);
        }
        let (told, open) = binding.settled(self);
        if mentions(application, &open) {
            return Type::Unknown;
        }
        self.specialize_member(&told, application)
    }

    /// TYPE-4, GEN-10d: the types that the parents of the struct `binding`
    /// applies have for its field `name` where a pack passed on leaves it
    /// unknown below them ([`Structs::in_place`]), on each path of inheritance.
    /// What a path tells is in [`StructType::versions`] and is not looked for.
    /// Equal applications are followed once, and one that is the same with
    /// these arguments as it is declared has nothing to add. A path without a
    /// size to judge is not followed ([`deferring`]). `None` past [`PATHS`]
    /// applications.
    pub(crate) fn deferred_fields<'a>(
        &'a self,
        binding: &'a MemberBinding<'_>,
        name: &'a str,
    ) -> Option<Vec<DeferredField<'a>>> {
        let mut visited: Vec<DeferredField<'a>> = Vec::new();
        if binding.read.generics.is_empty() || !field_types(binding.read, name).any(holds_unknown) {
            return Some(visited);
        }
        let parents = deferring(self, binding.read, name);
        let above = |child: Option<Id>| parents.get(&child).into_iter().flatten().rev();
        let placed = |each: &Deferring<'a>, applied: Type, declared: Type| {
            let field = DeferredField {
                applied,
                declared,
                parent: each.parent,
                types: each.types.clone(),
            };
            (each.id, Some(field))
        };
        // A step without a field leaves the struct. The list is kept here, as
        // that of [`parents_above`].
        let mut to_do: Vec<(Id, Option<DeferredField<'a>>)> = above(None)
            .map(|each| {
                let applied = self.parent_applied(binding, each.application);
                placed(each, applied, each.application.clone())
            })
            .collect();
        // The structs on the way to this one. One met again inherits from
        // itself, which has been reported (TYPE-6).
        let mut below: HashSet<Id> = HashSet::new();
        while let Some((id, step)) = to_do.pop() {
            let Some(step) = step else {
                below.remove(&id);
                continue;
            };
            let known = visited.iter().any(|other| {
                other.applied == step.applied
                    && other.declared == step.declared
                    && other.types == step.types
            });
            if known || step.applied == step.declared || below.contains(&id) {
                continue;
            }
            if visited.len() >= PATHS {
                return None;
            }
            if let Some(applied) = step.applied() {
                below.insert(id);
                to_do.push((id, None));
                let declared = step.declared();
                to_do.extend(above(Some(id)).map(|each| {
                    let parent = each.application;
                    let declared = (declared.as_ref())
                        .map_or(Type::Unknown, |given| self.parent_applied(given, parent));
                    placed(each, self.parent_applied(&applied, parent), declared)
                }));
            }
            visited.push(step);
        }
        Some(visited)
    }

    /// True where a parent of the struct `read`, as `read` writes it, already
    /// has more applications above it for the field `name` than
    /// [`Program::deferred_fields`] follows.
    pub(crate) fn parent_exceeds_paths(&self, read: &StructType, name: &str) -> bool {
        read.parents.iter().any(|application| {
            struct_of(self, application)
                .and_then(|(_, parent)| binding_in(parent, application))
                .is_some_and(|binding| self.deferred_fields(&binding, name).is_none())
        })
    }

    /// `ty`, a member's type or a parent, with `binding`'s arguments in
    /// place.
    pub(crate) fn specialize_member(&self, binding: &MemberBinding<'_>, ty: &Type) -> Type {
        self.resolve_instance_type(self.placed(binding, ty))
    }

    /// `ty`, written in the struct `read` as a member's type or a parent,
    /// with the struct's generic `arguments` in place and its queries
    /// (TYPE-18) as they are. `None` as [`Program::specialized_member`], and
    /// where a type pack among the arguments is not placed ([`splits_pack`]).
    pub(crate) fn placed_in(
        &self,
        read: &StructType,
        arguments: &[Argument],
        widths: Option<&[usize]>,
        ty: &Type,
    ) -> Option<Type> {
        let binding = MemberBinding::of(read, arguments, widths)?;
        // GEN-10d: an inferred split already assigns every forwarded
        // sequence to its pack. Only a flat application can straddle slots.
        (widths.is_some() || !splits_pack(read, arguments, &|at| self.is_type_pack(at)))
            .then(|| self.placed(&binding, ty))
    }

    /// `ty` with `binding`'s arguments in place, its queries as they are.
    pub(crate) fn placed(&self, binding: &MemberBinding<'_>, ty: &Type) -> Type {
        let split = tests_a_pack_key(ty) && binding.split(self);
        let told = split.then(|| binding.told_singles(self));
        let map = told.as_ref().unwrap_or(&binding.map);
        if binding.packs.is_empty() {
            let mut placed = substitute_within(ty, map);
            // An inherited size can wait for a key alone (GEN-17c).
            if tests_a_pack_key(ty) {
                self.fold_entries(&mut placed);
            }
            return placed;
        }
        let mut sequences = Vec::new();
        let mut bound = 1;
        for pack in &binding.packs {
            if !pack.settled {
                // Only members using this particular pack must wait.
                if ty.any_part(
                    &|part| match part {
                        Type::Parameter { at, .. } => *at == pack.at,
                        Type::PackMember {
                            pack: at,
                            sequence: None,
                            ..
                        } => *at == pack.at,
                        _ => false,
                    },
                    &|_| false,
                ) {
                    return Type::Unknown;
                }
                continue;
            }
            let sequence = self.passed_on(&pack.types);
            // GEN-13: an unresolved lookup can retain the full sequence, as
            // can a tuple expansion. A member that does not name the pack
            // takes none of its types.
            let uses_sequence = ty.any_part(
                &|part| {
                    if let Type::PackMember {
                        pack: at,
                        key,
                        sequence: None,
                        ..
                    } = part
                        && *at == pack.at
                    {
                        // The bound uses the same value arguments as substitution.
                        // A key that still needs a query keeps the sequence charge.
                        let key = key.value.substituted(&|at| {
                            map.iter().find_map(|(declared, argument)| match argument {
                                Argument::Constant(given) if *declared == at => {
                                    Some(given.value.clone())
                                }
                                _ => None,
                            })
                        });
                        return fixed_pack_position(&key, &sequence).is_none();
                    }
                    spreads(part, pack.at)
                },
                &|_| false,
            );
            let charge = if uses_sequence {
                pack.heaviest.max(pack.sequence)
            } else if mentions(ty, &[pack.at]) {
                pack.heaviest
            } else {
                1
            };
            bound = bound.max(charge);
            sequences.push((pack.at, sequence));
        }
        let sequence = |at| {
            sequences
                .iter()
                .find(|(declared, _)| *declared == at)
                .map(|(_, types)| types)
        };
        // GEN-17: indexed reads and tuple spreads use the same split.
        let indexed = |at, name: &str, key: &Constant| {
            Some(project_pack_member(at, name, key, sequence(at)?))
        };
        let mut placed =
            substitute_with_packs(ty, map, &indexed, &|at| sequence(at).cloned(), bound);
        // GEN-17c, TYPE-4: a field's size can ask whether the pack has a key.
        if tests_a_pack_key(ty) {
            let positions = |at| {
                if !split {
                    return Some(PackPositions::of(sequence(at)?));
                }
                // GEN-10d: which types the pack takes is open, and how many
                // is not: those that the other parameters leave.
                let [pack] = &binding.packs[..] else {
                    return None;
                };
                (pack.at == at).then(|| self.positions_left(binding))
            };
            place_pack_keys(
                &mut placed,
                &|at, key| Some(self.applied_membership(at, positions(at)?, key)),
                &positions,
            );
            self.fold_entries(&mut placed);
        }
        placed
    }

    /// GEN-10d: how many of `binding`'s arguments its struct's one pack takes.
    pub(crate) fn positions_left(&self, binding: &MemberBinding<'_>) -> PackPositions {
        let all: Vec<Type> = (binding.arguments.iter())
            .map(|argument| match argument {
                Argument::Type(ty) => ty.clone(),
                Argument::Constant(_) | Argument::NoResult => Type::Unknown,
            })
            .collect();
        PackPositions::of(&self.passed_on(&all)).less(binding.read.generics.len() - 1)
    }

    /// GEN-17c: whether a struct's pack declared at `at` that takes types at
    /// `positions` (GEN-17a) has `key`. Past the types written
    /// out, one pack passed on among them has the rest, so that pack is asked
    /// in its place. Where more are passed on, or the key is open, the test
    /// keeps what the pack takes until the arguments tell it.
    pub(crate) fn applied_membership(
        &self,
        at: Location,
        positions: PackPositions,
        key: &ConstantValue,
    ) -> ConstantValue {
        if positions.has(key).is_none()
            && let Some((pack, written)) = positions.single()
            // A pack keyed by name has no positions to ask for.
            && self.generic_at(pack).is_some_and(|generic| !generic.keyed_by_name)
        {
            let rest = match key {
                ConstantValue::Int(position) => i64::try_from(i128::from(*position) - written)
                    .ok()
                    .map(ConstantValue::Int),
                // A key that is still open has no known distance to go.
                key => (written == 0).then(|| key.clone()),
            };
            if let Some(rest) = rest {
                return ConstantValue::PackKeyMembership {
                    pack,
                    key: Box::new(rest),
                    sequence: None,
                };
            }
        }
        ConstantValue::in_positions(at, key.clone(), positions)
    }

    /// TYPE-16 and TYPE-18: project stored fields for either storage
    /// traversal, with its existing aggregate weight bound.
    pub(crate) fn project_storage(
        &self,
        read: &StructType,
        arguments: &[Argument],
        widths: Option<&[usize]>,
    ) -> impl Iterator<Item = Option<Type>> {
        self.project_stored(
            read,
            arguments,
            widths,
            read.members.iter().map(|field| &field.ty),
        )
    }

    /// [`Program::project_storage`] for `types` written in the struct `read`:
    /// its parents as well as its fields (GEN-39f), its packs in place.
    pub(crate) fn project_stored<'t>(
        &self,
        read: &StructType,
        arguments: &[Argument],
        widths: Option<&[usize]>,
        types: impl Iterator<Item = &'t Type>,
    ) -> impl Iterator<Item = Option<Type>> {
        let map = read.single_arguments_in(arguments, widths);
        let pack = move |at| {
            let slot = read.generics.iter().position(|generic| {
                generic.at == at && matches!(generic.kind, GenericKind::Pack { .. })
            })?;
            let types = MemberBinding::pack_types(read.taken_in(slot, arguments, widths))?;
            Some(self.passed_on(&types))
        };
        let weight = arguments
            .iter()
            .map(argument_weight)
            .fold(0, usize::saturating_add)
            .max(1);
        types.map(move |ty| {
            let member = |at, name: &str, key: &Constant| {
                Some(project_pack_member(at, name, key, &pack(at)?))
            };
            substitute_storage(ty, &map, &member, &pack, weight)
        })
    }

    /// GEN-30 (proposed): the types a struct's pack takes, where a pack of
    /// another declaration passed on among them, `...Us`, stands as its own
    /// expansion, so that a pattern written for it stays an expansion of
    /// it: `Columns<...Us>`'s `tuple<...list<Ts>>` is `tuple<...list<Us>>`.
    pub(crate) fn passed_on(&self, types: &[Type]) -> Vec<Type> {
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
        self.generic_at(at)
            .is_some_and(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
    }

    /// The generic parameter of a callable or a struct declared at `at`.
    pub(crate) fn generic_at(&self, at: Location) -> Option<&GenericParameter> {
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

/// The type read for a recursive field's collection default, inside any
/// atomic and nullable wrappers.
fn recursive_default_payload(mut ty: &Type) -> &Type {
    while let Type::Atomic(inner) | Type::Nullable(inner) = ty {
        ty = inner;
    }
    ty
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
        let payload = recursive_default_payload(&field.ty);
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
                                parents.push(Parent {
                                    id: parent,
                                    arguments: arguments.clone(),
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
                let ty = self.in_place(&field.ty, parent.id, &parent.arguments);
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
    /// The parameters take the arguments as those of any application of
    /// the struct do ([`MemberBinding::of`]). Where they cannot be bound,
    /// as with too few beside a type pack, which has been reported, or
    /// with a pack passed on past the struct's own ([`splits_pack`]),
    /// a type that names a parameter is not known here. The arguments of an
    /// application tell it ([`Program::inherited_type`]). A size that only
    /// asks how many types the pack takes, or for a parameter that no spread can
    /// fill, is kept in either case.
    fn in_place(&self, ty: &Type, id: Id, arguments: &[Argument]) -> Type {
        let Some(read) = self.struct_type(id) else {
            return ty.clone();
        };
        let binding = MemberBinding::of(read, arguments, None).filter(|binding| {
            !splits_pack(read, arguments, &|at| self.packs.contains_key(&at))
                || tests_a_pack_key(ty) && binding.tells(self.program, ty)
        });
        match binding {
            Some(binding) => self.program.specialize_member(&binding, ty),
            None if names_parameter(ty) || tests_a_pack_key(ty) => Type::Unknown,
            None => ty.clone(),
        }
    }

    /// TYPE-4: retain comparisons that a projected field leaves open,
    /// before the member table collapses declarations of the same name.
    fn field_agreements(&self, id: Id) -> Vec<FieldAgreement> {
        let Some(fields) = self.fields.get(&id) else {
            return Vec::new();
        };
        if fields.inherited.is_empty()
            || !fields
                .all
                .iter()
                .any(|field| has_pack_projection(&field.ty))
        {
            return Vec::new();
        }
        let mut agreements = Vec::new();
        for (index, later) in fields.all.iter().enumerate() {
            let inherited = index < fields.inherited.len();
            for earlier in &fields.inherited[..index.min(fields.inherited.len())] {
                if earlier.name == later.name
                    && (!inherited || earlier.via != later.via)
                    && (has_pack_projection(&earlier.ty) || has_pack_projection(&later.ty))
                    && !agree(&earlier.ty, &later.ty)
                    && !differs(earlier, &later.ty)
                {
                    agreements.push(FieldAgreement {
                        name: later.name.clone(),
                        fields: [
                            (earlier.at, earlier.ty.clone()),
                            (later.at, later.ty.clone()),
                        ],
                    });
                }
            }
        }
        agreements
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

    /// The types of the fields the struct `id` has that its `members` do not
    /// have so ([`StructType::versions`]).
    fn versions(&self, id: Id, members: &[Member]) -> Vec<FieldVersion> {
        let mut versions: Vec<FieldVersion> = Vec::new();
        let Some(fields) = self.fields.get(&id) else {
            return versions;
        };
        for field in &fields.all {
            let known = |name: &str, ty: &Type| *name == field.name && *ty == field.ty;
            let tells = holds_unknown(&field.ty) || mentions_any(&field.ty);
            if tells
                && !members.iter().any(|member| known(&member.name, &member.ty))
                && !(versions.iter()).any(|version| known(&version.name, &version.ty))
            {
                versions.push(FieldVersion {
                    name: field.name.clone(),
                    ty: field.ty.clone(),
                });
            }
        }
        versions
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
                        in_atomic: false,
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
                    in_atomic: false,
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
            // TYPE-6, GEN-17: the parent can select a type supplied after
            // an expansion. Keep its recursive edges while the key is open.
            Type::PackMember {
                sequence: Some(_), ..
            } => {
                for element in field_choices(self.program, ty) {
                    self.walk(element, in_collection, may_be_empty, found, path, budget);
                }
            }
            Type::Tuple(elements) => {
                for element in elements {
                    self.walk(element, in_collection, may_be_empty, found, path, budget);
                }
            }
            // TYPE-6: a collection that may be empty is "an unsized list, a
            // list of size zero, a set, or a dictionary". Outside an
            // `atomic<...>` only "an unsized list or a dictionary whose
            // elements are each an `atomic<...>`" is admitted.
            Type::List { element, size } => {
                let unsized_list = size
                    .as_ref()
                    .is_none_or(|size| matches!(size.value, ConstantValue::Unbounded));
                let through =
                    in_collection || !unsized_list || !matches!(element.as_ref(), Type::Atomic(_));
                let empty = match size {
                    None => true,
                    Some(size) => {
                        matches!(size.value, ConstantValue::Int(0) | ConstantValue::Unbounded)
                    }
                };
                self.walk(element, through, may_be_empty || empty, found, path, budget);
            }
            Type::Set(element) => self.walk(element, true, true, found, path, budget),
            Type::Dict { key, value } => {
                self.walk(key, true, true, found, path, budget);
                let through = in_collection || !matches!(value.as_ref(), Type::Atomic(_));
                self.walk(value, through, true, found, path, budget);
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
                    in_atomic: true,
                    ..held
                }));
            }
            Type::Endpoint(inner)
            | Type::Delta(inner)
            | Type::Trace { cell: inner, .. }
            | Type::Nullable(inner)
            | Type::Keyed(inner, _)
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

    /// TYPE-6: "Wherever the type of a recursive field names a struct of
    /// another module, by which the field holds its own, it names it
    /// inside an `atomic<...>`." So that the recursion can end, a
    /// recursive field "is optional (TYPE-4) ... or it holds the struct
    /// only as elements of a collection that may be empty". Its default,
    /// its own or a descendant's, is such a value: `null`, or the empty
    /// collection. "Descendants cannot remove a null default it has."
    /// Outside an `atomic<...>`, cycles through a dictionary's keys and
    /// the elements of a collection are rejected, but for an unsized list
    /// or a dictionary of `atomic<...>` elements.
    fn recursion(&mut self, ids: &[Id]) -> HashSet<(Id, Location)> {
        // Each struct holds the structs its fields hold, those it has
        // from its parents included, with the parents' arguments in
        // place. A value of an abstract struct's type is a value of one
        // of the structs that inherit from it, so a field of that type
        // holds each of those. A struct that holds itself, directly or
        // through others, is in a strongly connected group ([`Groups`]).
        let judged: HashSet<Id> = ids.iter().copied().collect();
        // Each field that names a struct.
        let mut edges: Vec<FieldEdge> = Vec::new();
        for &id in ids {
            let Some(fields) = self.fields.get(&id) else {
                continue;
            };
            for field in &fields.all {
                // TYPE-6, TYPE-9: atomic<Ts[k]> can become atomic<Link?>.
                // Rebuild the wrapper before checking the exit and the edges.
                let atomic = match &field.ty {
                    Type::Atomic(inner)
                        if matches!(
                            **inner,
                            Type::PackMember {
                                sequence: Some(_),
                                ..
                            }
                        ) =>
                    {
                        Some(inner.as_ref())
                    }
                    _ => None,
                };
                for selected in field_choices(self.program, atomic.unwrap_or(&field.ty)) {
                    let wrapped = atomic.map(|_| Type::atomic(selected.clone()));
                    let choice = wrapped.as_ref().unwrap_or(selected);
                    let mut named = self.holds(choice);
                    named.retain(|held| judged.contains(&held.id));
                    if !named.is_empty() {
                        edges.push(FieldEdge {
                            owner: id,
                            name: field.name.clone(),
                            origin: field.origin,
                            at: field.at,
                            via: field.via,
                            ty: choice.clone(),
                            // TYPE-6: optional, so that the recursion can
                            // end. The type is the one this struct has the
                            // field with, its parents' arguments in place.
                            in_form: is_optional(choice) != Some(false),
                            kept: !field.declared_null || field.null_default,
                            named,
                        });
                    }
                }
            }
        }
        // TYPE-6: a library is judged as it is without the application,
        // so what is a cycle depends on the module of the field.
        let groups = Groups::new(ids, &edges);

        // The fields that are recursive edges: they hold a struct of
        // the group their own struct is in. `recursive` has where each
        // is declared; `faulty` those that are not as TYPE-6 has them,
        // with what is wrong.
        let mut recursive: Vec<(Id, (Id, usize))> = Vec::new();
        let mut faulty: Vec<(&FieldEdge, String)> = Vec::new();
        for edge in &edges {
            let group_of = groups.of(edge.owner.0);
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
            // A struct of another module, by which the field holds its
            // own, is named inside an `atomic<...>` at every place.
            let abroad = back
                .iter()
                .find(|held| held.declared_in.0 != edge.owner.0 && !held.in_atomic);
            // Outside an `atomic<...>`, cycles through a dictionary's keys
            // and through the elements of most collections are rejected;
            // inside it a collection is part of one snapshot.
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
                        " through `{}` of module `{}`: a recursive field names a struct of \
                         another module inside an `atomic<...>`",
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
            } else if let Some(grown) = grown(self.program, &edge.ty, &own, &|id| {
                group_of.get(&id) == Some(&group)
            }) {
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
            let group_of = groups.of(edge.owner.0);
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
                    // EXPR-9: each collection kind has its own empty literal.
                    let empty = match recursive_default_payload(&field.ty) {
                        Type::Set(_) => "{,}",
                        Type::Dict { .. } => "{:}",
                        _ => "[]",
                    };
                    reports.push((
                        at,
                        format!(
                            "`{}` is a recursive field, and its default is `null` or the \
                             empty collection `{empty}`",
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
        faulty
            .into_iter()
            .map(|(edge, _)| (edge.owner, edge.at))
            .collect()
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

/// GEN-10d, GEN-17, TYPE-6: the prefix before an entry must end
/// at or before the index, and adding the entry must take it past
/// the index. Both sums use one length per pack, even across repeats.
fn field_choices<'t>(program: &Program, ty: &'t Type) -> Vec<&'t Type> {
    use crate::read::lengths::{Stretch, Tries, some_lengths_fit};

    let Type::PackMember {
        sequence: Some(types),
        key,
        ..
    } = ty
    else {
        return vec![ty];
    };
    let ConstantValue::Int(index) = key.value else {
        return types.iter().collect();
    };
    // A negative key counts from the last entry, starting at -1.
    let offset = if index < 0 {
        index.unsigned_abs() - 1
    } else {
        index as u64
    };
    let mut slots = HashMap::new();
    let mut lengths = Vec::new();
    for entry in types {
        if let Type::Expansion { pack, .. } = entry {
            slots.entry(*pack).or_insert_with(|| {
                lengths.push(type_pack_bounds(program, *pack).unwrap_or((0, None)));
                lengths.len() - 1
            });
        }
    }
    let mut before = Stretch {
        single: 0,
        times: vec![0; lengths.len()],
        takes: (0, Some(offset)),
    };
    let mut choices = Vec::new();
    let mut tries = Tries::default();
    let mut remaining = types.iter();
    while before.single <= offset {
        let entry = if index < 0 {
            remaining.next_back()
        } else {
            remaining.next()
        };
        let Some(entry) = entry else { break };
        let mut through = before.clone();
        let selected = if let Type::Expansion { pack, pattern } = entry {
            through.times[slots[pack]] += 1;
            pattern.as_ref()
        } else {
            through.single += 1;
            entry
        };
        through.takes = (offset + 1, None);
        let stretches = [before, through];
        // GEN-13: a search that exhausted its budget cannot exclude an edge.
        if tries.past() || some_lengths_fit(&lengths, &stretches, &mut tries).unwrap_or(true) {
            choices.push(selected);
        }
        let [_, mut next] = stretches;
        next.takes = (0, Some(offset));
        before = next;
    }
    choices
}

/// The first type inside `ty` that gives a struct of the group an
/// argument built from a generic parameter of the struct that has the
/// field, as HGL writes it: `Node<list<T>>`, `Link<N + 1>`. A parameter
/// passed on whole, `Node<T>` and `Link<N>`, and a type that names
/// none, `Node<i64>`, are not such arguments. `own` holds where the
/// struct that has the field declares its generic parameters: after the
/// parents' arguments stand in place, those are the only parameters the
/// field's type names.
pub(crate) fn grown(
    program: &Program,
    ty: &Type,
    own: &[Location],
    in_group: &dyn Fn(Id) -> bool,
) -> Option<String> {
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
                Argument::Type(argument) => grown(program, argument, own, in_group),
                Argument::Constant(_) | Argument::NoResult => None,
            })
        }
        // TYPE-6: follow the same inherited types as Structs::walk.
        Type::PackMember {
            sequence: Some(_), ..
        } => field_choices(program, ty)
            .into_iter()
            .find_map(|element| grown(program, element, own, in_group)),
        Type::Tuple(elements) => elements
            .iter()
            .find_map(|element| grown(program, element, own, in_group)),
        Type::List { element, .. } => grown(program, element, own, in_group),
        Type::Set(inner)
        | Type::Endpoint(inner)
        | Type::Atomic(inner)
        | Type::Delta(inner)
        | Type::Trace { cell: inner, .. }
        | Type::Nullable(inner)
        | Type::Keyed(inner, _)
        | Type::StripNull(inner)
        | Type::Expansion { pattern: inner, .. } => grown(program, inner, own, in_group),
        Type::Dict { key, value } => {
            grown(program, key, own, in_group).or_else(|| grown(program, value, own, in_group))
        }
        Type::RollingWindow { value, .. } => grown(program, value, own, in_group),
        Type::Result { value, error } => {
            grown(program, value, own, in_group).or_else(|| grown(program, error, own, in_group))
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

/// GEN-17: whether a type still has a bound struct pack to project.
pub(crate) fn has_pack_projection(ty: &Type) -> bool {
    ty.any_part(
        &|part| {
            matches!(
                part,
                Type::PackMember {
                    sequence: Some(_),
                    ..
                }
            )
        },
        &|_| false,
    )
}

/// GEN-17a: whether `ty` keeps a lookup of a pack whose entries are all
/// known and which has none at the key.
fn misses_pack_member(ty: &Type) -> bool {
    ty.any_part_within(
        &|part| {
            matches!(part, Type::PackMember { key, sequence: Some(sequence), .. }
                if crate::substitution::missing_pack_position(&key.value, sequence))
        },
        &|_| false,
        &|part| !matches!(part, Type::PackMember { .. }),
    )
}

/// GEN-17: whether a field of the struct `read` selects a member of a pack,
/// which an application can leave without one.
pub(crate) fn selects_pack_members(read: &StructType) -> bool {
    read.members
        .iter()
        .any(|field| selects_pack_member(&field.ty))
}

fn selects_pack_member(ty: &Type) -> bool {
    ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
}

/// GEN-17a, GEN-17b: check that a concrete struct application supplies the
/// entry that each indexed field selects. A pack whose length is still open
/// waits for its expansion.
pub(crate) fn instance_pack_members(
    program: &Program,
    read: &StructType,
    arguments: &[Argument],
    widths: Option<&[usize]>,
    diagnostics: &mut Diagnostics,
) {
    let indexed = |field: &&Member| selects_pack_member(&field.ty);
    for field in read.members.iter().filter(indexed) {
        let Some(ty) = program.placed_in(read, arguments, widths, &field.ty) else {
            continue;
        };
        if misses_pack_member(&ty) {
            diagnostics.emit(error(
                Category::Type,
                codes::PACK_NAME,
                field.at,
                format!(
                    "the expanded pack has no member for `{ty}` in field `{}`",
                    field.name
                ),
                "GEN-17",
            ));
        }
    }
}

/// TYPE-4: check deferred field agreement on a concrete struct application.
pub(crate) fn instance_field_agreements(
    program: &Program,
    read: &StructType,
    arguments: &[Argument],
    widths: Option<&[usize]>,
    diagnostics: &mut Diagnostics,
) {
    if read.field_agreements.is_empty() {
        return;
    }
    let Some(binding) = MemberBinding::of(read, arguments, widths) else {
        return;
    };
    for agreement in &read.field_agreements {
        let [(first_at, first), (second_at, second)] = &agreement.fields;
        let before = crate::substitution::size_failures();
        let first = program.specialize_member(&binding, first);
        let second = program.specialize_member(&binding, second);
        if crate::substitution::size_failures() != before {
            diagnostics.emit(error(
                Category::Type,
                codes::INSTANCE_LIMIT,
                *second_at,
                format!(
                    "checking the inherited field `{}` exceeds the type-size bound",
                    agreement.name
                ),
                "GEN-13",
            ));
            return;
        }
        // GEN-17a: a retained lookup with a concrete out-of-range key
        // cannot agree with another declaration of the field.
        if let Some((at, ty)) = [(*first_at, &first), (*second_at, &second)]
            .into_iter()
            .find(|(_, ty)| misses_pack_member(ty))
        {
            diagnostics.emit(error(
                Category::Type,
                codes::PACK_NAME,
                at,
                format!(
                    "the expanded pack has no member for `{ty}` in inherited field `{}`",
                    agreement.name
                ),
                "GEN-17",
            ));
            continue;
        }
        if !agree_as(&first, &second, Agreement::Possible) {
            diagnostics.emit(error(
                Category::Type, codes::FIELD_CONFLICT, *second_at,
                format!("this application gives inherited field `{}` the types `{first}` and `{second}`", agreement.name),
                "TYPE-4",
            ).with_related(*first_at, "the other declaration"));
        }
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

/// NATIVE-2, GEN-8: after positional renaming the parameters are fixed.
/// Only unknown types and unresolved constant comparisons remain open.
pub(crate) fn agree_with_fixed_parameters(left: &Type, right: &Type) -> bool {
    agree_as(left, right, Agreement::FixedParameters)
}

/// NATIVE-2, GEN-8: a bare value slot in a served channel has the same
/// identity as it does inside a parameter or result type.
pub(crate) fn fixed_constants_agree(left: &Constant, right: &Constant) -> bool {
    constants_agree_as(left, right, Agreement::FixedParameters)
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
    } else if !agree_as(&opened(left, &[]), &opened(right, &[]), Agreement::Possible) {
        Some(false)
    } else {
        None
    }
}

/// The type a generic value parameter may have that no value given to it
/// lets stand at `expected`: EXPR-5 and GEN-13a hold a parameter passed
/// on to the slot that receives it. `declared` is the type of its mark,
/// `stated` those its declaration's `requires` lists for one with none
/// (GEN-13b); each of these has to fit (GEN-7 D1). `own` are the generic
/// parameters of that declaration.
pub(crate) fn unforwarded<'a>(
    declared: Option<&'a Type>,
    stated: &'a [Type],
    expected: &Type,
    own: &[Location],
) -> Option<&'a Type> {
    match declared.filter(|ty| !crate::constant::unknown(ty)) {
        Some(ty) => (!forwards(ty, expected, own)).then_some(ty),
        None => stated.iter().find(|ty| !forwards(ty, expected, own)),
    }
}

/// False where a value of type `ty` is known not to be one of `expected`
/// for every value it may have. A list of an open size is no list of a
/// fixed one (TYPE-10), be that a number or a parameter of `own`; a size
/// the callee has still to infer is that of the list. Within a set, a
/// dictionary, a result or a struct's arguments nothing widens.
pub(crate) fn forwards(ty: &Type, expected: &Type, own: &[Location]) -> bool {
    forward_match(ty, expected, own, true)
}

/// GEN-7a, EXPR-5: the early reader allows unresolved comparisons.
/// Once the destination is fixed, the caller must prove each comparison,
/// including those inside a nullable, a list of any size or a tuple.
pub(crate) fn forward_match(
    ty: &Type,
    expected: &Type,
    own: &[Location],
    allow_unresolved: bool,
) -> bool {
    // TYPE-8, TYPE-14: forwarding can widen the whole argument once.
    let (ty, expected) = match (ty, expected) {
        (Type::Nullable(left), Type::Nullable(right)) => (left.as_ref(), right.as_ref()),
        (_, Type::Nullable(inner)) => (ty, inner.as_ref()),
        _ => (ty, expected),
    };
    *expected == Type::Scalar(Scalar::Any) || forward_part(ty, expected, own, allow_unresolved)
}

/// TYPE-10: a growing list cannot promise a known extent. An extent
/// still to be inferred by the callee can take the supplied size.
pub(crate) fn forward_extent(
    size: Option<&Constant>,
    other_size: Option<&Constant>,
    own: &[Location],
    allow_unresolved: bool,
) -> bool {
    match (size, other_size) {
        (_, None) => true,
        (Some(size), Some(other)) => size.value.same(&other.value).unwrap_or(allow_unresolved),
        (None, Some(other)) => match &other.value {
            ConstantValue::Int(_) => false,
            ConstantValue::Parameter { at, .. } => !own.contains(at),
            _ => true,
        },
    }
}

/// TYPE-3: the element types of an existing list or tuple are fixed.
pub(crate) fn forward_part(
    ty: &Type,
    expected: &Type,
    own: &[Location],
    allow_unresolved: bool,
) -> bool {
    if allow_unresolved && (crate::constant::unknown(ty) || crate::constant::unknown(expected)) {
        return true;
    }
    let part = |left: &Type, right: &Type| forward_part(left, right, own, allow_unresolved);
    match (ty, expected) {
        (Type::Nullable(left), Type::Nullable(right)) => part(left, right),
        (
            Type::List { element, size },
            Type::List {
                element: other,
                size: other_size,
            },
        ) => {
            forward_extent(size.as_ref(), other_size.as_ref(), own, allow_unresolved)
                && part(element, other)
        }
        (Type::Tuple(left), Type::Tuple(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(a, b)| part(a, b))
        }
        _ => same_type(ty, expected).unwrap_or(allow_unresolved),
    }
}

/// GEN-6: a declared result contradicts its operator if a known part
/// differs. An expected list extent that depends on an unresolved value
/// leaves that extent open, even when the candidate writes no extent.
/// GEN-6d: a generic parameter in `fixed` is a type or a value of its
/// own there, and any other may be anything.
pub(crate) fn result_types_differ(expected: &Type, actual: &Type, fixed: &[Location]) -> bool {
    !agree_as(
        &opened(expected, fixed),
        &opened(actual, fixed),
        Agreement::CandidateResult(fixed),
    )
}

/// GEN-6d, NATIVE-2: whether one constant is a fixed parameter and the other
/// is another of them or a known value, two that no call makes one.
fn known_apart(
    left: &ConstantValue,
    right: &ConstantValue,
    fixed: impl Fn(&Location) -> bool,
) -> bool {
    let own =
        |value: &ConstantValue| matches!(value, ConstantValue::Parameter { at, .. } if fixed(at));
    let known = |value: &ConstantValue| own(value) || value.key().is_some();
    (own(left) && known(right)) || (known(left) && own(right))
}

/// Where the generic parameter is declared that `argument` names alone.
pub(crate) fn lone_parameter(argument: &Argument) -> Option<Location> {
    match argument {
        Argument::Type(Type::Parameter { at, .. }) => Some(*at),
        Argument::Constant(constant) => match &constant.value {
            ConstantValue::Parameter { at, .. } => Some(*at),
            _ => None,
        },
        _ => None,
    }
}

/// GEN-8: the argument that stands for `generic` where nothing is given for it.
pub(crate) fn symbolic_argument(generic: &GenericParameter) -> Argument {
    let name = generic.name.clone();
    let at = generic.at;
    match generic.kind {
        GenericKind::Value(_) => Argument::Constant(Constant {
            text: name.clone(),
            value: ConstantValue::Parameter { name, at },
        }),
        _ => Argument::Type(Type::Parameter { name, at }),
    }
}

/// True when some valid instantiation of the generics they name may make
/// `left` and `right` normalize to the same type (TYPE-9, TYPE-10, TYPE-14,
/// TYPE-16, GEN-7). Used only so an open bound never discards a type that
/// an unresolved normalizing or open form can later become, and a relation
/// is told false of a caller's type only where no instance makes it true.
/// `is_pack` says whether the parameter declared at a place is a type pack.
pub(crate) fn types_may_meet(
    left: &Type,
    right: &Type,
    is_pack: &dyn Fn(Location) -> bool,
) -> bool {
    types_meet_under(left, right, is_pack, &|_| false)
}

/// GEN-7c.2: a caller type left unrestricted after admission must fit
/// for every choice. It can match itself or a still-open callee input,
/// but cannot promise a particular shape such as a struct.
pub(crate) fn types_meet_under(
    left: &Type,
    right: &Type,
    is_pack: &dyn Fn(Location) -> bool,
    unrestricted: &dyn Fn(Location) -> bool,
) -> bool {
    let meet = |left: &Type, right: &Type| types_meet_under(left, right, is_pack, unrestricted);
    for (parameter, other) in [(left, right), (right, left)] {
        // GEN-3d: stripping null still admits every non-null type of
        // an unrestricted input. It cannot guarantee a struct either.
        let mut input = parameter;
        while let Type::StripNull(inner) = input {
            input = inner;
        }
        if let Type::Parameter { at, .. } = input
            && unrestricted(*at)
        {
            if parameter == other {
                return true;
            }
            return match other {
                Type::Parameter { at: second, .. } => !unrestricted(*second),
                Type::Unknown | Type::PackMember { .. } => true,
                _ => false,
            };
        }
    }
    let delta_can_change_shape = |ty: &Type| match ty {
        Type::Unknown | Type::Parameter { .. } | Type::PackMember { .. } | Type::StripNull(_) => {
            true
        }
        Type::Delta(inner) => delta_may_normalize(inner),
        _ => false,
    };
    if delta_can_change_shape(left) || delta_can_change_shape(right) {
        return true;
    }
    // TYPE-9: `Type::atomic(payload)` either stays `Atomic(payload)` or
    // unwraps to `payload` when `payload` is non-composite (`whole`), so
    // `atomic<T?>` can meet `i64?` or `atomic<list<i64>?>` but never `i64`
    // or `list<i64>?`.
    match (left, right) {
        (Type::Atomic(left_inner), Type::Atomic(right_inner)) => {
            return meet(left_inner, right_inner)
                || (atomic_may_unwrap(left_inner) && meet(left_inner, right))
                || (atomic_may_unwrap(right_inner) && meet(left, right_inner));
        }
        (Type::Atomic(inner), other) | (other, Type::Atomic(inner)) => {
            return atomic_may_unwrap(inner) && atomic_may_unwrap(other) && meet(inner, other);
        }
        _ => {}
    }
    let constants_may_meet = |left: &Constant, right: &Constant| {
        matches!(left.value, ConstantValue::Unknown)
            || matches!(right.value, ConstantValue::Unknown)
            || left.value.same(&right.value) != Some(false)
    };
    // GEN-10, GEN-30: `...Ts` and `...list<Ts>` stand for any number of types.
    let is_pack_type = |ty: &Type| match ty {
        Type::Parameter { at, .. } => is_pack(*at),
        Type::Expansion { .. } => true,
        _ => false,
    };
    match (left, right) {
        (
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                widths: other_widths,
                ..
            },
        ) => {
            if module != other_module || declaration != other_declaration {
                return false;
            }
            let has_pack = |args: &[Argument]| {
                args.iter()
                    .any(|arg| matches!(arg, Argument::Type(ty) if is_pack_type(ty)))
            };
            if has_pack(arguments) || has_pack(other_arguments) {
                return true;
            }
            widths == other_widths
                && arguments.len() == other_arguments.len()
                && arguments
                    .iter()
                    .zip(other_arguments)
                    .all(|pair| match pair {
                        (Argument::Type(left), Argument::Type(right)) => meet(left, right),
                        (Argument::Constant(left), Argument::Constant(right)) => {
                            constants_may_meet(left, right)
                        }
                        (Argument::NoResult, Argument::NoResult) => true,
                        _ => false,
                    })
        }
        (Type::Tuple(left), Type::Tuple(right)) => {
            if left.iter().any(is_pack_type) || right.iter().any(is_pack_type) {
                return true;
            }
            left.len() == right.len()
                && left
                    .iter()
                    .zip(right)
                    .all(|(left, right)| meet(left, right))
        }
        (
            Type::List { element, size },
            Type::List {
                element: other_element,
                size: other_size,
            },
        ) => {
            let sizes = match (size, other_size) {
                (Some(left), Some(right)) => {
                    constants_may_meet(left, right)
                        || left.value.same_extent(&right.value)
                        || right.value.same_extent(&left.value)
                }
                (Some(size), None) | (None, Some(size)) => size.value.key().is_none(),
                (None, None) => true,
            };
            sizes && meet(element, other_element)
        }
        (Type::Keyed(left, a), Type::Keyed(right, b)) => a == b && meet(left, right),
        (Type::Set(left), Type::Set(right))
        | (Type::Endpoint(left), Type::Endpoint(right))
        | (Type::Delta(left), Type::Delta(right)) => meet(left, right),
        (Type::Nullable(left_inner), Type::Nullable(right_inner)) => {
            // TYPE-14: if a payload becomes nullable, its outer nullable
            // collapses. TYPE-9 can do this to an atomic of a nullable.
            meet(left_inner, right_inner) || meet(left_inner, right) || meet(left, right_inner)
        }
        (
            Type::Dict { key, value },
            Type::Dict {
                key: other_key,
                value: other_value,
            },
        ) => meet(key, other_key) && meet(value, other_value),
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
            let minimum = minimum.as_ref().unwrap_or(maximum);
            let other_minimum = other_minimum.as_ref().unwrap_or(other_maximum);
            constants_may_meet(maximum, other_maximum)
                && constants_may_meet(minimum, other_minimum)
                && meet(value, other_value)
        }
        (
            Type::Result { value, error },
            Type::Result {
                value: other_value,
                error: other_error,
            },
        ) => meet(value, other_value) && meet(error, other_error),
        (Type::Trace { cell: left, .. }, Type::Trace { cell: right, .. }) => {
            names_parameter(left) || names_parameter(right) || meet(left, right)
        }
        (Type::Function(left), Type::Function(right)) => {
            // FN-16: a function fits either result mark.
            if left.value != right.value {
                return false;
            }
            if left.named_pack.is_some() || right.named_pack.is_some() {
                return true;
            }
            let left_params: Vec<_> = left.ordinary_parameters().collect();
            let right_params: Vec<_> = right.ordinary_parameters().collect();
            if left_params
                .iter()
                .chain(&right_params)
                .any(|param| param.declared().is_some_and(|decl| decl.pack.is_some()))
            {
                return true;
            }
            let results = match (&left.result, &right.result) {
                (Some(left), Some(right)) => meet(left, right),
                (None, None) => true,
                (Some(_), None) => left.result_admits_none,
                (None, Some(_)) => right.result_admits_none,
            };
            results
                && left_params.len() == right_params.len()
                && left_params
                    .iter()
                    .zip(&right_params)
                    .all(|(left, right)| meet(left.ty(), right.ty()))
        }
        (Type::Scalar(left), Type::Scalar(right)) => left == right,
        (Type::TypeValue, Type::TypeValue)
        | (Type::Signal, Type::Signal)
        | (Type::Error, Type::Error)
        | (Type::ErrorContext, Type::ErrorContext) => true,
        _ => false,
    }
}

/// TYPE-9: whether this payload can be its own atomic type.
fn atomic_may_unwrap(payload: &Type) -> bool {
    match payload {
        Type::Unknown
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::StripNull(_)
        | Type::Scalar(_)
        | Type::Error
        | Type::Result { .. }
        | Type::Atomic(_)
        | Type::Delta(_)
        | Type::Named {
            kind: NamedKind::Enum | NamedKind::Native,
            ..
        } => true,
        Type::Nullable(inner) => atomic_may_unwrap(inner),
        _ => false,
    }
}
/// TYPE-16: whether substitution can change the outer delta shape.
fn delta_may_normalize(of: &Type) -> bool {
    match of {
        Type::Unknown
        | Type::Parameter { .. }
        | Type::PackMember { .. }
        | Type::StripNull(_)
        | Type::Scalar(_)
        | Type::Error
        | Type::ErrorContext
        | Type::Result { .. }
        | Type::Named {
            kind: NamedKind::Enum | NamedKind::Native,
            ..
        }
        | Type::Delta(_)
        | Type::RollingWindow { .. } => true,
        // TYPE-16: `delta<tuple<>>` is `tuple<>`, which a tuple of
        // nothing but packs may come to (GEN-10).
        Type::Tuple(elements) => elements
            .iter()
            .all(|element| matches!(element, Type::Parameter { .. } | Type::Expansion { .. })),
        Type::Atomic(inner) => match inner.as_ref() {
            // TYPE-16: `delta<atomic<W?>>` is a type of its own when W
            // is composite, and normalizes via TYPE-9 when W is not.
            Type::Nullable(payload) => atomic_may_unwrap(payload),
            _ => true,
        },
        Type::Nullable(inner) => match inner.as_ref() {
            // TYPE-16: a delta with its own identity is an ordinary
            // value. Its nullable's delta keeps that identity too.
            Type::Delta(payload) => delta_may_normalize(payload),
            Type::Unknown
            | Type::Parameter { .. }
            | Type::PackMember { .. }
            | Type::StripNull(_)
            | Type::RollingWindow { .. }
            | Type::Atomic(_)
            | Type::Signal
            | Type::Nullable(_) => true,
            _ => false,
        },
        _ => false,
    }
}

/// GEN-2b, TYPE-16: `ty` with each delta that waits for a type not known
/// replaced by a type not known. A plain value fits a `delta<T>` for some T,
/// `delta<i64>` is `i64`, but does not say which. A delta that keeps its
/// identity whatever T is, `delta<list<T>>`, stays. So does a
/// `delta<atomic<T>>`: each value that fits one says what T is, so one still
/// open was given a value that does not fit.
pub(crate) fn with_open_deltas(mut ty: Type) -> Type {
    fn open(ty: &mut Type) {
        match ty {
            Type::Delta(of)
                if !matches!(**of, Type::Atomic(_))
                    && delta_may_normalize(of)
                    && of.any_part(&|part| *part == Type::Unknown, &|_| false) =>
            {
                *ty = Type::Unknown;
            }
            // A trace's cell names what its endpoint publishes (TST-5), and
            // a callback's slots are matched on their own (FN-17).
            Type::Trace { .. } | Type::Endpoint(_) | Type::Function(_) => {}
            _ => for_each_part(ty, &mut |part| {
                if let TypePart::Type(inner) | TypePart::Key(inner) = part {
                    open(inner);
                }
            }),
        }
    }
    open(&mut ty);
    ty
}

/// TYPE-16a: whether a part of `actual` fits its open `delta<delta<T>>` in
/// `expected` for no T. The inner delta is a scalar, a delta of its own or,
/// by an atomic, a composite whole. The delta of that is the scalar, that
/// delta or the composite's delta: never a composite whole. A tuple whose
/// every element is nullable can be what the `updated` of a tuple's delta
/// holds, which that delta admits (TYPE-16c, TYPE-16d), so it is not refused.
/// [`with_open_deltas`] keeps no trace of this limit. `actual` is the type of
/// a held value: `Typer::open_delta_refuses` reads one written out.
pub(crate) fn nested_delta_refuses(expected: &Type, actual: &Type) -> bool {
    let under_null = |ty: &Type| match ty {
        Type::Nullable(inner) => (**inner).clone(),
        other => other.clone(),
    };
    let all = |expected: &[Type], actual: &[Type]| {
        expected.len() == actual.len()
            && (expected.iter().zip(actual)).any(|(left, right)| nested_delta_refuses(left, right))
    };
    match (expected, actual) {
        (Type::Delta(of), _) => {
            matches!(under_null(of), Type::Delta(_))
                && of.any_part(&|part| *part == Type::Unknown, &|_| false)
                && match under_null(actual) {
                    Type::Tuple(elements) => {
                        (elements.iter()).any(|element| !matches!(element, Type::Nullable(_)))
                    }
                    Type::List { .. } | Type::Set(_) | Type::Dict { .. } => true,
                    Type::Named { kind, .. } => kind == NamedKind::Struct,
                    _ => false,
                }
        }
        (Type::Nullable(expected), _) => nested_delta_refuses(expected, &under_null(actual)),
        (Type::Tuple(expected), Type::Tuple(actual)) => all(expected, actual),
        (
            Type::List { element, .. },
            Type::List {
                element: actual, ..
            },
        )
        | (Type::Set(element), Type::Set(actual)) => nested_delta_refuses(element, actual),
        (
            Type::Dict { key, value },
            Type::Dict {
                key: actual_key,
                value: actual_value,
            },
        ) => nested_delta_refuses(key, actual_key) || nested_delta_refuses(value, actual_value),
        (
            Type::Result { value, error },
            Type::Result {
                value: actual_value,
                error: actual_error,
            },
        ) => nested_delta_refuses(value, actual_value) || nested_delta_refuses(error, actual_error),
        (
            Type::Named {
                module,
                declaration,
                arguments,
                ..
            },
            Type::Named {
                module: actual_module,
                declaration: actual_declaration,
                arguments: actual_arguments,
                ..
            },
        ) => {
            (module, declaration) == (actual_module, actual_declaration)
                && arguments.len() == actual_arguments.len()
                && arguments.iter().zip(actual_arguments).any(|pair| {
                    matches!(pair, (Argument::Type(left), Argument::Type(right))
                        if nested_delta_refuses(left, right))
                })
        }
        _ => false,
    }
}

/// These forms cannot be judged by outer shape alone. An atomic or a
/// delta can normalize when its payload is known (TYPE-9, TYPE-16), and
/// structural equality does not compare an open callback slot on its own.
fn open_result_form(ty: &Type, other: &Type) -> bool {
    let may_change = match ty {
        Type::Atomic(_) => types_may_meet(ty, other, &|_| false),
        Type::Delta(inner) => delta_may_normalize(inner),
        Type::Function(_) => true,
        _ => false,
    };
    may_change
        && ty.any_part(
            &|part| {
                matches!(part, Type::Unknown | Type::Parameter { .. })
                    || matches!(part, Type::Function(template) if template.named_pack.is_some())
            },
            &|constant| constant.value.key().is_none(),
        )
}

/// `ty` with each generic type parameter it names, but one in `fixed`,
/// replaced by a type that is not known, which agrees with any
/// ([`agree_as`]).
fn opened(ty: &Type, fixed: &[Location]) -> Type {
    // `any_part` takes a closure that cannot change what it captures,
    // so the parameters found are kept in a `RefCell`, whose contents
    // may change behind a shared reference.
    let found = std::cell::RefCell::new(Vec::new());
    ty.any_part(
        &|part| {
            if let Type::Parameter { at, .. } = part
                && !fixed.contains(at)
            {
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
    substitute(ty, &map, &|_, _, _, _| None, &|_| None, None, None)
}

#[derive(Clone, Copy)]
enum Agreement<'a> {
    Known,
    InputPattern,
    BraceInput,
    Possible,
    FixedParameters,
    CandidateResult(&'a [Location]),
    AsRead,
}

/// True for a constant that is not valued: it is not even known to be
/// the same as itself.
fn unread(constant: &Constant) -> bool {
    constant.value.same(&constant.value) != Some(true)
}

// A constant not known agrees with any, as a type not known does:
// what is wrong with it has been reported, or it is still to be
// said (ERR-9).
fn constants_agree_as(left: &Constant, right: &Constant, agreement: Agreement<'_>) -> bool {
    matches!(left.value, ConstantValue::Unknown)
        || matches!(right.value, ConstantValue::Unknown)
        || left
            .value
            .same(&right.value)
            .unwrap_or_else(|| match agreement {
                Agreement::Possible => true,
                Agreement::FixedParameters => !known_apart(&left.value, &right.value, |_| true),
                Agreement::CandidateResult(fixed) => {
                    !known_apart(&left.value, &right.value, |at| fixed.contains(at))
                }
                Agreement::AsRead => unread(left) || unread(right),
                _ => false,
            })
}

/// TYPE-9, TYPE-16: an atomic or delta can normalize to another form
/// once its unknown payload is resolved.
fn unread_form(ty: &Type) -> bool {
    matches!(ty, Type::Atomic(_) | Type::Delta(_))
        && ty.any_part(&|part| *part == Type::Unknown, &|_| false)
}

/// Compare the known parts, deciding whether an unresolved constant
/// can agree according to the kind of comparison.
fn agree_as(left: &Type, right: &Type, agreement: Agreement<'_>) -> bool {
    let agree = |left: &Type, right: &Type| agree_as(left, right, agreement);
    let constants_agree =
        |left: &Constant, right: &Constant| constants_agree_as(left, right, agreement);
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
        (Type::PackMember { sequence: Some(_), .. }, _)
        | (_, Type::PackMember { sequence: Some(_), .. })
            if matches!(agreement, Agreement::Possible | Agreement::FixedParameters) => true,
        (_, Type::Scalar(Scalar::Any)) if matches!(agreement, Agreement::BraceInput) => true,
        (
            Type::Named {
                module,
                declaration,
                arguments,
                widths,
                ..
            },
            Type::Named {
                module: other_module,
                declaration: other_declaration,
                arguments: other_arguments,
                widths: other_widths,
                ..
            },
        ) => {
            module == other_module
                && declaration == other_declaration
                && widths == other_widths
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
                (Some(size), None) if matches!(agreement, Agreement::CandidateResult(_)) => {
                    size.value.key().is_none() && !matches!((&size.value, agreement),
                        (ConstantValue::Parameter { at, .. }, Agreement::CandidateResult(fixed)) if fixed.contains(at))
                }
                (Some(size), None) if matches!(agreement, Agreement::InputPattern | Agreement::BraceInput) => {
                    !matches!(size.value, ConstantValue::Unbounded)
                }
                (size, other_size) => size == other_size,
            };
            sizes && agree(element, other_element)
        }
        (Type::Keyed(left, a), Type::Keyed(right, b)) => a == b && agree(left, right),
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
                || (matches!(agreement, Agreement::CandidateResult(_))
                    && (open_result_form(left, right) || open_result_form(right, left)))
                || (matches!(agreement, Agreement::AsRead)
                    && (unread_form(left) || unread_form(right)))
        }
    }
}
