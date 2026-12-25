//! The types written in a branch that a test of a type selects (GEN-7j,
//! condition 2): "The one selected is judged here alone". Part of [`super`].
//!
//! Two readers ask. The instance walk ([`super::instances`]) reaches every
//! instance, and reads the conditions alone, with the instance's arguments and
//! the keys of its packs, for the branches they select ([`InstanceBranches`]).
//! The reading of an instance's body judges the branch where it reads it
//! ([`Typer::branch_types`]); the walk asks for one where a condition reads
//! what only it has, the name of a field.

use std::cell::RefCell;
use std::rc::Rc;

use hgl_diagnostics::{Diagnostics, Location};
use hgl_source::FileId;

use crate::body::{OwnerId, Site, TermKey};
use crate::instance::CheckedInstance;
use crate::program::{Binding, LocalKind, Program};
use crate::types::{Argument, Detail, GenericKind, GenericParameter, Type};
use crate::values::dependent_packs::PackTypes;
use crate::values::fit::whole;
use crate::values::operands::ungrouped;
use crate::values::pack_entries::{pack_key_argument, pack_operand};
use crate::values::tables::{BranchTypes, Tables};
use crate::values::{Env, PackInputs, SourceUse, Typer, candidates, instance_types, sizes, tables};

use super::instances::{Made, MakingCall, MakingPath, applied_in};

impl Typer<'_> {
    /// Reports what makes a type written in a branch of `owner` none in this
    /// instance: its deltas (TYPE-16), a `signal` in it and what a pack spread
    /// in it holds (GEN-7 I10, I11), and its keys (TYPE-1, TYPE-14). True
    /// where nothing does. `written` is what the branch writes, which holds the
    /// terms that `within` admits.
    pub(super) fn branch_types_stand(
        &mut self,
        owner: OwnerId,
        written: &BranchTypes<'_>,
        within: impl Fn(TermKey) -> bool,
    ) -> bool {
        let program = self.env.program;
        let given: Vec<(Location, Argument)> = self
            .env
            .instance()
            .iter()
            .chain(self.flow.bound())
            .cloned()
            .collect();
        let map: Vec<_> = given.iter().map(|(at, argument)| (*at, argument)).collect();
        let none = PackTypes::new(&[], &[]);
        let packs = self.env.inputs.type_packs.unwrap_or(&none);
        let generics = &self.env.signature.generics;
        let reports = faults(program, (owner, generics), written, within, (&map, packs));
        for report in reports.as_slice() {
            self.results.diagnostics.emit(report.clone());
        }
        !reports.has_errors()
    }

    /// GEN-3: leaves the structs that `ty` applies, a type written at `at` in
    /// a selected branch, to the instance walk, which holds what their own
    /// fields apply to its `requires`, at any depth.
    pub(super) fn follow_branch_type(&mut self, at: Location, ty: &Type) {
        if followed(ty) {
            self.results.record_branch_type(at, ty);
        }
    }

    /// CTRL-16: notes that the declaration's own reading does not select
    /// `branch`, so that what is written there is no dependency (UNIT-13).
    pub(in crate::values) fn skip_branch(&mut self, branch: &SourceUse) {
        if self.env.instance().is_empty() && !self.modes.naming_tests() {
            let program = self.env.program;
            let site = tables::branch_site(program, branch.owner, branch.used);
            program.skipped_branches.borrow_mut().insert(site);
        }
    }
}

/// The first kind of fault in the types that `written` holds, of a branch of
/// `owner`, with what an instance gives the generic parameters `generics`.
fn faults(
    program: &Program,
    (owner, generics): (OwnerId, &[GenericParameter]),
    written: &BranchTypes<'_>,
    within: impl Fn(TermKey) -> bool,
    (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
) -> Diagnostics {
    let project = |ty: &Type| packs.project(ty, map).ok();
    let mut reports = Diagnostics::new();
    crate::type_values::written_deltas(program, owner, &within, project, &mut reports);
    if !reports.has_errors() {
        let type_packs: Vec<Location> = generics
            .iter()
            .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
            .map(|generic| generic.at)
            .collect();
        let given = (map, &type_packs[..]);
        instance_types::written_types(program, written.each(), given, project, &mut reports);
    }
    if !reports.has_errors() {
        crate::key_types::written_keys(program, owner, &within, project, &mut reports);
    }
    reports
}

/// The generic declarations with a branch that only an instance selects by a
/// test of a type. Fed to the instance walk.
pub(super) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            let generic = matches!(unit.details.get(declaration),
                Some(Detail::Callable(signature)) if !signature.generics.is_empty());
            if generic && !tables::unjudged_branches(program, declared.typing_owner()).is_empty() {
                found.push((module, declaration));
            }
        }
    }
    found
}

/// CTRL-16, GEN-7j: the branches of `callee` that an `instantiate` request
/// does not select, or leaves open, of those that a test of a type selects.
/// `map` and `packs` are what the request gives the generic parameters; one
/// that it leaves out has what a call gives it (GEN-2d).
pub(crate) fn branches_left_out(
    program: &Program,
    callee: (usize, usize),
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Vec<Site> {
    let completed = completed(program, callee, map);
    let map: Vec<_> = completed.iter().map(|(at, given)| (*at, given)).collect();
    InstanceBranches::of(program, callee, &map, packs).left_out
}

/// GEN-2d: `map` with what a call that writes the same arguments takes for the
/// parameters left out: what `requires` binds, and then the defaults.
fn completed(
    program: &Program,
    callee: (usize, usize),
    map: &[(Location, &Argument)],
) -> Vec<(Location, Argument)> {
    let unit = &program.modules[callee.0];
    let declared = &unit.declarations[callee.1];
    let Some(Detail::Callable(signature)) = unit.details.get(callee.1) else {
        return Vec::new();
    };
    let given = |at| map.iter().find(|(own, _)| *own == at);
    let mut found: Vec<Option<Argument>> = (signature.generics.iter())
        .map(|generic| given(generic.at).map(|(_, argument)| (*argument).clone()))
        .collect();
    if found.contains(&None) {
        let (written, calls) = tables::tables(unit);
        let selecting = RefCell::new(Vec::new());
        let tables = Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        };
        let env = Env::new(program, unit, declared, signature, tables);
        // The request reports what is wrong with a default.
        let mut silent = Diagnostics::new();
        let mut typer = Typer::from_env(env, &selecting, &mut silent);
        let none = (&[][..], &[][..]);
        typer.complete_function_bindings(declared.at, callee, signature, none, &mut found, None);
    }
    (signature.generics.iter().zip(found))
        .filter_map(|(generic, argument)| Some((generic.at, argument?)))
        .collect()
}

/// The keys that the loops around a branch have in one pass, outermost first,
/// each with where the loop declares its name (GEN-17).
type Pass = Vec<(Location, Argument)>;

/// The branches that tests of a type select in one instance, as its arguments
/// alone tell (CTRL-16, GEN-7j condition 2).
pub(super) struct InstanceBranches {
    /// Those it judges, each with the pass that selects it.
    selected: Vec<(Site, Pass)>,
    /// Those that only a reading of the body can select: the condition reads
    /// the name of a field, or a number of a range.
    read: Vec<Site>,
    /// The others: not selected, or left open by an `instantiate` request.
    left_out: Vec<Site>,
}

/// What a condition that holds a test of a type selects (CTRL-16).
enum Selects {
    /// The branch where it holds, or the one where it does not.
    One(bool),
    /// It is no constant expression: each instance judges both branches.
    Both,
    /// It names an argument that is left open.
    Open,
    /// Only a reading of the body tells.
    Read,
}

/// GEN-17: a loop over `arg_keys(Ps)`.
struct KeyLoop {
    /// What it repeats.
    body: Site,
    /// Where it declares its name.
    name: Location,
    /// The keys, in order. `None` where the pack is not known.
    keys: Option<Vec<Argument>>,
}

impl InstanceBranches {
    /// Reads the conditions of `callee` that no reading of the declaration has
    /// decided, with the arguments `map` and the packs `packs`.
    pub(super) fn of(
        program: &Program,
        (module, declaration): (usize, usize),
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
    ) -> Self {
        let unit = &program.modules[module];
        let declared = &unit.declarations[declaration];
        let owner = declared.typing_owner();
        let mut branches = Self {
            selected: Vec::new(),
            read: Vec::new(),
            left_out: tables::unjudged_branches(program, owner),
        };
        let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
            return branches;
        };
        if branches.left_out.is_empty() {
            return branches;
        }
        let signature = candidates::in_instance(signature, map);
        let (written, calls) = tables::tables(unit);
        let selecting = RefCell::new(Vec::new());
        let found = Tables {
            annotations: &written,
            applications: &calls,
            selecting: &selecting,
        };
        let mut env = Env::new(program, unit, declared, &signature, found);
        env.inputs.type_packs = Some(packs);
        env.inputs.pack_inputs = Some(PackInputs {
            values: &[],
            types: packs,
        });
        let loops = key_loops(program, owner, env.file, packs);
        // Outer conditionals come first, so what is around one is known.
        for conditional in tables::type_test_conditionals(program, owner) {
            let site = tables::branch_site(program, owner, conditional.used);
            let Some(guard) = conditional.guard().map(ungrouped) else {
                continue;
            };
            for pass in passes(program, &loops, site) {
                let Some(in_read) = branches.reaches(program, site, &pass) else {
                    continue;
                };
                let given = with_pass(map, &pass);
                let arguments = given.iter().map(|(at, given)| (*at, (*given).clone()));
                let env = env.clone().with_arguments(arguments.collect());
                let mut silent = Diagnostics::new();
                let mut typer = Typer::from_env(env, found.selecting, &mut silent);
                let selects = typer.selects(&guard, &given, packs);
                for holds in [true, false] {
                    let Some(branch) = conditional.branch(holds) else {
                        continue;
                    };
                    let branch = tables::branch_site(program, owner, branch.used);
                    match selects {
                        Selects::Open => {}
                        Selects::One(selected) if selected != holds => {}
                        Selects::One(_) | Selects::Both if !in_read => {
                            branches.selected.push((branch, pass.clone()));
                        }
                        _ => branches.read.push(branch),
                    }
                }
            }
        }
        let (selected, read) = (&branches.selected, &branches.read);
        // One that the declaration judged is not judged again.
        let unjudged = std::mem::take(&mut branches.left_out);
        let known = |site: &Site| read.contains(site) || selected.iter().any(|(at, _)| at == site);
        branches.left_out = unjudged.iter().copied().filter(|at| !known(at)).collect();
        branches.selected.retain(|(at, _)| unjudged.contains(at));
        branches.read.retain(|at| unjudged.contains(at));
        branches
    }

    /// Whether the instance reads what is written at `site` in `pass`: every
    /// branch around it is selected there. Gives whether one of them is left to
    /// the reading of the body.
    fn reaches(&self, program: &Program, site: Site, pass: &Pass) -> Option<bool> {
        let mut in_read = false;
        for &around in &self.left_out {
            if !program.body_tree.contains_site(around, site) {
                continue;
            }
            // The loops around the outer branch are the first of these.
            let mut selected = self.selected.iter();
            if self.read.contains(&around) {
                in_read = true;
            } else if !selected.any(|(at, outer)| *at == around && pass.starts_with(outer)) {
                return None;
            }
        }
        Some(in_read)
    }

    /// Whether only a reading of the body selects one of the branches.
    pub(super) fn needs_reading(&self) -> bool {
        !self.read.is_empty()
    }

    /// Whether each instance judges the term, which is in no branch that a test
    /// of a type selects.
    pub(super) fn leave_to_each_instance(&self, program: &Program, key: TermKey) -> bool {
        let selected = self.selected.iter().map(|(branch, _)| branch);
        !(selected.chain(&self.read).chain(&self.left_out))
            .any(|&branch| program.body_tree.contains_term(branch, key))
    }

    /// The first fault in the types of a selected branch: its deltas, what
    /// makes a type none, its keys (as [`Typer::branch_types_stand`]) and its
    /// sizes (TYPE-10, TYPE-11). One rejects the instance (ERR-9).
    pub(super) fn reports(
        &self,
        program: &Program,
        (module, declaration): (usize, usize),
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
    ) -> Diagnostics {
        let unit = &program.modules[module];
        let Some(Detail::Callable(signature)) = unit.details.get(declaration) else {
            return Diagnostics::new();
        };
        let name = &unit.declarations[declaration].name;
        for (branch, pass) in &self.selected {
            let map = &with_pass(map, pass)[..];
            let within = program.written_in_branch(*branch);
            let written = program.types_in_branch(*branch, &within);
            let of = (branch.owner, &signature.generics[..]);
            let mut reports = faults(program, of, &written, &within, (map, packs));
            if !reports.has_errors()
                && let Some(report) = (written.types.iter())
                    .find_map(|(_, written)| sizes::branch_size(program, written, map, name))
            {
                reports.emit(report);
            }
            if reports.has_errors() {
                return reports;
            }
        }
        Diagnostics::new()
    }

    /// GEN-3: adds to `discovered` each struct applied by a type written in a
    /// selected branch of `made`, as the instance has it: the walk holds it to
    /// its `requires`, and what its own fields apply to theirs, at any depth.
    /// `read` are those of the branches that a reading of the body selected.
    pub(super) fn applied(
        &self,
        program: &Program,
        made: &Made,
        (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
        read: Option<&CheckedInstance>,
        discovered: &mut Vec<Made>,
    ) {
        let unit = &program.modules[made.callee.0];
        let test_only = unit.declarations[made.callee.1].test_only;
        let scope = crate::TestCandidateScope::of(program, unit, test_only);
        let scope = scope.or(made.test_candidates);
        if let Some(read) = read.filter(|_| self.needs_reading()) {
            for (at, ty) in &read.branch_types {
                applied_in(ty, *at, scope, discovered);
            }
        }
        for (branch, pass) in &self.selected {
            let map = with_pass(map, pass);
            let within = program.written_in_branch(*branch);
            for (at, ty) in program.types_in_branch(*branch, &within).each() {
                if let Ok(ty) = packs.project(ty, &map)
                    && followed(&ty)
                {
                    applied_in(&ty, at, scope, discovered);
                }
            }
        }
    }
}

/// What an instance gives in `pass`: its arguments, and the keys.
fn with_pass<'a>(
    map: &[(Location, &'a Argument)],
    pass: &'a Pass,
) -> Vec<(Location, &'a Argument)> {
    let keys = pass.iter().map(|(at, key)| (*at, key));
    map.iter().copied().chain(keys).collect()
}

/// GEN-17: the loops over the keys of a pack written in `owner`, a declaration
/// in `file`, in source order. `packs` are the instance's.
fn key_loops(
    program: &Program,
    owner: OwnerId,
    file: FileId,
    packs: &PackTypes<'_>,
) -> Vec<KeyLoop> {
    let mut loops = Vec::new();
    for node in tables::iterations(program, owner) {
        let (Some(domain), Some(repeated)) = (node.iteration_domain(), node.iteration_body())
        else {
            continue;
        };
        let (Some(pack), Some(name)) = (pack_operand(&ungrouped(domain)), node.name()) else {
            continue;
        };
        let Some(Binding::Local { at, .. }) = program.binding_of(pack.owner, pack.used) else {
            continue;
        };
        let given = packs.bindings().iter().find(|(own, pack)| {
            own == at && !pack.infer_from_arguments && pack.forwarded_from.is_none()
        });
        loops.push(KeyLoop {
            body: tables::branch_site(program, owner, repeated.used),
            name: Location::new(file, name.span),
            keys: given.and_then(|(_, pack)| pack.keys.iter().map(pack_key_argument).collect()),
        });
    }
    loops
}

/// Each pass of `loops` that reaches `site`: one with no key where no loop is
/// around it, and none where the keys of one are not known.
fn passes(program: &Program, loops: &[KeyLoop], site: Site) -> Vec<Pass> {
    let mut passes = vec![Pass::new()];
    for around in loops {
        if !program.body_tree.contains_site(around.body, site) {
            continue;
        }
        let keys = around.keys.as_deref().unwrap_or_default();
        let next = |pass: Pass| {
            keys.iter().map(move |key| {
                let mut pass = pass.clone();
                pass.push((around.name, key.clone()));
                pass
            })
        };
        passes = passes.into_iter().flat_map(next).collect();
    }
    passes
}

/// Whether the structs that `ty` applies are known, for the instance walk.
fn followed(ty: &Type) -> bool {
    whole(ty) && !crate::constant::type_has_deferred_query(ty)
}

impl Typer<'_> {
    /// EXPR-34, CTRL-16: what `guard` selects with the arguments `map` and the
    /// packs `packs`.
    fn selects(
        &mut self,
        guard: &SourceUse,
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
    ) -> Selects {
        let program = self.env.program;
        for test in guard
            .operations()
            .filter(|test| self.tests_type(test))
            .collect::<Vec<_>>()
        {
            for side in test.predicate_pair().into_iter().flat_map(<[_; 2]>::from) {
                let Some(written) = program.written_of(side.owner, side.used) else {
                    continue;
                };
                // One that is not known decides nothing, though a part of the
                // condition beside it may still be no constant.
                let ty = packs.project(&written.ty, map).ok().filter(followed);
                let key = self.env.tree().annotation_key(side.owner, side.used);
                self.tested_types.insert(key, ty.unwrap_or(Type::Unknown));
            }
        }
        match self.type_condition(guard) {
            Some(Some(holds)) => Selects::One(holds),
            Some(None) => Selects::Open,
            None if guard.operations().any(|part| self.names_a_pass(&part)) => Selects::Read,
            None => Selects::Both,
        }
    }

    /// CTRL-15, CTRL-16: whether `node` is a name that a loop binds in each of
    /// its passes, and that is not given here.
    fn names_a_pass(&self, node: &SourceUse) -> bool {
        let bound = self.env.program.binding_of(node.owner, node.used);
        matches!(bound, Some(Binding::Local { at, kind: LocalKind::Iteration })
            if !self.env.instance().iter().any(|(own, _)| own == at))
    }
}

/// GEN-3, GEN-7j: adds to `discovered` each struct that `types`, those of the
/// branches an instance of `declaration` selects, applies. The instance walk
/// holds what a struct's own fields apply to its `requires`, at any depth, as
/// for one written outside a branch. `at` is the call written outside every
/// generic body, and `here` the calls from it to the instance (GEN-7p).
pub(in crate::values) fn made_in_branches(
    program: &Program,
    ((module, declaration), test_candidates): ((usize, usize), Option<crate::TestCandidateScope>),
    types: &[(Location, Type)],
    (at, here): (Location, &Rc<MakingPath>),
    discovered: &mut Vec<Made>,
) {
    let unit = &program.modules[module];
    let test_only = unit.declarations[declaration].test_only;
    let scope = crate::TestCandidateScope::of(program, unit, test_only).or(test_candidates);
    for (written, ty) in types {
        let first = discovered.len();
        applied_in(ty, at, scope, discovered);
        for made in &mut discovered[first..] {
            let call = MakingCall::new(program, made.callee, &made.generics, &[], *written);
            made.via = Some(MakingPath::new(call, Some(Rc::clone(here))));
        }
    }
}
