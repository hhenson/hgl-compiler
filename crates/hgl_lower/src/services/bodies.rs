//! What each body calls of services: its clients, the graphs it composes,
//! and the temporal children both stand in. Part of [`super`].
//!
//! ```text
//! an instance or a graph's body --[Bodies::of]--> Sites
//! ```
//!
//! A target composes a child of a temporal `if`, a `switch`, a `map`, a
//! `capture` or a `reduce` while the run is under way (CTRL-2), and cannot
//! find out then what its body calls. So a [`Child`] lists the instances
//! whose clients stand in it at any depth.
//!
//! What follows an `if` over a connection that may return is composed in
//! that `if`'s child, as [`crate::graphs::continued`] has it (CTRL-14), so
//! a client there stands in the child too.

use hgl_analyser::ConstInputs;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use hgl_analyser::hir::{
    Argument, Body, Callee, Expr, ExprKind, Node, ReceivingForm, ServiceMember, Stmt,
    TypePackArgument, walk_block_nodes_if,
};
use hgl_analyser::monomorphise::{Chosen, Missing, Monomorphised};
use hgl_analyser::{
    Argument as GenericArgument, CHANNEL_RESET, DeclarationKind, Detail, INTERFACE_PATH,
    InstanceInputs, InstanceKey, InterfaceKind, Phase, Program,
};
use hgl_diagnostics::Location;

use crate::calls::{keyed_map_call, ordered_list_reduction};
use crate::graphs::{argument_arms, nested_return, returning_temporal_if, switch_returns};

use super::unmade::{Searched, Unmade, Use};
use crate::work::{Work, note};

/// A declaration: its module and its place there.
pub type Id = (usize, usize);

/// A body that composes a graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BodyId {
    /// The body of a declaration that is written once.
    Declared(Id),
    /// The body of an instance, by its position in
    /// [`Instances`](crate::instances::Instances::at).
    Instance(usize),
}

/// One instance of an interface (SVC-3): the interface, its generic
/// arguments (SVC-3b item 2), and its path.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ServiceInstance {
    /// The interface.
    pub interface: Id,
    /// Its kind.
    pub kind: InterfaceKind,
    /// Its generic arguments, as a call has them.
    pub generics: Vec<GenericArgument>,
    /// The types of its type pack, as a call has them.
    pub type_packs: Vec<TypePackArgument>,
    /// Its path; `None` for the default instance.
    pub path: Option<String>,
}

/// The instances of a program, in one numbering: a body is written once
/// and used by many runs, so its call holds the number of an instance,
/// and each run says what serves that number.
#[derive(Debug, Default)]
pub(super) struct Table {
    /// Each instance, by its number.
    pub(super) all: Vec<ServiceInstance>,
    /// The number of each, by what it is.
    by_key: HashMap<(InstanceKey, Option<String>), usize>,
    /// The declarations searched for a call of any.
    searched: Searched,
}

impl Table {
    /// The number of an instance, given one where it has none yet.
    pub(super) fn number(
        &mut self,
        program: &Program,
        interface: Id,
        (generics, type_packs): (&[GenericArgument], &[TypePackArgument]),
        path: Option<String>,
    ) -> Option<usize> {
        let kind = program.modules[interface.0].declarations[interface.1]
            .kind
            .interface()?;
        let key = key(program, interface, (generics, type_packs));
        let next = self.all.len();
        let number = *self.by_key.entry((key, path.clone())).or_insert(next);
        if number == next {
            self.all.push(ServiceInstance {
                interface,
                kind,
                generics: generics.to_vec(),
                type_packs: type_packs.to_vec(),
                path,
            });
        }
        Some(number)
    }

    /// The number of an instance that has one.
    pub(super) fn find(
        &self,
        program: &Program,
        interface: Id,
        arguments: (&[GenericArgument], &[TypePackArgument]),
        path: Option<String>,
    ) -> Option<usize> {
        self.by_key
            .get(&(key(program, interface, arguments), path))
            .copied()
    }
}

/// What tells an interface or an adaptor with its generic arguments from
/// another.
pub(super) fn key(
    program: &Program,
    declaration: Id,
    (generics, type_packs): (&[GenericArgument], &[TypePackArgument]),
) -> InstanceKey {
    let inputs = InstanceInputs {
        type_packs,
        ..InstanceInputs::default()
    };
    program.instance_key(declaration, generics, &[], inputs)
}

/// The path a call of an interface or a `bind` writes (SVC-3 item 2).
/// Analysis has rejected one that is no constant. It takes one whose value
/// it does not work out, as UNIT-13 has it.
pub(super) enum Path<'e> {
    /// It writes none.
    None,
    /// It writes this text.
    Text(String),
    /// It writes this constant, whose text is not known here.
    Unread(&'e Expr),
}

impl<'e> Path<'e> {
    /// Reads the `path` option as `written`.
    pub(super) fn of(program: &Program, written: Option<&'e Expr>) -> Self {
        match written {
            None => Path::None,
            Some(value) => program
                .constant_text(value)
                .map_or(Path::Unread(value), Path::Text),
        }
    }

    /// The path of an instance, `None` for the default one; or the
    /// constant that is not known.
    pub(super) fn known(self) -> Result<Option<String>, &'e Expr> {
        match self {
            Path::None => Ok(None),
            Path::Text(text) => Ok(Some(text)),
            Path::Unread(value) => Err(value),
        }
    }
}

/// What a call of an interface names: the interface and the options that
/// say which instance and how.
pub(super) struct Named<'e> {
    interface: Id,
    kind: InterfaceKind,
    arguments: (&'e [GenericArgument], &'e [TypePackArgument]),
    /// The path it writes.
    pub(super) path: Path<'e>,
    timeout: Option<&'e Expr>,
    reset: Option<&'e Expr>,
}

impl<'e> Named<'e> {
    /// What `callee` called with `arguments` names; `None` where it is no
    /// interface. One given as a function has its options with it (SVC-3a
    /// item 3).
    pub(super) fn of(
        program: &Program,
        callee: &'e Callee,
        arguments: &'e [Argument],
    ) -> Option<Self> {
        let interface = callee.declaration()?;
        let unit = &program.modules[interface.0];
        let kind = unit.declarations[interface.1].kind.interface()?;
        let Detail::Callable(signature) = unit.details.get(interface.1)? else {
            return None;
        };
        let given = |name: &str| {
            arguments.iter().find_map(|argument| {
                let parameter = signature.parameters.get(argument.parameter?)?;
                (parameter.configuration && parameter.name == name).then_some(&argument.value)
            })
        };
        let options = callee.service_options();
        let path = given(INTERFACE_PATH).or(options.and_then(|options| options.path.as_ref()));
        // A `request` has no other option but `path`, and a channel has
        // `reset` (SVC-7, SVC-47).
        let timeout = (kind == InterfaceKind::Request)
            .then(|| given("timeout").or(options.and_then(|options| options.timeout.as_ref())))
            .flatten();
        Some(Named {
            interface,
            kind,
            arguments: (callee.generics(), callee.type_packs()),
            path: Path::of(program, path),
            timeout,
            reset: given(CHANNEL_RESET),
        })
    }
}

/// The instance that `callee` called with `arguments` names, where the
/// call itself says it.
pub(super) fn named(
    program: &Program,
    table: &Table,
    callee: &Callee,
    arguments: &[Argument],
) -> Option<usize> {
    let named = Named::of(program, callee, arguments)?;
    if named.kind == InterfaceKind::Channel && matches!(named.path, Path::None) {
        return None;
    }
    let path = named.path.known().ok()?;
    table.find(program, named.interface, named.arguments, path)
}

/// The instance that a lowered call of the service `callee` names, which
/// writes `path` or, given as a function, has it with its options. `None`
/// where that path is not known here (UNIT-13).
pub(super) fn called(
    program: &Program,
    table: &Table,
    callee: &Callee,
    path: Option<&Expr>,
) -> Option<usize> {
    let named = Named::of(program, callee, &[])?;
    let written = match path {
        Some(path) => Path::of(program, Some(path)),
        None => named.path,
    };
    let path = written.known().ok()?;
    table.find(program, named.interface, named.arguments, path)
}

/// One call of a service: a client of the instance it names, each time a
/// target writes it. Clients of one `feed` share its stream, those of one
/// `subscribe` a stream for each key, and each `request` is its own (SVC-4,
/// SVC-5, SVC-6).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Client {
    /// The call, or the function given where a native `map` or `reduce`
    /// makes the call.
    pub at: Location,
    /// The instance it names.
    pub instance: usize,
    /// The innermost child it stands in, by its place in
    /// [`Sites::children`].
    pub child: Option<usize>,
    /// The `timeout` it gives a `request`, value code of this body. With
    /// none the declared one holds (SVC-7 item 4).
    pub timeout: Option<Expr>,
}

/// One call of a graph that is composed in this one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct GraphCall {
    /// The call.
    pub at: Location,
    /// The body composed.
    pub body: BodyId,
    /// The innermost child it stands in.
    pub child: Option<usize>,
}

/// What a temporal child is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChildKind {
    /// An `if` over a connection, both of its branches.
    If,
    /// A `switch` over a connection, all of its cases.
    Switch,
    /// A `map` of a function over a connection whose members come and go
    /// (CTRL-7, core's MAP-1).
    Map,
    /// A `reduce` over one.
    Reduce,
    /// A `capture` (ERR-7).
    Capture,
}

/// A part of a body that a target composes while the run is under way.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Child {
    /// The construct that makes it.
    pub at: Location,
    /// What it is of.
    pub kind: ChildKind,
    /// The child it is written in, by its place in [`Sites::children`].
    pub parent: Option<usize>,
    /// The instances whose clients stand in it at any depth, those in the
    /// graphs it composes among them. Those that an implementation of a dispatch
    /// holds are the program's: [`Services::child_clients`] has them too.
    ///
    /// [`Services::child_clients`]: super::Services::child_clients
    pub reaches: BTreeSet<usize>,
}

/// How many times a channel call is composed (SVC-13 item 2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Composed {
    /// Once in each graph of the adaptor.
    Once,
    /// As often as the building of the graph shows: the call stands in a
    /// loop, or in one branch of a selection over an ordinary value. A
    /// second one then fails the graph's construction (RUN-4), which is
    /// the target's to do.
    CountedAtConstruction,
    /// A skipped site retained for its port slot (SVC-13). It never sends or selects a receiving form.
    MemberOnly,
}

/// How the arrivals of a channel call are received (SVC-16).
#[derive(Debug, Clone)]
pub enum Received {
    /// One in a cycle.
    Each,
    /// `burst`, with its `max_burst` where one is written: value code
    /// that reads the adaptor's options.
    Burst(Option<Box<Expr>>),
    /// `conflate`.
    Conflate,
}

impl Received {
    fn of(form: ReceivingForm, max_burst: Option<&Expr>) -> Self {
        match form {
            ReceivingForm::Burst => Self::Burst(max_burst.cloned().map(Box::new)),
            ReceivingForm::Conflate => Self::Conflate,
        }
    }
}

/// One channel call of an adaptor's body.
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct ChannelCall {
    /// The call itself, inside its receiving form.
    pub at: Location,
    /// The channel.
    pub channel: Id,
    /// Its generic arguments, as the call has them.
    pub generics: Vec<GenericArgument>,
    /// The types of its type pack.
    pub type_packs: Vec<TypePackArgument>,
    /// The path it writes. With none it names the instance at the path
    /// its adaptor is bound at (SVC-12), which each run's
    /// [`Send`](super::Send) says.
    pub path: Option<String>,
    /// A skipped call can check a written limit without resolving its path.
    pub(super) unread_path: Option<Location>,
    /// How its arrivals are received.
    pub received: Received,
    /// Its `reset`, a connection (SVC-47).
    pub reset: Option<Expr>,
    /// The innermost child it stands in (SVC-40).
    pub child: Option<usize>,
    /// How often it is composed.
    pub composed: Composed,
}

impl ChannelCall {
    /// A receiving form and its inner call share one site (SVC-16).
    fn record(
        calls: &mut Vec<Self>,
        at: Location,
        named: Named<'_>,
        received: Received,
        child: Option<usize>,
        composed: Composed,
    ) {
        if calls.iter().any(|call| call.at == at) {
            return;
        }
        let (path, unread_path) = match named.path.known() {
            Ok(path) => (path, None),
            Err(value) => (None, Some(value.at)),
        };
        calls.push(Self {
            at,
            channel: named.interface,
            generics: named.arguments.0.to_vec(),
            type_packs: named.arguments.1.to_vec(),
            path,
            unread_path,
            received,
            reset: named.reset.cloned(),
            child,
            composed,
        });
    }
}

/// The `path` that an ask of a mesh writes (MESH-9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AskPath {
    /// None. The graph that it stands in says which instance it is for
    /// ([`Stands`](crate::meshes::Stands)).
    Unwritten,
    /// This one.
    Written(String),
    /// A constant that the compiler does not work out (UNIT-13). It is among
    /// [`Sites::unread`].
    Unread,
}

/// One ask of a mesh (MESH-3). Whether it is in line or from outside is not
/// said here: this body can be composed in both places.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct AskSite {
    /// The call, or the mesh where it is given as a function (MESH-1,
    /// condition 5).
    pub at: Location,
    /// The mesh.
    pub mesh: Id,
    /// The path it writes.
    pub path: AskPath,
    /// The innermost child it stands in.
    pub child: Option<usize>,
    /// What each program chooses its member from
    /// ([`Meshes::asked`](crate::meshes::Meshes::asked)).
    pub chosen: Vec<Chosen>,
}

/// A member that an adaptor reads through an interface's name (SVC-9,
/// SVC-17).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Input {
    /// The interface: one it serves, or a channel it calls.
    pub interface: Id,
    /// The member.
    pub member: ServiceMember,
    /// Each place that reads it, in the order written.
    pub reads: Vec<Location>,
}

/// What an adaptor's assignment is of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum OutputKind {
    /// The output of a service (SVC-9).
    Service,
    /// The result of a channel it serves (SVC-14).
    Channel,
    /// The `status` of a channel it serves (SVC-49).
    Status,
}

/// One assignment of an adaptor's body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Output {
    /// The statement.
    pub at: Location,
    /// The interface it is for.
    pub interface: Id,
    /// What it assigns.
    pub kind: OutputKind,
    /// The statement's place among those of the body, whose value is the
    /// expression assigned.
    pub statement: usize,
}

/// What one body calls of services. The place of an entry in its list is
/// its index for as long as the program is.
#[derive(Debug, Clone, Default)]
#[non_exhaustive]
pub struct Sites {
    /// Its calls of services, in the order composed.
    pub clients: Vec<Client>,
    /// The graphs it composes, in order.
    ///
    /// Meshes and dispatches are reached through their program-specific choices.
    pub calls: Vec<GraphCall>,
    /// Its asks of meshes, in the order composed.
    pub asks: Vec<AskSite>,
    /// Of each of its calls of a dispatch, what each program chooses from
    /// (GEN-39c), and the innermost child it stands in.
    pub(crate) dispatched: Vec<(Location, Id, Vec<Chosen>, Option<usize>)>,
    /// True where a graph that it calls has no instance, whatever that one may
    /// call. [`Sites::unmade`] has those that may call a service.
    pub(crate) calls_unmade: bool,
    /// Its temporal children, each after the one it is written in.
    pub children: Vec<Child>,
    /// The instances whose clients stand in it at any depth.
    pub reaches: BTreeSet<usize>,
    /// The `path` of each of its calls of an interface that names no
    /// instance, as the compiler does not work the constant out. A run
    /// that reaches one is not admitted.
    pub unread: Vec<Location>,
    /// Its calls of a graph that has no instance and may call a service. A
    /// run that reaches one is not admitted.
    pub unmade: Vec<Unmade>,
    /// True where one of [`Sites::unread`] or [`Sites::unmade`] stands in it
    /// at any depth, or a choice needs the run's view.
    pub(super) reaches_unknown: bool,
    /// Channel sites in an adaptor, including any skipped member slots.
    pub channels: Vec<ChannelCall>,
    /// SVC-16: written bounds to check without registering a caller.
    pub(super) skipped_bursts: Vec<ChannelCall>,
    /// The members an adaptor's body reads.
    pub inputs: Vec<Input>,
    /// What an adaptor's body assigns.
    pub outputs: Vec<Output>,
}

impl Sites {
    /// True where no interface or run-specific choice needs admission.
    pub(super) fn reaches_nothing(&self) -> bool {
        self.reaches.is_empty() && !self.reaches_unknown
    }

    /// True where a call needs the run's choice of implementations or
    /// names an instance that is not known.
    fn calls_unknown(&self) -> bool {
        !self.unread.is_empty()
            || !self.unmade.is_empty()
            || !self.asks.is_empty()
            || !self.dispatched.is_empty()
    }

    /// True where an adaptor's body reads `member` of `interface`.
    pub fn reads(&self, interface: Id, member: ServiceMember) -> bool {
        let mut inputs = self.inputs.iter();
        inputs.any(|input| input.interface == interface && input.member == member)
    }

    /// The channel calls that are each one of several of its channel's,
    /// `call` among them, by their places in [`Sites::channels`]. At most
    /// one of them is composed (SVC-13 item 2). Empty where `call` is the
    /// one call of its channel.
    pub fn alternatives(&self, call: usize) -> Vec<usize> {
        let channel = self.channels[call].channel;
        let all: Vec<usize> = (0..self.channels.len())
            .filter(|&other| {
                note(Work::Alternative);
                self.channels[other].channel == channel
            })
            .collect();
        if all.len() > 1 { all } else { Vec::new() }
    }

    /// The outermost child that `child` stands in, itself where it stands
    /// in none.
    pub fn outermost(&self, mut child: usize) -> usize {
        while let Some(parent) = self.children[child].parent {
            child = parent;
        }
        child
    }
}

/// The bodies of a program under what the monomorphisation pass has made.
#[derive(Clone, Copy)]
pub(super) struct Bodies<'a> {
    pub(super) program: &'a Program,
    pub(super) made: &'a Monomorphised,
}

impl<'a> Bodies<'a> {
    /// The body that a call of `callee` composes. `None` where it is no
    /// graph, or has no instance ([`Bodies::unmade`]).
    pub(super) fn called(self, callee: &Callee, arguments: &[Argument]) -> Option<BodyId> {
        self.resolved(callee, Use::Call(arguments)).ok()
    }

    /// The body that `callee`, used as `used`, composes, or why it has no
    /// instance. The error is `None` where it is written once and is no graph,
    /// has no body of HGL, or is one the pass was never asked for: the child
    /// of a native `map` or `reduce` that the pass does not read, and what
    /// that calls.
    pub(super) fn resolved(
        self,
        callee: &Callee,
        used: Use<'_>,
    ) -> Result<BodyId, Option<Missing>> {
        let id = callee.declaration().ok_or(None)?;
        let bodies = &self.program.modules[id.0].bodies;
        let written = bodies.get(id.1).is_some_and(Option::is_some);
        let graph = self.graph(id);
        if !self.made.instanced_call(self.program, callee) {
            let once = graph && written;
            return once.then_some(BodyId::Declared(id)).ok_or(None);
        }
        let resolve = |arguments| {
            note(Work::Resolved);
            self.made.resolve_call(self.program, callee, arguments)
        };
        let missing = match used {
            Use::Call(arguments) => match resolve(arguments) {
                Ok(found) if graph => return Ok(BodyId::Instance(found)),
                Ok(_) => None,
                Err(missing) => missing,
            },
            // The call that would ask for the instance is not known. One that
            // is asked for with no argument may be a graph's.
            Use::Given => {
                if graph && let Ok(found) = resolve(&[]) {
                    return Ok(BodyId::Instance(found));
                }
                self.made.missing_given(self.program, callee)
            }
        };
        Err(missing.filter(|_| written))
    }

    /// The declared or specialized body identified by `body`.
    fn body(self, body: BodyId) -> Option<&'a Body> {
        match body {
            BodyId::Declared((module, declaration)) => {
                self.program.modules[module].bodies[declaration].as_ref()
            }
            BodyId::Instance(position) => Some(&self.made.instances()[position].body),
        }
    }

    /// True for a declaration whose body composes a graph.
    fn graph(self, (module, declaration): Id) -> bool {
        let phases = &self.program.modules[module].phases;
        phases.get(declaration).copied().flatten() == Some(Phase::Graph)
    }

    /// Each body that is written once and composes a graph, in the order
    /// of the program.
    fn written_once(self) -> Vec<BodyId> {
        let mut found = Vec::new();
        for (module, unit) in self.program.modules.iter().enumerate() {
            for (declaration, body) in unit.bodies.iter().enumerate() {
                if body.is_some()
                    && self.graph((module, declaration))
                    && !self.made.instanced(self.program, module, declaration)
                {
                    found.push(BodyId::Declared((module, declaration)));
                }
            }
        }
        found
    }

    /// Adds to `found` what each body calls, with what each reaches
    /// through the graphs it composes. Of the instances only those from
    /// position `from` on are read: the pass adds an instance after those
    /// it has, and no body that was read calls one it had not made.
    pub(super) fn sites(self, from: usize, table: &mut Table, found: &mut BTreeMap<BodyId, Sites>) {
        let mut waiting = if from == 0 {
            self.written_once()
        } else {
            Vec::new()
        };
        let instances = self.made.instances().iter().enumerate().skip(from);
        waiting.extend(
            instances
                .filter(|(_, made)| self.graph(made.key.declaration))
                .map(|(position, _)| BodyId::Instance(position)),
        );
        let mut read = BTreeMap::new();
        for body in waiting {
            let mut walk = Walk::new(self, table);
            if let Some(mut selected) = self.body(body).cloned() {
                super::ordinary::select_for_sites(self.program, &mut selected, &mut |body| {
                    walk.skipped(body, None);
                });
                walk.block(&selected.statements, None);
                walk.outputs(&selected.statements);
                walk.keep_member_inputs(&selected);
            }
            read.insert(body, walk.sites);
        }
        settle(&mut read, found);
        found.append(&mut read);
    }

    /// What the call of a run's entry composes: the entry, or a service
    /// that it names itself.
    pub(super) fn entry(
        self,
        call: &Expr,
        table: &mut Table,
        bodies: &BTreeMap<BodyId, Sites>,
    ) -> Sites {
        let mut walk = Walk::new(self, table);
        // SVC-11, CTRL-1: the entry has no local table of its own.
        let mut entry = Body {
            locals: Vec::new(),
            statements: vec![Stmt::Expr(call.clone())],
        };
        super::ordinary::select_for_sites(self.program, &mut entry, &mut |body| {
            walk.skipped(body, None);
        });
        walk.block(&entry.statements, None);
        let mut sites = walk.sites;
        reach(&mut sites, |body| {
            let sites = bodies.get(&body)?;
            Some((sites.reaches.clone(), sites.reaches_unknown))
        });
        sites
    }
}

/// Adds to `sites` what it reaches itself and through the graphs it
/// composes, each as `of` has it so far: its [`Sites::reaches`] and its
/// [`Sites::reaches_unknown`]. True where that is news.
fn reach(sites: &mut Sites, of: impl Fn(BodyId) -> Option<(BTreeSet<usize>, bool)>) -> bool {
    let mut added: Vec<(Option<usize>, BTreeSet<usize>)> = Vec::new();
    for client in &sites.clients {
        added.push((client.child, BTreeSet::from([client.instance])));
    }
    let mut unknown = sites.calls_unknown();
    for call in &sites.calls {
        if let Some((reached, below)) = of(call.body) {
            added.push((call.child, reached));
            unknown |= below;
        }
    }
    let mut news = unknown && !sites.reaches_unknown;
    sites.reaches_unknown |= unknown;
    for (mut child, reached) in added {
        while let Some(index) = child {
            sites.children[index].reaches.extend(&reached);
            child = sites.children[index].parent;
        }
        let before = sites.reaches.len();
        sites.reaches.extend(reached);
        news |= sites.reaches.len() != before;
    }
    news
}

/// Carries what each of `bodies` reaches to those of them that compose it,
/// until nothing is added. What one of `settled` reaches is known.
fn settle(bodies: &mut BTreeMap<BodyId, Sites>, settled: &BTreeMap<BodyId, Sites>) {
    let mut callers: BTreeMap<BodyId, BTreeSet<BodyId>> = BTreeMap::new();
    for (&caller, sites) in bodies.iter() {
        for call in &sites.calls {
            callers.entry(call.body).or_default().insert(caller);
        }
    }
    let mut waiting: BTreeSet<BodyId> = bodies
        .iter()
        .filter(|(_, sites)| {
            let reaches = |body| {
                settled
                    .get(body)
                    .is_some_and(|sites| !sites.reaches_nothing())
            };
            !sites.clients.is_empty()
                || sites.calls_unknown()
                || sites.calls.iter().any(|call| reaches(&call.body))
        })
        .map(|(&body, _)| body)
        .collect();
    while let Some(body) = waiting.pop_first() {
        // The entry is taken out while the others are read.
        let Some(mut sites) = bodies.remove(&body) else {
            continue;
        };
        let own = (sites.reaches.clone(), sites.reaches_unknown);
        let news = reach(&mut sites, |called| {
            if called == body {
                return Some(own.clone());
            }
            let known = bodies.get(&called).or_else(|| settled.get(&called));
            known.map(|sites| (sites.reaches.clone(), sites.reaches_unknown))
        });
        bodies.insert(body, sites);
        if news {
            waiting.extend(callers.get(&body).into_iter().flatten());
        }
    }
}

/// The walk of one body.
struct Walk<'a, 't> {
    bodies: Bodies<'a>,
    table: &'t mut Table,
    sites: Sites,
    /// Calls written in zero-pass loops, before we know which members are read.
    skipped: Vec<ChannelCall>,
    /// The innermost child the walk is in.
    child: Option<usize>,
    /// Inside a loop, or a branch of a selection over an ordinary value.
    counted: bool,
    /// The outermost child, of the statement being walked, that may
    /// return: what follows the statement is composed in it.
    returning: Option<usize>,
    /// Of a function given to a graph that has no instance, the call of that
    /// graph.
    given_to: Option<Unmade>,
    /// Those in [`Sites::unmade`].
    unmade: HashSet<Unmade>,
}

/// What a call composes that the walk knows of.
enum Composes {
    /// A client, a channel call, an ask or a graph, which is recorded.
    Recorded,
    /// Nothing. Where that is as it is of a graph with no instance, or is
    /// given to a call of one, that call.
    Nothing(Option<Unmade>),
}

impl<'a, 't> Walk<'a, 't> {
    fn new(bodies: Bodies<'a>, table: &'t mut Table) -> Self {
        Walk {
            bodies,
            table,
            sites: Sites::default(),
            skipped: Vec::new(),
            child: None,
            counted: false,
            returning: None,
            given_to: None,
            unmade: HashSet::new(),
        }
    }

    /// Walks `statements` in order and then `tail`.
    fn block(&mut self, statements: &[Stmt], tail: Option<&Expr>) {
        let program = self.bodies.program;
        for (index, statement) in statements.iter().enumerate() {
            let alone = std::slice::from_ref(statement);
            let rest = &statements[index + 1..];
            // CTRL-5: an argument that returns takes its statement into
            // the branches with it.
            if let Some(argument) = argument_arms(program, statement) {
                self.expression(argument.condition);
                let child = self.in_child(ChildKind::If, argument.at, |walk| {
                    for arm in &argument.arms {
                        walk.block(arm, None);
                    }
                    walk.block(rest, tail);
                });
                self.returning.get_or_insert(child);
                return;
            }
            let around = self.returning.take();
            self.nodes(alone, None);
            let found = std::mem::replace(&mut self.returning, around);
            // CTRL-5, CTRL-6: a selected arm can end the enclosing block.
            if crate::graphs::always_returns(program, alone) {
                return;
            }
            if let Some(child) = found.filter(|_| nested_return(program, alone)) {
                let outer = self.child.replace(child);
                self.block(rest, tail);
                self.child = outer;
                self.returning.get_or_insert(child);
                return;
            }
        }
        if let Some(tail) = tail {
            self.expression(tail);
        }
    }

    fn expression(&mut self, value: &Expr) {
        self.nodes(&[], Some(value));
    }

    fn nodes(&mut self, statements: &[Stmt], tail: Option<&Expr>) {
        walk_block_nodes_if(statements, tail, &mut |node| self.node(node));
    }

    /// Walks what `inside` does in a new child. Gives its place.
    fn in_child(&mut self, kind: ChildKind, at: Location, inside: impl FnOnce(&mut Self)) -> usize {
        let index = self.sites.children.len();
        self.sites.children.push(Child {
            at,
            kind,
            parent: self.child,
            reaches: BTreeSet::new(),
        });
        let outer = self.child.replace(index);
        let around = self.returning.take();
        inside(self);
        self.returning = around;
        self.child = outer;
        index
    }

    /// Walks what is composed as often as the building of the graph says.
    fn counted(&mut self, inside: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.counted, true);
        inside(self);
        self.counted = outer;
    }

    /// Reads `node`. True where the walk goes on inside it.
    fn node(&mut self, node: Node<'_>) -> bool {
        match node {
            Node::Expression(value) => self.value(value),
            Node::Statement(Stmt::Switch {
                selector,
                cases,
                default,
                covered,
                at,
            }) => {
                self.expression(selector);
                let arms = |walk: &mut Self| {
                    for case in cases {
                        walk.block(&case.body, None);
                    }
                    walk.block(default.as_deref().unwrap_or_default(), None);
                };
                if selector.is_connection() {
                    let returns = switch_returns(cases, default.as_deref(), *covered);
                    let child = self.in_child(ChildKind::Switch, *at, arms);
                    if returns {
                        self.returning.get_or_insert(child);
                    }
                } else if cases.is_empty() {
                    // A switch reduced to its default composes it once.
                    arms(self);
                } else {
                    self.counted(arms);
                }
                false
            }
            // CTRL-7: a loop's passes are composed where the graph is built.
            Node::Statement(Stmt::For { sequence, body, .. }) => {
                self.expression(sequence);
                self.counted(|walk| walk.block(body, None));
                false
            }
            // CTRL-15, SVC-13 item 2: both the test and the body
            // can be repeated during construction.
            Node::Statement(Stmt::While {
                condition, body, ..
            }) => {
                self.counted(|walk| {
                    if let Some(condition) = condition {
                        walk.expression(condition);
                    }
                    walk.block(body, None);
                });
                false
            }
            Node::Statement(_) => true,
        }
    }

    fn value(&mut self, value: &Expr) -> bool {
        match &value.kind {
            // A run inside a run's arguments is a run of its own.
            ExprKind::Eval { .. } => false,
            ExprKind::Block {
                statements, value, ..
            } => {
                self.block(statements, value.as_deref());
                false
            }
            ExprKind::If {
                condition,
                then,
                otherwise,
                ..
            } => {
                self.expression(condition);
                let arms = |walk: &mut Self| {
                    walk.expression(then);
                    if let Some(otherwise) = otherwise {
                        walk.expression(otherwise);
                    }
                };
                if condition.is_connection() {
                    let child = self.in_child(ChildKind::If, value.at, arms);
                    if returning_temporal_if(value) {
                        self.returning.get_or_insert(child);
                    }
                } else {
                    self.counted(arms);
                }
                false
            }
            ExprKind::ListComprehension {
                sequence, entry, ..
            } => {
                self.expression(sequence);
                // EXPR-17: wiring omits the entry at zero extent.
                if matches!(
                    crate::wire::comprehension_extent(&value.ty),
                    Some((_, Some(0)))
                ) {
                    self.skipped(&[], Some(entry));
                } else {
                    self.counted(|walk| walk.expression(entry));
                }
                false
            }
            ExprKind::Capture {
                call: inner,
                restart,
                ..
            } => {
                let ExprKind::Call {
                    callee, arguments, ..
                } = &inner.kind
                else {
                    return true;
                };
                // ERR-8: restart belongs to the enclosing graph.
                if let Some(option) = restart {
                    self.expression(option);
                }
                // The arguments are the graph's around it, and the call
                // is the boundary's (ERR-7).
                self.arguments(arguments);
                self.in_child(ChildKind::Capture, value.at, |walk| {
                    walk.call(inner, callee, arguments);
                });
                false
            }
            ExprKind::Receive {
                form,
                max_burst,
                call,
            } => {
                if let ExprKind::Call {
                    callee, arguments, ..
                } = &call.kind
                {
                    let received = Received::of(*form, max_burst.as_deref());
                    self.interface(callee, arguments, call.at, received);
                    self.arguments(arguments);
                }
                false
            }
            ExprKind::ServiceMember {
                interface, member, ..
            } => {
                self.input(*interface, *member, value.at);
                false
            }
            ExprKind::Call {
                callee, arguments, ..
            } => {
                self.arguments(arguments);
                self.call(value, callee, arguments);
                false
            }
            _ => true,
        }
    }

    /// Walks what a call is given. A function given is composed where it
    /// is called, and not here.
    fn arguments(&mut self, arguments: &[Argument]) {
        for argument in arguments {
            if !matches!(argument.value.kind, ExprKind::StaticCallable(_)) {
                self.expression(&argument.value);
            }
        }
    }

    /// Reads the call `value` itself, its arguments read before it.
    fn call(&mut self, value: &Expr, callee: &Callee, arguments: &[Argument]) {
        let program = self.bodies.program;
        let unmade = match self.composes(callee, Use::Call(arguments), value.at) {
            Composes::Recorded => return,
            Composes::Nothing(unmade) => unmade,
        };
        // No body of HGL makes the calls of a native `map` or `reduce`:
        // each child is the function given, composed.
        if let Some(Ok(map)) = keyed_map_call(program, value) {
            self.in_child(ChildKind::Map, value.at, |walk| {
                walk.expression(&map.callback);
            });
        } else if let Some(reduction) = ordered_list_reduction(program, value) {
            self.in_child(ChildKind::Reduce, value.at, |walk| {
                walk.expression(&reduction.combiner);
            });
        } else {
            let kind = match callee.declaration() {
                Some((module, declaration))
                    if program.modules[module].declarations[declaration].name == "reduce" =>
                {
                    ChildKind::Reduce
                }
                _ => ChildKind::Map,
            };
            let around = std::mem::replace(&mut self.given_to, unmade);
            for argument in arguments {
                if let ExprKind::StaticCallable(given) = &argument.value.kind {
                    self.in_child(kind, argument.value.at, |walk| {
                        walk.composes(given, Use::Given, argument.value.at);
                    });
                }
            }
            self.given_to = around;
        }
    }

    /// Records what `callee`, called or given at `at`, composes.
    fn composes(&mut self, callee: &Callee, used: Use<'_>, at: Location) -> Composes {
        let arguments = match used {
            Use::Call(arguments) => arguments,
            Use::Given => &[],
        };
        if let Callee::Anonymous(function) = callee {
            // Its `return` is its own, and leaves nothing of what follows.
            let around = self.returning.take();
            self.block(&function.body.statements, None);
            self.returning = around;
            return Composes::Recorded;
        }
        if self.interface(callee, arguments, at, Received::Each) {
            return Composes::Recorded;
        }
        // GEN-39c, GEN-40: admission must inspect the selected bodies.
        // The public declaration's block may have been replaced.
        if self.chosen(callee, arguments, at) {
            return Composes::Recorded;
        }
        let body = match self.bodies.resolved(callee, used) {
            Ok(body) => body,
            Err(missing) => {
                let unmade = missing.and_then(|missing| Unmade::of(callee, missing, at));
                let unmade = unmade.or(self.given_to);
                self.sites.calls_unmade |= unmade.is_some();
                if let (Some(unmade), Some(declaration)) = (unmade, callee.declaration())
                    && !self.unmade.contains(&unmade)
                    && self
                        .bodies
                        .may_call_a_service(&mut self.table.searched, declaration)
                {
                    self.unmade.insert(unmade);
                    self.sites.unmade.push(unmade);
                }
                return Composes::Nothing(unmade);
            }
        };
        let call = GraphCall {
            at,
            body,
            child: self.child,
        };
        // A compound assignment holds a copy of the call it writes
        // (EXPR-3).
        if !self.sites.calls.contains(&call) {
            self.sites.calls.push(call);
        }
        Composes::Recorded
    }

    /// Records what a call of a mesh or a dispatch chooses from (GEN-39c,
    /// GEN-40). True for either kind of call.
    fn chosen(&mut self, callee: &Callee, arguments: &[Argument], at: Location) -> bool {
        let program = self.bodies.program;
        let Some(mesh) = callee.declaration() else {
            return false;
        };
        let unit = &program.modules[mesh.0];
        let kind = unit.declarations[mesh.1].kind;
        if !kind.chooses_per_program() {
            return false;
        }
        let chosen = self.bodies.made.chosen(program, callee, arguments);
        if kind != DeclarationKind::Mesh {
            self.sites.dispatched.push((at, mesh, chosen, self.child));
            return true;
        }
        // MESH-9: a mesh given as a function has its path with it.
        let given = callee
            .service_options()
            .and_then(|options| options.path.as_ref());
        let written = arguments.iter().find_map(|argument| {
            let Some(Detail::Callable(signature)) = unit.details.get(mesh.1) else {
                return None;
            };
            let parameter = signature.parameters.get(argument.parameter?)?;
            let path = parameter.configuration && parameter.name == INTERFACE_PATH;
            path.then_some(&argument.value)
        });
        let path = match Path::of(program, written.or(given)) {
            Path::None => AskPath::Unwritten,
            Path::Text(path) => AskPath::Written(path),
            Path::Unread(value) => {
                if !self.sites.unread.contains(&value.at) {
                    self.sites.unread.push(value.at);
                }
                AskPath::Unread
            }
        };
        let ask = AskSite {
            at,
            mesh,
            path,
            child: self.child,
            chosen,
        };
        // A copy of one call, as of a graph's in `composes`. Two calls that are
        // written alike stand at two places, and stay two (FN-3).
        if !self.sites.asks.contains(&ask) {
            self.sites.asks.push(ask);
        }
        true
    }

    /// CTRL-15: no clients or children are composed here. Only channel
    /// declarations, paths and receiving forms can still be needed.
    fn skipped(&mut self, statements: &[Stmt], tail: Option<&Expr>) {
        walk_block_nodes_if(statements, tail, &mut |node| {
            let Node::Expression(value) = node else {
                return true;
            };
            let (call, received) = match &value.kind {
                ExprKind::Receive {
                    form,
                    max_burst,
                    call,
                } => {
                    let received = Received::of(*form, max_burst.as_deref());
                    (call.as_ref(), received)
                }
                ExprKind::Call { .. } => (value, Received::Each),
                _ => return true,
            };
            if let ExprKind::Call {
                callee, arguments, ..
            } = &call.kind
                && let Some(named) = Named::of(self.bodies.program, callee, arguments)
                && named.kind == InterfaceKind::Channel
            {
                ChannelCall::record(
                    &mut self.skipped,
                    call.at,
                    named,
                    received,
                    None,
                    Composed::MemberOnly,
                );
            }
            true
        });
    }

    /// Keep a port for a conditional read. SVC-13 requires wiring to
    /// reject the read if no call is composed.
    fn keep_member_inputs(&mut self, body: &Body) {
        if !self.skipped.is_empty() {
            self.keep_skipped_sites(body);
        }
        // SVC-13: selecting a known if or switch can erase every call
        // before the site walk. A surviving read still needs a port and
        // a wiring check, even when the read itself remains conditional.
        for input in &self.sites.inputs {
            let channel = input.interface;
            if !matches!(input.member, ServiceMember::Status | ServiceMember::Error)
                || self
                    .sites
                    .channels
                    .iter()
                    .any(|call| call.channel == channel)
            {
                continue;
            }
            self.sites.channels.push(ChannelCall {
                at: input.reads[0],
                channel,
                generics: Vec::new(),
                type_packs: Vec::new(),
                path: None,
                unread_path: None,
                received: Received::Each,
                reset: None,
                child: None,
                composed: Composed::MemberOnly,
            });
        }
    }

    fn keep_skipped_sites(&mut self, body: &Body) {
        // Statement bodies are collected before comprehension entries.
        self.skipped.sort_by_key(|call| call.at.span.start);
        // CTRL-15, SVC-13: a repeated site can still be guaranteed.
        // Construction counts repetitions separately from this proof.
        let mut settled = super::ordinary::guaranteed_channels(self.bodies.program, body);
        for call in self.skipped.drain(..) {
            // SVC-16: the bound is independent of any member input.
            if matches!(call.received, Received::Burst(Some(_))) {
                self.sites.skipped_bursts.push(call.clone());
            }
            if !settled.insert(call.channel)
                || ![ServiceMember::Status, ServiceMember::Error]
                    .iter()
                    .any(|&member| self.sites.reads(call.channel, member))
            {
                continue;
            }
            let first = self
                .sites
                .channels
                .iter()
                .position(|other| other.channel == call.channel);
            if first.is_some_and(|i| self.sites.channels[i].at.span.start < call.at.span.start) {
                continue;
            }
            // A silent port occupies this slot until wiring checks the read.
            // SVC-13: no server or path is needed for a skipped site.
            let place = first.unwrap_or(self.sites.channels.len());
            self.sites.channels.insert(place, call);
        }
    }

    /// Records a call of an interface. False where `callee` is none.
    fn interface(
        &mut self,
        callee: &Callee,
        arguments: &[Argument],
        at: Location,
        received: Received,
    ) -> bool {
        let program = self.bodies.program;
        let Some(named) = Named::of(program, callee, arguments) else {
            return false;
        };
        if let Path::Unread(unread) = &named.path {
            if !self.sites.unread.contains(&unread.at) {
                self.sites.unread.push(unread.at);
            }
            return true;
        }
        if named.kind == InterfaceKind::Channel {
            let composed = if self.counted {
                Composed::CountedAtConstruction
            } else {
                Composed::Once
            };
            ChannelCall::record(
                &mut self.sites.channels,
                at,
                named,
                received,
                self.child,
                composed,
            );
            return true;
        }
        let Some(instance) = self.table.number(
            program,
            named.interface,
            named.arguments,
            named.path.known().ok().flatten(),
        ) else {
            return true;
        };
        let known =
            self.sites.clients.iter().any(|client| {
                (client.at, client.instance, client.child) == (at, instance, self.child)
            });
        if !known {
            self.sites.clients.push(Client {
                at,
                instance,
                child: self.child,
                timeout: named.timeout.cloned(),
            });
        }
        true
    }

    /// Records a read of `member` of `interface` at `at`.
    fn input(&mut self, interface: Id, member: ServiceMember, at: Location) {
        let known = self
            .sites
            .inputs
            .iter_mut()
            .find(|input| input.interface == interface && input.member == member);
        match known {
            Some(input) if input.reads.contains(&at) => {}
            Some(input) => input.reads.push(at),
            None => self.sites.inputs.push(Input {
                interface,
                member,
                reads: vec![at],
            }),
        }
    }

    /// Records what the `statements` of a body assign. "In the body
    /// itself" (SVC-10, SVC-49): none stands in a block.
    fn outputs(&mut self, statements: &[Stmt]) {
        let program = self.bodies.program;
        for (statement, written) in statements.iter().enumerate() {
            let (interface, kind, at) = match written {
                Stmt::Output { interface, at, .. } => {
                    let kind = &program.modules[interface.0].declarations[interface.1].kind;
                    let channel = kind.interface() == Some(InterfaceKind::Channel);
                    let kind = if channel {
                        OutputKind::Channel
                    } else {
                        OutputKind::Service
                    };
                    (*interface, kind, *at)
                }
                Stmt::ChannelStatus { interface, at, .. } => (*interface, OutputKind::Status, *at),
                _ => continue,
            };
            self.sites.outputs.push(Output {
                at,
                interface,
                kind,
                statement,
            });
        }
    }
}
