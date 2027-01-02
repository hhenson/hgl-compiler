//! The record of a call that makes an instance ([`Made`]), what it gives in
//! the body of another, and how a report of an instance is told at the calls
//! that make it (GEN-3, GEN-7, GEN-16). The walk over the instances is
//! [`crate::values::instance_walk`]. Part of [`super`].

use crate::declared::{WEIGHT, argument_weight};
use crate::substitution::Specialization;
use hgl_diagnostics::ReportId;
use hgl_program::limits::Limit;
use std::borrow::Cow;

use super::*;
use crate::body::TermKey;
use crate::values::{self, lifting};

/// A call, in a typed body, of a function or a struct with generic
/// parameters: what it calls, what it gives those parameters, and where
/// it is written.
#[derive(Clone)]
pub(in crate::values) struct Made {
    /// EXPR-5, ERR-9: this call's arguments failed to fit. Still check
    /// the instance for independent errors, but its drops need a fitting call.
    pub(in crate::values) rejected: bool,
    pub(in crate::values) callee: (usize, usize),
    pub(in crate::values) generics: Vec<Argument>,
    pub(in crate::values) type_packs: Vec<hir::TypePackArgument>,
    /// Which of `generics`, by position, the call left to the parameters'
    /// own defaults (GEN-2d).
    pub(in crate::values) defaulted: Vec<usize>,
    pub(in crate::values) constants: ConstArguments,
    /// What answers each requirement the callee states at this call
    /// (`hir::Answer`), with the call's generic arguments in place.
    pub(in crate::values) answers: Vec<hir::Answer>,
    /// Callback laws established where the call was written (GEN-18).
    pub(in crate::values) laws: Vec<LawAnswer>,
    /// The module whose test candidates are in scope while making this call.
    pub(in crate::values) test_candidates: Option<crate::TestCandidateScope>,
    /// For a call of an operation the enclosing declaration requires
    /// (`Callee::Required`), the requirement's position: what it calls
    /// is the candidate the instance's caller answers it with. `callee`,
    /// `generics` and `answers` say nothing then.
    pub(in crate::values) required: Option<usize>,
    pub(in crate::values) at: Location,
    /// A concrete forwarding path that exposed this call to the walk.
    pub(in crate::values) via: Option<Rc<MakingPath>>,
}

/// What a call gives its callee's generic parameters, and its type packs.
pub(in crate::values) type Given<'a> = (&'a [Argument], &'a [hir::TypePackArgument]);

impl Made {
    /// GEN-7p: reuse a forwarding discovery at an equal outside call.
    pub(in crate::values) fn at_forwarding_root(
        &self,
        at: Location,
        paths: &mut HashMap<*const MakingPath, Rc<MakingPath>>,
    ) -> Self {
        let mut made = self.clone();
        made.at = at;
        made.via = self.via.as_deref().map(|path| path.with_root(at, paths));
        made
    }

    /// GEN-7p: the same instance and pack bindings at every step of the path.
    pub(in crate::values) fn making_call(&self, program: &Program) -> MakingCall {
        MakingCall::new(
            program,
            self.callee,
            &self.generics,
            &self.type_packs,
            self.at,
        )
    }

    pub(in crate::values) fn given(&self) -> Given<'_> {
        (&self.generics, &self.type_packs)
    }

    /// GEN-1a, GEN-7p: an inferred pack can be the only place the
    /// call passes on an enclosing type, including a field (GEN-10h).
    pub(in crate::values) fn passes_arguments(&self, declared: &[Location]) -> bool {
        passes_on(&self.generics, declared) || packs_pass_on(&self.type_packs, declared)
    }

    /// GEN-7, GEN-17: the caller's instance supplies required candidates,
    /// generic arguments, reflected members and forwarded packs.
    pub(in crate::values) fn depends_on_caller(&self, declared: &[Location]) -> bool {
        self.required.is_some()
            || self.passes_arguments(declared)
            || reflects(&self.generics, declared)
            || self
                .type_packs
                .iter()
                .any(|pack| pack.forwarded_from.is_some())
    }

    /// GEN-7c, ERR-9: a struct rejected with the body's own arguments
    /// must not be judged again with each substitution. A required
    /// operation has no callee to look up until an instance answers it.
    pub(in crate::values) fn rejected_struct(
        &self,
        program: &Program,
        diagnostics: &Diagnostics,
    ) -> bool {
        self.required.is_none()
            && program.modules[self.callee.0].declarations[self.callee.1].kind
                == DeclarationKind::Struct
            && rejected_instance(program, (self.callee, self.at), self.given(), diagnostics)
    }
}

/// What `made` gives each generic parameter of its callee, `detail`, and
/// each type pack. GEN-10c: a struct's application writes the types its
/// pack takes among its arguments; here each parameter has its own, and
/// the pack has its types.
pub(in crate::values) fn made_arguments<'a>(
    detail: &Detail,
    made: &'a Made,
) -> (Cow<'a, [Argument]>, Cow<'a, [hir::TypePackArgument]>) {
    match detail {
        Detail::Struct(read) => (
            read.slotted_in(
                &made.generics,
                read.pack_widths(&made.type_packs).as_deref(),
            ),
            if made.type_packs.is_empty() {
                Cow::Owned(crate::key_types::struct_packs(read, &made.generics))
            } else {
                Cow::Borrowed(&made.type_packs)
            },
        ),
        _ => (
            Cow::Borrowed(&made.generics[..]),
            Cow::Borrowed(&made.type_packs[..]),
        ),
    }
}

/// The compile-time arguments a call gives, as read for its instance.
pub(in crate::values) type ConstArguments = crate::program_tables::ReadInputs;

/// One call in a chain of concrete instances, shown with the instance it makes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MakingCall {
    pub(super) at: Location,
    pub(super) instance: String,
}

/// A non-generic making site and the concrete forwarding path it exposes.
#[derive(Clone)]
pub(in crate::values) struct InstanceRoot {
    pub(in crate::values) at: Location,
    pub(in crate::values) via: Option<Rc<MakingPath>>,
}

impl InstanceRoot {
    /// GEN-7p: the call written outside every generic body. A call in a
    /// default is made by the call that omits the argument (UNIT-8, TYPE-5).
    fn outermost(&self) -> Location {
        let calls = self.via.as_ref().and_then(|via| via.calls().last());
        calls.map_or(self.at, |call| call.at)
    }
}

/// The calls from an instance out to the call written outside every
/// generic body, innermost first (GEN-7). The calls one instance makes
/// share its path, so a walk keeps one call for each instance it makes.
#[derive(Debug)]
pub(in crate::values) struct MakingPath {
    call: MakingCall,
    outer: Option<Rc<MakingPath>>,
}

impl MakingPath {
    /// `call`, made inside the instance whose path is `outer`.
    pub(in crate::values) fn new(call: MakingCall, outer: Option<Rc<MakingPath>>) -> Rc<Self> {
        Rc::new(Self { call, outer })
    }

    /// Each call on the path, from this one out.
    pub(in crate::values) fn calls(&self) -> impl Iterator<Item = &MakingCall> {
        std::iter::successors(Some(self), |path| path.outer.as_deref()).map(|path| &path.call)
    }

    /// GEN-7p: this path where its outermost call is made inside the instance
    /// whose path is `outer`.
    pub(in crate::values) fn inside(&self, outer: &Rc<Self>) -> Rc<Self> {
        let calls: Vec<_> = self.calls().cloned().collect();
        (calls.into_iter().rev()).fold(Rc::clone(outer), |outer, call| Self::new(call, Some(outer)))
    }

    /// GEN-7p: copy the path for a new outside call, sharing already copied
    /// tails by their original node identity for this root.
    fn with_root(&self, at: Location, paths: &mut HashMap<*const Self, Rc<Self>>) -> Rc<Self> {
        let mut pending = Vec::new();
        let mut next = Some(self);
        let mut outer = None;
        while let Some(path) = next {
            let key = std::ptr::from_ref(path);
            if let Some(copied) = paths.get(&key) {
                outer = Some(Rc::clone(copied));
                break;
            }
            pending.push((key, path));
            next = path.outer.as_deref();
        }
        for (key, path) in pending.into_iter().rev() {
            let mut call = path.call.clone();
            if path.outer.is_none() {
                call.at = at;
            }
            let copied = Self::new(call, outer);
            paths.insert(key, Rc::clone(&copied));
            outer = Some(copied);
        }
        // The walk starts with this path, so it always finds or copies a node.
        outer.unwrap()
    }
}

/// A long path is let go one call at a time, and not by a call for each.
impl Drop for MakingPath {
    fn drop(&mut self) {
        let mut outer = self.outer.take();
        while let Some(path) = outer {
            // `Rc::try_unwrap` takes the path where nothing else holds it.
            outer = Rc::try_unwrap(path)
                .ok()
                .and_then(|mut path| path.outer.take());
        }
    }
}

impl MakingCall {
    /// Where the call is written.
    pub(crate) fn at(&self) -> Location {
        self.at
    }

    /// The call at `at`, with the instance of `callee` it makes.
    pub(crate) fn new(
        program: &Program,
        callee: (usize, usize),
        generics: &[Argument],
        packs: &[hir::TypePackArgument],
        at: Location,
    ) -> Self {
        Self {
            at,
            instance: instance_name(program, callee, generics, packs),
        }
    }
}

/// Walk the saved parent indices from the innermost call to the root.
fn making_path<'a>(
    current: MakingCall,
    mut parent: Option<usize>,
    parent_at: impl Fn(usize) -> &'a (MakingCall, Option<usize>),
) -> Vec<MakingCall> {
    let mut path = vec![current];
    while let Some(index) = parent {
        let (caller, previous) = parent_at(index);
        path.push(caller.clone());
        parent = *previous;
    }
    path
}

/// The route to this instance, recorded as parent links in the bounded walk.
pub(in crate::values) struct InstanceChain<'a> {
    pub(in crate::values) made: &'a Made,
    pub(in crate::values) from: &'a [InstanceRoot],
    pub(in crate::values) parent: Option<usize>,
    pub(in crate::values) parents: &'a [Parent],
    /// The paths asked for to report the instance, for its other routes.
    pub(in crate::values) told: &'a RefCell<ToldPaths>,
}

/// The paths that the reports of one instance were given (GEN-7p).
#[derive(Default)]
pub(in crate::values) struct ToldPaths {
    /// The instance, once a report asked for a path.
    key: Option<InstanceKey>,
    /// One path for each outside call, from the instance out.
    paths: Vec<Vec<MakingCall>>,
}

impl InstanceChain<'_> {
    /// GEN-7, GEN-7p: check forwarded calls and struct applications
    /// with each root's own path to the instance making the call.
    pub(in crate::values) fn rejects_application(
        &self,
        typer: &mut Typer<'_>,
        (callee, at): ((usize, usize), Location),
        (generics, packs): Given<'_>,
        forwarded: Option<&[LawAnswer]>,
    ) -> bool {
        let program = typer.env.program;
        let mut rejected = false;
        for call in self.from {
            if let Some(laws) = forwarded {
                let before = typer.results.diagnostics.len();
                typer.check_forwarded_packs(call.at, callee, generics, packs);
                if typer.results.diagnostics.len() == before {
                    typer.pack_requires_met_with_laws(call.at, callee, generics, packs, laws);
                }
                rejected |= typer.results.diagnostics.len() != before;
            } else {
                let path = || self.paths(program, [call]).pop().unwrap_or_default();
                rejected |=
                    typer.instance_met((call.outermost(), at), callee, (generics, packs), &path);
            }
        }
        rejected
    }

    /// Reports the generic parameters whose names do not fit the kind this
    /// instance gives them. Returns true if there are any.
    pub(in crate::values) fn rejects_names(
        &self,
        program: &Program,
        generics: &[Argument],
        diagnostics: &mut Diagnostics,
    ) -> bool {
        let name_reports =
            crate::type_values::instance_parameter_names(program, self.made.callee, generics);
        let rejects = !name_reports.is_empty();
        if rejects {
            let paths = self.paths(program, self.from);
            for report in name_reports {
                // TYPE-18 requires the declared name as primary, even
                // when GEN-13 determines its kind at a making call.
                let report = line_reports::with_making_calls(report, &paths);
                diagnostics.emit(report);
            }
        }
        rejects
    }

    /// Checks inherited field agreement (TYPE-4), the pack members that the
    /// fields select (GEN-17), deltas (TYPE-16) of the
    /// terms that `branches` admits, and other written types in this instance.
    /// Returns true if any check rejects the instance.
    pub(in crate::values) fn rejects_types(
        &self,
        program: &Program,
        branches: &branch_types::InstanceBranches,
        project: impl Fn(&Type) -> Option<Type>,
        diagnostics: &mut Diagnostics,
    ) -> bool {
        let callee = self.made.callee;
        if let Detail::Struct(read) = &program.modules[callee.0].details[callee.1] {
            let widths = read.pack_widths(&self.made.type_packs);
            // ERR-9: a field that disagrees with its parent's is told first.
            for check in [
                crate::declared::instance_field_agreements,
                crate::declared::instance_pack_members,
            ] {
                let mut reports = Diagnostics::new();
                let generics = &self.made.generics;
                check(program, read, generics, widths.as_deref(), &mut reports);
                if self.rejects(program, &reports, diagnostics) {
                    return true;
                }
            }
        }
        let mut deltas = Diagnostics::new();
        crate::type_values::instance_deltas(
            program,
            callee,
            |key| branches.leave_to_each_instance(program, key),
            &project,
            &mut deltas,
        );
        if deltas.has_errors() {
            let paths = self.paths(program, self.from);
            for report in deltas.as_slice() {
                emit_instance_report(report.clone(), &paths, diagnostics);
            }
            return true;
        }
        let reports = written_type_reports(program, self.made, branches, project);
        if reports.has_errors() {
            emit_type_reports(&reports, &self.paths(program, self.from), diagnostics);
        }
        reports.has_errors()
    }

    /// TYPE-1, GEN-7p: check keys left to this instance, suppressing a
    /// repeat if a supplying call already reports the key fault.
    pub(in crate::values) fn rejects_keys(
        &self,
        program: &Program,
        judged: impl Fn(TermKey) -> bool,
        project: impl Fn(&Type) -> Option<Type>,
        diagnostics: &mut Diagnostics,
    ) -> bool {
        let mut key_reports = Diagnostics::new();
        crate::key_types::instance_key_types(
            program,
            self.made.callee,
            judged,
            project,
            self.made.via.is_some(),
            &mut key_reports,
        );
        if key_reports.has_errors() {
            let paths = self.paths(program, self.from);
            for report in key_reports.as_slice() {
                if !diagnostics.as_slice().iter().any(|existing| {
                    existing.code == report.code
                        && paths
                            .iter()
                            .flatten()
                            .any(|call| existing.primary == call.at)
                }) {
                    emit_instance_report(report.clone(), &paths, diagnostics);
                }
            }
        }
        key_reports.has_errors()
    }

    /// Reports what rejects this instance at each supplying call that does not
    /// tell it yet (GEN-7p, ERR-9). True where something does.
    pub(in crate::values) fn rejects(
        &self,
        program: &Program,
        reports: &Diagnostics,
        diagnostics: &mut Diagnostics,
    ) -> bool {
        if reports.has_errors() {
            let mut paths = self.paths(program, self.from);
            // ERR-9: a construction and the type that it writes start at one
            // place and make one instance, told there once.
            let mut direct = HashSet::new();
            paths.retain(|path| match &path[..] {
                [call] => direct.insert((call.at.file, call.at.span.start)),
                _ => true,
            });
            for report in reports.as_slice() {
                let mut untold = Vec::new();
                for path in &paths {
                    match told_on(diagnostics, report, path) {
                        Some(index) => diagnostics.note(index),
                        None => untold.push(path.clone()),
                    }
                }
                emit_instance_report(report.clone(), &untold, diagnostics);
            }
        }
        reports.has_errors()
    }

    /// GEN-7p: name the instance path from each outside call to an
    /// endpoint read that rejects in the generic hook.
    pub(in crate::values) fn report_endpoint_reads(
        &self,
        program: &Program,
        reports: &Diagnostics,
        diagnostics: &mut Diagnostics,
    ) {
        if reports.as_slice().is_empty() {
            return;
        }
        let paths = self.paths(program, self.from);
        let paths: Vec<_> = paths.iter().map(Vec::as_slice).collect();
        for report in reports.as_slice() {
            if !diagnostics.contains(report) {
                emit_labeled_instance_report(
                    report.clone(),
                    &paths,
                    diagnostics,
                    "this endpoint read in the generic hook is checked for this instance",
                );
            }
        }
    }

    /// One path per supplying call, starting at the innermost instance. Asked
    /// for only to report the instance, and noted for its other routes.
    pub(in crate::values) fn paths<'a>(
        &self,
        program: &Program,
        from: impl IntoIterator<Item = &'a InstanceRoot>,
    ) -> Vec<Vec<MakingCall>> {
        let current = self.made.making_call(program);
        let path = making_path(current, self.parent, |index| &self.parents[index]);
        let (root, inner) = path
            .split_last()
            .expect("the path contains its current call");
        let paths: Vec<Vec<MakingCall>> = from
            .into_iter()
            .map(|from| {
                let mut path = inner.to_vec();
                match &from.via {
                    Some(via) => path.extend(via.calls().cloned()),
                    None => path.push(MakingCall {
                        at: from.at,
                        instance: root.instance.clone(),
                    }),
                }
                path
            })
            .collect();
        let mut told = self.told.borrow_mut();
        (told.key).get_or_insert_with(|| instance_key(program, self.made));
        for path in &paths {
            if !told.paths.contains(path) {
                told.paths.push(path.clone());
            }
        }
        paths
    }
}

/// GEN-7 D1, ERR-9: rereading a rejected list literal or size expression can
/// put a concrete type in the message. Match those TYPE-10/TYPE-11 faults by
/// their location so an instance does not report what the declaration did.
pub(in crate::values) fn body_already_reported(
    diagnostics: &Diagnostics,
    report: &Diagnostic,
) -> bool {
    let by_location = matches!(
        (report.rule, &report.code),
        (
            Some("TYPE-10"),
            Code::Catalogued(codes::TYPE_MISMATCH | codes::LIST_SIZE)
        ) | (
            Some("TYPE-11"),
            Code::Catalogued(codes::ROLLING_WINDOW_SIZE_KIND)
        )
    );
    if !by_location {
        return diagnostics.contains(report);
    }
    diagnostics.as_slice().iter().any(|existing| {
        existing.rule == report.rule
            && existing.code == report.code
            && existing.primary == report.primary
    })
}

/// What is wrong with the types the body writes in the instance `made`:
/// the sizes they have there (TYPE-10, TYPE-11), or else whether they are
/// types there (GEN-7 I10, I11). `project` puts the instance's arguments
/// in a type.
fn written_type_reports(
    program: &Program,
    made: &Made,
    branches: &branch_types::InstanceBranches,
    project: impl Fn(&Type) -> Option<Type>,
) -> Diagnostics {
    let mut reports = Diagnostics::new();
    let (slotted, _) = made_arguments(&program.modules[made.callee.0].details[made.callee.1], made);
    values::sizes::instance_sizes(program, made.callee, &slotted, &project, &mut reports);
    if !reports.has_errors() {
        values::instance_types::instance_types(
            program,
            made.callee,
            (&made.generics, &made.type_packs),
            |at| branches.composes(at),
            project,
            &mut reports,
        );
    }
    reports
}

/// Reports what [`written_type_reports`] found at each outer making call.
fn emit_type_reports(
    reports: &Diagnostics,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    for report in reports.as_slice() {
        let paths = untold_type_paths(paths, report, diagnostics);
        emit_instance_report(report.clone(), &paths, diagnostics);
    }
}

/// The `paths` whose outer call is not yet told `report`, one for each
/// such call. ERR-9: one fault is reported once, though the type a
/// construction writes and the construction both make the instance, and
/// though reading a pack's entries told the `signal` of the call before.
fn untold_type_paths(
    paths: &[Vec<MakingCall>],
    report: &Diagnostic,
    diagnostics: &Diagnostics,
) -> Vec<Vec<MakingCall>> {
    let signal = report.code == Code::Catalogued(codes::SIGNAL_POSITION);
    // `Duo<i64>` and the construction `Duo<i64>()` begin at one place.
    let start = |at: Location| (at.file, at.span.start);
    let mut outer = HashSet::new();
    paths
        .iter()
        .filter(|path| {
            path.last().is_none_or(|call| {
                outer.insert(start(call.at))
                    && !diagnostics.as_slice().iter().any(|existing| {
                        existing.code == report.code
                            && start(existing.primary) == start(call.at)
                            && (signal || existing.message == report.message)
                    })
            })
        })
        .cloned()
        .collect()
}

/// Report the instance's rejection once at each outer making call.
/// Keep the failing body location and the intermediate calls beside it.
///
/// FN-4: an invariant rejection is also told at the call that makes the
/// instance directly, the site that fixes the invalid binding. A
/// forwarding caller of that same call does not repeat it there: both
/// reads point at the same operand, and the direct read exists on its
/// own when the caller is removed. A rejection only a caller's binding
/// makes is still told at that call.
pub(in crate::values) fn emit_instance_report(
    report: Diagnostic,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    let untold = untold_paths(&report, paths, diagnostics);
    emit_labeled_instance_report(report, &untold, diagnostics, REJECTS_HERE);
}

/// CTRL-6, GEN-7p: [`emit_instance_report`] for a repeated `switch` label.
/// Two instances that one call leads to can reject the same written label.
/// That is one error, which names both routes (ERR-9), and each earlier label
/// that has its value: one can repeat another label than the other does.
pub(in crate::values) fn emit_label_report(
    report: Diagnostic,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    let untold = untold_paths(&report, paths, diagnostics);
    let labelled = report.clone().with_related(report.primary, REJECTS_HERE);
    for (here, calls) in at_outer_calls(&labelled, &untold) {
        let calls = calls.into_iter().flatten();
        let told = |existing: &Diagnostic| told_at(existing, &report, here.primary);
        let Some(index) = diagnostics.as_slice().iter().position(told) else {
            diagnostics.emit(naming_instances(here, calls));
            continue;
        };
        diagnostics.amend(index, |mut told| {
            for label in here.related {
                if !told.related.contains(&label) {
                    told.related.push(label);
                }
            }
            naming_instances(told, calls)
        });
    }
}

/// Labels the place in an instance's body that rejects.
const REJECTS_HERE: &str = "the instance's body rejects here";

/// The `paths` at whose outermost call `report` is still to be told, as
/// [`emit_instance_report`] says. Takes out the repeats of a direct call.
fn untold_paths<'p>(
    report: &Diagnostic,
    paths: &'p [Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) -> Vec<&'p [MakingCall]> {
    // A one-call path tells the rejection at the call that makes the
    // instance directly. Take out a repeat a forwarding caller of that
    // call told before this read.
    let direct: Vec<&[MakingCall]> = paths
        .iter()
        .filter(|path| path.len() == 1)
        .map(Vec::as_slice)
        .collect();
    for path in &direct {
        if let Some(call) = path.first() {
            drop_forwarded_repeats(diagnostics, report, call.at);
        }
    }
    let told: Vec<Location> = direct
        .iter()
        .filter_map(|path| path.first().map(|call| call.at))
        .collect();
    // A longer path repeats the rejection at its outermost call unless
    // the direct read of the same innermost call already told it.
    let mut untold = Vec::new();
    for path in paths {
        // GEN-13, ERR-9: the bound that rejects the outermost call is told
        // there once, though a callee in the instance passes it too.
        if report.code == Code::Catalogued(codes::INSTANCE_LIMIT)
            && path
                .last()
                .is_some_and(|call| limit_reported(diagnostics, call.at))
        {
            continue;
        }
        if path.len() > 1 {
            let Some(inner) = path.first() else {
                continue;
            };
            if told.contains(&inner.at)
                || diagnostics
                    .as_slice()
                    .iter()
                    .any(|existing| told_at(existing, report, inner.at))
            {
                continue;
            }
        }
        untold.push(path.as_slice());
    }
    untold
}

/// True when `existing` tells this rejection at `innermost`, the call
/// that makes the instance directly.
fn told_at(existing: &Diagnostic, report: &Diagnostic, innermost: Location) -> bool {
    existing.code == report.code
        && existing.message == report.message
        && existing.primary == innermost
        && existing
            .related
            .iter()
            .any(|label| label.location == report.primary && label.message == REJECTS_HERE)
}

/// Take out a repeat of this rejection told at a forwarding caller of
/// the call that now tells it directly.
fn drop_forwarded_repeats(diagnostics: &mut Diagnostics, report: &Diagnostic, innermost: Location) {
    let mut index = 0;
    while index < diagnostics.len() {
        let existing = &diagnostics.as_slice()[index];
        let repeat = existing.code == report.code
            && existing.message == report.message
            && existing.primary != innermost
            && existing.related.iter().any(|label| {
                label.location == innermost
                    && label.message.starts_with("this call makes the instance")
            })
            && existing
                .related
                .iter()
                .any(|label| label.location == report.primary && label.message == REJECTS_HERE);
        if repeat {
            diagnostics.remove(index);
        } else {
            index += 1;
        }
    }
}

/// Where `diagnostics` tells `report` already at the call at the end of
/// `path`, the one written outside every generic body (GEN-7p, ERR-9).
fn told_on(diagnostics: &Diagnostics, report: &Diagnostic, path: &[MakingCall]) -> Option<usize> {
    let call = path.last()?;
    (diagnostics.as_slice().iter()).position(|existing| told_at(existing, report, call.at))
}

/// Report an instance error with a label that identifies its failing source.
pub(crate) fn emit_labeled_instance_report(
    report: Diagnostic,
    paths: &[&[MakingCall]],
    diagnostics: &mut Diagnostics,
    source: &str,
) {
    let within = report.primary;
    emit_at_outer_calls(&report.with_related(within, source), paths, diagnostics);
}

/// GEN-7p: tell `report` at the outer call of each of `paths`, naming the
/// instances on the way.
pub(in crate::values) fn emit_at_outer_calls(
    report: &Diagnostic,
    paths: &[&[MakingCall]],
    diagnostics: &mut Diagnostics,
) {
    for (here, calls) in at_outer_calls(report, paths) {
        let calls = calls.into_iter().flatten();
        // The call that makes the instance can have told a repeat
        // (`argument_fails`), and so can another instance that the call leads
        // to: it is told once, naming both routes (GEN-7p, condition 3).
        match crate::constant::repeat_told(diagnostics, &here, here.primary) {
            Some(index) => diagnostics.amend(index, |told| naming_instances(told, calls)),
            None => {
                diagnostics.emit(naming_instances(here, calls));
            }
        }
    }
}

/// Labels the place in a default that rejects where a call leaves it out.
const OMITTED_HERE: &str = "the omitted default is checked here";

/// UNIT-8, GEN-7p: reports a fault of an omitted default at the outermost call
/// of each of `paths`. Two omissions that one call leads to can have the same
/// fault. That is one error, which names both routes (ERR-9).
pub(in crate::values) fn emit_omission_report(
    report: &Diagnostic,
    paths: &[&[MakingCall]],
    diagnostics: &mut Diagnostics,
) {
    let labelled = report.clone().with_related(report.primary, OMITTED_HERE);
    for (here, calls) in at_outer_calls(&labelled, paths) {
        let calls = calls.into_iter().flatten();
        // A repeated member or key can be told there in other words, as
        // [`emit_at_outer_calls`] says.
        match crate::constant::repeat_told(diagnostics, &here, here.primary) {
            Some(index) => diagnostics.amend(index, |told| naming_instances(told, calls)),
            None => emit_once(here, calls, diagnostics),
        }
    }
}

/// GEN-7p, condition 3, ERR-9: adds `reports`, what the calls and the omitted
/// defaults of one instance told, to `diagnostics`. A fault of a default that
/// another instance told at the same outside call is one error with it, which
/// gets the names of this instance's route.
pub(in crate::values) fn extend_with_omissions(
    diagnostics: &mut Diagnostics,
    reports: &Diagnostics,
) {
    for report in reports.as_slice() {
        let mut labels = report.related.iter();
        let source = labels.position(|label| label.message == OMITTED_HERE);
        let told = source.and_then(|source| {
            let shared = &report.related[..=source];
            diagnostics.as_slice().iter().position(|earlier| {
                (&earlier.code, earlier.rule) == (&report.code, report.rule)
                    && (earlier.primary, &earlier.message) == (report.primary, &report.message)
                    && earlier.related.starts_with(shared)
            })
        });
        let Some(index) = told else {
            diagnostics.emit(report.clone());
            continue;
        };
        diagnostics.amend(index, |mut told| {
            for label in &report.related {
                if !told.related.contains(label) {
                    told.related.push(label.clone());
                }
            }
            for note in &report.notes {
                if !told.notes.contains(note) {
                    told.notes.push(note.clone());
                }
            }
            told
        });
    }
}

/// `report` at each call that ends one of `paths`, in the order written, with
/// the paths that end there.
fn at_outer_calls<'p>(
    report: &Diagnostic,
    paths: &[&'p [MakingCall]],
) -> Vec<(Diagnostic, Vec<&'p [MakingCall]>)> {
    let mut groups = HashMap::<Location, Vec<&'p [MakingCall]>>::new();
    for &path in paths {
        if let Some(outer) = path.last() {
            groups.entry(outer.at).or_default().push(path);
        }
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by_key(|(at, _)| (at.file, at.span.start, at.span.end));
    groups
        .into_iter()
        .map(|(at, paths)| {
            let mut here = report.clone();
            here.primary = at;
            (here, paths)
        })
        .collect()
}

/// Emits `here`, naming the instances that `calls` make. GEN-7p, condition 3:
/// two instances that one call leads to can have the same fault. It is told
/// once, naming both routes.
fn emit_once<'c>(
    here: Diagnostic,
    calls: impl Iterator<Item = &'c MakingCall>,
    diagnostics: &mut Diagnostics,
) {
    let repeats = |existing: &Diagnostic| {
        (&existing.code, existing.rule) == (&here.code, here.rule)
            && (existing.primary, &existing.message) == (here.primary, &here.message)
            && existing.related.starts_with(&here.related)
            && existing.notes.starts_with(&here.notes)
    };
    let repeated = diagnostics.as_slice().iter().position(repeats);
    if let Some(index) = repeated {
        diagnostics.amend(index, |told| naming_instances(told, calls));
    } else {
        diagnostics.emit(naming_instances(here, calls));
    }
}

/// How a label or a note that names an instance begins. Its name and a closing
/// backtick follow.
const MAKES_INSTANCE: &str = "this call makes the instance `";

/// GEN-7p, conditions 2 and 3: `report`, told at the call outside every
/// generic body, with the instance that each of `calls` makes: in a note for
/// that call itself, and at its own place for one on the way.
pub(in crate::values) fn naming_instances<'c>(
    mut report: Diagnostic,
    calls: impl Iterator<Item = &'c MakingCall>,
) -> Diagnostic {
    for call in calls {
        let message = format!("{MAKES_INSTANCE}{}`", call.instance);
        if call.at == report.primary {
            if !report.notes.contains(&message) {
                report = report.with_note(message);
            }
        } else if !report
            .related
            .iter()
            .any(|label| label.location == call.at && label.message == message)
        {
            report = report.with_related(call.at, message);
        }
    }
    report
}

/// Whether `report` blames an instance made elsewhere than `report.primary`
/// (GEN-7p, TYPE-18): it names making calls, none of which is `report.primary`.
/// An independent concrete call inside a declaration instead points `primary`
/// at that making call itself and names the instance there.
pub(in crate::values) fn blames_outside_instance(report: &Diagnostic) -> bool {
    let is_making = |message: &str| message.starts_with(MAKES_INSTANCE);
    let at_primary = report.notes.iter().any(|message| is_making(message))
        || (report.related.iter())
            .any(|label| label.location == report.primary && is_making(&label.message));
    !at_primary && (report.related.iter()).any(|label| is_making(&label.message))
}

/// Whether `report` names each of `calls`, as [`naming_instances`] adds them.
fn names_calls(report: &Diagnostic, calls: &[MakingCall]) -> bool {
    calls.iter().all(|call| {
        let message = format!("{MAKES_INSTANCE}{}`", call.instance);
        call.at == report.primary && report.notes.contains(&message)
            || (report.related.iter())
                .any(|label| label.location == call.at && label.message == message)
    })
}

/// A call that makes an instance which the walk follows from an earlier call:
/// another route to it (GEN-7p).
pub(in crate::values) struct RepeatedCall {
    /// The instance. Its name does not tell it from every other one: two can
    /// differ in a const input, an answer or the candidates in view.
    pub(in crate::values) key: InstanceKey,
    /// What the call makes an instance of.
    pub(in crate::values) callee: (usize, usize),
    /// What it gives the generic parameters, for the instance's name.
    pub(in crate::values) generics: Vec<Argument>,
    /// What it gives the type packs, for the instance's name.
    pub(in crate::values) type_packs: Vec<hir::TypePackArgument>,
    /// Where the call is written.
    pub(in crate::values) at: Location,
    /// The place among the walk's parents of the instance that makes the call.
    pub(in crate::values) caller: usize,
    /// The root calls, by place, for which the instance was followed already.
    pub(in crate::values) roots: Vec<usize>,
}

/// An instance that is reported at one call outside every generic body.
pub(in crate::values) struct InstanceFault {
    key: InstanceKey,
    /// The reports there that judging the instance told. Another instance can
    /// have the same name and path, and a fault with the same message.
    reports: Vec<ReportId>,
    /// The instances on the routes that the reports name.
    named: HashSet<InstanceKey>,
}

/// The faults told so far, by the outside call.
pub(in crate::values) type InstanceFaults = HashMap<Location, Vec<InstanceFault>>;

impl ToldPaths {
    /// Whether no report of the instance asked for a path.
    pub(in crate::values) fn is_empty(&self) -> bool {
        self.key.is_none()
    }

    /// Adds the faults of the instance to `faults`. `callers` are the instances
    /// on its first route, `roots` the calls it is judged for, and `noted` the
    /// reports that judging it told.
    pub(in crate::values) fn add_faults(
        self,
        callers: &[InstanceKey],
        roots: &[&InstanceRoot],
        noted: &[ReportId],
        diagnostics: &Diagnostics,
        faults: &mut InstanceFaults,
    ) {
        let Some(key) = self.key else { return };
        // A report that names no instance, such as one of a limit, is left.
        let told: Vec<_> = (noted.iter())
            .filter_map(|&id| Some((id, &diagnostics.as_slice()[diagnostics.index_of(id)?])))
            .collect();
        for path in &self.paths {
            let Some(outer) = path.last() else { continue };
            let here = |report: &Diagnostic| {
                let at = report.primary;
                let made_by = |root: &&InstanceRoot| root.at == at && root.outermost() == outer.at;
                (at == outer.at || roots.iter().any(made_by)) && names_calls(report, path)
            };
            faults.entry(outer.at).or_default().push(InstanceFault {
                key: key.clone(),
                reports: (told.iter())
                    .filter(|(_, report)| here(report))
                    .map(|&(id, _)| id)
                    .collect(),
                named: callers.iter().chain([&key]).cloned().collect(),
            });
        }
    }
}

/// GEN-7p, condition 3, ERR-9: an instance is judged once, for the first call
/// that makes it. Adds the other routes of one walk to what `faults` are
/// reported. They are added after the walk, since a longer route can reach an
/// instance that is judged already.
pub(in crate::values) fn name_other_routes(
    program: &Program,
    routes: &OtherRoutes<'_>,
    faults: &mut InstanceFaults,
    rejections: &mut InstanceCallRejections,
    diagnostics: &mut Diagnostics,
) {
    if routes.repeated.is_empty() || faults.is_empty() {
        return;
    }
    let mut seen = HashSet::new();
    for outside in routes.roots.iter().map(InstanceRoot::outermost) {
        if !seen.insert(outside) {
            continue;
        }
        for fault in faults.get_mut(&outside).into_iter().flatten() {
            let added = routes.unnamed(program, outside, &mut fault.named);
            if added.is_empty() {
                continue;
            }
            for &id in &fault.reports {
                if let Some(index) = diagnostics.index_of(id) {
                    diagnostics.amend(index, |report| naming_instances(report, added.iter()));
                }
            }
            rejections.add_route(&fault.key, outside, &added);
        }
    }
}

/// The routes of one walk beside the first to each instance.
pub(in crate::values) struct OtherRoutes<'a> {
    /// The calls that make the walk's root.
    pub(in crate::values) roots: &'a [InstanceRoot],
    /// The walk's parents.
    pub(in crate::values) parents: &'a [Parent],
    /// The instance of each parent. An omitted default on the way has none.
    pub(in crate::values) keys: &'a [Option<InstanceKey>],
    /// The calls that begin the other routes.
    pub(in crate::values) repeated: &'a [RepeatedCall],
}

impl OtherRoutes<'_> {
    /// The calls on other routes from the call at `outside` to the instances
    /// in `named`. Adds the instances on those routes to `named`: each can
    /// have other routes of its own.
    fn unnamed(
        &self,
        program: &Program,
        outside: Location,
        named: &mut HashSet<InstanceKey>,
    ) -> Vec<MakingCall> {
        let mut added = Vec::new();
        let mut left: Vec<_> = self.repeated.iter().collect();
        loop {
            let before = left.len();
            left.retain(|call| {
                let mut roots = call.roots.iter().map(|&root| &self.roots[root]);
                let root = roots.find(|root| root.outermost() == outside);
                let Some(root) = root.filter(|_| named.contains(&call.key)) else {
                    return true;
                };
                // A recursion is no other route to the instance.
                if !self.keys_out(call.caller).any(|key| *key == call.key) {
                    let (callee, at) = (call.callee, call.at);
                    let (generics, packs) = (&call.generics, &call.type_packs);
                    added.push(MakingCall::new(program, callee, generics, packs, at));
                    self.add_way_out(call.caller, root, named, &mut added);
                }
                false
            });
            if left.len() == before {
                return added;
            }
        }
    }

    /// The instances from the parent at `index` out to the root.
    pub(in crate::values) fn keys_out(&self, index: usize) -> impl Iterator<Item = &InstanceKey> {
        std::iter::successors(Some(index), move |&index| self.parents[index].1)
            .filter_map(move |index| self.keys[index].as_ref())
    }

    /// Adds the calls from the parent at `caller` out to `root`, up to an
    /// instance that is named already with its own way out.
    fn add_way_out(
        &self,
        caller: usize,
        root: &InstanceRoot,
        named: &mut HashSet<InstanceKey>,
        added: &mut Vec<MakingCall>,
    ) {
        for index in std::iter::successors(Some(caller), |&index| self.parents[index].1) {
            if let Some(key) = &self.keys[index]
                && !named.insert(key.clone())
            {
                return;
            }
            let (call, outer) = &self.parents[index];
            if outer.is_some() {
                added.push(call.clone());
            } else if let Some(via) = &root.via {
                added.extend(via.calls().cloned());
            } else {
                added.push(MakingCall {
                    at: root.at,
                    instance: call.instance.clone(),
                });
            }
        }
    }
}

/// Gather the paths that make each instance and give it this rejection.
#[derive(Default)]
pub(in crate::values) struct InstanceCallRejections {
    by_instance: HashMap<InstanceKey, Vec<usize>>,
    reports: Vec<(Diagnostic, Vec<Vec<MakingCall>>)>,
}

impl InstanceCallRejections {
    /// GEN-7p: report graph faults that name the making instances and
    /// tell the other checks at the calls that make the instance, with
    /// `message` at their graph destinations. `body` is the instance's.
    pub(in crate::values) fn graph_reports(
        &mut self,
        program: &Program,
        chain: &InstanceChain,
        selecting: &[values::candidates::Selecting],
        body: &[hir::Stmt],
        (reports, message): (&Diagnostics, &str),
        diagnostics: &mut Diagnostics,
    ) {
        let mut elsewhere = Diagnostics::new();
        for report in reports.as_slice() {
            if body_already_reported(diagnostics, report)
                || unresolved_there(body, diagnostics, report)
            {
                continue;
            }
            // GEN-7i: a bound that settles in a graph names the same
            // instances as a bound checked by rereading a value body.
            // So does what a body does with a `signal` (GEN-7m, GEN-7o), and
            // a `requires` that does not hold in the instance (GEN-7g).
            if [
                codes::LIST_INDEX,
                codes::SIGNAL_POSITION,
                codes::DELTA_UNSUPPORTED_SHAPE,
                codes::REQUIRES_UNMET,
            ]
            .map(Code::Catalogued)
            .contains(&report.code)
            {
                emit_instance_report(
                    report.clone(),
                    &chain.paths(program, chain.from),
                    diagnostics,
                );
            } else if let Some(call) = selected_call_for_connection(selecting, report) {
                self.record(program, chain, call, vec![report.clone()], diagnostics);
            } else {
                elsewhere.emit(report.clone());
            }
        }
        // Most instances have no fault, and a path is as long as the chain.
        if elsewhere.is_empty() {
            return;
        }
        let from: Vec<_> = chain.from.iter().map(|root| root.at).collect();
        // One path for each of `from`, in its order.
        let paths = chain.paths(program, chain.from);
        let named = |report: Diagnostic, root: usize, diagnostics: &mut Diagnostics| {
            emit_once(report, paths[root].iter(), diagnostics);
        };
        lifting::report_instance_checks(&elsewhere, &from, diagnostics, message, (told_at, &named));
    }

    pub(in crate::values) fn record(
        &mut self,
        program: &Program,
        chain: &InstanceChain,
        call: Location,
        reports: Vec<Diagnostic>,
        diagnostics: &Diagnostics,
    ) {
        if reports.is_empty() {
            return;
        }
        // A call rejected for a `requires` makes no instance to judge
        // further (ERR-9: "Do not demand cascaded diagnostics").
        let callers: Vec<_> = chain
            .from
            .iter()
            .filter(|root| !unmet_reported(diagnostics, root.at))
            .collect();
        if callers.is_empty() {
            return;
        }
        let made = chain.made;
        let key = instance_key(program, made);
        let reports_of = self.by_instance.entry(key).or_default();
        let instance = instance_note(program, made.callee, &made.generics, &made.type_packs);
        let paths = chain.paths(program, callers);
        for report in reports {
            let mut report = report.with_note(&instance);
            if report.primary != call {
                let within = report.primary;
                report.primary = call;
                report = report.with_related(within, "here, in that call");
            }
            if let Some(index) = reports_of
                .iter()
                .copied()
                .find(|&index| self.reports[index].0 == report)
            {
                self.reports[index].1.extend_from_slice(&paths);
            } else {
                reports_of.push(self.reports.len());
                self.reports.push((report, paths.clone()));
            }
        }
    }

    /// GEN-7p: adds `calls`, other routes from the call at `outside` to the
    /// instance of `key`, to what rejects the instance there.
    fn add_route(&mut self, key: &InstanceKey, outside: Location, calls: &[MakingCall]) {
        for &index in self.by_instance.get(key).into_iter().flatten() {
            let paths = &mut self.reports[index].1;
            let ends = |path: &&Vec<MakingCall>| path.last().is_some_and(|call| call.at == outside);
            if let Some(outer) = paths
                .iter()
                .find(ends)
                .and_then(|path| path.last())
                .cloned()
            {
                paths.push(calls.iter().cloned().chain([outer]).collect());
            }
        }
    }

    pub(in crate::values) fn emit(self, diagnostics: &mut Diagnostics) {
        for (report, paths) in self.reports {
            emit_instance_report(report, &paths, diagnostics);
        }
    }
}

/// GEN-8, ERR-9: true where the declaration of `body` already says that the
/// call of `report` leaves the same parameters unresolved. A call that waits
/// for nothing is judged there, at its callee's name, and each instance finds
/// it open again. A report inside one of its arguments is of another call.
fn unresolved_there(body: &[hir::Stmt], diagnostics: &Diagnostics, report: &Diagnostic) -> bool {
    let mut told: Vec<Location> = diagnostics
        .as_slice()
        .iter()
        .filter(|existing| {
            contains_location(report.primary, existing.primary)
                && values::reports::same_unresolved(existing, report)
        })
        .map(|existing| existing.primary)
        .collect();
    if told.is_empty() {
        return false;
    }
    let mut found = false;
    hir::walk_statements(body, &mut |value| {
        if value.at == report.primary
            && let ExprKind::Call { arguments, .. } = &value.kind
        {
            found = true;
            told.retain(|&at| {
                !arguments
                    .iter()
                    .any(|argument| contains_location(argument.value.at, at))
            });
        }
    });
    found && !told.is_empty()
}

/// An argument or setting that became a connection can point at the
/// selected call that supplies it. Other graph checks keep their own
/// destinations.
fn selected_call_for_connection(
    selecting: &[values::candidates::Selecting],
    report: &Diagnostic,
) -> Option<Location> {
    if report.code != Code::Catalogued(codes::CONNECTION_AS_CONSTANT)
        || !matches!(report.rule, Some("FN-3" | "FN-15" | "EXPR-14"))
    {
        return None;
    }
    selecting
        .iter()
        .filter(|call| contains_location(call.at, report.primary))
        .min_by_key(|call| call.at.span.end - call.at.span.start)
        .map(|call| call.name)
}

/// True where the bound on a requirement's test has been reported at a
/// span that starts where `at` does (GEN-13, ERR-9).
pub(super) fn limit_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    reported_at(diagnostics, codes::INSTANCE_LIMIT, at)
}

/// True where a `requires.unmet` has been reported at `at` already.
pub(in crate::values) fn unmet_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    reported_at(diagnostics, codes::REQUIRES_UNMET, at)
}

/// True where `code` has been reported at a span that starts where `at` does.
fn reported_at(diagnostics: &Diagnostics, code: &'static str, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(code)
            && earlier.primary.file == at.file
            && earlier.primary.span.start == at.span.start
    })
}

/// True where a `requires.unmet` has been reported within the call at `at`.
pub(in crate::values) fn unmet_within(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::REQUIRES_UNMET)
            && contains_location(at, earlier.primary)
    })
}

/// True where the typer rejected the call or struct application of
/// `callee` at `at`, given `generics` and `type_packs`, because its
/// `requires` does not hold (GEN-3). A rejected one makes no instance, so
/// no body is read for it: a report from that body would cascade (ERR-9).
///
/// The decision is the one the typer recorded
/// ([`Program::rejected_instances`]), made with every fact the call gave.
/// Several applications written in one annotation share one location,
/// `tuple<OnlyInt<str>, Holder<T>>`: each is told by its own callee and
/// arguments, so only the one rejected is left out.
pub(in crate::values) fn rejected_instance(
    program: &Program,
    (callee, at): ((usize, usize), Location),
    (generics, type_packs): (&[Argument], &[hir::TypePackArgument]),
    diagnostics: &Diagnostics,
) -> bool {
    // EXPR-7: a `requires` with an index outside its tuple rejects as
    // `tuple.index`, at the application or, where the index names no
    // parameter, in the `requires` itself (ERR-9). One whose quantifiers are
    // past a limit rejects as that (GEN-13).
    if !unmet_reported(diagnostics, at)
        && !reported_at(diagnostics, codes::TUPLE_INDEX, at)
        && !limit_reported(diagnostics, at)
        && !rejections::rejected_in_callee(program, callee, at)
    {
        return false;
    }
    let slots = requirement_slots(program, callee, generics, type_packs);
    rejections::recorded_rejection(program, (callee, at), (&slots, type_packs), None)
}

/// The types of each pack in `type_packs`, by the pack's generic
/// position: what tells two calls' packs apart for
/// [`rejected_instance`].
pub(super) fn pack_types(type_packs: &[hir::TypePackArgument]) -> Vec<(usize, Vec<Type>)> {
    type_packs
        .iter()
        .map(|pack| (pack.parameter, pack.types.clone()))
        .collect()
}

/// The output an arrowless requirement asks of a fixed-result
/// operator (GEN-8): a result no generic of the operator names,
/// whatever the call says. `first<T>(value: T) -> str` asks a `str`,
/// so an arrowless requirement of it and a call of it are one test.
pub(super) fn fixed_result(program: &Program, operator: OperatorRef) -> Option<Type> {
    let Detail::Callable(public) = program.modules[operator.module]
        .details
        .get(operator.declaration)?
    else {
        return None;
    };
    let own: Vec<Location> = public.generics.iter().map(|generic| generic.at).collect();
    public
        .result
        .as_ref()
        .filter(|result| !mentions(result, &own))
        .cloned()
}

/// True where a `requires.cycle` has been reported at `at` already.
pub(in crate::values) fn cycle_reported(diagnostics: &Diagnostics, at: Location) -> bool {
    diagnostics.as_slice().iter().any(|earlier| {
        earlier.code == Code::Catalogued(codes::REQUIRES_CYCLE)
            && earlier.primary.file == at.file
            && earlier.primary.span.start == at.span.start
    })
}

/// The rejection of a test of a requirement that comes, with a negation
/// on the way, back to a candidate whose `requires` it is already
/// testing with the same types (GEN-16, GEN-24), at the call or the
/// requirement that began the whole test, `at`; `repeat` is where the
/// requirement the test comes back to is written, where it is known. The
/// catalogue's row for `requires.cycle` is proposed.
pub(in crate::values) fn cycle(
    program: &Program,
    operator: OperatorRef,
    at: Location,
    repeat: Option<Location>,
) -> Diagnostic {
    let name = &program.modules[operator.module].declarations[operator.declaration].name;
    let report = error(
        Category::Constraint,
        codes::REQUIRES_CYCLE,
        at,
        format!(
            "a test of the requirement `{name}` comes, with a negation on the way, back to a \
             candidate whose `requires` it is already testing with the same types"
        ),
        "GEN-16",
    );
    match repeat {
        Some(site) => report.with_related(site, "the requirement the test comes back to"),
        None => report,
    }
}

/// The rejection of a test of a requirement that comes, with no
/// negation on the way, back to a candidate whose `requires` it is
/// already testing with the same types, where a requirement tested on
/// the way holds with that candidate left out and does not hold with
/// it counted (GEN-10, GEN-16, GEN-24), at the call or the requirement
/// that began the whole test, `at`; `repeat` is where the requirement
/// the test comes back to is written. The catalogue's row for
/// `requires.cycle` is proposed.
pub(in crate::values) fn cycle_flip(
    program: &Program,
    operator: OperatorRef,
    at: Location,
    repeat: Option<Location>,
    rule: &'static str,
) -> Diagnostic {
    let name = &program.modules[operator.module].declarations[operator.declaration].name;
    let report = error(
        Category::Constraint,
        codes::REQUIRES_CYCLE,
        at,
        format!(
            "a test of the requirement `{name}` comes back to a candidate whose `requires` it \
             is already testing with the same types, and a requirement tested on the way holds \
             with that candidate left out and does not hold with it counted"
        ),
        rule,
    );
    match repeat {
        Some(site) => report.with_related(site, "the requirement the test comes back to"),
        None => report,
    }
}

/// What an instance a call makes is ([`InstanceKey`]): its declaration,
/// its generic arguments, what answers its requirements, its const inputs
/// and whose test candidates it sees. A constant argument is its value
/// however it is written, so `turn<0>` and the `turn<((N + 1) % 2)>` that
/// comes back to it are one instance. It is the key the instance is made
/// by ([`Program::make_instance`](crate::values::InstanceRequests::make_instance)).
pub(in crate::values) fn instance_key(program: &Program, made: &Made) -> InstanceKey {
    program.instance_key(
        made.callee,
        &made.generics,
        &made.answers,
        made_inputs(made),
    )
}

/// The inputs a made call gives its instance.
pub(in crate::values) fn made_inputs(made: &Made) -> crate::InstanceInputs<'_> {
    crate::InstanceInputs {
        type_packs: &made.type_packs,
        constants: &made.constants.values,
        test_candidates: made.test_candidates,
        ..crate::InstanceInputs::default()
    }
}

/// The constants in `argument`, a generic argument a call in a generic
/// body gives, that the body works out from its own generic parameters,
/// declared at `declared`: `M * 2`, `-M`, `[M, 1]`, and one in a type,
/// `list<i64, M + 1>`. A parameter passed on as it is, `M`, is none.
pub(in crate::values) fn computed(argument: &Argument, declared: &[Location]) -> Vec<Constant> {
    let worked = |constant: &Constant| {
        constant.value.names_one_of(declared)
            && !matches!(constant.value, ConstantValue::Parameter { .. })
    };
    match argument {
        Argument::Constant(constant) if worked(constant) => vec![constant.clone()],
        Argument::Constant(_) | Argument::NoResult => Vec::new(),
        Argument::Type(ty) => {
            // `any_part` takes a closure that cannot change what it
            // captures: the constants found are kept in a `RefCell`.
            let found = std::cell::RefCell::new(Vec::new());
            ty.any_part(&|_| false, &|constant| {
                if worked(constant) {
                    found.borrow_mut().push(constant.clone());
                }
                false
            });
            found.into_inner()
        }
    }
}

/// The rejection of `call`, a call in a generic body, where a generic
/// argument it works out from the body's parameters, with what an
/// instance gives them, `map`, has no value: its evaluation fails, or
/// this compiler does not work it out. Its primary place is the call in
/// the body; the caller puts it where the instance is made.
///
/// GEN-8: "The value a call gives a generic value parameter is a
/// compile-time constant ... Any other rejects." ERR-9: "Required constant
/// failures reject where specified": one that fails is a
/// `constant.failure`, as the same argument written in place,
/// `times<(4 * 4611686018427387904)>`, is.
pub(in crate::values) fn argument_fails(
    program: &Program,
    call: &Made,
    map: &[(Location, &Argument)],
    declared: &[Location],
    constants: &crate::constant::Constants,
) -> Option<hgl_diagnostics::Diagnostic> {
    let given = |at: Location| {
        map.iter()
            .find(|(own, _)| *own == at)
            .and_then(|(_, argument)| match argument {
                Argument::Constant(constant) => Some(constant.value.clone()),
                Argument::Type(_) | Argument::NoResult => None,
            })
    };
    let (module, declaration) = call.callee;
    let unit = program.modules.get(module)?;
    let parameters: &[GenericParameter] = match unit.details.get(declaration)? {
        Detail::Callable(signature) => &signature.generics,
        Detail::Struct(read) => &read.generics,
        _ => return None,
    };
    let callee = &unit.declarations[declaration].name;
    for (index, argument) in call.generics.iter().enumerate() {
        for constant in computed(argument, declared) {
            let known = (program, constants);
            let value = crate::substitution::operand_types_placed(constant.value.clone(), map);
            let unvalued = crate::constant::unvalued_when_given(
                &value,
                &given,
                known,
                Some(crate::values::part_equalities::compare_constants),
            );
            let Some(unvalued) = unvalued else {
                continue;
            };
            let parameter = parameters.get(index).map_or_else(
                || "a generic parameter".to_string(),
                |generic| format!("`{}`", generic.name),
            );
            // GEN-2d, condition 7: a default the call leaves in place that
            // names an earlier parameter is no constant for the call instead.
            let taken =
                matches!(argument, Argument::Constant(_)) && call.defaulted.contains(&index);
            let (code, why) = unvalued.for_a_call();
            let code = if taken && !matches!(unvalued, crate::constant::Unvalued::Repeats(_)) {
                codes::GENERIC_ARGUMENT_CONSTANT
            } else {
                code
            };
            let what = match argument {
                Argument::Constant(_) => format!(
                    "{parameter} of `{callee}` is a generic value parameter, and what it is \
                     given, `{}`, {why}",
                    constant.text
                ),
                Argument::Type(ty) => format!(
                    "{parameter} of `{callee}` is given `{ty}`, and `{}` in it {why}",
                    constant.text
                ),
                Argument::NoResult => continue,
            };
            return Some(
                unvalued
                    .placed_in(error(Category::Type, code, call.at, what, "GEN-8"))
                    .with_related(
                        call.at,
                        format!(
                            "`{callee}` is called here, with the generic arguments this call gives \
                         the function it calls"
                        ),
                    ),
            );
        }
    }
    None
}

/// Reports each call in `from` whose instances go past what is followed
/// ([`Limit::Instances`], [`Limit::ArgumentText`], [`Limit::TypeNesting`]):
/// what is past it is not told, and is not taken to hold (GEN-3). `callee`
/// is the declaration whose instance was being followed there. One already
/// rejected for a `requires` is not reported again (ERR-9: "Do not demand
/// cascaded diagnostics").
pub(crate) fn past_the_limit(
    from: &[Location],
    (module, declaration): (usize, usize),
    program: &Program,
    diagnostics: &mut Diagnostics,
) {
    let name = &program.modules[module].declarations[declaration].name;
    let arguments = if program.needs_const_inputs((module, declaration)) {
        "compile-time arguments"
    } else {
        "generic arguments"
    };
    let limit = |limit| program.limits.value(limit);
    let (instances, text) = (limit(Limit::Instances), limit(Limit::ArgumentText));
    let nesting = limit(Limit::TypeNesting);
    instance_limit(
        from,
        format!(
            "the instances of `{name}` this call makes do not end within the \
             {instances} this compiler follows, with {arguments} no longer than \
             {text} characters written out and types in them no deeper than \
             {nesting}: the `requires` and the {arguments} of those past them are \
             not told"
        ),
        diagnostics,
    );
}

/// Report the GEN-13 bound on pack shapes that keep growing along one call path.
pub(in crate::values) fn past_pack_growth_limit(
    at: Location,
    (module, declaration): (usize, usize),
    program: &Program,
    growth: usize,
    diagnostics: &mut Diagnostics,
) {
    let name = &program.modules[module].declarations[declaration].name;
    instance_limit(
        &[at],
        format!(
            "the instances of `{name}` this call makes keep adding pack entries beyond the \
             {growth} increases this compiler follows"
        ),
        diagnostics,
    );
}

pub(super) fn instance_limit(from: &[Location], message: String, diagnostics: &mut Diagnostics) {
    for &at in from {
        let rejected = diagnostics.as_slice().iter().any(|earlier| {
            earlier.code == Code::Catalogued(codes::REQUIRES_UNMET)
                && earlier.primary.file == at.file
                && earlier.primary.span.start == at.span.start
        });
        // GEN-13 catalogues the code, proposed, for instances past
        // the implementation's bound.
        let report = crate::error(
            Category::Type,
            codes::INSTANCE_LIMIT,
            at,
            message.clone(),
            "GEN-13",
        );
        // GEN-13 and ERR-9: the call that makes the first of them rejects
        // once; a second walk that meets a bound there adds nothing.
        let limited = diagnostics.as_slice().iter().any(|earlier| {
            earlier.code == Code::Catalogued(codes::INSTANCE_LIMIT) && earlier.primary == at
        });
        if !rejected && !limited {
            diagnostics.emit(report);
        }
    }
}

/// The struct applications `ty`, written at `at`, makes, at any depth,
/// each that gives generic arguments.
pub(in crate::values) fn applied_in(
    program: &Program,
    ty: &Type,
    at: Location,
    test_candidates: Option<crate::TestCandidateScope>,
    made: &mut Vec<Made>,
) {
    let mut found = Vec::new();
    struct_applications(ty, &mut found);
    for (callee, generics, widths) in found {
        if applies_arguments(program, callee, &generics) {
            made.push(Made {
                rejected: false,
                callee,
                type_packs: crate::key_types::retained_packs(
                    program,
                    callee,
                    &generics,
                    widths.as_deref(),
                ),
                generics,
                defaulted: Vec::new(),
                constants: ConstArguments::default(),
                answers: Vec::new(),
                laws: Vec::new(),
                test_candidates,
                required: None,
                at,
                via: None,
            });
        }
    }
}

/// GEN-7c: the declaration identity of a directly forwarded value.
pub(super) fn forwarded_parameter(argument: &Argument) -> Option<Location> {
    match argument {
        Argument::Constant(Constant {
            value: ConstantValue::Parameter { at, .. },
            ..
        }) => Some(*at),
        _ => None,
    }
}

/// GEN-7c, GEN-13b: check the forwarded types and record the type
/// each marked slot gives its value after nullable promotion (EXPR-5).
pub(super) fn plain_forwarding(
    program: &Program,
    callee: (usize, usize),
    original: &[Argument],
    value_types: &mut [(usize, Type)],
    own: &[Location],
) -> bool {
    let Some((parameters, _)) = required(program, callee) else {
        return false;
    };
    if value_types.is_empty() {
        return false;
    }
    let given: Vec<_> = parameters.iter().map(|p| p.at).zip(original).collect();
    parameters
        .iter()
        .zip(original)
        .enumerate()
        .all(|(slot, (parameter, argument))| {
            let Argument::Constant(constant) = argument else {
                return true;
            };
            if !constant.value.names_one_of(own) {
                return true;
            }
            let GenericKind::Value(mark) = &parameter.kind else {
                return false;
            };
            let Some((_, actual)) = value_types.iter_mut().find(|(index, _)| *index == slot) else {
                return mark.is_untold() && forwarded_parameter(argument).is_none();
            };
            // GEN-7c.2: a type linked to another keeps its identity. A
            // marked slot takes it only where the mark is that one too.
            if names_parameter(actual) {
                return mark.is_untold()
                    || same_type(&program.specialize_type(mark, &given), actual) == Some(true);
            }
            // GEN-7c.2, GEN-13b: an unmarked struct slot keeps the
            // forwarded list's declared type, with no conversion.
            if mark.is_untold()
                && constants::known_list(actual)
                && forwarded_parameter(argument).is_some()
                && program.modules[callee.0].declarations[callee.1].kind == DeclarationKind::Struct
            {
                return true;
            }
            plain_value_type(actual)
                && (mark.is_untold()
                    || declared_value_type(program, parameter, &given).is_some_and(|expected| {
                        if let Type::Nullable(inner) = &expected
                            && same_type(actual, inner) == Some(true)
                        {
                            *actual = expected;
                            return true;
                        }
                        plain_value_type(&expected) && same_type(actual, &expected) == Some(true)
                    }))
        })
}

/// A key supplied as a value argument can constrain that argument's own trials.
pub(in crate::values) fn passes_value_on(generics: &[Argument], parameter: Location) -> bool {
    generics.iter().any(
        |arg| matches!(arg, Argument::Constant(value) if value.value.names_one_of(&[parameter])),
    )
}

/// True where a generic argument names one of `declared`, the generic
/// parameters of the declaration the call is written in.
pub(in crate::values) fn passes_on(generics: &[Argument], declared: &[Location]) -> bool {
    !declared.is_empty()
        && generics.iter().any(|argument| match argument {
            Argument::Constant(constant) => constant.value.names_one_of(declared),
            Argument::NoResult => false,
            Argument::Type(ty) => ty.any_part(
                &|part| matches!(part, Type::Parameter { at, .. } if declared.contains(at)),
                &|constant| constant.value.names_one_of(declared),
            ),
        })
}

/// True where a written argument reflects a member of a named pack
/// (GEN-17). Source requirement checking can read its stated type.
pub(super) fn reflects(generics: &[Argument], packs: &[Location]) -> bool {
    reflects_where(generics, packs, |_, _, _| true)
}

/// GEN-7c.5: a struct application can use a member guaranteed by
/// the pack's bounds, even before the pack itself is supplied.
pub(super) fn reflects_where(
    generics: &[Argument],
    packs: &[Location],
    admitted: impl Fn(Location, &Constant, bool) -> bool,
) -> bool {
    generics.iter().any(|argument| match argument {
        Argument::Constant(_) | Argument::NoResult => false,
        Argument::Type(ty) => ty.any_part(
            &|part| {
                matches!(part, Type::PackMember { pack, key, by_position, .. }
                if packs.contains(pack) && admitted(*pack, key, *by_position))
            },
            &|_| false,
        ),
    })
}

/// An inferred pack can pass on a type of the enclosing generic body too.
pub(in crate::values) fn packs_pass_on(
    packs: &[hir::TypePackArgument],
    declared: &[Location],
) -> bool {
    packs
        .iter()
        .flat_map(hir::TypePackArgument::types_with_prefix)
        .any(|ty| mentions(ty, declared))
}

/// GEN-13d: a substitution past the type-size bound yields Unknown.
/// It cannot serve as a stable instance key for a growing argument.
pub(in crate::values) fn substitution_exceeded(
    program: &Program,
    call: &Made,
    failures: u64,
    from: &[Location],
    diagnostics: &mut Diagnostics,
) -> bool {
    // Struct expansion has its own bounds and diagnostics for recursive
    // fields and inherited types (TYPE-4, TYPE-6). A truncated type there
    // does not establish an unbounded chain of function instances.
    if crate::declared::size_failures() != failures
        && matches!(
            &program.modules[call.callee.0].details[call.callee.1],
            Detail::Callable(_)
        )
    {
        instance_limit(
            from,
            "the generic arguments this call makes exceed the type-size bound".to_string(),
            diagnostics,
        );
        return true;
    }
    false
}

/// GEN-17b: resolve `Ps[key]` anywhere in an argument type before
/// `placed` treats a remaining reference to the caller's pack as unknown.
/// Keep ordinary substitution for types without members and failed lookups.
pub(in crate::values) fn project_members(
    ty: &Type,
    map: &[(Location, &Argument)],
    packs: &PackTypes<'_>,
) -> Option<Type> {
    if !ty.any_part(&|part| matches!(part, Type::PackMember { .. }), &|_| false) {
        return None;
    }
    packs.project(ty, map).ok()
}

/// GEN-1a, GEN-17b: a call or a requirement's answer can capture a
/// member of the caller's pack without forwarding that pack as a whole.
pub(in crate::values) fn place_packs(
    packs: &mut [hir::TypePackArgument],
    map: &[(Location, &Argument)],
    declared: &[Location],
    enclosing: &PackTypes<'_>,
) {
    for pack in packs {
        pack.place_types(|ty| {
            enclosing.place_argument(ty, map, |ty| {
                let ty = project_members(ty, map, enclosing)
                    .unwrap_or_else(|| substitute_within(ty, map));
                placed(ty, declared)
            })
        });
        enclosing.place_forwarded(pack);
    }
}

/// An instance that a walk has followed, with the place among the walk's own
/// of the one that makes it. `None` for the root.
pub(in crate::values) type Parent = (MakingCall, Option<usize>);

/// GEN-13: limit growth along one path without limiting a single pack's
/// width, independent calls, or recursion over an unchanged pack shape.
pub(in crate::values) const PACK_GROWTH: usize = 64;

/// How many entries the packs of one instance of a declaration have.
#[derive(Clone, Copy)]
pub(in crate::values) struct PackShape {
    pub(in crate::values) declaration: (usize, usize),
    pub(in crate::values) entries: usize,
}

impl PackShape {
    /// The shape of an application of a struct with `arguments`, which hold
    /// its pack's types beside one for each other parameter (GEN-10c). The
    /// packs of a function are followed apart from these.
    pub(in crate::values) fn of_struct(
        program: &Program,
        (module, declaration): (usize, usize),
        arguments: &[Argument],
    ) -> Self {
        let entries = match program.modules[module].details.get(declaration) {
            Some(Detail::Struct(read)) => (arguments.len() + 1).saturating_sub(read.generics.len()),
            _ => 0,
        };
        Self {
            declaration: (module, declaration),
            entries,
        }
    }

    /// Whether the pack has grown more than [`PACK_GROWTH`] times among the
    /// instances of its declaration in `ancestors`, nearest first (GEN-13).
    pub(in crate::values) fn exceeds_growth(self, ancestors: impl Iterator<Item = Self>) -> bool {
        if self.entries <= PACK_GROWTH {
            return false;
        }
        let mut width = self.entries;
        ancestors
            .filter(|ancestor| {
                if ancestor.declaration == self.declaration && ancestor.entries < width {
                    width = ancestor.entries;
                    true
                } else {
                    false
                }
            })
            .nth(PACK_GROWTH)
            .is_some()
    }
}

/// GEN-10d: keep the expanded pack boundaries on a nested construction.
/// TYPE-25.8: a struct keeps only the parts of a key that its declaration uses.
pub(in crate::values) fn spread_call(
    program: &Program,
    call: &Made,
    judged: bool,
    packs: (&[(Location, &Argument)], &PackTypes<'_>),
    place: impl Fn(&Argument) -> Argument,
) -> Option<(Vec<Argument>, Vec<hir::TypePackArgument>)> {
    let generics = &call.generics;
    let (is_struct, split) = match program.modules[call.callee.0].details.get(call.callee.1) {
        Some(Detail::Struct(read)) => (true, read.pack_widths(&call.type_packs)),
        _ => (false, None),
    };
    let normalize = |arguments: &mut [Argument], widths: Option<&[usize]>| {
        if is_struct {
            let (module, declaration) = call.callee;
            program.normalize_key_arguments(module, declaration, arguments, widths);
        }
    };
    if !judged && split.is_none() {
        let mut arguments: Vec<_> = generics.iter().map(place).collect();
        normalize(&mut arguments, None);
        return Some((arguments, call.type_packs.clone()));
    }
    let mut lengths = Vec::new();
    let mut arguments = spread_arguments(
        generics,
        packs,
        place,
        split.as_ref().and(Some(&mut lengths)),
    )?;
    let packs = match split {
        Some(split) => {
            let widths = split.expanded(lengths.into_iter(), &arguments);
            normalize(&mut arguments, widths.as_deref());
            crate::key_types::construction_packs(
                program,
                call.callee,
                &arguments,
                widths.as_deref(),
                true,
            )
        }
        None => {
            normalize(&mut arguments, None);
            call.type_packs.clone()
        }
    };
    Some((arguments, packs))
}

/// The `generics` that a call gives in an instance's body, each as `place`
/// puts it there. GEN-10d: a struct's hold every type of a pack that is spread
/// among them. `None` where the arguments together weigh
/// more than [`WEIGHT`], told before the rest are made: a field may spread the
/// pack many times, and each of its types may be large.
fn spread_arguments(
    generics: &[Argument],
    (map, enclosing): (&[(Location, &Argument)], &PackTypes<'_>),
    place: impl Fn(&Argument) -> Argument,
    mut lengths: Option<&mut Vec<usize>>,
) -> Option<Vec<Argument>> {
    let mut arguments = Vec::new();
    let mut total = 0usize;
    for argument in generics {
        let given: Vec<Argument> = match spread_types(argument, map, enclosing) {
            Some(types) => types.into_iter().map(Argument::Type).collect(),
            None => vec![argument.clone()],
        };
        if let Some(lengths) = &mut lengths {
            lengths.push(given.len());
        }
        for argument in &given {
            let argument = place(argument);
            total = total.saturating_add(argument_weight(&argument));
            if total > WEIGHT {
                return None;
            }
            arguments.push(argument);
        }
    }
    Some(arguments)
}

/// GEN-10d, GEN-30: the types that `argument`, one of a struct's arguments
/// in a generic body, spreads with the packs of an instance, `enclosing`, in
/// place. `None` where it spreads none that the instance settles.
fn spread_types(
    argument: &Argument,
    map: &[(Location, &Argument)],
    enclosing: &PackTypes<'_>,
) -> Option<Vec<Type>> {
    let Argument::Type(ty) = argument else {
        return None;
    };
    let list = Type::Tuple(vec![ty.clone()]);
    let mut packs = enclosing.bindings().iter();
    if !packs.any(|(at, _)| crate::declared::spreads(&list, *at)) {
        return None;
    }
    let spread = enclosing.place_argument(&list, map, |list| {
        enclosing.project(list, map).unwrap_or(Type::Unknown)
    });
    match spread {
        Type::Tuple(types) => Some(types),
        _ => None,
    }
}

/// `argument`, a generic argument a call in a generic body gives, with
/// what a call of that body gives its parameters, `map`, in place.
pub(in crate::values) fn given_in(
    (program, constants): (&Program, &crate::constant::Constants),
    argument: &Argument,
    map: &[(Location, &Argument)],
    declared: &[Location],
) -> Argument {
    match argument {
        Argument::Constant(constant) => Argument::Constant(Constant {
            text: constant.text.clone(),
            value: program.specialize_constant(
                Some(crate::values::part_equalities::compare_constants),
                constants,
                &constant.value,
                map,
            ),
        }),
        Argument::Type(ty) => Argument::Type(placed(program.specialize_type(ty, map), declared)),
        Argument::NoResult => Argument::NoResult,
    }
}

/// True where a `switch` of the generic `body` has a label that names a
/// generic value parameter (CTRL-12), itself or in a constant
/// expression of it (GEN-8): what it comes to is only an instance's
/// (GEN-13), where two labels of one value reject (CTRL-6).
pub(crate) fn has_generic_value_label(body: &hir::Body) -> bool {
    let mut found = false;
    hir::walk_statement_nodes(&body.statements, &mut |node| {
        if found {
            return;
        }
        let hir::Node::Statement(hir::Stmt::Switch { cases, .. }) = node else {
            return;
        };
        found |= cases.iter().any(|case| {
            let mut in_label = false;
            case.label.walk(&mut |expression| {
                in_label |= matches!(expression.kind, hir::ExprKind::GenericValue { .. });
            });
            in_label
        });
    });
    found
}

/// GEN-7: a failure in a selected result's use points at its call and
/// retains the ordinary diagnostic code and the concrete instance.
pub(in crate::values) fn report_instance_result_uses(
    program: &Program,
    ((module, declaration), generics, packs): (
        (usize, usize),
        &[Argument],
        &[hir::TypePackArgument],
    ),
    result_uses: &crate::instance::ResultUseChecks,
    paths: &[Vec<MakingCall>],
    diagnostics: &mut Diagnostics,
) {
    if result_uses.reports.is_empty() {
        return;
    }
    let unit = &program.modules[module];
    let instance = instance_note(program, (module, declaration), generics, packs);
    let calls = &result_uses.changed_results;
    for report in result_uses.reports.as_slice() {
        let mut report = report.clone().with_note(&instance);
        let changed = unit.bodies[declaration]
            .as_ref()
            .and_then(|body| changed_result_source(body, report.primary, calls));
        if let Some(changed) = changed
            && report.primary != changed
        {
            let use_at = report.primary;
            report = report.with_related(use_at, "this use checks the selected result");
            report.primary = changed;
        }
        emit_instance_report(report, paths, diagnostics);
    }
}

/// GEN-7: identify the enclosing declaration and its concrete arguments.
fn instance_note(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    packs: &[hir::TypePackArgument],
) -> String {
    format!(
        "GEN-7: in `{}`",
        instance_name(program, (module, declaration), generics, packs)
    )
}

/// How a report names an instance: its declaration's name and its
/// generic arguments, a pack's types in brackets (GEN-7).
pub(crate) fn instance_name(
    program: &Program,
    (module, declaration): (usize, usize),
    generics: &[Argument],
    packs: &[hir::TypePackArgument],
) -> String {
    let name = &program.modules[module].declarations[declaration].name;
    let mut arguments = generics.iter().map(Argument::to_string).collect::<Vec<_>>();
    for pack in packs {
        if let Some(argument) = arguments.get_mut(pack.parameter) {
            let types = pack
                .types
                .iter()
                .enumerate()
                .map(|(index, ty)| {
                    // GEN-17, GEN-39d.2: named keys can change admission even
                    // when every entry has the same type.
                    match pack.keys.get(index) {
                        Some(hir::PackKey::Name(name)) => format!("{name}: {ty}"),
                        _ => ty.to_string(),
                    }
                })
                .collect::<Vec<_>>();
            *argument = format!("[{}]", types.join(", "));
        }
    }
    if arguments.is_empty() {
        return name.to_owned();
    }
    format!("{name}<{}>", arguments.join(", "))
}

/// Locate a changed call inside this use or through a local's initializer.
fn changed_result_source(
    body: &hir::Body,
    use_at: Location,
    calls: &[Location],
) -> Option<Location> {
    let within = |outer: Location| {
        unique_location(
            calls
                .iter()
                .copied()
                .filter(|&call| contains_location(outer, call)),
        )
    };
    if let Some(call) = within(use_at) {
        return Some(call);
    }
    let mut reads = HashMap::new();
    let mut initializers = HashMap::new();
    hir::walk_statement_nodes(&body.statements, &mut |node| match node {
        hir::Node::Expression(Expr {
            kind: ExprKind::Local(local) | ExprKind::Narrowed(local),
            at,
            ..
        }) if matches!(body.locals[*local].kind, LocalKind::Let | LocalKind::Var) => {
            reads.insert(*at, *local);
        }
        hir::Node::Statement(hir::Stmt::Declare {
            local: declared,
            value: Some(value),
        }) if matches!(body.locals[*declared].kind, LocalKind::Let | LocalKind::Var) => {
            initializers.insert(*declared, value.at);
        }
        _ => {}
    });
    let mut at = use_at;
    let mut seen = HashSet::new();
    while seen.insert(at) {
        at = *initializers.get(reads.get(&at)?)?;
        if let Some(call) = within(at) {
            return Some(call);
        }
    }
    None
}

/// Whether `inner` lies within `outer`.
pub(in crate::values) fn contains_location(outer: Location, inner: Location) -> bool {
    inner.file == outer.file
        && inner.span.start >= outer.span.start
        && inner.span.end <= outer.span.end
}

/// The only distinct source location, if the locations identify one.
fn unique_location(mut locations: impl Iterator<Item = Location>) -> Option<Location> {
    let first = locations.next()?;
    locations.all(|location| location == first).then_some(first)
}

/// Whether an application of the struct `callee` to `arguments` makes an
/// instance to judge. GEN-10c: a struct whose only parameter is a pack that
/// admits none is applied to nothing where it is named bare, `Duo`.
pub(in crate::values) fn applies_arguments(
    program: &Program,
    callee: (usize, usize),
    arguments: &[Argument],
) -> bool {
    !arguments.is_empty()
        || matches!(
            program.modules[callee.0].details.get(callee.1),
            Some(Detail::Struct(read)) if !read.generics.is_empty()
                && read.generics.iter().all(
                    |generic| matches!(generic.kind, GenericKind::Pack { minimum: 0, .. })
                )
        )
}

/// Record the instance reached by a concrete call or static reference (GEN-7).
/// A call exposed by forwarding carries the supplying call's location.
pub(in crate::values) fn make_call(
    callee: &Callee,
    at: Location,
    constants: ConstArguments,
    rejected: bool,
    made: &mut Vec<Made>,
) {
    match callee {
        Callee::Function {
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            requirements,
            ..
        }
        | Callee::Candidate {
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            requirements,
            ..
        } if !generics.is_empty()
            || !requirements.is_empty()
            || callee.test_candidates().is_some()
            || constants.limit.is_some()
            || constants.outgrown
            || !constants.values.is_empty() =>
        {
            made.push(Made {
                rejected,
                callee: (*module, *declaration),
                generics: generics.clone(),
                type_packs: type_packs.clone(),
                defaulted: defaulted.clone(),
                constants,
                answers: requirements.clone(),
                laws: Vec::new(),
                test_candidates: callee.test_candidates(),
                required: None,
                at,
                via: None,
            })
        }
        // GEN-16: an operation the enclosing declaration requires, whose
        // candidate a call of that declaration answers.
        Callee::Required { requirement, .. } => made.push(Made {
            rejected,
            callee: (usize::MAX, usize::MAX),
            generics: Vec::new(),
            type_packs: Vec::new(),
            defaulted: Vec::new(),
            constants: ConstArguments::default(),
            answers: Vec::new(),
            laws: Vec::new(),
            test_candidates: None,
            required: Some(*requirement),
            at,
            via: None,
        }),
        _ => {}
    }
}

/// A deferred call resolved by forwarding carries the path from its
/// own location to the call that supplied the pack, and the const inputs
/// it gives in the forwarding instance (FN-1, GEN-7).
pub(in crate::values) fn made_forwarded_callee(
    callee: &Callee,
    constants: ConstArguments,
    at: Location,
    via: Rc<MakingPath>,
    rejected: bool,
    made: &mut Vec<Made>,
) {
    let index = made.len();
    make_call(callee, at, constants, rejected, made);
    if let Some(call) = made.get_mut(index) {
        call.via = Some(via);
    }
}

/// `answer`, recorded at a call in a generic body, for an instance of
/// that body: the body's generic arguments, `map`, in place, and what
/// the instance's caller answers the body's own requirements with,
/// `answers`, in place of each it states (`Answer::Stated`).
pub(in crate::values) fn answered_in(
    known: (&Program, &crate::constant::Constants),
    answer: &hir::Answer,
    map: &[(Location, &Argument)],
    declared: &[Location],
    enclosing_packs: &PackTypes<'_>,
    answers: &[hir::Answer],
) -> hir::Answer {
    let program = known.0;
    match answer {
        hir::Answer::Candidate {
            operator,
            module,
            declaration,
            generics,
            type_packs,
            defaulted,
            operator_defaulted,
            requirements,
        } => {
            let mut type_packs = type_packs.clone();
            place_packs(&mut type_packs, map, declared, enclosing_packs);
            hir::Answer::Candidate {
                operator: *operator,
                defaulted: defaulted.clone(),
                operator_defaulted: operator_defaulted.clone(),
                module: *module,
                declaration: *declaration,
                generics: generics
                    .iter()
                    .map(|argument| match argument {
                        Argument::Type(ty) => {
                            Argument::Type(enclosing_packs.place_argument(ty, map, |ty| {
                                placed(program.specialize_type(ty, map), declared)
                            }))
                        }
                        _ => given_in(known, argument, map, declared),
                    })
                    .collect(),
                type_packs,
                requirements: requirements
                    .iter()
                    .map(|answer| {
                        answered_in(known, answer, map, declared, enclosing_packs, answers)
                    })
                    .collect(),
            }
        }
        hir::Answer::Stated(position) => answers
            .get(*position)
            .cloned()
            .unwrap_or(hir::Answer::Unread),
        hir::Answer::Unread => hir::Answer::Unread,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        InstanceCallRejections, InstanceFaults, InstanceRoot, MAKES_INSTANCE, MakingCall,
        OtherRoutes, RepeatedCall, ToldPaths, name_other_routes, naming_instances,
        spread_arguments,
    };
    use crate::hir::TypePackArgument;
    use crate::types::{Argument, GenericKind, GenericParameter, Scalar, Type};
    use crate::values::dependent_packs::PackTypes;
    use hgl_diagnostics::{Code, Diagnostic, Diagnostics, Location};
    use hgl_source::{SourceMap, Span};
    use std::cell::Cell;

    /// GEN-13: a spread stops by what its types weigh, and before the rest of
    /// them are made. A tuple of 200 types weighs 201, so the bound of 10,000
    /// takes 49 of them.
    #[test]
    fn a_spread_of_large_types_stops_at_the_bound() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "Ts").unwrap();
        let at = Location::new(file, Span::new(0, 2));
        let generics = [GenericParameter {
            name: "Ts".to_string(),
            at,
            kind: GenericKind::Pack {
                minimum: 0,
                maximum: None,
            },
            inferred_list_size: false,
            stated_types: None,
            result_only: false,
            keyed_by_name: false,
        }];
        let large = Type::Tuple(vec![Type::Scalar(Scalar::I64); 200]);
        let packs = [TypePackArgument::positional(0, vec![large])];
        let enclosing = PackTypes::new(&generics, &packs);
        let spread = Argument::Type(Type::Parameter {
            name: "Ts".to_string(),
            at,
        });
        let made = Cell::new(0);
        let spread_times = |times: usize| {
            made.set(0);
            let given = vec![spread.clone(); times];
            spread_arguments(
                &given,
                (&[], &enclosing),
                |argument| {
                    made.set(made.get() + 1);
                    argument.clone()
                },
                None,
            )
        };
        assert_eq!(spread_times(49).map(|given| given.len()), Some(49));
        assert_eq!(spread_times(300), None);
        assert_eq!(made.get(), 50);
    }

    /// The reports of two instances, `sink` and `twin`, that `root` makes at one
    /// call, each with a fault of one message at its place in `sources`. That of
    /// `twin` names the call in `right` from the start. Each of `walks` then
    /// finds another route to `sink`, by the function and the place given.
    fn reports_after_routes(sources: [u32; 2], walks: &[(&str, u32)]) -> Diagnostics {
        let names = ["sink", "twin", "root", "right", "left"];
        let text: String = std::iter::once("module m\n".to_string())
            .chain(names.map(|name| format!("const fn {name}() -> i64 => 0\n")))
            .collect();
        let file = SourceMap::new().add("m.hgl", text.as_str()).unwrap();
        let program = crate::tests::analyse_callback(&text);
        // The reports below stand for those of a walk.
        let mut diagnostics = Diagnostics::new();
        let key = |name: &str| {
            let position = names.iter().position(|known| *known == name).unwrap();
            program.instance_key((0, position), &[], &[], crate::InstanceInputs::default())
        };
        let at = |start| Location::new(file, Span::new(start, start + 1));
        let call = |name: &str, start| MakingCall {
            at: at(start),
            instance: name.to_string(),
        };
        let outside = at(0);
        let roots = [InstanceRoot {
            at: outside,
            via: None,
        }];
        let path = vec![call("sink", 1), call("root", 0)];
        let mut faults = InstanceFaults::new();
        for (name, source) in ["sink", "twin"].into_iter().zip(sources) {
            diagnostics.start_noting();
            let report = Diagnostic::error(
                hgl_diagnostics::Category::Type,
                Code::Local("same"),
                outside,
                "the same fault",
            )
            .with_related(at(source), "here");
            let mut report = naming_instances(report, path.iter());
            if name == "twin" {
                // What the route by `right` adds to a report.
                report = naming_instances(report, [call("sink", 3), call("right", 2)].iter());
            }
            diagnostics.emit(report);
            let noted = diagnostics.noted();
            let told = ToldPaths {
                key: Some(key(name)),
                paths: vec![path.clone()],
            };
            let callers = [key("root")];
            told.add_faults(&callers, &[&roots[0]], &noted, &diagnostics, &mut faults);
        }
        let rejections = &mut InstanceCallRejections::default();
        for &(name, start) in walks {
            let routes = OtherRoutes {
                roots: &roots,
                parents: &[(call("root", 0), None), (call(name, start), Some(0))],
                keys: &[Some(key("root")), Some(key(name))],
                repeated: &[RepeatedCall {
                    key: key("sink"),
                    callee: (0, 0),
                    generics: Vec::new(),
                    type_packs: Vec::new(),
                    at: at(3),
                    caller: 1,
                    roots: vec![0],
                }],
            };
            name_other_routes(&program, &routes, &mut faults, rejections, &mut diagnostics);
        }
        diagnostics
    }

    /// Whether `report` names the instance of `name`, made on the way.
    fn names_on_the_way(report: &Diagnostic, name: &str) -> bool {
        let message = format!("{MAKES_INSTANCE}{name}`");
        report.related.iter().any(|label| label.message == message)
    }

    /// GEN-7p (#5809): two instances can have one name, one path and the same
    /// message, for faults at two places. Another route to one of them is added
    /// to its own report alone.
    #[test]
    fn a_route_is_added_to_the_reports_of_its_own_instance() {
        let diagnostics = reports_after_routes([10, 11], &[("left", 4)]);
        let [sink, twin] = diagnostics.as_slice() else {
            panic!("{diagnostics:?}");
        };
        assert!(names_on_the_way(sink, "left"), "{sink:?}");
        assert!(!names_on_the_way(twin, "left"), "{twin:?}");
    }

    /// GEN-7p, ERR-9 (#5809): a route can make the report of one instance equal
    /// to that of another. A route found later is added to the one that is left.
    #[test]
    fn a_route_is_added_to_a_report_that_became_equal_to_another() {
        let one_route = reports_after_routes([10, 10], &[("right", 2)]);
        assert_eq!(one_route.len(), 1, "{one_route:?}");
        let both = reports_after_routes([10, 10], &[("right", 2), ("left", 4)]);
        let [report] = both.as_slice() else {
            panic!("{both:?}");
        };
        for name in ["right", "left"] {
            assert!(names_on_the_way(report, name), "{name}: {report:?}");
        }
    }
}
