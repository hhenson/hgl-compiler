//! What every target needs to know of a program's meshes, decided once: the
//! implementations of each as graphs, what an ask is for, and which meshes a
//! run joins (MESH-2, MESH-3, MESH-8, MESH-9, GEN-40). Part of lowering.
//!
//! ```text
//! dispatch tables + the pass's instances --[Meshes::of]--> Mesh: implementations and choice
//! a run's roots + what each body asks    --[Meshes::of]--> MeshRun: groups, one host each
//! an ask + the graph around it           --[Stands]------> in line or not, and at which path
//! ```
//!
//! An ask is a step of its own in a graph's form ([`Ask`]), and a site among
//! what its body calls ([`AskSite`]). Neither says whether it is in line: one
//! graph may be called by a member and by an entry, and is written once
//! (MESH-3, condition 1). [`Stands`] says it, as the graph is composed.
//!
//! A program is one application or one test, and each has a choice of its own
//! (GEN-39d). So a [`Mesh`] is a mesh with its generic arguments in one
//! program, and an ask in a body that several share names one in each
//! ([`Meshes::asked`]).
//!
//! Not decided here: the values of options and how many instances they make
//! (`graph.instance_limit`), which are known as the graph is wired, and the
//! timing of a host, which the service plan determines (MESH-8).

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

use hgl_analyser::hir::TypePackArgument;
use hgl_analyser::monomorphise::{Chosen, ChosenBody, Monomorphised};
use hgl_analyser::{
    Argument as GenericArgument, DeclarationKind, Detail, DispatchTarget, Program, Signature, Type,
    codes, entry_name,
};
use hgl_diagnostics::{Category, Code, Diagnostic, Diagnostics, Location};
use petgraph::unionfind::UnionFind;

use crate::services::{AskPath, AskSite, BodyId, Delivery, Id, Root, Services, Sites};
use crate::wire::Ask;

/// An application's module and `None`, or the module of a test and its place
/// there: what has its own choice of implementations (GEN-39d).
pub type View = (usize, Option<usize>);

/// The meshes that the applications and the tests of a program ask.
#[derive(Debug, Default)]
pub struct Meshes {
    /// Each mesh, by its number.
    all: Vec<Mesh>,
    /// The number of each, by what an ask of it chooses from.
    numbers: HashMap<Chosen, usize>,
    /// Each run that asks one.
    runs: Vec<MeshRun>,
}

/// A mesh with its generic arguments, in one program: its implementations and
/// which of them a key takes (GEN-40).
///
/// Asks that give it other functions or other text that a check of an
/// implementation reads have a mesh of their own here, as their
/// implementations are other instances (GEN-2, FN-17).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct Mesh {
    /// The program that chooses so.
    pub view: View,
    /// The mesh.
    pub mesh: Id,
    /// Its generic arguments, as an ask has them.
    pub generics: Vec<GenericArgument>,
    /// The types of its type packs.
    pub type_packs: Vec<TypePackArgument>,
    /// Each implementation that a key can take, once.
    pub implementations: Vec<Implementation>,
    /// For each concrete struct of the program that a key can hold, the
    /// implementation it takes, by its place in [`Mesh::implementations`].
    /// Empty where the key's type chooses nothing.
    pub choices: Vec<(Type, usize)>,
    /// What any other key takes. `None` where no key can be another: one whose
    /// struct the program does not know fails (`impl.unmatched`).
    pub default: Option<usize>,
}

/// One implementation of a mesh: its default block or a candidate (GEN-40).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub struct Implementation {
    /// Its declaration: the mesh itself for the default block.
    pub declaration: Id,
    /// The graph that a member of it composes. `None` where it has no
    /// instance, which the target's limits declined (FN-17).
    pub body: Option<BodyId>,
    /// The parameter of that graph that is the key: a connection that
    /// publishes it once, as the member starts (MESH-2, condition 2).
    pub key: Option<usize>,
}

/// What one run asks, and the hosts that it needs (MESH-8).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct MeshRun {
    /// The program that it is a run of.
    pub view: View,
    /// The run statement, or the `eval` or `run` expression.
    pub at: Location,
    /// The meshes that its entry asks, from outside.
    pub entry: BTreeSet<usize>,
    /// Those that its entry and the adaptors that it binds ask from outside.
    pub outside: BTreeSet<usize>,
    /// Each mesh that the run lays out, with those that its implementations
    /// ask in line.
    pub in_line: BTreeMap<usize, BTreeSet<usize>>,
    /// The meshes that are joined, each mesh in one group. A group is one host
    /// in the run's graph.
    pub groups: Vec<Group>,
    /// Something that the run composes has no instance, or the run failed
    /// admission, so it may ask more than is known here.
    pub unknown: bool,
}

/// Meshes that are joined (MESH-8, condition 1), with all their instances.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Group {
    /// The meshes, as declared.
    pub meshes: BTreeSet<Id>,
    /// Each of them with the generic arguments in use, by number.
    pub asked: BTreeSet<usize>,
    /// An implementation of one of them asks a mesh in line.
    pub in_line: bool,
    /// Service instances called by any implementation, with a call site
    /// for each (MESH-8, conditions 2–4).
    pub clients: BTreeMap<usize, Location>,
}

impl Group {
    /// Name the entire host in cycle reports, including the meshes
    /// that are only asked in line (MESH-8).
    pub(crate) fn description(&self, program: &Program) -> String {
        let names = self.meshes.iter().map(|&(module, declaration)| {
            program.modules[module].declarations[declaration]
                .name
                .as_str()
        });
        format!("the host of {}", names.collect::<Vec<_>>().join(", "))
    }
}

/// Where the graph that an ask stands in is composed (MESH-3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands<'a> {
    /// In a member, as a part of an implementation of `mesh`, at any depth.
    Member {
        /// The mesh of the member.
        mesh: Id,
        /// The path of its instance.
        path: Option<&'a str>,
    },
    /// Anywhere else: in an entry, or in an adaptor.
    Outside,
}

impl<'a> Stands<'a> {
    /// True where an ask that stands here is in line: answered in the cycle
    /// that it is made in, whichever mesh it names (MESH-3, condition 2). Any
    /// other is a request.
    pub fn in_line(self) -> bool {
        matches!(self, Self::Member { .. })
    }

    /// MESH-3: both taking and releasing a key cross the same feedback.
    /// Reading a live result is always direct.
    pub fn key_delivery(self) -> Delivery {
        match self {
            Self::Member { .. } => Delivery::Direct,
            Self::Outside => Delivery::FedBack,
        }
    }

    /// The path of the instance of `mesh` that an ask here is for, which writes
    /// `written` or no path. One of the member's own mesh is then for the
    /// member's path, and any other for the instance at none (MESH-9,
    /// condition 3).
    pub fn path(self, mesh: Id, written: Option<&'a str>) -> Option<&'a str> {
        match self {
            _ if written.is_some() => written,
            Self::Member { mesh: own, path } if own == mesh => path,
            Self::Member { .. } | Self::Outside => None,
        }
    }
}

impl AskSite {
    /// The path of the instance that this ask is for where it stands in
    /// `stands`, `None` within for the one at no path. `None` where it writes
    /// one that is not known.
    pub fn instance_path<'a>(&'a self, stands: Stands<'a>) -> Option<Option<&'a str>> {
        let written = match &self.path {
            AskPath::Unwritten => None,
            AskPath::Written(path) => Some(path.as_str()),
            AskPath::Unread => return None,
        };
        Some(stands.path(self.mesh, written))
    }
}

/// Of what each program chooses from, that of `view`.
fn in_view<'c>(program: &Program, view: View, chosen: &'c [Chosen]) -> Option<&'c Chosen> {
    let mut chosen = chosen.iter();
    chosen.find(|chosen| program.dispatch_tables[chosen.table].program == view)
}

/// The graph or the node that `target` is, written as `body` says.
fn body_of(target: &DispatchTarget, body: ChosenBody) -> Option<BodyId> {
    match body {
        ChosenBody::Declared => Some(BodyId::Declared(target.declaration)),
        ChosenBody::Instance(position) => Some(BodyId::Instance(position)),
        ChosenBody::Unmade | ChosenBody::Unreached => None,
    }
}

/// GEN-39c, GEN-40: admission and host layout follow the same choices.
/// GEN-39e.7 excludes unreachable dispatch targets. A reachable target
/// without an instance still needs the service check (SVC-11).
pub(crate) fn choices(
    program: &Program,
    view: View,
    chosen: &[Chosen],
) -> Option<Vec<(Id, Option<BodyId>)>> {
    let chosen = in_view(program, view, chosen)?;
    let targets = program.dispatch_tables[chosen.table].implementations();
    Some(
        targets
            .into_iter()
            .zip(&chosen.bodies)
            .filter(|(_, body)| **body != ChosenBody::Unreached)
            .map(|(target, &body)| (target.declaration, body_of(target, body)))
            .collect(),
    )
}

impl Meshes {
    /// Reads what each run of `program` asks, through the graphs that it
    /// composes, from the bodies that `services` has read of what the pass has
    /// `made`.
    pub(crate) fn of(program: &Program, made: &Monomorphised, services: &mut Services) -> Self {
        let mut meshes = Self::default();
        let mesh = |id: Id| program.modules[id.0].declarations[id.1].kind == DeclarationKind::Mesh;
        let mut tables = program.dispatch_tables.iter();
        // An ask that is part of a program has a table there.
        if !tables.any(|table| mesh(table.dispatch.declaration)) {
            return meshes;
        }
        let roots = services.roots(program, made);
        let services = &*services;
        for root in &roots {
            let mut laying = Laying {
                program,
                made,
                services,
                meshes: &mut meshes,
                view: (root.module, root.test),
            };
            let run = laying.run(root);
            if !run.in_line.is_empty() {
                meshes.runs.push(run);
            }
        }
        if cfg!(debug_assertions)
            && let Err((index, broken)) = crate::check::meshes(&meshes)
        {
            panic!("lowering broke a rule of its meshes (#1042): {index}: {broken}");
        }
        meshes
    }

    /// The meshes, each at its number.
    pub fn all(&self) -> &[Mesh] {
        &self.all
    }

    /// Each run that asks a mesh: those of the tests, then those of the
    /// applications, by module.
    pub fn runs(&self) -> &[MeshRun] {
        &self.runs
    }

    /// The run written at `at` in the program `view`. `None` where it asks no
    /// mesh.
    pub fn run(&self, view: View, at: Location) -> Option<&MeshRun> {
        let mut runs = self.runs.iter();
        runs.find(|run| run.view == view && run.at == at)
    }

    /// The number of the mesh that `ask` names in the program `view`. `None`
    /// where the program does not compose the graph that it stands in.
    pub fn asked(&self, program: &Program, view: View, ask: &Ask) -> Option<usize> {
        self.number(program, view, &ask.chosen)
    }

    /// [`Meshes::asked`] of a site of a body.
    pub fn asked_at(&self, program: &Program, view: View, ask: &AskSite) -> Option<usize> {
        self.number(program, view, &ask.chosen)
    }

    fn number(&self, program: &Program, view: View, chosen: &[Chosen]) -> Option<usize> {
        self.numbers.get(in_view(program, view, chosen)?).copied()
    }

    /// MESH-10: warns, at the function that a run statement takes, of each mesh
    /// that it calls where no mesh asks that one in line and it asks none. A
    /// test may ask one so, and is not warned of.
    pub(crate) fn warn(
        &self,
        program: &Program,
        services: &Services,
        diagnostics: &mut Diagnostics,
    ) {
        for run in &self.runs {
            let (module, None) = run.view else { continue };
            // What is not known may ask the mesh in line.
            if run.unknown
                || services
                    .refused(run.at)
                    .is_some_and(|report| report.category != Category::Build)
            {
                continue;
            }
            let Some(at) = entry_name(program, module) else {
                continue;
            };
            let called: BTreeSet<Id> = run.entry.iter().map(|&one| self.all[one].mesh).collect();
            for mesh in called {
                let mut groups = run.groups.iter();
                if groups.any(|group| group.in_line && group.meshes.contains(&mesh))
                    || acknowledged(program, module)
                {
                    continue;
                }
                let declared = &program.modules[mesh.0].declarations[mesh.1];
                let name = &declared.name;
                diagnostics.emit(
                    Diagnostic::warning(
                        Category::Operator,
                        Code::Catalogued(codes::MESH_NO_ASK),
                        at,
                        format!(
                            "this calls the mesh `{name}`, which no mesh asks in line, and none \
                             of whose implementations asks one"
                        ),
                    )
                    .with_rule("MESH-10")
                    .with_related(declared.at, "the mesh")
                    .with_note(
                        "a `dispatch`, or a `subscribe` with an adaptor that serves it, does the \
                         same",
                    ),
                );
            }
        }
    }
}

/// ERR-10: whether the function that the application `module` runs acknowledges
/// the warning, where it is declared.
fn acknowledged(program: &Program, module: usize) -> bool {
    let run = program.modules[module].run_body.as_ref();
    let hgl_analyser::hir::ExprKind::Call { callee, .. } = &run.expect("a run statement").call.kind
    else {
        return false;
    };
    callee.declaration().is_some_and(|(module, declaration)| {
        let at = program.modules[module].declarations[declaration].at;
        program.acknowledges_warning_at(at, codes::MESH_NO_ASK)
    })
}

/// What composing some graphs asks.
#[derive(Default)]
struct Asked {
    /// The meshes, by number.
    meshes: BTreeSet<usize>,
    clients: BTreeMap<usize, Location>,
    /// A part of it is not known.
    unknown: bool,
}

/// The reading of one run.
struct Laying<'a> {
    program: &'a Program,
    made: &'a Monomorphised,
    services: &'a Services,
    meshes: &'a mut Meshes,
    view: View,
}

impl Laying<'_> {
    /// Lays out what the run of `root` asks.
    fn run(&mut self, root: &Root) -> MeshRun {
        let entry = self.asks(&root.entry);
        let mut unknown = entry.unknown || root.unknown;
        let mut outside = entry.meshes.clone();
        let services = self.services;
        for sites in root
            .adaptors
            .iter()
            .filter_map(|&body| services.sites(body))
        {
            let asked = self.asks(sites);
            unknown |= asked.unknown;
            outside.extend(asked.meshes);
        }
        // MESH-2, condition 4: each implementation that a key can take is laid
        // out, whichever keys come.
        let mut in_line: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        let mut clients: BTreeMap<usize, BTreeMap<usize, Location>> = BTreeMap::new();
        let mut waiting = outside.clone();
        while let Some(number) = waiting.pop_first() {
            let mut asked = BTreeSet::new();
            for implementation in self.meshes.all[number].implementations.clone() {
                let Some(body) = implementation.body else {
                    unknown = true;
                    continue;
                };
                // A node composes nothing, and asks nothing.
                if let Some(sites) = services.sites(body) {
                    let found = self.asks(sites);
                    unknown |= found.unknown;
                    asked.extend(found.meshes);
                    clients.entry(number).or_default().extend(found.clients);
                }
            }
            let new = asked
                .iter()
                .filter(|&one| *one != number && !in_line.contains_key(one));
            waiting.extend(new);
            in_line.insert(number, asked);
        }
        MeshRun {
            view: self.view,
            at: root.at,
            entry: entry.meshes,
            outside,
            groups: self.groups(&in_line, clients),
            in_line,
            unknown,
        }
    }

    /// What `root` asks, itself and through the graphs that it composes, at any
    /// depth. An ask is not followed: what a member asks is its own.
    fn asks(&mut self, root: &Sites) -> Asked {
        let services = self.services;
        let mut asked = Asked::default();
        let mut seen = BTreeSet::new();
        let mut waiting = VecDeque::from([root]);
        while let Some(sites) = waiting.pop_front() {
            asked.unknown |= sites.calls_unmade;
            for ask in &sites.asks {
                match self.number(&ask.chosen) {
                    Some(number) => {
                        asked.meshes.insert(number);
                    }
                    None => asked.unknown = true,
                }
            }
            for client in &sites.clients {
                asked.clients.insert(client.instance, client.at);
            }
            let mut bodies: Vec<_> = sites.calls.iter().map(|call| call.body).collect();
            for (_, _, chosen, _) in &sites.dispatched {
                let Some(targets) = choices(self.program, self.view, chosen) else {
                    asked.unknown = true;
                    continue;
                };
                for (_, body) in targets {
                    match body {
                        Some(body) => bodies.push(body),
                        None => asked.unknown = true,
                    }
                }
            }
            for body in bodies {
                if seen.insert(body)
                    && let Some(sites) = services.sites(body)
                {
                    waiting.push_back(sites);
                }
            }
        }
        asked
    }

    /// The number of the mesh that an ask with `chosen` is of in this program,
    /// given one where it has none yet.
    fn number(&mut self, chosen: &[Chosen]) -> Option<usize> {
        let program = self.program;
        let chosen = in_view(program, self.view, chosen)?;
        if let Some(&number) = self.meshes.numbers.get(chosen) {
            return Some(number);
        }
        let table = &program.dispatch_tables[chosen.table];
        let targets = table.implementations();
        let place = |target: &DispatchTarget| targets.iter().position(|&one| one == target);
        let implementations = targets.iter().zip(&chosen.bodies);
        let mesh = Mesh {
            view: self.view,
            mesh: table.dispatch.declaration,
            generics: table.dispatch.generics.clone(),
            type_packs: table.dispatch.type_packs.clone(),
            choices: table
                .choices
                .iter()
                .filter_map(|(ty, target)| Some((ty.clone(), place(target)?)))
                .collect(),
            default: table.default.as_ref().and_then(place),
            implementations: implementations
                .map(|(target, &body)| {
                    let body = body_of(target, body);
                    Implementation {
                        declaration: target.declaration,
                        body,
                        key: body.and_then(|body| self.key(body)),
                    }
                })
                .collect(),
        };
        let number = self.meshes.all.len();
        self.meshes.all.push(mesh);
        self.meshes.numbers.insert(chosen.clone(), number);
        Some(number)
    }

    /// The key's place among the parameters of `body`, an implementation: the
    /// one that is written in parentheses (MESH-1, condition 1).
    fn key(&self, body: BodyId) -> Option<usize> {
        let signature: &Signature = match body {
            BodyId::Instance(position) => &self.made.instances()[position].signature,
            BodyId::Declared((module, declaration)) => {
                match self.program.modules[module].details.get(declaration)? {
                    Detail::Callable(signature) => signature,
                    _ => return None,
                }
            }
        };
        signature
            .positional_parameters()
            .next()
            .map(|(slot, _)| slot)
    }

    /// MESH-8, condition 1: the meshes that are joined, by who asks whom in
    /// line. All generic arguments of a mesh are of one, as its host has all
    /// its instances.
    fn groups(
        &self,
        in_line: &BTreeMap<usize, BTreeSet<usize>>,
        mut clients: BTreeMap<usize, BTreeMap<usize, Location>>,
    ) -> Vec<Group> {
        let mesh = |number: usize| self.meshes.all[number].mesh;
        let declared: BTreeSet<Id> = in_line.keys().map(|&number| mesh(number)).collect();
        let declared: Vec<Id> = declared.into_iter().collect();
        let place = |number: usize| {
            let found = declared.binary_search(&mesh(number));
            found.expect("a mesh that is asked in line is laid out")
        };
        let mut joined = UnionFind::<usize>::new(declared.len());
        for (&number, asked) in in_line {
            for &other in asked {
                joined.union(place(number), place(other));
            }
        }
        // By the first mesh of each, so that the order is that of the program.
        let mut found: Vec<(usize, Group)> = Vec::new();
        let numbers = in_line.iter();
        let mut numbers: Vec<_> = numbers
            .map(|(&one, asked)| (place(one), one, asked))
            .collect();
        numbers.sort_unstable_by_key(|&(place, number, _)| (place, number));
        for (place, number, asked) in numbers {
            let root = joined.find(place);
            let known = found.iter().position(|(other, _)| *other == root);
            let known = known.unwrap_or_else(|| {
                let group = Group {
                    meshes: BTreeSet::new(),
                    asked: BTreeSet::new(),
                    in_line: false,
                    clients: BTreeMap::new(),
                };
                found.push((root, group));
                found.len() - 1
            });
            let group = &mut found[known].1;
            group.meshes.insert(declared[place]);
            group.asked.insert(number);
            if let Some(calls) = clients.remove(&number) {
                group.clients.extend(calls);
            }
            group.in_line |= !asked.is_empty();
        }
        found.into_iter().map(|(_, group)| group).collect()
    }
}
