//! What serves each service of a program, decided once for every target:
//! the instances of its interfaces, the adaptors each run binds, and what
//! joins the two (SVC-3, SVC-3b, SVC-11 to SVC-13). Part of lowering.
//!
//! ```text
//! typed bodies --[bodies]-----> Sites: what each body calls
//! a run's binds and its Sites --[admission]--> ServicePlan, or a report
//! ```
//!
//! One numbering of the instances holds for the whole program. A body is
//! written once and used by many runs, so a call in it names an instance
//! by its number ([`Services::named`]), and the [`ServicePlan`] of a run
//! says which adaptor graph serves that number there. A channel call that
//! writes no `path` is the one exception: the graph it stands in says its
//! number, as the graph is composed (SVC-12).
//!
//! A generic binding has one graph for each set of generic arguments in
//! use (SVC-3b item 5), and which are in use depends on what the bodies
//! of the adaptors bound call in their turn. So [`Services::of`] drives
//! the analyser's monomorphisation pass, and answers each round with the
//! instances of adaptors that its runs need. Each round reads the bodies
//! made since the last, and each run's admission goes on from where it
//! waits.
//!
//! A run that fails admission (RUN-2) is reported where it is found, and
//! has no plan.
//!
//! Once admitted, a run is timed: what its graphs depend on ([`flow`])
//! says where a feedback stands and which adaptor is ranked first
//! (SVC-22 to SVC-24, SVC-39 item 4). Where a cycle remains possible, the
//! target checks the selected connections at construction (SVC-39).
//!
//! ```text
//! ServicePlan and Flows --[timing]--> its feedbacks and order, or a report
//! ```
//!
//! [`flow`] stands beside these: which connections reach which in a graph
//! that calls or serves services (SVC-23, SVC-25, SVC-39).

use hgl_analyser::ConstInputs;
use hgl_analyser::ServiceInstances;
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;

use hgl_analyser::hir::{
    Argument, Bind, Callee, Expr, ExprKind, Local, LocalId, Stmt, Value, ValueCategory,
};
use hgl_analyser::monomorphise::{Monomorphised, monomorphise_with};
use hgl_analyser::{
    Argument as GenericArgument, CallableLimits, DeclarationKind, Detail, LocalKind, Parameter,
    Program,
};
use hgl_diagnostics::{Diagnostic, Diagnostics, Location};

use crate::wire::Call;

mod adaptor;
mod admission;
mod beside;
mod bodies;
mod connections;
pub mod flow;
pub(crate) mod ordinary;
mod timing;
mod unmade;

pub use adaptor::{
    AdaptorBody, CalledBody, ChannelInput, ChannelSite, ChannelWiring, ChosenMember, ServedBody,
    ServiceTypes,
};
pub use bodies::{
    AskPath, AskSite, BodyId, ChannelCall, Child, ChildKind, Client, Composed, GraphCall, Id,
    Input, Output, OutputKind, Received, ServiceInstance, Sites,
};
pub use unmade::{Unmade, WhyUnmade};

use crate::calls::{LeftOut, left_out};
use crate::instances::Instances;
use admission::{Admission, Applications, Shared, Told};
use bodies::{Bodies, Table};

/// The services of a program: its instances, what each body calls of
/// them, and the plan of each run that binds or reaches one.
#[derive(Debug, Default)]
pub struct Services {
    /// The instances, by their numbers.
    table: Table,
    /// SVC-3 display names, filled on first use after admission.
    names: OnceLock<Vec<String>>,
    /// What each body that composes a graph calls.
    bodies: BTreeMap<BodyId, Sites>,
    /// By the module's position and the test's, each eval or run of the
    /// test by the place of its expression.
    evals: BTreeMap<(usize, usize), Vec<(Location, ServicePlan)>>,
    /// By the module's position, its application's run statement.
    applications: BTreeMap<usize, ServicePlan>,
    /// The first report of each run that has no plan for it, by where the
    /// run is: it fails admission (RUN-2), or passes and is not written yet
    /// (#2601).
    refused: Vec<(Location, Diagnostic)>,
}

/// What serves the services of one run.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ServicePlan {
    /// The run statement, or the `eval` or `run` expression.
    pub at: Location,
    /// Each `bind` of the run, in the order written, which is the order
    /// its options are evaluated in: once for each run, before the run's
    /// bounds are checked and its entry's arguments evaluated (SVC-11
    /// item 4, UNIT-14, RUN-4).
    pub bindings: Vec<Binding>,
    /// The adaptor graphs, each built and started with the run whether or
    /// not anything calls what it serves (SVC-11 item 10): one for each
    /// binding that gives its generic arguments or has none, in order,
    /// then those of the generic bindings.
    pub graphs: Vec<AdaptorGraph>,
    /// By the number of each instance bound, what serves it.
    pub serving: BTreeMap<usize, Serving>,
    /// Each channel call of each graph, with its instance.
    pub sends: Vec<Send>,
    /// What the call of the run's entry composes.
    pub entry: Sites,
    /// The graphs, by their places in [`ServicePlan::graphs`], each after
    /// those whose `feed`, `subscribe` or `publish` it calls (SVC-22, SVC-39
    /// item 4). A call of a `request` may go against it (SVC-39 item 5).
    /// When possible calls cycle, only certain calls constrain this order.
    /// This is the order to compose them in. An adaptor reads what its
    /// clients send or publish after they do, where [`Served::arrives`] is
    /// [`Delivery::Direct`], whatever its place here: one may both publish
    /// to an adaptor and read a `feed` of it.
    pub order: Vec<usize>,
    /// Check the chosen calls and connections at construction (SVC-39).
    /// Only certain calls constrain the order if the possible calls cycle.
    pub check_wiring: bool,
    /// Composition order including the hosts (MESH-8). Filtering this to
    /// adaptors gives [`ServicePlan::order`].
    pub composition: Vec<Composition>,
    /// One host per group, in the order of [`crate::meshes::MeshRun::groups`].
    pub hosts: Vec<crate::meshes::Group>,
}

/// A graph to compose, by its index in the run's graphs or hosts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Composition {
    /// An adaptor graph.
    Adaptor(usize),
    /// The host of a joined group (MESH-8).
    Host(usize),
}

/// One `bind` of a run (SVC-11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Binding {
    /// Its place in the module's `binds` and `bind_bodies`, where its
    /// options and bounds are ([`Bind`]).
    pub bind: usize,
    /// Where it is written.
    pub at: Location,
    /// The adaptor.
    pub adaptor: Id,
    /// True for a native adaptor, which has no graph of HGL.
    pub native: bool,
    /// True where it leaves its adaptor's generic arguments to each use
    /// (SVC-3b item 4).
    pub generic: bool,
}

/// One graph of an adaptor, or for a native one what the target starts.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct AdaptorGraph {
    /// Its binding, by its place in [`ServicePlan::bindings`].
    pub binding: usize,
    /// Its generic arguments.
    pub generics: Vec<GenericArgument>,
    /// The body it composes. `None` for a native adaptor, and for one that
    /// has no instance and calls no service ([`Unmade`]).
    pub body: Option<BodyId>,
    /// The path it is bound at; `None` for the default instances.
    pub path: Option<String>,
    /// Of a generic binding, the `bind` with [`AdaptorGraph::generics`]
    /// in place: the options its binding evaluates, each as this graph's
    /// parameter takes it. `None` where the binding's own `bind` is that.
    pub applied: Option<Box<Bind>>,
    /// Each interface its adaptor serves, in the order of its `serves`.
    pub serves: Vec<Served>,
    /// SVC-16: the bound instance, if any, for each skipped burst limit
    /// of the adaptor body. These checks create no sends.
    pub burst_checks: Vec<Option<usize>>,
    /// Fallback member inputs by site, each naming a bound instance
    /// without registering a caller (SVC-13, SVC-17).
    pub member_inputs: BTreeMap<usize, usize>,
}

/// One interface of an adaptor graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Served {
    /// The interface.
    pub interface: Id,
    /// The number of its instance.
    pub instance: usize,
    /// True where another binding serves this instance, one written for
    /// its generic arguments (SVC-3b item 6): this graph is built with no
    /// client of it, and what it assigns for it goes nowhere.
    pub displaced: bool,
    /// How what a client sends, a key or a request, or publishes reaches
    /// this graph: fed back where an output of a service that the graph
    /// assigns depends on it (SVC-23, SVC-53).
    /// `None` for a `feed`, which takes nothing, and for a channel, whose
    /// sends are never fed back (SVC-25).
    pub arrives: Option<Delivery>,
    /// Of a `request`, how a response reaches the client: fed back where
    /// this output depends on its own `requests` (SVC-24). `None` for any
    /// other interface, whose clients read in the cycle it is published.
    pub response: Option<Delivery>,
}

/// How one side of a service reaches the other. A target inserts these
/// feedbacks and no other (SVC-24 item 6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Delivery {
    /// In the cycle it is sent or published.
    Direct,
    /// Through a feedback, one smallest step later (TIME-2).
    FedBack,
    /// Follow the connections of the composed adaptor to decide (SVC-23).
    Wiring,
}

/// What serves an instance in a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Serving {
    /// The graph, by its place in [`ServicePlan::graphs`].
    pub graph: usize,
    /// True where a call in the run names the instance. Of a channel with
    /// none, nothing takes what is offered (core's CSVC-39).
    pub called: bool,
}

/// One channel call of an adaptor graph: what it sends to, and takes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Send {
    /// The graph that calls, by its place in [`ServicePlan::graphs`].
    pub graph: usize,
    /// The call, by its place in [`Sites::channels`] of the graph's body.
    pub call: usize,
    /// The number of the channel's instance (SVC-12).
    pub instance: usize,
    /// True where a `max_burst` stands beside a written `max_pending` and
    /// one of the two is known only when the options are evaluated: the
    /// target then compares them as the run starts (SVC-16 item 4).
    pub compared_at_start: bool,
}

impl ServicePlan {
    /// The host that answers an outside ask of `mesh` (MESH-8).
    pub fn host(&self, mesh: Id) -> Option<usize> {
        self.hosts
            .iter()
            .position(|group| group.meshes.contains(&mesh))
    }

    /// The service end of a client's connections, including its feedbacks.
    pub fn provider(&self, instance: usize) -> Option<&Served> {
        let graph = self.serving.get(&instance)?.graph;
        self.graphs[graph]
            .serves
            .iter()
            .find(|served| served.instance == instance)
    }

    /// The number of the instance of `interface` that the graph at `graph`
    /// serves: that of `quotes.keys` and `wire.send`, and of what is
    /// assigned to `wire.status` (SVC-9, SVC-49 item 8).
    pub fn served_in(&self, graph: usize, interface: Id) -> Option<usize> {
        let mut served = self.graphs[graph].serves.iter();
        let served = served.find(|served| served.interface == interface)?;
        Some(served.instance)
    }

    /// The number of the instance of the channel `interface` that the graph
    /// at `graph` calls, of which it reads `wire.status` and `wire.error`
    /// (SVC-17, SVC-33). An adaptor may serve the channel at one path and
    /// call it at another (SVC-49 item 8), so it is not
    /// [`ServicePlan::served_in`]'s.
    pub fn called_in(&self, graph: usize, interface: Id, services: &Services) -> Option<usize> {
        let sent = self.sends.iter().filter(|send| send.graph == graph);
        let mut called = sent.map(|send| send.instance);
        called.find(|&instance| services.instances()[instance].interface == interface)
    }
}

/// One run of a program, for its admission.
struct Run<'a> {
    module: usize,
    /// The test it is in; `None` for the application's.
    test: Option<usize>,
    at: Location,
    /// The call of its entry.
    call: &'a Expr,
    /// True for `run`, false for `eval` (RUN-3).
    real_time: bool,
}

/// What one run composes from ([`Services::roots`]).
pub(crate) struct Root {
    /// Its module.
    pub(crate) module: usize,
    /// The test it is in; `None` for the application's.
    pub(crate) test: Option<usize>,
    /// The run statement, or the `eval` or `run` expression.
    pub(crate) at: Location,
    /// What the call of its entry composes.
    pub(crate) entry: Sites,
    /// The graphs of the adaptors it binds.
    pub(crate) adaptors: Vec<BodyId>,
    /// An adaptor of it is not among them: the run failed admission, or the
    /// adaptor has no instance.
    pub(crate) unknown: bool,
}

/// Each run of `program`: each eval and run of its tests, then its
/// applications' run statements, by module.
fn runs(program: &Program) -> Vec<Run<'_>> {
    let mut found: Vec<Run<'_>> = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (test, body) in unit.test_bodies.iter().enumerate() {
            let Some(body) = body else { continue };
            let mut evals: Vec<Run<'_>> = Vec::new();
            hgl_analyser::hir::walk_statement_nodes(&body.statements, &mut |node| {
                if let hgl_analyser::hir::Node::Expression(value) = node
                    && let ExprKind::Eval {
                        call, real_time, ..
                    } = &value.kind
                    && !evals.iter().any(|run| run.at == value.at)
                {
                    evals.push(Run {
                        module,
                        test: Some(test),
                        at: value.at,
                        call,
                        real_time: *real_time,
                    });
                }
            });
            found.extend(evals);
        }
        if let Some(run) = &unit.run_body {
            found.push(Run {
                module,
                test: None,
                at: run.at,
                call: &run.call,
                real_time: run.real_time,
            });
        }
    }
    found
}

impl Services {
    /// True where `program` declares an interface or a mesh, or binds an
    /// adaptor: where what each body calls is read. A mesh is no service, and
    /// its asks are among what is read ([`Sites::asks`]).
    pub(crate) fn declared(program: &Program) -> bool {
        program.modules.iter().any(|unit| {
            let mut kinds = unit.declarations.iter().map(|one| one.kind);
            !unit.binds.is_empty()
                || kinds.any(|kind| kind.interface().is_some() || kind == DeclarationKind::Mesh)
        })
    }

    /// Each run of `program`, with what its entry composes and the graphs of
    /// the adaptors that it binds, before [`Services::time`].
    pub(crate) fn roots(&mut self, program: &Program, made: &Monomorphised) -> Vec<Root> {
        let bodies = Bodies { program, made };
        runs(program)
            .into_iter()
            .map(|run| {
                let entry = bodies.entry(run.call, &mut self.table, &self.bodies);
                let plan = match run.test {
                    Some(test) => self.eval(run.module, test, run.at),
                    None => self.application(run.module),
                };
                // A run that has something to admit and no plan is refused.
                let binds = &program.modules[run.module].binds;
                let refused = plan.is_none()
                    && (binds.iter().any(|bind| bind.test == run.test) || !entry.reaches_nothing());
                let unmade = plan.is_some_and(|plan| {
                    let mut graphs = plan.graphs.iter();
                    graphs.any(|graph| graph.body.is_none() && !plan.bindings[graph.binding].native)
                });
                let graphs = plan.into_iter().flat_map(|plan| &plan.graphs);
                Root {
                    module: run.module,
                    test: run.test,
                    at: run.at,
                    entry,
                    adaptors: graphs.filter_map(|graph| graph.body).collect(),
                    unknown: refused || unmade,
                }
            })
            .collect()
    }

    /// Makes the instances that `program` asks for under a target's
    /// `limits`, those of the adaptors its generic bindings are used for
    /// among them, and plans each run. What a run's admission fails on is
    /// put in `diagnostics` (RUN-2), as what the pass itself rejects is.
    pub(crate) fn of(
        program: &Program,
        limits: CallableLimits,
        diagnostics: &mut Diagnostics,
    ) -> (Monomorphised, Services) {
        if !Services::declared(program) {
            let made = hgl_analyser::monomorphise(program, limits, diagnostics);
            return (made, Services::default());
        }
        let mut services = Services::default();
        let mut runs: Vec<_> = runs(program)
            .into_iter()
            .map(|run| (run, None::<Admission>))
            .collect();
        // What each use of a generic binding makes of it is read once, and
        // asks for its instance once.
        let mut applications = Applications::default();
        let mut asked = HashSet::new();
        let mut read = 0;
        let mut more = |made: &Monomorphised| {
            let bodies = Bodies { program, made };
            bodies.sites(read, &mut services.table, &mut services.bodies);
            read = made.instances().len();
            let mut wanted = Vec::new();
            for (run, admission) in &mut runs {
                let mut shared = Shared {
                    bodies,
                    table: &mut services.table,
                    sites: &services.bodies,
                    applications: &mut applications,
                    asked: &mut asked,
                    wanted: &mut wanted,
                };
                let admission = admission.get_or_insert_with(|| Admission::of(run, &mut shared));
                admission.go_on(run, &mut shared);
            }
            wanted
        };
        let made = monomorphise_with(program, limits, &mut more, diagnostics);
        let mut told = Told::of(diagnostics);
        for (run, admission) in runs {
            let Some(admission) = admission else { continue };
            let plan = match admission.end(&mut told) {
                Ok(Some(plan)) => plan,
                Ok(None) => continue,
                Err(report) => {
                    let refused = report.map(|report| (run.at, *report));
                    services.refused.extend(refused);
                    continue;
                }
            };
            match run.test {
                Some(test) => {
                    let plans = services.evals.entry((run.module, test)).or_default();
                    plans.push((run.at, plan));
                }
                None => {
                    services.applications.insert(run.module, plan);
                }
            }
        }
        (made, services)
    }

    /// Times each plan and leaves uncertain decisions to construction.
    /// Reports and removes runs with a known forbidden cycle (SVC-39).
    /// The `instances` are those the plans were made with.
    pub(crate) fn time(
        &mut self,
        program: &Program,
        instances: &Instances,
        meshes: &crate::meshes::Meshes,
        diagnostics: &mut Diagnostics,
    ) {
        timing::settle(self, program, instances, meshes, diagnostics);
    }

    /// Why the run at `at` has no plan: it fails admission (RUN-2, SVC-11),
    /// or is not written yet. A target does not write it, and gives this
    /// report for it. `None` for any other run.
    pub fn refused(&self, at: Location) -> Option<&Diagnostic> {
        let mut refused = self.refused.iter();
        refused.find(|(run, _)| *run == at).map(|(_, why)| why)
    }

    /// True where the program has no service: nothing here says anything.
    pub fn is_empty(&self) -> bool {
        self.table.all.is_empty() && self.evals.is_empty() && self.applications.is_empty()
    }

    /// The instances, each at its number.
    pub fn instances(&self) -> &[ServiceInstance] {
        &self.table.all
    }

    /// The number of the instance that a call of `callee` with `arguments`
    /// names: in a body or an entry's call, or `callee` given as a
    /// function, with no arguments then (SVC-3a). `None` where it is no
    /// interface, where its `path` is not known ([`Sites::unread`]), which
    /// no run with a plan reaches, and for a channel call that writes no `path`, whose
    /// graph says it ([`ServicePlan::sends`], SVC-12).
    pub fn named(
        &self,
        program: &Program,
        callee: &Callee,
        arguments: &[Argument],
    ) -> Option<usize> {
        bodies::named(program, &self.table, callee, arguments)
    }

    /// The number of the instance that `call`, a call of a service in a
    /// lowered graph, names, as [`Services::named`] gives it.
    pub fn called(&self, program: &Program, call: &Call) -> Option<usize> {
        bodies::called(program, &self.table, &call.callee, call.path.as_deref())
    }

    /// The types of the instance `number`. `None` where analysis read no such
    /// interface.
    pub fn types(&self, program: &Program, number: usize) -> Option<ServiceTypes> {
        let instance = &self.table.all[number];
        ServiceTypes::of(
            program,
            instance.interface,
            &instance.generics,
            &instance.type_packs,
        )
    }

    /// The name of the instance `number`, which no other has: its module,
    /// its interface with its generic arguments, and its path (SVC-3).
    pub fn name(&self, program: &Program, number: usize) -> String {
        let names = self.names.get_or_init(|| {
            // Number order decides which of two identically written types
            // keeps the unsuffixed name, regardless of emission order.
            let mut seen = HashSet::new();
            let mut names = Vec::with_capacity(self.table.all.len());
            for (index, instance) in self.table.all.iter().enumerate() {
                crate::work::note(crate::work::Work::InstanceName);
                let name = program.instance_text(
                    instance.interface,
                    &instance.generics,
                    &instance.type_packs,
                );
                let module = &program.modules[instance.interface.0].path;
                let mut text = format!("{module}::{name}");
                if let Some(path) = &instance.path {
                    text.push_str(&format!(" at {path:?}"));
                }
                if !seen.insert(text.clone()) {
                    text.push_str(&format!(" #{index}"));
                }
                names.push(text);
            }
            names
        });
        names[number].clone()
    }

    /// The generic arguments of the adaptor whose graph composes `body`:
    /// none where it has no generic parameter, or no run binds it.
    pub fn adaptor_generics(&self, body: BodyId) -> &[GenericArgument] {
        self.plans()
            .flat_map(|(_, _, plan)| &plan.graphs)
            .find(|graph| graph.body == Some(body))
            .map_or(&[], |graph| &graph.generics)
    }

    /// The `bind` of `binding`, one of a run of `module`, as written.
    pub fn bind<'p>(
        &self,
        program: &'p Program,
        module: usize,
        binding: &Binding,
    ) -> Option<&'p Bind> {
        bind_of(program, module, binding.bind)
    }

    /// What `body` calls of services. `None` where it composes no graph.
    pub fn sites(&self, body: BodyId) -> Option<&Sites> {
        self.bodies.get(&body)
    }

    /// SVC-13, GEN-39e.7: the clients in the possible children of one
    /// switch. Ordinary reachability stops at a program-specific choice.
    pub fn dispatch_clients(
        &self,
        program: &Program,
        view: crate::wire::ProgramId,
        mut pending: Vec<BodyId>,
    ) -> std::collections::BTreeSet<usize> {
        let mut seen = HashSet::new();
        let mut clients = std::collections::BTreeSet::new();
        while let Some(body) = pending.pop() {
            if !seen.insert(body) {
                continue;
            }
            let Some(sites) = self.sites(body) else {
                continue;
            };
            clients.extend(&sites.reaches);
            pending.extend(sites.calls.iter().map(|call| call.body));
            for (_, _, chosen, _) in &sites.dispatched {
                if let Some(targets) = crate::meshes::choices(program, view, chosen) {
                    pending.extend(targets.into_iter().filter_map(|(_, body)| body));
                }
            }
        }
        clients
    }

    /// SVC-13, GEN-39e.7: the clients that stand, at any depth, in the children of
    /// `sites` that `made` takes, by their places in [`Sites::children`]. Those of
    /// the implementations that `view` chooses in them are among them, which
    /// [`Child::reaches`] leaves out.
    pub fn child_clients(
        &self,
        program: &Program,
        view: crate::wire::ProgramId,
        sites: &Sites,
        made: impl Fn(usize) -> bool,
    ) -> std::collections::BTreeSet<usize> {
        let within = |child: Option<usize>| {
            std::iter::successors(child, |&child| sites.children[child].parent).any(&made)
        };
        let calls = sites.calls.iter().filter(|call| within(call.child));
        let mut bodies: Vec<_> = calls.map(|call| call.body).collect();
        for (_, _, chosen, child) in &sites.dispatched {
            if within(*child)
                && let Some(targets) = crate::meshes::choices(program, view, chosen)
            {
                bodies.extend(targets.into_iter().filter_map(|(_, body)| body));
            }
        }
        self.dispatch_clients(program, view, bodies)
    }

    /// Each body that composes a graph, with what it calls.
    pub fn bodies(&self) -> impl Iterator<Item = (BodyId, &Sites)> {
        self.bodies.iter().map(|(&body, sites)| (body, sites))
    }

    /// The plan of the eval or run written at `at` in test `test` of
    /// `module`. `None` where it binds and reaches no service, and where
    /// it fails admission, which is reported.
    pub fn eval(&self, module: usize, test: usize, at: Location) -> Option<&ServicePlan> {
        self.evals
            .get(&(module, test))?
            .iter()
            .find(|(written, _)| *written == at)
            .map(|(_, plan)| plan)
    }

    /// The plan of the application `module`, as [`Services::eval`] gives
    /// one.
    pub fn application(&self, module: usize) -> Option<&ServicePlan> {
        self.applications.get(&module)
    }

    /// Each plan with its module and its test, those of the tests first.
    pub fn plans(&self) -> impl Iterator<Item = (usize, Option<usize>, &ServicePlan)> {
        let evals = self.evals.iter().flat_map(|(&(module, test), plans)| {
            plans
                .iter()
                .map(move |(_, plan)| (module, Some(test), plan))
        });
        let applications = self.applications.iter();
        evals.chain(applications.map(|(&module, plan)| (module, None, plan)))
    }
}

/// The `bind` at `position` of the binds of `module`, typed.
fn bind_of(program: &Program, module: usize, position: usize) -> Option<&Bind> {
    let body = program.modules[module]
        .bind_bodies
        .get(position)?
        .as_ref()?;
    body.statements
        .iter()
        .find_map(|statement| match statement {
            Stmt::Bind(bind) => Some(&**bind),
            _ => None,
        })
}

/// The options of the adaptor that `bind` binds whose values are known,
/// each under its local among the `locals` of the adaptor's body: what
/// `bind` gives, and the default of each left out (SVC-11 item 4).
fn options(program: &Program, bind: &Bind, locals: &[Local]) -> Vec<(LocalId, Rc<Expr>)> {
    let (module, declaration) = bind.adaptor;
    let ExprKind::Call {
        callee, arguments, ..
    } = &bind.call.kind
    else {
        return Vec::new();
    };
    let Some(Detail::Callable(signature)) = program.modules[module].details.get(declaration) else {
        return Vec::new();
    };
    let mut known = Vec::new();
    for (place, parameter) in signature.parameters.iter().enumerate() {
        let local = locals
            .iter()
            .position(|local| local.kind == LocalKind::Parameter && local.at == parameter.at);
        let given = arguments
            .iter()
            .find(|argument| argument.parameter == Some(place))
            .map(|argument| argument.value.clone());
        let value = given.or_else(|| match left_out(program, callee, place, parameter)? {
            LeftOut::Default(default) => Some((*default).clone()),
            LeftOut::Null => Some(omitted_null(parameter)),
        });
        let (Some(local), Some(mut value)) = (local, value) else {
            continue;
        };
        if let Some(count) = program.range_bound(&value, &[]) {
            value.kind = ExprKind::Literal(Value::Int(count));
        }
        // A local of the `bind`'s own is none of the adaptor's.
        if !reads_local(&value) {
            known.push((local, Rc::new(value)));
        }
    }
    known
}

/// The implicit value of an omitted nullable input or option (UNIT-8, GEN-6g).
fn omitted_null(parameter: &Parameter) -> Expr {
    Expr {
        kind: ExprKind::Literal(Value::Null),
        ty: parameter.ty.omission_removed().clone(),
        at: parameter.at,
        category: ValueCategory::Value,
        widened: false,
    }
}

/// The instance that `call` names. `None` for a call of a channel that
/// writes no path where the default instance has no number: its graph says
/// which it is ([`ServicePlan::sends`]), and is asked first.
fn instance_of(program: &Program, table: &Table, call: &flow::ServiceCall) -> Option<usize> {
    let arguments = (&call.generics[..], &call.type_packs[..]);
    table.find(program, call.interface, arguments, call.path.clone())
}

/// An instance as a report names it: `` `quotes` at "venue.b" ``.
fn short(program: &Program, instance: &ServiceInstance) -> String {
    let name = program.instance_text(instance.interface, &instance.generics, &instance.type_packs);
    match &instance.path {
        Some(path) => format!("`{name}` at {path:?}"),
        None => format!("`{name}`"),
    }
}

/// True where `value` reads a local of the body it stands in.
fn reads_local(value: &Expr) -> bool {
    let mut found = false;
    value.walk(&mut |part| {
        found |= matches!(part.kind, ExprKind::Local(_) | ExprKind::Narrowed(_));
    });
    found
}
