//! Lexical facts for the analyser's body-tree readers (#1553).
//! Resolution publishes references and GEN-14 selections by term. Written
//! types and explicit call arguments still need a temporary join (#1442).

use std::collections::HashMap;

use hgl_source::FileId;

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

impl Program {
    /// UNIT-1: an owner's file header identifies its assembled module,
    /// including when a constant leads a reader across module boundaries.
    fn module_of(&self, owner: OwnerId) -> Option<&Module> {
        let header = self.body_tree.as_ref()?.store.owner(owner).key.file as usize;
        self.modules.get(self.module_by_header[header]?)
    }

    /// UNIT-10: the name written by a reference, specialization,
    /// construction or selection. The latter three own a callee reference.
    pub(crate) fn binding_of(&self, owner: OwnerId, used: Use) -> Option<&Binding> {
        let body = self.body_tree.as_ref()?.store.owner(owner);
        let used = walk::own(body, used);
        let reference = walk::written_callee(body, used).unwrap_or(used);
        self.module_of(owner)?.binding_of(owner, reference)
    }

    /// GEN-8: explicit arguments recorded before any instance projection.
    pub(crate) fn call_of(
        &self,
        owner: OwnerId,
        used: Use,
    ) -> Option<&crate::types::CallArguments> {
        let key = self.body_tree.as_ref()?.store.written_key(owner, used);
        self.module_of(owner)?
            .call_arguments
            .iter()
            .find(|entry| (entry.at.file, entry.at.span.start) == key)
    }

    /// The type recorded by the written-type pass, before projection.
    pub(crate) fn written_of(&self, owner: OwnerId, used: Use) -> Option<&WrittenType> {
        let key = self.body_tree.as_ref()?.store.written_key(owner, used);
        self.module_of(owner)?
            .written
            .iter()
            .find(|entry| (entry.at.file, entry.at.span.start) == key)
    }
}

impl BodyStore {
    /// Temporary join to the written-type and GEN-8 call tables. A group
    /// shares its term's annotation. A qualified construction starts at
    /// its alias, even when its arguments extend beyond the recorded type.
    pub(crate) fn written_key(&self, owner: OwnerId, used: Use) -> (FileId, u32) {
        let body = self.owner(owner);
        let used = walk::own(body, used);
        let origin = body.origin(body.term_site(used.term));
        (self.files[body.key.file as usize].file, origin.span.start)
    }
}
