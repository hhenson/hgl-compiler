//! The types written in a branch that a test of a type selects (GEN-7j,
//! condition 2): "The one selected is judged here alone". Part of [`super`].
//!
//! Two readers ask. The instance walk ([`super::instances`]) reaches every
//! instance, and reads the conditions alone, with the instance's arguments and
//! the pack keys and field names of each pass ([`InstanceBranches`]).
//! The reading of an instance's body judges the branch where it reads it
//! ([`Typer::branch_types`]). Neither judges a branch whose condition names
//! what a loop binds ([`tables::loop_named_branches`], hgl-compiler#3166).

use std::cell::RefCell;
use std::rc::Rc;

use hgl_diagnostics::{Diagnostics, Location};

use crate::body::terms::Predicate;
use crate::body::walk::Edge;
use crate::body::{OwnerId, Site, TermKey};
use crate::hir::{FIELD_LOOP_LOCAL_PREFIX, Local, PackKey};
use crate::program::{Binding, Program};
use crate::types::{Argument, Detail, Type};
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
        let reports = faults(program, owner, written, within, (&map, packs));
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
            if !tables::in_loop_named_branch(program, site) {
                program.skipped_branches.borrow_mut().insert(site);
            }
        }
    }
}

/// The first kind of fault in the types that `written` holds, of a branch of
/// `owner`, with what an instance gives its generic parameters.
fn faults(
    program: &Program,
    owner: OwnerId,
    written: &BranchTypes<'_>,
    within: impl Fn(TermKey) -> bool,
    (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
) -> Diagnostics {
    let project = |ty: &Type| packs.project(ty, map).ok();
    let mut reports = Diagnostics::new();
    crate::type_values::written_deltas(program, owner, &within, project, &mut reports);
    if !reports.has_errors() {
        instance_types::branch_types(program, written.each(), (map, packs), project, &mut reports);
    }
    if !reports.has_errors() {
        crate::key_types::written_keys(program, owner, &within, project, &mut reports);
    }
    reports
}

/// The generic declarations with a branch that only an instance selects by a
/// test of a type, and by no name of a loop. Fed to the instance walk.
pub(super) fn instance_declarations(program: &Program) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for (module, unit) in program.modules.iter().enumerate() {
        for (declaration, declared) in unit.declarations.iter().enumerate() {
            let generic = matches!(unit.details.get(declaration),
                Some(Detail::Callable(signature)) if !signature.generics.is_empty());
            let owner = declared.typing_owner();
            if generic
                && (tables::unjudged_branches(program, owner).into_iter())
                    .any(|branch| !tables::in_loop_named_branch(program, branch))
            {
                found.push((module, declaration));
            }
        }
    }
    found
}

/// CTRL-16, GEN-7j: the branches of `callee` that an `instantiate` request
/// does not select, or leaves open, of those that a test of a type selects.
/// `map` and `packs` are what the request gives the generic parameters.
pub(in crate::values) fn branches_left_out(
    program: &Program,
    callee: (usize, usize),
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Vec<Site> {
    InstanceBranches::of(program, callee, map, packs).left_out
}

/// The pack keys and field names around a branch in one pass, outermost
/// first, each with where the loop declares it (CTRL-16, GEN-17).
type Pass = Vec<(Location, Argument)>;

/// The branches that tests of a type select in one instance, as its arguments
/// alone tell (CTRL-16, GEN-7j condition 2).
pub(super) struct InstanceBranches {
    /// Those it judges, each with the pass that selects it.
    selected: Vec<(Site, Pass)>,
    /// Those whose condition names what a loop binds, where the branches around
    /// them are selected: each instance judges both, with the rest of the body.
    loop_named: Vec<Site>,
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
}

/// CTRL-16: a loop over pack keys or struct fields.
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
            loop_named: Vec::new(),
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
        let body = unit.bodies.get(declaration).and_then(Option::as_ref);
        let locals = body.map_or(&[][..], |body| body.locals.as_slice());
        let loops = key_loops(&env, owner, locals, map, packs);
        let loop_named = tables::loop_named_branches(program, owner);
        let in_loop_named = |site: Site| {
            (loop_named.iter()).any(|&branch| program.body_tree.contains_site(branch, site))
        };
        // Outer conditionals come first, so what is around one is known.
        for conditional in tables::type_test_conditionals(program, owner) {
            let site = tables::branch_site(program, owner, conditional.used);
            // Its outermost branch is left to each instance with all it holds.
            if in_loop_named(site) {
                continue;
            }
            let Some(guard) = conditional.guard().map(ungrouped) else {
                continue;
            };
            let outer = outer_guards(program, &conditional, &loops);
            for pass in passes(program, &loops, site) {
                if !branches.reaches(program, site, &pass) {
                    continue;
                }
                let given = with_pass(map, &pass);
                let arguments = given.iter().map(|(at, given)| (*at, (*given).clone()));
                let env = env.clone().with_arguments(arguments.collect());
                let mut silent = Diagnostics::new();
                let mut typer = Typer::from_env(env, found.selecting, &mut silent);
                if !outer.iter().all(|(guard, holds)| {
                    match typer.read_pack_condition(guard, None) {
                        Ok(selected) => selected == *holds,
                        // Membership awaiting a pack selects neither branch.
                        // An ordinary nonconstant condition checks both.
                        Err(_) => guard.predicate() != Some(Predicate::Membership),
                    }
                }) {
                    continue;
                }
                let arms = [true, false].map(|holds| {
                    let branch = conditional.branch(holds)?;
                    Some((holds, tables::branch_site(program, owner, branch.used)))
                });
                let arms = arms.into_iter().flatten();
                if arms.clone().any(|(_, branch)| in_loop_named(branch)) {
                    branches.loop_named.extend(arms.map(|(_, branch)| branch));
                    break;
                }
                let selects = typer.selects(&guard, &given, packs);
                for (holds, branch) in arms {
                    if match selects {
                        Selects::One(selected) => selected == holds,
                        Selects::Both => true,
                        Selects::Open => false,
                    } {
                        branches.selected.push((branch, pass.clone()));
                    }
                }
            }
        }
        // One that the declaration judged is not judged again.
        let unjudged = std::mem::take(&mut branches.left_out);
        let selected = &branches.selected;
        let known = |site: &Site| selected.iter().any(|(at, _)| at == site);
        branches.left_out = unjudged.iter().copied().filter(|at| !known(at)).collect();
        // One that an instance judges is left out with the branch around it.
        let judged = |site: Site| {
            (branches.loop_named.iter())
                .any(|&branch| program.body_tree.contains_site(branch, site))
        };
        branches.left_out.retain(|&at| !judged(at));
        branches.selected.retain(|(at, _)| unjudged.contains(at));
        branches
    }

    /// Whether the instance reads what is written at `site` in `pass`: every
    /// branch around it is selected there.
    fn reaches(&self, program: &Program, site: Site, pass: &Pass) -> bool {
        (self.left_out.iter())
            .filter(|&&around| program.body_tree.contains_site(around, site))
            // The loops around the outer branch are the first of these.
            .all(|around| {
                (self.selected.iter()).any(|(at, outer)| at == around && pass.starts_with(outer))
            })
    }

    /// Whether each instance judges the term with the rest of the body: it is in
    /// no branch that a test of a type selects, or in one that names a loop.
    pub(super) fn leave_to_each_instance(&self, program: &Program, key: TermKey) -> bool {
        let holds = |branch: &Site| program.body_tree.contains_term(*branch, key);
        let mut selected = self.selected.iter().map(|(branch, _)| branch);
        self.loop_named.iter().any(holds)
            || !(selected.any(holds) || self.left_out.iter().any(holds))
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
        let name = &unit.declarations[declaration].name;
        for (branch, pass) in &self.selected {
            let map = &with_pass(map, pass)[..];
            let within = program.written_in_branch(*branch);
            let written = program.types_in_branch(*branch, &within);
            let mut reports = faults(program, branch.owner, &written, &within, (map, packs));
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
    pub(super) fn applied(
        &self,
        program: &Program,
        made: &Made,
        (map, packs): (&[(Location, &Argument)], &PackTypes<'_>),
        discovered: &mut Vec<Made>,
    ) {
        let unit = &program.modules[made.callee.0];
        let test_only = unit.declarations[made.callee.1].test_only;
        let scope = crate::TestCandidateScope::of(program, unit, test_only);
        let scope = scope.or(made.test_candidates);
        for (branch, pass) in &self.selected {
            let map = with_pass(map, pass);
            let within = program.written_in_branch(*branch);
            for (at, ty) in program.types_in_branch(*branch, &within).each() {
                if let Ok(ty) = packs.project(ty, &map)
                    && followed(&ty)
                {
                    applied_in(program, &ty, at, scope, discovered);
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

/// CTRL-16: membership selects in any body. Other ordinary conditions
/// select only inside a pass, even if the nested test is itself in a loop.
/// The walk already tracks enclosing type tests in [`InstanceBranches::reaches`].
fn outer_guards(program: &Program, test: &SourceUse, loops: &[KeyLoop]) -> Vec<(SourceUse, bool)> {
    let mut guards = Vec::new();
    let parents = std::iter::successors(test.parent_edge(), |(node, _)| node.parent_edge());
    for (parent, edge) in parents {
        let Edge::ArmBody(index) = edge else { continue };
        let Some(guard) = parent.guard().map(ungrouped) else {
            continue;
        };
        let in_pass = || {
            let site = tables::branch_site(program, parent.owner, parent.used);
            loops
                .iter()
                .any(|around| program.body_tree.contains_site(around.body, site))
        };
        if guard.predicate() == Some(Predicate::Membership)
            || (in_pass() && !tables::selects_branch(program, guard.owner, guard.used))
        {
            // A Boolean selection writes its true arm first, then its default.
            guards.push((guard, index == 0));
        }
    }
    guards.reverse();
    guards
}

/// CTRL-15, CTRL-16: the names of the fields of a struct iterated by
/// this instance. Use the resolved domain type without reading the body.
fn field_keys(
    env: &Env<'_>,
    domain: &SourceUse,
    locals: &[Local],
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Option<Vec<Argument>> {
    // A field loop already unrolled by the declaration holds the entire
    // sequence in a local, even when a call supplied it (CTRL-17).
    let held = locals
        .iter()
        .find(|local| local.at == domain.at() && local.name.starts_with(FIELD_LOOP_LOCAL_PREFIX));
    // Inside a deferred branch the declaration may never have read the
    // loop. A parameter or a module constant still gives its layout.
    let ty = if let Some(held) = held {
        &held.ty
    } else {
        match env.program.binding_of(domain.owner, domain.used) {
            Some(Binding::Local { at, .. }) => env
                .signature
                .parameters
                .iter()
                .find(|parameter| parameter.at == *at)
                .map(|parameter| &parameter.ty)
                .or_else(|| {
                    locals
                        .iter()
                        .find(|local| local.at == *at)
                        .map(|local| &local.ty)
                })?,
            Some(Binding::Declarations {
                module,
                declarations,
            }) => {
                let Detail::Constant(ty) = env.program.modules[*module]
                    .details
                    .get(*declarations.first()?)?
                else {
                    return None;
                };
                ty
            }
            None => env.written_of(domain.owner, domain.used)?,
        }
    };
    let Type::Named {
        module,
        declaration,
        ..
    } = packs.project(ty, map).ok()?
    else {
        return None;
    };
    let Detail::Struct(layout) = env.program.modules[module].details.get(declaration)? else {
        return None;
    };
    layout
        .members
        .iter()
        .map(|field| pack_key_argument(&PackKey::Name(field.name.clone())))
        .collect()
}

/// CTRL-16, GEN-17: loops whose name is constant in each pass, in source order.
fn key_loops(
    env: &Env<'_>,
    owner: OwnerId,
    locals: &[Local],
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Vec<KeyLoop> {
    let program = env.program;
    let mut loops = Vec::new();
    for node in tables::iterations(program, owner) {
        let (Some(domain), Some(repeated), Some(name)) =
            (node.iteration_domain(), node.iteration_body(), node.name())
        else {
            continue;
        };
        let domain = ungrouped(domain);
        let keys = if let Some(pack) = pack_operand(&domain) {
            let Some(Binding::Local { at, .. }) = program.binding_of(pack.owner, pack.used) else {
                continue;
            };
            let given = packs.bindings().iter().find(|(own, pack)| {
                own == at && !pack.infer_from_arguments && pack.forwarded_from.is_none()
            });
            given.and_then(|(_, pack)| pack.keys.iter().map(pack_key_argument).collect())
        } else if let Some(fields) = field_keys(env, &domain, locals, map, packs) {
            Some(fields)
        } else {
            continue;
        };
        loops.push(KeyLoop {
            body: tables::branch_site(program, owner, repeated.used),
            name: Location::new(env.file, name.span),
            keys,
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
            None => Selects::Both,
        }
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
        applied_in(program, ty, at, scope, discovered);
        for made in &mut discovered[first..] {
            let call = MakingCall::new(program, made.callee, &made.generics, &[], *written);
            made.via = Some(MakingPath::new(call, Some(Rc::clone(here))));
        }
    }
}
