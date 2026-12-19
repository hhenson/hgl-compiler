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
use std::rc::Rc;

use hgl_diagnostics::{Diagnostics, Location};

use crate::body::{BodyStore, OwnerId, Site as WrittenSite, Term, TermKey, Use, WrittenForm, walk};
use crate::hir::{self, Local, LocalId, ValueCategory};
use crate::program::{
    Declaration, DeclarationKind, DirectAnonymous, LocalKind, Module, Phase, Program, Role,
};
use crate::selections::Part;
use crate::types::{Argument, CallArguments, Detail, Scalar, Signature, Type};
use anonymous::{Anonymous, AnonymousFlow, ImmediateBindings};
use control::label;
use env::{BodyKind, Env, InstanceInputs};
use modes::Modes;
use read_flow::Flow;
use read_results::{Results, ResultsMark};
use requirement_solver::{Solver, SolverMark};
use selection::{Candidate, SelectionMark, Selector};
pub(crate) use tables::InstanceSites;
use tables::{GuardedPackFaults, Tables, apply_resolved_written, tables};

pub(crate) use candidates::{Selecting, select_in_instance};
pub(crate) use constants::{ParameterDefaultRead, reread_parameter_default};
pub(crate) use control::check_instance_switch_labels;
pub(crate) use lifting::record;
pub(crate) use requirements::instance_name;

// The bodies of anonymous functions and their direct calls (FN-7, FN-14).
mod anonymous;
pub(crate) use anonymous::remap_locals;
// Arguments given to parameters or fields, and a struct's construction (EXPR-2, TYPE-5).
mod arguments;
// `getattr_(x, name)` with a constant name, the read `x.name` (GEN-19).
mod attribute_reads;
// What every call is held to once it is built (FN-1, FN-9, FN-15, TIME-8).
mod call_checks;
pub(crate) use call_checks::fixed_expression;
// A call by name: of a value function, a form, or an enum's member (FN-4, EXPR-2).
mod callback_phases;
pub(crate) mod calls;
mod candidate_contracts;
pub(crate) use candidate_contracts::check_candidate_contracts;
// The candidate of an operator a call selects (GEN-5).
mod candidates;
// Capabilities, and the uses of one that reject (TIME-8).
mod capabilities;
// The read of a child of a type with children, and the endpoint a child is
// (TIME-1).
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
mod env;
// A declaration's `expect` lines, read where it is declared (FN-20).
mod expectations;
pub(crate) use endpoints::node_endpoint_reads;
// A test's block, `assert`, `eval` and traces; a run statement and the store (TST-3, RUN-1).
mod evals;
pub(crate) use evals::report_run_position;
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
// One pack a call's function arguments and its tuple both name (GEN-17, GEN-10).
mod shared_packs;
// Materializing concrete callable and operator-candidate `instantiate` requests (GEN-8).
mod instantiations;
pub(crate) use instantiations::materialize as materialize_instantiations;
// What a value is in a graph: a connection or an ordinary value (FN-3, FN-6).
mod law_calls;
mod lifting;
// `base.member`, `.member` and `base[index]` (TYPE-7, EXPR-7, ERR-6).
mod members;
mod operands;
mod written;
pub(crate) use operands::ReadSources;
use operands::{Read, SourceUse};
use written::Written;
mod modes;
#[cfg(test)]
pub(crate) use members::INDEX_VISITS;
pub(crate) use members::has_dependent_index;
// A node's body and a source's: hooks, headers, admission (FN-2, TIME-3).
mod node;
pub(crate) use node::republished;
// Omitted configuration defaults in selected operator calls (GEN-6, UNIT-8).
mod operator_defaults;
pub(crate) use operator_defaults::{
    fit_operator_default, fit_required_configuration, operator_default_answers,
};
// A requirement whose candidates tie on a nullable operand (GEN-5, GEN-16).
mod nullable_ties;
// A call of an operator: its requested output, arguments and candidates (GEN-5, GEN-6).
mod operators;
// What `==` selects for each part a structural `==` compares (OPS-2).
pub(crate) mod part_equalities;
// Core's private `at_position`, selected by the compiler (MAP-2, FN-17).
mod position_selection;
// `requires`, and what a generic body may call by it (GEN-3, GEN-7, GEN-16).
mod provisional_types;
mod quantifiers;
mod read_flow;
mod read_results;
mod reports;
pub(crate) use reports::{Reports, TestEqualities};
// Readings kept by node, expected type and context, to be used again (#1039; EXPR-5, FN-17).
mod readings;
mod requirement_solver;
mod requirements;
mod selection;
pub(crate) use requirements::{bounded_instance_key, check_requirement_operands};
// The result forms, the parts of a result and of an error, and `capture` (ERR-2 to ERR-7).
mod results;
// The sizes a struct application or a call gives a list or a window (TYPE-10, TYPE-11).
mod sizes;
// A function's body and its statements: `let`, `var`, assignment, `return` (FN-7, EXPR-3).
mod statements;
// `-`, `!` and the operators with two operands, as calls of core's (NUM-1, EXPR-6).
mod symbols;
mod tables;
#[cfg(test)]
pub(crate) use tables::INDEX_BUILDS;
mod type_queries;
pub(crate) use type_queries::{query_type_of, resolve_declared_type_queries};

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
// Typing only runs on analysed programs. A missing store, owner or site
// for a written construct is a broken builder/reader invariant (#1555).
// A missing operand in recovered source is different: it has a gap term.
#[track_caller]
fn required<T>(entry: Option<T>) -> T {
    entry.expect("a typing read must have its written body, owner and site")
}

impl Declaration {
    /// The owner of an actual declaration. A cold query supplies its own root.
    /// The source owner assigned during declaration collection.
    pub(crate) fn typing_owner(&self) -> OwnerId {
        required(self.owner)
    }
}

/// Types the bodies of the program, filling in [`Module::bodies`].
pub(crate) fn check(
    program: &mut Program,
    diagnostics: &mut Diagnostics,
    reports: Option<&Reports>,
) -> crate::store_keys::KeyUses {
    let tree = program.body_tree.clone();
    if reports.is_some() {
        program.instance_set.get_mut().test_equalities = Some(Box::default());
    }
    program.instance_sites = program
        .modules
        .iter()
        .map(|module| InstanceSites::new(module, &tree))
        .collect();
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
        let (written, calls) = tables(module);
        let selecting = RefCell::new(Vec::new());
        let direct = RefCell::new(Vec::new());
        let resolved_written = RefCell::new(Vec::new());
        let found = Tables {
            annotations: &written,
            applications: &calls,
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
                    .report_calls(reports, Part::Body)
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
        let (written, calls) = tables(module);
        let selecting = RefCell::new(Vec::new());
        let direct = RefCell::new(Vec::new());
        let resolved_written = RefCell::new(Vec::new());
        let found = Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        };
        let mut bodies = Vec::with_capacity(module.declarations.len());
        // The calls each body selects for each instance, by the
        // declaration whose body it is.
        let mut selected = Vec::with_capacity(module.declarations.len());
        let mut graph_sources = Vec::new();
        let mut graph_return_checks = Vec::with_capacity(module.declarations.len());
        let mut deferred_type_fits = Vec::new();
        let mut callback_phase_bodies = Vec::new();
        let mut generic_field_loops = Vec::new();
        let mut deferred_list_sizes = Vec::new();
        let mut inferred_keys: HashMap<(usize, usize), Vec<TermKey>> = HashMap::new();
        let mut expectations = Vec::with_capacity(module.declarations.len());
        let mut expect_selected = Vec::with_capacity(module.declarations.len());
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
                header.flow.bound = header.bindings();
                header.check_declaration_size_expressions();
                header.check_configured_law_defaults();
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
                            .report_calls(reports, Part::Body)
                            .record_direct_anonymous(&direct);
                    typer.results.deferred_type_fit = Some(&deferred_fit);
                    typer.results.generic_field_loop = Some(&generic_field_loop);
                    if signature.generics.is_empty() {
                        typer = typer.record_resolved_written(&resolved_written);
                    } else {
                        typer.results.inferred_keys = Some(&body_inferred_keys);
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
                            .report_calls(reports, Part::Body)
                            .record_direct_anonymous(&direct);
                    typer.results.deferred_type_fit = Some(&deferred_fit);
                    typer.results.generic_field_loop = Some(&generic_field_loop);
                    if signature.generics.is_empty() {
                        typer = typer.record_resolved_written(&resolved_written);
                    } else {
                        typer.results.inferred_keys = Some(&body_inferred_keys);
                    }
                    if crate::phases::is_source(program, declaration) {
                        typer.source()
                    } else {
                        typer.node_body()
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
                            .report_calls(reports, Part::Body)
                            .record_direct_anonymous(&direct);
                    typer.results.deferred_type_fit = Some(&deferred_fit);
                    typer.results.generic_field_loop = Some(&generic_field_loop);
                    if signature.generics.is_empty() {
                        typer = typer.record_resolved_written(&resolved_written);
                    } else {
                        typer.results.inferred_keys = Some(&body_inferred_keys);
                    }
                    let reported = typer.results.diagnostics.len();
                    let (body, pending) = typer.graph();
                    if typer.selection.unsettled_callback_pair() {
                        callback_phase_bodies.push((index, position));
                        typer.check_open_pair_reports(found, reported);
                    }
                    if typer.results.unsettled_list_size {
                        deferred_list_sizes.push((index, position));
                    }
                    if !typer.sources.is_empty() {
                        graph_sources.push((declaration.typing_owner(), typer.sources));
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
                inferred_keys.insert((index, position), body_keys);
            }
            let mut calls = selecting.take();
            if let Some(body) = &body {
                candidates::record_tag_tests(body, &mut calls);
            }
            bodies.push(body);
            selected.push(calls);
            graph_return_checks.push(check_return);
            // FN-20: the `expect` lines, read where the declaration is.
            let (lines, calls) = match module.details.get(position) {
                Some(Detail::Callable(signature))
                    if expectations::has_lines(program, declaration) =>
                {
                    // UNIT-8: a condition's directly invoked anonymous
                    // function keeps its body, as a body's does, so the
                    // cycle check reads the calls in it.
                    let lines =
                        Typer::bare(program, module, declaration, signature, found, diagnostics)
                            .record_direct_anonymous(&direct)
                            .expectations(module.phases.get(position).copied().flatten());
                    // GEN-7: the candidate a condition's call selects in an
                    // instance is no call of the body's: the lines keep
                    // their own, which each instance selects as it places
                    // them (`instance.rs`, #1871).
                    let mut calls = selecting.take();
                    candidates::record_tag_tests(&lines.as_body(), &mut calls);
                    (lines, calls)
                }
                _ => (hir::Expectations::default(), Vec::new()),
            };
            expectations.push(lines);
            expect_selected.push(calls);
        }
        for &(file_index, owner) in &module.instantiations {
            let body = tree.owner(owner);
            let at = Location::new(module.files[file_index].file, body.origin(body.at).span);
            let stand_in = stand_in(&tree, "instantiate", at, file_index, owner, false);
            let mut header = Typer::bare(program, module, &stand_in, &empty, found, diagnostics);
            header.check_declaration_size_expressions();
        }
        // TST-3: "A test is a composition-phase block with assertions."
        // It is no declaration: it has a name, and neither a parameter
        // nor a result, so it is read as a graph of that name with an
        // empty signature.
        let mut test_bodies = Vec::with_capacity(module.tests.len());
        for (owner, test) in module.tests.iter().enumerate() {
            let mut stand_in = stand_in(&tree, &test.name, test.at, test.file, test.owner, true);
            stand_in.test_owner = Some(owner);
            let body_kind = if test.integration {
                BodyKind::IntegrationTest
            } else {
                BodyKind::Test
            };
            let env = Env {
                body: body_kind,
                ..Env::new(program, module, &stand_in, &empty, found)
            };
            let body = Typer::read(env, found.selecting, diagnostics)
                .report_calls(reports, Part::Body)
                .record_resolved_written(&resolved_written)
                .record_direct_anonymous(&direct)
                .test();
            test_bodies.push(body);
        }
        // UNIT-14: the statements an application sets its run's store
        // with are no declaration either. They are read together, as
        // the statements of one block are.
        let store_stand_ins = store_stand_ins(&tree, module);
        let mut store_body = store_stand_ins.first().and_then(|first| {
            let env = Env {
                body: BodyKind::ApplicationStore,
                ..Env::new(program, module, first, &empty, found)
            };
            Typer::read(env, found.selecting, diagnostics)
                .report_calls(reports, Part::Body)
                .record_resolved_written(&resolved_written)
                .record_direct_anonymous(&direct)
                .store(&module.store, &store_stand_ins)
        });
        // RUN-1, RUN-6: an application's run statement reads the
        // run configuration injected in the statements before it.
        let mut run_body = module.run.as_ref().and_then(|run| {
            let stand_in = stand_in(&tree, "run", run.at, run.file, run.owner, false);
            Typer::new(program, module, &stand_in, &empty, found, diagnostics)
                .report_calls(reports, Part::Body)
                .record_resolved_written(&resolved_written)
                .record_direct_anonymous(&direct)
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
            if module.has_paired_default_names() {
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
                            .report_calls(reports, Part::Default)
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
                            .report_calls(reports, Part::Default)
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
        // FN-20, FN-14, FN-17: a condition's calls are finished as a
        // body's are, its callback captures given as runtime arguments,
        // before the instances it asks for are made. A condition is value
        // code, in a graph too: it reads only what is fixed then.
        for lines in expectations
            .iter_mut()
            .filter(|lines| !lines.lines.is_empty())
        {
            let mut body = lines.as_body();
            lifting::record(program, &mut body, false);
            *lines = lines.with_body(body);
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
        program.modules[index].expectations = expectations;
        program.modules[index].selecting = selected;
        program.modules[index].expect_selecting = expect_selected;
        program.modules[index]
            .direct_anonymous
            .extend(direct.into_inner());
        program.modules[index].graph_return_checks = graph_return_checks;
        program.graph_sources.extend(graph_sources);
        program.generic_field_loops.extend(generic_field_loops);
        program.deferred_type_fits.extend(deferred_type_fits);
        program.callback_phase_bodies.extend(callback_phase_bodies);
        program.deferred_list_sizes.extend(deferred_list_sizes);
        program.extend_inferred_key_exprs(inferred_keys);
    }
    // FMT-3, UNIT-13: plan a module-constant pattern now that the typed
    // bodies it calls exist, before an operator's planned default is
    // inherited by its candidates (GEN-6, UNIT-7, #1709).
    format_calls::retry_module_patterns(program, diagnostics, reports);
    // GEN-3: a `requires` not told where a call passes on a generic
    // parameter of its own is told where each call gives that one.
    operators::inherit_configuration_defaults(program);
    let (const_demands, runtime_store_keys, generic_store_bodies, changing_store_slots) =
        crate::const_inputs::demands(program);
    program.const_demands = const_demands;
    program.set_runtime_store_keys(runtime_store_keys);
    program.generic_store_bodies = generic_store_bodies;
    program.changing_store_slots = changing_store_slots;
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
/// resolved during body typing, by owner and term.
type ResolvedWritten = Vec<(crate::body::TermKey, Type)>;

/// The body and the evidence from the same GEN-7 reading.
pub(crate) struct InstanceRead {
    /// The checked expressions and statements.
    pub(crate) body: hir::Body,
    /// The arms selected by this instance (CTRL-16).
    pub(crate) branches: Vec<Location>,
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

/// FN-20, GEN-7: the `expect` lines of `declaration` read again with
/// the concrete types and inputs of an instance, as
/// [`reread_instance_body`] reads its body: what only the instance
/// decides is read and judged there, the type a selected candidate gives
/// and each use of it (I3), the failure type of its result, a dependent
/// pattern, the labels of a `switch` and a pack's entries. What reading
/// them so reports is put in `diagnostics`, and gives `None`.
pub(crate) fn reread_instance_expectations(
    program: &Program,
    (module, declaration): (usize, usize),
    (signature, map): (&Signature, &[(Location, &crate::Argument)]),
    inputs: crate::InstanceInputs<'_>,
    project: &dyn Fn(&Type) -> Type,
    diagnostics: &mut Diagnostics,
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
            let lines = Typer::from_env(env, found.selecting, &mut reports).expectations(phase);
            let failed = reports.has_errors();
            for report in reports.as_slice() {
                if !diagnostics.as_slice().contains(report) {
                    diagnostics.emit(report.clone());
                }
            }
            (!failed).then_some(lines)
        },
    )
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
    let store = &program.body_tree;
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
        pack_key_branches(store, declared.typing_owner())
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
    let env = Env {
        inputs: InstanceInputs {
            arguments: Some(map.iter().map(|(at, arg)| (*at, (*arg).clone())).collect()),
            absent_type_uses: Some(&projected.absent_type_uses),
            guarded_pack_faults: Some(&projected.guarded_pack_faults),
            const_inputs: &const_inputs,
            pack_inputs: inputs.pack_inputs.map(|values| PackInputs {
                values,
                types: &pack_types,
            }),
            pack_functions: inputs.functions,
            ..InstanceInputs::default()
        },
        ..Env::new(program, owner, declared, &reading, found)
            .with_test_candidates(inputs.test_candidates)
    };
    read(env, found, &reading)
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
    let selected = RefCell::new(Vec::new());
    typer.results.selected_pack_branches = Some(&selected);
    // FN-17, GEN-17: a concrete pack may reveal a pair that the source
    // reading could not visit. Use this instance's actual callback bindings.
    let (body, sources) = if owner.phases[declaration] == Some(Phase::Graph) {
        let open = typer.mark_open_instance_captures();
        let before = typer.results.diagnostics.len();
        let (body, _) = typer.graph();
        if open && typer.selection.unsettled_callback_pair() {
            typer.check_open_pair_reports(found, before);
            // The independent reading supplies both the branches and the uses.
            selected.borrow_mut().clear();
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
    if let Some((scope, reports)) = comparison
        && let Some(equalities) = &mut program.instance_set.borrow_mut().test_equalities
    {
        equalities.record(scope, reports);
    }
    Some(InstanceRead {
        body: body?,
        branches: selected.into_inner(),
        sources,
    })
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
    Typer::read(env, found.selecting, &mut diagnostics).body_at_phase(module.phases[position])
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

/// CTRL-16: written branch sites of conditionals guarded by pack membership.
pub(crate) fn pack_key_branches(store: &BodyStore, owner: OwnerId) -> Vec<WrittenSite> {
    let body = store.owner(owner);
    use crate::body::terms::Match;
    let mut branches = Vec::new();
    let extras = walk::extras(body);
    for node in walk::written(body, walk::roots(body)) {
        if body.origin(node.site).form == WrittenForm::If
            && let Term::Select { arms, .. } = body.term(node.term)
            && let Some(Match::Boolean(test)) = arms.first().map(|arm| &arm.test)
            && walk::form(body, walk::ungrouped(body, *test)) == WrittenForm::PackKeyMembership
        {
            for used in arms.iter().map(|arm| arm.body).chain(
                extras
                    .get(&node.site)
                    .into_iter()
                    .flat_map(|extra| extra.iter().copied()),
            ) {
                let origin = walk::own(body, used).at;
                if body.origin(origin).is_written() {
                    branches.push(WrittenSite { owner, origin });
                }
            }
        }
    }
    for &child in &body.children {
        branches.extend(pack_key_branches(store, child));
    }
    branches
}

/// The stand-ins an application's store statements are read under, one
/// for each statement, in order (UNIT-14).
///
/// Each statement is an owner of its own, with its own site index, so
/// each is read under its own owner, and `Typer::node_at` finds a
/// statement's written nodes in that statement's syntax (#1469). The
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

/// Reads one value function.
struct Typer<'a> {
    /// The fixed context shared by this read and its helpers.
    env: Rc<Env<'a>>,
    /// Typed operands whose written uses survive a trial or settlement.
    sources: ReadSources,
    /// The outputs produced by the read and their rollback journal.
    results: Results<'a>,
    /// Immediate-call values and observations local to an anonymous body.
    anonymous_flow: Option<AnonymousFlow>,
    /// The kind of body and the context of the current read.
    modes: Modes,
    /// The locals, facts and control state of the current read.
    flow: Flow,
    /// Known immutable graph bindings needed by direct anonymous calls.
    /// Initialized only for a graph that writes such a call.
    graph_immediate_values: OnceCell<Option<ImmediateBindings>>,
    /// Candidate lookup and callback phase evidence for the read.
    selection: Selector<'a, calls::PairPhases>,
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
    /// The active requirement tests and their rollback state.
    solver: Solver,
    /// The requirements found to have no answer for a tie on a nullable
    /// operand (GEN-5, GEN-16).
    nullable_ties: nullable_ties::NullableTies,
    /// The readings of the construct being read, kept to be used again
    /// where their node is read in the same context (#1039).
    readings: readings::Readings<'a>,
    /// The values of the module constants this function's constants
    /// have named (UNIT-13): a constant named twice is read once.
    constants: crate::constant::Constants,
    /// Log of `type(...)` cache insertions in `constants`, with their previous
    /// value, so speculative rollbacks (`take_back`) restore the cache cleanly.
    type_query_locations: Vec<(Location, Option<crate::constant::QueryType>)>,
    /// OPS-2, FN-17: a journal of the checked bodies of direct anonymous
    /// calls, by where each is called, one for each typed reading made
    /// while part checks waited ([`Modes::defer_parts`]); `None` drops
    /// those before it for that call. The call keeps no body of its own,
    /// so a lambda kept against a reflected template finds its body's
    /// callbacks here ([`Typer::check_selected_callback`]). Only added
    /// to, so a reading taken back, as an overload's trial (GEN-5), is
    /// cut from it ([`Typer::take_back`]).
    deferred_bodies: Vec<(Location, Option<Vec<hir::Stmt>>)>,
    /// OPS-2, LEX-21: where the operator of each symbol read is written,
    /// by where the whole symbol is: the site a replayed part check
    /// reports at, as its reading reports there. Source structure, so a
    /// reading taken back leaves it as it is.
    symbol_tokens: HashMap<Location, Location>,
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
/// is reported (`reading.limit`), and is never left unjudged.
const REREADS: u32 = 10_000;

/// How many more expressions of a construct may be read a second time
/// for each node of its syntax: see [`REREADS`]. A construct that tries
/// each of its operands once as each candidate's parameter needs about
/// that many, so one that is long and not nested is judged whatever its
/// length.
const REREADS_PER_NODE: u32 = 16;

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

    /// Reads a body after the lexical parameter and application checks.
    fn read(
        env: Env<'a>,
        selecting: &'a RefCell<Vec<Selecting>>,
        diagnostics: &'a mut Diagnostics,
    ) -> Typer<'a> {
        let mut typer = Self::from_env(
            Env {
                body: BodyKind::Ordinary,
                inputs: InstanceInputs::default(),
                ..env.clone()
            },
            selecting,
            diagnostics,
        );
        typer.prepare_body();
        // Header checks use the lexical types. The body gets its fixed inputs afterwards.
        typer.env = Rc::new(env);
        typer
    }

    fn prepare_body(&mut self) {
        for parameter in &self.env.signature.parameters {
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
            self.declare(&parameter.name, parameter.at, kind, ty, true);
        }
        self.flow.bound = self.bindings();
        self.applications();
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
        Self::from_env(
            Env::new(program, module, declaration, signature, tables),
            tables.selecting,
            diagnostics,
        )
    }

    /// Starts a reading with an explicit environment and no local declarations.
    fn from_env(
        env: Env<'a>,
        selecting: &'a RefCell<Vec<Selecting>>,
        diagnostics: &'a mut Diagnostics,
    ) -> Typer<'a> {
        let declaration = env.declaration;
        let rereads = allowance(env.tree().origin(env.read_root()).written_node_count);
        Typer {
            env: Rc::new(env),
            sources: ReadSources::default(),
            results: Results::new(selecting, diagnostics),
            anonymous_flow: None,
            graph_immediate_values: OnceCell::new(),
            deferred_bodies: Vec::new(),
            symbol_tokens: HashMap::new(),
            rereads,
            expressing: 0,
            construct: declaration.at,
            spent: false,
            modes: Modes::default(),
            flow: Flow::default(),
            solver: Solver::default(),
            nullable_ties: nullable_ties::NullableTies::default(),
            readings: readings::Readings::default(),
            selection: Selector::default(),
            constants: Default::default(),
            type_query_locations: Vec::new(),
        }
    }

    /// Records resolved non-generic body written types so `Module::written`
    /// is updated after typing the module.
    fn record_resolved_written(mut self, target: &'a RefCell<ResolvedWritten>) -> Self {
        self.results.resolved_written = Some(target);
        self
    }

    /// Keeps the checked bodies of directly invoked anonymous functions
    /// so the cycle check can read their calls (UNIT-8).
    fn record_direct_anonymous(mut self, target: &'a RefCell<Vec<DirectAnonymous>>) -> Self {
        self.results.direct_anonymous = Some(target);
        self
    }

    /// A type annotation or an explicitly typed constructor in a body.
    fn written_type_at(&mut self, owner: OwnerId, used: Use) -> Option<Cow<'a, Type>> {
        let written = self.env.written_of(owner, used)?;
        self.check_written_type(owner, used);
        if self.env.instance().is_empty() && !self.modes.lexical_default_dependencies {
            self.check_written_size_expressions_at(owner, used);
        }
        if !crate::constant::type_has_deferred_query(written) {
            return Some(Cow::Borrowed(written));
        }
        let at = self.env.program.written_of(owner, used)?.at;
        let resolved = self.resolve_deferred_in_type(at, written);
        self.results
            .record_written(self.env.tree().annotation_key(owner, used), &resolved);
        Some(Cow::Owned(resolved))
    }

    /// The explicit generic arguments of a call or callable reference.
    fn call_arguments_at(&mut self, owner: OwnerId, used: Use) -> Option<&'a CallArguments> {
        let call = self.env.call_of(owner, used)?;
        self.check_written_type(owner, used);
        let written = self.env.program.operand_use(owner, used);
        // GEN-8: a provisional projection reads these arguments again.
        if !call.arguments.is_empty() {
            self.retain_read(Read::Generics, written.at(), written);
        }
        if self.env.instance().is_empty() && !self.modes.lexical_default_dependencies {
            // GEN-8, ERR-9: the entries pair with the arguments in order.
            let mut entries = crate::read::generic_entries(written.body(), used).into_iter();
            for (_, argument) in &call.arguments {
                let source = entries.next().map(|entry| written.to(entry).site());
                if matches!(argument, Argument::Type(_))
                    && let Some(site) = self.carried_site(source)
                {
                    self.check_type_size_at(site);
                }
            }
        }
        Some(call)
    }

    /// Check a written use when the body reads it, including in the
    /// selected branch of a concrete pack condition (GEN-1, CTRL-16).
    fn check_written_type(&mut self, owner: OwnerId, used: Use) {
        if let Some((at, fault)) = self.env.guarded_fault(owner, used) {
            self.pack_member_fault(*at, fault);
        }
        if let Some(at) = self.env.absent_type(owner, used) {
            self.results.diagnostics.emit(absent_type_argument(at));
        }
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

    /// The current function's result, which is the anonymous function's
    /// while reading its body (FN-7, CTRL-5).
    fn result_type(&self) -> Option<&Type> {
        self.env.anonymous.as_ref().map_or_else(
            || self.env.signature.result.as_ref(),
            |scope| scope.result.as_ref(),
        )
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
        let local = self.flow.locals.len();
        self.flow.locals.push(Local {
            name: name.to_string(),
            at,
            kind,
            ty,
            category: ValueCategory::Value,
        });
        self.flow.assigned.push(assigned);
        self.flow.declared.insert(at, local);
        local
    }

    /// Installs the lexical scope used for operator selection in an instance.
    /// Contextual operands can read these bindings by name (EXPR-5, GEN-7).
    fn use_instance_locals(&mut self, locals: Vec<Local>) {
        self.flow.locals = locals;
        self.index_instance_locals();
    }

    /// Rebuilds lookup tables for the concrete locals of the current graph.
    fn index_instance_locals(&mut self) {
        self.flow.declared = self
            .flow
            .locals
            .iter()
            .enumerate()
            .map(|(id, local)| (local.at, id))
            .collect();
        self.flow.assigned = vec![true; self.flow.locals.len()];
    }

    /// What a reading may change, as it stands now: see
    /// [`Typer::take_back`].
    fn mark(&self) -> Mark {
        Mark {
            results: self.results.mark(),
            patterns: self.env.program.pattern_mark(),
            reported_parts: self.env.program.reported_parts.borrow().len(),
            flow: self.flow.clone(),
            type_queries: self.type_query_locations.len(),
            deferred_bodies: self.deferred_bodies.len(),
            immediate_calls: self
                .anonymous_flow
                .as_ref()
                .map_or(0, |scope| scope.immediate_calls.len()),
            selection: self.selection.mark(),
            solver: self.solver.mark(),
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
    fn take_back(&mut self, mut mark: Mark, keep_flow: bool) -> bool {
        self.selection.restore_unsettled(mark.selection);
        self.env.program.restore_patterns(mark.patterns);
        // OPS-2, GEN-7: a part a taken-back reading reported is no
        // report the declaration made.
        self.env
            .program
            .reported_parts
            .borrow_mut()
            .truncate(mark.reported_parts);
        let clean = self.results.take_back(&mark.results);
        self.restore_type_queries(mark.type_queries);
        self.deferred_bodies.truncate(mark.deferred_bodies);
        self.restore_read(&mut mark, keep_flow);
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
    /// body or a tentative read and consumes the saved flow. The current
    /// diagnostics stand.
    fn restore_read(&mut self, mark: &mut Mark, keep_flow: bool) {
        if let Some(scope) = self.anonymous_flow.as_mut() {
            scope.immediate_calls.truncate(mark.immediate_calls);
        }
        let local_count = mark.flow.locals.len();
        // TIME-1: a child lifted into a discarded local is dropped with it,
        // and a later read of the child takes a local of its own.
        if let Some(lift) = self
            .anonymous_flow
            .as_mut()
            .and_then(|scope| scope.lift.as_mut())
        {
            lift.reads.retain(|child| child.input < local_count);
        }
        if self.flow.locals.len() > local_count {
            // A later declaration can reuse the number of a discarded local.
            if let Some(known) = self
                .anonymous_flow
                .as_mut()
                .and_then(|scope| scope.immediate_values.as_mut())
            {
                known.retain(|(local, _)| *local < local_count);
            }
            if let Some(known) = self
                .graph_immediate_values
                .get_mut()
                .and_then(Option::as_mut)
            {
                known.retain(|(local, _)| *local < local_count);
            }
        }
        self.flow.restore(std::mem::take(&mut mark.flow), keep_flow);
        self.selection.restore_role(mark.selection, keep_flow);
        self.solver.restore(&mark.solver);
    }

    /// True when one more expression of the construct being read may be
    /// read a second time, which this counts.
    ///
    /// Where the construct's allowance is spent, it is reported once
    /// (`reading.limit`) and this is false. The last of the
    /// allowance is not given, so `rereads` is 0 only once that report
    /// is made: a call a site then leaves unjudged for want of a reading
    /// is in a construct that is rejected (ERR-9).
    ///
    /// A speculating run of [`Typer::flip_check`] re-reads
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
        if !self.spent && !self.solver.is_speculating() {
            self.spent = true;
            self.results.diagnostics.emit(
                crate::error(
                    hgl_diagnostics::Category::Type,
                    crate::codes::READING_LIMIT,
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
    fn begin_construct(&mut self, site: WrittenSite) -> Option<Construct> {
        if self.expressing > 0 {
            return None;
        }
        let outer = Construct {
            rereads: self.rereads,
            spent: self.spent,
            at: self.construct,
        };
        let origin = self.env.tree().origin(site);
        self.rereads = allowance(origin.written_node_count);
        self.spent = false;
        self.construct = Location::new(self.env.file, origin.span);
        self.readings.clear();
        Some(outer)
    }

    /// Takes up again the construct `outer` that [`Typer::begin_construct`]
    /// gave back: a statement in a block a statement holds, `if c { ... }`,
    /// spends none of the allowance of the one that holds it.
    fn end_construct(&mut self, outer: Option<Construct>) {
        if let Some(outer) = outer {
            self.readings.clear();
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
fn allowance(nodes: u32) -> u32 {
    REREADS.saturating_add(nodes.saturating_mul(REREADS_PER_NODE))
}

/// `bool`.
const BOOL: Type = Type::Scalar(Scalar::Bool);

/// A part reported as having no one `==`, by declaration and comparison
/// site ([`Program::reported_parts`]).
pub(crate) type ReportedPart = (crate::body::OwnerId, Location, Type);

/// What a reading may change, at one moment: see [`Typer::take_back`].
struct Mark {
    /// The reading's result and diagnostic checkpoint.
    results: ResultsMark,
    /// Deferred module patterns before the reading (FMT-3).
    patterns: usize,
    /// How many parts the declaration's readings have reported
    /// ([`Program::reported_parts`]).
    reported_parts: usize,
    /// The flow state when the reading started.
    flow: Flow,
    /// How many `type(...)` cache insertions have been logged.
    type_queries: usize,
    /// How long the journal of deferred direct-call bodies was.
    deferred_bodies: usize,
    /// Number of direct-call bodies kept by the enclosing immediate read.
    immediate_calls: usize,
    /// Selection observations that a tentative read can change.
    selection: SelectionMark,
    /// Requirement observations that a tentative read can change.
    solver: SolverMark,
    /// All other non-cache state, retained only where debug assertions run.
    #[cfg(debug_assertions)]
    rollback: Box<RollbackState>,
}

/// Every non-cache field whose value a taken-back reading must leave alone,
/// apart from the flow deliberately retained by `keep_flow`. Caches and the
/// re-read budget intentionally survive speculative readings.
#[cfg(debug_assertions)]
struct RollbackState {
    env: usize,
    anonymous_immediate_values: Option<ImmediateBindings>,
    anonymous_immediate_calls: Option<Vec<(Location, usize)>>,
    modes: Modes,
    flow: Flow,
    solver: Solver,
    selection: selection::SelectionSnapshot<calls::PairPhases>,
    results: read_results::ResultsState,
}

#[cfg(debug_assertions)]
impl RollbackState {
    fn of(typer: &Typer<'_>) -> Self {
        Self {
            env: Rc::as_ptr(&typer.env) as usize,
            anonymous_immediate_values: typer
                .anonymous_flow
                .as_ref()
                .and_then(|scope| scope.immediate_values.clone()),
            anonymous_immediate_calls: typer.anonymous_flow.as_ref().map(|scope| {
                scope
                    .immediate_calls
                    .iter()
                    .map(|(at, call)| (*at, std::rc::Rc::as_ptr(call) as usize))
                    .collect()
            }),
            modes: typer.modes.clone(),
            flow: typer.flow.clone(),
            solver: typer.solver.clone(),
            selection: typer.selection.snapshot(),
            results: typer.results.snapshot(),
        }
    }

    fn check(mut self, typer: &Typer<'_>, keep_flow: bool) {
        let mut current = Self::of(typer);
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
        if keep_flow {
            current.selection.keep_role_evidence(&self.selection);
        }
        unchanged!(
            env,
            anonymous_immediate_values,
            anonymous_immediate_calls,
            modes,
            solver,
            selection,
        );
        self.flow.check(&mut current.flow, keep_flow, &mut changed);
        self.results.check(&current.results, &mut changed);
        assert!(
            changed.is_empty(),
            "a taken-back reading changed non-cache state at {:?}: {changed:?}",
            typer.env.declaration.at,
        );
    }
}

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
    /// Every child of this type with children is valid, one level deep:
    /// `all_valid(parts)`, which "admits every child" (TIME-1).
    AllValid(children::ChildPath),
    /// This child of a type with children is valid: `valid(parts[1])`,
    /// which admits "that one" (TIME-1).
    ChildValid(children::ChildPath),
    /// A guard selects an entry, but its key needs the instance (GEN-7).
    DeferredPackGuard { pack: LocalId, all_valid: bool },
    /// A guard names a child of this entry before its shape is fitted.
    /// The instance still checks the child's own admission (TIME-4, GEN-7).
    DeferredChildGuard { pack: LocalId, key: hir::PackKey },
}
