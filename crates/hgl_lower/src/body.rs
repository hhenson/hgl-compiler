//! The body of each graph, lowered whole (#1657): a declaration's, an
//! instance's, an adaptor's and an anonymous function's.
//!
//! A target prints what stands here and asks nothing at a place. [`Graphs`]
//! holds the graphs with a name of their own, for
//! [`Lowered`](crate::Lowered); an anonymous function's hangs on the one
//! call that is made of it ([`Call::graph`](crate::wire::Call::graph)).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use hgl_analyser::hir::{Body, ValueCategory};
use hgl_analyser::{Constant, DeclarationKind, Detail, LocalKind, Phase, Program, Signature};

use crate::each::expand_returning_loops;
use crate::instances::Instances;
use crate::selection::{Captures, Graph, Output, Site, Unwritten};
use crate::services::{AdaptorBody, BodyId, Services};
use crate::sinks::Sinks;
use crate::statement;
use crate::wire::ProgramId;
use crate::wire::readers::{Collector, take_floats};

/// A graph's body, whole, or the expansion limit exceeded (CTRL-5, CTRL-14),
/// which a target reports where it writes the graph.
pub type Lowering = Result<GraphBody, Unwritten>;

/// CTRL-5, FN-16: keep the expansion of each returning loop available to
/// reference analysis, which starts at the original declaration or call.
#[derive(Default)]
pub(crate) struct Expansions {
    // GEN-2: several instances can have the same source location. Compare
    // their typed bodies too, including copies of anonymous functions.
    bodies: HashMap<Option<hgl_diagnostics::Location>, Vec<(WrittenBody, Rc<Body>)>>,
}

/// GEN-13, UNIT-13: a placed NaN must match its copy, while positive
/// and negative zero must select distinct expansions.
#[derive(PartialEq)]
struct WrittenBody {
    shape: Body,
    floats: Vec<Constant>,
}

impl WrittenBody {
    fn of(written: &Body) -> Self {
        let mut shape = written.clone();
        let mut floats = Vec::new();
        take_floats(&mut shape.statements, &mut floats);
        Self { shape, floats }
    }
}

impl Expansions {
    fn record(&mut self, written: &Body, expanded: Body) -> Rc<Body> {
        let first = written.locals.first().map(|first| first.at);
        let bodies = self.bodies.entry(first).or_default();
        let key = WrittenBody::of(written);
        if let Some((_, body)) = bodies.iter().find(|(original, _)| *original == key) {
            return Rc::clone(body);
        }
        let body = Rc::new(expanded);
        bodies.push((key, Rc::clone(&body)));
        body
    }

    /// The body that selection lowering used, with pass-local bindings.
    pub(crate) fn get<'a>(&'a self, written: &'a Body) -> &'a Body {
        let first = written.locals.first().map(|first| first.at);
        let Some(bodies) = self.bodies.get(&first) else {
            return written;
        };
        // Only copy the query for a candidate with float literals,
        // and reuse that key across instances at this location.
        let mut key = None;
        bodies
            .iter()
            .find(|(original, _)| {
                if original.floats.is_empty() {
                    &original.shape == written
                } else {
                    original == key.get_or_insert_with(|| WrittenBody::of(written))
                }
            })
            .map_or(written, |(_, expanded)| expanded.as_ref())
    }
}

/// A graph's body, whole. The root's captures are its parameters: temporal
/// ones `inputs`, `const` ones `configured`.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct GraphBody {
    /// The typed body with the passes of its returning loops written out, and
    /// with a `let` for each returning argument that is held, which have locals
    /// of their own (CTRL-5, CTRL-15, FN-3). `None` where it has neither: `graph` then names the locals of the body as analysed.
    pub expanded: Option<Rc<Body>>,
    /// The graph.
    pub graph: Graph,
    /// FN-3, RED-2: fixed reduction steps belong to this composition.
    pub reduction: bool,
}

impl GraphBody {
    /// Lowers `body`, that of a graph of `signature`, with at most `passes`
    /// passes written out for its returning loops (CTRL-5).
    pub(crate) fn of(
        program: &Program,
        instances: &Instances,
        readers: &Collector,
        (signature, body): (&Signature, &Body),
        passes: usize,
    ) -> Lowering {
        let selected = if Services::declared(program) {
            let mut selected = body.clone();
            crate::services::ordinary::select(program, &mut selected).then_some(selected)
        } else {
            None
        };
        let expanded = expand_returning_loops(program, selected.as_ref().unwrap_or(body), passes)?;
        crate::each::check_continuations(program, &expanded, passes)?;

        let locals = &expanded.locals;
        let statements = &expanded.statements;
        let temporal = |local: usize| {
            let parameter = signature.parameters.get(local);
            parameter.is_some_and(|parameter| !parameter.constant)
        };
        let bound: Vec<usize> = (0..locals.len())
            .filter(|&local| locals[local].kind == LocalKind::Parameter)
            .collect();
        let site = Site {
            program,
            instances,
            locals,
            statements,
            hoisted: &[],
            bound: &bound,
            is_connection: &|local| {
                temporal(local) || locals[local].category == ValueCategory::Connection
            },
            readers,
            unrolled: false,
            result: signature.result.as_ref(),
            passes,
        };
        let (written, _) = statement::run(&site, statements, false);
        let (inputs, configured) = bound.iter().copied().partition(|&local| temporal(local));
        let graph = Graph {
            captures: Rc::new(Captures {
                inputs,
                configured,
                stores: Vec::new(),
            }),
            body: written,
            gives: signature
                .result
                .iter()
                .cloned()
                .map(Output::Returned)
                .collect(),
            holds_sink: false,
            holds_sink_in: Vec::new(),
        };
        crate::check::debug_graph(&graph, &site);
        Ok(Self {
            expanded: match expanded {
                Cow::Borrowed(expanded) => selected.as_ref().map(|_| Rc::new(expanded.clone())),
                Cow::Owned(expanded) => {
                    Some(instances.expansions.borrow_mut().record(body, expanded))
                }
            },
            graph,
            reduction: false,
        })
    }

    /// The typed body whose locals the graph names, of `written`, the body
    /// it was lowered from.
    pub fn body<'b>(&'b self, written: &'b Body) -> &'b Body {
        self.expanded.as_deref().unwrap_or(written)
    }
}

/// The graph of each declaration, instance and adaptor with an HGL body.
#[derive(Default)]
pub struct Graphs {
    bodies: BTreeMap<BodyId, Lowering>,
    /// Each adaptor's typed body as a graph, which `bodies` lowers (SVC-10).
    adaptors: BTreeMap<BodyId, AdaptorBody>,
    /// Graph instances that hold a sink (FN-3).
    sinks: Sinks,
    dispatch: BTreeMap<BodyId, BTreeSet<ProgramId>>,
}

impl Graphs {
    /// Lowers each body of `program` that composes a graph.
    pub(crate) fn of(
        program: &Program,
        instances: &Instances,
        readers: &Collector,
        services: &Services,
        passes: usize,
    ) -> Self {
        let mut graphs = Self::default();
        for id in composed(program, instances) {
            let Some((declared, signature, body)) = written(program, instances, id) else {
                continue;
            };
            let lower = |typed| GraphBody::of(program, instances, readers, typed, passes);
            let (module, declaration) = declared;
            let kind = &program.modules[module].declarations[declaration].kind;
            let mut lowered = if matches!(kind, DeclarationKind::Adaptor) {
                let generics = services.adaptor_generics(id);
                let typed = (signature, body);
                let adaptor = services
                    .sites(id)
                    .and_then(|sites| AdaptorBody::of(program, declared, generics, typed, sites));
                let Some(adaptor) = adaptor else { continue };
                let lowered = lower((&adaptor.signature, &adaptor.body));
                graphs.adaptors.insert(id, adaptor);
                lowered
            } else {
                lower((signature, body))
            };
            // MAP-7, MAP-10: the fixed candidates in core implement the
            // callback with one top-level comprehension or statement loop.
            // Mark that pass only, never the body of the supplied function.
            if program.core() == Some(module)
                && matches!(kind, DeclarationKind::Implementation(..))
                && let Ok(body) = &mut lowered
            {
                let name = &program.modules[module].declarations[declaration].name;
                body.reduction = name == "reduce";
                if name == "map" {
                    for statement in &mut body.graph.body {
                        for step in &mut statement.steps {
                            if let crate::selection::Step::Each(each) = step {
                                each.map_position = true;
                            }
                        }
                    }
                }
            }
            graphs.bodies.insert(id, lowered);
        }
        graphs.dispatch = crate::rounds::mark(program, instances, &mut graphs.bodies);
        graphs.sinks = crate::sinks::compute(program, instances, &mut graphs.bodies);
        graphs
    }

    /// ERR-10: report graph call statements with no effect.
    pub(crate) fn warn_dropped_calls(
        &mut self,
        program: &Program,
        instances: &Instances,
        runs: &mut crate::runs::Runs,
        diagnostics: &mut hgl_diagnostics::Diagnostics,
    ) {
        crate::sinks::warn(
            program,
            instances,
            &mut self.bodies,
            &self.sinks,
            runs,
            diagnostics,
        );
    }

    /// FN-3: true where the graph instance `body` holds a sink — calls a node
    /// with no result, makes a call that sends to a service or an adaptor, or
    /// holds a child or calls a graph for which this holds.
    pub fn holds_sink(&self, body: BodyId) -> bool {
        self.sinks.always(body)
    }

    /// GEN-39e: [`Self::holds_sink`] where `program` wires the graph, with
    /// what its dispatch calls can choose there.
    pub fn holds_sink_in(&self, body: BodyId, program: ProgramId) -> bool {
        self.sinks.in_program(body, program)
    }

    /// Propagates [`Self::holds_sink`] onto child and anonymous graphs inside
    /// `runs` (FN-3).
    pub(crate) fn mark_runs(
        &self,
        program: &Program,
        instances: &Instances,
        runs: &mut crate::runs::Runs,
    ) {
        crate::sinks::mark_runs(program, instances, &self.sinks, runs);
    }

    /// GEN-39e.7: programs that supply a dispatch plan here or in a callee.
    /// No entry means the graph can be wired independently of a program.
    pub fn dispatch_programs(&self, body: BodyId) -> Option<&BTreeSet<ProgramId>> {
        self.dispatch.get(&body)
    }

    /// The graph of `body`. `None` where it composes none, where analysis
    /// read no body, and for an instance that takes a pack whole.
    pub fn body(&self, body: BodyId) -> Option<&Lowering> {
        self.bodies.get(&body)
    }

    /// The typed body of the adaptor `body` as a graph (SVC-10, SVC-12).
    pub fn adaptor(&self, body: BodyId) -> Option<&AdaptorBody> {
        self.adaptors.get(&body)
    }

    /// The declaration of the graph `id`, its signature, and the typed body it
    /// is lowered from: an adaptor's as a graph.
    pub(crate) fn typed<'a>(
        &'a self,
        program: &'a Program,
        instances: &'a Instances,
        id: BodyId,
    ) -> Option<Typed<'a>> {
        let (declared, signature, body) = written(program, instances, id)?;
        Some(match self.adaptor(id) {
            Some(adaptor) => (declared, &adaptor.signature, &adaptor.body),
            None => (declared, signature, body),
        })
    }

    /// Each graph, by declaration and then by instance.
    pub fn bodies(&self) -> impl Iterator<Item = (BodyId, &Lowering)> {
        self.bodies.iter().map(|(&body, lowered)| (body, lowered))
    }
}

/// A declaration, by its module and its place there, with the signature and
/// the typed body of it or of an instance.
type Typed<'a> = ((usize, usize), &'a Signature, &'a Body);

/// Each body that composes a graph: those written once, then those of the
/// instances (GEN-2).
fn composed(program: &Program, instances: &Instances) -> Vec<BodyId> {
    let graph = |(module, declaration): (usize, usize)| {
        let phases = &program.modules[module].phases;
        phases.get(declaration).copied().flatten() == Some(Phase::Graph)
    };
    let mut found = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for declaration in 0..unit.bodies.len() {
            let id = (module, declaration);
            if graph(id) && !instances.instanced(program, module, declaration) {
                found.push(BodyId::Declared(id));
            }
        }
    }
    let made = (0..).map_while(|position| instances.at(position));
    let made = made.filter(|instance| graph(instance.key().declaration));
    found.extend(made.map(|instance| BodyId::Instance(instance.position())));
    found
}

/// What `id` names, as analysed.
fn written<'a>(program: &'a Program, instances: &'a Instances, id: BodyId) -> Option<Typed<'a>> {
    match id {
        BodyId::Instance(position) => {
            let made = instances.at(position)?;
            let whole = (made.key().declaration, &made.signature, &made.body);
            made.pack_use.is_none().then_some(whole)
        }
        BodyId::Declared((module, declaration)) => {
            let unit = &program.modules[module];
            let Detail::Callable(signature) = unit.details.get(declaration)? else {
                return None;
            };
            let body = unit.bodies.get(declaration)?.as_ref()?;
            Some(((module, declaration), signature, body))
        }
    }
}
