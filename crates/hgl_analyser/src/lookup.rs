//! Lexical facts for the analyser's body-tree readers (#1553).
//! The publication vectors keep diagnostic and dump order. Their keys
//! travel with the records through sorting and trial rollback (#1442).

use std::collections::HashMap;

use hgl_diagnostics::{Diagnostic, Location};
use hgl_source::Span;

use crate::body::{BodyStore, OwnerId, Site, TermKey, Use, walk};
use crate::program::{Binding, Module, PairedDefaultName, Program};
use crate::types::WrittenType;

/// UNIT-10: the reference term of a reference, specialization, construction
/// or selection. The latter three own a callee reference.
fn reference_key(store: &BodyStore, owner: OwnerId, used: Use) -> TermKey {
    let body = store.owner(owner);
    let used = walk::own(body, used);
    let reference = walk::written_callee(body, used).unwrap_or(used);
    TermKey::new(owner, reference.term)
}

/// UNIT-12: index hidden-callable bindings recorded during resolution by
/// their binder site.
pub(crate) fn index_hidden_callables(
    entries: Vec<(Site, Span, Location)>,
) -> HashMap<Site, Vec<(Span, Location)>> {
    let mut indexed: HashMap<Site, Vec<(Span, Location)>> = HashMap::new();
    for (site, span, hidden) in entries {
        indexed.entry(site).or_default().push((span, hidden));
    }
    indexed
}

/// UNIT-12: mutable working copy of one module's hidden-callable bindings,
/// consumed once per function-typed binding when warnings are emitted.
pub(crate) struct HiddenCallables {
    remaining: HashMap<Site, Vec<(Span, Location)>>,
}

impl HiddenCallables {
    /// Remove and return the callable hidden by the binding at `span` in any
    /// of `owners` (an application's store statements share one body).
    pub(crate) fn take_in(&mut self, owners: &[OwnerId], span: Span) -> Option<Location> {
        let mut empty_site = None;
        let mut found = None;
        for (&site, entries) in &mut self.remaining {
            if !owners.contains(&site.owner) {
                continue;
            }
            if let Some(position) = entries.iter().position(|(entry, _)| *entry == span) {
                found = Some(entries.swap_remove(position).1);
                if entries.is_empty() {
                    empty_site = Some(site);
                }
                break;
            }
        }
        if let Some(site) = empty_site {
            self.remaining.remove(&site);
        }
        found
    }
}

/// UNIT-10: the binding of a reference, also available while the resolver
/// is still building the table. Wrappers share their inner term's binding.
pub(crate) fn binding_of(
    bindings: &HashMap<TermKey, Binding>,
    owner: OwnerId,
    reference: Use,
) -> Option<&Binding> {
    bindings.get(&TermKey::new(owner, reference.term))
}

impl Module {
    /// UNIT-10: the binding of a resolved reference.
    pub(crate) fn binding_of(&self, owner: OwnerId, reference: Use) -> Option<&Binding> {
        binding_of(&self.bindings, owner, reference)
    }

    /// GEN-14: whether a selection is a construction, when resolved.
    pub(crate) fn decided(&self, owner: OwnerId, used: Use) -> Option<bool> {
        self.decided
            .get(&TermKey::new(owner, used.term))
            .copied()
            .flatten()
    }
}

#[cfg(test)]
thread_local! {
    /// Lexical table lookups, by single term or by region, on this thread.
    pub(crate) static LEXICAL_LOOKUPS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Program {
    /// UNIT-1: an owner's file header identifies its assembled module,
    /// including when a constant leads a reader across module boundaries.
    pub(crate) fn module_of(&self, owner: OwnerId) -> Option<&Module> {
        let header = self.body_tree.owner(owner).key.file as usize;
        self.modules.get(self.module_by_header[header]?)
    }

    /// UNIT-10: the name written by a reference, specialization,
    /// construction or selection. The latter three own a callee reference.
    pub(crate) fn binding_of(&self, owner: OwnerId, used: Use) -> Option<&Binding> {
        let key = reference_key(&self.body_tree, owner, used);
        self.module_of(owner)?.bindings.get(&key)
    }

    /// GEN-14, TYPE-5: saved ordinary-name lookup reports for a contextual
    /// `Type` argument or bare braced field key.
    pub(crate) fn contextual_type_reports_of(
        &self,
        owner: OwnerId,
        used: Use,
    ) -> Option<&[Diagnostic]> {
        let key = reference_key(&self.body_tree, owner, used);
        self.module_of(owner)?
            .contextual_type_reports
            .get(&key)
            .map(Vec::as_slice)
    }

    /// UNIT-7: ordinary type lookup reports when a default's bare generic
    /// argument is read as a type.
    pub(crate) fn default_type_reports_of(
        &self,
        owner: OwnerId,
        used: Use,
    ) -> Option<&[Diagnostic]> {
        let key = reference_key(&self.body_tree, owner, used);
        self.module_of(owner)?
            .default_type_reports
            .get(&key)
            .map(Vec::as_slice)
    }

    /// UNIT-7, GEN-14: deferred readings for a bare generic argument in a
    /// temporal/value pair call inside a default.
    pub(crate) fn paired_default_name_of(
        &self,
        owner: OwnerId,
        used: Use,
    ) -> Option<&PairedDefaultName> {
        let key = self.body_tree.annotation_key(owner, used);
        self.module_of(owner)?.paired_default_names.get(&key)
    }

    /// GEN-8, CTRL-12: whether `used` is a call generic argument that reads
    /// an enclosing `for` loop's field-name binding.
    pub(crate) fn is_field_name_argument(&self, owner: OwnerId, used: Use) -> bool {
        let key = self.body_tree.annotation_key(owner, used);
        self.module_of(owner)
            .is_some_and(|module| module.field_name_arguments.contains(&key))
    }

    /// GEN-17: whether the `for` statement `used` was classified as a pack
    /// key loop by resolution.
    pub(crate) fn is_pack_key_loop(&self, owner: OwnerId, used: Use) -> bool {
        let key = self.body_tree.annotation_key(owner, used);
        self.module_of(owner)
            .is_some_and(|module| module.pack_key_loops.contains(&key))
    }

    /// UNIT-12: the callable hidden by the local binding that `used` resolves to.
    pub(crate) fn hidden_callable_of(&self, owner: OwnerId, used: Use) -> Option<Location> {
        let module = self.module_of(owner)?;
        if module.hidden_callables.is_empty() {
            return None;
        }
        let Binding::Local { at, .. } = self.binding_of(owner, used)? else {
            return None;
        };
        module.hidden_callables.iter().find_map(|(site, entries)| {
            let body = self.body_tree.owner(site.owner);
            (self.body_tree.files[body.key.file as usize].file == at.file)
                .then(|| {
                    entries
                        .iter()
                        .find(|(span, _)| *span == at.span)
                        .map(|(_, hidden)| *hidden)
                })
                .flatten()
        })
    }

    /// UNIT-12: a consumable copy of `module`'s hidden-callable bindings, or
    /// `None` when the module has none.
    pub(crate) fn hidden_callables_for(&self, module: usize) -> Option<HiddenCallables> {
        let hidden = &self.modules[module].hidden_callables;
        (!hidden.is_empty()).then(|| HiddenCallables {
            remaining: hidden.clone(),
        })
    }

    /// The core term at `at` in `owner` (or its nested owners), skipping
    /// equal-span wrappers that carry no term of their own.
    pub(crate) fn term_key_at(&self, owner: OwnerId, at: Location) -> Option<TermKey> {
        let store = &self.body_tree;
        let body = store.owner(owner);
        if store.files[body.key.file as usize].file != at.file {
            return None;
        }
        body.sites.all_at(at.span).find_map(|site| {
            let used = store.owner(site.owner).use_at(site.origin)?;
            Some(store.annotation_key(site.owner, used))
        })
    }

    /// The core term at `at` in any owner of `at.file`.
    pub(crate) fn term_key_in_file(&self, at: Location) -> Option<TermKey> {
        let store = &self.body_tree;
        let file = store.files.iter().find(|file| file.file == at.file)?;
        file.items
            .iter()
            .chain(&file.examples)
            .find_map(|&owner| self.term_key_at(owner, at))
    }

    /// TIME-8: whether the store key expression at `at` is left to execution.
    pub(crate) fn is_runtime_store_key(&self, at: Location) -> bool {
        if self.runtime_store_keys.is_empty() {
            return false;
        }
        self.term_key_in_file(at)
            .is_some_and(|key| self.runtime_store_keys.contains(&key))
    }

    /// FMT-3: record a pending module-constant format pattern term for retry.
    pub(crate) fn record_unplanned_module_pattern(
        &self,
        key: TermKey,
        graph: bool,
        value_code: bool,
    ) {
        self.unplanned_module_patterns
            .borrow_mut()
            .entry(key)
            .or_insert((graph, value_code));
    }

    /// FMT-3: take all pending module-constant format patterns for retry.
    pub(crate) fn take_unplanned_module_patterns(&mut self) -> HashMap<TermKey, (bool, bool)> {
        std::mem::take(self.unplanned_module_patterns.get_mut())
    }

    /// CTRL-16: source diagnostics deferred to a pack-membership branch.
    pub(crate) fn pack_branch_reports_of(
        &self,
        owner: OwnerId,
        used: Use,
    ) -> Option<&[Diagnostic]> {
        let origin = walk::own(self.body_tree.owner(owner), used).at;
        self.pack_branch_reports
            .get(&Site { owner, origin })
            .map(Vec::as_slice)
    }

    /// CTRL-16: attach a deferred source diagnostic to its innermost pack branch.
    pub(crate) fn record_pack_branch_report(&mut self, site: Site, report: Diagnostic) {
        self.pack_branch_reports
            .entry(site)
            .or_default()
            .push(report);
    }

    /// TYPE-1: whether a generic declaration has inferred key expressions to
    /// recheck in its instances.
    pub(crate) fn has_inferred_key_exprs(&self, declaration: (usize, usize)) -> bool {
        self.inferred_key_exprs.contains_key(&declaration)
    }

    /// TYPE-1: inferred key expression terms recorded for `declaration`.
    pub(crate) fn inferred_key_exprs_of(&self, declaration: (usize, usize)) -> Option<&[TermKey]> {
        self.inferred_key_exprs.get(&declaration).map(Vec::as_slice)
    }

    /// TYPE-1: publish inferred key expression terms collected during typing.
    pub(crate) fn extend_inferred_key_exprs(
        &mut self,
        entries: HashMap<(usize, usize), Vec<TermKey>>,
    ) {
        self.inferred_key_exprs.extend(entries);
    }

    /// The type recorded by the written-type pass, before projection.
    pub(crate) fn written_of(&self, owner: OwnerId, used: Use) -> Option<&WrittenType> {
        #[cfg(test)]
        LEXICAL_LOOKUPS.set(LEXICAL_LOOKUPS.get() + 1);
        let key = self.body_tree.annotation_key(owner, used);
        let module = self.module_of(owner)?;
        module
            .annotation_slots
            .get(&key)
            .map(|&slot| module.annotation(slot))
    }
}

impl BodyStore {
    /// Membership in a written subtree by owner and preorder, even for
    /// a recovered or empty use sharing a neighbour's span.
    pub(crate) fn contains_term(&self, root: crate::body::Site, key: TermKey) -> bool {
        if key.owner() != root.owner {
            return false;
        }
        let body = self.owner(root.owner);
        let root = body.origin(root.origin);
        let order = body.origin(body.term_site(key.term())).source_order;
        (root.source_order..root.source_order.saturating_add(root.written_node_count))
            .contains(&order)
    }

    /// A wrapper shares the enclosed term's annotation (EXPR-1, ERR-9).
    pub(crate) fn annotation_key(&self, owner: OwnerId, used: Use) -> TermKey {
        TermKey::new(owner, walk::own(self.owner(owner), used).term)
    }
}

impl Module {
    /// UNIT-10: references in the same order as the resolver's output.
    pub(crate) fn resolved_names(
        &self,
    ) -> impl Iterator<Item = (OwnerId, Option<crate::body::TermId>, &crate::NameUse)> {
        self.references
            .iter()
            .zip(&self.uses)
            .map(|(&(owner, term), record)| (owner, term, record))
    }

    /// UNIT-10: one published name in the owner's resolution order.
    pub(crate) fn resolved_name(&self, slot: usize) -> &crate::NameUse {
        &self.uses[slot]
    }

    /// Types in publication order.
    pub(crate) fn annotations(&self) -> impl Iterator<Item = &WrittenType> {
        self.written.iter()
    }

    /// A published annotation by its stable slot.
    pub(crate) fn annotation(&self, slot: usize) -> &WrittenType {
        &self.written[slot]
    }

    /// GEN-8: an application by its stable slot.
    pub(crate) fn application(&self, slot: usize) -> &crate::CallArguments {
        &self.call_arguments[slot]
    }

    /// GEN-8: applications and their terms in reading order.
    pub(crate) fn applications(&self) -> impl Iterator<Item = (TermKey, &crate::CallArguments)> {
        self.application_keys
            .iter()
            .copied()
            .zip(&self.call_arguments)
    }

    /// TYPE-18: replace only the type, keeping its original site and order.
    pub(crate) fn resolve_annotation(&mut self, slot: usize, ty: crate::Type) {
        self.written[slot].ty = ty;
    }

    /// UNIT-7: whether the module recorded any deferred paired-default names.
    pub(crate) fn has_paired_default_names(&self) -> bool {
        !self.paired_default_names.is_empty()
    }

    /// UNIT-7: paired-default name terms written inside `root`.
    pub(crate) fn paired_default_names_in(&self, store: &BodyStore, root: Site) -> Vec<TermKey> {
        self.paired_default_names
            .keys()
            .copied()
            .filter(|&key| store.contains_term(root, key))
            .collect()
    }

    /// UNIT-7: whether `report` is one of the deferred diagnostics stored for
    /// a paired-default name in this module.
    pub(crate) fn is_paired_default_report(&self, report: &Diagnostic) -> bool {
        self.paired_default_names.values().any(|readings| {
            readings.type_errors.contains(report) || readings.value_error == *report
        })
    }

    /// GEN-8, CTRL-12: whether the module recorded any field-name generic arguments.
    pub(crate) fn has_field_name_arguments(&self) -> bool {
        !self.field_name_arguments.is_empty()
    }
}
