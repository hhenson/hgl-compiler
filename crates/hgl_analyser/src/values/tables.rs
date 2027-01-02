//! Lexical and projected typing tables. Bindings already live in the
//! module and are read through Program::binding_of (UNIT-10).

use crate::values::operands::SourceOperands;
use crate::values::written::OperandUses;
use easy_ext::ext;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use hgl_diagnostics::{Diagnostics, Location};

use super::{
    PackTypes, Selecting, SourceUse, dependent_packs::MemberFault, read_results::ResolvedWritten,
};
use crate::body::terms::{CollectionMode, Head, IterationKind, Match, Predicate, Primitive};
use crate::body::{
    BodyStore, OwnerId, OwnerRole, Site, Slot, Term, TermKey, Use, WrittenForm, walk,
};
use crate::program::{Binding, Declaration, LocalKind, Module, Program};
use crate::program_tables::{Index, InstanceSites};
use crate::types::{Argument, CallArguments, NamedKind, Signature, Type, WrittenType};

/// Immutable lexical facts shared across readers in this module (GEN-7).
#[derive(Clone, Copy)]
pub(super) struct Tables<'a> {
    /// What each written type means.
    pub(super) annotations: &'a HashMap<TermKey, &'a Type>,
    /// Explicit generic arguments by application (GEN-8).
    pub(super) applications: &'a HashMap<TermKey, &'a CallArguments>,
    /// Where each call is put whose candidate a generic parameter of the
    /// declaration being read selects, for each instance to select
    /// ([`Selecting`]). A `RefCell` lets a reader that holds
    /// the tables by a shared reference add to it.
    pub(super) selecting: &'a RefCell<Vec<Selecting>>,
}

impl<'a> Tables<'a> {
    /// The written type of `key`.
    pub(super) fn written_at(&self, key: TermKey) -> Option<&'a Type> {
        self.annotations.get(&key).copied()
    }
}

/// Lexical meanings of written types and explicit arguments (GEN-8).
pub(super) fn tables(
    module: &Module,
) -> (HashMap<TermKey, &Type>, HashMap<TermKey, &CallArguments>) {
    let annotations = module
        .annotation_keys
        .iter()
        .copied()
        .zip(module.annotations().map(|entry| &entry.ty))
        .collect();
    (annotations, module.applications().collect())
}

/// Module facts shared by bare readers outside a callable (GEN-3, GEN-8).
/// Each request has its own diagnostics and no parameters in scope.
pub(super) struct BareReaders<'a> {
    program: &'a Program,
    module: &'a Module,
    annotations: HashMap<TermKey, &'a Type>,
    applications: HashMap<TermKey, &'a CallArguments>,
    selecting: RefCell<Vec<Selecting>>,
    empty: Signature,
}

impl<'a> BareReaders<'a> {
    /// Index the module once for all requests in the batch.
    pub(super) fn new(program: &'a Program, module: &'a Module) -> Self {
        let (annotations, applications) = tables(module);
        Self {
            program,
            module,
            annotations,
            applications,
            selecting: RefCell::new(Vec::new()),
            empty: Signature {
                generics: Vec::new(),
                parameters: Vec::new(),
                result: None,
                reference: false,
            },
        }
    }

    /// Start a reading at the declaration or the request's stand-in.
    pub(super) fn reader<'r>(
        &'r self,
        declaration: &'r Declaration,
        diagnostics: &'r mut Diagnostics,
    ) -> super::Typer<'r> {
        self.signature_reader(declaration, &self.empty, diagnostics)
    }

    /// GEN-6: read a constraint with its generic parameters in scope.
    pub(super) fn signature_reader<'r>(
        &'r self,
        declaration: &'r Declaration,
        signature: &'r Signature,
        diagnostics: &'r mut Diagnostics,
    ) -> super::Typer<'r> {
        let scope = crate::TestCandidateScope::of(self.program, self.module, declaration.test_only);
        self.start(declaration, signature, scope, diagnostics)
    }

    /// Start a bare reading in the supplied view of operator candidates.
    pub(super) fn scoped_reader<'r>(
        &'r self,
        declaration: &'r Declaration,
        test_candidates: Option<crate::TestCandidateScope>,
        diagnostics: &'r mut Diagnostics,
    ) -> super::Typer<'r> {
        self.start(declaration, &self.empty, test_candidates, diagnostics)
    }

    fn start<'r>(
        &'r self,
        declaration: &'r Declaration,
        signature: &'r Signature,
        test_candidates: Option<crate::TestCandidateScope>,
        diagnostics: &'r mut Diagnostics,
    ) -> super::Typer<'r> {
        let found = Tables {
            annotations: &self.annotations,
            applications: &self.applications,
            selecting: &self.selecting,
        };
        let env = super::Env {
            test_candidates,
            ..super::Env::new(self.program, self.module, declaration, signature, found)
        };
        super::Typer::from_env(env, found.selecting, diagnostics)
    }
}

/// Applies body-level resolved `type(...)` annotations back to `module.written`
/// for non-generic declarations, tests, constants, and defaults so later passes
/// such as `sizes::applied_sizes` see concrete constant arguments (TYPE-18).
pub(super) fn apply_resolved_written(module: &mut Module, resolved: ResolvedWritten) {
    if resolved.is_empty() {
        return;
    }
    let mut latest = HashMap::new();
    let mut in_passes: HashMap<_, Vec<Type>> = HashMap::new();
    for (key, ty, in_pass) in resolved {
        if in_pass {
            in_passes.entry(key).or_default().push(ty);
        } else {
            latest.insert(key, ty);
        }
    }
    for slot in 0..module.annotation_keys.len() {
        let key = module.annotation_keys[slot];
        if let Some(ty) = latest.get(&key) {
            module.resolve_annotation(slot, ty.clone());
        }
        // CTRL-16: the table can store only one type at a source location, and
        // each pass has its own.
        let at = module.annotation(slot).at;
        if let Some(types) = in_passes.remove(&key) {
            let types = types.into_iter().map(|ty| WrittenType { at, ty });
            let of_owner = module.pass_types.entry(key.owner()).or_default();
            of_owner.extend(types);
        }
    }
}

/// GEN-7j, condition 2: what is written in one branch that a test of a type
/// selects ([`Program::types_in_branch`]).
pub(crate) struct BranchTypes<'p> {
    /// The types it writes, by term.
    pub(super) types: Vec<(TermKey, &'p WrittenType)>,
    /// The explicit generic arguments it gives, by application (GEN-8).
    pub(super) given: Vec<(TermKey, &'p CallArguments)>,
}

impl<'p> BranchTypes<'p> {
    /// Each type, where it is written: the annotations, then the generic
    /// arguments of the applications.
    pub(super) fn each(&self) -> impl Iterator<Item = (Location, &'p Type)> {
        let arguments = (self.given.iter())
            .flat_map(|(_, call)| &call.arguments)
            .filter_map(|(at, argument)| match argument {
                Argument::Type(ty) => Some((*at, ty)),
                _ => None,
            });
        let written = self.types.iter();
        written
            .map(|(_, written)| (written.at, &written.ty))
            .chain(arguments)
    }
}

/// CTRL-16: faults held until the selected branch reads the type.
pub(super) type GuardedPackFaults = HashMap<TermKey, (Location, MemberFault)>;

#[cfg(test)]
thread_local! {
    /// Number of full module indexes constructed on this test thread.
    pub(crate) static INDEX_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Where instances are written.
#[ext(InstanceSiteReads)]
impl InstanceSites {
    /// Index the lexical records of a module once.
    pub(super) fn new(module: &Module, store: &BodyStore) -> Self {
        #[cfg(test)]
        INDEX_BUILDS.set(INDEX_BUILDS.get() + 1);
        let mut variables = HashMap::<_, Vec<_>>::new();
        for (slot, (owner, _, usage)) in module.resolved_names().enumerate() {
            if matches!(
                usage.binding,
                Binding::Local {
                    kind: crate::LocalKind::Var,
                    ..
                }
            ) {
                variables.entry(owner).or_default().push(slot);
            }
        }
        Self {
            annotations: Index::new(store, &module.annotation_keys),
            applications: Index::new(store, &module.application_keys),
            variables,
        }
    }
}

/// Sites by region.
#[ext(IndexReads)]
impl Index {
    fn new(store: &BodyStore, keys: &[TermKey]) -> Self {
        let mut entries: Vec<_> = keys
            .iter()
            .enumerate()
            .map(|(slot, &key)| {
                let body = store.owner(key.owner());
                let order = body.origin(body.term_site(key.term())).source_order;
                (key.owner(), order, slot)
            })
            .collect();
        entries.sort_unstable();
        Self(entries)
    }

    /// A binary search at each end bounds even a discarded lambda read
    /// to the terms inside that use. No source positions enter the key.
    fn region(&self, store: &BodyStore, root: Site) -> impl Iterator<Item = usize> + '_ {
        #[cfg(test)]
        hgl_program::lookup::LEXICAL_LOOKUPS.set(hgl_program::lookup::LEXICAL_LOOKUPS.get() + 1);
        let origin = store.origin(root);
        let first = origin.source_order;
        let after = first.saturating_add(origin.written_node_count);
        let bound = |n| {
            self.0
                .partition_point(|&(owner, order, _)| (owner, order) < (root.owner, n))
        };
        self.0[bound(first)..bound(after)]
            .iter()
            .map(|&(_, _, slot)| slot)
    }
}

/// FN-7, GEN-8: use the two existing sorted indexes to restrict
/// dependency evidence to this discarded lambda, even in a large module.
/// Each record comes with its term, so a caller tests nesting by
/// owner and preorder (#1649).
pub(super) fn lambda_sites<'a>(
    program: &'a Program,
    module: usize,
    lambda: super::Written<'_>,
) -> (
    impl Iterator<Item = (TermKey, &'a WrittenType)>,
    impl Iterator<Item = (TermKey, &'a CallArguments)>,
) {
    let sites = &program.instance_sites[module];
    let unit = &program.modules[module];
    let store = &program.body_tree;
    (
        sites
            .annotations
            .region(store, lambda.site())
            .map(|i| (unit.annotation_keys[i], unit.annotation(i))),
        sites
            .applications
            .region(store, lambda.site())
            .map(|i| (unit.application_keys[i], unit.application(i))),
    )
}

/// The lexical records of a GEN-7 instance after substitution.
pub(super) struct Projected {
    /// Projected annotations, owned for the lifetime of the read.
    annotations: Vec<(TermKey, Type)>,
    /// Projected explicit call arguments.
    arguments: Vec<(TermKey, CallArguments)>,
    /// GEN-1: a result used where an ordinary type is needed.
    pub(super) absent_type_uses: HashMap<TermKey, Location>,
    /// CTRL-16: deferred faults in conditional branches.
    pub(super) guarded_pack_faults: GuardedPackFaults,
    /// ERR-9: the types that [`Self::forget_faulty_sizes`] made unknown, as
    /// they are with the arguments in place. What else is asked of one, such
    /// as the `requires` of a struct in it (GEN-3), does not turn on the size.
    pub(super) faulty_sizes: HashMap<TermKey, Type>,
    /// ERR-9, GEN-7j: annotations in unjudged branches whose written type can
    /// still fail a size check once a loop pass supplies its bindings (#5925).
    pub(super) branch_size_candidates: HashSet<TermKey>,
}

/// TYPE-10, TYPE-11: whether `ty` contains a list size, a window, or a struct
/// application that can still fail a size check once a loop pass supplies its
/// bindings.
fn may_fail_size_in_pass(ty: &Type) -> bool {
    ty.any_part(
        &|part| {
            matches!(
                part,
                Type::List { size: Some(_), .. }
                    | Type::RollingWindow { .. }
                    | Type::Named {
                        kind: NamedKind::Struct,
                        ..
                    }
            )
        },
        &|_| false,
    )
}

impl Projected {
    /// Borrow this instance's projected records for the shared typer.
    pub(super) fn tables(&self) -> (HashMap<TermKey, &Type>, HashMap<TermKey, &CallArguments>) {
        let written = self.annotations.iter().map(|(at, ty)| (*at, ty)).collect();
        let calls = self
            .arguments
            .iter()
            .map(|(at, call)| (*at, call))
            .collect();
        (written, calls)
    }

    /// ERR-9, GEN-7j: makes each type unknown that is written in an arm of
    /// `owner` that a test of a type selects, and whose size is at fault with
    /// what `map` gives the generic parameters (TYPE-10, TYPE-11). The reader
    /// of the arm tells the fault where the type is written. That a value does
    /// not fit such a type only follows from it, and is not told. The type
    /// itself stays in [`Self::faulty_sizes`]. Annotations in those arms whose
    /// written type can still fail in a later loop pass are kept in
    /// [`Self::branch_size_candidates`] so pass reads need not rescan `owner`
    /// (#5925).
    pub(super) fn forget_faulty_sizes(
        &mut self,
        program: &Program,
        owner: OwnerId,
        map: &[(Location, &Argument)],
    ) {
        if self.annotations.is_empty() {
            return;
        }
        for branch in unjudged_branches(program, owner) {
            let read = |key: TermKey| self.annotations.iter().any(|(at, _)| *at == key);
            let mut faulty = program.types_in_branch(branch, read).types;
            for &(key, written) in &faulty {
                if !self.faulty_sizes.contains_key(&key) && may_fail_size_in_pass(&written.ty) {
                    self.branch_size_candidates.insert(key);
                }
            }
            // The name is for the message alone, which the arm's reader writes.
            faulty.retain(|(_, written)| {
                super::sizes::branch_size(program, written, map, "").is_some()
            });
            for (key, ty) in &mut self.annotations {
                let key = *key;
                // Arms nest, and one met before has its type kept already.
                if faulty.iter().any(|(at, _)| *at == key) && !self.faulty_sizes.contains_key(&key)
                {
                    let projected = std::mem::replace(ty, Type::Unknown);
                    self.faulty_sizes.insert(key, projected);
                    self.branch_size_candidates.remove(&key);
                }
            }
        }
    }
}

/// UNIT-7: a default reads only its own annotations and applications,
/// with the enclosing owner's bindings.
pub(super) enum Projection<'a> {
    /// A full generic instance.
    Body(OwnerId),
    /// One omitted argument of a generic instance.
    Default(super::Written<'a>),
}

/// Project only this owner's lexical records, in the table's original order.
pub(super) fn project_instance(
    program: &Program,
    module: usize,
    scope: Projection<'_>,
    map: &[(Location, &Argument)],
    pack_types: &PackTypes,
    branches: &[Site],
    project: &dyn Fn(&Type) -> Type,
) -> Projected {
    let owner = &program.modules[module];
    let store = &program.body_tree;
    let region = match scope {
        Projection::Body(owner) => Site {
            owner,
            origin: store.owner(owner).at,
        },
        Projection::Default(value) => value.site(),
    };
    let fallback;
    let sites = if let Some(sites) = program.instance_sites.get(module) {
        sites
    } else {
        fallback = InstanceSites::new(owner, store);
        &fallback
    };
    let absent: Vec<_> = map
        .iter()
        .filter(|_| matches!(scope, Projection::Body(_)))
        .filter_map(|(at, argument)| matches!(argument, Argument::NoResult).then_some(*at))
        .collect();
    let needs_absent_type = |ty: &Type| {
        !absent.is_empty()
            && ty.any_part(
                &|part| matches!(part, Type::Parameter { at, .. } if absent.contains(at)),
                &|_| false,
            )
    };
    let mut guarded_pack_faults = HashMap::new();
    let mut project_written = |key, at: Location, ty: &Type| {
        if branches
            .iter()
            .any(|&branch| store.contains_term(branch, key))
            && let Err(fault) = pack_types.project(ty, map)
        {
            guarded_pack_faults.entry(key).or_insert((at, fault));
            return Type::Unknown;
        }
        project(ty)
    };
    let mut absent_type_uses = HashMap::new();
    let projected: Vec<_> = sites
        .annotations
        .region(store, region)
        .map(|index| {
            let key = owner.annotation_keys[index];
            let written = owner.annotation(index);
            if needs_absent_type(&written.ty) {
                absent_type_uses.insert(key, written.at);
            }
            (key, project_written(key, written.at, &written.ty))
        })
        .collect();
    let projected_calls: Vec<_> = sites
        .applications
        .region(store, region)
        .map(|index| {
            let at_key = owner.application_keys[index];
            let call = owner.application(index);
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
                        // GEN-10: a standalone pack in a generic argument
                        // list is a splice. The call reader expands it
                        // after identifying the receiving pack.
                        Argument::Type(Type::Parameter { at, .. })
                            if pack_types.bindings().iter().any(|(pack, _)| pack == at) =>
                        {
                            argument.clone()
                        }
                        Argument::Type(ty) => {
                            if needs_absent_type(ty) {
                                absent_type_uses.entry(at_key).or_insert(*at);
                            }
                            // TYPE-25.7: the parameter it is given to can
                            // stand in a key.
                            Argument::Type(
                                pack_types
                                    .place_argument(ty, map, |ty| project_written(at_key, *at, ty)),
                            )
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
                    declined: call.declined.clone(),
                },
            )
        })
        .collect();
    Projected {
        annotations: projected,
        arguments: projected_calls,
        absent_type_uses,
        guarded_pack_faults,
        faulty_sizes: HashMap::new(),
        branch_size_candidates: HashSet::new(),
    }
}

/// TYPE-5: project only the field's own annotations and calls. A nested
/// default can still consult the enclosing module's other lexical entries.
pub(super) fn field_default<R>(
    owner: &Module,
    initialized: super::Written<'_>,
    active: bool,
    map: &[(Location, &Argument)],
    project: impl Fn(&Type) -> Type,
    read: impl FnOnce(Tables<'_>) -> R,
) -> R {
    project_operand(
        owner,
        &[initialized],
        active,
        |argument| crate::substitution::placed_with(argument, map, &project),
        &project,
        read,
    )
}

/// Whether a term lies under one of `roots`. Each root's written subtree
/// is a preorder range of its owner; nested roots merge into the range
/// that holds them, so one search answers each term, however many roots
/// there are (TYPE-18).
fn subtrees<'r>(roots: &'r [super::Written<'_>]) -> impl Fn(TermKey) -> bool + 'r {
    let mut ranges: Vec<(crate::body::OwnerId, std::ops::Range<u32>)> = roots
        .iter()
        .map(|root| (root.owner, root.store.subtree(root.site())))
        .collect();
    ranges.sort_by_key(|(owner, range)| (*owner, range.start, std::cmp::Reverse(range.end)));
    ranges.dedup_by(|inner, outer| inner.0 == outer.0 && inner.1.end <= outer.1.end);
    let store = roots.first().map(|root| root.store);
    move |key| {
        let Some(store) = store else {
            return false;
        };
        let site = store.term_site(key);
        let order = store.origin(site).source_order;
        let after = ranges.partition_point(|(owner, range)| {
            #[cfg(test)]
            PROJECTION_PROBES.set(PROJECTION_PROBES.get() + 1);
            (*owner, range.start) <= (site.owner, order)
        });
        after > 0 && {
            let (owner, range) = &ranges[after - 1];
            *owner == site.owner && range.contains(&order)
        }
    }
}

#[cfg(test)]
thread_local! {
    /// Root ranges [`subtrees`] compares a term with.
    pub(crate) static PROJECTION_PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// TYPE-18, TYPE-5: project annotations and explicit generic arguments
/// inside the operand and its replayed initializers (GEN-7 D2, I3).
/// A field default also expands its enclosing struct's packs (GEN-10).
pub(super) fn project_operand<R>(
    owner: &Module,
    initialized: &[super::Written<'_>],
    instance: bool,
    project_argument: impl Fn(&Argument) -> Argument,
    project: impl Fn(&Type) -> Type,
    read: impl FnOnce(Tables<'_>) -> R,
) -> R {
    let (mut written, mut calls) = tables(owner);
    let within = subtrees(initialized);
    let within = |key: TermKey| instance && within(key);
    // A written type or call argument in the expression can refer to
    // the struct's generic parameters, just as its local values can.
    let types: Vec<_> = written
        .iter()
        .filter(|&(&at, _)| within(at))
        .map(|(&at, ty)| (at, project(ty)))
        .collect();
    written.extend(types.iter().map(|(at, ty)| (*at, ty)));
    let applied_calls: Vec<_> = calls
        .iter()
        .filter(|&(&at, _)| within(at))
        .map(|(&at, call)| {
            (
                at,
                CallArguments {
                    at: call.at,
                    arguments: call
                        .arguments
                        .iter()
                        .map(|(at, argument)| (*at, project_argument(argument)))
                        .collect(),
                    declined: call.declined.clone(),
                },
            )
        })
        .collect();
    calls.extend(applied_calls.iter().map(|(at, call)| (*at, call)));

    read(Tables {
        annotations: &written,
        applications: &calls,
        selecting: &RefCell::new(Vec::new()),
    })
}

/// What typing recorded in a region or a branch.
#[ext(BranchTables)]
impl Program {
    /// GEN-7j: where each branch of `owner` stands that a test of a type
    /// selects and no reading of the declaration has judged: an instance
    /// that selects it judges it.
    pub(crate) fn unjudged_branch_places(&self, owner: OwnerId) -> Vec<Location> {
        let branches = unjudged_branches(self, owner).into_iter();
        branches.map(|branch| place(self, branch)).collect()
    }

    /// Positions in publication order. A cold query can run before the
    /// body indexes exist. It still selects by owner (TYPE-18).
    pub(crate) fn lexical_slots(&self, root: Site, annotations: bool) -> Vec<usize> {
        let store = &self.body_tree;
        let module = super::typer::required(
            self.module_by_header[store.owner(root.owner).key.file as usize],
        );
        if let Some(sites) = self.instance_sites.get(module) {
            let index = if annotations {
                &sites.annotations
            } else {
                &sites.applications
            };
            let mut slots: Vec<_> = index.region(store, root).collect();
            slots.sort_unstable();
            slots
        } else {
            let unit = &self.modules[module];
            let keys = if annotations {
                &unit.annotation_keys
            } else {
                &unit.application_keys
            };
            keys.iter()
                .enumerate()
                .filter_map(|(slot, &key)| store.contains_term(root, key).then_some(slot))
                .collect()
        }
    }

    /// GEN-3: the types a declaration or test writes, each where it is
    /// written: its annotations, then the generic arguments of its calls
    /// and of the functions it gives by name (GEN-8). Those in a branch that
    /// a test of a type selects, `branches`, are [`Self::types_in_branch`]'s.
    pub(crate) fn owner_types(
        &self,
        owner: OwnerId,
        branches: Vec<Site>,
    ) -> impl Iterator<Item = (Location, &Type)> {
        let origin = self.body_tree.owner(owner).at;
        self.site_types(Site { owner, origin }, branches)
    }

    /// GEN-7: [`Program::owner_types`] inside one use of `owner`, its body,
    /// but for those in a branch that only an instance selects (GEN-7j).
    pub(crate) fn types_in(
        &self,
        owner: OwnerId,
        used: crate::body::Use,
    ) -> impl Iterator<Item = (Location, &Type)> {
        let origin = used.at;
        self.site_types(Site { owner, origin }, unjudged_branches(self, owner))
    }

    /// The types written inside `site`, as [`Program::owner_types`] gives them.
    pub(crate) fn site_types(
        &self,
        site: Site,
        branches: Vec<Site>,
    ) -> impl Iterator<Item = (Location, &Type)> {
        let unit = super::required(self.module_of(site.owner));
        let judged = move |key: TermKey| {
            !(branches.iter()).any(|&branch| self.body_tree.contains_term(branch, key))
        };
        let annotations: Vec<_> = self
            .lexical_slots(site, true)
            .into_iter()
            .filter(|&slot| judged(unit.annotation_keys[slot]))
            .collect();
        let applications: Vec<_> = self
            .lexical_slots(site, false)
            .into_iter()
            .filter(|&slot| judged(unit.application_keys[slot]))
            .collect();
        let arguments = applications
            .into_iter()
            .flat_map(|slot| &unit.application(slot).arguments)
            .filter_map(|(at, argument)| match argument {
                Argument::Type(ty) => Some((*at, ty)),
                _ => None,
            });
        annotations
            .into_iter()
            .map(|slot| unit.annotation(slot))
            .map(|written| (written.at, &written.ty))
            .chain(arguments)
    }

    /// GEN-7j, condition 2: the annotations and the applications written in
    /// the branch at `site`, which a test of a type has selected, of those
    /// that `judged` admits ([`Self::written_in_branch`]).
    pub(crate) fn types_in_branch(
        &self,
        site: Site,
        mut judged: impl FnMut(TermKey) -> bool,
    ) -> BranchTypes<'_> {
        let unit = super::required(self.module_of(site.owner));
        let annotations = self
            .lexical_slots(site, true)
            .into_iter()
            .map(|slot| (unit.annotation_keys[slot], unit.annotation(slot)))
            .filter(|&(key, _)| judged(key))
            .collect();
        let applications = self
            .lexical_slots(site, false)
            .into_iter()
            .map(|slot| (unit.application_keys[slot], unit.application(slot)))
            .filter(|&(key, _)| judged(key))
            .collect();
        BranchTypes {
            types: annotations,
            given: applications,
        }
    }

    /// Whether a term is written in `branch`, a branch that a test of a type
    /// selects, and in none inside it that another test selects.
    pub(crate) fn written_in_branch(&self, branch: Site) -> impl Fn(TermKey) -> bool {
        let store = &self.body_tree;
        let inside: Vec<_> = type_test_branches(self, branch.owner)
            .into_iter()
            .filter(|&other| other != branch && store.contains_site(branch, other))
            .collect();
        move |key| {
            store.contains_term(branch, key)
                && !(inside.iter()).any(|&inner| store.contains_term(inner, key))
        }
    }

    /// CTRL-16, UNIT-13: whether a term is written in a branch that the
    /// declaration's own reading never selects, which nothing reads.
    pub(crate) fn in_skipped_branch(&self, key: TermKey) -> bool {
        let judged = self.judged_branches.borrow();
        let skipped = self.skipped_branches.borrow();
        (skipped.iter()).any(|branch| {
            branch.owner == key.owner()
                && !judged.contains(branch)
                && self.body_tree.contains_term(*branch, key)
        })
    }

    /// FN-4, FN-17: preserve resolution order across dependent statements.
    pub(crate) fn variable_uses(
        &self,
        owner: OwnerId,
    ) -> impl Iterator<Item = (Location, Location)> {
        let header = self.body_tree.owner(owner).key.file as usize;
        let module = super::typer::required(self.module_by_header[header]);
        let unit = &self.modules[module];
        self.instance_sites[module]
            .variables
            .get(&owner)
            .into_iter()
            .flatten()
            .filter_map(|&slot| {
                let usage = unit.resolved_name(slot);
                let Binding::Local { at, .. } = usage.binding else {
                    return None;
                };
                Some((at, usage.at))
            })
    }

    /// GEN-7: annotations inside one body use, in publication order, but for
    /// those of [`Self::types_in_branch`].
    pub(crate) fn annotations_in(
        &self,
        owner: OwnerId,
        used: crate::body::Use,
    ) -> impl Iterator<Item = &WrittenType> {
        let unit = super::typer::required(self.module_of(owner));
        let branches = unjudged_branches(self, owner);
        self.lexical_slots(
            Site {
                owner,
                origin: used.at,
            },
            true,
        )
        .into_iter()
        .filter(move |&slot| {
            let key = unit.annotation_keys[slot];
            !(branches.iter()).any(|&branch| self.body_tree.contains_term(branch, key))
        })
        .map(|slot| unit.annotation(slot))
    }

    /// GEN-17: annotations before GEN-8 applications, both in publication
    /// order. Requirements and CTRL-16 branches have their own checks.
    pub(crate) fn pack_member_types(&self, owner: OwnerId) -> impl Iterator<Item = &Type> {
        let store = &self.body_tree;
        let body = store.owner(owner);
        let unit = super::typer::required(self.module_of(owner));
        let root = Site {
            owner,
            origin: body.at,
        };
        let branches = std::cell::OnceCell::new();
        let annotations = self
            .lexical_slots(root, true)
            .into_iter()
            .map(move |i| (unit.annotation_keys[i], &unit.annotation(i).ty));
        let arguments = self
            .lexical_slots(root, false)
            .into_iter()
            .flat_map(move |i| {
                unit.application(i)
                    .arguments
                    .iter()
                    .filter_map(move |(_, arg)| match arg {
                        Argument::Type(ty) => Some((unit.application_keys[i], ty)),
                        _ => None,
                    })
            });
        annotations.chain(arguments).filter_map(move |(key, ty)| {
            if body.parents.root(key.term()) == Some(Slot::Requires)
                || !ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false)
                || branches
                    .get_or_init(|| selected_branches(self, owner))
                    .iter()
                    .any(|&branch| store.contains_term(branch, key))
            {
                return None;
            }
            Some(ty)
        })
    }
}

/// Where `site` is written.
pub(super) fn place(program: &Program, site: Site) -> Location {
    let store = &program.body_tree;
    let body = store.owner(site.owner);
    let file = store.files[body.key.file as usize].file;
    Location::new(file, body.origin(site.origin).span)
}

/// The written site of `branch`, a branch of a conditional in `owner`.
pub(super) fn branch_site(program: &Program, owner: OwnerId, branch: Use) -> Site {
    Site {
        owner,
        origin: walk::own(program.body_tree.owner(owner), branch).at,
    }
}

/// CTRL-16: whether an `if` on `guard` composes the branch it selects in any
/// body: "`if key in arg_keys(Ps)`" does, and so does one whose condition is "a
/// constant expression that holds a test of a type" (EXPR-34).
pub(super) fn selects_branch(program: &Program, owner: OwnerId, guard: Use) -> bool {
    let body = program.body_tree.owner(owner);
    walk::form(body, walk::ungrouped(body, guard)) == WrittenForm::PackKeyMembership
        || tests_a_type(program, owner, guard)
}

/// CTRL-16: whether source diagnostics and written pack lookups wait for
/// an arm to be read, including compound membership in a loop body.
pub(super) fn defers_branch_reports(program: &Program, owner: OwnerId, guard: Use) -> bool {
    selects_branch(program, owner, guard)
        || loop_pack_guard(program, owner, guard)
        || loop_name_guard(program, owner, guard)
}

/// CTRL-16: a guard that reads an enclosing loop's first name may select
/// an arm in a field pass. Keep each arm's reports at that arm until the
/// body reader knows whether the loop supplies a field name or a value.
pub(super) fn loop_name_guard(program: &Program, owner: OwnerId, guard: Use) -> bool {
    let names: Vec<_> = enclosing_loops(program, owner, guard)
        .filter_map(|term| match term {
            Term::Iterate { binders, .. } => binders.first()?.name.as_ref().map(|name| name.span),
            _ => None,
        })
        .collect();
    if names.is_empty() {
        return false;
    }
    let mut uses_name = false;
    for part in program.operand_use(owner, guard).retain().operations() {
        // CTRL-16: a projection can read a constant enum member or entry.
        // Its base and index still undergo the local binding checks below.
        if part.callee().is_some() {
            return false;
        }
        if part.is_name()
            && let Some(Binding::Local { at, kind, .. }) = program.binding_of(owner, part.used)
        {
            if *kind == LocalKind::GenericParameter {
                continue;
            }
            if *kind != LocalKind::Iteration || !names.contains(&at.span) {
                return false;
            }
            uses_name = true;
        }
    }
    uses_name
}

/// GEN-17c: whether a condition asks for a type pack's key.
pub(super) fn holds_pack_membership(store: &BodyStore, owner: OwnerId, guard: Use) -> bool {
    let body = store.owner(owner);
    walk::written(body, [guard])
        .into_iter()
        .any(|part| body.origin(part.site).form == WrittenForm::PackKeyMembership)
}

/// CTRL-16: a compound membership guard in a loop body can select an arm
/// once the field layout is known. The body reader admits both arms when
/// the loop or the guard calls for runtime checks.
pub(super) fn loop_pack_guard(program: &Program, owner: OwnerId, guard: Use) -> bool {
    enclosing_loops(program, owner, guard).next().is_some()
        && holds_pack_membership(&program.body_tree, owner, guard)
}

/// The statement loops whose bodies contain this condition.
fn enclosing_loops(program: &Program, owner: OwnerId, guard: Use) -> impl Iterator<Item = &Term> {
    let body = program.body_tree.owner(owner);
    let parent = |child: Use| body.parents.parent(child.term);
    std::iter::successors(parent(guard), move |(child, _)| parent(*child)).filter_map(
        move |(parent, edge)| {
            let term = body.term(parent.term);
            (edge == walk::Edge::Body
                && matches!(
                    term,
                    Term::Iterate {
                        kind: IterationKind::Each,
                        collect: CollectionMode::Nothing,
                        ..
                    }
                ))
            .then_some(term)
        },
    )
}

/// EXPR-34, CTRL-16: whether `condition` holds a test of a type. Where it is a
/// constant expression, one branch is selected. The typer alone tells that,
/// and judges both branches where it is not (`Typer::conditional`).
fn tests_a_type(program: &Program, owner: OwnerId, condition: Use) -> bool {
    let body = program.body_tree.owner(owner);
    walk::written(body, [condition]).into_iter().any(|part| {
        matches!(
            body.term(part.term),
            Term::Apply {
                head: Head::Primitive(Primitive::Predicate(Predicate::Is)),
                inputs,
            } if inputs.first().is_some_and(|left| names_type(program, owner, left.value))
        )
    })
}

/// EXPR-34: whether `used`, the left side of an `is`, "names a type": the
/// written-type pass has recorded one there, and it is no call, which records
/// the type that it constructs.
pub(super) fn names_type(program: &Program, owner: OwnerId, used: Use) -> bool {
    let body = program.body_tree.owner(owner);
    let own = walk::own(body, walk::ungrouped(body, used));
    program.written_of(owner, used).is_some()
        && !matches!(
            body.term(own.term),
            // GEN-14: a run that may be a construction is a selection.
            Term::Apply {
                head: Head::Callable(_),
                ..
            } | Term::Select { .. }
        )
}

/// CTRL-16: written branch sites whose source diagnostics and pack lookups
/// are checked where their arms are read ([`defers_branch_reports`]).
pub(crate) fn selected_branches(program: &Program, owner: OwnerId) -> Vec<Site> {
    branches_on(program, owner, defers_branch_reports)
}

/// GEN-7j, condition 2: the branches of [`selected_branches`] that a test of a
/// type selects. "D1 to D4 judge neither branch": the types written in one are
/// judged where it is selected.
pub(super) fn type_test_branches(program: &Program, owner: OwnerId) -> Vec<Site> {
    branches_on(program, owner, tests_a_type)
}

/// Those of [`type_test_branches`] that no reading of the declaration itself
/// has judged ([`Program::judged_branches`]), once the bodies are read. A body
/// that is left unread has judged nothing written in it, and is one such
/// region whole ([`Program::left_out`]).
pub(super) fn unjudged_branches(program: &Program, owner: OwnerId) -> Vec<Site> {
    if program.left_out.contains(&owner) {
        let body = program.body_tree.owner(owner);
        let block = match body.declaration.role {
            OwnerRole::Test | OwnerRole::Example => Some(body.at),
            _ => body.root(Slot::Body).map(|root| root.at),
        };
        return Vec::from_iter(block.map(|origin| Site { owner, origin }));
    }
    let mut branches = type_test_branches(program, owner);
    let judged = program.judged_branches.borrow();
    branches.retain(|branch| !judged.contains(branch));
    branches
}

/// The loops and the comprehensions written in `owner`, in source order.
pub(super) fn iterations(program: &Program, owner: OwnerId) -> Vec<SourceUse> {
    let body = program.body_tree.owner(owner);
    walk::written(body, walk::roots(body))
        .into_iter()
        .filter(|node| matches!(body.term(node.term), Term::Iterate { .. }))
        .map(|node| written_use(program, owner, &node))
        .collect()
}

/// The operand of `node`, written in `owner`.
fn written_use(program: &Program, owner: OwnerId, node: &walk::Written) -> SourceUse {
    let used = Use {
        term: node.term,
        at: node.site,
    };
    program.operand_use(owner, used).retain()
}

/// EXPR-34, CTRL-16: the conditionals written in `owner` whose condition holds a
/// test of a type, in source order.
pub(super) fn type_test_conditionals(program: &Program, owner: OwnerId) -> Vec<SourceUse> {
    conditionals_on(program, owner, tests_a_type)
        .map(|node| written_use(program, owner, &node))
        .collect()
}

/// CTRL-16: the conditionals written in `owner` on `key in arg_keys(Ps)`, and
/// those in a loop, whose passes can decide them, that hold no test of a type,
/// in source order.
pub(super) fn pack_key_conditionals(program: &Program, owner: OwnerId) -> Vec<SourceUse> {
    let on_key = |program: &Program, owner: OwnerId, guard: Use| {
        !tests_a_type(program, owner, guard)
            && (selects_branch(program, owner, guard)
                || enclosing_loops(program, owner, guard).next().is_some())
    };
    conditionals_on(program, owner, on_key)
        .map(|node| written_use(program, owner, &node))
        .collect()
}

/// The conditionals written in `owner` whose guard is one that `selects`
/// admits, in source order.
fn conditionals_on(
    program: &Program,
    owner: OwnerId,
    selects: fn(&Program, OwnerId, Use) -> bool,
) -> impl Iterator<Item = walk::Written> {
    let body = program.body_tree.owner(owner);
    let written = walk::written(body, walk::roots(body)).into_iter();
    written.filter(move |node| {
        let Term::Select { arms, .. } = body.term(node.term) else {
            return false;
        };
        let test = arms.first().map(|arm| &arm.test);
        body.origin(node.site).form == WrittenForm::If
            && matches!(test, Some(Match::Boolean(test)) if selects(program, owner, *test))
    })
}

/// The written branch sites of the conditionals in `owner` whose guard is one
/// that `selects` admits.
fn branches_on(
    program: &Program,
    owner: OwnerId,
    selects: fn(&Program, OwnerId, Use) -> bool,
) -> Vec<Site> {
    let store = &program.body_tree;
    let body = store.owner(owner);
    let mut branches = Vec::new();
    let extras = walk::extras(body);
    for node in conditionals_on(program, owner, selects) {
        if let Term::Select { arms, .. } = body.term(node.term) {
            for used in arms.iter().map(|arm| arm.body).chain(
                extras
                    .get(&node.site)
                    .into_iter()
                    .flat_map(|extra| extra.iter().copied()),
            ) {
                let origin = walk::own(body, used).at;
                if body.origin(origin).is_written() {
                    branches.push(Site { owner, origin });
                }
            }
        }
    }
    for &child in &body.children {
        branches.extend(branches_on(program, child, selects));
    }
    branches
}
