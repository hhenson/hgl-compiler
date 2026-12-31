//! The walk of the instances a program's calls make: the calls each body
//! makes, the `requires` of every instance they reach, and the reports at
//! the calls that make it (GEN-3, GEN-7, GEN-16). Part of [`super`].

use crate::const_inputs::ConstInputReads;
use crate::declared::{WEIGHT, argument_weight};
use crate::obligations::ObligationReads;
use crate::substitution::Specialization;
use crate::values::inference::ContextualPacks;
use crate::values::instance_requests::InstanceRequests;
use crate::values::operands::DeclarationOperands;
use crate::values::tables::BranchTables;
use crate::values::type_queries::InstanceQueries;
use std::borrow::Cow;
use std::ops::ControlFlow;

use super::branch_types::InstanceBranches;
use super::*;
use crate::body::{Term, TermKey, terms::IterationKind};
use crate::instance_set::called_or_referenced;
use crate::values::law_calls::{LexicalLaws, callback_law, function_laws};
use crate::values::{self, lifting};

/// A call, in a typed body, of a function or a struct with generic
/// parameters: what it calls, what it gives those parameters, and where
/// it is written.
#[derive(Clone)]
pub(in crate::values) struct Made {
    /// EXPR-5, ERR-9: this call's arguments failed to fit. Still check
    /// the instance for independent errors, but its drops need a fitting call.
    pub(super) rejected: bool,
    pub(super) callee: (usize, usize),
    pub(super) generics: Vec<Argument>,
    pub(super) type_packs: Vec<hir::TypePackArgument>,
    /// Which of `generics`, by position, the call left to the parameters'
    /// own defaults (GEN-2d).
    pub(super) defaulted: Vec<usize>,
    pub(super) constants: ConstArguments,
    /// What answers each requirement the callee states at this call
    /// (`hir::Answer`), with the call's generic arguments in place.
    pub(super) answers: Vec<hir::Answer>,
    /// Callback laws established where the call was written (GEN-18).
    pub(super) laws: Vec<LawAnswer>,
    /// The module whose test candidates are in scope while making this call.
    pub(super) test_candidates: Option<crate::TestCandidateScope>,
    /// For a call of an operation the enclosing declaration requires
    /// (`Callee::Required`), the requirement's position: what it calls
    /// is the candidate the instance's caller answers it with. `callee`,
    /// `generics` and `answers` say nothing then.
    pub(super) required: Option<usize>,
    pub(super) at: Location,
    /// A concrete forwarding path that exposed this call to the walk.
    pub(super) via: Option<Rc<MakingPath>>,
}

/// What a call gives its callee's generic parameters, and its type packs.
type Given<'a> = (&'a [Argument], &'a [hir::TypePackArgument]);

impl Made {
    /// GEN-7p: reuse a forwarding discovery at an equal outside call.
    pub(in crate::values) fn at_forwarding_root(
        &self,
        at: Location,
        paths: &mut HashMap<*const MakingPath, Rc<MakingPath>>,
    ) -> Self {
        let mut made = self.clone();
        made.at = at;
        made.via = self.via.as_deref().map(|path| path.with_root(at, paths));
        made
    }

    /// GEN-7p: the same instance and pack bindings at every step of the path.
    fn making_call(&self, program: &Program) -> MakingCall {
        MakingCall::new(
            program,
            self.callee,
            &self.generics,
            &self.type_packs,
            self.at,
        )
    }

    fn given(&self) -> Given<'_> {
        (&self.generics, &self.type_packs)
    }

    /// GEN-1a, GEN-7p: an inferred pack can be the only place the
    /// call passes on an enclosing type, including a field (GEN-10h).
    fn passes_arguments(&self, declared: &[Location]) -> bool {
        passes_on(&self.generics, declared) || packs_pass_on(&self.type_packs, declared)
    }

    /// GEN-7, GEN-17: the caller's instance supplies required candidates,
    /// generic arguments, reflected members and forwarded packs.
    fn depends_on_caller(&self, declared: &[Location]) -> bool {
        self.required.is_some()
            || self.passes_arguments(declared)
            || reflects(&self.generics, declared)
            || self
                .type_packs
                .iter()
                .any(|pack| pack.forwarded_from.is_some())
    }

    /// GEN-7c, ERR-9: a struct rejected with the body's own arguments
    /// must not be judged again with each substitution. A required
    /// operation has no callee to look up until an instance answers it.
    fn rejected_struct(&self, program: &Program, diagnostics: &Diagnostics) -> bool {
        self.required.is_none()
            && program.modules[self.callee.0].declarations[self.callee.1].kind
                == DeclarationKind::Struct
            && rejected_instance(program, (self.callee, self.at), self.given(), diagnostics)
    }
}

/// What `made` gives each generic parameter of its callee, `detail`, and
/// each type pack. GEN-10c: a struct's application writes the types its
/// pack takes among its arguments; here each parameter has its own, and
/// the pack has its types.
fn made_arguments<'a>(
    detail: &Detail,
    made: &'a Made,
) -> (Cow<'a, [Argument]>, Cow<'a, [hir::TypePackArgument]>) {
    match detail {
        Detail::Struct(read) => (
            read.slotted_in(
                &made.generics,
                read.pack_widths(&made.type_packs).as_deref(),
            ),
            if made.type_packs.is_empty() {
                Cow::Owned(crate::key_types::struct_packs(read, &made.generics))
            } else {
                Cow::Borrowed(&made.type_packs)
            },
        ),
        _ => (
            Cow::Borrowed(&made.generics[..]),
            Cow::Borrowed(&made.type_packs[..]),
        ),
    }
}

/// The compile-time arguments a call gives, as read for its instance.
pub(super) type ConstArguments = crate::program_tables::ReadInputs;

/// How many instances one call is followed to ([`crate::INSTANCES`]). A
/// recursion that gives new arguments each time, `grow<N * 2>` and
/// `grow<N * 2 + 1>` in `grow<const N: i64>`, makes instances without
/// end; what is past this many is not told, and is reported where it is
/// called from (`generic.instance_limit`).
use crate::INSTANCES;

/// Collects top-level instance roots from `module`'s statements, tests, run
/// body, and constants.
fn collect_module_roots(program: &Program, module: &crate::Module, given: &mut Vec<Made>) {
    for body in module.statement_bodies() {
        made_in(program, module, None, body, given);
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
pub(in crate::values) fn check_bind_instances(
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
        if !diagnostics.as_slice().contains(report) {
            diagnostics.emit(report.clone());
        }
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
    mut given: Vec<Made>,
    source: &IndependentSourceBodies,
    store_keys: StoreKeys<'_>,
    read: usize,
    diagnostics: &mut Diagnostics,
) {
    let whole_program = store_keys.is_some();
    let declared_reports = diagnostics.len();
    let bodies = BodyCalls::collect(program, source, whole_program, &mut given, diagnostics);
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
        declared_reports,
        read,
    };
    let mut reports = WalkReports {
        told: HashSet::new(),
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
}

impl BodyCalls {
    /// Reads every declaration. With `whole_program`, adds the calls that
    /// give every argument to `given`.
    fn collect(
        program: &Program,
        source: &IndependentSourceBodies,
        whole_program: bool,
        given: &mut Vec<Made>,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut found = Self::default();
        for (index, module) in program.modules.iter().enumerate() {
            for position in 0..module.declarations.len() {
                let roots = whole_program.then_some(&mut *given);
                found.read_declaration(program, source, (index, position), roots, diagnostics);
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
        given: Option<&mut Vec<Made>>,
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
        for (at, ty) in unselected_types(program, module.declarations[position].typing_owner()) {
            applied_in(program, ty, at, scope, &mut made);
        }
        self.note_rereads(program, (index, position), !declared.is_empty());
        let from = CallSource {
            fields: fields::field_values(program, (index, position)),
            declared,
            forwarding,
            body_calls,
            line_calls,
            independent,
            lines,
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
            if call.rejected_struct(program, diagnostics)
                || awaits_pass(program, module, position, forwards, &call)
            {
                continue;
            }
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
            if needs_instance || call.depends_on_caller(declared) {
                self.passed.entry((index, position)).or_default().push(call);
            } else {
                let checks_const_inputs = call.constants.limit.is_some()
                    || call.constants.outgrown
                    || !call.constants.values.is_empty();
                // A concrete reread checks the calls whose inputs changed.
                // This call already has its own independent checking root.
                // An instance reads its lines again wherever it is made.
                if of_line.is_some()
                    || call_index < body_calls && (independent.is_some() || checks_const_inputs)
                {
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
    /// The structs that a `requires` can reject ([`judging_structs`]).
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
                            if !read.field_agreements.is_empty())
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
            .chain(super::branch_types::instance_declarations(program))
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
    waiting: std::collections::VecDeque<Waiting>,
    parents: Vec<Parent>,
    /// The pack shape of each of `parents` (GEN-13).
    shapes: Vec<PackShape>,
    /// How many instances of each declaration this one has made.
    followed: HashMap<(usize, usize), usize>,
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
        // report a second reading of its instance.
        (self.resultless || undetermined)
            && declared.iter().any(|report| {
                let span = declaration.extent(program);
                report.severity == Severity::Error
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
            waiting: std::collections::VecDeque::from([(root, None, root_untold)]),
            parents: Vec::new(),
            shapes: Vec::new(),
            followed: HashMap::new(),
        };
        while let Some(next) = walk.waiting.pop_front() {
            if self.judge_instance(&mut walk, next, reports).is_break() {
                break;
            }
        }
    }

    /// Judges one instance and puts those its calls make in the queue. Breaks
    /// where the walk from this root ends (GEN-13).
    fn judge_instance(
        &self,
        walk: &mut RootWalk<'_>,
        (made, parent, making): Waiting,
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
        if *count > INSTANCES {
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
        let declared_reports = &reports.diagnostics.as_slice()[..self.declared_reports];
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
        };
        if chain.rejects_names(program, &generics, reports.diagnostics) {
            return ControlFlow::Continue(());
        }
        let enclosing_packs = match &unit.details[made.callee.1] {
            Detail::Callable(signature) => &signature.generics[..],
            Detail::Struct(read) => &read.generics[..],
            _ => &[],
        };
        let enclosing_packs =
            values::dependent_packs::PackTypes::new(enclosing_packs, &given_packs);
        // GEN-7j: of the branches that a test of a type selects, only the
        // one this instance selects is judged, after the rest of the body.
        let branches = InstanceBranches::of(program, made.callee, &map, &enclosing_packs);
        let judged = |key| branches.leave_to_each_instance(program, key);
        let project = |ty: &Type| enclosing_packs.project(ty, &map).ok();
        if chain.rejects_types(program, judged, project, reports.diagnostics)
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
        let reread_body = reading.reread_body();
        // What each call of the instance calls, with what it gives
        // the callee's generic parameters and what answers the
        // callee's requirements there, and where it is written.
        let mut calls: Vec<Resolved> = reading
            .instance_calls
            .into_iter()
            .map(Resolved::reread)
            .collect();
        let exhausted = self.place_calls(&placement, &replaced, &mut calls, reports.diagnostics)?;
        if !reread_body && !selecting.is_empty() {
            self.select_calls(&placement, &mut calls, reports);
        }
        // GEN-3, ERR-9: a call whose `requires` the graph's reading found
        // not to hold is told above, and makes no instance. A report
        // from its body would cascade.
        if rechecks.graph {
            calls.retain(|call| {
                let given = (&call.generics[..], &call.type_packs[..]);
                !rejected_instance(program, (call.callee, call.at), given, &reading.reports)
            });
        }
        let visit = Visit {
            made: &made,
            parent,
            making: &making,
            root_calls: &root_calls,
            from: &from,
        };
        if self.follow_calls(walk, visit, calls, reports) || exhausted {
            past_the_limit(&from, made.callee, program, reports.diagnostics);
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(())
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
        let made_instance = if self.reached.bodies.configured.contains(&made.callee) {
            values::operator_defaults::check_instance(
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
                emit_instance_report(report.clone(), &paths, diagnostics);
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
            let paths = chain.paths(program, chain.from);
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
            declared,
            map,
            enclosing_packs,
            inner,
            ..
        } = placement;
        let mut exhausted = false;
        for call in inner.iter().filter(|call| !replaced.contains(&call.at)) {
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
                        _ => given_in(program, argument, map, declared),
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
                            .filter(|_| !rejected_there)
                    {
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
                                    program,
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
            calls.push(Resolved {
                rejected: call.rejected,
                callee,
                generics,
                type_packs,
                constants: call.constants.clone(),
                forwarded,
                laws: call.laws.clone(),
                answers,
                test_candidates: call.test_candidates.or(made.test_candidates),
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
            .with_arguments(instance.collect());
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
        let Visit {
            made,
            parent,
            making,
            root_calls,
            from,
        } = visit;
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
            if bounded_instance_key(callee, &generics, &type_packs, &answers).is_none() {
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
            if forwarded || applied && required(program, callee).is_some() {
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
                let mut typer = Typer::from_env(env, found.selecting, reports.diagnostics);
                let chain = InstanceChain {
                    made,
                    from: root_calls,
                    parent,
                    parents: &walk.parents,
                };
                if chain.rejects_application(
                    &mut typer,
                    (callee, at),
                    (&generics, &type_packs),
                    forwarded.then_some(&laws),
                ) {
                    continue;
                }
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
            let child_calls = untold(&reports.told, &key, making, walk.all_calls);
            if !child_calls.is_empty() && walk.seen.insert(key) {
                let mut caller = *link.get_or_insert_with(|| {
                    let index = walk.parents.len();
                    walk.parents.push((made.making_call(program), parent));
                    index
                });
                if let Some(path) = via {
                    // The new instance is the first call on this path.
                    // Keep any omitted defaults between it and its body.
                    let defaults: Vec<_> = path.calls().skip(1).collect();
                    for default in defaults.into_iter().rev() {
                        let index = walk.parents.len();
                        walk.parents.push((default.clone(), Some(caller)));
                        caller = index;
                    }
                }
                walk.shapes.resize(walk.parents.len(), shape);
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
    if forwarding && reads_pending_entry(call) {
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

/// Whether a call's generic arguments hold a type not yet known: in a
/// forwarding body, that of a pack entry read before the entries are.
fn reads_pending_entry(call: &Made) -> bool {
    let unknown = |ty: &Type| ty.any_part(&|part| matches!(part, Type::Unknown), &|_| false);
    call.generics
        .iter()
        .any(|argument| matches!(argument, Argument::Type(ty) if unknown(ty)))
        || call
            .type_packs
            .iter()
            .flat_map(hir::TypePackArgument::types_with_prefix)
            .any(unknown)
}

/// One call in a chain of concrete instances, shown with the instance it makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MakingCall {
    pub(super) at: Location,
    pub(super) instance: String,
}

/// A non-generic making site and the concrete forwarding path it exposes.
#[derive(Clone)]
struct InstanceRoot {
    at: Location,
    via: Option<Rc<MakingPath>>,
}

impl InstanceRoot {
    /// GEN-7p: the call written outside every generic body. A call in a
    /// default is made by the call that omits the argument (UNIT-8, TYPE-5).
    fn outermost(&self) -> Location {
        let calls = self.via.as_ref().and_then(|via| via.calls().last());
        calls.map_or(self.at, |call| call.at)
    }
}

/// The calls from an instance out to the call written outside every
/// generic body, innermost first (GEN-7). The calls one instance makes
/// share its path, so a walk keeps one call for each instance it makes.
#[derive(Debug)]
pub(in crate::values) struct MakingPath {
    call: MakingCall,
    outer: Option<Rc<MakingPath>>,
}

impl MakingPath {
    /// `call`, made inside the instance whose path is `outer`.
    pub(in crate::values) fn new(call: MakingCall, outer: Option<Rc<MakingPath>>) -> Rc<Self> {
        Rc::new(Self { call, outer })
    }

    /// Each call on the path, from this one out.
    pub(in crate::values) fn calls(&self) -> impl Iterator<Item = &MakingCall> {
        std::iter::successors(Some(self), |path| path.outer.as_deref()).map(|path| &path.call)
    }

    /// GEN-7p: copy the path for a new outside call, sharing already copied
    /// tails by their original node identity for this root.
    fn with_root(&self, at: Location, paths: &mut HashMap<*const Self, Rc<Self>>) -> Rc<Self> {
        let mut pending = Vec::new();
        let mut next = Some(self);
        let mut outer = None;
        while let Some(path) = next {
            let key = std::ptr::from_ref(path);
            if let Some(copied) = paths.get(&key) {
                outer = Some(Rc::clone(copied));
                break;
            }
            pending.push((key, path));
            next = path.outer.as_deref();
        }
        for (key, path) in pending.into_iter().rev() {
            let mut call = path.call.clone();
            if path.outer.is_none() {
                call.at = at;
            }
            let copied = Self::new(call, outer);
            paths.insert(key, Rc::clone(&copied));
            outer = Some(copied);
        }
        // The walk starts with this path, so it always finds or copies a node.
        outer.unwrap()
    }
}

/// A long path is let go one call at a time, and not by a call for each.
impl Drop for MakingPath {
    fn drop(&mut self) {
        let mut outer = self.outer.take();
        while let Some(path) = outer {
            // `Rc::try_unwrap` takes the path where nothing else holds it.
            outer = Rc::try_unwrap(path)
                .ok()
                .and_then(|mut path| path.outer.take());
        }
    }
}

impl MakingCall {
    /// Where the call is written.
    pub(crate) fn at(&self) -> Location {
        self.at
    }

    /// The call at `at`, with the instance of `callee` it makes.
    pub(crate) fn new(
        program: &Program,
        callee: (usize, usize),
        generics: &[Argument],
        packs: &[hir::TypePackArgument],
        at: Location,
    ) -> Self {
        Self {
            at,
            instance: instance_name(program, callee, generics, packs),
        }
    }
}

/// Walk the saved parent indices from the innermost call to the root.
fn making_path<'a>(
    current: MakingCall,
    mut parent: Option<usize>,
    parent_at: impl Fn(usize) -> &'a (MakingCall, Option<usize>),
) -> Vec<MakingCall> {
    let mut path = vec![current];
    while let Some(index) = parent {
        let (caller, previous) = parent_at(index);
        path.push(caller.clone());
        parent = *previous;
    }
    path
}

/// The route to this instance, recorded as parent links in the bounded walk.
struct InstanceChain<'a> {
    made: &'a Made,
    from: &'a [InstanceRoot],
    parent: Option<usize>,
    parents: &'a [Parent],
}

impl InstanceChain<'_> {
    /// GEN-7, GEN-7p: check forwarded calls and struct applications
    /// with each root's own path to the instance making the call.
    fn rejects_application(
        &self,
        typer: &mut Typer<'_>,
        (callee, at): ((usize, usize), Location),
        (generics, packs): Given<'_>,
        forwarded: Option<&[LawAnswer]>,
    ) -> bool {
        let program = typer.env.program;
        let mut rejected = false;
        for call in self.from {
            if let Some(laws) = forwarded {
                let before = typer.results.diagnostics.len();
                typer.check_forwarded_packs(call.at, callee, generics, packs);
                if typer.results.diagnostics.len() == before {
                    typer.pack_requires_met_with_laws(call.at, callee, generics, packs, laws);
                }
                rejected |= typer.results.diagnostics.len() != before;
            } else {
                let path = || self.paths(program, [call]).pop().unwrap_or_default();
                rejected |=
                    typer.instance_met((call.outermost(), at), callee, (generics, packs), &path);
            }
        }
        rejected
    }

    /// Reports the generic parameters whose names do not fit the kind this
    /// instance gives them. Returns true if there are any.
    fn rejects_names(
        &self,
        program: &Program,
        generics: &[Argument],
        diagnostics: &mut Diagnostics,
    ) -> bool {
        let name_reports =
            crate::type_values::instance_parameter_names(program, self.made.callee, generics);
        let rejects = !name_reports.is_empty();
        if rejects {
            let paths = self.paths(program, self.from);
            for report in name_reports {
                // TYPE-18 requires the declared name as primary, even
                // when GEN-13 determines its kind at a making call.
                let report = line_reports::with_making_calls(report, &paths);
                if !diagnostics.as_slice().contains(&report) {
                    diagnostics.emit(report);
                }
            }
        }
        rejects
    }

    /// Checks inherited field agreement (TYPE-4), deltas (TYPE-16) of the
    /// terms that `judged` admits, and other written types in this instance.
    /// Returns true if any check rejects the instance.
    fn rejects_types(
        &self,
        program: &Program,
        judged: impl Fn(TermKey) -> bool,
        project: impl Fn(&Type) -> Option<Type>,
        diagnostics: &mut Diagnostics,
    ) -> bool {
        let callee = self.made.callee;
        if let Detail::Struct(read) = &program.modules[callee.0].details[callee.1]
            && !read.field_agreements.is_empty()
        {
            let mut reports = Diagnostics::new();
            crate::declared::instance_field_agreements(
                program,
                read,
                &self.made.generics,
                read.pack_widths(&self.made.type_packs).as_deref(),
                &mut reports,
            );
            if self.rejects(program, &reports, diagnostics) {
                return true;
            }
        }
        let mut deltas = Diagnostics::new();
        crate::type_values::instance_deltas(program, callee, judged, &project, &mut deltas);
        if deltas.has_errors() {
            let paths = self.paths(program, self.from);
            for report in deltas.as_slice() {
                emit_instance_report(report.clone(), &paths, diagnostics);
            }
            return true;
        }
        let reports = written_type_reports(program, self.made, project);
        if reports.has_errors() {
            emit_type_reports(&reports, &self.paths(program, self.from), diagnostics);
        }
        reports.has_errors()
    }

    /// TYPE-1, GEN-7p: check keys left to this instance, suppressing a
    /// repeat if a supplying call already reports the key fault.
    fn rejects_keys(
        &self,
        program: &Program,
        judged: impl Fn(TermKey) -> bool,
        project: impl Fn(&Type) -> Option<Type>,
        diagnostics: &mut Diagnostics,
    ) -> bool {
        let mut key_reports = Diagnostics::new();
        crate::key_types::instance_key_types(
            program,
            self.made.callee,
            judged,
            project,
            self.made.via.is_some(),
            &mut key_reports,
        );
        if key_reports.has_errors() {
            let paths = self.paths(program, self.from);
            for report in key_reports.as_slice() {
                if !diagnostics.as_slice().iter().any(|existing| {
                    existing.code == report.code
                        && paths
                            .iter()
                            .flatten()
                            .any(|call| existing.primary == call.at)
                }) {
                    emit_instance_report(report.clone(), &paths, diagnostics);
                }
            }
        }
        key_reports.has_errors()
    }

    /// Reports what rejects this instance at each supplying call that does not
    /// tell it yet (GEN-7p, ERR-9). True where something does.
    fn rejects(
        &self,
        program: &Program,
        reports: &Diagnostics,
        diagnostics: &mut Diagnostics,
    ) -> bool {
        if reports.has_errors() {
            let paths = self.paths(program, self.from);
            for report in reports.as_slice() {
                let untold = |path: &&Vec<_>| !told_on(diagnostics, report, path);
                let untold: Vec<_> = paths.iter().filter(untold).cloned().collect();
                emit_instance_report(report.clone(), &untold, diagnostics);
            }
        }
        reports.has_errors()
    }

    /// GEN-7p: name the instance path from each outside call to an
    /// endpoint read that rejects in the generic hook.
    fn report_endpoint_reads(
        &self,
        program: &Program,
        reports: &Diagnostics,
        diagnostics: &mut Diagnostics,
    ) {
        if reports.as_slice().is_empty() {
            return;
        }
        let paths = self.paths(program, self.from);
        let paths: Vec<_> = paths.iter().map(Vec::as_slice).collect();
        for report in reports.as_slice() {
            if !diagnostics.as_slice().contains(report) {
                emit_labeled_instance_report(
                    report.clone(),
                    &paths,
                    diagnostics,
                    "this endpoint read in the generic hook is checked for this instance",
                );
            }
        }
    }

    /// One path per supplying call, starting at the innermost instance.
    fn paths<'a>(
        &self,
        program: &Program,
        from: impl IntoIterator<Item = &'a InstanceRoot>,
    ) -> Vec<Vec<MakingCall>> {
        let current = self.made.making_call(program);
        let path = making_path(current, self.parent, |index| &self.parents[index]);
        let (root, inner) = path
            .split_last()
            .expect("the path contains its current call");
        from.into_iter()
            .map(|from| {
                let mut path = inner.to_vec();
                match &from.via {
                    Some(via) => path.extend(via.calls().cloned()),
                    None => path.push(MakingCall {
                        at: from.at,
                        instance: root.instance.clone(),
                    }),
                }
                path
            })
            .collect()
    }
}

/// GEN-7 D1: rereading a rejected list literal can put the concrete
/// count in the message. Match that TYPE-10 mismatch by its location.
fn body_already_reported(diagnostics: &Diagnostics, report: &Diagnostic) -> bool {
    if report.rule != Some("TYPE-10") || report.code != Code::Catalogued(codes::TYPE_MISMATCH) {
        return diagnostics.as_slice().contains(report);
    }
    diagnostics.as_slice().iter().any(|existing| {
        existing.rule == report.rule
            && existing.code == report.code
            && existing.primary == report.primary
    })
}

/// What is wrong with the types the body writes in the instance `made`:
/// the sizes they have there (TYPE-10, TYPE-11), or else whether they are
/// types there (GEN-7 I10, I11). `project` puts the instance's arguments
/// in a type.
fn written_type_reports(
    program: &Program,
    made: &Made,
    project: impl Fn(&Type) -> Option<Type>,
) -> Diagnostics {
    let mut reports = Diagnostics::new();
    let (slotted, _) = made_arguments(&program.modules[made.callee.0].details[made.callee.1], made);
    values::sizes::instance_sizes(program, made.callee, &slotted, &project, &mut reports);
    if !reports.has_errors() {
        values::instance_types::instance_types(
            program,
            made.callee,
            (&made.generics, &made.type_packs),
            project,
            &mut reports,
        );
    }
    reports
}

/// Reports what [`written_type_reports`] found at each outer making call.
fn emit_type_reports(
    reports: &Diagnostics,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    for report in reports.as_slice() {
        let paths = untold_type_paths(paths, report, diagnostics);
        emit_instance_report(report.clone(), &paths, diagnostics);
    }
}

/// The `paths` whose outer call is not yet told `report`, one for each
/// such call. ERR-9: one fault is reported once, though the type a
/// construction writes and the construction both make the instance, and
/// though reading a pack's entries told the `signal` of the call before.
fn untold_type_paths(
    paths: &[Vec<MakingCall>],
    report: &Diagnostic,
    diagnostics: &Diagnostics,
) -> Vec<Vec<MakingCall>> {
    let signal = report.code == Code::Catalogued(codes::SIGNAL_POSITION);
    // `Duo<i64>` and the construction `Duo<i64>()` begin at one place.
    let start = |at: Location| (at.file, at.span.start);
    let mut outer = HashSet::new();
    paths
        .iter()
        .filter(|path| {
            path.last().is_none_or(|call| {
                outer.insert(start(call.at))
                    && !diagnostics.as_slice().iter().any(|existing| {
                        existing.code == report.code
                            && start(existing.primary) == start(call.at)
                            && (signal || existing.message == report.message)
                    })
            })
        })
        .cloned()
        .collect()
}

/// Report the instance's rejection once at each outer making call.
/// Keep the failing body location and the intermediate calls beside it.
///
/// FN-4: an invariant rejection is also told at the call that makes the
/// instance directly, the site that fixes the invalid binding. A
/// forwarding caller of that same call does not repeat it there: both
/// reads point at the same operand, and the direct read exists on its
/// own when the caller is removed. A rejection only a caller's binding
/// makes is still told at that call.
pub(in crate::values) fn emit_instance_report(
    report: Diagnostic,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    // A one-call path tells the rejection at the call that makes the
    // instance directly. Take out a repeat a forwarding caller of that
    // call told before this read.
    let direct: Vec<&[MakingCall]> = paths
        .iter()
        .filter(|path| path.len() == 1)
        .map(Vec::as_slice)
        .collect();
    for path in &direct {
        if let Some(call) = path.first() {
            drop_forwarded_repeats(diagnostics, &report, call.at);
        }
    }
    let told: Vec<Location> = direct
        .iter()
        .filter_map(|path| path.first().map(|call| call.at))
        .collect();
    // A longer path repeats the rejection at its outermost call unless
    // the direct read of the same innermost call already told it.
    let mut untold = Vec::new();
    for path in paths {
        // GEN-13, ERR-9: the bound that rejects the outermost call is told
        // there once, though a callee in the instance passes it too.
        if report.code == Code::Catalogued(codes::INSTANCE_LIMIT)
            && path
                .last()
                .is_some_and(|call| limit_reported(diagnostics, call.at))
        {
            continue;
        }
        if path.len() > 1 {
            let Some(inner) = path.first() else {
                continue;
            };
            if told.contains(&inner.at)
                || diagnostics
                    .as_slice()
                    .iter()
                    .any(|existing| told_at(existing, &report, inner.at))
            {
                continue;
            }
        }
        untold.push(path.as_slice());
    }
    emit_labeled_instance_report(
        report,
        &untold,
        diagnostics,
        "the instance's body rejects here",
    );
}

/// True when `existing` tells this rejection at `innermost`, the call
/// that makes the instance directly.
fn told_at(existing: &Diagnostic, report: &Diagnostic, innermost: Location) -> bool {
    existing.code == report.code
        && existing.message == report.message
        && existing.primary == innermost
        && existing.related.iter().any(|label| {
            label.location == report.primary && label.message == "the instance's body rejects here"
        })
}

/// Take out a repeat of this rejection told at a forwarding caller of
/// the call that now tells it directly.
fn drop_forwarded_repeats(diagnostics: &mut Diagnostics, report: &Diagnostic, innermost: Location) {
    let mut index = 0;
    while index < diagnostics.len() {
        let existing = &diagnostics.as_slice()[index];
        let repeat = existing.code == report.code
            && existing.message == report.message
            && existing.primary != innermost
            && existing.related.iter().any(|label| {
                label.location == innermost
                    && label.message.starts_with("this call makes the instance")
            })
            && existing.related.iter().any(|label| {
                label.location == report.primary
                    && label.message == "the instance's body rejects here"
            });
        if repeat {
            diagnostics.remove(index);
        } else {
            index += 1;
        }
    }
}

/// True when `diagnostics` tells `report` already at the call at the end of
/// `path`, the one written outside every generic body (GEN-7p, ERR-9).
fn told_on(diagnostics: &Diagnostics, report: &Diagnostic, path: &[MakingCall]) -> bool {
    path.last().is_some_and(|call| {
        (diagnostics.as_slice().iter()).any(|existing| told_at(existing, report, call.at))
    })
}

/// Report an instance error with a label that identifies its failing source.
pub(crate) fn emit_labeled_instance_report(
    report: Diagnostic,
    paths: &[&[MakingCall]],
    diagnostics: &mut Diagnostics,
    source: &str,
) {
    let mut groups = HashMap::<Location, Vec<&[MakingCall]>>::new();
    for path in paths {
        if let Some(outer) = path.last() {
            groups.entry(outer.at).or_default().push(path);
        }
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(at, _)| (at.file, at.span.start, at.span.end));
    for (at, paths) in groups {
        let mut here = report.clone().with_related(report.primary, source);
        here.primary = at;
        for call in paths.into_iter().flatten() {
            let message = format!("this call makes the instance `{}`", call.instance);
            if call.at == at {
                if !here.notes.contains(&message) {
                    here = here.with_note(message);
                }
            } else if !here
                .related
                .iter()
                .any(|label| label.location == call.at && label.message == message)
            {
                here = here.with_related(call.at, message);
            }
        }
        if !diagnostics.as_slice().contains(&here) {
            diagnostics.emit(here);
        }
    }
}

/// Gather the paths that make each instance and give it this rejection.
#[derive(Default)]
struct InstanceCallRejections {
    by_instance: HashMap<InstanceKey, Vec<usize>>,
    reports: Vec<(Diagnostic, Vec<Vec<MakingCall>>)>,
}

impl InstanceCallRejections {
    /// GEN-7p: report graph faults that name the making instances and
    /// tell the other checks at the calls that make the instance, with
    /// `message` at their graph destinations.
    fn graph_reports(
        &mut self,
        program: &Program,
        chain: &InstanceChain,
        selecting: &[values::candidates::Selecting],
        (reports, message): (&Diagnostics, &str),
        diagnostics: &mut Diagnostics,
    ) {
        let mut elsewhere = Diagnostics::new();
        for report in reports.as_slice() {
            if diagnostics.as_slice().contains(report) {
                continue;
            }
            // GEN-7i: a bound that settles in a graph names the same
            // instances as a bound checked by rereading a value body.
            // So does what a body does with a `signal` (GEN-7m, GEN-7o), and
            // a `requires` that does not hold in the instance (GEN-7g).
            if [
                codes::LIST_INDEX,
                codes::SIGNAL_POSITION,
                codes::DELTA_UNSUPPORTED_SHAPE,
                codes::REQUIRES_UNMET,
            ]
            .map(Code::Catalogued)
            .contains(&report.code)
            {
                emit_instance_report(
                    report.clone(),
                    &chain.paths(program, chain.from),
                    diagnostics,
                );
            } else if let Some(call) = selected_call_for_connection(selecting, report) {
                self.record(program, chain, call, vec![report.clone()], diagnostics);
            } else {
                elsewhere.emit(report.clone());
            }
        }
        let from: Vec<_> = chain.from.iter().map(|root| root.at).collect();
        lifting::report_instance_checks(&elsewhere, &from, diagnostics, message, told_at);
    }

    fn record(
        &mut self,
        program: &Program,
        chain: &InstanceChain,
        call: Location,
        reports: Vec<Diagnostic>,
        diagnostics: &Diagnostics,
    ) {
        if reports.is_empty() {
            return;
        }
        // A call rejected for a `requires` makes no instance to judge
        // further (ERR-9: "Do not demand cascaded diagnostics").
        let callers: Vec<_> = chain
            .from
            .iter()
            .filter(|root| !unmet_reported(diagnostics, root.at))
            .collect();
        if callers.is_empty() {
            return;
        }
        let made = chain.made;
        let key = instance_key(program, made);
        let reports_of = self.by_instance.entry(key).or_default();
        let instance = instance_note(program, made.callee, &made.generics, &made.type_packs);
        let paths = chain.paths(program, callers);
        for report in reports {
            let mut report = report.with_note(&instance);
            if report.primary != call {
                let within = report.primary;
                report.primary = call;
                report = report.with_related(within, "here, in that call");
            }
            if let Some(index) = reports_of
                .iter()
                .copied()
                .find(|&index| self.reports[index].0 == report)
            {
                self.reports[index].1.extend_from_slice(&paths);
            } else {
                reports_of.push(self.reports.len());
                self.reports.push((report, paths.clone()));
            }
        }
    }

    fn emit(self, diagnostics: &mut Diagnostics) {
        for (report, paths) in self.reports {
            emit_instance_report(report, &paths, diagnostics);
        }
    }
}

/// An argument or setting that became a connection can point at the
/// selected call that supplies it. Other graph checks keep their own
/// destinations.
fn selected_call_for_connection(
    selecting: &[values::candidates::Selecting],
    report: &Diagnostic,
) -> Option<Location> {
    if report.code != Code::Catalogued(codes::CONNECTION_AS_CONSTANT)
        || !matches!(report.rule, Some("FN-3" | "FN-15" | "EXPR-14"))
    {
        return None;
    }
    selecting
        .iter()
        .filter(|call| contains_location(call.at, report.primary))
        .min_by_key(|call| call.at.span.end - call.at.span.start)
        .map(|call| call.name)
}

/// True where the bound on a requirement's test has been reported at a
/// span that starts where `at` does (GEN-13, ERR-9).
pub(super) fn limit_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::INSTANCE_LIMIT)
            && earlier.primary.file == at.file
            && earlier.primary.span.start == at.span.start
    })
}

/// True where a `requires.unmet` has been reported at `at` already.
pub(in crate::values) fn unmet_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::REQUIRES_UNMET)
            && earlier.primary.file == at.file
            && earlier.primary.span.start == at.span.start
    })
}

/// True where a `requires.unmet` has been reported within the call at `at`.
pub(in crate::values) fn unmet_within(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::REQUIRES_UNMET)
            && contains_location(at, earlier.primary)
    })
}

/// True where the typer rejected the call or struct application of
/// `callee` at `at`, given `generics` and `type_packs`, because its
/// `requires` does not hold (GEN-3). A rejected one makes no instance, so
/// no body is read for it: a report from that body would cascade (ERR-9).
///
/// The decision is the one the typer recorded
/// ([`Program::rejected_instances`]), made with every fact the call gave.
/// Several applications written in one annotation share one location,
/// `tuple<OnlyInt<str>, Holder<T>>`: each is told by its own callee and
/// arguments, so only the one rejected is left out.
pub(in crate::values) fn rejected_instance(
    program: &Program,
    (callee, at): ((usize, usize), Location),
    (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
    diagnostics: &Diagnostics,
) -> bool {
    if !unmet_reported(diagnostics, at) {
        return false;
    }
    let slots = requirement_slots(program, callee, generics, type_packs);
    rejections::recorded_rejection(program, (callee, at), (&slots, type_packs), None)
}

/// The types of each pack in `type_packs`, by the pack's generic
/// position: what tells two calls' packs apart for
/// [`rejected_instance`].
pub(super) fn pack_types(type_packs: &[hir::TypePackArgument]) -> Vec<(usize, Vec<Type>)> {
    type_packs
        .iter()
        .map(|pack| (pack.parameter, pack.types.clone()))
        .collect()
}

/// The output an arrowless requirement asks of a fixed-result
/// operator (GEN-8): a result no generic of the operator names,
/// whatever the call says. `first<T>(value: T) -> str` asks a `str`,
/// so an arrowless requirement of it and a call of it are one test.
pub(super) fn fixed_result(program: &Program, operator: OperatorRef) -> Option<Type> {
    let Detail::Callable(public) = program.modules[operator.module]
        .details
        .get(operator.declaration)?
    else {
        return None;
    };
    let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
    public
        .result
        .as_ref()
        .filter(|result| !mentions(result, &own))
        .cloned()
}

/// True where a `requires.cycle` has been reported at `at` already.
pub(in crate::values) fn cycle_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::REQUIRES_CYCLE)
            && earlier.primary.file == at.file
            && earlier.primary.span.start == at.span.start
    })
}

/// The rejection of a test of a requirement that comes, with a negation
/// on the way, back to a candidate whose `requires` it is already
/// testing with the same types (GEN-16, GEN-24), at the call or the
/// requirement that began the whole test, `at`; `repeat` is where the
/// requirement the test comes back to is written, where it is known. The
/// catalogue's row for `requires.cycle` is proposed.
pub(in crate::values) fn cycle(
    program: &Program,
    operator: OperatorRef,
    at: Location,
    repeat: Option<Location>,
) -> Diagnostic {
    let name = &program.modules[operator.module].declarations[operator.declaration].name;
    let report = error(
        Category::Constraint,
        codes::REQUIRES_CYCLE,
        at,
        format!(
            "a test of the requirement `{name}` comes, with a negation on the way, back to a \
             candidate whose `requires` it is already testing with the same types"
        ),
        "GEN-16",
    );
    match repeat {
        Some(site) => report.with_related(site, "the requirement the test comes back to"),
        None => report,
    }
}

/// The rejection of a test of a requirement that comes, with no
/// negation on the way, back to a candidate whose `requires` it is
/// already testing with the same types, where a requirement tested on
/// the way holds with that candidate left out and does not hold with
/// it counted (GEN-10, GEN-16, GEN-24), at the call or the requirement
/// that began the whole test, `at`; `repeat` is where the requirement
/// the test comes back to is written. The catalogue's row for
/// `requires.cycle` is proposed.
pub(in crate::values) fn cycle_flip(
    program: &Program,
    operator: OperatorRef,
    at: Location,
    repeat: Option<Location>,
    rule: &'static str,
) -> Diagnostic {
    let name = &program.modules[operator.module].declarations[operator.declaration].name;
    let report = error(
        Category::Constraint,
        codes::REQUIRES_CYCLE,
        at,
        format!(
            "a test of the requirement `{name}` comes back to a candidate whose `requires` it \
             is already testing with the same types, and a requirement tested on the way holds \
             with that candidate left out and does not hold with it counted"
        ),
        rule,
    );
    match repeat {
        Some(site) => report.with_related(site, "the requirement the test comes back to"),
        None => report,
    }
}

/// What an instance a call makes is ([`InstanceKey`]): its declaration,
/// its generic arguments, what answers its requirements, its const inputs
/// and whose test candidates it sees. A constant argument is its value
/// however it is written, so `turn<0>` and the `turn<((N + 1) % 2)>` that
/// comes back to it are one instance. It is the key the instance is made
/// by ([`Program::make_instance`]).
fn instance_key(program: &Program, made: &Made) -> InstanceKey {
    program.instance_key(
        made.callee,
        &made.generics,
        &made.answers,
        made_inputs(made),
    )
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

/// The inputs a made call gives its instance.
fn made_inputs(made: &Made) -> crate::InstanceInputs<'_> {
    crate::InstanceInputs {
        type_packs: &made.type_packs,
        constants: &made.constants.values,
        test_candidates: made.test_candidates,
        ..crate::InstanceInputs::default()
    }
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

/// The constants in `argument`, a generic argument a call in a generic
/// body gives, that the body works out from its own generic parameters,
/// declared at `declared`: `M * 2`, `-M`, `[M, 1]`, and one in a type,
/// `list<i64, M + 1>`. A parameter passed on as it is, `M`, is none.
fn computed(argument: &Argument, declared: &[Location]) -> Vec<Constant> {
    let worked = |constant: &Constant| {
        constant.value.names_one_of(declared)
            && !matches!(constant.value, ConstantValue::Parameter { .. })
    };
    match argument {
        Argument::Constant(constant) if worked(constant) => vec![constant.clone()],
        Argument::Constant(_) | Argument::NoResult => Vec::new(),
        Argument::Type(ty) => {
            // `any_part` takes a closure that cannot change what it
            // captures: the constants found are kept in a `RefCell`.
            let found = std::cell::RefCell::new(Vec::new());
            ty.any_part(&|_| false, &|constant| {
                if worked(constant) {
                    found.borrow_mut().push(constant.clone());
                }
                false
            });
            found.into_inner()
        }
    }
}

/// The rejection of `call`, a call in a generic body, where a generic
/// argument it works out from the body's parameters, with what an
/// instance gives them, `map`, has no value: its evaluation fails, or
/// this compiler does not work it out. Its primary place is the call in
/// the body; the caller puts it where the instance is made.
///
/// GEN-8: "The value a call gives a generic value parameter is a
/// compile-time constant ... Any other rejects." ERR-9: "Required constant
/// failures reject where specified": one that fails is a
/// `constant.failure`, as the same argument written in place,
/// `times<(4 * 4611686018427387904)>`, is.
pub(super) fn argument_fails(
    program: &Program,
    call: &Made,
    map: &[(Location, &Argument)],
    declared: &[Location],
    constants: &crate::constant::Constants,
) -> Option<hgl_diagnostics::Diagnostic> {
    let given = |at: Location| {
        map.iter()
            .find(|(own, _)| *own == at)
            .and_then(|(_, argument)| match argument {
                Argument::Constant(constant) => Some(constant.value.clone()),
                Argument::Type(_) | Argument::NoResult => None,
            })
    };
    let (module, declaration) = call.callee;
    let unit = program.modules.get(module)?;
    let parameters: &[GenericParameter] = match unit.details.get(declaration)? {
        Detail::Callable(signature) => &signature.generics,
        Detail::Struct(read) => &read.generics,
        _ => return None,
    };
    let callee = &unit.declarations[declaration].name;
    for (index, argument) in call.generics.iter().enumerate() {
        for constant in computed(argument, declared) {
            let known = (program, constants);
            let unvalued = crate::constant::unvalued_when_given(&constant.value, &given, known);
            let Some(unvalued) = unvalued else {
                continue;
            };
            let parameter = parameters.get(index).map_or_else(
                || "a generic parameter".to_string(),
                |generic| format!("`{}`", generic.name),
            );
            // GEN-2d, condition 7: a default the call leaves in place that
            // names an earlier parameter is no constant for the call instead.
            let taken =
                matches!(argument, Argument::Constant(_)) && call.defaulted.contains(&index);
            let (code, why) = unvalued.for_a_call();
            let code = if taken && !matches!(unvalued, crate::constant::Unvalued::Repeats(_)) {
                codes::GENERIC_ARGUMENT_CONSTANT
            } else {
                code
            };
            let what = match argument {
                Argument::Constant(_) => format!(
                    "{parameter} of `{callee}` is a generic value parameter, and what it is \
                     given, `{}`, {why}",
                    constant.text
                ),
                Argument::Type(ty) => format!(
                    "{parameter} of `{callee}` is given `{ty}`, and `{}` in it {why}",
                    constant.text
                ),
                Argument::NoResult => continue,
            };
            return Some(
                unvalued
                    .placed_in(error(Category::Type, code, call.at, what, "GEN-8"))
                    .with_related(
                        call.at,
                        format!(
                            "`{callee}` is called here, with the generic arguments this call gives \
                         the function it calls"
                        ),
                    ),
            );
        }
    }
    None
}

/// Reports each call in `from` whose instances go past what is followed
/// ([`INSTANCES`], [`ARGUMENTS`]): what is past it is not told, and is
/// not taken to hold (GEN-3). `callee` is the declaration whose instance
/// was being followed there. One already rejected for a `requires` is
/// not reported again (ERR-9: "Do not demand cascaded diagnostics").
pub(in crate::values) fn past_the_limit(
    from: &[Location],
    (module, declaration): (usize, usize),
    program: &Program,
    diagnostics: &mut Diagnostics,
) {
    let name = &program.modules[module].declarations[declaration].name;
    let arguments = if program.needs_const_inputs((module, declaration)) {
        "compile-time arguments"
    } else {
        "generic arguments"
    };
    instance_limit(
        from,
        format!(
            "the instances of `{name}` this call makes do not end within the \
             {INSTANCES} this compiler follows, with {arguments} no longer than \
             {ARGUMENTS} characters written out and types in them no deeper than \
             {NESTING}: the `requires` and the {arguments} of those past them are \
             not told"
        ),
        diagnostics,
    );
}

/// Report the GEN-13 bound on pack shapes that keep growing along one call path.
pub(in crate::values) fn past_pack_growth_limit(
    at: Location,
    (module, declaration): (usize, usize),
    program: &Program,
    growth: usize,
    diagnostics: &mut Diagnostics,
) {
    let name = &program.modules[module].declarations[declaration].name;
    instance_limit(
        &[at],
        format!(
            "the instances of `{name}` this call makes keep adding pack entries beyond the \
             {growth} increases this compiler follows"
        ),
        diagnostics,
    );
}

pub(super) fn instance_limit(from: &[Location], message: String, diagnostics: &mut Diagnostics) {
    for &at in from {
        let rejected = diagnostics.as_slice().iter().any(|earlier| {
            earlier.code == Code::Catalogued(codes::REQUIRES_UNMET)
                && earlier.primary.file == at.file
                && earlier.primary.span.start == at.span.start
        });
        // GEN-13 catalogues the code, proposed, for instances past
        // the implementation's bound.
        let report = crate::error(
            Category::Type,
            codes::INSTANCE_LIMIT,
            at,
            message.clone(),
            "GEN-13",
        );
        // GEN-13 and ERR-9: the call that makes the first of them rejects
        // once; a second walk that meets a bound there adds nothing.
        let limited = diagnostics.as_slice().iter().any(|earlier| {
            earlier.code == Code::Catalogued(codes::INSTANCE_LIMIT) && earlier.primary == at
        });
        if !rejected && !limited {
            diagnostics.emit(report);
        }
    }
}

/// The struct applications `ty`, written at `at`, makes, at any depth,
/// each that gives generic arguments.
pub(super) fn applied_in(
    program: &Program,
    ty: &Type,
    at: Location,
    test_candidates: Option<crate::TestCandidateScope>,
    made: &mut Vec<Made>,
) {
    let mut found = Vec::new();
    struct_applications(ty, &mut found);
    for (callee, generics, widths) in found {
        if applies_arguments(program, callee, &generics) {
            made.push(Made {
                rejected: false,
                callee,
                type_packs: crate::key_types::retained_packs(
                    program,
                    callee,
                    &generics,
                    widths.as_deref(),
                ),
                generics,
                defaulted: Vec::new(),
                constants: ConstArguments::default(),
                answers: Vec::new(),
                laws: Vec::new(),
                test_candidates,
                required: None,
                at,
                via: None,
            });
        }
    }
}

/// GEN-7c: the declaration identity of a directly forwarded value.
pub(super) fn forwarded_parameter(argument: &Argument) -> Option<Location> {
    match argument {
        Argument::Constant(Constant {
            value: ConstantValue::Parameter { at, .. },
            ..
        }) => Some(*at),
        _ => None,
    }
}

/// GEN-7c: a trial may use the value's own type. It proves no
/// conversions into the receiving slot (EXPR-5).
pub(super) fn plain_forwarding(
    program: &Program,
    callee: (usize, usize),
    original: &[Argument],
    value_types: &[(usize, Type)],
    own: &[Location],
) -> bool {
    let Some((parameters, _)) = required(program, callee) else {
        return false;
    };
    if value_types.is_empty() {
        return false;
    }
    let given: Vec<_> = parameters.iter().map(|p| p.at).zip(original).collect();
    parameters
        .iter()
        .zip(original)
        .enumerate()
        .all(|(slot, (parameter, argument))| {
            let Argument::Constant(constant) = argument else {
                return true;
            };
            if !constant.value.names_one_of(own) {
                return true;
            }
            let GenericKind::Value(mark) = &parameter.kind else {
                return false;
            };
            let Some((_, actual)) = value_types.iter().find(|(index, _)| *index == slot) else {
                return *mark == Type::Unknown && forwarded_parameter(argument).is_none();
            };
            // GEN-7c.2, GEN-13b: an unmarked struct slot keeps the
            // forwarded list's declared type, with no conversion.
            if *mark == Type::Unknown
                && constants::known_list(actual)
                && forwarded_parameter(argument).is_some()
                && program.modules[callee.0].declarations[callee.1].kind == DeclarationKind::Struct
            {
                return true;
            }
            plain_value_type(actual)
                && (*mark == Type::Unknown
                    || declared_value_type(program, parameter, &given).is_some_and(|expected| {
                        plain_value_type(&expected) && same_type(actual, &expected) == Some(true)
                    }))
        })
}

/// A key supplied as a value argument can constrain that argument's own trials.
pub(in crate::values) fn passes_value_on(generics: &[Argument], parameter: Location) -> bool {
    generics.iter().any(
        |arg| matches!(arg, Argument::Constant(value) if value.value.names_one_of(&[parameter])),
    )
}

/// True where a generic argument names one of `declared`, the generic
/// parameters of the declaration the call is written in.
pub(super) fn passes_on(generics: &[Argument], declared: &[Location]) -> bool {
    !declared.is_empty()
        && generics.iter().any(|argument| match argument {
            Argument::Constant(constant) => constant.value.names_one_of(declared),
            Argument::NoResult => false,
            Argument::Type(ty) => ty.any_part(
                &|part| matches!(part, Type::Parameter { at, .. } if declared.contains(at)),
                &|constant| constant.value.names_one_of(declared),
            ),
        })
}

/// True where a written argument reflects a member of a named pack
/// (GEN-17). Source requirement checking can read its stated type.
pub(super) fn reflects(generics: &[Argument], packs: &[Location]) -> bool {
    reflects_where(generics, packs, |_, _, _| true)
}

/// GEN-7c.5: a struct application can use a member guaranteed by
/// the pack's bounds, even before the pack itself is supplied.
pub(super) fn reflects_where(
    generics: &[Argument],
    packs: &[Location],
    admitted: impl Fn(Location, &Constant, bool) -> bool,
) -> bool {
    generics.iter().any(|argument| match argument {
        Argument::Constant(_) | Argument::NoResult => false,
        Argument::Type(ty) => ty.any_part(
            &|part| {
                matches!(part, Type::PackMember { pack, key, by_position, .. }
                if packs.contains(pack) && admitted(*pack, key, *by_position))
            },
            &|_| false,
        ),
    })
}

/// An inferred pack can pass on a type of the enclosing generic body too.
pub(super) fn packs_pass_on(packs: &[hir::TypePackArgument], declared: &[Location]) -> bool {
    packs
        .iter()
        .flat_map(hir::TypePackArgument::types_with_prefix)
        .any(|ty| mentions(ty, declared))
}

/// GEN-13d: a substitution past the type-size bound yields Unknown.
/// It cannot serve as a stable instance key for a growing argument.
fn substitution_exceeded(
    program: &Program,
    call: &Made,
    failures: u64,
    from: &[Location],
    diagnostics: &mut Diagnostics,
) -> bool {
    // Struct expansion has its own bounds and diagnostics for recursive
    // fields and inherited types (TYPE-4, TYPE-6). A truncated type there
    // does not establish an unbounded chain of function instances.
    if crate::declared::size_failures() != failures
        && matches!(
            &program.modules[call.callee.0].details[call.callee.1],
            Detail::Callable(_)
        )
    {
        instance_limit(
            from,
            "the generic arguments this call makes exceed the type-size bound".to_string(),
            diagnostics,
        );
        return true;
    }
    false
}

/// GEN-17b: resolve `Ps[key]` anywhere in an argument type before
/// `placed` treats a remaining reference to the caller's pack as unknown.
/// Keep ordinary substitution for types without members and failed lookups.
fn project_members(
    ty: &Type,
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Option<Type> {
    if !ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false) {
        return None;
    }
    packs.project(ty, map).ok()
}

/// GEN-1a, GEN-17b: a call or a requirement's answer can capture a
/// member of the caller's pack without forwarding that pack as a whole.
fn place_packs(
    packs: &mut [hir::TypePackArgument],
    map: &[(Location, &Argument)],
    declared: &[Location],
    enclosing: &PackTypes<'_>,
) {
    for pack in packs {
        pack.place_types(|ty| {
            enclosing.place_argument(ty, map, |ty| {
                let ty = project_members(ty, map, enclosing)
                    .unwrap_or_else(|| substitute_within(ty, map));
                placed(ty, declared)
            })
        });
        enclosing.place_forwarded(pack);
    }
}

/// An instance that a walk has followed, with the place among the walk's own
/// of the one that makes it. `None` for the root.
type Parent = (MakingCall, Option<usize>);

/// GEN-13: limit growth along one path without limiting a single pack's
/// width, independent calls, or recursion over an unchanged pack shape.
pub(in crate::values) const PACK_GROWTH: usize = 64;

/// How many entries the packs of one instance of a declaration have.
#[derive(Clone, Copy)]
pub(in crate::values) struct PackShape {
    pub(in crate::values) declaration: (usize, usize),
    pub(in crate::values) entries: usize,
}

impl PackShape {
    /// The shape of an application of a struct with `arguments`, which hold
    /// its pack's types beside one for each other parameter (GEN-10c). The
    /// packs of a function are followed apart from these.
    pub(in crate::values) fn of_struct(
        program: &Program,
        (module, declaration): (usize, usize),
        arguments: &[Argument],
    ) -> Self {
        let entries = match program.modules[module].details.get(declaration) {
            Some(Detail::Struct(read)) => (arguments.len() + 1).saturating_sub(read.generics.len()),
            _ => 0,
        };
        Self {
            declaration: (module, declaration),
            entries,
        }
    }

    /// Whether the pack has grown more than [`PACK_GROWTH`] times among the
    /// instances of its declaration in `ancestors`, nearest first (GEN-13).
    pub(in crate::values) fn exceeds_growth(self, ancestors: impl Iterator<Item = Self>) -> bool {
        if self.entries <= PACK_GROWTH {
            return false;
        }
        let mut width = self.entries;
        ancestors
            .filter(|ancestor| {
                if ancestor.declaration == self.declaration && ancestor.entries < width {
                    width = ancestor.entries;
                    true
                } else {
                    false
                }
            })
            .nth(PACK_GROWTH)
            .is_some()
    }
}

/// GEN-13: whether the walk stops at an instance of the shape `next`, whose
/// pack has grown too often along the path to it: `Grow<...Ts, i64>` in a
/// field of `Grow<...Ts>`. Each adds to the length of all after it, so the
/// walk ends long before [`INSTANCES`]. `made` is the shape of the instance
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

/// The structs with a `requires`, and those whose fields apply one at any
/// depth. `passed` has what each declaration makes with its own parameters.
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
    let mut judging: HashSet<_> = applied()
        .filter(|&callee| is_struct(callee) && required(program, callee).is_some())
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

/// GEN-10d: keep the expanded pack boundaries on a nested construction.
/// TYPE-25.8: a struct keeps only the parts of a key that its declaration uses.
fn spread_call(
    program: &Program,
    call: &Made,
    judged: bool,
    packs: (&[(Location, &Argument)], &PackTypes<'_>),
    place: impl Fn(&Argument) -> Argument,
) -> Option<(Vec<Argument>, Vec<hir::TypePackArgument>)> {
    let generics = &call.generics;
    let (is_struct, split) = match program.modules[call.callee.0].details.get(call.callee.1) {
        Some(Detail::Struct(read)) => (true, read.pack_widths(&call.type_packs)),
        _ => (false, None),
    };
    let normalize = |arguments: &mut [Argument], widths: Option<&[usize]>| {
        if is_struct {
            let (module, declaration) = call.callee;
            program.normalize_key_arguments(module, declaration, arguments, widths);
        }
    };
    if !judged && split.is_none() {
        let mut arguments: Vec<_> = generics.iter().map(place).collect();
        normalize(&mut arguments, None);
        return Some((arguments, call.type_packs.clone()));
    }
    let mut lengths = Vec::new();
    let mut arguments = spread_arguments(
        generics,
        packs,
        place,
        split.as_ref().and(Some(&mut lengths)),
    )?;
    let packs = match split {
        Some(split) => {
            let widths = split.expanded(lengths.into_iter(), &arguments);
            normalize(&mut arguments, widths.as_deref());
            crate::key_types::construction_packs(
                program,
                call.callee,
                &arguments,
                widths.as_deref(),
                true,
            )
        }
        None => {
            normalize(&mut arguments, None);
            call.type_packs.clone()
        }
    };
    Some((arguments, packs))
}

/// The `generics` that a call gives in an instance's body, each as `place`
/// puts it there. GEN-10d: a struct's hold every type of a pack that is spread
/// among them. `None` where the arguments together weigh
/// more than [`WEIGHT`], told before the rest are made: a field may spread the
/// pack many times, and each of its types may be large.
fn spread_arguments(
    generics: &[Argument],
    (map, enclosing): (&[(Location, &Argument)], &PackTypes<'_>),
    place: impl Fn(&Argument) -> Argument,
    mut lengths: Option<&mut Vec<usize>>,
) -> Option<Vec<Argument>> {
    let mut arguments = Vec::new();
    let mut total = 0usize;
    for argument in generics {
        let given: Vec<Argument> = match spread_types(argument, map, enclosing) {
            Some(types) => types.into_iter().map(Argument::Type).collect(),
            None => vec![argument.clone()],
        };
        if let Some(lengths) = &mut lengths {
            lengths.push(given.len());
        }
        for argument in &given {
            let argument = place(argument);
            total = total.saturating_add(argument_weight(&argument));
            if total > WEIGHT {
                return None;
            }
            arguments.push(argument);
        }
    }
    Some(arguments)
}

/// GEN-10d, GEN-30: the types that `argument`, one of a struct's arguments
/// in a generic body, spreads with the packs of an instance, `enclosing`, in
/// place. `None` where it spreads none that the instance settles.
fn spread_types(
    argument: &Argument,
    map: &[(Location, &Argument)],
    enclosing: &PackTypes<'_>,
) -> Option<Vec<Type>> {
    let Argument::Type(ty) = argument else {
        return None;
    };
    let list = Type::Tuple(vec![ty.clone()]);
    let mut packs = enclosing.bindings().iter();
    if !packs.any(|(at, _)| crate::declared::spreads(&list, *at)) {
        return None;
    }
    let spread = enclosing.place_argument(&list, map, |list| {
        enclosing.project(list, map).unwrap_or(Type::Unknown)
    });
    match spread {
        Type::Tuple(types) => Some(types),
        _ => None,
    }
}

/// `argument`, a generic argument a call in a generic body gives, with
/// what a call of that body gives its parameters, `map`, in place.
pub(super) fn given_in(
    program: &Program,
    argument: &Argument,
    map: &[(Location, &Argument)],
    declared: &[Location],
) -> Argument {
    match argument {
        Argument::Constant(constant) => Argument::Constant(Constant {
            text: constant.text.clone(),
            value: program.specialize_constant(&constant.value, map),
        }),
        Argument::Type(ty) => Argument::Type(placed(program.specialize_type(ty, map), declared)),
        Argument::NoResult => Argument::NoResult,
    }
}

/// The calls a body makes at any depth, with its lexical callback laws.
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
    // FN-7, GEN-13d: a let-bound anonymous function has a checked
    // body but no callee in the HIR. Follow those bodies too, including
    // nested bindings, once per initializer in this enclosing body.
    // Tests have no lexical caller, but keep initializers in their module.
    if module.direct_anonymous.is_empty() {
        crate::instance_set::walk_body_calls(body, &mut visit);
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
            } else if called_or_referenced(expression).is_some()
                || matches!(expression.kind, ExprKind::Construct { .. })
            {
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

/// True where a `switch` of the generic `body` has a label that names a
/// generic value parameter (CTRL-12), itself or in a constant
/// expression of it (GEN-8): what it comes to is only an instance's
/// (GEN-13), where two labels of one value reject (CTRL-6).
pub(crate) fn has_generic_value_label(body: &hir::Body) -> bool {
    let mut found = false;
    hir::walk_statement_nodes(&body.statements, &mut |node| {
        if found {
            return;
        }
        let hir::Node::Statement(hir::Stmt::Switch { cases, .. }) = node else {
            return;
        };
        found |= cases.iter().any(|case| {
            let mut in_label = false;
            case.label.walk(&mut |expression| {
                in_label |= matches!(expression.kind, hir::ExprKind::GenericValue { .. });
            });
            in_label
        });
    });
    found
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

/// GEN-7: a failure in a selected result's use points at its call and
/// retains the ordinary diagnostic code and the concrete instance.
pub(in crate::values) fn report_instance_result_uses(
    program: &Program,
    ((module, declaration), generics, packs): (
        (usize, usize),
        &[Argument],
        &[hir::TypePackArgument],
    ),
    result_uses: &crate::instance::ResultUseChecks,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    if result_uses.reports.is_empty() {
        return;
    }
    let unit = &program.modules[module];
    let instance = instance_note(program, (module, declaration), generics, packs);
    let calls = &result_uses.changed_results;
    for report in result_uses.reports.as_slice() {
        let mut report = report.clone().with_note(&instance);
        let changed = unit.bodies[declaration]
            .as_ref()
            .and_then(|body| changed_result_source(body, report.primary, calls));
        if let Some(changed) = changed
            && report.primary != changed
        {
            let use_at = report.primary;
            report = report.with_related(use_at, "this use checks the selected result");
            report.primary = changed;
        }
        emit_instance_report(report, paths, diagnostics);
    }
}

/// GEN-7: identify the enclosing declaration and its concrete arguments.
fn instance_note(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    packs: &[hir::TypePackArgument],
) -> String {
    format!(
        "GEN-7: in `{}`",
        instance_name(program, (module, declaration), generics, packs)
    )
}

/// How a report names an instance: its declaration's name and its
/// generic arguments, a pack's types in brackets (GEN-7).
pub(crate) fn instance_name(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    packs: &[hir::TypePackArgument],
) -> String {
    let name = &program.modules[module].declarations[declaration].name;
    let mut arguments = generics.iter().map(Argument::to_string).collect::<Vec<_>>();
    for pack in packs {
        if let Some(argument) = arguments.get_mut(pack.parameter) {
            let types = pack
                .types
                .iter()
                .enumerate()
                .map(|(index, ty)| {
                    // GEN-17, GEN-39d.2: named keys can change admission even
                    // when every entry has the same type.
                    match pack.keys.get(index) {
                        Some(hir::PackKey::Name(name)) => format!("{name}: {ty}"),
                        _ => ty.to_string(),
                    }
                })
                .collect::<Vec<_>>();
            *argument = format!("[{}]", types.join(", "));
        }
    }
    if arguments.is_empty() {
        return name.to_owned();
    }
    format!("{name}<{}>", arguments.join(", "))
}

/// Locate a changed call inside this use or through a local's initializer.
fn changed_result_source(
    body: &hir::Body,
    use_at: Location,
    calls: &[Location],
) -> Option<Location> {
    let within = |outer: Location| {
        unique_location(
            calls
                .iter()
                .copied()
                .filter(|&call| contains_location(outer, call)),
        )
    };
    if let Some(call) = within(use_at) {
        return Some(call);
    }
    let mut reads = HashMap::new();
    let mut initializers = HashMap::new();
    hir::walk_statement_nodes(&body.statements, &mut |node| match node {
        hir::Node::Expression(Expr {
            kind: ExprKind::Local(local) | ExprKind::Narrowed(local),
            at,
            ..
        }) if matches!(body.locals[*local].kind, LocalKind::Let | LocalKind::Var) => {
            reads.insert(*at, *local);
        }
        hir::Node::Statement(hir::Stmt::Declare {
            local: declared,
            value: Some(value),
        }) if matches!(body.locals[*declared].kind, LocalKind::Let | LocalKind::Var) => {
            initializers.insert(*declared, value.at);
        }
        _ => {}
    });
    let mut at = use_at;
    let mut seen = HashSet::new();
    while seen.insert(at) {
        at = *initializers.get(reads.get(&at)?)?;
        if let Some(call) = within(at) {
            return Some(call);
        }
    }
    None
}

/// Whether `inner` lies within `outer`.
pub(in crate::values) fn contains_location(outer: Location, inner: Location) -> bool {
    inner.file == outer.file
        && inner.span.start >= outer.span.start
        && inner.span.end <= outer.span.end
}

/// The only distinct source location, if the locations identify one.
fn unique_location(mut locations: impl Iterator<Item = Location>) -> Option<Location> {
    let first = locations.next()?;
    locations.all(|location| location == first).then_some(first)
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
    instance.walk_calls(&mut |expression| made_at(program, expression, &mut calls));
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

/// The calls of generic declarations `expression` makes, at any depth.
pub(super) fn made_by(program: &Program, expression: &Expr, made: &mut Vec<Made>) {
    expression.walk(&mut |expression| {
        visit_anonymous_bodies(expression, &mut |part| made_at(program, part, made));
    });
}

/// Whether an application of the struct `callee` to `arguments` makes an
/// instance to judge. GEN-10c: a struct whose only parameter is a pack that
/// admits none is applied to nothing where it is named bare, `Duo`.
fn applies_arguments(program: &Program, callee: (usize, usize), arguments: &[Argument]) -> bool {
    !arguments.is_empty()
        || matches!(
            program.modules[callee.0].details.get(callee.1),
            Some(Detail::Struct(read)) if !read.generics.is_empty()
                && read.generics.iter().all(
                    |generic| matches!(generic.kind, GenericKind::Pack { minimum: 0, .. })
                )
        )
}

/// The instance a call, function reference, or struct construction makes.
fn made_at(program: &Program, expression: &Expr, made: &mut Vec<Made>) {
    if let Some((callee, constants)) = program.made_const_inputs(expression) {
        // EXPR-5, CTRL-12: two readings of one site can supply
        // different argument types. Ask before grouping by instance.
        make_call(
            callee,
            expression.at,
            constants,
            rejected_call(program, expression),
            made,
        );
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

/// Record the instance reached by a concrete call or static reference (GEN-7).
/// A call exposed by forwarding carries the supplying call's location.
fn make_call(
    callee: &Callee,
    at: Location,
    constants: ConstArguments,
    rejected: bool,
    made: &mut Vec<Made>,
) {
    match callee {
        Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            requirements,
            ..
        }
        | Callee::Candidate {
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            requirements,
            ..
        } if !generics.is_empty()
            || !requirements.is_empty()
            || callee.test_candidates().is_some()
            || constants.limit.is_some()
            || constants.outgrown
            || !constants.values.is_empty() =>
        {
            made.push(Made {
                rejected,
                callee: (*module, *declaration),
                generics: generics.clone(),
                type_packs: type_packs.clone(),
                defaulted: defaulted.clone(),
                constants,
                answers: requirements.clone(),
                laws: Vec::new(),
                test_candidates: callee.test_candidates(),
                required: None,
                at,
                via: None,
            })
        }
        // GEN-16: an operation the enclosing declaration requires, whose
        // candidate a call of that declaration answers.
        Callee::Required { requirement, .. } => made.push(Made {
            rejected,
            callee: (usize::MAX, usize::MAX),
            generics: Vec::new(),
            type_packs: Vec::new(),
            defaulted: Vec::new(),
            constants: ConstArguments::default(),
            answers: Vec::new(),
            laws: Vec::new(),
            test_candidates: None,
            required: Some(*requirement),
            at,
            via: None,
        }),
        _ => {}
    }
}

/// A deferred call resolved by forwarding carries the path from its
/// own location to the call that supplied the pack, and the const inputs
/// it gives in the forwarding instance (FN-1, GEN-7).
pub(in crate::values) fn made_forwarded_callee(
    callee: &Callee,
    constants: ConstArguments,
    at: Location,
    via: Rc<MakingPath>,
    rejected: bool,
    made: &mut Vec<Made>,
) {
    let index = made.len();
    make_call(callee, at, constants, rejected, made);
    if let Some(call) = made.get_mut(index) {
        call.via = Some(via);
    }
}

/// `answer`, recorded at a call in a generic body, for an instance of
/// that body: the body's generic arguments, `map`, in place, and what
/// the instance's caller answers the body's own requirements with,
/// `answers`, in place of each it states (`Answer::Stated`).
fn answered_in(
    program: &Program,
    answer: &hir::Answer,
    map: &[(Location, &Argument)],
    declared: &[Location],
    enclosing_packs: &PackTypes<'_>,
    answers: &[hir::Answer],
) -> hir::Answer {
    match answer {
        hir::Answer::Candidate {
            operator,
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            operator_defaulted,
            requirements,
        } => {
            let mut type_packs = type_packs.clone();
            place_packs(&mut type_packs, map, declared, enclosing_packs);
            hir::Answer::Candidate {
                operator: *operator,
                defaulted: defaulted.clone(),
                operator_defaulted: operator_defaulted.clone(),
                module: *module,
                declaration: *declaration,
                generics: generics
                    .iter()
                    .map(|argument| match argument {
                        Argument::Type(ty) => {
                            Argument::Type(enclosing_packs.place_argument(ty, map, |ty| {
                                placed(program.specialize_type(ty, map), declared)
                            }))
                        }
                        _ => given_in(program, argument, map, declared),
                    })
                    .collect(),
                type_packs,
                requirements: requirements
                    .iter()
                    .map(|answer| {
                        answered_in(program, answer, map, declared, enclosing_packs, answers)
                    })
                    .collect(),
            }
        }
        hir::Answer::Stated(position) => answers
            .get(*position)
            .cloned()
            .unwrap_or(hir::Answer::Unread),
        hir::Answer::Unread => hir::Answer::Unread,
    }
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

#[cfg(test)]
mod tests {
    use super::spread_arguments;
    use crate::hir::TypePackArgument;
    use crate::types::{Argument, GenericKind, GenericParameter, Scalar, Type};
    use crate::values::dependent_packs::PackTypes;
    use hgl_diagnostics::Location;
    use hgl_source::{SourceMap, Span};
    use std::cell::Cell;

    /// GEN-13: a spread stops by what its types weigh, and before the rest of
    /// them are made. A tuple of 200 types weighs 201, so the bound of 10,000
    /// takes 49 of them.
    #[test]
    fn a_spread_of_large_types_stops_at_the_bound() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "Ts").unwrap();
        let at = Location::new(file, Span::new(0, 2));
        let generics = [GenericParameter {
            name: "Ts".to_string(),
            at,
            kind: GenericKind::Pack {
                minimum: 0,
                maximum: None,
            },
            inferred_list_size: false,
            stated_types: None,
            result_only: false,
            keyed_by_name: false,
        }];
        let large = Type::Tuple(vec![Type::Scalar(Scalar::I64); 200]);
        let packs = [TypePackArgument::positional(0, vec![large])];
        let enclosing = PackTypes::new(&generics, &packs);
        let spread = Argument::Type(Type::Parameter {
            name: "Ts".to_string(),
            at,
        });
        let made = Cell::new(0);
        let spread_times = |times: usize| {
            made.set(0);
            let given = vec![spread.clone(); times];
            spread_arguments(
                &given,
                (&[], &enclosing),
                |argument| {
                    made.set(made.get() + 1);
                    argument.clone()
                },
                None,
            )
        };
        assert_eq!(spread_times(49).map(|given| given.len()), Some(49));
        assert_eq!(spread_times(300), None);
        assert_eq!(made.get(), 50);
    }
}
