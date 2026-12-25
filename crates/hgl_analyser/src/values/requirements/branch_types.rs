//! The types written in a branch that a test of a type selects (GEN-7j,
//! condition 2): "The one selected is judged here alone". Part of [`super`].
//!
//! Two readers ask. The instance walk ([`super::instances`]) reaches every
//! instance, and reads the conditions alone, with the instance's arguments, for
//! the branches they select ([`InstanceBranches`]). The reading of an
//! instance's body also has the pass that a condition is in, `Ps[k] is Round`,
//! and judges the branch where it reads it ([`Typer::branch_types`]).

use std::cell::RefCell;
use std::rc::Rc;

use hgl_diagnostics::{Diagnostics, Location};

use crate::body::{OwnerId, Site, TermKey};
use crate::program::Program;
use crate::types::{Argument, Detail, GenericKind, GenericParameter, Type};
use crate::values::dependent_packs::PackTypes;
use crate::values::fit::whole;
use crate::values::operands::ungrouped;
use crate::values::tables::{BranchTypes, Tables};
use crate::values::{Env, SourceUse, Typer, candidates, instance_types, sizes, tables};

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

/// CTRL-16, GEN-7j: the branches of `callee` that an instance is not known to
/// select, of those that a test of a type selects. `map` and `packs` are what
/// the instance, or an `instantiate` request, gives the generic parameters.
pub(crate) fn branches_left_out(
    program: &Program,
    callee: (usize, usize),
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Vec<Site> {
    InstanceBranches::of(program, callee, map, packs).left_out
}

/// The branches that tests of a type select in one instance, as its arguments
/// alone tell (CTRL-16, GEN-7j condition 2).
pub(super) struct InstanceBranches {
    /// Those it selects.
    selected: Vec<Site>,
    /// Those it does not, and both of a condition that names what only a pass
    /// has: the reading of the body judges the one selected in each pass.
    left_out: Vec<Site>,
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
        let given = map.iter().map(|(at, argument)| (*at, (*argument).clone()));
        let env =
            Env::new(program, unit, declared, &signature, found).with_arguments(given.collect());
        let mut silent = Diagnostics::new();
        let mut typer = Typer::from_env(env, found.selecting, &mut silent);
        for conditional in tables::type_test_conditionals(program, owner) {
            let selected = conditional
                .guard()
                .and_then(|guard| typer.selected_by(&ungrouped(guard), map, packs))
                .and_then(|holds| conditional.branch(holds))
                .map(|branch| tables::branch_site(program, owner, branch.used));
            if let Some(at) = (branches.left_out.iter()).position(|&site| Some(site) == selected) {
                branches.selected.push(branches.left_out.remove(at));
            }
        }
        // One inside a branch that is not selected is not read.
        let store = &program.body_tree;
        let (selected, unread) = (branches.selected.into_iter()).partition(|&inner| {
            !(branches.left_out.iter()).any(|&outer| store.contains_site(outer, inner))
        });
        branches.selected = selected;
        branches.left_out.extend::<Vec<_>>(unread);
        branches
    }

    /// Whether each instance judges the term, which is in no branch that a test
    /// of a type selects.
    pub(super) fn leave_to_each_instance(&self, program: &Program, key: TermKey) -> bool {
        !(self.selected.iter().chain(&self.left_out))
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
        for &branch in &self.selected {
            let within = program.written_in_branch(branch);
            let written = program.types_in_branch(branch, &within);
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
        for &branch in &self.selected {
            let within = program.written_in_branch(branch);
            for (at, ty) in program.types_in_branch(branch, &within).each() {
                if let Ok(ty) = packs.project(ty, map)
                    && followed(&ty)
                {
                    applied_in(&ty, at, scope, discovered);
                }
            }
        }
    }
}

/// Whether the structs that `ty` applies are known, for the instance walk.
fn followed(ty: &Type) -> bool {
    whole(ty) && !crate::constant::type_has_deferred_query(ty)
}

impl Typer<'_> {
    /// EXPR-34, CTRL-16: which branch `guard` selects with the arguments `map`
    /// and the packs `packs`. `None` where they do not tell: it names an
    /// argument left open, what only a pass has, or a type that is still a
    /// query of a local (TYPE-18).
    fn selected_by(
        &mut self,
        guard: &SourceUse,
        map: &[(Location, &Argument)],
        packs: &PackTypes<'_>,
    ) -> Option<bool> {
        for test in guard.operations() {
            if !self.tests_type(&test) {
                continue;
            }
            let (left, right) = test.predicate_pair()?;
            for side in [left, right] {
                let program = self.env.program;
                let written = program.written_of(side.owner, side.used)?;
                let ty = packs.project(&written.ty, map).ok()?;
                if !followed(&ty) {
                    return None;
                }
                let key = self.env.tree().annotation_key(side.owner, side.used);
                self.tested_types.insert(key, ty);
            }
        }
        self.type_condition(guard)?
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
