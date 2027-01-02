//! The walk of the instances a program's calls make, after body typing, in
//! layer 14: the calls each body makes, the `requires` of every instance
//! they reach, and the reports at the calls that make it (GEN-3, GEN-7,
//! GEN-16).
//!
//! The record of one call ([`Made`]), what it gives in an instance's body and
//! how a report is told at the calls that make the instance are in
//! `values/requirements/instances`.

use crate::const_inputs::ConstInputReads;
use crate::obligations::ObligationReads;
use crate::substitution::Specialization;
use crate::values::inference::ContextualPacks;
use crate::values::instance_requests::InstanceRequests;
use crate::values::operands::{DeclarationOperands, SourceOperands};
use crate::values::tables::BranchTables;
use crate::values::type_queries::InstanceQueries;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::ControlFlow;
use std::rc::Rc;

use hgl_diagnostics::{Code, Diagnostic, Diagnostics, Location, Severity};

use super::candidates::AtInstance;
use super::dependent_packs::PackTypes;
use super::fit::placed;
use super::law_calls::{LexicalLaws, callback_law, function_laws};
use super::part_equalities::compared_by_parts;
use super::requirements::branch_types::{self, InstanceBranches};
use super::requirements::instances::{
    ConstArguments, Given, InstanceCallRejections, InstanceChain, InstanceFaults, InstanceRoot,
    Made, MakingPath, OtherRoutes, PACK_GROWTH, PackShape, Parent, RepeatedCall, ToldPaths,
    answered_in, applied_in, applies_arguments, argument_fails, blames_outside_instance,
    body_already_reported, computed, contains_location, emit_at_outer_calls, emit_instance_report,
    emit_label_report, given_in, has_generic_value_label, instance_key, made_arguments,
    made_inputs, make_call, name_other_routes, packs_pass_on, passes_on, past_pack_growth_limit,
    past_the_limit, place_packs, project_members, rejected_instance, report_instance_result_uses,
    spread_call, substitution_exceeded,
};
use super::requirements::{
    LawAnswer, all_known, default_passes_arguments, fields, line_reports, rejected_call, required,
    resolved_default_argument,
};
use super::{PartEqualities, Typer, lifting};
use crate::body::{
    Term, TermKey,
    terms::{Head, IterationKind},
};
use crate::codes;
use crate::declared::substitute_within;
use crate::hir::{self, Callee, Expr, ExprKind};
use crate::instance_set::{
    InstanceKey, bounded_instance_key, called_or_referenced, visit_anonymous_bodies,
    walk_nested_calls,
};
use crate::program::{DeclarationKind, Home, LocalKind, Phase, Program, Typed};
use crate::types::{
    Argument, Constant, ConstantValue, Detail, GenericKind, GenericParameter, InstantiationRequest,
    Signature, Type,
};
use crate::values;

/// The generic parameters that the declaration of `detail` writes.
fn generics_of(detail: &Detail) -> &[GenericParameter] {
    match detail {
        Detail::Callable(signature) => &signature.generics,
        Detail::Struct(read) => &read.generics,
        _ => &[],
    }
}
/// Collects top-level instance roots from `module`'s statements, tests, run
/// body, and constants.
fn collect_module_roots(program: &Program, module: &crate::Module, given: &mut Vec<Made>) {
    for (home, typed) in module.typed() {
        if let (Home::Test(_) | Home::Store | Home::Bind(_), Typed::Body(body)) = (home, typed) {
            made_in(program, module, None, body, given);
        }
    }
    // A struct a type written in a test's statements applies, a
    // local's `Outer<i64>?` among them, as one written in a
    // declaration is, with the test's candidates in view (TST-1). A
    // declaration written in the test is the declaration walk's: its
    // `Outer<T>?` is told for each instance.
    let scope = crate::TestCandidateScope::of(program, module, true);
    // Its helpers have separate owners and check their own types.
    for test in &module.tests {
        for (at, ty) in unselected_types(program, test.owner) {
            applied_in(program, ty, at, scope, given);
        }
    }
    if let Some(run) = &module.run_body {
        made_by(program, &run.call, given);
    }
    for constant in module.constants.iter().flatten() {
        made_by(program, &constant.value, given);
    }
}

/// The calls in the defaults that the declaration at `position` of `module`
/// writes, whose generic parameters are `declared`, added to `made`.
fn calls_in_defaults(
    program: &Program,
    (module, position): (usize, usize),
    declared: &[Location],
    made: &mut Vec<Made>,
) {
    let unit = &program.modules[module];
    for (slot, default) in unit
        .defaults
        .get(position)
        .into_iter()
        .flatten()
        .enumerate()
    {
        let Some(default) = default else { continue };
        if !unit.declarations[position].declares_default(default) {
            continue;
        }
        let checks_on_omission = match unit.details.get(position) {
            Some(Detail::Callable(signature)) => {
                signature.parameters.get(slot).is_some_and(|parameter| {
                    values::operator_defaults::follows_omitted_default(parameter, default, declared)
                })
            }
            Some(Detail::Struct(_)) => !declared.is_empty(),
            _ => false,
        };
        if checks_on_omission {
            // UNIT-8, TYPE-5: name resolution and dependencies have
            // already checked the written default. A generic-dependent
            // helper is made only where this default is used.
            let mut default_calls = Vec::new();
            made_by(program, &default.value, &mut default_calls);
            made.extend(
                default_calls
                    .into_iter()
                    .filter(|call| !default_passes_arguments(call, declared)),
            );
        } else {
            made_by(program, &default.value, made);
        }
    }
}

/// Checks `GEN-7` body obligations for the adaptor instantiations in `calls`,
/// such as applied generic bindings whose instances lowering did not make
/// (SVC-35, GEN-7).
pub(crate) fn check_bind_instances(
    program: &Program,
    calls: &[&Expr],
    diagnostics: &mut Diagnostics,
) {
    let mut given = Vec::new();
    for call in calls {
        made_by(program, call, &mut given);
    }
    if given.is_empty() {
        return;
    }
    let source = independent_source_bodies(program);
    instances_hold(program, given, &source, None, 0, diagnostics);
}

/// [`check_bind_instances`] for the one call of a `bind`. True where it
/// rejects the call, also where `diagnostics` has the report already, from
/// an earlier check of the same `bind` (ERR-9).
pub(crate) fn bind_instance_rejected(
    program: &Program,
    call: &Expr,
    diagnostics: &mut Diagnostics,
) -> bool {
    let mut given = Vec::new();
    made_by(program, call, &mut given);
    if given.is_empty() {
        return false;
    }
    let source = independent_source_bodies(program);
    let is_error = |report: &Diagnostic| report.severity == Severity::Error;
    // It tells into the caller's sink, where a fault that two instances of
    // one `bind` have is told once and names both (GEN-7p).
    let before = diagnostics.len();
    instances_hold(program, given.clone(), &source, None, 0, diagnostics);
    let told = diagnostics.as_slice().get(before..).unwrap_or_default();
    if told.iter().any(is_error) {
        return true;
    }
    if !diagnostics.has_errors() {
        return false;
    }
    // The sink has errors, and one of them can be what this walk found. A walk
    // into a sink of its own says so, wherever the fault is told. It keeps the
    // caller's reports for `declaration_rejects`, which skips off-site instance
    // reports on its own (`blames_outside_instance`).
    let declared = diagnostics.as_slice().to_vec();
    let mut found = Diagnostics::new();
    walk_instances(
        program,
        given,
        &source,
        (false, None),
        0,
        Some(&declared),
        &mut found,
    );
    found.has_errors()
}

/// GEN-7p, ERR-9: a call rejected as a generic constant is absent from
/// the lowered body. Check its own instance before blaming the enclosing
/// argument. Keep the constant diagnostic if the instance succeeds.
pub(in crate::values) fn check_constant_calls(
    program: &Program,
    source: &IndependentSourceBodies,
    diagnostics: &mut Diagnostics,
) {
    use crate::values::written::OperandUses;
    let refused: HashSet<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|report| report.code == Code::Catalogued(codes::GENERIC_ARGUMENT_CONSTANT))
        .map(|report| report.primary)
        .collect();
    if refused.is_empty() {
        return;
    }
    let _apart = program.read_apart();
    let mut enclosing = HashMap::new();
    let mut made = Vec::new();
    for module in &program.modules {
        let mut readers = None;
        for (key, call) in module.applications() {
            if !call.arguments.iter().any(|(at, _)| refused.contains(at)) {
                continue;
            }
            let Some(declaration) = module
                .declarations
                .iter()
                .find(|d| d.owner == Some(key.owner()))
            else {
                continue;
            };
            let body = program.body_tree.owner(key.owner());
            let used = crate::body::Use {
                term: key.term(),
                at: body.term_site(key.term()),
            };
            for (entry, (at, _)) in crate::read::generic_entries(body, used)
                .into_iter()
                .zip(&call.arguments)
            {
                if !refused.contains(at)
                    || !crate::body::walk::reached(body, [entry])
                        .iter()
                        .any(|part| {
                            matches!(
                                body.term(part.term),
                                Term::Apply {
                                    head: Head::Callable(_),
                                    ..
                                }
                            )
                        })
                {
                    continue;
                }
                let readers = readers
                    .get_or_insert_with(|| values::tables::BareReaders::new(program, module));
                let mut reports = Diagnostics::new();
                let expr = readers
                    .reader(declaration, &mut reports)
                    .expression_use(program.operand_use(key.owner(), entry), None);
                if !reports.has_errors() {
                    // made_by walks calls inside operators and aggregates too.
                    let start = made.len();
                    made_by(program, &expr, &mut made);
                    for inner in &made[start..] {
                        if contains_location(*at, inner.at) {
                            enclosing.insert(inner.at, *at);
                        }
                    }
                }
            }
        }
    }
    if made.is_empty() {
        return;
    }
    let mut reports = Diagnostics::new();
    instances_hold(program, made, source, None, 0, &mut reports);
    for report in reports.as_slice() {
        if report.severity != Severity::Error {
            continue;
        }
        let Some(&argument) = enclosing.get(&report.primary) else {
            continue;
        };
        if let Some(index) = diagnostics.as_slice().iter().position(|old| {
            old.primary == argument
                && old.code == Code::Catalogued(codes::GENERIC_ARGUMENT_CONSTANT)
        }) {
            diagnostics.remove(index);
        }
        diagnostics.emit(report.clone());
    }
}

/// GEN-7, ERR-10: a concrete call that needs no further checking
/// uses the declaration's body and conditions if its arguments fit.
/// An error fitting its result to another call is independent (EXPR-5).
fn declared_call(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    rejected: bool,
) {
    // A required operation has no declaration until its candidate is known.
    if !rejected
        && let Some(unit) = program.modules.get(module)
        && unit.bodies.get(declaration).is_some_and(Option::is_some)
        && all_known(generics)
    {
        unit.warning_reads
            .borrow_mut()
            .push(crate::program::WarningRead::DeclaredCall { declaration });
    }
}

/// Tells the `requires` of each instance a call makes.
///
/// GEN-3: "A call of a function whose `requires` does not hold with the
/// generic arguments the call resolves is rejected." A call in a
/// generic body that passes on a parameter of its own, `one_only<Y>(v)`
/// in `outer<const Y: f64>`, resolves its arguments where a call gives
/// `Y` a value: `outer<2.0>(5.0)` makes `one_only<2.0>`, whose
/// `requires X == 1.0` does not hold. What is not told where the
/// generic body is read is told here, for each call that gives every
/// argument, through calls at any depth, and is reported at that call.
/// Not told is never taken to hold: one still not told for a constant
/// this compiler does not work out is reported too.
///
/// The first `read` of `diagnostics` are what reading the declarations
/// reported. When `store_keys` is `None`, only the roots supplied in
/// `given` are walked (SVC-35, GEN-7).
pub(in crate::values) fn instances_hold(
    program: &Program,
    given: Vec<Made>,
    source: &IndependentSourceBodies,
    store_keys: StoreKeys<'_>,
    read: usize,
    diagnostics: &mut Diagnostics,
) {
    let whole_program = store_keys.is_some();
    walk_instances(
        program,
        given,
        source,
        (whole_program, store_keys),
        read,
        None,
        diagnostics,
    );
}

/// Checks the instances that `requests` make, each at every `instantiate`
/// that asks for it, as a call that
/// writes the same arguments checks its own, and adds their uses of store
/// keys to `store_keys` (GEN-7, GEN-8, TIME-12).
pub(in crate::values) fn check_requests(
    program: &Program,
    requests: Vec<InstantiationRequest>,
    store_keys: &mut crate::store_keys::KeyUses,
    diagnostics: &mut Diagnostics,
) {
    let given: Vec<_> = requests
        .into_iter()
        .map(|request| Made {
            rejected: false,
            callee: request.target,
            generics: request.generics,
            type_packs: request.type_packs,
            defaulted: Vec::new(),
            constants: ConstArguments::default(),
            answers: request.requirements,
            laws: Vec::new(),
            test_candidates: request.test_candidates,
            required: None,
            at: request.at,
            via: None,
        })
        .collect();
    if given.is_empty() {
        return;
    }
    let source = independent_source_bodies(program);
    let read = diagnostics.len();
    let keys = (false, Some(store_keys));
    walk_instances(program, given, &source, keys, read, None, diagnostics);
}

/// [`instances_hold`], from `given` and, with `whole_program`, from every call
/// the program makes. `declared` is what the declarations reject, where that is
/// not what `diagnostics` has at the start.
fn walk_instances(
    program: &Program,
    mut given: Vec<Made>,
    source: &IndependentSourceBodies,
    (whole_program, store_keys): (bool, StoreKeys<'_>),
    read: usize,
    declared: Option<&[Diagnostic]>,
    diagnostics: &mut Diagnostics,
) {
    let declared_reports = diagnostics.len();
    let suppress_independent = whole_program || store_keys.is_some();
    let bodies = BodyCalls::collect(
        program,
        source,
        (whole_program, suppress_independent),
        &mut given,
        diagnostics,
    );
    let reached = Reached::of(program, bodies);
    let roots = reached.group_roots(program, given, diagnostics);
    if roots.is_empty() {
        return;
    }
    let walk = InstanceWalk {
        program,
        source,
        reached,
        tables: program.modules.iter().map(values::tables).collect(),
        empty: Signature {
            generics: Vec::new(),
            parameters: Vec::new(),
            result: None,
            reference: false,
        },
        module_constants: crate::constant::Constants::default(),
        declared,
        declared_reports,
        read,
    };
    let mut reports = WalkReports {
        told: HashSet::new(),
        faults: InstanceFaults::new(),
        rejected_calls: InstanceCallRejections::default(),
        store_keys,
        diagnostics,
    };
    for (root, all_calls) in roots {
        walk.follow_root(root, &all_calls, &mut reports);
    }
    reports.rejected_calls.emit(reports.diagnostics);
}

/// The generic parameters of `(module, declaration)`, by where each
/// is declared.
fn own_parameters(program: &Program, (module, declaration): (usize, usize)) -> Vec<Location> {
    match program.modules[module].details.get(declaration) {
        Some(Detail::Callable(signature)) => signature.generics.iter().map(|g| g.at).collect(),
        Some(Detail::Struct(read)) => read.generics.iter().map(|g| g.at).collect(),
        _ => Vec::new(),
    }
}

/// The calls the bodies of a program make, and what each body leaves to
/// its instances: the first step of [`instances_hold`]. Each declaration is
/// given by its module and its place there.
#[derive(Default)]
struct BodyCalls {
    /// What each body makes that passes on a parameter of its own, by the
    /// declaration it is the body of.
    passed: HashMap<(usize, usize), Vec<Made>>,
    /// The calls of each body that are roots of their own.
    independent_roots: HashMap<(usize, usize), HashSet<(Location, InstanceKey)>>,
    /// The declarations whose body gives a callee a generic argument it
    /// works out from its own generic parameters.
    computing: HashSet<(usize, usize)>,
    /// Those whose operator defaults an instance selects.
    configured: HashSet<(usize, usize)>,
    /// Those whose body reads an endpoint of the node.
    endpoint_reads: HashSet<(usize, usize)>,
    /// Those with an index that depends on a generic parameter.
    dependent_indices: HashSet<(usize, usize)>,
    /// Those with formatting that depends on a generic parameter.
    dependent_patterns: HashSet<(usize, usize)>,
    /// The declarations whose body has a `switch` label that names a
    /// generic value parameter (CTRL-12), itself or in a constant
    /// expression of it (GEN-8): what it comes to is only an instance's
    /// (GEN-13), and two labels of one value reject there (CTRL-6).
    /// Each concrete call of one is a root to check.
    generic_value_labels: HashSet<(usize, usize)>,
    /// The `expect` lines of each declaration that writes some (FN-20).
    declared_lines: HashMap<(usize, usize), LineCalls>,
}

/// What sorting the calls of one declaration reads of it
/// ([`BodyCalls::sort_calls`]).
struct CallSource {
    /// Its generic parameters.
    declared: Vec<Location>,
    /// The values of its fields (GEN-10h).
    fields: Vec<Location>,
    /// Whether its body forwards a pack's entries (FN-19).
    forwarding: bool,
    /// How many of the calls the body makes; they come first.
    body_calls: usize,
    /// The places of the calls its `expect` lines make.
    line_calls: std::ops::Range<usize>,
    /// Where its body has a provisional result, the calls that do not
    /// follow from it.
    independent: Option<HashSet<(Location, InstanceKey)>>,
    /// Its `expect` lines.
    lines: Option<LineCalls>,
    /// Where the structs that its written types apply begin, the last calls.
    types_from: usize,
    /// What the declaration itself composes (CTRL-16).
    branches: InstanceBranches,
    /// Whether settled calls of this declaration are already scheduled as
    /// independent roots of this walk or of the whole-program pass before it.
    suppress_independent: bool,
}

impl BodyCalls {
    /// Reads every declaration. With `whole_program`, adds the calls that
    /// give every argument to `given`.
    fn collect(
        program: &Program,
        source: &IndependentSourceBodies,
        (whole_program, suppress_independent): (bool, bool),
        given: &mut Vec<Made>,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut found = Self::default();
        for (index, module) in program.modules.iter().enumerate() {
            for position in 0..module.declarations.len() {
                let roots = whole_program.then_some(&mut *given);
                found.read_declaration(
                    program,
                    source,
                    (index, position),
                    (roots, suppress_independent),
                    diagnostics,
                );
            }
            if whole_program {
                collect_module_roots(program, module, given);
            }
        }
        found
    }

    /// Reads the calls that one declaration makes, in the order body,
    /// `expect` lines, defaults, written types.
    fn read_declaration(
        &mut self,
        program: &Program,
        source: &IndependentSourceBodies,
        (index, position): (usize, usize),
        (given, suppress_independent): (Option<&mut Vec<Made>>, bool),
        diagnostics: &Diagnostics,
    ) {
        let module = &program.modules[index];
        let mut made = Vec::new();
        let mut forwarding = false;
        if let Some(Some(body)) = module.bodies.get(position) {
            // FN-4/17: reaching the graph with a concrete callback
            // discovers the pair and consumers of its result. Its
            // provisional source role cannot supply either root.
            let roots = if program.callback_phase_bodies.contains(&(index, position)) {
                source.body((index, position)).unwrap_or(body)
            } else {
                body
            };
            made_in(program, module, Some(position), roots, &mut made);
            forwarding = values::has_forwarded_calls(body);
            if has_generic_value_label(body) {
                self.generic_value_labels.insert((index, position));
            }
        }
        let body_calls = made.len();
        let independent = source.body((index, position)).map(|body| {
            let mut calls = Vec::new();
            made_in(program, module, Some(position), body, &mut calls);
            calls
                .iter()
                .map(|call| source_call_key(program, call))
                .collect::<HashSet<_>>()
        });
        let declared = own_parameters(program, (index, position));
        // FN-20, GEN-7: a call an `expect` line makes makes its instance
        // as a call of the body does.
        let lines = LineCalls::of(program, source, (index, position));
        if let Some(lines) = &lines {
            made_in(program, module, Some(position), &lines.body, &mut made);
        }
        let line_calls = body_calls..made.len();
        calls_in_defaults(program, (index, position), &declared, &mut made);
        // A struct a type written in it applies, a field's or a
        // parameter's (GEN-3: "an application of a struct whose
        // `requires` does not hold with its arguments").
        // TST-1: a test's own declaration sees the test's candidates.
        // UNIT-14: an application's sees the application's.
        let test_only = module.declarations[position].test_only;
        let scope = crate::TestCandidateScope::of(program, module, test_only);
        let types_from = made.len();
        for (at, ty) in unselected_types(program, module.declarations[position].typing_owner()) {
            applied_in(program, ty, at, scope, &mut made);
        }
        let places: Vec<_> = made[types_from..].iter().map(|call| call.at).collect();
        let branches = InstanceBranches::at_declaration(program, (index, position), &places);
        self.note_rereads(program, (index, position), !declared.is_empty());
        let from = CallSource {
            fields: fields::field_values(program, (index, position)),
            declared,
            forwarding,
            body_calls,
            line_calls,
            independent,
            lines,
            types_from,
            branches,
            suppress_independent,
        };
        self.sort_calls(program, (index, position), made, &from, given, diagnostics);
        if let Some(lines) = from.lines {
            self.declared_lines.insert((index, position), lines);
        }
    }

    /// Notes what a declaration leaves to its instances to read. `generic` is
    /// whether it has a generic parameter.
    fn note_rereads(
        &mut self,
        program: &Program,
        (index, position): (usize, usize),
        generic: bool,
    ) {
        let module = &program.modules[index];
        if generic && values::operator_defaults::selects_configuration(program, module, position) {
            self.configured.insert((index, position));
        }
        if values::node_endpoint_reads(module, position, None) {
            self.endpoint_reads.insert((index, position));
        }
        if generic
            && module
                .bodies
                .get(position)
                .and_then(Option::as_ref)
                .is_some_and(|body| values::has_dependent_index(program, (index, position), body))
        {
            self.dependent_indices.insert((index, position));
        }
        if generic
            && module
                .bodies
                .get(position)
                .and_then(Option::as_ref)
                .is_some_and(|body| {
                    crate::formatting::has_dependent_formatting(program, (index, position), body)
                })
        {
            self.dependent_patterns.insert((index, position));
        }
    }

    /// Sorts the calls `made` of a declaration: one that needs the arguments
    /// of an instance is passed on, any other is a root for `given`.
    fn sort_calls(
        &mut self,
        program: &Program,
        (index, position): (usize, usize),
        made: Vec<Made>,
        from: &CallSource,
        mut given: Option<&mut Vec<Made>>,
        diagnostics: &Diagnostics,
    ) {
        let module = &program.modules[index];
        let CallSource {
            declared,
            fields,
            line_calls,
            independent,
            lines,
            ..
        } = from;
        let (forwarding, body_calls) = (from.forwarding, from.body_calls);
        for (call_index, call) in made.into_iter().enumerate() {
            // GEN-10h: only the concrete field passes make instances.
            if call.passes_arguments(fields) {
                continue;
            }
            // FN-19 and GEN-7: in a body that forwards packs, a call
            // given an entry not yet read has a type no instance has.
            // Each instance reads the entry, and the forwarding walk
            // finds the call there with its type. So with a call that a
            // range's name gives a constant (CTRL-16, GEN-7j).
            let of_line = lines.as_ref().filter(|_| line_calls.contains(&call_index));
            let forwards = if call_index < body_calls {
                forwarding
            } else {
                of_line.is_some_and(|lines| lines.forwarding)
            };
            // GEN-7e, GEN-19: an element whose type only an instance tells,
            // the `xs[0]` of `f(xs[0])` for an `xs: T`, gives the call a type
            // that is not known here. The instances, which read the brackets
            // again, make the call with the type it has there.
            // One whose own arguments are settled is checked here all the same.
            let indexed = self.dependent_indices.contains(&(index, position));
            let of_element = indexed && reads_pending_entry(program, &call, false);
            if of_element
                || call.rejected_struct(program, diagnostics)
                || awaits_pass(program, module, position, forwards, &call)
            {
                continue;
            }
            // CTRL-16, GEN-7a: a struct that a type applies in an arm or a
            // loop body is judged where that is composed, and by each
            // instance where only an instance tells.
            let of_type = call_index >= from.types_from;
            if of_type && !from.branches.composes(call.at) {
                continue;
            }
            let awaits_instance =
                of_type && !declared.is_empty() && from.branches.awaits_instance(call.at);
            // ERR-9: a generic argument the body works out from its
            // own parameters, `times<(M * 2)>`, may fail where an
            // instance gives them: each is followed.
            if call
                .generics
                .iter()
                .any(|argument| !computed(argument, declared).is_empty())
            {
                self.computing.insert((index, position));
            }
            let needs_instance = if call_index < body_calls {
                independent
                    .as_ref()
                    .is_some_and(|calls| !calls.contains(&source_call_key(program, &call)))
            } else {
                !declared.is_empty()
                    && of_line
                        .is_some_and(|lines| lines.provisional(&source_call_key(program, &call)))
            };
            if needs_instance || awaits_instance || call.depends_on_caller(declared) {
                self.passed.entry((index, position)).or_default().push(call);
            } else {
                // GEN-7, ERR-9: when this walk (or the whole-program pass
                // before `check_requests`) checks the call as an independent
                // root, a concrete reread of the body or its `expect` lines
                // only needs to follow calls whose inputs changed. A roots-only
                // walk into a fresh sink (such as adaptor admission) does not
                // queue `given`, so it still follows settled calls reached from
                // its roots.
                if from.suppress_independent && (of_line.is_some() || call_index < body_calls) {
                    self.independent_roots
                        .entry((index, position))
                        .or_default()
                        .insert(source_call_key(program, &call));
                }
                if let Some(given) = given.as_deref_mut() {
                    given.push(call);
                }
            }
        }
    }
}

/// The calls the bodies make with the declarations they reach: which
/// instances the walk judges.
struct Reached {
    bodies: BodyCalls,
    /// The declarations whose instances have something to tell.
    reaching: HashSet<(usize, usize)>,
    /// The structs that a `requires` or a missing pack member can reject
    /// ([`judging_structs`]).
    judging: HashSet<(usize, usize)>,
}

impl Reached {
    /// Finds what the calls of `bodies` reach.
    fn of(program: &Program, bodies: BodyCalls) -> Self {
        let passed = &bodies.passed;
        // The declarations whose calls reach a `requires` with what they
        // are given: an instance of any other makes none to tell.
        // A body that works out a generic argument from its own parameters
        // is followed for the instances it makes, whose evaluation may fail;
        // every body that passes its parameters on, whose instances may never
        // end (GEN-13: "Where the instances of one declaration never end when
        // the program is compiled, the program rejects"); and a body with a
        // call whose candidate each instance selects, which reaches the
        // candidate's.
        let mut reaching: HashSet<(usize, usize)> = program
            .modules
            .iter()
            .enumerate()
            .flat_map(|(index, module)| {
                (0..module.declarations.len())
                    .filter(move |&position| {
                        module.selects_per_instance(position)
                            || program.has_contextual_pack((index, position))
                            || matches!(&module.details[position], Detail::Struct(read)
                            if !read.field_agreements.is_empty()
                                || crate::declared::selects_pack_members(read))
                    })
                    .map(move |position| (index, position))
            })
            .chain(passed.keys().copied())
            .chain(bodies.computing.iter().copied())
            .chain(bodies.configured.iter().copied())
            .chain(bodies.endpoint_reads.iter().copied())
            .chain(bodies.dependent_indices.iter().copied())
            .chain(bodies.dependent_patterns.iter().copied())
            .chain(program.const_demands.keys().copied())
            .chain(program.generic_field_loops.iter().copied())
            .chain(program.generic_store_bodies.iter().copied())
            .chain(program.generic_payload_bodies.iter().copied())
            .chain(crate::type_values::instance_declarations(program))
            .chain(crate::key_types::instance_declarations(program))
            .chain(values::sizes::instance_declarations(program))
            .chain(values::instance_types::instance_declarations(program))
            .chain(deferring_declarations(program))
            .chain(branch_types::instance_declarations(program))
            .collect();
        loop {
            let more: Vec<(usize, usize)> = passed
                .iter()
                .filter(|(declared, _)| !reaching.contains(*declared))
                .filter(|(_, calls)| {
                    calls.iter().any(|call| {
                        // What a requirement calls is known where the body's
                        // declaration is called: any candidate may be it.
                        call.required.is_some()
                            || required(program, call.callee).is_some()
                            || reaching.contains(&call.callee)
                    })
                })
                .map(|(declared, _)| *declared)
                .collect();
            if more.is_empty() {
                break;
            }
            reaching.extend(more);
        }
        let judging = judging_structs(program, passed);
        Self {
            bodies,
            reaching,
            judging,
        }
    }

    /// Whether the instance of `callee` with these arguments is judged.
    fn checks_instance(
        &self,
        program: &Program,
        callee: (usize, usize),
        (generics, type_packs): Given<'_>,
        test_candidates: Option<crate::TestCandidateScope>,
    ) -> bool {
        self.reaching.contains(&callee)
            || test_body(program, callee, test_candidates)
            || generics.contains(&Argument::NoResult)
            || crate::signals::binds_signal(generics, type_packs)
            || self.bodies.generic_value_labels.contains(&callee)
            || has_graph_return_check(program, callee)
    }

    /// The instances the calls that give every argument make, each once
    /// with every call it is made from: two calls of `wrap<1>` are one
    /// instance of it.
    fn group_roots(
        &self,
        program: &Program,
        given: Vec<Made>,
        diagnostics: &Diagnostics,
    ) -> Vec<(Made, Vec<InstanceRoot>)> {
        let mut roots: Vec<(Made, Vec<InstanceRoot>)> = Vec::new();
        let mut root_of: HashMap<InstanceKey, usize> = HashMap::new();
        for mut made in given {
            if !self.checks_instance(program, made.callee, made.given(), made.test_candidates) {
                declared_call(program, made.callee, &made.generics, made.rejected);
                continue;
            }
            // GEN-3, ERR-9: a call whose `requires` does not hold makes no
            // instance. A report from its body would cascade.
            if made.required.is_none()
                && rejected_instance(program, (made.callee, made.at), made.given(), diagnostics)
            {
                continue;
            }
            // A root whose input could not be read can still check the inputs
            // already known. Only exhaustion while following instances is a limit.
            let key = instance_key(program, &made);
            program.record_call_fit(key.clone(), made.rejected);
            let from = InstanceRoot {
                at: made.at,
                via: made.via.take(),
            };
            match root_of.get(&key) {
                Some(&root) => roots[root].1.push(from),
                None => {
                    root_of.insert(key, roots.len());
                    roots.push((made, vec![from]));
                }
            }
        }
        roots
    }
}

/// Whether `declaration` has a body to read with a test's candidates (TST-1).
fn test_body(
    program: &Program,
    (module, declaration): (usize, usize),
    test_candidates: Option<crate::TestCandidateScope>,
) -> bool {
    test_candidates.is_some()
        && program.modules[module]
            .bodies
            .get(declaration)
            .is_some_and(Option::is_some)
}

/// The written types and the applications of one module ([`values::tables`]).
type ModuleTables<'a> = (
    HashMap<TermKey, &'a Type>,
    HashMap<TermKey, &'a crate::CallArguments>,
);

/// What the walk from each root reads and does not change.
struct InstanceWalk<'a> {
    program: &'a Program,
    source: &'a IndependentSourceBodies,
    reached: Reached,
    tables: Vec<ModuleTables<'a>>,
    /// A signature without parameters, for a read outside any callable.
    empty: Signature,
    /// The constants the instances' arguments read a part of (GEN-8c).
    module_constants: crate::constant::Constants,
    /// What the declarations reject, where the walk's sink does not have it.
    declared: Option<&'a [Diagnostic]>,
    /// How many reports there were before the walk.
    declared_reports: usize,
    /// How many of them reading the declarations made.
    read: usize,
}

/// The uses of store keys that a walk adds to (TIME-12), where the whole
/// program is walked.
type StoreKeys<'a> = Option<&'a mut crate::store_keys::KeyUses>;

/// What the walks from all roots tell.
struct WalkReports<'a> {
    /// GEN-7 reports a rejection once at each call written outside every
    /// generic body. An instance a walk has told for one of those calls is
    /// not told again for it: a call found inside a forwarding instance
    /// starts a walk of its own that its root's walk can repeat. So each
    /// instance a walk follows carries the root's calls not yet told it.
    told: HashSet<(InstanceKey, Location)>,
    /// The instances that are reported, for the other routes to each (GEN-7p).
    faults: InstanceFaults,
    /// The rejected calls, told after the last walk.
    rejected_calls: InstanceCallRejections,
    store_keys: StoreKeys<'a>,
    diagnostics: &'a mut Diagnostics,
}

/// An instance to judge, the place of the one that makes it among
/// [`RootWalk::parents`], and the root's calls not yet told it.
type Waiting = (Made, Option<usize>, Vec<usize>);

/// The state of the walk from one root.
struct RootWalk<'a> {
    /// Every call that makes the root.
    all_calls: &'a [InstanceRoot],
    /// Each instance this one makes followed once, by what it is: its
    /// callee and its arguments, the root's own among them.
    seen: HashSet<InstanceKey>,
    /// The other calls that make an instance already followed (GEN-7p).
    repeated: Vec<RepeatedCall>,
    waiting: std::collections::VecDeque<Waiting>,
    parents: Vec<Parent>,
    /// The pack shape of each of `parents` (GEN-13).
    shapes: Vec<PackShape>,
    /// The instance of each of `parents`. An omitted default has none.
    keys: Vec<Option<InstanceKey>>,
    /// How many instances of each declaration this one has made.
    followed: HashMap<(usize, usize), usize>,
}

impl RootWalk<'_> {
    /// The routes of the walk beside the first to each instance (GEN-7p).
    fn other_routes(&self) -> OtherRoutes<'_> {
        OtherRoutes {
            roots: self.all_calls,
            parents: &self.parents,
            keys: &self.keys,
            repeated: &self.repeated,
        }
    }
}

/// One instance on the walk, and the root's calls it is judged for.
#[derive(Clone, Copy)]
struct Visit<'a> {
    made: &'a Made,
    parent: Option<usize>,
    /// The calls by their places in [`RootWalk::all_calls`].
    making: &'a [usize],
    root_calls: &'a [InstanceRoot],
    /// Where each of `root_calls` is.
    from: &'a [Location],
    /// What it is ([`instance_key`]).
    key: &'a InstanceKey,
    /// The paths its reports are given.
    told: &'a RefCell<ToldPaths>,
}

/// One instance with its arguments in place, as its steps read it.
struct Placement<'a> {
    made: &'a Made,
    from: &'a [Location],
    chain: &'a InstanceChain<'a>,
    /// The callee's generic parameters.
    declared: &'a [Location],
    /// What the instance gives each of them.
    map: &'a [(Location, &'a Argument)],
    enclosing_packs: &'a PackTypes<'a>,
    /// The calls of the body that pass on a parameter of its own.
    inner: &'a [Made],
    /// The calls whose candidate the instance selects (GEN-5).
    selecting: &'a [values::candidates::Selecting],
    /// The branches that its arguments select.
    branches: &'a InstanceBranches,
}

/// The calls among `calls`, places in `all_calls`, not yet told the
/// instance of `key`.
fn untold(
    told: &HashSet<(InstanceKey, Location)>,
    key: &InstanceKey,
    calls: &[usize],
    all_calls: &[InstanceRoot],
) -> Vec<usize> {
    calls
        .iter()
        .copied()
        .filter(|&call| !told.contains(&(key.clone(), all_calls[call].at)))
        .collect::<Vec<_>>()
}

/// Why the body of an instance is read again with its arguments.
struct Rechecks {
    graph: bool,
    results: bool,
    indices: bool,
    told: bool,
    resultless: bool,
    labels: bool,
}

impl Rechecks {
    /// What `made`, with the calls `inner` and `selecting` of its body, asks for.
    fn of(
        program: &Program,
        calls: &BodyCalls,
        made: &Made,
        inner: &[Made],
        selecting: &[values::candidates::Selecting],
    ) -> Self {
        let unit = &program.modules[made.callee.0];
        let graph = unit.phases.get(made.callee.1) == Some(&Some(Phase::Graph));
        let recheck_tests = test_body(program, made.callee, made.test_candidates);
        let recheck_graph = graph
            && (recheck_tests
                || !selecting.is_empty()
                || !made.answers.is_empty()
                || program.has_contextual_pack(made.callee)
                || has_graph_return_check(program, made.callee));
        // GEN-7: a required call is of its selected candidate's
        // result in the instance, which its requirement may not say.
        let recheck_results = selecting.iter().any(|call| call.result.is_some())
            || inner.iter().any(|call| call.required.is_some());
        let recheck_indices = calls.dependent_indices.contains(&made.callee);
        let constants = made.constants.values.as_slice();
        let recheck_values = program.generic_field_loops.contains(&made.callee)
            || calls.dependent_patterns.contains(&made.callee)
            || !constants.is_empty()
            || program.generic_store_bodies.contains(&made.callee)
            || crate::type_values::has_instance_query(program, made.callee)
            || defers_to_instances(program, made.callee);
        let recheck_resultless = made.generics.contains(&Argument::NoResult);
        // GEN-7 I9, I11: a type parameter this instance binds to
        // `signal` is read as a value it decides.
        let recheck_told = recheck_indices
            || recheck_values
            || recheck_tests
            || crate::signals::binds_signal(&made.generics, &made.type_packs);
        // CTRL-6: a label that names a generic value parameter
        // (CTRL-12) comes to the value this call passes only in the
        // instance (GEN-13); judge the labels there.
        let recheck_labels = calls.generic_value_labels.contains(&made.callee);
        Self {
            graph: recheck_graph,
            results: recheck_results,
            indices: recheck_indices,
            told: recheck_told,
            resultless: recheck_resultless,
            labels: recheck_labels,
        }
    }

    /// Whether `declared`, what is reported before the walk, rejects the
    /// declaration of `made` already, so that its instance is not read.
    fn declaration_rejects(&self, program: &Program, made: &Made, declared: &[Diagnostic]) -> bool {
        let unit = &program.modules[made.callee.0];
        let declaration = &unit.declarations[made.callee.1];
        // GEN-13a, condition 4: the body of a parameter whose kind
        // nothing determines is judged where it is declared.
        let undetermined = matches!(&unit.details[made.callee.1],
            Detail::Callable(signature) if signature.generics.iter()
                .any(|generic| generic.kind == GenericKind::Plain));
        // ERR-9: the declaration already rejects. Do not
        // report a second reading of its instance. An off-site instance report
        // blaming an outside making call (TYPE-18) is not a declaration error,
        // while an independent concrete call inside the body is.
        (self.resultless || undetermined)
            && declared.iter().any(|report| {
                let span = declaration.extent(program);
                report.severity == Severity::Error
                    && !blames_outside_instance(report)
                    && report.primary.file == declaration.at.file
                    && (span.start..span.end).contains(&report.primary.span.start)
            })
    }
}

/// What reading an instance's body gave ([`InstanceWalk::read_body`]).
struct BodyReading {
    /// The instance, where its body was read.
    made: Option<std::sync::Arc<crate::instance_set::Instance>>,
    /// TIME-12: it was read only for the types of its store keys.
    for_keys: bool,
    /// Whether an endpoint read of the node is checked in this instance.
    recheck_endpoints: bool,
    reports: Diagnostics,
    /// The calls that the reading made.
    instance_calls: Vec<Made>,
}

impl BodyReading {
    /// Whether the instance reads its whole body again.
    fn reread_body(&self) -> bool {
        self.made
            .as_deref()
            .is_some_and(|made| made.checked.reread_body)
    }
}

impl InstanceWalk<'_> {
    /// Judges the instance of `root` and those it makes, at any depth, for
    /// `all_calls`, the calls that make it.
    fn follow_root(&self, root: Made, all_calls: &[InstanceRoot], reports: &mut WalkReports<'_>) {
        let root_key = instance_key(self.program, &root);
        let every_call = (0..all_calls.len()).collect::<Vec<_>>();
        let root_untold = untold(&reports.told, &root_key, &every_call, all_calls);
        if root_untold.is_empty() {
            return;
        }
        let mut walk = RootWalk {
            all_calls,
            seen: HashSet::from([root_key]),
            repeated: Vec::new(),
            waiting: std::collections::VecDeque::from([(root, None, root_untold)]),
            parents: Vec::new(),
            shapes: Vec::new(),
            keys: Vec::new(),
            followed: HashMap::new(),
        };
        while let Some(next) = walk.waiting.pop_front() {
            let (parent, making) = (next.1, next.2.clone());
            let told = RefCell::default();
            reports.diagnostics.start_noting();
            let ended = self.judge_instance(&mut walk, next, &told, reports);
            let noted = reports.diagnostics.noted();
            let told: ToldPaths = told.into_inner();
            if !told.is_empty() {
                let routes = walk.other_routes();
                let callers: Vec<_> = (parent.into_iter())
                    .flat_map(|parent| routes.keys_out(parent).cloned())
                    .collect();
                let roots: Vec<_> = making.iter().map(|&root| &all_calls[root]).collect();
                let (diagnostics, faults) = (&*reports.diagnostics, &mut reports.faults);
                told.add_faults(&callers, &roots, &noted, diagnostics, faults);
            }
            if ended.is_break() {
                break;
            }
        }
        name_other_routes(
            self.program,
            &walk.other_routes(),
            &mut reports.faults,
            &mut reports.rejected_calls,
            reports.diagnostics,
        );
    }

    /// Judges one instance and puts those its calls make in the queue. Breaks
    /// where the walk from this root ends (GEN-13).
    fn judge_instance(
        &self,
        walk: &mut RootWalk<'_>,
        (made, parent, making): Waiting,
        told: &RefCell<ToldPaths>,
        reports: &mut WalkReports<'_>,
    ) -> ControlFlow<()> {
        let program = self.program;
        let body_calls = &self.reached.bodies;
        // TIME-12: source locations shared by other instances do not erase
        // the fixed store inputs of this making call. The guard restores
        // the outer context on every exit from this iteration.
        let _store_inputs = program.store_input_scope(made.callee, &made.constants.values);
        let root_calls: Vec<InstanceRoot> = making
            .iter()
            .map(|&call| walk.all_calls[call].clone())
            .collect();
        let from: Vec<_> = root_calls.iter().map(|call| call.at).collect();
        let key = instance_key(program, &made);
        reports
            .told
            .extend(from.iter().map(|&at| (key.clone(), at)));
        let count = walk.followed.entry(made.callee).or_insert(0);
        *count += 1;
        // GEN-13: a recursion that gives new arguments each time, `grow<N * 2>`
        // and `grow<N * 2 + 1>` in `grow<const N: i64>`, makes instances
        // without end. What is past the limit is not told, and is reported
        // where it is called from.
        if *count > program.most_instances() {
            past_the_limit(&from, made.callee, program, reports.diagnostics);
            return ControlFlow::Break(());
        }
        let inner = body_calls
            .passed
            .get(&made.callee)
            .map_or(&[][..], Vec::as_slice);
        let selecting = program.modules.get(made.callee.0).map_or(&[][..], |unit| {
            unit.selecting
                .get(made.callee.1)
                .map_or(&[][..], Vec::as_slice)
        });
        let unit = &program.modules[made.callee.0];
        let rechecks = Rechecks::of(program, body_calls, &made, inner, selecting);
        let declared_reports = (self.declared)
            .unwrap_or_else(|| &reports.diagnostics.as_slice()[..self.declared_reports]);
        if rechecks.declaration_rejects(program, &made, declared_reports) {
            return ControlFlow::Continue(());
        }
        let declared = own_parameters(program, made.callee);
        let (generics, given_packs) = made_arguments(&unit.details[made.callee.1], &made);
        let map: Vec<(Location, &Argument)> =
            declared.iter().copied().zip(generics.iter()).collect();
        let chain = InstanceChain {
            made: &made,
            from: &root_calls,
            parent,
            parents: &walk.parents,
            told,
        };
        if chain.rejects_names(program, &generics, reports.diagnostics) {
            return ControlFlow::Continue(());
        }
        let enclosing_packs =
            PackTypes::new(generics_of(&unit.details[made.callee.1]), &given_packs);
        // GEN-7j: of the branches that a test of a type selects, only the
        // one this instance selects is judged, after the rest of the body.
        let places: Vec<_> = inner.iter().map(|call| call.at).collect();
        // UNIT-8: one in a default is judged for the calls that take it.
        let branches = InstanceBranches::of(program, made.callee, &map, &enclosing_packs, &places)
            .without_defaults(program, made.callee);
        let judged = |key| branches.leave_to_each_instance(program, key);
        let project = |ty: &Type| enclosing_packs.project(ty, &map).ok();
        if chain.rejects_types(program, &branches, project, reports.diagnostics)
            || chain.rejects_keys(program, judged, project, reports.diagnostics)
        {
            return ControlFlow::Continue(());
        }
        let branch_reports = branches.reports(program, made.callee, &map, &enclosing_packs);
        // The reading of the instance's body may have told one.
        if chain.rejects(program, &branch_reports, reports.diagnostics) {
            return ControlFlow::Continue(());
        }
        let placement = Placement {
            made: &made,
            from: &from,
            chain: &chain,
            declared: &declared,
            map: &map,
            enclosing_packs: &enclosing_packs,
            inner,
            selecting,
            branches: &branches,
        };
        let Some(mut reading) = self.read_body(&placement, &rechecks, &key, reports) else {
            return ControlFlow::Continue(());
        };
        let replaced = self.reread_calls(&made, &rechecks, &mut reading);
        if self.tell_body(&placement, &rechecks, &mut reading, reports) {
            return ControlFlow::Continue(());
        }
        let instance = reading.made.as_deref().map(|made| &made.checked);
        // TIME-12: an instance not read, or read for its keys alone and
        // not typed, still gives the declared body's uses their types.
        let checked = instance.filter(|_| !reading.reports.has_errors());
        let declared_uses = instance.is_none() || reading.for_keys;
        let paths = || chain.paths(program, &root_calls);
        if let Some(store_keys) = reports.store_keys.as_deref_mut() {
            store_keys.in_instance(program, made.callee, (checked, declared_uses), &map, &paths);
        }
        let given = (&map[..], &enclosing_packs, checked);
        branches.applied(program, &made, given, &mut reading.instance_calls);
        if inner.is_empty() && selecting.is_empty() && reading.instance_calls.is_empty() {
            return ControlFlow::Continue(());
        }
        let (calls, exhausted) =
            self.resolve_instance_calls(&placement, &rechecks, &replaced, reading, reports)?;
        let visit = Visit {
            made: &made,
            parent,
            making: &making,
            root_calls: &root_calls,
            from: &from,
            key: &key,
            told,
        };
        if self.follow_calls(walk, visit, calls, reports) || exhausted {
            past_the_limit(&from, made.callee, program, reports.diagnostics);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
    }

    /// Places and selects the calls made by an instance body, dropping calls
    /// whose `requires` was already rejected during graph reading (GEN-3, ERR-9).
    fn resolve_instance_calls(
        &self,
        placement: &Placement<'_>,
        rechecks: &Rechecks,
        replaced: &HashSet<Location>,
        reading: BodyReading,
        reports: &mut WalkReports<'_>,
    ) -> ControlFlow<(), (Vec<Resolved>, bool)> {
        let reread_body = reading.reread_body();
        // What each call of the instance calls, with what it gives
        // the callee's generic parameters and what answers the
        // callee's requirements there, and where it is written.
        let mut calls: Vec<Resolved> = reading
            .instance_calls
            .into_iter()
            .map(Resolved::reread)
            .collect();
        let exhausted = self.place_calls(placement, replaced, &mut calls, reports.diagnostics)?;
        if !reread_body && !placement.selecting.is_empty() {
            self.select_calls(placement, &mut calls, reports);
        }
        // GEN-3, ERR-9: a call whose `requires` the graph's reading found
        // not to hold is told above, and makes no instance. A report
        // from its body would cascade.
        if rechecks.graph {
            calls.retain(|call| {
                let given = (&call.generics[..], &call.type_packs[..]);
                !rejected_instance(
                    self.program,
                    (call.callee, call.at),
                    given,
                    &reading.reports,
                )
            });
        }
        ControlFlow::Continue((calls, exhausted))
    }

    /// Reads the body of an instance as far as `rechecks` asks. `None` where
    /// the uses of its result or its labels reject it.
    fn read_body(
        &self,
        placement: &Placement<'_>,
        rechecks: &Rechecks,
        key: &InstanceKey,
        reports: &mut WalkReports<'_>,
    ) -> Option<BodyReading> {
        let program = self.program;
        let &Placement {
            made, chain, map, ..
        } = placement;
        let unit = &program.modules[made.callee.0];
        let diagnostics = &mut *reports.diagnostics;
        let recheck_endpoints = self.reached.bodies.endpoint_reads.contains(&made.callee)
            && matches!(
                unit.details.get(made.callee.1),
                Some(Detail::Callable(signature)) if values::node_endpoint_reads(
                    unit,
                    made.callee.1,
                    Some((
                        &values::candidates::in_instance(signature, map),
                        made.generics.as_slice(),
                    )),
                )
            );
        let rechecked = rechecks.graph
            || recheck_endpoints
            || rechecks.results
            || rechecks.told
            || rechecks.resultless
            || rechecks.labels;
        // TIME-12: a store operation the instance selects is read only
        // for the type it binds its key to. Nothing else is judged.
        let read_for_keys = !rechecked && program.leaves_store_payloads(made.callee);
        let mut body_reports = Diagnostics::new();
        let mut instance_calls = Vec::new();
        // UNIT-8, TST-1: the defaults that a body leaves out are judged where
        // it is declared, and again with the candidates of the tests.
        let made_instance = if self.reached.bodies.configured.contains(&made.callee)
            || test_body(program, made.callee, made.test_candidates)
        {
            values::omitted_defaults::check_instance(
                program,
                made.callee,
                (&made.generics, &made.answers),
                // GEN-17: rechecking a reflected result's consumers needs the
                // actual members of the pack supplied by the making call.
                made_inputs(made),
                &mut instance_calls,
                (&mut *diagnostics, self.read, &|| {
                    chain.paths(program, chain.from)
                }),
                &mut body_reports,
            )
        } else if rechecked || read_for_keys {
            read_instance(program, made, &mut body_reports)
        } else {
            // GEN-7: the first caller represents all callers of this
            // key. Another caller's arguments may have fit.
            let rejected = program.calls_rejected(key);
            declared_call(program, made.callee, &made.generics, rejected);
            None
        };
        let instance = made_instance.as_deref().map(|made| &made.checked);
        if let Some(instance) = &instance
            && let Some(result_uses) = &instance.result_uses
        {
            if !result_uses.reports.is_empty() {
                report_instance_result_uses(
                    program,
                    (made.callee, &made.generics, &made.type_packs),
                    result_uses,
                    &chain.paths(program, chain.from),
                    diagnostics,
                );
            }
            if result_uses.reports.has_errors() {
                return None;
            }
        }
        // CTRL-6, GEN-7l: a `switch` label of the instance that
        // repeats another's value rejects at the call that makes the
        // instance (GEN-7p). The generic pass reported a repeat of
        // two labels it could judge itself, at the label, which is
        // not reported again here.
        if let Some(instance) = &instance
            && !instance.label_reports.is_empty()
        {
            let paths = chain.paths(program, chain.from);
            for report in instance.label_reports.as_slice() {
                if diagnostics.as_slice().iter().any(|existing| {
                    existing.code == report.code && existing.primary == report.primary
                }) {
                    continue;
                }
                emit_label_report(report.clone(), &paths, diagnostics);
            }
            return None;
        }
        Some(BodyReading {
            made: made_instance,
            for_keys: read_for_keys,
            recheck_endpoints,
            reports: body_reports,
            instance_calls,
        })
    }

    /// Adds the calls that the instance's own reading made to those of
    /// `reading`. Returns where the declared calls are that they replace.
    fn reread_calls(
        &self,
        made: &Made,
        rechecks: &Rechecks,
        reading: &mut BodyReading,
    ) -> HashSet<Location> {
        let program = self.program;
        let independent_roots = &self.reached.bodies.independent_roots;
        let unit = &program.modules[made.callee.0];
        let reread_body = reading.reread_body();
        let instance = reading.made.as_deref().map(|made| &made.checked);
        let instance_calls = &mut reading.instance_calls;
        let mut replaced = HashSet::new();
        if let Some(instance) = &instance
            && let Some(Some(declared_body)) = unit.bodies.get(made.callee.1)
        {
            if reread_body || self.source.body(made.callee).is_some() {
                crate::instance_set::walk_body_calls(declared_body, &mut |call| {
                    replaced.insert(call.at);
                });
                concrete_body_calls(
                    program,
                    instance,
                    independent_roots.get(&made.callee),
                    instance_calls,
                );
            } else if rechecks.graph || rechecks.indices {
                made_after_inference(program, declared_body, instance, instance_calls);
            }
        }
        if let Some(instance) = &instance
            && let Some(lines) = self.reached.bodies.declared_lines.get(&made.callee)
        {
            let independent = independent_roots.get(&made.callee);
            let found = (&mut replaced, instance_calls);
            lines.in_instance((program, unit), instance, independent, found);
        }
        replaced
    }

    /// Reports what reading the body found. True where that ends the
    /// instance.
    fn tell_body(
        &self,
        placement: &Placement<'_>,
        rechecks: &Rechecks,
        reading: &mut BodyReading,
        reports: &mut WalkReports<'_>,
    ) -> bool {
        let program = self.program;
        let &Placement {
            made,
            chain,
            selecting,
            ..
        } = placement;
        let unit = &program.modules[made.callee.0];
        let recheck_endpoints = reading.recheck_endpoints;
        let instance = reading.made.as_deref().map(|made| &made.checked);
        let body_reports = &mut reading.reports;
        let rejected_calls = &mut reports.rejected_calls;
        let diagnostics = &mut *reports.diagnostics;
        if rechecks.graph || recheck_endpoints {
            *body_reports = line_reports::tell_line_reports(
                unit,
                made.callee.1,
                std::mem::take(body_reports),
                &|| chain.paths(program, chain.from),
                diagnostics,
            );
        }
        if (rechecks.told || rechecks.resultless) && !rechecks.graph && !recheck_endpoints {
            // A path is asked for only where there is something to report.
            let paths = if body_reports.is_empty() {
                Vec::new()
            } else {
                chain.paths(program, chain.from)
            };
            for report in body_reports.as_slice() {
                if rechecks.told && body_already_reported(diagnostics, report) {
                    continue;
                }
                emit_instance_report(report.clone(), &paths, diagnostics);
            }
            if body_reports.has_errors() {
                // An ill-typed value body does not make calls its
                // reread could only partially type (ERR-9).
                return true;
            }
        }
        if rechecks.graph
            && let Some(instance) = &instance
        {
            let constants = lifting::instance_constants(program, &instance.body);
            for (reports, message) in [
                (&constants, "this place in the generic body needs a value"),
                (
                    body_reports,
                    "this destination in the generic graph is checked for this instance",
                ),
            ] {
                rejected_calls.graph_reports(
                    program,
                    chain,
                    selecting,
                    &instance.body.statements,
                    (reports, message),
                    diagnostics,
                );
            }
        }
        if recheck_endpoints {
            chain.report_endpoint_reads(program, body_reports, diagnostics);
        }
        false
    }

    /// Adds to `calls` each declared call of the body that passes on a
    /// parameter, with the instance's arguments, except those `replaced`.
    /// Returns whether an argument is past a bound, or breaks where that is
    /// reported (GEN-13).
    fn place_calls(
        &self,
        placement: &Placement<'_>,
        replaced: &HashSet<Location>,
        calls: &mut Vec<Resolved>,
        diagnostics: &mut Diagnostics,
    ) -> ControlFlow<(), bool> {
        let program = self.program;
        let &Placement {
            made,
            from,
            chain,
            declared,
            map,
            enclosing_packs,
            inner,
            branches,
            ..
        } = placement;
        let mut exhausted = false;
        let made_here = |call: &&Made| !replaced.contains(&call.at) && branches.composes(call.at);
        for call in inner.iter().filter(made_here) {
            // TST-1, UNIT-14: the call selects among the candidates that its
            // caller sees. TST-26: its generic arguments are the body's own.
            let test_candidates = call.test_candidates.or(made.test_candidates);
            let unit = &program.modules[made.callee.0];
            let declaration = &unit.declarations[made.callee.1];
            self.module_constants
                .see(crate::TestCandidateScope::of_writer(
                    program,
                    test_candidates,
                    unit,
                    declaration,
                ));
            let known = (program, &self.module_constants);
            // A call of an operation the body requires is a call of
            // the candidate this instance's caller answers it with
            // (GEN-16); any other has the instance's arguments and
            // answers in place.
            let (callee, mut generics, mut type_packs, answers) = match call.required {
                Some(position) => match made.answers.get(position) {
                    Some(hir::Answer::Candidate {
                        module,
                        declaration,
                        generics,
                        type_packs,
                        requirements,
                        ..
                    }) => (
                        (*module, *declaration),
                        generics.clone(),
                        type_packs.clone(),
                        requirements.clone(),
                    ),
                    _ => continue,
                },
                None => {
                    let failures = crate::declared::size_failures();
                    let place = |argument: &Argument| match argument {
                        Argument::Type(ty) => {
                            Argument::Type(enclosing_packs.place_argument(ty, map, |ty| {
                                let ty = project_members(ty, map, enclosing_packs)
                                    .unwrap_or_else(|| program.specialize_type(ty, map));
                                placed(ty, declared)
                            }))
                        }
                        _ => given_in(known, argument, map, declared),
                    };
                    let judged = self.reached.judging.contains(&call.callee);
                    let packs = (map, enclosing_packs);
                    let Some((generics, applied)) =
                        spread_call(program, call, judged, packs, place)
                    else {
                        exhausted = true;
                        break;
                    };
                    if substitution_exceeded(program, call, failures, from, diagnostics) {
                        return ControlFlow::Break(());
                    }
                    // ERR-9: "Failure during argument evaluation
                    // precedes later admission checks."
                    // One fault is reported once where an instance
                    // is made, though both a type the body writes and
                    // a construction give it (ERR-9: "Do not demand
                    // cascaded diagnostics").
                    // One rejected where the body is declared is not
                    // reported again (ERR-9).
                    let rejected_there = diagnostics
                        .as_slice()
                        .iter()
                        .any(|earlier| earlier.primary == call.at);
                    if let Some(report) =
                        argument_fails(program, call, map, declared, &self.module_constants)
                            .or_else(|| {
                                super::sizes::forwarded_size(
                                    program,
                                    call.callee,
                                    call.at,
                                    &generics,
                                    &applied,
                                )
                            })
                            .filter(|_| !rejected_there)
                    {
                        // Two repeats in one argument have one message, and one
                        // repeat names each instance that has it (GEN-7p).
                        if crate::constant::repeated_places(&report).is_some() {
                            let paths = chain.paths(program, chain.from);
                            let paths: Vec<_> = paths.iter().map(Vec::as_slice).collect();
                            emit_at_outer_calls(&report, &paths, diagnostics);
                            continue;
                        }
                        for &root in from {
                            let mut report = report.clone();
                            report.primary = root;
                            let reported = diagnostics.as_slice().iter().any(|earlier| {
                                earlier.code == report.code
                                    && earlier.primary == report.primary
                                    && earlier.message == report.message
                            });
                            if !reported {
                                diagnostics.emit(report);
                            }
                        }
                        continue;
                    }
                    (
                        call.callee,
                        generics,
                        applied,
                        call.answers
                            .iter()
                            .map(|answer| {
                                answered_in(
                                    known,
                                    answer,
                                    map,
                                    declared,
                                    enclosing_packs,
                                    &made.answers,
                                )
                            })
                            .collect(),
                    )
                }
            };
            let forwarded = type_packs.iter().any(|pack| pack.forwarded_from.is_some());
            if !matches!(
                program.modules[callee.0].details.get(callee.1),
                Some(Detail::Struct(_))
            ) {
                place_packs(&mut type_packs, map, declared, enclosing_packs);
            }
            // TYPE-25.8: a service keeps no part of a key that it does not
            // use, as where the call is placed in the instance's body.
            if crate::services::parameter_kind(program, callee).is_some() {
                program.normalize_service_arguments(callee, &mut generics, &mut type_packs);
            }
            // GEN-16, OPS-2, GEN-7: only the answer tells us that this
            // required call compares parts. Its part calls are concrete
            // already, just like those of a comparison read in the instance.
            if call.required.is_some()
                && !call.rejected
                && program.structural_equality() == Some(callee)
                && let [Argument::Type(compared)] = generics.as_slice()
                && !crate::type_facts::mentions_any(compared)
            {
                let mut parts = Vec::new();
                for part in program.part_calls(compared, test_candidates, call.at) {
                    made_at(program, &part, &mut parts);
                }
                calls.extend(parts.into_iter().map(Resolved::reread));
            }
            calls.push(Resolved {
                rejected: call.rejected,
                callee,
                generics,
                type_packs,
                constants: call.constants.clone(),
                forwarded,
                laws: call.laws.clone(),
                answers,
                test_candidates,
                at: call.at,
                via: None,
            });
        }
        ControlFlow::Continue(exhausted)
    }

    /// Adds to `calls` those whose candidate this instance selects.
    ///
    /// GEN-5: a call whose candidate a generic parameter of the
    /// body selects is selected here, with this instance's types
    /// ([`Typer::select_at_instance`]).
    fn select_calls(
        &self,
        placement: &Placement<'_>,
        calls: &mut Vec<Resolved>,
        reports: &mut WalkReports<'_>,
    ) {
        let program = self.program;
        let &Placement {
            made,
            chain,
            declared,
            map,
            enclosing_packs,
            selecting,
            ..
        } = placement;
        let rejected_calls = &mut reports.rejected_calls;
        let (module, declaration) = made.callee;
        let unit = &program.modules[module];
        // GEN-13: the body is read as the instance has it, each
        // generic value parameter of its type there.
        let signature = match unit.details.get(declaration) {
            Some(Detail::Callable(signature)) => values::candidates::in_instance(signature, map),
            _ => self.empty.clone(),
        };
        let (written, arguments) = &self.tables[module];
        let sink = std::cell::RefCell::new(Vec::new());
        let found = values::Tables {
            annotations: written,
            applications: arguments,
            selecting: &sink,
        };
        let item = &unit.declarations[declaration];
        let instance = declared.iter().copied().zip(made.generics.iter().cloned());
        let env = values::Env::new(program, unit, item, &signature, found)
            .with_test_candidates(made.test_candidates)
            .with_arguments(instance.collect())
            .with_type_packs(enclosing_packs);
        let mut typer = Typer::from_env(env, found.selecting, reports.diagnostics);
        let body_locals = unit
            .bodies
            .get(declaration)
            .and_then(Option::as_ref)
            .map_or(&[][..], |body| body.locals.as_slice());
        let mut current_locals: Option<&[hir::Local]> = None;
        // The last put at each place: the reading of the call
        // that stands.
        let standing = selecting
            .iter()
            .enumerate()
            .filter(|(index, call)| {
                !selecting[index + 1..]
                    .iter()
                    .any(|later| later.at == call.at)
            })
            .map(|(_, call)| call);
        let selection_env = Rc::clone(&typer.env);
        let instance = selection_env.instance();
        for call in standing {
            // A deferred anonymous call is read under its own
            // lexical locals, with the same enclosing generics.
            let locals = call.scope.as_deref().unwrap_or(body_locals);
            if !current_locals.is_some_and(|current| std::ptr::eq(current, locals)) {
                typer.use_instance_locals(
                    locals
                        .iter()
                        .map(|local| hir::Local {
                            ty: placed(substitute_within(&local.ty, map), declared),
                            ..local.clone()
                        })
                        .collect(),
                );
                current_locals = Some(locals);
            }
            let mut rejected =
                |typer: &mut values::Typer, reports: Vec<hgl_diagnostics::Diagnostic>| {
                    rejected_calls.record(
                        program,
                        chain,
                        call.name,
                        reports,
                        typer.results.diagnostics,
                    );
                };
            // ERR-9: "Failure during argument evaluation precedes
            // later admission checks."
            if let Some(report) = typer.option_fails(call) {
                rejected(&mut typer, vec![report]);
                continue;
            }
            match typer.select_at_instance(call, instance, enclosing_packs, None) {
                AtInstance::Selected(chosen, given, _) => {
                    let callee = (chosen.module, chosen.declaration);
                    let (generics, test) = (chosen.generics.clone(), chosen.test.clone());
                    let type_packs = chosen.type_packs.clone();
                    // What the call is held to once its candidate
                    // is selected (`Typer::called`): a `var`
                    // parameter's place among them (FN-15).
                    let mark = typer.results.diagnostics.len();
                    let (kind, ty) = typer.called(
                        call.operator,
                        *chosen,
                        given,
                        Vec::new(),
                        (call.form, call.name),
                    );
                    let constants = match &kind {
                        ExprKind::Call {
                            callee, arguments, ..
                        } => program.known_const_inputs(callee, arguments),
                        _ => ConstArguments::default(),
                    };
                    typer.fit_selected_result(call, Expr::unsettled(kind, ty, call.at), |ty| {
                        placed(substitute_within(ty, map), declared)
                    });
                    let reports = typer.results.diagnostics.as_slice()[mark..].to_vec();
                    typer.results.drop_diagnostics(mark);
                    let fails = !reports.is_empty();
                    rejected(&mut typer, reports);
                    if fails {
                        continue;
                    }
                    let answers = typer.answers_for(test.as_deref(), callee, &generics);
                    calls.push(Resolved {
                        rejected: false,
                        callee,
                        generics,
                        type_packs,
                        constants,
                        forwarded: false,
                        laws: Vec::new(),
                        answers,
                        test_candidates: typer.env.test_candidates,
                        at: call.at,
                        via: None,
                    });
                }
                // GEN-5: "No match rejects; tied most-specific
                // candidates are ambiguous."
                AtInstance::Rejected(report) => rejected(&mut typer, vec![report]),
                AtInstance::Untold => {}
            }
        }
    }

    /// Follows the calls of an instance: judges each application they make,
    /// and puts each instance not yet seen in the queue. Returns whether an
    /// argument is past a bound (GEN-13).
    fn follow_calls(
        &self,
        walk: &mut RootWalk<'_>,
        visit: Visit<'_>,
        calls: Vec<Resolved>,
        reports: &mut WalkReports<'_>,
    ) -> bool {
        let program = self.program;
        let &Visit {
            made,
            parent,
            making,
            root_calls,
            from,
            key: made_key,
            told,
        } = &visit;
        let mut exhausted = false;
        let mut link = None;
        let shape = PackShape::of_struct(program, made.callee, &made.generics);
        for Resolved {
            rejected,
            callee,
            generics,
            type_packs,
            constants,
            forwarded,
            laws,
            answers,
            test_candidates,
            at,
            via,
        } in calls
        {
            // GEN-13: an argument past the bound on how long or how
            // deep it grows makes no instance.
            if bounded_instance_key(&program.limits, callee, &generics, &type_packs, &answers)
                .is_none()
            {
                exhausted = true;
                break;
            }
            let next = PackShape::of_struct(program, callee, &generics);
            let path = (parent, &walk.parents[..], &walk.shapes[..]);
            if stops_pack_growth(program, (next, shape), path, from, reports.diagnostics) {
                break;
            }
            // Traversal budgets leave an input unread. A concrete text
            // that outgrows its argument budget exhausts this walk.
            if constants.outgrown {
                exhausted = true;
                break;
            }
            let parts = (&generics[..], &type_packs[..], &answers[..]);
            let key = resolved_key(program, callee, parts, &constants, test_candidates);
            // GEN-7: a call of a function or a candidate in a generic
            // body was judged where the body is declared, under what
            // it states. Struct applications and forwarded parameter
            // packs are told here, where their arguments are known.
            let applied =
                program.modules[callee.0].declarations[callee.1].kind == DeclarationKind::Struct;
            if (forwarded || applied && required(program, callee).is_some())
                && self.rejects_forwarded_or_struct_call(
                    (&visit, &walk.parents),
                    (callee, at, test_candidates),
                    (&generics, &type_packs),
                    forwarded.then_some(&laws),
                    reports.diagnostics,
                )
            {
                continue;
            }
            if !self.reached.checks_instance(
                program,
                callee,
                (&generics, &type_packs),
                test_candidates,
            ) {
                declared_call(program, callee, &generics, rejected);
                continue;
            }
            program.record_call_fit(key.clone(), rejected);
            // GEN-7p: a call that makes an instance already followed for a
            // root call is another route to it, which its reports name too.
            if making.is_empty() {
                continue;
            }
            let child_calls = if walk.seen.contains(&key) {
                Vec::new()
            } else {
                untold(&reports.told, &key, making, walk.all_calls)
            };
            let repeated: Vec<usize> = if child_calls.len() == making.len() {
                Vec::new()
            } else {
                let followed: HashSet<_> = child_calls.iter().collect();
                (making.iter().copied())
                    .filter(|root| !followed.contains(root))
                    .collect()
            };
            let caller = record_caller_path(
                walk,
                program,
                (made, parent, made_key, shape),
                &mut link,
                via,
            );
            if !repeated.is_empty() {
                walk.repeated.push(RepeatedCall {
                    key: key.clone(),
                    callee,
                    generics: generics.clone(),
                    type_packs: type_packs.clone(),
                    at,
                    caller,
                    roots: repeated,
                });
            }
            if !child_calls.is_empty() {
                walk.seen.insert(key);
                walk.waiting.push_back((
                    Made {
                        rejected,
                        callee,
                        generics,
                        type_packs,
                        defaulted: Vec::new(),
                        constants,
                        answers,
                        laws: Vec::new(),
                        test_candidates,
                        required: None,
                        at,
                        via: None,
                    },
                    Some(caller),
                    child_calls,
                ));
            }
        }
        exhausted
    }

    /// GEN-7, TST-1: judges a struct application or forwarded pack call in its
    /// callee's scope with the making call's candidate view.
    fn rejects_forwarded_or_struct_call(
        &self,
        (visit, parents): (&Visit<'_>, &[Parent]),
        (callee, at, test_candidates): (
            (usize, usize),
            Location,
            Option<crate::TestCandidateScope>,
        ),
        given: (&[Argument], &[hir::TypePackArgument]),
        laws: Option<&[(Location, Callee)]>,
        diagnostics: &mut Diagnostics,
    ) -> bool {
        let program = self.program;
        let (module, declaration) = callee;
        let unit = &program.modules[module];
        let (written, arguments) = &self.tables[module];
        let sink = std::cell::RefCell::new(Vec::new());
        let found = values::Tables {
            annotations: written,
            applications: arguments,
            selecting: &sink,
        };
        // TST-1: a struct's requires sees the making call's candidates.
        let item = &unit.declarations[declaration];
        let env = values::Env::new(program, unit, item, &self.empty, found)
            .with_test_candidates(test_candidates);
        let mut typer = Typer::from_env(env, found.selecting, diagnostics);
        let chain = InstanceChain {
            made: visit.made,
            from: visit.root_calls,
            parent: visit.parent,
            parents,
            told: visit.told,
        };
        chain.rejects_application(&mut typer, (callee, at), given, laws)
    }
}

/// Records the parent call chain for a call made inside `made`, including any
/// omitted defaults along `via`, and returns the caller index in `walk.parents`.
fn record_caller_path(
    walk: &mut RootWalk<'_>,
    program: &Program,
    (made, parent, made_key, shape): (&Made, Option<usize>, &InstanceKey, PackShape),
    link: &mut Option<usize>,
    via: Option<std::rc::Rc<MakingPath>>,
) -> usize {
    let mut caller = *link.get_or_insert_with(|| {
        let index = walk.parents.len();
        walk.parents.push((made.making_call(program), parent));
        walk.keys.push(Some(made_key.clone()));
        index
    });
    if let Some(path) = via {
        // The new instance is the first call on this path.
        // Keep any omitted defaults between it and its body.
        let defaults: Vec<_> = path.calls().skip(1).collect();
        for default in defaults.into_iter().rev() {
            let index = walk.parents.len();
            walk.parents.push((default.clone(), Some(caller)));
            walk.keys.push(None);
            caller = index;
        }
    }
    walk.shapes.resize(walk.parents.len(), shape);
    caller
}

/// Whether a call or an application that `module`'s declaration at `position`
/// makes is known only in the passes that are read for it. One that is
/// `forwarding`, in a body that forwards packs, can be given a pack entry not
/// yet read (FN-19), and in any a generic argument can name what a range binds
/// (CTRL-16, GEN-7j).
fn awaits_pass(
    program: &Program,
    module: &crate::Module,
    position: usize,
    forwarding: bool,
    call: &Made,
) -> bool {
    if forwarding && reads_pending_entry(program, call, true) {
        return true;
    }
    if call.generics.is_empty() && call.type_packs.is_empty() {
        return false;
    }
    let integer = Type::Scalar(crate::types::Scalar::I64);
    let ranges: Vec<Location> = (module.bodies.get(position))
        .and_then(Option::as_ref)
        .into_iter()
        .flat_map(|body| &body.locals)
        .filter(|local| local.kind == LocalKind::Iteration && local.ty == integer)
        .map(|local| local.at)
        .collect();
    passes_on(&call.generics, &ranges)
        || packs_pass_on(&call.type_packs, &ranges)
        || (call.generics.iter()).any(|argument| left_to_passes(program, argument))
}

/// CTRL-16, TYPE-18: whether `argument`, as it is written in a type inside a
/// loop, is still open: each pass that reads the type resolves it for its own
/// HIR alone, and holds it to the struct's `requires`.
fn left_to_passes(program: &Program, argument: &Argument) -> bool {
    let unread = |constant: &Constant| {
        let ConstantValue::DeferredTypeQuery(at) = constant.value else {
            return false;
        };
        program.declared_query(at).is_some_and(|(_, _, written)| {
            let body = written.body();
            body.parents.ancestors(written.used.term).any(|around| {
                matches!(
                    body.term(around.term),
                    Term::Iterate {
                        kind: IterationKind::Each,
                        ..
                    }
                )
            })
        })
    };
    match argument {
        Argument::Constant(constant) => unread(constant),
        Argument::Type(ty) => ty.any_part(&|_| false, &unread),
        Argument::NoResult => false,
    }
}

/// Whether a call's generic arguments hold a type not yet known: in a body
/// that is `forwarding`, that of a pack entry read before the entries are, and
/// elsewhere that of an element whose base has its type in the instance.
///
/// GEN-10: a function's generic pack has its types in the call's pack table,
/// and its own slot among the arguments stays unknown. That slot waits for
/// nothing, unless the pack is completed from one that the body forwards.
fn reads_pending_entry(program: &Program, call: &Made, forwarding: bool) -> bool {
    let unknown = |ty: &Type| {
        ty.any_part(&|part| matches!(part, Type::Unknown | Type::Hole), &|_| {
            false
        })
    };
    let held = |pack: &hir::TypePackArgument| {
        let completed = pack.forwarded_from.is_some()
            || pack.key_source.is_some()
            || pack.pending_keys.is_some();
        !pack.infer_from_arguments && !(forwarding && completed)
    };
    // A struct's application writes its pack's types among the arguments
    // (GEN-10c), so a place there is no slot.
    let in_pack_table = |slot: usize| {
        program.modules[call.callee.0].declarations[call.callee.1].kind != DeclarationKind::Struct
            && (call.type_packs.iter()).any(|pack| pack.parameter == slot && held(pack))
    };
    call.generics
        .iter()
        .enumerate()
        .any(|(slot, argument)| match argument {
            Argument::Type(Type::Unknown | Type::Hole) => !in_pack_table(slot),
            Argument::Type(ty) => unknown(ty),
            _ => false,
        })
        || call
            .type_packs
            .iter()
            .flat_map(hir::TypePackArgument::types_with_prefix)
            .any(unknown)
}

/// The instance `made` makes, read once ([`Program::make_instance`]),
/// with what reading its body reported put in `body_reports` (GEN-7).
/// Each instance is made once, by its key: the walk reads the table's
/// entry (GEN-2).
fn read_instance(
    program: &Program,
    made: &Made,
    body_reports: &mut Diagnostics,
) -> Option<std::sync::Arc<crate::instance_set::Instance>> {
    let instance = program.instance(program.make_instance(
        made.callee,
        &made.generics,
        &made.answers,
        made_inputs(made),
    )?);
    body_reports.clone_from(&instance.faults().body);
    Some(instance)
}

/// The key of the instance a call an instance makes asks for: what it
/// calls, its generic arguments, packs and answers, its const inputs
/// and whose test candidates it sees.
fn resolved_key(
    program: &Program,
    callee: (usize, usize),
    (generics, type_packs, answers): (&[Argument], &[hir::TypePackArgument], &[hir::Answer]),
    constants: &ConstArguments,
    test_candidates: Option<crate::TestCandidateScope>,
) -> InstanceKey {
    let inputs = crate::InstanceInputs {
        type_packs,
        constants: &constants.values,
        test_candidates,
        ..crate::InstanceInputs::default()
    };
    program.instance_key(callee, generics, answers, inputs)
}

/// GEN-7: whether the admission of `declaration` left a use to each
/// of its instances ([`Program::defer_to_instances`]), or an `expect`
/// line one that only an instance settles (FN-20): each instance
/// reads it, and reports what it finds at the call that makes it.
fn defers_to_instances(program: &Program, declaration: (usize, usize)) -> bool {
    program.leaves_uses(declaration)
}

/// The declarations whose admission left a use to their instances.
fn deferring_declarations(program: &Program) -> impl Iterator<Item = (usize, usize)> + '_ {
    program
        .modules
        .iter()
        .enumerate()
        .flat_map(|(module, unit)| (0..unit.declarations.len()).map(move |at| (module, at)))
        .filter(|&declaration| defers_to_instances(program, declaration))
}

/// A call an instance makes: what it calls, with what it gives the
/// callee's generic parameters and what answers the callee's
/// requirements, and where it is written ([`instances_hold`]).
struct Resolved {
    rejected: bool,
    callee: (usize, usize),
    generics: Vec<Argument>,
    type_packs: Vec<hir::TypePackArgument>,
    constants: ConstArguments,
    forwarded: bool,
    laws: Vec<LawAnswer>,
    answers: Vec<hir::Answer>,
    test_candidates: Option<crate::TestCandidateScope>,
    at: Location,
    via: Option<Rc<MakingPath>>,
}

impl Resolved {
    /// A call that the reading of an instance's own body made: it has the
    /// instance's arguments and answers already (GEN-7).
    fn reread(call: Made) -> Self {
        Self {
            rejected: call.rejected,
            callee: call.callee,
            generics: call.generics,
            type_packs: call.type_packs,
            constants: call.constants,
            forwarded: false,
            laws: Vec::new(),
            answers: call.answers,
            test_candidates: call.test_candidates,
            at: call.at,
            via: call.via,
        }
    }
}

/// GEN-13: whether the walk stops at an instance of the shape `next`, whose
/// pack has grown too often along the path to it: `Grow<...Ts, i64>` in a
/// field of `Grow<...Ts>`. Each adds to the length of all after it, so the
/// walk ends long before [`crate::INSTANCES`]. `made` is the shape of the instance
/// that makes it, and `parent` that one's place among `parents`, whose
/// shapes are `shapes`. Reported at each call in `from`.
fn stops_pack_growth(
    program: &Program,
    (next, made): (PackShape, PackShape),
    (parent, parents, shapes): (Option<usize>, &[Parent], &[PackShape]),
    from: &[Location],
    diagnostics: &mut Diagnostics,
) -> bool {
    let earlier = std::iter::successors(parent, |&index| parents[index].1);
    let ancestors = std::iter::once(made).chain(earlier.map(|index| shapes[index]));
    let grows = next.exceeds_growth(ancestors);
    if grows {
        for &at in from {
            past_pack_growth_limit(at, next.declaration, program, PACK_GROWTH, diagnostics);
        }
    }
    grows
}

/// Expand packs for requirements, member selection (GEN-17) and parent
/// agreements (TYPE-4), including through intermediate structs.
fn judging_structs(
    program: &Program,
    passed: &HashMap<(usize, usize), Vec<Made>>,
) -> HashSet<(usize, usize)> {
    // A required operation has no declaration until its candidate is known.
    let is_struct = |(module, declaration): (usize, usize)| {
        let unit = program.modules.get(module);
        let detail = unit.and_then(|unit| unit.details.get(declaration));
        matches!(detail, Some(Detail::Struct(_)))
    };
    let applied = || passed.values().flatten().map(|call| call.callee);
    let selects = |(module, declaration): (usize, usize)| {
        matches!(&program.modules[module].details[declaration], Detail::Struct(read)
            if !read.field_agreements.is_empty() || crate::declared::selects_pack_members(read))
    };
    let mut judging: HashSet<_> = applied()
        .filter(|&callee| is_struct(callee))
        .filter(|&callee| required(program, callee).is_some() || selects(callee))
        .collect();
    loop {
        let more: Vec<_> = passed
            .iter()
            .filter(|(declared, _)| is_struct(**declared) && !judging.contains(*declared))
            .filter(|(_, calls)| calls.iter().any(|call| judging.contains(&call.callee)))
            .map(|(declared, _)| *declared)
            .collect();
        if more.is_empty() {
            return judging;
        }
        judging.extend(more);
    }
}

/// The calls of generic declarations `expression` makes, at any depth.
pub(super) fn made_by(program: &Program, expression: &Expr, made: &mut Vec<Made>) {
    expression.walk(&mut |expression| {
        visit_anonymous_bodies(expression, &mut |part| made_at(program, part, made));
    });
}

/// The instance a call, function reference, or struct construction makes.
fn made_at(program: &Program, expression: &Expr, made: &mut Vec<Made>) {
    for (at, callee, constants) in program.all_made_const_inputs(expression) {
        // EXPR-5, CTRL-12: two readings of one site can supply
        // different argument types. Ask before grouping by instance.
        make_call(
            callee,
            at,
            constants,
            rejected_call(program, expression),
            made,
        );
    }
    // OPS-2, GEN-7: core's structural `==` calls the equality a program
    // declares for a part's type. A part that names a generic parameter is
    // compared by the instance, which reads the comparison again.
    if let Some((compared, scope)) = compared_by_parts(program, expression)
        && !crate::type_facts::mentions_any(&compared)
    {
        for call in program.part_calls(&compared, scope, expression.at) {
            made_at(program, &call, made);
        }
    }
    match &expression.kind {
        ExprKind::Construct {
            module,
            declaration,
            defaulted,
            infer_types,
            ..
        } if let Type::Named {
            arguments, widths, ..
        } = &expression.ty
            && applies_arguments(program, (*module, *declaration), arguments) =>
        {
            made.push(Made {
                rejected: false,
                callee: (*module, *declaration),
                generics: arguments.clone(),
                type_packs: crate::key_types::construction_packs(
                    program,
                    (*module, *declaration),
                    arguments,
                    widths.as_deref(),
                    *infer_types,
                ),
                defaulted: defaulted.clone(),
                constants: ConstArguments::default(),
                answers: Vec::new(),
                laws: Vec::new(),
                test_candidates: None,
                required: None,
                at: expression.at,
                via: None,
            });
        }
        _ => {}
    }
}

/// The calls a body makes at any depth, with its lexical callback laws. The
/// `==` of a `T?`, which is no call itself, makes those of its parts (OPS-2).
fn made_in(
    program: &Program,
    module: &crate::Module,
    caller: Option<usize>,
    body: &hir::Body,
    made: &mut Vec<Made>,
) {
    let caller = caller.and_then(|position| {
        let Detail::Callable(signature) = &module.details[position] else {
            return None;
        };
        Some(LexicalLaws {
            module,
            declaration: &module.declarations[position],
            signature,
        })
    });
    let mut visit = |expression: &Expr| {
        let first = made.len();
        made_at(program, expression, made);
        let ExprKind::Call { arguments, .. } = &expression.kind else {
            return;
        };
        for call in &mut made[first..] {
            if call
                .type_packs
                .iter()
                .any(|pack| pack.forwarded_from.is_some())
            {
                call.laws = function_laws(program, call.callee, arguments, |law, callback| {
                    callback_law(program, caller.as_ref(), law, callback)
                });
            }
        }
    };
    // FN-7, GEN-13d: an anonymous function given where its place is not
    // known has a checked body but no callee in the HIR. Follow those
    // bodies too, including nested ones, once each in this enclosing body.
    // Tests have no lexical caller, but keep initializers in their module.
    if module.direct_anonymous.is_empty() {
        walk_nested_calls(&body.statements, &mut visit);
        return;
    };
    let mut pending = vec![body.statements.as_slice()];
    let mut seen = HashSet::new();
    while let Some(statements) = pending.pop() {
        crate::instance_set::walk_nested_calls(statements, &mut |expression| {
            if matches!(expression.kind, ExprKind::Unread) && seen.insert(expression.at) {
                for kept in &module.direct_anonymous {
                    if kept.at == expression.at {
                        pending.push(kept.statements.as_slice());
                    }
                }
            } else {
                visit(expression);
            }
        });
    }
}

/// The `expect` lines of one declaration, as the instance walk reads
/// them (FN-20, GEN-7).
struct LineCalls {
    /// Each condition as a statement, in the order written.
    body: hir::Body,
    /// Whether a line reads or forwards a pack's entries (FN-19).
    forwarding: bool,
    /// Where a result in them is provisional, the calls whose types do not
    /// follow from it (GEN-7a, condition 4): any other is an instance's.
    independent: Option<HashSet<(Location, InstanceKey)>>,
}

impl LineCalls {
    /// The lines of `declaration`, or `None` where it writes none.
    fn of(
        program: &Program,
        source: &IndependentSourceBodies,
        (module, declaration): (usize, usize),
    ) -> Option<Self> {
        let lines = program.modules[module]
            .expectations
            .get(declaration)
            .filter(|lines| !lines.lines.is_empty())?;
        let body = lines.as_body();
        let independent = source.lines((module, declaration)).map(|lines| {
            let mut calls = Vec::new();
            made_in(
                program,
                &program.modules[module],
                Some(declaration),
                lines,
                &mut calls,
            );
            calls
                .iter()
                .map(|call| source_call_key(program, call))
                .collect()
        });
        Some(Self {
            forwarding: crate::instance_set::has_forwarded_calls(&body),
            body,
            independent,
        })
    }

    /// FN-20, GEN-7: `instance`, of a declaration of `module`, read its
    /// `expect` lines again, and the calls it made there, added to `made`,
    /// stand for the declared ones, whose places are added to `replaced`.
    /// Where it did not settle the lines, a declared call stands unless its
    /// types follow from a result the instance selects.
    fn in_instance(
        &self,
        (program, module): (&Program, &crate::Module),
        instance: &crate::instance::CheckedInstance,
        independent: Option<&HashSet<(Location, InstanceKey)>>,
        (replaced, made): (&mut HashSet<Location>, &mut Vec<Made>),
    ) {
        let placed = instance.expectations.as_ref();
        let settled = |at: Location| {
            (self.independent.as_ref())
                .is_none_or(|calls| calls.iter().any(|(independent, _)| *independent == at))
        };
        crate::instance_set::walk_body_calls(&self.body, &mut |call| {
            if placed.is_some() || !settled(call.at) {
                replaced.insert(call.at);
            }
        });
        if let Some(placed) = placed {
            let mut calls = Vec::new();
            made_in(program, module, None, &placed.as_body(), &mut calls);
            settled_calls(program, calls, independent, made);
        }
    }

    /// Whether the call `key` is can have other types in an instance than
    /// where its generic declaration is.
    fn provisional(&self, key: &(Location, InstanceKey)) -> bool {
        (self.independent.as_ref()).is_some_and(|calls| !calls.contains(key))
    }
}

/// True where a generic graph deferred a tail `switch` return-coverage
/// check to its instances (FN-7, CTRL-6).
fn has_graph_return_check(program: &Program, (module, declaration): (usize, usize)) -> bool {
    program.modules[module]
        .graph_return_checks
        .get(declaration)
        .is_some_and(Option::is_some)
}

/// The bodies and the `expect` lines as declared, read with provisional
/// operator and pack results unknown. Calls whose arguments still resolve can
/// be checked at their written sites, including in a generic declaration that
/// is never made.
pub(in crate::values) struct IndependentSourceBodies {
    bodies: HashMap<(usize, usize), hir::Body>,
    lines: HashMap<(usize, usize), hir::Body>,
}

impl IndependentSourceBodies {
    /// The body of `declaration` read so, where a result in it is
    /// provisional.
    pub(in crate::values) fn body(&self, declaration: (usize, usize)) -> Option<&hir::Body> {
        self.bodies.get(&declaration)
    }

    /// The `expect` lines of `declaration` read so, as one body, where a
    /// result in them is provisional (FN-20).
    pub(in crate::values) fn lines(&self, declaration: (usize, usize)) -> Option<&hir::Body> {
        self.lines.get(&declaration)
    }
}

pub(in crate::values) fn independent_source_bodies(program: &Program) -> IndependentSourceBodies {
    let mut read = IndependentSourceBodies {
        bodies: HashMap::new(),
        lines: HashMap::new(),
    };
    for (index, module) in program.modules.iter().enumerate() {
        for (position, declaration) in module.declarations.iter().enumerate() {
            let owner = declaration.typing_owner();
            let sites = &program.body_tree.owner(owner).sites;
            // The calls of `body` whose result an instance or a pack gives.
            let unsettled = |body: &hir::Body, selecting: &[values::candidates::Selecting]| {
                let mut unsettled: HashSet<_> = selecting
                    .iter()
                    .filter(|call| call.result.is_some())
                    .filter_map(|call| sites.at(call.at))
                    .collect();
                crate::instance_set::walk_body_calls(body, &mut |value| {
                    if matches!(called_or_referenced(value), Some(Callee::DeferredPackCall)) {
                        unsettled.extend(sites.at(value.at));
                    }
                });
                unsettled
            };
            let key = (index, position);
            let selecting = |sites: &[Vec<values::candidates::Selecting>]| {
                sites.get(position).cloned().unwrap_or_default()
            };
            let independent = |part, unsettled: &HashSet<_>| {
                values::independent_source(program, module, position, part, unsettled)
            };
            if let Some(Some(body)) = module.bodies.get(position) {
                let unsettled = unsettled(body, &selecting(&module.selecting));
                if !unsettled.is_empty() || program.callback_phase_bodies.contains(&key) {
                    let body = independent(crate::body::Slot::Body, &unsettled);
                    read.bodies.extend(body.map(|body| (key, body)));
                }
            }
            if let Some(lines) = module.expectations.get(position)
                && !lines.lines.is_empty()
            {
                let unsettled = unsettled(&lines.as_body(), &selecting(&module.expect_selecting));
                if !unsettled.is_empty() {
                    let lines = independent(crate::body::Slot::Expect(0), &unsettled);
                    read.lines.extend(lines.map(|lines| (key, lines)));
                }
            }
        }
    }
    read
}

fn source_call_key(program: &Program, call: &Made) -> (Location, InstanceKey) {
    (call.at, instance_key(program, call))
}

/// A reread makes its own calls. The same final HIR is used regardless
/// of what caused the reread (GEN-7).
fn concrete_body_calls(
    program: &Program,
    instance: &crate::instance::CheckedInstance,
    independent: Option<&HashSet<(Location, InstanceKey)>>,
    made: &mut Vec<Made>,
) {
    let mut calls = Vec::new();
    walk_nested_calls(&instance.body.statements, &mut |expression| {
        made_at(program, expression, &mut calls);
    });
    settled_calls(program, calls, independent, made);
}

/// Adds to `made` those of `calls`, read in one instance, whose arguments
/// it settles and that are no root of their own (`independent`).
fn settled_calls(
    program: &Program,
    calls: Vec<Made>,
    independent: Option<&HashSet<(Location, InstanceKey)>>,
    made: &mut Vec<Made>,
) {
    made.extend(calls.into_iter().filter(|call| {
        call.required.is_none()
            && !independent.is_some_and(|calls| calls.contains(&source_call_key(program, call)))
            && call.type_packs.iter().all(|pack| {
                pack.forwarded_from.is_none() && pack.types_with_prefix().all(values::fit::whole)
            })
            && call
                .generics
                .iter()
                .enumerate()
                .all(|(position, argument)| {
                    resolved_default_argument(argument)
                        || call
                            .type_packs
                            .iter()
                            .any(|pack| pack.parameter == position)
                })
    }));
}

/// Graph settlement can finish an unresolved call without rereading
/// the body. The source's already-resolved calls still stand there.
fn made_after_inference(
    program: &Program,
    source: &hir::Body,
    settled: &crate::instance::CheckedInstance,
    made: &mut Vec<Made>,
) {
    let mut pending = HashSet::new();
    walk_nested_calls(&source.statements, &mut |expression| {
        if lifting::pending_function_inference(&expression.kind)
            || matches!(
                expression.kind,
                ExprKind::Call {
                    callee: Callee::DeferredOperator(_),
                    ..
                } | ExprKind::DeferredBinary { .. }
                    | ExprKind::DeferredNegation { .. }
            )
        {
            pending.insert(expression.at);
        }
    });
    if pending.is_empty() {
        return;
    }
    settled.walk_calls(&mut |expression| {
        if pending.contains(&expression.at)
            && let Some(callee @ (Callee::Function { .. } | Callee::Candidate { .. })) =
                called_or_referenced(expression)
            && callee.generics().iter().all(resolved_default_argument)
        {
            made_at(program, expression, made);
        }
    });
}

/// The types that `owner` writes, but for those in a branch that only an
/// instance selects (GEN-7j, condition 2), whose reading judges them, and
/// those of each loop pass that was read (CTRL-16).
fn unselected_types(
    program: &Program,
    owner: crate::body::OwnerId,
) -> impl Iterator<Item = (Location, &Type)> {
    let branches = values::tables::unjudged_branches(program, owner);
    let passes = (program.module_of(owner)).and_then(|module| module.pass_types.get(&owner));
    (program.owner_types(owner, branches)).chain(
        passes
            .into_iter()
            .flatten()
            .map(|written| (written.at, &written.ty)),
    )
}
