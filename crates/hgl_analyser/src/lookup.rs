//! Lexical facts for the analyser's body-tree readers (#1553).
//! The publication vectors keep diagnostic and dump order. Their keys
//! travel with the records through sorting and trial rollback (#1442).

use std::collections::HashMap;

use crate::body::{BodyStore, OwnerId, TermKey, Use, walk};
use crate::program::{Binding, Module, Program};
use crate::types::WrittenType;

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
        let header = self.typing_tree().store.owner(owner).key.file as usize;
        self.modules.get(self.module_by_header[header]?)
    }

    /// UNIT-10: the name written by a reference, specialization,
    /// construction or selection. The latter three own a callee reference.
    pub(crate) fn binding_of(&self, owner: OwnerId, used: Use) -> Option<&Binding> {
        let body = self.typing_tree().store.owner(owner);
        let used = walk::own(body, used);
        let reference = walk::written_callee(body, used).unwrap_or(used);
        self.module_of(owner)?.binding_of(owner, reference)
    }

    /// The type recorded by the written-type pass, before projection.
    pub(crate) fn written_of(&self, owner: OwnerId, used: Use) -> Option<&WrittenType> {
        #[cfg(test)]
        LEXICAL_LOOKUPS.set(LEXICAL_LOOKUPS.get() + 1);
        let key = self.typing_tree().store.annotation_key(owner, used);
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
}
