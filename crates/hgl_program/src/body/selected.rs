//! The resolved view of GEN-14 choices. Keep the builder's two-arm
//! store immutable. All later walks, including the cold type and phase
//! scans, see the same selected edges and written preorder. Unchanged
//! owners share their storage with the original.

use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use super::owner::ComparisonOrder;
use super::terms::{Input, TermId, Use};
use super::{BodyStore, OriginId, OwnerBody, OwnerId, Site, Term, TermKey, sites::SiteIndex, walk};
use crate::Program;

/// Install the resolved view before semantic passes inspect the body.
pub fn select(program: &mut Program) -> Arc<BodyStore> {
    select_after(program, &[])
}

/// Install the selected owners of a fixed core prefix, then decide
/// GEN-14 choices in the remaining owners as usual.
pub fn select_after(program: &mut Program, prefix: &[Arc<OwnerBody>]) -> Arc<BodyStore> {
    // With no alternatives the builder already shared every owner. Avoid
    // copying the store and its headers just to reinstall identical Arcs.
    for (index, selected) in prefix.iter().enumerate() {
        if !Arc::ptr_eq(selected, &program.body_tree.owners[index]) {
            Arc::make_mut(&mut program.body_tree).owners[index] = Arc::clone(selected);
        }
    }
    for index in (prefix.len()..program.body_tree.owners.len()).rev() {
        let owner = OwnerId(index as u32);
        let original = program.body_tree.owner(owner);
        let child_changed = original
            .children
            .iter()
            .any(|&child| !program.body_tree.owner(child).order.is_empty());
        if original.comparisons.is_empty() && original.limited_choices.is_empty() && !child_changed
        {
            continue;
        }
        let Some(module) = program.module_of(owner) else {
            continue;
        };
        let mut body = original.clone();
        // Inner choices finish first, so the root of a selected arm
        // can itself be the result of an earlier selection.
        let choices = std::mem::take(&mut body.comparisons);
        let mut unresolved = HashSet::new();
        let mut spliced = HashMap::new();
        for term in &original.limited_choices {
            body.terms[term.index()] = Term::Gap {
                surviving: Vec::new(),
            };
        }
        for (term, _) in &choices {
            if body.limited_choices.contains(term) {
                continue;
            }
            let Some(decision) = module.decided.get(&TermKey::new(owner, *term)) else {
                continue;
            };
            if let Some((arms, entries)) = original.entry_choice(*term) {
                if decision.is_none() {
                    unresolved.insert(arms[0].at);
                }
                let entries = (*decision == Some(false)).then_some(entries);
                spliced.insert(*term, (arms[0].body, entries));
                continue;
            }
            let at = body.term_site(*term);
            let Term::Select { arms, .. } = body.term(*term) else {
                unreachable!()
            };
            // With no binding retain the surrounding expression. Only
            // the original application becomes a gap (UNIT-10).
            if decision.is_none() {
                unresolved.insert(arms[0].at);
            }
            if *decision == Some(true) && arms[0].at == at && arms[0].body.at == at {
                // Keep the original application key for GEN-8 and
                // deferred replay (#1629), exposing only its one arm.
                if let Term::Select { arms, .. } = &mut body.terms[term.index()] {
                    arms.truncate(1);
                }
                continue;
            }
            let selected = arms[usize::from(*decision == Some(false))].body;
            body.terms[term.index()] = body.term(selected.term).clone();
            let site = body.term_site(selected.term);
            body.term_sites[term.index()] = if site == selected.at { at } else { site };
        }
        // Include selections moved up from arguments of the unresolved
        // application. The resolver deliberately skipped those inputs.
        if !unresolved.is_empty() {
            for (term, site) in body.terms.iter_mut().zip(&body.term_sites) {
                if unresolved.contains(site)
                    && matches!(term, Term::Apply { .. } | Term::Select { .. })
                {
                    *term = Term::Gap {
                        surviving: Vec::new(),
                    };
                }
            }
        }
        if !spliced.is_empty() {
            body.put_entries(&spliced);
        }
        // The enclosing slot keeps its ID on incoming edges. Replace
        // its written subtree from the outside in, including the list
        // to application link used by deferred calls.
        let mut slots = HashMap::new();
        for (term, order) in choices.into_iter().rev() {
            if module.decided.get(&TermKey::new(owner, term)) != Some(&Some(false)) {
                continue;
            }
            let slot = original.term_site(term);
            let slot = slots.get(&slot).copied().unwrap_or(slot);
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
            if !order.separators.is_empty() {
                body.put_entry_origins(slot, start..end, &order);
                continue;
            }
            let mut origins = order.ids();
            let first = origins.next().expect("comparison root");
            slots.insert(first, slot);
            let root = body.order[start];
            body.origins[root.index()] = body.origin(first).clone();
            if let Some(args) = body.origin(root).arguments {
                body.origins[args.index()].application = Some(root);
            }
            body.order.splice(start + 1..end, origins);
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
    /// GEN-14: restore the constructor input or insert the complete
    /// comparison inputs, including their own labels, modes and sites.
    fn put_entries(&mut self, chosen: &HashMap<TermId, (Use, Option<&[Input]>)>) {
        for term in &mut self.terms {
            if let Term::Apply { inputs, .. } = term
                && inputs
                    .iter()
                    .any(|input| chosen.contains_key(&input.value.term))
            {
                for mut input in std::mem::take(inputs) {
                    match chosen.get(&input.value.term) {
                        Some((_, Some(entries))) => inputs.extend_from_slice(entries),
                        Some(&(value, None)) => {
                            input.value = value;
                            inputs.push(input);
                        }
                        None => inputs.push(input),
                    }
                }
            }
        }
    }

    /// The list keeps its own origin and gains the exposed commas.
    fn put_entry_origins(&mut self, slot: OriginId, place: Range<usize>, order: &ComparisonOrder) {
        let span = self.origin(slot).span;
        let list = self.order[..place.start].iter().rev().copied().find(|&id| {
            let outer = self.origin(id).span;
            outer.start <= span.start && span.end <= outer.end
        });
        let tokens = &mut self.origins[list.expect("the entry's list").index()].tokens;
        tokens.extend(order.separators.iter().cloned());
        tokens.sort_by_key(|(_, token)| token.span.start);
        self.order.splice(place, order.ids());
    }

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
            // A shared operand may have moved into or out of the
            // first arrow or statement scope (FN-10).
            let scope = ancestors
                .last()
                .and_then(|&parent| self.origin(parent).enclosing_scope)
                .filter(|&scope| scope != self.at)
                .or_else(|| self.origin(id).form.is_scope().then_some(id))
                .unwrap_or(self.at);
            self.origins[id.index()].enclosing_scope = Some(scope);
            self.origins[id.index()].source_order = order;
            ancestors.push(id);
            sites.push((span, order, Site { owner, origin: id }));
            order += 1;
            // TYPE-18: the qualified path below a comparison
            // name shares its Ref, but is not its expression site.
            if let Some(used) = self.use_at(id)
                && used.at == id
                && self.comparison_origin(id)
                && self.origin(id).wrapped.is_none()
            {
                // GEN-14: an application inside the comparison shares its
                // callee's Ref with the dropped reading. An unqualified
                // callee is made at the application itself.
                let name = match self.term(used.term) {
                    Term::Ref(_) => Some(used),
                    _ => walk::callee(self, used)
                        .map(|(_, callee)| callee)
                        .filter(|callee| {
                            callee.at == id && matches!(self.term(callee.term), Term::Ref(_))
                        }),
                };
                if let Some(name) = name {
                    self.term_sites[name.term.index()] = id;
                }
            }
        }
        for parent in ancestors {
            self.origins[parent.index()].written_node_count =
                order - self.origin(parent).source_order;
        }
        self.sites = SiteIndex::new(store.files[self.key.file as usize].file, sites);
    }
}
