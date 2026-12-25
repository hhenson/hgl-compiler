//! The types written in a branch that a test of a type selects (GEN-7j,
//! condition 2): "The one selected is judged here alone". An instance's other
//! types are judged by the instance walk ([`super::instances`]), which cannot
//! tell which branches the instance selects; the reading of the instance's body
//! asks for the same checks of the branch it selects
//! ([`Typer::branch_types`]). Part of [`super`].

use crate::body::{OwnerId, TermKey};
use crate::program::Program;
use crate::types::{Argument, CallArguments, GenericKind, Type, WrittenType};
use crate::values::dependent_packs::PackTypes;
use crate::values::fit::whole;
use crate::values::{SourceUse, Typer, instance_types, tables};
use hgl_diagnostics::{Diagnostics, Location};
use std::rc::Rc;

use super::instances::{Made, MakingCall, MakingPath, applied_in};

impl Typer<'_> {
    /// Reports what makes a type written in a branch of `owner` none in this
    /// instance: its deltas (TYPE-16), a `signal` in it and what a pack spread in it holds
    /// (GEN-7 I10, I11), and its keys (TYPE-1, TYPE-14). True where nothing
    /// does. `annotations` and `applications` are those of the branch, which
    /// holds the terms that `within` admits.
    pub(super) fn branch_types_stand(
        &mut self,
        owner: OwnerId,
        annotations: &[(TermKey, &WrittenType)],
        applications: &[(TermKey, &CallArguments)],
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
        let project = |ty: &Type| packs.project(ty, &map).ok();
        let mut reports = Diagnostics::new();
        crate::type_values::written_deltas(program, owner, &within, project, &mut reports);
        if !reports.has_errors() {
            let type_packs: Vec<Location> = (self.env.signature.generics.iter())
                .filter(|generic| matches!(generic.kind, GenericKind::Pack { .. }))
                .map(|generic| generic.at)
                .collect();
            let arguments = applications
                .iter()
                .flat_map(|(_, call)| &call.arguments)
                .filter_map(|(at, argument)| match argument {
                    Argument::Type(ty) => Some((*at, ty)),
                    _ => None,
                });
            let types = annotations
                .iter()
                .map(|(_, written)| (written.at, &written.ty))
                .chain(arguments);
            instance_types::written_types(
                program,
                types,
                (&map, &type_packs),
                project,
                &mut reports,
            );
        }
        if !reports.has_errors() {
            crate::key_types::written_keys(program, owner, &within, project, &mut reports);
        }
        for report in reports.as_slice() {
            self.results.diagnostics.emit(report.clone());
        }
        !reports.has_errors()
    }

    /// GEN-3: leaves the structs that `ty` applies, a type written at `at` in
    /// a selected branch, to the instance walk, which holds what their own
    /// fields apply to its `requires`, at any depth.
    pub(super) fn follow_branch_type(&mut self, at: Location, ty: &Type) {
        if whole(ty) && !crate::constant::type_has_deferred_query(ty) {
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
