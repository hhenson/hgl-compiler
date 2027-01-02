//! Types the bodies of value functions, nodes, sources, graphs and
//! tests.
//!
//! `read` says what each written type means and `declared` checks the
//! declarations against one another. This pass reads what a body does:
//! it gives every expression of the body a type, checks each against
//! the type its place requires, and writes the body down as
//! [`hir::Body`] for the stages after the analyser.
//!
//! It is built up form by form. It reads, among the rest:
//!
//! * literals, each with the type its form gives it (TYPE-1, TYPE-2,
//!   LEX-11);
//! * the names of parameters, locals and generic value parameters;
//! * `-`, `!` and the operators with two operands, by core's numeric
//!   contract (NUM-1, NUM-6);
//! * tuples, and sequences of values;
//! * `let`, `var`, assignment and `return` (EXPR-3, EXPR-5, FN-7);
//! * calls of value functions and constructions of structs, each
//!   argument given to its parameter or field (EXPR-2, TYPE-5);
//! * members of enums, fields of struct values, and the elements of
//!   lists and dictionaries (TYPE-7, EXPR-7, ERR-6);
//! * blocks, `if`, `switch`, `for` and `while` (CTRL-10, CTRL-12), and
//!   in a graph what each composes (CTRL-13 to CTRL-15);
//! * a node's hooks, what each admits, and what a node publishes
//!   (TIME-3, TIME-7);
//! * a test's `assert`, `eval` and `run` (TST-3, TST-4, TST-17).
//!
//! A form it does not read yet is left [`ExprKind::Unread`], with no
//! type and no report: configuration given to `!`, `&&` or `||`. A type
//! that is not known is reported once, where it was found, and never
//! again where it is used (ERR-9).

use crate::instance_set::walk_body_calls;
use crate::values::tables::InstanceSiteReads;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Diagnostics, Location};

use crate::body::{BodyStore, OwnerId, TermKey};
use crate::formatting;
use crate::hir::{self, Argument, Body, Callee, Expr, ExprKind};
use crate::program::{
    Declaration, DeclarationKind, DirectAnonymous, Module, PatternKey, PendingPattern, Phase,
    Program, ReportedPart, Role,
};
pub(crate) use crate::program_tables::InstanceSites;
use crate::selections::Part;
use crate::types::{Detail, Signature, Type};
use env::{BodyKind, Env, InstanceInputs};
use read_results::{InstanceFact, ResolvedWritten};
use read_state::Anonymous;
use selection::Candidate;
pub(crate) use tables::selected_branches;
use tables::{GuardedPackFaults, Tables, apply_resolved_written, tables};

pub(crate) use candidates::Selecting;
pub(crate) use selected_calls::select_in_instance;

pub(crate) use control::{check_instance_switch_labels, resolve_placed_switch_labels};
pub(crate) use lifting::{ImmediateValues, record};
pub(crate) use requirements::{
    MakingCall, default_arguments_settled, emit_labeled_instance_report, has_generic_value_label,
    instance_name, past_the_limit, warn_unmatched,
};

// The bodies of anonymous functions and their direct calls (FN-7, FN-14).
mod anonymous;
pub(crate) use anonymous::{remap_locals, used_function_parameters};
// Arguments given to parameters or fields (EXPR-2, TYPE-5).
mod arguments;
// `getattr_(x, name)` with a constant name, the read `x.name` (GEN-19).
mod attribute_reads;
// What every call is held to once it is built (FN-1, FN-9, FN-15, TIME-8, TIME-12).
mod call_checks;
pub(crate) use call_checks::fixed_expression;
// What a call gives, what it wants, and by what key (GEN-5, FN-17).
mod call_terms;
mod callback_phases;
// The function a call gives to a function parameter (FN-17).
mod callback_targets;
// The call of one function (FN-4, EXPR-2), and a struct's construction (TYPE-5).
pub(crate) mod calls;
// A call by what its callee names, and the choice between a pair (FN-4).
mod call_reads;
mod candidate_contracts;
pub(crate) use candidate_contracts::{CoreTies, check_candidate_contracts, warn_ties};
#[cfg(test)]
pub(crate) use candidate_contracts::{take_admissions, take_core_searches};
// The candidate of an operator a call selects (GEN-5).
mod binds;
mod candidates;
pub(crate) use candidates::instance_default;
mod channels;
#[cfg(test)]
pub(crate) use channels::CHANNEL_SCANS;
// Capabilities, and the uses of one that reject (TIME-8).
mod capabilities;
// The read of a child of a type with children, and the endpoint a child is
// (TIME-1).
mod children;
// The values a body reads as compile-time constants (UNIT-8, UNIT-13, GEN-8).
mod collection_constants;
mod constants;
#[cfg(test)]
pub(crate) use constants::SCOPES;
// Constants, defaults and identities a declaration writes (UNIT-8, UNIT-13).
mod defaults;
pub(crate) use defaults::{ParameterDefaultRead, reread_generic_default, reread_parameter_default};
// Blocks, `if`, `while`, `for` and `switch` (CTRL-5, CTRL-10 to CTRL-15).
mod braces;
mod callback_evidence;
mod control;
// A delta as a type of its own: its properties and its construction (TYPE-16).
mod deltas;
mod dependent_packs;
pub(crate) use crate::pack_types::PackTypes;
// The endpoint operations and an `endpoint<T>` parameter's argument (TIME-9).
mod endpoints;
mod env;
mod equal_types;
// A declaration's `expect` lines, read where it is declared (FN-20).
mod expectations;
pub(crate) use endpoints::node_endpoint_reads;
// A test's block, `assert`, `eval` and traces; a run statement and the store (TST-3, RUN-1).
mod evals;
mod traces;
// An expression, typed: literals, names, tuples and sequences (EXPR-3, EXPR-9).
mod expressions;
// The central reader: each form handed to its module, and `capture` (EXPR-5, ERR-7).
mod expression_reader;
#[cfg(test)]
pub(crate) use expression_reader::READS;
// What a place expects of a value, and the values that fit it (EXPR-5, TYPE-14).
mod fit;
mod format_calls;
// The form a result takes from its place, and a `T?` read where a T is expected (ERR-12, ERR-15).
mod forms;
mod forwarded_packs;
pub(crate) use forwarded_packs::{defer_pack_branch_reports, has_forwarded_calls};
pub(crate) mod forwarding_walk;
mod function_arguments;
// Fits destinations whose graph values become known only in an instance (GEN-7).
mod graph_instance;
pub(crate) use graph_instance::GraphDestinations;
// The type of the value a connection holds, read or written whole (TYPE-9, TYPE-11).
mod held;
mod held_entries;
pub(crate) use held::{
    check_omission_limits, connection_in_ordinary, is_ordinary, struct_with_a_window,
    written_struct_with_a_window,
};
pub use held::{held_type, omission_removed};
// A write after an `invalidate` that the program shows (TIME-7, END-4).
mod invalidated;
// How many positions a node's lists have since then (TYPE-16e).
mod list_extent;
// What a call's generic parameters stand for (GEN-2, GEN-8, GEN-12).
mod inference;
// One pack a call's function arguments and its tuple both name (GEN-17, GEN-10).
mod shared_packs;
// Per-program implementation choices and coverage (GEN-39c, GEN-39d).
pub(crate) mod dispatch;
pub use dispatch::entry_name;
pub(crate) mod instance_checks;
// The walk over the instances that calls make (GEN-3, GEN-7, GEN-16).
pub(crate) mod instance_walk;
// The request for an instance, made once for its key (GEN-2, GEN-13).
mod instance_requests;
// Materializing concrete callable and operator-candidate `instantiate` requests (GEN-8).
mod instantiations;
pub(crate) use instantiations::materialize as materialize_instantiations;
// What a value is in a graph: a connection or an ordinary value (FN-3, FN-6).
mod law_calls;
mod lifting;
// The members of an interface that a function in an adaptor's body reads (SVC-9, FN-17).
mod member_captures;
// Whether a written call of `getattr_` is a member read (GEN-19b).
mod member_calls;
// `base.member`, `.member` and `base[index]` (TYPE-7, EXPR-7, ERR-6).
mod members;
mod operands;
// The entries of a pack that a call passes on, read one by one (FN-19).
mod pack_entries;
pub(crate) use pack_entries::pack_guard_inputs;
// How many types a type pack has in the body of its declaration (GEN-10).
mod pack_lengths;
pub(crate) use pack_lengths::resolved_tuple_position;
// A place inside a value, and what takes no assignment (EXPR-3, GEN-20, NATIVE-6).
mod places;
// The call an operator gives once its candidate is known (GEN-5, GEN-7).
mod selected_calls;
// What an adaptor reads and assigns, and the options of a service (SVC-3, SVC-9, SVC-10).
mod services;
pub(crate) use services::ServedArguments;
pub use services::{
    dispatch_signature, interface_signature, interface_value, native_signature, response_reply,
};
mod written;
pub(crate) use crate::program_tables::ReadSources;
use operands::{Read, SourceUse};
use written::Written;
mod modes;
// Where the code being read stands, by the flags of its modes.
mod place;
pub(crate) use expectations::has_dependent_failure;
#[cfg(test)]
pub(crate) use members::INDEX_VISITS;
pub(crate) use members::has_dependent_index;
// A node's body and a source's: hooks, headers, admission (FN-2, TIME-3).
mod node;
mod publications;
pub(crate) use publications::republished;
// The walk over the defaults that calls and constructions leave out (UNIT-8, TYPE-5).
mod omitted_defaults;
// The defaults an operator gives its candidates, read and fitted (GEN-6, UNIT-8).
mod operator_defaults;
pub(crate) use operator_defaults::{
    applied_parameter, fit_operator_default, fit_required_configuration, operator_default_answers,
};
// A requirement whose candidates tie on a nullable operand (GEN-5, GEN-16).
mod nullable_ties;
// What a condition proves (ERR-3, ERR-12, TIME-4).
mod null_tests;
// The cases of a call that instances alone select, tried for CORE-11 (GEN-17, FN-19).
mod open_cases;
// A call of an operator: its requested output, arguments and candidates (GEN-5, GEN-6).
mod operators;
// What `==` selects for each part a structural `==` compares (OPS-2).
pub(crate) mod part_equalities;
// What the program declares for the parts of a held struct that core orders (OPS-14).
pub(crate) mod part_orders;
// Which argument of a call takes which parameter or field (EXPR-2, TYPE-5).
mod slots;
// Core's private `at_position`, selected by the compiler (MAP-2, FN-17).
mod position_selection;
// What a core `map` or `reduce` gives its callback (CTRL-7, MAP-2, MAP-7).
mod callback_bindings;
pub(crate) use callback_bindings::{
    collection_callback, fixed_map_bindings, map_bindings, native_collection_callback, set_member,
    takes,
};
// `requires`, and what a generic body may call by it (GEN-3, GEN-7, GEN-16).
mod provisional_types;
mod quantifiers;
// The passes of a graph's loop over a range of constant bounds (CTRL-16).
mod range_passes;
mod read_flow;
pub(crate) use read_flow::non_null_read;
mod read_results;
mod read_state;
// Temporal inputs and `ref` endpoints a hook names (FN-16, TIME-5).
mod references;
// The receiving forms of a channel, and the status of a served one (SVC-16, SVC-49).
mod receiving;
mod reports;
pub(crate) use read_results::Reports;
// Methods that the units outside `values` call too.
pub(crate) use call_terms::SelectingTerms;
pub(crate) use constants::{ConstantExpressions, FieldDefaults, hint_set_blocks};
pub use defaults::FieldDefaultInstances;
pub use endpoints::EndpointShapes;
pub(crate) use forwarded_packs::CallPackInputs;
pub(crate) use inference::ContextualPacks;
pub(crate) use instance_requests::InstanceRequests;
pub(crate) use operands::{DeclarationOperands, native_relation};
pub use operator_defaults::ConfigurationDefaults;
pub(crate) use operator_defaults::{InheritedDefault, OperatorDefaultReads, omitted_fields};
pub use part_equalities::PartEqualities;
pub use services::InterfaceReads;
pub(crate) use tables::BranchTables;
pub(crate) use type_queries::InstanceQueries;
// Readings kept by node, expected type and context, to be used again (#1039; EXPR-5, FN-17).
mod readings;
mod requirement_solver;
mod requirements;
pub(crate) use requirements::types_may_meet;
mod selection;
pub(crate) use crate::instance_set::bounded_instance_key;
pub(crate) use requirements::check_requirement_operands;
// What a call asks of an operator before a candidate is selected (GEN-5, GEN-8).
mod requests;
// The result forms, and the parts of a result and of an error (ERR-2 to ERR-7).
mod results;
// The sizes a struct application or a call gives a list or a window (TYPE-10, TYPE-11).
mod sizes;
// Which positions a slice takes (EXPR-35).
mod slice_walks;
// The parts of a slice that decide a type or a pack's entries (EXPR-35, FN-19d).
mod slice_constants;
mod sliced_operands;
// A slice, `x[a:b:c]`, and core's `slice` by its name (EXPR-35, GEN-19f).
mod slices;
// Which pack a name denotes, and a slice of one declared by position (FN-19, FN-19d).
mod pack_slices;
// What an instance judges of the types its body writes (GEN-7 I10, I11).
mod instance_types;
// A function's body and its statements: `let`, `var`, assignment, `return` (FN-7, EXPR-3).
mod statements;
// What the labels of a `switch` cover, and which repeat (CTRL-6).
mod switch_judge;
// The values of those labels, as the judge takes them (GEN-13).
mod label_values;
pub(crate) use label_values::{CaseLabels, Knows, switch_coverage};
// `-`, `!` and the operators with two operands, as calls of core's (NUM-1, EXPR-6).
mod symbols;
mod tables;
#[cfg(test)]
pub(crate) use tables::INDEX_BUILDS;
// One tentative reading, taken back where it ends: `Trial`, `Typer::trial` (layer 7).
mod trial;
mod type_queries;
pub(crate) use type_queries::{
    query_type_of, resolve_declared_type_queries, settle_declared_comparisons,
    settle_served_arguments,
};
// A type matched against a pattern that names generic parameters (GEN-2, GEN-10).
mod unification;
// The state of one read and its undo: `Typer`, `Mark`, `take_back` (layer 7).
mod typer;
// The files under `values` name these as `super::Typer` and so on.
use typer::{
    BOOL, CapturedOutput, Fact, PackInputs, Selected, Typer, absent_type_argument, allowance,
    required,
};
// Named only in doc links of the files under `values`.
#[cfg(doc)]
use {
    modes::Modes,
    requirement_solver::Solver,
    typer::{Mark, REREADS},
};

/// GEN-5, CTRL-6: only fixed value candidates with configuration can
/// supply a label. A body with its own switch needs the ordinary flow
/// pass and cannot be evaluated as a single return by the label reader.
fn label_candidates(program: &Program) -> EarlyBodies {
    use crate::body::{OwnerRole, Slot};

    let tree = &program.body_tree;
    if !tree
        .owners
        .iter()
        .any(|owner| control::switch_labels(owner).next().is_some())
    {
        return Default::default();
    }
    // UNIT-13, TYPE-5: labels and their implementations can both
    // follow constants and omitted fields. Before name resolution of
    // the bodies, include those initializer roots conservatively.
    let mut pending: Vec<_> = tree
        .owners
        .iter()
        .flat_map(|owner| {
            let initializers = owner.roots.iter().filter_map(|&(slot, root)| {
                matches!(
                    (owner.declaration.role, slot),
                    (OwnerRole::Constant, Slot::Value) | (OwnerRole::Struct, Slot::MemberValue(_))
                )
                .then_some(root)
            });
            control::configured_symbols(owner, control::switch_labels(owner).chain(initializers))
        })
        .collect();
    let mut candidates = EarlyBodies::new();
    if pending.is_empty() {
        return candidates;
    }

    let mut implementations: HashMap<&str, Vec<_>> = HashMap::new();
    for (index, module) in program.modules.iter().enumerate() {
        for (position, declaration) in module.declarations.iter().enumerate() {
            if matches!(
                declaration.kind,
                DeclarationKind::Implementation(Role::Value, _)
            ) && let Some(Detail::Callable(signature)) = module.details.get(position)
                && signature.generics.is_empty()
            {
                implementations
                    .entry(declaration.name.as_str())
                    .or_default()
                    .push((
                        index,
                        position,
                        declaration.typing_owner(),
                        signature.parameters.len(),
                    ));
            }
        }
    }

    // A label's single return can itself call another configured symbol.
    // Visit each symbol once so recursive candidates also terminate here.
    let mut seen = HashSet::new();
    while let Some((symbol, operands)) = pending.pop() {
        if !seen.insert((symbol, operands)) {
            continue;
        }
        for &(index, position, owner, parameters) in
            implementations.get(symbol).into_iter().flatten()
        {
            let owner = tree.owner(owner);
            if parameters > operands
                && !owner.terms.iter().any(|term| {
                    matches!(
                        term,
                        crate::body::Term::Select {
                            subject: Some(_),
                            ..
                        }
                    )
                })
                && candidates.entry(index).or_default().insert(position)
            {
                pending.extend(control::configured_symbols(
                    owner,
                    owner.root(crate::body::Slot::Body),
                ));
            }
        }
    }
    candidates
}

/// UNIT-13, FMT-9: a module constant can get its pattern through a chain
/// of value functions. Publish their typed bodies before a graph decides
/// whether the result is a connection (FN-3, GEN-5). The constant reader
/// still decides which calls it can evaluate.
fn pattern_helpers(program: &Program) -> EarlyBodies {
    let mut pending = Vec::new();
    for module in &program.modules {
        for constant in module.constants.iter().flatten() {
            constant.value.walk(&mut |value| {
                if let ExprKind::Call { callee, .. } = &value.kind
                    && let Some(target) = callee.declaration()
                {
                    pending.push(target);
                }
            });
        }
    }
    with_called(program, pending, |declaration| {
        declaration.kind == DeclarationKind::Function(Role::Value)
    })
}

/// GEN-8c, OPS-12: a comparison of constants can be a generic argument, whose
/// value a call needs as it is read. Publish each `compare_` and `eq_` the
/// program declares, with the value functions and the program's own candidates
/// of the operators that they call, before the bodies that may compare so. A
/// generic one is not evaluated there.
fn comparison_helpers(program: &Program) -> EarlyBodies {
    let compares = |declaration: &Declaration| {
        matches!(
            declaration.kind,
            DeclarationKind::Implementation(Role::Value, _)
        ) && matches!(declaration.name.as_str(), "compare_" | "eq_")
    };
    let declared = (program.modules.iter().enumerate())
        .filter(|(index, _)| Some(*index) != program.core())
        .flat_map(|(index, module)| {
            (module.declarations.iter().enumerate())
                .filter(move |(_, declaration)| compares(declaration))
                .map(move |(position, _)| (index, position))
        })
        .collect();
    with_called(program, declared, |declaration| {
        matches!(
            declaration.kind,
            DeclarationKind::Function(Role::Value)
                | DeclarationKind::Implementation(Role::Value, _)
        )
    })
}

/// The bodies typed and published before the others, by module.
type EarlyBodies = std::collections::BTreeMap<usize, HashSet<usize>>;

/// The declarations `pending` that `takes` admits and that have no generic
/// parameter, and those that their bodies name, through any number of them. A
/// body that names an operator names each value candidate of it outside core:
/// which one a call selects is known once the body is typed (GEN-5).
fn with_called(
    program: &Program,
    mut pending: Vec<(usize, usize)>,
    takes: impl Fn(&Declaration) -> bool,
) -> EarlyBodies {
    let mut helpers = EarlyBodies::new();
    // Index each reached module once. A helper may call another helper
    // declared in a later module, or refer back to itself.
    let mut dependencies = HashMap::new();
    let mut operators = HashSet::new();
    while let Some((index, position)) = pending.pop() {
        let module = &program.modules[index];
        let declaration = &module.declarations[position];
        if declaration.kind == DeclarationKind::Operator {
            if operators.insert((index, position)) {
                let operator = crate::program::OperatorRef {
                    module: index,
                    declaration: position,
                };
                pending.extend(
                    crate::test_candidates::operator_candidates(program, operator, false)
                        .map(|(module, declaration, _)| (module, declaration))
                        .filter(|(module, _)| Some(*module) != program.core()),
                );
            }
            continue;
        }
        if !takes(declaration)
            || !matches!(&module.details[position], Detail::Callable(s) if s.generics.is_empty())
            || !helpers.entry(index).or_default().insert(position)
        {
            continue;
        }
        let edges = dependencies.entry(index).or_insert_with(|| {
            let mut edges = HashMap::<OwnerId, Vec<_>>::new();
            for (owner, _, usage) in module.resolved_names() {
                if let crate::Binding::Declarations {
                    module,
                    declarations,
                } = &usage.binding
                {
                    edges
                        .entry(owner)
                        .or_default()
                        .extend(declarations.iter().map(|&target| (*module, target)));
                }
            }
            edges
        });
        if let Some(called) = edges.remove(&declaration.typing_owner()) {
            pending.extend(called);
        }
    }
    helpers
}

/// The bodies to publish early, in order: what a `switch` label needs, what a
/// comparison of constants does, and what a module's pattern does. Each body
/// is typed once, so a later set leaves out what an earlier one has.
fn early_bodies(program: &Program) -> Vec<(usize, HashSet<usize>)> {
    let mut taken = HashSet::new();
    let sets = [
        label_candidates(program),
        comparison_helpers(program),
        pattern_helpers(program),
    ];
    (sets.into_iter().flatten())
        .filter_map(|(index, mut positions)| {
            positions.retain(|&position| taken.insert((index, position)));
            (!positions.is_empty()).then_some((index, positions))
        })
        .collect()
}

/// TYPE-3, GEN-2: infer a concrete struct from one of its ancestor
/// patterns and the requested parent. A missing binding or an invalid
/// application rules out this candidate without reporting a source error.
pub fn infer_struct_from_parent(
    program: &Program,
    (unit, index): (usize, usize),
    pattern: &Type,
    parent: &Type,
) -> Option<Type> {
    use crate::{GenericKind, LayoutChecks};

    let module = &program.modules[unit];
    let declaration = &module.declarations[index];
    let Detail::Struct(read) = module.details.get(index)? else {
        return None;
    };
    let mut found = vec![None; read.generics.len()];
    unification::infer(pattern, parent, &read.generics, &mut found);
    let mut arguments = Vec::new();
    for (parameter, argument) in read.generics.iter().zip(found) {
        // GEN-10d.3: inference captures a pack as one tuple. Expand
        // only those bindings, preserving ordinary tuple arguments.
        match (&parameter.kind, argument?) {
            (GenericKind::Pack { .. }, crate::Argument::Type(Type::Tuple(types))) => {
                arguments.extend(types.into_iter().map(crate::Argument::Type));
            }
            (GenericKind::Pack { .. }, _) => return None,
            (_, argument) => arguments.push(argument),
        }
    }
    // Inference keeps the first complete binding. Every occurrence of
    // a repeated parameter or pack must produce the requested parent.
    if program.checked_struct_type(read, &arguments, pattern)? != *parent {
        return None;
    }
    let ty = Type::Named {
        widths: None,
        module: unit,
        declaration: index,
        kind: crate::NamedKind::Struct,
        name: declaration.name.clone(),
        arguments,
    };
    // GEN-10c.4, TYPE-10, GEN-3: validate the inferred application
    // before any later stage relies on its layout.
    if !instance_types::valid_struct_counts(program, &ty)
        || !sizes::valid_struct_sizes(program, &ty)
    {
        return None;
    }
    if declaration.written_condition(program).is_some() {
        let mut silent = Diagnostics::new();
        tables::BareReaders::new(program, module)
            .reader(declaration, &mut silent)
            .check_struct_applications(declaration.at, &ty);
        if silent.has_errors() {
            return None;
        }
    }
    Some(ty)
}

/// UNIT-13: the typed generic defaults and enum numbers, indexed by
/// declaration and then by parameter or member position.
pub(crate) type HeaderConstants = std::collections::BTreeMap<((usize, usize), usize), hir::Expr>;

/// Types the bodies of the program, filling in [`Module::bodies`].
pub(crate) fn check(
    program: &mut Program,
    diagnostics: &mut Diagnostics,
    reports: Option<&Reports>,
) -> HeaderConstants {
    let mut headers = HeaderConstants::new();
    let tree = program.body_tree.clone();
    start_reading(program);
    if reports.is_some() {
        program.instance_set.get_mut().test_equalities = Some(Box::default());
    }
    // The signature of what has none: a test, a run statement, a
    // constant.
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    read_constants(program, &empty, diagnostics, reports);
    // CTRL-6, FMT-9: helpers may use configured switch labels, and
    // graphs may use helpers. Publish in that order, typing each body once.
    let mut published = HashMap::<usize, HashSet<usize>>::new();
    for (index, positions) in early_bodies(program) {
        publish_bodies(program, (index, &positions), &empty, diagnostics, reports);
        published.entry(index).or_default().extend(positions);
    }
    for index in 0..program.modules.len() {
        let positions = published.get(&index);
        let selected = std::mem::take(&mut program.modules[index].selecting);
        let ModuleOutput {
            value: (mut declarations, mut other),
            direct,
            resolved_written,
            ..
        } = read_module(program, index, &empty, diagnostics, reports, |read| {
            let mut declarations = read.read_declarations(false, positions, selected, &mut headers);
            let other = read.read_other_bodies(&tree);
            read.read_defaults(&mut declarations);
            (declarations, other)
        });
        let module = &program.modules[index];
        declarations.lift_bodies(program, module, diagnostics);
        other.lift(program, diagnostics);
        declarations.lift_conditions_and_defaults(program);
        if let Some(positions) = positions {
            for &position in positions {
                declarations.bodies[position] = program.modules[index].bodies[position].take();
                let module = &mut program.modules[index];
                declarations.expectations[position] =
                    std::mem::take(&mut module.expectations[position]);
                declarations.expect_selected[position] =
                    std::mem::take(&mut module.expect_selecting[position]);
            }
        }
        apply_resolved_written(&mut program.modules[index], resolved_written);
        program.modules[index].bodies = declarations.bodies;
        program.modules[index].test_bodies = other.test_bodies;
        program.modules[index].run_body = other.run_body;
        program.modules[index].store_body = other.store_body;
        program.modules[index].bind_bodies = other.bind_bodies;
        program.modules[index].defaults = declarations.defaults;
        program.modules[index].expectations = declarations.expectations;
        program.modules[index].selecting = declarations.selected;
        program.modules[index].expect_selecting = declarations.expect_selected;
        program.modules[index].default_selecting = declarations.default_selected;
        program.modules[index].direct_anonymous.extend(direct);
        program.modules[index].graph_return_checks = declarations.graph_return_checks;
        program.graph_sources.extend(declarations.graph_sources);
        program
            .generic_field_loops
            .extend(declarations.generic_field_loops);
        program
            .deferred_type_fits
            .extend(declarations.deferred_type_fits);
        program
            .callback_phase_bodies
            .extend(declarations.callback_phase_bodies);
        program
            .deferred_list_sizes
            .extend(declarations.deferred_list_sizes);
        program.extend_inferred_key_exprs(declarations.inferred_keys);
    }
    // FMT-3, UNIT-13: plan a module-constant pattern now that the typed
    // bodies it calls exist, before an operator's planned default is
    // inherited by its candidates (GEN-6, UNIT-7, #1709).
    retry_module_patterns(program, diagnostics, reports);
    // GEN-3: a `requires` not told where a call passes on a generic
    // parameter of its own is told where each call gives that one.
    operators::inherit_configuration_defaults(program);
    headers
}

/// What the readers of bodies find in the program before the first is read.
fn start_reading(program: &mut Program) {
    let tree = program.body_tree.clone();
    program.comparisons.settle();
    program.instance_sites = program
        .modules
        .iter()
        .map(|module| InstanceSites::new(module, &tree))
        .collect();
}

/// Side outputs collected while reading one module with [`read_module`].
struct ModuleOutput<R> {
    value: R,
    selecting: Vec<Selecting>,
    direct: Vec<DirectAnonymous>,
    resolved_written: ResolvedWritten,
}

/// Runs `read` over module `index` with fresh per-module lookup tables and
/// returns its value beside the collected side outputs for publication.
fn read_module<R>(
    program: &Program,
    index: usize,
    empty: &Signature,
    diagnostics: &mut Diagnostics,
    reports: Option<&Reports>,
    read: impl FnOnce(&mut ModuleRead<'_>) -> R,
) -> ModuleOutput<R> {
    let module = &program.modules[index];
    let (written, calls) = tables(module);
    let selecting = RefCell::new(Vec::new());
    let direct = RefCell::new(Vec::new());
    let resolved_written = RefCell::new(Vec::new());
    let mut reader = ModuleRead {
        program,
        module,
        index,
        empty,
        found: Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        },
        reports,
        diagnostics,
        direct: &direct,
        resolved_written: &resolved_written,
    };
    let value = read(&mut reader);
    ModuleOutput {
        value,
        selecting: selecting.into_inner(),
        direct: direct.into_inner(),
        resolved_written: resolved_written.into_inner(),
    }
}

/// Types the bodies at `positions` of the module `index`, with their `expect`
/// lines, and gives them to the program before the module's others.
fn publish_bodies(
    program: &mut Program,
    (index, positions): (usize, &HashSet<usize>),
    empty: &Signature,
    diagnostics: &mut Diagnostics,
    reports: Option<&Reports>,
) {
    let selected = std::mem::take(&mut program.modules[index].selecting);
    let ModuleOutput {
        value: declarations,
        direct,
        resolved_written,
        ..
    } = read_module(program, index, empty, diagnostics, reports, |read| {
        // An early reading reads no header.
        let mut headers = HeaderConstants::new();
        read.read_declarations(true, Some(positions), selected, &mut headers)
    });
    declarations.publish_early(program, index, positions);
    let module = &mut program.modules[index];
    module.direct_anonymous.extend(direct);
    apply_resolved_written(module, resolved_written);
}

/// UNIT-13: makes `program`, a copy that nothing else reads, ready for
/// [`type_demanded`].
pub(crate) fn start_demanded(program: &mut Program) {
    start_reading(program);
    // A body typed on demand asks for no other one: a bound in it can call
    // the very function it stands in.
    program.comparisons.evaluate = None;
    for module in &mut program.modules {
        let count = module.declarations.len();
        module.constants.resize_with(count, || None);
        module.bodies.resize_with(count, || None);
        module.expectations.resize_with(count, Default::default);
        module.selecting.resize_with(count, Vec::new);
        module.expect_selecting.resize_with(count, Vec::new);
        module.defaults.resize_with(count, Vec::new);
        module.default_selecting.resize_with(count, Vec::new);
    }
}

/// UNIT-13: types what the declaration `position` of the module `index` gives
/// a value that reads it, before the other declarations: a constant's
/// expression, or a value function's body, `expect` lines and defaults. The
/// reports are the ordinary pass's to make. Gives whether there is an error.
pub(crate) fn type_demanded(program: &mut Program, (index, position): (usize, usize)) -> bool {
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    let mut reports = Diagnostics::new();
    let only = HashSet::from([position]);
    match program.modules[index].declarations[position].kind {
        DeclarationKind::Constant => {
            read_module_constants(program, (index, Some(&only)), &empty, &mut reports, None);
        }
        DeclarationKind::Function(Role::Value)
        | DeclarationKind::Implementation(Role::Value, _) => {
            // A body read before is replaced, with what its instances select.
            if let Some(selecting) = program.modules[index].selecting.get_mut(position) {
                selecting.clear();
            }
            publish_bodies(program, (index, &only), &empty, &mut reports, None);
            publish_defaults(program, (index, position), &empty, &mut reports);
        }
        _ => publish_defaults(program, (index, position), &empty, &mut reports),
    }
    reports.has_errors()
}

/// Types the defaults of one declaration, and gives them to the program.
fn publish_defaults(
    program: &mut Program,
    (index, position): (usize, usize),
    empty: &Signature,
    diagnostics: &mut Diagnostics,
) {
    let ModuleOutput {
        value: mut defaults,
        selecting,
        direct,
        ..
    } = read_module(program, index, empty, diagnostics, None, |read| {
        let module = read.module;
        read.read_default(position, &module.declarations[position])
    });
    lift_defaults(program, &mut defaults);
    let module = &mut program.modules[index];
    module.defaults[position] = defaults;
    module.default_selecting[position] = selecting;
    module.direct_anonymous.extend(direct);
}

fn read_constants(
    program: &mut Program,
    empty: &Signature,
    diagnostics: &mut Diagnostics,
    reports: Option<&Reports>,
) {
    // UNIT-13: the value each constant is written with, read as a value
    // of the constant's type with no parameter in scope. Every module's
    // are read before any body, which may read one as a `switch` label
    // does (CTRL-6: "compared by resolved value").
    for index in 0..program.modules.len() {
        read_module_constants(program, (index, None), empty, diagnostics, reports);
    }
}

/// [`read_constants`] of the module `index`: of all its constants, or of
/// those at the positions `only`.
fn read_module_constants(
    program: &mut Program,
    (index, only): (usize, Option<&HashSet<usize>>),
    empty: &Signature,
    diagnostics: &mut Diagnostics,
    reports: Option<&Reports>,
) {
    let module = &program.modules[index];
    let (written, calls) = tables(module);
    let selecting = RefCell::new(Vec::new());
    let direct = RefCell::new(Vec::new());
    let resolved_written = RefCell::new(Vec::new());
    let found = Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let constants: Vec<_> = module
        .declarations
        .iter()
        .enumerate()
        .filter(|(position, _)| only.is_none_or(|only| only.contains(position)))
        .map(|(position, declaration)| {
            let Some(Detail::Constant(ty)) = module.details.get(position) else {
                return (position, None);
            };
            let constant = Typer::new(program, module, declaration, empty, found, diagnostics)
                .report_calls(reports, Part::Body)
                .record_resolved_written(&resolved_written)
                .record_direct_anonymous(&direct)
                .constant(ty)
                .map(|constant| {
                    let mut body = constant.into_body();
                    lifting::record(program, &mut body, false);
                    hir::DefaultExpr::from_body(body)
                });
            (position, constant)
        })
        .collect();
    let module = &mut program.modules[index];
    apply_resolved_written(module, resolved_written.into_inner());
    let count = module.declarations.len();
    module.constants.resize_with(count, || None);
    for (position, constant) in constants {
        module.constants[position] = constant;
    }
    module.direct_anonymous.extend(direct.into_inner());
}

#[cfg(test)]
thread_local! {
    /// The declarations and tests whose bodies were read on this test thread,
    /// each by its module and name.
    pub(crate) static BODY_READS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn count_body(module: &Module, name: &str) {
    BODY_READS.with_borrow_mut(|read| read.push(format!("{}::{name}", module.path)));
}

/// The readers of one module share its lexical tables and report to
/// the same diagnostics sink in the order in which they are called.
struct ModuleRead<'a> {
    program: &'a Program,
    module: &'a Module,
    index: usize,
    empty: &'a Signature,
    found: Tables<'a>,
    reports: Option<&'a Reports>,
    diagnostics: &'a mut Diagnostics,
    direct: &'a RefCell<Vec<DirectAnonymous>>,
    resolved_written: &'a RefCell<ResolvedWritten>,
}

/// Results kept by declaration slot until the module can be updated.
/// Each early pass publishes just its selected bodies and their calls.
struct DeclarationBodies {
    bodies: Vec<Option<Body>>,
    selected: Vec<Vec<Selecting>>,
    graph_sources: Vec<(OwnerId, ReadSources)>,
    graph_return_checks: Vec<Option<crate::program_tables::GraphReturnCheck>>,
    deferred_type_fits: Vec<(usize, usize)>,
    callback_phase_bodies: Vec<(usize, usize)>,
    generic_field_loops: Vec<(usize, usize)>,
    deferred_list_sizes: Vec<(usize, usize)>,
    inferred_keys: HashMap<(usize, usize), Vec<TermKey>>,
    expectations: Vec<hir::Expectations>,
    expect_selected: Vec<Vec<Selecting>>,
    defaults: Vec<Vec<Option<hir::DefaultExpr>>>,
    default_selected: Vec<Vec<Selecting>>,
}

/// Bodies that have no declaration slot.
struct OtherBodies {
    test_bodies: Vec<Option<Body>>,
    bind_bodies: Vec<Option<Body>>,
    store_body: Option<Body>,
    run_body: Option<hir::Run>,
}

impl ModuleRead<'_> {
    fn read_declarations(
        &mut self,
        early: bool,
        published: Option<&HashSet<usize>>,
        mut selected: Vec<Vec<Selecting>>,
        headers: &mut HeaderConstants,
    ) -> DeclarationBodies {
        let module = self.module;
        // The calls each body selects for each instance, by the
        // declaration whose body it is.
        selected.resize_with(module.declarations.len(), Vec::new);
        let mut results = DeclarationBodies {
            bodies: vec![None; module.declarations.len()],
            selected,
            graph_sources: Vec::new(),
            graph_return_checks: Vec::with_capacity(module.declarations.len()),
            deferred_type_fits: Vec::new(),
            callback_phase_bodies: Vec::new(),
            generic_field_loops: Vec::new(),
            deferred_list_sizes: Vec::new(),
            inferred_keys: HashMap::new(),
            expectations: Vec::with_capacity(module.declarations.len()),
            expect_selected: Vec::with_capacity(module.declarations.len()),
            defaults: Vec::new(),
            default_selected: Vec::new(),
        };
        for (position, declaration) in module.declarations.iter().enumerate() {
            let candidate = published.is_some_and(|positions| positions.contains(&position));
            if early && !candidate {
                continue;
            }
            if !early {
                self.read_header(position, declaration, headers);
            }
            let check_return = if candidate && !early {
                None
            } else {
                self.read_body(position, declaration, &mut results)
            };
            let mut calls = self.found.selecting.take();
            if let Some(body) = &results.bodies[position] {
                candidates::record_tag_tests(body, &mut calls);
            }
            results.selected[position].extend(calls);
            if !early {
                results.graph_return_checks.push(check_return);
            }
            if candidate && !early {
                // Read with the early body, and put back with it.
                results.expectations.push(hir::Expectations::default());
                results.expect_selected.push(Vec::new());
            } else {
                self.read_expectations(position, declaration, &mut results);
            }
        }
        results
    }

    fn read_header(
        &mut self,
        position: usize,
        declaration: &Declaration,
        headers: &mut HeaderConstants,
    ) {
        let of_struct;
        let header_signature = match self.module.details.get(position) {
            Some(Detail::Callable(signature)) => signature,
            Some(Detail::Struct(read)) => {
                of_struct = Signature::of_struct(read);
                &of_struct
            }
            _ => self.empty,
        };
        let mut header = Typer::bare(
            self.program,
            self.module,
            declaration,
            header_signature,
            self.found,
            self.diagnostics,
        );
        header.bind_required();
        header.check_declaration_size_expressions();
        header.check_configured_law_defaults();
        defaults::header_constants(
            (self.program, self.module, declaration),
            header_signature,
            self.found,
            self.reports.filter(|reports| reports.every_call()),
            self.diagnostics,
            |slot, value| {
                headers.insert(((self.index, position), slot), value);
            },
        );
    }

    fn read_body(
        &mut self,
        position: usize,
        declaration: &Declaration,
        results: &mut DeclarationBodies,
    ) -> Option<crate::program_tables::GraphReturnCheck> {
        let module = self.module;
        let program = self.program;
        if program.left_out.contains(&declaration.typing_owner()) {
            return None;
        }
        #[cfg(test)]
        count_body(module, &declaration.name);
        let index = self.index;
        let found = self.found;
        let reports = self.reports;
        let diagnostics = &mut *self.diagnostics;
        let mut check_return = None;
        let deferred_fit = Cell::new(false);
        let generic_field_loop = Cell::new(false);
        let body_inferred_keys = RefCell::new(Vec::new());
        let callable = |signature, diagnostics| {
            let mut typer = Typer::new(program, module, declaration, signature, found, diagnostics)
                .report_calls(reports, Part::Body)
                .record_direct_anonymous(self.direct);
            let generic = !signature.generics.is_empty();
            typer.results.collect_deferrals(
                position,
                &deferred_fit,
                &generic_field_loop,
                generic.then_some(&body_inferred_keys),
            );
            if !generic {
                typer = typer.record_resolved_written(self.resolved_written);
            }

            typer
        };
        let body = match (&declaration.kind, module.details.get(position)) {
            // FN-1: a `const fn`. GEN-4: "an `impl const fn` a value
            // candidate", whose body is a value function's.
            (
                DeclarationKind::Function(Role::Value)
                | DeclarationKind::Implementation(Role::Value, _),
                Some(Detail::Callable(signature)),
            ) => {
                let typer = callable(signature, diagnostics);
                typer.body()
            }
            // FN-2: a node, whose hooks are read as value code
            // (FN-3: "In a hook a temporal parameter is a value of
            // its declared type, read as in a value function"). A
            // source is a node of another shape (SOURCE-1), which
            // the phase pass holds it to.
            (
                DeclarationKind::Function(Role::Temporal)
                | DeclarationKind::Mesh
                | DeclarationKind::Dispatch
                | DeclarationKind::Implementation(Role::Temporal, _),
                Some(Detail::Callable(signature)),
            ) if module.phases.get(position) == Some(&Some(Phase::Node)) => {
                let typer = callable(signature, diagnostics);
                if crate::phases::is_source(program, declaration) {
                    typer.source()
                } else {
                    typer.node_body()
                }
            }
            // SVC-30: a native adaptor has no body, and what it
            // serves is tested as another's is.
            (DeclarationKind::NativeAdaptor, Some(Detail::Callable(signature))) => {
                Typer::new(program, module, declaration, signature, found, diagnostics)
                    .check_served();
                None
            }
            // FN-2: a graph, whose body describes composition.
            // SVC-10: an adaptor's body is one too.
            (
                DeclarationKind::Function(Role::Temporal)
                | DeclarationKind::Mesh
                | DeclarationKind::Dispatch
                | DeclarationKind::Implementation(Role::Temporal, _)
                | DeclarationKind::Adaptor,
                Some(Detail::Callable(signature)),
            ) if module.phases.get(position) == Some(&Some(Phase::Graph)) => {
                let mut typer = callable(signature, diagnostics);
                let reported = typer.results.diagnostics.len();
                typer.check_served();
                let (body, pending) = typer.graph();
                if typer.selection.unsettled_callback_pair() {
                    results.callback_phase_bodies.push((index, position));
                    typer.check_open_pair_reports(found, reported);
                }
                if typer.results.unsettled_list_size() {
                    results.deferred_list_sizes.push((index, position));
                }
                if !typer.sources.is_empty() {
                    results
                        .graph_sources
                        .push((declaration.typing_owner(), typer.sources));
                }
                check_return = pending;
                body
            }
            // A declaration with no body to read writes types too:
            // a struct's fields, an operator's parameters, a
            // constant's type. Each is held to the `requires` of
            // the structs it applies (GEN-3), which reading the
            // declaration does. A struct's own generic parameters
            // and its `requires` stand as a function's do (GEN-7).
            (_, detail) => {
                let of_struct;
                let signature = match detail {
                    Some(Detail::Callable(signature)) => signature,
                    Some(Detail::Struct(read)) => {
                        of_struct = Signature::of_struct(read);
                        &of_struct
                    }
                    _ => self.empty,
                };
                let typer = Typer::new(program, module, declaration, signature, found, diagnostics);
                if declaration.kind == DeclarationKind::Operator {
                    typer.property_identities();
                }
                None
            }
        };
        if generic_field_loop.get() {
            results.generic_field_loops.push((index, position));
        }
        if deferred_fit.get() {
            results.deferred_type_fits.push((index, position));
        }
        let body_keys = body_inferred_keys.into_inner();
        if !body_keys.is_empty() {
            results.inferred_keys.insert((index, position), body_keys);
        }
        results.bodies[position] = body;
        check_return
    }

    fn read_expectations(
        &mut self,
        position: usize,
        declaration: &Declaration,
        results: &mut DeclarationBodies,
    ) {
        let module = self.module;
        // FN-20: the `expect` lines, read where the declaration is.
        let (lines, calls) = match module.details.get(position) {
            Some(Detail::Callable(signature))
                if expectations::has_lines(self.program, declaration) =>
            {
                // UNIT-8: a condition's directly invoked anonymous
                // function keeps its body, as a body's does, so the
                // cycle check reads the calls in it.
                let facts = RefCell::new(Vec::new());
                let mut typer = Typer::bare(
                    self.program,
                    module,
                    declaration,
                    signature,
                    self.found,
                    self.diagnostics,
                )
                .report_calls(
                    self.reports.filter(|reports| reports.every_call()),
                    Part::Body,
                )
                .record_direct_anonymous(self.direct);
                typer.results.collect_instance_facts(&facts);
                let lines = typer.expectations(module.phases.get(position).copied().flatten());
                // FN-20, ERR-10: some calls use these conditions unchanged.
                module
                    .warning_reads
                    .borrow_mut()
                    .extend(condition_drops(facts).map(|at| {
                        crate::program::WarningRead::ConditionDrop {
                            declaration: position,
                            at,
                        }
                    }));
                // GEN-7: the candidate a condition's call selects in an
                // instance is no call of the body's: the lines keep
                // their own, which each instance selects as it places
                // them (`instance.rs`, #1871).
                let mut calls = self.found.selecting.take();
                candidates::record_tag_tests(&lines.as_body(), &mut calls);
                (lines, calls)
            }
            _ => (hir::Expectations::default(), Vec::new()),
        };
        results.expectations.push(lines);
        results.expect_selected.push(calls);
    }

    fn read_other_bodies(&mut self, tree: &BodyStore) -> OtherBodies {
        let module = self.module;
        let program = self.program;
        let found = self.found;
        let reports = self.reports;
        let diagnostics = &mut *self.diagnostics;
        for &(file_index, owner) in &module.instantiations {
            let body = tree.owner(owner);
            let at = Location::new(module.files[file_index].file, body.origin(body.at).span);
            let stand_in = stand_in(tree, "instantiate", at, file_index, owner, false);
            let mut header =
                Typer::bare(program, module, &stand_in, self.empty, found, diagnostics);
            header.check_declaration_size_expressions();
        }
        // TST-3: "A test is a composition-phase block with assertions."
        // It is no declaration: it has a name, and neither a parameter
        // nor a result, so it is read as a graph of that name with an
        // empty signature.
        let mut test_bodies = Vec::with_capacity(module.tests.len());
        for (owner, test) in module.tests.iter().enumerate() {
            if program.left_out.contains(&test.owner) {
                test_bodies.push(None);
                continue;
            }
            #[cfg(test)]
            count_body(module, &test.name);
            let mut stand_in = stand_in(tree, &test.name, test.at, test.file, test.owner, true);
            stand_in.test_owner = Some(owner);
            let body_kind = if test.integration {
                BodyKind::IntegrationTest
            } else {
                BodyKind::Test
            };
            let env = Env {
                body: body_kind,
                ..Env::new(program, module, &stand_in, self.empty, found)
            };
            let body = Typer::read(env, found.selecting, diagnostics)
                .report_calls(reports, Part::Body)
                .record_resolved_written(self.resolved_written)
                .record_direct_anonymous(self.direct)
                .test();
            test_bodies.push(body);
        }
        // UNIT-14: the statements an application sets its run's store
        // with are no declaration either. They are read together, as
        // the statements of one block are.
        let store_stand_ins = store_stand_ins(tree, module);
        let store_body = store_stand_ins.first().and_then(|first| {
            let env = Env {
                body: BodyKind::ApplicationStore,
                ..Env::new(program, module, first, self.empty, found)
            };
            Typer::read(env, found.selecting, diagnostics)
                .report_calls(reports, Part::Body)
                .record_resolved_written(self.resolved_written)
                .record_direct_anonymous(self.direct)
                .store(&module.store, &store_stand_ins)
        });
        // SVC-11: a `bind` is no declaration either. Each is read alone,
        // under its own owner, with what its test declares in reach.
        let bind_bodies: Vec<Option<hir::Body>> = module
            .binds
            .iter()
            .map(|bind| {
                let in_test = bind.test.is_some();
                let mut stand_in = stand_in(tree, "bind", bind.at, bind.file, bind.owner, in_test);
                stand_in.test_owner = bind.test;
                let env = Env {
                    body: bind_kind(bind),
                    ..Env::new(program, module, &stand_in, self.empty, found)
                };
                Typer::read(env, found.selecting, diagnostics)
                    .report_calls(reports, Part::Body)
                    .record_resolved_written(self.resolved_written)
                    .record_direct_anonymous(self.direct)
                    .bind_statement_for(None, store_body.as_ref())
            })
            .collect();
        // RUN-1, RUN-6: an application's run statement reads the
        // run configuration injected in the statements before it.
        let run_body = module.run.as_ref().and_then(|run| {
            let stand_in = stand_in(tree, "run", run.at, run.file, run.owner, false);
            Typer::new(program, module, &stand_in, self.empty, found, diagnostics)
                .report_calls(reports, Part::Body)
                .record_resolved_written(self.resolved_written)
                .record_direct_anonymous(self.direct)
                .run_statement(store_body.as_ref())
        });
        OtherBodies {
            test_bodies,
            bind_bodies,
            store_body,
            run_body,
        }
    }

    fn read_defaults(&mut self, results: &mut DeclarationBodies) {
        let module = self.module;
        let mut defaults = Vec::with_capacity(module.declarations.len());
        let mut default_selected = Vec::with_capacity(module.declarations.len());
        self.found.selecting.borrow_mut().clear();
        for (position, declaration) in module.declarations.iter().enumerate() {
            defaults.push(self.read_default(position, declaration));
            let calls = self.found.selecting.take();
            if declaration.kind == DeclarationKind::Operator {
                // The operator has no body: its defaults are what it
                // selects (UNIT-7).
                results.selected[position].extend(calls.iter().cloned());
            }
            default_selected.push(calls);
        }
        results.defaults = defaults;
        results.default_selected = default_selected;
    }

    /// The defaults that the declaration at `position` writes.
    ///
    /// UNIT-8: "Defaults remain required-constant/cold expressions
    /// checked against the expected type. Any parameter but a pack
    /// may have one: a value function's, const configuration, or a
    /// temporal input." Each is read as a value of its parameter's
    /// type, whatever its declaration is: a function, a candidate,
    /// an operator, or the contract of a native one.
    fn read_default(
        &mut self,
        position: usize,
        declaration: &Declaration,
    ) -> Vec<Option<hir::DefaultExpr>> {
        let program = self.program;
        let module = self.module;
        let found = self.found;
        let reports = self.reports;
        let diagnostics = &mut *self.diagnostics;
        if module.has_paired_default_names() {
            defaults::check_default_names(program, module, position, found, diagnostics);
        }
        match module.details.get(position) {
            Some(Detail::Callable(signature))
                if signature
                    .parameters
                    .iter()
                    .any(|parameter| parameter.has_default) =>
            {
                let mut typer =
                    Typer::new(program, module, declaration, signature, found, diagnostics)
                        .report_calls(reports, Part::Default)
                        .record_direct_anonymous(self.direct);
                if signature.generics.is_empty() {
                    typer = typer.record_resolved_written(self.resolved_written);
                }
                typer.defaults()
            }
            Some(Detail::Callable(signature)) => vec![None; signature.parameters.len()],
            // TYPE-4: a field's default is read as a value of the
            // field's type, as a parameter's is.
            Some(Detail::Struct(read)) if read.fields.iter().any(|field| field.has_default) => {
                // A struct has no parameter and no result: what a
                // default may name of it is its generic parameters
                // (UNIT-7: "with its generic environment").
                let signature = Signature::of_struct(read);
                let mut typer =
                    Typer::new(program, module, declaration, &signature, found, diagnostics)
                        .report_calls(reports, Part::Default)
                        .record_direct_anonymous(self.direct);
                if signature.generics.is_empty() {
                    typer = typer.record_resolved_written(self.resolved_written);
                }
                typer.field_defaults(read)
            }
            Some(Detail::Struct(read)) => vec![None; read.fields.len()],
            _ => Vec::new(),
        }
    }
}

/// Finishes the calls of `defaults` as those of a body are.
fn lift_defaults(program: &Program, defaults: &mut [Option<hir::DefaultExpr>]) {
    for slot in defaults {
        if let Some(default) = slot.take() {
            let mut body = default.into_body();
            lifting::record(program, &mut body, false);
            *slot = Some(hir::DefaultExpr::from_body(body));
        }
    }
}

impl DeclarationBodies {
    /// Gives the program the bodies at `positions` of module `index`, which
    /// were read before the others, each with its `expect` lines (FN-20): a
    /// reader that evaluates a call of one needs both.
    fn publish_early(mut self, program: &mut Program, index: usize, positions: &HashSet<usize>) {
        for body in self.bodies.iter_mut().flatten() {
            lifting::record(program, body, false);
        }
        self.lift_conditions_and_defaults(program);
        let module = &mut program.modules[index];
        let count = module.declarations.len();
        module.bodies.resize_with(count, || None);
        module.expectations.resize_with(count, Default::default);
        module.expect_selecting.resize_with(count, Vec::new);
        // The lines were read in the order of the declarations.
        let mut ordered: Vec<_> = positions.iter().copied().collect();
        ordered.sort_unstable();
        let lines = self.expectations.into_iter().zip(self.expect_selected);
        for (position, (lines, calls)) in ordered.into_iter().zip(lines) {
            module.bodies[position] = self.bodies[position].take();
            module.expectations[position] = lines;
            module.expect_selecting[position] = calls;
        }
        module.selecting = self.selected;
        program.deferred_type_fits.extend(self.deferred_type_fits);
        program.generic_field_loops.extend(self.generic_field_loops);
    }

    fn lift_bodies(&mut self, program: &Program, module: &Module, diagnostics: &mut Diagnostics) {
        // What each expression is and which calls are lifted (FN-3,
        // FN-6), written on what was read for the stages after this
        // one. Only a graph's body composes.
        for (position, body) in self.bodies.iter_mut().enumerate() {
            if let Some(body) = body {
                let graph = module.phases.get(position) == Some(&Some(Phase::Graph));
                lifting::record(program, body, graph);
                if graph {
                    lifting::connection_reads(program, body, diagnostics);
                }
            }
        }
    }

    fn lift_conditions_and_defaults(&mut self, program: &Program) {
        // FN-20, FN-14, FN-17: a condition's calls are finished as a
        // body's are, its callback captures given as runtime arguments,
        // before the instances it asks for are made. A condition is value
        // code, in a graph too: it reads only what is fixed then.
        for lines in self
            .expectations
            .iter_mut()
            .filter(|lines| !lines.lines.is_empty())
        {
            let mut body = lines.as_body();
            lifting::record(program, &mut body, false);
            *lines = lines.with_body(body);
        }
        for defaults in &mut self.defaults {
            lift_defaults(program, defaults);
        }
    }
}

impl OtherBodies {
    fn lift(&mut self, program: &Program, diagnostics: &mut Diagnostics) {
        for body in self
            .test_bodies
            .iter_mut()
            .chain(std::iter::once(&mut self.store_body))
            .chain(&mut self.bind_bodies)
            .flatten()
        {
            lifting::record(program, body, false);
            // FN-17: a callback given here can compose a graph of its own.
            lifting::connection_reads(program, body, diagnostics);
        }
        if let Some(run) = &mut self.run_body {
            lifting::record_run(program, run);
        }
    }
}

/// The body and the evidence from the same GEN-7 reading.
pub(crate) struct InstanceRead {
    /// The checked expressions and statements.
    pub(crate) body: hir::Body,
    /// Function parameter calls resolved by the spread reader (FN-19).
    pub(crate) parameter_sites: Vec<Location>,
    /// Expressions read as statements before grouping or selection (ERR-10).
    pub(crate) dropped: Vec<Location>,
    /// The arms selected by this instance (CTRL-16).
    pub(crate) branches: Vec<Location>,
    /// The types written in the branches that a test of a type selects in
    /// this instance, each where it is written (GEN-7j).
    pub(crate) branch_types: Vec<(Location, Type)>,
    /// Operands for deferred checks during graph settlement.
    pub(crate) sources: ReadSources,
}

/// Check the lexical body with the concrete types of an instance
/// (GEN-7). Endpoint admission and forwarded calls use the same local
/// flow and written annotations as ordinary source checking.
pub(crate) fn reread_instance_body(
    program: &Program,
    (module, declaration): (usize, usize),
    (signature, map): (&Signature, &[(Location, &crate::Argument)]),
    inputs: crate::InstanceInputs<'_>,
    project: &dyn Fn(&Type) -> Type,
    diagnostics: &mut Diagnostics,
) -> Option<InstanceRead> {
    in_instance(
        program,
        (module, declaration),
        (signature, map),
        inputs,
        project,
        |env, found, reading| {
            read_instance_body(
                program,
                (module, declaration),
                env,
                found,
                reading,
                inputs,
                diagnostics,
            )
        },
    )
}

/// FN-20, ERR-10: the written statements dropped by a condition, after
/// tentative reads have been taken back.
fn condition_drops(facts: RefCell<Vec<InstanceFact>>) -> impl Iterator<Item = Location> {
    facts
        .into_inner()
        .into_iter()
        .filter_map(|fact| match fact {
            InstanceFact::Dropped(at) => Some(at),
            _ => None,
        })
}

/// FN-20, GEN-7: the `expect` lines of `declaration` read again with
/// the concrete types and inputs of an instance, as
/// [`reread_instance_body`] reads its body: what only the instance
/// decides is read and judged there, the type a selected candidate gives
/// and each use of it (I3), the failure type of its result, a dependent
/// pattern, the labels of a `switch` and a pack's entries. What reading
/// them so reports is put in `diagnostics`, and gives `None`. Independent
/// drops still count when another statement rejects (ERR-9, ERR-10).
pub(crate) fn reread_instance_expectations(
    program: &Program,
    (module, declaration): (usize, usize),
    (signature, map): (&Signature, &[(Location, &crate::Argument)]),
    inputs: crate::InstanceInputs<'_>,
    project: &dyn Fn(&Type) -> Type,
    diagnostics: &mut Diagnostics,
    dropped: &mut Vec<Location>,
) -> Option<hir::Expectations> {
    let phase = program.modules[module]
        .phases
        .get(declaration)
        .copied()
        .flatten();
    in_instance(
        program,
        (module, declaration),
        (signature, map),
        inputs,
        project,
        |env, found, _| {
            let mut reports = Diagnostics::new();
            let facts = RefCell::new(Vec::new());
            let mut typer = Typer::from_env(env, found.selecting, &mut reports);
            typer.results.collect_instance_facts(&facts);
            let lines = typer.expectations(phase);
            let failed = typer.results.diagnostics.has_errors();
            if failed {
                // ERR-9, UNIT-12: the rejected lines will be discarded, but
                // another binding can still have a known type.
                typer.results.record_warning_reads(&lines.locals, |visit| {
                    for line in &lines.lines {
                        line.condition.walk(visit);
                    }
                });
            }
            diagnostics.extend(reports.as_slice().iter().cloned());
            dropped.extend(condition_drops(facts));
            (!failed).then_some(lines)
        },
    )
}

/// The kind of body `bind` is read as: one of a test's own statements, or
/// an application's (SVC-11 item 2).
fn bind_kind(bind: &crate::program::BindStatement) -> BodyKind {
    if bind.test.is_some() {
        BodyKind::TestBind
    } else {
        BodyKind::Ordinary
    }
}

/// The `bind` at `position` of [`crate::Module::binds`], of a generic
/// adaptor it writes no arguments for, read again as though it wrote
/// `generics` (SVC-3b item 5): each option with the type its parameter
/// then has. What they do not meet, the adaptor's `requires`, a place its
/// parameter stands in (GEN-1a) or an option's type, is put in
/// `diagnostics` at the `bind`, and then `None` is given (SVC-35).
pub(crate) fn applied_bind(
    program: &Program,
    module: usize,
    position: usize,
    generics: &[crate::Argument],
    diagnostics: &mut Diagnostics,
) -> Option<hir::Body> {
    let unit = &program.modules[module];
    let bind = unit.binds.get(position)?;
    let tree = &program.body_tree;
    let mut declared = stand_in(
        tree,
        "bind",
        bind.at,
        bind.file,
        bind.owner,
        bind.test.is_some(),
    );
    declared.test_owner = bind.test;
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    let projected = tables::project_instance(
        program,
        module,
        tables::Projection::Body(bind.owner),
        &[],
        &PackTypes::new(&[], &[]),
        &[],
        &Type::clone,
    );
    let (written, calls) = projected.tables();
    let selecting = RefCell::new(Vec::new());
    let found = Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let env = Env {
        body: bind_kind(bind),
        ..Env::new(program, unit, &declared, &empty, found)
    };
    // A sink of its own says whether this reading is refused: the caller's
    // does not grow by a report that it has already (ERR-9).
    let mut reports = Diagnostics::new();
    let body = Typer::read(env, found.selecting, &mut reports)
        .bind_statement_for(Some(generics), unit.store_body.as_ref());
    let accepted = reports.is_empty();
    diagnostics.absorb(reports);
    let mut body = body.filter(|_| accepted)?;
    lifting::record(program, &mut body, false);
    Some(body)
}

/// Gives `read` the environment, the tables and the signature that
/// read `declaration`'s source with the concrete types of an instance
/// (GEN-7): its body ([`reread_instance_body`]) or its `expect` lines
/// ([`reread_instance_expectations`]). A closure takes them because
/// they borrow what is made here.
fn in_instance<R>(
    program: &Program,
    (module, declaration): (usize, usize),
    (signature, map): (&Signature, &[(Location, &crate::Argument)]),
    inputs: crate::InstanceInputs<'_>,
    project: &dyn Fn(&Type) -> Type,
    read: impl for<'e> FnOnce(Env<'e>, Tables<'e>, &'e Signature) -> R,
) -> R {
    let owner = &program.modules[module];
    let declared = &owner.declarations[declaration];
    let reading = Signature {
        generics: match &owner.details[declaration] {
            Detail::Callable(declared) => candidates::in_instance(declared, map).generics,
            _ => Vec::new(),
        },
        ..signature.clone()
    };
    let pack_types = PackTypes::new(&reading.generics, inputs.type_packs);
    let branches: Vec<_> = if inputs.type_packs.is_empty() {
        Vec::new()
    } else {
        selected_branches(program, declared.typing_owner())
    };
    let projected = tables::project_instance(
        program,
        module,
        tables::Projection::Body(declared.typing_owner()),
        map,
        &pack_types,
        &branches,
        project,
    );
    let (written, calls) = projected.tables();
    let selecting = RefCell::new(Vec::new());
    let found = Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let const_inputs: Vec<_> = inputs
        .constants
        .iter()
        .filter_map(|input| {
            Some((
                signature.parameters.get(input.slot)?.at,
                input.value.clone(),
            ))
        })
        .collect();
    let settled_results = settled_results(program, (module, declaration), map);
    let settled_keys = settled_keys(program, (module, declaration), (map, &pack_types), project);
    let env = Env {
        inputs: InstanceInputs {
            settled_results: Some(&settled_results),
            settled_keys: Some(&settled_keys),
            arguments: Some(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect()),
            absent_type_uses: Some(&projected.absent_type_uses),
            guarded_pack_faults: Some(&projected.guarded_pack_faults),
            const_inputs: &const_inputs,
            pack_inputs: inputs.pack_inputs.map(|values| PackInputs {
                values,
                types: &pack_types,
            }),
            type_packs: Some(&pack_types),
            pack_functions: inputs.functions,
            ..InstanceInputs::default()
        },
        ..Env::new(program, owner, declared, &reading, found)
            .with_test_candidates(inputs.test_candidates)
    };
    read(env, found, &reading)
}

/// Visits each call of the body of `declaration` of `module` and of its
/// `expect` lines (FN-20), as read where it is declared.
pub(crate) fn walk_declared_calls(
    module: &crate::program::Module,
    declaration: usize,
    visit: &mut dyn FnMut(&hir::Expr),
) {
    if let Some(Some(body)) = module.bodies.get(declaration) {
        walk_body_calls(body, visit);
    }
    if let Some(lines) = module.expectations.get(declaration) {
        walk_body_calls(&lines.as_body(), visit);
    }
}

/// GEN-7, GEN-8: what the body and the `expect` lines of a declaration
/// settled for the result parameter of each of their calls, where that is a type parameter for which the
/// instance of `map` has a nullable type: by the call, the callee's
/// parameter and that type. In the declaration the place `V` said what the
/// result is. In the instance the same place is an `i64?`, which leaves a
/// bare result parameter open (GEN-2), so the instance takes the answer the
/// declaration has. The place `atomic<V?>` of a result `atomic<T>` said that
/// `T` is `V?`, and is an `i64?` in the instance too (TYPE-9).
fn settled_results(
    program: &Program,
    (module, declaration): (usize, usize),
    map: &[(Location, &crate::Argument)],
) -> HashMap<Location, (Location, Type)> {
    let nullable: Vec<(Location, &Type)> = map
        .iter()
        .filter_map(|(generic, argument)| match argument {
            crate::Argument::Type(ty @ Type::Nullable(_)) => Some((*generic, ty)),
            _ => None,
        })
        .collect();
    let mut settled = HashMap::new();
    let is_type = |argument: &crate::Argument| matches!(argument, crate::Argument::Type(_));
    if !map.iter().any(|(_, argument)| is_type(argument)) {
        return settled;
    }
    walk_declared_calls(&program.modules[module], declaration, &mut |call| {
        let hir::ExprKind::Call {
            callee:
                hir::Callee::Function {
                    module,
                    declaration,
                    ..
                }
                | hir::Callee::Candidate {
                    operator: (module, declaration),
                    ..
                }
                | hir::Callee::Required {
                    operator: (module, declaration),
                    ..
                },
            ..
        } = &call.kind
        else {
            return;
        };
        let Detail::Callable(callee) = &program.modules[*module].details[*declaration] else {
            return;
        };
        let Some(result) = &callee.result else {
            return;
        };
        let success = match result {
            Type::Result { value, error } if **error == Type::Error => value.as_ref(),
            other => other,
        };
        let Some(index) = unification::whole_parameter(success, &callee.generics) else {
            return;
        };
        let atomic = matches!(success, Type::Atomic(_));
        if !atomic && nullable.is_empty() {
            return;
        }
        let mut found = vec![None; callee.generics.len()];
        unification::infer(result, &call.ty, &callee.generics, &mut found);
        if let Some(crate::Argument::Type(Type::Parameter { at, .. })) = &found[index]
            && let Some((_, ty)) = nullable.iter().find(|(generic, _)| generic == at)
        {
            let parameter = callee.generics[index].at;
            settled.insert(call.at, (parameter, (*ty).clone()));
        } else if atomic && let Some(crate::Argument::Type(ty @ Type::Nullable(_))) = &found[index]
        {
            let ty = crate::declared::substitute_within(ty, map);
            settled.insert(call.at, (callee.generics[index].at, ty));
        }
    });
    settled
}

/// TYPE-25.7, GEN-7: the types with the parts of a key that the body and the
/// `expect` lines of a declaration give the type parameters of each function
/// they call, in the instance of `map` and `packs`: by the call, the callee's
/// parameter and its type. The declaration passes `K` on in a `list<K>`. In
/// the instance that list has no parts, so the instance takes the answer the
/// declaration has.
fn settled_keys(
    program: &Program,
    (module, declaration): (usize, usize),
    (map, packs): (&[(Location, &crate::Argument)], &PackTypes<'_>),
    project: &dyn Fn(&Type) -> Type,
) -> crate::program::KeyArguments {
    let mut settled = crate::program::KeyArguments::new();
    if !packs.brings_key_parts(map) {
        return settled;
    }
    let in_instance = |parameter: Location, ty: &Type| {
        if !crate::type_facts::names_parameter(ty) {
            return None;
        }
        let ty = packs.place_argument(ty, map, project);
        (fit::whole(&ty) && ty.any_part(&|part| matches!(part, Type::Keyed(..)), &|_| false))
            .then_some((parameter, ty))
    };
    // FN-19: a call that was put off until its pack is known. The body keeps no
    // argument of one, so a call inside another is found here alone.
    let owner = program.modules[module].declarations[declaration].owner;
    let deferred = owner.map(|owner| program.keys_deferred_in(owner));
    for (at, given) in deferred.iter().flatten() {
        let given = given.iter();
        let found = given.filter_map(|(parameter, ty)| in_instance(*parameter, ty));
        settled.insert(*at, found.collect());
    }
    walk_declared_calls(&program.modules[module], declaration, &mut |call| {
        let Some(arguments) = forwarded_packs::call_key_arguments(program, call) else {
            return;
        };
        let found: Vec<_> = arguments
            .filter_map(|(at, ty)| in_instance(at, ty))
            .collect();
        // A body can hold several readings of one call. They have to agree.
        settled
            .entry(call.at)
            .and_modify(|known| known.retain(|one| found.contains(one)))
            .or_insert(found);
    });
    settled
}

/// [`reread_instance_body`]'s reading of the body in `env`.
fn read_instance_body<'e>(
    program: &'e Program,
    (module, declaration): (usize, usize),
    env: Env<'e>,
    found: Tables<'e>,
    reading: &Signature,
    inputs: crate::InstanceInputs<'_>,
    diagnostics: &'e mut Diagnostics,
) -> Option<InstanceRead> {
    let owner = &program.modules[module];
    let declared = &owner.declarations[declaration];
    // TST-1: observe the equality in the actual reread of a concrete
    // core inequality default, including when that equality is rejected.
    let comparison = inputs
        .test_candidates
        .filter(|_| {
            owner.path == Program::CORE
                && declared.name == "ne_"
                && reading.generics.is_empty()
                && program.instances().test_equalities.is_some()
        })
        .map(|scope| (scope, Reports::default()));
    let mut typer = Typer::read(env, found.selecting, diagnostics)
        .report_calls(comparison.as_ref().map(|(_, reports)| reports), Part::Body);
    let facts = RefCell::new(Vec::new());
    typer.results.collect_instance_facts(&facts);
    // FN-17, GEN-17: a concrete pack may reveal a pair that the source
    // reading could not visit. Use this instance's actual callback bindings.
    let (body, sources) = if owner.phases[declaration] == Some(Phase::Graph) {
        let open = typer.mark_open_instance_captures();
        let before = typer.results.diagnostics.len();
        let (body, _) = typer.graph();
        if open && typer.selection.unsettled_callback_pair() {
            typer.check_open_pair_reports(found, before);
            // Only the independent reading supplies the instance's facts.
            facts.borrow_mut().clear();
            typer.independent_callback_body(found)
        } else {
            (body, typer.sources)
        }
    } else {
        (
            typer.body_at_phase(owner.phases[declaration]),
            ReadSources::default(),
        )
    };
    if let Some((scope, reports)) = comparison {
        // The table is free again before it is written.
        let wanted = program.instances().test_equalities.is_some();
        if wanted {
            program.observe_equalities(reports::direct_equalities(scope, reports));
        }
    }
    let mut branches = Vec::new();
    let mut branch_types = Vec::new();
    let mut dropped = Vec::new();
    let mut parameter_sites = Vec::new();
    for read in facts.into_inner() {
        match read {
            InstanceFact::Arm(at) => branches.push(at),
            InstanceFact::ForwardedCall(at) => parameter_sites.push(at),
            InstanceFact::Dropped(at) => dropped.push(at),
            InstanceFact::Type(at, ty) => branch_types.push((at, ty)),
        }
    }
    Some(InstanceRead {
        body: body?,
        parameter_sites,
        dropped,
        branches,
        branch_types,
        sources,
    })
}

/// Read `part` of a declaration, its body or its `expect` lines as one body
/// (FN-20), as declared, leaving the results of the calls at `unsettled`
/// unknown. Any calls still concrete in this reading have independent input
/// types. What it reports, the ordinary reading has told.
fn independent_source(
    program: &Program,
    module: &Module,
    position: usize,
    part: crate::body::Slot,
    unsettled: &HashSet<crate::body::Site>,
) -> Option<hir::Body> {
    let Detail::Callable(signature) = &module.details[position] else {
        return None;
    };
    let (written, calls) = tables(module);
    let mut diagnostics = Diagnostics::new();
    let selecting = RefCell::new(Vec::new());
    let found = Tables {
        annotations: &written,
        applications: &calls,
        selecting: &selecting,
    };
    let env = Env {
        inputs: InstanceInputs {
            unsettled_results: Some(unsettled),
            ..InstanceInputs::default()
        },
        ..Env::new(
            program,
            module,
            &module.declarations[position],
            signature,
            found,
        )
    };
    let phase = module.phases[position];
    if part == crate::body::Slot::Body {
        return Typer::read(env, found.selecting, &mut diagnostics).body_at_phase(phase);
    }
    let lines = Typer::from_env(env, found.selecting, &mut diagnostics).expectations(phase);
    Some(lines.as_body())
}

/// FMT-3 and UNIT-13: retry only native module-constant patterns left
/// unread while their ordinary helpers' typed bodies were unavailable.
/// Do this before the usual const-demand and instance checks, so any
/// newly selected text conversion still receives those checks.
fn retry_module_patterns(
    program: &mut crate::Program,
    diagnostics: &mut Diagnostics,
    reports: Option<&Reports>,
) {
    let pending = program.take_unplanned_module_patterns();
    if pending.is_empty() {
        return;
    }
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    for index in 0..program.modules.len() {
        let module = &program.modules[index];
        let (written, calls) = tables(module);
        let selecting = RefCell::new(Vec::new());
        let found = Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        };
        // `owners` holds the stand-in a body is read under, or, for an
        // application's store, one for each statement (#1469).
        // FMT-4, FN-10: a directly invoked anonymous function's typed call
        // holds no body; its kept body is retried where the call is.
        let direct_at = direct_index(module);
        let mut direct_updates: Vec<(usize, Vec<hir::Stmt>)> = Vec::new();
        let mut retry = |body: &Body, owners: &[Declaration], signature: &Signature, part| {
            let direct = direct_bodies(module, &direct_at, &body.statements);
            let mut ready = HashMap::new();
            let key_for = |at: Location, arguments: &[Argument]| {
                owners
                    .iter()
                    .find_map(|owner| program.term_key_at(owner.typing_owner(), at))
                    .map(|term| format_calls::pattern_key(term, arguments))
            };
            let mut find_ready = |call: &Expr| {
                let ExprKind::Call {
                    callee,
                    arguments,
                    text: None,
                    ..
                } = &call.kind
                else {
                    return;
                };
                let Some(renderer) = formatting::renderer(program, callee) else {
                    return;
                };
                if let Some(pattern) =
                    formatting::argument(renderer.signature, arguments, "fmt_str")
                    && let Some(key) = key_for(pattern.value.at, arguments)
                    && let Some(read) = pending.get(&key)
                    && formatting::constant_pattern_in(program, &pattern.value, &[]).is_ok()
                {
                    ready.insert(key, read);
                }
            };
            crate::instance_set::walk_body_calls(body, &mut find_ready);
            for &kept in &direct {
                forwarded_packs::walk_nested_calls(
                    &module.direct_anonymous[kept].statements,
                    &mut find_ready,
                );
            }
            if ready.is_empty() {
                return None;
            }
            let mut body = body.clone();
            let mut typer = Typer::new(program, module, &owners[0], signature, found, diagnostics)
                .report_calls(reports, part);
            fn visit<'a>(
                value: &mut Expr,
                typer: &mut Typer<'a>,
                owners: &'a [crate::Declaration],
                ready: &HashMap<PatternKey, &PendingPattern>,
            ) {
                if let ExprKind::Call {
                    callee,
                    arguments,
                    text: None,
                    ..
                } = &value.kind
                    && let Some(renderer) = formatting::renderer(typer.env.program, callee)
                    && let Some(pattern) =
                        formatting::argument(renderer.signature, arguments, "fmt_str")
                    && let Some(term) = owners.iter().find_map(|owner| {
                        typer
                            .env
                            .program
                            .term_key_at(owner.typing_owner(), pattern.value.at)
                    })
                    && let Some(read) = ready.get(&format_calls::pattern_key(term, arguments))
                {
                    // Eval targets and nested value operands may have different
                    // phases from their enclosing declaration (FMT-9, TST-3).
                    typer.modes.enter_pattern(read.graph, read.value_code);
                    let id = term.owner();
                    let owner = owners
                        .iter()
                        .find(|owner| owner.owner == Some(id))
                        .unwrap_or(&owners[0]);
                    let env = Env {
                        declaration: owner,
                        ..Env::clone(&typer.env)
                    };
                    typer.with_env(env, |typer| {
                        typer.format_arguments(&mut value.kind, &read.sites)
                    });
                }
                let callee = match &mut value.kind {
                    ExprKind::Call { callee, .. } => callee,
                    ExprKind::StaticCallable(callee) => std::sync::Arc::make_mut(callee),
                    _ => return,
                };
                if let Callee::Anonymous(function) = callee {
                    hir::walk_statements_mut(&mut function.body.statements, &mut |value| {
                        visit(value, typer, owners, ready)
                    });
                }
            }
            hir::walk_statements_mut(&mut body.statements, &mut |value| {
                visit(value, &mut typer, owners, &ready)
            });
            // Each distinct reading of a direct body is checked, as each
            // unrolled pass of a body is: a CTRL-12 field loop reads one
            // call with each field's type.
            for kept in direct {
                let mut statements = module.direct_anonymous[kept].statements.clone();
                hir::walk_statements_mut(&mut statements, &mut |value| {
                    visit(value, &mut typer, owners, &ready)
                });
                direct_updates.push((kept, statements));
            }
            Some(body)
        };
        let mut bodies = Vec::new();
        let mut constants = Vec::new();
        let mut defaults = Vec::new();
        let mut expectations = Vec::new();
        for (position, owner) in module.declarations.iter().enumerate() {
            let signature = match &module.details[position] {
                Detail::Callable(signature) => signature.clone(),
                Detail::Struct(read) => Signature::of_struct(read),
                _ => empty.clone(),
            };
            if let Some(body) = &module.bodies[position]
                && let Some(body) = retry(body, std::slice::from_ref(owner), &signature, Part::Body)
            {
                bodies.push((position, body));
            }
            if let Some(value) = &module.constants[position]
                && let Some(body) = retry(
                    &value.clone().into_body(),
                    std::slice::from_ref(owner),
                    &empty,
                    Part::Body,
                )
            {
                constants.push((position, hir::DefaultExpr::from_body(body)));
            }
            for (slot, value) in module.defaults[position].iter().enumerate() {
                if let Some(value) = value
                    && let Some(body) = retry(
                        &value.clone().into_body(),
                        std::slice::from_ref(owner),
                        &signature,
                        Part::Default,
                    )
                {
                    defaults.push((position, slot, hir::DefaultExpr::from_body(body)));
                }
            }
            // FN-20: an `expect` line's condition is read as the body is,
            // and kept apart from it; its conditions are a body's
            // statements here, in the order written.
            if let Some(lines) = module.expectations.get(position)
                && !lines.lines.is_empty()
            {
                let conditions = Body {
                    locals: lines.locals.clone(),
                    statements: lines
                        .lines
                        .iter()
                        .map(|line| hir::Stmt::Expr(line.condition.clone()))
                        .collect(),
                };
                if let Some(body) = retry(
                    &conditions,
                    std::slice::from_ref(owner),
                    &signature,
                    Part::Body,
                ) {
                    expectations.push((position, body));
                }
            }
        }
        let mut tests = Vec::new();
        for (position, test) in module.tests.iter().enumerate() {
            let mut owner = crate::Declaration::stand_in(
                &test.name,
                test.at,
                test.file,
                test.span(),
                Some(test.owner),
                true,
            );
            owner.test_owner = Some(position);
            if let Some(body) = &module.test_bodies[position]
                && let Some(body) = retry(body, std::slice::from_ref(&owner), &empty, Part::Body)
            {
                tests.push((position, body));
            }
        }
        let mut binds = Vec::new();
        for (position, bind) in module.binds.iter().enumerate() {
            let mut owner = crate::Declaration::stand_in(
                "bind",
                bind.at,
                bind.file,
                bind.span(),
                Some(bind.owner),
                bind.test.is_some(),
            );
            owner.test_owner = bind.test;
            if let Some(body) = module.bind_bodies.get(position).and_then(Option::as_ref)
                && let Some(body) = retry(body, std::slice::from_ref(&owner), &empty, Part::Body)
            {
                binds.push((position, body));
            }
        }
        let store_owners = store_stand_ins(&program.body_tree, module);
        let store = match (&module.store_body, store_owners.is_empty()) {
            (Some(body), false) => retry(body, &store_owners, &empty, Part::Body),
            _ => None,
        };
        let run = module.run.as_ref().and_then(|source| {
            let owner = crate::Declaration::stand_in(
                "run",
                source.at,
                source.file,
                source.span(),
                Some(source.owner),
                false,
            );
            let run = module.run_body.as_ref()?;
            let body = Body {
                locals: run.locals.clone(),
                statements: vec![hir::Stmt::Expr(run.call.clone())],
            };
            let mut body = retry(&body, std::slice::from_ref(&owner), &empty, Part::Body)?;
            let hir::Stmt::Expr(call) = body.statements.remove(0) else {
                unreachable!()
            };
            Some(call)
        });
        let module = &mut program.modules[index];
        for (kept, statements) in direct_updates {
            module.direct_anonymous[kept].statements = statements;
        }
        for (position, body) in bodies {
            module.bodies[position] = Some(body);
        }
        for (position, value) in constants {
            module.constants[position] = Some(value);
        }
        for (position, slot, value) in defaults {
            module.defaults[position][slot] = Some(value);
        }
        for (position, body) in expectations {
            let lines = &mut module.expectations[position].lines;
            for (line, statement) in lines.iter_mut().zip(body.statements) {
                if let hir::Stmt::Expr(condition) = statement {
                    line.condition = condition;
                }
            }
        }
        for (position, body) in tests {
            module.test_bodies[position] = Some(body);
        }
        for (position, body) in binds {
            module.bind_bodies[position] = Some(body);
        }
        if let Some(body) = store {
            module.store_body = Some(body);
        }
        if let Some(call) = run {
            module.run_body.as_mut().expect("existing run").call = call;
        }
    }
}

/// FN-7: index each reading of a direct anonymous call by its call site.
pub(crate) fn direct_index(module: &crate::Module) -> HashMap<Location, Vec<usize>> {
    let mut direct_at: HashMap<Location, Vec<usize>> = HashMap::new();
    for (kept, function) in module.direct_anonymous.iter().enumerate() {
        direct_at.entry(function.at).or_default().push(kept);
    }
    direct_at
}

/// FN-7, TIME-12: visit the separately kept bodies reached from this
/// reading of the enclosing body and its conditions (FN-20).
pub(crate) fn walk_direct_calls(
    module: &crate::Module,
    direct_at: &HashMap<Location, Vec<usize>>,
    body: &Body,
    lines: Option<&hir::Expectations>,
    visit: &mut dyn FnMut(&hir::Expr),
) {
    if direct_at.is_empty() {
        return;
    }
    let mut read = |body: &Body| {
        for kept in direct_bodies(module, direct_at, &body.statements) {
            crate::instance_set::walk_nested_calls(
                &module.direct_anonymous[kept].statements,
                visit,
            );
        }
    };
    read(body);
    if let Some(lines) = lines {
        read(&lines.as_body());
    }
}

/// FMT-4, FN-10: the positions in `Module::direct_anonymous` of the kept
/// bodies of the anonymous functions `statements` invokes directly, and
/// of those their bodies invoke in turn. Each location is expanded once,
/// with all its readings, so the work is linear in the readings.
fn direct_bodies(
    module: &crate::Module,
    direct_at: &HashMap<Location, Vec<usize>>,
    statements: &[hir::Stmt],
) -> Vec<usize> {
    fn reach(
        direct_at: &HashMap<Location, Vec<usize>>,
        statements: &[hir::Stmt],
        expanded: &mut HashSet<Location>,
        found: &mut Vec<usize>,
    ) {
        forwarded_packs::walk_nested_calls(statements, &mut |value| {
            if let ExprKind::Call {
                callee:
                    Callee::Unread
                    | Callee::UnreadWithConnection
                    | Callee::UnreadWithoutResult
                    | Callee::DeferredPackCall,
                ..
            } = &value.kind
                && let Some(readings) = direct_at.get(&value.at)
                && expanded.insert(value.at)
            {
                // A position belongs to one location, so none repeats.
                found.extend(readings);
            }
        });
    }
    let mut found = Vec::new();
    if direct_at.is_empty() {
        return found;
    }
    let mut expanded = HashSet::new();
    reach(direct_at, statements, &mut expanded, &mut found);
    // `found` grows as it is read: each body adds those it invokes.
    let mut next = 0;
    while let Some(&kept) = found.get(next) {
        reach(
            direct_at,
            &module.direct_anonymous[kept].statements,
            &mut expanded,
            &mut found,
        );
        next += 1;
    }
    found
}

/// A temporary declaration covers the full span of its owner.
fn stand_in(
    tree: &BodyStore,
    name: &str,
    at: Location,
    file: usize,
    owner: OwnerId,
    test_only: bool,
) -> Declaration {
    Declaration::stand_in(
        name,
        at,
        file,
        tree.owner(owner).span(),
        Some(owner),
        test_only,
    )
}

/// The stand-ins an application's store statements are read under, one
/// for each statement, in order (UNIT-14).
///
/// Each statement is an owner of its own, with its own site index, so
/// each is read under its own owner, and a statement's written nodes
/// are found in that statement (#1469). The
/// statements still share one block: one reader, one flow.
fn store_stand_ins(tree: &BodyStore, module: &Module) -> Vec<Declaration> {
    module
        .store
        .iter()
        .map(|statement| {
            stand_in(
                tree,
                "store",
                statement.at,
                statement.file,
                statement.owner,
                false,
            )
        })
        .collect()
}

impl<'a> Typer<'a> {
    fn new(
        program: &'a Program,
        module: &'a Module,
        declaration: &'a Declaration,
        signature: &'a Signature,
        tables: Tables<'a>,
        diagnostics: &'a mut Diagnostics,
    ) -> Typer<'a> {
        let mut typer = Self::bare(program, module, declaration, signature, tables, diagnostics);
        typer.prepare_body();
        typer
    }

    /// Records resolved non-generic body written types so `Module::written`
    /// is updated after typing the module.
    fn record_resolved_written(mut self, target: &'a RefCell<ResolvedWritten>) -> Self {
        self.results.collect_written(Some(target));
        self
    }

    /// Keeps the checked bodies of directly invoked anonymous functions
    /// so the cycle check can read their calls (UNIT-8).
    fn record_direct_anonymous(mut self, target: &'a RefCell<Vec<DirectAnonymous>>) -> Self {
        self.results.collect_direct_bodies(target);
        self
    }

    fn body_at_phase(mut self, phase: Option<Phase>) -> Option<hir::Body> {
        match phase {
            Some(Phase::Graph) => self.graph().0,
            Some(Phase::Node)
                if crate::phases::is_source(self.env.program, self.env.declaration) =>
            {
                self.source()
            }
            Some(Phase::Node) => self.node_body(),
            _ => self.body(),
        }
    }
}
