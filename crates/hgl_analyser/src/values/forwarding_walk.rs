//! Walks concrete instances reached by calls that forward packs (FN-19).
//! Runs after body typing, in layer 14.

use super::forwarded_packs::CallPackInputs;
use super::instance_requests::InstanceRequests;
use super::instance_walk::IndependentSourceBodies;
use super::requirements::{PACK_GROWTH, PackShape, unmet_reported};
use crate::codes;
use crate::const_inputs::ConstInputReads;
use crate::declared::names_parameter;
use crate::hir::{Callee, Expr, ExprKind, PackKey, ValueCategory, needs_pack_inputs};
use crate::instance::InstanceReads;
use crate::instance_set::{called_or_referenced, visit_anonymous_bodies, walk_nested_calls};
use crate::program::{Home, Typed};
use crate::types::Type;
use hgl_diagnostics::{Code, Diagnostics, Location};
use std::collections::{HashMap, HashSet};

/// Bound the number of full cache-key comparisons per forwarding root.
const COMPLETED_WALKS_PER_DECLARATION: usize = 16;

/// One concrete specialization reached by a call with a forwarding path.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ForwardingInstance {
    pub(super) declaration: (usize, usize),
    pub(super) generics: Vec<crate::Argument>,
    pub(super) requirements: Vec<crate::hir::Answer>,
    pub(super) functions: Vec<(usize, Callee)>,
    pub(super) type_packs: Vec<crate::hir::TypePackArgument>,
    pub(super) pack_inputs: Vec<crate::hir::PackInput>,
    /// The ordinary const inputs a check in the body reads (FN-1, FMT-3),
    /// carried with the entries so the instance is read with both.
    pub(super) constants: crate::program_tables::ReadInputs,
    /// The module's test candidates remain visible through a pack call (TST-1).
    pub(super) test_candidates: Option<crate::TestCandidateScope>,
}

/// GEN-7, FN-17/19: inputs that can change a forwarding body's checks.
/// Runtime copies of an already checked anonymous source are not new
/// generic arguments. Keep their typed source graph instead of their
/// recursively substituted bodies. The complete HIR remains in the instance.
#[derive(PartialEq)]
struct ForwardingCheck {
    declaration: (usize, usize),
    generics: Vec<crate::Argument>,
    requirements: Vec<crate::hir::Answer>,
    /// By slot, and in a pack by the entry's key.
    functions: Vec<(usize, Option<PackKey>, CallableCheck)>,
    type_packs: Vec<crate::hir::TypePackArgument>,
    /// The entries, whose functions are in `functions`.
    pack_inputs: Vec<crate::hir::PackInput>,
    constants: crate::program_tables::ReadInputs,
    test_candidates: Option<crate::TestCandidateScope>,
    body_calls: Option<Vec<CheckedCall>>,
    body_reports: Vec<hgl_diagnostics::Diagnostic>,
}

impl ForwardingCheck {
    fn of(program: &crate::Program, instance: &ForwardingInstance) -> Self {
        Self {
            declaration: instance.declaration,
            generics: instance.generics.clone(),
            requirements: instance.requirements.clone(),
            functions: instance
                .callables()
                .map(|(slot, key, callee)| (slot, key.cloned(), CallableCheck::of(program, callee)))
                .collect(),
            type_packs: instance.type_packs.clone(),
            pack_inputs: instance
                .pack_inputs
                .iter()
                .map(|entry| crate::hir::PackInput {
                    parameter: entry.parameter,
                    key: entry.key.clone(),
                    ty: entry.ty.clone(),
                    ordinary: entry.ordinary,
                    constant: entry.constant.clone(),
                    function: None,
                })
                .collect(),
            constants: instance.constants.clone(),
            test_candidates: instance.test_candidates,
            body_calls: None,
            body_reports: Vec::new(),
        }
    }
}

/// One callable's validation graph. Edges retain selected identities and
/// demanded constants; anonymous vertices retain their complete type context.
struct CallableCheck {
    root: CallableSource,
    bodies: Vec<AnonymousCheck>,
}

impl PartialEq for CallableCheck {
    fn eq(&self, other: &Self) -> bool {
        self.root == other.root
            && self.bodies.len() == other.bodies.len()
            && self.bodies.iter().all(|body| other.bodies.contains(body))
    }
}

#[derive(PartialEq)]
enum CallableSource {
    Selected(Callee),
    Anonymous {
        at: Location,
        // Boxing the template keeps every call/source key compact.
        template: Box<crate::types::FunctionType>,
        specialization: crate::hir::AnonymousSpecialization,
        captures: Vec<(Location, Type, ValueCategory, Option<PackKey>)>,
    },
}

impl CallableSource {
    fn of(callee: &Callee) -> Self {
        let Callee::Anonymous(function) = callee else {
            return Self::Selected(callee.clone());
        };
        Self::Anonymous {
            at: function.at,
            template: Box::new(function.template.clone()),
            specialization: function.specialization.clone(),
            captures: (0..function.captures.len())
                .map(|index| {
                    let local = &function.body.locals[function.template.parameters.len() + index];
                    (
                        local.at,
                        local.ty.clone(),
                        local.category,
                        function.capture_pack_key(index).cloned(),
                    )
                })
                .collect(),
        }
    }
}

#[derive(PartialEq)]
struct AnonymousCheck {
    source: CallableSource,
    calls: Vec<CheckedCall>,
}

/// A selected call and the ordinary values its compile-time checks read.
type CheckedCall = (Location, CallableSource, crate::program_tables::ReadInputs);

fn checked_calls(program: &crate::Program, body: &crate::hir::Body) -> Vec<CheckedCall> {
    let mut calls = Vec::new();
    crate::hir::walk_statements(&body.statements, &mut |value| {
        // MAP-2: two readings can differ only in what a `map` hands on.
        for (at, callee, constants) in program.all_made_const_inputs(value) {
            calls.push((at, CallableSource::of(callee), constants));
        }
    });
    calls
}

impl CallableCheck {
    fn of(program: &crate::Program, callee: &Callee) -> Self {
        let mut bodies = Vec::new();
        let mut waiting = vec![callee];
        while let Some(callee) = waiting.pop() {
            let Callee::Anonymous(function) = callee else {
                continue;
            };
            let mut calls = Vec::new();
            // Use the explicit-lifetime node walker so pending callees borrow
            // their HIR. Following anonymous bodies needs no recursive clone.
            crate::hir::walk_statement_nodes(&function.body.statements, &mut |node| {
                let crate::hir::Node::Expression(value) = node else {
                    return;
                };
                for (at, target, constants) in program.all_made_const_inputs(value) {
                    calls.push((at, CallableSource::of(target), constants));
                    waiting.push(target);
                }
            });
            let body = AnonymousCheck {
                source: CallableSource::of(callee),
                calls,
            };
            if !bodies.contains(&body) {
                bodies.push(body);
            }
        }
        Self {
            root: CallableSource::of(callee),
            bodies,
        }
    }
}

impl ForwardingInstance {
    /// The declaration and fully known argument shape supplied by a call.
    /// Its const inputs are left out: what the body reads of its constants
    /// is told of the instances [`check_instances`] follows.
    pub(crate) fn of(program: &crate::Program, expression: &Expr) -> Option<Self> {
        let ExprKind::Call {
            callee, arguments, ..
        } = &expression.kind
        else {
            return None;
        };
        Self::from_callee(program, callee, arguments)
    }

    /// A static reference can reach a forwarding body even without its own
    /// pack arguments, through the ordinary calls the referenced body makes.
    /// Each gives the instance its const inputs too (FN-1, GEN-7): a call its
    /// arguments, and a reference its configuration's defaults (FN-18).
    pub(super) fn resolved(program: &crate::Program, expression: &Expr) -> Option<Self> {
        let mut instance = match &expression.kind {
            ExprKind::StaticCallable(callee) => Self::from_callee(program, callee, &[]),
            ExprKind::Call {
                callee, arguments, ..
            } => Self::from_callee(program, callee, arguments),
            _ => None,
        }?;
        (_, instance.constants) = program.made_const_inputs(expression)?;
        Some(instance)
    }

    fn for_check(program: &crate::Program, expression: &Expr) -> Option<Self> {
        let instance = Self::resolved(program, expression)?;
        let (module, declaration) = instance.declaration;
        // FN-19 needs the call's entries. GEN-39d also follows the
        // reference itself, before a callback has received its inputs.
        if matches!(&expression.kind, ExprKind::StaticCallable(_))
            && let crate::Detail::Callable(signature) =
                &program.modules[module].details[declaration]
            && signature.parameters.iter().any(|p| p.pack.is_some())
        {
            return None;
        }
        if let crate::Detail::Callable(signature) = &program.modules[module].details[declaration]
            && signature.generics.is_empty()
            && signature
                .parameters
                .iter()
                .all(|parameter| parameter.pack.is_none())
            && instance.constants.values.is_empty()
            && instance.functions.is_empty()
            && instance.test_candidates.is_none()
        {
            // Concrete bodies supply their own forwarding roots. A call
            // of one does not make those same instances a second time,
            // unless it binds a callback, const inputs or a test candidate scope.
            return None;
        }
        Some(instance)
    }

    /// Each instance `expression` makes that a check follows, with its place:
    /// its own, then the one a `map` hands constants on to (MAP-2).
    fn all_for_check<'e>(
        program: &crate::Program,
        expression: &'e Expr,
    ) -> Vec<(Location, &'e Callee, Self)> {
        let own = Self::for_check(program, expression)
            .zip(called_or_referenced(expression))
            .map(|(instance, callee)| (expression.at, callee, instance));
        let mapped = program.mapped_const_inputs(expression).and_then(|made| {
            let mut instance = Self::from_callee(program, made.callee, &made.arguments)?;
            instance.constants = made.constants;
            Some((made.at, made.callee, instance))
        });
        own.into_iter().chain(mapped).collect()
    }

    /// GEN-7, FN-19: this walk includes concrete pack entries in
    /// the key even where the requirements walk needs none.
    fn record_fit(&self, program: &crate::Program, rejected: bool) {
        let key = program.instance_key(
            self.declaration,
            &self.generics,
            &self.requirements,
            self.inputs(),
        );
        program.record_call_fit(key, rejected);
    }

    fn from_callee(
        program: &crate::Program,
        callee: &Callee,
        arguments: &[crate::hir::Argument],
    ) -> Option<Self> {
        use crate::types::Argument;
        let declaration = callee.declaration()?;
        let crate::Detail::Callable(signature) =
            &program.modules[declaration.0].details[declaration.1]
        else {
            return None;
        };
        let type_packs = callee.type_packs();
        let known = |ty: &Type| super::fit::whole(ty) && !names_parameter(ty);
        if !callee
            .generics()
            .iter()
            .enumerate()
            .all(|(index, given)| match given {
                Argument::Type(ty) => {
                    known(ty) || type_packs.iter().any(|pack| pack.parameter == index)
                }
                Argument::NoResult => true,
                Argument::Constant(constant) => !matches!(
                    constant.value,
                    crate::ConstantValue::Unknown
                        | crate::ConstantValue::Unevaluated
                        | crate::ConstantValue::Parameter { .. }
                        | crate::ConstantValue::Field(..)
                        | crate::ConstantValue::Entry(..)
                        | crate::ConstantValue::Unary(..)
                        | crate::ConstantValue::Binary(..)
                        | crate::ConstantValue::Choice(..)
                ),
            })
        {
            return None;
        }
        let pack_inputs = program.call_pack_inputs(callee, callee.generics(), signature, arguments);
        if pack_inputs.iter().any(|entry| !known(&entry.ty)) {
            return None;
        }
        // One given as an entry of a pack is that entry's.
        let functions = arguments
            .iter()
            .filter(|argument| argument.pack.is_none())
            .filter_map(|argument| match &argument.value.kind {
                ExprKind::StaticCallable(callee) => Some((argument.parameter?, (**callee).clone())),
                _ => None,
            })
            .collect();
        let requirements = match callee {
            Callee::Function { requirements, .. } | Callee::Candidate { requirements, .. } => {
                requirements.clone()
            }
            _ => return None,
        };
        Some(Self {
            declaration,
            generics: callee.generics().to_vec(),
            requirements,
            functions,
            type_packs: type_packs.to_vec(),
            pack_inputs,
            constants: crate::program_tables::ReadInputs::default(),
            test_candidates: callee.test_candidates(),
        })
    }

    /// The checked body with this caller's pack keys bound to arguments.
    pub(crate) fn body(
        &self,
        program: &crate::Program,
    ) -> Option<crate::instance::CheckedInstance> {
        program.checked_instance(
            self.declaration,
            &self.generics,
            &self.requirements,
            self.inputs(),
            &std::cell::RefCell::new(Diagnostics::new()),
            &mut Diagnostics::new(),
        )
    }

    /// Each function given: its parameter's slot, its key where it is an
    /// entry of a pack, and what it is (FN-17, FN-8).
    fn callables(&self) -> impl Iterator<Item = (usize, Option<&PackKey>, &Callee)> {
        let fixed = self.functions.iter().map(|(slot, of)| (*slot, None, of));
        let packed = self.pack_inputs.iter().filter_map(|entry| {
            let of = entry.function.as_deref()?;
            Some((entry.parameter, Some(&entry.key), of))
        });
        fixed.chain(packed)
    }

    fn takes_anonymous(&self) -> bool {
        self.callables()
            .any(|(_, _, callee)| matches!(callee, Callee::Anonymous(_)))
    }

    pub(super) fn inputs(&self) -> crate::InstanceInputs<'_> {
        crate::InstanceInputs {
            functions: &self.functions,
            type_packs: &self.type_packs,
            pack_inputs: Some(&self.pack_inputs),
            constants: &self.constants.values,
            test_candidates: self.test_candidates,
        }
    }

    /// GEN-13: a const input that outgrew its text budget makes no instance.
    fn outgrew_its_inputs(&self) -> bool {
        self.constants.outgrown
    }
}

impl PackShape {
    fn of(instance: &ForwardingInstance) -> Self {
        let typed_entries = instance
            .type_packs
            .iter()
            .map(|pack| pack.types_with_prefix().count())
            .sum::<usize>();
        Self {
            declaration: instance.declaration,
            entries: instance.pack_inputs.len() + typed_entries,
        }
    }
}

struct ForwardingParent {
    /// The calls from this instance out to the root, which the calls it
    /// makes share: a path grows by one call at each instance (GEN-7).
    path: std::rc::Rc<super::requirements::MakingPath>,
    parent: Option<usize>,
    shape: PackShape,
}

/// The `expect` lines of `declaration` as one body, where it writes some
/// (FN-20).
fn line_body(unit: &crate::program::Module, declaration: usize) -> Option<crate::hir::Body> {
    unit.expectations
        .get(declaration)
        .filter(|lines| !lines.lines.is_empty())
        .map(crate::hir::Expectations::as_body)
}

/// Find declarations that can reach pack or capture checks (FN-19, ERR-7).
fn forwarding_sites(program: &crate::Program) -> HashSet<(usize, usize)> {
    use std::collections::VecDeque;

    let mut forwarding = program.callback_phase_bodies.clone();
    forwarding.extend(&program.deferred_list_sizes);
    let mut callers = HashMap::<_, Vec<_>>::new();
    // GEN-5 and GEN-7: a call whose candidate each instance selects may
    // select one that forwards; keep its operator's candidates and their roles.
    let mut candidates = HashMap::<_, Vec<_>>::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            if let Some((role, Some(operator))) = declared.kind.candidate() {
                candidates
                    .entry((operator.module, operator.declaration))
                    .or_default()
                    .push((role, (module, declaration)));
            }
        }
    }
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, body) in unit.bodies.iter().enumerate() {
            let Some(body) = body else { continue };
            let owner = (module, declaration);
            // ERR-7: the function each instance is given decides whether
            // the captured call is temporal (FN-6).
            if crate::instance_set::captures_function_parameter(body) {
                forwarding.insert(owner);
            }
            let mut read = |value: &Expr| {
                if needs_pack_inputs(value) {
                    forwarding.insert(owner);
                }
                if let Some(called) = called_or_referenced(value).and_then(Callee::declaration) {
                    callers.entry(called).or_default().push(owner);
                }
            };
            walk_nested_calls(&body.statements, &mut read);
            // FN-20, FN-19: an `expect` line reads and forwards entries too.
            if let Some(lines) = line_body(unit, declaration) {
                walk_nested_calls(&lines.statements, &mut read);
            }
            let selecting = [&unit.selecting, &unit.expect_selecting];
            for selected in selecting
                .into_iter()
                .filter_map(|sites| sites.get(declaration))
                .flatten()
            {
                let operator = (selected.operator.module, selected.operator.declaration);
                for &(role, candidate) in candidates.get(&operator).into_iter().flatten() {
                    // GEN-5: a call outside graph composition can only run a
                    // value candidate. An unrelated temporal pack body cannot
                    // make this declaration a forwarding body.
                    if selected.graph || role == crate::Role::Value {
                        callers.entry(candidate).or_default().push(owner);
                    }
                }
            }
        }
    }
    let mut waiting: VecDeque<_> = forwarding.iter().copied().collect();
    while let Some(called) = waiting.pop_front() {
        for &owner in callers.get(&called).into_iter().flatten() {
            if forwarding.insert(owner) {
                waiting.push_back(owner);
            }
        }
    }
    forwarding
}

/// Check pack spreads and reads under the concrete shapes that reach them
/// (FN-19). A pack error belongs to the call that supplies its shape.
/// Record the concrete calls it reaches for the ordinary GEN-7 checks.
pub(super) fn check_instances(
    program: &crate::Program,
    discovered: &mut Vec<super::requirements::Made>,
    source: &IndependentSourceBodies,
    store_keys: &mut crate::store_keys::KeyUses,
    diagnostics: &mut hgl_diagnostics::Diagnostics,
) {
    use super::requirements::{
        MakingCall, MakingPath, bounded_instance_key, emit_instance_report, past_pack_growth_limit,
        past_the_limit, rejected_instance,
    };
    use std::collections::VecDeque;

    let forwarding = forwarding_sites(program);
    if forwarding.is_empty() {
        return;
    }
    let mut roots = Vec::new();
    let mut independent = HashMap::<Location, Vec<ForwardingInstance>>::new();
    for (module, unit) in program.modules.iter().enumerate() {
        let mut record = |value: &Expr, in_forwarding_body: bool| {
            for (at, _, instance) in ForwardingInstance::all_for_check(program, value) {
                if in_forwarding_body {
                    independent.entry(at).or_default().push(instance.clone());
                }
                if forwarding.contains(&instance.declaration) {
                    instance
                        .record_fit(program, super::requirements::rejected_call(program, value));
                    roots.push((instance, at));
                }
            }
        };
        for (declaration, body) in unit.bodies.iter().enumerate() {
            let owner = (module, declaration);
            if let Some(body) = source.body(owner).or(body.as_ref()) {
                let in_forwarding_body = forwarding.contains(&owner);
                crate::instance_set::walk_body_calls(body, &mut |value| {
                    record(value, in_forwarding_body)
                });
            }
            let lines = source.lines(owner).cloned();
            if let Some(lines) = lines.or_else(|| line_body(unit, declaration)) {
                let in_forwarding_body = forwarding.contains(&owner);
                crate::instance_set::walk_body_calls(&lines, &mut |value| {
                    record(value, in_forwarding_body)
                });
            }
        }
        for (home, typed) in unit.typed() {
            // A run, a constant or a default is one expression.
            let value = match typed {
                // Read above, with the declaration.
                Typed::Body(_) if matches!(home, Home::Declaration(_)) => continue,
                Typed::Expectations(_) => continue,
                Typed::Body(body) => {
                    crate::instance_set::walk_body_calls(body, &mut |value| record(value, false));
                    continue;
                }
                Typed::Value(written) => &written.value,
                Typed::Run(run) => &run.call,
            };
            value.walk(&mut |value| visit_anonymous_bodies(value, &mut |part| record(part, false)));
        }
    }
    let rejected_pack_calls: HashSet<_> = diagnostics
        .as_slice()
        .iter()
        .filter(|report| report.code == Code::Catalogued(codes::PACK_NAME))
        .map(|report| report.primary)
        .collect();
    // GEN-7: keep completed walks that only discovered ordinary instance
    // roots. Another caller reuses their order and supplies its own path.
    let mut completed = HashMap::<_, VecDeque<(ForwardingCheck, std::ops::Range<usize>)>>::new();
    let mut rejections = program.rejected_instances.borrow().len();
    'roots: for (initial, at) in roots {
        let known_rejections = program.rejected_instances.borrow().len();
        if rejections != known_rejections {
            completed.clear();
            rejections = known_rejections;
        }
        // GEN-3, ERR-9: a call rejected by its own `requires` makes no
        // forwarding instance, and its body is not read for it.
        if rejected_instance(
            program,
            (initial.declaration, at),
            (&initial.generics, &initial.type_packs),
            diagnostics,
        ) {
            continue;
        }
        let root_key = (diagnostics.is_empty() && !initial.takes_anonymous())
            .then(|| ForwardingCheck::of(program, &initial));
        if let Some(key) = &root_key
            && let Some((_, range)) = completed.get(&key.declaration).and_then(|walks| {
                walks.iter().rev().find(|(checked, _)| {
                    #[cfg(test)]
                    tests::COMPLETED_WALK_COMPARISONS
                        .set(tests::COMPLETED_WALK_COMPARISONS.get() + 1);
                    checked == key
                })
            })
        {
            let mut paths = HashMap::new();
            for index in range.clone() {
                discovered.push(discovered[index].at_forwarding_root(at, &mut paths));
            }
            continue;
        }
        let first_discovery = discovered.len();
        let mut reusable = root_key.is_some();
        let mut waiting = VecDeque::from([(initial, at, None::<usize>)]);
        let mut parents = Vec::<ForwardingParent>::new();
        let mut seen = Vec::new();
        let mut counts = HashMap::new();
        while let Some((instance, written, parent)) = waiting.pop_front() {
            let mut checking = ForwardingCheck::of(program, &instance);
            let anonymous = instance.takes_anonymous();
            if !anonymous && seen.contains(&checking) {
                continue;
            }
            let shape = PackShape::of(&instance);
            let ancestors = std::iter::successors(parent, |&index| parents[index].parent)
                .map(|index| parents[index].shape);
            if shape.exceeds_growth(ancestors) {
                past_pack_growth_limit(at, instance.declaration, program, PACK_GROWTH, diagnostics);
                continue 'roots;
            }
            if bounded_instance_key(
                &program.limits,
                instance.declaration,
                &instance.generics,
                &instance.type_packs,
                &instance.requirements,
            )
            .is_none()
            {
                past_the_limit(&[at], instance.declaration, program, diagnostics);
                continue 'roots;
            }
            // GEN-2: the instance is made once, with what reading it
            // reported; this walk reads the table's entry.
            let made = program
                .make_instance(
                    instance.declaration,
                    &instance.generics,
                    &instance.requirements,
                    instance.inputs(),
                )
                .map(|id| program.instance(id));
            let checked = made.as_deref().map(|made| &made.checked);
            let (reports, graph_reports) = made.as_deref().map_or_else(Default::default, |made| {
                (made.faults().placing.clone(), made.faults().body.clone())
            });
            if anonymous {
                // A callback's computed value can feed a compile-time check
                // in this body. Recheck it before reusing the source graph,
                // and retain those selected calls, values and diagnostics.
                checking.body_calls = checked.as_ref().map(|checked| {
                    let mut calls = checked_calls(program, &checked.body);
                    if let Some(lines) = &checked.expectations {
                        calls.extend(checked_calls(program, &lines.as_body()));
                    }
                    calls
                });
                checking.body_reports = graph_reports.as_slice().to_vec();
                checking.body_reports.extend_from_slice(reports.as_slice());
                if let Some(uses) = checked
                    .as_ref()
                    .and_then(|checked| checked.result_uses.as_ref())
                {
                    checking
                        .body_reports
                        .extend_from_slice(uses.reports.as_slice());
                }
                if seen.contains(&checking) {
                    continue;
                }
            }
            #[cfg(test)]
            tests::FORWARDING_VISITS.set(tests::FORWARDING_VISITS.get() + 1);
            let count = counts.entry(instance.declaration).or_insert(0);
            *count += 1;
            if *count > program.most_instances() {
                past_the_limit(&[at], instance.declaration, program, diagnostics);
                continue 'roots;
            }
            let here = MakingPath::new(
                MakingCall::new(
                    program,
                    instance.declaration,
                    &instance.generics,
                    &instance.type_packs,
                    written,
                ),
                parent.map(|index| parents[index].path.clone()),
            );
            let path = || here.calls().cloned().collect::<Vec<_>>();
            // Reports can be suppressed at one root and emitted at another.
            reusable &= graph_reports.is_empty();
            for report in graph_reports.as_slice() {
                // A missing member in the written signature rejects the
                // making call already. Its body supplies no second pack
                // diagnostic at the same call (ERR-9). Nor does a call that
                // the declaration rejects for what the body states (GEN-7c).
                if diagnostics.as_slice().contains(report)
                    || (report.code == Code::Catalogued(codes::REQUIRES_UNMET)
                        && unmet_reported(diagnostics, report.primary))
                    || (report.code == Code::Catalogued(codes::PACK_NAME)
                        && rejected_pack_calls.contains(&at))
                {
                    continue;
                }
                emit_instance_report(report.clone(), &[path()], diagnostics);
            }
            if let Some(checked) = checked {
                if let Some(result_uses) = &checked.result_uses
                    && !result_uses.reports.is_empty()
                {
                    reusable = false;
                    super::requirements::report_instance_result_uses(
                        program,
                        (
                            instance.declaration,
                            &instance.generics,
                            &instance.type_packs,
                        ),
                        result_uses,
                        &[path()],
                        diagnostics,
                    );
                    if result_uses.reports.has_errors() {
                        seen.push(checking);
                        continue;
                    }
                }
                if !graph_reports.has_errors() {
                    let paths = || vec![path()];
                    reusable &= !store_keys.in_instance(
                        program,
                        instance.declaration,
                        (Some(checked), false),
                        &[],
                        &paths,
                    );
                    super::requirements::made_in_branches(
                        program,
                        (instance.declaration, instance.test_candidates),
                        (&instance.generics, &instance.type_packs),
                        &checked.branch_types,
                        (at, &here),
                        discovered,
                    );
                }
                let mut link = None;
                let mut outgrown = false;
                checked.walk_calls_with_lines(&mut |value| {
                    // ERR-9: one rejection of a law, where the function was
                    // given or here, is enough of a report of one call.
                    if let Some(report) = super::requirements::given_law_unmet(
                        program,
                        value,
                        instance.callables().map(|(_, _, function)| function),
                        instance.test_candidates,
                    ) {
                        reusable = false;
                        if !super::requirements::unmet_within(diagnostics, at) {
                            emit_instance_report(report, &[path()], diagnostics);
                        }
                        return;
                    }
                    for (place, callee, child) in ForwardingInstance::all_for_check(program, value)
                    {
                        // GEN-3, ERR-9: match the rejection at the written call
                        // before forwarding the child under the outer caller's
                        // location, where the two can no longer be matched.
                        // A body reused without rereading has its rejection
                        // in the declaration's diagnostics instead.
                        let rejected_here = |reports: &Diagnostics| {
                            rejected_instance(
                                program,
                                (child.declaration, place),
                                (&child.generics, &child.type_packs),
                                reports,
                            )
                        };
                        if rejected_here(&graph_reports) || rejected_here(diagnostics) {
                            continue;
                        }
                        // GEN-13: a const input that grows past its budget
                        // ends the walk, as one past the instance bound does.
                        if child.outgrew_its_inputs() {
                            outgrown = true;
                            return;
                        }
                        let rejected = super::requirements::rejected_call(program, value);
                        // The final body can make new calls wherever the
                        // entries affect a type, including in a callback.
                        if !independent
                            .get(&place)
                            .is_some_and(|calls| calls.contains(&child))
                        {
                            let via = MakingPath::new(
                                MakingCall::new(
                                    program,
                                    child.declaration,
                                    &child.generics,
                                    &child.type_packs,
                                    place,
                                ),
                                Some(here.clone()),
                            );
                            let mut default_reports = hgl_diagnostics::Diagnostics::new();
                            let before_defaults = discovered.len();
                            // A mapped callback's own call is not written here.
                            if place == value.at {
                                super::omitted_defaults::check_forwarded_default(
                                    program,
                                    value,
                                    (at, &here),
                                    discovered,
                                    &mut default_reports,
                                );
                            }
                            // Default discoveries can have paths of their own.
                            reusable &=
                                before_defaults == discovered.len() && default_reports.is_empty();
                            if !default_reports.is_empty() {
                                let path: Vec<_> = via.calls().cloned().collect();
                                for report in default_reports.as_slice() {
                                    emit_instance_report(
                                        report.clone(),
                                        std::slice::from_ref(&path),
                                        diagnostics,
                                    );
                                }
                            }
                            super::requirements::made_forwarded_callee(
                                callee,
                                child.constants.clone(),
                                at,
                                via,
                                rejected,
                                discovered,
                            );
                        }
                        if forwarding.contains(&child.declaration) {
                            child.record_fit(program, rejected);
                            let caller = *link.get_or_insert_with(|| {
                                let index = parents.len();
                                parents.push(ForwardingParent {
                                    path: here.clone(),
                                    parent,
                                    shape,
                                });
                                index
                            });
                            waiting.push_back((child, place, Some(caller)));
                        }
                    }
                });
                if outgrown {
                    past_the_limit(&[at], instance.declaration, program, diagnostics);
                    continue 'roots;
                }
            }
            seen.push(checking);
        }
        if reusable
            && diagnostics.is_empty()
            && program.rejected_instances.borrow().len() == known_rejections
            && let Some(key) = root_key
        {
            let walks = completed.entry(key.declaration).or_default();
            if walks.len() == COMPLETED_WALKS_PER_DECLARATION {
                walks.pop_front();
            }
            walks.push_back((key, first_discovery..discovered.len()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{ForwardingInstance, PACK_GROWTH, PackKey, PackShape, Type};
    use crate::hir::{PackInput, ReflectedInputs, TypePackArgument};
    use crate::types::Scalar;
    use crate::{Argument, Constant, ConstantValue};
    use std::cell::Cell;

    thread_local! {
        /// Concrete instances visited by the forwarding walk during analysis.
        pub(super) static FORWARDING_VISITS: Cell<usize> = const { Cell::new(0) };
        /// Full equality checks made while looking for completed walks.
        pub(super) static COMPLETED_WALK_COMPARISONS: Cell<usize> = const { Cell::new(0) };
    }

    /// FN-19, GEN-7: distinct inputs to one declaration have bounded lookup work.
    #[test]
    fn distinct_pack_roots_have_bounded_lookup_work() {
        use super::COMPLETED_WALKS_PER_DECLARATION;
        use std::fmt::Write;

        let mut body = String::from(concat!(
            "const fn sink<...Ts>(xs: ...Ts) -> i64 => 1\n",
            "const fn top<const N: i64, ...Ts>(xs: ...Ts) -> i64 => N + sink(...xs)\n",
        ));
        let roots = 3 * COMPLETED_WALKS_PER_DECLARATION;
        for index in 0..roots {
            writeln!(
                body,
                "const fn call{index}(a: i64) -> i64 => top<{index}>(a)"
            )
            .unwrap();
        }
        let (diagnostics, comparisons) = crate::tests::analyse_with_core(
            &body,
            || COMPLETED_WALK_COMPARISONS.set(0),
            || COMPLETED_WALK_COMPARISONS.get(),
        );
        assert!(diagnostics.is_empty(), "{diagnostics:?}");
        let limit = roots * COMPLETED_WALKS_PER_DECLARATION;
        assert!(
            (roots..=limit).contains(&comparisons),
            "{comparisons} comparisons"
        );
    }

    /// FN-19, GEN-7: equal outside calls walk one concrete forwarding graph.
    #[test]
    fn equal_pack_roots_share_their_walk() {
        let chain = concat!(
            "const fn sink<...Ts>(xs: ...Ts) -> i64 => 1\n",
            "const fn leaf<...Ts>(xs: ...Ts) -> i64 => sink(...xs)\n",
            "const fn mid<...Ts>(xs: ...Ts) -> i64 => leaf(...xs)\n",
            "const fn top<...Ts>(xs: ...Ts) -> i64 => mid(...xs)\n",
            "const fn first(a: i64) -> i64 => top(a, 1.0)\n",
        );
        let visits = |body: &str| {
            let (diagnostics, count) = crate::tests::analyse_with_core(
                body,
                || FORWARDING_VISITS.set(0),
                || FORWARDING_VISITS.get(),
            );
            assert!(diagnostics.is_empty(), "{diagnostics:?}");
            count
        };
        let once = visits(chain);
        assert!(once >= 3);
        let equal = format!("{chain}const fn second(a: i64) -> i64 => top(a, 1.0)\n");
        assert_eq!(visits(&equal), once);
        let different = format!("{chain}const fn second(a: f64) -> i64 => top(a, 1.0)\n");
        assert!(visits(&different) > once);
    }

    /// FN-19, GEN-7p, FMT-4: each equal failing root keeps its own report.
    #[test]
    fn equal_failing_pack_roots_keep_their_call_paths() {
        use super::{Code, codes};

        let call = r#"top("{:x}", 1.5)"#;
        let body = concat!(
            "operator lab<T>{const pattern: str = \"<{}>\"}(value: T) -> str\n",
            "impl const fn lab{const pattern: str}(value: f64) -> str => format(pattern, value)\n",
            "impl const fn lab{const pattern: str}(value: i64) -> str => format(pattern, value)\n",
            "const fn top<...As>(const p: str, args: ...As) -> str requires each A in types(As) { A in {i64, f64} } => lab{pattern: p}(args[0])\n",
            "test first { assert top(\"{:x}\", 1.5) == \"\" }\n",
            "test second { assert top(\"{:x}\", 1.5) == \"\" }\n",
        );
        let (diagnostics, ()) = crate::tests::analyse_with_core(body, || {}, || {});
        let mut roots = Vec::new();
        for report in diagnostics.as_slice() {
            assert_eq!(report.code, Code::Catalogued(codes::FORMAT_SPECIFIER));
            assert!(
                report
                    .notes
                    .iter()
                    .any(|note| { note.contains("this call makes the instance `top<[f64]>`") })
            );
            assert!(
                report
                    .related
                    .iter()
                    .any(|label| { label.message == "the instance's body rejects here" })
            );
            roots.push(report.primary.span.start as usize);
        }
        roots.sort_unstable();
        let expected: Vec<_> = body
            .match_indices(call)
            .map(|(offset, _)| offset + "module m\n".len())
            .collect();
        assert_eq!(roots, expected, "{diagnostics:?}");
    }

    /// FN-4, GEN-3, ERR-9: binding a live callback selects the graph
    /// overload. Its failed requirement stops the walk before the nested
    /// function can apply the constrained struct.
    #[test]
    fn a_rejected_callback_consumer_makes_no_body_instances() {
        use super::{Code, codes};

        let common = r#"
struct Number<T> requires T == i64 { value: i64 }
const fn number<T>() -> i64 requires T == i64 => Number<T>(value: 17).value
"#;
        // The binding selects the rejected call during the graph reread.
        let selected = r#"
const fn pick<T>(x: T) -> i64 => 2
fn pick<T>(x: T) -> i64 requires T == i64 => number<T>()
fn apply(f: const fn(i64) -> str, t: i64) -> i64 => t + pick(f(1))
fn live(t: str) -> i64 => apply(fn(n) => t, 2)
"#;
        // Here apply already rejects pick at declaration time. Binding
        // the callback changes the child without rereading apply.
        let declared = r#"
const fn choose(x: i64) -> i64 => 2
fn choose(x: i64) -> i64 => x
fn pick<T>(x: T, f: const fn(i64) -> i64) -> i64 requires T == i64 =>
    number<T>() + choose(f(1))
fn apply(f: const fn(i64) -> i64) -> i64 => pick("text", f)
fn live(t: i64) -> i64 => apply(fn(n) => t + n)
"#;
        for body in [selected, declared] {
            let source = format!("{common}{body}");
            let (diagnostics, ()) = crate::tests::analyse_with_core(&source, || {}, || {});
            let [report] = diagnostics.as_slice() else {
                panic!("{diagnostics:?}");
            };
            assert_eq!(report.code, Code::Catalogued(codes::REQUIRES_UNMET));
            assert!(report.message.contains("of `pick`"), "{report:?}");
        }
    }

    /// FN-19: a reference in a pack entry can name a type or read a
    /// value. Only the latter is subject to the pack value check.
    #[test]
    fn pack_entry_references_keep_their_input_mode() {
        use crate::body::{OwnerId, Slot};
        use crate::values::operands::{SourceOperands, SourceUse};

        let tree = crate::tests::store(
            "module m\nconst fn f<...Ts>(xs: ...Ts) -> i64 =>\n\
             pick(...{for k in arg_keys(Ts): { let a: Ts = Ts\n a }})\n",
        );
        let owner = OwnerId(0);
        let root = SourceUse {
            owner,
            used: tree.owner(owner).root(Slot::Body).unwrap(),
            store: tree,
        };
        let modes: Vec<_> = root
            .operations()
            .filter(|node| node.bare_name() == Some("Ts"))
            .map(|node| node.type_input())
            .collect();
        assert_eq!(modes, [false, true, false]);
    }

    /// FN-14/17: three finite copies of one typed callback introduce
    /// only a source edge and its selected leaf. A different leaf still
    /// makes a different validation context. Runtime HIR stays distinct.
    #[test]
    fn callback_copies_share_checks_without_losing_selected_sources() {
        use crate::hir::{
            AnonymousFunction, Body, Callee, Expr, ExprKind, Form, Stmt, ValueCategory,
        };
        use crate::types::FunctionType;

        let mut sources = hgl_source::SourceMap::new();
        let file = sources.add("callback.hgl", "fn() => f()").unwrap();
        let at = hgl_diagnostics::Location::new(file, hgl_source::Span::new(0, 11));
        let named = |declaration| Callee::Function {
            module: 0,
            declaration,
            generics: Vec::new(),
            type_packs: Vec::new(),
            defaulted: Vec::new(),
            requirements: Vec::new(),
            defer_pack_members: false,
            contextual: Vec::new(),
            test_candidates: None,
            options: None,
        };
        let callback = |callee| {
            Callee::Anonymous(Box::new(AnonymousFunction {
                at,
                template: FunctionType {
                    value: true,
                    parameters: Vec::new(),
                    named_pack: None,
                    result: Some(Type::Scalar(Scalar::I64)),
                    result_admits_none: false,
                    reference: false,
                },
                body: Body {
                    locals: Vec::new(),
                    statements: vec![Stmt::Expr(Expr {
                        kind: ExprKind::Call {
                            callee,
                            arguments: Vec::new(),
                            form: Form::Named,
                            text: None,
                            braced: Vec::new(),
                            lifted: false,
                        },
                        ty: Type::Scalar(Scalar::I64),
                        at,
                        category: ValueCategory::Value,
                        widened: false,
                    })],
                },
                captures: Vec::new(),
                pack_captures: Vec::new(),
                specialization: Default::default(),
                given: false,
            }))
        };
        let one = callback(named(0));
        let two = callback(one.clone());
        let three = callback(two.clone());
        let other = callback(callback(named(1)));
        let program = crate::Program::default();
        assert!(two != three);
        assert!(
            super::CallableCheck::of(&program, &two) == super::CallableCheck::of(&program, &three)
        );
        assert!(
            super::CallableCheck::of(&program, &two) != super::CallableCheck::of(&program, &other)
        );
    }

    /// FN-1, MAP-2: two readings of one callback that differ only in the
    /// constant its `map` hands on are different checks.
    #[test]
    fn a_callbacks_mapped_constants_are_in_its_check() {
        use crate::hir::{Callee, ExprKind, NodeMut, Value, walk_statement_nodes_mut};

        let source = concat!(
            "const fn shown(x: i64, const p: str) -> str => format(p, x)\n",
            "fn show(x: i64, const p: str) -> str { when { return shown(x, p) } }\n",
            "fn apply(f: fn(dict<str, i64>) -> dict<str, str>, v: dict<str, i64>)",
            " -> dict<str, str> => f(v)\n",
            "fn top(v: dict<str, i64>) -> dict<str, str> =>",
            " apply(fn(x) => map(show, x, \"{}\"), v)\n",
        );
        crate::tests::read_with_core(
            source,
            || {},
            |program, diagnostics| {
                assert!(diagnostics.is_empty(), "{diagnostics:?}");
                let mut found = None;
                let body = program.modules.last().unwrap().bodies.last().unwrap();
                crate::hir::walk_statements(&body.as_ref().unwrap().statements, &mut |value| {
                    if let ExprKind::StaticCallable(callee) = &value.kind
                        && matches!(callee.as_ref(), Callee::Anonymous(_))
                    {
                        found = Some(callee.as_ref().clone());
                    }
                });
                let one = found.expect("the callback given to `apply`");
                let mut two = one.clone();
                let Callee::Anonymous(function) = &mut two else {
                    unreachable!()
                };
                let mut changed = 0;
                walk_statement_nodes_mut(&mut function.body.statements, &mut |node| {
                    if let NodeMut::Expression(value) = node
                        && let ExprKind::Literal(Value::Str(text)) = &mut value.kind
                    {
                        *text = "{:>4}".to_string();
                        changed += 1;
                    }
                });
                assert_eq!(changed, 1);
                let check = |callee| super::CallableCheck::of(program, callee);
                assert!(check(&one) == check(&one));
                assert!(check(&one) != check(&two));
            },
        );
    }

    /// GEN-13: the growth bound follows increasing widths of the same
    /// declaration across a call path. Unchanged and unrelated shapes do
    /// not spend that allowance.
    #[test]
    fn pack_growth_is_bounded_along_one_path() {
        let shape = PackShape {
            declaration: (0, 0),
            entries: PACK_GROWTH + 1,
        };
        let smaller = (0..shape.entries)
            .rev()
            .map(|entries| PackShape { entries, ..shape });
        assert!(!shape.exceeds_growth(smaller.clone().take(PACK_GROWTH)));
        assert!(shape.exceeds_growth(smaller));
        assert!(!shape.exceeds_growth(std::iter::repeat_n(shape, PACK_GROWTH * 2)));
        let other = PackShape {
            declaration: (0, 1),
            entries: 0,
        };
        assert!(!shape.exceeds_growth(std::iter::repeat_n(other, PACK_GROWTH * 2)));
    }

    /// GEN-13 and GEN-17: the shape includes both forwarded arguments and
    /// reflected types, independently of the const arguments beside them.
    #[test]
    fn pack_width_counts_bound_and_reflected_entries() {
        let ty = Type::Scalar(Scalar::I64);
        let mut reflected = TypePackArgument::positional(1, vec![ty.clone()]);
        reflected.reflected = Some(ReflectedInputs {
            fixed: 1,
            prefix: vec![(None, ty.clone())],
            numbered_by_place: true,
            forwarded: None,
        });
        let mut instance = ForwardingInstance {
            declaration: (0, 0),
            generics: vec![Argument::Constant(Constant {
                text: "1".into(),
                value: ConstantValue::Int(1),
            })],
            requirements: Vec::new(),
            functions: Vec::new(),
            type_packs: vec![reflected],
            pack_inputs: vec![PackInput {
                parameter: 0,
                key: PackKey::Position(0),
                ty,
                ordinary: false,
                constant: None,
                function: None,
            }],
            constants: Default::default(),
            test_candidates: None,
        };
        assert_eq!(PackShape::of(&instance).entries, 3);
        instance.type_packs.clear();
        assert_eq!(PackShape::of(&instance).entries, 1);
        instance.generics.clear();
        assert_eq!(PackShape::of(&instance).entries, 1);
    }
}
