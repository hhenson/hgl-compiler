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
//! type and no report: configuration given to `!`, `&&` or `||`, and a
//! conversion written with a type's name, `str(value)`. A type that is
//! not known is reported once, where
//! it was found, and never again where it is used (ERR-9).

use std::borrow::Cow;
use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Diagnostics, Location};
use hgl_parser::{HasSpan, SyntaxNode, SyntaxToken};
use hgl_source::FileId;

use crate::hir::{self, Expr, Hook, Local, LocalId, ValueCategory};
use crate::program::{
    Binding, Declaration, DeclarationKind, DirectAnonymous, LocalKind, Module, OperatorRef, Phase,
    Program, Role,
};
use crate::types::{Argument, CallArguments, Detail, Scalar, Signature, Type};
use anonymous::{Anonymous, ImmediateBindings};
use control::label;
use dependent_packs::MemberFault;
use endpoints::endpoint_argument;

pub(crate) use candidates::{Selecting, select_in_instance};
pub(crate) use constants::{ParameterDefaultRead, generic_default, reread_parameter_default};
pub(crate) use control::check_instance_switch_labels;
pub(crate) use lifting::record;

// The bodies of anonymous functions and their direct calls (FN-7, FN-14).
mod anonymous;
pub(crate) use anonymous::remap_locals;
// Arguments given to parameters or fields, and a struct's construction (EXPR-2, TYPE-5).
mod arguments;
// What every call is held to once it is built (FN-1, FN-9, FN-15, TIME-8).
mod call_checks;
pub(crate) use call_checks::fixed_expression;
// A call by name: of a value function, a form, or an enum's member (FN-4, EXPR-2).
mod callback_phases;
mod calls;
mod candidate_contracts;
pub(crate) use candidate_contracts::check_candidate_contracts;
// The candidate of an operator a call selects (GEN-5).
mod candidates;
// Capabilities, and the uses of one that reject (TIME-8).
mod capabilities;
// The read of a collection's child, and the endpoint a child is (TIME-1).
mod children;
// The values a body reads as compile-time constants (UNIT-8, UNIT-13, GEN-8).
mod collection_constants;
mod constants;
// Blocks, `if`, `while`, `for` and `switch` (CTRL-5, CTRL-10 to CTRL-15).
mod braces;
mod callback_evidence;
mod control;
// A delta as a type of its own: its properties and its construction (TYPE-16).
mod deltas;
mod dependent_packs;
pub(crate) use dependent_packs::PackTypes;
// The endpoint operations and an `endpoint<T>` parameter's argument (TIME-9).
mod endpoints;
pub(crate) use endpoints::node_endpoint_reads;
// A test's block, `assert`, `eval` and traces; a run statement and the store (TST-3, RUN-1).
mod evals;
// An expression, typed: literals, names, tuples and sequences (EXPR-3, EXPR-9).
mod expressions;
// What a place expects of a value, and the values that fit it (EXPR-5, TYPE-14).
mod fit;
mod format_calls;
// The form a result takes from its place, and a `T?` read where a T is expected (ERR-12, ERR-15).
mod forms;
mod forwarded_packs;
pub(crate) use forwarded_packs::{
    ForwardingInstance, defer_pack_branch_reports, has_forwarded_calls,
};
mod function_arguments;
// Fits destinations whose graph values become known only in an instance (GEN-7).
mod graph_instance;
pub(crate) use graph_instance::{GraphDestinations, GraphReturnCheck};
// What a call's generic parameters stand for (GEN-2, GEN-8, GEN-12).
mod inference;
// Materializing concrete callable and operator-candidate `instantiate` requests (GEN-8).
mod instantiations;
pub(crate) use instantiations::materialize as materialize_instantiations;
// What a value is in a graph: a connection or an ordinary value (FN-3, FN-6).
mod law_calls;
mod lifting;
// `base.member`, `.member` and `base[index]` (TYPE-7, EXPR-7, ERR-6).
mod members;
pub(crate) use members::has_dependent_index;
// A node's body and a source's: hooks, headers, admission (FN-2, TIME-3).
mod node;
// Omitted configuration defaults in selected operator calls (GEN-6, UNIT-8).
mod operator_defaults;
pub(crate) use operator_defaults::{
    fit_operator_default, fit_required_configuration, operator_default_answers,
};
// A call of an operator: its requested output, arguments and candidates (GEN-5, GEN-6).
mod operators;
// `requires`, and what a generic body may call by it (GEN-3, GEN-7, GEN-16).
mod provisional_types;
mod quantifiers;
mod requirements;
pub(crate) use requirements::{bounded_instance_key, check_requirement_operands};
// The result forms, the parts of a result and of an error, and `capture` (ERR-2 to ERR-7).
mod results;
// The sizes a struct application or a call gives a list or a window (TYPE-10, TYPE-11).
mod sizes;
// A function's body and its statements: `let`, `var`, assignment, `return` (FN-7, EXPR-3).
mod statements;
// `-`, `!` and the operators with two operands, as calls of core's (NUM-1, EXPR-6).
mod symbols;
mod type_queries;
pub(crate) use type_queries::{query_type, resolve_declared_type_queries};

/// Walk calls and constructions in a body, including static references
/// and the independently scoped bodies of anonymous functions.
pub(crate) fn walk_body_calls(body: &hir::Body, visit: &mut dyn FnMut(&hir::Expr)) {
    forwarded_packs::walk_nested_calls(&body.statements, &mut |value| {
        if requirements::called_or_referenced(value).is_some()
            || matches!(value.kind, hir::ExprKind::Construct { .. })
        {
            visit(value);
        }
    });
}
/// Types the bodies of the program, filling in [`Module::bodies`].
pub(crate) fn check(
    program: &mut Program,
    diagnostics: &mut Diagnostics,
) -> crate::store_keys::KeyUses {
    program.instance_sites = program.modules.iter().map(InstanceSites::new).collect();
    // The signature of what has none: a test, a run statement, a
    // constant.
    let empty = Signature {
        generics: Vec::new(),
        parameters: Vec::new(),
        result: None,
        reference: false,
    };
    // UNIT-13: the value each constant is written with, read as a value
    // of the constant's type with no parameter in scope. Every module's
    // are read before any body, which may read one as a `switch` label
    // does (CTRL-6: "compared by resolved value").
    for index in 0..program.modules.len() {
        let module = &program.modules[index];
        let (bindings, written, calls) = tables(module);
        let selecting = RefCell::new(Vec::new());
        let direct = RefCell::new(Vec::new());
        let resolved_written = RefCell::new(Vec::new());
        let found = Tables {
            bindings: &bindings,
            written: &written,
            calls: &calls,
            selecting: &selecting,
        };
        let constants = module
            .declarations
            .iter()
            .enumerate()
            .map(|(position, declaration)| {
                let Some(Detail::Constant(ty)) = module.details.get(position) else {
                    return None;
                };
                Typer::new(program, module, declaration, &empty, found, diagnostics)
                    .record_resolved_written(&resolved_written)
                    .record_direct_anonymous(&direct)
                    .constant(ty)
                    .map(|constant| {
                        let mut body = constant.into_body();
                        lifting::record(program, &mut body, false);
                        hir::DefaultExpr::from_body(body)
                    })
            })
            .collect();
        apply_resolved_written(&mut program.modules[index], resolved_written.into_inner());
        program.modules[index].constants = constants;
        program.modules[index].direct_anonymous = direct.into_inner();
    }
    for index in 0..program.modules.len() {
        let module = &program.modules[index];
        let (bindings, written, calls) = tables(module);
        let selecting = RefCell::new(Vec::new());
        let direct = RefCell::new(Vec::new());
        let resolved_written = RefCell::new(Vec::new());
        let found = Tables {
            bindings: &bindings,
            written: &written,
            calls: &calls,
            selecting: &selecting,
        };
        let mut bodies = Vec::with_capacity(module.declarations.len());
        // The calls each body selects for each instance, by the
        // declaration whose body it is.
        let mut selected = Vec::with_capacity(module.declarations.len());
        let mut graph_return_checks = Vec::with_capacity(module.declarations.len());
        let mut deferred_type_fits = Vec::new();
        let mut callback_phase_bodies = Vec::new();
        let mut generic_field_loops = Vec::new();
        let mut deferred_list_sizes = Vec::new();
        let mut inferred_key_exprs: HashMap<(usize, usize), Vec<Location>> = HashMap::new();
        for (position, declaration) in module.declarations.iter().enumerate() {
            {
                let of_struct;
                let header_signature = match module.details.get(position) {
                    Some(Detail::Callable(signature)) => signature,
                    Some(Detail::Struct(read)) => {
                        of_struct = Signature::of_struct(read);
                        &of_struct
                    }
                    _ => &empty,
                };
                let mut header = Typer::bare(
                    program,
                    module,
                    declaration,
                    header_signature,
                    found,
                    diagnostics,
                );
                header.bound = header.bindings();
                header.check_declaration_size_expressions();
            }
            let mut check_return = None;
            let deferred_fit = Cell::new(false);
            let generic_field_loop = Cell::new(false);
            let body_inferred_keys = RefCell::new(Vec::new());
            let body = match (&declaration.kind, module.details.get(position)) {
                // FN-1: a `const fn`. GEN-4: "an `impl const fn` a value
                // candidate", whose body is a value function's.
                (
                    DeclarationKind::Function(Role::Value)
                    | DeclarationKind::Implementation(Role::Value, _),
                    Some(Detail::Callable(signature)),
                ) => {
                    let mut typer =
                        Typer::new(program, module, declaration, signature, found, diagnostics)
                            .record_direct_anonymous(&direct);
                    typer.deferred_type_fit = Some(&deferred_fit);
                    typer.generic_field_loop = Some(&generic_field_loop);
                    if signature.generics.is_empty() {
                        typer = typer.record_resolved_written(&resolved_written);
                    } else {
                        typer.inferred_key_exprs = Some(&body_inferred_keys);
                    }
                    typer.body()
                }
                // FN-2: a node, whose hooks are read as value code
                // (FN-3: "In a hook a temporal parameter is a value of
                // its declared type, read as in a value function"). A
                // source is a node of another shape (SOURCE-1), which
                // the phase pass holds it to.
                (
                    DeclarationKind::Function(Role::Temporal)
                    | DeclarationKind::Implementation(Role::Temporal, _),
                    Some(Detail::Callable(signature)),
                ) if module.phases.get(position) == Some(&Some(Phase::Node)) => {
                    let mut typer =
                        Typer::new(program, module, declaration, signature, found, diagnostics)
                            .record_direct_anonymous(&direct);
                    typer.deferred_type_fit = Some(&deferred_fit);
                    typer.generic_field_loop = Some(&generic_field_loop);
                    if signature.generics.is_empty() {
                        typer = typer.record_resolved_written(&resolved_written);
                    } else {
                        typer.inferred_key_exprs = Some(&body_inferred_keys);
                    }
                    if crate::phases::is_source(declaration) {
                        typer.source()
                    } else {
                        typer.node()
                    }
                }
                // FN-2: a graph, whose body describes composition.
                (
                    DeclarationKind::Function(Role::Temporal)
                    | DeclarationKind::Implementation(Role::Temporal, _),
                    Some(Detail::Callable(signature)),
                ) if module.phases.get(position) == Some(&Some(Phase::Graph)) => {
                    let mut typer =
                        Typer::new(program, module, declaration, signature, found, diagnostics)
                            .record_direct_anonymous(&direct);
                    typer.deferred_type_fit = Some(&deferred_fit);
                    typer.generic_field_loop = Some(&generic_field_loop);
                    if signature.generics.is_empty() {
                        typer = typer.record_resolved_written(&resolved_written);
                    } else {
                        typer.inferred_key_exprs = Some(&body_inferred_keys);
                    }
                    let reported = typer.diagnostics.len();
                    let (body, pending) = typer.graph();
                    if typer.unsettled_callback_pair {
                        callback_phase_bodies.push((index, position));
                        typer.check_open_pair_reports(found, reported);
                    }
                    if typer.unsettled_list_size {
                        deferred_list_sizes.push((index, position));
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
                        _ => &empty,
                    };
                    let typer =
                        Typer::new(program, module, declaration, signature, found, diagnostics);
                    if declaration.kind == DeclarationKind::Operator {
                        typer.property_identities();
                    }
                    None
                }
            };
            if generic_field_loop.get() {
                generic_field_loops.push((index, position));
            }
            if deferred_fit.get() {
                deferred_type_fits.push((index, position));
            }
            let body_keys = body_inferred_keys.into_inner();
            if !body_keys.is_empty() {
                inferred_key_exprs.insert((index, position), body_keys);
            }
            let mut calls = selecting.take();
            if let Some(body) = &body {
                candidates::record_tag_tests(body, &mut calls);
            }
            bodies.push(body);
            selected.push(calls);
            graph_return_checks.push(check_return);
        }
        for (file_index, node) in &module.instantiations {
            let file = module.files[*file_index].file;
            let stand_in = Declaration::stand_in(
                "instantiate",
                Location::new(file, node.span()),
                *file_index,
                node,
                false,
            );
            let mut header = Typer::bare(program, module, &stand_in, &empty, found, diagnostics);
            header.check_declaration_size_expressions();
        }
        // TST-3: "A test is a composition-phase block with assertions."
        // It is no declaration: it has a name, and neither a parameter
        // nor a result, so it is read as a graph of that name with an
        // empty signature.
        let mut test_bodies = Vec::with_capacity(module.tests.len());
        for (owner, test) in module.tests.iter().enumerate() {
            let mut stand_in =
                Declaration::stand_in(&test.name, test.at, test.file, &test.syntax, true);
            stand_in.test_owner = Some(owner);
            let body = Typer::new(program, module, &stand_in, &empty, found, diagnostics)
                .record_resolved_written(&resolved_written)
                .test(test.integration);
            test_bodies.push(body);
        }
        // UNIT-14: the statements an application sets its run's store
        // with are no declaration either. They are read together, as
        // the statements of one block are.
        let mut store_body = module.store.first().and_then(|first| {
            let stand_in =
                Declaration::stand_in("store", first.at, first.file, &first.syntax, false);
            Typer::new(program, module, &stand_in, &empty, found, diagnostics)
                .record_resolved_written(&resolved_written)
                .store(&module.store)
        });
        // RUN-1, RUN-6: an application's run statement reads the
        // run configuration injected in the statements before it.
        let mut run_body = module.run.as_ref().and_then(|run| {
            let stand_in = Declaration::stand_in("run", run.at, run.file, &run.syntax, false);
            Typer::new(program, module, &stand_in, &empty, found, diagnostics)
                .record_resolved_written(&resolved_written)
                .run_statement(store_body.as_ref())
        });
        // UNIT-8: "Defaults remain required-constant/cold expressions
        // checked against the expected type. Any parameter but a pack
        // may have one: a value function's, const configuration, or a
        // temporal input." Each is read as a value of its parameter's
        // type, whatever its declaration is: a function, a candidate,
        // an operator, or the contract of a native one.
        let mut defaults = Vec::with_capacity(module.declarations.len());
        selecting.borrow_mut().clear();
        for (position, declaration) in module.declarations.iter().enumerate() {
            if !module.paired_default_names.is_empty() {
                constants::check_default_names(program, module, position, found, diagnostics);
            }
            let read = match module.details.get(position) {
                Some(Detail::Callable(signature))
                    if signature
                        .parameters
                        .iter()
                        .any(|parameter| parameter.has_default) =>
                {
                    let mut typer =
                        Typer::new(program, module, declaration, signature, found, diagnostics)
                            .record_direct_anonymous(&direct);
                    if signature.generics.is_empty() {
                        typer = typer.record_resolved_written(&resolved_written);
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
                            .record_direct_anonymous(&direct);
                    if signature.generics.is_empty() {
                        typer = typer.record_resolved_written(&resolved_written);
                    }
                    typer.field_defaults(read)
                }
                Some(Detail::Struct(read)) => vec![None; read.fields.len()],
                _ => Vec::new(),
            };
            defaults.push(read);
            let calls = selecting.take();
            if declaration.kind == DeclarationKind::Operator {
                // The operator has no body. Its inherited defaults use
                // this table when specialized in that scope (UNIT-7).
                selected[position].extend(calls);
            }
        }
        // What each expression is and which calls are lifted (FN-3,
        // FN-6), written on what was read for the stages after this
        // one. Only a graph's body composes.
        for (position, body) in bodies.iter_mut().enumerate() {
            if let Some(body) = body {
                let graph = module.phases.get(position) == Some(&Some(Phase::Graph));
                lifting::record(program, body, graph);
            }
        }
        for body in test_bodies
            .iter_mut()
            .chain(std::iter::once(&mut store_body))
            .flatten()
        {
            lifting::record(program, body, false);
        }
        if let Some(run) = &mut run_body {
            lifting::record_run(program, run);
        }
        for slot in defaults.iter_mut().flatten() {
            if let Some(default) = slot.take() {
                let mut body = default.into_body();
                lifting::record(program, &mut body, false);
                *slot = Some(hir::DefaultExpr::from_body(body));
            }
        }
        apply_resolved_written(&mut program.modules[index], resolved_written.into_inner());
        program.modules[index].bodies = bodies;
        program.modules[index].test_bodies = test_bodies;
        program.modules[index].run_body = run_body;
        program.modules[index].store_body = store_body;
        program.modules[index].defaults = defaults;
        program.modules[index].selecting = selected;
        program.modules[index]
            .direct_anonymous
            .extend(direct.into_inner());
        program.modules[index].graph_return_checks = graph_return_checks;
        program.generic_field_loops.extend(generic_field_loops);
        program.deferred_type_fits.extend(deferred_type_fits);
        program.callback_phase_bodies.extend(callback_phase_bodies);
        program.deferred_list_sizes.extend(deferred_list_sizes);
        program.inferred_key_exprs.extend(inferred_key_exprs);
    }
    // GEN-3: a `requires` not told where a call passes on a generic
    // parameter of its own is told where each call gives that one.
    operators::inherit_configuration_defaults(program);
    format_calls::retry_module_patterns(program, diagnostics);
    (
        program.const_demands,
        program.runtime_store_keys,
        program.generic_store_bodies,
        program.changing_store_slots,
    ) = crate::const_inputs::demands(program);
    let source = requirements::independent_source_bodies(program);
    let mut instance_calls = operator_defaults::check(program, &source, diagnostics);
    let mut store_keys = crate::store_keys::KeyUses::default();
    forwarded_packs::check_instances(
        program,
        &mut instance_calls,
        &source,
        &mut store_keys,
        diagnostics,
    );
    requirements::instances_hold(
        program,
        instance_calls,
        &source,
        &mut store_keys,
        diagnostics,
    );
    // TYPE-10, TYPE-11: the sizes each struct application written in a
    // type gives the struct's lists and windows.
    sizes::applied_sizes(program, diagnostics);
    store_keys
}

/// Non-generic body written types whose deferred `type(...)` arguments
/// resolved during body typing, indexed by `(FileId, start_offset)`.
type ResolvedWritten = Vec<((FileId, u32), Type)>;

/// Applies body-level resolved `type(...)` annotations back to `module.written`
/// for non-generic declarations, tests, constants, and defaults so later passes
/// such as `sizes::applied_sizes` see concrete constant arguments (TYPE-18).
fn apply_resolved_written(module: &mut Module, resolved: ResolvedWritten) {
    if resolved.is_empty() {
        return;
    }
    let mut latest: HashMap<(FileId, u32), Type> = HashMap::new();
    for (key, ty) in resolved {
        latest.insert(key, ty);
    }
    for entry in &mut module.written {
        if let Some(ty) = latest.get(&(entry.at.file, entry.at.span.start)) {
            entry.ty = ty.clone();
        }
    }
}

/// What the earlier passes found of `module`, by where each is written:
/// what each name resolved to, what each written type means, and the
/// generic arguments each call writes ([`Tables`]).
#[allow(clippy::type_complexity)]
fn tables(
    module: &Module,
) -> (
    HashMap<(FileId, u32), &Binding>,
    HashMap<(FileId, u32), &Type>,
    HashMap<(FileId, u32), &CallArguments>,
) {
    let bindings = module
        .uses
        .iter()
        .map(|used| ((used.at.file, used.at.span.start), &used.binding))
        .collect();
    let written = module
        .written
        .iter()
        .map(|written| ((written.at.file, written.at.span.start), &written.ty))
        .collect();
    let calls = module
        .call_arguments
        .iter()
        .map(|call| ((call.at.file, call.at.span.start), call))
        .collect();
    (bindings, written, calls)
}

/// Positions of the lexical records an instance can revisit (GEN-7).
/// A reread uses the declaration's range instead of rebuilding the
/// enclosing module's lookup tables for every concrete configuration.
#[derive(Debug, Clone)]
pub(crate) struct InstanceSites {
    bindings: Vec<Site>,
    written: Vec<Site>,
    calls: Vec<Site>,
}

type Site = ((FileId, u32), usize);
type GuardedPackFaults = HashMap<(FileId, u32), (Location, MemberFault)>;

impl InstanceSites {
    fn new(module: &Module) -> Self {
        Self {
            bindings: index_sites(module.uses.iter().map(|used| used.at)),
            written: index_sites(module.written.iter().map(|written| written.at)),
            calls: index_sites(module.call_arguments.iter().map(|call| call.at)),
        }
    }
}

fn index_sites(locations: impl Iterator<Item = Location>) -> Vec<Site> {
    let mut sites: Vec<_> = locations
        .enumerate()
        .map(|(index, at)| ((at.file, at.span.start), index))
        .collect();
    sites.sort_unstable();
    sites
}

fn sites_in<'a>(sites: &'a [Site], declaration: &Declaration) -> &'a [Site] {
    let file = declaration.at.file;
    let span = declaration.syntax.span();
    let start = sites.partition_point(|(position, _)| *position < (file, span.start));
    let end = sites.partition_point(|(position, _)| *position < (file, span.end));
    &sites[start..end]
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
) -> Option<(hir::Body, Vec<Location>)> {
    let owner = &program.modules[module];
    let declared = &owner.declarations[declaration];
    let fallback;
    let sites = if let Some(sites) = program.instance_sites.get(module) {
        sites
    } else {
        fallback = InstanceSites::new(owner);
        &fallback
    };
    let bindings = sites_in(&sites.bindings, declared)
        .iter()
        .map(|&(at, index)| (at, &owner.uses[index].binding))
        .collect();
    let absent: Vec<_> = map
        .iter()
        .filter_map(|(at, argument)| matches!(argument, Argument::NoResult).then_some(*at))
        .collect();
    let needs_absent_type = |ty: &Type| {
        !absent.is_empty()
            && ty.any_part(
                &|part| matches!(part, Type::Parameter { at, .. } if absent.contains(at)),
                &|_| false,
            )
    };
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
        crate::syntax::pack_key_branches(&declared.syntax)
            .map(|branch| branch.span())
            .collect()
    };
    let mut guarded_pack_faults = HashMap::new();
    let mut project_written = |key, at: Location, ty: &Type| {
        if branches
            .iter()
            .any(|branch| branch.start <= at.span.start && at.span.end <= branch.end)
            && let Err(fault) = pack_types.project(ty, map)
        {
            guarded_pack_faults.entry(key).or_insert((at, fault));
            return Type::Unknown;
        }
        project(ty)
    };
    let mut absent_type_uses = HashMap::new();
    let projected: Vec<_> = sites_in(&sites.written, declared)
        .iter()
        .map(|&(key, index)| {
            let written = &owner.written[index];
            if needs_absent_type(&written.ty) {
                absent_type_uses.insert(key, written.at);
            }
            (key, project_written(key, written.at, &written.ty))
        })
        .collect();
    let written = projected.iter().map(|(at, ty)| (*at, ty)).collect();
    let projected_calls: Vec<_> = sites_in(&sites.calls, declared)
        .iter()
        .map(|&(at_key, index)| {
            let call = &owner.call_arguments[index];
            let arguments = call
                .arguments
                .iter()
                .map(|(at, argument)| {
                    let argument = match argument {
                        // GEN-1: a bare argument can forward the absence
                        // to another result-only parameter. The receiving
                        // signature checks which slots admit it.
                        Argument::Type(Type::Parameter { at, .. }) if absent.contains(at) => {
                            Argument::NoResult
                        }
                        Argument::Type(ty) => {
                            if needs_absent_type(ty) {
                                absent_type_uses.entry(at_key).or_insert(*at);
                            }
                            Argument::Type(project_written(at_key, *at, ty))
                        }
                        crate::Argument::Constant(_) => crate::instance::placed(argument, map),
                        crate::Argument::NoResult => crate::Argument::NoResult,
                    };
                    (*at, argument)
                })
                .collect();
            (
                at_key,
                CallArguments {
                    at: call.at,
                    arguments,
                },
            )
        })
        .collect();
    let calls = projected_calls
        .iter()
        .map(|(at, call)| (*at, call))
        .collect();
    let selecting = RefCell::new(Vec::new());
    let found = Tables {
        bindings: &bindings,
        written: &written,
        calls: &calls,
        selecting: &selecting,
    };
    let mut typer = Typer::with_test_candidates(
        program,
        owner,
        declared,
        &reading,
        found,
        diagnostics,
        inputs.test_candidates,
    );
    typer.absent_type_uses = Some(&absent_type_uses);
    typer.guarded_pack_faults = Some(&guarded_pack_faults);
    typer.instance = map
        .iter()
        .map(|(at, argument)| (*at, (*argument).clone()))
        .collect();
    typer.const_inputs = inputs
        .constants
        .iter()
        .filter_map(|input| {
            Some((
                signature.parameters.get(input.slot)?.at,
                input.value.clone(),
            ))
        })
        .collect();
    typer.pack_inputs = inputs.pack_inputs.map(|values| PackInputs {
        values,
        types: &pack_types,
    });
    typer.pack_functions = inputs.functions.to_vec();
    let selected = RefCell::new(Vec::new());
    typer.selected_pack_branches = Some(&selected);
    // FN-17, GEN-17: a concrete pack may reveal a pair that the source
    // reading could not visit. Use this instance's actual callback bindings.
    let body =
        if owner.phases[declaration] == Some(Phase::Graph) && typer.mark_open_instance_captures() {
            let before = typer.diagnostics.len();
            let (body, _) = typer.graph();
            if typer.unsettled_callback_pair {
                typer.check_open_pair_reports(found, before);
                // Keep selected pack arms from the same reading as the returned body.
                selected.borrow_mut().clear();
                typer.independent_callback_body(found)
            } else {
                body
            }
        } else {
            typer.body_at_phase(owner.phases[declaration])
        }?;
    Some((body, selected.into_inner()))
}

/// GEN-1: a written argument needs a type unless it takes a whole result.
fn absent_type_argument(at: Location) -> hgl_diagnostics::Diagnostic {
    crate::error(
        hgl_diagnostics::Category::Type,
        crate::codes::TYPE_MISMATCH,
        at,
        "this requires a type, but its generic parameter has no result".to_string(),
        "GEN-1",
    )
}

/// Read the body as declared, leaving provisional call results unknown.
/// Any calls still concrete in this reading have independent input types.
fn independent_source_body(
    program: &Program,
    module: &Module,
    position: usize,
    unsettled: &HashSet<Location>,
) -> Option<hir::Body> {
    let Detail::Callable(signature) = &module.details[position] else {
        return None;
    };
    let (bindings, written, calls) = tables(module);
    let mut diagnostics = Diagnostics::new();
    let selecting = RefCell::new(Vec::new());
    let mut typer = Typer::new(
        program,
        module,
        &module.declarations[position],
        signature,
        Tables {
            bindings: &bindings,
            written: &written,
            calls: &calls,
            selecting: &selecting,
        },
        &mut diagnostics,
    );
    typer.unsettled_results = Some(unsettled);
    typer.body_at_phase(module.phases[position])
}

/// The call an eval or a run statement takes (TST-5, RUN-1).
#[derive(Clone)]
struct Called<'a> {
    /// The name of what is called.
    name: SyntaxToken,
    /// The call's argument list.
    arguments: SyntaxNode,
    /// The generic arguments it writes after the name, when it writes
    /// them (GEN-8).
    generics: Option<&'a CallArguments>,
}

/// What a finished call selected, looked up once for the checks
/// `finished_call` runs ([`Callee::declaration`]).
struct Selected<'e> {
    /// The position of the function's or the candidate's module in
    /// `Program::modules`.
    module: usize,
    /// Its position in that module's `declarations`.
    declaration: usize,
    /// What each of its generic parameters stands for at the call.
    generics: &'e [crate::types::Argument],
    /// Its signature; `None` where what was read of it is none.
    signature: Option<&'e Signature>,
    /// The call's arguments, each with the parameter it is given to.
    arguments: &'e [hir::Argument],
}

/// What the earlier passes found of a module, each by the file and
/// offset it is written at. It holds references only, so it is copied
/// to each `Typer` (`Copy`).
#[derive(Clone, Copy)]
struct Tables<'a> {
    /// What each name resolved to (UNIT-10).
    bindings: &'a HashMap<(FileId, u32), &'a Binding>,
    /// What each written type means.
    written: &'a HashMap<(FileId, u32), &'a Type>,
    /// The generic arguments each call writes (GEN-8).
    calls: &'a HashMap<(FileId, u32), &'a CallArguments>,
    /// Where each call is put whose candidate a generic parameter of the
    /// declaration being read selects, for each instance to select
    /// ([`candidates::Selecting`]). A `RefCell` lets a reader that holds
    /// the tables by a shared reference add to it.
    selecting: &'a RefCell<Vec<Selecting>>,
}

/// Reads one value function.
struct Typer<'a> {
    program: &'a Program,
    /// The module the function is declared in.
    module: &'a Module,
    /// The file the function is written in.
    file: FileId,
    declaration: &'a Declaration,
    signature: &'a Signature,
    /// Absent while reading the enclosing declaration itself.
    anonymous: Option<Anonymous>,
    /// Known immutable graph bindings needed by direct anonymous calls.
    /// Initialized only for a graph that writes such a call.
    graph_immediate_values: OnceCell<Option<ImmediateBindings>>,
    bindings: &'a HashMap<(FileId, u32), &'a Binding>,
    written: &'a HashMap<(FileId, u32), &'a Type>,
    /// Locations where the instance has no type for a written generic.
    absent_type_uses: Option<&'a HashMap<(FileId, u32), Location>>,
    /// Written pack lookups reported only when their guard selects them (CTRL-16).
    guarded_pack_faults: Option<&'a GuardedPackFaults>,
    /// The committed pack branches a concrete body actually read (CTRL-16).
    selected_pack_branches: Option<&'a RefCell<Vec<Location>>>,
    /// The generic arguments each call writes, by where its callee
    /// starts (GEN-8).
    calls: &'a HashMap<(FileId, u32), &'a CallArguments>,
    /// The parameters and locals found so far.
    locals: Vec<Local>,
    /// Operand categories learned while probing one pair's arguments.
    pair_phases: Option<calls::PairPhases>,
    /// An open callback can change a committed named-pair selection (FN-4).
    unsettled_callback_pair: bool,
    /// A local size needs the concrete graph body to decide its category.
    unsettled_list_size: bool,
    /// Hypothetical capture categories used only to check an open graph declaration.
    callback_captures: Vec<ValueCategory>,
    /// Nesting depth of `anonymous_pair_category` role probes; lets nested
    /// pair calls skip redundant committed reads during a tentative probe (FN-4).
    probing_pair_role: u32,
    /// Set during a tentative role probe when a short-circuited inner pair
    /// selected its temporal definition; rolled back with [`Mark`].
    probe_saw_temporal: bool,
    /// Call results unavailable when reading a body for independent calls.
    unsettled_results: Option<&'a HashSet<Location>>,
    /// The local each declaration is, by where its name is declared.
    declared: HashMap<Location, LocalId>,
    /// For each local, whether every path to here has given it a value
    /// (EXPR-3).
    assigned: Vec<bool>,
    /// How many more expressions of the construct being read may be
    /// read a second time: see [`REREADS`].
    rereads: u32,
    /// How many expressions are being read around what is read now. A
    /// statement read where there is none is read once, and is a
    /// construct of its own ([`Typer::begin_construct`]).
    expressing: u32,
    /// Where the construct being read is written, for the report of a
    /// spent allowance.
    construct: Location,
    /// True once the construct's allowance has been spent and reported.
    spent: bool,
    /// True when every path to here has returned from the function
    /// (CTRL-5).
    returned: bool,
    /// True once a statement this pass does not read has been met: it
    /// may return, so the function is not said to end with no value.
    unsure: bool,
    /// True while a graph's body is read: composition, where a
    /// temporal parameter is a connection and no payload is read
    /// (FN-3).
    graph: bool,
    /// Inside a branch of an `if` whose condition is a connection, how
    /// many locals there were where the nearest such `if` began: a
    /// `var` before that is declared outside it (CTRL-14).
    temporal: Option<usize>,
    /// True once a `return` with a value stands in a branch selected at
    /// runtime: the graph's result is then the continuation's where the
    /// branch is not selected, so every path returns (CTRL-14).
    must_return: bool,
    /// For a switch or a conditional whose tail would return on every
    /// path, the switches whose enum coverage must still be proved
    /// (CTRL-6, CTRL-14).
    returning_tails: HashMap<Location, Vec<Location>>,
    /// Inside a composition loop that makes one child for each member,
    /// how many locals there were where the outermost such loop began:
    /// a `var` before that is declared outside it (CTRL-15).
    dynamic: Option<usize>,
    /// Names of active graph range passes with constant bounds (CTRL-16).
    unrolled_range_bindings: Vec<LocalId>,
    /// The hook of a node being read; `None` in a value function, and
    /// between a node's hooks.
    hook: Option<Hook>,
    /// The local that is a node's injected `out`, its result (TIME-7).
    out: Option<LocalId>,
    /// The callee read only to diagnose a value given to a ref result.
    designating: Option<Location>,
    /// What tests have proved where the pass is reading: a binding is
    /// not null (ERR-12), or a temporal input is valid (TIME-4). A
    /// binding that is refined is immutable, and an input's validity
    /// does not change within an evaluation, so what is proved holds to
    /// the end of the block it is proved in: the list grows as tests
    /// are met, and is cut back to where it stood when a branch or a
    /// block ends.
    present: Vec<Fact>,
    /// Suppress nested scalar-flow retries while probing a Boolean tree
    /// for value/connection categories (EXPR-6). Restored before its real read.
    probing_logic: bool,
    /// TYPE-18: a cold operand asks for declared types, never local values.
    type_query: bool,
    /// A nested descriptor's cold operand selected an overload provisionally.
    nested_query_selects: bool,
    /// Inferred bindings whose type depends on per-instance operator selection.
    provisional_locals: HashMap<LocalId, Type>,
    /// The locals a capability has been bound to, each with the
    /// capability it is: `let bound = clock` (TIME-8: "Binding one to a
    /// `let` ... [is a use]"). The local is then the capability under
    /// another name, and is held to the same rule, whether or not core
    /// has given the capability a type.
    aliases: HashMap<LocalId, LocalId>,
    /// Where each inferred `let` holding a child endpoint comes from
    /// (ERR-14). Known paths still require the same guards at a read.
    bound_children: HashMap<LocalId, children::ChildOrigin>,
    /// The inferred initializer where a child is being held, without a
    /// payload read (ERR-14).
    binding_child: Option<Location>,
    /// True while a named test's block is read (TST-3): there `assert`
    /// is a statement, and what the test may not hold is reported by the
    /// phase pass and not read.
    testing: bool,
    /// True while value code is read that selects among all of an
    /// operator's candidates (GEN-5): a test's statements outside an
    /// `eval` or a `run` (TST-3) and an application's statements
    /// (UNIT-14).
    value_code: bool,
    /// True while the block read is an integration test's (TST-17):
    /// there `run` is written beside `eval`, and `run_config` may be
    /// injected (RUN-6).
    integration: bool,
    /// True while an application's statements before its run statement
    /// are read (UNIT-14): there `run_config` and `global_state` are
    /// injected (FN-9, RUN-6).
    applying: bool,
    /// True while the statements of a source that yield are read
    /// (SOURCE-1): there a `yield` is a statement, a `return` with no
    /// value ends the source, and a `while` may have no condition.
    generating: bool,
    /// How many blocks and `if`s whose value is used are being read
    /// around what is read now: a `yield` there stands inside a value
    /// expression (SOURCE-4).
    valued: u32,
    /// The locals a capture is bound to, each with what its `.value`
    /// is (ERR-7: "What it gives is bound with `let` and read through
    /// two connections").
    captures: HashMap<LocalId, CapturedOutput>,
    /// The argument of the `capture` being read that names its
    /// callable: `required` in `capture(required, value)`. The call it
    /// names is read from the same list, less this argument.
    callable: Option<SyntaxNode>,
    /// True for the one call an `eval` stands for, while its arguments
    /// are given to its parameters (TST-5): a temporal parameter there
    /// takes a trace. The call takes it when it starts, so that what
    /// its arguments call is read as any call.
    evaluating: bool,
    /// True once `start` has used the node's scheduler or alarm, which
    /// may then wake it (TIME-3).
    driven: bool,
    /// Where the node writes `modified([])`, which subscribes to no
    /// input: the node's scheduler or alarm is what wakes the handler
    /// (TIME-3). The hooks may be written in any order, so each is
    /// judged when the whole node has been read.
    undriven: Vec<Location>,
    /// True while a `state`'s initializer is read (TIME-5).
    initializing: bool,
    /// True while a node's `cache`'s initializer is read (TIME-1).
    caching: bool,
    /// Where the temporal input stands whose child is being named as
    /// an endpoint, `parts` in `valid(parts[1])`: the child is given to
    /// the operation and not read (TIME-1, TIME-9).
    naming: Option<Location>,
    /// The requirements being tested, outermost first: each operator
    /// with the types it is supplied and the output asked of it. A test
    /// that comes back to one of them does not hold: see [`REQUIRING`].
    under_test: Vec<requirements::Tested>,
    /// The answers already told of requirements one call's candidates
    /// asked while being admitted: two candidates of one call can state
    /// the same requirement (Core's `collection_text_member` `T` and
    /// `T?` both ask `convert(T) -> str`), and the first answer serves
    /// the second, so a nested list's text is read once per depth
    /// (FMT-5, #711) and not once per candidate. `None` while no
    /// requirement test is underway; each test installs a fresh cache,
    /// so an answer recorded under one chain of tests is never read
    /// under another.
    admission_answered: Option<Vec<(requirements::Tested, requirements::Answered)>>,
    /// How many times a requirement's test has gone past [`REQUIRING`]
    /// in this reading. A call whose candidates cannot be told for it
    /// reports the bound (GEN-13) and is not left unjudged.
    past_requiring: u32,
    /// The named operator requirements being tested, the outermost
    /// first (GEN-10).
    requirements_testing: Vec<requirements::Testing>,
    /// Where the whole test of requirements now underway began: the
    /// call or the requirement that began it (GEN-16). `None` while no
    /// test is underway. A test that comes, with a negation on the way,
    /// back to a requirement still being tested reports `requires.cycle`
    /// there.
    test_root: Option<Location>,
    /// How many times a test of a requirement has come, with a
    /// negation on the way, back to a requirement still being tested
    /// in this reading (GEN-16). Each check that found one is not told,
    /// and its call or requirement reports `requires.cycle`; the count
    /// lets one reading hold several independent checks apart.
    cycles: u32,
    /// True while a call's requirements are being answered for the
    /// record ([`requirements::Typer::answers`]). A cycle met again
    /// there was reported by the test that began the whole test, or
    /// was never met because the condition never came to it, so
    /// answering reports nothing of its own (GEN-16).
    answering: bool,
    /// The requirement the whole test of requirements underway began
    /// at, with the nodes each operand is written as, kept to run the
    /// test again both ways where it meets a repeat (GEN-10, GEN-16).
    /// `None` where no test began at a call or a requirement, or where
    /// the repeat came before any requirement was tested, which flips
    /// nothing on the way.
    spec_root: Option<requirements::SpecRoot>,
    /// Each repeat a whole test has met, with a requirement tested on
    /// the way, kept for [`Typer::flip_check`] (GEN-10, GEN-16).
    flip_records: Vec<requirements::FlipRecord>,
    /// Each repeat a whole test has met and left out, with the
    /// candidate and the requirements that came back to it, kept for
    /// [`requirements::Typer::cycle_note`] to name the cycle in the
    /// rejection the test reports (GEN-16).
    left_out: Vec<requirements::LeftOut>,
    /// True while [`Typer::flip_check`] runs the whole test again each
    /// way: the runs record verdicts, force the repeat, and report
    /// nothing of their own.
    speculating: bool,
    /// While speculating, the repeat to force the other way, with the
    /// verdict to force: true for the counted way, false for the
    /// left-out way (GEN-10, GEN-16). The repeat can be met again on
    /// another way of the same test; the whole run reads one way, so
    /// each meeting is forced alike.
    flip_verdict: Option<(requirements::Tested, bool)>,
    /// While speculating, each requirement's test's verdict, with the
    /// chain of requirements it stands under, for [`Typer::flip_check`]
    /// to pair the two ways (GEN-10, GEN-16). The chain tells a
    /// requirement met twice in one run from the other: the two ways
    /// can test different requirements, and a test's worth is compared
    /// with its own other way, not with whatever ran at the same
    /// depth.
    flip_run: Option<Vec<(Vec<requirements::Tested>, Option<bool>)>>,
    /// The operator of core's module each symbol met so far stands for,
    /// by the operator's name; `None` for one the program has not.
    identities: HashMap<&'static str, Option<OperatorRef>>,
    /// The candidates of each operator called so far, by the operator's
    /// module and declaration and whether the temporal ones are among
    /// them. A chain of symbols asks for the same operator's at every
    /// link.
    candidates: HashMap<(usize, usize, bool), Vec<Candidate<'a>>>,
    /// Which module's test-only candidates this reading can see (TST-1).
    test_candidates: Option<crate::TestCandidateScope>,
    /// The values of the module constants this function's constants
    /// have named (UNIT-13): a constant named twice is read once.
    constants: crate::constant::Constants,
    /// Log of `type(...)` cache insertions in `constants`, with their previous
    /// value, so speculative rollbacks (`take_back`) restore the cache cleanly.
    type_query_locations: Vec<(Location, Option<crate::constant::QueryType>)>,
    /// A committed field loop needs the concrete struct layout (CTRL-12).
    generic_field_loop: Option<&'a Cell<bool>>,
    /// A committed fit in this declaration depends on a concrete Type identity.
    deferred_type_fit: Option<&'a Cell<bool>>,
    /// Non-generic written types whose deferred `type(...)` arguments resolved
    /// during body typing, written back to `Module::written` afterwards.
    resolved_written: Option<&'a RefCell<ResolvedWritten>>,
    /// Unannotated `{...}` / `{k: v}` expressions in generic bodies whose
    /// key/element type still names a generic parameter or pack member.
    inferred_key_exprs: Option<&'a RefCell<Vec<Location>>>,
    /// Where the checked bodies of directly invoked anonymous functions
    /// are kept for the cycle check, once the typed call has dropped them.
    direct_anonymous: Option<&'a RefCell<Vec<DirectAnonymous>>>,
    /// See [`Tables::selecting`].
    selecting: &'a RefCell<Vec<Selecting>>,
    /// What each generic parameter of the declaration being read stands
    /// for, where a call in its body is selected for one instance of it
    /// ([`candidates::Selecting`]): where each is declared, with its
    /// argument. Empty otherwise.
    instance: Vec<(Location, crate::types::Argument)>,
    /// True while one member of a stated membership is tried in a generic
    /// body, so a read of a parameter or local sees the member (GEN-3, GEN-7).
    trying_member: bool,
    /// Known const parameter values in this reread, by lexical binding.
    const_inputs: Vec<(Location, Expr)>,
    /// Concrete value and type pack entries of the enclosing instance.
    pack_inputs: Option<PackInputs<'a>>,
    /// UNIT-8 reads dependency edges from both arms of a parameter default.
    lexical_default_dependencies: bool,
    /// UNIT-7 names visited in a committed reading during the lexical default audit.
    default_name_visits: Option<Vec<Location>>,
    /// For a possible capability capture, whether a braced literal was read
    /// with a struct schema. Tentative argument readings are rolled back.
    capture_key_reads: Option<Vec<(Location, bool)>>,
    /// Compile-time callbacks available to forwarded calls.
    pack_functions: Vec<(usize, hir::Callee)>,
    /// Active computed-pack passes, from the outermost to the current one.
    pack_passes: Vec<(String, hir::PackKey)>,
    /// CTRL-16 field names in the currently expanded struct loop passes.
    field_passes: Vec<(Location, Argument)>,
    /// The loops being read over a value of a generic struct parameter
    /// (CTRL-12, GEN-10): where each binds its field value, with the
    /// type it loops over.
    field_items: Vec<(Location, String, Type)>,
    /// Packs bound by `let`. Only their individual entries reach lowering.
    bound_packs: HashMap<LocalId, forwarded_packs::BoundPack>,
    /// The generic value parameters of the declaration being read that
    /// its `requires` binds, each where it is declared with the constant
    /// it is bound to (GEN-3: "A positive conjunctive equality may bind
    /// one unresolved generic from known data"): `M` of `requires M ==
    /// .slow` is `.slow` where the body gives it to an option.
    bound: Vec<(Location, crate::types::Argument)>,
    diagnostics: &'a mut Diagnostics,
}

/// The pack arguments available while rereading an instance (FN-19).
#[derive(Clone, Copy)]
struct PackInputs<'a> {
    values: &'a [hir::PackInput],
    types: &'a PackTypes<'a>,
}

/// How many expressions of one construct are read a second time, beside
/// [`REREADS_PER_NODE`] for each node of its syntax: as the type their
/// place turns out to have (EXPR-5), to try them as a candidate's
/// parameter (GEN-5), or to learn what a generic parameter or a
/// sequence's entries are (GEN-2, EXPR-9). An expression read again may
/// hold others that are, so the readings of a construct nested that way
/// grow with each level, and a bound is kept so that the pass ends
/// whatever it is given.
///
/// A construct is a statement read where no expression is being read,
/// which is read once: a statement of a body, of a hook, of a block a
/// statement holds; a node's declaration; a body written as one
/// expression. Each has an allowance of its own, so what one is judged
/// to be does not depend on what is read before it. One that needs more
/// is reported (local `reading.limit`), and is never left unjudged.
const REREADS: u32 = 10_000;

/// How many more expressions of a construct may be read a second time
/// for each node of its syntax: see [`REREADS`]. A construct that tries
/// each of its operands once as each candidate's parameter needs about
/// that many, so one that is long and not nested is judged whatever its
/// length.
const REREADS_PER_NODE: u32 = 16;

/// How many times one operator's requirement may be under test at once.
/// Testing `requires add_(T, T)` tries the candidates of `add_`, one of
/// which may state a requirement of its own, and so on. A test that comes
/// back to a requirement still being tested does not hold
/// (`Typer::under_test`), so candidates that require each other end, and
/// a chain through distinct operators ends with the operators the program
/// declares. Types that differ at each step need not: a list's text
/// requires its element's, at any depth (FMT-5, #711), and `text<T>(T)`
/// requiring `text(list<T>)` never ends. GEN-13 bounds the instances of
/// one declaration: past this many a requirement is not told to hold or
/// not, and a call that is left unjudged for it reports the bound
/// (`generic.instance_limit`). The parser reads no deeper than 100
/// nested levels, so every list written out is within it.
pub(super) const REQUIRING: usize = 128;

impl<'a> Typer<'a> {
    fn new(
        program: &'a Program,
        module: &'a Module,
        declaration: &'a Declaration,
        signature: &'a Signature,
        tables: Tables<'a>,
        diagnostics: &'a mut Diagnostics,
    ) -> Typer<'a> {
        Self::with_test_candidates(
            program,
            module,
            declaration,
            signature,
            tables,
            diagnostics,
            None,
        )
    }

    /// Begin a lexical reading with the candidates of the calling test in scope.
    fn with_test_candidates(
        program: &'a Program,
        module: &'a Module,
        declaration: &'a Declaration,
        signature: &'a Signature,
        tables: Tables<'a>,
        diagnostics: &'a mut Diagnostics,
        test_candidates: Option<crate::TestCandidateScope>,
    ) -> Typer<'a> {
        let mut typer = Typer::bare(program, module, declaration, signature, tables, diagnostics);
        typer.test_candidates = test_candidates.or(typer.test_candidates);
        for parameter in &signature.parameters {
            // What a pack holds is for the pass that reads calls.
            let ty = match parameter.pack {
                Some(_) => Type::Unknown,
                None => parameter.ty.clone(),
            };
            // FN-15: "In the function the parameter is a `var`, whose
            // first value is the place's".
            let kind = if parameter.var {
                LocalKind::Var
            } else {
                LocalKind::Parameter
            };
            typer.declare(&parameter.name, parameter.at, kind, ty, true);
        }
        typer.bound = typer.bindings();
        typer.applications();
        typer
    }

    /// A reader that has declared nothing and checked nothing: for what
    /// is asked of the typed program as a whole, the `requires` of each
    /// instance a call makes ([`requirements::instances_hold`]).
    fn bare(
        program: &'a Program,
        module: &'a Module,
        declaration: &'a Declaration,
        signature: &'a Signature,
        tables: Tables<'a>,
        diagnostics: &'a mut Diagnostics,
    ) -> Typer<'a> {
        Typer {
            program,
            module,
            file: module.files[declaration.file].file,
            declaration,
            signature,
            anonymous: None,
            graph_immediate_values: OnceCell::new(),
            bindings: tables.bindings,
            written: tables.written,
            absent_type_uses: None,
            guarded_pack_faults: None,
            selected_pack_branches: None,
            calls: tables.calls,
            locals: Vec::new(),
            pair_phases: None,
            unsettled_callback_pair: false,
            unsettled_list_size: false,
            callback_captures: Vec::new(),
            probing_pair_role: 0,
            probe_saw_temporal: false,
            unsettled_results: None,
            declared: HashMap::new(),
            assigned: Vec::new(),
            rereads: allowance(&declaration.syntax),
            expressing: 0,
            construct: declaration.at,
            spent: false,
            returned: false,
            unsure: false,
            graph: false,
            temporal: None,
            must_return: false,
            returning_tails: HashMap::new(),
            dynamic: None,
            unrolled_range_bindings: Vec::new(),
            hook: None,
            out: None,
            designating: None,
            present: Vec::new(),
            probing_logic: false,
            type_query: false,
            nested_query_selects: false,
            provisional_locals: HashMap::new(),
            aliases: HashMap::new(),
            bound_children: HashMap::new(),
            binding_child: None,
            testing: false,
            value_code: false,
            integration: false,
            applying: false,
            generating: false,
            valued: 0,
            captures: HashMap::new(),
            callable: None,
            evaluating: false,
            driven: false,
            undriven: Vec::new(),
            initializing: false,
            caching: false,
            naming: None,
            under_test: Vec::new(),
            admission_answered: None,
            past_requiring: 0,
            requirements_testing: Vec::new(),
            test_root: None,
            cycles: 0,
            answering: false,
            spec_root: None,
            flip_records: Vec::new(),
            left_out: Vec::new(),
            speculating: false,
            flip_verdict: None,
            flip_run: None,
            identities: HashMap::new(),
            candidates: HashMap::new(),
            test_candidates: declaration
                .test_only
                .then(|| crate::TestCandidateScope::of(program, module))
                .flatten(),
            constants: Default::default(),
            type_query_locations: Vec::new(),
            generic_field_loop: None,
            deferred_type_fit: None,
            resolved_written: None,
            inferred_key_exprs: None,
            direct_anonymous: None,
            selecting: tables.selecting,
            instance: Vec::new(),
            trying_member: false,
            const_inputs: Vec::new(),
            pack_inputs: None,
            lexical_default_dependencies: false,
            default_name_visits: None,
            capture_key_reads: None,
            pack_functions: Vec::new(),
            pack_passes: Vec::new(),
            field_passes: Vec::new(),
            field_items: Vec::new(),
            bound_packs: HashMap::new(),
            bound: Vec::new(),
            diagnostics,
        }
    }

    /// Records resolved non-generic body written types so `Module::written`
    /// is updated after typing the module.
    fn record_resolved_written(mut self, target: &'a RefCell<ResolvedWritten>) -> Self {
        self.resolved_written = Some(target);
        self
    }

    /// Keeps the checked bodies of directly invoked anonymous functions
    /// so the cycle check can read their calls (UNIT-8).
    fn record_direct_anonymous(mut self, target: &'a RefCell<Vec<DirectAnonymous>>) -> Self {
        self.direct_anonymous = Some(target);
        self
    }

    /// A type annotation or an explicitly typed constructor in a body.
    fn written_type_at(&mut self, start: u32) -> Option<Cow<'a, Type>> {
        let written = self.written.get(&(self.file, start)).copied()?;
        self.check_written_type(start);
        if self.instance.is_empty() && !self.lexical_default_dependencies {
            self.check_written_size_expressions_at(start);
        }
        if !crate::constant::type_has_deferred_query(written) {
            return Some(Cow::Borrowed(written));
        }
        let at = self
            .module
            .written
            .iter()
            .find(|entry| entry.at.file == self.file && entry.at.span.start == start)
            .map_or_else(
                || Location::new(self.file, hgl_source::Span::new(start, start)),
                |entry| entry.at,
            );
        let resolved = self.resolve_deferred_in_type(at, written);
        if let Some(target) = self.resolved_written {
            target
                .borrow_mut()
                .push(((self.file, start), resolved.clone()));
        }
        Some(Cow::Owned(resolved))
    }

    /// The explicit generic arguments of a call or callable reference.
    fn call_arguments_at(&mut self, start: u32) -> Option<&'a CallArguments> {
        let call = self.calls.get(&(self.file, start)).copied()?;
        self.check_written_type(start);
        if self.instance.is_empty() && !self.lexical_default_dependencies {
            for (location, argument) in &call.arguments {
                if matches!(argument, Argument::Type(_))
                    && let Some(node) = self.node_at(*location)
                {
                    self.check_type_size_expressions(&node, false);
                }
            }
        }
        Some(call)
    }

    /// Check a written use when the body reads it, including in the
    /// selected branch of a concrete pack condition (GEN-1, CTRL-16).
    fn check_written_type(&mut self, start: u32) {
        if let Some((at, fault)) = self
            .guarded_pack_faults
            .and_then(|uses| uses.get(&(self.file, start)))
        {
            self.pack_member_fault(*at, fault);
        }
        if let Some(at) = self
            .absent_type_uses
            .and_then(|uses| uses.get(&(self.file, start)))
        {
            self.diagnostics.emit(absent_type_argument(*at));
        }
    }

    fn body_at_phase(mut self, phase: Option<Phase>) -> Option<hir::Body> {
        match phase {
            Some(Phase::Graph) => self.graph().0,
            Some(Phase::Node) if crate::phases::is_source(self.declaration) => self.source(),
            Some(Phase::Node) => self.node(),
            _ => self.body(),
        }
    }

    /// The current function's result, which is the anonymous function's
    /// while reading its body (FN-7, CTRL-5).
    fn result_type(&self) -> Option<&Type> {
        self.anonymous.as_ref().map_or_else(
            || self.signature.result.as_ref(),
            |scope| scope.result.as_ref(),
        )
    }

    fn at(&self, node: &SyntaxNode) -> Location {
        Location::new(self.file, node.span())
    }

    /// The expression of the declaration being read that `expression`
    /// was read from, as written: the outermost node at its place.
    fn syntax_of(&self, expression: &Expr) -> Option<SyntaxNode> {
        self.node_at(expression.at)
    }

    /// The outermost node of the declaration being read written at `at`.
    fn node_at(&self, at: Location) -> Option<SyntaxNode> {
        if at.file != self.file {
            return None;
        }
        self.declaration
            .syntax
            .descendants()
            .find(|node| node.span() == at.span)
    }

    /// Adds a local. `assigned` says whether it has a value from the
    /// start.
    fn declare(
        &mut self,
        name: &str,
        at: Location,
        kind: LocalKind,
        ty: Type,
        assigned: bool,
    ) -> LocalId {
        let local = self.locals.len();
        self.locals.push(Local {
            name: name.to_string(),
            at,
            kind,
            ty,
            category: ValueCategory::Value,
        });
        self.assigned.push(assigned);
        self.declared.insert(at, local);
        local
    }

    /// Installs the lexical scope used for operator selection in an instance.
    /// Contextual operands can read these bindings by name (EXPR-5, GEN-7).
    fn use_instance_locals(&mut self, locals: Vec<Local>) {
        self.locals = locals;
        self.index_instance_locals();
    }

    /// Rebuilds lookup tables for the concrete locals of the current graph.
    fn index_instance_locals(&mut self) {
        self.declared = self
            .locals
            .iter()
            .enumerate()
            .map(|(id, local)| (local.at, id))
            .collect();
        self.assigned = vec![true; self.locals.len()];
    }

    /// What a reading may change, as it stands now: see
    /// [`Typer::take_back`].
    fn mark(&self) -> Mark {
        Mark {
            diagnostics: self.diagnostics.len(),
            warnings: self.diagnostics.warning_mark(),
            locals: self.locals.len(),
            local_values: self.locals.clone(),
            declared: self.declared.clone(),
            aliases: self.aliases.clone(),
            assigned: self.assigned.clone(),
            returned: self.returned,
            unsure: self.unsure,
            must_return: self.must_return,
            returning_tails: self.returning_tails.clone(),
            driven: self.driven,
            undriven: self.undriven.clone(),
            present: self.present.len(),
            selecting: self.selecting.borrow().len(),
            type_queries: self.type_query_locations.len(),
            nested_query_selects: self.nested_query_selects,
            generic_field_loop: self.generic_field_loop.is_some_and(Cell::get),
            deferred_type_fit: self.deferred_type_fit.is_some_and(Cell::get),
            immediate_calls: self
                .anonymous
                .as_ref()
                .map_or(0, |scope| scope.immediate_calls.len()),
            unsettled_callback_pair: self.unsettled_callback_pair,
            unsettled_list_size: self.unsettled_list_size,
            selected_pack_branches: self
                .selected_pack_branches
                .map_or(0, |selected| selected.borrow().len()),
            resolved_written: self
                .resolved_written
                .map_or(0, |target| target.borrow().len()),
            inferred_key_exprs: self
                .inferred_key_exprs
                .map_or(0, |target| target.borrow().len()),
            direct_anonymous: self
                .direct_anonymous
                .map_or(0, |target| target.borrow().len()),
            default_name_visits: self.default_name_visits.as_ref().map_or(0, Vec::len),
            capture_key_reads: self.capture_key_reads.as_ref().map_or(0, Vec::len),
            probe_saw_temporal: self.probe_saw_temporal,
            cycles: self.cycles,
            spec_root: self.spec_root.clone(),
            flip_records: self.flip_records.clone(),
            left_out: self.left_out.clone(),
            past_requiring: self.past_requiring,
            #[cfg(debug_assertions)]
            rollback: Box::new(RollbackState::of(self)),
        }
    }

    /// Takes back what has been read since `mark`: what it reported and the
    /// locals it declared. Unless `keep_flow`, also changes to locals already
    /// present, their capability aliases, and assignment/return flow (TIME-8,
    /// CTRL-11, CTRL-5). True when it had reported nothing.
    ///
    /// A block is an expression (CTRL-10), so reading an expression may
    /// declare a local, assign one, or return. An expression read twice,
    /// first to learn something and then where it stands, must leave
    /// one reading's worth of each.
    fn take_back(&mut self, mark: Mark, keep_flow: bool) -> bool {
        if let Some(reads) = &mut self.capture_key_reads {
            reads.truncate(mark.capture_key_reads);
        }
        if let Some(visits) = &mut self.default_name_visits {
            visits.truncate(mark.default_name_visits);
        }
        self.nested_query_selects = mark.nested_query_selects;
        self.unsettled_callback_pair = mark.unsettled_callback_pair;
        self.unsettled_list_size = mark.unsettled_list_size;
        if let Some(selected) = self.selected_pack_branches {
            selected.borrow_mut().truncate(mark.selected_pack_branches);
        }
        if let Some(deferred) = self.generic_field_loop {
            deferred.set(mark.generic_field_loop);
        }
        if let Some(deferred) = self.deferred_type_fit {
            deferred.set(mark.deferred_type_fit);
        }
        self.diagnostics.restore_warnings(mark.warnings);
        let clean = self.diagnostics.len() == mark.diagnostics;
        // A construct's spent allowance is reported once, and the report
        // stands though the reading it was spent in is taken back.
        let spent: Vec<_> = self.diagnostics.as_slice()[mark.diagnostics..]
            .iter()
            .filter(|diagnostic| {
                diagnostic.code == hgl_diagnostics::Code::Local(crate::codes::local::READING_LIMIT)
            })
            .cloned()
            .collect();
        self.diagnostics.truncate(mark.diagnostics);
        for diagnostic in spent {
            self.diagnostics.emit(diagnostic);
        }
        self.restore_type_queries(mark.type_queries);
        if let Some(target) = self.resolved_written {
            target.borrow_mut().truncate(mark.resolved_written);
        }
        if let Some(target) = self.inferred_key_exprs {
            target.borrow_mut().truncate(mark.inferred_key_exprs);
        }
        if let Some(target) = self.direct_anonymous {
            target.borrow_mut().truncate(mark.direct_anonymous);
        }
        self.restore_read(&mark, keep_flow);
        #[cfg(debug_assertions)]
        mark.rollback.check(self, keep_flow);
        clean
    }

    /// Restore the TYPE-18 query entries that preceded a lexical reread.
    fn restore_type_queries(&mut self, saved: usize) {
        while self.type_query_locations.len() > saved {
            if let Some((at, previous)) = self.type_query_locations.pop() {
                match previous {
                    Some(old) => {
                        self.constants.remember_type(at, old);
                    }
                    None => self.constants.remove_type(at),
                }
            }
        }
    }

    /// Restores the surrounding scope after an anonymous function's
    /// body or a tentative read, keeping the current diagnostics.
    fn restore_read(&mut self, mark: &Mark, keep_flow: bool) {
        // A call the reading put to be selected for each instance goes
        // with it: the reading that stands puts its own.
        self.selecting.borrow_mut().truncate(mark.selecting);
        if let Some(scope) = self.anonymous.as_mut() {
            scope.immediate_calls.truncate(mark.immediate_calls);
        }
        // Declarations made by the reading go with it. Unless flow is kept,
        // saved values and aliases also restore locals declared before it.
        if self.locals.len() > mark.locals {
            self.locals.truncate(mark.locals);
            // What was noted of a local that is taken back goes with it:
            // its number is given to the next local declared.
            self.aliases.retain(|local, _| *local < mark.locals);
            self.provisional_locals
                .retain(|local, _| *local < mark.locals);
            self.bound_children.retain(|local, _| *local < mark.locals);
            self.bound_packs.retain(|local, _| *local < mark.locals);
            self.captures.retain(|local, _| *local < mark.locals);
            if let Some(known) = self
                .anonymous
                .as_mut()
                .and_then(|scope| scope.immediate_values.as_mut())
            {
                known.retain(|(local, _)| *local < mark.locals);
            }
            if let Some(known) = self
                .graph_immediate_values
                .get_mut()
                .and_then(Option::as_mut)
            {
                known.retain(|(local, _)| *local < mark.locals);
            }
        }
        self.declared.clone_from(&mark.declared);
        self.present.truncate(mark.present);
        if keep_flow {
            self.aliases.retain(|local, _| *local < mark.locals);
            self.assigned.truncate(mark.locals);
        } else {
            self.locals.clone_from(&mark.local_values);
            self.aliases.clone_from(&mark.aliases);
            self.assigned = mark.assigned.clone();
            self.returned = mark.returned;
            self.unsure = mark.unsure;
            self.must_return = mark.must_return;
            self.returning_tails = mark.returning_tails.clone();
            self.probe_saw_temporal = mark.probe_saw_temporal;
        }
        self.driven = mark.driven;
        self.undriven = mark.undriven.clone();
        self.spec_root = mark.spec_root.clone();
        self.flip_records = mark.flip_records.clone();
        self.left_out = mark.left_out.clone();
        self.past_requiring = mark.past_requiring;
        // A cycle a taken-back reading found is no cycle of the reading
        // that stands, whatever the reading keeps of its flow.
        self.cycles = mark.cycles;
    }

    /// True when one more expression of the construct being read may be
    /// read a second time, which this counts.
    ///
    /// Where the construct's allowance is spent, it is reported once
    /// (local `reading.limit`) and this is false. The last of the
    /// allowance is not given, so `rereads` is 0 only once that report
    /// is made: a call a site then leaves unjudged for want of a reading
    /// is in a construct that is rejected (ERR-9).
    ///
    /// A speculating run of [`requirements::Typer::flip_check`] re-reads
    /// the same expressions the test read, and spends the construct's
    /// allowance with its own reading: the bound is the construct's, not
    /// the check's, so nothing is reported or marked spent where the run
    /// passes it (GEN-10, GEN-16).
    fn may_reread(&mut self) -> bool {
        if self.rereads > 1 {
            self.rereads -= 1;
            return true;
        }
        self.rereads = 0;
        if !self.spent && !self.speculating {
            self.spent = true;
            self.diagnostics.emit(
                crate::local_error(
                    hgl_diagnostics::Category::Type,
                    crate::codes::local::READING_LIMIT,
                    self.construct,
                    "judging this reads its expressions again more often than this compiler \
                     does for one statement: an expression that takes its type from its place \
                     is tried for each candidate, and these nest"
                        .to_string(),
                    "EXPR-5",
                )
                .with_note("written as smaller statements, each `let` its own, it is judged"),
            );
        }
        false
    }

    /// Starts a construct at `node`, a statement or a node's declaration,
    /// where no expression is being read: it has its own allowance of
    /// rereads ([`REREADS`]). Inside an expression, which may be read
    /// again, `node` is part of the construct around it, and nothing
    /// starts. What is given back is the construct around it, which
    /// [`Typer::end_construct`] takes up again once `node` is read.
    fn begin_construct(&mut self, node: &SyntaxNode) -> Option<Construct> {
        if self.expressing > 0 {
            return None;
        }
        let outer = Construct {
            rereads: self.rereads,
            spent: self.spent,
            at: self.construct,
        };
        self.rereads = allowance(node);
        self.spent = false;
        self.construct = self.at(node);
        Some(outer)
    }

    /// Takes up again the construct `outer` that [`Typer::begin_construct`]
    /// gave back: a statement in a block a statement holds, `if c { ... }`,
    /// spends none of the allowance of the one that holds it.
    fn end_construct(&mut self, outer: Option<Construct>) {
        if let Some(outer) = outer {
            self.rereads = outer.rereads;
            self.spent = outer.spent;
            self.construct = outer.at;
        }
    }
}

/// A construct's allowance of rereads as it stands: see
/// [`Typer::begin_construct`].
struct Construct {
    /// How many more expressions of it may be read a second time.
    rereads: u32,
    /// True once its allowance has been spent and reported.
    spent: bool,
    /// Where it is written.
    at: Location,
}

/// The rereads a construct written at `node` may make: see [`REREADS`].
fn allowance(node: &SyntaxNode) -> u32 {
    let nodes = u32::try_from(node.descendants().count()).unwrap_or(u32::MAX);
    REREADS.saturating_add(nodes.saturating_mul(REREADS_PER_NODE))
}

/// `bool`.
const BOOL: Type = Type::Scalar(Scalar::Bool);

/// What a reading may change, at one moment: see [`Typer::take_back`].
struct Mark {
    /// Pending warnings from successful argument readings.
    warnings: usize,
    /// How many diagnostics there are.
    diagnostics: usize,
    /// How many locals there are.
    locals: usize,
    /// The locals' types and categories as well as their number.
    local_values: Vec<Local>,
    /// The complete local lookup, including entries written before this reading.
    declared: HashMap<Location, LocalId>,
    /// Capability aliases, including assignments to locals declared before this reading (TIME-8).
    aliases: HashMap<LocalId, LocalId>,
    /// What is assigned.
    assigned: Vec<bool>,
    /// Whether every path has returned.
    returned: bool,
    /// Whether a statement not read has been met.
    unsure: bool,
    /// Whether a runtime-selected branch has returned (CTRL-14).
    must_return: bool,
    /// The conditional tails whose enum coverage remains to be proved.
    returning_tails: HashMap<Location, Vec<Location>>,
    /// Whether the node's scheduler or alarm has been used (TIME-3).
    driven: bool,
    /// The selectors whose activation still needs an explanation (TIME-3).
    undriven: Vec<Location>,
    /// How many bindings are proved not null.
    present: usize,
    /// How many calls are put to be selected for each instance.
    selecting: usize,
    /// How many `type(...)` cache insertions have been logged.
    type_queries: usize,
    /// Whether a nested cold operand already required instance selection.
    nested_query_selects: bool,
    /// Whether a struct traversal was deferred before this tentative reading.
    generic_field_loop: bool,
    /// Whether a fit was deferred before this tentative reading.
    deferred_type_fit: bool,
    /// Number of direct-call bodies kept by the enclosing immediate read.
    immediate_calls: usize,
    unsettled_callback_pair: bool,
    unsettled_list_size: bool,
    /// Number of selected pack branches before a tentative read (CTRL-16).
    selected_pack_branches: usize,
    /// How many body-level resolved written types have been recorded.
    resolved_written: usize,
    inferred_key_exprs: usize,
    /// How many direct anonymous bodies the cycle check has kept (UNIT-8).
    direct_anonymous: usize,
    default_name_visits: usize,
    capture_key_reads: usize,
    /// Whether the active role probe already observed a temporal pair call.
    probe_saw_temporal: bool,
    /// How many requirement tests have come back to themselves under
    /// a negation ([`Typer::cycles`]).
    cycles: u32,
    /// The requirement at which the active whole test began (GEN-10, GEN-16).
    spec_root: Option<requirements::SpecRoot>,
    /// Repeats kept for the two-way whole-test check (GEN-10, GEN-16).
    flip_records: Vec<requirements::FlipRecord>,
    /// Repeats left out of a rejected whole test (GEN-16).
    left_out: Vec<requirements::LeftOut>,
    /// Requirement tests already charged against the bound (GEN-13).
    past_requiring: u32,
    /// All other non-cache state, retained only where debug assertions run.
    #[cfg(debug_assertions)]
    rollback: Box<RollbackState>,
}

/// Every non-cache field whose value a taken-back reading must leave alone,
/// apart from the flow deliberately retained by `keep_flow`. Caches and the
/// re-read budget intentionally survive speculative readings.
#[cfg(debug_assertions)]
struct RollbackState {
    anonymous: Option<Anonymous>,
    anonymous_immediate_calls: Option<Vec<(Location, usize)>>,
    instance: Vec<(Location, Argument)>,
    graph: bool,
    hook: Option<Hook>,
    designating: Option<Location>,
    probing_logic: bool,
    type_query: bool,
    binding_child: Option<Location>,
    testing: bool,
    value_code: bool,
    integration: bool,
    applying: bool,
    generating: bool,
    valued: u32,
    callable: Option<SyntaxNode>,
    evaluating: bool,
    initializing: bool,
    caching: bool,
    naming: Option<Location>,
    trying_member: bool,
    lexical_default_dependencies: bool,
    locals: Vec<Local>,
    declared: HashMap<Location, LocalId>,
    assigned: Vec<bool>,
    returned: bool,
    unsure: bool,
    temporal: Option<usize>,
    must_return: bool,
    returning_tails: HashMap<Location, Vec<Location>>,
    dynamic: Option<usize>,
    unrolled_range_bindings: Vec<LocalId>,
    out: Option<LocalId>,
    present: Vec<Fact>,
    provisional_locals: HashMap<LocalId, Type>,
    aliases: HashMap<LocalId, LocalId>,
    bound_children: HashMap<LocalId, children::ChildOrigin>,
    captures: HashMap<LocalId, CapturedOutput>,
    driven: bool,
    undriven: Vec<Location>,
    pack_passes: Vec<(String, hir::PackKey)>,
    field_passes: Vec<(Location, Argument)>,
    field_items: Vec<(Location, String, Type)>,
    bound_packs: HashMap<LocalId, forwarded_packs::BoundPack>,
    bound: Vec<(Location, Argument)>,
    under_test: Vec<requirements::Tested>,
    admission_answered: Option<Vec<(requirements::Tested, requirements::Answered)>>,
    past_requiring: u32,
    requirements_testing: Vec<requirements::Testing>,
    test_root: Option<Location>,
    cycles: u32,
    answering: bool,
    spec_root: Option<requirements::SpecRoot>,
    flip_records: Vec<requirements::FlipRecord>,
    left_out: Vec<requirements::LeftOut>,
    speculating: bool,
    flip_verdict: Option<(requirements::Tested, bool)>,
    flip_run: Option<Vec<(Vec<requirements::Tested>, Option<bool>)>>,
    pair_phases: Option<calls::PairPhases>,
    unsettled_callback_pair: bool,
    callback_captures: Vec<ValueCategory>,
    probing_pair_role: u32,
    probe_saw_temporal: bool,
    selected_pack_branches: Option<Vec<Location>>,
    unsettled_list_size: bool,
    nested_query_selects: bool,
    generic_field_loop: Option<bool>,
    deferred_type_fit: Option<bool>,
    resolved_written: Option<ResolvedWritten>,
    inferred_key_exprs: Option<Vec<Location>>,
    direct_anonymous: Option<Vec<DirectAnonymous>>,
    selecting: Vec<Selecting>,
    default_name_visits: Option<Vec<Location>>,
    capture_key_reads: Option<Vec<(Location, bool)>>,
    diagnostics: Diagnostics,
}

#[cfg(debug_assertions)]
impl RollbackState {
    fn of(typer: &Typer<'_>) -> Self {
        Self {
            anonymous: typer.anonymous.clone(),
            anonymous_immediate_calls: typer.anonymous.as_ref().map(|scope| {
                scope
                    .immediate_calls
                    .iter()
                    .map(|(at, call)| (*at, std::rc::Rc::as_ptr(call) as usize))
                    .collect()
            }),
            instance: typer.instance.clone(),
            graph: typer.graph,
            hook: typer.hook,
            designating: typer.designating,
            probing_logic: typer.probing_logic,
            type_query: typer.type_query,
            binding_child: typer.binding_child,
            testing: typer.testing,
            value_code: typer.value_code,
            integration: typer.integration,
            applying: typer.applying,
            generating: typer.generating,
            valued: typer.valued,
            callable: typer.callable.clone(),
            evaluating: typer.evaluating,
            initializing: typer.initializing,
            caching: typer.caching,
            naming: typer.naming,
            trying_member: typer.trying_member,
            lexical_default_dependencies: typer.lexical_default_dependencies,
            locals: typer.locals.clone(),
            declared: typer.declared.clone(),
            assigned: typer.assigned.clone(),
            returned: typer.returned,
            unsure: typer.unsure,
            temporal: typer.temporal,
            must_return: typer.must_return,
            returning_tails: typer.returning_tails.clone(),
            dynamic: typer.dynamic,
            unrolled_range_bindings: typer.unrolled_range_bindings.clone(),
            out: typer.out,
            present: typer.present.clone(),
            provisional_locals: typer.provisional_locals.clone(),
            aliases: typer.aliases.clone(),
            bound_children: typer.bound_children.clone(),
            captures: typer.captures.clone(),
            driven: typer.driven,
            undriven: typer.undriven.clone(),
            pack_passes: typer.pack_passes.clone(),
            field_passes: typer.field_passes.clone(),
            field_items: typer.field_items.clone(),
            bound_packs: typer.bound_packs.clone(),
            bound: typer.bound.clone(),
            under_test: typer.under_test.clone(),
            admission_answered: typer.admission_answered.clone(),
            past_requiring: typer.past_requiring,
            requirements_testing: typer.requirements_testing.clone(),
            test_root: typer.test_root,
            cycles: typer.cycles,
            answering: typer.answering,
            spec_root: typer.spec_root.clone(),
            flip_records: typer.flip_records.clone(),
            left_out: typer.left_out.clone(),
            speculating: typer.speculating,
            flip_verdict: typer.flip_verdict.clone(),
            flip_run: typer.flip_run.clone(),
            pair_phases: typer.pair_phases.clone(),
            unsettled_callback_pair: typer.unsettled_callback_pair,
            callback_captures: typer.callback_captures.clone(),
            probing_pair_role: typer.probing_pair_role,
            probe_saw_temporal: typer.probe_saw_temporal,
            selected_pack_branches: typer
                .selected_pack_branches
                .map(|selected| selected.borrow().clone()),
            unsettled_list_size: typer.unsettled_list_size,
            nested_query_selects: typer.nested_query_selects,
            generic_field_loop: typer.generic_field_loop.map(Cell::get),
            deferred_type_fit: typer.deferred_type_fit.map(Cell::get),
            resolved_written: typer
                .resolved_written
                .map(|resolved| resolved.borrow().clone()),
            inferred_key_exprs: typer
                .inferred_key_exprs
                .map(|inferred| inferred.borrow().clone()),
            direct_anonymous: typer.direct_anonymous.map(|direct| direct.borrow().clone()),
            selecting: typer.selecting.borrow().clone(),
            default_name_visits: typer.default_name_visits.clone(),
            capture_key_reads: typer.capture_key_reads.clone(),
            diagnostics: typer.diagnostics.clone(),
        }
    }

    fn check(&self, typer: &Typer<'_>, keep_flow: bool) {
        let current = Self::of(typer);
        let mut changed = Vec::new();
        // HGL type equality is not reflexive for unevaluated constants. Where
        // equality fails, compare representations to separate that from a leak.
        macro_rules! unchanged {
            ($($field:ident),* $(,)?) => {
                $(
                    if self.$field != current.$field
                        && format!("{:?}", self.$field) != format!("{:?}", current.$field)
                    {
                        changed.push(stringify!($field));
                    }
                )*
            };
        }
        unchanged!(
            anonymous,
            anonymous_immediate_calls,
            instance,
            graph,
            hook,
            designating,
            probing_logic,
            type_query,
            binding_child,
            testing,
            value_code,
            integration,
            applying,
            generating,
            valued,
            callable,
            evaluating,
            initializing,
            caching,
            naming,
            trying_member,
            lexical_default_dependencies,
            declared,
            temporal,
            dynamic,
            unrolled_range_bindings,
            out,
            present,
            provisional_locals,
            bound_children,
            captures,
            driven,
            undriven,
            pack_passes,
            field_passes,
            field_items,
            bound_packs,
            bound,
            under_test,
            admission_answered,
            past_requiring,
            requirements_testing,
            test_root,
            cycles,
            answering,
            spec_root,
            flip_records,
            left_out,
            speculating,
            flip_verdict,
            flip_run,
            pair_phases,
            unsettled_callback_pair,
            callback_captures,
            probing_pair_role,
            selected_pack_branches,
            unsettled_list_size,
            nested_query_selects,
            generic_field_loop,
            deferred_type_fit,
            resolved_written,
            inferred_key_exprs,
            direct_anonymous,
            selecting,
            default_name_visits,
            capture_key_reads,
        );
        if !keep_flow {
            unchanged!(
                locals,
                aliases,
                assigned,
                returned,
                unsure,
                must_return,
                returning_tails,
                probe_saw_temporal,
            );
        } else {
            let local_identity_changed = self.locals.len() != current.locals.len()
                || self
                    .locals
                    .iter()
                    .zip(&current.locals)
                    .any(|(before, after)| {
                        before.name != after.name
                            || before.at != after.at
                            || before.kind != after.kind
                            || (before.ty != after.ty
                                && format!("{:?}", before.ty) != format!("{:?}", after.ty))
                    });
            if local_identity_changed {
                changed.push("locals");
            }
            if current
                .aliases
                .keys()
                .any(|local| *local >= self.locals.len())
            {
                changed.push("aliases");
            }
        }
        // EXPR-5's reading.limit report deliberately survives its rollback.
        let mut expected_diagnostics = self.diagnostics.clone();
        for diagnostic in current
            .diagnostics
            .as_slice()
            .iter()
            .skip(expected_diagnostics.len())
        {
            if diagnostic.code == hgl_diagnostics::Code::Local(crate::codes::local::READING_LIMIT) {
                expected_diagnostics.emit(diagnostic.clone());
            }
        }
        if expected_diagnostics != current.diagnostics {
            changed.push("diagnostics");
        }
        assert!(
            changed.is_empty(),
            "a taken-back reading changed non-cache state at {:?}: {changed:?}",
            typer.declaration.at,
        );
    }
}

/// A value candidate of an operator: the positions of its module and of
/// its declaration there, and its signature.
type Candidate<'a> = (usize, usize, &'a Signature);

/// What the `.value` of a capture is (ERR-7).
#[derive(Debug, Clone, PartialEq)]
enum CapturedOutput {
    /// The call it covers has no output: there is no `.value`.
    None,
    /// The call's own output, of this type.
    Of(Type),
}

/// What a test has proved of a binding where the pass is reading.
#[derive(Debug, Clone, PartialEq)]
enum Fact {
    /// It is not null (ERR-12).
    Present(LocalId),
    /// It is valid: a temporal input whose payload may be read
    /// (TIME-4).
    Valid(LocalId),
    /// It is a success: a result whose `.value` may be read (ERR-3).
    Success(LocalId),
    /// It is a failure: a result whose `.error` may be read (ERR-3).
    Failure(LocalId),
    /// Every child of this collection is valid, one level deep:
    /// `all_valid(parts)`, which "admits every child" (TIME-1).
    AllValid(children::ChildPath),
    /// This child of a collection is valid: `valid(parts[1])`, which
    /// admits "that one" (TIME-1).
    ChildValid(children::ChildPath),
    /// A guard selects an entry, but its key needs the instance (GEN-7).
    DeferredPackGuard { pack: LocalId, all_valid: bool },
    /// A guard names a child of this entry before its shape is fitted.
    /// The instance still checks the child's own admission (TIME-4, GEN-7).
    DeferredChildGuard { pack: LocalId, key: hir::PackKey },
}
