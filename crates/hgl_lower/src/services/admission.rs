//! The admission of one run's services (RUN-2, SVC-11): its plan, or a
//! report of each thing it fails on. Part of [`super`].
//!
//! | Fails | Rule |
//! | --- | --- |
//! | An instance is called and not bound | SVC-11 item 7 |
//! | Two bindings serve one instance | SVC-11 item 8, SVC-3b item 6 |
//! | Two adaptor graphs call one channel instance | SVC-13 item 4 |
//! | The adaptor of a generic binding does not admit the generic arguments in use | SVC-35 |
//! | A `max_burst` is above the `max_pending` its channel's binding writes | SVC-16 item 4 |
//! | A run written `eval` binds a native adaptor | SVC-28 |
//! | A `path` is a constant the compiler does not work out | SVC-3 item 2, UNIT-13 |
//! | An instance may be another of the run, as an argument is such a constant | SVC-3b item 2, UNIT-13 |
//! | A graph or an adaptor that has no instance may call a service | SVC-11 item 7 |
//!
//! The last three are limits of this compiler: the language takes the
//! constant, and the instance ([`super::unmade`]).
//!
//! What only evaluating an option shows is left in the plan for the
//! target ([`Send::compared_at_start`]).

use hgl_analyser::ChannelSiteChecks;
use hgl_analyser::ConstInputs;
use hgl_analyser::ServiceInstances;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::rc::Rc;

use hgl_analyser::hir::{Bind, Expr, ExprKind, LocalId};
use hgl_analyser::limits::Limit;
use hgl_analyser::monomorphise::Applied;
use hgl_analyser::{
    Argument as GenericArgument, CallableLimit, DeclarationKind, InstanceKey, InstanceState,
    ServedInstance,
};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location, Severity};

use super::bodies::{Bodies, BodyId, ChannelCall, Composed, Id, Path, Received, Sites, Table, key};
use super::unmade::{Searched, Unmade, Use as Used, WhyUnmade};
use super::{
    AdaptorGraph, Binding, Run, Send, Served, ServicePlan, Serving, bind_of, options, short,
};
use crate::codes;
use crate::work::{Work, note};

/// A use of a generic binding: its module and its place there, and its
/// adaptor with the generic arguments. Their text is no identity: two
/// modules may each have a struct `Tag` (SVC-3b item 2).
pub(super) type Use = (usize, usize, InstanceKey);

/// What each use of a generic binding makes of it: the `bind` with its
/// arguments in place, or what they do not meet.
pub(super) type Applications = HashMap<Use, Result<Bind, Vec<Diagnostic>>>;

/// What the admissions of a program's runs share in one round.
pub(super) struct Shared<'a, 'r> {
    pub(super) bodies: Bodies<'a>,
    pub(super) table: &'r mut Table,
    pub(super) sites: &'r BTreeMap<BodyId, Sites>,
    pub(super) applications: &'r mut Applications,
    /// Each use whose instance has been asked for.
    pub(super) asked: &'r mut HashSet<Use>,
    /// The instances to make before the next round.
    pub(super) wanted: &'r mut Vec<Applied>,
}

/// An error of admission.
pub(super) fn failure(
    code: &'static str,
    at: Location,
    message: String,
    rule: &'static str,
) -> Diagnostic {
    Diagnostic::error(Category::Phase, Code::Local(code), at, message).with_rule(rule)
}

/// A sink that has each report once, however many runs fail alike.
pub(super) struct Told<'d> {
    diagnostics: &'d mut Diagnostics,
    /// The messages in it, by the code and the place of each.
    known: HashMap<(Code, Location), HashSet<String>>,
}

impl<'d> Told<'d> {
    /// `diagnostics`, with what it has already.
    pub(super) fn of(diagnostics: &'d mut Diagnostics) -> Self {
        let mut known: HashMap<_, HashSet<String>> = HashMap::new();
        for told in diagnostics.as_slice() {
            let messages = known.entry((told.code.clone(), told.primary)).or_default();
            messages.insert(told.message.clone());
        }
        Told { diagnostics, known }
    }

    /// Puts each of `reports` that is not in the sink there, in order.
    pub(super) fn tell(&mut self, reports: Vec<Diagnostic>) {
        for report in reports {
            note(Work::ReportLookup);
            let known = self
                .known
                .entry((report.code.clone(), report.primary))
                .or_default();
            if !known.contains(&report.message) {
                known.insert(report.message.clone());
                self.diagnostics.emit(report);
            }
        }
    }
}

/// One run being admitted. It waits where a graph's body is not made yet,
/// and goes on in the next round.
pub(super) struct Admission {
    plan: ServicePlan,
    /// What the run fails on.
    failures: Vec<Diagnostic>,
    /// It fails on what is reported elsewhere.
    failed: bool,
    /// Where that is the body of an instance that a generic binding makes
    /// (GEN-7), its report.
    rejected: Option<Diagnostic>,
    /// The graph to join next.
    next: usize,
    /// Of a graph of a generic binding, the use that asks for its body
    /// and the call that makes the use.
    uses: BTreeMap<usize, (Use, Applied)>,
    /// By the number of each channel instance called, the graph that calls
    /// it and the call.
    callers: BTreeMap<usize, (usize, Location)>,
    /// Made generic-binding graphs in an application whose `GEN-7` body
    /// obligations are checked once every graph is joined (SVC-35, GEN-7).
    pending_gen7: Vec<(usize, Bind)>,
    /// A `bind` of the run has a path that is not known, and may serve any
    /// instance: none is then said to be unbound.
    unread_bind: bool,
    /// Every graph is joined, and each `max_burst` held to its bound.
    finished: bool,
    /// It binds or reaches no service: there is nothing to admit.
    idle: bool,
}

impl Admission {
    /// Begins the admission of `run`: its entry and its bindings.
    pub(super) fn of<'a>(run: &Run<'a>, shared: &mut Shared<'a, '_>) -> Self {
        let entry = shared.bodies.entry(run.call, shared.table, shared.sites);
        let binds = shared.bodies.program.modules[run.module].binds.iter();
        let binds: Vec<usize> = binds
            .enumerate()
            .filter(|(_, bind)| bind.test == run.test)
            .map(|(position, _)| position)
            .collect();
        let idle = binds.is_empty() && entry.reaches_nothing();
        let mut admission = Admission {
            plan: ServicePlan {
                at: run.at,
                bindings: Vec::new(),
                graphs: Vec::new(),
                serving: BTreeMap::new(),
                sends: Vec::new(),
                entry: Sites::default(),
                order: Vec::new(),
                check_wiring: false,
                composition: Vec::new(),
                hosts: Vec::new(),
            },
            failures: Vec::new(),
            failed: false,
            rejected: None,
            next: 0,
            uses: BTreeMap::new(),
            callers: BTreeMap::new(),
            pending_gen7: Vec::new(),
            unread_bind: false,
            finished: false,
            idle,
        };
        if !idle {
            let mut step = Step {
                shared,
                run,
                state: &mut admission,
            };
            step.bind(&binds);
            step.join_from(&entry, None);
        }
        admission.plan.entry = entry;
        admission
    }

    /// Joins what each graph calls, as far as the bodies are made.
    pub(super) fn go_on<'a>(&mut self, run: &Run<'a>, shared: &mut Shared<'a, '_>) {
        if self.finished {
            return;
        }
        let mut step = Step {
            shared,
            run,
            state: self,
        };
        step.join();
    }

    /// The plan, once every round is over: `None` where there is nothing to
    /// plan. What a run fails on is put in `told`, once however many
    /// runs fail alike, and the first of it is the error given here. That
    /// has no report only where the analyser rejected the program. (It is
    /// boxed as a `Diagnostic` is large beside a plan that is not there.)
    pub(super) fn end(
        self,
        told: &mut Told<'_>,
    ) -> Result<Option<ServicePlan>, Option<Box<Diagnostic>>> {
        // One that still waits had a request that the pass rejected.
        let failed = self.failed || !self.finished || !self.failures.is_empty();
        let report = self.failures.first().cloned().or(self.rejected);
        told.tell(self.failures);
        if failed {
            return Err(report.map(Box::new));
        }
        Ok((!self.idle).then_some(self.plan))
    }
}

/// What the calls below an entry or a graph name of services.
#[derive(Default)]
struct Reached {
    /// A host is needed even if no implementation calls a service.
    asks: bool,
    /// Each instance whose client is reached, in the order composed, with a
    /// call that names it.
    instances: Vec<(usize, Location)>,
    /// Each `path` that is not known.
    unread: Vec<Location>,
    /// Each call of a graph with no instance that may call a service.
    unmade: Vec<Unmade>,
}

/// One run's admission in one round.
struct Step<'a, 'r, 's> {
    shared: &'s mut Shared<'a, 'r>,
    run: &'s Run<'a>,
    state: &'s mut Admission,
}

impl Step<'_, '_, '_> {
    fn fail(&mut self, report: Diagnostic) {
        self.state.failures.push(report);
    }

    fn name(&self, (module, declaration): Id) -> &str {
        &self.shared.bodies.program.modules[module].declarations[declaration].name
    }

    /// How a report names an instance.
    fn describe(&self, instance: usize) -> String {
        let instance = &self.shared.table.all[instance];
        let name = short(self.shared.bodies.program, instance);
        match &instance.path {
            Some(_) => name,
            None => format!("the default instance of {name}"),
        }
    }

    /// Reads each `bind`, and builds the graph of each that has its
    /// generic arguments (SVC-11 items 1 and 10).
    fn bind(&mut self, binds: &[usize]) {
        let program = self.shared.bodies.program;
        for &position in binds {
            // One that is not read is reported.
            let Some(bind) = bind_of(program, self.run.module, position) else {
                self.state.failed = true;
                continue;
            };
            if let Path::Unread(path) = Path::of(program, bind.path.as_ref()) {
                self.unread(path.at);
                self.state.unread_bind = true;
                continue;
            }
            let (module, declaration) = bind.adaptor;
            let kind = program.modules[module].declarations[declaration].kind;
            let binding = Binding {
                bind: position,
                at: bind.at,
                adaptor: bind.adaptor,
                native: kind == DeclarationKind::NativeAdaptor,
                generic: bind.generic,
            };
            if binding.native && !self.run.real_time {
                self.fail(
                    failure(
                        codes::local::NATIVE_SIMULATED,
                        bind.at,
                        format!(
                            "`{}` is a native adaptor, and a run written `eval` binds none",
                            self.name(bind.adaptor)
                        ),
                        "SVC-28",
                    )
                    .with_related(self.run.at, "this run is a simulation (RUN-3)")
                    .with_note("a simulation binds an HGL adaptor that serves the channel"),
                );
            }
            self.state.plan.bindings.push(binding);
            let index = self.state.plan.bindings.len() - 1;
            if bind.generic {
                self.compare_generic(index);
            } else {
                let ExprKind::Call { callee, .. } = &bind.call.kind else {
                    continue;
                };
                let generics = callee.generics().to_vec();
                let served = program.served_instances(bind.adaptor, &generics);
                self.build(index, generics, &served, None, bind);
            }
        }
    }

    /// The `bind` of the binding at `binding`.
    fn written(&self, binding: usize) -> Option<&'_ Bind> {
        let bind = self.state.plan.bindings[binding].bind;
        bind_of(self.shared.bodies.program, self.run.module, bind)
    }

    /// The path of the binding at `binding`. One whose path is not known
    /// is no binding of the plan ([`Step::bind`]).
    fn path(&self, binding: usize) -> Option<String> {
        let path = self.written(binding)?.path.as_ref();
        Path::of(self.shared.bodies.program, path).known().ok()?
    }

    /// Reports the `path` written at `at`, a constant that is not known.
    fn unread(&mut self, at: Location) {
        self.fail(
            failure(
                codes::local::PATH_UNREAD,
                at,
                "this `path` is a constant that the compiler does not work out, so the instance \
                 it names is not known"
                    .to_string(),
                "SVC-3",
            )
            .with_related(self.run.at, "the run")
            .with_note("write the text as a literal, or as a constant whose value is one"),
        );
    }

    /// The report of what `unmade` leaves unknown.
    fn unmade(&self, unmade: Unmade) -> Diagnostic {
        let report = failure(
            codes::local::GRAPH_UNMADE,
            unmade.at,
            format!(
                "the compiler makes no instance of `{}` here, so the services it calls are not \
                 known",
                self.name(unmade.declaration)
            ),
            "SVC-11",
        )
        .with_related(self.run.at, "the run");
        let note = match unmade.why {
            WhyUnmade::Argument => {
                "an argument it is made for is a constant that the compiler does not work out: \
                 write the value as a literal, or as a constant whose value is one"
            }
            // FN-17: the limits are the caller's, and no target's.
            WhyUnmade::Limits(limit) => {
                let limits = self.shared.bodies.made.callable_limits();
                return report.with_note(match limit {
                    CallableLimit::Total => format!(
                        "specializing this call would take the total above {} copied nodes",
                        limits.total
                    ),
                    CallableLimit::Size => format!(
                        "specializing this call would copy more than {} nodes",
                        limits.size
                    ),
                    CallableLimit::Depth => format!(
                        "specializing this call would nest deeper than {} levels",
                        limits.depth
                    ),
                    CallableLimit::Growth => format!(
                        "more than {} earlier calls of this chain ask for the same function, \
                         each given a shallower function for the same parameter than this call \
                         gives",
                        limits.growth
                    ),
                });
            }
            WhyUnmade::Followed => "it is past the instances that the compiler follows",
            WhyUnmade::Implementation => {
                "an implementation of this call has no instance in this program"
            }
        };
        report.with_note(note)
    }

    /// The report of the graph at `graph`, which has no body, where its
    /// adaptor may call a service or a channel.
    fn unmade_adaptor(&self, graph: usize) -> Option<Diagnostic> {
        let graph = &self.state.plan.graphs[graph];
        let binding = self.state.plan.bindings[graph.binding];
        let bind = match graph.applied.as_deref() {
            Some(applied) => applied,
            None => self.written(graph.binding)?,
        };
        let ExprKind::Call {
            callee, arguments, ..
        } = &bind.call.kind
        else {
            return None;
        };
        let bodies = self.shared.bodies;
        let unmade = bodies.unmade(callee, Used::Call(arguments), binding.at)?;
        let calls = bodies.may_call_a_service(&mut Searched::default(), unmade.declaration);
        calls.then(|| self.unmade(unmade))
    }

    /// "Two generic ones are two adaptors serving one instance" (SVC-3b
    /// item 6): holds the generic binding at `binding` to those before it.
    fn compare_generic(&mut self, binding: usize) {
        let program = self.shared.bodies.program;
        let serves = |adaptor: Id| {
            program
                .served_instances(adaptor, &[])
                .into_iter()
                .map(|served| served.interface)
                .collect::<BTreeSet<_>>()
        };
        let this = self.state.plan.bindings[binding];
        let own = serves(this.adaptor);
        let path = self.path(binding);
        let shared = (0..binding).find_map(|earlier| {
            let other = self.state.plan.bindings[earlier];
            if !other.generic || self.path(earlier) != path {
                return None;
            }
            let interface = serves(other.adaptor).intersection(&own).next().copied()?;
            Some((other, interface))
        });
        if let Some((other, interface)) = shared {
            self.fail(
                failure(
                    codes::local::BOUND_TWICE,
                    this.at,
                    format!(
                        "this `bind` of `{}` serves every instantiation of `{}`{}, and so does \
                         another",
                        self.name(this.adaptor),
                        self.name(interface),
                        path.map_or(String::new(), |path| format!(" at {path:?}")),
                    ),
                    "SVC-3b",
                )
                .with_related(other.at, "the other `bind`"),
            );
        }
    }

    /// Adds a graph of the binding at `binding`, which `bind` is with its
    /// generic arguments in place, and joins it to what it serves.
    fn build(
        &mut self,
        binding: usize,
        generics: Vec<GenericArgument>,
        served: &[ServedInstance],
        applied: Option<Box<Bind>>,
        bind: &Bind,
    ) {
        let program = self.shared.bodies.program;
        let this = self.state.plan.bindings[binding];
        // A generic binding's is given once it is made (`Step::made`).
        let body = match &bind.call.kind {
            ExprKind::Call {
                callee, arguments, ..
            } if !this.generic => self.shared.bodies.called(callee, arguments),
            _ => None,
        };
        let path = self.path(binding);
        let graph = self.state.plan.graphs.len();
        let mut serves = Vec::new();
        for one in served {
            let arguments = (&one.generics[..], &one.type_packs[..]);
            let number = self
                .shared
                .table
                .number(program, one.interface, arguments, path.clone());
            let Some(instance) = number else { continue };
            // Of a generic binding too: the call that makes it is of one of
            // the interfaces it serves, and only that one is held to the rest.
            if self.may_be_another(instance, this.at) {
                continue;
            }
            let other = self.state.plan.serving.get(&instance).copied();
            let mut displaced = false;
            if let Some(other) = other {
                let other = self.state.plan.bindings[self.state.plan.graphs[other.graph].binding];
                // SVC-3b item 6: one written for the arguments specialises.
                // The generic ones are held to each other as they are read.
                displaced = this.generic;
                if !displaced {
                    self.fail(
                        failure(
                            codes::local::BOUND_TWICE,
                            this.at,
                            format!(
                                "`{}` serves {}, and another `bind` serves it",
                                self.name(this.adaptor),
                                self.describe(instance)
                            ),
                            "SVC-11",
                        )
                        .with_related(other.at, "the other `bind`"),
                    );
                    continue;
                }
            } else {
                let called = false;
                self.state
                    .plan
                    .serving
                    .insert(instance, Serving { graph, called });
            }
            serves.push(Served {
                interface: one.interface,
                instance,
                displaced,
                arrives: None,
                response: None,
            });
        }
        self.state.plan.graphs.push(AdaptorGraph {
            binding,
            generics,
            body,
            path,
            applied,
            serves,
            burst_checks: Vec::new(),
        });
    }

    /// Joins what each graph bound calls to what serves it. A generic
    /// binding used adds a graph, and what that calls is joined in its
    /// turn, once its body is made. Then holds each `max_burst` to its
    /// bound.
    fn join(&mut self) {
        while let Some(graph) = self.state.plan.graphs.get(self.state.next) {
            let next = self.state.next;
            let mut checked_made = false;
            if graph.body.is_none()
                && let Some((used, applied)) = self.state.uses.get(&next).cloned()
            {
                let made = match &applied.call.kind {
                    ExprKind::Call {
                        callee, arguments, ..
                    } => self.shared.bodies.called(callee, arguments),
                    _ => None,
                };
                match made {
                    Some(body) => {
                        self.made(next, body);
                        checked_made = true;
                    }
                    None if self.shared.asked.insert(used) => {
                        self.shared.wanted.push(applied);
                        return;
                    }
                    // Another run asked for it in this round.
                    None if self.waits(&applied) => return,
                    // It has none: checked and reported below.
                    None => {}
                }
            }
            if let Some(body) = self.state.plan.graphs[next].body {
                if !checked_made && let BodyId::Instance(made) = body {
                    self.check_channel_sites(next, made);
                }
                if let Some(sites) = self.shared.sites.get(&body) {
                    self.join_from(sites, Some(next));
                    self.channels(sites, next);
                }
            }
            if self.state.plan.graphs[next].body.is_none() {
                let rejected = self.check_unmade_adaptor(next);
                if !rejected && let Some(mut report) = self.unmade_adaptor(next) {
                    if let Some((_, applied)) = self.state.uses.get(&next) {
                        report = report.with_related(applied.used, "this call uses the binding");
                    }
                    self.fail(report);
                }
            }
            self.state.next += 1;
        }
        self.check_pending_gen7();
        self.compare_bursts();
        self.state.finished = true;
    }

    /// True where the instance of `applied` is made after this round.
    fn waits(&self, applied: &Applied) -> bool {
        let mut wanted = self.shared.wanted.iter();
        wanted.any(|one| one.call == applied.call)
    }

    /// Gives the graph at `graph`, of a generic binding, its body.
    fn made(&mut self, graph: usize, body: BodyId) {
        let program = self.shared.bodies.program;
        self.state.plan.graphs[graph].body = Some(body);
        let binding = self.state.plan.bindings[self.state.plan.graphs[graph].binding];
        let BodyId::Instance(made) = body else {
            return;
        };
        // GEN-7: the pass reports a body that rejects, at the `bind`: the
        // adaptor's, or one that its graph makes.
        let instances = self.shared.bodies.made.instances();
        let mut seen = BTreeSet::from([made]);
        let mut waiting = VecDeque::from([made]);
        let mut rejected = false;
        while let Some(position) = waiting.pop_front() {
            let one = &instances[position];
            let makes = one.makes.iter().map(|&(_, next)| next);
            waiting.extend(makes.filter(|&next| seen.insert(next)));
            let instance = program.instance(one.id);
            if instance.state() != InstanceState::Rejected {
                continue;
            }
            rejected = true;
            self.state.failed = true;
            let mut errors = instance
                .reports()
                .filter(|report| report.severity == Severity::Error);
            if let (None, Some(report)) = (&self.state.rejected, errors.next()) {
                let mut report = report
                    .clone()
                    .with_related(report.primary, "the instance's body rejects here");
                let applied = self.state.plan.graphs[graph].applied.as_ref();
                report.primary = applied.map_or(binding.at, |bind| bind.call.at);
                self.state.rejected = Some(report);
            }
        }
        if !rejected
            && self.run.test.is_none()
            && let Some(applied) = self.state.plan.graphs[graph].applied.clone()
        {
            // SVC-35, GEN-7: in an application, monomorphisation may skip
            // rereading an adaptor body that has no test-scope obligation.
            self.state.pending_gen7.push((graph, *applied));
        }
        self.check_channel_sites(graph, made);
    }

    /// Checks `GEN-7` obligations for made generic-binding graphs in an
    /// application once every graph has been joined (SVC-35, GEN-7).
    fn check_pending_gen7(&mut self) {
        let pending = std::mem::take(&mut self.state.pending_gen7);
        if pending.is_empty() || self.state.failed || !self.state.failures.is_empty() {
            return;
        }
        let program = self.shared.bodies.program;
        let calls: Vec<&Expr> = pending.iter().map(|(_, bind)| &bind.call).collect();
        let mut found = Diagnostics::new();
        program.check_adaptor_instances(&calls, &mut found);
        for report in found.as_slice() {
            let mut report = report.clone();
            if let Some((graph, _)) = pending
                .iter()
                .find(|(_, bind)| bind.call.at == report.primary)
                && let Some((_, applied)) = self.state.uses.get(graph)
            {
                report = report.with_related(applied.used, "this call uses the binding");
            }
            self.fail(report);
        }
    }

    /// Checks channel call sites on a made adaptor instance (SVC-13 item 2).
    fn check_channel_sites(&mut self, graph: usize, made: usize) {
        let program = self.shared.bodies.program;
        let binding = self.state.plan.bindings[self.state.plan.graphs[graph].binding];
        let made = &self.shared.bodies.made.instances()[made];
        let mut found = Diagnostics::new();
        program.check_channel_sites(binding.adaptor, &made.body, &mut found);
        for report in found.as_slice() {
            self.fail(report.clone().with_related(binding.at, "the `bind`"));
        }
    }

    /// Checks `GEN-7` body rejection and channel call sites for an unmade
    /// bound HGL adaptor (`SVC-35`, `GEN-7`, `SVC-13`). True where a report
    /// rejected the adaptor.
    fn check_unmade_adaptor(&mut self, graph: usize) -> bool {
        let binding = self.state.plan.bindings[self.state.plan.graphs[graph].binding];
        if binding.native {
            return false;
        }
        let (bind, check_gen7) = match self.state.plan.graphs[graph].applied.clone() {
            Some(applied) => (*applied, true),
            None => match self.written(self.state.plan.graphs[graph].binding) {
                Some(written) => (written.clone(), false),
                None => return false,
            },
        };
        self.report_adaptor_checks(graph, &bind, check_gen7)
    }

    /// Runs [`hgl_analyser::Program::check_adaptor_instance`] for `graph` and
    /// records each diagnostic on the run.
    fn report_adaptor_checks(&mut self, graph: usize, bind: &Bind, check_gen7: bool) -> bool {
        let program = self.shared.bodies.program;
        let binding = self.state.plan.bindings[self.state.plan.graphs[graph].binding];
        let mut found = Diagnostics::new();
        program.check_adaptor_instance(bind, check_gen7, &mut found);
        let rejected = found.has_errors();
        for report in found.as_slice() {
            let mut report = report.clone();
            if report.code == Code::Local(hgl_analyser::codes::local::CHANNEL_CALL) {
                report = report.with_related(binding.at, "the `bind`");
            }
            if let Some((_, applied)) = self.state.uses.get(&graph) {
                report = report.with_related(applied.used, "this call uses the binding");
            }
            self.fail(report);
        }
        rejected
    }

    /// Joins each instance that a client reaches from `root`, the entry's
    /// call or the body of the graph `graph`.
    fn join_from(&mut self, root: &Sites, graph: Option<usize>) {
        let Reached {
            asks,
            instances: reached,
            unread,
            unmade,
        } = self.reached(root);
        // The dispatch tables needed the run's view. Now we know
        // whether the entry actually needs a service plan (SVC-11).
        if graph.is_none() && self.state.plan.bindings.is_empty() && reached.is_empty() && !asks {
            self.state.idle = true;
        }
        for at in unread {
            self.unread(at);
        }
        for unmade in unmade {
            self.fail(self.unmade(unmade));
        }
        for (instance, at) in reached {
            self.require_instance(instance, at, graph);
        }
    }

    /// What is reached from `root`. A call is given as the nearest one that
    /// is not in core's own source.
    fn reached(&self, root: &Sites) -> Reached {
        let program = self.shared.bodies.program;
        let in_core = |at: Location| {
            let core = program.core().map(|core| &program.modules[core]);
            core.is_some_and(|core| core.files.iter().any(|file| file.file == at.file))
        };
        let mut found = Reached::default();
        let mut seen = BTreeSet::new();
        let mut named = BTreeSet::new();
        let mut searched = Searched::default();
        // Each body with the last call outside core on the way to it.
        let mut waiting = VecDeque::from([(root, None)]);
        while let Some((sites, outside)) = waiting.pop_front() {
            let place = |at: Location| match outside {
                Some(outside) if in_core(at) => outside,
                _ => at,
            };
            for client in &sites.clients {
                note(Work::ReachedLookup);
                if named.insert(client.instance) {
                    found.instances.push((client.instance, place(client.at)));
                }
            }
            found.unread.extend(&sites.unread);
            found
                .unmade
                .extend(sites.unmade.iter().map(|unmade| Unmade {
                    at: place(unmade.at),
                    ..*unmade
                }));
            // MESH-8, SVC-11: follow every implementation laid out in this
            // run, even when the entry supplies just one concrete key.
            let mut follow = |body, at| {
                if seen.insert(body)
                    && let Some(sites) = self.shared.sites.get(&body)
                    && !sites.reaches_nothing()
                {
                    waiting.push_back((sites, Some(place(at))));
                }
            };
            for call in &sites.calls {
                follow(call.body, call.at);
            }
            let view = (self.run.module, self.run.test);
            found.asks |= !sites.asks.is_empty();
            let asks = sites.asks.iter().map(|ask| (ask.at, ask.mesh, &ask.chosen));
            let dispatches = sites
                .dispatched
                .iter()
                .map(|(at, id, chosen, _)| (*at, *id, chosen));
            let bodies = self.shared.bodies;
            for (at, id, chosen) in asks.chain(dispatches) {
                let mut missing = |declaration| {
                    found.unmade.push(Unmade {
                        at: place(at),
                        declaration,
                        why: WhyUnmade::Implementation,
                    });
                };
                let Some(targets) = crate::meshes::choices(program, view, chosen) else {
                    if bodies.may_call_a_service(&mut searched, id) {
                        missing(id);
                    }
                    continue;
                };
                for (declaration, body) in targets {
                    if let Some(body) = body {
                        follow(body, at);
                    } else if bodies.implementation_calls_service(&mut searched, declaration) {
                        missing(declaration);
                    }
                }
            }
        }
        found
    }

    /// Reports `instance`, called or bound at `at`, where it may be another
    /// that the run has: the two are written with different generic
    /// arguments, and one is a constant that is not worked out. Which
    /// adaptor serves it, one written for the arguments or a generic one, is
    /// then not known, nor whether two serve it (SVC-3b items 2, 5 and 6).
    fn may_be_another(&mut self, instance: usize, at: Location) -> bool {
        let all = &self.shared.table.all;
        let this = &all[instance];
        // SVC-3b: without arguments the instance key already settles identity.
        if this.generics.is_empty() && this.type_packs.is_empty() {
            return false;
        }
        let mut serving = self.state.plan.serving.iter();
        let Some((&other, served)) = serving.find(|&(&other, _)| {
            note(Work::InstanceComparison);
            let other = (other != instance).then(|| &all[other]);
            other.is_some_and(|other| {
                (other.interface, &other.path) == (this.interface, &this.path)
                    && self.shared.bodies.program.arguments_may_be_one(
                        (&this.generics, &this.type_packs),
                        (&other.generics, &other.type_packs),
                    )
            })
        }) else {
            return false;
        };
        let binding = self.state.plan.bindings[self.state.plan.graphs[served.graph].binding];
        let report = failure(
            codes::local::ARGUMENTS_UNREAD,
            at,
            format!(
                "{} may be {}, as a generic argument is a constant that the compiler does not \
                 work out, so what serves it is not known",
                self.describe(instance),
                self.describe(other)
            ),
            "SVC-3b",
        )
        .with_related(binding.at, "this `bind` serves the other")
        .with_related(self.run.at, "the run")
        .with_note("write the value as a literal, or as a constant whose value is one");
        self.fail(report);
        true
    }

    /// Joins a call to what serves it (SVC-11 item
    /// 7), a generic binding instantiated for it where none is written for
    /// its arguments (SVC-3b items 5 and 6).
    fn require_instance(&mut self, instance: usize, at: Location, graph: Option<usize>) {
        if self.state.unread_bind || self.may_be_another(instance, at) {
            return;
        }
        if !self.state.plan.serving.contains_key(&instance) && !self.instantiate(instance, at) {
            return;
        }
        if let Some(serving) = self.state.plan.serving.get_mut(&instance) {
            serving.called = true;
            return;
        }
        let mut report = failure(
            codes::local::NOT_BOUND,
            at,
            format!(
                "{} is called, and no `bind` of the run serves it",
                self.describe(instance)
            ),
            "SVC-11",
        )
        .with_related(self.run.at, "the run");
        if let Some(graph) = graph {
            let binding = self.state.plan.bindings[self.state.plan.graphs[graph].binding];
            report = report.with_related(
                binding.at,
                format!(
                    "the call is in the graph of `{}`",
                    self.name(binding.adaptor)
                ),
            );
        }
        self.fail(report);
    }

    /// Instantiates the generic binding that serves `instance`, if the run
    /// has one. False where that failed, which is reported.
    fn instantiate(&mut self, instance: usize, at: Location) -> bool {
        let program = self.shared.bodies.program;
        let called = self.shared.table.all[instance].clone();
        let found = (0..self.state.plan.bindings.len()).find_map(|index| {
            let binding = self.state.plan.bindings[index];
            if !binding.generic || self.path(index) != called.path {
                return None;
            }
            let arguments =
                program.adaptor_arguments(binding.adaptor, called.interface, &called.generics)?;
            Some((index, binding, arguments))
        });
        let Some((index, binding, generics)) = found else {
            return true;
        };
        // GEN-13: "an implementation has a bound on the instances of one
        // declaration, and rejects the program where they pass it".
        let graphs = self.state.plan.graphs.iter();
        let made = graphs.filter(|graph| graph.binding == index).count();
        if made >= program.most_instances()
            || !program.follows_arguments(binding.adaptor, &generics)
        {
            let most = program.limits.value(Limit::Instances);
            self.fail(
                Diagnostic::error(
                    Category::Type,
                    Code::Catalogued(hgl_analyser::codes::INSTANCE_LIMIT),
                    binding.at,
                    format!(
                        "the instantiations of `{}` that this `bind` is used for do not end within \
                         the {most} this compiler follows, or their generic arguments grow \
                         past what it does",
                        self.name(binding.adaptor)
                    ),
                )
                .with_rule("GEN-13")
                .with_related(at, "this call uses the binding for one more"),
            );
            return false;
        }
        let adaptor = key(program, binding.adaptor, (&generics, &[]));
        let used = (self.run.module, binding.bind, adaptor);
        let applied = self
            .shared
            .applications
            .entry(used.clone())
            .or_insert_with(|| {
                let mut found = Diagnostics::new();
                program
                    .applied_bind(self.run.module, binding.bind, &generics, &mut found)
                    .ok_or_else(|| found.as_slice().to_vec())
            })
            .clone();
        let applied = match applied {
            Ok(applied) => applied,
            // SVC-35: "a run that calls the instance under the generic
            // binding fails admission".
            Err(reports) => {
                let name = program.instance_text(binding.adaptor, &generics, &[]);
                for report in reports {
                    self.fail(report.with_related(
                        at,
                        format!("this call uses the binding as `{name}` (SVC-35)"),
                    ));
                }
                self.state.failed = true;
                return false;
            }
        };
        let served = program.served_instances(binding.adaptor, &generics);
        self.build(
            index,
            generics,
            &served,
            Some(Box::new(applied.clone())),
            &applied,
        );
        if !binding.native {
            let graph = self.state.plan.graphs.len() - 1;
            let applied = Applied {
                call: applied.call,
                used: at,
            };
            self.state.uses.insert(graph, (used, applied));
        }
        true
    }

    /// Joins the channel calls of the graph `graph`, whose body has
    /// `sites` (SVC-12, SVC-13 item 4).
    fn channels(&mut self, sites: &Sites, graph: usize) {
        let program = self.shared.bodies.program;
        for (call, channel) in sites.channels.iter().enumerate() {
            // SVC-13: a port slot for a skipped call needs no bound instance.
            if channel.composed == Composed::MemberOnly {
                continue;
            }
            let path = channel
                .path
                .clone()
                .or_else(|| self.state.plan.graphs[graph].path.clone());
            let arguments = (&channel.generics[..], &channel.type_packs[..]);
            let number = self
                .shared
                .table
                .number(program, channel.channel, arguments, path);
            let Some(instance) = number else { continue };
            self.require_instance(instance, channel.at, Some(graph));
            let first = *self
                .state
                .callers
                .entry(instance)
                .or_insert((graph, channel.at));
            // A second call in one graph is its own failure (SVC-13 item 2).
            if first.0 != graph {
                let at = |graph: usize| {
                    self.state.plan.bindings[self.state.plan.graphs[graph].binding].at
                };
                let report = failure(
                    codes::local::CHANNEL_CALLERS,
                    at(graph),
                    format!(
                        "two adaptor graphs call {}, and a channel's instance has at most one \
                         caller",
                        self.describe(instance)
                    ),
                    "SVC-13",
                )
                .with_related(at(first.0), "the `bind` of the first")
                .with_related(channel.at, "the call");
                self.fail(report);
            }
            self.state.plan.sends.push(Send {
                graph,
                call,
                instance,
                compared_at_start: false,
            });
        }
    }

    /// Holds each `max_burst` to the `max_pending` that the binding of its
    /// channel writes (SVC-16 item 4). "A binding that writes no
    /// `max_pending` ... gives this item nothing to compare."
    fn compare_bursts(&mut self) {
        let bodies = self.shared.sites;
        for index in 0..self.state.plan.sends.len() {
            let send = self.state.plan.sends[index];
            let Some(sites) = self.state.plan.graphs[send.graph]
                .body
                .and_then(|body| bodies.get(&body))
            else {
                continue;
            };
            self.state.plan.sends[index].compared_at_start = self.check_burst(
                send.graph,
                Some(send.instance),
                &sites.channels[send.call].received,
            );
        }
        // SVC-16 items 2 to 4: a written limit still has to be positive
        // in an empty loop. Compare with a server only if one is bound.
        for graph in 0..self.state.plan.graphs.len() {
            let Some(sites) = self.state.plan.graphs[graph]
                .body
                .and_then(|body| bodies.get(&body))
            else {
                continue;
            };
            for channel in &sites.skipped_bursts {
                let bound = self.burst_instance(graph, channel);
                self.check_burst(graph, bound, &channel.received);
                self.state.plan.graphs[graph].burst_checks.push(bound);
            }
        }
    }

    /// SVC-16 items 2 and 4: positivity needs no instance. Only a
    /// matching binding with a written queue limit needs an unread path.
    fn burst_instance(&mut self, graph: usize, channel: &ChannelCall) -> Option<usize> {
        let program = self.shared.bodies.program;
        let arguments = (&channel.generics[..], &channel.type_packs[..]);
        let find = |path| {
            self.shared
                .table
                .find(program, channel.channel, arguments, path)
        };
        if let Some(at) = channel.unread_path {
            let needs_path = self.state.plan.serving.iter().any(|(&id, serving)| {
                let instance = &self.shared.table.all[id];
                let binding = self.state.plan.graphs[serving.graph].binding;
                instance.interface == channel.channel
                    && self
                        .written(binding)
                        .is_some_and(|bind| bind.max_pending.is_some())
                    && find(instance.path.clone()) == Some(id)
            });
            if needs_path {
                self.unread(at);
            }
            return None;
        }
        let path = channel
            .path
            .clone()
            .or_else(|| self.state.plan.graphs[graph].path.clone());
        find(path).filter(|id| self.state.plan.serving.contains_key(id))
    }

    /// True if the comparison must wait for the options at startup.
    fn check_burst(&mut self, graph: usize, instance: Option<usize>, received: &Received) -> bool {
        let Received::Burst(Some(max_burst)) = received else {
            return false;
        };
        let options = self.options(graph);
        let taken = self.shared.bodies.program.range_bound(max_burst, &options);
        let binding = self.state.plan.bindings[self.state.plan.graphs[graph].binding];
        if let Some(taken) = taken.filter(|taken| *taken <= 0) {
            // SVC-16 item 2: analysis judges one that reads no option.
            self.fail(
                failure(
                    hgl_analyser::codes::local::CHANNEL_RECEIVING,
                    max_burst.at,
                    format!("`max_burst` is more than zero, and this is {taken}"),
                    "SVC-16",
                )
                .with_related(binding.at, "the `bind` that gives its options"),
            );
            return false;
        }
        let Some(instance) = instance else {
            return false;
        };
        let Some(serving) = self.state.plan.serving.get(&instance) else {
            return false;
        };
        let server = self.state.plan.graphs[serving.graph].binding;
        let Some(max_pending) = self
            .written(server)
            .and_then(|bind| bind.max_pending.as_ref())
        else {
            return false;
        };
        let pending = self.shared.bodies.program.range_bound(max_pending, &[]);
        let (Some(taken), Some(pending)) = (taken, pending) else {
            return true;
        };
        if taken > pending {
            let report = failure(
                codes::local::BURST_ABOVE_PENDING,
                max_burst.at,
                format!(
                    "`max_burst` is {taken}, above the `max_pending` of {pending} that {} is \
                         bound with",
                    self.describe(instance)
                ),
                "SVC-16",
            )
            .with_related(max_pending.at, "`max_pending` is written here")
            .with_related(binding.at, "the `bind` of the adaptor that calls it");
            self.fail(report);
        }
        false
    }

    /// The options of the graph at `graph` whose values are known, each
    /// under its local in the adaptor's body: what its `bind` gives, and
    /// the default of each left out (SVC-11 item 4).
    fn options(&self, graph: usize) -> Vec<(LocalId, Rc<Expr>)> {
        let program = self.shared.bodies.program;
        let graph = &self.state.plan.graphs[graph];
        let locals = match graph.body {
            Some(BodyId::Declared((module, declaration))) => {
                match &program.modules[module].bodies[declaration] {
                    Some(body) => &body.locals,
                    None => return Vec::new(),
                }
            }
            Some(BodyId::Instance(made)) => &self.shared.bodies.made.instances()[made].body.locals,
            None => return Vec::new(),
        };
        let written = graph
            .applied
            .as_deref()
            .or_else(|| self.written(graph.binding));
        written.map_or_else(Vec::new, |bind| options(program, bind, locals))
    }
}
