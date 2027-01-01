//! FN-4/17: a graph must not reject a call on the strength of a callback
//! capture category that only its caller can supply. Check the original source
//! with concrete capture categories; actual calls still check their own graph.

use crate::values::tables::BranchTables;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use crate::body::{OriginId, OwnerBody, Use, walk};
use hgl_diagnostics::{Diagnostic, Diagnostics, Location, Severity};
use hgl_source::FileId;

use super::anonymous::used_function_parameters;
use super::{Tables, Typer};
use crate::{
    Binding, LocalKind, Type,
    hir::{Callee, ValueCategory},
};

struct OpenCapture {
    at: Location,
    slot: usize,
    classes: Vec<usize>,
}

impl Typer<'_> {
    /// A clean reading is evidence that the declaration's original errors
    /// depended on a provisional choice. No provisional HIR or trial calls
    /// are substituted for the graph checked at an actual binding.
    pub(super) fn check_open_pair_reports(&mut self, found: Tables<'_>, before: usize) {
        let original = &self.results.diagnostics.as_slice()[before..];
        if original.iter().all(|r| r.severity != Severity::Error) || original.iter().any(limit) {
            return;
        }
        let callbacks = self.open_callback_captures();
        let Some(last_class) = callbacks.iter().flat_map(|cb| &cb.classes).max() else {
            return;
        };
        let scopes = CaptureScopes::new(self);
        let mut possible = vec![true; original.len()];
        let mut pending = vec![(vec![None; last_class + 1], None)];
        let mut deps = HashMap::new();
        let mut budgets = HashMap::new();
        let mut unresolved = None;
        // Each rejected reading identifies a statement whose dependencies
        // must change. Unreferenced callback slots never branch the search.
        while let Some((assigned, previous)) = pending.pop() {
            let failures = if let Some(previous) = previous {
                previous
            } else {
                let reports = self.read_capture_categories(found, &assigned, &callbacks);
                if !reports.has_errors() {
                    let kept: Vec<_> = original
                        .iter()
                        .filter(|r| r.severity != Severity::Error)
                        .cloned()
                        .collect();
                    self.results.drop_diagnostics(before);
                    for report in kept {
                        self.results.diagnostics.emit(report);
                    }
                    return;
                }
                if let Some(report) = reports.as_slice().iter().find(|r| limit(r)) {
                    unresolved = Some(report.clone());
                    continue;
                }
                // A fixed bad operand and a provisional consumer can be in
                // one expression. Match diagnostics at their own source
                // site; use the enclosing statement only for dependencies.
                for (keep, original) in possible.iter_mut().zip(original) {
                    *keep &= reports
                        .as_slice()
                        .iter()
                        .any(|r| r.primary == original.primary && r.code == original.code);
                }
                reports
                    .as_slice()
                    .iter()
                    .filter(|r| r.severity == Severity::Error)
                    .map(|r| scopes.report_scope(r.primary))
                    .collect::<Vec<_>>()
            };
            let mut smallest = None;
            for &scope in &failures {
                let used = deps
                    .entry(scope)
                    .or_insert_with(|| scopes.capture_slots(scope, &callbacks));
                let free: Vec<_> = used
                    .iter()
                    .copied()
                    .filter(|slot| assigned[*slot].is_none())
                    .collect();
                if free.is_empty() {
                    smallest = None;
                    break;
                }
                if smallest
                    .as_ref()
                    .is_none_or(|(size, _, _)| free.len() < *size)
                {
                    smallest = Some((free.len(), free[0], scope));
                }
            }
            if let Some((_, slot, scope)) = smallest {
                // Charge a distinct alternative to the statement that needs
                // it. Independent statements keep their own reading allowance.
                let (left, cost) = budgets.entry(scope).or_insert_with(|| {
                    let count = scopes.body.origin(scope).written_node_count;
                    (super::allowance(count) as usize, count.max(1) as usize)
                });
                let Some(rest) = left.checked_sub(*cost) else {
                    self.results.drop_diagnostics(before);
                    self.construct = scopes.location(scope);
                    self.rereads = 0;
                    self.may_reread();
                    return;
                };
                *left = rest;
                let mut live = assigned.clone();
                live[slot] = Some(ValueCategory::Connection);
                let mut value = assigned;
                value[slot] = Some(ValueCategory::Value);
                // Unassigned slots were read as values, so pinning one to
                // Value does not require another identical source read.
                pending.push((value, Some(failures)));
                pending.push((live, None));
            }
        }
        // Keep unrelated source errors on their declarations. When different
        // choices fail at different uses and no whole reading works, retain
        // the original explanation of the incompatible body.
        if original
            .iter()
            .zip(&possible)
            .any(|(report, keep)| *keep && report.severity == Severity::Error)
        {
            let retained: Vec<_> = original
                .iter()
                .zip(possible)
                .filter(|(report, keep)| *keep || report.severity != Severity::Error)
                .map(|(report, _)| report.clone())
                .collect();
            self.results.drop_diagnostics(before);
            for report in retained {
                self.results.diagnostics.emit(report);
            }
        }
        if let Some(report) = unresolved {
            self.results.diagnostics.emit(report);
        }
    }

    /// Each outer formal has one capture category, shared by every receiving
    /// slot that forwards it directly or closes over it in an anonymous body.
    fn open_callback_captures(&self) -> Vec<OpenCapture> {
        let mut classes = HashMap::new();
        let mut open = Vec::new();
        for (slot, parameter) in self.env.signature.parameters.iter().enumerate() {
            if !matches!(&parameter.ty, Type::Function(f) if f.value) {
                continue;
            }
            let target = self
                .env
                .inputs
                .pack_functions
                .iter()
                .find(|(id, _)| *id == slot);
            let mut used = Vec::new();
            match target {
                None => used.push(slot),
                Some((
                    _,
                    Callee::Parameter {
                        parameter,
                        temporal: false,
                        ..
                    },
                )) => used.push(*parameter),
                Some((_, Callee::Anonymous(function))) if function.template.value => {
                    used_function_parameters(&function.body, &mut used);
                }
                _ => {}
            }
            if used.is_empty() {
                continue;
            }
            used.sort_unstable();
            used.dedup();
            let capture_classes = used
                .into_iter()
                .map(|id| {
                    // An unsupplied formal belongs to this declaration, while a
                    // forwarded reference denotes a formal in the caller.
                    let next = classes.len();
                    *classes.entry((target.is_some(), id)).or_insert(next)
                })
                .collect();
            open.push(OpenCapture {
                at: parameter.at,
                slot,
                classes: capture_classes,
            });
        }
        open
    }

    /// Mark the callback slots whose captures still depend on a caller.
    pub(super) fn mark_open_instance_captures(&mut self) -> bool {
        let open = self.open_callback_captures();
        if open.is_empty() {
            return false;
        }
        self.selection.callback_captures =
            vec![ValueCategory::Value; self.env.signature.parameters.len()];
        for callback in open {
            self.selection.callback_captures[callback.slot] = ValueCategory::Unsettled;
        }
        true
    }

    fn read_capture_categories(
        &self,
        found: Tables<'_>,
        assigned: &[Option<ValueCategory>],
        callbacks: &[OpenCapture],
    ) -> Diagnostics {
        let mut captures = vec![ValueCategory::Value; self.env.signature.parameters.len()];
        for callback in callbacks {
            captures[callback.slot] = callback
                .classes
                .iter()
                .filter_map(|&id| assigned[id])
                .fold(ValueCategory::Value, super::lifting::join_categories);
        }
        self.read_graph_captures(found, captures, false).1
    }

    /// A relay whose caller still supplies an open formal must expose only
    /// calls determined by the bindings already present (FN-4, GEN-7).
    pub(super) fn independent_callback_body(
        &self,
        found: Tables<'_>,
    ) -> (Option<crate::hir::Body>, super::ReadSources) {
        let (body, _, sources) =
            self.read_graph_captures(found, self.selection.callback_captures.clone(), true);
        (body, sources)
    }

    fn read_graph_captures(
        &self,
        found: Tables<'_>,
        captures: Vec<ValueCategory>,
        independent: bool,
    ) -> (Option<crate::hir::Body>, Diagnostics, super::ReadSources) {
        let selecting = RefCell::new(Vec::new());
        let mut reports = Diagnostics::new();
        let unsettled = HashSet::new();
        // Keep the actual inputs, changing only the information about
        // callbacks whose caller still supplied an open formal.
        let env = super::Env {
            inputs: super::InstanceInputs {
                unsettled_results: independent.then_some(&unsettled),
                ..self.env.inputs.clone()
            },
            ..super::Env::new(
                self.env.program,
                self.env.module,
                self.env.declaration,
                self.env.signature,
                found,
            )
            .with_test_candidates(self.env.test_candidates)
        };
        let mut trial = Typer::read(env, &selecting, &mut reports);
        trial.selection.callback_captures = captures;
        if independent {
            trial.results.share_instance_facts(&self.results);
        }
        let (body, _) = trial.graph();
        let sources = trial.sources;
        (body, reports, sources)
    }
}

/// FN-4, FN-17: the scopes and dependencies for one graph's capture
/// search. Only a graph with a failed open reading builds this index.
struct CaptureScopes<'a> {
    body: &'a OwnerBody,
    file: FileId,
    outer: Vec<OriginId>,
    references: Vec<(u32, Location, LocalKind)>,
    writes: HashMap<Location, Vec<OriginId>>,
}

impl<'a> CaptureScopes<'a> {
    fn new(typer: &Typer<'a>) -> Self {
        let owner = typer.env.read_root().owner;
        let body = typer.env.tree().owner(owner);
        let file = typer.env.file;
        // The builder records the first scope enclosing each origin,
        // including itself. Outermost scopes are disjoint and in preorder.
        let outer = body
            .origins
            .iter()
            .enumerate()
            .filter_map(|(i, origin)| {
                let scope = origin.enclosing_scope?;
                (origin.form.is_scope() && scope.index() == i).then_some(scope)
            })
            .collect();
        let mut references = Vec::new();
        // UNIT-10: name resolution keys the reference, including a
        // callee constructed at the same site as its application.
        for entry in walk::reached(body, walk::roots(body)) {
            let site = body.term_site(entry.term);
            let used = Use {
                term: entry.term,
                at: site,
            };
            let Some(Binding::Local { at, kind }) = typer.env.module.binding_of(owner, used) else {
                continue;
            };
            let origin = body.origin(site);
            references.push((origin.source_order, *at, *kind));
        }
        // A lowered edge may precede its written operand. The order in
        // which free slots are tried must follow the source.
        references.sort_by_key(|r| r.0);
        let mut scopes = Self {
            body,
            file,
            outer,
            references,
            writes: HashMap::new(),
        };
        if scopes.references.iter().any(|r| r.2 == LocalKind::Var) {
            for (target, usage) in typer.env.program.variable_uses(owner) {
                let scope = scopes.report_scope(usage);
                scopes.writes.entry(target).or_default().push(scope);
            }
        }
        scopes
    }

    /// The source range charged for a capture search in this scope.
    fn location(&self, scope: OriginId) -> Location {
        Location::new(self.file, self.body.origin(scope).span)
    }

    /// EXPR-5: charge the outermost scope containing the failure's
    /// primary span. The span can cover tokens with no term of their own.
    fn report_scope(&self, at: Location) -> OriginId {
        if self.file == at.file {
            let first = self
                .outer
                .partition_point(|&id| self.body.origin(id).span.end < at.span.end);
            if let Some(&id) = self.outer.get(first)
                && self.body.origin(id).span.start <= at.span.start
            {
                return id;
            }
        }
        self.body.at
    }

    /// Which formal captures can affect a statement, including initializers
    /// through local definitions. Each use of a mutable binding can pass
    /// it to a writing callee or assign it in its enclosing statement.
    fn capture_slots(&self, scope: OriginId, callbacks: &[OpenCapture]) -> Vec<usize> {
        let mut slots = Vec::new();
        let mut seen = HashSet::new();
        let mut variables = HashSet::new();
        let mut pending = vec![scope];
        while let Some(node) = pending.pop() {
            let origin = self.body.origin(node);
            if !seen.insert(origin.span) {
                continue;
            }
            let end = origin
                .source_order
                .saturating_add(origin.written_node_count);
            let first = self
                .references
                .partition_point(|r| r.0 < origin.source_order);
            for (_, at, kind) in self.references[first..].iter().take_while(|r| r.0 < end) {
                if let Some(cb) = callbacks.iter().find(|cb| cb.at == *at) {
                    for class in &cb.classes {
                        if !slots.contains(class) {
                            slots.push(*class);
                        }
                    }
                } else if matches!(kind, LocalKind::Let | LocalKind::Var | LocalKind::Iteration) {
                    pending.push(self.report_scope(*at));
                    if *kind == LocalKind::Var && variables.insert(*at) {
                        pending.extend(self.writes.get(at).into_iter().flatten().copied());
                    }
                }
            }
        }
        slots
    }
}

fn limit(report: &Diagnostic) -> bool {
    report.code == hgl_diagnostics::Code::Catalogued(crate::codes::READING_LIMIT)
}
