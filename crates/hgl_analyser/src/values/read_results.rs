//! Results of a typing read, including the changes a speculative read can undo.

use std::cell::{Cell, Ref, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use hgl_diagnostics::{CallSite, Code, Diagnostic, Diagnostics, Location};

use super::{Selecting, candidates::InstanceResultRead};
use crate::TestCandidateScope;
use crate::body::TermKey;
use crate::hir;
use crate::instance_set::Decision;
use crate::program::{DirectAnonymous, WarningRead};
use crate::selections::{Basis, Call, Case, Identity, Origin, Read, Selected};
use crate::types::Type;

#[cfg(test)]
thread_local! {
    /// GEN-7: lookups and copies of nested selection records across a whole analysis.
    pub(super) static TRIAL_RECORDS: Cell<(usize, usize)> = const { Cell::new((0, 0)) };
}

#[derive(Clone)]
pub(super) enum Event {
    /// Open a written site even when checking exits before admission (ERR-9).
    Site(Rc<Call>),
    /// The decision for the name or symbol at this location.
    Decision(Location, Option<TestCandidateScope>, Rc<Decision>),
    /// GEN-7: how a generic body settles this call.
    Basis(Location, Basis),
    /// One of the cases of the call of this origin here ([`Basis::Listed`]).
    Member(Location, Origin, Rc<Case>),
    /// GEN-7: this default's call depends on an enclosing parameter.
    PerInstance(Location),
    /// GEN-7: the destination depends on an enclosing type unless GEN-8 fixes it.
    OpenPlace(Location),
    /// An implicit result read at a whole expression (ERR-12, ERR-15).
    Read(Location, Read),
    /// A comparison called by a default at this operator token (OPS-12).
    Comparison(Location, Rc<(Identity, bool, Selected)>),
}

/// Optional selection output shared by the lexical body readers.
#[derive(Default)]
pub(crate) struct Reports {
    events: RefCell<Vec<Event>>,
    /// Observe every call for [`crate::open_calls`]: those of generic
    /// bodies and those the ordinary report has no site for.
    every_call: bool,
}

impl Reports {
    /// The observations [`crate::open_calls`] reads.
    pub(crate) fn of_every_call() -> Self {
        Self {
            every_call: true,
            ..Self::default()
        }
    }

    pub(super) fn every_call(&self) -> bool {
        self.every_call
    }

    pub(super) fn len(&self) -> usize {
        self.events.borrow().len()
    }

    pub(super) fn truncate(&self, len: usize) {
        self.events.borrow_mut().truncate(len);
    }

    /// GEN-5, GEN-10b: leave the written site unjudged if its search
    /// exhausted. Keep decisions for independent calls in its operands.
    pub(super) fn discard_decision(&self, start: usize, at: Location) {
        let mut events = self.events.borrow_mut();
        // Named calls enter at the whole expression, symbols at their token.
        let token = events[start..]
            .iter()
            .find_map(|event| match event {
                Event::Site(site) if site.call == at => Some(site.operator_at),
                _ => None,
            })
            .unwrap_or(at);
        events
            .extract_if(start.., |event| {
                matches!(event,
                    Event::Decision(site, ..) | Event::Comparison(site, ..) if *site == token
                )
            })
            .for_each(drop);
    }

    pub(super) fn since(&self, start: usize) -> Box<[Event]> {
        self.events.borrow()[start..].into()
    }

    pub(super) fn replay(&self, reports: &[Event]) {
        self.events.borrow_mut().extend_from_slice(reports);
    }

    pub(super) fn push(&self, event: Event) {
        self.events.borrow_mut().push(event);
    }

    /// The events in order, for [`Reports::finish`].
    pub(super) fn into_events(self) -> Vec<Event> {
        self.events.into_inner()
    }
}

/// Non-generic body written types whose deferred `type(...)` arguments
/// resolved during body typing, by owner and term, and whether that is what one
/// loop pass gives them, which no other reader of the source has (CTRL-16).
pub(super) type ResolvedWritten = Vec<(TermKey, Type, bool)>;

/// Source facts from one concrete reading (GEN-7), before lowering.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum InstanceFact {
    /// The written location of a selected branch.
    Arm(Location),
    /// A function parameter resolved while binding a spread (FN-17, FN-19).
    ForwardedCall(Location),
    /// The expression whose value is dropped, grouping included (ERR-10).
    Dropped(Location),
    /// A type written in a branch that a test of a type selects, where it is
    /// written, as the instance has it (GEN-7j).
    Type(Location, Type),
}

/// The read's results and the driver sinks where they are collected.
pub(super) struct Results<'a> {
    /// The ordered diagnostics sink shared with the other analyser passes.
    /// Inside `values`, a function given a read's sink may add to it and
    /// look at it, not take a report out: that changes what an enclosing
    /// mark counts, and is a method here ([`Results::drop_diagnostics`],
    /// [`Results::retract_diagnostics`], [`Results::take_diagnostic`]).
    /// One exception: `drop_forwarded_repeats` in `requirements/instances.rs`, where
    /// the instance pass tidies its own reports with no mark open.
    pub(super) diagnostics: &'a mut Diagnostics,
    /// Where deferred candidate selections are collected (GEN-7).
    selecting: &'a RefCell<Vec<Selecting>>,
    /// First pending selection at each source site, built on the first
    /// membership trial. Edits to the records leave their positions fixed.
    selection_positions: Option<HashMap<Location, usize>>,
    /// Existing records visited when building the index or replaying a call.
    #[cfg(test)]
    pub(super) trial_visits: usize,
    /// Position of a declaration whose body can be reused by an instance.
    declared_body: Option<usize>,
    /// The committed reads of a concrete body (CTRL-16, ERR-10).
    instance_facts: Option<&'a RefCell<Vec<InstanceFact>>>,
    /// Whether a generic field loop needs a concrete struct layout (CTRL-12).
    generic_field_loop: Option<&'a Cell<bool>>,
    /// Whether a type check needs a concrete Type identity (TYPE-18).
    deferred_type_fit: Option<&'a Cell<bool>>,
    /// Resolved types to write back to the module's written table (TYPE-18).
    resolved_written: Option<&'a RefCell<ResolvedWritten>>,
    /// Inferred brace keys that need a concrete generic argument.
    inferred_keys: Option<&'a RefCell<Vec<TermKey>>>,
    /// Directly invoked anonymous bodies for cycle checking (UNIT-8).
    direct_anonymous: Option<&'a RefCell<Vec<DirectAnonymous>>>,
    /// UNIT-12, ERR-10: facts from expressions absent from the final body.
    warning_reads: Option<&'a RefCell<Vec<WarningRead>>>,
    /// Names seen during the lexical default audit (UNIT-7).
    default_name_visits: Option<Vec<TermKey>>,
    /// Observed classifications of keys during a capability capture check.
    capture_key_reads: Option<Vec<(Location, bool)>>,
    /// Whether a list size needs the concrete graph body (TYPE-10).
    unsettled_list_size: bool,
    /// Whether a nested cold operand selected an overload provisionally (TYPE-18).
    nested_query_selects: bool,
    /// Optional GEN-5 observations, independent of runtime selections.
    reports: Option<&'a Reports>,
    /// The source region currently being typed.
    part: crate::selections::Part,
    /// Reports made by D2–D4 during an arm trial (GEN-7j).
    branch_admissions: Vec<Diagnostic>,
    changes: RefCell<Vec<Change>>,
    /// The operator of each selection recorded, those a reading took
    /// back among them: a directly invoked anonymous function's are
    /// (GEN-7).
    recorded: Vec<crate::program::OperatorRef>,
}

/// Which of a read's optional sinks are collecting, with the flags a
/// reading sets ([`Results::sinks`]).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Sinks {
    collecting: [bool; 10],
    unsettled_list_size: bool,
    nested_query_selects: bool,
}

// The typed sinks retain the values for their readers. The journal stores
// which sink changed and the previous value of metadata edited in place.
enum Change {
    Selection,
    SelectionRead(Box<SelectionReadEdit>),
    SelectionScope(usize),
    InstanceFact,
    InstanceDrop(Location),
    FieldLoop,
    DeferredFit,
    WrittenType,
    InferredKey,
    DirectAnonymous,
    DefaultName,
    CaptureKey,
    BranchAdmission,
    ListSize,
    NestedQuerySelects(bool),
}

// The previous result place can contain a whole type. Box these edits to
// keep the journal's other entries small.
struct SelectionReadEdit {
    index: usize,
    previous: Option<InstanceResultRead>,
}

impl Change {
    fn changes_selection(&self) -> bool {
        matches!(
            self,
            Self::Selection | Self::SelectionRead(_) | Self::SelectionScope(_)
        )
    }
}

/// GEN-5, UNIT-12, ERR-10: outputs that do not affect typing. A cached
/// reading must restore them if its original trial was taken back.
#[derive(Default)]
pub(super) struct Observations {
    reports: Box<[Event]>,
    warnings: Box<[WarningRead]>,
    instance_drops: Box<[Location]>,
}

/// The shared journal position and the diagnostic and warning offsets for a read.
/// Two equal marks taken around one reading say it recorded nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ResultsMark {
    /// First observation to truncate when this read is taken back.
    pub(super) reports: usize,
    changes: usize,
    /// Number of ordered diagnostic reports before the read.
    pub(super) diagnostics: usize,
    admissions: usize,
    warnings: usize,
    warning_reads: usize,
}

impl<'a> Results<'a> {
    /// Starts recording a read using the supplied driver sinks.
    pub(super) fn new(
        selecting: &'a RefCell<Vec<Selecting>>,
        diagnostics: &'a mut Diagnostics,
    ) -> Self {
        Self {
            diagnostics,
            selecting,
            selection_positions: None,
            #[cfg(test)]
            trial_visits: 0,
            declared_body: None,
            instance_facts: None,
            generic_field_loop: None,
            deferred_type_fit: None,
            resolved_written: None,
            inferred_keys: None,
            direct_anonymous: None,
            warning_reads: None,
            default_name_visits: None,
            capture_key_reads: None,
            unsettled_list_size: false,
            nested_query_selects: false,
            reports: None,
            part: crate::selections::Part::Body,
            branch_admissions: Vec::new(),
            changes: RefCell::new(Vec::new()),
            recorded: Vec::new(),
        }
    }

    /// Collects what a body leaves to its instances: a type check that
    /// needs a concrete Type identity (TYPE-18), a field loop that needs a
    /// concrete struct layout (CTRL-12) and, for a generic declaration,
    /// the inferred brace keys that need a generic argument. Instances
    /// reusing the body also take its dropped expressions (ERR-10).
    pub(super) fn collect_deferrals(
        &mut self,
        declaration: usize,
        type_fit: &'a Cell<bool>,
        field_loop: &'a Cell<bool>,
        inferred_keys: Option<&'a RefCell<Vec<TermKey>>>,
    ) {
        self.declared_body = Some(declaration);
        self.deferred_type_fit = Some(type_fit);
        self.generic_field_loop = Some(field_loop);
        self.inferred_keys = inferred_keys;
    }

    /// Collects source facts for a concrete body (GEN-7).
    pub(super) fn collect_instance_facts(&mut self, target: &'a RefCell<Vec<InstanceFact>>) {
        self.instance_facts = Some(target);
    }

    /// Shares the enclosing instance's source facts (GEN-7).
    pub(super) fn share_instance_facts(&mut self, outer: &Results<'a>) {
        self.instance_facts = outer.instance_facts;
    }

    /// Collects resolved written types in `target`, or nowhere, and gives
    /// where they went before, for the caller to put back (TYPE-18).
    pub(super) fn collect_written(
        &mut self,
        target: Option<&'a RefCell<ResolvedWritten>>,
    ) -> Option<&'a RefCell<ResolvedWritten>> {
        std::mem::replace(&mut self.resolved_written, target)
    }

    /// Collects the directly invoked anonymous bodies (UNIT-8).
    pub(super) fn collect_direct_bodies(&mut self, target: &'a RefCell<Vec<DirectAnonymous>>) {
        self.direct_anonymous = Some(target);
    }

    /// Keep warning facts even in an instance, which has no cycle-check sink.
    pub(super) fn with_warning_reads(mut self, target: &'a RefCell<Vec<WarningRead>>) -> Self {
        self.warning_reads = Some(target);
        self
    }

    /// Starts the lexical audit of the names a default reaches (UNIT-7).
    pub(super) fn audit_default_names(&mut self) {
        self.default_name_visits = Some(Vec::new());
    }

    /// The names the audit has reached, or `None` where none is made.
    pub(super) fn default_name_visits(&self) -> Option<&[TermKey]> {
        self.default_name_visits.as_deref()
    }

    /// Starts the audit of the keys read in an anonymous body, which
    /// [`Results::finish_capture_keys`] ends.
    pub(super) fn audit_capture_keys(&mut self) {
        self.capture_key_reads = Some(Vec::new());
    }

    /// Each key the audit has read and whether it is a field, or `None`
    /// where no audit is made.
    pub(super) fn capture_key_reads(&self) -> Option<&[(Location, bool)]> {
        self.capture_key_reads.as_deref()
    }

    /// Sends the GEN-5 observations of the source region `part` to
    /// `reports`, or nowhere.
    pub(super) fn observe(&mut self, reports: Option<&'a Reports>, part: crate::selections::Part) {
        self.reports = reports;
        self.part = part;
    }

    /// Where the GEN-5 observations go, if they are collected.
    pub(super) fn reports(&self) -> Option<&'a Reports> {
        self.reports
    }

    /// The source region being typed.
    pub(super) fn part(&self) -> crate::selections::Part {
        self.part
    }

    /// Whether a list size needs the concrete graph body (TYPE-10).
    pub(super) fn unsettled_list_size(&self) -> bool {
        self.unsettled_list_size
    }

    /// Whether a nested cold operand selected an overload provisionally (TYPE-18).
    pub(super) fn nested_query_selects(&self) -> bool {
        self.nested_query_selects
    }

    /// Adds a copy of each of `reports` to the diagnostics.
    pub(super) fn report_all(&mut self, reports: &[Diagnostic]) {
        self.diagnostics.extend(reports.iter().cloned());
    }

    /// Drops each diagnostic from the `from`th on.
    pub(super) fn drop_diagnostics(&mut self, from: usize) {
        self.diagnostics.truncate(from);
    }

    /// Takes back each diagnostic from the `from`th on that `retracts`
    /// holds for, the last first. It is given the diagnostic and all
    /// those before it.
    pub(super) fn retract_diagnostics(
        &mut self,
        from: usize,
        retracts: impl Fn(&Diagnostic, &[Diagnostic]) -> bool,
    ) {
        for index in (from..self.diagnostics.len()).rev() {
            let (earlier, rest) = self.diagnostics.as_slice().split_at(index);
            if retracts(&rest[0], earlier) {
                self.diagnostics.remove(index);
            }
        }
    }

    /// Takes out the diagnostic at `index`, for a caller that reports it
    /// again after a rollback.
    pub(super) fn take_diagnostic(&mut self, index: usize) -> Diagnostic {
        self.diagnostics.remove(index)
    }

    /// Takes over the reports and deferred warnings collected by a check
    /// that ran into its own [`Diagnostics`] sink.
    pub(super) fn absorb_diagnostics(&mut self, reports: Diagnostics) {
        self.diagnostics.absorb(reports);
    }

    /// [`Diagnostics::name_callee`] for the reports of this read.
    pub(super) fn name_callee(&mut self, from: usize, call: CallSite, callee: (usize, usize)) {
        self.diagnostics.name_callee(from, call, callee);
    }

    /// [`Diagnostics::name_forwarded`] for the reports of this read.
    pub(super) fn name_forwarded(&mut self, from: usize, call: CallSite, names: Vec<String>) {
        self.diagnostics.name_forwarded(from, call, names);
    }

    /// Remembers a declaration check that should survive an arm trial.
    pub(super) fn record_branch_admission(&mut self, report: &Diagnostic) {
        self.branch_admissions.push(report.clone());
        self.changes.get_mut().push(Change::BranchAdmission);
    }

    /// The declaration checks the trial still reports, in diagnostic order.
    pub(super) fn branch_admissions_since(&self, mark: &ResultsMark) -> Vec<Diagnostic> {
        let admitted = &self.branch_admissions[mark.admissions..];
        self.diagnostics.as_slice()[mark.diagnostics..]
            .iter()
            .filter(|report| admitted.contains(report))
            .cloned()
            .collect()
    }

    /// Saves one position in the results journal and the diagnostic sink.
    pub(super) fn mark(&self) -> ResultsMark {
        ResultsMark {
            reports: self.reports.map_or(0, Reports::len),
            changes: self.changes.borrow().len(),
            diagnostics: self.diagnostics.len(),
            admissions: self.branch_admissions.len(),
            warnings: self.diagnostics.warning_mark(),
            warning_reads: self.warning_reads.map_or(0, |reads| reads.borrow().len()),
        }
    }

    /// Only observations may change in a reusable reading (EXPR-5, FN-17).
    /// A branch choice or a written type still needs a fresh reading.
    pub(super) fn unchanged_since(&self, start: ResultsMark) -> bool {
        let now = self.mark();
        now.diagnostics == start.diagnostics
            && now.admissions == start.admissions
            && now.warnings == start.warnings
            && now.warning_reads >= start.warning_reads
            && now.reports >= start.reports
            && now.changes >= start.changes
            && self.changes.borrow()[start.changes..]
                .iter()
                .all(|change| matches!(change, Change::InstanceDrop(_)))
    }

    /// Save the observations of one pure reading.
    pub(super) fn observations_since(&self, start: ResultsMark) -> Observations {
        Observations {
            reports: self
                .reports
                .map(|reports| reports.since(start.reports))
                .unwrap_or_default(),
            warnings: self
                .warning_reads
                .map(|reads| reads.borrow()[start.warning_reads..].into())
                .unwrap_or_default(),
            instance_drops: self.changes.borrow()[start.changes..]
                .iter()
                .filter_map(|change| match change {
                    Change::InstanceDrop(at) => Some(*at),
                    _ => None,
                })
                .collect(),
        }
    }

    /// Replay into the current trial so its own rollback still works.
    pub(super) fn replay(&self, observations: &Observations) {
        if let Some(reports) = self.reports {
            reports.replay(&observations.reports);
        }
        if let Some(reads) = self.warning_reads {
            reads.borrow_mut().extend_from_slice(&observations.warnings);
        }
        for &at in &observations.instance_drops {
            self.record_dropped(at);
        }
    }

    /// Which optional sinks are collecting, and the two flags a reading
    /// sets: what a reading records depends on them (`super::readings`).
    pub(super) fn sinks(&self) -> Sinks {
        Sinks {
            collecting: [
                self.declared_body.is_some(),
                self.instance_facts.is_some(),
                self.generic_field_loop.is_some(),
                self.deferred_type_fit.is_some(),
                self.resolved_written.is_some(),
                self.inferred_keys.is_some(),
                self.direct_anonymous.is_some(),
                self.warning_reads.is_some(),
                self.default_name_visits.is_some(),
                self.capture_key_reads.is_some(),
            ],
            unsettled_list_size: self.unsettled_list_size,
            nested_query_selects: self.nested_query_selects,
        }
    }

    /// Discards a tentative reading, keeping spent reading-limit reports (EXPR-5).
    pub(super) fn take_back(&mut self, mark: &ResultsMark) -> bool {
        if let Some(reads) = self.warning_reads {
            reads.borrow_mut().truncate(mark.warning_reads);
        }
        if let Some(reports) = self.reports {
            reports.truncate(mark.reports);
        }
        while self.changes.get_mut().len() > mark.changes {
            let change = self.changes.get_mut().pop().unwrap();
            self.undo(change);
        }
        self.diagnostics.restore_warnings(mark.warnings);
        let clean = self.diagnostics.len() == mark.diagnostics;
        let spent: Vec<_> = self.diagnostics.as_slice()[mark.diagnostics..]
            .iter()
            .filter(|diagnostic| diagnostic.code == Code::Catalogued(crate::codes::READING_LIMIT))
            .cloned()
            .collect();
        self.diagnostics.truncate(mark.diagnostics);
        for diagnostic in spent {
            self.diagnostics.emit(diagnostic);
        }
        clean
    }

    /// Drops what a trial has reported since `reported` where all of it has
    /// the code `code`. True where it had reported that, and nothing else.
    pub(super) fn drop_reports_of(&mut self, code: &str, reported: usize) -> bool {
        let found = &self.diagnostics.as_slice()[reported..];
        let only = !found.is_empty() && found.iter().all(|found| found.code.as_str() == code);
        if only {
            self.diagnostics.truncate(reported);
        }
        only
    }

    /// Keeps the cold read's reports and other results, dropping its runtime selections.
    pub(super) fn discard_selections(&mut self, mark: &ResultsMark) {
        self.discard(mark, Change::changes_selection);
    }

    /// Discards selections, written types and list-size deferrals from a size read.
    pub(super) fn discard_size_read(&mut self, mark: &ResultsMark) {
        self.discard(mark, |change| {
            change.changes_selection() || matches!(change, Change::ListSize | Change::WrittenType)
        });
    }

    /// Ends the anonymous body's local key audit after it has been checked.
    pub(super) fn finish_capture_keys(&mut self, mark: &ResultsMark) {
        self.discard(mark, |change| matches!(change, Change::CaptureKey));
        self.capture_key_reads = None;
    }

    fn discard(&mut self, mark: &ResultsMark, discards: impl Fn(&Change) -> bool) {
        // Extract only discarded changes, keeping the rest in order for an
        // enclosing mark. Reverse the extracted changes so edits are undone
        // before undoing the appends that created their selections.
        let discarded: Vec<_> = self
            .changes
            .get_mut()
            .extract_if(mark.changes.., |change| discards(change))
            .collect();
        for change in discarded.into_iter().rev() {
            self.undo(change);
        }
    }

    fn undo(&mut self, change: Change) {
        match change {
            Change::Selection => {
                let mut records = self.selecting.borrow_mut();
                let removed = records.pop().expect("a recorded selection");
                if let Some(positions) = &mut self.selection_positions
                    && positions.get(&removed.at) == Some(&records.len())
                {
                    positions.remove(&removed.at);
                }
            }
            Change::SelectionRead(edit) => {
                self.selecting.borrow_mut()[edit.index].result_read = edit.previous;
            }
            Change::SelectionScope(index) => {
                self.selecting.borrow_mut()[index].scope = None;
            }
            Change::InstanceFact | Change::InstanceDrop(_) => {
                self.instance_facts.unwrap().borrow_mut().pop();
            }
            Change::FieldLoop => self.generic_field_loop.unwrap().set(false),
            Change::DeferredFit => self.deferred_type_fit.unwrap().set(false),
            Change::WrittenType => {
                self.resolved_written.unwrap().borrow_mut().pop();
            }
            Change::InferredKey => {
                self.inferred_keys.unwrap().borrow_mut().pop();
            }
            Change::DirectAnonymous => {
                self.direct_anonymous.unwrap().borrow_mut().pop();
            }
            Change::DefaultName => {
                self.default_name_visits.as_mut().unwrap().pop();
            }
            Change::CaptureKey => {
                self.capture_key_reads.as_mut().unwrap().pop();
            }
            Change::BranchAdmission => {
                self.branch_admissions.pop();
            }
            Change::ListSize => self.unsettled_list_size = false,
            Change::NestedQuerySelects(previous) => self.nested_query_selects = previous,
        }
    }

    /// The pending candidate selections in the order handlers recorded them.
    pub(super) fn selections(&self) -> Ref<'_, [Selecting]> {
        Ref::map(self.selecting.borrow(), Vec::as_slice)
    }

    /// GEN-7: take only the nested call a trial will replay. The driver
    /// can supply earlier records, including more than one at a site.
    pub(super) fn trial_selection(&mut self, at: Location) -> Option<Selecting> {
        let records = self.selecting.borrow();
        let positions = self.selection_positions.get_or_insert_with(|| {
            let mut positions = HashMap::new();
            for (index, call) in records.iter().enumerate() {
                #[cfg(test)]
                {
                    self.trial_visits += 1;
                }
                positions.entry(call.at).or_insert(index);
            }
            positions
        });
        let index = positions.get(&at);
        #[cfg(test)]
        {
            let (lookups, copies) = TRIAL_RECORDS.get();
            TRIAL_RECORDS.set((lookups + 1, copies + usize::from(index.is_some())));
        }
        let index = *index?;
        #[cfg(test)]
        {
            self.trial_visits += 1;
        }
        Some(records[index].clone())
    }

    /// Records a result place, saving the previous one for rollback (ERR-12, ERR-15).
    pub(super) fn record_result_read(&mut self, index: usize, read: InstanceResultRead) {
        let previous = self.selecting.borrow_mut()[index].result_read.replace(read);
        self.changes
            .get_mut()
            .push(Change::SelectionRead(Box::new(SelectionReadEdit {
                index,
                previous,
            })));
    }

    /// Keeps the enclosing locals for new selections that still need their scope (GEN-7).
    pub(super) fn record_selection_scope(&mut self, start: usize, locals: &[crate::hir::Local]) {
        let mut selecting = self.selecting.borrow_mut();
        let mut scope = None;
        for (offset, call) in selecting[start..].iter_mut().enumerate() {
            if call.scope.is_none() {
                call.scope = Some(Arc::clone(scope.get_or_insert_with(|| Arc::from(locals))));
                self.changes
                    .get_mut()
                    .push(Change::SelectionScope(start + offset));
            }
        }
    }

    /// Defers the selection of a call to its concrete graph instance (GEN-7).
    pub(super) fn record_selection(&mut self, call: Selecting) {
        self.recorded.push(call.operator);
        let mut records = self.selecting.borrow_mut();
        if let Some(positions) = &mut self.selection_positions {
            positions.entry(call.at).or_insert(records.len());
        }
        records.push(call);
        self.changes.get_mut().push(Change::Selection);
    }

    /// How many selections this read has recorded, kept or taken back
    /// ([`Results::record_selection`]).
    pub(super) fn selections_recorded(&self) -> usize {
        self.recorded.len()
    }

    /// The operator of each selection recorded from the `from`th on,
    /// kept or taken back.
    pub(super) fn selected_operators_from(&self, from: usize) -> &[crate::program::OperatorRef] {
        self.recorded.get(from..).unwrap_or_default()
    }

    /// How many directly invoked anonymous bodies are kept (UNIT-8).
    pub(super) fn direct_bodies(&self) -> usize {
        self.direct_anonymous.map_or(0, |kept| kept.borrow().len())
    }

    /// The statements of each directly invoked anonymous body kept from
    /// the `from`th on ([`Results::record_direct_body`]).
    pub(super) fn direct_bodies_from(&self, from: usize) -> Vec<Vec<crate::hir::Stmt>> {
        self.direct_anonymous.map_or_else(Vec::new, |kept| {
            kept.borrow()
                .iter()
                .skip(from)
                .map(|body| body.statements.clone())
                .collect()
        })
    }

    /// Records the source arms selected by a concrete pack read (CTRL-16).
    pub(super) fn record_pack_branches(&mut self, arms: impl Iterator<Item = Location>) {
        if let Some(target) = self.instance_facts {
            let mut selected = target.borrow_mut();
            for arm in arms {
                selected.push(InstanceFact::Arm(arm));
                self.changes.get_mut().push(Change::InstanceFact);
            }
        }
    }

    /// GEN-39g.2: a spread can resolve a callback before instance placement.
    pub(super) fn record_forwarded_call(&mut self, at: Location) {
        if let Some(target) = self.instance_facts {
            target.borrow_mut().push(InstanceFact::ForwardedCall(at));
            self.changes.get_mut().push(Change::InstanceFact);
        }
    }

    /// ERR-10: keep the original statement even if the instance folds it.
    pub(super) fn record_dropped(&self, at: Location) {
        if let Some(target) = self.instance_facts {
            target.borrow_mut().push(InstanceFact::Dropped(at));
            self.changes.borrow_mut().push(Change::InstanceDrop(at));
        } else if let (Some(declaration), Some(reads)) = (self.declared_body, self.warning_reads) {
            // GEN-7: a placed body keeps the reads of the declaration.
            reads
                .borrow_mut()
                .push(WarningRead::Dropped { declaration, at });
        }
    }

    /// Records a type written in a branch that this instance selects, or as one
    /// of its loop passes has it, for the instance walk to follow the structs it
    /// applies (GEN-3, GEN-7j, CTRL-16).
    pub(super) fn record_branch_type(&mut self, at: Location, ty: &Type) {
        if let Some(target) = self.instance_facts {
            target.borrow_mut().push(InstanceFact::Type(at, ty.clone()));
            self.changes.get_mut().push(Change::InstanceFact);
        }
    }

    /// Records the need for a concrete struct layout (CTRL-12).
    pub(super) fn defer_field_loop(&self) {
        if self
            .generic_field_loop
            .is_some_and(|flag| !flag.replace(true))
        {
            self.changes.borrow_mut().push(Change::FieldLoop);
        }
    }

    /// Records the need for a concrete Type identity (TYPE-18).
    pub(super) fn defer_type_fit(&self) {
        if self
            .deferred_type_fit
            .is_some_and(|flag| !flag.replace(true))
        {
            self.changes.borrow_mut().push(Change::DeferredFit);
        }
    }

    /// Records a written type for the driver to resolve in the module table
    /// (TYPE-18), or, `in_pass`, to keep beside it (CTRL-16).
    pub(super) fn record_written(&mut self, at: crate::body::TermKey, ty: &Type, in_pass: bool) {
        if let Some(target) = self.resolved_written {
            target.borrow_mut().push((at, ty.clone(), in_pass));
            self.changes.get_mut().push(Change::WrittenType);
        }
    }

    /// Records an inferred key that needs a check in an instance.
    pub(super) fn record_inferred_key(&mut self, key: TermKey) {
        if let Some(target) = self.inferred_keys {
            target.borrow_mut().push(key);
            self.changes.get_mut().push(Change::InferredKey);
        }
    }

    /// Save known binding types and callback results before restoring the
    /// enclosing flow. TYPE-18 keeps none of the operand in runtime HIR.
    pub(super) fn record_warning_reads(
        &self,
        locals: &[hir::Local],
        walk: impl FnOnce(&mut dyn FnMut(&hir::Expr)),
    ) {
        let Some(target) = self.warning_reads else {
            return;
        };
        let mut reads = target.borrow_mut();
        let binding = |local: &hir::Local| {
            Some(WarningRead::Binding {
                at: local.at,
                function: crate::resolve::function_binding(&local.ty)?,
            })
        };
        reads.extend(locals.iter().filter_map(binding));
        walk(&mut |expr| {
            crate::resolve::visit_anonymous(expr, &mut |function| {
                reads.push(WarningRead::Callback {
                    at: function.at,
                    void: function.template.result.is_none(),
                });
                reads.extend(function.body.locals.iter().filter_map(binding));
            });
        });
    }

    /// Keeps a directly called body for cycle and hiding checks (UNIT-8, UNIT-12).
    pub(super) fn record_direct_body(
        &mut self,
        at: Location,
        statements: &[crate::hir::Stmt],
        locals: &[crate::hir::Local],
    ) {
        self.record_warning_reads(locals, |visit| hir::walk_statements(statements, visit));
        if let Some(target) = self.direct_anonymous {
            let body = DirectAnonymous {
                at,
                statements: statements.to_vec(),
            };
            let mut kept = target.borrow_mut();
            if !kept.contains(&body) {
                kept.push(body);
                self.changes.get_mut().push(Change::DirectAnonymous);
            }
        }
    }

    /// Records a name reached by the lexical default audit (UNIT-7).
    pub(super) fn visit_default_name(&mut self, key: TermKey) {
        if let Some(visits) = &mut self.default_name_visits {
            visits.push(key);
            self.changes.get_mut().push(Change::DefaultName);
        }
    }

    /// Records whether a brace key is a field in the active capture audit.
    pub(super) fn record_capture_key(&mut self, at: Location, field: bool) {
        if let Some(reads) = &mut self.capture_key_reads {
            reads.push((at, field));
            self.changes.get_mut().push(Change::CaptureKey);
        }
    }

    /// Records a list size that needs the concrete instance body (TYPE-10).
    pub(super) fn defer_list_size(&mut self) {
        if !std::mem::replace(&mut self.unsettled_list_size, true) {
            self.changes.get_mut().push(Change::ListSize);
        }
    }

    /// Changes the nested cold operand's selection flag (TYPE-18).
    pub(super) fn set_nested_query_selects(&mut self, selected: bool) -> bool {
        let previous = std::mem::replace(&mut self.nested_query_selects, selected);
        if previous != selected {
            self.changes
                .get_mut()
                .push(Change::NestedQuerySelects(previous));
        }
        previous
    }
}

/// A debug snapshot of the results, including the contents of the driver sinks.
#[cfg(debug_assertions)]
pub(super) struct ResultsState {
    reports: usize,
    changes: usize,
    instance_facts: Option<Vec<InstanceFact>>,
    unsettled_list_size: bool,
    nested_query_selects: bool,
    generic_field_loop: Option<bool>,
    deferred_type_fit: Option<bool>,
    resolved_written: Option<ResolvedWritten>,
    inferred_keys: Option<Vec<TermKey>>,
    direct_anonymous: Option<Vec<DirectAnonymous>>,
    selecting: Vec<Selecting>,
    default_name_visits: Option<Vec<TermKey>>,
    capture_key_reads: Option<Vec<(Location, bool)>>,
    branch_admissions: Vec<Diagnostic>,
    diagnostics: Diagnostics,
}

#[cfg(debug_assertions)]
impl Results<'_> {
    /// Captures the journal and its typed views for the rollback assertion.
    pub(super) fn snapshot(&self) -> ResultsState {
        ResultsState {
            reports: self.reports.map_or(0, Reports::len),
            changes: self.changes.borrow().len(),
            instance_facts: self
                .instance_facts
                .map(|selected| selected.borrow().clone()),
            unsettled_list_size: self.unsettled_list_size,
            nested_query_selects: self.nested_query_selects,
            generic_field_loop: self.generic_field_loop.map(Cell::get),
            deferred_type_fit: self.deferred_type_fit.map(Cell::get),
            resolved_written: self
                .resolved_written
                .map(|resolved| resolved.borrow().clone()),
            inferred_keys: self.inferred_keys.map(|inferred| inferred.borrow().clone()),
            direct_anonymous: self.direct_anonymous.map(|direct| direct.borrow().clone()),
            selecting: self.selections().to_vec(),
            default_name_visits: self.default_name_visits.clone(),
            capture_key_reads: self.capture_key_reads.clone(),
            branch_admissions: self.branch_admissions.clone(),
            diagnostics: self.diagnostics.clone(),
        }
    }
}

#[cfg(debug_assertions)]
impl ResultsState {
    /// Checks the results once a speculative reading has been taken back.
    pub(super) fn check(&self, current: &Self, changed: &mut Vec<&'static str>) {
        // Unevaluated HGL types may compare unequal to their own clone.
        // Compare their representations before reporting a changed result.
        macro_rules! unchanged {
            ($($field:ident),* $(,)?) => {
                $(
                    if self.$field != current.$field
                        && format!("{:?}", self.$field) != format!("{:?}", current.$field)
                    {
                        changed.push(stringify!($field));
                    }
                )*
            };
        }
        unchanged!(
            reports,
            changes,
            instance_facts,
            unsettled_list_size,
            nested_query_selects,
            generic_field_loop,
            deferred_type_fit,
            resolved_written,
            inferred_keys,
            direct_anonymous,
            selecting,
            default_name_visits,
            capture_key_reads,
            branch_admissions,
        );
        // EXPR-5's reading.limit report deliberately survives its rollback.
        let mut expected_diagnostics = self.diagnostics.clone();
        for diagnostic in current
            .diagnostics
            .as_slice()
            .iter()
            .skip(expected_diagnostics.len())
        {
            if diagnostic.code == hgl_diagnostics::Code::Catalogued(crate::codes::READING_LIMIT) {
                expected_diagnostics.emit(diagnostic.clone());
            }
        }
        if expected_diagnostics != current.diagnostics {
            changed.push("diagnostics");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hgl_diagnostics::Category;
    use hgl_source::{SourceMap, Span};

    /// ERR-10, GEN-7: reusing a body must not bring back statements
    /// from a discarded reading.
    #[test]
    fn a_reused_body_keeps_only_committed_drops() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "xy").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let selecting = RefCell::new(Vec::new());
        let reads = RefCell::new(Vec::new());
        let mut reports = Diagnostics::new();
        let fit = Cell::new(false);
        let field_loop = Cell::new(false);
        let mut results = Results::new(&selecting, &mut reports).with_warning_reads(&reads);
        results.collect_deferrals(3, &fit, &field_loop, None);
        results.record_dropped(at);
        let mark = results.mark();
        let later = Location::new(file, Span::new(1, 2));
        results.record_dropped(later);
        assert!(results.unchanged_since(mark));
        let saved = results.observations_since(mark);
        let original = reads.borrow().clone();
        assert!(results.take_back(&mark));
        assert_eq!(
            *reads.borrow(),
            [WarningRead::Dropped { declaration: 3, at }]
        );
        // FN-17: committing the cached callback restores just its own drop.
        results.replay(&saved);
        assert_eq!(*reads.borrow(), original);
    }

    /// ERR-10, CTRL-16: an instance can replay a dropped expression.
    /// Selecting a branch still prevents reuse.
    #[test]
    fn a_cached_instance_drop_can_be_taken_back_again() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "x").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let selecting = RefCell::new(Vec::new());
        let facts = RefCell::new(Vec::new());
        let mut reports = Diagnostics::new();
        let mut results = Results::new(&selecting, &mut reports);
        results.collect_instance_facts(&facts);
        let mark = results.mark();
        results.record_dropped(at);
        assert!(results.unchanged_since(mark));
        let saved = results.observations_since(mark);
        assert!(results.take_back(&mark));
        results.replay(&saved);
        assert_eq!(*facts.borrow(), [InstanceFact::Dropped(at)]);
        results.record_pack_branches(std::iter::once(at));
        assert!(!results.unchanged_since(mark));
        assert!(results.take_back(&mark));
        assert!(facts.borrow().is_empty());
    }

    #[test]
    fn partial_size_rollback_keeps_results_for_the_enclosing_mark() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "abc").unwrap();
        let earlier = Location::new(file, Span::new(0, 1));
        let later = Location::new(file, Span::new(1, 2));
        let selecting = RefCell::new(Vec::new());
        let written = RefCell::new(Vec::new());
        let bodies = RefCell::new(Vec::new());
        let reads = RefCell::new(Vec::new());
        let facts = RefCell::new(Vec::new());
        let mut reports = Diagnostics::new();
        let mut results = Results::new(&selecting, &mut reports).with_warning_reads(&reads);
        results.collect_instance_facts(&facts);
        results.resolved_written = Some(&written);
        results.direct_anonymous = Some(&bodies);

        // UNIT-8: a repeated observation is one body for the cycle check.
        results.record_direct_body(earlier, &[], &[]);
        let outer = results.mark();
        let size = results.mark();
        results.record_direct_body(earlier, &[], &[]);
        results.record_written(
            crate::body::TermKey::new(crate::body::OwnerId(0), crate::body::TermId(0)),
            &Type::Unknown,
            false,
        );
        let local = hir::Local {
            name: "n".into(),
            at: later,
            kind: crate::program::LocalKind::Let,
            ty: Type::TypeValue,
            category: hir::ValueCategory::Value,
            holds: None,
        };
        results.record_direct_body(later, &[], &[local]);
        results.record_dropped(later);
        results.defer_list_size();
        results.set_nested_query_selects(true);

        // TYPE-10 and TYPE-18: restore the size's list flag and written type.
        results.discard_size_read(&size);
        assert!(written.borrow().is_empty());
        assert!(!results.unsettled_list_size);
        assert!(results.nested_query_selects);
        assert_eq!(bodies.borrow().len(), 2);
        // UNIT-12: the tentative binding survives the size check alone.
        assert_eq!(reads.borrow().len(), 1);
        // ERR-10: only committed instance reads can support a warning.
        assert_eq!(*facts.borrow(), [InstanceFact::Dropped(later)]);
        assert!(results.take_back(&outer));
        assert!(reads.borrow().is_empty());
        assert!(facts.borrow().is_empty());
        assert!(!results.nested_query_selects);
        assert_eq!(bodies.borrow().len(), 1);
        assert_eq!(bodies.borrow()[0].at, earlier);
    }

    #[test]
    fn rollback_preserves_diagnostic_order_and_the_spent_allowance() {
        let mut sources = SourceMap::new();
        let file = sources.add("m.hgl", "abc").unwrap();
        let at = Location::new(file, Span::new(0, 1));
        let selecting = RefCell::new(Vec::new());
        let mut diagnostics = Diagnostics::new();
        let mut results = Results::new(&selecting, &mut diagnostics);
        let ordinary = |message| {
            Diagnostic::error(
                Category::Type,
                Code::Catalogued("type.mismatch"),
                at,
                message,
            )
        };
        let warning = |at, message| {
            Diagnostic::warning(
                Category::Phase,
                Code::Catalogued("node.no_activation"),
                at,
                message,
            )
        };
        results.diagnostics.emit(ordinary("before"));
        results
            .diagnostics
            .defer_warning(warning(at, "earlier warning"));
        let mark = results.mark();
        results.diagnostics.emit(ordinary("discarded"));
        results.diagnostics.defer_warning(warning(
            Location::new(file, Span::new(1, 2)),
            "discarded warning",
        ));
        // EXPR-5: the construct's spent reread allowance survives rollback.
        results.diagnostics.emit(Diagnostic::error(
            Category::Type,
            Code::Catalogued(crate::codes::READING_LIMIT),
            at,
            "reading limit",
        ));
        assert!(!results.take_back(&mark));
        results.diagnostics.emit(ordinary("after"));
        results.diagnostics.publish_warnings();
        let messages: Vec<_> = results
            .diagnostics
            .as_slice()
            .iter()
            .map(|d| d.message.as_str())
            .collect();
        assert_eq!(
            messages,
            ["before", "reading limit", "after", "earlier warning"]
        );
    }
}
