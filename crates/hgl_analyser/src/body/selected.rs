//! The resolved view of GEN-14 choices. Keep the builder's two-arm
//! store immutable. All later walks, including the cold type and phase
//! scans, see the same selected edges and written preorder. Unchanged
//! owners share their storage with the original.

use std::sync::Arc;

use super::{
    BodyStore, OriginId, OwnerBody, OwnerId, Site, Term, TermKey, Use, sites::SiteIndex, walk,
};
use crate::Program;

/// Install the resolved view before semantic passes inspect the body.
pub(crate) fn select(program: &mut Program) -> Arc<BodyStore> {
    for index in (0..program.body_tree.owners.len()).rev() {
        let owner = OwnerId(index as u32);
        let original = program.body_tree.owner(owner);
        let child_changed = original
            .children
            .iter()
            .any(|&child| !program.body_tree.owner(child).order.is_empty());
        if original.comparisons.is_empty() && !child_changed {
            continue;
        }
        let Some(module) = program.module_of(owner) else {
            continue;
        };
        let mut body = original.clone();
        // Inner choices finish first, so the root of a selected arm
        // can itself be the result of an earlier selection.
        let choices = std::mem::take(&mut body.comparisons);
        for (term, _) in &choices {
            let Some(decision) = module.decided.get(&TermKey::new(owner, *term)) else {
                continue;
            };
            let at = body.term_site(*term);
            let Term::Select { arms, .. } = body.term(*term) else {
                unreachable!()
            };
            let Some(constructor) = decision else {
                // No binding: resolution owns the report. Neither arm
                // contributes type uses or further diagnostics.
                body.terms[term.index()] = Term::Gap {
                    surviving: Vec::new(),
                };
                continue;
            };
            if *constructor && arms[0].at == at && arms[0].body.at == at {
                // Keep the original application key for GEN-8 and
                // deferred replay (#1629), exposing only its one arm.
                if let Term::Select { arms, .. } = &mut body.terms[term.index()] {
                    arms.truncate(1);
                }
                continue;
            }
            let selected = arms[usize::from(!constructor)].body;
            body.terms[term.index()] = body.term(selected.term).clone();
            let site = body.term_site(selected.term);
            body.term_sites[term.index()] = if site == selected.at { at } else { site };
        }
        // The enclosing slot keeps its ID on incoming edges. Replace
        // its written subtree from the outside in, including the list
        // to application link used by deferred calls.
        let mut slots = std::collections::HashMap::new();
        for (term, order) in choices.into_iter().rev() {
            if module.decided.get(&TermKey::new(owner, term)) != Some(&Some(false)) {
                continue;
            }
            let slot = original.term_site(term);
            let slot = slots.get(&slot).copied().unwrap_or(slot);
            slots.insert(order[0], slot);
            if body.order.is_empty() {
                body.order = (0..body.primary)
                    .map(|index| OriginId(index as u32))
                    .collect();
            }
            let start = body
                .order
                .iter()
                .position(|id| *id == slot)
                .expect("selected slot");
            let end = start + body.origin(slot).written_node_count as usize;
            let root = body.order[start];
            body.origins[root.index()] = body.origin(order[0]).clone();
            if let Some(args) = body.origin(root).arguments {
                body.origins[args.index()].application = Some(root);
            }
            body.order.splice(start + 1..end, order.into_iter().skip(1));
        }
        if child_changed && body.order.is_empty() {
            body.order = (0..body.primary)
                .map(|index| OriginId(index as u32))
                .collect();
        }
        if !body.order.is_empty() {
            body.index_selected(owner, &program.body_tree);
        }
        body.parents = walk::Parents::of(&body);
        Arc::make_mut(&mut program.body_tree).owners[index] = Arc::new(body);
    }
    Arc::clone(&program.body_tree)
}

impl OwnerBody {
    /// Recount the chosen preorder and index its sites. A common name
    /// may now be a value reference instead of a type or callee.
    fn index_selected(&mut self, owner: OwnerId, store: &BodyStore) {
        let mut order = self.origin(self.at).source_order;
        let mut ancestors: Vec<OriginId> = Vec::new();
        let mut sites = Vec::new();
        // A helper has its own table. Count its subtree at the point
        // where it interrupts this owner's preorder.
        let mut children = self.children.iter().map(|&id| store.owner(id)).peekable();
        let mut own = self.order.iter().copied().peekable();
        while own.peek().is_some() || children.peek().is_some() {
            let child = children.next_if(|child| {
                own.peek()
                    .is_none_or(|&id| child.span().start < self.origin(id).span.start)
            });
            let span =
                child.map_or_else(|| self.origin(*own.peek().unwrap()).span, OwnerBody::span);
            while let Some(&parent) = ancestors.last() {
                let outer = self.origin(parent);
                if span.end <= outer.span.end && span.start >= outer.span.start {
                    break;
                }
                self.origins[parent.index()].written_node_count = order - outer.source_order;
                ancestors.pop();
            }
            if let Some(child) = child {
                sites.extend(child.sites.entries());
                order += child.origin(child.at).written_node_count;
                continue;
            }
            let id = own.next().unwrap();
            self.origins[id.index()].source_order = order;
            ancestors.push(id);
            sites.push((span, order, Site { owner, origin: id }));
            order += 1;
            if let Some(Use { term, at }) = self.use_at(id)
                && at == id
                && matches!(self.term(term), Term::Ref(_))
                && self.origin(id).wrapped.is_none()
            {
                self.term_sites[term.index()] = id;
            }
        }
        for parent in ancestors {
            self.origins[parent.index()].written_node_count =
                order - self.origin(parent).source_order;
        }
        self.sites = SiteIndex::new(store.files[self.key.file as usize].file, sites);
    }
}
